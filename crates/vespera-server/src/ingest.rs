//! Agent WebSocket endpoint and the periodic flush of hub state to the database.

use std::net::SocketAddr;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use vespera_proto::{AgentMsg, ErrorCode, FEATURE_UPGRADE, PROTO_VERSION, ServerMsg, Welcome};

use crate::alert::AlertEvent;
use crate::auth::client_ip;
use crate::db::models;
use crate::db::writer::WriteOp;
use crate::hub::{UpgradeStatus, traffic};
use crate::state::St;

const READ_TIMEOUT: Duration = Duration::from_secs(45);

pub async fn agent_ws(
    State(st): State<St>,
    headers: HeaderMap,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    ws: WebSocketUpgrade,
) -> Response {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or("");
    let Some(node_id) = (!token.is_empty()).then(|| st.hub.node_by_token(token)).flatten() else {
        return (StatusCode::UNAUTHORIZED, "invalid token").into_response();
    };
    let ip = client_ip(&headers, Some(peer));
    ws.max_message_size(4 << 20).on_upgrade(move |socket| async move {
        if let Err(e) = session(st, node_id, ip, socket).await {
            tracing::debug!(node_id, "agent session ended: {e:#}");
        }
    })
}

async fn send(sink: &mut futures_util::stream::SplitSink<WebSocket, Message>, msg: &ServerMsg) -> anyhow::Result<()> {
    sink.send(Message::Binary(vespera_proto::encode(msg).into())).await?;
    Ok(())
}

async fn session(st: St, node_id: i64, ip: String, socket: WebSocket) -> anyhow::Result<()> {
    let (mut sink, mut stream) = socket.split();

    // Handshake: the first binary frame must be Hello.
    let hello = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(msg) = stream.next().await {
            if let Message::Binary(b) = msg? {
                return Ok::<_, anyhow::Error>(vespera_proto::decode::<AgentMsg>(&b)?);
            }
        }
        anyhow::bail!("closed before hello")
    })
    .await??;
    let AgentMsg::Hello(hello) = hello else { anyhow::bail!("first frame was not Hello") };
    if hello.proto != PROTO_VERSION {
        let msg = format!("server speaks protocol {PROTO_VERSION}, agent speaks {}", hello.proto);
        send(&mut sink, &ServerMsg::Error { code: ErrorCode::ProtoMismatch, msg }).await?;
        return Ok(());
    }
    let agent_version = hello.agent_version.chars().take(64).collect::<String>();
    let Some(node) = st.hub.node(node_id) else { return Ok(()) };
    let acked = models::ssh_max_seq(&st.mon().pool, node_id).await?;
    send(
        &mut sink,
        &ServerMsg::Welcome(Welcome {
            node_uuid: node.uuid.clone(),
            server_time: crate::db::now(),
            ssh_acked_seq: acked,
        }),
    )
    .await?;
    send(&mut sink, &ServerMsg::PingTasks(st.ping_tasks_for(node_id))).await?;
    // Older agents ignore this; newer ones answer with their own feature list.
    send(&mut sink, &ServerMsg::Features(vec![FEATURE_UPGRADE.into()])).await?;

    let (tx, mut rx) = mpsc::channel::<ServerMsg>(64);
    let (conn_id, old) = st.hub.attach(node_id, tx);
    if let Some(old) = old {
        let _ = old.try_send(ServerMsg::Error { code: ErrorCode::Replaced, msg: "new connection".into() });
    }
    let _ = st.alerts.try_send(AlertEvent::Online(node_id));
    tracing::info!(node = %node.name, %ip, version = %agent_version, "agent connected");

    let result = async {
        loop {
            tokio::select! {
                msg = tokio::time::timeout(READ_TIMEOUT, stream.next()) => {
                    let msg = match msg {
                        Err(_) => anyhow::bail!("read timeout"),
                        Ok(None) => return Ok(()),
                        Ok(Some(m)) => m?,
                    };
                    match msg {
                        Message::Binary(b) => match vespera_proto::decode::<AgentMsg>(&b) {
                            Ok(msg) => handle(&st, node_id, &ip, &agent_version, msg, &mut sink).await?,
                            // A newer agent may send frames this panel does not know; skip them.
                            Err(e) => tracing::debug!(node_id, "undecodable agent frame: {e}"),
                        },
                        Message::Close(_) => return Ok(()),
                        _ => {}
                    }
                }
                out = rx.recv() => {
                    // `None`: we were replaced or the node was deleted.
                    let Some(out) = out else { return Ok(()) };
                    let stop = matches!(out, ServerMsg::Error { .. });
                    send(&mut sink, &out).await?;
                    if stop {
                        let _ = sink.close().await;
                        return Ok(());
                    }
                }
            }
        }
    }
    .await;

    if st.hub.detach(node_id, conn_id) {
        tracing::info!(node = %node.name, "agent disconnected");
        let _ = st.alerts.try_send(AlertEvent::Offline(node_id));
    }
    result
}

async fn handle(
    st: &St,
    node_id: i64,
    ip: &str,
    agent_version: &str,
    msg: AgentMsg,
    sink: &mut futures_util::stream::SplitSink<WebSocket, Message>,
) -> anyhow::Result<()> {
    match msg {
        AgentMsg::Report(r) => st.hub.ingest(node_id, r),
        AgentMsg::BasicInfo(mut info) => {
            // Fall back to the connection address when the agent could not detect one.
            if info.ipv4.is_none() && info.ipv6.is_none() {
                match ip.parse::<std::net::IpAddr>() {
                    Ok(std::net::IpAddr::V4(_)) => info.ipv4 = Some(ip.to_string()),
                    Ok(std::net::IpAddr::V6(_)) => info.ipv6 = Some(ip.to_string()),
                    Err(_) => {}
                }
            }
            if let Some(node) = st.hub.update_info(node_id, &info, agent_version) {
                st.hub.set_region(node_id, st.geoip.node_region(&node));
                models::node_update_info(&st.meta.pool, node_id, &info, agent_version).await?;
            }
        }
        AgentMsg::PingResults(v) => {
            let known: Vec<i64> = st.ping_tasks.read().iter().map(|t| t.id).collect();
            let v: Vec<_> = v.into_iter().filter(|p| known.contains(&p.task_id)).collect();
            if !v.is_empty() {
                st.writer.send(WriteOp::Pings(node_id, v));
            }
        }
        AgentMsg::SshEvents(events) => {
            let Some(up_to) = events.iter().map(|e| e.seq).max() else { return Ok(()) };
            // While the monitoring store is being migrated, leave the events
            // unacknowledged: the agent re-sends them later.
            let Some(_access) = st.mon_db.try_write_access() else { return Ok(()) };
            let fresh = models::ssh_insert(&st.mon().pool, node_id, &events).await?;
            send(sink, &ServerMsg::SshAck { up_to_seq: up_to }).await?;
            for e in fresh {
                let _ = st.alerts.try_send(AlertEvent::SshLogin(node_id, e));
            }
        }
        AgentMsg::SshFailSummary(s) => {
            if let Some(_access) = st.mon_db.try_write_access() {
                models::ssh_fail_insert(&st.mon().pool, node_id, &s).await?;
            }
            let _ = st.alerts.try_send(AlertEvent::SshFail(node_id, s));
        }
        AgentMsg::Features(features) => {
            let upgradable = features.iter().any(|f| f == FEATURE_UPGRADE);
            st.hub.set_features(node_id, features);
            if upgradable && st.settings().agent_auto_update {
                let _ = crate::agent_release::order(st, node_id, true);
            }
        }
        AgentMsg::UpgradeResult(r) => {
            let name = st.hub.node(node_id).map(|n| n.name).unwrap_or_default();
            tracing::info!(node = %name, version = %r.version, ok = r.ok, "agent upgrade result: {}", r.message);
            models::audit(
                &st.meta.pool,
                if r.ok { "agent_upgraded" } else { "agent_upgrade_failed" },
                &format!("{name} -> {}: {}", r.version, r.message),
                ip,
            )
            .await;
            st.hub.set_upgrade(
                node_id,
                UpgradeStatus { version: r.version, ok: Some(r.ok), message: r.message, at: crate::db::now() },
            );
        }
        AgentMsg::Hello(_) => {}
    }
    Ok(())
}

/// Every 15s persist minute rows / traffic, and every minute recompute cycle traffic.
pub fn spawn_flusher(st: St) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        let mut n: u64 = 0;
        loop {
            tick.tick().await;
            let (rows, deltas, bases) = st.hub.take_flush();
            if !rows.is_empty() {
                st.writer.send(WriteOp::Metrics(rows));
            }
            if !deltas.is_empty() {
                st.writer.send(WriteOp::Traffic(deltas));
            }
            if !bases.is_empty() {
                st.writer.send(WriteOp::Baselines(bases));
            }
            if n.is_multiple_of(4) {
                st.writer.barrier().await;
                if let Err(e) = refresh_cycles(&st).await {
                    tracing::warn!("cycle traffic refresh failed: {e:#}");
                }
            }
            n += 1;
        }
    });
}

async fn refresh_cycles(st: &St) -> anyhow::Result<()> {
    let by_day: Vec<(i64, i64)> = st.hub.with(|m| m.iter().map(|(id, l)| (*id, l.node.traffic_reset_day)).collect());
    let mut starts: Vec<i64> = by_day.iter().map(|(_, d)| traffic::cycle_start_now(*d)).collect();
    starts.sort_unstable();
    starts.dedup();
    let mut sums = std::collections::HashMap::new();
    for start in starts {
        sums.insert(start, models::traffic_since(&st.mon().pool, start).await?);
    }
    for (id, day) in by_day {
        let start = traffic::cycle_start_now(day);
        let (rx, tx) = sums.get(&start).and_then(|m| m.get(&id)).copied().unwrap_or((0, 0));
        st.hub.set_cycle(id, rx, tx);
    }
    Ok(())
}

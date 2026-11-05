//! One-off latency tests. Results stream back as server-sent events, each as soon as
//! its agent answers, so a silent node does not hold up the others.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream::{self, FuturesUnordered, Stream, StreamExt};
use serde::{Deserialize, Serialize};
use vespera_proto::PingKind;

use super::admin::validate_ping_target;
use super::public::{node_for, viewer};
use crate::auth::{self, AdminUser, ClientIp};
use crate::db::models;
use crate::error::{ApiError, ApiResult};
use crate::ping_gate::{Claim, Outcome, Replay, Row};
use crate::state::St;

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Update {
    /// The lines to expect, in display order.
    Plan {
        rows: Vec<Row>,
    },
    Result(Outcome),
}

/// One measurement to make.
struct Probe {
    id: i64,
    name: String,
    node_id: i64,
    kind: PingKind,
    target: String,
    /// Known without asking the agent.
    settled: Option<&'static str>,
}

impl Probe {
    async fn run(self, st: St) -> Outcome {
        let (status, rtt_ms) = match self.settled {
            Some(status) => (status, None),
            None => match st.probe(self.node_id, self.kind, &self.target).await {
                Some(Some(us)) => ("ok", Some((us as f64 / 10.0).round() / 100.0)),
                Some(None) => ("failed", None),
                None => ("timeout", None),
            },
        };
        Outcome { id: self.id, status, rtt_ms }
    }
}

/// Why a node cannot be asked, if it cannot.
fn unavailable(online: bool, probes: bool) -> Option<&'static str> {
    if !online {
        Some("offline")
    } else if !probes {
        Some("unsupported")
    } else {
        None
    }
}

fn sse(updates: impl Stream<Item = Update> + Send + 'static) -> Response {
    let events =
        updates.map(|u| Ok::<_, Infallible>(Event::default().data(serde_json::to_string(&u).unwrap_or_default())));
    let mut res = Sse::new(events).into_response();
    // nginx would otherwise hold the events back until the stream ends.
    res.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    res
}

/// Measure, sending each result as it comes in. With `remember`, the finished
/// test is kept for that node's cooldown.
fn measure(st: St, probes: Vec<Probe>, remember: Option<i64>) -> Response {
    let rows: Vec<Row> = probes.iter().map(|p| Row { id: p.id, name: p.name.clone() }).collect();
    let total = probes.len();
    let plan = Update::Plan { rows: rows.clone() };
    let pending: FuturesUnordered<_> = probes.into_iter().map(|p| p.run(st.clone())).collect();
    let mut results = Vec::with_capacity(total);
    let updates = pending.map(move |outcome| {
        results.push(outcome.clone());
        if let Some(node_id) = remember.filter(|_| results.len() == total) {
            st.ping_gate.finish(node_id, Replay { rows: rows.clone(), results: results.clone() });
        }
        Update::Result(outcome)
    });
    sse(stream::once(async move { plan }).chain(updates))
}

fn replay(r: Arc<Replay>) -> Response {
    let plan = Update::Plan { rows: r.rows.clone() };
    let results = r.results.iter().cloned().map(Update::Result).collect::<Vec<_>>();
    sse(stream::iter(std::iter::once(plan).chain(results)))
}

#[derive(Deserialize)]
pub struct PingTestReq {
    kind: String,
    target: String,
    #[serde(default)]
    all_nodes: bool,
    #[serde(default)]
    node_ids: Vec<i64>,
}

/// Measure a target once from the selected nodes, before saving a task.
pub async fn target(State(st): State<St>, _u: AdminUser, Json(req): Json<PingTestReq>) -> ApiResult<Response> {
    let target = req.target.trim().to_string();
    if target.is_empty() {
        return Err(ApiError::bad_request("target is required"));
    }
    let kind = validate_ping_target(&req.kind, &target)?;
    let mut nodes: Vec<(i64, i64, String, bool, bool)> = st.hub.with(|m| {
        m.iter()
            .filter(|(id, _)| models::node_selected(req.all_nodes, &req.node_ids, **id))
            .map(|(id, l)| {
                let probes = l.features.iter().any(|f| f == vespera_proto::FEATURE_PROBE);
                (*id, l.node.weight, l.node.name.clone(), l.online, probes)
            })
            .collect()
    });
    nodes.sort_by(|a, b| (a.1, &a.2).cmp(&(b.1, &b.2)));
    let probes = nodes
        .into_iter()
        .map(|(node_id, _, name, online, probes)| Probe {
            id: node_id,
            name,
            node_id,
            kind,
            target: target.clone(),
            settled: unavailable(online, probes),
        })
        .collect();
    Ok(measure(st, probes, None))
}

/// Run every latency task of a node once, for the button on its card. Only task
/// names go out: targets stay private.
pub async fn node(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    Path(uuid): Path<String>,
) -> ApiResult<Response> {
    if !auth::same_origin(&Method::POST, &headers) {
        return Err(ApiError::forbidden("cross-origin request rejected"));
    }
    let v = viewer(&st, &headers, &ip).await?;
    if !v.admin && !st.settings().card_ping_test_public {
        return Err(ApiError::forbidden("latency tests are for admins on this panel"));
    }
    let node = node_for(&st, &v, &uuid)?;
    let (online, probes) = st.hub.with(|m| {
        m.get(&node.id)
            .map_or((false, false), |l| (l.online, l.features.iter().any(|f| f == vespera_proto::FEATURE_PROBE)))
    });
    let settled = unavailable(online, probes);
    let tasks: Vec<Probe> = st
        .ping_tasks
        .read()
        .iter()
        .filter(|t| t.applies_to(node.id))
        .filter_map(|t| {
            Some(Probe {
                id: t.id,
                name: t.name.clone(),
                node_id: node.id,
                kind: PingKind::parse(&t.kind)?,
                target: t.target.clone(),
                settled,
            })
        })
        .collect();
    if v.admin || tasks.is_empty() {
        return Ok(measure(st, tasks, None));
    }
    match st.ping_gate.claim(node.id, &ip, Instant::now()) {
        Claim::Run => Ok(measure(st.clone(), tasks, Some(node.id))),
        Claim::Replay(r) => Ok(replay(r)),
        Claim::Refused => {
            Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too many latency tests, try again shortly"))
        }
    }
}

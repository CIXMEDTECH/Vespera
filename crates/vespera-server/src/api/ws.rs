//! Browser realtime feed: one full snapshot with recent samples on connect, then the shared
//! per-second delta frames from the hub.

use std::time::Duration;

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::broadcast::error::RecvError;

use crate::auth::{ClientIp, session_user};
use crate::db::models;
use crate::state::St;

/// How often an admin feed checks that its session still exists.
const SESSION_CHECK: Duration = Duration::from_secs(30);

pub async fn browser_ws(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    ws: WebSocketUpgrade,
) -> Response {
    let session = session_user(&st, &headers, &ip).await.map(|u| u.token_hash);
    if st.settings().private_site && session.is_none() && !crate::share::allowed(&st, &headers) {
        return axum::http::StatusCode::UNAUTHORIZED.into_response();
    }
    ws.max_message_size(64 << 10).on_upgrade(move |socket| run(st, socket, session))
}

/// `session` is the admin session behind the feed; guests have none.
async fn run(st: St, socket: WebSocket, session: Option<String>) {
    let (mut sink, mut stream) = socket.split();
    let mut rx = st.hub.frames.subscribe();
    let admin = session.is_some();
    let pick = |f: &crate::hub::Frame| if admin { f.admin.clone() } else { f.public.clone() };
    let mut check = tokio::time::interval(SESSION_CHECK);

    if sink.send(Message::Text(pick(&st.hub.first_frame()))).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            frame = rx.recv() => {
                let text = match frame {
                    Ok(f) => pick(&f),
                    // Fell behind: resync with a full snapshot.
                    Err(RecvError::Lagged(_)) => pick(&st.hub.full_frame()),
                    Err(RecvError::Closed) => return,
                };
                if sink.send(Message::Text(text)).await.is_err() {
                    return;
                }
            }
            // A signed out or revoked session must stop receiving admin data.
            _ = check.tick(), if admin => {
                let hash = session.as_deref().unwrap_or_default();
                if matches!(models::session_get(&st.meta.pool, hash).await, Ok(None)) {
                    return;
                }
            }
            msg = stream.next() => match msg {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                _ => {}
            }
        }
    }
}

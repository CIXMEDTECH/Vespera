//! Browser realtime feed: one full snapshot on connect, then the shared
//! per-second delta frames from the hub.

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::broadcast::error::RecvError;

use crate::auth::{ClientIp, session_user};
use crate::state::St;

pub async fn browser_ws(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    ws: WebSocketUpgrade,
) -> Response {
    let admin = session_user(&st, &headers, &ip).await.is_some();
    if st.settings().private_site && !admin && !crate::share::granted(&headers) {
        return axum::http::StatusCode::UNAUTHORIZED.into_response();
    }
    ws.max_message_size(64 << 10).on_upgrade(move |socket| run(st, socket, admin))
}

async fn run(st: St, socket: WebSocket, admin: bool) {
    let (mut sink, mut stream) = socket.split();
    let mut rx = st.hub.frames.subscribe();
    let pick = |f: &crate::hub::Frame| if admin { f.admin.clone() } else { f.public.clone() };

    if sink.send(Message::Text(pick(&st.hub.full_frame()))).await.is_err() {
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
            msg = stream.next() => match msg {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                _ => {}
            }
        }
    }
}

use crate::files::SharedFile;
use crate::state::{AppState, PeerTx, PinCheckResult, PresenterSummary};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::IntoResponse;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::mpsc;

const MAX_WS_PAYLOAD_BYTES: usize = 64 * 1024;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    JoinReceiver {
        #[serde(default)]
        pin: Option<String>,
    },
    JoinPresenter {
        pin: String,
        name: String,
        #[serde(default)]
        has_audio: bool,
    },
    Offer {
        target_id: String,
        sdp: String,
    },
    Answer {
        target_id: String,
        sdp: String,
    },
    IceCandidate {
        target_id: String,
        candidate: serde_json::Value,
    },
    StopShare,
    KickPresenter,
    Ping,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    WelcomeReceiver {
        peer_id: String,
        pin: Option<String>,
        locked: bool,
        is_local: bool,
        active_presenter: Option<PresenterSummary>,
    },
    WelcomePresenter {
        peer_id: String,
        receivers: Vec<String>,
    },
    AuthError {
        message: String,
    },
    ReceiverJoined {
        receiver_id: String,
    },
    ReceiverLeft {
        receiver_id: String,
    },
    PresenterJoined {
        presenter_id: String,
        name: String,
        has_audio: bool,
    },
    PresenterLeft {
        presenter_id: String,
    },
    Replaced {
        by_name: String,
    },
    Kicked {
        reason: String,
    },
    PinUpdated {
        pin: String,
    },
    RoomLockUpdated {
        locked: bool,
    },
    Offer {
        from_id: String,
        sdp: String,
    },
    Answer {
        from_id: String,
        sdp: String,
    },
    IceCandidate {
        from_id: String,
        candidate: serde_json::Value,
    },
    FileReceived {
        file: SharedFile,
    },
    FileRemoved {
        file_id: String,
    },
    Pong,
}

#[derive(Debug, Clone)]
enum PeerRole {
    Unassigned,
    Receiver(String),
    Presenter(String),
}

struct WsSlotGuard {
    state: Arc<AppState>,
}

impl Drop for WsSlotGuard {
    fn drop(&mut self) {
        self.state.release_ws_slot();
    }
}

fn send_msg(tx: &PeerTx, msg: &ServerMsg) {
    if let Ok(json) = serde_json::to_string(msg) {
        let _ = tx.send(json);
    }
}

pub async fn ws_handler(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if !crate::web::verify_same_origin(&headers, &uri) {
        let origin = headers
            .get(axum::http::header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("<none>");
        let host = crate::web::request_host(&headers, &uri).unwrap_or("<none>");
        tracing::warn!(
            "Blocked WebSocket due to origin mismatch from {} (origin={}, host={})",
            addr.ip(),
            origin,
            host
        );
        return (StatusCode::FORBIDDEN, "Origin tidak diizinkan.").into_response();
    }

    if !state.try_acquire_ws_slot() {
        tracing::warn!("Rejected WebSocket from {}: connection limit reached", addr.ip());
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Batas koneksi WebSocket aktif tercapai.",
        )
            .into_response();
    }

    let guard = WsSlotGuard {
        state: state.clone(),
    };

    ws.max_message_size(MAX_WS_PAYLOAD_BYTES)
        .max_frame_size(MAX_WS_PAYLOAD_BYTES)
        .on_upgrade(move |socket| handle_socket(socket, state, addr, guard))
        .into_response()
}

async fn handle_socket(
    socket: WebSocket,
    state: Arc<AppState>,
    addr: SocketAddr,
    _slot_guard: WsSlotGuard,
) {
    let (mut ws_sink, mut ws_stream) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();

    let writer_task = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if ws_sink.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    let mut role = PeerRole::Unassigned;
    let is_local = addr.ip().is_loopback();

    while let Some(frame) = ws_stream.next().await {
        let Ok(msg) = frame else {
            break;
        };

        match msg {
            Message::Text(text) => {
                if text.len() > MAX_WS_PAYLOAD_BYTES {
                    tracing::warn!("Dropping oversized WS message from {}", addr.ip());
                    break;
                }

                let Ok(parsed) = serde_json::from_str::<ClientMsg>(text.as_str()) else {
                    tracing::debug!("Ignoring malformed signaling message: {}", text.as_str());
                    continue;
                };

                match parsed {
                    ClientMsg::Ping => {
                        send_msg(&tx, &ServerMsg::Pong);
                    }
                    ClientMsg::JoinReceiver { pin } => {
                        if !is_local {
                            if !state.allow_remote_receivers {
                                tracing::warn!(
                                    "Blocked remote receiver attempt from {} (allow_remote_receivers=false)",
                                    addr.ip()
                                );
                                send_msg(
                                    &tx,
                                    &ServerMsg::AuthError {
                                        message: "Mode Layar Penerima hanya diizinkan dari PC Command Center lokal."
                                            .to_string(),
                                    },
                                );
                                continue;
                            }

                            match state
                                .check_pin_for_ip(addr.ip(), pin.as_deref().unwrap_or(""))
                                .await
                            {
                                PinCheckResult::Ok => {}
                                PinCheckResult::Invalid => {
                                    send_msg(
                                        &tx,
                                        &ServerMsg::AuthError {
                                            message: "PIN diperlukan untuk membuka Layar Penerima dari jaringan."
                                                .to_string(),
                                        },
                                    );
                                    continue;
                                }
                                PinCheckResult::LockedOut(secs) => {
                                    send_msg(
                                        &tx,
                                        &ServerMsg::AuthError {
                                            message: format!(
                                                "Terlalu banyak percobaan PIN salah. Coba lagi dalam {secs} detik."
                                            ),
                                        },
                                    );
                                    continue;
                                }
                            }
                        }

                        cleanup_role(&state, &mut role).await;
                        let peer_id = AppState::generate_peer_id("rx");
                        let (pin_opt, locked, active_presenter) =
                            state.register_receiver(peer_id.clone(), tx.clone(), is_local).await;
                        role = PeerRole::Receiver(peer_id.clone());
                        send_msg(
                            &tx,
                            &ServerMsg::WelcomeReceiver {
                                peer_id,
                                pin: pin_opt,
                                locked,
                                is_local,
                                active_presenter,
                            },
                        );
                    }
                    ClientMsg::JoinPresenter {
                        pin,
                        name,
                        has_audio,
                    } => {
                        if state.is_locked().await {
                            send_msg(
                                &tx,
                                &ServerMsg::AuthError {
                                    message: "Sesi sedang dikunci oleh operator Command Center."
                                        .to_string(),
                                },
                            );
                            continue;
                        }

                        match state.check_pin_for_ip(addr.ip(), &pin).await {
                            PinCheckResult::Ok => {}
                            PinCheckResult::Invalid => {
                                tracing::warn!("Rejected presenter join from {} due to invalid PIN", addr.ip());
                                send_msg(
                                    &tx,
                                    &ServerMsg::AuthError {
                                        message: "PIN salah. Periksa PIN 6 digit pada layar penerima."
                                            .to_string(),
                                    },
                                );
                                continue;
                            }
                            PinCheckResult::LockedOut(secs) => {
                                tracing::warn!(
                                    "Rejected presenter join from {} due to PIN lockout ({}s)",
                                    addr.ip(),
                                    secs
                                );
                                send_msg(
                                    &tx,
                                    &ServerMsg::AuthError {
                                        message: format!(
                                            "Terlalu banyak percobaan PIN salah. Coba lagi dalam {secs} detik."
                                        ),
                                    },
                                );
                                continue;
                            }
                        }

                        cleanup_role(&state, &mut role).await;
                        let peer_id = AppState::generate_peer_id("tx");
                        let receivers = state
                            .register_presenter(peer_id.clone(), name, has_audio, tx.clone())
                            .await;
                        role = PeerRole::Presenter(peer_id.clone());
                        send_msg(
                            &tx,
                            &ServerMsg::WelcomePresenter { peer_id, receivers },
                        );
                    }
                    ClientMsg::Offer { target_id, sdp } => {
                        if let PeerRole::Presenter(ref from_id) = role {
                            if state.is_receiver(&target_id).await {
                                if let Ok(payload) = serde_json::to_string(&ServerMsg::Offer {
                                    from_id: from_id.clone(),
                                    sdp,
                                }) {
                                    state.forward_to_peer(&target_id, payload).await;
                                }
                            }
                        }
                    }
                    ClientMsg::Answer { target_id, sdp } => {
                        if let PeerRole::Receiver(ref from_id) = role {
                            if state.is_active_presenter(&target_id).await {
                                if let Ok(payload) = serde_json::to_string(&ServerMsg::Answer {
                                    from_id: from_id.clone(),
                                    sdp,
                                }) {
                                    state.forward_to_peer(&target_id, payload).await;
                                }
                            }
                        }
                    }
                    ClientMsg::IceCandidate {
                        target_id,
                        candidate,
                    } => match &role {
                        PeerRole::Presenter(from_id) => {
                            if state.is_receiver(&target_id).await {
                                if let Ok(payload) =
                                    serde_json::to_string(&ServerMsg::IceCandidate {
                                        from_id: from_id.clone(),
                                        candidate,
                                    })
                                {
                                    state.forward_to_peer(&target_id, payload).await;
                                }
                            }
                        }
                        PeerRole::Receiver(from_id) => {
                            if state.is_active_presenter(&target_id).await {
                                if let Ok(payload) =
                                    serde_json::to_string(&ServerMsg::IceCandidate {
                                        from_id: from_id.clone(),
                                        candidate,
                                    })
                                {
                                    state.forward_to_peer(&target_id, payload).await;
                                }
                            }
                        }
                        PeerRole::Unassigned => {}
                    },
                    ClientMsg::StopShare => {
                        if let PeerRole::Presenter(ref id) = role {
                            let id = id.clone();
                            state.remove_presenter(&id).await;
                            role = PeerRole::Unassigned;
                        }
                    }
                    ClientMsg::KickPresenter => {
                        if let PeerRole::Receiver(ref id) = role {
                            if state.is_local_receiver(id).await {
                                state.kick_presenter().await;
                            }
                        }
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    cleanup_role(&state, &mut role).await;
    writer_task.abort();
}

async fn cleanup_role(state: &AppState, role: &mut PeerRole) {
    let previous = std::mem::replace(role, PeerRole::Unassigned);
    match previous {
        PeerRole::Unassigned => {}
        PeerRole::Receiver(id) => state.remove_receiver(&id).await,
        PeerRole::Presenter(id) => state.remove_presenter(&id).await,
    }
}

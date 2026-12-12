use crate::files::SharedFile;
use crate::state::{AppState, PeerTx, PinCheckResult, PinRole, PresenterSummary, PEER_TX_CAPACITY};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::IntoResponse;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

const MAX_WS_PAYLOAD_BYTES: usize = 64 * 1024;
const UNAUTH_WS_TIMEOUT: Duration = Duration::from_secs(15);
const WS_RATE_WINDOW: Duration = Duration::from_secs(10);
const MAX_WS_MSGS_PER_WINDOW: u32 = 200;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    JoinReceiver {
        #[serde(default)]
        pin: Option<String>,
        #[serde(default)]
        local_token: Option<String>,
    },
    JoinController {
        local_token: String,
    },
    JoinPresenter {
        pin: String,
        name: String,
        #[serde(default)]
        has_audio: bool,
    },
    SelectPresenter {
        presenter_id: Option<String>,
    },
    ThumbnailUpdate {
        data_url: String,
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
    KickPresenter {
        #[serde(default)]
        presenter_id: Option<String>,
    },
    Ping,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    WelcomeReceiver {
        peer_id: String,
        pin: Option<String>,
        locked: bool,
        require_approval: bool,
        is_local: bool,
        allow_remote_receivers: bool,
        remote_viewer_count: usize,
        presenters: Vec<PresenterSummary>,
        active_presenter_id: Option<String>,
    },
    WelcomeController {
        peer_id: String,
        pin: String,
        viewer_pin: String,
        locked: bool,
        require_approval: bool,
        allow_remote_receivers: bool,
        remote_viewer_count: usize,
        presenters: Vec<PresenterSummary>,
        active_presenter_id: Option<String>,
    },
    WelcomePresenter {
        peer_id: String,
        active: bool,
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
    PresentersUpdated {
        presenters: Vec<PresenterSummary>,
        active_presenter_id: Option<String>,
    },
    PresenterThumbnail {
        presenter_id: String,
        thumbnail: String,
    },
    StreamActivate {
        receivers: Vec<String>,
    },
    StreamDeactivate,
    PresenterLeft {
        presenter_id: String,
    },
    Kicked {
        reason: String,
    },
    PinUpdated {
        pin: String,
        viewer_pin: Option<String>,
    },
    RoomLockUpdated {
        locked: bool,
    },
    ModerationUpdated {
        require_approval: bool,
    },
    RemoteViewersUpdated {
        allowed: bool,
        count: usize,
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
    Controller(String),
    Presenter(String),
}

struct WsSlotGuard {
    state: Arc<AppState>,
    ip: IpAddr,
}

impl Drop for WsSlotGuard {
    fn drop(&mut self) {
        self.state.release_ws_slot(self.ip);
    }
}

fn send_msg(tx: &PeerTx, msg: &ServerMsg) {
    if let Ok(json) = serde_json::to_string(msg) {
        let _ = tx.try_send(json);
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

    if !state.try_acquire_ws_slot(addr.ip()) {
        tracing::warn!(
            "Rejected WebSocket from {}: connection limit reached",
            addr.ip()
        );
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Batas koneksi WebSocket aktif tercapai.",
        )
            .into_response();
    }

    let guard = WsSlotGuard {
        state: state.clone(),
        ip: addr.ip(),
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
    let (tx, mut rx) = mpsc::channel::<String>(PEER_TX_CAPACITY);

    let writer_task = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if ws_sink.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    let mut role = PeerRole::Unassigned;
    let is_local = addr.ip().is_loopback();
    let unauth_deadline = tokio::time::Instant::now() + UNAUTH_WS_TIMEOUT;
    let mut rate_window_start = tokio::time::Instant::now();
    let mut rate_msg_count: u32 = 0;

    loop {
        let next_frame = if matches!(role, PeerRole::Unassigned) {
            match tokio::time::timeout_at(unauth_deadline, ws_stream.next()).await {
                Ok(frame) => frame,
                Err(_) => {
                    tracing::warn!(
                        "Closing unauthenticated idle WebSocket from {}",
                        addr.ip()
                    );
                    break;
                }
            }
        } else {
            ws_stream.next().await
        };

        let Some(Ok(msg)) = next_frame else {
            break;
        };

        match msg {
            Message::Text(text) => {
                if !is_local {
                    if rate_window_start.elapsed() >= WS_RATE_WINDOW {
                        rate_window_start = tokio::time::Instant::now();
                        rate_msg_count = 0;
                    }
                    rate_msg_count += 1;
                    if rate_msg_count > MAX_WS_MSGS_PER_WINDOW {
                        tracing::warn!(
                            "Closing WS from {} due to message rate limit",
                            addr.ip()
                        );
                        break;
                    }
                }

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
                    ClientMsg::JoinController { local_token } => {
                        if !is_local || !state.verify_local_token(&local_token) {
                            tracing::warn!(
                                "Blocked unauthorized controller WS attempt from {}",
                                addr.ip()
                            );
                            send_msg(
                                &tx,
                                &ServerMsg::AuthError {
                                    message: "Panel Operator hanya diizinkan dari PC Command Center lokal dengan token sah."
                                        .to_string(),
                                },
                            );
                            continue;
                        }

                        cleanup_role(&state, &mut role).await;
                        let peer_id = AppState::generate_peer_id("ctrl");
                        let welcome = state.register_controller(peer_id.clone(), tx.clone()).await;
                        role = PeerRole::Controller(peer_id.clone());
                        send_msg(
                            &tx,
                            &ServerMsg::WelcomeController {
                                peer_id,
                                pin: welcome.pin,
                                viewer_pin: welcome.viewer_pin,
                                locked: welcome.locked,
                                require_approval: welcome.require_approval,
                                allow_remote_receivers: welcome.allow_remote_receivers,
                                remote_viewer_count: welcome.remote_viewer_count,
                                presenters: welcome.presenters,
                                active_presenter_id: welcome.active_presenter_id,
                            },
                        );
                    }
                    ClientMsg::JoinReceiver { pin, local_token } => {
                        if is_local {
                            let tok = local_token.as_deref().unwrap_or("");
                            if !state.verify_local_token(tok) {
                                tracing::warn!(
                                    "Blocked local receiver WS join missing valid local_token from {}",
                                    addr.ip()
                                );
                                send_msg(
                                    &tx,
                                    &ServerMsg::AuthError {
                                        message: "Token sesi lokal tidak valid. Muat ulang halaman."
                                            .to_string(),
                                    },
                                );
                                continue;
                            }
                        } else {
                            if !state.allow_remote_receivers().await {
                                tracing::warn!(
                                    "Blocked remote receiver attempt from {} (allow_remote_receivers=false)",
                                    addr.ip()
                                );
                                send_msg(
                                    &tx,
                                    &ServerMsg::AuthError {
                                        message: "Mode Penonton LAN sedang dimatikan oleh operator Command Center."
                                            .to_string(),
                                    },
                                );
                                continue;
                            }

                            match state
                                .check_pin_for_role(
                                    addr.ip(),
                                    pin.as_deref().unwrap_or(""),
                                    PinRole::Viewer,
                                )
                                .await
                            {
                                PinCheckResult::Ok => {}
                                PinCheckResult::Invalid => {
                                    send_msg(
                                        &tx,
                                        &ServerMsg::AuthError {
                                            message: "PIN salah. Minta PIN Penonton 6 digit dari operator Command Center."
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
                        match state.register_receiver(peer_id.clone(), tx.clone(), is_local).await {
                            Ok(welcome) => {
                                role = PeerRole::Receiver(peer_id.clone());
                                send_msg(
                                    &tx,
                                    &ServerMsg::WelcomeReceiver {
                                        peer_id,
                                        pin: welcome.pin,
                                        locked: welcome.locked,
                                        require_approval: welcome.require_approval,
                                        is_local,
                                        allow_remote_receivers: welcome.allow_remote_receivers,
                                        remote_viewer_count: welcome.remote_viewer_count,
                                        presenters: welcome.presenters,
                                        active_presenter_id: welcome.active_presenter_id,
                                    },
                                );
                            }
                            Err(message) => {
                                send_msg(&tx, &ServerMsg::AuthError { message });
                            }
                        }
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

                        match state.check_pin_for_role(addr.ip(), &pin, PinRole::Presenter).await {
                            PinCheckResult::Ok => {}
                            PinCheckResult::Invalid => {
                                tracing::warn!(
                                    "Rejected presenter join from {} due to invalid PIN",
                                    addr.ip()
                                );
                                send_msg(
                                    &tx,
                                    &ServerMsg::AuthError {
                                        message: "PIN salah. Periksa PIN Presenter 6 digit pada layar utama."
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
                        match state
                            .register_presenter(
                                peer_id.clone(),
                                name,
                                has_audio,
                                addr.ip(),
                                tx.clone(),
                            )
                            .await
                        {
                            Ok((active, receivers)) => {
                                role = PeerRole::Presenter(peer_id.clone());
                                send_msg(
                                    &tx,
                                    &ServerMsg::WelcomePresenter {
                                        peer_id,
                                        active,
                                        receivers,
                                    },
                                );
                            }
                            Err(msg) => {
                                send_msg(&tx, &ServerMsg::AuthError { message: msg });
                            }
                        }
                    }
                    ClientMsg::SelectPresenter { presenter_id } => {
                        let allowed = match &role {
                            PeerRole::Controller(_) => true,
                            PeerRole::Receiver(id) => state.is_local_receiver(id).await,
                            _ => false,
                        };
                        if allowed {
                            state.select_presenter(presenter_id.as_deref()).await;
                        }
                    }
                    ClientMsg::ThumbnailUpdate { data_url } => {
                        if let PeerRole::Presenter(ref id) = role {
                            state.update_presenter_thumbnail(id, data_url).await;
                        }
                    }
                    ClientMsg::Offer { target_id, sdp } => {
                        if let PeerRole::Presenter(ref from_id) = role {
                            if state.is_active_presenter(from_id).await
                                && state.is_receiver(&target_id).await
                            {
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
                            if state.is_receiver(from_id).await
                                && state.is_active_presenter(&target_id).await
                            {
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
                            if state.is_active_presenter(from_id).await
                                && state.is_receiver(&target_id).await
                            {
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
                            if state.is_receiver(from_id).await
                                && state.is_active_presenter(&target_id).await
                            {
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
                        PeerRole::Controller(_) | PeerRole::Unassigned => {}
                    },
                    ClientMsg::StopShare => {
                        if let PeerRole::Presenter(ref id) = role {
                            let id = id.clone();
                            state.remove_presenter(&id).await;
                            role = PeerRole::Unassigned;
                        }
                    }
                    ClientMsg::KickPresenter { presenter_id } => {
                        let allowed = match &role {
                            PeerRole::Controller(_) => true,
                            PeerRole::Receiver(id) => state.is_local_receiver(id).await,
                            _ => false,
                        };
                        if allowed {
                            state.kick_presenter(presenter_id.as_deref()).await;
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
        PeerRole::Controller(id) => state.remove_controller(&id).await,
        PeerRole::Presenter(id) => state.remove_presenter(&id).await,
    }
}

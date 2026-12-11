use crate::state::{AppState, PeerTx, PresenterSummary};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::mpsc;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    JoinReceiver,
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
        pin: String,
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
    Pong,
}

#[derive(Debug, Clone)]
enum PeerRole {
    Unassigned,
    Receiver(String),
    Presenter(String),
}

fn send_msg(tx: &PeerTx, msg: &ServerMsg) {
    if let Ok(json) = serde_json::to_string(msg) {
        let _ = tx.send(json);
    }
}

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: Arc<AppState>) {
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

    while let Some(frame) = ws_stream.next().await {
        let Ok(msg) = frame else {
            break;
        };

        match msg {
            Message::Text(text) => {
                let Ok(parsed) = serde_json::from_str::<ClientMsg>(text.as_str()) else {
                    tracing::debug!("Ignoring malformed signaling message: {}", text.as_str());
                    continue;
                };

                match parsed {
                    ClientMsg::Ping => {
                        send_msg(&tx, &ServerMsg::Pong);
                    }
                    ClientMsg::JoinReceiver => {
                        cleanup_role(&state, &mut role).await;
                        let peer_id = AppState::generate_peer_id("rx");
                        let (pin, active_presenter) =
                            state.register_receiver(peer_id.clone(), tx.clone()).await;
                        role = PeerRole::Receiver(peer_id.clone());
                        send_msg(
                            &tx,
                            &ServerMsg::WelcomeReceiver {
                                peer_id,
                                pin,
                                active_presenter,
                            },
                        );
                    }
                    ClientMsg::JoinPresenter {
                        pin,
                        name,
                        has_audio,
                    } => {
                        if !state.verify_pin(&pin).await {
                            send_msg(
                                &tx,
                                &ServerMsg::AuthError {
                                    message: "PIN salah. Periksa PIN pada layar penerima."
                                        .to_string(),
                                },
                            );
                            continue;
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
                            if let Ok(payload) = serde_json::to_string(&ServerMsg::Offer {
                                from_id: from_id.clone(),
                                sdp,
                            }) {
                                state.forward_to_peer(&target_id, payload).await;
                            }
                        }
                    }
                    ClientMsg::Answer { target_id, sdp } => {
                        if let PeerRole::Receiver(ref from_id) = role {
                            if let Ok(payload) = serde_json::to_string(&ServerMsg::Answer {
                                from_id: from_id.clone(),
                                sdp,
                            }) {
                                state.forward_to_peer(&target_id, payload).await;
                            }
                        }
                    }
                    ClientMsg::IceCandidate {
                        target_id,
                        candidate,
                    } => {
                        let from_id = match &role {
                            PeerRole::Receiver(id) | PeerRole::Presenter(id) => Some(id.clone()),
                            PeerRole::Unassigned => None,
                        };
                        if let Some(from_id) = from_id {
                            if let Ok(payload) = serde_json::to_string(&ServerMsg::IceCandidate {
                                from_id,
                                candidate,
                            }) {
                                state.forward_to_peer(&target_id, payload).await;
                            }
                        }
                    }
                    ClientMsg::StopShare => {
                        if let PeerRole::Presenter(ref id) = role {
                            let id = id.clone();
                            state.remove_presenter(&id).await;
                            role = PeerRole::Unassigned;
                        }
                    }
                    ClientMsg::KickPresenter => {
                        if matches!(role, PeerRole::Receiver(_)) {
                            state.kick_presenter().await;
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

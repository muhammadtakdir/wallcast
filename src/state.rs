use crate::network::NetworkInterface;
use crate::signaling::ServerMsg;
use rand::Rng;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::{mpsc, RwLock};

pub type PeerTx = mpsc::UnboundedSender<String>;

static NEXT_PEER_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PresenterSummary {
    pub id: String,
    pub name: String,
    pub has_audio: bool,
}

#[derive(Debug)]
struct PresenterInfo {
    id: String,
    name: String,
    has_audio: bool,
    tx: PeerTx,
}

impl PresenterInfo {
    fn summary(&self) -> PresenterSummary {
        PresenterSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            has_audio: self.has_audio,
        }
    }
}

#[derive(Debug)]
struct RoomState {
    pin: String,
    receivers: HashMap<String, PeerTx>,
    presenter: Option<PresenterInfo>,
}

pub struct AppState {
    pub https_port: u16,
    pub http_port: u16,
    pub interfaces: Vec<NetworkInterface>,
    inner: RwLock<RoomState>,
}

impl AppState {
    pub fn new(
        https_port: u16,
        http_port: u16,
        interfaces: Vec<NetworkInterface>,
        initial_pin: Option<String>,
    ) -> Self {
        let pin = initial_pin
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(Self::generate_pin);

        Self {
            https_port,
            http_port,
            interfaces,
            inner: RwLock::new(RoomState {
                pin,
                receivers: HashMap::new(),
                presenter: None,
            }),
        }
    }

    pub fn generate_pin() -> String {
        let num: u16 = rand::thread_rng().gen_range(0..10_000);
        format!("{num:04}")
    }

    pub fn generate_peer_id(prefix: &str) -> String {
        let seq = NEXT_PEER_SEQ.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{seq}")
    }

    pub async fn current_pin(&self) -> String {
        self.inner.read().await.pin.clone()
    }

    pub async fn verify_pin(&self, candidate: &str) -> bool {
        let guard = self.inner.read().await;
        guard.pin == candidate.trim()
    }

    pub async fn rotate_pin(&self) -> String {
        let new_pin = Self::generate_pin();
        let receiver_txs: Vec<PeerTx> = {
            let mut guard = self.inner.write().await;
            guard.pin = new_pin.clone();
            guard.receivers.values().cloned().collect()
        };

        if let Ok(payload) = serde_json::to_string(&ServerMsg::PinUpdated {
            pin: new_pin.clone(),
        }) {
            for tx in receiver_txs {
                let _ = tx.send(payload.clone());
            }
        }

        new_pin
    }

    pub async fn register_receiver(
        &self,
        id: String,
        tx: PeerTx,
    ) -> (String, Option<PresenterSummary>) {
        let (pin, active_presenter, presenter_tx) = {
            let mut guard = self.inner.write().await;
            guard.receivers.insert(id.clone(), tx);
            let active = guard.presenter.as_ref().map(PresenterInfo::summary);
            let p_tx = guard.presenter.as_ref().map(|p| p.tx.clone());
            (guard.pin.clone(), active, p_tx)
        };

        if let Some(p_tx) = presenter_tx {
            if let Ok(payload) = serde_json::to_string(&ServerMsg::ReceiverJoined {
                receiver_id: id,
            }) {
                let _ = p_tx.send(payload);
            }
        }

        (pin, active_presenter)
    }

    pub async fn remove_receiver(&self, id: &str) {
        let presenter_tx = {
            let mut guard = self.inner.write().await;
            if guard.receivers.remove(id).is_none() {
                return;
            }
            guard.presenter.as_ref().map(|p| p.tx.clone())
        };

        if let Some(p_tx) = presenter_tx {
            if let Ok(payload) = serde_json::to_string(&ServerMsg::ReceiverLeft {
                receiver_id: id.to_string(),
            }) {
                let _ = p_tx.send(payload);
            }
        }
    }

    pub async fn register_presenter(
        &self,
        id: String,
        name: String,
        has_audio: bool,
        tx: PeerTx,
    ) -> Vec<String> {
        let clean_name = {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                "Peserta".to_string()
            } else {
                trimmed.chars().take(48).collect()
            }
        };

        let (old_presenter_tx, receiver_ids, receiver_txs) = {
            let mut guard = self.inner.write().await;
            let old_tx = guard.presenter.take().map(|p| p.tx);
            guard.presenter = Some(PresenterInfo {
                id: id.clone(),
                name: clean_name.clone(),
                has_audio,
                tx,
            });
            let ids: Vec<String> = guard.receivers.keys().cloned().collect();
            let txs: Vec<PeerTx> = guard.receivers.values().cloned().collect();
            (old_tx, ids, txs)
        };

        if let Some(old_tx) = old_presenter_tx {
            if let Ok(payload) = serde_json::to_string(&ServerMsg::Replaced {
                by_name: clean_name.clone(),
            }) {
                let _ = old_tx.send(payload);
            }
        }

        if let Ok(payload) = serde_json::to_string(&ServerMsg::PresenterJoined {
            presenter_id: id,
            name: clean_name,
            has_audio,
        }) {
            for r_tx in receiver_txs {
                let _ = r_tx.send(payload.clone());
            }
        }

        receiver_ids
    }

    pub async fn remove_presenter(&self, id: &str) {
        let receiver_txs = {
            let mut guard = self.inner.write().await;
            let matches = guard
                .presenter
                .as_ref()
                .is_some_and(|current| current.id == id);
            if !matches {
                return;
            }
            guard.presenter = None;
            guard.receivers.values().cloned().collect::<Vec<_>>()
        };

        if let Ok(payload) = serde_json::to_string(&ServerMsg::PresenterLeft {
            presenter_id: id.to_string(),
        }) {
            for r_tx in receiver_txs {
                let _ = r_tx.send(payload.clone());
            }
        }
    }

    pub async fn kick_presenter(&self) {
        let (kicked_presenter, receiver_txs) = {
            let mut guard = self.inner.write().await;
            let old = guard.presenter.take();
            let txs = guard.receivers.values().cloned().collect::<Vec<_>>();
            (old, txs)
        };

        let Some(presenter) = kicked_presenter else {
            return;
        };

        if let Ok(payload) = serde_json::to_string(&ServerMsg::Kicked {
            reason: "Presentasi dihentikan oleh operator layar penerima.".to_string(),
        }) {
            let _ = presenter.tx.send(payload);
        }

        if let Ok(payload) = serde_json::to_string(&ServerMsg::PresenterLeft {
            presenter_id: presenter.id,
        }) {
            for r_tx in receiver_txs {
                let _ = r_tx.send(payload.clone());
            }
        }
    }

    pub async fn forward_to_peer(&self, target_id: &str, payload: String) {
        let tx = {
            let guard = self.inner.read().await;
            if let Some(r_tx) = guard.receivers.get(target_id) {
                Some(r_tx.clone())
            } else if let Some(p) = &guard.presenter {
                if p.id == target_id {
                    Some(p.tx.clone())
                } else {
                    None
                }
            } else {
                None
            }
        };

        if let Some(peer_tx) = tx {
            let _ = peer_tx.send(payload);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pin_verification_and_rotation_broadcast() {
        let state = AppState::new(8443, 8080, vec![], Some("1234".to_string()));
        assert!(state.verify_pin("1234").await);
        assert!(state.verify_pin(" 1234 ").await);
        assert!(!state.verify_pin("9999").await);

        let (tx, mut rx) = mpsc::unbounded_channel();
        let (pin, active) = state.register_receiver("r-1".to_string(), tx).await;
        assert_eq!(pin, "1234");
        assert!(active.is_none());

        let rotated = state.rotate_pin().await;
        assert_eq!(rotated.len(), 4);
        assert!(rotated.chars().all(|c| c.is_ascii_digit()));
        assert!(state.verify_pin(&rotated).await);

        let msg = rx.recv().await.expect("pin update received");
        assert!(msg.contains("pin_updated"));
        assert!(msg.contains(&rotated));
    }

    #[tokio::test]
    async fn presenter_replacement_and_kick_flow() {
        let state = AppState::new(8443, 8080, vec![], Some("4321".to_string()));
        let (r_tx, mut r_rx) = mpsc::unbounded_channel();
        state.register_receiver("r-1".to_string(), r_tx).await;

        let (p1_tx, mut p1_rx) = mpsc::unbounded_channel();
        let receivers = state
            .register_presenter("p-1".to_string(), "Alice".to_string(), true, p1_tx)
            .await;
        assert_eq!(receivers, vec!["r-1".to_string()]);
        assert!(r_rx.recv().await.unwrap().contains("Alice"));

        // Second presenter replaces the first
        let (p2_tx, mut p2_rx) = mpsc::unbounded_channel();
        state
            .register_presenter("p-2".to_string(), "Bob".to_string(), false, p2_tx)
            .await;
        assert!(p1_rx.recv().await.unwrap().contains("replaced"));
        assert!(r_rx.recv().await.unwrap().contains("Bob"));

        // Removing stale p-1 must not evict p-2
        state.remove_presenter("p-1").await;
        assert!(r_rx.try_recv().is_err());

        // Kick p-2 notifies both p-2 and receiver
        state.kick_presenter().await;
        assert!(p2_rx.recv().await.unwrap().contains("kicked"));
        assert!(r_rx.recv().await.unwrap().contains("presenter_left"));
    }
}

use crate::files::SharedFile;
use crate::network::NetworkInterface;
use crate::signaling::ServerMsg;
use rand::Rng;
use serde::Serialize;
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, RwLock};

pub type PeerTx = mpsc::UnboundedSender<String>;

pub const MAX_WS_CONNECTIONS: usize = 32;
const MAX_PIN_FAILURES: u32 = 5;
const FAILURE_WINDOW: Duration = Duration::from_secs(300);
const LOCKOUT_DURATION: Duration = Duration::from_secs(300);
const MAX_TRACKED_IPS: usize = 1024;

static NEXT_PEER_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinCheckResult {
    Ok,
    Invalid,
    LockedOut(u64),
}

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

#[derive(Debug, Clone)]
struct ReceiverInfo {
    tx: PeerTx,
    is_local: bool,
}

#[derive(Debug, Clone)]
struct AuthFailureEntry {
    count: u32,
    window_start: Instant,
    locked_until: Option<Instant>,
}

#[derive(Debug)]
struct RoomState {
    pin: String,
    locked: bool,
    receivers: HashMap<String, ReceiverInfo>,
    presenter: Option<PresenterInfo>,
    files: Vec<SharedFile>,
    auth_failures: HashMap<IpAddr, AuthFailureEntry>,
}

pub struct AppState {
    pub https_port: u16,
    pub http_port: u16,
    pub interfaces: Vec<NetworkInterface>,
    pub upload_dir: PathBuf,
    pub local_token: String,
    pub allow_remote_receivers: bool,
    pub max_upload_bytes: u64,
    pub max_total_upload_bytes: u64,
    pub max_files_count: usize,
    active_ws_count: AtomicUsize,
    inner: RwLock<RoomState>,
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        https_port: u16,
        http_port: u16,
        interfaces: Vec<NetworkInterface>,
        initial_pin: Option<String>,
        upload_dir: PathBuf,
        allow_remote_receivers: bool,
        max_upload_bytes: u64,
        max_total_upload_bytes: u64,
        max_files_count: usize,
    ) -> Self {
        let pin = initial_pin
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(Self::generate_pin);

        Self {
            https_port,
            http_port,
            interfaces,
            upload_dir,
            local_token: Self::generate_local_token(),
            allow_remote_receivers,
            max_upload_bytes,
            max_total_upload_bytes,
            max_files_count,
            active_ws_count: AtomicUsize::new(0),
            inner: RwLock::new(RoomState {
                pin,
                locked: false,
                receivers: HashMap::new(),
                presenter: None,
                files: Vec::new(),
                auth_failures: HashMap::new(),
            }),
        }
    }

    pub fn generate_pin() -> String {
        let num: u32 = rand::thread_rng().gen_range(0..1_000_000);
        format!("{num:06}")
    }

    pub fn generate_local_token() -> String {
        let bytes: [u8; 16] = rand::thread_rng().gen();
        let mut hex = String::with_capacity(32);
        for b in bytes {
            hex.push_str(&format!("{b:02x}"));
        }
        hex
    }

    pub fn generate_peer_id(prefix: &str) -> String {
        let seq = NEXT_PEER_SEQ.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{seq}")
    }

    pub fn verify_local_token(&self, candidate: &str) -> bool {
        constant_time_eq(self.local_token.as_bytes(), candidate.trim().as_bytes())
    }

    pub fn try_acquire_ws_slot(&self) -> bool {
        let mut current = self.active_ws_count.load(Ordering::Acquire);
        loop {
            if current >= MAX_WS_CONNECTIONS {
                return false;
            }
            match self.active_ws_count.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(actual) => current = actual,
            }
        }
    }

    pub fn release_ws_slot(&self) {
        let _ = self
            .active_ws_count
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |c| c.checked_sub(1));
    }

    pub async fn current_pin(&self) -> String {
        self.inner.read().await.pin.clone()
    }

    #[cfg(test)]
    pub async fn verify_pin(&self, candidate: &str) -> bool {
        let guard = self.inner.read().await;
        constant_time_eq(guard.pin.as_bytes(), candidate.trim().as_bytes())
    }

    pub async fn check_pin_for_ip(&self, ip: IpAddr, candidate: &str) -> PinCheckResult {
        let mut guard = self.inner.write().await;
        let now = Instant::now();

        if !ip.is_loopback() {
            if let Some(entry) = guard.auth_failures.get(&ip) {
                if let Some(until) = entry.locked_until {
                    if until > now {
                        let secs = until.duration_since(now).as_secs().max(1);
                        return PinCheckResult::LockedOut(secs);
                    }
                }
            }
        }

        if constant_time_eq(guard.pin.as_bytes(), candidate.trim().as_bytes()) {
            guard.auth_failures.remove(&ip);
            return PinCheckResult::Ok;
        }

        if ip.is_loopback() {
            return PinCheckResult::Invalid;
        }

        if guard.auth_failures.len() > MAX_TRACKED_IPS / 2 {
            guard.auth_failures.retain(|_, v| {
                v.locked_until.is_some_and(|u| u > now)
                    || now.duration_since(v.window_start) <= FAILURE_WINDOW
            });
            if guard.auth_failures.len() >= MAX_TRACKED_IPS {
                guard.auth_failures.clear();
            }
        }

        let entry = guard
            .auth_failures
            .entry(ip)
            .or_insert_with(|| AuthFailureEntry {
                count: 0,
                window_start: now,
                locked_until: None,
            });

        if let Some(until) = entry.locked_until {
            if until <= now {
                entry.count = 0;
                entry.window_start = now;
                entry.locked_until = None;
            }
        } else if now.duration_since(entry.window_start) > FAILURE_WINDOW {
            entry.count = 0;
            entry.window_start = now;
        }

        entry.count += 1;
        if entry.count >= MAX_PIN_FAILURES {
            entry.locked_until = Some(now + LOCKOUT_DURATION);
            PinCheckResult::LockedOut(LOCKOUT_DURATION.as_secs())
        } else {
            PinCheckResult::Invalid
        }
    }

    pub async fn is_locked(&self) -> bool {
        self.inner.read().await.locked
    }

    pub async fn set_locked(&self, locked: bool) -> bool {
        let receiver_txs: Vec<PeerTx> = {
            let mut guard = self.inner.write().await;
            guard.locked = locked;
            guard.receivers.values().map(|r| r.tx.clone()).collect()
        };

        if let Ok(payload) = serde_json::to_string(&ServerMsg::RoomLockUpdated { locked }) {
            for tx in receiver_txs {
                let _ = tx.send(payload.clone());
            }
        }

        locked
    }

    pub async fn rotate_pin(&self) -> String {
        let new_pin = Self::generate_pin();
        let receiver_txs: Vec<PeerTx> = {
            let mut guard = self.inner.write().await;
            guard.pin = new_pin.clone();
            guard.auth_failures.clear();
            guard
                .receivers
                .values()
                .filter(|r| r.is_local)
                .map(|r| r.tx.clone())
                .collect()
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
        is_local: bool,
    ) -> (Option<String>, bool, Option<PresenterSummary>) {
        let (pin, locked, active_presenter, presenter_tx) = {
            let mut guard = self.inner.write().await;
            guard.receivers.insert(id.clone(), ReceiverInfo { tx, is_local });
            let active = guard.presenter.as_ref().map(PresenterInfo::summary);
            let p_tx = guard.presenter.as_ref().map(|p| p.tx.clone());
            let pin_opt = if is_local {
                Some(guard.pin.clone())
            } else {
                None
            };
            (pin_opt, guard.locked, active, p_tx)
        };

        if let Some(p_tx) = presenter_tx {
            if let Ok(payload) = serde_json::to_string(&ServerMsg::ReceiverJoined {
                receiver_id: id,
            }) {
                let _ = p_tx.send(payload);
            }
        }

        (pin, locked, active_presenter)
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

    pub async fn is_receiver(&self, id: &str) -> bool {
        self.inner.read().await.receivers.contains_key(id)
    }

    pub async fn is_local_receiver(&self, id: &str) -> bool {
        self.inner
            .read()
            .await
            .receivers
            .get(id)
            .is_some_and(|r| r.is_local)
    }

    pub async fn is_active_presenter(&self, id: &str) -> bool {
        self.inner
            .read()
            .await
            .presenter
            .as_ref()
            .is_some_and(|p| p.id == id)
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
            let txs: Vec<PeerTx> = guard.receivers.values().map(|r| r.tx.clone()).collect();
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
            guard
                .receivers
                .values()
                .map(|r| r.tx.clone())
                .collect::<Vec<_>>()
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
            let txs = guard
                .receivers
                .values()
                .map(|r| r.tx.clone())
                .collect::<Vec<_>>();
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
            if let Some(r_info) = guard.receivers.get(target_id) {
                Some(r_info.tx.clone())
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

    pub async fn list_files(&self) -> Vec<SharedFile> {
        self.inner.read().await.files.clone()
    }

    pub async fn upload_quota_check(&self, incoming_bytes: u64) -> Result<(), String> {
        let guard = self.inner.read().await;
        if guard.files.len() >= self.max_files_count {
            return Err(format!(
                "Batas maksimum {} file sesi tercapai. Hapus file lama di PC Command Center terlebih dahulu.",
                self.max_files_count
            ));
        }

        let current_total: u64 = guard.files.iter().map(|f| f.size).sum();
        if current_total.saturating_add(incoming_bytes) > self.max_total_upload_bytes {
            let limit_mb = self.max_total_upload_bytes / (1024 * 1024);
            return Err(format!(
                "Kuota penyimpanan total sesi ({limit_mb} MB) penuh. Hapus file lama di PC Command Center."
            ));
        }

        Ok(())
    }

    pub async fn add_file(&self, file: SharedFile) {
        let receiver_txs: Vec<PeerTx> = {
            let mut guard = self.inner.write().await;
            guard.files.insert(0, file.clone());
            guard.receivers.values().map(|r| r.tx.clone()).collect()
        };

        if let Ok(payload) = serde_json::to_string(&ServerMsg::FileReceived { file }) {
            for r_tx in receiver_txs {
                let _ = r_tx.send(payload.clone());
            }
        }
    }

    pub async fn get_file(&self, id: &str) -> Option<SharedFile> {
        self.inner
            .read()
            .await
            .files
            .iter()
            .find(|f| f.id == id)
            .cloned()
    }

    pub async fn remove_file(&self, id: &str) -> Option<SharedFile> {
        let (removed, receiver_txs) = {
            let mut guard = self.inner.write().await;
            let pos = guard.files.iter().position(|f| f.id == id)?;
            let item = guard.files.remove(pos);
            let txs: Vec<PeerTx> = guard.receivers.values().map(|r| r.tx.clone()).collect();
            (item, txs)
        };

        if let Ok(payload) = serde_json::to_string(&ServerMsg::FileRemoved {
            file_id: id.to_string(),
        }) {
            for r_tx in receiver_txs {
                let _ = r_tx.send(payload.clone());
            }
        }

        Some(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn test_state(pin: &str) -> AppState {
        AppState::new(
            8443,
            8080,
            vec![],
            Some(pin.to_string()),
            PathBuf::from("WallCast_Files_test"),
            false,
            100 * 1024 * 1024,
            500 * 1024 * 1024,
            50,
        )
    }

    #[tokio::test]
    async fn pin_verification_six_digits_and_rotation_broadcast() {
        let state = test_state("123456");
        assert!(state.verify_pin("123456").await);
        assert!(state.verify_pin(" 123456 ").await);
        assert!(!state.verify_pin("999999").await);
        assert!(state.verify_local_token(&state.local_token));
        assert!(!state.verify_local_token("invalid"));

        let (tx_local, mut rx_local) = mpsc::unbounded_channel();
        let (pin, locked, active) = state
            .register_receiver("r-local".to_string(), tx_local, true)
            .await;
        assert_eq!(pin, Some("123456".to_string()));
        assert!(!locked);
        assert!(active.is_none());

        let (tx_remote, mut rx_remote) = mpsc::unbounded_channel();
        let (remote_pin, _, _) = state
            .register_receiver("r-remote".to_string(), tx_remote, false)
            .await;
        assert_eq!(remote_pin, None);

        let rotated = state.rotate_pin().await;
        assert_eq!(rotated.len(), 6);
        assert!(rotated.chars().all(|c| c.is_ascii_digit()));
        assert!(state.verify_pin(&rotated).await);

        let msg = rx_local.recv().await.expect("local pin update received");
        assert!(msg.contains("pin_updated"));
        assert!(msg.contains(&rotated));
        assert!(rx_remote.try_recv().is_err());
    }

    #[tokio::test]
    async fn brute_force_pin_locks_out_remote_ip_after_five_failures() {
        let state = test_state("654321");
        let attacker = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 99));

        for _ in 0..4 {
            assert_eq!(
                state.check_pin_for_ip(attacker, "000000").await,
                PinCheckResult::Invalid
            );
        }

        match state.check_pin_for_ip(attacker, "000000").await {
            PinCheckResult::LockedOut(secs) => assert!(secs > 0),
            other => panic!("expected LockedOut, got {other:?}"),
        }

        // Even correct PIN is rejected while locked out
        assert!(matches!(
            state.check_pin_for_ip(attacker, "654321").await,
            PinCheckResult::LockedOut(_)
        ));
    }

    #[tokio::test]
    async fn presenter_replacement_and_kick_flow() {
        let state = test_state("432100");
        let (r_tx, mut r_rx) = mpsc::unbounded_channel();
        state.register_receiver("r-1".to_string(), r_tx, true).await;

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

    #[tokio::test]
    async fn lock_broadcast_and_upload_quota_enforcement() {
        let state = AppState::new(
            8443,
            8080,
            vec![],
            Some("111111".to_string()),
            PathBuf::from("WallCast_Files_test"),
            false,
            1000,
            1500,
            2,
        );
        let (r_tx, mut r_rx) = mpsc::unbounded_channel();
        state.register_receiver("r-1".to_string(), r_tx, true).await;

        assert!(state.set_locked(true).await);
        assert!(state.is_locked().await);
        assert!(r_rx.recv().await.unwrap().contains("room_lock_updated"));

        let entry = SharedFile {
            id: "file-1".to_string(),
            name: "slide.pptx".to_string(),
            saved_name: "slide.pptx".to_string(),
            sender: "Budi".to_string(),
            size: 1000,
            uploaded_at_ms: 123456,
            can_open: true,
            path: PathBuf::from("WallCast_Files_test/slide.pptx"),
        };

        state.add_file(entry.clone()).await;
        assert!(r_rx.recv().await.unwrap().contains("file_received"));
        assert!(state.upload_quota_check(500).await.is_ok());
        assert!(state.upload_quota_check(600).await.is_err());

        state.add_file(SharedFile { id: "file-2".into(), size: 200, ..entry }).await;
        assert!(state.upload_quota_check(1).await.is_err());
    }
}

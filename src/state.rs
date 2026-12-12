use crate::files::SharedFile;
use crate::network::NetworkInterface;
use crate::signaling::ServerMsg;
use rand::Rng;
use serde::Serialize;
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, RwLock, Semaphore};

pub type PeerTx = mpsc::Sender<String>;
pub const PEER_TX_CAPACITY: usize = 128;

pub const MAX_WS_CONNECTIONS: usize = 32;
pub const MAX_WS_PER_IP: usize = 3;
pub const MAX_REMOTE_RECEIVERS: usize = 8;
pub const MAX_PRESENTERS: usize = 8;
pub const MAX_PRESENTERS_PER_IP: usize = 2;
pub const MAX_CONCURRENT_UPLOADS: usize = 3;
pub const MAX_THUMBNAIL_BYTES: usize = 32 * 1024;
const THUMBNAIL_MIN_INTERVAL: Duration = Duration::from_millis(1500);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinRole {
    Presenter,
    Viewer,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PresenterSummary {
    pub id: String,
    pub name: String,
    pub has_audio: bool,
    pub is_active: bool,
    pub thumbnail: Option<String>,
}

#[derive(Debug)]
struct PresenterInfo {
    id: String,
    name: String,
    has_audio: bool,
    ip: IpAddr,
    tx: PeerTx,
    thumbnail: Option<String>,
    last_thumb_at: Option<Instant>,
}

impl PresenterInfo {
    fn summary(&self, active_id: Option<&str>, include_thumb: bool) -> PresenterSummary {
        PresenterSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            has_audio: self.has_audio,
            is_active: active_id == Some(self.id.as_str()),
            thumbnail: if include_thumb {
                self.thumbnail.clone()
            } else {
                None
            },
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

#[derive(Debug, Default)]
struct WsTracker {
    total_remote: usize,
    per_ip: HashMap<IpAddr, usize>,
}

#[derive(Debug, Clone)]
pub struct ControllerWelcome {
    pub pin: String,
    pub viewer_pin: String,
    pub locked: bool,
    pub require_approval: bool,
    pub allow_remote_receivers: bool,
    pub remote_viewer_count: usize,
    pub presenters: Vec<PresenterSummary>,
    pub active_presenter_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ReceiverWelcome {
    pub pin: Option<String>,
    pub locked: bool,
    pub require_approval: bool,
    pub allow_remote_receivers: bool,
    pub remote_viewer_count: usize,
    pub presenters: Vec<PresenterSummary>,
    pub active_presenter_id: Option<String>,
}

#[derive(Debug)]
struct RoomState {
    pin: String,
    viewer_pin: String,
    locked: bool,
    require_approval: bool,
    allow_remote_receivers: bool,
    receivers: HashMap<String, ReceiverInfo>,
    controllers: HashMap<String, PeerTx>,
    presenters: Vec<PresenterInfo>,
    active_presenter_id: Option<String>,
    files: Vec<SharedFile>,
    auth_failures: HashMap<IpAddr, AuthFailureEntry>,
}

impl RoomState {
    fn remote_viewer_count(&self) -> usize {
        self.receivers.values().filter(|r| !r.is_local).count()
    }

    fn presenter_summaries(&self) -> Vec<PresenterSummary> {
        let active_id = self.active_presenter_id.as_deref();
        self.presenters
            .iter()
            .map(|p| p.summary(active_id, true))
            .collect()
    }

    fn presenter_summaries_redacted(&self) -> Vec<PresenterSummary> {
        let active_id = self.active_presenter_id.as_deref();
        self.presenters
            .iter()
            .map(|p| p.summary(active_id, false))
            .collect()
    }

    fn active_presenter(&self) -> Option<&PresenterInfo> {
        let id = self.active_presenter_id.as_deref()?;
        self.presenters.iter().find(|p| p.id == id)
    }

    fn broadcast_receivers(&self, msg: &ServerMsg) {
        if let Ok(payload) = serde_json::to_string(msg) {
            for r in self.receivers.values() {
                let _ = r.tx.try_send(payload.clone());
            }
        }
    }

    fn broadcast_local_receivers(&self, msg: &ServerMsg) {
        if let Ok(payload) = serde_json::to_string(msg) {
            for r in self.receivers.values().filter(|r| r.is_local) {
                let _ = r.tx.try_send(payload.clone());
            }
        }
    }

    fn broadcast_controllers(&self, msg: &ServerMsg) {
        if let Ok(payload) = serde_json::to_string(msg) {
            for tx in self.controllers.values() {
                let _ = tx.try_send(payload.clone());
            }
        }
    }

    fn broadcast_remote_viewers_state(&self) {
        let msg = ServerMsg::RemoteViewersUpdated {
            allowed: self.allow_remote_receivers,
            count: self.remote_viewer_count(),
        };
        self.broadcast_controllers(&msg);
        self.broadcast_local_receivers(&msg);
    }

    fn broadcast_presenters_state(&self) {
        let active_id = self.active_presenter_id.clone();
        self.broadcast_controllers(&ServerMsg::PresentersUpdated {
            presenters: self.presenter_summaries(),
            active_presenter_id: active_id.clone(),
        });
        self.broadcast_receivers(&ServerMsg::PresentersUpdated {
            presenters: self.presenter_summaries_redacted(),
            active_presenter_id: active_id,
        });
    }
}

pub struct AppState {
    pub https_port: u16,
    pub http_port: u16,
    pub interfaces: Vec<NetworkInterface>,
    pub cert_sha256: String,
    pub upload_dir: PathBuf,
    pub local_token: String,
    pub max_upload_bytes: u64,
    pub max_total_upload_bytes: u64,
    pub max_files_count: usize,
    pub upload_semaphore: Arc<Semaphore>,
    inflight_upload_bytes: AtomicU64,
    ws_tracker: Mutex<WsTracker>,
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
        cert_sha256: String,
        initial_pin: Option<String>,
        initial_viewer_pin: Option<String>,
        upload_dir: PathBuf,
        allow_remote_receivers: bool,
        require_approval: bool,
        max_upload_bytes: u64,
        max_total_upload_bytes: u64,
        max_files_count: usize,
    ) -> Self {
        let pin = initial_pin
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(Self::generate_pin);

        let viewer_pin = match initial_viewer_pin
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
        {
            Some(vp) if vp != pin => vp,
            Some(_) => {
                tracing::warn!(
                    "--viewer-pin sama dengan --pin presenter; membuat PIN penonton 6 digit acak yang berbeda."
                );
                Self::generate_distinct_pin(&pin)
            }
            None => Self::generate_distinct_pin(&pin),
        };

        Self {
            https_port,
            http_port,
            interfaces,
            cert_sha256,
            upload_dir,
            local_token: Self::generate_local_token(),
            max_upload_bytes,
            max_total_upload_bytes,
            max_files_count,
            upload_semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_UPLOADS)),
            inflight_upload_bytes: AtomicU64::new(0),
            ws_tracker: Mutex::new(WsTracker::default()),
            inner: RwLock::new(RoomState {
                pin,
                viewer_pin,
                locked: false,
                require_approval,
                allow_remote_receivers,
                receivers: HashMap::new(),
                controllers: HashMap::new(),
                presenters: Vec::new(),
                active_presenter_id: None,
                files: Vec::new(),
                auth_failures: HashMap::new(),
            }),
        }
    }

    pub fn generate_pin() -> String {
        let num: u32 = rand::thread_rng().gen_range(0..1_000_000);
        format!("{num:06}")
    }

    pub fn generate_distinct_pin(other: &str) -> String {
        loop {
            let candidate = Self::generate_pin();
            if candidate != other {
                return candidate;
            }
        }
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

    pub fn try_acquire_ws_slot(&self, ip: IpAddr) -> bool {
        if ip.is_loopback() {
            return true;
        }
        let Ok(mut tracker) = self.ws_tracker.lock() else {
            return false;
        };
        if tracker.total_remote >= MAX_WS_CONNECTIONS {
            return false;
        }
        let per_ip_count = tracker.per_ip.get(&ip).copied().unwrap_or(0);
        if per_ip_count >= MAX_WS_PER_IP {
            return false;
        }
        tracker.total_remote += 1;
        tracker.per_ip.insert(ip, per_ip_count + 1);
        true
    }

    pub fn release_ws_slot(&self, ip: IpAddr) {
        if ip.is_loopback() {
            return;
        }
        if let Ok(mut tracker) = self.ws_tracker.lock() {
            tracker.total_remote = tracker.total_remote.saturating_sub(1);
            if let Some(count) = tracker.per_ip.get_mut(&ip) {
                if *count <= 1 {
                    tracker.per_ip.remove(&ip);
                } else {
                    *count -= 1;
                }
            }
        }
    }

    pub fn reserve_inflight_bytes(&self, bytes: u64) {
        self.inflight_upload_bytes
            .fetch_add(bytes, Ordering::AcqRel);
    }

    pub fn release_inflight_bytes(&self, bytes: u64) {
        let _ = self.inflight_upload_bytes.fetch_update(
            Ordering::AcqRel,
            Ordering::Acquire,
            |cur| Some(cur.saturating_sub(bytes)),
        );
    }

    pub async fn current_pin(&self) -> String {
        self.inner.read().await.pin.clone()
    }

    pub async fn current_viewer_pin(&self) -> String {
        self.inner.read().await.viewer_pin.clone()
    }

    #[cfg(test)]
    pub async fn verify_pin(&self, candidate: &str) -> bool {
        let guard = self.inner.read().await;
        constant_time_eq(guard.pin.as_bytes(), candidate.trim().as_bytes())
    }

    pub async fn check_pin_for_role(
        &self,
        ip: IpAddr,
        candidate: &str,
        role: PinRole,
    ) -> PinCheckResult {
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

        let cand_bytes = candidate.trim().as_bytes();
        let matched = match role {
            PinRole::Presenter => constant_time_eq(guard.pin.as_bytes(), cand_bytes),
            PinRole::Viewer => {
                constant_time_eq(guard.viewer_pin.as_bytes(), cand_bytes)
                    | constant_time_eq(guard.pin.as_bytes(), cand_bytes)
            }
        };

        if matched {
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
        let mut guard = self.inner.write().await;
        guard.locked = locked;
        let msg = ServerMsg::RoomLockUpdated { locked };
        guard.broadcast_receivers(&msg);
        guard.broadcast_controllers(&msg);
        locked
    }

    pub async fn require_approval(&self) -> bool {
        self.inner.read().await.require_approval
    }

    pub async fn set_require_approval(&self, require_approval: bool) -> bool {
        let mut guard = self.inner.write().await;
        guard.require_approval = require_approval;
        let msg = ServerMsg::ModerationUpdated { require_approval };
        guard.broadcast_controllers(&msg);
        guard.broadcast_local_receivers(&msg);
        require_approval
    }

    pub async fn rotate_pin(&self) -> (String, String) {
        let new_pin = Self::generate_pin();
        let new_viewer_pin = Self::generate_distinct_pin(&new_pin);
        let mut guard = self.inner.write().await;
        guard.pin = new_pin.clone();
        guard.viewer_pin = new_viewer_pin.clone();
        guard.auth_failures.clear();

        if let Ok(local_rx_payload) = serde_json::to_string(&ServerMsg::PinUpdated {
            pin: new_pin.clone(),
            viewer_pin: None,
        }) {
            for r in guard.receivers.values().filter(|r| r.is_local) {
                let _ = r.tx.try_send(local_rx_payload.clone());
            }
        }

        if let Ok(ctrl_payload) = serde_json::to_string(&ServerMsg::PinUpdated {
            pin: new_pin.clone(),
            viewer_pin: Some(new_viewer_pin.clone()),
        }) {
            for tx in guard.controllers.values() {
                let _ = tx.try_send(ctrl_payload.clone());
            }
        }

        (new_pin, new_viewer_pin)
    }

    pub async fn allow_remote_receivers(&self) -> bool {
        self.inner.read().await.allow_remote_receivers
    }

    pub async fn remote_viewer_count(&self) -> usize {
        self.inner.read().await.remote_viewer_count()
    }

    pub async fn set_allow_remote_receivers(&self, allowed: bool) -> (bool, usize) {
        let (kicked_receivers, active_tx, count) = {
            let mut guard = self.inner.write().await;
            guard.allow_remote_receivers = allowed;
            let mut kicked = Vec::new();
            let mut active_tx = None;

            if !allowed {
                let remote_ids: Vec<String> = guard
                    .receivers
                    .iter()
                    .filter(|(_, info)| !info.is_local)
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in remote_ids {
                    if let Some(info) = guard.receivers.remove(&id) {
                        kicked.push((id, info.tx));
                    }
                }
                if !kicked.is_empty() {
                    active_tx = guard.active_presenter().map(|p| p.tx.clone());
                }
            }

            guard.broadcast_remote_viewers_state();
            (kicked, active_tx, guard.remote_viewer_count())
        };

        if !kicked_receivers.is_empty() {
            let kicked_payload = serde_json::to_string(&ServerMsg::Kicked {
                reason: "Mode Penonton LAN dimatikan oleh operator Command Center.".to_string(),
            })
            .ok();

            for (rx_id, rx_tx) in kicked_receivers {
                if let Some(ref payload) = kicked_payload {
                    let _ = rx_tx.try_send(payload.clone());
                }
                if let Some(ref p_tx) = active_tx {
                    if let Ok(left_payload) =
                        serde_json::to_string(&ServerMsg::ReceiverLeft { receiver_id: rx_id })
                    {
                        let _ = p_tx.try_send(left_payload);
                    }
                }
            }
        }

        (allowed, count)
    }

    pub async fn register_controller(&self, id: String, tx: PeerTx) -> ControllerWelcome {
        let mut guard = self.inner.write().await;
        guard.controllers.insert(id, tx);
        ControllerWelcome {
            pin: guard.pin.clone(),
            viewer_pin: guard.viewer_pin.clone(),
            locked: guard.locked,
            require_approval: guard.require_approval,
            allow_remote_receivers: guard.allow_remote_receivers,
            remote_viewer_count: guard.remote_viewer_count(),
            presenters: guard.presenter_summaries(),
            active_presenter_id: guard.active_presenter_id.clone(),
        }
    }

    pub async fn remove_controller(&self, id: &str) {
        self.inner.write().await.controllers.remove(id);
    }

    pub async fn register_receiver(
        &self,
        id: String,
        tx: PeerTx,
        is_local: bool,
    ) -> Result<ReceiverWelcome, String> {
        let (welcome, active_tx) = {
            let mut guard = self.inner.write().await;
            if !is_local {
                if !guard.allow_remote_receivers {
                    return Err(
                        "Mode Penonton LAN sedang dimatikan oleh operator Command Center."
                            .to_string(),
                    );
                }
                if guard.remote_viewer_count() >= MAX_REMOTE_RECEIVERS {
                    return Err(format!(
                        "Batas maksimal penonton LAN tercapai ({MAX_REMOTE_RECEIVERS} perangkat)."
                    ));
                }
            }

            guard.receivers.insert(id.clone(), ReceiverInfo { tx, is_local });
            if !is_local {
                guard.broadcast_remote_viewers_state();
            }

            let presenters = guard.presenter_summaries_redacted();
            let active_id = guard.active_presenter_id.clone();
            let p_tx = guard.active_presenter().map(|p| p.tx.clone());
            let pin_opt = if is_local {
                Some(guard.pin.clone())
            } else {
                None
            };
            let remote_viewer_count = if is_local {
                guard.remote_viewer_count()
            } else {
                0
            };

            (
                ReceiverWelcome {
                    pin: pin_opt,
                    locked: guard.locked,
                    require_approval: if is_local { guard.require_approval } else { false },
                    allow_remote_receivers: guard.allow_remote_receivers,
                    remote_viewer_count,
                    presenters,
                    active_presenter_id: active_id,
                },
                p_tx,
            )
        };

        if let Some(p_tx) = active_tx {
            if let Ok(payload) = serde_json::to_string(&ServerMsg::ReceiverJoined {
                receiver_id: id,
            }) {
                let _ = p_tx.try_send(payload);
            }
        }

        Ok(welcome)
    }

    pub async fn remove_receiver(&self, id: &str) {
        let active_tx = {
            let mut guard = self.inner.write().await;
            let Some(removed) = guard.receivers.remove(id) else {
                return;
            };
            if !removed.is_local {
                guard.broadcast_remote_viewers_state();
            }
            guard.active_presenter().map(|p| p.tx.clone())
        };

        if let Some(p_tx) = active_tx {
            if let Ok(payload) = serde_json::to_string(&ServerMsg::ReceiverLeft {
                receiver_id: id.to_string(),
            }) {
                let _ = p_tx.try_send(payload);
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
            .active_presenter_id
            .as_deref()
            == Some(id)
    }

    pub async fn register_presenter(
        &self,
        id: String,
        name: String,
        has_audio: bool,
        ip: IpAddr,
        tx: PeerTx,
    ) -> Result<(bool, Vec<String>), String> {
        let clean_name = {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                "Peserta".to_string()
            } else {
                trimmed.chars().take(48).collect()
            }
        };

        let guard_res = {
            let mut guard = self.inner.write().await;
            if guard.presenters.len() >= MAX_PRESENTERS {
                return Err(format!(
                    "Antrean presenter penuh (maksimal {MAX_PRESENTERS} perangkat terhubung bersamaan)."
                ));
            }

            if !ip.is_loopback() {
                let from_ip = guard.presenters.iter().filter(|p| p.ip == ip).count();
                if from_ip >= MAX_PRESENTERS_PER_IP {
                    return Err(format!(
                        "Perangkat ini sudah mencapai batas {MAX_PRESENTERS_PER_IP} koneksi presenter aktif."
                    ));
                }
            }

            let is_active = !guard.require_approval && guard.active_presenter_id.is_none();
            if is_active {
                guard.active_presenter_id = Some(id.clone());
            }

            guard.presenters.push(PresenterInfo {
                id: id.clone(),
                name: clean_name,
                has_audio,
                ip,
                tx,
                thumbnail: None,
                last_thumb_at: None,
            });

            let receiver_ids = if is_active {
                guard.receivers.keys().cloned().collect()
            } else {
                Vec::new()
            };

            guard.broadcast_presenters_state();
            (is_active, receiver_ids)
        };

        Ok(guard_res)
    }

    pub async fn remove_presenter(&self, id: &str) {
        let mut guard = self.inner.write().await;
        let Some(pos) = guard.presenters.iter().position(|p| p.id == id) else {
            return;
        };
        guard.presenters.remove(pos);

        let was_active = guard.active_presenter_id.as_deref() == Some(id);
        if was_active {
            guard.active_presenter_id = None;
            guard.broadcast_receivers(&ServerMsg::PresenterLeft {
                presenter_id: id.to_string(),
            });
        }

        guard.broadcast_presenters_state();
    }

    pub async fn select_presenter(&self, target_id: Option<&str>) -> bool {
        let (prev_tx, next_tx, receiver_ids) = {
            let mut guard = self.inner.write().await;
            if let Some(tid) = target_id {
                if !guard.presenters.iter().any(|p| p.id == tid) {
                    return false;
                }
            }

            if guard.active_presenter_id.as_deref() == target_id {
                return true;
            }

            let prev_tx = guard.active_presenter().map(|p| p.tx.clone());
            guard.active_presenter_id = target_id.map(str::to_string);

            let next_tx = target_id.and_then(|tid| {
                guard
                    .presenters
                    .iter()
                    .find(|p| p.id == tid)
                    .map(|p| p.tx.clone())
            });
            let receiver_ids: Vec<String> = guard.receivers.keys().cloned().collect();

            guard.broadcast_presenters_state();
            (prev_tx, next_tx, receiver_ids)
        };

        if let Some(tx) = prev_tx {
            if let Ok(payload) = serde_json::to_string(&ServerMsg::StreamDeactivate) {
                let _ = tx.try_send(payload);
            }
        }

        if let Some(tx) = next_tx {
            if let Ok(payload) = serde_json::to_string(&ServerMsg::StreamActivate {
                receivers: receiver_ids,
            }) {
                let _ = tx.try_send(payload);
            }
        }

        true
    }

    pub async fn kick_presenter(&self, target_id: Option<&str>) {
        let kicked_tx = {
            let mut guard = self.inner.write().await;
            let resolved_id = match target_id {
                Some(id) => id.to_string(),
                None => match guard.active_presenter_id.clone() {
                    Some(id) => id,
                    None => return,
                },
            };

            let Some(pos) = guard.presenters.iter().position(|p| p.id == resolved_id) else {
                return;
            };
            let removed = guard.presenters.remove(pos);

            let was_active = guard.active_presenter_id.as_deref() == Some(resolved_id.as_str());
            if was_active {
                guard.active_presenter_id = None;
                guard.broadcast_receivers(&ServerMsg::PresenterLeft {
                    presenter_id: resolved_id,
                });
            }

            guard.broadcast_presenters_state();
            removed.tx
        };

        if let Ok(payload) = serde_json::to_string(&ServerMsg::Kicked {
            reason: "Presentasi dihentikan oleh operator layar penerima.".to_string(),
        }) {
            let _ = kicked_tx.try_send(payload);
        }
    }

    pub async fn update_presenter_thumbnail(&self, presenter_id: &str, data_url: String) -> bool {
        if data_url.len() > MAX_THUMBNAIL_BYTES || !data_url.starts_with("data:image/jpeg;base64,")
        {
            return false;
        }

        let mut guard = self.inner.write().await;
        let now = Instant::now();
        let Some(p) = guard.presenters.iter_mut().find(|p| p.id == presenter_id) else {
            return false;
        };

        if let Some(last) = p.last_thumb_at {
            if now.duration_since(last) < THUMBNAIL_MIN_INTERVAL {
                return false;
            }
        }

        p.last_thumb_at = Some(now);
        p.thumbnail = Some(data_url.clone());

        // Only send live thumbnails to local Operator Control Deck (/control), never /receiver big screen!
        guard.broadcast_controllers(&ServerMsg::PresenterThumbnail {
            presenter_id: presenter_id.to_string(),
            thumbnail: data_url,
        });
        true
    }

    pub async fn forward_to_peer(&self, target_id: &str, payload: String) {
        let tx = {
            let guard = self.inner.read().await;
            if let Some(r_info) = guard.receivers.get(target_id) {
                Some(r_info.tx.clone())
            } else {
                guard
                    .presenters
                    .iter()
                    .find(|p| p.id == target_id)
                    .map(|p| p.tx.clone())
            }
        };

        if let Some(peer_tx) = tx {
            let _ = peer_tx.try_send(payload);
        }
    }

    pub async fn list_files(&self) -> Vec<SharedFile> {
        self.inner.read().await.files.clone()
    }

    pub async fn upload_quota_check(&self, additional_bytes: u64) -> Result<(), String> {
        let guard = self.inner.read().await;
        if guard.files.len() >= self.max_files_count {
            return Err(format!(
                "Batas maksimum {} file sesi tercapai. Hapus file lama di PC Command Center terlebih dahulu.",
                self.max_files_count
            ));
        }

        let stored_total: u64 = guard.files.iter().map(|f| f.size).sum();
        let inflight = self.inflight_upload_bytes.load(Ordering::Acquire);
        if stored_total
            .saturating_add(inflight)
            .saturating_add(additional_bytes)
            > self.max_total_upload_bytes
        {
            let limit_mb = self.max_total_upload_bytes / (1024 * 1024);
            return Err(format!(
                "Kuota penyimpanan total sesi ({limit_mb} MB) penuh. Hapus file lama di PC Command Center."
            ));
        }

        Ok(())
    }

    pub async fn add_file(&self, file: SharedFile) {
        let mut guard = self.inner.write().await;
        guard.files.insert(0, file.clone());
        let msg = ServerMsg::FileReceived { file };
        guard.broadcast_controllers(&msg);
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
        let mut guard = self.inner.write().await;
        let pos = guard.files.iter().position(|f| f.id == id)?;
        let item = guard.files.remove(pos);
        guard.broadcast_controllers(&ServerMsg::FileRemoved {
            file_id: id.to_string(),
        });
        Some(item)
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
            "a".repeat(64),
            Some(pin.to_string()),
            None,
            PathBuf::from("WallCast_Files_test"),
            false,
            false,
            100 * 1024 * 1024,
            500 * 1024 * 1024,
            50,
        )
    }

    #[tokio::test]
    async fn per_ip_ws_limits_exempt_loopback() {
        let state = test_state("123456");
        let remote = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50));
        let local = IpAddr::V4(Ipv4Addr::LOCALHOST);

        for _ in 0..MAX_WS_PER_IP {
            assert!(state.try_acquire_ws_slot(remote));
        }
        assert!(!state.try_acquire_ws_slot(remote));

        // Loopback always allowed even when remote IP is capped
        for _ in 0..10 {
            assert!(state.try_acquire_ws_slot(local));
        }

        state.release_ws_slot(remote);
        assert!(state.try_acquire_ws_slot(remote));
    }

    #[tokio::test]
    async fn pin_verification_six_digits_and_rotation_broadcast() {
        let state = test_state("123456");
        assert!(state.verify_pin("123456").await);
        assert!(state.verify_local_token(&state.local_token));
        assert!(!state.verify_local_token("invalid"));

        let (tx_ctrl, mut rx_ctrl) = mpsc::channel(PEER_TX_CAPACITY);
        let ctrl_welcome = state.register_controller("c-1".into(), tx_ctrl).await;
        assert_eq!(ctrl_welcome.pin, "123456");
        assert!(!ctrl_welcome.locked);
        assert!(!ctrl_welcome.allow_remote_receivers);
        assert_eq!(ctrl_welcome.remote_viewer_count, 0);

        let (tx_local, mut rx_local) = mpsc::channel(PEER_TX_CAPACITY);
        let rx_welcome = state
            .register_receiver("r-local".to_string(), tx_local, true)
            .await
            .unwrap();
        assert_eq!(rx_welcome.pin, Some("123456".to_string()));
        assert!(!rx_welcome.locked);
        assert!(rx_welcome.presenters.is_empty());
        assert!(rx_welcome.active_presenter_id.is_none());

        state.set_allow_remote_receivers(true).await;
        let _ = rx_local.recv().await;
        let _ = rx_ctrl.recv().await;

        let (tx_remote, mut rx_remote) = mpsc::channel(PEER_TX_CAPACITY);
        let remote_welcome = state
            .register_receiver("r-remote".to_string(), tx_remote, false)
            .await
            .unwrap();
        assert_eq!(remote_welcome.pin, None);
        let _ = rx_local.recv().await;
        let _ = rx_ctrl.recv().await;

        let (rotated, rotated_viewer) = state.rotate_pin().await;
        assert_eq!(rotated.len(), 6);
        assert_eq!(rotated_viewer.len(), 6);
        assert_ne!(rotated, rotated_viewer);
        assert!(state.verify_pin(&rotated).await);

        let local_msg = rx_local.recv().await.unwrap();
        assert!(local_msg.contains(&rotated));
        assert!(!local_msg.contains(&rotated_viewer));
        let ctrl_msg = rx_ctrl.recv().await.unwrap();
        assert!(ctrl_msg.contains(&rotated));
        assert!(ctrl_msg.contains(&rotated_viewer));
        assert!(rx_remote.try_recv().is_err());
    }

    #[tokio::test]
    async fn separate_presenter_and_viewer_pins_enforce_roles_and_share_lockout() {
        let state = AppState::new(
            8443,
            8080,
            vec![],
            "a".repeat(64),
            Some("111111".to_string()),
            Some("222222".to_string()),
            PathBuf::from("WallCast_Files_test"),
            true,
            false,
            100 * 1024 * 1024,
            500 * 1024 * 1024,
            50,
        );

        let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 88));
        assert_eq!(
            state.check_pin_for_role(ip, "222222", PinRole::Presenter).await,
            PinCheckResult::Invalid
        );
        assert_eq!(
            state.check_pin_for_role(ip, "222222", PinRole::Viewer).await,
            PinCheckResult::Ok
        );
        assert_eq!(
            state.check_pin_for_role(ip, "111111", PinRole::Viewer).await,
            PinCheckResult::Ok
        );
        assert_eq!(
            state.check_pin_for_role(ip, "111111", PinRole::Presenter).await,
            PinCheckResult::Ok
        );

        // Passing same --viewer-pin as --pin automatically forces a distinct viewer PIN
        let same_pin_state = AppState::new(
            8443,
            8080,
            vec![],
            "a".repeat(64),
            Some("123456".to_string()),
            Some("123456".to_string()),
            PathBuf::from("WallCast_Files_test"),
            false,
            false,
            1024,
            2048,
            5,
        );
        assert_ne!(same_pin_state.current_pin().await, same_pin_state.current_viewer_pin().await);

        // Brute force failures share the single per-IP counter across roles
        let attacker = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77));
        assert_eq!(
            state.check_pin_for_role(attacker, "000001", PinRole::Viewer).await,
            PinCheckResult::Invalid
        );
        assert_eq!(
            state.check_pin_for_role(attacker, "000002", PinRole::Presenter).await,
            PinCheckResult::Invalid
        );
        assert_eq!(
            state.check_pin_for_role(attacker, "000003", PinRole::Viewer).await,
            PinCheckResult::Invalid
        );
        assert_eq!(
            state.check_pin_for_role(attacker, "000004", PinRole::Presenter).await,
            PinCheckResult::Invalid
        );
        assert!(matches!(
            state.check_pin_for_role(attacker, "000005", PinRole::Viewer).await,
            PinCheckResult::LockedOut(_)
        ));
    }

    #[tokio::test]
    async fn moderation_mode_keeps_new_presenters_standby_until_selected() {
        let state = test_state("123456");
        let (tx_ctrl, mut rx_ctrl) = mpsc::channel(PEER_TX_CAPACITY);
        state.register_controller("c-1".into(), tx_ctrl).await;

        assert!(!state.require_approval().await);
        assert!(state.set_require_approval(true).await);
        assert!(rx_ctrl
            .recv()
            .await
            .unwrap()
            .contains("moderation_updated"));

        let (p_tx, mut p_rx) = mpsc::channel(PEER_TX_CAPACITY);
        let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 30));
        let (active, receivers) = state
            .register_presenter("p-1".into(), "Tamu".into(), false, ip, p_tx)
            .await
            .unwrap();
        assert!(!active);
        assert!(receivers.is_empty());

        assert!(state.select_presenter(Some("p-1")).await);
        assert!(p_rx.recv().await.unwrap().contains("stream_activate"));
    }

    #[tokio::test]
    async fn remote_viewers_toggle_cap_and_kick_on_disable() {
        let state = test_state("123456");
        let (tx_ctrl, mut rx_ctrl) = mpsc::channel(PEER_TX_CAPACITY);
        state.register_controller("c-1".into(), tx_ctrl).await;

        let (tx_local, _rx_local) = mpsc::channel(PEER_TX_CAPACITY);
        assert!(state
            .register_receiver("r-local".into(), tx_local, true)
            .await
            .is_ok());

        // Remote receiver rejected when disabled
        let (tx_denied, _) = mpsc::channel(PEER_TX_CAPACITY);
        assert!(state
            .register_receiver("r-remote-0".into(), tx_denied, false)
            .await
            .is_err());

        // Toggle on -> notifies controller and allows up to MAX_REMOTE_RECEIVERS
        let (allowed, count) = state.set_allow_remote_receivers(true).await;
        assert!(allowed);
        assert_eq!(count, 0);
        assert!(rx_ctrl
            .recv()
            .await
            .unwrap()
            .contains("remote_viewers_updated"));

        let (p_tx, mut p_rx) = mpsc::channel(PEER_TX_CAPACITY);
        let remote_ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
        state
            .register_presenter("p-1".into(), "Kamera Lapangan".into(), false, remote_ip, p_tx)
            .await
            .unwrap();
        let _ = rx_ctrl.recv().await; // presenters_updated

        let mut remote_rxs = Vec::new();
        for i in 0..MAX_REMOTE_RECEIVERS {
            let (tx_r, rx_r) = mpsc::channel(PEER_TX_CAPACITY);
            let res = state
                .register_receiver(format!("r-remote-{i}"), tx_r, false)
                .await;
            assert!(res.is_ok());
            remote_rxs.push(rx_r);
            let _ = rx_ctrl.recv().await; // remote_viewers_updated
            let _ = p_rx.recv().await; // receiver_joined
        }
        assert_eq!(state.remote_viewer_count().await, MAX_REMOTE_RECEIVERS);

        // Next remote viewer exceeds cap, while another local receiver is still allowed
        let (tx_over, _) = mpsc::channel(PEER_TX_CAPACITY);
        assert!(state
            .register_receiver("r-remote-over".into(), tx_over, false)
            .await
            .is_err());
        let (tx_local2, _) = mpsc::channel(PEER_TX_CAPACITY);
        assert!(state
            .register_receiver("r-local-2".into(), tx_local2, true)
            .await
            .is_ok());

        // Disable remote viewers -> kicks all remote receivers, informs presenter, keeps local receivers
        let (allowed_after, count_after) = state.set_allow_remote_receivers(false).await;
        assert!(!allowed_after);
        assert_eq!(count_after, 0);
        assert_eq!(state.remote_viewer_count().await, 0);
        assert!(state.is_receiver("r-local").await);
        assert!(state.is_receiver("r-local-2").await);
        assert!(!state.is_receiver("r-remote-0").await);

        for mut rx in remote_rxs {
            let msg = rx.recv().await.unwrap();
            assert!(msg.contains("kicked"));
        }
        let mut left_msgs = 0;
        while let Ok(msg) = p_rx.try_recv() {
            if msg.contains("receiver_left") {
                left_msgs += 1;
            }
        }
        assert_eq!(left_msgs, MAX_REMOTE_RECEIVERS);
    }

    #[tokio::test]
    async fn brute_force_pin_locks_out_remote_ip_after_five_failures() {
        let state = test_state("654321");
        let attacker = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 99));

        for _ in 0..4 {
            assert_eq!(
                state
                    .check_pin_for_role(attacker, "000000", PinRole::Presenter)
                    .await,
                PinCheckResult::Invalid
            );
        }

        assert!(matches!(
            state
                .check_pin_for_role(attacker, "000000", PinRole::Presenter)
                .await,
            PinCheckResult::LockedOut(_)
        ));
    }

    #[tokio::test]
    async fn controller_gets_thumbnails_while_receiver_never_does() {
        let state = test_state("432100");
        let (c_tx, mut c_rx) = mpsc::channel(PEER_TX_CAPACITY);
        state.register_controller("c-1".into(), c_tx).await;

        let (r_tx, mut r_rx) = mpsc::channel(PEER_TX_CAPACITY);
        state
            .register_receiver("r-1".to_string(), r_tx, true)
            .await
            .unwrap();

        let ip1 = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10));
        let ip2 = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 11));

        let (p1_tx, mut p1_rx) = mpsc::channel(PEER_TX_CAPACITY);
        let (active1, _) = state
            .register_presenter("p-1".into(), "Alice".into(), true, ip1, p1_tx)
            .await
            .unwrap();
        assert!(active1);
        assert!(c_rx.recv().await.unwrap().contains("Alice"));
        assert!(r_rx.recv().await.unwrap().contains("Alice"));

        // Per-IP presenter limit allows 2, rejects 3rd from same non-loopback IP
        let (p1b_tx, _) = mpsc::channel(PEER_TX_CAPACITY);
        assert!(state
            .register_presenter("p-1b".into(), "Alice2".into(), false, ip1, p1b_tx)
            .await
            .is_ok());
        let _ = c_rx.recv().await;
        let _ = r_rx.recv().await;
        let (p1c_tx, _) = mpsc::channel(PEER_TX_CAPACITY);
        assert!(state
            .register_presenter("p-1c".into(), "Alice3".into(), false, ip1, p1c_tx)
            .await
            .is_err());

        let (p2_tx, mut p2_rx) = mpsc::channel(PEER_TX_CAPACITY);
        let (active2, _) = state
            .register_presenter("p-2".into(), "Bob".into(), false, ip2, p2_tx)
            .await
            .unwrap();
        assert!(!active2);
        let _ = c_rx.recv().await;
        let _ = r_rx.recv().await;

        // Thumbnail goes ONLY to controller, never to receiver!
        assert!(
            state
                .update_presenter_thumbnail("p-2", "data:image/jpeg;base64,/9j/4AAQ".into())
                .await
        );
        assert!(c_rx.recv().await.unwrap().contains("presenter_thumbnail"));
        assert!(r_rx.try_recv().is_err());

        // Switching to Bob activates Bob & redacts thumbnail on receiver update
        assert!(state.select_presenter(Some("p-2")).await);
        assert!(p1_rx.recv().await.unwrap().contains("stream_deactivate"));
        assert!(p2_rx.recv().await.unwrap().contains("stream_activate"));
        let ctrl_msg = c_rx.recv().await.unwrap();
        let rx_msg = r_rx.recv().await.unwrap();
        assert!(ctrl_msg.contains("/9j/4AAQ"));
        assert!(!rx_msg.contains("/9j/4AAQ"));
    }

    #[tokio::test]
    async fn inflight_reservation_prevents_parallel_quota_bypass() {
        let state = AppState::new(
            8443,
            8080,
            vec![],
            "a".repeat(64),
            Some("111111".to_string()),
            None,
            PathBuf::from("WallCast_Files_test"),
            false,
            false,
            1000,
            1500,
            2,
        );

        state.reserve_inflight_bytes(1200);
        assert!(state.upload_quota_check(300).await.is_ok());
        assert!(state.upload_quota_check(301).await.is_err());
        state.release_inflight_bytes(1200);
        assert!(state.upload_quota_check(1500).await.is_ok());
    }
}

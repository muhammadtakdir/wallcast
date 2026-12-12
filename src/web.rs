use crate::cert;
use crate::files::{self, SharedFile};
use crate::network::NetworkInterface;
use crate::signaling;
use crate::state::{AppState, PinCheckResult, PinRole};
use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Multipart, Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use futures_util::stream;
use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const PRESENTER_HTML: &str = include_str!("../web/presenter.html");
const RECEIVER_HTML: &str = include_str!("../web/receiver.html");
const CONTROL_HTML: &str = include_str!("../web/control.html");
const STYLE_CSS: &str = include_str!("../web/style.css");
const PRESENTER_JS: &str = include_str!("../web/presenter.js");
const RECEIVER_JS: &str = include_str!("../web/receiver.js");
const CONTROL_JS: &str = include_str!("../web/control.js");
const PDF_JS: &[u8] = include_bytes!("../web/vendor/pdf.min.js");
const PDF_WORKER_JS: &[u8] = include_bytes!("../web/vendor/pdf.worker.min.js");

const MAX_FILES_PER_REQUEST: usize = 10;

const CSP_POLICY: &str = "default-src 'self'; script-src 'self'; worker-src 'self' blob:; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; connect-src 'self' ws: wss:; object-src 'none'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'";

#[derive(Serialize)]
struct InfoResponse {
    https_port: u16,
    http_port: u16,
    interfaces: Vec<NetworkInterface>,
    is_local: bool,
    local_token: Option<String>,
    viewer_pin: Option<String>,
    locked: bool,
    require_approval: bool,
    allow_remote_receivers: bool,
    remote_viewer_count: usize,
    cert_sha256: String,
    cert_short_fp: String,
    max_upload_mb: u64,
}

#[derive(Deserialize)]
pub struct QrQuery {
    url: String,
}

#[derive(Deserialize)]
struct SetLockBody {
    locked: bool,
}

#[derive(Deserialize)]
struct SetRemoteViewersBody {
    allowed: bool,
}

#[derive(Deserialize)]
struct SetModerationBody {
    require_approval: bool,
}

#[derive(Serialize)]
struct RotatePinResponse {
    pin: String,
    viewer_pin: String,
}

#[derive(Serialize)]
struct FilesListResponse {
    upload_dir: String,
    is_local: bool,
    files: Vec<SharedFile>,
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let body_limit = (state.max_upload_bytes as usize).saturating_add(4 * 1024 * 1024);

    Router::new()
        .route("/", get(presenter_page))
        .route("/receiver", get(receiver_page))
        .route("/control", get(control_page))
        .route("/static/style.css", get(style_css))
        .route("/static/presenter.js", get(presenter_js))
        .route("/static/receiver.js", get(receiver_js))
        .route("/static/control.js", get(control_js))
        .route("/static/pdf.min.js", get(pdf_js))
        .route("/static/pdf.worker.min.js", get(pdf_worker_js))
        .route("/ws", get(signaling::ws_handler))
        .route("/api/info", get(api_info))
        .route("/api/qr", get(api_qr))
        .route("/api/pin/rotate", post(api_pin_rotate))
        .route("/api/room/lock", post(api_set_lock))
        .route("/api/room/moderation", post(api_set_moderation))
        .route("/api/room/remote-viewers", post(api_set_remote_viewers))
        .route("/api/files", get(api_list_files))
        .route(
            "/api/files/upload",
            post(api_upload_files).layer(DefaultBodyLimit::max(body_limit)),
        )
        .route("/api/files/open-folder", post(api_open_folder))
        .route("/api/files/{id}/download", get(api_download_file))
        .route("/api/files/{id}/open", post(api_open_file))
        .route("/api/files/{id}", delete(api_delete_file))
        .layer(middleware::from_fn(security_headers_middleware))
        .with_state(state)
}

pub fn is_loopback_host_header(host_header: Option<&str>) -> bool {
    let Some(raw) = host_header.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let host_only = if raw.starts_with('[') {
        match raw.find(']') {
            Some(end) => &raw[..=end],
            None => raw,
        }
    } else {
        raw.split(':').next().unwrap_or("")
    };
    host_only.eq_ignore_ascii_case("127.0.0.1")
        || host_only.eq_ignore_ascii_case("localhost")
        || host_only == "[::1]"
}

async fn security_headers_middleware(req: Request, next: Next) -> Response {
    if let Some(ConnectInfo(addr)) = req.extensions().get::<ConnectInfo<SocketAddr>>() {
        if addr.ip().is_loopback() {
            let host_hdr = request_host(req.headers(), req.uri());
            if !is_loopback_host_header(host_hdr) {
                tracing::warn!(
                    "Blocked loopback request with non-loopback host {:?} from {} to {}",
                    host_hdr,
                    addr.ip(),
                    req.uri().path()
                );
                return (
                    StatusCode::FORBIDDEN,
                    "Host header tidak diizinkan untuk akses lokal.",
                )
                    .into_response();
            }
        }
    }

    let is_api = req.uri().path().starts_with("/api/");
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP_POLICY),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if is_api {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

pub fn request_host<'a>(headers: &'a HeaderMap, uri: &'a Uri) -> Option<&'a str> {
    headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            uri.authority()
                .map(|a| a.as_str().trim())
                .filter(|s| !s.is_empty())
        })
}

fn strip_default_port<'a>(host: &'a str, scheme: &str) -> &'a str {
    if scheme.eq_ignore_ascii_case("https") {
        host.strip_suffix(":443").unwrap_or(host)
    } else if scheme.eq_ignore_ascii_case("http") {
        host.strip_suffix(":80").unwrap_or(host)
    } else {
        host
    }
}

pub fn verify_same_origin(headers: &HeaderMap, uri: &Uri) -> bool {
    if let Some(sfs) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        if sfs.trim().eq_ignore_ascii_case("cross-site") {
            return false;
        }
    }

    let Some(origin_val) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let Some(req_host) = request_host(headers, uri) else {
        return false;
    };

    let Some((scheme, after_scheme)) = origin_val.trim().split_once("://") else {
        return false;
    };
    let origin_host = after_scheme.split('/').next().unwrap_or("");
    if origin_host.is_empty() {
        return false;
    }

    let norm_origin = strip_default_port(origin_host, scheme);
    let norm_req = strip_default_port(req_host, scheme);
    norm_origin.eq_ignore_ascii_case(norm_req)
}

fn verify_local_admin(
    addr: SocketAddr,
    headers: &HeaderMap,
    uri: &Uri,
    state: &AppState,
) -> Result<(), Response> {
    if !addr.ip().is_loopback() {
        tracing::warn!(
            "Blocked non-loopback admin request from {} to {}",
            addr.ip(),
            uri.path()
        );
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Aksi ini hanya diizinkan dari PC Command Center lokal." })),
        )
            .into_response());
    }

    if !verify_same_origin(headers, uri) {
        let origin = headers
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("<none>");
        let host = request_host(headers, uri).unwrap_or("<none>");
        tracing::warn!(
            "Blocked admin request with mismatched origin from {} (origin={}, host={}, path={})",
            addr.ip(),
            origin,
            host,
            uri.path()
        );
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Origin tidak valid." })),
        )
            .into_response());
    }

    let token = headers
        .get("x-wallcast-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    if !state.verify_local_token(token) {
        tracing::warn!(
            "Blocked local admin request with invalid token from {} to {}",
            addr.ip(),
            uri.path()
        );
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Token sesi lokal tidak valid atau tidak ditemukan." })),
        )
            .into_response());
    }

    Ok(())
}

async fn presenter_page() -> Html<&'static str> {
    Html(PRESENTER_HTML)
}

async fn receiver_page() -> Html<&'static str> {
    Html(RECEIVER_HTML)
}

async fn control_page(ConnectInfo(addr): ConnectInfo<SocketAddr>) -> Response {
    if !addr.ip().is_loopback() {
        tracing::warn!("Blocked remote access to /control from {}", addr.ip());
        return (
            StatusCode::FORBIDDEN,
            "Panel Operator hanya tersedia di PC Command Center lokal.",
        )
            .into_response();
    }
    Html(CONTROL_HTML).into_response()
}

async fn style_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        STYLE_CSS,
    )
}

async fn presenter_js() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        PRESENTER_JS,
    )
}

async fn receiver_js() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        RECEIVER_JS,
    )
}

async fn control_js() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        CONTROL_JS,
    )
}

async fn pdf_js() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        PDF_JS,
    )
}

async fn pdf_worker_js() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        PDF_WORKER_JS,
    )
}

async fn api_info(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<AppState>>,
) -> Json<InfoResponse> {
    let is_local = addr.ip().is_loopback();
    let local_token = if is_local {
        Some(state.local_token.clone())
    } else {
        None
    };
    let remote_viewer_count = if is_local {
        state.remote_viewer_count().await
    } else {
        0
    };
    let viewer_pin = if is_local {
        Some(state.current_viewer_pin().await)
    } else {
        None
    };

    Json(InfoResponse {
        https_port: state.https_port,
        http_port: state.http_port,
        interfaces: if is_local {
            state.interfaces.clone()
        } else {
            Vec::new()
        },
        is_local,
        local_token,
        viewer_pin,
        locked: state.is_locked().await,
        require_approval: if is_local {
            state.require_approval().await
        } else {
            false
        },
        allow_remote_receivers: state.allow_remote_receivers().await,
        remote_viewer_count,
        cert_sha256: state.cert_sha256.clone(),
        cert_short_fp: cert::format_short_fingerprint(&state.cert_sha256),
        max_upload_mb: (state.max_upload_bytes / (1024 * 1024)).max(1),
    })
}

pub fn render_qr_svg(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err("Invalid URL length for QR generation".to_string());
    }

    let code =
        QrCode::new(trimmed.as_bytes()).map_err(|e| format!("QR encode error: {e}"))?;
    let svg_xml = code
        .render::<svg::Color>()
        .min_dimensions(220, 220)
        .dark_color(svg::Color("#0f172a"))
        .light_color(svg::Color("#ffffff"))
        .build();

    Ok(svg_xml)
}

pub fn is_allowed_qr_url(url: &str, state: &AppState) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return false;
    }

    let (base, fragment) = match trimmed.split_once('#') {
        Some((b, f)) => (b.strip_suffix('/').unwrap_or(b), Some(f)),
        None => (trimmed, None),
    };

    let port = state.https_port;
    let allowed_host = base == format!("https://127.0.0.1:{port}")
        || base == format!("https://localhost:{port}")
        || state
            .interfaces
            .iter()
            .any(|iface| base == format!("https://{}:{port}", iface.ip));

    if !allowed_host {
        return false;
    }

    match fragment {
        Some(frag) => frag == format!("fp={}", state.cert_sha256),
        None => true,
    }
}

async fn api_qr(State(state): State<Arc<AppState>>, Query(query): Query<QrQuery>) -> Response {
    if !is_allowed_qr_url(&query.url, &state) {
        tracing::warn!("Rejected /api/qr request with non-server URL: {}", query.url);
        return (StatusCode::BAD_REQUEST, "Alamat QR tidak diizinkan.").into_response();
    }

    match render_qr_svg(&query.url) {
        Ok(svg_xml) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            svg_xml,
        )
            .into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, err).into_response(),
    }
}

async fn api_pin_rotate(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
) -> Response {
    if let Err(resp) = verify_local_admin(addr, &headers, &uri, &state) {
        return resp;
    }

    let (new_pin, new_viewer_pin) = state.rotate_pin().await;
    (
        StatusCode::OK,
        Json(RotatePinResponse {
            pin: new_pin,
            viewer_pin: new_viewer_pin,
        }),
    )
        .into_response()
}

async fn api_set_moderation(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(body): Json<SetModerationBody>,
) -> Response {
    if let Err(resp) = verify_local_admin(addr, &headers, &uri, &state) {
        return resp;
    }

    let require_approval = state.set_require_approval(body.require_approval).await;
    (
        StatusCode::OK,
        Json(serde_json::json!({ "require_approval": require_approval })),
    )
        .into_response()
}

async fn api_set_lock(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(body): Json<SetLockBody>,
) -> Response {
    if let Err(resp) = verify_local_admin(addr, &headers, &uri, &state) {
        return resp;
    }

    let locked = state.set_locked(body.locked).await;
    (StatusCode::OK, Json(serde_json::json!({ "locked": locked }))).into_response()
}

async fn api_set_remote_viewers(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(body): Json<SetRemoteViewersBody>,
) -> Response {
    if let Err(resp) = verify_local_admin(addr, &headers, &uri, &state) {
        return resp;
    }

    let (allowed, count) = state.set_allow_remote_receivers(body.allowed).await;
    (
        StatusCode::OK,
        Json(serde_json::json!({ "allowed": allowed, "count": count })),
    )
        .into_response()
}

fn decode_percent_utf8(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn api_list_files(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
) -> Response {
    if !addr.ip().is_loopback() || !verify_same_origin(&headers, &uri) {
        tracing::warn!(
            "Blocked /api/files list attempt from {} (origin={})",
            addr.ip(),
            headers
                .get(header::ORIGIN)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("<none>")
        );
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Daftar file hanya dapat dilihat dari PC Command Center lokal." })),
        )
            .into_response();
    }

    let files = state.list_files().await;
    Json(FilesListResponse {
        upload_dir: state.upload_dir.to_string_lossy().into_owned(),
        is_local: true,
        files,
    })
    .into_response()
}

async fn api_upload_files(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    if !verify_same_origin(&headers, &uri) {
        let origin = headers
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("<none>");
        let host = request_host(&headers, &uri).unwrap_or("<none>");
        tracing::warn!(
            "Blocked upload due to origin mismatch from {} (origin={}, host={}, path={})",
            addr.ip(),
            origin,
            host,
            uri.path()
        );
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Origin permintaan tidak valid." })),
        )
            .into_response();
    }

    if state.is_locked().await {
        tracing::warn!("Rejected upload from {} because session is locked", addr.ip());
        return (
            StatusCode::LOCKED,
            Json(serde_json::json!({ "error": "Sesi sedang dikunci oleh operator Command Center." })),
        )
            .into_response();
    }

    let pin = headers
        .get("x-wallcast-pin")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    match state.check_pin_for_role(addr.ip(), pin, PinRole::Presenter).await {
        PinCheckResult::Ok => {}
        PinCheckResult::Invalid => {
            tracing::warn!("Rejected upload from {} due to invalid PIN", addr.ip());
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "error": "PIN salah. Gunakan PIN Presenter 6 digit pada layar utama." })),
            )
                .into_response();
        }
        PinCheckResult::LockedOut(secs) => {
            tracing::warn!(
                "Rejected upload from {} due to PIN brute-force lockout ({}s remaining)",
                addr.ip(),
                secs
            );
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(serde_json::json!({ "error": format!("Terlalu banyak percobaan PIN salah. Coba lagi dalam {secs} detik.") })),
            )
                .into_response();
        }
    }

    let Ok(_upload_permit) = state.upload_semaphore.clone().try_acquire_owned() else {
        tracing::warn!("Rejected upload from {}: too many concurrent uploads", addr.ip());
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "error": "Server sedang memproses kiriman lain. Tunggu beberapa detik dan coba lagi." })),
        )
            .into_response();
    };

    if let Err(err_msg) = state.upload_quota_check(0).await {
        tracing::warn!("Rejected upload from {}: {}", addr.ip(), err_msg);
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(serde_json::json!({ "error": err_msg })),
        )
            .into_response();
    }

    struct InflightBytesGuard {
        state: Arc<AppState>,
        reserved: u64,
    }
    impl Drop for InflightBytesGuard {
        fn drop(&mut self) {
            if self.reserved > 0 {
                self.state.release_inflight_bytes(self.reserved);
            }
        }
    }
    let mut inflight_guard = InflightBytesGuard {
        state: state.clone(),
        reserved: 0,
    };

    let sender_raw = headers
        .get("x-wallcast-sender")
        .and_then(|v| v.to_str().ok())
        .map(decode_percent_utf8)
        .unwrap_or_default();
    let sender = {
        let trimmed = sender_raw.trim();
        if trimmed.is_empty() {
            "Peserta".to_string()
        } else {
            trimmed.chars().take(48).collect()
        }
    };

    if let Err(err) = tokio::fs::create_dir_all(&state.upload_dir).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Gagal menyiapkan folder tujuan: {err}") })),
        )
            .into_response();
    }

    let mut uploaded = Vec::new();
    let mut batch_bytes: u64 = 0;

    loop {
        let next_field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(err) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": format!("Gagal membaca kiriman file: {err}") })),
                )
                    .into_response();
            }
        };

        let mut field = next_field;
        let Some(orig_name) = field.file_name().map(str::to_string) else {
            continue;
        };

        if uploaded.len() >= MAX_FILES_PER_REQUEST {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": format!("Maksimal {MAX_FILES_PER_REQUEST} file per sekali kirim.") })),
            )
                .into_response();
        }

        let sanitized = files::sanitize_filename(&orig_name);
        if files::is_upload_blocked(&sanitized) {
            tracing::warn!(
                "Blocked dangerous file upload '{}' from {}",
                sanitized,
                addr.ip()
            );
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": format!("File '{sanitized}' diblokir karena jenis program/skrip/makro berisiko terhadap PC Command Center.") })),
            )
                .into_response();
        }

        if let Err(err_msg) = state.upload_quota_check(batch_bytes).await {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(serde_json::json!({ "error": err_msg })),
            )
                .into_response();
        }

        let mut saved_dest: Option<(String, std::path::PathBuf, tokio::fs::File)> = None;
        let mut open_err: Option<std::io::Error> = None;
        for _ in 0..5 {
            let (cand_name, cand_path) = files::unique_destination(&state.upload_dir, &sanitized);
            if !files::is_path_within_dir(&state.upload_dir, &cand_path) {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": "Nama file tidak valid." })),
                )
                    .into_response();
            }
            match tokio::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&cand_path)
                .await
            {
                Ok(f) => {
                    saved_dest = Some((cand_name, cand_path, f));
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => {
                    open_err = Some(err);
                    break;
                }
            }
        }

        let Some((saved_name, dest_path, mut out_file)) = saved_dest else {
            let err_detail = open_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "file sudah ada".to_string());
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("Gagal menyimpan file: {err_detail}") })),
            )
                .into_response();
        };

        let mut total_size: u64 = 0;
        let mut fail_status = StatusCode::BAD_REQUEST;
        let mut write_failed = None;

        while let Some(chunk_res) = match field.chunk().await {
            Ok(Some(c)) => Some(Ok(c)),
            Ok(None) => None,
            Err(err) => Some(Err(format!("Upload terputus: {err}"))),
        } {
            match chunk_res {
                Ok(chunk) => {
                    let chunk_len = chunk.len() as u64;
                    let next_total = total_size.saturating_add(chunk_len);
                    if next_total > state.max_upload_bytes
                        || batch_bytes.saturating_add(next_total) > state.max_upload_bytes
                    {
                        fail_status = StatusCode::PAYLOAD_TOO_LARGE;
                        let limit_mb = (state.max_upload_bytes / (1024 * 1024)).max(1);
                        write_failed = Some(format!(
                            "Ukuran kiriman melebihi batas {limit_mb} MB."
                        ));
                        break;
                    }
                    if let Err(quota_err) = state.upload_quota_check(chunk_len).await {
                        fail_status = StatusCode::PAYLOAD_TOO_LARGE;
                        write_failed = Some(quota_err);
                        break;
                    }
                    state.reserve_inflight_bytes(chunk_len);
                    inflight_guard.reserved = inflight_guard.reserved.saturating_add(chunk_len);
                    total_size = next_total;

                    if let Err(err) = out_file.write_all(&chunk).await {
                        fail_status = StatusCode::INTERNAL_SERVER_ERROR;
                        write_failed = Some(format!("Gagal menulis file: {err}"));
                        break;
                    }
                }
                Err(msg) => {
                    write_failed = Some(msg);
                    break;
                }
            }
        }

        if let Some(err_msg) = write_failed {
            drop(out_file);
            let _ = tokio::fs::remove_file(&dest_path).await;
            return (fail_status, Json(serde_json::json!({ "error": err_msg }))).into_response();
        }

        if let Err(err) = out_file.flush().await {
            drop(out_file);
            let _ = tokio::fs::remove_file(&dest_path).await;
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("Gagal menyelesaikan penulisan file: {err}") })),
            )
                .into_response();
        }
        drop(out_file);

        files::mark_downloaded_zone(&dest_path);
        batch_bytes = batch_bytes.saturating_add(total_size);

        let entry = SharedFile {
            id: AppState::generate_peer_id("file"),
            name: orig_name,
            saved_name: saved_name.clone(),
            sender: sender.clone(),
            size: total_size,
            uploaded_at_ms: files::now_millis(),
            can_open: files::is_safe_to_auto_open(&saved_name),
            path: dest_path,
        };

        state.add_file(entry.clone()).await;
        state.release_inflight_bytes(total_size);
        inflight_guard.reserved = inflight_guard.reserved.saturating_sub(total_size);
        uploaded.push(entry);
    }

    if uploaded.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Tidak ada file yang dipilih." })),
        )
            .into_response();
    }

    (StatusCode::OK, Json(serde_json::json!({ "uploaded": uploaded }))).into_response()
}

async fn api_download_file(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> Response {
    if !addr.ip().is_loopback() || !verify_same_origin(&headers, &uri) {
        tracing::warn!("Blocked /api/files/{}/download from {}", id, addr.ip());
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Unduhan file hanya diizinkan dari PC Command Center lokal." })),
        )
            .into_response();
    }

    let Some(file_entry) = state.get_file(&id).await else {
        return (StatusCode::NOT_FOUND, "File tidak ditemukan.").into_response();
    };

    if !files::is_path_within_dir(&state.upload_dir, &file_entry.path) {
        return (StatusCode::FORBIDDEN, "Lokasi file tidak valid.").into_response();
    }

    let Ok(file) = tokio::fs::File::open(&file_entry.path).await else {
        return (StatusCode::NOT_FOUND, "File sudah dihapus dari disk.").into_response();
    };

    let file_stream = stream::try_unfold((file, vec![0u8; 64 * 1024]), |(mut f, mut buf)| async move {
        match f.read(&mut buf).await {
            Ok(0) => Ok(None),
            Ok(n) => {
                let chunk = Bytes::copy_from_slice(&buf[..n]);
                Ok(Some((chunk, (f, buf))))
            }
            Err(err) => Err(err),
        }
    });

    let disposition = format!("attachment; filename=\"{}\"", file_entry.saved_name);
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_DISPOSITION, disposition)
        .body(Body::from_stream(file_stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn api_open_file(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> Response {
    if let Err(resp) = verify_local_admin(addr, &headers, &uri, &state) {
        return resp;
    }

    let Some(file_entry) = state.get_file(&id).await else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "File tidak ditemukan." })),
        )
            .into_response();
    };

    if !files::is_path_within_dir(&state.upload_dir, &file_entry.path) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Lokasi file tidak valid." })),
        )
            .into_response();
    }

    if !file_entry.can_open {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Jenis file ini tidak dibuka langsung demi keamanan. Gunakan 'Buka Folder' untuk memeriksa manual." })),
        )
            .into_response();
    }

    let path = file_entry.path.clone();
    match tokio::task::spawn_blocking(move || open::that(&path)).await {
        Ok(Ok(())) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))).into_response(),
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Gagal membuka file: {err}") })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Gagal menjalankan pembuka file: {err}") })),
        )
            .into_response(),
    }
}

async fn api_open_folder(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
) -> Response {
    if let Err(resp) = verify_local_admin(addr, &headers, &uri, &state) {
        return resp;
    }

    if let Err(err) = tokio::fs::create_dir_all(&state.upload_dir).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Gagal membuat folder: {err}") })),
        )
            .into_response();
    }

    let dir = state.upload_dir.clone();
    match tokio::task::spawn_blocking(move || open::that(&dir)).await {
        Ok(Ok(())) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))).into_response(),
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Gagal membuka folder: {err}") })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("Gagal membuka folder: {err}") })),
        )
            .into_response(),
    }
}

async fn api_delete_file(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> Response {
    if let Err(resp) = verify_local_admin(addr, &headers, &uri, &state) {
        return resp;
    }

    let Some(removed) = state.remove_file(&id).await else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "File tidak ditemukan." })),
        )
            .into_response();
    };

    if files::is_path_within_dir(&state.upload_dir, &removed.path) {
        if let Err(err) = tokio::fs::remove_file(&removed.path).await {
            if err.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!("Could not delete file {}: {err}", removed.path.display());
            }
        }
    }

    (StatusCode::OK, Json(serde_json::json!({ "ok": true }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_svg_contains_valid_svg_markup() {
        let svg_xml = render_qr_svg("https://192.168.1.10:8443").expect("qr svg");
        assert!(svg_xml.contains("<svg"));
        assert!(svg_xml.contains("</svg>"));
        assert!(svg_xml.contains("<rect"));
    }

    #[test]
    fn qr_rejects_empty_or_oversized_url() {
        assert!(render_qr_svg("").is_err());
        let long_url = format!("https://example.com/{}", "a".repeat(520));
        assert!(render_qr_svg(&long_url).is_err());
    }

    #[test]
    fn verifies_same_origin_against_http1_host_and_http2_authority() {
        let uri_local: Uri = "/api/files/upload".parse().unwrap();
        let mut ok_headers = HeaderMap::new();
        ok_headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8080"));
        ok_headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:8080"),
        );
        assert!(verify_same_origin(&ok_headers, &uri_local));

        let mut bad_headers = HeaderMap::new();
        bad_headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8080"));
        bad_headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert!(!verify_same_origin(&bad_headers, &uri_local));

        // HTTP/2 omits Host header and puts authority in Uri
        let h2_uri: Uri = "https://192.168.1.7:8443/api/files/upload".parse().unwrap();
        let mut h2_ok = HeaderMap::new();
        h2_ok.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://192.168.1.7:8443"),
        );
        assert!(verify_same_origin(&h2_ok, &h2_uri));

        let mut h2_bad = HeaderMap::new();
        h2_bad.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert!(!verify_same_origin(&h2_bad, &h2_uri));

        // Default HTTPS port normalization
        let h2_default_uri: Uri = "https://192.168.1.7:443/api/files/upload".parse().unwrap();
        let mut h2_default_origin = HeaderMap::new();
        h2_default_origin.insert(header::ORIGIN, HeaderValue::from_static("https://192.168.1.7"));
        assert!(verify_same_origin(&h2_default_origin, &h2_default_uri));

        // Sec-Fetch-Site cross-site rejection
        let mut sfs_cross = ok_headers.clone();
        sfs_cross.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert!(!verify_same_origin(&sfs_cross, &uri_local));

        let mut sfs_same = ok_headers.clone();
        sfs_same.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
        assert!(verify_same_origin(&sfs_same, &uri_local));
    }

    #[test]
    fn validates_qr_urls_and_loopback_hosts() {
        let cert_fp = "a".repeat(64);
        let state = AppState::new(
            8443,
            8080,
            vec![NetworkInterface {
                name: "Wi-Fi".into(),
                ip: "192.168.1.10".into(),
                score: 400,
            }],
            cert_fp.clone(),
            Some("123456".into()),
            None,
            std::path::PathBuf::from("WallCast_Files_test"),
            false,
            false,
            100 * 1024 * 1024,
            500 * 1024 * 1024,
            50,
        );

        assert!(is_allowed_qr_url("https://192.168.1.10:8443", &state));
        assert!(is_allowed_qr_url("https://127.0.0.1:8443", &state));
        assert!(is_allowed_qr_url(
            &format!("https://192.168.1.10:8443/#fp={cert_fp}"),
            &state
        ));
        assert!(is_allowed_qr_url(
            &format!("https://192.168.1.10:8443#fp={cert_fp}"),
            &state
        ));
        assert!(!is_allowed_qr_url(
            &format!("https://192.168.1.10:8443/#fp={}", "b".repeat(64)),
            &state
        ));
        assert!(!is_allowed_qr_url(
            &format!("https://phishing.example/#fp={cert_fp}"),
            &state
        ));
        assert!(!is_allowed_qr_url(
            &format!("https://192.168.1.10:8443/evil#fp={cert_fp}"),
            &state
        ));
        assert!(!is_allowed_qr_url("https://phishing.example", &state));
        assert!(!is_allowed_qr_url("https://192.168.1.10:8443/evil", &state));

        assert!(is_loopback_host_header(Some("127.0.0.1:8080")));
        assert!(is_loopback_host_header(Some("localhost:18443")));
        assert!(!is_loopback_host_header(Some("evil.example:8080")));
    }
}

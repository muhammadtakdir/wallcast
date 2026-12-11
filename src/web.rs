use crate::network::NetworkInterface;
use crate::signaling;
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;

const PRESENTER_HTML: &str = include_str!("../web/presenter.html");
const RECEIVER_HTML: &str = include_str!("../web/receiver.html");
const STYLE_CSS: &str = include_str!("../web/style.css");
const PRESENTER_JS: &str = include_str!("../web/presenter.js");
const RECEIVER_JS: &str = include_str!("../web/receiver.js");
const PDF_JS: &[u8] = include_bytes!("../web/vendor/pdf.min.js");
const PDF_WORKER_JS: &[u8] = include_bytes!("../web/vendor/pdf.worker.min.js");

#[derive(Serialize)]
struct InfoResponse {
    https_port: u16,
    http_port: u16,
    interfaces: Vec<NetworkInterface>,
    is_local: bool,
}

#[derive(Deserialize)]
pub struct QrQuery {
    url: String,
}

#[derive(Deserialize)]
struct RotatePinBody {
    current_pin: Option<String>,
}

#[derive(Serialize)]
struct RotatePinResponse {
    pin: String,
}

pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(presenter_page))
        .route("/receiver", get(receiver_page))
        .route("/static/style.css", get(style_css))
        .route("/static/presenter.js", get(presenter_js))
        .route("/static/receiver.js", get(receiver_js))
        .route("/static/pdf.min.js", get(pdf_js))
        .route("/static/pdf.worker.min.js", get(pdf_worker_js))
        .route("/ws", get(signaling::ws_handler))
        .route("/api/info", get(api_info))
        .route("/api/qr", get(api_qr))
        .route("/api/pin/rotate", post(api_pin_rotate))
        .with_state(state)
}

async fn presenter_page() -> Html<&'static str> {
    Html(PRESENTER_HTML)
}

async fn receiver_page() -> Html<&'static str> {
    Html(RECEIVER_HTML)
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
    Json(InfoResponse {
        https_port: state.https_port,
        http_port: state.http_port,
        interfaces: state.interfaces.clone(),
        is_local: addr.ip().is_loopback(),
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

async fn api_qr(Query(query): Query<QrQuery>) -> Response {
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
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> Response {
    let authorized = if addr.ip().is_loopback() {
        true
    } else if !body.is_empty() {
        match serde_json::from_slice::<RotatePinBody>(&body) {
            Ok(parsed) => match parsed.current_pin {
                Some(ref pin) => state.verify_pin(pin).await,
                None => false,
            },
            Err(_) => false,
        }
    } else {
        false
    };

    if !authorized {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "PIN saat ini diperlukan untuk mengganti PIN dari perangkat jaringan." })),
        )
            .into_response();
    }

    let new_pin = state.rotate_pin().await;
    (StatusCode::OK, Json(RotatePinResponse { pin: new_pin })).into_response()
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
}

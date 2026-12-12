mod cert;
mod files;
mod network;
mod signaling;
mod state;
mod web;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum_server::tls_rustls::RustlsConfig;
use clap::Parser;
use state::AppState;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(
    name = "wallcast",
    version,
    about = "WallCast - Aplikasi Share Screen LAN ringan untuk Command Center & presentasi lokal"
)]
struct Cli {
    /// Port HTTPS untuk halaman presenter & WebRTC signaling
    #[arg(long, default_value_t = 8443)]
    port: u16,

    /// Port HTTP lokal untuk membuka layar penerima tanpa peringatan SSL
    #[arg(long, default_value_t = 8080)]
    http_port: u16,

    /// Tentukan PIN presenter awal (default: 6 digit acak)
    #[arg(long)]
    pin: Option<String>,

    /// Tentukan PIN penonton LAN awal (default: 6 digit acak berbeda dari PIN presenter)
    #[arg(long)]
    viewer_pin: Option<String>,

    /// Jangan otomatis membuka browser saat aplikasi dijalankan
    #[arg(long, default_value_t = false)]
    no_open: bool,

    /// Folder tujuan penyimpanan file kiriman peserta (default: Downloads\WallCast_Files)
    #[arg(long)]
    upload_dir: Option<PathBuf>,

    /// Izinkan perangkat jaringan lain membuka Layar Penerima (dengan PIN)
    #[arg(long, default_value_t = false)]
    allow_remote_receivers: bool,

    /// Mode moderasi: setiap presenter baru selalu masuk STANDBY sampai dipilih operator
    #[arg(long, default_value_t = false)]
    require_approval: bool,

    /// Batas maksimal ukuran per kiriman file dalam MB (default: 100 MB)
    #[arg(long, default_value_t = 100)]
    max_upload_mb: u64,
}

fn extract_host_without_port(host_header: Option<&str>, fallback: &str) -> String {
    let Some(raw) = host_header.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback.to_string();
    };
    if raw.starts_with('[') {
        if let Some(end) = raw.find(']') {
            return raw[..=end].to_string();
        }
    }
    raw.split(':').next().unwrap_or(fallback).to_string()
}

async fn http_loopback_or_redirect(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    if addr.ip().is_loopback() {
        let host_hdr = web::request_host(req.headers(), req.uri());
        if !web::is_loopback_host_header(host_hdr) {
            tracing::warn!(
                "Blocked loopback request with non-loopback host {:?} from {}",
                host_hdr,
                addr.ip()
            );
            return (
                StatusCode::FORBIDDEN,
                "Host header tidak diizinkan untuk akses lokal.",
            )
                .into_response();
        }
        return next.run(req).await;
    }

    let fallback_host = state
        .interfaces
        .first()
        .map(|i| i.ip.as_str())
        .unwrap_or("127.0.0.1");
    let host_header = web::request_host(req.headers(), req.uri());
    let candidate_host = extract_host_without_port(host_header, fallback_host);
    let host = if state.interfaces.iter().any(|i| i.ip == candidate_host) {
        candidate_host
    } else {
        fallback_host.to_string()
    };

    let raw_pq = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let path_and_query = if raw_pq.starts_with('/') && !raw_pq.starts_with("//") {
        raw_pq
    } else {
        "/"
    };

    let target = format!("https://{host}:{}{path_and_query}", state.https_port);
    Redirect::temporary(&target).into_response()
}

#[allow(clippy::too_many_arguments)]
fn print_startup_banner(
    receiver_url: &str,
    interfaces: &[network::NetworkInterface],
    https_port: u16,
    pin: &str,
    viewer_pin: &str,
    require_approval: bool,
    cert_sha256: &str,
    upload_dir: &std::path::Path,
) {
    println!("==============================================================");
    println!("  WallCast - Share Screen LAN & Command Center");
    println!("==============================================================");
    println!("  Layar Utama (Videowall) : {receiver_url}");
    let control_url = receiver_url.replace("/receiver", "/control");
    println!("  Panel Operator (Monitor1): {control_url}");
    if interfaces.is_empty() {
        println!("  Alamat Presenter (LAN)  : https://127.0.0.1:{https_port}");
    } else {
        for (idx, iface) in interfaces.iter().enumerate() {
            let label = if idx == 0 {
                "Alamat Presenter (Utama)"
            } else {
                "Alamat Presenter (Lain) "
            };
            println!(
                "  {label}: https://{}:{https_port}  [{}]",
                iface.ip, iface.name
            );
        }
    }
    println!("  PIN Presenter (6 digit) : {pin}");
    println!("  PIN Penonton (Read-Only): {viewer_pin}");
    println!(
        "  Moderasi Operator       : {}",
        if require_approval {
            "Aktif (Presenter baru selalu STANDBY)"
        } else {
            "Otomatis (Presenter pertama langsung LIVE)"
        }
    );
    println!(
        "  Sidik Jari TLS (SHA-256): {}",
        cert::format_short_fingerprint(cert_sha256)
    );
    println!("  SHA-256 Penuh           : {cert_sha256}");
    println!("  Folder File Masuk       : {}", upload_dir.display());
    println!("  Keamanan                : Rate-limit PIN + Drop-box privat + Lock sesi");
    println!("--------------------------------------------------------------");
    println!("  Tips Windows Firewall:");
    println!("  Jika muncul popup Windows Defender Firewall, klik 'Allow'");
    println!("  (Private & Public) agar laptop peserta dapat terhubung.");
    println!("  Tekan Ctrl+C untuk menghentikan server.");
    println!("==============================================================");
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "wallcast=info".into()),
        )
        .init();

    #[allow(deprecated)]
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("Failed to install rustls ring crypto provider");

    let cli = Cli::parse();
    let interfaces = network::discover_lan_interfaces();
    let lan_ips: Vec<String> = interfaces.iter().map(|i| i.ip.clone()).collect();

    let (cert_pem, key_pem) = match cert::load_or_generate_tls_pem(&lan_ips) {
        Ok(pair) => pair,
        Err(err) => {
            eprintln!("Gagal menyiapkan sertifikat TLS: {err}");
            std::process::exit(1);
        }
    };

    let cert_sha256 = match cert::cert_fingerprint_sha256(&cert_pem) {
        Ok(fp) => fp,
        Err(err) => {
            eprintln!("Gagal menghitung sidik jari sertifikat TLS: {err}");
            std::process::exit(1);
        }
    };

    let tls_config = match RustlsConfig::from_pem(cert_pem, key_pem).await {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("Gagal memuat konfigurasi TLS: {err}");
            std::process::exit(1);
        }
    };

    let upload_dir = cli.upload_dir.unwrap_or_else(files::default_upload_dir);
    let max_upload_bytes = cli.max_upload_mb.max(1).saturating_mul(1024 * 1024);
    let state = Arc::new(AppState::new(
        cli.port,
        cli.http_port,
        interfaces.clone(),
        cert_sha256.clone(),
        cli.pin,
        cli.viewer_pin,
        upload_dir.clone(),
        cli.allow_remote_receivers,
        cli.require_approval,
        max_upload_bytes,
        500 * 1024 * 1024,
        50,
    ));
    let initial_pin = state.current_pin().await;
    let initial_viewer_pin = state.current_viewer_pin().await;

    let https_router = web::build_router(state.clone());
    let http_router = web::build_router(state.clone()).layer(middleware::from_fn_with_state(
        state.clone(),
        http_loopback_or_redirect,
    ));

    let handle = axum_server::Handle::new();
    let shutdown_handle = handle.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            println!("\nMenghentikan WallCast...");
            shutdown_handle.graceful_shutdown(Some(Duration::from_secs(2)));
        }
    });

    // Bind HTTP listener for loopback zero-warning receiver + LAN redirect to HTTPS
    let http_addr = SocketAddr::from(([0, 0, 0, 0], cli.http_port));
    let mut receiver_url = format!("https://127.0.0.1:{}/receiver", cli.port);

    match std::net::TcpListener::bind(http_addr) {
        Ok(std_http_listener) => {
            receiver_url = format!("http://127.0.0.1:{}/receiver", cli.http_port);
            let http_handle = handle.clone();
            tokio::spawn(async move {
                if let Err(err) = axum_server::from_tcp(std_http_listener)
                    .handle(http_handle)
                    .serve(http_router.into_make_service_with_connect_info::<SocketAddr>())
                    .await
                {
                    tracing::warn!("HTTP listener stopped: {err}");
                }
            });
        }
        Err(err) => {
            tracing::warn!(
                "Port HTTP {} tidak tersedia ({err}); gunakan HTTPS untuk layar penerima.",
                cli.http_port
            );
        }
    }

    let https_addr = SocketAddr::from(([0, 0, 0, 0], cli.port));
    let std_https_listener = match std::net::TcpListener::bind(https_addr) {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("Gagal membuka port HTTPS {}: {err}", cli.port);
            std::process::exit(1);
        }
    };

    print_startup_banner(
        &receiver_url,
        &interfaces,
        cli.port,
        &initial_pin,
        &initial_viewer_pin,
        cli.require_approval,
        &cert_sha256,
        &upload_dir,
    );

    if !cli.no_open {
        let open_url = receiver_url.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if let Err(err) = open::that(&open_url) {
                tracing::warn!("Gagal membuka browser otomatis: {err}");
            }
        });
    }

    if let Err(err) = axum_server::from_tcp_rustls(std_https_listener, tls_config)
        .handle(handle)
        .serve(https_router.into_make_service_with_connect_info::<SocketAddr>())
        .await
    {
        eprintln!("Server HTTPS berhenti dengan error: {err}");
        std::process::exit(1);
    }
}

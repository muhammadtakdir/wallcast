use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const MAX_CERT_AGE: Duration = Duration::from_secs(180 * 24 * 60 * 60);

#[cfg(windows)]
fn cert_cache_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|local_app_data| {
        PathBuf::from(local_app_data)
            .join("wallcast")
            .join("certs")
    })
}

#[cfg(target_os = "macos")]
fn cert_cache_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join("Library")
            .join("Caches")
            .join("wallcast")
            .join("certs")
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn cert_cache_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("wallcast").join("certs"));
    }
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join(".cache")
            .join("wallcast")
            .join("certs")
    })
}

#[cfg(not(any(windows, unix)))]
fn cert_cache_dir() -> Option<PathBuf> {
    None
}

fn build_san_list(lan_ips: &[String]) -> Vec<String> {
    let mut sans = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    for ip in lan_ips {
        let trimmed = ip.trim();
        if !trimmed.is_empty() && !sans.iter().any(|s| s == trimmed) {
            sans.push(trimmed.to_string());
        }
    }
    sans.sort();
    sans
}

fn is_file_fresh(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    let Ok(age) = SystemTime::now().duration_since(modified) else {
        return false;
    };
    age < MAX_CERT_AGE
}

fn try_load_cached(dir: &Path, expected_sans: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let cert_path = dir.join("cert.pem");
    let key_path = dir.join("key.pem");
    let sans_path = dir.join("sans.txt");

    if !is_file_fresh(&cert_path) {
        return None;
    }

    let cached_sans = fs::read_to_string(&sans_path).ok()?;
    if cached_sans != expected_sans {
        return None;
    }

    let cert_pem = fs::read(&cert_path).ok()?;
    let key_pem = fs::read(&key_path).ok()?;
    if cert_pem.is_empty() || key_pem.is_empty() {
        return None;
    }

    Some((cert_pem, key_pem))
}

/// Generates or reuses a cached self-signed TLS certificate (PEM) covering localhost, 127.0.0.1, and LAN IPs.
pub fn generate_tls_pem(sans: &[String]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut params = CertificateParams::new(sans.to_vec())
        .map_err(|e| format!("Failed to build certificate SANs: {e}"))?;
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, "WallCast Local");
    params.distinguished_name = dn;

    let key_pair = KeyPair::generate().map_err(|e| format!("Failed to generate keypair: {e}"))?;
    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| format!("Failed to self-sign certificate: {e}"))?;

    Ok((
        cert.pem().into_bytes(),
        key_pair.serialize_pem().into_bytes(),
    ))
}

pub fn load_or_generate_tls_pem(lan_ips: &[String]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let sans = build_san_list(lan_ips);
    let sans_text = sans.join("\n");
    let cache_dir = cert_cache_dir();

    if let Some(ref dir) = cache_dir {
        if let Some(cached) = try_load_cached(dir, &sans_text) {
            tracing::info!("Reusing cached self-signed TLS certificate from {}", dir.display());
            return Ok(cached);
        }
    }

    let (cert_pem, key_pem) = generate_tls_pem(&sans)?;

    if let Some(ref dir) = cache_dir {
        if let Err(err) = fs::create_dir_all(dir) {
            tracing::warn!("Could not create cert cache dir {}: {err}", dir.display());
        } else {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
            }
            let _ = fs::write(dir.join("cert.pem"), &cert_pem);
            let key_path = dir.join("key.pem");
            let _ = fs::write(&key_path, &key_pem);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600));
            }
            let _ = fs::write(dir.join("sans.txt"), &sans_text);
        }
    }

    Ok((cert_pem, key_pem))
}

pub fn cert_fingerprint_sha256(cert_pem: &[u8]) -> Result<String, String> {
    let parsed =
        pem::parse(cert_pem).map_err(|e| format!("Gagal membaca sertifikat PEM: {e}"))?;
    let digest = ring::digest::digest(&ring::digest::SHA256, parsed.contents());
    let mut hex = String::with_capacity(64);
    for b in digest.as_ref() {
        hex.push_str(&format!("{b:02x}"));
    }
    Ok(hex)
}

pub fn format_short_fingerprint(sha256_hex: &str) -> String {
    let clean: String = sha256_hex
        .trim()
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(16)
        .collect();
    if clean.is_empty() {
        return String::new();
    }
    clean
        .as_bytes()
        .chunks(2)
        .filter_map(|c| std::str::from_utf8(c).ok())
        .map(|pair| pair.to_ascii_uppercase())
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_pem_with_san_ips() {
        let sans = build_san_list(&["192.168.1.50".to_string(), "10.0.0.5".to_string()]);
        let (cert_bytes, key_bytes) = generate_tls_pem(&sans).expect("cert generation succeeds");

        let cert_str = String::from_utf8(cert_bytes).expect("utf8 cert");
        let key_str = String::from_utf8(key_bytes).expect("utf8 key");

        assert!(cert_str.contains("-----BEGIN CERTIFICATE-----"));
        assert!(cert_str.contains("-----END CERTIFICATE-----"));
        assert!(key_str.contains("-----BEGIN PRIVATE KEY-----"));
        assert!(key_str.contains("-----END PRIVATE KEY-----"));
    }

    #[test]
    fn cache_roundtrip_matches_expected_sans() {
        let dir = std::env::temp_dir().join(format!("sharescreen_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let sans = build_san_list(&["192.168.10.20".to_string()]);
        let sans_text = sans.join("\n");
        let (cert, key) = generate_tls_pem(&sans).unwrap();

        fs::write(dir.join("cert.pem"), &cert).unwrap();
        fs::write(dir.join("key.pem"), &key).unwrap();
        fs::write(dir.join("sans.txt"), &sans_text).unwrap();

        let loaded = try_load_cached(&dir, &sans_text);
        assert_eq!(loaded, Some((cert, key)));
        assert!(try_load_cached(&dir, "localhost\n127.0.0.1").is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn computes_consistent_sha256_fingerprint_from_pem() {
        let sans = build_san_list(&["192.168.10.20".to_string()]);
        let (cert, _) = generate_tls_pem(&sans).unwrap();
        let fp1 = cert_fingerprint_sha256(&cert).expect("fp1");
        let fp2 = cert_fingerprint_sha256(&cert).expect("fp2");
        assert_eq!(fp1, fp2);
        assert_eq!(fp1.len(), 64);
        assert!(fp1.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

        let short_fp = format_short_fingerprint(&fp1);
        assert_eq!(short_fp.len(), 23); // 8 byte pairs + 7 colons
        assert!(short_fp.contains(':'));
    }
}

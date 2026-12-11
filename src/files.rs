use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SharedFile {
    pub id: String,
    pub name: String,
    pub saved_name: String,
    pub sender: String,
    pub size: u64,
    pub uploaded_at_ms: u64,
    pub can_open: bool,
    #[serde(skip)]
    pub path: PathBuf,
}

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

const BLOCKED_UPLOAD_EXTENSIONS: &[&str] = &[
    "exe",
    "msi",
    "msp",
    "mst",
    "bat",
    "cmd",
    "com",
    "pif",
    "cpl",
    "dll",
    "ocx",
    "sys",
    "drv",
    "scr",
    "hta",
    "ps1",
    "ps1xml",
    "ps2",
    "psm1",
    "psd1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "lnk",
    "url",
    "scf",
    "reg",
    "jar",
    "application",
    "appref-ms",
    "gadget",
    "inf",
    "ins",
    "isp",
    "msc",
    "library-ms",
    "searchconnector-ms",
    "website",
    "chm",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "docm",
    "xlsm",
    "pptm",
    "dotm",
    "xltm",
    "potm",
    "xlam",
    "ppam",
    "sldm",
    "iqy",
    "slk",
];

const SAFE_OPEN_ALLOWLIST: &[&str] = &[
    "pdf", "pptx", "ppt", "odp", "docx", "doc", "odt", "xlsx", "xls", "ods", "csv", "txt", "rtf",
    "md", "png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "mp4", "webm", "mkv", "mov",
    "avi", "wmv", "mp3", "wav", "m4a", "ogg", "aac",
];

pub fn default_upload_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .filter(|v| !v.is_empty())
    {
        PathBuf::from(home).join("Downloads").join("WallCast_Files")
    } else {
        PathBuf::from("WallCast_Files")
    }
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn prefix_if_windows_reserved(name: String) -> String {
    let stem = Path::new(&name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&name)
        .to_ascii_uppercase();

    if WINDOWS_RESERVED_NAMES.iter().any(|r| *r == stem) {
        format!("_{name}")
    } else {
        name
    }
}

pub fn sanitize_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("").trim();

    let cleaned: String = base
        .chars()
        .filter(|&c| {
            !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
        .collect();

    let trimmed = cleaned.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if trimmed.is_empty() {
        return "file".to_string();
    }

    let truncated = if trimmed.chars().count() <= 120 {
        trimmed.to_string()
    } else {
        let path = Path::new(trimmed);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty() && e.chars().count() <= 16);

        if let Some(ext) = ext {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
            let max_stem_chars = 120usize.saturating_sub(ext.chars().count() + 1).max(1);
            let truncated_stem: String = stem.chars().take(max_stem_chars).collect();
            let clean_stem =
                truncated_stem.trim_end_matches(|c: char| c.is_whitespace() || c == '.');
            let final_stem = if clean_stem.is_empty() {
                "file"
            } else {
                clean_stem
            };
            format!("{final_stem}.{ext}")
        } else {
            trimmed.chars().take(120).collect()
        }
    };

    prefix_if_windows_reserved(truncated)
}

pub fn is_upload_blocked(filename: &str) -> bool {
    let lower_name = filename.trim().to_ascii_lowercase();
    if lower_name == "desktop.ini" || lower_name == ".htaccess" {
        return true;
    }

    let ext = Path::new(&lower_name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");

    BLOCKED_UPLOAD_EXTENSIONS.contains(&ext)
}

pub fn is_safe_to_auto_open(filename: &str) -> bool {
    let Some(ext) = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
    else {
        return false;
    };

    SAFE_OPEN_ALLOWLIST.iter().any(|allowed| *allowed == ext)
}

pub fn is_path_within_dir(dir: &Path, candidate: &Path) -> bool {
    if candidate
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return false;
    }

    if let (Ok(canon_dir), Ok(canon_cand)) = (std::fs::canonicalize(dir), std::fs::canonicalize(candidate)) {
        return canon_cand.starts_with(&canon_dir);
    }

    candidate.starts_with(dir)
}

pub fn mark_downloaded_zone(path: &Path) {
    #[cfg(windows)]
    {
        let ads_path = format!("{}:Zone.Identifier", path.display());
        let _ = std::fs::write(ads_path, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

pub fn unique_destination(dir: &Path, sanitized_name: &str) -> (String, PathBuf) {
    let first_path = dir.join(sanitized_name);
    if !first_path.exists() {
        return (sanitized_name.to_string(), first_path);
    }

    let p = Path::new(sanitized_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = p.extension().and_then(|e| e.to_str());

    for n in 2u32..10_000 {
        let candidate_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({n}).{e}"),
            _ => format!("{stem} ({n})"),
        };
        let candidate_path = dir.join(&candidate_name);
        if !candidate_path.exists() {
            return (candidate_name, candidate_path);
        }
    }

    let fallback = format!("{stem}_{}.bin", now_millis());
    let fallback_path = dir.join(&fallback);
    (fallback, fallback_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn sanitizes_traversal_illegal_chars_and_reserved_names() {
        assert_eq!(sanitize_filename("../../evil:file?.pptx"), "evilfile.pptx");
        assert_eq!(sanitize_filename(r"C:\Users\Budi\slide*1.pdf"), "slide1.pdf");
        assert_eq!(sanitize_filename("   ...  "), "file");
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_filename("nul.pdf"), "_nul.pdf");
        assert_eq!(sanitize_filename("LPT1"), "_LPT1");

        let long_name = format!("{}.pptx", "a".repeat(150));
        let sanitized = sanitize_filename(&long_name);
        assert!(sanitized.chars().count() <= 120);
        assert!(sanitized.ends_with(".pptx"));
    }

    #[test]
    fn blocks_dangerous_uploads_and_enforces_open_allowlist() {
        assert!(is_upload_blocked("malware.exe"));
        assert!(is_upload_blocked("steal.lnk"));
        assert!(is_upload_blocked("macro.docm"));
        assert!(is_upload_blocked("macro.PPTM"));
        assert!(is_upload_blocked("Desktop.ini"));
        assert!(!is_upload_blocked("presentasi.pptx"));
        assert!(!is_upload_blocked("laporan.pdf"));
        assert!(!is_upload_blocked("arsip.zip"));

        assert!(!is_safe_to_auto_open("payload.exe"));
        assert!(!is_safe_to_auto_open("script.PS1"));
        assert!(!is_safe_to_auto_open("arsip.zip"));
        assert!(!is_safe_to_auto_open("page.html"));
        assert!(!is_safe_to_auto_open("no_extension"));
        assert!(is_safe_to_auto_open("presentasi.pptx"));
        assert!(is_safe_to_auto_open("laporan.pdf"));
        assert!(is_safe_to_auto_open("video.mp4"));
    }

    #[test]
    fn checks_directory_containment_and_unique_destinations() {
        let dir = std::env::temp_dir().join(format!("wallcast_files_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let (name1, path1) = unique_destination(&dir, "materi.pdf");
        assert_eq!(name1, "materi.pdf");
        fs::write(&path1, b"first").unwrap();
        assert!(is_path_within_dir(&dir, &path1));
        assert!(!is_path_within_dir(&dir, &dir.join("..").join("outside.pdf")));

        let (name2, path2) = unique_destination(&dir, "materi.pdf");
        assert_eq!(name2, "materi (2).pdf");
        fs::write(&path2, b"second").unwrap();

        let (name3, _) = unique_destination(&dir, "materi.pdf");
        assert_eq!(name3, "materi (3).pdf");

        let _ = fs::remove_dir_all(&dir);
    }
}

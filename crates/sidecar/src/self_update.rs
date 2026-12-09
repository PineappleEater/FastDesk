use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(target_os = "windows")]
use std::time::{Duration, SystemTime};

pub const GITHUB_REPO: &str = "PineappleEater/FastDesk";
pub const WIN_ZIP_ASSET_NAME: &str = "FastDesk-Windows-x64.zip";

const MAX_ZIP_ENTRIES: usize = 256;
const MAX_ZIP_TOTAL_UNCOMPRESSED: u64 = 256 * 1024 * 1024;
const ALLOWED_RELEASE_HOSTS: &[&str] = &[
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SelfUpdateStatus {
    pub running: bool,
    pub phase: String, // "idle" | "checking" | "downloading" | "verifying" | "applying" | "error"
    pub target_version: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub message: String,
    pub error: Option<String>,
}

impl Default for SelfUpdateStatus {
    fn default() -> Self {
        Self {
            running: false,
            phase: "idle".into(),
            target_version: String::new(),
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            message: String::new(),
            error: None,
        }
    }
}

pub struct SelfUpdateManager {
    in_flight: AtomicBool,
    status: Mutex<SelfUpdateStatus>,
}

impl SelfUpdateManager {
    pub fn new() -> Self {
        Self {
            in_flight: AtomicBool::new(false),
            status: Mutex::new(SelfUpdateStatus::default()),
        }
    }

    pub fn snapshot(&self) -> SelfUpdateStatus {
        self.status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    fn set_status(&self, mut next: SelfUpdateStatus) {
        next.running = !matches!(next.phase.as_str(), "idle" | "applying" | "error");
        if let Ok(mut g) = self.status.lock() {
            *g = next;
        }
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    fn set_error(&self, msg: String) {
        self.set_status(SelfUpdateStatus {
            running: false,
            phase: "error".into(),
            target_version: self.snapshot().target_version,
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            message: msg.clone(),
            error: Some(msg),
        });
        self.in_flight.store(false, Ordering::SeqCst);
    }
}

pub fn supports_silent_update() -> bool {
    #[cfg(target_os = "windows")]
    {
        std::env::args().any(|a| a == "--session-host")
            && fastdesk_host_win::is_running_as_system()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Strict semver tag check: `vMAJOR.MINOR.PATCH` with optional `-PRERELEASE`.
pub fn is_valid_release_tag(tag: &str) -> bool {
    let t = tag.trim();
    if t.len() < 6 || t.len() > 40 || !t.starts_with('v') {
        return false;
    }
    let body = &t[1..];
    if body.contains("..")
        || body.contains('/')
        || body.contains('\\')
        || body.contains('?')
        || body.contains('#')
    {
        return false;
    }
    let (core, pre) = match body.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (body, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    if let Some(p) = pre {
        if p.is_empty()
            || !p
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        {
            return false;
        }
    }
    true
}

/// Only allow official HTTPS GitHub URLs for PineappleEater/FastDesk releases and GitHub asset CDNs.
pub fn is_allowed_release_url(raw_url: &str) -> bool {
    let Some(rest) = raw_url.trim().strip_prefix("https://") else {
        return false;
    };
    let (host_port, path) = match rest.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    if host_port.is_empty() || host_port.contains('@') || host_port.contains(':') {
        return false;
    }
    let host = host_port.to_ascii_lowercase();
    if !ALLOWED_RELEASE_HOSTS.contains(&host.as_str()) {
        return false;
    }
    if host == "github.com" {
        return path.starts_with(&format!("/{GITHUB_REPO}/releases/"));
    }
    if host == "api.github.com" {
        return path.starts_with(&format!("/repos/{GITHUB_REPO}/releases"));
    }
    true
}

/// Parse exact 64-hex SHA-256 digest for `asset_name` from `SHA256SUMS.txt`.
pub fn parse_sha256_for_asset(sums_txt: &str, asset_name: &str) -> Option<String> {
    for line in sums_txt.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(file) = parts.next() else {
            continue;
        };
        let file_clean = file.trim_start_matches('*');
        if file_clean == asset_name
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Sanitize a ZIP entry name to a safe relative `PathBuf`, returning `Ok(None)` for directory entries.
pub fn sanitize_zip_entry_path(raw_name: &str) -> Result<Option<PathBuf>, String> {
    if raw_name.is_empty() {
        return Err("empty zip entry name".into());
    }
    if raw_name.chars().any(|c| c == '\0' || c.is_control() || c == ':') {
        return Err(format!("unsafe characters in zip entry: {raw_name:?}"));
    }
    if raw_name.starts_with('/') || raw_name.starts_with('\\') {
        return Err(format!("absolute path rejected in zip entry: {raw_name:?}"));
    }
    let is_dir = raw_name.ends_with('/') || raw_name.ends_with('\\');
    let norm = raw_name.replace('\\', "/");
    let trimmed = norm.trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(None);
    }
    let mut rel = PathBuf::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(format!("invalid path segment in zip entry: {raw_name:?}"));
        }
        rel.push(seg);
    }
    for comp in rel.components() {
        match comp {
            Component::Normal(_) => {}
            _ => return Err(format!("non-normal component in zip entry: {raw_name:?}")),
        }
    }
    if is_dir {
        Ok(None)
    } else {
        Ok(Some(rel))
    }
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let b = buf.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let b = buf.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Extract a ZIP archive safely into `dst_dir` in pure Rust without external shell tools.
/// Supports Stored (0) and Deflate (8), rejects path traversal, symlinks, encrypted entries, and bombs.
pub fn extract_zip_safely(zip_bytes: &[u8], dst_dir: &Path) -> Result<Vec<PathBuf>, String> {
    if zip_bytes.len() < 22 {
        return Err("zip archive too small".into());
    }
    let search_start = zip_bytes.len().saturating_sub(22 + 65_535);
    let mut eocd_pos: Option<usize> = None;
    for i in (search_start..=zip_bytes.len() - 22).rev() {
        if zip_bytes.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            let cmt_len = read_u16_le(zip_bytes, i + 20).unwrap_or(u16::MAX) as usize;
            if i + 22 + cmt_len == zip_bytes.len() {
                eocd_pos = Some(i);
                break;
            }
        }
    }
    let eocd = eocd_pos.ok_or_else(|| "missing ZIP EOCD record".to_string())?;
    let disk_num = read_u16_le(zip_bytes, eocd + 4).unwrap_or(1);
    let cd_disk = read_u16_le(zip_bytes, eocd + 6).unwrap_or(1);
    if disk_num != 0 || cd_disk != 0 {
        return Err("multi-disk zip archives are not supported".into());
    }
    let entry_count = read_u16_le(zip_bytes, eocd + 10).unwrap_or(0) as usize;
    if entry_count == 0 || entry_count > MAX_ZIP_ENTRIES {
        return Err(format!("zip entry count out of range ({entry_count})"));
    }
    let cd_size = read_u32_le(zip_bytes, eocd + 12).unwrap_or(0) as usize;
    let cd_off = read_u32_le(zip_bytes, eocd + 16).unwrap_or(0) as usize;
    let cd_end = cd_off
        .checked_add(cd_size)
        .ok_or_else(|| "zip central directory overflow".to_string())?;
    if cd_end > eocd {
        return Err("zip central directory extends past EOCD".into());
    }

    fs::create_dir_all(dst_dir).map_err(|e| format!("create extract dir: {e}"))?;

    let mut cur = cd_off;
    let mut total_uncompressed: u64 = 0;
    let mut extracted_files = Vec::new();

    for _ in 0..entry_count {
        if cur + 46 > cd_end || zip_bytes.get(cur..cur + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err("corrupt zip central directory header".into());
        }
        let flags = read_u16_le(zip_bytes, cur + 8).unwrap_or(0);
        if (flags & 0x0001) != 0 {
            return Err("encrypted zip entries are not supported".into());
        }
        let method = read_u16_le(zip_bytes, cur + 10).unwrap_or(u16::MAX);
        let expected_crc = read_u32_le(zip_bytes, cur + 16).unwrap_or(0);
        let comp_size = read_u32_le(zip_bytes, cur + 20).unwrap_or(u32::MAX);
        let uncomp_size = read_u32_le(zip_bytes, cur + 24).unwrap_or(u32::MAX);
        let name_len = read_u16_le(zip_bytes, cur + 28).unwrap_or(0) as usize;
        let extra_len = read_u16_le(zip_bytes, cur + 30).unwrap_or(0) as usize;
        let comment_len = read_u16_le(zip_bytes, cur + 32).unwrap_or(0) as usize;
        let ext_attr = read_u32_le(zip_bytes, cur + 38).unwrap_or(0);
        let local_off = read_u32_le(zip_bytes, cur + 42).unwrap_or(u32::MAX);

        if comp_size == u32::MAX || uncomp_size == u32::MAX || local_off == u32::MAX {
            return Err("ZIP64 entries are not supported".into());
        }
        if ((ext_attr >> 16) & 0o170000) == 0o120000 {
            return Err("symlink entries are rejected in zip archives".into());
        }

        let name_start = cur + 46;
        let name_end = name_start + name_len;
        let next_cur = name_end + extra_len + comment_len;
        if next_cur > cd_end {
            return Err("zip central directory entry truncated".into());
        }
        let name = std::str::from_utf8(&zip_bytes[name_start..name_end])
            .map_err(|_| "zip entry name is not valid UTF-8".to_string())?;
        cur = next_cur;

        let Some(rel_path) = sanitize_zip_entry_path(name)? else {
            let dir_path = dst_dir.join(
                name.trim_end_matches(['/', '\\'])
                    .replace('\\', "/"),
            );
            fs::create_dir_all(&dir_path).map_err(|e| format!("create dir: {e}"))?;
            continue;
        };

        total_uncompressed = total_uncompressed
            .checked_add(uncomp_size as u64)
            .ok_or_else(|| "zip uncompressed size overflow".to_string())?;
        if total_uncompressed > MAX_ZIP_TOTAL_UNCOMPRESSED {
            return Err(format!(
                "zip total uncompressed size exceeds limit ({total_uncompressed} > {MAX_ZIP_TOTAL_UNCOMPRESSED})"
            ));
        }

        let loff = local_off as usize;
        if loff + 30 > cd_off || zip_bytes.get(loff..loff + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
            return Err(format!("corrupt local file header for {name}"));
        }
        let lfh_name_len = read_u16_le(zip_bytes, loff + 26).unwrap_or(0) as usize;
        let lfh_extra_len = read_u16_le(zip_bytes, loff + 28).unwrap_or(0) as usize;
        let data_start = loff + 30 + lfh_name_len + lfh_extra_len;
        let data_end = data_start
            .checked_add(comp_size as usize)
            .ok_or_else(|| "zip local entry overflow".to_string())?;
        if data_end > cd_off {
            return Err(format!("zip data truncated for {name}"));
        }
        let comp_slice = &zip_bytes[data_start..data_end];

        let out_bytes: Vec<u8> = match method {
            0 => comp_slice.to_vec(),
            8 => {
                let mut dec = flate2::read::DeflateDecoder::new(Cursor::new(comp_slice))
                    .take((uncomp_size as u64).saturating_add(1));
                let mut buf = Vec::with_capacity((uncomp_size as usize).min(8 * 1024 * 1024));
                dec.read_to_end(&mut buf)
                    .map_err(|e| format!("deflate failed for {name}: {e}"))?;
                buf
            }
            other => {
                return Err(format!("unsupported zip compression method {other} for {name}"));
            }
        };

        if out_bytes.len() != uncomp_size as usize {
            return Err(format!(
                "zip size mismatch for {name}: expected {uncomp_size}, got {}",
                out_bytes.len()
            ));
        }
        let actual_crc = crc32_ieee(&out_bytes);
        if actual_crc != expected_crc {
            return Err(format!(
                "zip CRC mismatch for {name}: expected {expected_crc:#x}, got {actual_crc:#x}"
            ));
        }

        let out_path = dst_dir.join(&rel_path);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create parent dir: {e}"))?;
        }
        let mut f = fs::File::create(&out_path)
            .map_err(|e| format!("create file {}: {e}", out_path.display()))?;
        f.write_all(&out_bytes)
            .map_err(|e| format!("write file {}: {e}", out_path.display()))?;
        extracted_files.push(out_path);
    }

    Ok(extracted_files)
}

#[cfg(target_os = "windows")]
#[derive(Debug, Deserialize)]
struct LatestManifestAsset {
    name: String,
    #[serde(default)]
    sha256: Option<String>,
}

#[cfg(target_os = "windows")]
#[derive(Debug, Deserialize)]
struct LatestManifest {
    version: String,
    #[serde(default)]
    assets: Vec<LatestManifestAsset>,
}

#[cfg(target_os = "windows")]
#[derive(Debug, Serialize, Deserialize)]
struct ApplyStagedJob {
    priv_dir: String,
    stage_dir: String,
    target_dir: String,
    #[serde(default)]
    old_gui_pid: Option<u32>,
    #[serde(default)]
    relaunch_gui: bool,
}

#[derive(Debug, Deserialize, Default)]
pub struct SelfUpdateRequest {
    #[serde(default)]
    pub tag: Option<String>,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    #[serde(default)]
    pub old_gui_pid: Option<u32>,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    #[serde(default)]
    pub relaunch_gui: Option<bool>,
}

pub fn start_windows_self_update(
    mgr: Arc<SelfUpdateManager>,
    req: SelfUpdateRequest,
) -> Result<(), (axum::http::StatusCode, String)> {
    use axum::http::StatusCode;
    if !supports_silent_update() {
        return Err((
            StatusCode::BAD_REQUEST,
            "silent self-update is only available when running inside FastDeskService as SYSTEM".into(),
        ));
    }
    if let Some(ref raw_tag) = req.tag {
        if !is_valid_release_tag(raw_tag) {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("invalid release tag: {raw_tag:?}"),
            ));
        }
    }
    if mgr
        .in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err((
            StatusCode::CONFLICT,
            "self-update is already in progress".into(),
        ));
    }

    mgr.set_status(SelfUpdateStatus {
        running: true,
        phase: "checking".into(),
        target_version: req
            .tag
            .as_deref()
            .map(|t| t.trim_start_matches(['v', 'V']).to_string())
            .unwrap_or_default(),
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 5.0,
        message: "后台服务正在解析官方安装包与 SHA-256 校验值...".into(),
        error: None,
    });

    tokio::spawn(async move {
        #[cfg(target_os = "windows")]
        {
            if let Err(err) = run_windows_self_update_task(Arc::clone(&mgr), req).await {
                eprintln!("[FastDesk Service SelfUpdate] failed: {err}");
                mgr.set_error(err);
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (&mgr, req);
        }
    });

    Ok(())
}

#[cfg(target_os = "windows")]
fn build_pinned_github_client() -> Result<reqwest::Client, String> {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 8 {
            return attempt.error("too many redirects while downloading update");
        }
        let target = attempt.url().as_str().to_string();
        if is_allowed_release_url(&target) {
            attempt.follow()
        } else {
            attempt.error(format!("blocked redirect to untrusted URL: {target}"))
        }
    });
    reqwest::Client::builder()
        .redirect(policy)
        .user_agent("FastDesk-Service-Updater/1.0")
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| format!("build update http client: {e}"))
}

#[cfg(target_os = "windows")]
async fn run_windows_self_update_task(
    mgr: Arc<SelfUpdateManager>,
    req: SelfUpdateRequest,
) -> Result<(), String> {
    use futures_util::StreamExt;
    use sha2::{Digest, Sha256};

    let current_exe =
        std::env::current_exe().map_err(|e| format!("resolve current_exe: {e}"))?;
    let target_dir = current_exe
        .parent()
        .ok_or_else(|| "cannot resolve install directory".to_string())?
        .to_path_buf();

    let client = build_pinned_github_client()?;

    let mut manifest_sha: Option<String> = None;
    let tag = match req.tag {
        Some(t) => {
            if !is_valid_release_tag(&t) {
                return Err(format!("invalid release tag: {t}"));
            }
            t
        }
        None => {
            let latest_url = format!(
                "https://github.com/{GITHUB_REPO}/releases/latest/download/latest.json"
            );
            if !is_allowed_release_url(&latest_url) {
                return Err("disallowed manifest URL".into());
            }
            let manifest: LatestManifest = client
                .get(&latest_url)
                .send()
                .await
                .map_err(|e| format!("fetch latest.json: {e}"))?
                .error_for_status()
                .map_err(|e| format!("latest.json status: {e}"))?
                .json()
                .await
                .map_err(|e| format!("parse latest.json: {e}"))?;
            manifest_sha = manifest
                .assets
                .iter()
                .find(|a| a.name == WIN_ZIP_ASSET_NAME)
                .and_then(|a| a.sha256.clone());
            let clean_ver = manifest.version.trim().trim_start_matches(['v', 'V']);
            let t = format!("v{clean_ver}");
            if !is_valid_release_tag(&t) {
                return Err(format!("invalid release version in latest.json: {t}"));
            }
            t
        }
    };

    let target_version = tag.trim_start_matches(['v', 'V']).to_string();
    let sums_url =
        format!("https://github.com/{GITHUB_REPO}/releases/download/{tag}/SHA256SUMS.txt");
    let zip_url =
        format!("https://github.com/{GITHUB_REPO}/releases/download/{tag}/{WIN_ZIP_ASSET_NAME}");
    if !is_allowed_release_url(&sums_url) || !is_allowed_release_url(&zip_url) {
        return Err("disallowed download URL".into());
    }

    let sums_txt = client
        .get(&sums_url)
        .send()
        .await
        .map_err(|e| format!("fetch SHA256SUMS.txt: {e}"))?
        .error_for_status()
        .map_err(|e| format!("SHA256SUMS.txt status: {e}"))?
        .text()
        .await
        .map_err(|e| format!("read SHA256SUMS.txt: {e}"))?;

    let expected_sha = parse_sha256_for_asset(&sums_txt, WIN_ZIP_ASSET_NAME)
        .ok_or_else(|| format!("missing SHA256 entry for {WIN_ZIP_ASSET_NAME}"))?;
    if let Some(ref msha) = manifest_sha {
        let norm = msha.trim().trim_start_matches("sha256:").to_ascii_lowercase();
        if norm != expected_sha {
            return Err("latest.json SHA-256 disagrees with SHA256SUMS.txt".into());
        }
    }

    let temp_root = std::env::var_os("WINDIR")
        .map(|w| PathBuf::from(w).join("Temp"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Temp"));
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let rand_suffix: u32 = rand::random();
    let priv_dir = temp_root.join(format!("fastdesk-upd-{stamp}-{rand_suffix:08x}"));
    fastdesk_host_win::create_private_system_dir(&priv_dir)?;

    let res: Result<(), String> = async {
        let resp = client
            .get(&zip_url)
            .send()
            .await
            .map_err(|e| format!("download {WIN_ZIP_ASSET_NAME}: {e}"))?
            .error_for_status()
            .map_err(|e| format!("download status: {e}"))?;

        let total = resp.content_length().unwrap_or(0);
        let mut downloaded: u64 = 0;
        let mut zip_bytes = Vec::with_capacity((total as usize).min(96 * 1024 * 1024));
        let mut hasher = Sha256::new();
        let mut last_update = std::time::Instant::now();

        mgr.set_status(SelfUpdateStatus {
            running: true,
            phase: "downloading".into(),
            target_version: target_version.clone(),
            downloaded_bytes: 0,
            total_bytes: total,
            percent: 2.0,
            message: format!("后台服务正在下载 v{target_version} 更新包..."),
            error: None,
        });

        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| format!("read download stream: {e}"))?;
            if (zip_bytes.len() as u64).saturating_add(chunk.len() as u64) > MAX_ZIP_TOTAL_UNCOMPRESSED {
                return Err("downloaded update zip exceeds maximum allowed size".into());
            }
            hasher.update(&chunk);
            zip_bytes.extend_from_slice(&chunk);
            downloaded = zip_bytes.len() as u64;
            if last_update.elapsed() >= Duration::from_millis(90) {
                let pct = if total > 0 {
                    ((downloaded as f64 / total as f64) * 100.0).clamp(1.0, 99.0)
                } else {
                    50.0
                };
                mgr.set_status(SelfUpdateStatus {
                    running: true,
                    phase: "downloading".into(),
                    target_version: target_version.clone(),
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    percent: pct,
                    message: format!(
                        "后台服务正在下载 {:.1} MB / {:.1} MB",
                        downloaded as f64 / 1_048_576.0,
                        (total.max(downloaded)) as f64 / 1_048_576.0
                    ),
                    error: None,
                });
                last_update = std::time::Instant::now();
            }
        }

        mgr.set_status(SelfUpdateStatus {
            running: true,
            phase: "verifying".into(),
            target_version: target_version.clone(),
            downloaded_bytes: downloaded,
            total_bytes: total.max(downloaded),
            percent: 100.0,
            message: "正在校验官方 SHA-256 与解压更新包...".into(),
            error: None,
        });

        let actual_sha = hex::encode(hasher.finalize());
        if actual_sha != expected_sha {
            return Err(format!(
                "SHA-256 verification failed: expected {}, got {}",
                &expected_sha[..12],
                &actual_sha[..12]
            ));
        }

        let stage_dir = priv_dir.join("stage");
        let stage_c = stage_dir.clone();
        tokio::task::spawn_blocking(move || extract_zip_safely(&zip_bytes, &stage_c))
            .await
            .map_err(|e| format!("extract join: {e}"))??;

        let staged_sidecar = stage_dir.join("fastdesk-sidecar.exe");
        let staged_desktop = stage_dir.join("fastdesk-desktop.exe");
        if !staged_sidecar.is_file() || !staged_desktop.is_file() {
            return Err("extracted update package missing required binaries".into());
        }

        let job = ApplyStagedJob {
            priv_dir: priv_dir.to_string_lossy().to_string(),
            stage_dir: stage_dir.to_string_lossy().to_string(),
            target_dir: target_dir.to_string_lossy().to_string(),
            old_gui_pid: req.old_gui_pid,
            relaunch_gui: req.relaunch_gui.unwrap_or(true),
        };
        let job_path = priv_dir.join("apply.json");
        let job_bytes = serde_json::to_vec(&job).map_err(|e| format!("encode apply job: {e}"))?;
        fs::write(&job_path, job_bytes).map_err(|e| format!("write apply.json: {e}"))?;

        let helper_args = vec![
            "--apply-staged-update".to_string(),
            "--job".to_string(),
            job_path.to_string_lossy().to_string(),
        ];

        if let Err(breakaway_err) =
            fastdesk_host_win::spawn_detached_helper(&staged_sidecar, &helper_args, &priv_dir)
        {
            eprintln!(
                "[FastDesk Service SelfUpdate] breakaway helper spawn fell back to scheduled task ({breakaway_err})"
            );
            run_schtasks_helper_fallback(&staged_sidecar, &job_path)?;
        }

        mgr.set_status(SelfUpdateStatus {
            running: false,
            phase: "applying".into(),
            target_version,
            downloaded_bytes: downloaded,
            total_bytes: total.max(downloaded),
            percent: 100.0,
            message: "校验通过，后台服务正在静默替换并重启 FastDesk...".into(),
            error: None,
        });
        Ok(())
    }
    .await;

    if res.is_err() {
        let _ = fs::remove_dir_all(&priv_dir);
    }
    res
}

#[cfg(target_os = "windows")]
fn run_schtasks_helper_fallback(staged_sidecar: &Path, job_path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let task_cmd = format!(
        "\"{}\" --apply-staged-update --job \"{}\"",
        staged_sidecar.display(),
        job_path.display()
    );
    let create = std::process::Command::new("schtasks.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "/Create",
            "/TN",
            "FastDeskSelfUpdate",
            "/TR",
            &task_cmd,
            "/SC",
            "ONCE",
            "/ST",
            "00:00",
            "/RU",
            "SYSTEM",
            "/RL",
            "HIGHEST",
            "/F",
        ])
        .output()
        .map_err(|e| format!("schtasks /Create failed: {e}"))?;
    if !create.status.success() {
        return Err(format!(
            "schtasks /Create returned {}: {}",
            create.status,
            String::from_utf8_lossy(&create.stderr).trim()
        ));
    }
    let run = std::process::Command::new("schtasks.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/Run", "/TN", "FastDeskSelfUpdate"])
        .output()
        .map_err(|e| format!("schtasks /Run failed: {e}"))?;
    if !run.status.success() {
        return Err(format!(
            "schtasks /Run returned {}: {}",
            run.status,
            String::from_utf8_lossy(&run.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn append_update_diag(line: &str) {
    let dir = Path::new(r"C:\ProgramData\FastDesk");
    let _ = fs::create_dir_all(dir);
    let path = dir.join("update_diag.log");
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 1_048_576 {
            let _ = fs::remove_file(&path);
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let ts = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{ts}] {line}");
    }
}

#[cfg(target_os = "windows")]
fn copy_dir_recursive_with_retry(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("create dir {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("read_dir {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let s_path = entry.path();
        let d_path = dst.join(entry.file_name());
        let ftype = entry.file_type().map_err(|e| e.to_string())?;
        if ftype.is_dir() {
            copy_dir_recursive_with_retry(&s_path, &d_path)?;
        } else if ftype.is_file() {
            let mut last_err = String::new();
            let mut ok = false;
            for _ in 0..15 {
                match fs::copy(&s_path, &d_path) {
                    Ok(_) => {
                        ok = true;
                        break;
                    }
                    Err(e) => {
                        last_err = e.to_string();
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }
            if !ok {
                return Err(format!(
                    "copy {} -> {} failed: {last_err}",
                    s_path.display(),
                    d_path.display()
                ));
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn run_apply_staged_update_cli(args: &[String]) -> i32 {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    append_update_diag("apply helper started");

    let mut job_path: Option<PathBuf> = None;
    let mut stage_arg: Option<PathBuf> = None;
    let mut target_arg: Option<PathBuf> = None;
    let mut old_pid_arg: Option<u32> = None;
    let mut relaunch_arg = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--job" if i + 1 < args.len() => {
                job_path = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--stage" if i + 1 < args.len() => {
                stage_arg = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--target" if i + 1 < args.len() => {
                target_arg = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--old-gui-pid" if i + 1 < args.len() => {
                old_pid_arg = args[i + 1].parse().ok();
                i += 1;
            }
            "--relaunch-gui" => {
                relaunch_arg = true;
            }
            _ => {}
        }
        i += 1;
    }

    let job: ApplyStagedJob = if let Some(ref jp) = job_path {
        let Ok(raw) = fs::read_to_string(jp) else {
            append_update_diag(&format!("failed to read job file {}", jp.display()));
            return 2;
        };
        match serde_json::from_str(&raw) {
            Ok(j) => j,
            Err(e) => {
                append_update_diag(&format!("invalid job json: {e}"));
                return 2;
            }
        }
    } else if let (Some(st), Some(tg)) = (stage_arg, target_arg) {
        let priv_dir = st
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_string_lossy()
            .to_string();
        ApplyStagedJob {
            priv_dir,
            stage_dir: st.to_string_lossy().to_string(),
            target_dir: tg.to_string_lossy().to_string(),
            old_gui_pid: old_pid_arg,
            relaunch_gui: relaunch_arg,
        }
    } else {
        append_update_diag("missing --job or --stage/--target arguments");
        return 2;
    };

    let _ = std::process::Command::new("schtasks.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/Delete", "/TN", "FastDeskSelfUpdate", "/F"])
        .output();

    if job.old_gui_pid.is_some() {
        std::thread::sleep(Duration::from_millis(1000));
    }

    // Stop FastDeskService cleanly and wait for STOPPED before terminating any leftover handles
    let _ = std::process::Command::new("sc.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["stop", "FastDeskService"])
        .output();
    for _ in 0..40 {
        let out = std::process::Command::new("sc.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["query", "FastDeskService"])
            .output();
        if let Ok(o) = out {
            let txt = String::from_utf8_lossy(&o.stdout);
            if txt.contains("STOPPED") || txt.contains("1060") {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    let k_desktop = fastdesk_host_win::kill_other_processes_by_name("fastdesk-desktop.exe");
    let k_old_desktop = fastdesk_host_win::kill_other_processes_by_name("FastDesk.exe");
    let k_engine = fastdesk_host_win::kill_other_processes_by_name("fastdesk-engine.exe");
    let k_sunshine = fastdesk_host_win::kill_other_processes_by_name("sunshine.exe");
    let k_sidecar = fastdesk_host_win::kill_other_processes_by_name("fastdesk-sidecar.exe");
    append_update_diag(&format!(
        "stopped service and processes: desktop={k_desktop} old={k_old_desktop} engine={k_engine} sunshine={k_sunshine} sidecar={k_sidecar}"
    ));
    std::thread::sleep(Duration::from_millis(300));

    let stage_dir = PathBuf::from(&job.stage_dir);
    let target_dir = PathBuf::from(&job.target_dir);
    if let Err(e) = copy_dir_recursive_with_retry(&stage_dir, &target_dir) {
        append_update_diag(&format!("copy failed: {e}"));
        let _ = std::process::Command::new("sc.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["start", "FastDeskService"])
            .output();
        return 3;
    }

    let _ = fs::remove_file(target_dir.join("FastDesk.exe"));
    let _ = fs::remove_file(target_dir.join("fastdesk-sidecar.exe.prev"));

    let legacy_pd_sidecar = Path::new(r"C:\ProgramData\FastDesk\fastdesk-sidecar.exe");
    let staged_sidecar = stage_dir.join("fastdesk-sidecar.exe");
    if legacy_pd_sidecar.is_file()
        && staged_sidecar.is_file()
        && !target_dir
            .to_string_lossy()
            .eq_ignore_ascii_case(r"C:\ProgramData\FastDesk")
    {
        let _ = fs::copy(&staged_sidecar, legacy_pd_sidecar);
    }

    let _ = std::process::Command::new("sc.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["start", "FastDeskService"])
        .output();
    for _ in 0..32 {
        let out = std::process::Command::new("sc.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["query", "FastDeskService"])
            .output();
        if let Ok(o) = out {
            let txt = String::from_utf8_lossy(&o.stdout);
            if txt.contains("RUNNING") {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    if job.relaunch_gui {
        let desktop_exe = target_dir.join("fastdesk-desktop.exe");
        match fastdesk_host_win::launch_as_active_console_user(&desktop_exe, &[], &target_dir) {
            Ok(()) => append_update_diag("relaunched desktop GUI in active user session"),
            Err(e) => append_update_diag(&format!("relaunch GUI note: {e}")),
        }
    }

    let priv_dir = PathBuf::from(&job.priv_dir);
    if let Some(jp) = job_path {
        let _ = fs::remove_file(jp);
    }
    let _ = fastdesk_host_win::schedule_delete_on_reboot(&staged_sidecar);
    let _ = fastdesk_host_win::schedule_delete_on_reboot(&stage_dir);
    let _ = fastdesk_host_win::schedule_delete_on_reboot(&priv_dir);
    append_update_diag("apply helper finished successfully");
    0
}

#[cfg(target_os = "windows")]
pub fn schedule_stale_update_cleanup() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(6));
        let temp_root = std::env::var_os("WINDIR")
            .map(|w| PathBuf::from(w).join("Temp"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Temp"));
        let Ok(entries) = fs::read_dir(&temp_root) else {
            return;
        };
        let now = SystemTime::now();
        for entry in entries.flatten() {
            let name = entry.file_name();
            if !name.to_string_lossy().starts_with("fastdesk-upd-") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_dir() {
                continue;
            }
            let age_ok = meta
                .modified()
                .ok()
                .and_then(|m| now.duration_since(m).ok())
                .map(|d| d >= Duration::from_secs(5))
                .unwrap_or(true);
            if age_ok {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_test_zip_entry(
        out: &mut Vec<u8>,
        cd: &mut Vec<u8>,
        name: &str,
        payload: &[u8],
        deflate: bool,
        unix_mode: u32,
    ) {
        use flate2::{write::DeflateEncoder, Compression};
        let crc = crc32_ieee(payload);
        let (method, compressed) = if deflate {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
            enc.write_all(payload).unwrap();
            (8u16, enc.finish().unwrap())
        } else {
            (0u16, payload.to_vec())
        };
        let local_off = out.len() as u32;
        let name_bytes = name.as_bytes();
        // Local File Header
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&compressed);

        // Central Directory Header
        cd.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        cd.extend_from_slice(&0x031eu16.to_le_bytes()); // version made by (Unix)
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&(unix_mode << 16).to_le_bytes());
        cd.extend_from_slice(&local_off.to_le_bytes());
        cd.extend_from_slice(name_bytes);
    }

    fn finalize_test_zip(mut out: Vec<u8>, cd: Vec<u8>, entries: u16) -> Vec<u8> {
        let cd_off = out.len() as u32;
        let cd_len = cd.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&entries.to_le_bytes());
        out.extend_from_slice(&entries.to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn validates_release_tags_urls_and_sha256_sums() {
        assert!(is_valid_release_tag("v0.3.3"));
        assert!(is_valid_release_tag("v1.2.3-rc.1"));
        assert!(!is_valid_release_tag("0.3.3"));
        assert!(!is_valid_release_tag("v0.3.3/../evil"));
        assert!(!is_valid_release_tag("v0.3.3?foo=bar"));

        assert!(is_allowed_release_url(
            "https://github.com/PineappleEater/FastDesk/releases/download/v0.3.3/FastDesk-Windows-x64.zip"
        ));
        assert!(is_allowed_release_url(
            "https://objects.githubusercontent.com/github-production-release-asset/12345"
        ));
        assert!(!is_allowed_release_url(
            "http://github.com/PineappleEater/FastDesk/releases/download/v0.3.3/a.zip"
        ));
        assert!(!is_allowed_release_url(
            "https://github.com/OtherUser/FastDesk/releases/download/v0.3.3/a.zip"
        ));
        assert!(!is_allowed_release_url(
            "https://evil.example.com/FastDesk-Windows-x64.zip"
        ));
        assert!(!is_allowed_release_url(
            "https://github.com@evil.example.com/PineappleEater/FastDesk/releases/x"
        ));

        let sums = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  FastDesk-macOS-arm64.dmg\n\
                    0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef *FastDesk-Windows-x64.zip\n";
        assert_eq!(
            parse_sha256_for_asset(sums, WIN_ZIP_ASSET_NAME).as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(parse_sha256_for_asset(sums, "missing.zip"), None);
    }

    #[test]
    fn sanitize_zip_entry_path_blocks_traversal_and_extracts_store_and_deflate() {
        assert!(sanitize_zip_entry_path("../evil.exe").is_err());
        assert!(sanitize_zip_entry_path("sub/../../evil.exe").is_err());
        assert!(sanitize_zip_entry_path("/etc/passwd").is_err());
        assert!(sanitize_zip_entry_path(r"C:\Windows\evil.exe").is_err());
        assert_eq!(sanitize_zip_entry_path("engine/").unwrap(), None);
        assert_eq!(
            sanitize_zip_entry_path(r"engine\fastdesk-engine.exe").unwrap(),
            Some(PathBuf::from("engine").join("fastdesk-engine.exe"))
        );

        let mut raw = Vec::new();
        let mut cd = Vec::new();
        push_test_zip_entry(&mut raw, &mut cd, "fastdesk-sidecar.exe", b"STORED-BIN", false, 0o100755);
        push_test_zip_entry(
            &mut raw,
            &mut cd,
            r"engine\fastdesk-engine.exe",
            b"DEFLATED-ENGINE-PAYLOAD-REPEATED-REPEATED",
            true,
            0o100755,
        );
        let zip_ok = finalize_test_zip(raw, cd, 2);

        let dst = std::env::temp_dir().join(format!("fastdesk-zip-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dst);
        let files = extract_zip_safely(&zip_ok, &dst).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(fs::read(dst.join("fastdesk-sidecar.exe")).unwrap(), b"STORED-BIN");
        assert_eq!(
            fs::read(dst.join("engine").join("fastdesk-engine.exe")).unwrap(),
            b"DEFLATED-ENGINE-PAYLOAD-REPEATED-REPEATED"
        );
        let _ = fs::remove_dir_all(&dst);

        // Traversal inside ZIP must be rejected before writing anything
        let mut raw_bad = Vec::new();
        let mut cd_bad = Vec::new();
        push_test_zip_entry(&mut raw_bad, &mut cd_bad, "../escape.txt", b"nope", false, 0o100644);
        let zip_bad = finalize_test_zip(raw_bad, cd_bad, 1);
        assert!(extract_zip_safely(&zip_bad, &dst).is_err());
        let _ = fs::remove_dir_all(&dst);
    }
}

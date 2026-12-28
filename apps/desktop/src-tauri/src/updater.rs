use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

pub const DEFAULT_GITHUB_REPO: &str = "PineappleEater/FastDesk";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    /// The same notes by interface language ("en", "zh"). Empty for older releases.
    pub release_notes_by_lang: HashMap<String, String>,
    pub published_at: String,
    pub asset_name: String,
    pub download_url: String,
    pub asset_size: u64,
    pub asset_sha256: Option<String>,
    pub install_kind: String,
    pub install_target: String,
    pub is_installed_app: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UpdateProgressEvent {
    pub phase: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LatestManifest {
    pub version: String,
    #[serde(default)]
    pub release_url: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub notes_by_lang: HashMap<String, String>,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub assets: Vec<ManifestAsset>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ManifestAsset {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

pub fn current_app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn normalize_version(v: &str) -> String {
    v.trim().trim_start_matches(['v', 'V']).trim().to_string()
}

fn parse_semver_tuple(v: &str) -> (u64, u64, u64, bool) {
    let clean = normalize_version(v);
    let (core, prerelease) = match clean.split_once('-') {
        Some((c, pre)) => (c, !pre.trim().is_empty()),
        None => (clean.as_str(), false),
    };
    let mut parts = core.split('.');
    let major = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    // Stable release (prerelease == false -> true) sorts higher than prerelease of same core version
    (major, minor, patch, !prerelease)
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let cur = parse_semver_tuple(current);
    let cand = parse_semver_tuple(candidate);
    cand > cur
}

/// Detect how FastDesk is currently installed on disk and where updates should land.
pub fn detect_install_target() -> (String, PathBuf, bool) {
    #[cfg(target_os = "macos")]
    {
        if let Ok(exe) = std::env::current_exe() {
            for anc in exe.ancestors() {
                if let Some(ext) = anc.extension().and_then(|e| e.to_str()) {
                    if ext.eq_ignore_ascii_case("app") {
                        let s = anc.to_string_lossy();
                        // Never try to overwrite a mounted DMG (/Volumes/...) or Gatekeeper AppTranslocation bundle;
                        // redirect those updates cleanly into /Applications/FastDesk.app.
                        if s.starts_with("/Volumes/") || s.contains("/AppTranslocation/") {
                            break;
                        }
                        return ("macos-app".into(), anc.to_path_buf(), true);
                    }
                }
            }
        }
        (
            "macos-install-to-apps".into(),
            PathBuf::from("/Applications/FastDesk.app"),
            false,
        )
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let dir_str = dir.to_string_lossy().to_lowercase();
                let is_dev = dir_str.contains("\\target\\release")
                    || dir_str.contains("\\target\\debug");
                // Inno Setup installs always create unins000.exe (or unins001.exe); prefer the
                // official setup installer for those even when elevated or in a writable directory.
                let has_inno_uninstaller =
                    dir.join("unins000.exe").is_file() || dir.join("unins001.exe").is_file();
                if !is_dev && has_inno_uninstaller {
                    return ("windows-setup".into(), exe, true);
                }
                let probe = dir.join(".fastdesk_write_probe");
                let writable = if fs::write(&probe, b"ok").is_ok() {
                    let _ = fs::remove_file(&probe);
                    true
                } else {
                    false
                };
                if writable && !is_dev {
                    return ("windows-zip".into(), exe, true);
                } else if !is_dev {
                    return ("windows-setup".into(), exe, true);
                }
            }
        }
        let local_app = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("C:\\Program Files"))
            .join("Programs")
            .join("FastDesk")
            .join("fastdesk-desktop.exe");
        ("windows-setup".into(), local_app, false)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("./fastdesk-desktop"));
        ("linux-bin".into(), exe, false)
    }
}

pub fn select_platform_asset<'a>(
    assets: &'a [ManifestAsset],
    os: &str,
    arch: &str,
    prefer_windows_zip: bool,
) -> Option<(&'a ManifestAsset, &'static str)> {
    if os == "macos" {
        let want_arm = arch == "aarch64" || arch == "arm64";
        if want_arm {
            if let Some(a) = assets.iter().find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with(".dmg") && (n.contains("arm64") || n.contains("aarch64"))
            }) {
                return Some((a, "macos-dmg"));
            }
        } else if let Some(a) = assets.iter().find(|a| {
            let n = a.name.to_lowercase();
            n.ends_with(".dmg") && (n.contains("x64") || n.contains("x86_64"))
        }) {
            return Some((a, "macos-dmg"));
        }
        if let Some(a) = assets
            .iter()
            .find(|a| a.name.to_lowercase().ends_with(".dmg"))
        {
            return Some((a, "macos-dmg"));
        }
    } else if os == "windows" {
        if prefer_windows_zip {
            if let Some(a) = assets.iter().find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with(".zip") && n.contains("windows")
            }) {
                return Some((a, "windows-zip"));
            }
        }
        if let Some(a) = assets.iter().find(|a| {
            let n = a.name.to_lowercase();
            n.ends_with(".exe") && n.contains("setup")
        }) {
            return Some((a, "windows-setup"));
        }
        if let Some(a) = assets.iter().find(|a| {
            let n = a.name.to_lowercase();
            n.ends_with(".zip") && n.contains("windows")
        }) {
            return Some((a, "windows-zip"));
        }
    }
    None
}

fn clean_sha256(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let hex_part = s.strip_prefix("sha256:").unwrap_or(s).trim().to_lowercase();
    if hex_part.len() == 64 && hex_part.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hex_part)
    } else {
        None
    }
}

fn is_allowed_update_url(url: &reqwest::Url) -> bool {
    #[cfg(test)]
    {
        if url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "localhost")) {
            return true;
        }
    }
    if url.scheme() != "https" {
        return false;
    }
    if !matches!(url.port(), None | Some(443)) {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let h = host.to_ascii_lowercase();
    matches!(
        h.as_str(),
        "github.com"
            | "api.github.com"
            | "objects.githubusercontent.com"
            | "objects-origin.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com"
            | "codeload.github.com"
    )
}

fn validate_update_url_str(raw: &str) -> Result<reqwest::Url, String> {
    let parsed = reqwest::Url::parse(raw.trim()).map_err(|e| format!("无效的更新地址: {e}"))?;
    if !is_allowed_update_url(&parsed) {
        return Err(format!("拒绝不受信任的更新下载地址: {}", parsed.as_str()));
    }
    Ok(parsed)
}

fn build_http_client_with_proxy(proxy_url: Option<&reqwest::Url>) -> Result<Client, String> {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 6 {
            attempt.error("too many redirects")
        } else if is_allowed_update_url(attempt.url()) {
            attempt.follow()
        } else {
            attempt.error("blocked redirect to untrusted host or non-HTTPS URL")
        }
    });
    let mut builder = Client::builder()
        .user_agent(format!("FastDesk-Updater/{}", current_app_version()))
        .redirect(policy)
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(300));
    if let Some(pu) = proxy_url {
        let proxy = reqwest::Proxy::all(pu.as_str())
            .map_err(|e| format!("配置系统代理失败: {e}"))?;
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {e}"))
}

fn build_http_client() -> Result<Client, String> {
    build_http_client_with_proxy(None)
}

async fn fetch_manifest_with_proxy_fallback(repo: &str) -> Result<LatestManifest, String> {
    let client = build_http_client()?;
    match fetch_manifest_from_urls(&client, repo).await {
        Ok(m) => Ok(m),
        Err(first_err) => {
            if let Some(sys_proxy) = fastdesk_p2p::relay_proxy::detect_system_http_proxy() {
                if let Ok(proxy_client) = build_http_client_with_proxy(Some(&sys_proxy)) {
                    if let Ok(m) = fetch_manifest_from_urls(&proxy_client, repo).await {
                        return Ok(m);
                    }
                }
            }
            Err(first_err)
        }
    }
}

async fn fetch_manifest_from_urls(client: &Client, repo: &str) -> Result<LatestManifest, String> {
    #[cfg(debug_assertions)]
    if let Ok(custom_url) = std::env::var("FASTDESK_UPDATE_FEED_URL") {
        let trimmed = custom_url.trim();
        if !trimmed.is_empty() {
            let resp = client
                .get(trimmed)
                .send()
                .await
                .map_err(|e| format!("请求更新源失败: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("更新源返回 HTTP {}", resp.status()));
            }
            let text = resp.text().await.map_err(|e| e.to_string())?;
            return parse_manifest_or_github_json(&text, repo);
        }
    }

    // 1. Try CDN-backed `latest.json` first (zero GitHub REST API rate-limit on shared campus NATs)
    let cdn_url = format!("https://github.com/{repo}/releases/latest/download/latest.json");
    if let Ok(resp) = client.get(&cdn_url).send().await {
        if resp.status().is_success() {
            if let Ok(text) = resp.text().await {
                if let Ok(m) = parse_manifest_or_github_json(&text, repo) {
                    if !m.assets.is_empty() {
                        return Ok(m);
                    }
                }
            }
        }
    }

    // 2. Fallback to GitHub REST API `/releases/latest`
    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = client
        .get(&api_url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("连接 GitHub Releases 失败: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub Releases 返回 HTTP {}", resp.status()));
    }
    let text = resp.text().await.map_err(|e| e.to_string())?;
    parse_manifest_or_github_json(&text, repo)
}

pub fn parse_manifest_or_github_json(raw: &str, repo: &str) -> Result<LatestManifest, String> {
    if let Ok(m) = serde_json::from_str::<LatestManifest>(raw) {
        if !m.version.trim().is_empty() {
            return Ok(m);
        }
    }
    let gh: GhRelease =
        serde_json::from_str(raw).map_err(|e| format!("解析发行版本信息失败: {e}"))?;
    let ver = normalize_version(&gh.tag_name);
    let release_url = if gh.html_url.trim().is_empty() {
        format!("https://github.com/{repo}/releases/tag/{}", gh.tag_name)
    } else {
        gh.html_url
    };
    let assets = gh
        .assets
        .into_iter()
        .map(|a| ManifestAsset {
            name: a.name,
            url: a.browser_download_url,
            size: a.size,
            sha256: clean_sha256(a.digest.as_deref()),
        })
        .collect();
    Ok(LatestManifest {
        version: ver,
        release_url,
        notes: gh.body.unwrap_or_default().trim().to_string(),
        notes_by_lang: HashMap::new(),
        published_at: gh.published_at.unwrap_or_default(),
        assets,
    })
}

pub async fn check_for_updates_with_version(current_ver: &str) -> Result<AppUpdateInfo, String> {
    let manifest = fetch_manifest_with_proxy_fallback(DEFAULT_GITHUB_REPO).await?;
    let latest_ver = normalize_version(&manifest.version);
    let update_available = is_newer_version(current_ver, &latest_ver);

    let (base_kind, target_path, is_installed_app) = detect_install_target();
    let prefer_win_zip = base_kind == "windows-zip";

    let selected = select_platform_asset(
        &manifest.assets,
        std::env::consts::OS,
        std::env::consts::ARCH,
        prefer_win_zip,
    );

    let (asset_name, download_url, asset_size, asset_sha256, install_kind) = match selected {
        Some((asset, resolved_kind)) => (
            asset.name.clone(),
            asset.url.clone(),
            asset.size,
            clean_sha256(asset.sha256.as_deref()),
            if std::env::consts::OS == "macos" {
                base_kind
            } else {
                resolved_kind.to_string()
            },
        ),
        None => (
            String::new(),
            String::new(),
            0,
            None,
            base_kind,
        ),
    };

    let release_url = if manifest.release_url.trim().is_empty() {
        format!(
            "https://github.com/{DEFAULT_GITHUB_REPO}/releases/tag/v{}",
            latest_ver
        )
    } else {
        manifest.release_url
    };

    Ok(AppUpdateInfo {
        current_version: normalize_version(current_ver),
        latest_version: latest_ver,
        update_available,
        release_url,
        release_notes: manifest.notes,
        release_notes_by_lang: manifest.notes_by_lang,
        published_at: manifest.published_at,
        asset_name,
        download_url,
        asset_size,
        asset_sha256,
        install_kind,
        install_target: target_path.display().to_string(),
        is_installed_app,
    })
}

pub async fn download_and_verify_asset<F>(
    download_url: &str,
    asset_name: &str,
    expected_size: u64,
    expected_sha256: Option<&str>,
    dest_dir: &Path,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(UpdateProgressEvent),
{
    if download_url.trim().is_empty() {
        return Err("未找到适用于当前系统的更新安装包".into());
    }
    let validated_url = validate_update_url_str(download_url)?;
    let expected_hex = clean_sha256(expected_sha256)
        .ok_or_else(|| "更新清单缺少有效的 SHA-256 校验摘要，为确保安全已拒绝安装".to_string())?;
    fs::create_dir_all(dest_dir).map_err(|e| format!("创建临时更新目录失败: {e}"))?;
    let safe_name: String = asset_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe_name.is_empty() || safe_name == "." || safe_name == ".." || safe_name.contains("..") {
        return Err("更新安装包文件名非法".into());
    }
    let part_path = dest_dir.join(format!("{safe_name}.part"));
    let final_path = dest_dir.join(&safe_name);
    let _ = fs::remove_file(&part_path);

    let client = build_http_client()?;
    let mut resp = match client.get(validated_url.clone()).send().await {
        Ok(r) if r.status().is_success() => r,
        first => {
            let mut fallback = None;
            if let Some(sys_proxy) = fastdesk_p2p::relay_proxy::detect_system_http_proxy() {
                if let Ok(proxy_client) = build_http_client_with_proxy(Some(&sys_proxy)) {
                    if let Ok(r) = proxy_client.get(validated_url).send().await {
                        fallback = Some(r);
                    }
                }
            }
            match fallback {
                Some(r) => r,
                None => first.map_err(|e| format!("下载更新包失败: {e}"))?,
            }
        }
    };
    if !resp.status().is_success() {
        return Err(format!("下载服务器返回 HTTP {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(expected_size);
    let mut file = tokio::fs::File::create(&part_path)
        .await
        .map_err(|e| format!("写入更新临时文件失败: {e}"))?;

    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    on_progress(UpdateProgressEvent {
        phase: "downloading".into(),
        downloaded_bytes: 0,
        total_bytes: total,
        percent: 0.0,
        message: format!("正在下载 {safe_name}..."),
    });

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("读取更新数据流中断: {e}"))?
    {
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("写入磁盘失败: {e}"))?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;

        if last_emit.elapsed() >= Duration::from_millis(80) {
            let pct = if total > 0 {
                ((downloaded as f64 / total as f64) * 100.0).clamp(0.0, 99.9)
            } else {
                50.0
            };
            on_progress(UpdateProgressEvent {
                phase: "downloading".into(),
                downloaded_bytes: downloaded,
                total_bytes: total,
                percent: pct,
                message: format!(
                    "正在下载 {:.1} MB / {:.1} MB",
                    downloaded as f64 / 1_048_576.0,
                    (total.max(downloaded)) as f64 / 1_048_576.0
                ),
            });
            last_emit = Instant::now();
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);

    on_progress(UpdateProgressEvent {
        phase: "verifying".into(),
        downloaded_bytes: downloaded,
        total_bytes: total.max(downloaded),
        percent: 100.0,
        message: "正在校验安装包 SHA-256 完整性...".into(),
    });

    let actual_sha = hex::encode(hasher.finalize());
    if actual_sha != expected_hex {
        let _ = fs::remove_file(&part_path);
        return Err(format!(
            "安装包 SHA-256 校验不匹配（期望 {}…，实际 {}…），已拒绝安装",
            &expected_hex[..12],
            &actual_sha[..12]
        ));
    }

    let _ = fs::remove_file(&final_path);
    fs::rename(&part_path, &final_path).map_err(|e| format!("重命名安装包失败: {e}"))?;
    Ok(final_path)
}

#[cfg(target_os = "macos")]
pub fn stage_and_spawn_macos_update(dmg_path: &Path, target_app: &Path) -> Result<(), String> {
    let pid = std::process::id();
    let work_dir = std::env::temp_dir().join(format!("fastdesk-upd-{pid}"));
    let mnt_dir = work_dir.join("mnt");
    let stage_app = work_dir.join("FastDesk.app");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&mnt_dir).map_err(|e| format!("创建挂载目录失败: {e}"))?;

    let attach = Command::new("hdiutil")
        .args([
            "attach",
            "-nobrowse",
            "-readonly",
            "-mountpoint",
            &mnt_dir.to_string_lossy(),
            &dmg_path.to_string_lossy(),
        ])
        .output()
        .map_err(|e| format!("挂载 DMG 失败: {e}"))?;
    if !attach.status.success() {
        return Err(format!(
            "挂载 DMG 失败: {}",
            String::from_utf8_lossy(&attach.stderr).trim()
        ));
    }

    let mounted_app = mnt_dir.join("FastDesk.app");
    let copy_res = Command::new("ditto")
        .arg(&mounted_app)
        .arg(&stage_app)
        .output();

    let _ = Command::new("hdiutil")
        .args(["detach", &mnt_dir.to_string_lossy(), "-force"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let copy_out = copy_res.map_err(|e| format!("复制新版 FastDesk.app 失败: {e}"))?;
    if !copy_out.status.success()
        || !stage_app
            .join("Contents/MacOS/fastdesk-desktop")
            .is_file()
    {
        return Err("解压新版 FastDesk.app 不完整，已中止替换".into());
    }

    let _ = Command::new("xattr")
        .args(["-cr", &stage_app.to_string_lossy()])
        .status();

    let helper_path = work_dir.join("apply_update.sh");
    let script = r#"#!/bin/sh
OLD_PID="$1"
STAGE_APP="$2"
TARGET_APP="$3"
DMG_FILE="$4"
WORK_DIR="$5"

i=0
while kill -0 "$OLD_PID" 2>/dev/null && [ $i -lt 40 ]; do
  sleep 0.15
  i=$((i + 1))
done

pkill -u "$(id -u)" -x fastdesk-sidecar 2>/dev/null || true
sleep 0.2

TARGET_DIR="$(dirname "$TARGET_APP")"
NEW_APP="${TARGET_APP}.fdnew.$$"
BAK_APP="${TARGET_APP}.fdbak.$$"
SWAPPED=0

if [ -w "$TARGET_DIR" ] && { [ ! -e "$TARGET_APP" ] || [ -w "$TARGET_APP" ]; }; then
  rm -rf "$NEW_APP" "$BAK_APP" 2>/dev/null || true
  if ditto "$STAGE_APP" "$NEW_APP" 2>/dev/null && [ -x "$NEW_APP/Contents/MacOS/fastdesk-desktop" ]; then
    if [ ! -e "$TARGET_APP" ] || mv "$TARGET_APP" "$BAK_APP" 2>/dev/null; then
      if mv "$NEW_APP" "$TARGET_APP" 2>/dev/null && [ -x "$TARGET_APP/Contents/MacOS/fastdesk-desktop" ]; then
        rm -rf "$BAK_APP" 2>/dev/null || true
        SWAPPED=1
      else
        rm -rf "$TARGET_APP" 2>/dev/null || true
        [ -e "$BAK_APP" ] && mv "$BAK_APP" "$TARGET_APP" 2>/dev/null || true
      fi
    fi
  fi
  rm -rf "$NEW_APP" 2>/dev/null || true
fi

if [ "$SWAPPED" -ne 1 ]; then
  FD_STAGE_APP="$STAGE_APP" FD_TARGET_APP="$TARGET_APP" FD_NEW_APP="$NEW_APP" FD_BAK_APP="$BAK_APP" osascript \
    -e 'set s to quoted form of (system attribute "FD_STAGE_APP")' \
    -e 'set t to quoted form of (system attribute "FD_TARGET_APP")' \
    -e 'set n to quoted form of (system attribute "FD_NEW_APP")' \
    -e 'set b to quoted form of (system attribute "FD_BAK_APP")' \
    -e 'do shell script ("rm -rf " & n & " " & b & " && ditto " & s & " " & n & " && (if [ -e " & t & " ]; then mv " & t & " " & b & "; fi) && (if mv " & n & " " & t & "; then rm -rf " & b & " && xattr -cr " & t & "; else rm -rf " & n & "; mv " & b & " " & t & "; exit 1; fi)") with administrator privileges' >/dev/null 2>&1
fi

xattr -cr "$TARGET_APP" 2>/dev/null || true
open -n "$TARGET_APP"
rm -f "$DMG_FILE" 2>/dev/null || true
rm -rf "$WORK_DIR" 2>/dev/null || true
"#;
    fs::write(&helper_path, script).map_err(|e| format!("写入更新脚本失败: {e}"))?;

    Command::new("/bin/sh")
        .arg(&helper_path)
        .arg(pid.to_string())
        .arg(&stage_app)
        .arg(target_app)
        .arg(dmg_path)
        .arg(&work_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("启动后台替换进程失败: {e}"))?;

    Ok(())
}

#[cfg(target_os = "windows")]
pub fn stage_and_spawn_windows_update(
    pkg_path: &Path,
    install_kind: &str,
    target_exe: &Path,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let pid = std::process::id();
    let work_dir = std::env::temp_dir().join(format!("fastdesk-upd-{pid}"));
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).map_err(|e| format!("创建临时更新目录失败: {e}"))?;

    let helper_ps1 = work_dir.join("apply_update.ps1");

    if install_kind == "windows-zip" || pkg_path.extension().and_then(|s| s.to_str()) == Some("zip")
    {
        let stage_dir = work_dir.join("stage");
        fs::create_dir_all(&stage_dir).map_err(|e| e.to_string())?;
        let expand = Command::new("powershell.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .env("FD_PKG_PATH", pkg_path)
            .env("FD_STAGE_DIR", &stage_dir)
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                "Expand-Archive -LiteralPath $env:FD_PKG_PATH -DestinationPath $env:FD_STAGE_DIR -Force",
            ])
            .output()
            .map_err(|e| format!("解压 Windows 更新包失败: {e}"))?;
        if !expand.status.success() || !stage_dir.join("fastdesk-desktop.exe").is_file() {
            return Err("Windows 更新包内容不完整，已中止替换".into());
        }

        let target_dir = target_exe
            .parent()
            .ok_or("无法定位当前安装目录")?
            .to_path_buf();

        // Static ASCII PowerShell script with UTF-8 BOM; all paths passed via environment variables
        // so non-ASCII usernames or Unicode quotes cannot break PowerShell 5.1 parsing.
        let ps_body = "\u{FEFF}$ErrorActionPreference = 'SilentlyContinue'\r\n\
$oldPid = [int]$env:FD_OLD_PID\r\n\
for ($i = 0; $i -lt 45; $i++) {\r\n\
    if (-not (Get-Process -Id $oldPid -ErrorAction SilentlyContinue)) { break }\r\n\
    Start-Sleep -Milliseconds 150\r\n\
}\r\n\
$svcWasRunning = $false\r\n\
$svc = Get-Service -Name 'FastDeskService' -ErrorAction SilentlyContinue\r\n\
if ($svc -and ($svc.Status -eq 'Running')) {\r\n\
    $svcWasRunning = $true\r\n\
    sc.exe stop FastDeskService 2>$null | Out-Null\r\n\
    Start-Sleep -Milliseconds 600\r\n\
}\r\n\
$tasksToRestart = @()\r\n\
foreach ($tn in @('FastDeskSidecar', 'FastDeskSidecarUser')) {\r\n\
    $t = Get-ScheduledTask -TaskName $tn -ErrorAction SilentlyContinue\r\n\
    if ($t -and ($t.State -eq 'Running')) {\r\n\
        $tasksToRestart += $tn\r\n\
        Stop-ScheduledTask -TaskName $tn -ErrorAction SilentlyContinue\r\n\
    }\r\n\
}\r\n\
Get-Process -Name 'fastdesk-sidecar','fastdesk-engine','sunshine' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue\r\n\
Start-Sleep -Milliseconds 350\r\n\
$stage = $env:FD_STAGE_DIR\r\n\
$dst = $env:FD_DST_DIR\r\n\
New-Item -ItemType Directory -Force -Path $dst | Out-Null\r\n\
Get-ChildItem -LiteralPath $stage | ForEach-Object {\r\n\
    Copy-Item -Recurse -Force -LiteralPath $_.FullName -Destination (Join-Path $dst $_.Name)\r\n\
}\r\n\
$progSidecar = 'C:\\ProgramData\\FastDesk\\fastdesk-sidecar.exe'\r\n\
$newSidecar = Join-Path $stage 'fastdesk-sidecar.exe'\r\n\
if ((Test-Path -LiteralPath $progSidecar) -and (Test-Path -LiteralPath $newSidecar)) {\r\n\
    Copy-Item -Force -LiteralPath $newSidecar -Destination $progSidecar -ErrorAction SilentlyContinue\r\n\
}\r\n\
if ($svcWasRunning) {\r\n\
    sc.exe start FastDeskService 2>$null | Out-Null\r\n\
}\r\n\
foreach ($tn in $tasksToRestart) {\r\n\
    Start-ScheduledTask -TaskName $tn -ErrorAction SilentlyContinue\r\n\
}\r\n\
Start-Process -FilePath (Join-Path $dst 'fastdesk-desktop.exe')\r\n\
Remove-Item -Force -LiteralPath $env:FD_PKG_PATH -ErrorAction SilentlyContinue\r\n\
Remove-Item -Recurse -Force -LiteralPath $env:FD_WORK_DIR -ErrorAction SilentlyContinue\r\n";
        fs::write(&helper_ps1, ps_body.as_bytes()).map_err(|e| e.to_string())?;

        Command::new("powershell.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .env("FD_OLD_PID", pid.to_string())
            .env("FD_STAGE_DIR", &stage_dir)
            .env("FD_DST_DIR", &target_dir)
            .env("FD_PKG_PATH", pkg_path)
            .env("FD_WORK_DIR", &work_dir)
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
                &helper_ps1.to_string_lossy(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("启动 Windows 更新助手失败: {e}"))?;
        return Ok(());
    } else {
        let ps_body = "\u{FEFF}$ErrorActionPreference = 'SilentlyContinue'\r\n\
$oldPid = [int]$env:FD_OLD_PID\r\n\
for ($i = 0; $i -lt 45; $i++) {\r\n\
    if (-not (Get-Process -Id $oldPid -ErrorAction SilentlyContinue)) { break }\r\n\
    Start-Sleep -Milliseconds 150\r\n\
}\r\n\
Start-Process -FilePath $env:FD_PKG_PATH -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CLOSEAPPLICATIONS' -Wait\r\n\
$targetExe = $env:FD_TARGET_EXE\r\n\
if (Test-Path -LiteralPath $targetExe) {\r\n\
    Start-Process -FilePath $targetExe\r\n\
} elseif (Test-Path -LiteralPath \"$env:ProgramFiles\\FastDesk\\fastdesk-desktop.exe\") {\r\n\
    Start-Process -FilePath \"$env:ProgramFiles\\FastDesk\\fastdesk-desktop.exe\"\r\n\
}\r\n\
Remove-Item -Force -LiteralPath $env:FD_PKG_PATH -ErrorAction SilentlyContinue\r\n\
Remove-Item -Recurse -Force -LiteralPath $env:FD_WORK_DIR -ErrorAction SilentlyContinue\r\n";
        fs::write(&helper_ps1, ps_body.as_bytes()).map_err(|e| e.to_string())?;
    }

    Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .env("FD_OLD_PID", pid.to_string())
        .env("FD_PKG_PATH", pkg_path)
        .env("FD_TARGET_EXE", target_exe)
        .env("FD_WORK_DIR", &work_dir)
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
            &helper_ps1.to_string_lossy(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("启动 Windows 更新助手失败: {e}"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prereleases() {
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.2.0", "0.10.0"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.3.0", "0.2.9"));
        assert!(is_newer_version("0.2.0-rc.1", "0.2.0"));
        assert!(!is_newer_version("0.2.0", "0.2.0-beta.1"));
    }

    #[test]
    fn select_asset_picks_macos_dmg_and_windows_zip_or_setup() {
        let assets = vec![
            ManifestAsset {
                name: "FastDesk-macOS-arm64.dmg".into(),
                url: "https://example.com/mac.dmg".into(),
                size: 100,
                sha256: None,
            },
            ManifestAsset {
                name: "FastDesk-Windows-x64.zip".into(),
                url: "https://example.com/win.zip".into(),
                size: 200,
                sha256: None,
            },
            ManifestAsset {
                name: "FastDesk-Setup-x64.exe".into(),
                url: "https://example.com/win.exe".into(),
                size: 300,
                sha256: None,
            },
        ];

        let (mac, kind_m) = select_platform_asset(&assets, "macos", "aarch64", false).unwrap();
        assert_eq!(mac.name, "FastDesk-macOS-arm64.dmg");
        assert_eq!(kind_m, "macos-dmg");

        let (win_zip, kind_wz) = select_platform_asset(&assets, "windows", "x86_64", true).unwrap();
        assert_eq!(win_zip.name, "FastDesk-Windows-x64.zip");
        assert_eq!(kind_wz, "windows-zip");

        let (win_exe, kind_we) =
            select_platform_asset(&assets, "windows", "x86_64", false).unwrap();
        assert_eq!(win_exe.name, "FastDesk-Setup-x64.exe");
        assert_eq!(kind_we, "windows-setup");
    }

    #[test]
    fn manifest_notes_follow_the_interface_language_when_present() {
        let old = parse_manifest_or_github_json(
            r#"{"version":"0.3.19","notes":"both","assets":[]}"#,
            DEFAULT_GITHUB_REPO,
        )
        .unwrap();
        assert_eq!(old.notes, "both");
        assert!(old.notes_by_lang.is_empty());
        let new = parse_manifest_or_github_json(
            r#"{"version":"0.3.20","notes":"both","notes_by_lang":{"en":"English","zh":"中文"},"assets":[]}"#,
            DEFAULT_GITHUB_REPO,
        )
        .unwrap();
        assert_eq!(new.notes_by_lang["en"], "English");
        assert_eq!(new.notes_by_lang["zh"], "中文");
    }

    #[test]
    fn parse_github_release_extracts_sha256_digest() {
        let sample = r#"{
            "tag_name": "v0.3.1",
            "html_url": "https://github.com/PineappleEater/FastDesk/releases/tag/v0.3.1",
            "body": "- Added one-click self updater",
            "published_at": "2026-12-07T00:00:00Z",
            "assets": [
                {
                    "name": "FastDesk-macOS-arm64.dmg",
                    "browser_download_url": "https://github.com/PineappleEater/FastDesk/releases/download/v0.3.1/FastDesk-macOS-arm64.dmg",
                    "size": 22544384,
                    "digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                }
            ]
        }"#;
        let parsed = parse_manifest_or_github_json(sample, DEFAULT_GITHUB_REPO).unwrap();
        assert_eq!(parsed.version, "0.3.1");
        assert_eq!(parsed.assets.len(), 1);
        assert_eq!(
            parsed.assets[0].sha256.as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
    }

    #[tokio::test]
    async fn streaming_download_verifies_sha256_and_rejects_tampered_payload() {
        let payload = b"fastdesk-self-update-binary-payload-v0.2.0";
        let valid_sha = hex::encode(Sha256::digest(payload));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for _ in 0..2 {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut req_buf = [0u8; 1024];
                    let _ = sock.read(&mut req_buf).await;
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(payload).await;
                }
            }
        });

        let tmp = std::env::temp_dir().join(format!("fd-upd-test-{}", std::process::id()));
        let url = format!("http://{addr}/FastDesk-Test.dmg");

        let mut phases = Vec::new();
        let ok_file = download_and_verify_asset(
            &url,
            "FastDesk-Test.dmg",
            payload.len() as u64,
            Some(&valid_sha),
            &tmp,
            |ev| phases.push(ev.phase),
        )
        .await
        .expect("valid sha256 must succeed");
        assert!(ok_file.is_file());
        assert!(phases.iter().any(|p| p == "downloading"));
        assert!(phases.iter().any(|p| p == "verifying"));

        let bad_res = download_and_verify_asset(
            &url,
            "FastDesk-Tampered.dmg",
            payload.len() as u64,
            Some("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"),
            &tmp,
            |_| {},
        )
        .await;
        assert!(bad_res.is_err());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    #[ignore]
    async fn verify_live_github_release_feed() {
        let older = check_for_updates_with_version("0.1.0")
            .await
            .expect("live GitHub release check from 0.1.0 must succeed");
        println!("Live check (from 0.1.0): {older:#?}");
        assert!(older.update_available);
        assert_eq!(older.latest_version, env!("CARGO_PKG_VERSION"));
        assert!(!older.download_url.is_empty());

        let current = check_for_updates_with_version(env!("CARGO_PKG_VERSION"))
            .await
            .expect("live GitHub release check from current version must succeed");
        assert!(!current.update_available);
    }
}

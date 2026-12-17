#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use axum::{
    body::Bytes,
    extract::{
        ws::WebSocketUpgrade, ConnectInfo, DefaultBodyLimit, Path as AxumPath, Query, Request,
        State,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};

mod agent;
mod desktop_controls;
mod self_update;
mod terminal;
use base64::Engine;
use fastdesk_clipboard::{
    clipboard_change_seq, read_clipboard, write_clipboard_with_receipt, ClipboardPayload,
};
use fastdesk_p2p::crypto::workspace_keys;
use fastdesk_p2p::lan::LanBeacon;
use fastdesk_p2p::punch::PunchContext;
use fastdesk_p2p::rendezvous::announce_self_via;
use fastdesk_p2p::tunnel::{
    spawn_host_acceptor_full, CoreConnDispatcher, HostTunnelConfig, NodeOptions, P2pNode,
};
use fastdesk_proto::{
    normalize_relay_url, DeviceAnnouncement, OsKind, RelayServerEntry, WorkspaceConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

const NATIVE_HOST_PORT: u16 = 37989;
const NATIVE_FULL_PERM: u32 = 119_480_064;
const MAX_TRANSFER_BYTES: usize = 256 * 1024 * 1024;

fn default_auto_mode() -> String {
    "auto".into()
}

fn normalize_relay_selection_mode(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("manual") {
        "manual".into()
    } else {
        "auto".into()
    }
}

#[derive(Debug, Clone, Deserialize)]
struct SidecarConfig {
    #[serde(default = "default_listen")]
    listen: String,
    trust_token: String,
    #[serde(default = "default_engine_web_url")]
    engine_web_url: String,
    #[serde(default = "default_engine_user")]
    engine_user: String,
    #[serde(default)]
    engine_pass: String,
    #[serde(default = "fastdesk_proto::default_kdf_version")]
    kdf_version: u8,
    #[serde(default)]
    workspace_passphrase: String,
    #[serde(default)]
    rendezvous_url: String,
    #[serde(default)]
    relay_url: String,
    #[serde(default)]
    invite_code: String,
    #[serde(default)]
    direct_only: bool,
    #[serde(default = "default_true_flag")]
    enable_lan_mdns: bool,
    #[serde(default)]
    relay_servers: Vec<RelayServerEntry>,
    #[serde(default)]
    disabled_builtin_relays: Vec<String>,
    #[serde(default = "default_auto_mode")]
    relay_selection_mode: String,
    #[serde(default)]
    selected_relay_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SidecarP2pConfig {
    kdf_version: u8,
    workspace_passphrase: String,
    rendezvous_url: String,
    relay_url: String,
    invite_code: String,
    direct_only: bool,
    enable_lan_mdns: bool,
    trust_token: String,
    relay_servers: Vec<RelayServerEntry>,
    disabled_builtin_relays: Vec<String>,
    relay_selection_mode: String,
    selected_relay_url: String,
}

impl SidecarP2pConfig {
    fn from_sidecar_config(cfg: &SidecarConfig) -> Self {
        Self {
            kdf_version: cfg.kdf_version,
            workspace_passphrase: cfg.workspace_passphrase.trim().to_string(),
            rendezvous_url: cfg.rendezvous_url.trim().to_string(),
            relay_url: cfg.relay_url.trim().to_string(),
            invite_code: cfg.invite_code.trim().to_string(),
            direct_only: cfg.direct_only,
            enable_lan_mdns: cfg.enable_lan_mdns,
            trust_token: cfg.trust_token.clone(),
            relay_servers: cfg.relay_servers.clone(),
            disabled_builtin_relays: cfg.disabled_builtin_relays.clone(),
            relay_selection_mode: normalize_relay_selection_mode(&cfg.relay_selection_mode),
            selected_relay_url: normalize_relay_url(&cfg.selected_relay_url),
        }
    }

    fn to_workspace_relay_view(&self) -> WorkspaceConfig {
        WorkspaceConfig {
            kdf_version: self.kdf_version,
            passphrase: self.workspace_passphrase.clone(),
            rendezvous_url: self.rendezvous_url.clone(),
            relay_url: self.relay_url.clone(),
            invite_code: self.invite_code.clone(),
            direct_only: self.direct_only,
            enable_lan_mdns: self.enable_lan_mdns,
            relay_servers: self.relay_servers.clone(),
            disabled_builtin_relays: self.disabled_builtin_relays.clone(),
            relay_selection_mode: self.relay_selection_mode.clone(),
            selected_relay_url: self.selected_relay_url.clone(),
            ..Default::default()
        }
    }

    fn enabled_relay_servers(&self) -> Vec<RelayServerEntry> {
        self.to_workspace_relay_view().enabled_relay_servers()
    }

    fn relay_invites_map(&self) -> HashMap<String, String> {
        let mut map = HashMap::new();
        for entry in self.to_workspace_relay_view().all_relay_servers() {
            let norm = normalize_relay_url(&entry.url);
            let inv = entry.invite_code.trim().to_string();
            if !norm.is_empty() && !inv.is_empty() {
                map.insert(norm, inv);
            }
        }
        map
    }

    fn effective_relay_url(&self) -> Option<String> {
        if self.direct_only {
            return None;
        }
        self.to_workspace_relay_view().primary_relay_url()
    }

    fn effective_rendezvous_url(&self) -> String {
        let trimmed = self.rendezvous_url.trim();
        if trimmed.is_empty() {
            fastdesk_proto::DEFAULT_PUBLIC_RENDEZVOUS_URL.to_string()
        } else {
            trimmed.to_string()
        }
    }
}

fn default_engine_web_url() -> String {
    format!("https://127.0.0.1:{}", NATIVE_HOST_PORT + 1)
}

fn default_engine_user() -> String {
    "fastdesk".into()
}

fn default_true_flag() -> bool {
    true
}

fn default_listen() -> String {
    "0.0.0.0:27995".into()
}

#[derive(Debug, Clone, Serialize)]
struct PreviewResp {
    ok: bool,
    source: String,
    mime: String,
    data_base64: String,
    sha256: String,
}

struct SharedState {
    cfg: SidecarConfig,
    cfg_path: PathBuf,
    http: reqwest::Client,
    engine_managed: bool,
    host_paused: Arc<AtomicBool>,
    host_ctrl_tx: tokio::sync::watch::Sender<bool>,
    p2p_cfg_tx: tokio::sync::watch::Sender<SidecarP2pConfig>,
    p2p_cfg_lock: tokio::sync::Mutex<()>,
    #[cfg(target_os = "windows")]
    local_host_announcement: Arc<Mutex<Option<LocalHostAnnouncement>>>,
    #[cfg(target_os = "windows")]
    engine_child_pid: Arc<Mutex<Option<u32>>>,
    engine_cookie: tokio::sync::Mutex<Option<String>>,
    last_remote_clip_sha: Mutex<String>,
    last_local_clip_cache: Mutex<(Option<u64>, Option<ClipboardPayload>)>,
    clip_lock: tokio::sync::Mutex<()>,
    preview_cache: tokio::sync::Mutex<Option<(Instant, u32, PreviewResp)>>,
    transfer_sem: tokio::sync::Semaphore,
    terminals: terminal::TerminalManager,
    self_update: Arc<self_update::SelfUpdateManager>,
    #[cfg(target_os = "macos")]
    mac_host: Option<Arc<fastdesk_host_mac::MacHostHandle>>,
    #[cfg(target_os = "windows")]
    win_host: Option<Arc<fastdesk_host_win::WinHostHandle>>,
}

#[cfg(target_os = "windows")]
struct LocalHostAnnouncement {
    announcement: DeviceAnnouncement,
    direct_addrs: Box<dyn Fn() -> Vec<String> + Send + Sync>,
    p2p_config: tokio::sync::watch::Receiver<SidecarP2pConfig>,
    host_control: tokio::sync::watch::Receiver<bool>,
}

#[cfg(target_os = "windows")]
struct LocalHostAnnouncementPublisher(Arc<Mutex<Option<LocalHostAnnouncement>>>);

#[cfg(target_os = "windows")]
impl LocalHostAnnouncementPublisher {
    fn clear(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[cfg(target_os = "windows")]
impl Drop for LocalHostAnnouncementPublisher {
    fn drop(&mut self) {
        self.clear();
    }
}

async fn engine_login(st: &SharedState) -> Result<String, String> {
    if st.cfg.engine_pass.trim().is_empty() {
        return Err("embedded engine credentials not configured".into());
    }
    let url = format!("{}/api/login", st.cfg.engine_web_url.trim_end_matches('/'));
    let resp = st
        .http
        .post(&url)
        .json(&json!({
            "username": st.cfg.engine_user,
            "password": st.cfg.engine_pass,
        }))
        .send()
        .await
        .map_err(|e| format!("engine /api/login request failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("engine /api/login failed ({code}): {body}"));
    }
    let mut auth_cookie = None;
    for val in resp.headers().get_all(reqwest::header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            let first = s.split(';').next().unwrap_or("").trim();
            if first.starts_with("auth=") && first.len() > 5 {
                auth_cookie = Some(first.to_string());
                break;
            }
        }
    }
    let cookie = auth_cookie
        .ok_or_else(|| "engine /api/login did not return Set-Cookie: auth=...".to_string())?;
    *st.engine_cookie.lock().await = Some(cookie.clone());
    Ok(cookie)
}

async fn engine_request(
    st: &SharedState,
    method: reqwest::Method,
    path: &str,
    body: Option<&Value>,
) -> Result<reqwest::Response, String> {
    let url = format!("{}{}", st.cfg.engine_web_url.trim_end_matches('/'), path);
    for attempt in 0..2 {
        let cached_cookie = if attempt == 0 {
            st.engine_cookie.lock().await.clone()
        } else {
            None
        };
        let cookie_res = match cached_cookie {
            Some(c) => Ok(c),
            None => engine_login(st).await,
        };
        match cookie_res {
            Ok(cookie) => {
                let mut req = st
                    .http
                    .request(method.clone(), &url)
                    .header("Cookie", &cookie);
                if let Some(b) = body {
                    req = req.json(b);
                }
                let resp = req
                    .send()
                    .await
                    .map_err(|e| format!("engine {path} request failed: {e}"))?;
                if resp.status() == reqwest::StatusCode::UNAUTHORIZED && attempt == 0 {
                    *st.engine_cookie.lock().await = None;
                    continue;
                }
                return Ok(resp);
            }
            Err(_) if !st.cfg.engine_pass.trim().is_empty() => {
                let mut req = st
                    .http
                    .request(method.clone(), &url)
                    .basic_auth(&st.cfg.engine_user, Some(&st.cfg.engine_pass));
                if let Some(b) = body {
                    req = req.json(b);
                }
                return req
                    .send()
                    .await
                    .map_err(|e| format!("engine basic-auth {path} request failed: {e}"));
            }
            Err(e) => return Err(e),
        }
    }
    Err(format!("engine {path} unauthorized after re-login"))
}

#[cfg(target_os = "windows")]
mod embedded_engine {
    use super::*;
    use rand::RngCore;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub fn find_engine_exe() -> Option<PathBuf> {
        let names = ["fastdesk-engine.exe", "sunshine.exe"];
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                for name in names {
                    let p = dir.join("engine").join(name);
                    if p.exists() {
                        return Some(p);
                    }
                }
            }
        }
        let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
        for name in names {
            let shared = PathBuf::from(&pd)
                .join("FastDesk")
                .join("engine")
                .join(name);
            if shared.exists() {
                return Some(shared);
            }
        }
        None
    }

    fn gen_hex_secret(nbytes: usize) -> String {
        let mut buf = vec![0u8; nbytes];
        rand::thread_rng().fill_bytes(&mut buf);
        hex::encode(buf)
    }

    fn persist_engine_pass(cfg_path: &Path, pass: &str) {
        if let Ok(raw) = fs::read_to_string(cfg_path) {
            if let Ok(mut val) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("engine_pass".into(), Value::String(pass.to_string()));
                    obj.insert("engine_user".into(), Value::String("fastdesk".into()));
                    obj.insert(
                        "engine_web_url".into(),
                        Value::String(default_engine_web_url()),
                    );
                    if let Ok(pretty) = serde_json::to_string_pretty(&val) {
                        let _ = fs::write(cfg_path, pretty);
                    }
                }
            }
        }
    }

    pub fn kill_engine_by_pid(pid: u32) {
        let _ = std::process::Command::new("taskkill.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }

    pub fn prepare_and_start(
        engine_exe: PathBuf,
        cfg: &mut SidecarConfig,
        cfg_path: &Path,
        mut host_ctrl_rx: tokio::sync::watch::Receiver<bool>,
        active_pid: Arc<Mutex<Option<u32>>>,
    ) -> Result<(), String> {
        let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
        let conf_dir = PathBuf::from(&pd).join("FastDesk").join("engine-config");
        let cred_dir = conf_dir.join("credentials");
        fs::create_dir_all(&cred_dir).map_err(|e| format!("create engine-config dir: {e}"))?;

        if cfg.engine_pass.trim().is_empty() {
            let generated = gen_hex_secret(16);
            cfg.engine_pass = generated.clone();
            persist_engine_pass(cfg_path, &generated);
        }
        if cfg.engine_user.trim().is_empty() {
            cfg.engine_user = "fastdesk".into();
        }
        if cfg.engine_web_url.trim().is_empty() {
            cfg.engine_web_url = default_engine_web_url();
        }

        let apps_path = conf_dir.join("apps.json");
        if !apps_path.exists() {
            let apps = json!({
                "env": {},
                "apps": [
                    {
                        "name": "Desktop",
                        "image-path": "desktop.png",
                        "allow-client-commands": true
                    }
                ]
            });
            let _ = fs::write(
                &apps_path,
                serde_json::to_string_pretty(&apps).unwrap_or_default(),
            );
        }

        let state_path = conf_dir.join("engine_state.json");
        let creds_path = conf_dir.join("engine_creds.json");
        let pkey_path = cred_dir.join("cakey.pem");
        let cert_path = cred_dir.join("cacert.pem");
        let log_path = conf_dir.join("engine.log");
        let conf_path = conf_dir.join("engine.conf");

        // Seamlessly migrate legacy apollo_state.json / apollo_creds.json so paired clients stay paired.
        let legacy_state = conf_dir.join("apollo_state.json");
        if !state_path.exists() && legacy_state.is_file() {
            let _ = fs::copy(&legacy_state, &state_path);
        }
        let legacy_creds = conf_dir.join("apollo_creds.json");
        if !creds_path.exists() && legacy_creds.is_file() {
            let _ = fs::copy(&legacy_creds, &creds_path);
        }

        // Preserve existing FastDesk host TLS certificate across upgrades so paired clients
        // never hit a TOFU certificate fingerprint mismatch.
        if !cert_path.exists() && !pkey_path.exists() {
            let legacy_dir = PathBuf::from(&pd).join("FastDesk").join("host");
            let legacy_cert = legacy_dir.join("host.pem");
            let legacy_key = legacy_dir.join("host.key");
            if legacy_cert.is_file() && legacy_key.is_file() {
                let _ = fs::copy(&legacy_cert, &cert_path);
                let _ = fs::copy(&legacy_key, &pkey_path);
            }
        }

        let slash = |p: &Path| p.to_string_lossy().replace('\\', "/");
        let conf_text = format!(
            "port = {port}\n\
origin_web_ui_allowed = pc\n\
upnp = disabled\n\
hide_tray_controls = enabled\n\
hevc_mode = 0\n\
av1_mode = 0\n\
fec_percentage = 20\n\
double_refreshrate = enabled\n\
headless_mode = disabled\n\
lan_encryption_mode = 0\n\
wan_encryption_mode = 1\n\
dd_configuration_option = ensure_only_display\n\
dd_config_revert_on_disconnect = enabled\n\
min_log_level = info\n\
sunshine_name = {name}\n\
file_apps = {apps}\n\
file_state = {state}\n\
credentials_file = {creds}\n\
pkey = {pkey}\n\
cert = {cert}\n\
log_path = {log}\n",
            port = NATIVE_HOST_PORT,
            name = local_hostname(),
            apps = slash(&apps_path),
            state = slash(&state_path),
            creds = slash(&creds_path),
            pkey = slash(&pkey_path),
            cert = slash(&cert_path),
            log = slash(&log_path),
        );
        fs::write(&conf_path, conf_text).map_err(|e| format!("write apollo.conf: {e}"))?;

        let engine_dir = engine_exe
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

        // Seed or sync headless Web API credentials cleanly before spawning daemon.
        // IMPORTANT: `<conf_path>` MUST come BEFORE `--creds` so Apollo loads `credentials_file`
        // from apollo.conf instead of writing to its default working-directory config path.
        let _ = std::process::Command::new(&engine_exe)
            .current_dir(&engine_dir)
            .arg(&conf_path)
            .arg("--creds")
            .arg(&cfg.engine_user)
            .arg(&cfg.engine_pass)
            .creation_flags(CREATE_NO_WINDOW)
            .status();

        // Spawn supervised background child bound to a Kill-On-Close Job Object
        // with log rotation (>10 MiB), crash backoff (2s -> 30s), and instant pause/resume.
        let log_for_rot = log_path.clone();
        tokio::spawn(async move {
            const MAX_ENGINE_LOG_BYTES: u64 = 10 * 1024 * 1024;
            let mut backoff_secs: u64 = 2;
            loop {
                while !*host_ctrl_rx.borrow() {
                    if host_ctrl_rx.changed().await.is_err() {
                        return;
                    }
                    backoff_secs = 2;
                }
                if let Ok(meta) = fs::metadata(&log_for_rot) {
                    if meta.len() > MAX_ENGINE_LOG_BYTES {
                        let old = log_for_rot.with_extension("log.old");
                        let _ = fs::remove_file(&old);
                        let _ = fs::rename(&log_for_rot, &old);
                    }
                }
                let started = std::time::Instant::now();
                let spawn_res = std::process::Command::new(&engine_exe)
                    .current_dir(&engine_dir)
                    .arg(&conf_path)
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn();
                match spawn_res {
                    Ok(mut child) => {
                        let pid = child.id();
                        if let Ok(mut g) = active_pid.lock() {
                            *g = Some(pid);
                        }
                        let raw_handle = child.as_raw_handle() as *mut std::ffi::c_void;
                        let _ = fastdesk_host_win::assign_kill_on_close(raw_handle);
                        println!(
                            "FastDesk Embedded Streaming Engine started (pid={}, port={})",
                            pid, NATIVE_HOST_PORT
                        );
                        let _ = tokio::task::spawn_blocking(move || child.wait()).await;
                        if let Ok(mut g) = active_pid.lock() {
                            if *g == Some(pid) {
                                *g = None;
                            }
                        }
                        if !*host_ctrl_rx.borrow() {
                            println!("FastDesk Embedded Streaming Engine paused by desktop client");
                            backoff_secs = 2;
                            continue;
                        }
                        if started.elapsed() >= Duration::from_secs(30) {
                            backoff_secs = 2;
                        }
                        eprintln!(
                            "FastDesk Embedded Streaming Engine exited; restarting in {}s...",
                            backoff_secs
                        );
                    }
                    Err(e) => {
                        eprintln!(
                            "FastDesk Embedded Streaming Engine spawn failed: {e}; retrying in {}s...",
                            backoff_secs
                        );
                    }
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                    _ = host_ctrl_rx.changed() => {
                        backoff_secs = 2;
                        continue;
                    }
                }
                if started.elapsed() < Duration::from_secs(30) {
                    backoff_secs = (backoff_secs * 2).min(30);
                }
            }
        });

        Ok(())
    }
}

fn config_path() -> PathBuf {
    if let Some(dir) = fastdesk_p2p::windows_user_host_dir() {
        return dir.join("sidecar.json");
    }
    if let Ok(p) = std::env::var("FASTDESK_SIDECAR_CONFIG") {
        return PathBuf::from(p);
    }
    #[cfg(target_os = "windows")]
    {
        let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
        PathBuf::from(pd).join("FastDesk").join("sidecar.json")
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        PathBuf::from(home).join("Library/Application Support/FastDesk/sidecar.json")
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Probe local loopback strictly for FastDesk's built-in native host (`:37989`).
/// External third-party servers (Apollo `:27989`, Sunshine `:47989`) are ignored.
fn detect_local_media_backend() -> (bool, &'static str, u16) {
    let addr: SocketAddr = ([127, 0, 0, 1], NATIVE_HOST_PORT).into();
    if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_ok() {
        return (true, "fastdesk-host", NATIVE_HOST_PORT);
    }
    (false, "none", NATIVE_HOST_PORT)
}

fn local_hostname() -> String {
    if let Ok(v) = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")) {
        let t = v.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
            .args(["--get", "LocalHostName"])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return s;
                }
            }
        }
    }
    #[cfg(unix)]
    {
        if let Ok(out) = std::process::Command::new("hostname").arg("-s").output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return s;
                }
            }
        }
    }
    "FastDeskHost".into()
}

fn check_auth(headers: &HeaderMap, expected_token: &str) -> Result<(), (StatusCode, Json<Value>)> {
    check_auth_with_query(headers, None, expected_token)
}

fn check_auth_with_query(
    headers: &HeaderMap,
    query_token: Option<&str>,
    expected_token: &str,
) -> Result<(), (StatusCode, Json<Value>)> {
    let expected_trimmed = expected_token.trim();
    if expected_trimmed.is_empty() {
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "sidecar trust_token not configured" })),
        ));
    }
    let bearer = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|val| val.strip_prefix("Bearer "));
    let x_token = headers
        .get("x-fastdesk-token")
        .and_then(|v| v.to_str().ok());
    let q_token = query_token.map(str::trim).filter(|s| !s.is_empty());

    let provided = bearer.or(x_token).or(q_token).ok_or_else(|| {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "missing Authorization Bearer, X-FastDesk-Token header, or token query parameter" })),
        )
    })?;

    if !constant_time_eq(provided.trim().as_bytes(), expected_trimmed.as_bytes()) {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid trust token" })),
        ));
    }
    Ok(())
}

fn local_username() -> Option<String> {
    #[cfg(target_os = "windows")]
    if let Some(u) = fastdesk_host_win::active_console_username() {
        return Some(u);
    }
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.ends_with('$'))
}

async fn health(State(st): State<Arc<SharedState>>) -> Json<Value> {
    let hostname = local_hostname();
    let paused = st.host_paused.load(Ordering::Relaxed);
    let (media_ready, media_engine, active_media_port, managed) = if paused {
        (false, "paused", NATIVE_HOST_PORT, st.engine_managed)
    } else {
        #[cfg(target_os = "macos")]
        {
            if let Some(ref h) = st.mac_host {
                (true, "fastdesk-host", h.media_port(), true)
            } else {
                let (r, e, p) = tokio::task::spawn_blocking(detect_local_media_backend)
                    .await
                    .unwrap_or((false, "none", NATIVE_HOST_PORT));
                (r, e, p, r && e == "fastdesk-host")
            }
        }
        #[cfg(target_os = "windows")]
        {
            if fastdesk_p2p::windows_user_host_dir().is_some() {
                let ready = st.local_host_announcement.lock().is_ok_and(|ann| {
                    ann.as_ref()
                        .is_some_and(|a| a.announcement.media_ready == Some(true))
                });
                (ready, "fastdesk-host", NATIVE_HOST_PORT, true)
            } else if let Some(ref h) = st.win_host {
                (true, "fastdesk-host", h.media_port(), true)
            } else {
                let (r, e, p) = tokio::task::spawn_blocking(detect_local_media_backend)
                    .await
                    .unwrap_or((false, "none", NATIVE_HOST_PORT));
                (r, e, p, st.engine_managed || (r && e == "fastdesk-host"))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let (r, e, p) = tokio::task::spawn_blocking(detect_local_media_backend)
                .await
                .unwrap_or((false, "none", NATIVE_HOST_PORT));
            (r, e, p, r && e == "fastdesk-host")
        }
    };
    #[cfg(target_os = "macos")]
    let (screen_recording_granted, accessibility_granted) = (
        mac_native::has_screen_capture_permission(),
        fastdesk_host_mac::has_accessibility_permission(),
    );
    #[cfg(not(target_os = "macos"))]
    let (screen_recording_granted, accessibility_granted) = (true, true);
    #[cfg(target_os = "windows")]
    let (
        mic_active,
        mic_virtual_cable,
        mic_target_device,
        mic_host_delay_us,
        mic_packets_rx,
        mic_frames_decoded,
        gamepad_driver_ready,
    ) = {
        let mic = fastdesk_host_win::mic_host::win_mic_telemetry();
        let gp = matches!(
            fastdesk_host_win::gamepad::vigembus_status(),
            Ok(fastdesk_host_win::gamepad::VigembusStatus::Running)
        );
        (
            mic.active,
            mic.virtual_cable_installed,
            mic.target_device,
            mic.estimated_host_delay_us,
            mic.packets_rx,
            mic.frames_decoded,
            gp,
        )
    };
    #[cfg(not(target_os = "windows"))]
    let (
        mic_active,
        mic_virtual_cable,
        mic_target_device,
        mic_host_delay_us,
        mic_packets_rx,
        mic_frames_decoded,
        gamepad_driver_ready,
    ) = (false, false, String::new(), 0u32, 0u64, 0u64, false);
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "hostname": hostname,
        "username": local_username(),
        "host_managed": managed,
        "host_mode": !paused,
        "host_paused": paused,
        "media_ready": media_ready,
        "media_engine": media_engine,
        "media_port": active_media_port,
        "screen_recording_granted": screen_recording_granted,
        "accessibility_granted": accessibility_granted,
        "supports_virtual_display": st.engine_managed,
        "supports_privacy_screen": st.engine_managed,
        "supports_workspace_kdf_v2": true,
        "supports_silent_update": self_update::supports_silent_update(),
        "mic_active": mic_active,
        "mic_virtual_cable": mic_virtual_cable,
        "mic_target_device": mic_target_device,
        "mic_host_delay_us": mic_host_delay_us,
        "mic_packets_rx": mic_packets_rx,
        "mic_frames_decoded": mic_frames_decoded,
        "gamepad_driver_ready": gamepad_driver_ready,
    }))
}

fn check_local_direct_only(
    peer: SocketAddr,
    headers: &HeaderMap,
) -> Result<(), (StatusCode, Json<Value>)> {
    if !peer.ip().is_loopback() || headers.contains_key("x-fastdesk-tunneled") {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "control is restricted to local desktop processes" })),
        ));
    }
    Ok(())
}

async fn get_local_host_announcement(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
) -> Result<Response, (StatusCode, Json<Value>)> {
    check_local_direct_only(peer, &headers).map_err(|(code, _)| {
        (
            code,
            Json(json!({ "error": "host announcement requires a direct loopback request" })),
        )
    })?;
    check_auth(&headers, &st.cfg.trust_token)?;
    #[cfg(target_os = "windows")]
    {
        let current = st
            .local_host_announcement
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let announcement = current
            .as_ref()
            .filter(|current| {
                !st.host_paused.load(Ordering::Acquire)
                    && matches!(current.p2p_config.has_changed(), Ok(false))
                    && matches!(current.host_control.has_changed(), Ok(false))
            })
            .ok_or_else(|| {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "local host P2P is not active" })),
                )
            })?;
        let mut live = announcement.announcement.clone();
        // This reads the exact node that supplied the endpoint ID, including
        // its current socket addresses after a network change.
        live.direct_addrs = (announcement.direct_addrs)();
        let mut response = Json(live).into_response();
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        Ok(response)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "local Windows host announcement is unavailable" })),
        ))
    }
}

async fn post_system_self_update(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<self_update::SelfUpdateRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_local_direct_only(peer, &headers)?;
    check_auth(&headers, &st.cfg.trust_token)?;
    match self_update::start_windows_self_update(Arc::clone(&st.self_update), req) {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err((code, msg)) => Err((code, Json(json!({ "error": msg })))),
    }
}

async fn get_system_self_update_status(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
) -> Result<Json<self_update::SelfUpdateStatus>, (StatusCode, Json<Value>)> {
    check_local_direct_only(peer, &headers)?;
    check_auth(&headers, &st.cfg.trust_token)?;
    Ok(Json(st.self_update.snapshot()))
}

#[derive(Deserialize, Default)]
struct HostStopReq {
    #[serde(default)]
    persist: bool,
}

fn host_paused_flag_path(cfg_path: &Path) -> PathBuf {
    cfg_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("host_paused.flag")
}

async fn host_stop(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    State(st): State<Arc<SharedState>>,
    body: Option<Json<HostStopReq>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_local_direct_only(peer, &headers)?;
    check_auth(&headers, &st.cfg.trust_token)?;
    st.host_paused.store(true, Ordering::SeqCst);
    let _ = st.host_ctrl_tx.send(false);
    if body.map(|b| b.0.persist).unwrap_or(false) {
        let _ = fs::write(host_paused_flag_path(&config_path()), b"1");
    }
    #[cfg(target_os = "windows")]
    {
        let pid_opt = st.engine_child_pid.lock().ok().and_then(|mut g| g.take());
        if let Some(pid) = pid_opt {
            let _ =
                tokio::task::spawn_blocking(move || embedded_engine::kill_engine_by_pid(pid)).await;
        }
    }
    Ok(Json(json!({ "ok": true, "host_paused": true })))
}

async fn host_resume(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    State(st): State<Arc<SharedState>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_local_direct_only(peer, &headers)?;
    check_auth(&headers, &st.cfg.trust_token)?;
    let _ = fs::remove_file(host_paused_flag_path(&config_path()));
    st.host_paused.store(false, Ordering::SeqCst);
    let _ = st.host_ctrl_tx.send(true);
    Ok(Json(json!({ "ok": true, "host_paused": false })))
}

#[derive(Deserialize)]
struct UpdateP2pConfigReq {
    #[serde(default)]
    kdf_version: Option<u8>,
    #[serde(default)]
    workspace_passphrase: Option<String>,
    #[serde(default)]
    relay_url: String,
    #[serde(default)]
    rendezvous_url: String,
    #[serde(default)]
    invite_code: String,
    #[serde(default)]
    direct_only: bool,
    #[serde(default)]
    enable_lan_mdns: Option<bool>,
    #[serde(default)]
    relay_servers: Option<Vec<RelayServerEntry>>,
    #[serde(default)]
    disabled_builtin_relays: Option<Vec<String>>,
    #[serde(default)]
    relay_selection_mode: Option<String>,
    #[serde(default)]
    selected_relay_url: Option<String>,
}

fn validate_optional_http_url(
    label: &str,
    raw: &str,
    allow_comma_list: bool,
) -> Result<String, (StatusCode, Json<Value>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let items: Vec<&str> = if allow_comma_list {
        trimmed
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect()
    } else {
        vec![trimmed]
    };
    if items.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("无效的{label}: {trimmed}") })),
        ));
    }
    for item in items {
        let lower = item.to_ascii_lowercase();
        if (!lower.starts_with("https://") && !lower.starts_with("http://"))
            || reqwest::Url::parse(item).is_err()
        {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(
                    json!({ "error": format!("无效的{label}（需为合法 http(s):// URL）: {item}") }),
                ),
            ));
        }
    }
    Ok(trimmed.to_string())
}

fn persist_p2p_fields_to_json(cfg_path: &Path, next: &SidecarP2pConfig) -> io::Result<()> {
    // Router fixtures without a configuration file use an in-memory watch channel.
    #[cfg(test)]
    if cfg_path.as_os_str().is_empty() {
        return Ok(());
    }

    let cfg_path = fs::canonicalize(cfg_path)?;
    let mut original = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&cfg_path)?;
    let metadata = original.metadata()?;
    if metadata.permissions().readonly() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "sidecar configuration is read-only",
        ));
    }
    let mut raw_sc = String::new();
    original.read_to_string(&mut raw_sc)?;
    let mut sc: Value = serde_json::from_str(raw_sc.trim_start_matches('\u{feff}'))?;
    let obj = sc.as_object_mut().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "sidecar configuration must be a JSON object",
        )
    })?;
    obj.insert("kdf_version".into(), Value::from(next.kdf_version));
    obj.insert(
        "workspace_passphrase".into(),
        Value::String(next.workspace_passphrase.clone()),
    );
    obj.insert("relay_url".into(), Value::String(next.relay_url.clone()));
    obj.insert(
        "rendezvous_url".into(),
        Value::String(next.rendezvous_url.clone()),
    );
    obj.insert(
        "invite_code".into(),
        Value::String(next.invite_code.clone()),
    );
    obj.insert("direct_only".into(), Value::Bool(next.direct_only));
    obj.insert("enable_lan_mdns".into(), Value::Bool(next.enable_lan_mdns));
    obj.insert(
        "relay_servers".into(),
        serde_json::to_value(&next.relay_servers)?,
    );
    obj.insert(
        "disabled_builtin_relays".into(),
        serde_json::to_value(&next.disabled_builtin_relays)?,
    );
    obj.insert(
        "relay_selection_mode".into(),
        Value::String(next.relay_selection_mode.clone()),
    );
    obj.insert(
        "selected_relay_url".into(),
        Value::String(next.selected_relay_url.clone()),
    );
    let encoded = serde_json::to_vec_pretty(&sc)?;
    let temp_path =
        cfg_path.with_file_name(format!(".sidecar-p2p-{:016x}.tmp", rand::random::<u64>()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const WRITE_DAC: u32 = 0x0004_0000;
        options.access_mode(GENERIC_WRITE | WRITE_DAC).share_mode(0);
    }
    let mut temp = options.open(&temp_path)?;
    let written = (|| -> io::Result<()> {
        #[cfg(windows)]
        copy_sidecar_dacl(&original, &temp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::{fchown, MetadataExt};
            let temporary = temp.metadata()?;
            let uid = (metadata.uid() != temporary.uid()).then(|| metadata.uid());
            let gid = (metadata.gid() != temporary.gid()).then(|| metadata.gid());
            if uid.is_some() || gid.is_some() {
                fchown(&temp, uid, gid)?;
            }
        }
        temp.write_all(&encoded)?;
        temp.set_permissions(metadata.permissions())?;
        temp.sync_all()
    })();
    drop(temp);
    drop(original);
    let result = written.and_then(|()| fs::rename(&temp_path, &cfg_path));
    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

#[cfg(windows)]
fn copy_sidecar_dacl(original: &fs::File, temp: &fs::File) -> io::Result<()> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle, ptr};

    #[link(name = "advapi32")]
    extern "system" {
        fn GetSecurityInfo(
            handle: *mut c_void,
            object_type: u32,
            info: u32,
            owner: *mut *mut c_void,
            group: *mut *mut c_void,
            dacl: *mut *mut c_void,
            sacl: *mut *mut c_void,
            descriptor: *mut *mut c_void,
        ) -> u32;
        fn GetSecurityDescriptorControl(
            descriptor: *const c_void,
            control: *mut u16,
            revision: *mut u32,
        ) -> i32;
        fn SetSecurityInfo(
            handle: *mut c_void,
            object_type: u32,
            info: u32,
            owner: *mut c_void,
            group: *mut c_void,
            dacl: *mut c_void,
            sacl: *mut c_void,
        ) -> u32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    const SE_FILE_OBJECT: u32 = 1;
    const DACL_SECURITY_INFORMATION: u32 = 4;
    const SE_DACL_PROTECTED: u16 = 0x1000;
    const PROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x8000_0000;
    const UNPROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x2000_0000;
    let mut descriptor = ptr::null_mut();
    let mut dacl = ptr::null_mut();

    // Copy the original ACL before the replacement contains any credentials.
    // Both handles are live, and the DACL pointer is valid until LocalFree.
    unsafe {
        let status = GetSecurityInfo(
            original.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut dacl,
            ptr::null_mut(),
            &mut descriptor,
        );
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let mut control = 0;
        let mut revision = 0;
        let result = if GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) == 0 {
            Err(io::Error::last_os_error())
        } else {
            let inheritance = if control & SE_DACL_PROTECTED != 0 {
                PROTECTED_DACL_SECURITY_INFORMATION
            } else {
                UNPROTECTED_DACL_SECURITY_INFORMATION
            };
            let status = SetSecurityInfo(
                temp.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | inheritance,
                ptr::null_mut(),
                ptr::null_mut(),
                dacl,
                ptr::null_mut(),
            );
            if status == 0 {
                Ok(())
            } else {
                Err(io::Error::from_raw_os_error(status as i32))
            }
        };
        LocalFree(descriptor);
        result
    }
}

fn sync_p2p_fields_from_workspace_json(
    cfg: &mut SidecarConfig,
    cfg_path: &Path,
    ws_path: &Path,
) -> bool {
    let Ok(raw_ws) = fs::read_to_string(ws_path) else {
        return false;
    };
    let Ok(ws) = serde_json::from_str::<Value>(raw_ws.trim_start_matches('\u{feff}')) else {
        return false;
    };
    let pass = ws
        .get("passphrase")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if pass.is_empty() {
        return false;
    }
    let next_rv = ws
        .get("rendezvous_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let next_relay = ws
        .get("relay_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let next_invite = ws
        .get("invite_code")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let next_direct_only = ws
        .get("direct_only")
        .and_then(|v| v.as_bool())
        .unwrap_or(cfg.direct_only);
    let next_lan_mdns = ws
        .get("enable_lan_mdns")
        .and_then(|v| v.as_bool())
        .unwrap_or(cfg.enable_lan_mdns);
    let next_relay_servers: Vec<RelayServerEntry> = ws
        .get("relay_servers")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let next_disabled_builtins: Vec<String> = ws
        .get("disabled_builtin_relays")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let next_sel_mode = ws
        .get("relay_selection_mode")
        .and_then(|v| v.as_str())
        .map(normalize_relay_selection_mode)
        .unwrap_or_else(default_auto_mode);
    let next_sel_url = ws
        .get("selected_relay_url")
        .and_then(|v| v.as_str())
        .map(normalize_relay_url)
        .unwrap_or_default();

    let kdf_version = match ws.get("kdf_version") {
        None => 1,
        Some(value) => match value.as_u64() {
            Some(v @ (1 | 2)) => v as u8,
            _ => return false,
        },
    };
    let changed = cfg.kdf_version != kdf_version
        || cfg.workspace_passphrase != pass
        || cfg.rendezvous_url != next_rv
        || cfg.relay_url != next_relay
        || cfg.invite_code != next_invite
        || cfg.direct_only != next_direct_only
        || cfg.enable_lan_mdns != next_lan_mdns
        || cfg.relay_servers != next_relay_servers
        || cfg.disabled_builtin_relays != next_disabled_builtins
        || cfg.relay_selection_mode != next_sel_mode
        || cfg.selected_relay_url != next_sel_url;
    if !changed {
        return false;
    }
    let next = SidecarConfig {
        kdf_version,
        workspace_passphrase: pass.to_string(),
        rendezvous_url: next_rv,
        relay_url: next_relay,
        invite_code: next_invite,
        direct_only: next_direct_only,
        enable_lan_mdns: next_lan_mdns,
        relay_servers: next_relay_servers,
        disabled_builtin_relays: next_disabled_builtins,
        relay_selection_mode: next_sel_mode,
        selected_relay_url: next_sel_url,
        ..cfg.clone()
    };
    let p2p_snap = SidecarP2pConfig::from_sidecar_config(&next);
    if let Err(err) = persist_p2p_fields_to_json(cfg_path, &p2p_snap) {
        eprintln!("Failed to persist workspace P2P config: {err}");
        return false;
    }
    *cfg = next;
    true
}

async fn update_p2p_config(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    State(st): State<Arc<SharedState>>,
    Json(req): Json<UpdateP2pConfigReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_local_direct_only(peer, &headers)?;
    check_auth(&headers, &st.cfg.trust_token)?;
    let relay_url = validate_optional_http_url("中继地址", &req.relay_url, true)?;
    let rendezvous_url = validate_optional_http_url("信令地址", &req.rendezvous_url, false)?;

    // Serialize the previous snapshot, disk replacement and watch notification.
    let _update = st.p2p_cfg_lock.lock().await;
    let prev = st.p2p_cfg_tx.borrow().clone();
    let relay_servers = if let Some(list) = req.relay_servers {
        let mut out = Vec::new();
        for mut item in list {
            let valid = validate_optional_http_url("中继节点地址", &item.url, false)?;
            item.url = normalize_relay_url(&valid);
            if !item.url.is_empty() {
                out.push(item);
            }
        }
        out
    } else {
        prev.relay_servers.clone()
    };
    let disabled_builtin_relays = if let Some(list) = req.disabled_builtin_relays {
        list.into_iter()
            .map(|u| normalize_relay_url(&u))
            .filter(|u| !u.is_empty())
            .collect()
    } else {
        prev.disabled_builtin_relays.clone()
    };
    let relay_selection_mode = req
        .relay_selection_mode
        .as_deref()
        .map(normalize_relay_selection_mode)
        .unwrap_or_else(|| prev.relay_selection_mode.clone());
    let selected_relay_url = if let Some(ref sel) = req.selected_relay_url {
        let valid = validate_optional_http_url("首选节点地址", sel, false)?;
        normalize_relay_url(&valid)
    } else {
        prev.selected_relay_url.clone()
    };

    let next_pass = req
        .workspace_passphrase
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| prev.workspace_passphrase.clone());
    let kdf_version = req.kdf_version.unwrap_or_else(|| {
        if next_pass == prev.workspace_passphrase {
            prev.kdf_version
        } else {
            1
        }
    });
    if !matches!(kdf_version, 1 | 2) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"unsupported workspace version"})),
        ));
    }
    let next = SidecarP2pConfig {
        kdf_version,
        workspace_passphrase: next_pass,
        rendezvous_url,
        relay_url,
        invite_code: req.invite_code.trim().to_string(),
        direct_only: req.direct_only,
        enable_lan_mdns: req.enable_lan_mdns.unwrap_or(prev.enable_lan_mdns),
        trust_token: prev.trust_token.clone(),
        relay_servers,
        disabled_builtin_relays,
        relay_selection_mode,
        selected_relay_url,
    };
    persist_p2p_fields_to_json(&st.cfg_path, &next).map_err(|err| {
        eprintln!("Failed to persist sidecar P2P config: {err}");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "could not save sidecar P2P configuration"})),
        )
    })?;
    let changed = st.p2p_cfg_tx.send_if_modified(|cur| {
        if *cur != next {
            *cur = next.clone();
            true
        } else {
            false
        }
    });
    Ok(Json(json!({
        "ok": true,
        "reloaded": changed,
        "direct_only": next.direct_only,
        "effective_relay_url": next.effective_relay_url(),
        "effective_rendezvous_url": next.effective_rendezvous_url(),
    })))
}

#[derive(Deserialize)]
struct AutoPairReq {
    pin: String,
    device_name: String,
}

async fn auto_pair(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<AutoPairReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    #[cfg(target_os = "macos")]
    if let Some(ref host) = st.mac_host {
        host.approve_pin(&req.pin);
        return Ok(Json(json!({
            "ok": true,
            "engine": "fastdesk-host",
            "device_name": req.device_name,
        })));
    }
    #[cfg(target_os = "windows")]
    if let Some(ref host) = st.win_host {
        host.approve_pin(&req.pin);
        return Ok(Json(json!({
            "ok": true,
            "engine": "fastdesk-host",
            "device_name": req.device_name,
        })));
    }
    if st.engine_managed {
        let payload = json!({
            "pin": req.pin.trim(),
            "name": req.device_name,
        });
        let resp = engine_request(&st, reqwest::Method::POST, "/api/pin", Some(&payload))
            .await
            .map_err(|e| (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))))?;
        let status_ok = resp.status().is_success();
        let body = resp.text().await.unwrap_or_default();
        if !status_ok {
            return Err((
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": format!("engine /api/pin rejected: {body}") })),
            ));
        }
        if let Ok(val) = serde_json::from_str::<Value>(&body) {
            if val.get("status").and_then(|v| v.as_bool()) == Some(false) {
                return Err((
                    StatusCode::BAD_GATEWAY,
                    Json(
                        json!({ "error": format!("engine /api/pin returned status=false: {body}") }),
                    ),
                ));
            }
        }
        return Ok(Json(json!({
            "ok": true,
            "engine": "fastdesk-host",
            "device_name": req.device_name,
        })));
    }
    // If FastDesk's native host is running in-process inside fastdesk-desktop (macOS TCC single-identity),
    // forward PIN approval over loopback using the shared trust_token.
    {
        let (ready, engine, active_port) = tokio::task::spawn_blocking(detect_local_media_backend)
            .await
            .unwrap_or((false, "none", NATIVE_HOST_PORT));
        if ready && engine == "fastdesk-host" {
            let url = format!("http://127.0.0.1:{active_port}/internal/approve-pin");
            let resp = st
                .http
                .get(&url)
                .query(&[
                    ("pin", req.pin.trim()),
                    ("token", st.cfg.trust_token.trim()),
                ])
                .send()
                .await
                .map_err(|e| {
                    (
                        StatusCode::BAD_GATEWAY,
                        Json(json!({ "error": e.to_string() })),
                    )
                })?;
            if resp.status().is_success() {
                return Ok(Json(json!({
                    "ok": true,
                    "engine": "fastdesk-host",
                    "device_name": req.device_name,
                })));
            }
            let body = resp.text().await.unwrap_or_default();
            return Err((
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": format!("fastdesk-host pin approval rejected: {body}") })),
            ));
        }
    }
    Err((
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "error": "FastDesk 内置主机引擎尚未就绪，请稍后重试" })),
    ))
}

#[derive(Deserialize)]
struct GrantPermReq {
    #[allow(dead_code)]
    device_name: String,
    #[allow(dead_code)]
    #[serde(default)]
    always_virtual: bool,
}

async fn grant_full_perm(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<GrantPermReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    #[cfg(target_os = "macos")]
    if st.mac_host.is_some() {
        return Ok(Json(json!({
            "ok": true,
            "engine": "fastdesk-host",
            "perm": NATIVE_FULL_PERM
        })));
    }
    #[cfg(target_os = "windows")]
    if st.win_host.is_some() {
        return Ok(Json(json!({
            "ok": true,
            "engine": "fastdesk-host",
            "perm": NATIVE_FULL_PERM
        })));
    }
    if st.engine_managed {
        for _ in 0..10 {
            if let Ok(resp) =
                engine_request(&st, reqwest::Method::GET, "/api/clients/list", None).await
            {
                if let Ok(val) = resp.json::<Value>().await {
                    if let Some(arr) = val.get("named_certs").and_then(|v| v.as_array()) {
                        if let Some(client) = arr.iter().rev().find(|c| {
                            c.get("name")
                                .and_then(|n| n.as_str())
                                .map(|n| n.eq_ignore_ascii_case(&req.device_name))
                                .unwrap_or(false)
                        }) {
                            if let Some(uuid) = client.get("uuid").and_then(|u| u.as_str()) {
                                let upd_body = json!({
                                    "uuid": uuid,
                                    "name": req.device_name,
                                    "display_mode": "",
                                    "perm": NATIVE_FULL_PERM,
                                    "enable_legacy_ordering": true,
                                    "allow_client_commands": true,
                                    "always_use_virtual_display": req.always_virtual,
                                    "do": [],
                                    "undo": []
                                });
                                if let Ok(r) = engine_request(
                                    &st,
                                    reqwest::Method::POST,
                                    "/api/clients/update",
                                    Some(&upd_body),
                                )
                                .await
                                {
                                    if r.status().is_success() {
                                        let body = r.json::<Value>().await.unwrap_or_default();
                                        if body.get("status").and_then(|v| v.as_bool())
                                            != Some(false)
                                        {
                                            return Ok(Json(json!({
                                                "ok": true,
                                                "uuid": uuid,
                                                "engine": "fastdesk-host",
                                                "perm": NATIVE_FULL_PERM
                                            })));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        return Err((
            StatusCode::NOT_FOUND,
            Json(
                json!({ "error": format!("client '{}' not found in embedded engine list", req.device_name) }),
            ),
        ));
    }
    let (ready, engine, _) = tokio::task::spawn_blocking(detect_local_media_backend)
        .await
        .unwrap_or((false, "none", NATIVE_HOST_PORT));
    if ready && engine == "fastdesk-host" {
        return Ok(Json(json!({
            "ok": true,
            "engine": "fastdesk-host",
            "perm": NATIVE_FULL_PERM
        })));
    }
    Err((
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "error": "FastDesk 内置主机引擎尚未就绪" })),
    ))
}

#[derive(Deserialize)]
struct ClipQuery {
    since_sha: Option<String>,
}

#[derive(Serialize)]
struct ClipGetResp {
    changed: bool,
    payload: Option<ClipboardPayload>,
}

async fn get_clipboard(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Query(q): Query<ClipQuery>,
) -> Result<Json<ClipGetResp>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    let _clip_guard = st.clip_lock.lock().await;
    let last_remote = st
        .last_remote_clip_sha
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let cached = clipboard_change_seq().and_then(|seq| {
        let g = st
            .last_local_clip_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        (g.0 == Some(seq)).then(|| g.1.clone())
    });
    let payload = match cached {
        Some(p) => p,
        None => {
            let (seq, fresh) = tokio::task::spawn_blocking(|| {
                let s_before = clipboard_change_seq();
                let p = read_clipboard();
                let s_after = clipboard_change_seq();
                let stable = if s_before.is_some() && s_before == s_after {
                    s_after
                } else {
                    None
                };
                (stable, p)
            })
            .await
            .ok()
            .unwrap_or((None, None));
            if let (Some(s), Some(p)) = (seq, fresh.as_ref()) {
                *st.last_local_clip_cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = (Some(s), Some(p.clone()));
            }
            fresh
        }
    };

    if let Some(p) = payload {
        if q.since_sha.as_deref() == Some(p.sha256.as_str()) || p.sha256 == last_remote {
            return Ok(Json(ClipGetResp {
                changed: false,
                payload: None,
            }));
        }
        // Local clipboard diverged from last remote write; clear suppression so re-copying works later
        if !last_remote.is_empty() {
            st.last_remote_clip_sha
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
        }
        return Ok(Json(ClipGetResp {
            changed: true,
            payload: Some(p),
        }));
    }
    Ok(Json(ClipGetResp {
        changed: false,
        payload: None,
    }))
}

async fn set_clipboard(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(payload): Json<ClipboardPayload>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    let _clip_guard = st.clip_lock.lock().await;
    let res = tokio::task::spawn_blocking(move || write_clipboard_with_receipt(&payload))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
        })?;
    match res {
        Ok(receipt) => {
            *st.last_remote_clip_sha
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = receipt.sha256.clone();
            *st.last_local_clip_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = (None, None);
            Ok(Json(json!({ "ok": true, "sha256": receipt.sha256 })))
        }
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e })),
        )),
    }
}

#[derive(Deserialize)]
struct PrivacyReq {
    enabled: bool,
}

async fn set_privacy(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<PrivacyReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    if st.engine_managed {
        let mode = if req.enabled {
            "ensure_only_display"
        } else {
            "ensure_primary"
        };
        let mut applied = false;
        if let Ok(resp) = engine_request(&st, reqwest::Method::GET, "/api/config", None).await {
            if let Ok(mut cfg_val) = resp.json::<Value>().await {
                if let Some(obj) = cfg_val.as_object_mut() {
                    obj.remove("status");
                    obj.remove("platform");
                    obj.remove("version");
                    obj.insert("dd_configuration_option".into(), Value::String(mode.into()));
                    obj.insert(
                        "dd_config_revert_on_disconnect".into(),
                        Value::String("enabled".into()),
                    );
                    if let Ok(post_resp) =
                        engine_request(&st, reqwest::Method::POST, "/api/config", Some(&cfg_val))
                            .await
                    {
                        applied = post_resp.status().is_success();
                    }
                }
            }
        }
        return Ok(Json(json!({
            "ok": true,
            "supported": true,
            "applied": applied,
            "engine": "fastdesk-host",
            "privacy_mode": req.enabled,
            "dd_configuration_option": mode,
        })));
    }
    Ok(Json(json!({
        "ok": true,
        "supported": false,
        "engine": "fastdesk-host",
        "privacy_mode": false,
    })))
}

#[cfg(target_os = "windows")]
mod win_native {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::ptr::null_mut;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Guid {
        pub data1: u32,
        pub data2: u16,
        pub data3: u16,
        pub data4: [u8; 8],
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct GdiplusStartupInput {
        gdiplus_version: u32,
        debug_event_callback: *const c_void,
        suppress_background_thread: i32,
        suppress_external_codecs: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Luid {
        low_part: u32,
        high_part: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DisplayConfigPathSourceInfo {
        adapter_id: Luid,
        id: u32,
        mode_info_idx: u32,
        status_flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DisplayConfigPathTargetInfo {
        adapter_id: Luid,
        id: u32,
        mode_info_idx: u32,
        output_tech: u32,
        rotation: u32,
        scaling: u32,
        refresh_num: u32,
        refresh_den: u32,
        scanline_ordering: u32,
        target_available: i32,
        status_flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DisplayConfigPathInfo {
        source_info: DisplayConfigPathSourceInfo,
        target_info: DisplayConfigPathTargetInfo,
        flags: u32,
    }

    #[repr(C, align(8))]
    #[derive(Clone, Copy)]
    struct DisplayConfigModeInfo {
        raw: [u8; 64],
    }

    #[repr(C)]
    struct DisplayConfigDeviceInfoHeader {
        kind: i32,
        size: u32,
        adapter_id: Luid,
        id: u32,
    }

    #[repr(C)]
    struct DisplayConfigSourceDpiScaleGet {
        header: DisplayConfigDeviceInfoHeader,
        min_scale_rel: i32,
        cur_scale_rel: i32,
        max_scale_rel: i32,
    }

    #[repr(C)]
    struct DisplayConfigSourceDpiScaleSet {
        header: DisplayConfigDeviceInfoHeader,
        scale_rel: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[allow(dead_code)]
    union InputUnion {
        mi: MouseInput,
        ki: KeybdInput,
    }

    #[repr(C)]
    struct Input {
        r#type: u32,
        u: InputUnion,
    }

    #[cfg(target_pointer_width = "64")]
    const _: () = assert!(std::mem::size_of::<Input>() == 40);
    #[cfg(target_pointer_width = "32")]
    const _: () = assert!(std::mem::size_of::<Input>() == 28);

    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDPIAware() -> i32;
        fn GetDC(hwnd: *mut c_void) -> *mut c_void;
        fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
        fn LockWorkStation() -> i32;
        fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
        fn GetDisplayConfigBufferSizes(flags: u32, num_path: *mut u32, num_mode: *mut u32) -> i32;
        fn QueryDisplayConfig(
            flags: u32,
            num_path: *mut u32,
            path_arr: *mut DisplayConfigPathInfo,
            num_mode: *mut u32,
            mode_arr: *mut DisplayConfigModeInfo,
            cur_topo: *mut u32,
        ) -> i32;
        fn DisplayConfigGetDeviceInfo(req: *mut c_void) -> i32;
        fn DisplayConfigSetDeviceInfo(req: *const c_void) -> i32;
    }

    #[link(name = "powrprof")]
    extern "system" {
        fn SetSuspendState(b_hibernate: u8, b_force: u8, b_wakeup_events_disabled: u8) -> u8;
    }

    const DPI_VALS: [u32; 12] = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];

    fn query_active_sources() -> Result<Vec<(Luid, u32)>, String> {
        const QDC_ONLY_ACTIVE_PATHS: u32 = 2;
        unsafe {
            let mut n_paths = 0u32;
            let mut n_modes = 0u32;
            let rc = GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n_paths, &mut n_modes);
            if rc != 0 {
                return Err(format!("GetDisplayConfigBufferSizes err={rc}"));
            }
            if n_paths == 0 {
                return Err("no active display paths".into());
            }
            let mut paths = vec![
                DisplayConfigPathInfo {
                    source_info: DisplayConfigPathSourceInfo {
                        adapter_id: Luid {
                            low_part: 0,
                            high_part: 0
                        },
                        id: 0,
                        mode_info_idx: 0,
                        status_flags: 0,
                    },
                    target_info: DisplayConfigPathTargetInfo {
                        adapter_id: Luid {
                            low_part: 0,
                            high_part: 0
                        },
                        id: 0,
                        mode_info_idx: 0,
                        output_tech: 0,
                        rotation: 0,
                        scaling: 0,
                        refresh_num: 0,
                        refresh_den: 0,
                        scanline_ordering: 0,
                        target_available: 0,
                        status_flags: 0,
                    },
                    flags: 0,
                };
                n_paths as usize
            ];
            let mut modes = vec![DisplayConfigModeInfo { raw: [0u8; 64] }; n_modes.max(1) as usize];
            let rc2 = QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut n_paths,
                paths.as_mut_ptr(),
                &mut n_modes,
                modes.as_mut_ptr(),
                null_mut(),
            );
            if rc2 != 0 {
                return Err(format!("QueryDisplayConfig err={rc2}"));
            }
            let mut out: Vec<(Luid, u32)> = Vec::new();
            let mut primary: Option<(Luid, u32)> = None;
            for p in paths.into_iter().take(n_paths as usize) {
                let l = p.source_info.adapter_id;
                let id = p.source_info.id;
                let mode_idx = p.source_info.mode_info_idx as usize;
                // Identify the primary display (DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE == 1 at position (0,0)).
                // DISPLAYCONFIG_MODE_INFO layout: infoType@0 (u32), id@4 (u32), adapterId@8 (LUID),
                // sourceMode.width@16 (u32), height@20 (u32), pixelFormat@24 (u32), position.{x@28, y@32} (i32).
                if primary.is_none() && mode_idx < (n_modes as usize).min(modes.len()) {
                    let raw = &modes[mode_idx].raw;
                    let info_type = u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
                    let pos_x = i32::from_ne_bytes([raw[28], raw[29], raw[30], raw[31]]);
                    let pos_y = i32::from_ne_bytes([raw[32], raw[33], raw[34], raw[35]]);
                    if info_type == 1 && pos_x == 0 && pos_y == 0 {
                        primary = Some((l, id));
                    }
                }
                if !out.iter().any(|(ol, oid)| {
                    ol.low_part == l.low_part && ol.high_part == l.high_part && *oid == id
                }) {
                    out.push((l, id));
                }
            }
            if let Some(prim) = primary {
                if let Some(pos) = out.iter().position(|(ol, oid)| {
                    ol.low_part == prim.0.low_part
                        && ol.high_part == prim.0.high_part
                        && *oid == prim.1
                }) {
                    if pos != 0 {
                        let item = out.remove(pos);
                        out.insert(0, item);
                    }
                }
            }
            if out.is_empty() {
                return Err("no display sources".into());
            }
            Ok(out)
        }
    }

    pub fn get_primary_dpi_scale() -> Result<(u32, u32, Vec<u32>), String> {
        let sources = query_active_sources()?;
        let (adapter_id, id) = sources[0];
        let mut req = DisplayConfigSourceDpiScaleGet {
            header: DisplayConfigDeviceInfoHeader {
                kind: -3,
                size: std::mem::size_of::<DisplayConfigSourceDpiScaleGet>() as u32,
                adapter_id,
                id,
            },
            min_scale_rel: 0,
            cur_scale_rel: 0,
            max_scale_rel: 0,
        };
        let rc = unsafe { DisplayConfigGetDeviceInfo(&mut req as *mut _ as *mut c_void) };
        if rc != 0 {
            return Err(format!("DisplayConfigGetDeviceInfo err={rc}"));
        }
        let rec_idx = (-req.min_scale_rel).clamp(0, 11) as usize;
        let cur_idx = (rec_idx as i32 + req.cur_scale_rel).clamp(0, 11) as usize;
        let max_idx = (rec_idx as i32 + req.max_scale_rel).clamp(0, 11) as usize;
        let available = DPI_VALS[0..=max_idx].to_vec();
        Ok((DPI_VALS[cur_idx], DPI_VALS[rec_idx], available))
    }

    pub fn set_primary_dpi_scale(percent: u32) -> Result<(u32, u32, Vec<u32>), String> {
        let target_idx = DPI_VALS
            .iter()
            .position(|&v| v == percent)
            .ok_or_else(|| format!("unsupported DPI percentage: {percent}"))?;
        let sources = query_active_sources()?;
        // Only adjust the primary display (position 0,0) so secondary physical monitors are not clobbered.
        let (adapter_id, id) = sources[0];
        let mut get_req = DisplayConfigSourceDpiScaleGet {
            header: DisplayConfigDeviceInfoHeader {
                kind: -3,
                size: std::mem::size_of::<DisplayConfigSourceDpiScaleGet>() as u32,
                adapter_id,
                id,
            },
            min_scale_rel: 0,
            cur_scale_rel: 0,
            max_scale_rel: 0,
        };
        let rc = unsafe { DisplayConfigGetDeviceInfo(&mut get_req as *mut _ as *mut c_void) };
        if rc != 0 {
            return Err(format!("DisplayConfigGetDeviceInfo err={rc}"));
        }
        let rec_idx = (-get_req.min_scale_rel) as i32;
        let new_rel =
            (target_idx as i32 - rec_idx).clamp(get_req.min_scale_rel, get_req.max_scale_rel);
        let set_req = DisplayConfigSourceDpiScaleSet {
            header: DisplayConfigDeviceInfoHeader {
                kind: -4,
                size: std::mem::size_of::<DisplayConfigSourceDpiScaleSet>() as u32,
                adapter_id,
                id,
            },
            scale_rel: new_rel,
        };
        let rc2 = unsafe { DisplayConfigSetDeviceInfo(&set_req as *const _ as *const c_void) };
        if rc2 != 0 {
            return Err(format!("DisplayConfigSetDeviceInfo err={rc2}"));
        }
        get_primary_dpi_scale()
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn GetDeviceCaps(hdc: *mut c_void, index: i32) -> i32;
        fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
        fn DeleteDC(hdc: *mut c_void) -> i32;
        fn CreateCompatibleBitmap(hdc: *mut c_void, cx: i32, cy: i32) -> *mut c_void;
        fn SelectObject(hdc: *mut c_void, h: *mut c_void) -> *mut c_void;
        fn DeleteObject(ho: *mut c_void) -> i32;
        fn SetStretchBltMode(hdc: *mut c_void, mode: i32) -> i32;
        fn StretchBlt(
            hdc_dest: *mut c_void,
            x_dest: i32,
            y_dest: i32,
            w_dest: i32,
            h_dest: i32,
            hdc_src: *mut c_void,
            x_src: i32,
            y_src: i32,
            w_src: i32,
            h_src: i32,
            rop: u32,
        ) -> i32;
        fn GetDIBits(
            hdc: *mut c_void,
            hbm: *mut c_void,
            start: u32,
            c_lines: u32,
            lpv_bits: *mut c_void,
            lpbmi: *mut BitmapInfoHeader,
            usage: u32,
        ) -> i32;
    }

    #[link(name = "gdiplus")]
    extern "system" {
        fn GdiplusStartup(
            token: *mut usize,
            input: *const GdiplusStartupInput,
            output: *mut c_void,
        ) -> i32;
        fn GdiplusShutdown(token: usize);
        fn GdipCreateBitmapFromHBITMAP(
            hbm: *mut c_void,
            hpal: *mut c_void,
            bitmap: *mut *mut c_void,
        ) -> i32;
        fn GdipCreateBitmapFromFile(filename: *const u16, bitmap: *mut *mut c_void) -> i32;
        fn GdipCreateBitmapFromScan0(
            width: i32,
            height: i32,
            stride: i32,
            format: i32,
            scan0: *const u8,
            bitmap: *mut *mut c_void,
        ) -> i32;
        fn GdipGetImageWidth(image: *mut c_void, width: *mut u32) -> i32;
        fn GdipGetImageHeight(image: *mut c_void, height: *mut u32) -> i32;
        fn GdipGetImageGraphicsContext(image: *mut c_void, graphics: *mut *mut c_void) -> i32;
        fn GdipSetInterpolationMode(graphics: *mut c_void, mode: i32) -> i32;
        fn GdipDrawImageRectI(
            graphics: *mut c_void,
            image: *mut c_void,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
        ) -> i32;
        fn GdipDeleteGraphics(graphics: *mut c_void) -> i32;
        fn GdipDisposeImage(image: *mut c_void) -> i32;
        fn GdipSaveImageToStream(
            image: *mut c_void,
            stream: *mut c_void,
            clsid_encoder: *const Guid,
            encoder_params: *const c_void,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, coinit: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
        fn CreateStreamOnHGlobal(
            h_global: *mut c_void,
            f_delete_on_release: i32,
            ppstm: *mut *mut c_void,
        ) -> i32;
        fn GetHGlobalFromStream(pstm: *mut c_void, phglobal: *mut *mut c_void) -> i32;
        fn CoTaskMemFree(pv: *const c_void);
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalLock(hmem: *mut c_void) -> *const u8;
        fn GlobalUnlock(hmem: *mut c_void) -> i32;
        fn GlobalSize(hmem: *mut c_void) -> usize;
        fn GetModuleHandleA(module_name: *const i8) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, proc_name: *const i8) -> *mut c_void;
        fn GetCurrentProcess() -> *mut c_void;
    }

    #[repr(C)]
    struct ProcessPowerThrottlingState {
        version: u32,
        control_mask: u32,
        state_mask: u32,
    }

    /// Exempt FastDeskSidecar & embedded Core QUIC host from Windows 11 Session 0 / background
    /// timer-resolution throttling so high-rate pacing and timers never degrade to 15.6ms (64Hz).
    pub fn disable_timer_resolution_throttling() {
        unsafe {
            let hmod = GetModuleHandleA(b"kernel32.dll\0".as_ptr() as *const i8);
            if hmod.is_null() {
                return;
            }
            let proc = GetProcAddress(hmod, b"SetProcessInformation\0".as_ptr() as *const i8);
            if proc.is_null() {
                return;
            }
            let set_proc_info: unsafe extern "system" fn(
                *mut c_void,
                u32,
                *const ProcessPowerThrottlingState,
                u32,
            ) -> i32 = std::mem::transmute(proc);
            let state = ProcessPowerThrottlingState {
                version: 1,
                control_mask: 0x4, // PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION
                state_mask: 0,
            };
            let _ = set_proc_info(
                GetCurrentProcess(),
                4, // ProcessPowerThrottling
                &state,
                std::mem::size_of::<ProcessPowerThrottlingState>() as u32,
            );
        }
    }

    pub fn enable_per_monitor_dpi_awareness() {
        unsafe {
            let hmod = GetModuleHandleA(b"user32.dll\0".as_ptr() as *const i8);
            if !hmod.is_null() {
                let proc = GetProcAddress(
                    hmod,
                    b"SetProcessDpiAwarenessContext\0".as_ptr() as *const i8,
                );
                if !proc.is_null() {
                    let set_ctx: unsafe extern "system" fn(isize) -> i32 =
                        std::mem::transmute(proc);
                    // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
                    if set_ctx(-4) != 0 {
                        return;
                    }
                }
            }
            let _ = SetProcessDPIAware();
        }
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            rfid: *const Guid,
            flags: u32,
            token: *mut c_void,
            ppsz_path: *mut *const u16,
        ) -> i32;
    }

    unsafe fn com_release(obj: *mut c_void) {
        if obj.is_null() {
            return;
        }
        let vtbl = *(obj as *const *const *const c_void);
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*vtbl.add(2));
        release(obj);
    }

    pub fn known_desktop_dir() -> Option<PathBuf> {
        const FOLDERID_DESKTOP: Guid = Guid {
            data1: 0xB4BFCC3A,
            data2: 0xDB2C,
            data3: 0x424C,
            data4: [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41],
        };
        unsafe {
            let mut ptr: *const u16 = std::ptr::null();
            if SHGetKnownFolderPath(&FOLDERID_DESKTOP, 0, null_mut(), &mut ptr) == 0
                && !ptr.is_null()
            {
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let s = String::from_utf16_lossy(slice);
                CoTaskMemFree(ptr as *const c_void);
                if !s.is_empty() {
                    let p = PathBuf::from(s);
                    if p.is_dir() {
                        return Some(p);
                    }
                }
            }
        }
        None
    }

    pub fn lock_workstation() -> Result<(), String> {
        let ok = unsafe { LockWorkStation() };
        if ok != 0 {
            Ok(())
        } else {
            Err("LockWorkStation returned 0".into())
        }
    }

    pub fn suspend_system() -> Result<(), String> {
        // Defer SetSuspendState briefly so the HTTP 200 response flushes before sleep.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(250));
            unsafe {
                let _ = SetSuspendState(0, 0, 0);
            }
        });
        Ok(())
    }

    pub(super) fn inject_left_click() -> Result<(), String> {
        const MOUSE_DOWN: u32 = 0x0002;
        const MOUSE_UP: u32 = 0x0004;
        let events = [MOUSE_DOWN, MOUSE_UP].map(|dw_flags| Input {
            r#type: 0,
            u: InputUnion {
                mi: MouseInput {
                    dx: 0,
                    dy: 0,
                    mouse_data: 0,
                    dw_flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        });
        let size = std::mem::size_of::<Input>() as i32;
        match unsafe { SendInput(2, events.as_ptr(), size) } {
            2 => Ok(()),
            sent => {
                if sent == 1 {
                    // A short write may leave the button down. Release it even on takeover.
                    unsafe { SendInput(1, &events[1], size) };
                }
                Err("Windows 未能完成单击".into())
            }
        }
    }

    pub fn inject_unicode_text(text: &str) -> Result<usize, String> {
        const INPUT_KEYBOARD: u32 = 1;
        const KEYEVENTF_KEYUP: u32 = 0x0002;
        const KEYEVENTF_UNICODE: u32 = 0x0004;
        const VK_RETURN: u16 = 0x0D;
        const VK_TAB: u16 = 0x09;

        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let utf16: Vec<u16> = normalized.encode_utf16().collect();
        if utf16.is_empty() {
            return Ok(0);
        }

        let mut events: Vec<Input> = Vec::with_capacity(utf16.len() * 2);
        for &unit in &utf16 {
            let (down, up) = if unit == 0x000A {
                (
                    KeybdInput {
                        w_vk: VK_RETURN,
                        w_scan: 0,
                        dw_flags: 0,
                        time: 0,
                        dw_extra_info: 0,
                    },
                    KeybdInput {
                        w_vk: VK_RETURN,
                        w_scan: 0,
                        dw_flags: KEYEVENTF_KEYUP,
                        time: 0,
                        dw_extra_info: 0,
                    },
                )
            } else if unit == 0x0009 {
                (
                    KeybdInput {
                        w_vk: VK_TAB,
                        w_scan: 0,
                        dw_flags: 0,
                        time: 0,
                        dw_extra_info: 0,
                    },
                    KeybdInput {
                        w_vk: VK_TAB,
                        w_scan: 0,
                        dw_flags: KEYEVENTF_KEYUP,
                        time: 0,
                        dw_extra_info: 0,
                    },
                )
            } else {
                (
                    KeybdInput {
                        w_vk: 0,
                        w_scan: unit,
                        dw_flags: KEYEVENTF_UNICODE,
                        time: 0,
                        dw_extra_info: 0,
                    },
                    KeybdInput {
                        w_vk: 0,
                        w_scan: unit,
                        dw_flags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                        time: 0,
                        dw_extra_info: 0,
                    },
                )
            };
            events.push(Input {
                r#type: INPUT_KEYBOARD,
                u: InputUnion { ki: down },
            });
            events.push(Input {
                r#type: INPUT_KEYBOARD,
                u: InputUnion { ki: up },
            });
        }

        let cb_size = std::mem::size_of::<Input>() as i32;
        for chunk in events.chunks(64) {
            let sent = unsafe { SendInput(chunk.len() as u32, chunk.as_ptr(), cb_size) };
            if sent as usize != chunk.len() {
                return Err("Win32 SendInput did not deliver the full input batch".into());
            }
        }
        Ok(utf16.len())
    }

    pub fn set_host_mute(mute: bool) -> Result<(), String> {
        const CLSID_MM_DEVICE_ENUMERATOR: Guid = Guid {
            data1: 0xBCDE0395,
            data2: 0xE52F,
            data3: 0x467C,
            data4: [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
        };
        const IID_IMM_DEVICE_ENUMERATOR: Guid = Guid {
            data1: 0xA95664D2,
            data2: 0x9614,
            data3: 0x4F35,
            data4: [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
        };
        const IID_IAUDIO_ENDPOINT_VOLUME: Guid = Guid {
            data1: 0x5CDF2C82,
            data2: 0x841E,
            data3: 0x4546,
            data4: [0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A],
        };
        const GUID_NULL: Guid = Guid {
            data1: 0,
            data2: 0,
            data3: 0,
            data4: [0; 8],
        };

        unsafe {
            let co_hr = CoInitializeEx(null_mut(), 0);
            let mut enum_ptr: *mut c_void = null_mut();
            let hr = CoCreateInstance(
                &CLSID_MM_DEVICE_ENUMERATOR,
                null_mut(),
                23,
                &IID_IMM_DEVICE_ENUMERATOR,
                &mut enum_ptr,
            );
            if hr < 0 || enum_ptr.is_null() {
                if co_hr >= 0 {
                    CoUninitialize();
                }
                return Err(format!("CoCreateInstance MMDeviceEnumerator hr=0x{hr:08x}"));
            }

            let vtbl_enum = *(enum_ptr as *const *const *const c_void);
            let get_default: unsafe extern "system" fn(
                *mut c_void,
                u32,
                u32,
                *mut *mut c_void,
            ) -> i32 = std::mem::transmute(*vtbl_enum.add(4));
            let mut dev_ptr: *mut c_void = null_mut();
            let hr2 = get_default(enum_ptr, 0, 1, &mut dev_ptr);
            com_release(enum_ptr);
            if hr2 < 0 || dev_ptr.is_null() {
                if co_hr >= 0 {
                    CoUninitialize();
                }
                return Err(format!("GetDefaultAudioEndpoint hr=0x{hr2:08x}"));
            }

            let vtbl_dev = *(dev_ptr as *const *const *const c_void);
            let activate: unsafe extern "system" fn(
                *mut c_void,
                *const Guid,
                u32,
                *const c_void,
                *mut *mut c_void,
            ) -> i32 = std::mem::transmute(*vtbl_dev.add(3));
            let mut vol_ptr: *mut c_void = null_mut();
            let hr3 = activate(
                dev_ptr,
                &IID_IAUDIO_ENDPOINT_VOLUME,
                23,
                std::ptr::null(),
                &mut vol_ptr,
            );
            com_release(dev_ptr);
            if hr3 < 0 || vol_ptr.is_null() {
                if co_hr >= 0 {
                    CoUninitialize();
                }
                return Err(format!("IMMDevice::Activate hr=0x{hr3:08x}"));
            }

            let vtbl_vol = *(vol_ptr as *const *const *const c_void);
            let set_mute_fn: unsafe extern "system" fn(*mut c_void, i32, *const Guid) -> i32 =
                std::mem::transmute(*vtbl_vol.add(14));
            let hr4 = set_mute_fn(vol_ptr, if mute { 1 } else { 0 }, &GUID_NULL);
            com_release(vol_ptr);
            if co_hr >= 0 {
                CoUninitialize();
            }
            if hr4 < 0 {
                return Err(format!("IAudioEndpointVolume::SetMute hr=0x{hr4:08x}"));
            }
            Ok(())
        }
    }

    unsafe fn gdip_save_jpeg(bmp: *mut c_void) -> Result<Vec<u8>, String> {
        const CLSID_JPEG: Guid = Guid {
            data1: 0x557CF401,
            data2: 0x1A04,
            data3: 0x11D3,
            data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E],
        };
        let mut stream: *mut c_void = null_mut();
        if CreateStreamOnHGlobal(null_mut(), 1, &mut stream) < 0 || stream.is_null() {
            return Err("CreateStreamOnHGlobal failed".into());
        }
        let st = GdipSaveImageToStream(bmp, stream, &CLSID_JPEG, std::ptr::null());
        if st != 0 {
            com_release(stream);
            return Err(format!("GdipSaveImageToStream status={st}"));
        }
        let mut hglob: *mut c_void = null_mut();
        if GetHGlobalFromStream(stream, &mut hglob) < 0 || hglob.is_null() {
            com_release(stream);
            return Err("GetHGlobalFromStream failed".into());
        }
        let sz = GlobalSize(hglob);
        let ptr = GlobalLock(hglob);
        let out = if !ptr.is_null() && sz > 0 {
            std::slice::from_raw_parts(ptr, sz).to_vec()
        } else {
            Vec::new()
        };
        if !ptr.is_null() {
            GlobalUnlock(hglob);
        }
        com_release(stream);
        if out.is_empty() {
            return Err("empty jpeg buffer".into());
        }
        Ok(out)
    }

    pub fn capture_preview_jpeg(max_width: u32) -> Result<(String, Vec<u8>), String> {
        static GDIP_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
        let _gdip_guard = GDIP_LOCK
            .get_or_init(|| std::sync::Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let clamped_w = max_width.clamp(320, 2560) as i32;
        unsafe {
            SetProcessDPIAware();
            let si = GdiplusStartupInput {
                gdiplus_version: 1,
                debug_event_callback: std::ptr::null(),
                suppress_background_thread: 0,
                suppress_external_codecs: 0,
            };
            let mut token: usize = 0;
            if GdiplusStartup(&mut token, &si, null_mut()) != 0 {
                return Err("GdiplusStartup failed".into());
            }

            let mut out_pair: Option<(String, Vec<u8>)> = None;

            // 1. Try fast native BitBlt/StretchBlt live screen capture
            let hdc_screen = GetDC(null_mut());
            if !hdc_screen.is_null() {
                let mut sw = GetDeviceCaps(hdc_screen, 118); // DESKTOPHORZRES
                let mut sh = GetDeviceCaps(hdc_screen, 117); // DESKTOPVERTRES
                if sw <= 0 || sh <= 0 {
                    sw = GetDeviceCaps(hdc_screen, 8);
                    sh = GetDeviceCaps(hdc_screen, 10);
                }
                if sw > 0 && sh > 0 {
                    let tw = clamped_w.min(sw);
                    let th = ((sh as f64 * (tw as f64 / sw as f64)).round() as i32).max(1);
                    let hdc_mem = CreateCompatibleDC(hdc_screen);
                    let hbm = CreateCompatibleBitmap(hdc_screen, tw, th);
                    if !hdc_mem.is_null() && !hbm.is_null() {
                        let old = SelectObject(hdc_mem, hbm);
                        SetStretchBltMode(hdc_mem, 4); // HALFTONE
                        let blt_ok =
                            StretchBlt(hdc_mem, 0, 0, tw, th, hdc_screen, 0, 0, sw, sh, 0x00CC0020);
                        SelectObject(hdc_mem, old);
                        if blt_ok != 0 {
                            let mut bmi = BitmapInfoHeader {
                                bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                                bi_width: tw,
                                bi_height: -th,
                                bi_planes: 1,
                                bi_bit_count: 32,
                                bi_compression: 0,
                                bi_size_image: 0,
                                bi_x_pels_per_meter: 0,
                                bi_y_pels_per_meter: 0,
                                bi_clr_used: 0,
                                bi_clr_important: 0,
                            };
                            let mut px = vec![0u8; (tw * th * 4) as usize];
                            let got = GetDIBits(
                                hdc_mem,
                                hbm,
                                0,
                                th as u32,
                                px.as_mut_ptr() as *mut c_void,
                                &mut bmi,
                                0,
                            );
                            if got > 0 {
                                let step = (px.len() / 64).max(4);
                                let mut sum = 0.0f64;
                                let mut cnt = 0usize;
                                let mut i = 0usize;
                                while i + 3 < px.len() {
                                    sum +=
                                        (px[i] as f64 + px[i + 1] as f64 + px[i + 2] as f64) / 3.0;
                                    cnt += 1;
                                    i += step;
                                }
                                if cnt > 0 && (sum / cnt as f64) > 4.0 {
                                    let mut gp_bmp: *mut c_void = null_mut();
                                    if GdipCreateBitmapFromHBITMAP(hbm, null_mut(), &mut gp_bmp)
                                        == 0
                                        && !gp_bmp.is_null()
                                    {
                                        if let Ok(jpeg) = gdip_save_jpeg(gp_bmp) {
                                            out_pair = Some(("live".into(), jpeg));
                                        }
                                        GdipDisposeImage(gp_bmp);
                                    }
                                }
                            }
                        }
                    }
                    if !hbm.is_null() {
                        DeleteObject(hbm);
                    }
                    if !hdc_mem.is_null() {
                        DeleteDC(hdc_mem);
                    }
                }
                ReleaseDC(null_mut(), hdc_screen);
            }

            // 2. Fallback to Windows TranscodedWallpaper / default Windows wallpaper
            if out_pair.is_none() {
                let mut candidates: Vec<PathBuf> = Vec::new();
                if let Some(u) =
                    fastdesk_host_win::active_console_username().filter(|s| !s.is_empty())
                {
                    let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
                    let root = format!("{}\\", sys_drive.trim_end_matches(&['\\', '/'][..]));
                    candidates.push(
                        PathBuf::from(root).join("Users").join(&u).join(
                            "AppData\\Roaming\\Microsoft\\Windows\\Themes\\TranscodedWallpaper",
                        ),
                    );
                }
                if let Ok(appdata) = std::env::var("APPDATA") {
                    candidates.push(
                        PathBuf::from(appdata)
                            .join("Microsoft\\Windows\\Themes\\TranscodedWallpaper"),
                    );
                }
                candidates.push(PathBuf::from(
                    "C:\\Windows\\Web\\Wallpaper\\Windows\\img0.jpg",
                ));
                for path in candidates {
                    if !path.is_file() {
                        continue;
                    }
                    let mut wpath: Vec<u16> = path.to_string_lossy().encode_utf16().collect();
                    wpath.push(0);
                    let mut src_img: *mut c_void = null_mut();
                    if GdipCreateBitmapFromFile(wpath.as_ptr(), &mut src_img) == 0
                        && !src_img.is_null()
                    {
                        let mut orig_w = 0u32;
                        let mut orig_h = 0u32;
                        GdipGetImageWidth(src_img, &mut orig_w);
                        GdipGetImageHeight(src_img, &mut orig_h);
                        if orig_w > 0 && orig_h > 0 {
                            let tw = clamped_w.min(orig_w as i32);
                            let th = ((orig_h as f64 * (tw as f64 / orig_w as f64)).round() as i32)
                                .max(1);
                            let mut dst_bmp: *mut c_void = null_mut();
                            if GdipCreateBitmapFromScan0(
                                tw,
                                th,
                                0,
                                0x26200A,
                                std::ptr::null(),
                                &mut dst_bmp,
                            ) == 0
                                && !dst_bmp.is_null()
                            {
                                let mut gfx: *mut c_void = null_mut();
                                if GdipGetImageGraphicsContext(dst_bmp, &mut gfx) == 0
                                    && !gfx.is_null()
                                {
                                    GdipSetInterpolationMode(gfx, 7);
                                    GdipDrawImageRectI(gfx, src_img, 0, 0, tw, th);
                                    GdipDeleteGraphics(gfx);
                                }
                                if let Ok(jpeg) = gdip_save_jpeg(dst_bmp) {
                                    out_pair = Some(("wallpaper".into(), jpeg));
                                }
                                GdipDisposeImage(dst_bmp);
                            }
                        }
                        GdipDisposeImage(src_img);
                    }
                    if out_pair.is_some() {
                        break;
                    }
                }
            }

            GdiplusShutdown(token);
            out_pair.ok_or_else(|| "no live desktop or wallpaper frame available".to_string())
        }
    }
}

#[cfg(target_os = "macos")]
mod mac_native {
    use std::ffi::c_void;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayPixelsWide(display: u32) -> usize;
        fn CGDisplayCopyDisplayMode(display: u32) -> *mut c_void;
        fn CGDisplayModeGetPixelWidth(mode: *mut c_void) -> usize;
        fn CGDisplayModeRelease(mode: *mut c_void);
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGEventSourceCreate(state_id: i32) -> *mut c_void;
        fn CGEventCreateKeyboardEvent(
            source: *mut c_void,
            virtual_key: u16,
            key_down: bool,
        ) -> *mut c_void;
        fn CGEventKeyboardSetUnicodeString(
            event: *mut c_void,
            string_length: usize,
            unicode_string: *const u16,
        );
        fn CGEventPost(tap: u32, event: *mut c_void);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    pub fn inject_unicode_text(text: &str) -> Result<usize, String> {
        const K_CG_HID_EVENT_TAP: u32 = 0;
        const K_CG_EVENT_SOURCE_STATE_PRIVATE: i32 = -1;
        const K_VK_RETURN: u16 = 36;
        const K_VK_TAB: u16 = 48;
        const MAX_CHUNK_UNITS: usize = 16;

        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let utf16_all: Vec<u16> = normalized.encode_utf16().collect();
        if utf16_all.is_empty() {
            return Ok(0);
        }

        unsafe {
            let src = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE);

            let post_keycode = |kc: u16| -> Result<(), String> {
                let down = CGEventCreateKeyboardEvent(src, kc, true);
                let up = CGEventCreateKeyboardEvent(src, kc, false);
                if down.is_null() || up.is_null() {
                    if !down.is_null() {
                        CFRelease(down);
                    }
                    if !up.is_null() {
                        CFRelease(up);
                    }
                    return Err("CGEventCreateKeyboardEvent returned null".into());
                }
                CGEventPost(K_CG_HID_EVENT_TAP, down);
                CGEventPost(K_CG_HID_EVENT_TAP, up);
                CFRelease(down);
                CFRelease(up);
                Ok(())
            };

            let post_unicode_buf = |buf: &[u16]| -> Result<(), String> {
                let mut i = 0usize;
                while i < buf.len() {
                    let mut end = (i + MAX_CHUNK_UNITS).min(buf.len());
                    // Never split a UTF-16 surrogate pair across chunk boundaries.
                    if end < buf.len() && (0xD800..=0xDBFF).contains(&buf[end - 1]) {
                        end = (end - 1).max(i + 1);
                    }
                    let slice = &buf[i..end];
                    let down = CGEventCreateKeyboardEvent(src, 0, true);
                    let up = CGEventCreateKeyboardEvent(src, 0, false);
                    if down.is_null() || up.is_null() {
                        if !down.is_null() {
                            CFRelease(down);
                        }
                        if !up.is_null() {
                            CFRelease(up);
                        }
                        return Err("CGEventCreateKeyboardEvent returned null".into());
                    }
                    CGEventKeyboardSetUnicodeString(down, slice.len(), slice.as_ptr());
                    CGEventPost(K_CG_HID_EVENT_TAP, down);
                    CGEventKeyboardSetUnicodeString(up, slice.len(), slice.as_ptr());
                    CGEventPost(K_CG_HID_EVENT_TAP, up);
                    CFRelease(down);
                    CFRelease(up);
                    i = end;
                    if i < buf.len() {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                }
                Ok(())
            };

            let mut pending: Vec<u16> = Vec::with_capacity(utf16_all.len());
            let mut result: Result<usize, String> = Ok(utf16_all.len());
            for &unit in &utf16_all {
                if unit == 0x000A || unit == 0x0009 {
                    if !pending.is_empty() {
                        if let Err(e) = post_unicode_buf(&pending) {
                            result = Err(e);
                            break;
                        }
                        pending.clear();
                    }
                    let kc = if unit == 0x000A {
                        K_VK_RETURN
                    } else {
                        K_VK_TAB
                    };
                    if let Err(e) = post_keycode(kc) {
                        result = Err(e);
                        break;
                    }
                } else {
                    pending.push(unit);
                }
            }
            if result.is_ok() && !pending.is_empty() {
                if let Err(e) = post_unicode_buf(&pending) {
                    result = Err(e);
                }
            }

            if !src.is_null() {
                CFRelease(src);
            }
            result
        }
    }

    pub fn has_screen_capture_permission() -> bool {
        unsafe { CGPreflightScreenCaptureAccess() }
    }

    struct TempFileGuard(Vec<PathBuf>);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            for p in &self.0 {
                let _ = fs::remove_file(p);
            }
        }
    }

    pub fn get_primary_display_scale() -> (u32, u32, Vec<u32>) {
        unsafe {
            let did = CGMainDisplayID();
            let logical_w = CGDisplayPixelsWide(did);
            let mode = CGDisplayCopyDisplayMode(did);
            let pixel_w = if !mode.is_null() {
                let w = CGDisplayModeGetPixelWidth(mode);
                CGDisplayModeRelease(mode);
                w
            } else {
                logical_w
            };
            let percent = if logical_w > 0 && pixel_w >= logical_w {
                let ratio = ((pixel_w as f64 / logical_w as f64) * 100.0).round() as u32;
                ratio.clamp(100, 200)
            } else {
                100
            };
            (percent, percent, vec![100, 150, 200])
        }
    }

    fn sips_resize_to_jpeg(src: &Path, dst: &Path, max_width: u32) -> bool {
        let ok = Command::new("/usr/bin/sips")
            .args([
                "--resampleWidth",
                &max_width.to_string(),
                "-s",
                "format",
                "jpeg",
                "-s",
                "formatOptions",
                "78",
                &src.to_string_lossy(),
                "--out",
                &dst.to_string_lossy(),
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        ok && dst.metadata().map(|m| m.len() > 1024).unwrap_or(false)
    }

    fn find_macos_wallpaper() -> Option<PathBuf> {
        if let Ok(out) = Command::new("/usr/bin/osascript")
            .args([
                "-e",
                "tell application \"System Events\" to get picture of current desktop",
            ])
            .output()
        {
            if out.status.success() {
                let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let p = PathBuf::from(&raw);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        let defaults = [
            "/System/Library/Desktop Pictures/Sequoia.heic",
            "/System/Library/Desktop Pictures/Sonoma.heic",
            "/System/Library/Desktop Pictures/Ventura.heic",
            "/System/Library/Desktop Pictures/Monterey Graphic.heic",
        ];
        for cand in defaults {
            let p = PathBuf::from(cand);
            if p.is_file() {
                return Some(p);
            }
        }
        if let Ok(rd) = fs::read_dir("/System/Library/Desktop Pictures") {
            for ent in rd.flatten() {
                let p = ent.path();
                if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                    if matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "heic" | "jpg" | "jpeg" | "png"
                    ) {
                        return Some(p);
                    }
                }
            }
        }
        None
    }

    pub fn capture_preview_jpeg(max_width: u32) -> Result<(String, Vec<u8>), String> {
        let clamped_w = max_width.clamp(320, 2560);
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = std::env::temp_dir();
        let raw_cap = tmp.join(format!("fastdesk-cap-{pid}-{nanos}.jpg"));
        let out_jpg = tmp.join(format!("fastdesk-out-{pid}-{nanos}.jpg"));
        let _guard = TempFileGuard(vec![raw_cap.clone(), out_jpg.clone()]);

        // Only invoke /usr/sbin/screencapture when TCC Screen Recording is actually granted
        // for the current binary signature; otherwise calling screencapture repeatedly triggers
        // macOS permission popups on every remote preview poll (especially after ad-hoc rebuilds).
        if has_screen_capture_permission() {
            if let Ok(st) = Command::new("/usr/sbin/screencapture")
                .args(["-x", "-t", "jpg", &raw_cap.to_string_lossy()])
                .status()
            {
                if st.success() && raw_cap.metadata().map(|m| m.len() > 4096).unwrap_or(false) {
                    if sips_resize_to_jpeg(&raw_cap, &out_jpg, clamped_w) {
                        if let Ok(bytes) = fs::read(&out_jpg) {
                            return Ok(("live".into(), bytes));
                        }
                    } else if let Ok(bytes) = fs::read(&raw_cap) {
                        return Ok(("live".into(), bytes));
                    }
                }
            }
        }

        if let Some(wp) = find_macos_wallpaper() {
            if sips_resize_to_jpeg(&wp, &out_jpg, clamped_w) {
                if let Ok(bytes) = fs::read(&out_jpg) {
                    return Ok(("wallpaper".into(), bytes));
                }
            }
        }

        Err("no live macOS desktop or wallpaper frame available".into())
    }

    pub fn execute_system_action(action: &str, enabled: Option<bool>) -> Result<(), String> {
        match action {
            "lock" => {
                let st = Command::new("/usr/bin/pmset")
                    .arg("displaysleepnow")
                    .status()
                    .map_err(|e| format!("pmset failed: {e}"))?;
                if !st.success() {
                    return Err("pmset displaysleepnow failed".into());
                }
                Ok(())
            }
            "taskmgr" => {
                let st = Command::new("/usr/bin/open")
                    .args(["-a", "Activity Monitor"])
                    .status()
                    .map_err(|e| format!("open Activity Monitor failed: {e}"))?;
                if !st.success() {
                    return Err("failed to launch Activity Monitor".into());
                }
                Ok(())
            }
            "mute_host" => {
                let flag = if enabled.unwrap_or(true) {
                    "true"
                } else {
                    "false"
                };
                let script = format!("set volume output muted {flag}");
                let st = Command::new("/usr/bin/osascript")
                    .args(["-e", &script])
                    .status()
                    .map_err(|e| format!("osascript mute failed: {e}"))?;
                if !st.success() {
                    return Err("osascript mute command failed".into());
                }
                Ok(())
            }
            "sleep" => {
                let st = Command::new("/usr/bin/pmset")
                    .arg("sleepnow")
                    .status()
                    .map_err(|e| format!("pmset sleepnow failed: {e}"))?;
                if !st.success() {
                    return Err("pmset sleepnow failed".into());
                }
                Ok(())
            }
            "reboot" => {
                let osascript_ok = Command::new("/usr/bin/osascript")
                    .args(["-e", "tell application \"System Events\" to restart"])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if osascript_ok {
                    return Ok(());
                }
                let st = Command::new("/sbin/shutdown")
                    .args(["-r", "now"])
                    .status()
                    .map_err(|e| format!("shutdown -r now failed: {e}"))?;
                if !st.success() {
                    return Err(
                        "macOS reboot failed (requires interactive session or root privilege)"
                            .into(),
                    );
                }
                Ok(())
            }
            other => Err(format!("unknown macOS system action: {other}")),
        }
    }
}

#[derive(Deserialize)]
struct PreviewQuery {
    refresh: Option<String>,
    max_width: Option<u32>,
}

fn capture_host_preview(max_width: u32) -> Result<PreviewResp, String> {
    #[cfg(target_os = "windows")]
    let pair = win_native::capture_preview_jpeg(max_width)?;
    #[cfg(target_os = "macos")]
    let pair = mac_native::capture_preview_jpeg(max_width)?;
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let pair: (String, Vec<u8>) = {
        let _ = max_width;
        return Err("Preview capture requires macOS or Windows desktop".into());
    };

    let (source, jpeg) = pair;
    let mut h = Sha256::new();
    h.update(&jpeg);
    let sha256 = hex::encode(h.finalize());
    let data_base64 = base64::engine::general_purpose::STANDARD.encode(&jpeg);
    Ok(PreviewResp {
        ok: true,
        source,
        mime: "image/jpeg".into(),
        data_base64,
        sha256,
    })
}

async fn get_preview(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Query(q): Query<PreviewQuery>,
) -> Result<Json<PreviewResp>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    let max_width = q.max_width.unwrap_or(960).clamp(320, 2560);
    let refresh = matches!(
        q.refresh.as_deref().map(str::trim),
        Some("1") | Some("true") | Some("yes")
    );
    if !refresh {
        let guard = st.preview_cache.lock().await;
        if let Some((ts, cached_w, ref resp)) = *guard {
            if ts.elapsed() < Duration::from_secs(8) && cached_w == max_width {
                return Ok(Json(resp.clone()));
            }
        }
    }

    let resp = tokio::task::spawn_blocking(move || capture_host_preview(max_width))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
        })?
        .map_err(|e| (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))))?;

    if max_width <= 960 {
        *st.preview_cache.lock().await = Some((Instant::now(), max_width, resp.clone()));
    }
    Ok(Json(resp))
}

#[derive(Deserialize)]
struct SetDpiReq {
    percent: u32,
}

async fn get_display_scale(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    #[cfg(target_os = "windows")]
    {
        let (percent, recommended, available) =
            tokio::task::spawn_blocking(win_native::get_primary_dpi_scale)
                .await
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": e.to_string() })),
                    )
                })?
                .map_err(|e| (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))))?;
        Ok(Json(json!({
            "ok": true,
            "percent": percent,
            "recommended": recommended,
            "available": available,
        })))
    }
    #[cfg(target_os = "macos")]
    {
        let (percent, recommended, available) =
            tokio::task::spawn_blocking(mac_native::get_primary_display_scale)
                .await
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": e.to_string() })),
                    )
                })?;
        Ok(Json(json!({
            "ok": true,
            "percent": percent,
            "recommended": recommended,
            "available": available,
        })))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Ok(Json(json!({
            "ok": true,
            "percent": 100,
            "recommended": 100,
            "available": [100],
        })))
    }
}

async fn set_display_scale(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<SetDpiReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    #[cfg(target_os = "windows")]
    {
        let p = req.percent;
        let (percent, recommended, available) =
            tokio::task::spawn_blocking(move || win_native::set_primary_dpi_scale(p))
                .await
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": e.to_string() })),
                    )
                })?
                .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;
        Ok(Json(json!({
            "ok": true,
            "percent": percent,
            "recommended": recommended,
            "available": available,
        })))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = req.percent;
        Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Dynamic DPI scaling supported on Windows host" })),
        ))
    }
}

#[derive(Deserialize)]
struct SystemActionReq {
    action: String,
    enabled: Option<bool>,
}

fn execute_host_system_action(action: &str, enabled: Option<bool>) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        match action {
            "lock" => win_native::lock_workstation(),
            "taskmgr" => {
                std::process::Command::new("cmd.exe")
                    .args(["/c", "start", "", "taskmgr.exe"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .map_err(|e| format!("taskmgr failed: {e}"))?;
                Ok(())
            }
            "mute_host" => win_native::set_host_mute(enabled.unwrap_or(true)),
            "sleep" => win_native::suspend_system(),
            "reboot" => {
                let st = std::process::Command::new("shutdown.exe")
                    .args(["/r", "/t", "2"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .status()
                    .map_err(|e| format!("shutdown.exe failed: {e}"))?;
                if !st.success() {
                    return Err(format!("shutdown.exe /r /t 2 exited with status {st}"));
                }
                Ok(())
            }
            other => Err(format!("unknown system action: {other}")),
        }
    }
    #[cfg(target_os = "macos")]
    {
        mac_native::execute_system_action(action, enabled)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (action, enabled);
        Err("System action supported on macOS and Windows".into())
    }
}

async fn system_action(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<SystemActionReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    let act = req.action.clone();
    let en = req.enabled;
    tokio::task::spawn_blocking(move || execute_host_system_action(&act, en))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
        })?
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;
    Ok(Json(json!({ "ok": true, "action": req.action })))
}

#[derive(Deserialize)]
struct UnlockDesktopReq {
    password: String,
}

async fn system_unlock(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<UnlockDesktopReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    #[cfg(target_os = "windows")]
    {
        let pw = req.password;
        if pw.is_empty() {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "unlock password is empty" })),
            ));
        }
        let res =
            tokio::task::spawn_blocking(move || fastdesk_host_win::unlock_windows_desktop(&pw))
                .await
                .map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": e.to_string() })),
                    )
                })?;
        match res {
            Ok(msg) => Ok(Json(json!({ "ok": true, "message": msg }))),
            Err(msg) => Err((
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": msg })),
            )),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = req.password;
        Err((
            StatusCode::BAD_REQUEST,
            Json(
                json!({ "ok": false, "error": "Windows lock-screen unlock is only supported on Windows hosts" }),
            ),
        ))
    }
}

fn default_home_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        // Under LocalSystem (FastDeskService), USERPROFILE resolves to system32\config\systemprofile.
        // Always resolve the active interactive console user's real profile directory instead!
        if let Some(user) = local_username().filter(|u| !u.is_empty()) {
            let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
            let root = format!("{}\\", sys_drive.trim_end_matches(&['\\', '/'][..]));
            let real_home = PathBuf::from(root).join("Users").join(&user);
            if real_home.is_dir() {
                return real_home;
            }
        }
        PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users".into()))
    }
    #[cfg(not(target_os = "windows"))]
    {
        PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
    }
}

fn resolve_dir_shortcut(raw: Option<&str>) -> PathBuf {
    let home = default_home_dir();
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None | Some("::desktop") => {
            #[cfg(target_os = "windows")]
            if let Some(d) = win_native::known_desktop_dir() {
                let dl = d.to_string_lossy().to_ascii_lowercase();
                if !dl.contains("systemprofile") && d.is_dir() {
                    return d;
                }
            }
            let od = home.join("OneDrive").join("Desktop");
            let d = home.join("Desktop");
            if od.is_dir() {
                od
            } else if d.is_dir() {
                d
            } else {
                home
            }
        }
        Some("::home") => home,
        Some("::downloads") => {
            let d = home.join("Downloads");
            if d.is_dir() {
                d
            } else {
                home
            }
        }
        Some("::documents") => {
            let od = home.join("OneDrive").join("Documents");
            let d = home.join("Documents");
            if od.is_dir() {
                od
            } else if d.is_dir() {
                d
            } else {
                home
            }
        }
        Some(other) => PathBuf::from(other),
    }
}

#[derive(Deserialize)]
struct ListFilesQuery {
    path: Option<String>,
}

#[derive(Serialize)]
struct FileEntryItem {
    name: String,
    path: String,
    is_dir: bool,
    size: u64,
    modified_ts: u64,
}

fn is_sensitive_path(canon: &Path) -> bool {
    let lower = canon
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let blocked_segments = [
        "/.ssh",
        "/.gnupg",
        "/.aws",
        "/.kube",
        "/library/keychains",
        "/library/launchagents",
        "/library/launchdaemons",
        "/library/application support/fastdesk",
        "/appdata/roaming/fastdesk",
        "/appdata/local/fastdesk",
        "/programdata/fastdesk",
        "/start menu/programs/startup",
    ];
    if blocked_segments.iter().any(|seg| lower.contains(seg)) {
        return true;
    }
    let blocked_names = [
        "sidecar.json",
        "workspace.json",
        "p2p_identity.key",
        "trust_token.txt",
        "client.key",
        ".zshrc",
        ".zshenv",
        ".zprofile",
        ".bashrc",
        ".bash_profile",
        ".profile",
        ".gitconfig",
        "microsoft.powershell_profile.ps1",
        "profile.ps1",
    ];
    if let Some(fname) = canon.file_name().and_then(|n| n.to_str()) {
        let fl = fname.trim_end_matches(&['.', ' '][..]).to_ascii_lowercase();
        if blocked_names.iter().any(|b| fl == *b) {
            return true;
        }
    }
    false
}

fn strip_win_verbatim(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

fn path_is_within_root(path: &Path, root: &Path) -> bool {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let p = strip_win_verbatim(path)
            .to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        let r = strip_win_verbatim(root)
            .to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        p == r || p.starts_with(&format!("{r}/"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        path.starts_with(root)
    }
}

fn allowed_confined_roots() -> Result<Vec<PathBuf>, String> {
    let home = strip_win_verbatim(
        &fs::canonicalize(default_home_dir()).map_err(|e| format!("resolve home root: {e}"))?,
    );
    #[allow(unused_mut)]
    let mut roots = vec![home];
    #[cfg(target_os = "windows")]
    if let Some(desk) = win_native::known_desktop_dir() {
        if let Ok(cdesk) = fs::canonicalize(&desk) {
            let clean = strip_win_verbatim(&cdesk);
            if !roots.iter().any(|r| path_is_within_root(&clean, r)) {
                roots.push(clean);
            }
        }
    }
    Ok(roots)
}

fn validate_confined_dir(raw: &Path) -> Result<PathBuf, String> {
    let roots = allowed_confined_roots()?;
    let canon = strip_win_verbatim(
        &fs::canonicalize(raw).map_err(|e| format!("invalid path {}: {e}", raw.display()))?,
    );
    if !roots.iter().any(|r| path_is_within_root(&canon, r)) {
        return Err("path escapes user home directory".into());
    }
    if is_sensitive_path(&canon) {
        return Err("access to protected system/credential directory denied".into());
    }
    if !canon.is_dir() {
        return Err(format!("not a directory: {}", canon.display()));
    }
    Ok(canon)
}

fn validate_confined_file(raw: &Path) -> Result<PathBuf, String> {
    let roots = allowed_confined_roots()?;
    let canon = strip_win_verbatim(
        &fs::canonicalize(raw).map_err(|e| format!("invalid file {}: {e}", raw.display()))?,
    );
    if !roots.iter().any(|r| path_is_within_root(&canon, r)) {
        return Err("file escapes user home directory".into());
    }
    if is_sensitive_path(&canon) {
        return Err("access to protected credential/config file denied".into());
    }
    Ok(canon)
}

async fn list_files(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Query(q): Query<ListFilesQuery>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    let raw_target = resolve_dir_shortcut(q.path.as_deref());
    let listing = tokio::task::spawn_blocking(move || -> Result<Value, String> {
        let roots = allowed_confined_roots()?;
        let target = validate_confined_dir(&raw_target)?;
        let rd = fs::read_dir(&target).map_err(|e| format!("read_dir failed: {e}"))?;
        let mut items: Vec<FileEntryItem> = Vec::new();
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name == "." || name == ".." {
                continue;
            }
            let p = strip_win_verbatim(&ent.path());
            if is_sensitive_path(&p) {
                continue;
            }
            let meta = fs::metadata(&p).ok();
            let is_dir = meta
                .as_ref()
                .map(|m| m.is_dir())
                .unwrap_or_else(|| p.is_dir());
            let size = meta
                .as_ref()
                .map(|m| if is_dir { 0 } else { m.len() })
                .unwrap_or(0);
            let modified_ts = meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            items.push(FileEntryItem {
                name,
                path: p.to_string_lossy().to_string(),
                is_dir,
                size,
                modified_ts,
            });
        }
        items.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        items.truncate(300);
        let current_dir = target.to_string_lossy().to_string();
        let parent_dir = target
            .parent()
            .filter(|p| roots.iter().any(|r| path_is_within_root(p, r)))
            .map(|p| p.to_string_lossy().to_string());
        Ok(json!({
            "ok": true,
            "current_dir": current_dir,
            "parent_dir": parent_dir,
            "entries": items,
        }))
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
    })?
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;

    Ok(Json(listing))
}

#[derive(Deserialize)]
struct UploadQuery {
    dir: Option<String>,
    name: String,
}

async fn upload_file(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Query(q): Query<UploadQuery>,
    body: Bytes,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    let _permit = st.transfer_sem.acquire().await.map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "transfer queue closed" })),
        )
    })?;
    let safe_name = Path::new(&q.name)
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.trim().trim_end_matches(&['.', ' '][..]).to_string())
        .filter(|s| {
            !s.is_empty()
                && s != "."
                && s != ".."
                && !s.contains(':')
                && !s.contains('/')
                && !s.contains('\\')
                && !s.chars().any(|c| c.is_control())
        })
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid filename" })),
            )
        })?;
    if body.len() > MAX_TRANSFER_BYTES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({ "error": "file exceeds 256 MB limit" })),
        ));
    }
    let raw_dir = resolve_dir_shortcut(q.dir.as_deref());
    let dest = tokio::task::spawn_blocking(move || -> Result<(String, usize), String> {
        let dir = validate_confined_dir(&raw_dir)?;
        let target = dir.join(&safe_name);
        if is_sensitive_path(&target) {
            return Err("refused upload to protected file".into());
        }
        if let Ok(md) = fs::symlink_metadata(&target) {
            if md.file_type().is_symlink() {
                return Err("refused overwriting symlink target".into());
            }
        }
        // Atomic write via sibling temp file + rename to prevent symlink races and partial files
        let tmp_name = format!(
            ".fastdesk-upload-{}-{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let tmp_path = dir.join(&tmp_name);
        fs::write(&tmp_path, &body).map_err(|e| format!("write failed: {e}"))?;
        if let Ok(md) = fs::symlink_metadata(&target) {
            if md.file_type().is_symlink() {
                let _ = fs::remove_file(&tmp_path);
                return Err("refused overwriting symlink target".into());
            }
        }
        if let Err(e) = fs::rename(&tmp_path, &target) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("finalize upload failed: {e}"));
        }
        Ok((target.to_string_lossy().to_string(), body.len()))
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
    })?
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;

    Ok(Json(json!({
        "ok": true,
        "saved_path": dest.0,
        "bytes": dest.1,
    })))
}

#[derive(Deserialize)]
struct DownloadQuery {
    path: String,
}

async fn download_file(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Query(q): Query<DownloadQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    let _permit = st.transfer_sem.acquire().await.map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "transfer queue closed" })),
        )
    })?;
    let raw_path = PathBuf::from(&q.path);
    let data = tokio::task::spawn_blocking(move || -> Result<(String, Vec<u8>), String> {
        let p = validate_confined_file(&raw_path)?;
        let meta = fs::metadata(&p).map_err(|e| format!("stat failed: {e}"))?;
        if !meta.is_file() {
            return Err("not a regular file".into());
        }
        if meta.len() > MAX_TRANSFER_BYTES as u64 {
            return Err("file exceeds 256 MB limit".into());
        }
        let name: String = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file.bin")
            .chars()
            .filter(|c| !matches!(c, '"' | '\r' | '\n' | ';' | '\\' | '/'))
            .collect();
        let safe_name = if name.is_empty() {
            "file.bin".into()
        } else {
            name
        };
        let bytes = fs::read(&p).map_err(|e| format!("read failed: {e}"))?;
        Ok((safe_name, bytes))
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
    })?
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;

    let disp = format!("attachment; filename=\"{}\"", data.0);
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_DISPOSITION, disp),
        ],
        data.1,
    ))
}

const MAX_INPUT_TEXT_BYTES: usize = 4096;

#[derive(Deserialize)]
struct InputTextReq {
    text: String,
}

async fn input_text(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<InputTextReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    if req.text.len() > MAX_INPUT_TEXT_BYTES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({ "error": format!("text exceeds {MAX_INPUT_TEXT_BYTES} byte limit") })),
        ));
    }
    let char_count = req.text.chars().count();
    if req.text.is_empty() {
        return Ok(Json(json!({ "ok": true, "chars": 0, "utf16_units": 0 })));
    }
    let text = req.text;
    let utf16_units = tokio::task::spawn_blocking(move || -> Result<usize, String> {
        #[cfg(target_os = "macos")]
        {
            mac_native::inject_unicode_text(&text)
        }
        #[cfg(target_os = "windows")]
        {
            win_native::inject_unicode_text(&text)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = text;
            Err("Unicode text input is supported on macOS and Windows hosts".into())
        }
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
    })?
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;

    Ok(Json(json!({
        "ok": true,
        "chars": char_count,
        "utf16_units": utf16_units,
    })))
}

#[derive(Deserialize)]
struct WolReq {
    mac_addrs: Vec<String>,
    #[serde(default)]
    broadcast: Option<String>,
}

async fn send_wol(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<WolReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    if req.mac_addrs.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "mac_addrs must not be empty" })),
        ));
    }
    let macs: Vec<String> = req.mac_addrs.into_iter().take(16).collect();
    let broadcast = req.broadcast;
    let total_sent = tokio::task::spawn_blocking(move || -> Result<usize, String> {
        let mut total = 0usize;
        let mut last_err: Option<String> = None;
        for mac in macs {
            match fastdesk_p2p::wol::send_magic_packet(&mac, broadcast.as_deref()) {
                Ok(n) => total += n,
                Err(e) => last_err = Some(e),
            }
        }
        if total > 0 {
            Ok(total)
        } else {
            Err(last_err.unwrap_or_else(|| "no valid MAC address provided".into()))
        }
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
    })?
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;

    Ok(Json(json!({ "ok": true, "sent": total_sent })))
}

#[derive(Deserialize, Default)]
struct TokenQuery {
    #[serde(default)]
    token: Option<String>,
}

#[derive(Deserialize, Default)]
struct TerminalOutputQuery {
    #[serde(default)]
    offset: Option<u64>,
    #[serde(default)]
    token: Option<String>,
}

async fn list_terminal_sessions(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth_with_query(&headers, q.token.as_deref(), &st.cfg.trust_token)?;
    let sessions = st.terminals.list_sessions();
    Ok(Json(json!({
        "ok": true,
        "host_os": terminal::host_os_name(),
        "default_shell": terminal::default_shell_name(),
        "available_shells": terminal::available_shells(),
        "sessions": sessions,
    })))
}

async fn create_terminal_session(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
    body: Option<Json<terminal::CreateTerminalReq>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth_with_query(&headers, q.token.as_deref(), &st.cfg.trust_token)?;
    let req = body.map(|b| b.0).unwrap_or_default();
    let st_bg = Arc::clone(&st);
    let info =
        tokio::task::spawn_blocking(move || -> Result<terminal::TerminalSessionInfo, String> {
            let home = default_home_dir();
            let sess = st_bg.terminals.create_session(req, &home)?;
            Ok(sess.info())
        })
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
        })?
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;

    Ok(Json(json!({
        "ok": true,
        "session": info,
    })))
}

async fn terminal_ws(
    State(st): State<Arc<SharedState>>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, (StatusCode, Json<Value>)> {
    check_auth_with_query(&headers, q.token.as_deref(), &st.cfg.trust_token)?;
    let session = st.terminals.get_session(&id).ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("terminal session '{id}' not found") })),
        )
    })?;
    Ok(ws
        .on_upgrade(move |socket| terminal::handle_terminal_ws(socket, session))
        .into_response())
}

async fn terminal_input(
    State(st): State<Arc<SharedState>>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
    Json(req): Json<terminal::TerminalInputReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth_with_query(&headers, q.token.as_deref(), &st.cfg.trust_token)?;
    let session = st.terminals.get_session(&id).ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("terminal session '{id}' not found") })),
        )
    })?;
    let bytes: Vec<u8> = if let Some(b64) = req.data_b64 {
        base64::engine::general_purpose::STANDARD
            .decode(b64.as_bytes())
            .map_err(|e| {
                (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("invalid base64 data_b64: {e}") })),
                )
            })?
    } else if let Some(s) = req.data {
        s.into_bytes()
    } else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "missing 'data' or 'data_b64' field" })),
        ));
    };

    let written = tokio::task::spawn_blocking(move || session.write_input(&bytes))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
        })?
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;

    Ok(Json(json!({ "ok": true, "written": written })))
}

async fn terminal_resize(
    State(st): State<Arc<SharedState>>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
    Json(req): Json<terminal::TerminalResizeReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth_with_query(&headers, q.token.as_deref(), &st.cfg.trust_token)?;
    let session = st.terminals.get_session(&id).ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("terminal session '{id}' not found") })),
        )
    })?;
    let (cols, rows) = tokio::task::spawn_blocking(move || session.resize(req.cols, req.rows))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
        })?
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;

    Ok(Json(json!({ "ok": true, "cols": cols, "rows": rows })))
}

async fn terminal_output(
    State(st): State<Arc<SharedState>>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    Query(q): Query<TerminalOutputQuery>,
) -> Result<Json<terminal::TerminalOutputPage>, (StatusCode, Json<Value>)> {
    check_auth_with_query(&headers, q.token.as_deref(), &st.cfg.trust_token)?;
    let session = st.terminals.get_session(&id).ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("terminal session '{id}' not found") })),
        )
    })?;
    Ok(Json(session.read_output(q.offset.unwrap_or(0))))
}

async fn delete_terminal_session(
    State(st): State<Arc<SharedState>>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth_with_query(&headers, q.token.as_deref(), &st.cfg.trust_token)?;
    let st_bg = Arc::clone(&st);
    let id_bg = id.clone();
    let removed = tokio::task::spawn_blocking(move || st_bg.terminals.delete_session(&id_bg))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
        })?;
    if removed.is_none() {
        return Err((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("terminal session '{id}' not found") })),
        ));
    }
    Ok(Json(json!({ "ok": true, "id": id })))
}

async fn echo_connection_close(req: Request, next: Next) -> Response {
    if fastdesk_p2p::windows_user_host_dir().is_some()
        && matches!(
            req.uri().path(),
            "/v1/auto-pair"
                | "/v1/grant-full-perm"
                | "/v1/system/unlock"
                | "/v1/system/self-update"
                | "/v1/system/self-update/status"
        )
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let want_close = req
        .headers()
        .get(header::CONNECTION)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase().contains("close"))
        .unwrap_or(false);
    let mut resp = next.run(req).await;
    if want_close && resp.status() != StatusCode::SWITCHING_PROTOCOLS {
        resp.headers_mut()
            .insert(header::CONNECTION, HeaderValue::from_static("close"));
    }
    resp
}

fn media_tunnel_config(
    key: [u8; 32],
    media: u16,
    sidecar: u16,
    token: Option<String>,
) -> HostTunnelConfig {
    let mut cfg = HostTunnelConfig::for_native_host_and_sidecar(key, media, sidecar, token);
    if fastdesk_p2p::windows_user_host_dir().is_some() {
        cfg.allowed_tcp_ports.retain(|&port| port == sidecar);
        cfg.allowed_udp_ports.clear();
    }
    cfg
}

fn build_router(state: Arc<SharedState>) -> Router {
    Router::new()
        .route("/v1/health", get(health))
        .route(
            "/v1/local/host-announcement",
            get(get_local_host_announcement),
        )
        .route("/v1/host/stop", post(host_stop))
        .route("/v1/host/resume", post(host_resume))
        .route("/v1/p2p-config", post(update_p2p_config))
        .route("/v1/auto-pair", post(auto_pair))
        .route("/v1/grant-full-perm", post(grant_full_perm))
        .route("/v1/clipboard", get(get_clipboard).post(set_clipboard))
        .route("/v1/privacy", post(set_privacy))
        .route("/v1/preview", get(get_preview))
        .route(
            "/v1/display-scale",
            get(get_display_scale).post(set_display_scale),
        )
        .merge(desktop_controls::routes())
        .route(
            "/v1/agent/mcp",
            post(agent::bridge).layer(DefaultBodyLimit::max(32768)),
        )
        .route("/v1/system-action", post(system_action))
        .route("/v1/system/unlock", post(system_unlock))
        .route("/v1/system/self-update", post(post_system_self_update))
        .route(
            "/v1/system/self-update/status",
            get(get_system_self_update_status),
        )
        .route("/v1/input/text", post(input_text))
        .route("/v1/wol", post(send_wol))
        .route(
            "/v1/terminal/sessions",
            get(list_terminal_sessions).post(create_terminal_session),
        )
        .route(
            "/v1/terminal/sessions/{id}",
            delete(delete_terminal_session),
        )
        .route("/v1/terminal/sessions/{id}/ws", get(terminal_ws))
        .route("/v1/terminal/sessions/{id}/input", post(terminal_input))
        .route("/v1/terminal/sessions/{id}/resize", post(terminal_resize))
        .route("/v1/terminal/sessions/{id}/output", get(terminal_output))
        .route("/v1/files/list", get(list_files))
        .route(
            "/v1/files/upload",
            post(upload_file).layer(DefaultBodyLimit::max(MAX_TRANSFER_BYTES)),
        )
        .route("/v1/files/download", get(download_file))
        .layer(middleware::from_fn(echo_connection_close))
        .with_state(state)
}

fn main() {
    #[cfg(target_os = "windows")]
    {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--service") {
            let ok = fastdesk_host_win::run_windows_service();
            if !ok {
                eprintln!("FastDeskService: StartServiceCtrlDispatcher failed (must be started by Windows SCM)");
                std::process::exit(1);
            }
            return;
        }
        if args.iter().any(|a| a == "--apply-staged-update") {
            std::process::exit(self_update::run_apply_staged_update_cli(&args));
        }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build tokio runtime");
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--mcp") {
        rt.block_on(agent::stdio());
        return;
    }
    rt.block_on(async_main());
}

async fn async_main() {
    #[cfg(target_os = "windows")]
    {
        win_native::enable_per_monitor_dpi_awareness();
        win_native::disable_timer_resolution_throttling();
        if std::env::var_os("FASTDESK_USER_HOST").as_deref() == Some(std::ffi::OsStr::new("1")) {
            use std::io::Read;
            // Only Desktop owns the pipe writer. EOF also closes the host when
            // the desktop crashes, before the child can become an orphan.
            let mut start = [0; 1];
            if fastdesk_p2p::windows_user_host_dir().is_none()
                || !agent::interactive()
                || std::io::stdin().read_exact(&mut start).is_err()
                || start != [1]
            {
                eprintln!("User host requires a non-elevated interactive profile.");
                std::process::exit(1);
            }
            std::thread::spawn(|| {
                let _ = std::io::stdin().read(&mut [0u8; 1]);
                std::process::exit(0);
            });
        } else {
            self_update::schedule_stale_update_cleanup();
        }
    }

    let path = config_path();
    let raw = fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!(
            "Failed to read FastDesk sidecar config at {}: {e}",
            path.display()
        );
        std::process::exit(1);
    });
    #[allow(unused_mut)]
    let mut cfg: SidecarConfig = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .unwrap_or_else(|e| {
            eprintln!("Invalid sidecar.json: {e}");
            std::process::exit(1);
        });
    if cfg.trust_token.trim().len() < 16 {
        eprintln!("Refusing to start FastDesk Sidecar: trust_token must be at least 16 characters");
        std::process::exit(1);
    }

    let listen_addr: SocketAddr = cfg.listen.parse().expect("invalid listen address");
    if fastdesk_p2p::windows_user_host_dir().is_some()
        && listen_addr != SocketAddr::from(([127, 0, 0, 1], 27995))
    {
        eprintln!("Invalid user host loopback listener.");
        std::process::exit(1);
    }
    // Acquire the sidecar TCP listener FIRST as an atomic single-instance lock BEFORE starting
    // embedded native hosts (:37989). Prevents two concurrently launched sidecars (e.g. logon task
    // + desktop app startup) from racing where instance B sees instance A's :37989, skips win_host,
    // steals :27995, and causes instance A to exit and tear down :37989!
    let listener = match tokio::net::TcpListener::bind(listen_addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("FastDesk Sidecar already active on {listen_addr} ({e}); exiting duplicate instance cleanly.");
            return;
        }
    };

    // A duplicate instance must exit before synchronizing workspace credentials.
    #[cfg(target_os = "windows")]
    if let Some(root) = fastdesk_p2p::windows_user_host_dir() {
        cfg.workspace_passphrase.clear();
        if !sync_p2p_fields_from_workspace_json(&mut cfg, &path, &root.join("workspace.json")) {
            eprintln!("No current desktop workspace available.");
            std::process::exit(1);
        }
    } else if let Some(user) = local_username().filter(|u| !u.is_empty()) {
        let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let root = format!("{}\\", sys_drive.trim_end_matches(&['\\', '/'][..]));
        let ws_path = PathBuf::from(root)
            .join("Users")
            .join(&user)
            .join("AppData")
            .join("Roaming")
            .join("FastDesk")
            .join("workspace.json");
        // The portable smoke test uses a paired workspace next to its own
        // sidecar config. Never import credentials from the installed app.
        #[cfg(debug_assertions)]
        let ws_path = if matches!(
            std::env::var("FASTDESK_WIN_LAB").as_deref(),
            Ok("host" | "client")
        ) && std::env::var_os("FASTDESK_SIDECAR_CONFIG").is_some()
        {
            path.with_file_name("workspace.json")
        } else {
            ws_path
        };
        if sync_p2p_fields_from_workspace_json(&mut cfg, &path, &ws_path) {
            println!("Synced workspace P2P config from {}", ws_path.display());
        }
    }

    let http = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("build reqwest client");

    #[cfg(target_os = "macos")]
    let mac_host: Option<Arc<fastdesk_host_mac::MacHostHandle>> = {
        // On macOS, fastdesk-desktop owns :37989 in-process (TCC single-identity).
        // Only start embedded host inside sidecar if :37989 is not already active.
        let existing = detect_local_media_backend();
        if existing.0 {
            println!(
                "FastDesk Native host already listening ({}:{}), skipping sidecar-embedded fastdesk-host-mac",
                existing.1, existing.2
            );
            None
        } else {
            let host_port = fastdesk_host_mac::DEFAULT_MAC_HOST_PORT;
            match fastdesk_host_mac::MacHostHandle::start(local_hostname(), host_port) {
                Ok(h) => {
                    println!(
                        "FastDesk Native macOS Host active on :{} (HTTPS :{}, RTSP :{}, codecs=0x{:x})",
                        h.media_port(),
                        h.media_port().saturating_sub(5),
                        h.media_port().saturating_add(21),
                        h.codec_mask(),
                    );
                    Some(Arc::new(h))
                }
                Err(e) => {
                    eprintln!("FastDesk Native macOS Host failed to start on :{host_port}: {e}");
                    None
                }
            }
        }
    };

    let initial_paused =
        fastdesk_p2p::windows_user_host_dir().is_some() || host_paused_flag_path(&path).is_file();
    let host_paused = Arc::new(AtomicBool::new(initial_paused));
    let (host_ctrl_tx, host_ctrl_rx) = tokio::sync::watch::channel(!initial_paused);
    if initial_paused {
        println!("FastDesk Sidecar starting in paused state (host_paused.flag present)");
    }
    #[cfg(target_os = "windows")]
    let engine_child_pid: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));

    #[cfg(target_os = "windows")]
    let (win_host, engine_managed): (Option<Arc<fastdesk_host_win::WinHostHandle>>, bool) = {
        if fastdesk_p2p::windows_user_host_dir().is_some() {
            // The interactive profile serves Core directly on authenticated QUIC.
            (None, false)
        } else if let Some(engine_exe) = embedded_engine::find_engine_exe() {
            match embedded_engine::prepare_and_start(
                engine_exe,
                &mut cfg,
                &path,
                host_ctrl_rx.clone(),
                Arc::clone(&engine_child_pid),
            ) {
                Ok(()) => {
                    if !initial_paused {
                        // Wait briefly for the headless embedded engine to bind :37989
                        for _ in 0..20 {
                            if detect_local_media_backend().0 {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                    }
                    (None, true)
                }
                Err(e) => {
                    eprintln!("Embedded streaming engine failed to prepare ({e}); falling back to built-in host-win");
                    let host_port = fastdesk_host_win::DEFAULT_WIN_HOST_PORT;
                    let h = fastdesk_host_win::WinHostHandle::start(local_hostname(), host_port)
                        .ok()
                        .map(Arc::new);
                    (h, false)
                }
            }
        } else {
            let existing = detect_local_media_backend();
            if existing.0 {
                println!(
                    "FastDesk Native host already listening ({}:{}), reusing existing instance",
                    existing.1, existing.2
                );
                (None, false)
            } else {
                let host_port = fastdesk_host_win::DEFAULT_WIN_HOST_PORT;
                match fastdesk_host_win::WinHostHandle::start(local_hostname(), host_port) {
                    Ok(h) => {
                        println!(
                            "FastDesk Native Windows Host active on :{} (HTTPS :{}, RTSP :{}, codecs=0x{:x})",
                            h.media_port(),
                            h.media_port().saturating_sub(5),
                            h.media_port().saturating_add(21),
                            h.codec_mask(),
                        );
                        (Some(Arc::new(h)), false)
                    }
                    Err(e) => {
                        eprintln!(
                            "FastDesk Native Windows Host failed to start on :{host_port}: {e}"
                        );
                        (None, false)
                    }
                }
            }
        }
    };
    #[cfg(not(target_os = "windows"))]
    let engine_managed = false;

    let init_p2p_cfg = SidecarP2pConfig::from_sidecar_config(&cfg);
    let (p2p_cfg_tx, p2p_cfg_rx) = tokio::sync::watch::channel(init_p2p_cfg);
    let state = Arc::new(SharedState {
        cfg,
        cfg_path: path.clone(),
        http,
        engine_managed,
        host_paused: Arc::clone(&host_paused),
        host_ctrl_tx,
        p2p_cfg_tx,
        p2p_cfg_lock: tokio::sync::Mutex::new(()),
        #[cfg(target_os = "windows")]
        local_host_announcement: Arc::new(Mutex::new(None)),
        #[cfg(target_os = "windows")]
        engine_child_pid,
        engine_cookie: tokio::sync::Mutex::new(None),
        last_remote_clip_sha: Mutex::new(String::new()),
        last_local_clip_cache: Mutex::new((None, None)),
        clip_lock: tokio::sync::Mutex::new(()),
        preview_cache: tokio::sync::Mutex::new(None),
        transfer_sem: tokio::sync::Semaphore::new(2),
        terminals: terminal::TerminalManager::new(),
        self_update: Arc::new(self_update::SelfUpdateManager::new()),
        #[cfg(target_os = "macos")]
        mac_host,
        #[cfg(target_os = "windows")]
        win_host,
    });

    tokio::spawn(run_sidecar_zk_p2p(
        listen_addr.port(),
        Arc::clone(&host_paused),
        host_ctrl_rx,
        p2p_cfg_rx,
        #[cfg(target_os = "windows")]
        LocalHostAnnouncementPublisher(Arc::clone(&state.local_host_announcement)),
    ));

    let app = build_router(state);

    println!("FastDesk Sidecar listening on http://{listen_addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("serve sidecar");
}

async fn run_sidecar_zk_p2p(
    sidecar_port: u16,
    host_paused: Arc<AtomicBool>,
    mut host_ctrl_rx: tokio::sync::watch::Receiver<bool>,
    mut p2p_cfg_rx: tokio::sync::watch::Receiver<SidecarP2pConfig>,
    #[cfg(target_os = "windows")] local_host_announcement: LocalHostAnnouncementPublisher,
) {
    loop {
        let cfg = p2p_cfg_rx.borrow_and_update().clone();
        let Ok(keys) = workspace_keys(&cfg.workspace_passphrase, cfg.kdf_version).await else {
            if !cfg.workspace_passphrase.trim().is_empty() {
                eprintln!("Sidecar P2P waiting: invalid workspace_passphrase");
            }
            if p2p_cfg_rx.changed().await.is_err() {
                return;
            }
            continue;
        };

        let enabled_relays = cfg.enabled_relay_servers();
        let relay_candidates: Vec<String> = enabled_relays.iter().map(|r| r.url.clone()).collect();
        let relay_invites = cfg.relay_invites_map();
        let relay_opt = cfg.effective_relay_url();
        let rv_url = cfg.effective_rendezvous_url();
        #[cfg(target_os = "windows")]
        let sidecar_key_path = {
            let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
            Some(
                fastdesk_p2p::windows_user_host_dir()
                    .map(|dir| dir.join("host-identity.key"))
                    .unwrap_or_else(|| PathBuf::from(pd).join("FastDesk").join("p2p_identity.key")),
            )
        };
        #[cfg(not(target_os = "windows"))]
        let sidecar_key_path: Option<PathBuf> = None;

        let node = match P2pNode::bind_multi_with_port(
            NodeOptions {
                relay_url: relay_opt.clone(),
                invite_code: if cfg.invite_code.trim().is_empty() {
                    None
                } else {
                    Some(cfg.invite_code.clone())
                },
                direct_only: cfg.direct_only,
                insecure_relay_tls: false,
                key_path: sidecar_key_path,
                ephemeral_key: false,
            },
            Some(sidecar_port),
            relay_candidates,
            cfg.relay_selection_mode.clone(),
            relay_invites,
        )
        .await
        {
            Ok(n) => n,
            Err(e) => {
                eprintln!("Sidecar P2P bind failed: {e}");
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                    res = p2p_cfg_rx.changed() => {
                        if res.is_err() {
                            return;
                        }
                    }
                }
                continue;
            }
        };
        #[cfg(target_os = "windows")]
        let node = Arc::new(node);

        let (media_ready, media_engine, active_media_port) =
            if fastdesk_p2p::windows_user_host_dir().is_some() {
                (true, "fastdesk-host", NATIVE_HOST_PORT)
            } else {
                tokio::task::spawn_blocking(detect_local_media_backend)
                    .await
                    .unwrap_or((false, "none", NATIVE_HOST_PORT))
            };

        let host_name = local_hostname();
        let ep_id = node.endpoint_id().to_string();

        #[cfg(target_os = "windows")]
        let core_server = {
            let hn = host_name.clone();
            let backend = tokio::task::spawn_blocking(move || {
                Arc::new(if fastdesk_p2p::windows_user_host_dir().is_some() {
                    fastdesk_host_win::WinCoreBackend::interactive_user(hn)
                } else {
                    fastdesk_host_win::WinCoreBackend::new(hn)
                })
            })
            .await
            .ok();
            backend.map(|b| {
                let srv = fastdesk_core_proto::session::CoreHostServer::new(
                    b,
                    fastdesk_core_proto::session::CoreHostConfig {
                        auth_key: keys.auth_key,
                        allowed_clients: None,
                    },
                );
                if let Some(dir) = fastdesk_p2p::windows_user_host_dir() {
                    let namespace = keys.namespace_id.clone();
                    srv.set_scoped_agent_factory(move |peer, live| {
                        agent::open_user(&dir, &namespace, peer, live)
                    });
                } else {
                    let namespace = keys.namespace_id.clone();
                    srv.set_scoped_agent_factory(move |peer, live| {
                        if std::env::var_os("FASTDESK_AGENT_PEER").is_some() {
                            return agent::open(peer, live);
                        }
                        let dir = fastdesk_p2p::windows_active_user_assistant_dir()?;
                        agent::open_user(&dir, &namespace, peer, live)
                    });
                }
                srv.set_enabled(!host_paused.load(Ordering::Relaxed));
                srv
            })
        };
        #[cfg(target_os = "macos")]
        let core_server = {
            let hn = host_name.clone();
            let backend = Arc::new(fastdesk_host_mac::MacCoreBackend::new(hn));
            let srv = fastdesk_core_proto::session::CoreHostServer::new(
                backend,
                fastdesk_core_proto::session::CoreHostConfig {
                    auth_key: keys.auth_key,
                    allowed_clients: None,
                },
            );
            srv.set_agent_factory(agent::open);
            srv.set_enabled(!host_paused.load(Ordering::Relaxed));
            Some(srv)
        };

        let core_dispatcher: Arc<Mutex<Option<CoreConnDispatcher>>> = {
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            {
                let disp = core_server.as_ref().map(|srv| {
                    let s = Arc::clone(srv);
                    Arc::new(
                        move |conn: fastdesk_p2p::iroh::endpoint::Connection,
                              local_ep: [u8; 32]| {
                            let s2 = Arc::clone(&s);
                            tokio::spawn(async move {
                                s2.handle_connection(conn, local_ep).await;
                            });
                        },
                    ) as CoreConnDispatcher
                });
                Arc::new(Mutex::new(disp))
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                Arc::new(Mutex::new(None))
            }
        };

        let media_ready = media_ready
            && (fastdesk_p2p::windows_user_host_dir().is_none()
                || core_dispatcher.lock().is_ok_and(|slot| slot.is_some()));
        let host_cfg = media_tunnel_config(
            keys.auth_key,
            active_media_port,
            sidecar_port,
            Some(cfg.trust_token.clone()),
        );
        let paused_at_bind = host_paused.load(Ordering::Acquire);
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if let Some(ref srv) = core_server {
            srv.set_enabled(!paused_at_bind);
        }
        let slot = Arc::new(tokio::sync::Mutex::new(
            (!paused_at_bind).then_some(host_cfg),
        ));
        let punch_ctx: Arc<Mutex<Option<PunchContext>>> = Arc::new(Mutex::new(if paused_at_bind {
            None
        } else {
            node.punch_context(keys.auth_key, None)
        }));
        let active_conns: Arc<Mutex<Vec<fastdesk_p2p::iroh::endpoint::Connection>>> =
            Arc::new(Mutex::new(Vec::new()));
        let acceptor = spawn_host_acceptor_full(
            node.endpoint.clone(),
            Arc::clone(&slot),
            Arc::clone(&active_conns),
            Arc::clone(&core_dispatcher),
            Arc::clone(&punch_ctx),
        );
        let mut standby_acceptors: Vec<(
            fastdesk_p2p::iroh::Endpoint,
            tokio::task::JoinHandle<()>,
        )> = Vec::new();
        if !cfg.direct_only {
            let primary_norm = node
                .relay_url
                .as_ref()
                .map(|u| normalize_relay_url(u.as_str()))
                .or_else(|| relay_opt.as_deref().map(normalize_relay_url));
            let mut seen_standby = HashSet::new();
            for entry in &enabled_relays {
                let norm = normalize_relay_url(&entry.url);
                if norm.is_empty() || primary_norm.as_deref() == Some(norm.as_str()) {
                    continue;
                }
                if !seen_standby.insert(norm.clone()) {
                    continue;
                }
                let inv = if entry.invite_code.trim().is_empty() {
                    None
                } else {
                    Some(entry.invite_code.as_str())
                };
                match node.bind_standby_relay_endpoint(&norm, inv).await {
                    Ok(ep) => {
                        let task = spawn_host_acceptor_full(
                            ep.clone(),
                            Arc::clone(&slot),
                            Arc::clone(&active_conns),
                            Arc::clone(&core_dispatcher),
                            Arc::clone(&punch_ctx),
                        );
                        standby_acceptors.push((ep, task));
                        if standby_acceptors.len() >= 4 {
                            break;
                        }
                    }
                    Err(e) => {
                        eprintln!("Sidecar standby relay bind ({norm}) skipped: {e}");
                    }
                }
            }
        }
        let mut ann_relay_urls: Vec<String> = Vec::new();
        if !cfg.direct_only {
            let resolved_primary = node
                .relay_url
                .as_ref()
                .map(|u| normalize_relay_url(u.as_str()))
                .or_else(|| relay_opt.as_deref().map(normalize_relay_url))
                .filter(|u| !u.is_empty());
            if let Some(ref p) = resolved_primary {
                ann_relay_urls.push(p.clone());
            }
            for entry in &enabled_relays {
                let norm = normalize_relay_url(&entry.url);
                if !norm.is_empty() && !ann_relay_urls.contains(&norm) {
                    ann_relay_urls.push(norm);
                    if ann_relay_urls.len() >= 6 {
                        break;
                    }
                }
            }
        }
        let make_ann =
            |ready: bool, engine: &str, mport: u16, addrs: Vec<String>, mac_addrs: Vec<String>| {
                DeviceAnnouncement {
                    device_id: ep_id.clone(),
                    hostname: host_name.clone(),
                    os: if cfg!(target_os = "windows") {
                        OsKind::Windows
                    } else if cfg!(target_os = "macos") {
                        OsKind::MacOS
                    } else {
                        OsKind::Linux
                    },
                    endpoint_id: ep_id.clone(),
                    direct_addrs: addrs,
                    relay_url: relay_opt.clone(),
                    relay_urls: ann_relay_urls.clone(),
                    media_port: mport,
                    sidecar_port,
                    codec_summary: if ready {
                        format!("HEVC 10-bit 4:4:4 · {engine}")
                    } else {
                        "未检测到媒体服务（仅文件/剪贴板）".into()
                    },
                    media_ready: Some(ready),
                    media_engine: engine.to_string(),
                    ssh_user: local_username(),
                    mac_addrs,
                    updated_at: 0,
                }
            };

        let initial_macs = tokio::task::spawn_blocking(fastdesk_p2p::wol::collect_local_mac_addrs)
            .await
            .unwrap_or_default();
        let ann = make_ann(
            media_ready,
            media_engine,
            active_media_port,
            node.direct_addrs(),
            initial_macs,
        );
        let mut beacon = if cfg.enable_lan_mdns && !paused_at_bind {
            LanBeacon::start(&keys, Some(&ann)).ok()
        } else {
            None
        };
        let mut last_state = (media_ready, active_media_port);

        // Force the first active tick to reconcile a resume racing endpoint bind.
        let mut was_paused = paused_at_bind;
        let mut should_exit = false;
        println!(
            "FastDesk Sidecar ZK-P2P active: endpoint={ep_id} relay={:?} rv={rv_url} media_ready={media_ready} ({media_engine}:{active_media_port})",
            relay_opt
        );
        loop {
            if host_paused.load(Ordering::Relaxed) {
                if !was_paused {
                    #[cfg(target_os = "windows")]
                    local_host_announcement.clear();
                    was_paused = true;
                    *slot.lock().await = None;
                    *punch_ctx.lock().unwrap() = None;
                    #[cfg(any(target_os = "windows", target_os = "macos"))]
                    if let Some(ref srv) = core_server {
                        srv.set_enabled(false);
                        srv.stop_active_session().await;
                    }
                    if let Ok(mut g) = active_conns.lock() {
                        for c in g.drain(..) {
                            c.close(1u32.into(), b"host_paused");
                        }
                    }
                    drop(beacon.take());
                    println!("FastDesk Sidecar ZK-P2P paused (host stopped)");
                }
                tokio::select! {
                    res = host_ctrl_rx.changed() => {
                        if res.is_err() {
                            should_exit = true;
                            break;
                        }
                    }
                    res = p2p_cfg_rx.changed() => {
                        if res.is_err() {
                            should_exit = true;
                        }
                        break;
                    }
                }
                continue;
            }
            let resumed_now = was_paused;
            was_paused = false;

            let (cur_ready, cur_engine, cur_port) =
                if fastdesk_p2p::windows_user_host_dir().is_some() {
                    (
                        core_dispatcher.lock().is_ok_and(|slot| slot.is_some()),
                        media_engine,
                        active_media_port,
                    )
                } else {
                    tokio::task::spawn_blocking(detect_local_media_backend)
                        .await
                        .unwrap_or((false, "none", NATIVE_HOST_PORT))
                };
            let cur_macs = tokio::task::spawn_blocking(fastdesk_p2p::wol::collect_local_mac_addrs)
                .await
                .unwrap_or_default();
            let latest = make_ann(
                cur_ready,
                cur_engine,
                cur_port,
                node.direct_addrs(),
                cur_macs,
            );

            if resumed_now || (cur_ready, cur_port) != last_state {
                last_state = (cur_ready, cur_port);
                #[cfg(any(target_os = "windows", target_os = "macos"))]
                if resumed_now {
                    if let Some(ref srv) = core_server {
                        srv.set_enabled(true);
                    }
                }
                *punch_ctx.lock().unwrap() = node.punch_context(keys.auth_key, None);
                *slot.lock().await = Some(media_tunnel_config(
                    keys.auth_key,
                    cur_port,
                    sidecar_port,
                    Some(cfg.trust_token.clone()),
                ));
                if cfg.enable_lan_mdns {
                    drop(beacon.take());
                    beacon = LanBeacon::start(&keys, Some(&latest)).ok();
                }
            }
            let _ = &beacon;
            #[cfg(target_os = "windows")]
            {
                let node = Arc::clone(&node);
                *local_host_announcement
                    .0
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(LocalHostAnnouncement {
                    announcement: latest.clone(),
                    direct_addrs: Box::new(move || node.direct_addrs()),
                    p2p_config: p2p_cfg_rx.clone(),
                    host_control: host_ctrl_rx.clone(),
                });
            }

            if let Err(e) = announce_self_via(
                node.bypass_proxy_url(),
                &rv_url,
                &cfg.invite_code,
                &keys,
                &latest,
                90,
            )
            .await
            {
                eprintln!("Sidecar announce error: {e}");
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(20)) => {}
                res = host_ctrl_rx.changed() => {
                    if res.is_err() {
                        should_exit = true;
                        break;
                    }
                }
                res = p2p_cfg_rx.changed() => {
                    if res.is_err() {
                        should_exit = true;
                    }
                    break;
                }
            }
        }

        #[cfg(target_os = "windows")]
        local_host_announcement.clear();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if let Some(ref srv) = core_server {
            srv.set_enabled(false);
            srv.stop_active_session().await;
        }
        *slot.lock().await = None;
        *punch_ctx.lock().unwrap() = None;
        if let Ok(mut g) = active_conns.lock() {
            for c in g.drain(..) {
                c.close(1u32.into(), b"p2p_config_reloaded");
            }
        }
        drop(beacon.take());
        acceptor.abort();
        for (sep, task) in standby_acceptors.drain(..) {
            task.abort();
            sep.close().await;
        }
        node.endpoint.close().await;
        if should_exit {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn check_auth_accepts_bearer_and_x_fastdesk_token() {
        let mut h_bearer = HeaderMap::new();
        h_bearer.insert("authorization", HeaderValue::from_static("Bearer sec-123"));
        assert!(check_auth(&h_bearer, "sec-123").is_ok());
        assert!(check_auth(&h_bearer, "wrong").is_err());

        let mut h_x = HeaderMap::new();
        h_x.insert("x-fastdesk-token", HeaderValue::from_static("sec-123"));
        assert!(check_auth(&h_x, "sec-123").is_ok());

        let empty = HeaderMap::new();
        assert!(check_auth(&empty, "sec-123").is_err());

        // Query parameter fallback for terminal/WebSocket routes
        assert!(check_auth_with_query(&empty, Some("sec-123"), "sec-123").is_ok());
        assert!(check_auth_with_query(&empty, Some("wrong"), "sec-123").is_err());
        assert!(check_auth_with_query(&empty, Some(""), "sec-123").is_err());
    }

    fn test_shared_state(token: &str) -> Arc<SharedState> {
        test_shared_state_with_path(token, PathBuf::new())
    }

    fn test_shared_state_with_path(token: &str, cfg_path: PathBuf) -> Arc<SharedState> {
        let (tx, _rx) = tokio::sync::watch::channel(true);
        let cfg = SidecarConfig {
            listen: "127.0.0.1:0".into(),
            trust_token: token.into(),
            engine_web_url: default_engine_web_url(),
            engine_user: default_engine_user(),
            engine_pass: String::new(),
            kdf_version: 1,
            workspace_passphrase: String::new(),
            rendezvous_url: String::new(),
            relay_url: String::new(),
            invite_code: String::new(),
            direct_only: false,
            enable_lan_mdns: false,
            relay_servers: Vec::new(),
            disabled_builtin_relays: Vec::new(),
            relay_selection_mode: default_auto_mode(),
            selected_relay_url: String::new(),
        };
        let (p2p_cfg_tx, _p2p_rx) =
            tokio::sync::watch::channel(SidecarP2pConfig::from_sidecar_config(&cfg));
        Arc::new(SharedState {
            cfg,
            cfg_path,
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            engine_managed: false,
            host_paused: Arc::new(AtomicBool::new(false)),
            host_ctrl_tx: tx,
            p2p_cfg_tx,
            p2p_cfg_lock: tokio::sync::Mutex::new(()),
            #[cfg(target_os = "windows")]
            local_host_announcement: Arc::new(Mutex::new(None)),
            #[cfg(target_os = "windows")]
            engine_child_pid: Arc::new(Mutex::new(None)),
            engine_cookie: tokio::sync::Mutex::new(None),
            last_remote_clip_sha: Mutex::new(String::new()),
            last_local_clip_cache: Mutex::new((None, None)),
            clip_lock: tokio::sync::Mutex::new(()),
            preview_cache: tokio::sync::Mutex::new(None),
            transfer_sem: tokio::sync::Semaphore::new(2),
            terminals: terminal::TerminalManager::new(),
            self_update: Arc::new(self_update::SelfUpdateManager::new()),
            #[cfg(target_os = "macos")]
            mac_host: None,
            #[cfg(target_os = "windows")]
            win_host: None,
        })
    }

    #[tokio::test]
    async fn desktop_routes_require_host_auth_and_validate_without_accessing_the_desktop() {
        const TOKEN: &str = "test-desktop-control-token";
        let state = test_shared_state(TOKEN);
        let app = build_router(Arc::clone(&state));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        for (path, payload) in [
            ("windows", json!({})),
            ("ui-hit", json!({"x": 0.5, "y": 0.5})),
            ("text-selection", json!({"action": "clear"})),
            (
                "display-profile",
                json!({"mode": "native", "viewport_w": 390, "viewport_h": 850}),
            ),
        ] {
            let response = client
                .post(format!("http://{address}/v1/{path}"))
                .json(&payload)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
        }
        let response = client
            .post(format!("http://{address}/v1/ui-hit"))
            .header("X-FastDesk-Token", TOKEN)
            .json(&json!({"x": 1.01, "y": 0.5}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let response = client
            .post(format!("http://{address}/v1/display-profile"))
            .header("X-FastDesk-Token", TOKEN)
            .json(&json!({"mode": "native", "viewport_w": 390, "viewport_h": 850}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({
                "ok": true, "mode": "native", "width": 390, "height": 850,
            })
        );
        state.host_paused.store(true, Ordering::Release);
        let response = client
            .post(format!("http://{address}/v1/windows"))
            .header("X-FastDesk-Token", TOKEN)
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        server.abort();
    }

    #[cfg(target_os = "windows")]
    #[tokio::test]
    async fn local_host_announcement_requires_direct_authenticated_access_and_live_host() {
        const TOKEN: &str = "test-local-host-token-0123456789";
        let state = test_shared_state(TOKEN);
        let app = build_router(Arc::clone(&state));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });
        let url = format!("http://{addr}/v1/local/host-announcement");
        let authorized = || state.http.get(&url).header("x-fastdesk-token", TOKEN);
        assert_eq!(
            authorized().send().await.unwrap().status(),
            StatusCode::SERVICE_UNAVAILABLE
        );

        let port = Arc::new(std::sync::atomic::AtomicU16::new(30001));
        let active_port = Arc::clone(&port);
        *state.local_host_announcement.lock().unwrap() = Some(LocalHostAnnouncement {
            announcement: DeviceAnnouncement {
                device_id: "sidecar-endpoint".into(),
                hostname: "test-host".into(),
                os: OsKind::Windows,
                endpoint_id: "sidecar-endpoint".into(),
                direct_addrs: vec!["192.0.2.2:30000".into()],
                relay_url: None,
                relay_urls: Vec::new(),
                media_port: 37989,
                sidecar_port: 27995,
                codec_summary: String::new(),
                media_ready: Some(true),
                media_engine: "fastdesk-host".into(),
                ssh_user: None,
                mac_addrs: Vec::new(),
                updated_at: 0,
            },
            direct_addrs: Box::new(move || {
                vec![format!("192.0.2.2:{}", active_port.load(Ordering::Relaxed))]
            }),
            p2p_config: state.p2p_cfg_tx.subscribe(),
            host_control: state.host_ctrl_tx.subscribe(),
        });
        assert_eq!(
            state.http.get(&url).send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            authorized()
                .header("x-fastdesk-tunneled", "1")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        let mut headers = HeaderMap::new();
        headers.insert("x-fastdesk-token", HeaderValue::from_static(TOKEN));
        let result = get_local_host_announcement(
            ConnectInfo("192.0.2.20:12345".parse().unwrap()),
            State(Arc::clone(&state)),
            headers,
        )
        .await;
        assert!(matches!(result, Err((StatusCode::FORBIDDEN, _))));

        let result = authorized().send().await.unwrap();
        assert_eq!(result.status(), StatusCode::OK);
        assert_eq!(
            result.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        let announcement: DeviceAnnouncement = result.json().await.unwrap();
        assert_eq!(announcement.endpoint_id, "sidecar-endpoint");
        assert_eq!(announcement.direct_addrs, ["192.0.2.2:30001"]);
        port.store(30002, Ordering::Relaxed);
        let announcement: DeviceAnnouncement =
            authorized().send().await.unwrap().json().await.unwrap();
        assert_eq!(announcement.direct_addrs, ["192.0.2.2:30002"]);

        state.host_paused.store(true, Ordering::Release);
        assert_eq!(
            authorized().send().await.unwrap().status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        state.host_paused.store(false, Ordering::Release);
        state.p2p_cfg_tx.send_modify(|cfg| cfg.direct_only = true);
        assert_eq!(
            authorized().send().await.unwrap().status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        server_task.abort();
    }

    #[tokio::test]
    async fn terminal_http_ws_wol_and_input_text_routes_work_end_to_end() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let token = "test-trust-token-0123456789abcdef";
        let state = test_shared_state(token);
        let app = build_router(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let base = format!("http://{addr}");

        // 1. Auth enforcement
        let unauth = client
            .get(format!("{base}/v1/terminal/sessions"))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

        // 2. List sessions via ?token= query param
        let list_resp: Value = client
            .get(format!("{base}/v1/terminal/sessions?token={token}"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(list_resp["ok"], true);
        assert!(list_resp["available_shells"].is_array());
        assert_eq!(list_resp["sessions"].as_array().unwrap().len(), 0);

        // 3. Create PTY session
        let create_resp: Value = client
            .post(format!("{base}/v1/terminal/sessions"))
            .header("X-FastDesk-Token", token)
            .json(&json!({ "shell": "auto", "title": "E2E Shell", "cols": 100, "rows": 28 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(create_resp["ok"], true);
        let sid = create_resp["session"]["id"].as_str().unwrap().to_string();
        assert!(sid.starts_with("term-"));

        // 4. Write input via REST and verify captured in /output?offset=...
        let inp_resp: Value = client
            .post(format!("{base}/v1/terminal/sessions/{sid}/input"))
            .header("X-FastDesk-Token", token)
            .json(&json!({ "data": "echo FASTDESK_HTTP_PTY_OK\n" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(inp_resp["ok"], true);
        assert!(inp_resp["written"].as_u64().unwrap() > 0);

        let deadline = Instant::now() + Duration::from_secs(8);
        let mut cursor = 0u64;
        let mut captured = String::new();
        while Instant::now() < deadline {
            let page: Value = client
                .get(format!(
                    "{base}/v1/terminal/sessions/{sid}/output?offset={cursor}&token={token}"
                ))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            assert_eq!(page["ok"], true);
            let b64 = page["data_b64"].as_str().unwrap();
            let raw = base64::engine::general_purpose::STANDARD
                .decode(b64)
                .unwrap();
            captured.push_str(&String::from_utf8_lossy(&raw));
            cursor = page["next_offset"].as_u64().unwrap();
            if captured.contains("FASTDESK_HTTP_PTY_OK") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(captured.contains("FASTDESK_HTTP_PTY_OK"));

        // 5. Resize session
        let resize_resp: Value = client
            .post(format!("{base}/v1/terminal/sessions/{sid}/resize"))
            .header("X-FastDesk-Token", token)
            .json(&json!({ "cols": 144, "rows": 42 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(resize_resp["ok"], true);
        assert_eq!(resize_resp["cols"], 144);
        assert_eq!(resize_resp["rows"], 42);

        // 6. WebSocket upgrade handshake & full protocol test:
        //    - 101 Switching Protocols MUST NOT include Connection: close (even when request sent close)
        //    - Receives Binary scrollback snapshot containing FASTDESK_HTTP_PTY_OK
        //    - Receives Text JSON {"type":"meta","session":{...}} with attached_clients == 1
        //    - Handles {"type":"ping"} -> {"type":"pong"}, {"type":"resize"}, and {"type":"input"}
        //    - Disconnecting WS decrements attached_clients WITHOUT killing the PTY session!
        {
            let mut tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
            let req_raw = format!(
                "GET /v1/terminal/sessions/{sid}/ws?token={token} HTTP/1.1\r\n\
                 Host: {addr}\r\n\
                 Upgrade: websocket\r\n\
                 Connection: Upgrade, close\r\n\
                 Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
                 Sec-WebSocket-Version: 13\r\n\r\n"
            );
            tcp.write_all(req_raw.as_bytes()).await.unwrap();

            // Read HTTP 101 response header + any pipelined WS frames
            let mut ws_buf: Vec<u8> = Vec::new();
            let header_end = loop {
                let mut tmp = [0u8; 4096];
                let n = tokio::time::timeout(Duration::from_secs(3), tcp.read(&mut tmp))
                    .await
                    .unwrap()
                    .unwrap();
                assert!(n > 0, "unexpected EOF during WS handshake");
                ws_buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = ws_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let head_str = String::from_utf8_lossy(&ws_buf[..header_end]);
            assert!(
                head_str.starts_with("HTTP/1.1 101"),
                "expected 101 Switching Protocols, got: {head_str}"
            );
            assert!(
                !head_str.to_ascii_lowercase().contains("connection: close"),
                "101 Switching Protocols must never contain Connection: close: {head_str}"
            );
            ws_buf.drain(..header_end);

            // Helper to read one unmasked server -> client RFC 6455 frame
            async fn read_ws_frame(
                tcp: &mut tokio::net::TcpStream,
                buf: &mut Vec<u8>,
            ) -> (u8, Vec<u8>) {
                loop {
                    if buf.len() >= 2 {
                        let opcode = buf[0] & 0x0F;
                        let len7 = (buf[1] & 0x7F) as usize;
                        let (hdr_len, payload_len) = if len7 < 126 {
                            (2usize, len7)
                        } else if len7 == 126 {
                            if buf.len() < 4 {
                                (usize::MAX, 0)
                            } else {
                                (4usize, u16::from_be_bytes([buf[2], buf[3]]) as usize)
                            }
                        } else if buf.len() < 10 {
                            (usize::MAX, 0)
                        } else {
                            let l = u64::from_be_bytes(buf[2..10].try_into().unwrap()) as usize;
                            (10usize, l)
                        };
                        if hdr_len != usize::MAX && buf.len() >= hdr_len + payload_len {
                            let payload = buf[hdr_len..hdr_len + payload_len].to_vec();
                            buf.drain(..hdr_len + payload_len);
                            return (opcode, payload);
                        }
                    }
                    let mut tmp = [0u8; 4096];
                    let n = tokio::time::timeout(Duration::from_secs(5), tcp.read(&mut tmp))
                        .await
                        .expect("WS frame timeout")
                        .unwrap();
                    assert!(n > 0, "unexpected EOF reading WS frame");
                    buf.extend_from_slice(&tmp[..n]);
                }
            }

            // Helper to send one masked client -> server RFC 6455 text frame
            async fn send_ws_text(tcp: &mut tokio::net::TcpStream, text: &str) {
                let data = text.as_bytes();
                let mask = [0x12u8, 0x34, 0x56, 0x78];
                let mut frame = Vec::with_capacity(data.len() + 10);
                frame.push(0x81); // FIN + Text
                if data.len() < 126 {
                    frame.push(0x80 | (data.len() as u8));
                } else {
                    frame.push(0x80 | 126);
                    frame.extend_from_slice(&(data.len() as u16).to_be_bytes());
                }
                frame.extend_from_slice(&mask);
                for (i, &b) in data.iter().enumerate() {
                    frame.push(b ^ mask[i % 4]);
                }
                tcp.write_all(&frame).await.unwrap();
            }

            // Frame 1: Binary scrollback snapshot
            let (op1, snap) = read_ws_frame(&mut tcp, &mut ws_buf).await;
            assert_eq!(op1, 2, "expected Binary snapshot frame");
            assert!(
                String::from_utf8_lossy(&snap).contains("FASTDESK_HTTP_PTY_OK"),
                "WS snapshot should include prior scrollback"
            );

            // Frame 2: Text meta JSON
            let (op2, meta_bytes) = read_ws_frame(&mut tcp, &mut ws_buf).await;
            assert_eq!(op2, 1, "expected Text meta frame");
            let meta_val: Value = serde_json::from_slice(&meta_bytes).unwrap();
            assert_eq!(meta_val["type"], "meta");
            assert_eq!(meta_val["session"]["id"], sid);
            assert_eq!(meta_val["session"]["attached_clients"], 1);

            // Send ping, resize, and input JSON commands over WS
            send_ws_text(&mut tcp, r#"{"type":"ping"}"#).await;
            send_ws_text(&mut tcp, r#"{"type":"resize","cols":132,"rows":36}"#).await;
            send_ws_text(
                &mut tcp,
                r#"{"type":"input","data":"echo FASTDESK_WS_LIVE_OK\n"}"#,
            )
            .await;

            let mut got_pong = false;
            let mut ws_live = String::new();
            let ws_deadline = Instant::now() + Duration::from_secs(6);
            while Instant::now() < ws_deadline
                && (!got_pong || !ws_live.contains("FASTDESK_WS_LIVE_OK"))
            {
                let (op, payload) = read_ws_frame(&mut tcp, &mut ws_buf).await;
                if op == 1 {
                    if let Ok(v) = serde_json::from_slice::<Value>(&payload) {
                        if v["type"] == "pong" {
                            got_pong = true;
                        }
                    }
                } else if op == 2 {
                    ws_live.push_str(&String::from_utf8_lossy(&payload));
                }
            }
            assert!(got_pong, "expected pong response over WS");
            assert!(
                ws_live.contains("FASTDESK_WS_LIVE_OK"),
                "expected live WS PTY output, got: {ws_live:?}"
            );
            drop(tcp);
        }

        // Give server a moment to observe WS disconnect, then verify session is still alive and resized!
        tokio::time::sleep(Duration::from_millis(80)).await;
        let after_ws: Value = client
            .get(format!(
                "{base}/v1/terminal/sessions/{sid}/output?offset={cursor}"
            ))
            .header("X-FastDesk-Token", token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(after_ws["alive"], true);
        assert_eq!(after_ws["cols"], 132);
        assert_eq!(after_ws["rows"], 36);

        // 7. Delete session -> cleanly terminates and returns 404 thereafter
        let del_resp: Value = client
            .delete(format!("{base}/v1/terminal/sessions/{sid}"))
            .header("X-FastDesk-Token", token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(del_resp["ok"], true);
        assert_eq!(del_resp["id"], sid);

        let after_del = client
            .get(format!("{base}/v1/terminal/sessions/{sid}/output?offset=0"))
            .header("X-FastDesk-Token", token)
            .send()
            .await
            .unwrap();
        assert_eq!(after_del.status(), reqwest::StatusCode::NOT_FOUND);

        // 8. POST /v1/wol sends 102-byte magic packet to target UDP listener
        let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        udp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let udp_target = udp.local_addr().unwrap().to_string();
        let wol_resp: Value = client
            .post(format!("{base}/v1/wol"))
            .header("X-FastDesk-Token", token)
            .json(&json!({
                "mac_addrs": ["AA:BB:CC:DD:EE:FF"],
                "broadcast": udp_target,
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(wol_resp["ok"], true);
        assert!(wol_resp["sent"].as_u64().unwrap() >= 1);
        let mut pkt = [0u8; 256];
        let (pkt_len, _) = udp.recv_from(&mut pkt).unwrap();
        assert_eq!(pkt_len, 102);
        assert_eq!(
            &pkt[..102],
            &fastdesk_p2p::wol::build_magic_packet([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF])
        );

        // 9. POST /v1/input/text enforces 4096-byte limit and handles empty payload cleanly
        let empty_in: Value = client
            .post(format!("{base}/v1/input/text"))
            .header("X-FastDesk-Token", token)
            .json(&json!({ "text": "" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(empty_in["ok"], true);
        assert_eq!(empty_in["chars"], 0);

        let too_big = client
            .post(format!("{base}/v1/input/text"))
            .header("X-FastDesk-Token", token)
            .json(&json!({ "text": "a".repeat(4097) }))
            .send()
            .await
            .unwrap();
        assert_eq!(too_big.status(), reqwest::StatusCode::PAYLOAD_TOO_LARGE);

        server_task.abort();
    }

    #[test]
    fn media_probe_does_not_panic_when_idle() {
        let (_ready, engine, port) = detect_local_media_backend();
        assert_eq!(port, NATIVE_HOST_PORT);
        assert!(!engine.is_empty());
    }

    #[test]
    fn path_confinement_and_verbatim_stripping() {
        assert_eq!(
            strip_win_verbatim(Path::new(r"\\?\C:\Users\Alice\Desktop")),
            PathBuf::from(r"C:\Users\Alice\Desktop")
        );
        assert_eq!(
            strip_win_verbatim(Path::new(r"\\?\UNC\server\share\file.txt")),
            PathBuf::from(r"\\server\share\file.txt")
        );
        assert!(is_sensitive_path(Path::new("/Users/test/.ssh/id_ed25519")));
        assert!(is_sensitive_path(Path::new(
            r"C:\Users\Alice\AppData\Roaming\FastDesk\workspace.json"
        )));
        assert!(!is_sensitive_path(Path::new(
            "/Users/test/Desktop/report.pdf"
        )));
        assert!(validate_confined_dir(&default_home_dir()).is_ok());
        #[cfg(unix)]
        {
            assert!(validate_confined_dir(Path::new("/etc")).is_err());
            assert!(validate_confined_file(Path::new("/etc/passwd")).is_err());
        }
    }

    #[tokio::test]
    async fn self_update_endpoints_reject_tunneled_and_unauth_requests() {
        let token = "test-trust-token-0123456789abcdef";
        let state = test_shared_state(token);
        let app = build_router(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let base = format!("http://{addr}");

        for route in ["stop", "resume"] {
            let response = client
                .post(format!("{base}/v1/host/{route}"))
                .bearer_auth(token)
                .header("X-FastDesk-Tunneled", "1")
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
        }
        // Missing auth -> 401
        let unauth = client
            .get(format!("{base}/v1/system/self-update/status"))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

        // Tunneled request even with valid token -> 403 FORBIDDEN
        let tunneled_get = client
            .get(format!("{base}/v1/system/self-update/status"))
            .header("X-FastDesk-Token", token)
            .header("X-FastDesk-Tunneled", "1")
            .send()
            .await
            .unwrap();
        assert_eq!(tunneled_get.status(), reqwest::StatusCode::FORBIDDEN);

        let tunneled_post = client
            .post(format!("{base}/v1/system/self-update"))
            .header("X-FastDesk-Token", token)
            .header("X-FastDesk-Tunneled", "1")
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(tunneled_post.status(), reqwest::StatusCode::FORBIDDEN);

        // Local authenticated status succeeds and reports idle state
        let ok_status: Value = client
            .get(format!("{base}/v1/system/self-update/status"))
            .header("X-FastDesk-Token", token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(ok_status["phase"], "idle");
        assert_eq!(ok_status["running"], false);

        server_task.abort();
    }

    #[test]
    fn sidecar_p2p_defaults_and_workspace_json_resync() {
        let mut cfg = SidecarConfig {
            listen: "127.0.0.1:27995".into(),
            trust_token: "test-trust-token-0123456789abcdef".into(),
            engine_web_url: default_engine_web_url(),
            engine_user: default_engine_user(),
            engine_pass: String::new(),
            kdf_version: 1,
            workspace_passphrase: "old-passphrase-value".into(),
            rendezvous_url: "http://52.220.1.233:3341".into(),
            relay_url: "http://52.220.1.233:3340".into(),
            invite_code: "old-inv".into(),
            direct_only: false,
            enable_lan_mdns: true,
            relay_servers: Vec::new(),
            disabled_builtin_relays: Vec::new(),
            relay_selection_mode: default_auto_mode(),
            selected_relay_url: String::new(),
        };
        let p2p_custom = SidecarP2pConfig::from_sidecar_config(&cfg);
        assert_eq!(
            p2p_custom.effective_relay_url().as_deref(),
            Some("http://52.220.1.233:3340")
        );
        assert_eq!(
            p2p_custom.effective_rendezvous_url(),
            "http://52.220.1.233:3341"
        );

        let dir = std::env::temp_dir().join(format!("fastdesk-sc-sync-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let sc_path = dir.join("sidecar.json");
        let ws_path = dir.join("workspace.json");
        fs::write(
            &sc_path,
            json!({
                "listen": "127.0.0.1:27995",
                "trust_token": "test-trust-token-0123456789abcdef",
                "workspace_passphrase": "old-passphrase-value",
                "relay_url": "http://52.220.1.233:3340",
                "rendezvous_url": "http://52.220.1.233:3341",
                "invite_code": "old-inv",
                "media_port": 37989
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            &ws_path,
            json!({
                "passphrase": "NEW-VALID-WORKSPACE-KEY-2026",
                "kdf_version": 2,
                "relay_url": "",
                "rendezvous_url": "",
                "invite_code": "",
                "direct_only": false,
                "enable_lan_mdns": true
            })
            .to_string(),
        )
        .unwrap();

        assert!(sync_p2p_fields_from_workspace_json(
            &mut cfg, &sc_path, &ws_path
        ));
        assert_eq!(cfg.relay_url, "");
        assert_eq!(cfg.rendezvous_url, "");
        let p2p_hk = SidecarP2pConfig::from_sidecar_config(&cfg);
        assert_eq!(p2p_hk.to_workspace_relay_view().kdf_version, 2);
        let saved: Value = serde_json::from_str(&fs::read_to_string(&sc_path).unwrap()).unwrap();
        assert_eq!(saved["kdf_version"], 2);
        assert_eq!(
            p2p_hk.effective_relay_url().as_deref(),
            Some(fastdesk_proto::DEFAULT_PUBLIC_RELAY_URL)
        );
        assert_eq!(
            p2p_hk.effective_rendezvous_url(),
            fastdesk_proto::DEFAULT_PUBLIC_RENDEZVOUS_URL
        );

        let direct_only_cfg = SidecarP2pConfig {
            direct_only: true,
            ..p2p_hk
        };
        assert_eq!(direct_only_cfg.effective_relay_url(), None);

        let persisted: Value =
            serde_json::from_str(&fs::read_to_string(&sc_path).unwrap()).unwrap();
        assert_eq!(persisted["media_port"], 37989);
        assert_eq!(persisted["relay_url"], "");
        assert_eq!(persisted["rendezvous_url"], "");
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn p2p_config_endpoint_validates_persists_and_notifies_watch() {
        let dir = std::env::temp_dir().join(format!("fastdesk-sc-api-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let sc_path = dir.join("sidecar.json");
        let token = "test-trust-token-0123456789abcdef";
        fs::write(
            &sc_path,
            json!({
                "listen": "127.0.0.1:27995",
                "trust_token": token,
                "workspace_passphrase": "EXISTING-SECRET-PASSPHRASE",
                "relay_url": "http://52.220.1.233:3340",
                "rendezvous_url": "http://52.220.1.233:3341",
                "media_port": 37989
            })
            .to_string(),
        )
        .unwrap();

        let state = test_shared_state_with_path(token, sc_path.clone());
        let mut rx = state.p2p_cfg_tx.subscribe();
        state.p2p_cfg_tx.send_replace(SidecarP2pConfig {
            kdf_version: 1,
            workspace_passphrase: "EXISTING-SECRET-PASSPHRASE".into(),
            rendezvous_url: "http://52.220.1.233:3341".into(),
            relay_url: "http://52.220.1.233:3340".into(),
            invite_code: String::new(),
            direct_only: false,
            enable_lan_mdns: false,
            trust_token: token.into(),
            relay_servers: Vec::new(),
            disabled_builtin_relays: Vec::new(),
            relay_selection_mode: default_auto_mode(),
            selected_relay_url: String::new(),
        });
        let _ = rx.borrow_and_update();

        let app = build_router(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let url = format!("http://{addr}/v1/p2p-config");

        let unauth = client.post(&url).json(&json!({})).send().await.unwrap();
        assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

        let tunneled = client
            .post(&url)
            .header("X-FastDesk-Token", token)
            .header("X-FastDesk-Tunneled", "1")
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(tunneled.status(), reqwest::StatusCode::FORBIDDEN);

        let invalid_url = client
            .post(&url)
            .header("X-FastDesk-Token", token)
            .json(&json!({
                "relay_url": "ftp://bad.example.com",
                "rendezvous_url": ""
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(invalid_url.status(), reqwest::StatusCode::BAD_REQUEST);

        let resp: Value = client
            .post(&url)
            .header("X-FastDesk-Token", token)
            .json(&json!({
                "workspace_passphrase": "",
                "relay_url": "",
                "rendezvous_url": "",
                "invite_code": "",
                "direct_only": false,
                "enable_lan_mdns": true
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["reloaded"], true);
        assert_eq!(
            resp["effective_relay_url"],
            fastdesk_proto::DEFAULT_PUBLIC_RELAY_URL
        );
        assert_eq!(
            resp["effective_rendezvous_url"],
            fastdesk_proto::DEFAULT_PUBLIC_RENDEZVOUS_URL
        );

        rx.changed().await.unwrap();
        let updated = rx.borrow().clone();
        assert_eq!(updated.workspace_passphrase, "EXISTING-SECRET-PASSPHRASE");
        assert_eq!(
            updated.effective_relay_url().as_deref(),
            Some(fastdesk_proto::DEFAULT_PUBLIC_RELAY_URL)
        );
        assert!(updated.enable_lan_mdns);

        let persisted: Value =
            serde_json::from_str(&fs::read_to_string(&sc_path).unwrap()).unwrap();
        assert_eq!(persisted["media_port"], 37989);
        assert_eq!(
            persisted["workspace_passphrase"],
            "EXISTING-SECRET-PASSPHRASE"
        );
        assert_eq!(persisted["relay_url"], "");
        assert_eq!(persisted["rendezvous_url"], "");

        server_task.abort();
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn p2p_config_save_failure_preserves_disk_and_watch_state() {
        let dir =
            std::env::temp_dir().join(format!("fastdesk-sc-failed-{:016x}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let cfg_path = dir.join("sidecar.json");
        let token = "test-trust-token-0123456789abcdef";
        let state = test_shared_state_with_path(token, cfg_path.clone());
        state.p2p_cfg_tx.send_modify(|cfg| {
            cfg.workspace_passphrase = "existing synthetic passphrase".into();
        });
        let rx = state.p2p_cfg_tx.subscribe();
        let before = rx.borrow().clone();
        let mut headers = HeaderMap::new();
        headers.insert("x-fastdesk-token", HeaderValue::from_static(token));
        let submit = || {
            let request = serde_json::from_value(json!({
                "kdf_version": 2,
                "workspace_passphrase": "new synthetic passphrase"
            }))
            .unwrap();
            update_p2p_config(
                ConnectInfo("127.0.0.1:12345".parse().unwrap()),
                headers.clone(),
                State(Arc::clone(&state)),
                Json(request),
            )
        };

        let (status, _) = submit().await.unwrap_err();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!cfg_path.exists());

        let disk = json!({
            "trust_token": token,
            "workspace_passphrase": before.workspace_passphrase
        })
        .to_string();
        fs::write(&cfg_path, &disk).unwrap();
        let permissions = fs::metadata(&cfg_path).unwrap().permissions();
        let mut readonly = permissions.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&cfg_path, readonly).unwrap();
        let (status, _) = submit().await.unwrap_err();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

        assert!(!rx.has_changed().unwrap());
        assert_eq!(*rx.borrow(), before);
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), disk);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::set_permissions(&cfg_path, permissions).unwrap();
        fs::remove_file(&cfg_path).unwrap();
        fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn multi_relay_sync_from_workspace_json_and_p2p_config_endpoint() {
        let dir = std::env::temp_dir().join(format!("fastdesk-sc-multi-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let sc_path = dir.join("sidecar.json");
        let ws_path = dir.join("workspace.json");
        let token = "test-trust-token-multi-relay";
        fs::write(
            &sc_path,
            json!({
                "listen": "127.0.0.1:27995",
                "trust_token": token,
                "workspace_passphrase": "PASS-1",
                "media_port": 37989
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            &ws_path,
            json!({
                "passphrase": "PASS-1",
                "relay_selection_mode": "manual",
                "selected_relay_url": "https://sh.example.com/",
                "disabled_builtin_relays": [format!("{}/", fastdesk_proto::DEFAULT_PUBLIC_RELAY_URL)],
                "relay_servers": [{
                    "id": "sh-1",
                    "label": "上海电信",
                    "url": "https://sh.example.com/",
                    "region": "上海",
                    "enabled": true,
                    "builtin": false,
                    "invite_code": "INV-SH"
                }]
            })
            .to_string(),
        )
        .unwrap();

        let mut cfg = SidecarConfig {
            listen: "127.0.0.1:27995".into(),
            trust_token: token.into(),
            engine_web_url: default_engine_web_url(),
            engine_user: default_engine_user(),
            engine_pass: String::new(),
            kdf_version: 1,
            workspace_passphrase: "PASS-1".into(),
            rendezvous_url: String::new(),
            relay_url: String::new(),
            invite_code: String::new(),
            direct_only: false,
            enable_lan_mdns: true,
            relay_servers: Vec::new(),
            disabled_builtin_relays: Vec::new(),
            relay_selection_mode: default_auto_mode(),
            selected_relay_url: String::new(),
        };
        assert!(sync_p2p_fields_from_workspace_json(
            &mut cfg, &sc_path, &ws_path
        ));
        assert_eq!(cfg.relay_selection_mode, "manual");
        assert_eq!(cfg.selected_relay_url, "https://sh.example.com");
        let p2p = SidecarP2pConfig::from_sidecar_config(&cfg);
        assert_eq!(
            p2p.effective_relay_url().as_deref(),
            Some("https://sh.example.com")
        );
        assert_eq!(p2p.enabled_relay_servers().len(), 1);
        assert_eq!(
            p2p.relay_invites_map()
                .get("https://sh.example.com")
                .map(String::as_str),
            Some("INV-SH")
        );

        let state = test_shared_state_with_path(token, sc_path.clone());
        let mut rx = state.p2p_cfg_tx.subscribe();
        let _ = rx.borrow_and_update();
        let app = build_router(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let resp: Value = client
            .post(format!("http://{addr}/v1/p2p-config"))
            .header("X-FastDesk-Token", token)
            .json(&json!({
                "workspace_passphrase": "PASS-1",
                "relay_url": "",
                "rendezvous_url": "",
                "invite_code": "",
                "direct_only": false,
                "enable_lan_mdns": true,
                "relay_selection_mode": "manual",
                "selected_relay_url": "https://bj.example.com/",
                "disabled_builtin_relays": [],
                "relay_servers": [{
                    "id": "bj-1",
                    "label": "北京联通",
                    "url": "https://bj.example.com/",
                    "region": "北京",
                    "enabled": true,
                    "builtin": false,
                    "invite_code": "INV-BJ"
                }]
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["effective_relay_url"], "https://bj.example.com");

        rx.changed().await.unwrap();
        let updated = rx.borrow().clone();
        assert_eq!(updated.relay_selection_mode, "manual");
        assert_eq!(updated.selected_relay_url, "https://bj.example.com");
        assert_eq!(updated.enabled_relay_servers().len(), 2);

        srv.abort();
        let _ = fs::remove_dir_all(&dir);
    }
}

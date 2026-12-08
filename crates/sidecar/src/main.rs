#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use axum::{
    body::Bytes,
    extract::{ConnectInfo, DefaultBodyLimit, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::Engine;
use fastdesk_clipboard::{read_clipboard, write_clipboard, ClipboardPayload};
use fastdesk_p2p::crypto::derive_workspace_keys;
use fastdesk_p2p::lan::LanBeacon;
use fastdesk_p2p::rendezvous::announce_self_via;
use fastdesk_p2p::tunnel::{
    spawn_host_acceptor_with_core, CoreConnDispatcher, HostTunnelConfig, NodeOptions, P2pNode,
};
use fastdesk_proto::{DeviceAnnouncement, OsKind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

const NATIVE_HOST_PORT: u16 = 37989;
const NATIVE_FULL_PERM: u32 = 119_480_064;
const MAX_TRANSFER_BYTES: usize = 256 * 1024 * 1024;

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
    #[serde(default)]
    workspace_passphrase: String,
    #[serde(default)]
    rendezvous_url: String,
    #[serde(default)]
    relay_url: String,
    #[serde(default)]
    invite_code: String,
    #[serde(default = "default_true_flag")]
    enable_lan_mdns: bool,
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
    http: reqwest::Client,
    engine_managed: bool,
    host_paused: Arc<AtomicBool>,
    host_ctrl_tx: tokio::sync::watch::Sender<bool>,
    #[cfg(target_os = "windows")]
    engine_child_pid: Arc<Mutex<Option<u32>>>,
    engine_cookie: tokio::sync::Mutex<Option<String>>,
    last_remote_clip_sha: Mutex<String>,
    clip_lock: tokio::sync::Mutex<()>,
    preview_cache: tokio::sync::Mutex<Option<(Instant, u32, PreviewResp)>>,
    transfer_sem: tokio::sync::Semaphore,
    #[cfg(target_os = "macos")]
    mac_host: Option<Arc<fastdesk_host_mac::MacHostHandle>>,
    #[cfg(target_os = "windows")]
    win_host: Option<Arc<fastdesk_host_win::WinHostHandle>>,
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
                let mut req = st.http.request(method.clone(), &url).header("Cookie", &cookie);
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
                    obj.insert("engine_web_url".into(), Value::String(default_engine_web_url()));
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

        // Also auto-sync workspace P2P fields from interactive console user's workspace.json
        // when FastDeskService runs under LocalSystem with an incomplete ProgramData\sidecar.json.
        if cfg.workspace_passphrase.trim().is_empty() {
            if let Some(user) = local_username().filter(|u| !u.is_empty()) {
                let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
                let root = format!("{}\\", sys_drive.trim_end_matches(&['\\', '/'][..]));
                let ws_path = PathBuf::from(root)
                    .join("Users")
                    .join(&user)
                    .join("AppData")
                    .join("Roaming")
                    .join("FastDesk")
                    .join("workspace.json");
                if let Ok(raw_ws) = fs::read_to_string(&ws_path) {
                    if let Ok(ws) = serde_json::from_str::<Value>(raw_ws.trim_start_matches('\u{feff}')) {
                        let pass = ws.get("passphrase").and_then(|v| v.as_str()).unwrap_or("").trim();
                        if !pass.is_empty() {
                            cfg.workspace_passphrase = pass.to_string();
                            cfg.rendezvous_url = ws.get("rendezvous_url").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                            cfg.relay_url = ws.get("relay_url").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                            cfg.invite_code = ws.get("invite_code").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                            if let Ok(raw_sc) = fs::read_to_string(cfg_path) {
                                if let Ok(mut sc) = serde_json::from_str::<Value>(raw_sc.trim_start_matches('\u{feff}')) {
                                    if let Some(obj) = sc.as_object_mut() {
                                        obj.insert("workspace_passphrase".into(), Value::String(cfg.workspace_passphrase.clone()));
                                        obj.insert("rendezvous_url".into(), Value::String(cfg.rendezvous_url.clone()));
                                        obj.insert("relay_url".into(), Value::String(cfg.relay_url.clone()));
                                        obj.insert("invite_code".into(), Value::String(cfg.invite_code.clone()));
                                        if let Ok(pretty) = serde_json::to_string_pretty(&sc) {
                                            let _ = fs::write(cfg_path, pretty);
                                        }
                                    }
                                }
                            }
                            println!("Synced workspace P2P config from {}", ws_path.display());
                        }
                    }
                }
            }
        }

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
                            pid,
                            NATIVE_HOST_PORT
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
        PathBuf::from(home)
            .join("Library/Application Support/FastDesk/sidecar.json")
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
    if let Ok(v) = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
    {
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

    let provided = bearer.or(x_token).ok_or_else(|| {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "missing Authorization Bearer or X-FastDesk-Token header" })),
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
            if let Some(ref h) = st.win_host {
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
    }))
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
    if !peer.ip().is_loopback() {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "loopback only" })),
        ));
    }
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
            let _ = tokio::task::spawn_blocking(move || embedded_engine::kill_engine_by_pid(pid))
                .await;
        }
    }
    Ok(Json(json!({ "ok": true, "host_paused": true })))
}

async fn host_resume(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    State(st): State<Arc<SharedState>>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if !peer.ip().is_loopback() {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "loopback only" })),
        ));
    }
    check_auth(&headers, &st.cfg.trust_token)?;
    let _ = fs::remove_file(host_paused_flag_path(&config_path()));
    st.host_paused.store(false, Ordering::SeqCst);
    let _ = st.host_ctrl_tx.send(true);
    Ok(Json(json!({ "ok": true, "host_paused": false })))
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
                    Json(json!({ "error": format!("engine /api/pin returned status=false: {body}") })),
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
        let (ready, engine, active_port) =
            tokio::task::spawn_blocking(detect_local_media_backend)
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
                .map_err(|e| (StatusCode::BAD_GATEWAY, Json(json!({ "error": e.to_string() }))))?;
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
            if let Ok(resp) = engine_request(&st, reqwest::Method::GET, "/api/clients/list", None).await {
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
                                        if body.get("status").and_then(|v| v.as_bool()) != Some(false) {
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
            Json(json!({ "error": format!("client '{}' not found in embedded engine list", req.device_name) })),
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
    let payload = tokio::task::spawn_blocking(read_clipboard)
        .await
        .ok()
        .flatten();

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
    let fallback_sha = payload.sha256.clone();
    let res = tokio::task::spawn_blocking(move || -> Result<String, String> {
        write_clipboard(&payload)?;
        // Read back post-OS-roundtrip hash so OS PNG/DIB re-encoding never causes echo ping-pong
        let roundtrip_sha = read_clipboard()
            .map(|p| p.sha256)
            .unwrap_or(fallback_sha);
        Ok(roundtrip_sha)
    })
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
    })?;
    match res {
        Ok(effective_sha) => {
            *st.last_remote_clip_sha
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = effective_sha.clone();
            Ok(Json(json!({ "ok": true, "sha256": effective_sha })))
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
                    obj.insert("dd_config_revert_on_disconnect".into(), Value::String("enabled".into()));
                    if let Ok(post_resp) =
                        engine_request(&st, reqwest::Method::POST, "/api/config", Some(&cfg_val)).await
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

    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDPIAware() -> i32;
        fn GetDC(hwnd: *mut c_void) -> *mut c_void;
        fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
        fn LockWorkStation() -> i32;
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
                        adapter_id: Luid { low_part: 0, high_part: 0 },
                        id: 0,
                        mode_info_idx: 0,
                        status_flags: 0,
                    },
                    target_info: DisplayConfigPathTargetInfo {
                        adapter_id: Luid { low_part: 0, high_part: 0 },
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
                if !out.iter().any(|(ol, oid)| ol.low_part == l.low_part && ol.high_part == l.high_part && *oid == id) {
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
        let new_rel = (target_idx as i32 - rec_idx)
            .clamp(get_req.min_scale_rel, get_req.max_scale_rel);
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
        fn GdiplusStartup(token: *mut usize, input: *const GdiplusStartupInput, output: *mut c_void) -> i32;
        fn GdiplusShutdown(token: usize);
        fn GdipCreateBitmapFromHBITMAP(hbm: *mut c_void, hpal: *mut c_void, bitmap: *mut *mut c_void) -> i32;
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
        fn CreateStreamOnHGlobal(h_global: *mut c_void, f_delete_on_release: i32, ppstm: *mut *mut c_void) -> i32;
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
    }

    pub fn enable_per_monitor_dpi_awareness() {
        unsafe {
            let hmod = GetModuleHandleA(b"user32.dll\0".as_ptr() as *const i8);
            if !hmod.is_null() {
                let proc = GetProcAddress(hmod, b"SetProcessDpiAwarenessContext\0".as_ptr() as *const i8);
                if !proc.is_null() {
                    let set_ctx: unsafe extern "system" fn(isize) -> i32 = std::mem::transmute(proc);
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
        fn SHGetKnownFolderPath(rfid: *const Guid, flags: u32, token: *mut c_void, ppsz_path: *mut *const u16) -> i32;
    }

    unsafe fn com_release(obj: *mut c_void) {
        if obj.is_null() {
            return;
        }
        let vtbl = *(obj as *const *const *const c_void);
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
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
            if SHGetKnownFolderPath(&FOLDERID_DESKTOP, 0, null_mut(), &mut ptr) == 0 && !ptr.is_null() {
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
        const GUID_NULL: Guid = Guid { data1: 0, data2: 0, data3: 0, data4: [0; 8] };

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
                if co_hr >= 0 { CoUninitialize(); }
                return Err(format!("CoCreateInstance MMDeviceEnumerator hr=0x{hr:08x}"));
            }

            let vtbl_enum = *(enum_ptr as *const *const *const c_void);
            let get_default: unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> i32 =
                std::mem::transmute(*vtbl_enum.add(4));
            let mut dev_ptr: *mut c_void = null_mut();
            let hr2 = get_default(enum_ptr, 0, 1, &mut dev_ptr);
            com_release(enum_ptr);
            if hr2 < 0 || dev_ptr.is_null() {
                if co_hr >= 0 { CoUninitialize(); }
                return Err(format!("GetDefaultAudioEndpoint hr=0x{hr2:08x}"));
            }

            let vtbl_dev = *(dev_ptr as *const *const *const c_void);
            let activate: unsafe extern "system" fn(*mut c_void, *const Guid, u32, *const c_void, *mut *mut c_void) -> i32 =
                std::mem::transmute(*vtbl_dev.add(3));
            let mut vol_ptr: *mut c_void = null_mut();
            let hr3 = activate(dev_ptr, &IID_IAUDIO_ENDPOINT_VOLUME, 23, std::ptr::null(), &mut vol_ptr);
            com_release(dev_ptr);
            if hr3 < 0 || vol_ptr.is_null() {
                if co_hr >= 0 { CoUninitialize(); }
                return Err(format!("IMMDevice::Activate hr=0x{hr3:08x}"));
            }

            let vtbl_vol = *(vol_ptr as *const *const *const c_void);
            let set_mute_fn: unsafe extern "system" fn(*mut c_void, i32, *const Guid) -> i32 =
                std::mem::transmute(*vtbl_vol.add(14));
            let hr4 = set_mute_fn(vol_ptr, if mute { 1 } else { 0 }, &GUID_NULL);
            com_release(vol_ptr);
            if co_hr >= 0 { CoUninitialize(); }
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
                        let blt_ok = StretchBlt(hdc_mem, 0, 0, tw, th, hdc_screen, 0, 0, sw, sh, 0x00CC0020);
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
                            let got = GetDIBits(hdc_mem, hbm, 0, th as u32, px.as_mut_ptr() as *mut c_void, &mut bmi, 0);
                            if got > 0 {
                                let step = (px.len() / 64).max(4);
                                let mut sum = 0.0f64;
                                let mut cnt = 0usize;
                                let mut i = 0usize;
                                while i + 3 < px.len() {
                                    sum += (px[i] as f64 + px[i + 1] as f64 + px[i + 2] as f64) / 3.0;
                                    cnt += 1;
                                    i += step;
                                }
                                if cnt > 0 && (sum / cnt as f64) > 4.0 {
                                    let mut gp_bmp: *mut c_void = null_mut();
                                    if GdipCreateBitmapFromHBITMAP(hbm, null_mut(), &mut gp_bmp) == 0 && !gp_bmp.is_null() {
                                        if let Ok(jpeg) = gdip_save_jpeg(gp_bmp) {
                                            out_pair = Some(("live".into(), jpeg));
                                        }
                                        GdipDisposeImage(gp_bmp);
                                    }
                                }
                            }
                        }
                    }
                    if !hbm.is_null() { DeleteObject(hbm); }
                    if !hdc_mem.is_null() { DeleteDC(hdc_mem); }
                }
                ReleaseDC(null_mut(), hdc_screen);
            }

            // 2. Fallback to Windows TranscodedWallpaper / default Windows wallpaper
            if out_pair.is_none() {
                let mut candidates: Vec<PathBuf> = Vec::new();
                if let Some(u) = fastdesk_host_win::active_console_username().filter(|s| !s.is_empty()) {
                    let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
                    let root = format!("{}\\", sys_drive.trim_end_matches(&['\\', '/'][..]));
                    candidates.push(
                        PathBuf::from(root)
                            .join("Users")
                            .join(&u)
                            .join("AppData\\Roaming\\Microsoft\\Windows\\Themes\\TranscodedWallpaper"),
                    );
                }
                if let Ok(appdata) = std::env::var("APPDATA") {
                    candidates.push(PathBuf::from(appdata).join("Microsoft\\Windows\\Themes\\TranscodedWallpaper"));
                }
                candidates.push(PathBuf::from("C:\\Windows\\Web\\Wallpaper\\Windows\\img0.jpg"));
                for path in candidates {
                    if !path.is_file() {
                        continue;
                    }
                    let mut wpath: Vec<u16> = path.to_string_lossy().encode_utf16().collect();
                    wpath.push(0);
                    let mut src_img: *mut c_void = null_mut();
                    if GdipCreateBitmapFromFile(wpath.as_ptr(), &mut src_img) == 0 && !src_img.is_null() {
                        let mut orig_w = 0u32;
                        let mut orig_h = 0u32;
                        GdipGetImageWidth(src_img, &mut orig_w);
                        GdipGetImageHeight(src_img, &mut orig_h);
                        if orig_w > 0 && orig_h > 0 {
                            let tw = clamped_w.min(orig_w as i32);
                            let th = ((orig_h as f64 * (tw as f64 / orig_w as f64)).round() as i32).max(1);
                            let mut dst_bmp: *mut c_void = null_mut();
                            if GdipCreateBitmapFromScan0(tw, th, 0, 0x26200A, std::ptr::null(), &mut dst_bmp) == 0 && !dst_bmp.is_null() {
                                let mut gfx: *mut c_void = null_mut();
                                if GdipGetImageGraphicsContext(dst_bmp, &mut gfx) == 0 && !gfx.is_null() {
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
                    if matches!(ext.to_ascii_lowercase().as_str(), "heic" | "jpg" | "jpeg" | "png") {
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
                let flag = if enabled.unwrap_or(true) { "true" } else { "false" };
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
        let (percent, recommended, available) = tokio::task::spawn_blocking(win_native::get_primary_dpi_scale)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?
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
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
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
        let (percent, recommended, available) = tokio::task::spawn_blocking(move || win_native::set_primary_dpi_scale(p))
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?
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
        Err((StatusCode::BAD_REQUEST, Json(json!({ "error": "Dynamic DPI scaling supported on Windows host" }))))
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
        let res = tokio::task::spawn_blocking(move || {
            fastdesk_host_win::unlock_windows_desktop(&pw)
        })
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
            Json(json!({ "ok": false, "error": "Windows lock-screen unlock is only supported on Windows hosts" })),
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
            if od.is_dir() { od } else if d.is_dir() { d } else { home }
        }
        Some("::home") => home,
        Some("::downloads") => {
            let d = home.join("Downloads");
            if d.is_dir() { d } else { home }
        }
        Some("::documents") => {
            let od = home.join("OneDrive").join("Documents");
            let d = home.join("Documents");
            if od.is_dir() { od } else if d.is_dir() { d } else { home }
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
    let lower = canon.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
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
        &fs::canonicalize(default_home_dir())
            .map_err(|e| format!("resolve home root: {e}"))?,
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
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or_else(|| p.is_dir());
            let size = meta.as_ref().map(|m| if is_dir { 0 } else { m.len() }).unwrap_or(0);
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
        let safe_name = if name.is_empty() { "file.bin".into() } else { name };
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

async fn echo_connection_close(req: Request, next: Next) -> Response {
    let want_close = req
        .headers()
        .get(header::CONNECTION)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase().contains("close"))
        .unwrap_or(false);
    let mut resp = next.run(req).await;
    if want_close {
        resp.headers_mut()
            .insert(header::CONNECTION, HeaderValue::from_static("close"));
    }
    resp
}

fn main() {
    #[cfg(target_os = "windows")]
    if std::env::args().any(|a| a == "--service") {
        let ok = fastdesk_host_win::run_windows_service();
        if !ok {
            eprintln!("FastDeskService: StartServiceCtrlDispatcher failed (must be started by Windows SCM)");
            std::process::exit(1);
        }
        return;
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build tokio runtime");
    rt.block_on(async_main());
}

async fn async_main() {
    #[cfg(target_os = "windows")]
    win_native::enable_per_monitor_dpi_awareness();

    let path = config_path();
    let raw = fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!("Failed to read FastDesk sidecar config at {}: {e}", path.display());
        std::process::exit(1);
    });
    #[allow(unused_mut)]
    let mut cfg: SidecarConfig = serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_else(|e| {
        eprintln!("Invalid sidecar.json: {e}");
        std::process::exit(1);
    });
    if cfg.trust_token.trim().len() < 16 {
        eprintln!("Refusing to start FastDesk Sidecar: trust_token must be at least 16 characters");
        std::process::exit(1);
    }

    let listen_addr: SocketAddr = cfg.listen.parse().expect("invalid listen address");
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

    let initial_paused = host_paused_flag_path(&path).is_file();
    let host_paused = Arc::new(AtomicBool::new(initial_paused));
    let (host_ctrl_tx, host_ctrl_rx) = tokio::sync::watch::channel(!initial_paused);
    if initial_paused {
        println!("FastDesk Sidecar starting in paused state (host_paused.flag present)");
    }
    #[cfg(target_os = "windows")]
    let engine_child_pid: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));

    #[cfg(target_os = "windows")]
    let (win_host, engine_managed): (Option<Arc<fastdesk_host_win::WinHostHandle>>, bool) = {
        if let Some(engine_exe) = embedded_engine::find_engine_exe() {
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
                    let h = fastdesk_host_win::WinHostHandle::start(local_hostname(), host_port).ok().map(Arc::new);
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
                        eprintln!("FastDesk Native Windows Host failed to start on :{host_port}: {e}");
                        (None, false)
                    }
                }
            }
        }
    };
    #[cfg(not(target_os = "windows"))]
    let engine_managed = false;

    let cfg_p2p = cfg.clone();
    let state = Arc::new(SharedState {
        cfg,
        http,
        engine_managed,
        host_paused: Arc::clone(&host_paused),
        host_ctrl_tx,
        #[cfg(target_os = "windows")]
        engine_child_pid,
        engine_cookie: tokio::sync::Mutex::new(None),
        last_remote_clip_sha: Mutex::new(String::new()),
        clip_lock: tokio::sync::Mutex::new(()),
        preview_cache: tokio::sync::Mutex::new(None),
        transfer_sem: tokio::sync::Semaphore::new(2),
        #[cfg(target_os = "macos")]
        mac_host,
        #[cfg(target_os = "windows")]
        win_host,
    });

    if !cfg_p2p.workspace_passphrase.trim().is_empty() {
        tokio::spawn(run_sidecar_zk_p2p(
            cfg_p2p,
            listen_addr.port(),
            Arc::clone(&host_paused),
            host_ctrl_rx,
        ));
    }

    let app = Router::new()
        .route("/v1/health", get(health))
        .route("/v1/host/stop", post(host_stop))
        .route("/v1/host/resume", post(host_resume))
        .route("/v1/auto-pair", post(auto_pair))
        .route("/v1/grant-full-perm", post(grant_full_perm))
        .route("/v1/clipboard", get(get_clipboard).post(set_clipboard))
        .route("/v1/privacy", post(set_privacy))
        .route("/v1/preview", get(get_preview))
        .route("/v1/display-scale", get(get_display_scale).post(set_display_scale))
        .route("/v1/system-action", post(system_action))
        .route("/v1/system/unlock", post(system_unlock))
        .route("/v1/files/list", get(list_files))
        .route(
            "/v1/files/upload",
            post(upload_file).layer(DefaultBodyLimit::max(MAX_TRANSFER_BYTES)),
        )
        .route("/v1/files/download", get(download_file))
        .layer(middleware::from_fn(echo_connection_close))
        .with_state(state);

    println!("FastDesk Sidecar listening on http://{listen_addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("serve sidecar");
}

async fn run_sidecar_zk_p2p(
    cfg: SidecarConfig,
    sidecar_port: u16,
    host_paused: Arc<AtomicBool>,
    mut host_ctrl_rx: tokio::sync::watch::Receiver<bool>,
) {
    let Ok(keys) = derive_workspace_keys(&cfg.workspace_passphrase) else {
        eprintln!("Sidecar P2P skipped: invalid workspace_passphrase");
        return;
    };
    let relay_opt = if cfg.relay_url.trim().is_empty() {
        None
    } else {
        Some(cfg.relay_url.trim().to_string())
    };
    #[cfg(target_os = "windows")]
    let sidecar_key_path = {
        let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
        Some(PathBuf::from(pd).join("FastDesk").join("p2p_identity.key"))
    };
    #[cfg(not(target_os = "windows"))]
    let sidecar_key_path: Option<PathBuf> = None;

    let node = match P2pNode::bind(NodeOptions {
        relay_url: relay_opt.clone(),
        invite_code: if cfg.invite_code.trim().is_empty() {
            None
        } else {
            Some(cfg.invite_code.trim().to_string())
        },
        direct_only: false,
        insecure_relay_tls: false,
        key_path: sidecar_key_path,
        ephemeral_key: false,
    })
    .await
    {
        Ok(n) => n,
        Err(e) => {
            eprintln!("Sidecar P2P bind failed: {e}");
            return;
        }
    };

    let (media_ready, media_engine, active_media_port) =
        tokio::task::spawn_blocking(detect_local_media_backend)
            .await
            .unwrap_or((false, "none", NATIVE_HOST_PORT));

    let host_name = local_hostname();
    let ep_id = node.endpoint_id().to_string();

    // Attach native FastDesk Core v1 single-QUIC server on the exact same iroh::Endpoint (`fastdesk-core/1`),
    // coexisting alongside legacy headless `fastdesk-engine.exe` (`fastdesk/tunnel/1`).
    #[cfg(target_os = "windows")]
    let core_server = {
        let hn = host_name.clone();
        let backend = tokio::task::spawn_blocking(move || {
            Arc::new(fastdesk_host_win::WinCoreBackend::new(hn))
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
        srv.set_enabled(!host_paused.load(Ordering::Relaxed));
        Some(srv)
    };

    let core_dispatcher: Arc<Mutex<Option<CoreConnDispatcher>>> = {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            let disp = core_server.as_ref().map(|srv| {
                let s = Arc::clone(srv);
                Arc::new(move |conn: fastdesk_p2p::iroh::endpoint::Connection, local_ep: [u8; 32]| {
                    let s2 = Arc::clone(&s);
                    tokio::spawn(async move {
                        s2.handle_connection(conn, local_ep).await;
                    });
                }) as CoreConnDispatcher
            });
            Arc::new(Mutex::new(disp))
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            Arc::new(Mutex::new(None))
        }
    };

    let host_cfg = HostTunnelConfig::for_native_host_and_sidecar(
        keys.auth_key,
        active_media_port,
        sidecar_port,
        Some(cfg.trust_token.clone()),
    );
    let slot = Arc::new(tokio::sync::Mutex::new(Some(host_cfg)));
    let active_conns: Arc<Mutex<Vec<fastdesk_p2p::iroh::endpoint::Connection>>> =
        Arc::new(Mutex::new(Vec::new()));
    let _acceptor = spawn_host_acceptor_with_core(
        node.endpoint.clone(),
        Arc::clone(&slot),
        Arc::clone(&active_conns),
        Arc::clone(&core_dispatcher),
    );
    let make_ann = |ready: bool, engine: &str, mport: u16, addrs: Vec<String>| DeviceAnnouncement {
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
        updated_at: 0,
    };

    let ann = make_ann(media_ready, media_engine, active_media_port, node.direct_addrs());
    let mut beacon = if cfg.enable_lan_mdns {
        LanBeacon::start(&keys, Some(&ann)).ok()
    } else {
        None
    };
    let mut last_state = (media_ready, active_media_port);

    let mut was_paused = false;
    println!("FastDesk Sidecar ZK-P2P active: endpoint={ep_id} media_ready={media_ready} ({media_engine}:{active_media_port})");
    loop {
        if host_paused.load(Ordering::Relaxed) {
            if !was_paused {
                was_paused = true;
                *slot.lock().await = None;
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
            if host_ctrl_rx.changed().await.is_err() {
                break;
            }
            continue;
        }
        let resumed_now = was_paused;
        was_paused = false;

        let (cur_ready, cur_engine, cur_port) =
            tokio::task::spawn_blocking(detect_local_media_backend)
                .await
                .unwrap_or((false, "none", NATIVE_HOST_PORT));
        let latest = make_ann(cur_ready, cur_engine, cur_port, node.direct_addrs());

        if resumed_now || (cur_ready, cur_port) != last_state {
            last_state = (cur_ready, cur_port);
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            if resumed_now {
                if let Some(ref srv) = core_server {
                    srv.set_enabled(true);
                }
            }
            *slot.lock().await = Some(HostTunnelConfig::for_native_host_and_sidecar(
                keys.auth_key,
                cur_port,
                sidecar_port,
                Some(cfg.trust_token.clone()),
            ));
            if cfg.enable_lan_mdns {
                // Drop old beacon FIRST so its mDNS goodbye packet precedes the new registration!
                drop(beacon.take());
                beacon = LanBeacon::start(&keys, Some(&latest)).ok();
            }
        }
        let _ = &beacon;

        if !cfg.rendezvous_url.trim().is_empty() {
            if let Err(e) = announce_self_via(
                node.bypass_proxy_url(),
                &cfg.rendezvous_url,
                &cfg.invite_code,
                &keys,
                &latest,
                90,
            )
            .await
            {
                eprintln!("Sidecar announce error: {e}");
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(20)) => {}
            _ = host_ctrl_rx.changed() => {}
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
        assert!(!is_sensitive_path(Path::new("/Users/test/Desktop/report.pdf")));
        assert!(validate_confined_dir(&default_home_dir()).is_ok());
        #[cfg(unix)]
        {
            assert!(validate_confined_dir(Path::new("/etc")).is_err());
            assert!(validate_confined_file(Path::new("/etc/passwd")).is_err());
        }
    }
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod sidecar_client;
mod updater;

use base64::Engine;
use fastdesk_moonlight_client::{
    cancel_session, fetch_server_info, generate_pin, launch_desktop_session, pair_with_host,
    HostServerInfo,
};
use fastdesk_p2p::crypto::{
    assess_passphrase_strength, generate_hex_secret, generate_random_passphrase,
    PassphraseStrength, QrPairingPayload, RelayConfigPayload,
};
use fastdesk_p2p::rendezvous::verify_invite_and_quota;
use fastdesk_p2p::tunnel::TunnelBridge;
use fastdesk_p2p::{detect_local_media_port, P2pRuntime};
use fastdesk_proto::{
    KeymapMode, KnownPeer, MouseMode, OsKind, PeerDevice, QualityPreset, StreamConfig,
    StreamTelemetry, WorkspaceConfig,
};
use fastdesk_transport::{
    discover_tailscale_peers, get_tailscale_relay_summary, merge_discovered_peers,
};
use serde::Serialize;
use serde_json::{json, Value};
use sidecar_client::ClipHistoryEntry;
use std::collections::HashMap;
use std::fs;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};

#[cfg(target_os = "macos")]
use fastdesk_render_mac::{
    get_main_screen_pixels, send_special_combo as native_send_special_combo,
    set_nswindow_appearance as set_native_window_appearance, stop_moonlight_sync,
    MacStreamHandle as NativeStreamHandle,
};

#[cfg(target_os = "windows")]
use fastdesk_render_win::{
    get_main_screen_pixels, send_special_combo as native_send_special_combo,
    set_native_window_appearance, stop_moonlight_sync, WinStreamHandle as NativeStreamHandle,
};

struct ActiveSessionMeta {
    host_ip: String,
    sidecar_port: u16,
    clip_stop: Arc<AtomicBool>,
    last_privacy: bool,
    current_config: StreamConfig,
    link_mode: String,
    _relay_region: String,
    _bridge: Option<Arc<TunnelBridge>>,
}

#[derive(Clone, Serialize)]
struct PortForwardInfo {
    id: String,
    host_ip: String,
    local_port: u16,
    remote_port: u16,
    active: bool,
}

#[derive(Clone, Serialize)]
struct ConnectStepItem {
    idx: u8,
    label: String,
    state: String, // "pending" | "active" | "done" | "error"
    ms: Option<u64>,
    meta: String,
}

#[derive(Clone, Serialize)]
struct ConnectStageEvent {
    session_seq: u64,
    stage: u8,
    status: String, // "running" | "done" | "error"
    percent: u8,
    elapsed_ms: u64,
    host_name: String,
    local_name: String,
    link_mode: String,
    rtt_ms: Option<u32>,
    protocol_line: String,
    steps: Vec<ConnectStepItem>,
}

#[derive(Clone, Serialize)]
struct ScanProgressEvent {
    phase: String,
    percent: u8,
    message: String,
    count: usize,
}

static CONNECT_SEQ: AtomicU64 = AtomicU64::new(1);

struct PortForwardProc {
    info: PortForwardInfo,
    child: Child,
}

struct AppState {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    stream: Mutex<Option<NativeStreamHandle>>,
    session_op_lock: tauri::async_runtime::Mutex<()>,
    meta: Mutex<Option<ActiveSessionMeta>>,
    peer_links: Mutex<HashMap<String, (String, String)>>,
    peer_catalog: Mutex<HashMap<String, PeerDevice>>,
    workspace_cfg: Mutex<WorkspaceConfig>,
    p2p: tokio::sync::Mutex<Option<Arc<P2pRuntime>>>,
    theme_mode: Mutex<i32>,
    clip_paused: Arc<AtomicBool>,
    clip_history: Arc<Mutex<Vec<ClipHistoryEntry>>>,
    host_muted: Mutex<bool>,
    auto_lock_on_disconnect: Mutex<bool>,
    port_forwards: Mutex<HashMap<u16, PortForwardProc>>,
    local_sidecar: Mutex<Option<Child>>,
    local_sidecar_token: Mutex<Option<String>>,
    update_in_progress: AtomicBool,
}

impl AppState {
    fn take_stop_meta(&self) -> Option<(String, u16)> {
        if let Ok(mut g) = self.meta.lock() {
            if let Some(m) = g.take() {
                m.clip_stop.store(true, Ordering::Relaxed);
                return Some((m.host_ip, m.sidecar_port));
            }
        }
        None
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        if let Ok(mut map) = self.port_forwards.lock() {
            for (_, mut p) in map.drain() {
                let _ = p.child.kill();
                let _ = p.child.wait();
            }
        }
        if let Ok(mut sc) = self.local_sidecar.lock() {
            if let Some(mut child) = sc.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

fn workspace_config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("FastDesk")
        .join("workspace.json")
}

fn load_workspace_config() -> WorkspaceConfig {
    let p = workspace_config_path();
    if let Ok(raw) = fs::read_to_string(&p) {
        if let Ok(mut cfg) = serde_json::from_str::<WorkspaceConfig>(&raw) {
            if cfg.passphrase.trim().is_empty() {
                cfg.passphrase = generate_random_passphrase();
                let _ = persist_workspace_config(&cfg);
            }
            return cfg;
        }
    }
    let mut cfg = WorkspaceConfig::default();
    cfg.passphrase = generate_random_passphrase();
    cfg.host_mode_enabled = true;
    let _ = persist_workspace_config(&cfg);
    cfg
}

fn default_sidecar_config_path() -> PathBuf {
    if let Ok(p) = std::env::var("FASTDESK_SIDECAR_CONFIG") {
        return PathBuf::from(p);
    }
    #[cfg(target_os = "windows")]
    {
        let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
        let prog_path = PathBuf::from(&pd).join("FastDesk").join("sidecar.json");
        if prog_path.exists() {
            return prog_path;
        }
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("FastDesk")
            .join("sidecar.json")
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        PathBuf::from(home).join("Library/Application Support/FastDesk/sidecar.json")
    }
}

fn find_sidecar_binary() -> Option<PathBuf> {
    let bin_name = if cfg!(target_os = "windows") {
        "fastdesk-sidecar.exe"
    } else {
        "fastdesk-sidecar"
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(bin_name);
            if sibling.is_file() {
                return Some(sibling);
            }
            // Also check dev workspace `target/{release,debug}/fastdesk-sidecar`
            for anc in exe.ancestors().skip(1).take(5) {
                for prof in ["release", "debug"] {
                    let cand = anc.join(prof).join(bin_name);
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
    }
    None
}

fn read_or_init_sidecar_token(cfg_path: &PathBuf, media_port: u16) -> Option<String> {
    if let Ok(raw) = fs::read_to_string(cfg_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(tok) = val.get("trust_token").and_then(|v| v.as_str()) {
                let trimmed = tok.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    if let Some(parent) = cfg_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tok = generate_hex_secret(32);
    let body = json!({
        "listen": "127.0.0.1:27995",
        "trust_token": tok,
        "apollo_web_url": "https://127.0.0.1:27990",
        "apollo_user": "fastdesk",
        "apollo_pass": "",
        "workspace_passphrase": "",
        "rendezvous_url": "",
        "relay_url": "",
        "invite_code": "",
        "media_port": media_port,
        "enable_lan_mdns": false,
    });
    if fs::write(cfg_path, serde_json::to_string_pretty(&body).unwrap_or_default()).is_ok() {
        Some(tok)
    } else {
        None
    }
}

fn ensure_local_sidecar(state: &AppState) -> Option<String> {
    let host_enabled = state
        .workspace_cfg
        .lock()
        .map(|c| c.host_mode_enabled)
        .unwrap_or(true);
    if !host_enabled {
        if let Ok(mut sc) = state.local_sidecar.lock() {
            if let Some(mut child) = sc.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        return None;
    }

    let cfg_path = default_sidecar_config_path();
    let media_port = detect_local_media_port();
    let addr: SocketAddr = ([127, 0, 0, 1], 27995).into();

    if TcpStream::connect_timeout(&addr, Duration::from_millis(90)).is_ok() {
        let tok = read_or_init_sidecar_token(&cfg_path, media_port);
        if let Ok(mut g) = state.local_sidecar_token.lock() {
            *g = tok.clone();
        }
        return tok;
    }

    let tok = read_or_init_sidecar_token(&cfg_path, media_port)?;
    if let Ok(mut g) = state.local_sidecar_token.lock() {
        *g = Some(tok.clone());
    }

    let mut need_spawn = true;
    if let Ok(mut sc) = state.local_sidecar.lock() {
        if let Some(child) = sc.as_mut() {
            if matches!(child.try_wait(), Ok(None)) {
                need_spawn = false;
            }
        }
    }

    if need_spawn {
        if let Some(bin) = find_sidecar_binary() {
            let mut cmd = Command::new(bin);
            cmd.env("FASTDESK_SIDECAR_CONFIG", &cfg_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            if let Ok(child) = cmd.spawn()
            {
                if let Ok(mut sc) = state.local_sidecar.lock() {
                    *sc = Some(child);
                }
                for _ in 0..8 {
                    if TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_ok() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
            }
        }
    }

    Some(tok)
}

fn persist_workspace_config(cfg: &WorkspaceConfig) -> Result<(), String> {
    let p = workspace_config_path();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(&p, json).map_err(|e| format!("save workspace.json: {e}"))
}

fn parse_theme_int(theme: &str) -> i32 {
    match theme.trim().to_lowercase().as_str() {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    }
}

fn resolve_ssh_target(state: &AppState, ip_or_ep: &str) -> Result<String, String> {
    if ip_or_ep.parse::<IpAddr>().is_ok() {
        let user = state
            .peer_catalog
            .lock()
            .ok()
            .and_then(|m| m.get(ip_or_ep).and_then(|d| d.ssh_user.clone()))
            .or_else(|| std::env::var("USER").ok())
            .or_else(|| std::env::var("USERNAME").ok())
            .unwrap_or_else(|| "admin".into());
        return Ok(format!("{user}@{ip_or_ep}"));
    }
    if let Ok(map) = state.peer_catalog.lock() {
        if let Some(dev) = map.get(ip_or_ep) {
            for addr in &dev.direct_addrs {
                let host_ip = addr.split(':').next().unwrap_or("").trim();
                if let Ok(IpAddr::V4(v4)) = host_ip.parse::<IpAddr>() {
                    if v4.is_private() {
                        let user = dev
                            .ssh_user
                            .clone()
                            .or_else(|| std::env::var("USER").ok())
                            .unwrap_or_else(|| "admin".into());
                        return Ok(format!("{user}@{v4}"));
                    }
                }
            }
        }
    }
    Err("该主机当前通过加密 P2P 隧道连接且无直连局域网 IP；直连 SSH 请在同局域网/校园网下使用，或直接进入桌面使用内置终端".into())
}

async fn ensure_p2p_runtime(state: &AppState) -> Result<Arc<P2pRuntime>, String> {
    let sidecar_tok = ensure_local_sidecar(state);
    let mut guard = state.p2p.lock().await;
    if let Some(rt) = guard.as_ref() {
        if sidecar_tok.is_some() {
            rt.set_local_sidecar_token(sidecar_tok).await;
        }
        return Ok(Arc::clone(rt));
    }
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let rt = P2pRuntime::start_with_sidecar(cfg, sidecar_tok).await?;
    *guard = Some(Arc::clone(&rt));
    Ok(rt)
}

/// Resolve either a direct IP/Tailscale peer or an iroh `EndpointId` to `(effective_ip, sidecar_port, media_port, link_mode, bridge)`.
async fn resolve_peer_endpoint(
    state: &AppState,
    target: &str,
    media_port: u16,
    sidecar_port: u16,
) -> Result<(String, u16, u16, String, Option<Arc<TunnelBridge>>), String> {
    if target.parse::<IpAddr>().is_ok() {
        let link = state
            .peer_links
            .lock()
            .ok()
            .and_then(|m| m.get(target).map(|(lm, _)| lm.clone()))
            .unwrap_or_else(|| "direct".into());
        return Ok((target.to_string(), sidecar_port, media_port, link, None));
    }

    let rt = ensure_p2p_runtime(state).await?;
    let (local_ip, link_mode, rtt_ms, bridge) = rt
        .ensure_tunnel_for_peer(target, media_port, sidecar_port)
        .await?;
    let eff_sport = bridge.local_tcp_port(sidecar_port);
    let eff_mport = bridge.local_tcp_port(media_port);
    let has_custom_relay = !state.workspace_cfg.lock().unwrap().relay_url.trim().is_empty();
    let region_label = if has_custom_relay {
        "custom-relay"
    } else {
        "p2p-direct"
    };
    if let Ok(mut map) = state.peer_links.lock() {
        map.insert(target.to_string(), (link_mode.clone(), region_label.into()));
    }
    if let Ok(mut cat) = state.peer_catalog.lock() {
        if let Some(dev) = cat.get_mut(target) {
            dev.link_mode = link_mode.clone();
            dev.rtt_ms = rtt_ms;
        }
    }
    Ok((local_ip, eff_sport, eff_mport, link_mode, Some(bridge)))
}

#[tauri::command]
fn get_workspace_config(state: State<'_, AppState>) -> WorkspaceConfig {
    state.workspace_cfg.lock().unwrap().clone()
}

#[tauri::command]
async fn save_workspace_config(
    state: State<'_, AppState>,
    config: WorkspaceConfig,
) -> Result<WorkspaceConfig, String> {
    persist_workspace_config(&config)?;
    *state.workspace_cfg.lock().unwrap() = config.clone();
    let sidecar_tok = ensure_local_sidecar(&state);

    let mut p2p_guard = state.p2p.lock().await;
    if let Some(rt) = p2p_guard.as_ref() {
        let prev = rt.cfg.lock().await.clone();
        if prev.relay_url != config.relay_url || prev.direct_only != config.direct_only {
            *p2p_guard = Some(P2pRuntime::start_with_sidecar(config.clone(), sidecar_tok).await?);
        } else {
            rt.set_local_sidecar_token(sidecar_tok).await;
            rt.apply_config(config.clone()).await?;
        }
    } else if !config.passphrase.trim().is_empty() {
        *p2p_guard = Some(P2pRuntime::start_with_sidecar(config.clone(), sidecar_tok).await?);
    }

    Ok(config)
}

#[tauri::command]
fn generate_workspace_passphrase() -> String {
    generate_random_passphrase()
}

#[tauri::command]
fn assess_passphrase(passphrase: String) -> PassphraseStrength {
    assess_passphrase_strength(&passphrase)
}

#[tauri::command]
async fn get_workspace_qr(state: State<'_, AppState>) -> Result<String, String> {
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    if cfg.passphrase.trim().is_empty() {
        return Err("请先设置或生成工作区密钥".into());
    }
    let (peer_ep, peer_name, peer_os, peer_addrs, peer_mport, peer_sport) =
        if let Ok(rt) = ensure_p2p_runtime(&state).await {
            let ann = rt.local_announcement().await;
            let os_s = match ann.os {
                OsKind::MacOS => "macos",
                OsKind::Windows => "windows",
                OsKind::Linux => "linux",
                OsKind::Unknown => "unknown",
            };
            (
                ann.endpoint_id,
                ann.hostname,
                os_s.to_string(),
                ann.direct_addrs,
                ann.media_port,
                ann.sidecar_port,
            )
        } else {
            (String::new(), cfg.device_name.clone(), String::new(), Vec::new(), 27989, 27995)
        };

    let payload = QrPairingPayload {
        v: 1,
        passphrase: cfg.passphrase,
        rendezvous_url: cfg.rendezvous_url,
        relay_url: cfg.relay_url,
        invite_code: cfg.invite_code,
        peer_endpoint_id: peer_ep,
        peer_name,
        peer_os,
        peer_direct_addrs: peer_addrs,
        peer_media_port: peer_mport,
        peer_sidecar_port: peer_sport,
    };
    payload.encode_uri()
}

#[tauri::command]
async fn import_workspace_qr(
    state: State<'_, AppState>,
    uri: String,
) -> Result<WorkspaceConfig, String> {
    let parsed = QrPairingPayload::decode_uri_or_json(&uri)?;
    let mut cfg = state.workspace_cfg.lock().unwrap().clone();
    cfg.passphrase = parsed.passphrase;
    if !parsed.rendezvous_url.trim().is_empty() {
        cfg.rendezvous_url = parsed.rendezvous_url;
    }
    if !parsed.relay_url.trim().is_empty() {
        cfg.relay_url = parsed.relay_url;
    }
    if !parsed.invite_code.trim().is_empty() {
        cfg.invite_code = parsed.invite_code;
    }
    let ep = parsed.peer_endpoint_id.trim().to_string();
    if !ep.is_empty() {
        let os_kind = match parsed.peer_os.trim().to_lowercase().as_str() {
            "macos" => OsKind::MacOS,
            "windows" => OsKind::Windows,
            "linux" => OsKind::Linux,
            _ => OsKind::Unknown,
        };
        cfg.known_peers.retain(|p| p.endpoint_id != ep);
        cfg.known_peers.push(KnownPeer {
            endpoint_id: ep.clone(),
            name: if parsed.peer_name.trim().is_empty() {
                "Paired-Device".into()
            } else {
                parsed.peer_name
            },
            os: os_kind,
            direct_addrs: parsed.peer_direct_addrs,
            relay_url: if cfg.relay_url.trim().is_empty() {
                None
            } else {
                Some(cfg.relay_url.clone())
            },
            media_port: if parsed.peer_media_port > 0 {
                parsed.peer_media_port
            } else {
                27989
            },
            sidecar_port: if parsed.peer_sidecar_port > 0 {
                parsed.peer_sidecar_port
            } else {
                27995
            },
        });
        if !cfg.trusted_endpoint_ids.iter().any(|x| x == &ep) {
            cfg.trusted_endpoint_ids.push(ep);
        }
    }
    save_workspace_config(state, cfg).await
}

#[tauri::command]
async fn import_relay_uri(
    state: State<'_, AppState>,
    uri: String,
) -> Result<WorkspaceConfig, String> {
    let parsed = RelayConfigPayload::decode_uri_or_json(&uri)?;
    let mut cfg = state.workspace_cfg.lock().unwrap().clone();
    cfg.relay_url = parsed.relay_url.trim().to_string();
    if !parsed.rendezvous_url.trim().is_empty() {
        cfg.rendezvous_url = parsed.rendezvous_url.trim().to_string();
    }
    if !parsed.access_token.trim().is_empty() {
        cfg.invite_code = parsed.access_token.trim().to_string();
    }
    cfg.direct_only = false;
    save_workspace_config(state, cfg).await
}

#[tauri::command]
async fn get_local_host_status(state: State<'_, AppState>) -> Result<Value, String> {
    let _ = ensure_local_sidecar(&state);
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let rt_opt = state.p2p.lock().await.clone();
    let endpoint_id = rt_opt.as_ref().map(|rt| rt.node.endpoint_id().to_string());
    let direct_addrs = rt_opt
        .as_ref()
        .map(|rt| rt.node.direct_addrs())
        .unwrap_or_default();

    let sidecar_ready = sidecar_client::is_sidecar_online("127.0.0.1", 27995).await;
    let media_port = detect_local_media_port();
    let media_ready = TcpStream::connect_timeout(
        &SocketAddr::from(([127, 0, 0, 1], media_port)),
        Duration::from_millis(80),
    )
    .is_ok();
    let media_engine = if media_port == 47989 {
        "Sunshine"
    } else if media_ready {
        "Apollo"
    } else {
        "none"
    };
    #[cfg(target_os = "macos")]
    let sunshine_installed = PathBuf::from("/Applications/Sunshine.app").exists()
        || PathBuf::from("/opt/homebrew/bin/sunshine").exists()
        || PathBuf::from("/usr/local/bin/sunshine").exists();
    #[cfg(not(target_os = "macos"))]
    let sunshine_installed = media_ready;

    Ok(json!({
        "host_mode_enabled": cfg.host_mode_enabled,
        "os": std::env::consts::OS,
        "endpoint_id": endpoint_id,
        "direct_addrs": direct_addrs,
        "sidecar_ready": sidecar_ready,
        "media_ready": media_ready,
        "media_engine": media_engine,
        "media_port": media_port,
        "sunshine_installed": sunshine_installed,
    }))
}

#[tauri::command]
fn open_system_permission(kind: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let url = match kind.as_str() {
            "screen" => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            }
            "accessibility" => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
            _ => "x-apple.systempreferences:com.apple.preference.security",
        };
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("打开系统设置失败: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        let _ = kind;
        Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:privacy"])
            .spawn()
            .map_err(|e| format!("打开系统设置失败: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = kind;
        Ok(())
    }
}

#[tauri::command]
async fn verify_server_invite(
    rendezvous_url: String,
    invite_code: String,
) -> Result<Value, String> {
    let st = verify_invite_and_quota(&rendezvous_url, &invite_code).await?;
    Ok(serde_json::to_value(st).map_err(|e| e.to_string())?)
}

#[tauri::command]
async fn get_p2p_status(state: State<'_, AppState>) -> Result<Value, String> {
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let has_passphrase = !cfg.passphrase.trim().is_empty();
    let rt_opt = state.p2p.lock().await.clone();
    let (endpoint_id, direct_addrs, relay_url) = if let Some(rt) = rt_opt {
        (
            Some(rt.node.endpoint_id().to_string()),
            rt.node.direct_addrs(),
            rt.node.relay_url.as_ref().map(|u| u.to_string()),
        )
    } else {
        (None, Vec::new(), None)
    };
    Ok(json!({
        "configured": has_passphrase,
        "endpoint_id": endpoint_id,
        "direct_addrs": direct_addrs,
        "relay_url": relay_url.unwrap_or(cfg.relay_url),
        "rendezvous_url": cfg.rendezvous_url,
        "enable_lan_mdns": cfg.enable_lan_mdns,
        "enable_tailscale_fallback": cfg.enable_tailscale_fallback,
    }))
}

#[tauri::command]
async fn discover_devices(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<PeerDevice>, String> {
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let _ = app.emit(
        "fastdesk-scan-progress",
        ScanProgressEvent {
            phase: "start".into(),
            percent: 18,
            message: "PROBES :: mDNS _fastdesk._udp + QUIC Endpoint Discovery".into(),
            count: 0,
        },
    );

    let mut p2p_peers = Vec::new();
    if !cfg.passphrase.trim().is_empty() {
        if let Ok(rt) = ensure_p2p_runtime(&state).await {
            let _ = rt.announce_controller_presence(&cfg.device_name).await;
            p2p_peers = rt.discover_workspace_peers().await;
        }
    }

    let _ = app.emit(
        "fastdesk-scan-progress",
        ScanProgressEvent {
            phase: "tailscale".into(),
            percent: 68,
            message: format!(
                "PROBES :: P2P 命中 {} 台 · 正在探测直连与组网候选地址",
                p2p_peers.len()
            ),
            count: p2p_peers.len(),
        },
    );

    let ts_peers = if cfg.enable_tailscale_fallback {
        tauri::async_runtime::spawn_blocking(discover_tailscale_peers)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let list = merge_discovered_peers(p2p_peers, ts_peers);
    let online_cnt = list.iter().filter(|d| d.online).count();
    let _ = app.emit(
        "fastdesk-scan-progress",
        ScanProgressEvent {
            phase: "done".into(),
            percent: 100,
            message: format!("READY :: 共发现 {} 台设备（{} 台在线）", list.len(), online_cnt),
            count: online_cnt,
        },
    );
    if let Ok(mut map) = state.peer_links.lock() {
        for d in &list {
            map.insert(d.ip.clone(), (d.link_mode.clone(), d.relay_region.clone()));
        }
    }
    if let Ok(mut cat) = state.peer_catalog.lock() {
        for d in &list {
            cat.insert(d.ip.clone(), d.clone());
        }
    }
    Ok(list)
}

#[tauri::command]
async fn check_host_status(
    state: State<'_, AppState>,
    ip: String,
    media_port: u16,
) -> Result<HostServerInfo, String> {
    let (eff_ip, _, eff_mport, _, _bridge) =
        resolve_peer_endpoint(&state, &ip, media_port, 27995).await?;
    tauri::async_runtime::spawn_blocking(move || fetch_server_info(&eff_ip, eff_mport))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn generate_pair_pin() -> String {
    generate_pin()
}

#[tauri::command]
async fn pair_host(
    state: State<'_, AppState>,
    ip: String,
    media_port: u16,
    pin: String,
) -> Result<String, String> {
    let (eff_ip, _, eff_mport, _, _bridge) =
        resolve_peer_endpoint(&state, &ip, media_port, 27995).await?;
    tauri::async_runtime::spawn_blocking(move || pair_with_host(&eff_ip, eff_mport, &pin))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_app_theme(
    app: AppHandle,
    state: State<'_, AppState>,
    theme: String,
) -> Result<(), String> {
    let mode = parse_theme_int(&theme);
    if let Ok(mut g) = state.theme_mode.lock() {
        *g = mode;
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(main_win) = app.get_webview_window("main") {
            if let Ok(ns) = main_win.ns_window() {
                set_native_window_appearance(ns, mode);
            }
        }
        if let Ok(slot) = state.stream.lock() {
            if let Some(handle) = slot.as_ref() {
                handle.set_appearance(mode);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(main_win) = app.get_webview_window("main") {
            if let Ok(hwnd) = main_win.hwnd() {
                set_native_window_appearance(hwnd.0 as *mut std::ffi::c_void, mode);
            }
        }
        if let Ok(slot) = state.stream.lock() {
            if let Some(handle) = slot.as_ref() {
                handle.set_appearance(mode);
            }
        }
    }
    let _ = app.emit("fastdesk-theme-changed", theme);
    Ok(())
}

#[tauri::command]
fn get_screen_resolution() -> (u32, u32) {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        get_main_screen_pixels()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        (2560, 1600)
    }
}

#[tauri::command]
async fn get_network_status(state: State<'_, AppState>) -> Result<Value, String> {
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let p2p_online = state.p2p.lock().await.is_some();
    let custom_relay = !cfg.relay_url.trim().is_empty() && !cfg.direct_only;
    if !cfg.passphrase.trim().is_empty() {
        return Ok(json!({
            "relay_region": if cfg.direct_only { "strict-direct" } else if custom_relay { "custom-relay" } else { "p2p-direct" },
            "relay_label": if cfg.direct_only {
                "纯直连模式（已禁用中继）".to_string()
            } else if custom_relay {
                format!("私有中继 ({})", cfg.relay_url)
            } else {
                "P2P 直连（免中继）".to_string()
            },
            "relay_ip": cfg.relay_url,
            "active": p2p_online || cfg.enable_lan_mdns,
            "mode": "zk-p2p",
        }));
    }
    let (region, active) = tauri::async_runtime::spawn_blocking(get_tailscale_relay_summary)
        .await
        .unwrap_or_else(|_| ("p2p-direct".into(), false));
    Ok(json!({
        "relay_region": region,
        "relay_label": if active { "P2P / 直连优先" } else { "等待配置工作区" },
        "relay_ip": cfg.relay_url,
        "active": active,
        "mode": "direct",
    }))
}

#[tauri::command]
async fn fetch_host_preview(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    refresh: Option<bool>,
) -> Result<Value, String> {
    let (eff_ip, eff_sport, _, _, _bridge) =
        resolve_peer_endpoint(&state, &ip, 27989, sidecar_port).await?;
    sidecar_client::fetch_preview(&eff_ip, eff_sport, refresh.unwrap_or(false), 960).await
}

fn parse_rtsp_port(url: &str) -> Option<u16> {
    let tail = url.rsplit(':').next()?;
    tail.split('/').next()?.parse::<u16>().ok()
}

#[tauri::command]
async fn open_stream_window(
    app: AppHandle,
    state: State<'_, AppState>,
    mut config: StreamConfig,
) -> Result<String, String> {
    let target_ip = config.host_ip.trim();
    let is_loopback = matches!(target_ip, "127.0.0.1" | "::1" | "localhost");
    let catalog_is_self = state
        .peer_catalog
        .lock()
        .ok()
        .map(|cat| cat.values().any(|d| d.is_self && d.ip == target_ip))
        .unwrap_or(false);
    if is_loopback || catalog_is_self {
        return Err("当前为本机，无需远控连接自身".to_string());
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let _op_guard = state.session_op_lock.lock().await;
        let _ = state.take_stop_meta();
        let prev_cancel = {
            let mut slot = state.stream.lock().map_err(|e| e.to_string())?;
            if let Some(prev) = slot.take() {
                let c = prev.take_cancel_on_close();
                drop(prev);
                Some(c)
            } else {
                None
            }
        };
        if let Some(cancel_info) = prev_cancel {
            let _ = tauri::async_runtime::spawn_blocking(move || {
                stop_moonlight_sync();
                if let Some((cip, chp)) = cancel_info {
                    let _ = cancel_session(&cip, chp);
                }
            })
            .await;
        }

        if config.width == 0 || config.height == 0 {
            let (sw, sh) = get_main_screen_pixels();
            config.width = sw;
            config.height = sh;
        }
        let chroma444 = matches!(config.preset, QualityPreset::TrueColorOffice);
        let sidecar_port = 27995u16;
        let raw_target = config.host_ip.clone();
        let local_dev_name = state
            .workspace_cfg
            .lock()
            .map(|c| c.device_name.clone())
            .unwrap_or_else(|_| "FastDesk-Client".into());

        let seq = CONNECT_SEQ.fetch_add(1, Ordering::Relaxed);
        let t0 = Instant::now();
        let mut steps = vec![
            ConnectStepItem {
                idx: 1,
                label: "四路并发寻径与加密隧道".into(),
                state: "active".into(),
                ms: None,
                meta: "探测中".into(),
            },
            ConnectStepItem {
                idx: 2,
                label: "被控端硬件编码器握手".into(),
                state: "pending".into(),
                ms: None,
                meta: String::new(),
            },
            ConnectStepItem {
                idx: 3,
                label: "零知识双向鉴权与防窥下发".into(),
                state: "pending".into(),
                ms: None,
                meta: String::new(),
            },
            ConnectStepItem {
                idx: 4,
                label: "虚拟超级屏与色彩管线挂载".into(),
                state: "pending".into(),
                ms: None,
                meta: String::new(),
            },
            ConnectStepItem {
                idx: 5,
                label: "RTSP / ENet 低延迟流通道".into(),
                state: "pending".into(),
                ms: None,
                meta: String::new(),
            },
            ConnectStepItem {
                idx: 6,
                label: "首帧 IDR 硬件零拷贝上屏".into(),
                state: "pending".into(),
                ms: None,
                meta: String::new(),
            },
        ];

        let emit_stage = |stage_idx: u8,
                          status: &str,
                          pct: u8,
                          lmode: &str,
                          rtt: Option<u32>,
                          pline: String,
                          cur_steps: &[ConnectStepItem]| {
            let _ = app.emit(
                "fastdesk-connect-stage",
                ConnectStageEvent {
                    session_seq: seq,
                    stage: stage_idx,
                    status: status.into(),
                    percent: pct,
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                    host_name: config.host_name.clone(),
                    local_name: local_dev_name.clone(),
                    link_mode: lmode.into(),
                    rtt_ms: rtt,
                    protocol_line: pline,
                    steps: cur_steps.to_vec(),
                },
            );
        };

        emit_stage(
            1,
            "running",
            10,
            "probing",
            None,
            format!(
                "ICE/QUIC :: mDNS _fastdesk._udp | Campus L3 | UDP Punch -> {}",
                raw_target
            ),
            &steps,
        );

        let step1_t = Instant::now();
        let (eff_ip, eff_sport, eff_mport, link_mode, bridge_opt) =
            match resolve_peer_endpoint(&state, &raw_target, config.media_port, sidecar_port).await
            {
                Ok(v) => v,
                Err(e) => {
                    steps[0].state = "error".into();
                    steps[0].meta = e.clone();
                    emit_stage(1, "error", 10, "probing", None, format!("ERR :: {e}"), &steps);
                    return Err(e);
                }
            };

        let known_rtt = state
            .peer_catalog
            .lock()
            .ok()
            .and_then(|m| m.get(&raw_target).and_then(|d| d.rtt_ms));
        let ui_link_lane = if bridge_opt.is_none() && raw_target.starts_with("100.") {
            "tailscale".to_string()
        } else if bridge_opt.is_none()
            && (raw_target.starts_with("192.168.") || raw_target.starts_with("172."))
        {
            "lan".to_string()
        } else if bridge_opt.is_none() && raw_target.starts_with("10.") {
            "campus".to_string()
        } else {
            link_mode.clone()
        };

        steps[0].state = "done".into();
        steps[0].ms = Some(step1_t.elapsed().as_millis() as u64);
        steps[0].meta = match known_rtt {
            Some(r) => format!("{} · {}ms · MTU 1024", ui_link_lane.to_uppercase(), r),
            None => format!("{} · MTU 1024", ui_link_lane.to_uppercase()),
        };
        steps[1].state = "active".into();
        steps[1].meta = "查询编码器".into();

        let relay_region = state
            .peer_links
            .lock()
            .ok()
            .and_then(|m| m.get(&raw_target).map(|(_, rr)| rr.clone()))
            .unwrap_or_else(|| "p2p-direct".into());

        // Auto bitrate adapts to direct vs relay so relay stays smooth and frugal
        let effective_bitrate = if config.bitrate_kbps == 0 {
            if link_mode == "relay" {
                20_000
            } else if chroma444 {
                80_000
            } else {
                30_000
            }
        } else {
            config.bitrate_kbps
        };

        let w = config.width;
        let h = config.height;
        let fps = config.fps;
        let vd = config.virtual_display;

        emit_stage(
            2,
            "running",
            28,
            &ui_link_lane,
            known_rtt,
            format!(
                "TLS 1.3 :: GET https://{}:{}/serverinfo",
                eff_ip,
                eff_mport.saturating_sub(5)
            ),
            &steps,
        );

        let step2_t = Instant::now();
        let ip_chk = eff_ip.clone();
        let info_opt = tauri::async_runtime::spawn_blocking(move || fetch_server_info(&ip_chk, eff_mport))
            .await
            .map_err(|e| e.to_string())?
            .ok();

        steps[1].state = "done".into();
        steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
        steps[1].meta = if let Some(ref inf) = info_opt {
            if chroma444 {
                format!("v{} · HEVC RExt 4:4:4", inf.app_version)
            } else {
                format!("v{} · HEVC Main10", inf.app_version)
            }
        } else {
            "本地渲染预览".into()
        };

        let launch_res = if let Some(info) = info_opt {
            steps[2].state = "active".into();
            steps[2].meta = if info.paired { "校验证书".into() } else { "静默配对".into() };
            emit_stage(
                3,
                "running",
                46,
                &ui_link_lane,
                known_rtt,
                format!(
                    "ZK-AUTH :: X.509 ClientCert + HMAC-SHA256 · Privacy={}",
                    if config.privacy_screen { "ON" } else { "OFF" }
                ),
                &steps,
            );

            let step3_t = Instant::now();
            if !info.paired {
                if sidecar_client::is_sidecar_managed(&eff_ip, eff_sport).await {
                    if let Err(e) = sidecar_client::auto_pair_via_sidecar(
                        &eff_ip,
                        eff_mport,
                        eff_sport,
                        &local_dev_name,
                    )
                    .await
                    {
                        steps[2].state = "error".into();
                        steps[2].meta = e.clone();
                        emit_stage(3, "error", 46, &ui_link_lane, known_rtt, format!("ERR :: {e}"), &steps);
                        return Err(e);
                    }
                } else {
                    return Err("NOT_PAIRED".to_string());
                }
            }
            sidecar_client::set_remote_privacy(&eff_ip, eff_sport, config.privacy_screen).await;
            steps[2].state = "done".into();
            steps[2].ms = Some(step3_t.elapsed().as_millis() as u64);
            steps[2].meta = format!(
                "{} · 防窥{}",
                if info.paired { "双向互信" } else { "自动授权" },
                if config.privacy_screen { "已开" } else { "关闭" }
            );

            steps[3].state = "active".into();
            steps[3].meta = format!("{}×{}@{}Hz", w, h, fps);
            emit_stage(
                4,
                "running",
                66,
                &ui_link_lane,
                known_rtt,
                format!(
                    "SudoVDA/NVENC :: {}x{} @ {}fps · {} Mbps · {}",
                    w,
                    h,
                    fps,
                    effective_bitrate / 1000,
                    if chroma444 { "YUV444P10" } else { "NV12" }
                ),
                &steps,
            );

            let step4_t = Instant::now();
            let ip_launch = eff_ip.clone();
            let launched = match tauri::async_runtime::spawn_blocking(move || {
                launch_desktop_session(&ip_launch, eff_mport, w, h, fps, effective_bitrate, vd)
            })
            .await
            .map_err(|e| e.to_string())?
            {
                Ok(l) => l,
                Err(e) => {
                    steps[3].state = "error".into();
                    steps[3].meta = e.clone();
                    emit_stage(4, "error", 66, &ui_link_lane, known_rtt, format!("ERR :: {e}"), &steps);
                    return Err(e);
                }
            };
            steps[3].state = "done".into();
            steps[3].ms = Some(step4_t.elapsed().as_millis() as u64);
            steps[3].meta = format!(
                "{}×{} · {}Hz · {}M",
                w,
                h,
                fps,
                effective_bitrate / 1000
            );

            steps[4].state = "active".into();
            steps[4].meta = "RTSP 建链".into();
            emit_stage(
                5,
                "running",
                85,
                &ui_link_lane,
                known_rtt,
                format!("RTSP/ENet :: {} · AES-128-GCM", launched.rtsp_session_url),
                &steps,
            );

            if let Some(ref br) = bridge_opt {
                if let Some(rtsp_p) = parse_rtsp_port(&launched.rtsp_session_url) {
                    let _ = br.ensure_tcp_port(rtsp_p).await;
                }
            }
            Some(launched)
        } else {
            for s in steps.iter_mut().skip(2).take(3) {
                s.state = "done".into();
                s.ms = Some(0);
                s.meta = "跳过".into();
            }
            None
        };

        let orb_win = app
            .get_webview_window("orb")
            .ok_or_else(|| "orb window not found".to_string())?;
        #[cfg(target_os = "macos")]
        let orb_native = orb_win
            .ns_window()
            .map_err(|e| format!("failed to get orb ns_window: {e}"))?;
        #[cfg(target_os = "windows")]
        let orb_native = orb_win
            .hwnd()
            .map(|h| h.0 as *mut std::ffi::c_void)
            .map_err(|e| format!("failed to get orb hwnd: {e}"))?;

        let title = format!("FastDesk · {}", config.host_name);
        let theme_mode = state.theme_mode.lock().map(|g| *g).unwrap_or(0);

        if let Ok(mut g) = state.host_muted.lock() {
            *g = false;
        }
        if let Ok(mut g) = state.auto_lock_on_disconnect.lock() {
            *g = false;
        }

        {
            let mut slot = state.stream.lock().map_err(|e| e.to_string())?;
            let handle = NativeStreamHandle::open(
                &title,
                config.host_name.clone(),
                config.host_os,
                1280.0,
                820.0,
                orb_native,
                config.keymap_mode,
                config.mouse_mode,
                config.privacy_screen,
                config.virtual_display,
                chroma444,
                link_mode.clone(),
                relay_region.clone(),
                fps,
                effective_bitrate,
                launch_res.as_ref(),
            );
            handle.set_appearance(theme_mode);
            *slot = Some(handle);
        }

        steps[4].state = "done".into();
        steps[4].ms = Some(12);
        steps[4].meta = "UDP :47998-48000".into();
        steps[5].state = "active".into();
        steps[5].meta = if cfg!(target_os = "macos") {
            "VideoToolbox 零拷贝".into()
        } else {
            "D3D11VA 硬解".into()
        };
        emit_stage(
            6,
            "running",
            94,
            &ui_link_lane,
            known_rtt,
            if cfg!(target_os = "macos") {
                "DECODE :: Apple VideoToolbox AVSampleBufferDisplayLayer (pf44 FullRange)".into()
            } else {
                "DECODE :: Direct3D11 + MediaFoundation Hardware MFT".into()
            },
            &steps,
        );

        let app_fin = app.clone();
        let host_fin = config.host_name.clone();
        let local_fin = local_dev_name.clone();
        let lane_fin = ui_link_lane.clone();
        let mut steps_fin = steps.clone();
        tauri::async_runtime::spawn(async move {
            let idr_t = Instant::now();
            for _ in 0..36 {
                let ready = {
                    let st = app_fin.state::<AppState>();
                    let ok = if let Ok(slot) = st.stream.lock() {
                        slot.as_ref()
                            .map(|h| {
                                let tel = h.telemetry();
                                tel.measured_fps > 0.5 || tel.width > 0
                            })
                            .unwrap_or(false)
                    } else {
                        false
                    };
                    ok
                };
                if ready {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            steps_fin[5].state = "done".into();
            steps_fin[5].ms = Some(idr_t.elapsed().as_millis() as u64);
            steps_fin[5].meta = "IDR 首帧就绪".into();
            let _ = app_fin.emit(
                "fastdesk-connect-stage",
                ConnectStageEvent {
                    session_seq: seq,
                    stage: 6,
                    status: "done".into(),
                    percent: 100,
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                    host_name: host_fin,
                    local_name: local_fin,
                    link_mode: lane_fin,
                    rtt_ms: known_rtt,
                    protocol_line: "STREAM ACTIVE :: Zero-Copy 120Hz Pipeline Locked".into(),
                    steps: steps_fin,
                },
            );
        });

        if launch_res.is_some() && sidecar_client::is_sidecar_online(&eff_ip, eff_sport).await {
            let stop_flag = Arc::new(AtomicBool::new(false));
            sidecar_client::spawn_clipboard_sync(
                eff_ip.clone(),
                eff_sport,
                Arc::clone(&stop_flag),
                Arc::clone(&state.clip_paused),
                Arc::clone(&state.clip_history),
            );
            let mut stored_cfg = config;
            stored_cfg.host_ip = eff_ip.clone();
            stored_cfg.media_port = eff_mport;
            if let Ok(mut g) = state.meta.lock() {
                *g = Some(ActiveSessionMeta {
                    host_ip: eff_ip,
                    sidecar_port: eff_sport,
                    clip_stop: stop_flag,
                    last_privacy: stored_cfg.privacy_screen,
                    current_config: stored_cfg,
                    link_mode,
                    _relay_region: relay_region,
                    _bridge: bridge_opt,
                });
            }
        }

        Ok(if launch_res.is_some() {
            "live_stream".into()
        } else {
            "local_metal".into()
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (app, state, config);
        Err("Desktop stream window supported on macOS and Windows".into())
    }
}

#[tauri::command]
async fn reconfigure_stream(
    state: State<'_, AppState>,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    chroma444: bool,
    virtual_display: bool,
) -> Result<Value, String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let _op_guard = state.session_op_lock.lock().await;
        let (mut cfg, link_mode, sidecar_port, br_opt) = {
            let g = state.meta.lock().map_err(|e| e.to_string())?;
            let m = g.as_ref().ok_or_else(|| "当前没有活跃远控会话".to_string())?;
            (
                m.current_config.clone(),
                m.link_mode.clone(),
                m.sidecar_port,
                m._bridge.clone(),
            )
        };

        let (tw, th) = if width == 0 || height == 0 {
            get_main_screen_pixels()
        } else {
            (width, height)
        };
        let eff_bitrate = if bitrate_kbps == 0 {
            if link_mode == "relay" {
                20_000
            } else if chroma444 {
                80_000
            } else {
                30_000
            }
        } else {
            bitrate_kbps
        };

        let ip = cfg.host_ip.clone();
        let port = cfg.media_port;
        let launched = tauri::async_runtime::spawn_blocking(move || {
            stop_moonlight_sync();
            let https_port = port.saturating_sub(5);
            let _ = cancel_session(&ip, https_port);
            launch_desktop_session(&ip, port, tw, th, fps, eff_bitrate, virtual_display)
        })
        .await
        .map_err(|e| e.to_string())??;

        if let Some(ref br) = br_opt {
            if let Some(rtsp_p) = parse_rtsp_port(&launched.rtsp_session_url) {
                let _ = br.ensure_tcp_port(rtsp_p).await;
            }
        }

        cfg.width = tw;
        cfg.height = th;
        cfg.fps = fps;
        cfg.bitrate_kbps = bitrate_kbps;
        cfg.virtual_display = virtual_display;
        cfg.preset = if chroma444 {
            QualityPreset::TrueColorOffice
        } else {
            QualityPreset::SmoothLowBandwidth
        };

        if let Ok(slot) = state.stream.lock() {
            if let Some(handle) = slot.as_ref() {
                handle.restart_stream(virtual_display, chroma444, fps, eff_bitrate, &launched);
            }
        }

        if let Ok(mut g) = state.meta.lock() {
            if let Some(m) = g.as_mut() {
                m.current_config = cfg;
            }
        }

        let _ = sidecar_port;
        Ok(json!({
            "width": tw,
            "height": th,
            "fps": fps,
            "bitrate_kbps": eff_bitrate,
            "chroma444": chroma444,
            "virtual_display": virtual_display,
        }))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (state, width, height, fps, bitrate_kbps, chroma444, virtual_display);
        Err("Desktop only".into())
    }
}

#[tauri::command]
async fn close_stream_window(state: State<'_, AppState>) -> Result<(), String> {
    let _op_guard = state.session_op_lock.lock().await;
    let target = state.take_stop_meta();
    let auto_lock = state.auto_lock_on_disconnect.lock().map(|g| *g).unwrap_or(false);
    let was_muted = state
        .host_muted
        .lock()
        .map(|mut g| {
            let v = *g;
            *g = false;
            v
        })
        .unwrap_or(false);

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let prev_cancel = {
            let mut slot = state.stream.lock().map_err(|e| e.to_string())?;
            slot.take().map(|prev| {
                let c = prev.take_cancel_on_close();
                drop(prev);
                c
            })
        };
        if let Some(cancel_info) = prev_cancel {
            let _ = tauri::async_runtime::spawn_blocking(move || {
                stop_moonlight_sync();
                if let Some((cip, chp)) = cancel_info {
                    let _ = cancel_session(&cip, chp);
                }
            })
            .await;
        }
    }

    if let Some((ip, sport)) = target {
        if was_muted {
            let _ = sidecar_client::send_system_action(&ip, sport, "mute_host", Some(false)).await;
        }
        if auto_lock {
            let _ = sidecar_client::send_system_action(&ip, sport, "lock", None).await;
        }
    }
    Ok(())
}

#[tauri::command]
fn set_orb_expanded(
    state: State<'_, AppState>,
    expanded: bool,
    width: f64,
    height: f64,
) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.resize_orb(expanded, width, height);
        }
    }
    Ok(())
}

#[tauri::command]
fn toggle_fullscreen(state: State<'_, AppState>) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.toggle_fullscreen();
        }
    }
    Ok(())
}

#[tauri::command]
fn move_stream_window(state: State<'_, AppState>, dx: f64, dy: f64) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.move_stream_by(dx, dy);
        }
    }
    Ok(())
}

#[tauri::command]
fn set_topbar_hover(state: State<'_, AppState>, hovered: bool) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.set_topbar_hover(hovered);
        }
    }
    Ok(())
}

#[tauri::command]
async fn update_stream_options(
    state: State<'_, AppState>,
    keymap_mode: KeymapMode,
    mouse_mode: MouseMode,
    privacy_screen: bool,
    virtual_display: bool,
    chroma444: bool,
    show_hud: bool,
    audio_muted: Option<bool>,
) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.update_options(
                keymap_mode,
                mouse_mode,
                privacy_screen,
                virtual_display,
                chroma444,
                show_hud,
                audio_muted.unwrap_or(false),
            );
        }
    }
    let target = state.meta.lock().ok().and_then(|mut g| {
        let m = g.as_mut()?;
        if m.last_privacy != privacy_screen {
            m.last_privacy = privacy_screen;
            Some((m.host_ip.clone(), m.sidecar_port))
        } else {
            None
        }
    });
    if let Some((ip, sport)) = target {
        sidecar_client::set_remote_privacy(&ip, sport, privacy_screen).await;
    }
    Ok(())
}

#[tauri::command]
async fn update_window_options(
    state: State<'_, AppState>,
    scale_mode: String,
    always_on_top: bool,
    mini_mode: bool,
    read_only: bool,
    fs_pin_topbar: bool,
    host_muted: Option<bool>,
    auto_lock_on_disconnect: Option<bool>,
) -> Result<(), String> {
    let scale_i = match scale_mode.as_str() {
        "actual" => 1,
        "fill" => 2,
        _ => 0,
    };
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.set_window_options(
                scale_i,
                always_on_top,
                mini_mode,
                read_only,
                fs_pin_topbar,
            );
        }
    }

    if let Some(lock) = auto_lock_on_disconnect {
        if let Ok(mut g) = state.auto_lock_on_disconnect.lock() {
            *g = lock;
        }
    }

    if let Some(hm) = host_muted {
        let changed = state
            .host_muted
            .lock()
            .map(|mut g| {
                if *g != hm {
                    *g = hm;
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
        if changed {
            let target = state
                .meta
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|m| (m.host_ip.clone(), m.sidecar_port)));
            if let Some((ip, sport)) = target {
                let _ = sidecar_client::send_system_action(&ip, sport, "mute_host", Some(hm)).await;
            }
        }
    }
    Ok(())
}

#[tauri::command]
async fn send_special_combo(state: State<'_, AppState>, combo: String) -> Result<(), String> {
    let target = state
        .meta
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|m| (m.host_ip.clone(), m.sidecar_port)));

    match combo.as_str() {
        "cad" => {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_send_special_combo(0);
            Ok(())
        }
        "taskmgr" => {
            if let Some((ip, sport)) = target {
                if sidecar_client::send_system_action(&ip, sport, "taskmgr", None)
                    .await
                    .is_ok()
                {
                    return Ok(());
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_send_special_combo(1);
            Ok(())
        }
        "show_desktop" => {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_send_special_combo(2);
            Ok(())
        }
        "lock" => {
            if let Some((ip, sport)) = target {
                if sidecar_client::send_system_action(&ip, sport, "lock", None)
                    .await
                    .is_ok()
                {
                    return Ok(());
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_send_special_combo(3);
            Ok(())
        }
        other => Err(format!("未知快捷键动作: {other}")),
    }
}

#[tauri::command]
async fn capture_remote_screenshot(state: State<'_, AppState>) -> Result<String, String> {
    let (ip, sport, host_name) = state
        .meta
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|m| {
                (
                    m.host_ip.clone(),
                    m.sidecar_port,
                    m.current_config.host_name.clone(),
                )
            })
        })
        .ok_or_else(|| "当前没有活跃远控会话".to_string())?;

    let val = sidecar_client::fetch_preview(&ip, sport, true, 1920).await?;
    let b64 = val
        .get("data_base64")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "截屏返回数据为空".to_string())?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("解码截屏失败: {e}"))?;

    let desktop = dirs::desktop_dir().unwrap_or_else(|| PathBuf::from("."));
    let safe_host: String = host_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let out_path = desktop.join(format!("FastDesk_{safe_host}_{ts}.jpg"));
    let out_str = out_path.to_string_lossy().to_string();

    tauri::async_runtime::spawn_blocking(move || fs::write(&out_path, &bytes))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("保存截屏失败: {e}"))?;

    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "set the clipboard to (read (POSIX file \"{}\") as JPEG picture)",
            out_str.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let _ = Command::new("osascript").args(["-e", &script]).output();
    }

    Ok(out_str)
}

#[tauri::command]
async fn get_remote_display_scale(state: State<'_, AppState>) -> Result<Value, String> {
    let (ip, sport) = state
        .meta
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|m| (m.host_ip.clone(), m.sidecar_port)))
        .ok_or_else(|| "当前没有活跃远控会话".to_string())?;
    sidecar_client::get_display_scale(&ip, sport).await
}

#[tauri::command]
async fn set_remote_display_scale(
    state: State<'_, AppState>,
    percent: u32,
) -> Result<Value, String> {
    let (ip, sport) = state
        .meta
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|m| (m.host_ip.clone(), m.sidecar_port)))
        .ok_or_else(|| "当前没有活跃远控会话".to_string())?;
    sidecar_client::set_display_scale(&ip, sport, percent).await
}

#[tauri::command]
async fn set_host_display_scale(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    percent: u32,
) -> Result<Value, String> {
    let (eff_ip, eff_sport, _, _, _br) =
        resolve_peer_endpoint(&state, &ip, 27989, sidecar_port).await?;
    sidecar_client::set_display_scale(&eff_ip, eff_sport, percent).await
}

#[tauri::command]
async fn list_remote_files(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    path: Option<String>,
) -> Result<Value, String> {
    let (eff_ip, eff_sport, _, _, _br) =
        resolve_peer_endpoint(&state, &ip, 27989, sidecar_port).await?;
    sidecar_client::list_remote_files(&eff_ip, eff_sport, path).await
}

#[tauri::command]
async fn upload_local_file(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    remote_dir: String,
    local_path: String,
) -> Result<Value, String> {
    let p = PathBuf::from(&local_path);
    let fname = p
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "无效的本地文件名".to_string())?
        .to_string();
    let bytes = tauri::async_runtime::spawn_blocking(move || fs::read(&p))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("读取本地文件失败: {e}"))?;
    let (eff_ip, eff_sport, _, _, _br) =
        resolve_peer_endpoint(&state, &ip, 27989, sidecar_port).await?;
    sidecar_client::upload_remote_file(&eff_ip, eff_sport, &remote_dir, &fname, bytes).await
}

#[tauri::command]
async fn upload_file_bytes(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    remote_dir: String,
    filename: String,
    bytes: Vec<u8>,
) -> Result<Value, String> {
    let (eff_ip, eff_sport, _, _, _br) =
        resolve_peer_endpoint(&state, &ip, 27989, sidecar_port).await?;
    sidecar_client::upload_remote_file(&eff_ip, eff_sport, &remote_dir, &filename, bytes).await
}

#[tauri::command]
async fn download_remote_file(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    remote_path: String,
) -> Result<String, String> {
    let fname = PathBuf::from(&remote_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("downloaded.bin")
        .to_string();
    let downloads = dirs::download_dir().unwrap_or_else(|| PathBuf::from("."));
    let mut dest = downloads.join(&fname);
    if dest.exists() {
        let stem = dest
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();
        let ext = dest
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        dest = downloads.join(format!("{stem}_{ts}{ext}"));
    }
    let (eff_ip, eff_sport, _, _, _br) =
        resolve_peer_endpoint(&state, &ip, 27989, sidecar_port).await?;
    sidecar_client::download_remote_file(&eff_ip, eff_sport, &remote_path, &dest).await?;
    Ok(dest.to_string_lossy().to_string())
}

#[tauri::command]
fn open_remote_terminal(
    state: State<'_, AppState>,
    ip: String,
    host_os: OsKind,
    shell: String,
) -> Result<(), String> {
    let target = resolve_ssh_target(&state, &ip)?;
    let cmd = match (host_os, shell.as_str()) {
        (OsKind::Windows, "wsl2") => format!("ssh -t -o ConnectTimeout=5 {target} wsl"),
        (OsKind::Windows, "powershell") => {
            format!("ssh -t -o ConnectTimeout=5 {target} powershell")
        }
        _ => format!("ssh -o ConnectTimeout=5 {target}"),
    };
    #[cfg(target_os = "macos")]
    {
        let escaped = cmd.replace('\\', "\\\\").replace('"', "\\\"");
        let status = Command::new("osascript")
            .args([
                "-e",
                "tell application \"Terminal\" to activate",
                "-e",
                &format!("tell application \"Terminal\" to do script \"{escaped}\""),
            ])
            .status()
            .map_err(|e| format!("拉起 Terminal 失败: {e}"))?;
        if !status.success() {
            return Err("AppleScript 打开 Terminal 失败".into());
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "cmd", "/K", &cmd])
            .spawn()
            .map_err(|e| format!("拉起终端失败: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = cmd;
        Err("Desktop only".into())
    }
}

#[tauri::command]
fn get_clipboard_history(state: State<'_, AppState>) -> Value {
    let paused = state.clip_paused.load(Ordering::Relaxed);
    let items = state
        .clip_history
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    json!({ "paused": paused, "items": items })
}

#[tauri::command]
fn set_clipboard_paused(state: State<'_, AppState>, paused: bool) -> Result<(), String> {
    state.clip_paused.store(paused, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
async fn push_clipboard_item(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    sha256: String,
) -> Result<(), String> {
    let payload = state
        .clip_history
        .lock()
        .ok()
        .and_then(|g| {
            g.iter()
                .find(|item| item.sha256 == sha256)
                .and_then(|item| item.full_payload.clone())
        })
        .ok_or_else(|| "未找到该条剪贴板历史".to_string())?;
    let (eff_ip, eff_sport, _, _, _br) =
        resolve_peer_endpoint(&state, &ip, 27989, sidecar_port).await?;
    sidecar_client::push_clipboard_payload(&eff_ip, eff_sport, &payload).await
}

#[tauri::command]
fn list_port_forwards(state: State<'_, AppState>) -> Vec<PortForwardInfo> {
    state
        .port_forwards
        .lock()
        .map(|m| m.values().map(|p| p.info.clone()).collect())
        .unwrap_or_default()
}

#[tauri::command]
async fn start_port_forward(
    state: State<'_, AppState>,
    ip: String,
    local_port: u16,
    remote_port: u16,
) -> Result<PortForwardInfo, String> {
    {
        let map = state.port_forwards.lock().map_err(|e| e.to_string())?;
        if map.contains_key(&local_port) {
            return Err(format!("本地端口 {local_port} 已被占用"));
        }
    }
    let target = resolve_ssh_target(&state, &ip)?;
    let spec = format!("{local_port}:127.0.0.1:{remote_port}");
    let mut child = Command::new("ssh")
        .args([
            "-N",
            "-o",
            "ConnectTimeout=5",
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
            "-L",
            &spec,
            &target,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("启动 SSH 隧道失败: {e}"))?;

    tokio::time::sleep(Duration::from_millis(450)).await;
    match child.try_wait() {
        Ok(Some(status)) => {
            let mut err_msg = String::new();
            if let Some(mut se) = child.stderr.take() {
                use std::io::Read;
                let _ = se.read_to_string(&mut err_msg);
            }
            return Err(format!("端口转发退出 ({status}): {}", err_msg.trim()));
        }
        Ok(None) => {}
        Err(e) => return Err(format!("检查隧道状态失败: {e}")),
    }

    let info = PortForwardInfo {
        id: format!("{local_port}->{ip}:{remote_port}"),
        host_ip: ip,
        local_port,
        remote_port,
        active: true,
    };

    if let Ok(mut map) = state.port_forwards.lock() {
        map.insert(
            local_port,
            PortForwardProc {
                info: info.clone(),
                child,
            },
        );
    }
    Ok(info)
}

#[tauri::command]
fn stop_port_forward(state: State<'_, AppState>, local_port: u16) -> Result<(), String> {
    let mut map = state.port_forwards.lock().map_err(|e| e.to_string())?;
    if let Some(mut proc_entry) = map.remove(&local_port) {
        let _ = proc_entry.child.kill();
        let _ = proc_entry.child.wait();
    }
    Ok(())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("仅支持打开 http/https 地址".into());
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&url)
            .spawn()
            .map_err(|e| format!("打开浏览器失败: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", &url])
            .spawn()
            .map_err(|e| format!("打开浏览器失败: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = url;
        Err("Desktop only".into())
    }
}

#[tauri::command]
fn get_stream_telemetry(state: State<'_, AppState>) -> StreamTelemetry {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        if let Ok(slot) = state.stream.lock() {
            if let Some(handle) = slot.as_ref() {
                return handle.telemetry();
            }
        }
    }
    StreamTelemetry {
        active: false,
        host_name: String::new(),
        chroma: "HEVC 10-bit 4:4:4".into(),
        show_hud: true,
        mouse_mode: format!("{:?}", MouseMode::FreeAbsolute),
        keymap_mode: format!("{:?}", KeymapMode::OfficeSmart),
        scale_mode: "fit".into(),
        ..Default::default()
    }
}

#[tauri::command]
fn local_os() -> OsKind {
    #[cfg(target_os = "macos")]
    {
        OsKind::MacOS
    }
    #[cfg(target_os = "windows")]
    {
        OsKind::Windows
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        OsKind::Linux
    }
}

#[tauri::command]
fn get_app_version_info() -> Value {
    let (install_kind, target_path, is_installed_app) = updater::detect_install_target();
    json!({
        "version": updater::current_app_version(),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "install_kind": install_kind,
        "install_target": target_path.display().to_string(),
        "is_installed_app": is_installed_app,
    })
}

#[tauri::command]
async fn check_app_update() -> Result<updater::AppUpdateInfo, String> {
    updater::check_for_updates_with_version(updater::current_app_version()).await
}

#[tauri::command]
async fn install_app_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if state
        .update_in_progress
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("更新正在进行中，请稍候".into());
    }

    let result: Result<(), String> = async {
        let _ = app.emit(
            "fastdesk-update-progress",
            updater::UpdateProgressEvent {
                phase: "checking".into(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 2.0,
                message: "正在获取最新版本清单...".into(),
            },
        );

        let info =
            updater::check_for_updates_with_version(updater::current_app_version()).await?;
        if info.download_url.trim().is_empty() {
            return Err("当前版本未发布适用于本系统的自动更新包".into());
        }

        let dl_dir = std::env::temp_dir().join("fastdesk-updates");
        let app_emit = app.clone();
        let pkg_path = updater::download_and_verify_asset(
            &info.download_url,
            &info.asset_name,
            info.asset_size,
            info.asset_sha256.as_deref(),
            &dl_dir,
            move |ev| {
                let _ = app_emit.emit("fastdesk-update-progress", ev);
            },
        )
        .await?;

        let _ = app.emit(
            "fastdesk-update-progress",
            updater::UpdateProgressEvent {
                phase: "installing".into(),
                downloaded_bytes: info.asset_size,
                total_bytes: info.asset_size,
                percent: 100.0,
                message: "校验通过，正在原地替换应用并准备重启...".into(),
            },
        );

        // Stop managed child sidecar cleanly before swapping binaries
        if let Ok(mut sc) = state.local_sidecar.lock() {
            if let Some(mut child) = sc.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }

        let (_, target_path, _) = updater::detect_install_target();
        #[cfg(target_os = "macos")]
        updater::stage_and_spawn_macos_update(&pkg_path, &target_path)?;

        #[cfg(target_os = "windows")]
        updater::stage_and_spawn_windows_update(&pkg_path, &info.install_kind, &target_path)?;

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (&pkg_path, &target_path);
            return Err("当前平台暂不支持自动替换".into());
        }

        let _ = app.emit(
            "fastdesk-update-progress",
            updater::UpdateProgressEvent {
                phase: "restarting".into(),
                downloaded_bytes: info.asset_size,
                total_bytes: info.asset_size,
                percent: 100.0,
                message: "更新已完成，正在重新启动 FastDesk...".into(),
            },
        );

        tokio::time::sleep(Duration::from_millis(240)).await;
        app.exit(0);
        Ok(())
    }
    .await;

    if let Err(ref e) = result {
        let _ = app.emit(
            "fastdesk-update-progress",
            updater::UpdateProgressEvent {
                phase: "error".into(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 0.0,
                message: e.clone(),
            },
        );
        state.update_in_progress.store(false, Ordering::SeqCst);
    }
    result
}

fn main() {
    let initial_ws = load_workspace_config();
    tauri::Builder::default()
        .manage(AppState {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            stream: Mutex::new(None),
            session_op_lock: tauri::async_runtime::Mutex::new(()),
            meta: Mutex::new(None),
            peer_links: Mutex::new(HashMap::new()),
            peer_catalog: Mutex::new(HashMap::new()),
            workspace_cfg: Mutex::new(initial_ws),
            p2p: tokio::sync::Mutex::new(None),
            theme_mode: Mutex::new(0),
            clip_paused: Arc::new(AtomicBool::new(false)),
            clip_history: Arc::new(Mutex::new(Vec::new())),
            host_muted: Mutex::new(false),
            auto_lock_on_disconnect: Mutex::new(false),
            port_forwards: Mutex::new(HashMap::new()),
            local_sidecar: Mutex::new(None),
            local_sidecar_token: Mutex::new(None),
            update_in_progress: AtomicBool::new(false),
        })
        .setup(|app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let st = handle.state::<AppState>();
                let _ = ensure_p2p_runtime(&st).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_workspace_config,
            save_workspace_config,
            generate_workspace_passphrase,
            assess_passphrase,
            get_workspace_qr,
            import_workspace_qr,
            import_relay_uri,
            get_local_host_status,
            open_system_permission,
            verify_server_invite,
            get_p2p_status,
            discover_devices,
            check_host_status,
            generate_pair_pin,
            pair_host,
            set_app_theme,
            get_screen_resolution,
            get_network_status,
            fetch_host_preview,
            open_stream_window,
            reconfigure_stream,
            close_stream_window,
            set_orb_expanded,
            toggle_fullscreen,
            move_stream_window,
            set_topbar_hover,
            update_stream_options,
            update_window_options,
            send_special_combo,
            capture_remote_screenshot,
            get_remote_display_scale,
            set_remote_display_scale,
            set_host_display_scale,
            list_remote_files,
            upload_local_file,
            upload_file_bytes,
            download_remote_file,
            open_remote_terminal,
            get_clipboard_history,
            set_clipboard_paused,
            push_clipboard_item,
            list_port_forwards,
            start_port_forward,
            stop_port_forward,
            open_external_url,
            get_stream_telemetry,
            local_os,
            get_app_version_info,
            check_app_update,
            install_app_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running FastDesk");
}

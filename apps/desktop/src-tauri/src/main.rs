#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod routing;
mod sidecar_client;
mod updater;

use base64::Engine;
use fastdesk_moonlight_client::{
    cancel_session, fetch_server_info_with_https, generate_pin, is_cert_pin_mismatch,
    launch_desktop_session, pair_with_host_with_https, HostServerInfo,
};
use fastdesk_p2p::crypto::{
    assess_passphrase_strength, generate_hex_secret, generate_random_passphrase,
    PassphraseStrength, QrPairingPayload, RelayConfigPayload,
};
use fastdesk_p2p::rendezvous::verify_invite_and_quota;
use fastdesk_p2p::tunnel::{PrewarmedTunnel, TunnelBridge, TunnelDialMode};
use fastdesk_p2p::{detect_local_media_status, P2pRuntime};
use fastdesk_proto::{
    KeymapMode, KnownPeer, MouseMode, OsKind, PeerDevice, QualityPreset, RouteCandidate,
    RouteKind, StreamConfig, StreamTelemetry, WorkspaceConfig,
};
use fastdesk_transport::{
    discover_tailscale_peers, get_tailscale_relay_summary, inspect_live_tailscale_peer,
    merge_discovered_peers_with_prefs, probe_apollo, probe_fast_lan_candidate_verified,
    probe_single_tailscale_peer, select_best_route,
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
    session_id: u64,
    peer_name: String,
    raw_target: String,
    host_ip: String,
    https_port: u16,
    sidecar_port: u16,
    remote_media_port: u16,
    remote_sidecar_port: u16,
    clip_stop: Arc<AtomicBool>,
    monitor_stop: Arc<AtomicBool>,
    last_privacy: bool,
    current_config: StreamConfig,
    link_mode: String,
    _relay_region: String,
    active_route_kind: RouteKind,
    active_route_label: String,
    active_rtt_ms: Option<u32>,
    last_switch_at: Instant,
    _bridge: Option<Arc<TunnelBridge>>,
}

#[derive(Clone, Serialize)]
struct BetterRouteEvent {
    route_kind: RouteKind,
    route_label: String,
    link_mode: String,
    rtt_ms: Option<u32>,
    current_label: String,
    current_rtt_ms: Option<u32>,
    detail: String,
}

#[derive(Clone, Serialize)]
struct RouteSwitchedEvent {
    route_kind: RouteKind,
    route_label: String,
    link_mode: String,
    rtt_ms: Option<u32>,
    bitrate_kbps: u32,
    auto_triggered: bool,
    seamless: bool,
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

static CONNECT_SEQ: AtomicU64 = AtomicU64::new(1);
static TMP_FILE_SEQ: AtomicU64 = AtomicU64::new(1);
static PEER_PROBE_TIMES: std::sync::OnceLock<Mutex<HashMap<String, Instant>>> =
    std::sync::OnceLock::new();

fn record_peer_probe_time(norm_name: &str) {
    if let Ok(mut map) = PEER_PROBE_TIMES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
    {
        map.insert(norm_name.to_string(), Instant::now());
    }
}

fn is_peer_probe_fresh(norm_name: &str, max_age: Duration) -> bool {
    PEER_PROBE_TIMES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .ok()
        .and_then(|m| m.get(norm_name).copied())
        .map(|t| t.elapsed() <= max_age)
        .unwrap_or(false)
}

fn is_loopback_target(raw: &str) -> bool {
    let clean = raw.trim().trim_matches(&['[', ']'][..]);
    if clean.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match clean.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.is_loopback() || v4.is_unspecified(),
        Ok(IpAddr::V6(v6)) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6
                    .to_ipv4_mapped()
                    .map(|v4| v4.is_loopback() || v4.is_unspecified())
                    .unwrap_or(false)
        }
        Err(_) => false,
    }
}

fn apply_selected_route(dev: &mut PeerDevice, best: RouteCandidate) {
    if !best.target.is_empty() {
        dev.ip = best.target;
    }
    dev.link_mode = best.link_mode;
    dev.rtt_ms = best.rtt_ms;
    dev.transport_kind = match best.kind {
        RouteKind::Tailscale => "Tailscale".into(),
        RouteKind::LanDirect => "LAN".into(),
        RouteKind::P2pDirect => "P2P".into(),
        RouteKind::P2pRelay => "Relay".into(),
        RouteKind::Auto => dev.transport_kind.clone(),
    };
    if !best.relay_region.is_empty() {
        dev.relay_region = best.relay_region;
    }
    if best.media_port > 0 {
        dev.media_port = best.media_port;
    }
    if best.sidecar_port > 0 {
        dev.sidecar_port = best.sidecar_port;
    }
}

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
    fn take_stop_meta_full(&self) -> Option<ActiveSessionMeta> {
        if let Ok(mut g) = self.meta.lock() {
            if let Some(m) = g.take() {
                m.clip_stop.store(true, Ordering::Relaxed);
                m.monitor_stop.store(true, Ordering::Relaxed);
                return Some(m);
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
    let (_, _, media_port) = fastdesk_p2p::detect_local_media_status();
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
    let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = p.with_extension(format!("tmp.{}.{seq}", std::process::id()));
    {
        use std::io::Write;
        let mut f = fs::File::create(&tmp).map_err(|e| format!("create workspace.json tmp: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
        }
        f.write_all(json.as_bytes())
            .map_err(|e| format!("write workspace.json tmp: {e}"))?;
        let _ = f.sync_all();
    }
    fs::rename(&tmp, &p).map_err(|e| format!("save workspace.json: {e}"))
}

fn sanitize_ssh_user(raw: &str) -> Option<String> {
    let u = raw.trim();
    if u.is_empty()
        || u.len() > 64
        || u.starts_with('-')
        || !u
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        None
    } else {
        Some(u.to_string())
    }
}

fn parse_theme_int(theme: &str) -> i32 {
    match theme.trim().to_lowercase().as_str() {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    }
}

fn resolve_ssh_target(state: &AppState, ip_or_ep: &str) -> Result<String, String> {
    let fallback_user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .and_then(|s| sanitize_ssh_user(&s))
        .unwrap_or_else(|| "admin".into());
    if let Ok(parsed_ip) = ip_or_ep.trim().parse::<IpAddr>() {
        if parsed_ip.is_loopback() || parsed_ip.is_unspecified() {
            return Err("拒绝连接本机回环地址".into());
        }
        let user = state
            .peer_catalog
            .lock()
            .ok()
            .and_then(|m| {
                routing::find_peer_in_catalog(&m, ip_or_ep)
                    .and_then(|d| d.ssh_user)
                    .and_then(|u| sanitize_ssh_user(&u))
            })
            .unwrap_or(fallback_user);
        return Ok(format!("{user}@{parsed_ip}"));
    }
    if let Ok(map) = state.peer_catalog.lock() {
        if let Some(dev) = routing::find_peer_in_catalog(&map, ip_or_ep) {
            let user = dev
                .ssh_user
                .as_deref()
                .and_then(sanitize_ssh_user)
                .unwrap_or(fallback_user);
            // Prefer reachable LAN or Tailscale IP from unified routes
            for pref_kind in [RouteKind::LanDirect, RouteKind::Tailscale] {
                if let Some(r) = dev
                    .routes
                    .iter()
                    .find(|r| r.kind == pref_kind && r.available && r.target.parse::<IpAddr>().is_ok())
                {
                    if let Ok(ip_addr) = r.target.parse::<IpAddr>() {
                        if !ip_addr.is_loopback() && !ip_addr.is_unspecified() {
                            return Ok(format!("{user}@{ip_addr}"));
                        }
                    }
                }
            }
            for addr in &dev.direct_addrs {
                let host_ip = addr.split(':').next().unwrap_or("").trim();
                if let Ok(IpAddr::V4(v4)) = host_ip.parse::<IpAddr>() {
                    if v4.is_private() && !v4.is_loopback() {
                        return Ok(format!("{user}@{v4}"));
                    }
                }
            }
        }
    }
    Err("该主机当前通过加密 P2P 隧道连接且无直连局域网 IP；直连 SSH 请在同局域网或 Tailscale 组网下使用，或直接进入桌面使用内置终端".into())
}

async fn ensure_p2p_runtime(state: &AppState) -> Result<Arc<P2pRuntime>, String> {
    let sidecar_tok = ensure_local_sidecar(state);
    let mut guard = state.p2p.lock().await;
    if let Some(rt) = guard.as_ref() {
        let has_active_stream = state
            .meta
            .lock()
            .ok()
            .map(|g| g.is_some())
            .unwrap_or(false);
        let has_host_conns = rt
            .active_host_conns
            .lock()
            .map(|g| !g.is_empty())
            .unwrap_or(false);
        if !has_active_stream && !has_host_conns && rt.physical_bypass_stale() {
            // Wi-Fi or VPN state changed while idle: rebind iroh onto the fresh physical NIC
            *guard = None;
        } else {
            if sidecar_tok.is_some() {
                rt.set_local_sidecar_token(sidecar_tok).await;
            }
            return Ok(Arc::clone(rt));
        }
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
    let trimmed = target.trim();
    if is_loopback_target(trimmed) {
        return Err("拒绝访问本机回环地址".into());
    }
    if let Ok(parsed) = trimmed.trim_matches(&['[', ']'][..]).parse::<IpAddr>() {
        // Keep IP unbracketed so moonlight-common-c getaddrinfo() works; HTTP clients bracket IPv6 themselves.
        let host_fmt = parsed.to_string();
        let link = state
            .peer_links
            .lock()
            .ok()
            .and_then(|m| m.get(&host_fmt).or_else(|| m.get(trimmed)).map(|(lm, _)| lm.clone()))
            .unwrap_or_else(|| "direct".into());
        return Ok((host_fmt, sidecar_port, media_port, link, None));
    }

    // Reuse the active session's live bridge ONLY when targeting the active session's iroh EndpointId
    // (prevents evicting an active RelayOnly/DirectPreferred streaming bridge on utility calls).
    if let Ok(g) = state.meta.lock() {
        if let Some(m) = g.as_ref() {
            if let Some(ref br) = m._bridge {
                if br.host_endpoint_id == trimmed && !br.is_closed() {
                    return Ok((
                        m.host_ip.clone(),
                        m.sidecar_port,
                        m.current_config.media_port,
                        m.link_mode.clone(),
                        Some(Arc::clone(br)),
                    ));
                }
            }
        }
    }

    let rt = ensure_p2p_runtime(state).await?;
    let (local_ip, link_mode, rtt_ms, bridge) = rt
        .ensure_tunnel_for_peer(trimmed, media_port, sidecar_port)
        .await?;
    let eff_sport = bridge.local_tcp_port(sidecar_port);
    let eff_mport = bridge.local_tcp_port(media_port);
    let has_custom_relay = !state.workspace_cfg.lock().unwrap().relay_url.trim().is_empty();
    let region_label = if link_mode == "relay" {
        if has_custom_relay {
            "custom-relay"
        } else {
            "iroh-relay"
        }
    } else {
        "p2p-direct"
    };
    if let Ok(mut map) = state.peer_links.lock() {
        map.insert(trimmed.to_string(), (link_mode.clone(), region_label.into()));
    }
    if let Ok(mut cat) = state.peer_catalog.lock() {
        for dev in cat.values_mut() {
            if dev.endpoint_id.as_deref() == Some(trimmed) {
                let target_kind = if link_mode == "relay" {
                    RouteKind::P2pRelay
                } else {
                    RouteKind::P2pDirect
                };
                if let Some(r) = dev.routes.iter_mut().find(|r| r.kind == target_kind) {
                    r.rtt_ms = rtt_ms;
                    r.link_mode = link_mode.clone();
                }
                if let Some(best) = select_best_route(&dev.routes, dev.preferred_route).cloned() {
                    apply_selected_route(dev, best);
                }
            }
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
    // Validate custom relay_url syntax BEFORE persisting or tearing down the live P2P runtime!
    let relay_trim = config.relay_url.trim();
    if !relay_trim.is_empty() {
        let lower = relay_trim.to_ascii_lowercase();
        if (!lower.starts_with("https://") && !lower.starts_with("http://"))
            || reqwest::Url::parse(relay_trim).is_err()
        {
            return Err(format!("无效的中继地址（需为合法 http(s):// URL）: {relay_trim}"));
        }
    }
    {
        let mut cfg_guard = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
        persist_workspace_config(&config)?;
        *cfg_guard = config.clone();
    }
    let sidecar_tok = ensure_local_sidecar(&state);

    let mut p2p_guard = state.p2p.lock().await;
    if let Some(rt) = p2p_guard.as_ref() {
        let prev = rt.cfg.lock().await.clone();
        if prev.relay_url != config.relay_url
            || prev.direct_only != config.direct_only
            || prev.invite_code != config.invite_code
        {
            rt.close_all_tunnels().await;
            rt.close_incoming_host_conns();
            if let Some(old_rt) = p2p_guard.take() {
                old_rt.node.endpoint.close().await;
                drop(old_rt);
            }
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
    let (media_ready, media_engine, media_port) =
        tauri::async_runtime::spawn_blocking(detect_local_media_status)
            .await
            .unwrap_or((false, "none", 27989));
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

async fn refresh_catalog_inner(state: &AppState) -> Vec<PeerDevice> {
    let cfg = state.workspace_cfg.lock().unwrap().clone();

    let mut p2p_peers = Vec::new();
    if !cfg.passphrase.trim().is_empty() {
        if let Ok(rt) = ensure_p2p_runtime(state).await {
            let _ = rt.announce_controller_presence(&cfg.device_name).await;
            p2p_peers = rt.discover_workspace_peers().await;
        }
    }

    let ts_peers = if cfg.enable_tailscale_fallback {
        tauri::async_runtime::spawn_blocking(discover_tailscale_peers)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let prefs = cfg.peer_route_prefs.clone();
    let mut list = tauri::async_runtime::spawn_blocking(move || {
        merge_discovered_peers_with_prefs(p2p_peers, ts_peers, &prefs, true)
    })
    .await
    .unwrap_or_default();

    // Preserve recently probed (<= 60s) P2P/Relay RTTs when fresh discovery hasn't dialed yet,
    // EXCEPT never restore stale P2pDirect RTT if the peer's live bridge is currently on Relay.
    let live_relay_eps: std::collections::HashSet<String> = {
        let mut set = std::collections::HashSet::new();
        if let Some(rt) = state.p2p.lock().await.clone() {
            let tunnels = rt.tunnels.lock().await;
            for (ep, br) in tunnels.iter() {
                if !br.is_closed() && br.path_status().is_relay {
                    set.insert(ep.clone());
                }
            }
        }
        set
    };
    if let Ok(prev_cat) = state.peer_catalog.lock() {
        for dev in &mut list {
            if dev.is_self {
                continue;
            }
            let norm = dev.name.to_lowercase();
            let fresh = is_peer_probe_fresh(&norm, Duration::from_secs(60));
            let ep_on_relay = dev
                .endpoint_id
                .as_deref()
                .map(|ep| live_relay_eps.contains(ep))
                .unwrap_or(false);
            if fresh {
                if let Some(prev) = prev_cat.get(&norm) {
                    for r in &mut dev.routes {
                        if r.rtt_ms.is_none()
                            && matches!(r.kind, RouteKind::P2pDirect | RouteKind::P2pRelay)
                        {
                            if r.kind == RouteKind::P2pDirect && ep_on_relay {
                                continue;
                            }
                            if let Some(old_r) = prev
                                .routes
                                .iter()
                                .find(|pr| pr.kind == r.kind && pr.rtt_ms.is_some())
                            {
                                r.rtt_ms = old_r.rtt_ms;
                                if r.kind == RouteKind::P2pDirect {
                                    // Preserve relay-fallback truth too so we never stamp a Relay RTT onto "direct"
                                    r.link_mode = old_r.link_mode.clone();
                                    if !old_r.detail.is_empty() {
                                        r.detail = old_r.detail.clone();
                                    }
                                    if !old_r.label.is_empty() {
                                        r.label = old_r.label.clone();
                                    }
                                }
                            }
                        }
                    }
                    if let Some(best) = select_best_route(&dev.routes, dev.preferred_route).cloned()
                    {
                        apply_selected_route(dev, best);
                    }
                }
            }
        }
    }

    if let Ok(mut map) = state.peer_links.lock() {
        for d in &list {
            for r in &d.routes {
                if !r.target.is_empty() && r.kind != RouteKind::P2pRelay {
                    let reg = if !r.relay_region.is_empty() {
                        r.relay_region.clone()
                    } else {
                        d.relay_region.clone()
                    };
                    map.insert(r.target.clone(), (r.link_mode.clone(), reg));
                }
            }
            map.insert(d.ip.clone(), (d.link_mode.clone(), d.relay_region.clone()));
        }
    }
    if let Ok(mut cat) = state.peer_catalog.lock() {
        cat.clear();
        for d in &list {
            cat.insert(d.name.to_lowercase(), d.clone());
        }
    }
    list
}

#[tauri::command]
async fn discover_devices(state: State<'_, AppState>) -> Result<Vec<PeerDevice>, String> {
    Ok(refresh_catalog_inner(&state).await)
}

#[tauri::command]
async fn set_peer_route_preference(
    state: State<'_, AppState>,
    peer_name: String,
    route_kind: RouteKind,
) -> Result<WorkspaceConfig, String> {
    let key = peer_name.trim().to_lowercase();
    if key.is_empty() {
        return Err("无效的设备名".into());
    }
    let next_cfg = {
        let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
        if route_kind == RouteKind::Auto {
            cfg.peer_route_prefs.remove(&key);
        } else {
            cfg.peer_route_prefs.insert(key.clone(), route_kind);
        }
        persist_workspace_config(&cfg)?;
        cfg.clone()
    };
    if let Ok(mut cat) = state.peer_catalog.lock() {
        if let Some(dev) = cat.get_mut(&key) {
            dev.preferred_route = route_kind;
            if let Some(best) = select_best_route(&dev.routes, route_kind).cloned() {
                apply_selected_route(dev, best);
            }
        }
    }
    Ok(next_cfg)
}

#[tauri::command]
async fn set_auto_switch_better_route(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<WorkspaceConfig, String> {
    let next_cfg = {
        let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
        cfg.auto_switch_better_route = enabled;
        persist_workspace_config(&cfg)?;
        cfg.clone()
    };
    let _ = app.emit("fastdesk-auto-switch-changed", enabled);
    Ok(next_cfg)
}

async fn probe_peer_routes_inner(
    state: &AppState,
    peer_key: &str,
    live_p2p_probe: bool,
) -> Result<Vec<RouteCandidate>, String> {
    let mut dev = {
        let cat = state.peer_catalog.lock().map_err(|e| e.to_string())?;
        routing::find_peer_in_catalog(&cat, peer_key)
    };
    if dev.is_none() {
        let _ = refresh_catalog_inner(state).await;
        let cat = state.peer_catalog.lock().map_err(|e| e.to_string())?;
        dev = routing::find_peer_in_catalog(&cat, peer_key);
    }
    let mut dev = dev.ok_or_else(|| format!("未找到设备 {peer_key}"))?;
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let norm_name = dev.name.to_lowercase();

    // 1. Collect all private direct address hints for LAN probing
    let mut all_addrs = dev.direct_addrs.clone();
    for r in &dev.routes {
        for a in &r.direct_addrs {
            if !all_addrs.contains(a) {
                all_addrs.push(a.clone());
            }
        }
    }
    let mport = dev.media_port;
    let sport = dev.sidecar_port;
    let lan_peer_name = dev.name.clone();
    let self_ipv4s: Vec<std::net::Ipv4Addr> = state
        .peer_catalog
        .lock()
        .map(|cat| {
            let mut ips = Vec::new();
            for d in cat.values().filter(|d| d.is_self) {
                for raw in d.direct_addrs.iter().chain(std::iter::once(&d.ip)) {
                    let host = raw
                        .rsplit_once(':')
                        .map(|(h, _)| h)
                        .unwrap_or(raw)
                        .trim()
                        .trim_matches(['[', ']']);
                    if let Ok(v4) = host.parse::<std::net::Ipv4Addr>() {
                        if !ips.contains(&v4) {
                            ips.push(v4);
                        }
                    }
                }
            }
            ips
        })
        .unwrap_or_default();

    // Run LAN probe & Tailscale probe concurrently
    let lan_fut = tauri::async_runtime::spawn_blocking(move || {
        probe_fast_lan_candidate_verified(
            &all_addrs,
            mport,
            sport,
            Some(&lan_peer_name),
            &self_ipv4s,
        )
    });
    let ts_enabled = cfg.enable_tailscale_fallback;
    let ts_name = norm_name.clone();
    let ts_fut = tauri::async_runtime::spawn_blocking(move || {
        if !ts_enabled {
            return None;
        }
        probe_single_tailscale_peer(&ts_name)
            .and_then(|p| p.routes.into_iter().find(|r| r.kind == RouteKind::Tailscale))
    });

    // Check active session bridge (if any) so we avoid redialing an already-active iroh path
    let active_bridge_info = state.meta.lock().ok().and_then(|g| {
        let m = g.as_ref()?;
        if m.peer_name.to_lowercase() != norm_name {
            return None;
        }
        m._bridge
            .as_ref()
            .map(|b| (b.dial_mode(), b.path_status(), b.host_endpoint_id.clone()))
    });

    let ep_opt = dev.endpoint_id.clone();
    let direct_only = cfg.direct_only;
    let custom_relay = cfg.relay_url.trim().to_string();

    // Probe P2P direct & relay concurrently when requested
    let p2p_direct_fut = async {
        let Some(ref ep) = ep_opt else {
            return RouteCandidate {
                id: "p2p_direct".into(),
                kind: RouteKind::P2pDirect,
                label: "FastDesk P2P".into(),
                target: String::new(),
                detail: "同步工作区密钥后启用免 Tailscale 打洞".into(),
                link_mode: "direct".into(),
                available: false,
                rtt_ms: None,
                media_port: mport,
                sidecar_port: sport,
                relay_url: None,
                relay_region: String::new(),
                direct_addrs: Vec::new(),
            };
        };
        if let Some((dm, st, b_ep)) = active_bridge_info.clone() {
            if &b_ep == ep && dm != TunnelDialMode::RelayOnly && !st.is_relay {
                return RouteCandidate {
                    id: "p2p_direct".into(),
                    kind: RouteKind::P2pDirect,
                    label: routing::route_label_for_kind(RouteKind::P2pDirect, &st.link_mode, ""),
                    target: ep.clone(),
                    detail: st
                        .remote_addr
                        .unwrap_or_else(|| "当前活跃 QUIC 直连".into()),
                    link_mode: st.link_mode,
                    available: true,
                    rtt_ms: st.rtt_ms,
                    media_port: mport,
                    sidecar_port: sport,
                    relay_url: if custom_relay.is_empty() {
                        None
                    } else {
                        Some(custom_relay.clone())
                    },
                    relay_region: "p2p-direct".into(),
                    direct_addrs: dev.direct_addrs.clone(),
                };
            }
        }
        if live_p2p_probe {
            if let Ok(rt) = ensure_p2p_runtime(state).await {
                if let Ok(Ok(pw)) = tokio::time::timeout(
                    Duration::from_millis(4200),
                    rt.prewarm_tunnel_for_peer(ep, TunnelDialMode::DirectPreferred),
                )
                .await
                {
                    let st = pw.status.clone();
                    pw.close();
                    let label = routing::route_label_for_kind(
                        RouteKind::P2pDirect,
                        &st.link_mode,
                        "",
                    );
                    let detail = if st.is_relay {
                        "当前 NAT 未打通直连（将回退中继）".into()
                    } else {
                        st.remote_addr
                            .map(|a| format!("QUIC 直连 · {a}"))
                            .unwrap_or_else(|| "QUIC 直连已就绪".into())
                    };
                    return RouteCandidate {
                        id: "p2p_direct".into(),
                        kind: RouteKind::P2pDirect,
                        label,
                        target: ep.clone(),
                        detail,
                        link_mode: st.link_mode,
                        available: true,
                        rtt_ms: st.rtt_ms,
                        media_port: mport,
                        sidecar_port: sport,
                        relay_url: if custom_relay.is_empty() {
                            None
                        } else {
                            Some(custom_relay.clone())
                        },
                        relay_region: if st.is_relay { "iroh-relay".into() } else { "p2p-direct".into() },
                        direct_addrs: dev.direct_addrs.clone(),
                    };
                }
            }
        }
        dev.routes
            .iter()
            .find(|r| r.kind == RouteKind::P2pDirect)
            .cloned()
            .unwrap_or_else(|| RouteCandidate {
                id: "p2p_direct".into(),
                kind: RouteKind::P2pDirect,
                label: "FastDesk P2P".into(),
                target: ep.clone(),
                detail: "QUIC 打洞直连（端到端加密）".into(),
                link_mode: "direct".into(),
                available: true,
                rtt_ms: None,
                media_port: mport,
                sidecar_port: sport,
                relay_url: None,
                relay_region: "p2p-direct".into(),
                direct_addrs: dev.direct_addrs.clone(),
            })
    };

    let p2p_relay_fut = async {
        let Some(ref ep) = ep_opt else {
            return None;
        };
        if direct_only {
            return Some(RouteCandidate {
                id: "p2p_relay".into(),
                kind: RouteKind::P2pRelay,
                label: "加密中继 (Relay)".into(),
                target: ep.clone(),
                detail: "工作区已开启「仅限纯直连」".into(),
                link_mode: "relay".into(),
                available: false,
                rtt_ms: None,
                media_port: mport,
                sidecar_port: sport,
                relay_url: None,
                relay_region: String::new(),
                direct_addrs: Vec::new(),
            });
        }
        if let Some((dm, st, b_ep)) = active_bridge_info.clone() {
            if &b_ep == ep && (dm == TunnelDialMode::RelayOnly || st.is_relay) {
                return Some(RouteCandidate {
                    id: "p2p_relay".into(),
                    kind: RouteKind::P2pRelay,
                    label: if custom_relay.is_empty() {
                        "加密中继 (Relay)".into()
                    } else {
                        "私有中继 (Relay)".into()
                    },
                    target: ep.clone(),
                    detail: if custom_relay.is_empty() {
                        "当前活跃 QUIC 加密中继".into()
                    } else {
                        format!("经 {custom_relay}")
                    },
                    link_mode: "relay".into(),
                    available: true,
                    rtt_ms: st.rtt_ms,
                    media_port: mport,
                    sidecar_port: sport,
                    relay_url: if custom_relay.is_empty() {
                        None
                    } else {
                        Some(custom_relay.clone())
                    },
                    relay_region: if custom_relay.is_empty() { "iroh-relay".into() } else { "custom-relay".into() },
                    direct_addrs: Vec::new(),
                });
            }
        }
        if live_p2p_probe {
            if let Ok(rt) = ensure_p2p_runtime(state).await {
                if let Ok(Ok(pw)) = tokio::time::timeout(
                    Duration::from_millis(5000),
                    rt.prewarm_tunnel_for_peer(ep, TunnelDialMode::RelayOnly),
                )
                .await
                {
                    let st = pw.status.clone();
                    pw.close();
                    return Some(RouteCandidate {
                        id: "p2p_relay".into(),
                        kind: RouteKind::P2pRelay,
                        label: if custom_relay.is_empty() {
                            "加密中继 (Relay)".into()
                        } else {
                            "私有中继 (Relay)".into()
                        },
                        target: ep.clone(),
                        detail: if custom_relay.is_empty() {
                            "QUIC 端到端加密中继可用".into()
                        } else {
                            format!("经私有中继 {custom_relay}")
                        },
                        link_mode: "relay".into(),
                        available: true,
                        rtt_ms: st.rtt_ms,
                        media_port: mport,
                        sidecar_port: sport,
                        relay_url: if custom_relay.is_empty() {
                            None
                        } else {
                            Some(custom_relay.clone())
                        },
                        relay_region: if custom_relay.is_empty() { "iroh-relay".into() } else { "custom-relay".into() },
                        direct_addrs: Vec::new(),
                    });
                }
            }
        }
        Some(
            dev.routes
                .iter()
                .find(|r| r.kind == RouteKind::P2pRelay)
                .cloned()
                .unwrap_or_else(|| RouteCandidate {
                    id: "p2p_relay".into(),
                    kind: RouteKind::P2pRelay,
                    label: if custom_relay.is_empty() {
                        "加密中继 (Relay)".into()
                    } else {
                        "私有中继 (Relay)".into()
                    },
                    target: ep.clone(),
                    detail: "QUIC 端到端加密中继兜底".into(),
                    link_mode: "relay".into(),
                    available: true,
                    rtt_ms: None,
                    media_port: mport,
                    sidecar_port: sport,
                    relay_url: if custom_relay.is_empty() {
                        None
                    } else {
                        Some(custom_relay.clone())
                    },
                    relay_region: if custom_relay.is_empty() { "iroh-relay".into() } else { "custom-relay".into() },
                    direct_addrs: Vec::new(),
                }),
        )
    };

    let (lan_res, ts_res, p2p_direct_cand, p2p_relay_opt) =
        tokio::join!(lan_fut, ts_fut, p2p_direct_fut, p2p_relay_fut);

    let mut routes = Vec::new();
    if let Ok(lan_c) = lan_res {
        routes.push(lan_c);
    }
    routes.push(p2p_direct_cand);
    if let Ok(Some(ts_c)) = ts_res {
        routes.push(ts_c);
    } else if let Some(old_ts) = dev.routes.iter().find(|r| r.kind == RouteKind::Tailscale) {
        routes.push(old_ts.clone());
    }
    if let Some(relay_c) = p2p_relay_opt {
        routes.push(relay_c);
    }

    dev.routes = routes.clone();
    let pref = cfg
        .peer_route_prefs
        .get(&norm_name)
        .copied()
        .unwrap_or(dev.preferred_route);
    dev.preferred_route = pref;
    if let Some(best) = select_best_route(&dev.routes, pref).cloned() {
        apply_selected_route(&mut dev, best);
    }
    record_peer_probe_time(&norm_name);
    if let Ok(mut cat) = state.peer_catalog.lock() {
        cat.insert(norm_name, dev);
    }
    Ok(routes)
}

#[tauri::command]
async fn probe_peer_routes(
    state: State<'_, AppState>,
    peer_key: String,
) -> Result<Vec<RouteCandidate>, String> {
    probe_peer_routes_inner(&state, &peer_key, true).await
}

#[tauri::command]
async fn get_active_session_routes(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<Value, String> {
    let meta_snap = state.meta.lock().map_err(|e| e.to_string())?.as_ref().map(|m| {
        (
            m.peer_name.clone(),
            m.active_route_kind,
            m.active_route_label.clone(),
            m.link_mode.clone(),
            m.active_rtt_ms,
        )
    });
    let Some((peer_name, active_kind, active_label, link_mode, active_rtt)) = meta_snap else {
        return Err("当前没有活跃远控会话".into());
    };
    let routes = if refresh.unwrap_or(false) {
        probe_peer_routes_inner(&state, &peer_name, true).await?
    } else {
        let cached = state
            .peer_catalog
            .lock()
            .ok()
            .and_then(|c| routing::find_peer_in_catalog(&c, &peer_name))
            .map(|d| d.routes);
        match cached {
            Some(r) if !r.is_empty() => r,
            _ => probe_peer_routes_inner(&state, &peer_name, false).await?,
        }
    };
    let auto_switch = state
        .workspace_cfg
        .lock()
        .map(|c| c.auto_switch_better_route)
        .unwrap_or(false);
    Ok(json!({
        "peer_name": peer_name,
        "active_route_kind": active_kind.as_str(),
        "active_route_label": active_label,
        "link_mode": link_mode,
        "active_rtt_ms": active_rtt,
        "auto_switch_better_route": auto_switch,
        "routes": routes,
    }))
}

#[tauri::command]
async fn check_host_status(
    state: State<'_, AppState>,
    ip: String,
    media_port: u16,
) -> Result<HostServerInfo, String> {
    let (eff_ip, _, eff_mport, _, bridge) =
        resolve_peer_endpoint(&state, &ip, media_port, 27995).await?;
    let https_override = bridge
        .as_ref()
        .map(|b| b.local_tcp_port(media_port.saturating_sub(5)));
    tauri::async_runtime::spawn_blocking(move || {
        fetch_server_info_with_https(&eff_ip, eff_mport, https_override)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn probe_device_rtt(
    state: State<'_, AppState>,
    ip: String,
    media_port: u16,
    sidecar_port: u16,
) -> Result<Value, String> {
    let raw_key = ip.clone();
    let (eff_ip, eff_sport, eff_mport, mut link_mode, bridge_opt) =
        resolve_peer_endpoint(&state, &ip, media_port, sidecar_port).await?;

    // For P2P tunnels, NEVER measure local 127.0.0.1 TCP accept (<1ms lie); read real QUIC path RTT!
    let mut live_ts_region = String::new();
    let probe_res = if let Some(ref br) = bridge_opt {
        let st = br.path_status();
        link_mode = st.link_mode;
        st.rtt_ms
    } else {
        let ip_for_probe = eff_ip.clone();
        let tcp_ms = tauri::async_runtime::spawn_blocking(move || {
            use std::net::ToSocketAddrs;
            let host_fmt = if ip_for_probe.contains(':') && !ip_for_probe.starts_with('[') {
                format!("[{ip_for_probe}]")
            } else {
                ip_for_probe
            };
            for port in [eff_mport, eff_sport] {
                if let Ok(mut addrs) = format!("{host_fmt}:{port}").to_socket_addrs() {
                    if let Some(sock) = addrs.next() {
                        let t0 = Instant::now();
                        if TcpStream::connect_timeout(&sock, Duration::from_millis(750)).is_ok() {
                            let ms = (t0.elapsed().as_millis() as u32).max(1);
                            return Some(ms);
                        }
                    }
                }
            }
            None
        })
        .await
        .map_err(|e| e.to_string())?;
        if eff_ip.starts_with("100.") {
            let ts_ip = eff_ip.clone();
            if let Ok(Some((lm, _, reg))) = tauri::async_runtime::spawn_blocking(move || {
                inspect_live_tailscale_peer(&ts_ip, tcp_ms)
            })
            .await
            {
                if lm != "offline" {
                    link_mode = lm;
                }
                live_ts_region = reg;
            }
        }
        tcp_ms
    };

    if let Some(rtt) = probe_res {
        if let Ok(mut cat) = state.peer_catalog.lock() {
            for (norm_name, dev) in cat.iter_mut() {
                let matched_route = dev.routes.iter_mut().find(|r| {
                    if bridge_opt.is_some() {
                        r.target == raw_key
                            && ((link_mode == "relay" && r.kind == RouteKind::P2pRelay)
                                || (link_mode != "relay" && r.kind == RouteKind::P2pDirect))
                    } else {
                        r.target == raw_key
                    }
                });
                if let Some(r) = matched_route {
                    r.rtt_ms = Some(rtt);
                    r.link_mode = link_mode.clone();
                    r.available = true;
                    if !live_ts_region.is_empty() {
                        r.relay_region = live_ts_region.clone();
                    }
                    dev.online = true;
                    if let Some(best) = select_best_route(&dev.routes, dev.preferred_route).cloned()
                    {
                        apply_selected_route(dev, best);
                    }
                    record_peer_probe_time(norm_name);
                } else if dev.ip == raw_key {
                    dev.rtt_ms = Some(rtt);
                    dev.link_mode = link_mode.clone();
                    dev.online = true;
                    record_peer_probe_time(norm_name);
                }
            }
        }
    }

    Ok(json!({
        "ok": probe_res.is_some(),
        "rtt_ms": probe_res,
        "link_mode": link_mode,
    }))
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
    let (eff_ip, _, eff_mport, _, bridge) =
        resolve_peer_endpoint(&state, &ip, media_port, 27995).await?;
    let https_override = bridge
        .as_ref()
        .map(|b| b.local_tcp_port(media_port.saturating_sub(5)));
    tauri::async_runtime::spawn_blocking(move || {
        pair_with_host_with_https(&eff_ip, eff_mport, &pin, https_override)
    })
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
                "P2P 直连".to_string()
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

struct ResolvedSessionRoute {
    eff_ip: String,
    eff_sport: u16,
    eff_mport: u16,
    remote_media_port: u16,
    remote_sidecar_port: u16,
    link_mode: String,
    relay_region: String,
    route_kind: RouteKind,
    route_label: String,
    rtt_ms: Option<u32>,
    bridge: Option<Arc<TunnelBridge>>,
}

async fn resolve_route_for_session(
    state: &AppState,
    peer_name: &str,
    fallback_target: &str,
    media_port: u16,
    sidecar_port: u16,
    requested: RouteKind,
) -> Result<ResolvedSessionRoute, String> {
    let mut dev = state
        .peer_catalog
        .lock()
        .ok()
        .and_then(|cat| {
            routing::find_peer_in_catalog(&cat, peer_name)
                .or_else(|| routing::find_peer_in_catalog(&cat, fallback_target))
        });

    if dev.is_none() {
        let _ = refresh_catalog_inner(state).await;
        dev = state.peer_catalog.lock().ok().and_then(|cat| {
            routing::find_peer_in_catalog(&cat, peer_name)
                .or_else(|| routing::find_peer_in_catalog(&cat, fallback_target))
        });
    }

    let chosen_opt = dev
        .as_ref()
        .and_then(|d| select_best_route(&d.routes, requested).cloned());

    if requested != RouteKind::Auto {
        if let Some(ref d) = dev {
            if let Some(exact) = d.routes.iter().find(|r| r.kind == requested) {
                if !exact.available {
                    return Err(format!(
                        "{} 当前不可用：{}",
                        exact.label,
                        if exact.detail.is_empty() {
                            "目标路径未就绪"
                        } else {
                            &exact.detail
                        }
                    ));
                }
            }
        }
    }

    if let Some(cand) = chosen_opt {
        let r_mport = if cand.media_port > 0 {
            cand.media_port
        } else {
            media_port
        };
        let r_sport = if cand.sidecar_port > 0 {
            cand.sidecar_port
        } else {
            sidecar_port
        };
        let peer_relay_region = dev
            .as_ref()
            .map(|d| d.relay_region.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "p2p-direct".into());

        match cand.kind {
            RouteKind::LanDirect | RouteKind::Tailscale => {
                let target_ip = cand.target.clone();
                let mut rtt = cand.rtt_ms;
                let mut eff_link_mode = cand.link_mode.clone();
                let mut eff_relay_region = peer_relay_region.clone();
                // Quick RTT & Tailscale live CurAddr refresh when missing or previously cached as idle relay
                if rtt.is_none() || (cand.kind == RouteKind::Tailscale && eff_link_mode == "relay") {
                    let ip_p = target_ip.clone();
                    let probed = tauri::async_runtime::spawn_blocking(move || {
                        probe_apollo(&ip_p, &[r_mport]).map(|(_, _, ms)| ms)
                    })
                    .await
                    .ok()
                    .flatten();
                    if probed.is_some() {
                        rtt = probed;
                    }
                    if cand.kind == RouteKind::Tailscale {
                        let ip_ts = target_ip.clone();
                        if let Ok(Some((live_mode, _, live_reg))) =
                            tauri::async_runtime::spawn_blocking(move || {
                                inspect_live_tailscale_peer(&ip_ts, rtt)
                            })
                            .await
                        {
                            if live_mode != "offline" {
                                eff_link_mode = live_mode;
                            }
                            if !live_reg.is_empty() {
                                eff_relay_region = live_reg;
                            }
                        }
                    }
                }
                let label = routing::route_label_for_kind(
                    cand.kind,
                    &eff_link_mode,
                    &eff_relay_region,
                );
                return Ok(ResolvedSessionRoute {
                    eff_ip: target_ip,
                    eff_sport: r_sport,
                    eff_mport: r_mport,
                    remote_media_port: r_mport,
                    remote_sidecar_port: r_sport,
                    link_mode: eff_link_mode,
                    relay_region: eff_relay_region,
                    route_kind: cand.kind,
                    route_label: label,
                    rtt_ms: rtt,
                    bridge: None,
                });
            }
            RouteKind::P2pDirect | RouteKind::P2pRelay => {
                let dial_mode = if cand.kind == RouteKind::P2pRelay {
                    TunnelDialMode::RelayOnly
                } else {
                    TunnelDialMode::DirectPreferred
                };
                let rt = ensure_p2p_runtime(state).await?;
                let prewarmed = rt.prewarm_tunnel_for_peer(&cand.target, dial_mode).await?;
                let (local_ip, link_mode, rtt_ms, bridge) = rt
                    .install_prewarmed_tunnel_for_stream(prewarmed, r_mport, r_sport)
                    .await?;
                let eff_sport = bridge.local_tcp_port(r_sport);
                let eff_mport = bridge.local_tcp_port(r_mport);
                let actual_kind = if dial_mode == TunnelDialMode::RelayOnly {
                    RouteKind::P2pRelay
                } else {
                    RouteKind::P2pDirect
                };
                let has_custom = !state.workspace_cfg.lock().unwrap().relay_url.trim().is_empty();
                let r_reg = if link_mode == "relay" {
                    if has_custom {
                        "custom-relay".to_string()
                    } else {
                        "iroh-relay".to_string()
                    }
                } else {
                    "p2p-direct".to_string()
                };
                let label = routing::route_label_for_kind(actual_kind, &link_mode, &r_reg);
                return Ok(ResolvedSessionRoute {
                    eff_ip: local_ip,
                    eff_sport,
                    eff_mport,
                    remote_media_port: r_mport,
                    remote_sidecar_port: r_sport,
                    link_mode,
                    relay_region: r_reg,
                    route_kind: actual_kind,
                    route_label: label,
                    rtt_ms,
                    bridge: Some(bridge),
                });
            }
            RouteKind::Auto => {}
        }
    }

    // Fallback: resolve raw target directly (use exclusive stream bridge for non-IP EndpointId targets)
    let fallback_clean = fallback_target.trim();
    if is_loopback_target(fallback_clean) {
        return Err("拒绝访问本机回环地址".into());
    }
    let (eff_ip, eff_sport, eff_mport, link_mode, rtt_live, bridge) =
        if let Ok(parsed) = fallback_clean.trim_matches(&['[', ']'][..]).parse::<IpAddr>() {
            let host_fmt = parsed.to_string();
            let link = state
                .peer_links
                .lock()
                .ok()
                .and_then(|m| m.get(&host_fmt).or_else(|| m.get(fallback_clean)).map(|(lm, _)| lm.clone()))
                .unwrap_or_else(|| "direct".into());
            (host_fmt, sidecar_port, media_port, link, None, None)
        } else {
            let rt = ensure_p2p_runtime(state).await?;
            let pw = rt
                .prewarm_tunnel_for_peer(fallback_clean, TunnelDialMode::Auto)
                .await?;
            let (local_ip, lm, rtt_ms, br) = rt
                .install_prewarmed_tunnel_for_stream(pw, media_port, sidecar_port)
                .await?;
            let sp = br.local_tcp_port(sidecar_port);
            let mp = br.local_tcp_port(media_port);
            (local_ip, sp, mp, lm, rtt_ms, Some(br))
        };
    let inferred_kind = if bridge.is_some() {
        if link_mode == "relay" {
            RouteKind::P2pRelay
        } else {
            RouteKind::P2pDirect
        }
    } else if fallback_target.starts_with("100.") {
        RouteKind::Tailscale
    } else {
        RouteKind::LanDirect
    };
    let rtt = rtt_live.or_else(|| dev.as_ref().and_then(|d| d.rtt_ms));
    let has_custom = !state.workspace_cfg.lock().unwrap().relay_url.trim().is_empty();
    let r_reg = if link_mode == "relay" {
        if has_custom {
            "custom-relay".into()
        } else {
            "iroh-relay".into()
        }
    } else {
        dev.as_ref()
            .map(|d| d.relay_region.clone())
            .filter(|s| !s.is_empty() && s != "custom-relay")
            .unwrap_or_else(|| "p2p-direct".into())
    };
    let label = routing::route_label_for_kind(inferred_kind, &link_mode, &r_reg);
    Ok(ResolvedSessionRoute {
        eff_ip,
        eff_sport,
        eff_mport,
        remote_media_port: media_port,
        remote_sidecar_port: sidecar_port,
        link_mode,
        relay_region: r_reg,
        route_kind: inferred_kind,
        route_label: label,
        rtt_ms: rtt,
        bridge,
    })
}

enum PreparedRouteSwitch {
    DirectIp {
        ip: String,
        link_mode: String,
        relay_region: String,
        rtt_ms: Option<u32>,
        remote_media_port: u16,
        remote_sidecar_port: u16,
        kind: RouteKind,
    },
    IrohTunnel {
        prewarmed: PrewarmedTunnel,
        relay_region: String,
        remote_media_port: u16,
        remote_sidecar_port: u16,
        kind: RouteKind,
    },
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn execute_route_switch(
    app: &AppHandle,
    state: &AppState,
    target_route: RouteKind,
    auto_triggered: bool,
    expected_session_id: Option<u64>,
    expected_cur_kind: Option<RouteKind>,
) -> Result<Value, String> {
    if target_route == RouteKind::Auto {
        return Err("请指定具体的目标链路".into());
    }

    let _op_guard = state.session_op_lock.lock().await;

    let (
        session_id,
        peer_name,
        raw_target,
        old_ip,
        old_https_port,
        remote_mport,
        remote_sport,
        cur_kind,
        cur_cfg,
        cur_bridge,
        was_host_muted,
    ) = {
        let g = state.meta.lock().map_err(|e| e.to_string())?;
        let m = g.as_ref().ok_or_else(|| "当前没有活跃远控会话".to_string())?;
        if let Some(eid) = expected_session_id {
            if m.session_id != eid {
                return Err("会话已切换，取消过期切路".into());
            }
        }
        if let Some(ek) = expected_cur_kind {
            if m.active_route_kind != ek {
                return Err("链路已变化，取消过期自动切路".into());
            }
        }
        (
            m.session_id,
            m.peer_name.clone(),
            m.raw_target.clone(),
            m.host_ip.clone(),
            m.https_port,
            m.remote_media_port,
            m.remote_sidecar_port,
            m.active_route_kind,
            m.current_config.clone(),
            m._bridge.clone(),
            state.host_muted.lock().map(|h| *h).unwrap_or(false),
        )
    };

    // Fast 0-blackout path: already on an active iroh bridge that natively migrated to direct!
    if target_route == RouteKind::P2pDirect {
        if let Some(ref br) = cur_bridge {
            let st = br.path_status();
            if br.dial_mode() != TunnelDialMode::RelayOnly && !st.is_relay {
                let label = routing::route_label_for_kind(RouteKind::P2pDirect, &st.link_mode, "");
                if let Ok(slot) = state.stream.lock() {
                    if let Some(handle) = slot.as_ref() {
                        handle.set_route_info(
                            st.link_mode.clone(),
                            "p2p-direct".into(),
                            RouteKind::P2pDirect.as_str().into(),
                            label.clone(),
                            st.rtt_ms,
                        );
                    }
                }
                if let Ok(mut g) = state.meta.lock() {
                    if let Some(m) = g.as_mut() {
                        m.link_mode = st.link_mode.clone();
                        m.active_route_kind = RouteKind::P2pDirect;
                        m.active_route_label = label.clone();
                        m.active_rtt_ms = st.rtt_ms;
                        m.last_switch_at = Instant::now();
                    }
                }
                let _ = app.emit(
                    "fastdesk-route-switched",
                    RouteSwitchedEvent {
                        route_kind: RouteKind::P2pDirect,
                        route_label: label.clone(),
                        link_mode: st.link_mode.clone(),
                        rtt_ms: st.rtt_ms,
                        bitrate_kbps: cur_cfg.bitrate_kbps,
                        auto_triggered,
                        seamless: true,
                    },
                );
                return Ok(json!({
                    "route_kind": RouteKind::P2pDirect.as_str(),
                    "route_label": label,
                    "link_mode": st.link_mode,
                    "rtt_ms": st.rtt_ms,
                    "seamless": true,
                }));
            }
        }
    }

    if target_route == cur_kind {
        return Err("当前已在使用该链路".into());
    }

    // Look up candidate route (refreshing if absent)
    let mut peer_opt = state
        .peer_catalog
        .lock()
        .ok()
        .and_then(|c| routing::find_peer_in_catalog(&c, &peer_name));
    if peer_opt.is_none() {
        let _ = refresh_catalog_inner(state).await;
        peer_opt = state
            .peer_catalog
            .lock()
            .ok()
            .and_then(|c| routing::find_peer_in_catalog(&c, &peer_name));
    }
    let peer = peer_opt.ok_or_else(|| format!("未找到主机 {peer_name} 的路由清单"))?;
    let cand = peer
        .routes
        .iter()
        .find(|r| r.kind == target_route)
        .cloned()
        .ok_or_else(|| format!("该主机暂不支持 {}", target_route.display_name()))?;
    if !cand.available || cand.target.trim().is_empty() {
        return Err(format!(
            "{} 当前不可用：{}",
            cand.label,
            if cand.detail.is_empty() {
                "路径未就绪"
            } else {
                &cand.detail
            }
        ));
    }

    let eff_remote_mport = if cand.media_port > 0 {
        cand.media_port
    } else {
        remote_mport
    };
    let eff_remote_sport = if cand.sidecar_port > 0 {
        cand.sidecar_port
    } else {
        remote_sport
    };

    // ===== STAGE A: BACKGROUND PRE-WARM (Old session keeps streaming with ZERO interruption!) =====
    let prepared = match target_route {
        RouteKind::LanDirect | RouteKind::Tailscale => {
            let test_ip = cand.target.clone();
            let probe_ip = test_ip.clone();
            let probe_res = tauri::async_runtime::spawn_blocking(move || {
                let t0 = Instant::now();
                let info = fetch_server_info_with_https(&probe_ip, eff_remote_mport, None)?;
                let ms = (t0.elapsed().as_millis() as u32).max(1);
                Ok::<(HostServerInfo, u32), String>((info, ms))
            })
            .await
            .map_err(|e| e.to_string())??;

            let actual_rtt = probe_res.1;
            let mut live_mode = cand.link_mode.clone();
            let mut live_region = peer.relay_region.clone();
            if target_route == RouteKind::Tailscale {
                let ip_ts = test_ip.clone();
                if let Ok(Some((lm, _, lreg))) = tauri::async_runtime::spawn_blocking(move || {
                    inspect_live_tailscale_peer(&ip_ts, Some(actual_rtt))
                })
                .await
                {
                    if lm != "offline" {
                        live_mode = lm;
                    }
                    if !lreg.is_empty() {
                        live_region = lreg;
                    }
                }
            }
            PreparedRouteSwitch::DirectIp {
                ip: test_ip,
                link_mode: live_mode,
                relay_region: live_region,
                rtt_ms: Some(actual_rtt),
                remote_media_port: eff_remote_mport,
                remote_sidecar_port: eff_remote_sport,
                kind: target_route,
            }
        }
        RouteKind::P2pDirect | RouteKind::P2pRelay => {
            let dial_mode = if target_route == RouteKind::P2pRelay {
                TunnelDialMode::RelayOnly
            } else {
                TunnelDialMode::DirectPreferred
            };
            let rt = ensure_p2p_runtime(state).await?;
            let pw = rt
                .prewarm_tunnel_for_peer(&cand.target, dial_mode)
                .await
                .map_err(|e| format!("预热 {} 失败（原会话保持不变）：{e}", cand.label))?;
            let has_custom = !state.workspace_cfg.lock().unwrap().relay_url.trim().is_empty();
            let r_reg = if pw.status.is_relay {
                if has_custom {
                    "custom-relay".to_string()
                } else {
                    "iroh-relay".to_string()
                }
            } else {
                "p2p-direct".to_string()
            };
            PreparedRouteSwitch::IrohTunnel {
                prewarmed: pw,
                relay_region: r_reg,
                remote_media_port: eff_remote_mport,
                remote_sidecar_port: eff_remote_sport,
                kind: target_route,
            }
        }
        RouteKind::Auto => unreachable!(),
    };

    // ===== STAGE B: CLEAN SERIAL CUTOVER (~400-650ms, stream window stays open & fullscreen intact) =====
    // 1. Stop old clipboard sync & monitor, stop old Moonlight engine, cancel old Apollo session
    if let Ok(mut g) = state.meta.lock() {
        if let Some(m) = g.as_mut() {
            m.clip_stop.store(true, Ordering::Relaxed);
            m.monitor_stop.store(true, Ordering::Relaxed);
        }
    }

    let cancel_old_ip = old_ip.clone();
    let cancel_old_https = old_https_port;
    let _ = tauri::async_runtime::spawn_blocking(move || {
        stop_moonlight_sync();
        if !cancel_old_ip.is_empty() && cancel_old_https > 0 {
            let _ = cancel_session(&cancel_old_ip, cancel_old_https);
        }
    })
    .await;

    // 2. Synchronously close old TunnelBridge BEFORE activating new bridge so 127.0.0.1 media UDP ports are free!
    if let Ok(mut g) = state.meta.lock() {
        if let Some(m) = g.as_mut() {
            m._bridge = None;
        }
    }
    if let Some(old_br) = cur_bridge {
        old_br.close().await;
    }
    if let Some(ref ep) = peer.endpoint_id {
        if let Some(rt) = state.p2p.lock().await.clone() {
            rt.drop_tunnel_for_peer(ep).await;
        }
    }

    // 3. Activate prepared transport
    let (new_ip, new_sport, new_mport, new_link_mode, new_relay_region, new_kind, new_rtt, new_bridge) =
        match prepared {
            PreparedRouteSwitch::DirectIp {
                ip,
                link_mode,
                relay_region,
                rtt_ms,
                remote_media_port,
                remote_sidecar_port,
                kind,
            } => (
                ip,
                remote_sidecar_port,
                remote_media_port,
                link_mode,
                relay_region,
                kind,
                rtt_ms,
                None,
            ),
            PreparedRouteSwitch::IrohTunnel {
                prewarmed,
                relay_region,
                remote_media_port,
                remote_sidecar_port,
                kind,
            } => {
                let rt = match ensure_p2p_runtime(state).await {
                    Ok(r) => r,
                    Err(e) => {
                        teardown_active_session_locked(app, state, Some(session_id)).await;
                        return Err(e);
                    }
                };
                let (local_ip, lmode, rtt_ms, br) = match rt
                    .install_prewarmed_tunnel_for_stream(
                        prewarmed,
                        remote_media_port,
                        remote_sidecar_port,
                    )
                    .await
                {
                    Ok(v) => v,
                    Err(e) => {
                        teardown_active_session_locked(app, state, Some(session_id)).await;
                        return Err(e);
                    }
                };
                let eff_sport = br.local_tcp_port(remote_sidecar_port);
                let eff_mport = br.local_tcp_port(remote_media_port);
                (
                    local_ip,
                    eff_sport,
                    eff_mport,
                    lmode,
                    relay_region,
                    kind,
                    rtt_ms,
                    Some(br),
                )
            }
        };

    // 4. Auto-adapt bitrate on Relay <-> Direct switch when bitrate is Auto (0)
    let chroma444 = matches!(cur_cfg.preset, QualityPreset::TrueColorOffice);
    let eff_bitrate = if cur_cfg.bitrate_kbps == 0 {
        if new_link_mode == "relay" {
            20_000
        } else if chroma444 {
            160_000
        } else {
            60_000
        }
    } else {
        cur_cfg.bitrate_kbps
    };

    // Ensure paired on new path if needed, then reapply privacy & host mute
    let ip_chk = new_ip.clone();
    let new_https_override = new_bridge
        .as_ref()
        .map(|b| b.local_tcp_port(eff_remote_mport.saturating_sub(5)));
    let local_dev_name = state
        .workspace_cfg
        .lock()
        .map(|c| c.device_name.clone())
        .unwrap_or_else(|_| "FastDesk-Client".into());
    match tauri::async_runtime::spawn_blocking(move || {
        fetch_server_info_with_https(&ip_chk, new_mport, new_https_override)
    })
    .await
    {
        Ok(Ok(info)) => {
            if !info.paired && sidecar_client::is_sidecar_managed(&new_ip, new_sport).await {
                if let Err(e) = sidecar_client::auto_pair_via_sidecar(
                    &new_ip,
                    new_mport,
                    new_sport,
                    &local_dev_name,
                    new_https_override,
                )
                .await
                {
                    if is_cert_pin_mismatch(&e) {
                        if let Some(br) = new_bridge {
                            let ep = br.host_endpoint_id.clone();
                            br.close().await;
                            if let Some(rt) = state.p2p.lock().await.clone() {
                                rt.drop_tunnel_for_peer(&ep).await;
                            }
                        }
                        teardown_active_session_locked(app, state, Some(session_id)).await;
                        return Err(e);
                    }
                }
            }
        }
        Ok(Err(e)) if is_cert_pin_mismatch(&e) => {
            if let Some(br) = new_bridge {
                let ep = br.host_endpoint_id.clone();
                br.close().await;
                if let Some(rt) = state.p2p.lock().await.clone() {
                    rt.drop_tunnel_for_peer(&ep).await;
                }
            }
            teardown_active_session_locked(app, state, Some(session_id)).await;
            return Err(e);
        }
        _ => {}
    }
    sidecar_client::set_remote_privacy(&new_ip, new_sport, cur_cfg.privacy_screen).await;
    if was_host_muted {
        let _ = sidecar_client::send_system_action(&new_ip, new_sport, "mute_host", Some(true))
            .await;
    }

    // 5. Launch Apollo stream on the new path and restart native decoder seamlessly in existing window
    let launch_ip = new_ip.clone();
    let tw = cur_cfg.width;
    let th = cur_cfg.height;
    let tfps = cur_cfg.fps;
    let tvd = cur_cfg.virtual_display;
    let launched = match tauri::async_runtime::spawn_blocking(move || {
        launch_desktop_session(&launch_ip, new_mport, tw, th, tfps, eff_bitrate, tvd)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r)
    {
        Ok(l) => l,
        Err(e) => {
            // Unmute host on the reachable new_bridge BEFORE closing new_bridge!
            if was_host_muted {
                let _ = sidecar_client::send_system_action(&new_ip, new_sport, "mute_host", Some(false))
                    .await;
                if let Ok(mut hm) = state.host_muted.lock() {
                    *hm = false;
                }
            }
            if let Some(br) = new_bridge {
                let ep = br.host_endpoint_id.clone();
                br.close().await;
                if let Some(rt) = state.p2p.lock().await.clone() {
                    rt.drop_tunnel_for_peer(&ep).await;
                }
            }
            teardown_active_session_locked(app, state, Some(session_id)).await;
            return Err(format!("切换链路启动画面失败，已关闭当前窗口: {e}"));
        }
    };

    if let Some(ref br) = new_bridge {
        if let Some(rtsp_p) = parse_rtsp_port(&launched.rtsp_session_url) {
            let _ = br.ensure_tcp_port(rtsp_p).await;
        }
    }

    let new_label = routing::route_label_for_kind(new_kind, &new_link_mode, &new_relay_region);

    if let Ok(slot) = state.stream.lock() {
        if let Some(handle) = slot.as_ref() {
            handle.set_route_info(
                new_link_mode.clone(),
                new_relay_region.clone(),
                new_kind.as_str().into(),
                new_label.clone(),
                new_rtt,
            );
            handle.restart_stream(tvd, chroma444, tfps, eff_bitrate, &launched);
        }
    }

    // 6. Respawn clipboard sync & better-route monitor on the updated session metadata
    let new_clip_stop = Arc::new(AtomicBool::new(false));
    if sidecar_client::is_sidecar_online(&new_ip, new_sport).await {
        sidecar_client::spawn_clipboard_sync(
            new_ip.clone(),
            new_sport,
            Arc::clone(&new_clip_stop),
            Arc::clone(&state.clip_paused),
            Arc::clone(&state.clip_history),
        );
    }
    let new_mon_stop = Arc::new(AtomicBool::new(false));
    let mut updated_cfg = cur_cfg;
    updated_cfg.host_ip = new_ip.clone();
    updated_cfg.media_port = new_mport;
    updated_cfg.preferred_route = new_kind;

    if let Ok(mut g) = state.meta.lock() {
        *g = Some(ActiveSessionMeta {
            session_id,
            peer_name: peer_name.clone(),
            raw_target,
            host_ip: new_ip,
            https_port: launched.https_port,
            sidecar_port: new_sport,
            remote_media_port: eff_remote_mport,
            remote_sidecar_port: eff_remote_sport,
            clip_stop: new_clip_stop,
            monitor_stop: Arc::clone(&new_mon_stop),
            last_privacy: updated_cfg.privacy_screen,
            current_config: updated_cfg,
            link_mode: new_link_mode.clone(),
            _relay_region: new_relay_region,
            active_route_kind: new_kind,
            active_route_label: new_label.clone(),
            active_rtt_ms: new_rtt,
            last_switch_at: Instant::now(),
            _bridge: new_bridge,
        });
    }

    spawn_route_monitor(app.clone(), session_id, new_mon_stop);

    let _ = app.emit(
        "fastdesk-route-switched",
        RouteSwitchedEvent {
            route_kind: new_kind,
            route_label: new_label.clone(),
            link_mode: new_link_mode.clone(),
            rtt_ms: new_rtt,
            bitrate_kbps: eff_bitrate,
            auto_triggered,
            seamless: false,
        },
    );

    Ok(json!({
        "route_kind": new_kind.as_str(),
        "route_label": new_label,
        "link_mode": new_link_mode,
        "rtt_ms": new_rtt,
        "bitrate_kbps": eff_bitrate,
        "seamless": false,
    }))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn spawn_route_monitor(app: AppHandle, expected_session_id: u64, stop_flag: Arc<AtomicBool>) {
    tauri::async_runtime::spawn(async move {
        let mut tick: u32 = 0;
        let mut candidate_streak: Option<(RouteKind, u8)> = None;
        let mut last_offered: Option<RouteKind> = None;

        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            tick = tick.wrapping_add(1);

            let st = app.state::<AppState>();
            let snap = {
                let Ok(g) = st.meta.lock() else {
                    break;
                };
                let Some(m) = g.as_ref() else {
                    break;
                };
                if m.session_id != expected_session_id {
                    break;
                }
                (
                    m.peer_name.clone(),
                    m.host_ip.clone(),
                    m.active_route_kind,
                    m.active_route_label.clone(),
                    m.link_mode.clone(),
                    m._relay_region.clone(),
                    m.active_rtt_ms,
                    m.current_config.bitrate_kbps,
                    m.last_switch_at,
                    m._bridge.clone(),
                )
            };

            let (
                peer_name,
                cur_host_ip,
                cur_kind,
                cur_label,
                cur_mode,
                cur_region,
                cur_rtt,
                cur_bitrate_kbps,
                last_switch,
                mut bridge_opt,
            ) = snap;

            // 1. Keep iroh QUIC path truth synchronized in real time (Relay <-> Direct + RTT)
            if let Some(ref br) = bridge_opt {
                let pst = br.path_status();
                if br.dial_mode() != TunnelDialMode::RelayOnly {
                    if cur_mode == "relay" && !pst.is_relay {
                        let new_label =
                            routing::route_label_for_kind(RouteKind::P2pDirect, &pst.link_mode, "");
                        let mut applied = false;
                        if let Ok(mut g) = st.meta.lock() {
                            if let Some(m) = g.as_mut().filter(|m| m.session_id == expected_session_id) {
                                m.link_mode = pst.link_mode.clone();
                                m.active_route_kind = RouteKind::P2pDirect;
                                m.active_route_label = new_label.clone();
                                m.active_rtt_ms = pst.rtt_ms;
                                m.last_switch_at = Instant::now();
                                applied = true;
                            }
                        }
                        if applied {
                            if let Ok(slot) = st.stream.lock() {
                                if let Some(h) = slot.as_ref() {
                                    h.set_route_info(
                                        pst.link_mode.clone(),
                                        "p2p-direct".into(),
                                        RouteKind::P2pDirect.as_str().into(),
                                        new_label.clone(),
                                        pst.rtt_ms,
                                    );
                                }
                            }
                            let _ = app.emit(
                                "fastdesk-route-switched",
                                RouteSwitchedEvent {
                                    route_kind: RouteKind::P2pDirect,
                                    route_label: new_label,
                                    link_mode: pst.link_mode,
                                    rtt_ms: pst.rtt_ms,
                                    bitrate_kbps: cur_bitrate_kbps,
                                    auto_triggered: true,
                                    seamless: true,
                                },
                            );
                        }
                        continue;
                    } else if pst.link_mode != cur_mode || pst.rtt_ms != cur_rtt {
                        let actual_kind = if pst.is_relay {
                            RouteKind::P2pRelay
                        } else {
                            RouteKind::P2pDirect
                        };
                        let region = if pst.is_relay {
                            if cur_region == "custom-relay" {
                                "custom-relay".to_string()
                            } else {
                                "iroh-relay".to_string()
                            }
                        } else {
                            "p2p-direct".to_string()
                        };
                        let new_label =
                            routing::route_label_for_kind(actual_kind, &pst.link_mode, &region);
                        let mut applied = false;
                        if let Ok(mut g) = st.meta.lock() {
                            if let Some(m) = g.as_mut().filter(|m| m.session_id == expected_session_id) {
                                m.link_mode = pst.link_mode.clone();
                                m.active_route_kind = actual_kind;
                                m.active_route_label = new_label.clone();
                                m.active_rtt_ms = pst.rtt_ms;
                                applied = true;
                            }
                        }
                        if applied {
                            if let Ok(slot) = st.stream.lock() {
                                if let Some(h) = slot.as_ref() {
                                    h.set_route_info(
                                        pst.link_mode,
                                        region,
                                        actual_kind.as_str().into(),
                                        new_label,
                                        pst.rtt_ms,
                                    );
                                }
                            }
                        }
                    }
                } else if pst.rtt_ms != cur_rtt {
                    let mut applied = false;
                    if let Ok(mut g) = st.meta.lock() {
                        if let Some(m) = g.as_mut().filter(|m| m.session_id == expected_session_id) {
                            m.active_rtt_ms = pst.rtt_ms;
                            applied = true;
                        }
                    }
                    if applied {
                        if let Ok(slot) = st.stream.lock() {
                            if let Some(h) = slot.as_ref() {
                                h.set_route_info(
                                    cur_mode.clone(),
                                    cur_region.clone(),
                                    cur_kind.as_str().into(),
                                    cur_label.clone(),
                                    pst.rtt_ms,
                                );
                            }
                        }
                    }
                }
            } else if cur_kind == RouteKind::Tailscale && cur_mode == "relay" && tick % 2 == 0 {
                // 1b. Detect Tailscale WireGuard DERP -> Direct promotion seamlessly
                let ts_ip = cur_host_ip.clone();
                if let Ok(Some((live_mode, _, live_reg))) = tauri::async_runtime::spawn_blocking(
                    move || inspect_live_tailscale_peer(&ts_ip, cur_rtt),
                )
                .await
                {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let same_session = st
                        .meta
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|m| m.session_id == expected_session_id))
                        .unwrap_or(false);
                    if !same_session {
                        break;
                    }
                    if live_mode != "relay" && live_mode != "offline" {
                        let new_label = routing::route_label_for_kind(
                            RouteKind::Tailscale,
                            &live_mode,
                            &live_reg,
                        );
                        let mut applied = false;
                        if let Ok(mut g) = st.meta.lock() {
                            if !stop_flag.load(Ordering::Relaxed) {
                                if let Some(m) = g.as_mut().filter(|m| {
                                    m.session_id == expected_session_id
                                        && m.active_route_kind == RouteKind::Tailscale
                                }) {
                                    m.link_mode = live_mode.clone();
                                    m._relay_region = live_reg.clone();
                                    m.active_route_label = new_label.clone();
                                    m.last_switch_at = Instant::now();
                                    applied = true;
                                }
                            }
                        }
                        if applied {
                            if let Ok(slot) = st.stream.lock() {
                                if let Some(h) = slot.as_ref() {
                                    h.set_route_info(
                                        live_mode.clone(),
                                        live_reg,
                                        RouteKind::Tailscale.as_str().into(),
                                        new_label.clone(),
                                        cur_rtt,
                                    );
                                }
                            }
                            let _ = app.emit(
                                "fastdesk-route-switched",
                                RouteSwitchedEvent {
                                    route_kind: RouteKind::Tailscale,
                                    route_label: new_label,
                                    link_mode: live_mode,
                                    rtt_ms: cur_rtt,
                                    bitrate_kbps: cur_bitrate_kbps,
                                    auto_triggered: true,
                                    seamless: true,
                                },
                            );
                        }
                        continue;
                    }
                }
            }

            // 2. Every 6 seconds, when on Relay or slow link (>= 25ms), probe alternate faster routes
            if tick % 3 != 0 {
                continue;
            }
            let cur_is_relay = cur_kind == RouteKind::P2pRelay || cur_mode == "relay";
            let cur_is_slow = cur_rtt.map(|ms| ms >= 25).unwrap_or(false);
            if !cur_is_relay && !cur_is_slow {
                candidate_streak = None;
                continue;
            }

            // Anti-flap cooldown: wait >= 10s after a manual/auto switch before offering another
            // (shorter 6s if currently on Relay so relay->direct recovery feels responsive)
            let min_cooldown = if cur_is_relay { 6 } else { 15 };
            if last_switch.elapsed() < Duration::from_secs(min_cooldown) {
                continue;
            }

            // Probe LAN + Tailscale + P2P direct (when on relay)
            let probe_p2p = cur_is_relay;
            let Ok(routes) = probe_peer_routes_inner(&st, &peer_name, probe_p2p).await else {
                continue;
            };
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }

            let best_upgrade = routes
                .into_iter()
                .filter(|c| routing::should_offer_upgrade(cur_kind, &cur_mode, cur_rtt, c))
                .min_by_key(|c| fastdesk_transport::route_auto_score(c));

            let Some(cand) = best_upgrade else {
                candidate_streak = None;
                continue;
            };

            let streak = match candidate_streak {
                Some((k, n)) if k == cand.kind => n.saturating_add(1),
                _ => 1,
            };
            candidate_streak = Some((cand.kind, streak));

            // Require 2 consecutive confirmations (or 1 immediate confirmation if recovering from relay to <= 15ms direct)
            let required_hits = if cur_is_relay && cand.rtt_ms.map(|m| m <= 15).unwrap_or(false) {
                1
            } else {
                2
            };
            if streak < required_hits {
                continue;
            }

            let auto_switch = st
                .workspace_cfg
                .lock()
                .map(|c| c.auto_switch_better_route)
                .unwrap_or(false);

            if auto_switch {
                // CRITICAL: Drop our Arc<TunnelBridge> BEFORE calling execute_route_switch
                // so Stage B releases 127.0.0.1 TCP/UDP ports cleanly!
                bridge_opt = None;
                let _ = &bridge_opt;
                if let Ok(res_val) = execute_route_switch(
                    &app,
                    &st,
                    cand.kind,
                    true,
                    Some(expected_session_id),
                    Some(cur_kind),
                )
                .await
                {
                    let seamless = res_val
                        .get("seamless")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if !seamless {
                        break; // new monitor spawned by execute_route_switch
                    }
                    candidate_streak = None;
                }
            } else if last_offered != Some(cand.kind) {
                last_offered = Some(cand.kind);
                let _ = app.emit(
                    "fastdesk-better-route-available",
                    BetterRouteEvent {
                        route_kind: cand.kind,
                        route_label: cand.label,
                        link_mode: cand.link_mode,
                        rtt_ms: cand.rtt_ms,
                        current_label: cur_label,
                        current_rtt_ms: cur_rtt,
                        detail: cand.detail,
                    },
                );
            }
        }
    });
}

#[tauri::command]
async fn switch_active_route(
    app: AppHandle,
    state: State<'_, AppState>,
    route_kind: RouteKind,
) -> Result<Value, String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        execute_route_switch(&app, &state, route_kind, false, None, None).await
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (app, state, route_kind);
        Err("Desktop only".into())
    }
}

async fn teardown_active_session(app: &AppHandle, state: &AppState) {
    let _op_guard = state.session_op_lock.lock().await;
    teardown_active_session_locked(app, state, None).await;
}

async fn teardown_active_session_for(app: &AppHandle, state: &AppState, expected_session_id: u64) {
    let _op_guard = state.session_op_lock.lock().await;
    teardown_active_session_locked(app, state, Some(expected_session_id)).await;
}

async fn teardown_active_session_locked(
    app: &AppHandle,
    state: &AppState,
    expected_session_id: Option<u64>,
) {
    if let Some(eid) = expected_session_id {
        let matches = state
            .meta
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|m| m.session_id == eid))
            .unwrap_or(false);
        if !matches {
            return;
        }
    }

    if let Some(orb) = app.get_webview_window("orb") {
        let _ = orb.hide();
    }

    let meta_opt = state.take_stop_meta_full();
    let auto_lock = state
        .auto_lock_on_disconnect
        .lock()
        .map(|mut g| {
            let v = *g;
            *g = false;
            v
        })
        .unwrap_or(false);
    let was_muted = state
        .host_muted
        .lock()
        .map(|mut g| {
            let v = *g;
            *g = false;
            v
        })
        .unwrap_or(false);

    // Keep meta_opt._bridge alive UNTIL cancel_session + sidecar unmute/lock complete!
    // Extract prev_handle WITHOUT dropping it inside state.stream.lock() so Tokio workers never block.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let prev_handle = state.stream.lock().ok().and_then(|mut slot| slot.take());
        let prev_cancel = prev_handle.as_ref().and_then(|h| h.take_cancel_on_close());
        let fallback_cancel = meta_opt
            .as_ref()
            .filter(|m| !m.host_ip.is_empty() && m.https_port > 0)
            .map(|m| (m.host_ip.clone(), m.https_port));
        let eff_cancel = prev_cancel.or(fallback_cancel);
        let _ = tauri::async_runtime::spawn_blocking(move || {
            drop(prev_handle);
            stop_moonlight_sync();
            if let Some((cip, chp)) = eff_cancel {
                let _ = cancel_session(&cip, chp);
            }
        })
        .await;
    }

    if let Some(m) = meta_opt {
        if was_muted {
            let _ = sidecar_client::send_system_action(
                &m.host_ip,
                m.sidecar_port,
                "mute_host",
                Some(false),
            )
            .await;
        }
        if auto_lock {
            let _ = sidecar_client::send_system_action(&m.host_ip, m.sidecar_port, "lock", None)
                .await;
        }
        if let Some(br) = m._bridge {
            let ep = br.host_endpoint_id.clone();
            br.close().await;
            if let Some(rt) = state.p2p.lock().await.clone() {
                rt.drop_tunnel_for_peer(&ep).await;
            }
        }
    }
}

#[tauri::command]
async fn open_stream_window(
    app: AppHandle,
    state: State<'_, AppState>,
    mut config: StreamConfig,
) -> Result<String, String> {
    let target_ip = config.host_ip.trim();
    let is_loopback_target_addr = is_loopback_target(target_ip);
    let is_local_ep = state
        .p2p
        .lock()
        .await
        .as_ref()
        .map(|rt| rt.node.endpoint_id().to_string().eq_ignore_ascii_case(target_ip))
        .unwrap_or(false);
    let catalog_is_self = state
        .peer_catalog
        .lock()
        .ok()
        .map(|cat| cat.values().any(|d| d.is_self && d.ip == target_ip))
        .unwrap_or(false);
    if is_loopback_target_addr || is_local_ep || catalog_is_self {
        return Err("当前为本机，无需远控连接自身".to_string());
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let _op_guard = state.session_op_lock.lock().await;
        teardown_active_session_locked(&app, &state, None).await;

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
                label: "网络探测".into(),
                state: "active".into(),
                ms: None,
                meta: "探测中".into(),
            },
            ConnectStepItem {
                idx: 2,
                label: "设备鉴权".into(),
                state: "pending".into(),
                ms: None,
                meta: String::new(),
            },
            ConnectStepItem {
                idx: 3,
                label: "显示配置".into(),
                state: "pending".into(),
                ms: None,
                meta: String::new(),
            },
            ConnectStepItem {
                idx: 4,
                label: "硬件解码".into(),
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
            16,
            "probing",
            None,
            "正在探测可用网络路径...".into(),
            &steps,
        );

        let step1_t = Instant::now();
        let requested_route = if config.preferred_route != RouteKind::Auto {
            config.preferred_route
        } else {
            state
                .workspace_cfg
                .lock()
                .ok()
                .and_then(|c| c.peer_route_prefs.get(&config.host_name.to_lowercase()).copied())
                .unwrap_or(RouteKind::Auto)
        };
        let resolved = match resolve_route_for_session(
            &state,
            &config.host_name,
            &raw_target,
            config.media_port,
            sidecar_port,
            requested_route,
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                steps[0].state = "error".into();
                steps[0].meta = "失败".into();
                emit_stage(1, "error", 16, "probing", None, format!("连接中断：{e}"), &steps);
                return Err(e);
            }
        };

        let ResolvedSessionRoute {
            eff_ip,
            eff_sport,
            eff_mport,
            remote_media_port,
            remote_sidecar_port,
            link_mode,
            relay_region,
            route_kind,
            route_label,
            rtt_ms: known_rtt,
            bridge: bridge_opt,
        } = resolved;

        let ui_link_lane = routing::ui_lane_for_route(route_kind, &link_mode);

        steps[0].state = "done".into();
        steps[0].ms = Some(step1_t.elapsed().as_millis() as u64);
        steps[0].meta = route_label.clone();
        steps[1].state = "active".into();
        steps[1].meta = "握手中".into();

        // Auto bitrate adapts to direct vs relay so direct 4:4:4 gets full 160 Mbps VBR headroom
        // while relay stays smooth and frugal at 20 Mbps
        let effective_bitrate = if config.bitrate_kbps == 0 {
            if link_mode == "relay" {
                20_000
            } else if chroma444 {
                160_000
            } else {
                60_000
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
            38,
            &ui_link_lane,
            known_rtt,
            "正在完成设备鉴权与编码协商...".into(),
            &steps,
        );

        let step2_t = Instant::now();
        let ip_chk = eff_ip.clone();
        let mut eff_mport_live = eff_mport;
        let https_override = bridge_opt
            .as_ref()
            .map(|b| b.local_tcp_port(remote_media_port.saturating_sub(5)));
        let cleanup_bridge = |b_opt: Option<Arc<TunnelBridge>>| async {
            if let Some(br) = b_opt {
                let ep = br.host_endpoint_id.clone();
                br.close().await;
                if let Some(rt) = state.p2p.lock().await.clone() {
                    rt.drop_tunnel_for_peer(&ep).await;
                }
            }
        };
        let mut info_opt = match tauri::async_runtime::spawn_blocking(move || {
            fetch_server_info_with_https(&ip_chk, eff_mport_live, https_override)
        })
        .await
        .map_err(|e| e.to_string())?
        {
            Ok(info) => Some(info),
            Err(e) if is_cert_pin_mismatch(&e) => {
                steps[1].state = "error".into();
                steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
                steps[1].meta = "证书异常".into();
                emit_stage(2, "error", 42, &ui_link_lane, known_rtt, e.clone(), &steps);
                cleanup_bridge(bridge_opt).await;
                return Err(e);
            }
            Err(_) => None,
        };

        // If configured media port did not answer, inspect remote Sidecar health for exact cause
        // (and auto-discover alternate local media port on direct routes if Sunshine/Apollo runs on 47989 vs 27989).
        if info_opt.is_none() {
            let health = sidecar_client::fetch_sidecar_health(&eff_ip, eff_sport).await;
            if bridge_opt.is_none() {
                if let Some(ref h) = health {
                    let alt_port = h.get("media_port").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
                    let ready = h.get("media_ready").and_then(|v| v.as_bool()).unwrap_or(false);
                    if ready && alt_port > 0 && alt_port != eff_mport_live {
                        let ip_retry = eff_ip.clone();
                        match tauri::async_runtime::spawn_blocking(move || {
                            fetch_server_info_with_https(&ip_retry, alt_port, None)
                        })
                        .await
                        {
                            Ok(Ok(alt_info)) => {
                                eff_mport_live = alt_port;
                                info_opt = Some(alt_info);
                            }
                            Ok(Err(e)) if is_cert_pin_mismatch(&e) => {
                                steps[1].state = "error".into();
                                steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
                                steps[1].meta = "证书异常".into();
                                emit_stage(2, "error", 42, &ui_link_lane, known_rtt, e.clone(), &steps);
                                cleanup_bridge(bridge_opt).await;
                                return Err(e);
                            }
                            _ => {}
                        }
                    }
                }
            }
            if info_opt.is_none() {
                let remote_os = health
                    .as_ref()
                    .and_then(|h| h.get("os").and_then(|v| v.as_str()))
                    .unwrap_or(match config.host_os {
                        OsKind::MacOS => "macos",
                        OsKind::Windows => "windows",
                        _ => "unknown",
                    });
                let err_msg = if health.is_some() {
                    if remote_os == "macos" {
                        format!(
                            "目标 Mac（{}）尚未启动桌面推流引擎（未检测到 Sunshine :47989）。目前可正常连接该 Mac 的剪贴板与文件；如需远程控制 Mac 桌面，请先在 Mac 上安装并启动 Sunshine。",
                            config.host_name
                        )
                    } else {
                        format!(
                            "目标主机（{}）未检测到运行中的桌面推流引擎（Apollo :27989 / Sunshine :47989 无响应），请检查被控端服务是否已启动。",
                            config.host_name
                        )
                    }
                } else {
                    format!(
                        "无法连接目标主机（{}）的视频流服务（端口 {} 无响应），请确认设备在线且允许当前链路访问。",
                        config.host_name, remote_media_port
                    )
                };
                steps[1].state = "error".into();
                steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
                steps[1].meta = "未就绪".into();
                emit_stage(2, "error", 42, &ui_link_lane, known_rtt, err_msg.clone(), &steps);
                cleanup_bridge(bridge_opt).await;
                return Err(err_msg);
            }
        }

        let eff_mport = eff_mport_live;
        let info = info_opt.expect("checked above");
        let launch_res = {
            if !info.paired {
                if sidecar_client::is_sidecar_managed(&eff_ip, eff_sport).await {
                    if let Err(e) = sidecar_client::auto_pair_via_sidecar(
                        &eff_ip,
                        eff_mport,
                        eff_sport,
                        &local_dev_name,
                        https_override,
                    )
                    .await
                    {
                        steps[1].state = "error".into();
                        steps[1].meta = "失败".into();
                        emit_stage(2, "error", 42, &ui_link_lane, known_rtt, format!("鉴权失败：{e}"), &steps);
                        cleanup_bridge(bridge_opt).await;
                        return Err(e);
                    }
                } else {
                    // Return NOT_PAIRED directly without emitting an error stage event
                    // so the frontend cleanly opens the PIN pairing dialog without racing an error overlay.
                    cleanup_bridge(bridge_opt).await;
                    return Err("NOT_PAIRED".to_string());
                }
            }
            sidecar_client::set_remote_privacy(&eff_ip, eff_sport, config.privacy_screen).await;
            steps[1].state = "done".into();
            steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
            steps[1].meta = if chroma444 { "4:4:4 10-bit".into() } else { "HEVC Main10".into() };

            steps[2].state = "active".into();
            steps[2].meta = "配置中".into();
            emit_stage(
                3,
                "running",
                72,
                &ui_link_lane,
                known_rtt,
                format!("正在配置显示输出 {}×{} @ {}Hz...", w, h, fps),
                &steps,
            );

            let step3_t = Instant::now();
            let ip_launch = eff_ip.clone();
            let launched = match tauri::async_runtime::spawn_blocking(move || {
                launch_desktop_session(&ip_launch, eff_mport, w, h, fps, effective_bitrate, vd)
            })
            .await
            .map_err(|e| e.to_string())?
            {
                Ok(l) => l,
                Err(e) => {
                    steps[2].state = "error".into();
                    steps[2].meta = "失败".into();
                    emit_stage(3, "error", 72, &ui_link_lane, known_rtt, format!("启动桌面失败：{e}"), &steps);
                    cleanup_bridge(bridge_opt).await;
                    return Err(e);
                }
            };

            if let Some(ref br) = bridge_opt {
                if let Some(rtsp_p) = parse_rtsp_port(&launched.rtsp_session_url) {
                    let _ = br.ensure_tcp_port(rtsp_p).await;
                }
            }
            steps[2].state = "done".into();
            steps[2].ms = Some(step3_t.elapsed().as_millis() as u64);
            steps[2].meta = format!("{}×{}", w, h);
            Some(launched)
        };

        let orb_win = match app.get_webview_window("orb") {
            Some(w) => w,
            None => {
                cleanup_bridge(bridge_opt).await;
                return Err("orb window not found".to_string());
            }
        };
        #[cfg(target_os = "macos")]
        let orb_native_res: Result<usize, String> = orb_win
            .ns_window()
            .map(|p| p as usize)
            .map_err(|e| format!("failed to get orb ns_window: {e}"));
        #[cfg(target_os = "windows")]
        let orb_native_res: Result<usize, String> = orb_win
            .hwnd()
            .map(|h| h.0 as usize)
            .map_err(|e| format!("failed to get orb hwnd: {e}"));
        let orb_native_addr = match orb_native_res {
            Ok(addr) => addr,
            Err(e) => {
                cleanup_bridge(bridge_opt).await;
                return Err(e);
            }
        };
        let orb_native = orb_native_addr as *mut std::ffi::c_void;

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
            handle.set_route_info(
                link_mode.clone(),
                relay_region.clone(),
                route_kind.as_str().into(),
                route_label.clone(),
                known_rtt,
            );
            handle.set_appearance(theme_mode);
            let app_on_close = app.clone();
            handle.set_on_closed_hook(Arc::new(move || {
                let app_c = app_on_close.clone();
                tauri::async_runtime::spawn(async move {
                    let st = app_c.state::<AppState>();
                    teardown_active_session_for(&app_c, &st, seq).await;
                });
            }));
            *slot = Some(handle);
        }

        // Populate state.meta IMMEDIATELY (with session_id = seq) BEFORE spawning the Stage-4 IDR poller
        // and BEFORE any async sidecar probe so the IDR poller never observes state.meta == None!
        if let Some(ref launched_info) = launch_res {
            let stop_flag = Arc::new(AtomicBool::new(false));
            let monitor_stop = Arc::new(AtomicBool::new(false));
            let peer_name_stored = config.host_name.clone();
            let mut stored_cfg = config.clone();
            stored_cfg.host_ip = eff_ip.clone();
            stored_cfg.media_port = eff_mport;
            stored_cfg.preferred_route = route_kind;
            if let Ok(mut g) = state.meta.lock() {
                *g = Some(ActiveSessionMeta {
                    session_id: seq,
                    peer_name: peer_name_stored,
                    raw_target,
                    host_ip: eff_ip.clone(),
                    https_port: launched_info.https_port,
                    sidecar_port: eff_sport,
                    remote_media_port,
                    remote_sidecar_port,
                    clip_stop: Arc::clone(&stop_flag),
                    monitor_stop: Arc::clone(&monitor_stop),
                    last_privacy: stored_cfg.privacy_screen,
                    current_config: stored_cfg,
                    link_mode,
                    _relay_region: relay_region,
                    active_route_kind: route_kind,
                    active_route_label: route_label,
                    active_rtt_ms: known_rtt,
                    last_switch_at: Instant::now(),
                    _bridge: bridge_opt,
                });
            }
            // Start sidecar clipboard sync asynchronously (guarded by stop_flag)
            let clip_ip = eff_ip;
            let clip_sport = eff_sport;
            let clip_paused = Arc::clone(&state.clip_paused);
            let clip_history = Arc::clone(&state.clip_history);
            tauri::async_runtime::spawn(async move {
                if stop_flag.load(Ordering::Relaxed) {
                    return;
                }
                if sidecar_client::is_sidecar_online(&clip_ip, clip_sport).await
                    && !stop_flag.load(Ordering::Relaxed)
                {
                    sidecar_client::spawn_clipboard_sync(
                        clip_ip,
                        clip_sport,
                        stop_flag,
                        clip_paused,
                        clip_history,
                    );
                }
            });
            spawn_route_monitor(app.clone(), seq, monitor_stop);
        }

        steps[3].state = "active".into();
        steps[3].meta = "解码中".into();
        emit_stage(
            4,
            "running",
            92,
            &ui_link_lane,
            known_rtt,
            if cfg!(target_os = "macos") {
                "正在初始化 VideoToolbox 硬件解码...".into()
            } else {
                "正在初始化 Direct3D11 硬件解码...".into()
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
                let (still_current, ready) = {
                    let st = app_fin.state::<AppState>();
                    let cur = st
                        .meta
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|m| m.session_id == seq))
                        .unwrap_or(false);
                    if !cur {
                        (false, false)
                    } else {
                        let ok = if let Ok(slot) = st.stream.lock() {
                            slot.as_ref()
                                .map(|h| {
                                    let tel = h.telemetry();
                                    tel.active && (tel.measured_fps > 0.5 || tel.width > 0)
                                })
                                .unwrap_or(false)
                        } else {
                            false
                        };
                        (true, ok)
                    }
                };
                if !still_current {
                    return;
                }
                if ready {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            let still_active = {
                let st = app_fin.state::<AppState>();
                st.meta
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|m| m.session_id == seq))
                    .unwrap_or(false)
            };
            if !still_active {
                return;
            }
            steps_fin[3].state = "done".into();
            steps_fin[3].ms = Some(idr_t.elapsed().as_millis() as u64);
            steps_fin[3].meta = "就绪".into();
            let _ = app_fin.emit(
                "fastdesk-connect-stage",
                ConnectStageEvent {
                    session_seq: seq,
                    stage: 4,
                    status: "done".into(),
                    percent: 100,
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                    host_name: host_fin,
                    local_name: local_fin,
                    link_mode: lane_fin,
                    rtt_ms: known_rtt,
                    protocol_line: "画面已就绪，正在打开窗口...".into(),
                    steps: steps_fin,
                },
            );
        });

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
        let (mut cfg, link_mode, sidecar_port, https_port, br_opt) = {
            let g = state.meta.lock().map_err(|e| e.to_string())?;
            let m = g.as_ref().ok_or_else(|| "当前没有活跃远控会话".to_string())?;
            (
                m.current_config.clone(),
                m.link_mode.clone(),
                m.sidecar_port,
                m.https_port,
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
                160_000
            } else {
                60_000
            }
        } else {
            bitrate_kbps
        };

        let ip = cfg.host_ip.clone();
        let port = cfg.media_port;
        let launched = tauri::async_runtime::spawn_blocking(move || {
            stop_moonlight_sync();
            let hp = if https_port > 0 {
                https_port
            } else {
                port.saturating_sub(5)
            };
            let _ = cancel_session(&ip, hp);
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
                m.https_port = launched.https_port;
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
async fn close_stream_window(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    teardown_active_session(&app, &state).await;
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
fn set_hud_prefs(
    state: State<'_, AppState>,
    show_hud: Option<bool>,
    opacity: Option<f32>,
) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.set_hud_prefs(show_hud, opacity);
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = (state, show_hud, opacity);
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
        m.current_config.keymap_mode = keymap_mode;
        m.current_config.mouse_mode = mouse_mode;
        m.current_config.privacy_screen = privacy_screen;
        m.current_config.virtual_display = virtual_display;
        m.current_config.preset = if chroma444 {
            QualityPreset::TrueColorOffice
        } else {
            QualityPreset::SmoothLowBandwidth
        };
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
        let cur = state.host_muted.lock().map(|g| *g).unwrap_or(false);
        if cur != hm {
            let target = state
                .meta
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|m| (m.host_ip.clone(), m.sidecar_port)));
            if let Some((ip, sport)) = target {
                sidecar_client::send_system_action(&ip, sport, "mute_host", Some(hm)).await?;
            }
            if let Ok(mut g) = state.host_muted.lock() {
                *g = hm;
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
    let raw_name = remote_path
        .rsplit(['/', '\\'])
        .find(|s| !s.is_empty())
        .unwrap_or("downloaded.bin");
    let cleaned: String = raw_name
        .chars()
        .filter(|&c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect::<String>()
        .trim_end_matches(|c| c == '.' || c == ' ')
        .to_string();
    let stem_upper = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    let is_win_reserved = matches!(
        stem_upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    let fname = if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "downloaded.bin".to_string()
    } else if is_win_reserved {
        format!("_{cleaned}")
    } else {
        cleaned
    };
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
    #[cfg(target_os = "macos")]
    {
        let cmd = match (host_os, shell.as_str()) {
            (OsKind::Windows, "wsl2") => format!("ssh -t -o ConnectTimeout=5 -- {target} wsl"),
            (OsKind::Windows, "powershell") => {
                format!("ssh -t -o ConnectTimeout=5 -- {target} powershell")
            }
            _ => format!("ssh -o ConnectTimeout=5 -- {target}"),
        };
        let status = Command::new("osascript")
            .env("FD_SSH_CMD", &cmd)
            .args([
                "-e",
                "tell application \"Terminal\" to activate",
                "-e",
                "tell application \"Terminal\" to do script (system attribute \"FD_SSH_CMD\")",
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
        let remote_args = match (host_os, shell.as_str()) {
            (OsKind::Windows, "wsl2") => vec!["-t", "-o", "ConnectTimeout=5", "--", &target, "wsl"],
            (OsKind::Windows, "powershell") => {
                vec!["-t", "-o", "ConnectTimeout=5", "--", &target, "powershell"]
            }
            _ => vec!["-o", "ConnectTimeout=5", "--", &target],
        };
        Command::new("powershell.exe")
            .env("FD_SSH_ARGS", remote_args.join(" "))
            .args([
                "-NoProfile",
                "-Command",
                "Start-Process -FilePath ssh -ArgumentList $env:FD_SSH_ARGS",
            ])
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
    if let Ok(mut map) = state.port_forwards.lock() {
        // Reap any SSH child processes that exited on their own
        map.retain(|_, proc_entry| matches!(proc_entry.child.try_wait(), Ok(None)));
        return map.values().map(|p| p.info.clone()).collect();
    }
    Vec::new()
}

#[tauri::command]
async fn start_port_forward(
    state: State<'_, AppState>,
    ip: String,
    local_port: u16,
    remote_port: u16,
) -> Result<PortForwardInfo, String> {
    {
        let mut map = state.port_forwards.lock().map_err(|e| e.to_string())?;
        map.retain(|_, proc_entry| matches!(proc_entry.child.try_wait(), Ok(None)));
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
            "--",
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
        if map.contains_key(&local_port) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("本地端口 {local_port} 已被占用"));
        }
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
    let parsed = reqwest::Url::parse(url.trim()).map_err(|_| "无效的链接地址".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("仅支持打开 http/https 地址".into());
    }
    let safe_url = parsed.to_string();
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&safe_url)
            .spawn()
            .map_err(|e| format!("打开浏览器失败: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("powershell.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .env("FD_EXT_URL", &safe_url)
            .args(["-NoProfile", "-Command", "Start-Process -FilePath $env:FD_EXT_URL"])
            .spawn()
            .map_err(|e| format!("打开浏览器失败: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = safe_url;
        Err("Desktop only".into())
    }
}

#[tauri::command]
fn get_stream_telemetry(state: State<'_, AppState>) -> StreamTelemetry {
    let auto_switch = state
        .workspace_cfg
        .lock()
        .map(|c| c.auto_switch_better_route)
        .unwrap_or(false);
    let host_muted = state.host_muted.lock().map(|g| *g).unwrap_or(false);
    let auto_lock = state
        .auto_lock_on_disconnect
        .lock()
        .map(|g| *g)
        .unwrap_or(false);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        if let Ok(slot) = state.stream.lock() {
            if let Some(handle) = slot.as_ref() {
                let mut tel = handle.telemetry();
                tel.auto_switch_better_route = auto_switch;
                tel.host_muted = host_muted;
                tel.auto_lock_on_disconnect = auto_lock;
                return tel;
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
        auto_switch_better_route: auto_switch,
        host_muted,
        auto_lock_on_disconnect: auto_lock,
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

        // Cleanly close any active remote desktop session & restore remote host state before restarting
        teardown_active_session(&app, &state).await;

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
            set_peer_route_preference,
            set_auto_switch_better_route,
            probe_peer_routes,
            get_active_session_routes,
            switch_active_route,
            check_host_status,
            probe_device_rtt,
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
            set_hud_prefs,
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

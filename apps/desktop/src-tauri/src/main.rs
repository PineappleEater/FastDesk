#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod sidecar_client;

use base64::Engine;
use fastdesk_moonlight_client::{
    cancel_session, fetch_server_info, generate_pin, launch_desktop_session, pair_with_host,
    HostServerInfo,
};
use fastdesk_proto::{
    KeymapMode, MouseMode, OsKind, PeerDevice, QualityPreset, StreamConfig, StreamTelemetry,
};
use fastdesk_transport::{discover_tailscale_peers, get_tailscale_relay_summary};
use serde::Serialize;
use serde_json::{json, Value};
use sidecar_client::ClipHistoryEntry;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};

#[cfg(target_os = "macos")]
use fastdesk_render_mac::{
    get_main_screen_pixels, send_special_combo as mac_send_special_combo, set_nswindow_appearance,
    stop_moonlight_sync, MacStreamHandle,
};

struct ActiveSessionMeta {
    host_ip: String,
    sidecar_port: u16,
    clip_stop: Arc<AtomicBool>,
    last_privacy: bool,
    current_config: StreamConfig,
    link_mode: String,
    _relay_region: String,
}

#[derive(Clone, Serialize)]
struct PortForwardInfo {
    id: String,
    host_ip: String,
    local_port: u16,
    remote_port: u16,
    active: bool,
}

struct PortForwardProc {
    info: PortForwardInfo,
    child: Child,
}

struct AppState {
    #[cfg(target_os = "macos")]
    stream: Mutex<Option<MacStreamHandle>>,
    session_op_lock: tauri::async_runtime::Mutex<()>,
    meta: Mutex<Option<ActiveSessionMeta>>,
    peer_links: Mutex<HashMap<String, (String, String)>>,
    theme_mode: Mutex<i32>,
    clip_paused: Arc<AtomicBool>,
    clip_history: Arc<Mutex<Vec<ClipHistoryEntry>>>,
    host_muted: Mutex<bool>,
    auto_lock_on_disconnect: Mutex<bool>,
    port_forwards: Mutex<HashMap<u16, PortForwardProc>>,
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
    }
}

fn parse_theme_int(theme: &str) -> i32 {
    match theme.trim().to_lowercase().as_str() {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    }
}

fn default_ssh_target(ip: &str, os: Option<OsKind>) -> String {
    let user = match os {
        Some(OsKind::Windows) => "Alex".to_string(),
        _ => {
            if ip == "100.126.239.125" {
                "Alex".to_string()
            } else {
                std::env::var("USER").unwrap_or_else(|_| "Alex".into())
            }
        }
    };
    format!("{user}@{ip}")
}

#[tauri::command]
async fn discover_devices(state: State<'_, AppState>) -> Result<Vec<PeerDevice>, String> {
    let list = tauri::async_runtime::spawn_blocking(discover_tailscale_peers)
        .await
        .unwrap_or_default();
    if let Ok(mut map) = state.peer_links.lock() {
        for d in &list {
            map.insert(d.ip.clone(), (d.link_mode.clone(), d.relay_region.clone()));
        }
    }
    Ok(list)
}

#[tauri::command]
async fn check_host_status(ip: String, media_port: u16) -> Result<HostServerInfo, String> {
    tauri::async_runtime::spawn_blocking(move || fetch_server_info(&ip, media_port))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn generate_pair_pin() -> String {
    generate_pin()
}

#[tauri::command]
async fn pair_host(ip: String, media_port: u16, pin: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || pair_with_host(&ip, media_port, &pin))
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
                set_nswindow_appearance(ns, mode);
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
    #[cfg(target_os = "macos")]
    {
        get_main_screen_pixels()
    }
    #[cfg(not(target_os = "macos"))]
    {
        (2560, 1600)
    }
}

#[tauri::command]
async fn get_network_status() -> Value {
    let (region, active) = tauri::async_runtime::spawn_blocking(get_tailscale_relay_summary)
        .await
        .unwrap_or_else(|_| ("sg-own".into(), false));
    json!({
        "relay_region": region,
        "relay_label": if region == "sg-own" { "Singapore (sg-own)" } else { "Tailscale Relay" },
        "relay_ip": "52.220.1.233",
        "active": active,
    })
}

#[tauri::command]
async fn fetch_host_preview(
    ip: String,
    sidecar_port: u16,
    refresh: Option<bool>,
) -> Result<Value, String> {
    sidecar_client::fetch_preview(&ip, sidecar_port, refresh.unwrap_or(false), 960).await
}

#[tauri::command]
async fn open_stream_window(
    app: AppHandle,
    state: State<'_, AppState>,
    mut config: StreamConfig,
) -> Result<String, String> {
    #[cfg(target_os = "macos")]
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
        let ip = config.host_ip.clone();
        let port = config.media_port;
        let sidecar_port = 27995u16;

        let (link_mode, relay_region) = state
            .peer_links
            .lock()
            .ok()
            .and_then(|m| m.get(&ip).cloned())
            .unwrap_or_else(|| ("direct".into(), "sg-own".into()));

        // Auto bitrate adapts to direct vs Singapore relay so relay stays smooth and frugal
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

        let ip_chk = ip.clone();
        let info_opt = tauri::async_runtime::spawn_blocking(move || fetch_server_info(&ip_chk, port))
            .await
            .map_err(|e| e.to_string())?
            .ok();

        let launch_res = if let Some(info) = info_opt {
            if !info.paired {
                if sidecar_client::is_sidecar_managed(&ip, sidecar_port).await {
                    sidecar_client::auto_pair_via_sidecar(&ip, port, sidecar_port, "FastDesk-Mac")
                        .await?;
                } else {
                    return Err("NOT_PAIRED".to_string());
                }
            }
            sidecar_client::set_remote_privacy(&ip, sidecar_port, config.privacy_screen).await;

            let ip_launch = ip.clone();
            let launched = tauri::async_runtime::spawn_blocking(move || {
                launch_desktop_session(&ip_launch, port, w, h, fps, effective_bitrate, vd)
            })
            .await
            .map_err(|e| e.to_string())??;
            Some(launched)
        } else {
            None
        };

        let orb_win = app
            .get_webview_window("orb")
            .ok_or_else(|| "orb window not found".to_string())?;
        let orb_ns = orb_win
            .ns_window()
            .map_err(|e| format!("failed to get orb ns_window: {e}"))?;

        let title = format!("FastDesk · {}", config.host_name);
        let theme_mode = state.theme_mode.lock().map(|g| *g).unwrap_or(0);

        let _ = state.take_stop_meta();
        if let Ok(mut g) = state.host_muted.lock() {
            *g = false;
        }
        if let Ok(mut g) = state.auto_lock_on_disconnect.lock() {
            *g = false;
        }

        {
            let mut slot = state.stream.lock().map_err(|e| e.to_string())?;
            slot.take();

            let handle = MacStreamHandle::open(
                &title,
                config.host_name.clone(),
                config.host_os,
                1280.0,
                820.0,
                orb_ns,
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

        if launch_res.is_some() && sidecar_client::is_sidecar_managed(&ip, sidecar_port).await {
            let stop_flag = Arc::new(AtomicBool::new(false));
            sidecar_client::spawn_clipboard_sync(
                ip.clone(),
                sidecar_port,
                Arc::clone(&stop_flag),
                Arc::clone(&state.clip_paused),
                Arc::clone(&state.clip_history),
            );
            if let Ok(mut g) = state.meta.lock() {
                *g = Some(ActiveSessionMeta {
                    host_ip: ip,
                    sidecar_port,
                    clip_stop: stop_flag,
                    last_privacy: config.privacy_screen,
                    current_config: config,
                    link_mode,
                    _relay_region: relay_region,
                });
            }
        }

        Ok(if launch_res.is_some() {
            "live_stream".into()
        } else {
            "local_metal".into()
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, state, config);
        Err("Windows native D3D11 stream window will be added in Stage 2".into())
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
    #[cfg(target_os = "macos")]
    {
        let _op_guard = state.session_op_lock.lock().await;
        let (mut cfg, link_mode, sidecar_port) = {
            let g = state.meta.lock().map_err(|e| e.to_string())?;
            let m = g.as_ref().ok_or_else(|| "当前没有活跃远控会话".to_string())?;
            (m.current_config.clone(), m.link_mode.clone(), m.sidecar_port)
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
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (state, width, height, fps, bitrate_kbps, chroma444, virtual_display);
        Err("macOS only".into())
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

    #[cfg(target_os = "macos")]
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
    #[cfg(target_os = "macos")]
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
    #[cfg(target_os = "macos")]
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
    #[cfg(target_os = "macos")]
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
    #[cfg(target_os = "macos")]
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
    #[cfg(target_os = "macos")]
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
    #[cfg(target_os = "macos")]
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
            #[cfg(target_os = "macos")]
            mac_send_special_combo(0);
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
            #[cfg(target_os = "macos")]
            mac_send_special_combo(1);
            Ok(())
        }
        "show_desktop" => {
            #[cfg(target_os = "macos")]
            mac_send_special_combo(2);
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
            #[cfg(target_os = "macos")]
            mac_send_special_combo(3);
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
    ip: String,
    sidecar_port: u16,
    percent: u32,
) -> Result<Value, String> {
    sidecar_client::set_display_scale(&ip, sidecar_port, percent).await
}

#[tauri::command]
async fn list_remote_files(
    ip: String,
    sidecar_port: u16,
    path: Option<String>,
) -> Result<Value, String> {
    sidecar_client::list_remote_files(&ip, sidecar_port, path).await
}

#[tauri::command]
async fn upload_local_file(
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
    sidecar_client::upload_remote_file(&ip, sidecar_port, &remote_dir, &fname, bytes).await
}

#[tauri::command]
async fn upload_file_bytes(
    ip: String,
    sidecar_port: u16,
    remote_dir: String,
    filename: String,
    bytes: Vec<u8>,
) -> Result<Value, String> {
    sidecar_client::upload_remote_file(&ip, sidecar_port, &remote_dir, &filename, bytes).await
}

#[tauri::command]
async fn download_remote_file(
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
    sidecar_client::download_remote_file(&ip, sidecar_port, &remote_path, &dest).await?;
    Ok(dest.to_string_lossy().to_string())
}

#[tauri::command]
fn open_remote_terminal(ip: String, host_os: OsKind, shell: String) -> Result<(), String> {
    let target = default_ssh_target(&ip, Some(host_os));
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
    #[cfg(not(target_os = "macos"))]
    {
        let _ = cmd;
        Err("macOS only".into())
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
    sidecar_client::push_clipboard_payload(&ip, sidecar_port, &payload).await
}

#[tauri::command]
fn list_port_forwards(state: State<'_, AppState>) -> Vec<PortForwardInfo> {
    let Ok(mut map) = state.port_forwards.lock() else {
        return Vec::new();
    };
    map.retain(|_, proc_entry| matches!(proc_entry.child.try_wait(), Ok(None)));
    let mut out: Vec<PortForwardInfo> = map.values().map(|p| p.info.clone()).collect();
    out.sort_by_key(|p| p.local_port);
    out
}

#[tauri::command]
async fn start_port_forward(
    state: State<'_, AppState>,
    ip: String,
    remote_port: u16,
    local_port: u16,
) -> Result<PortForwardInfo, String> {
    if local_port == 0 || remote_port == 0 {
        return Err("端口号必须在 1..65535 之间".into());
    }
    {
        let mut map = state.port_forwards.lock().map_err(|e| e.to_string())?;
        map.retain(|_, p| matches!(p.child.try_wait(), Ok(None)));
        if map.contains_key(&local_port) {
            return Err(format!("本地端口 {local_port} 已在转发中"));
        }
    }

    let target = default_ssh_target(&ip, Some(OsKind::Windows));
    let spec = format!("127.0.0.1:{local_port}:127.0.0.1:{remote_port}");
    let mut child = Command::new("ssh")
        .args([
            "-N",
            "-T",
            "-o",
            "BatchMode=yes",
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
            return Err(format!(
                "端口转发退出 ({status}): {}",
                err_msg.trim()
            ));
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
    #[cfg(not(target_os = "macos"))]
    {
        let _ = url;
        Err("macOS only".into())
    }
}

#[tauri::command]
fn get_stream_telemetry(state: State<'_, AppState>) -> StreamTelemetry {
    #[cfg(target_os = "macos")]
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

fn main() {
    tauri::Builder::default()
        .manage(AppState {
            #[cfg(target_os = "macos")]
            stream: Mutex::new(None),
            session_op_lock: tauri::async_runtime::Mutex::new(()),
            meta: Mutex::new(None),
            peer_links: Mutex::new(HashMap::new()),
            theme_mode: Mutex::new(0),
            clip_paused: Arc::new(AtomicBool::new(false)),
            clip_history: Arc::new(Mutex::new(Vec::new())),
            host_muted: Mutex::new(false),
            auto_lock_on_disconnect: Mutex::new(false),
            port_forwards: Mutex::new(HashMap::new()),
        })
        .invoke_handler(tauri::generate_handler![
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running FastDesk");
}

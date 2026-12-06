#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod sidecar_client;

use fastdesk_moonlight_client::{
    fetch_server_info, generate_pin, launch_desktop_session, pair_with_host, HostServerInfo,
};
use fastdesk_proto::{
    KeymapMode, MouseMode, OsKind, PeerDevice, QualityPreset, StreamConfig, StreamTelemetry,
};
use fastdesk_transport::discover_tailscale_peers;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};

#[cfg(target_os = "macos")]
use fastdesk_render_mac::MacStreamHandle;

struct ActiveSessionMeta {
    host_ip: String,
    sidecar_port: u16,
    clip_stop: Arc<AtomicBool>,
    last_privacy: bool,
}

struct AppState {
    #[cfg(target_os = "macos")]
    stream: Mutex<Option<MacStreamHandle>>,
    meta: Mutex<Option<ActiveSessionMeta>>,
}

impl AppState {
    fn stop_meta(&self) {
        if let Ok(mut g) = self.meta.lock() {
            if let Some(m) = g.take() {
                m.clip_stop.store(true, Ordering::Relaxed);
            }
        }
    }
}

#[tauri::command]
async fn discover_devices() -> Vec<PeerDevice> {
    tauri::async_runtime::spawn_blocking(discover_tailscale_peers)
        .await
        .unwrap_or_default()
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
async fn open_stream_window(
    app: AppHandle,
    state: State<'_, AppState>,
    config: StreamConfig,
) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let chroma444 = matches!(config.preset, QualityPreset::TrueColorOffice);
        let ip = config.host_ip.clone();
        let port = config.media_port;
        let sidecar_port = 27995u16;
        let w = config.width;
        let h = config.height;
        let fps = config.fps;
        let br = config.bitrate_kbps;
        let vd = config.virtual_display;

        // 1. Check host serverinfo
        let ip_chk = ip.clone();
        let info_opt = tauri::async_runtime::spawn_blocking(move || fetch_server_info(&ip_chk, port))
            .await
            .map_err(|e| e.to_string())?
            .ok();

        let launch_res = if let Some(info) = info_opt {
            // 2. If unpaired, attempt zero-browser auto-pair via FastDesk Sidecar first!
            if !info.paired {
                if sidecar_client::is_sidecar_managed(&ip, sidecar_port).await {
                    sidecar_client::auto_pair_via_sidecar(&ip, port, sidecar_port, "FastDesk-Mac")
                        .await?;
                } else {
                    return Err("NOT_PAIRED".to_string());
                }
            }
            // 3. Apply initial privacy preference via Sidecar if available
            sidecar_client::set_remote_privacy(&ip, sidecar_port, config.privacy_screen).await;

            // 4. Launch live Desktop session
            let ip_launch = ip.clone();
            let launched = tauri::async_runtime::spawn_blocking(move || {
                launch_desktop_session(&ip_launch, port, w, h, fps, br, vd)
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

        state.stop_meta();
        {
            let mut slot = state.stream.lock().map_err(|e| e.to_string())?;
            slot.take();

            let handle = MacStreamHandle::open(
                &title,
                config.host_name,
                config.host_os,
                1280.0,
                820.0,
                orb_ns,
                config.keymap_mode,
                config.mouse_mode,
                config.privacy_screen,
                config.virtual_display,
                chroma444,
                launch_res.as_ref(),
            );
            *slot = Some(handle);
        }

        // Start bidirectional text + image clipboard sync over Sidecar
        if launch_res.is_some() && sidecar_client::is_sidecar_managed(&ip, sidecar_port).await {
            let stop_flag = Arc::new(AtomicBool::new(false));
            sidecar_client::spawn_clipboard_sync(ip.clone(), sidecar_port, Arc::clone(&stop_flag));
            if let Ok(mut g) = state.meta.lock() {
                *g = Some(ActiveSessionMeta {
                    host_ip: ip,
                    sidecar_port,
                    clip_stop: stop_flag,
                    last_privacy: config.privacy_screen,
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
fn close_stream_window(state: State<'_, AppState>) -> Result<(), String> {
    state.stop_meta();
    #[cfg(target_os = "macos")]
    {
        let mut slot = state.stream.lock().map_err(|e| e.to_string())?;
        slot.take();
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
            meta: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            discover_devices,
            check_host_status,
            generate_pair_pin,
            pair_host,
            open_stream_window,
            close_stream_window,
            set_orb_expanded,
            toggle_fullscreen,
            move_stream_window,
            update_stream_options,
            get_stream_telemetry,
            local_os,
        ])
        .run(tauri::generate_context!())
        .expect("error while running FastDesk");
}

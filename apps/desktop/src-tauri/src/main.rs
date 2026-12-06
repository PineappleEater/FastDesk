#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use fastdesk_moonlight_client::{
    fetch_server_info, generate_pin, launch_desktop_session, pair_with_host, HostServerInfo,
};
use fastdesk_proto::{
    KeymapMode, MouseMode, OsKind, PeerDevice, QualityPreset, StreamConfig, StreamTelemetry,
};
use fastdesk_transport::discover_tailscale_peers;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

#[cfg(target_os = "macos")]
use fastdesk_render_mac::MacStreamHandle;

struct AppState {
    #[cfg(target_os = "macos")]
    stream: Mutex<Option<MacStreamHandle>>,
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

        // Try launching real Apollo/Sunshine session on remote hosts
        let ip = config.host_ip.clone();
        let port = config.media_port;
        let w = config.width;
        let h = config.height;
        let fps = config.fps;
        let br = config.bitrate_kbps;
        let vd = config.virtual_display;

        let launch_res = tauri::async_runtime::spawn_blocking(move || {
            match fetch_server_info(&ip, port) {
                Ok(info) => {
                    if !info.paired {
                        return Err("NOT_PAIRED".to_string());
                    }
                    launch_desktop_session(&ip, port, w, h, fps, br, vd).map(Some)
                }
                // Host has no Apollo server running (e.g. local self test) -> open local 120Hz Metal window
                Err(_) => Ok(None),
            }
        })
        .await
        .map_err(|e| e.to_string())??;

        let orb_win = app
            .get_webview_window("orb")
            .ok_or_else(|| "orb window not found".to_string())?;
        let orb_ns = orb_win
            .ns_window()
            .map_err(|e| format!("failed to get orb ns_window: {e}"))?;

        let title = format!("FastDesk · {}", config.host_name);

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
fn update_stream_options(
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

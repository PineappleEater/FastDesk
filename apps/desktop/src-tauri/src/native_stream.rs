//! Platform bindings stay here. Only the window controls are type-erased.
use super::AppState;
use fastdesk_render_api::NativeStreamHandle;
use tauri::AppHandle;

#[cfg(target_os = "macos")]
pub(super) use fastdesk_render_mac::{
    get_main_screen_pixels, probe_local_decoder_caps,
    send_special_combo as native_send_special_combo, stop_moonlight_sync,
    MacAuxStreamHandle as PlatformAuxStream, MacStreamHandle as PlatformStream,
};
#[cfg(target_os = "windows")]
pub(super) use fastdesk_render_win::{
    get_main_screen_pixels, probe_local_decoder_caps,
    send_special_combo as native_send_special_combo, stop_moonlight_sync,
    WinAuxStreamHandle as PlatformAuxStream, WinStreamHandle as PlatformStream,
};

#[cfg(any(target_os = "macos", target_os = "windows"))]
use tauri::{Emitter, Manager};

#[cfg(target_os = "macos")]
fn native_address(window: &tauri::WebviewWindow) -> Result<usize, String> {
    window
        .ns_window()
        .map(|p| p as usize)
        .map_err(|e| format!("failed to get NSWindow: {e}"))
}
#[cfg(target_os = "windows")]
fn native_address(window: &tauri::WebviewWindow) -> Result<usize, String> {
    window
        .hwnd()
        .map(|h| h.0 as usize)
        .map_err(|e| format!("failed to get HWND: {e}"))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn orb_address(app: &AppHandle) -> Result<usize, String> {
    let window = app
        .get_webview_window("orb")
        .ok_or_else(|| "orb window not found".to_string())?;
    native_address(&window)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) struct StreamWindow<'a> {
    pub title: String,
    pub host_os: fastdesk_proto::OsKind,
    pub display_mode: fastdesk_proto::DisplayMode,
    pub privacy_screen: bool,
    pub virtual_display: bool,
    pub chroma444: bool,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub link_mode: String,
    pub relay_region: String,
    pub route_kind: fastdesk_proto::RouteKind,
    pub route_label: String,
    pub rtt_ms: Option<u32>,
    pub engine: &'static str,
    pub launch: Option<&'a fastdesk_moonlight_client::LaunchSessionInfo>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl StreamWindow<'_> {
    pub(super) fn open(
        self,
        app: &AppHandle,
        state: &AppState,
        config: &fastdesk_proto::StreamConfig,
    ) -> Result<PlatformStream, String> {
        let orb = orb_address(app)?;
        if let Ok(mut muted) = state.host_muted.lock() {
            *muted = false;
        }
        if let Ok(mut lock) = state.auto_lock_on_disconnect.lock() {
            *lock = false;
        }
        if let Ok(mut hide) = state.hide_local_cursor.lock() {
            *hide = None;
        }
        let handle = PlatformStream::open(
            &self.title,
            config.host_name.clone(),
            self.host_os,
            1280.0,
            820.0,
            orb as *mut std::ffi::c_void,
            config.keymap_mode,
            config.mouse_mode,
            self.privacy_screen,
            self.virtual_display,
            self.chroma444,
            self.link_mode.clone(),
            self.relay_region.clone(),
            self.fps,
            self.bitrate_kbps,
            self.launch,
        );
        handle.set_route_info(
            self.link_mode,
            self.relay_region,
            self.route_kind.as_str().into(),
            self.route_label,
            self.rtt_ms,
        );
        handle.set_display_mode(self.display_mode);
        handle.set_stream_engine(self.engine);
        let theme = state.theme_mode.lock().map(|g| *g).unwrap_or(0);
        handle.set_appearance(theme);
        Ok(handle)
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) fn open_aux_stream(
    title: &str,
    spec: &fastdesk_core_proto::control::StreamSpec,
    host_os: fastdesk_proto::OsKind,
    keymap: fastdesk_proto::KeymapMode,
    input: &super::WindowInput,
    on_closed: std::sync::Arc<dyn Fn() + Send + Sync>,
) -> PlatformAuxStream {
    PlatformAuxStream::open_ex(
        title,
        1160.0,
        720.0,
        spec.width,
        spec.height,
        spec.fps,
        spec.codec != fastdesk_core_proto::wire::VideoCodec::H264,
        spec.chroma444,
        spec.ten_bit,
        input.callback(),
        on_closed,
        host_os,
        keymap,
        spec.color_full_range,
    )
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) fn set_main_appearance(app: &AppHandle, mode: i32) {
    #[cfg(target_os = "macos")]
    use fastdesk_render_mac::set_nswindow_appearance as set_appearance;
    #[cfg(target_os = "windows")]
    use fastdesk_render_win::set_native_window_appearance as set_appearance;

    if let Some(window) = app.get_webview_window("main") {
        if let Ok(address) = native_address(&window) {
            set_appearance(address as *mut std::ffi::c_void, mode);
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) fn set_main_appearance(_: &AppHandle, _: i32) {}
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) fn native_send_special_combo(_: i32) {}
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) fn get_main_screen_pixels() -> (u32, u32) {
    (2560, 1600)
}

impl AppState {
    pub(super) fn with_stream(
        &self,
        update: impl FnOnce(&dyn NativeStreamHandle),
    ) -> Result<(), String> {
        let slot = self.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_deref() {
            update(handle);
        }
        Ok(())
    }

    // The caller holds session_op_lock until the session metadata is published.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(super) fn install_stream(
        &self,
        app: &AppHandle,
        seq: u64,
        handle: Box<dyn NativeStreamHandle>,
    ) -> Result<(), String> {
        use super::teardown_active_session_for;
        use serde_json::json;
        use std::sync::Arc;

        let app_orb = app.clone();
        handle.set_orb_state_hook(Arc::new(move |is_fs, visible| {
            let _ = app_orb.emit_to(
                "orb",
                "fastdesk-orb-state",
                json!({ "is_fullscreen": is_fs, "visible": visible }),
            );
        }));
        let app_on_close = app.clone();
        handle.set_on_closed_hook(Arc::new(move || {
            let app_c = app_on_close.clone();
            tauri::async_runtime::spawn(async move {
                let st = app_c.state::<AppState>();
                teardown_active_session_for(&app_c, &st, seq).await;
            });
        }));
        if let Ok(f) = self.display_filter.lock() {
            handle.set_display_filter(f.0, f.1);
        }
        *self.stream.lock().map_err(|e| e.to_string())? = Some(handle);
        Ok(())
    }
}

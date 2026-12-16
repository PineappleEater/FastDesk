//! T1-4 native Linux prototype. Window controls are shared with the desktop.
//! The network producer queues bounded Annex-B units, never decoded pixels.
//! GTK, WebView, and the JS bridge do not participate in presentation.
#![cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]

mod input;
#[cfg(target_os = "linux")]
mod native;
#[cfg(target_os = "linux")]
mod window;
#[cfg(target_os = "linux")]
pub use window::{LinuxRuntime, LinuxWindows};

use fastdesk_core_proto::control::{CoreInputEvent, LocalDecoderCaps};
use fastdesk_moonlight_client::LaunchSessionInfo;
use fastdesk_proto::{DisplayMode, KeymapMode, MouseMode, OsKind, StreamTelemetry};
use fastdesk_render_api::{
    NativeAuxStreamHandle, NativeMediaFeeder, NativeStreamHandle, NativeVideoFeeder,
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
};

type InputCallback = Arc<dyn Fn(CoreInputEvent) + Send + Sync>;
type Callback = Arc<dyn Fn() + Send + Sync>;
pub type AudioSink = Arc<dyn Fn(&[u8]) + Send + Sync>;
type Shortcut = Arc<dyn Fn(usize) -> bool + Send + Sync>;
type HudHook = Arc<dyn Fn(bool, bool) + Send + Sync>;

/// LocalDecoderCaps assumes H.264. Do not open a session if even that
/// baseline is absent. 4:4:4 8-bit has no verified import path.
pub fn decoder_caps(mask: u32) -> Result<LocalDecoderCaps, &'static str> {
    if mask & 1 == 0 {
        return Err("No usable H.264 DRM PRIME decoder");
    }
    let hevc = mask & 2 != 0;
    let hevc_10bit = hevc && mask & 4 != 0;
    Ok(LocalDecoderCaps {
        hevc,
        hevc_10bit,
        hevc_444: hevc_10bit && mask & 8 != 0,
    })
}

struct Unit {
    data: Vec<u8>,
    pts: i64,
}
#[derive(Default)]
struct Queue {
    bytes: usize,
    frames: VecDeque<Unit>,
    synced: bool,
}
impl Queue {
    // Bound both memory and backlog. Discarding arbitrary P-frames poisons
    // later references. Restart only on a fresh IDR, including after overload.
    const MAX_BYTES: usize = 24 * 1024 * 1024;
    const MAX_FRAMES: usize = 6;
    fn push(&mut self, bytes: &[u8], idr: bool, pts: u64) -> bool {
        if bytes.is_empty() || bytes.len() > Self::MAX_BYTES || pts > i64::MAX as u64 {
            *self = Self::default();
            return true;
        }
        if idr
            || self.frames.len() >= Self::MAX_FRAMES
            || self.bytes + bytes.len() > Self::MAX_BYTES
        {
            *self = Self::default();
        }
        self.synced |= idr;
        if !self.synced {
            return true;
        }
        self.bytes += bytes.len();
        self.frames.push_back(Unit {
            data: bytes.to_vec(),
            pts: pts as i64,
        });
        false
    }
    fn pop(&mut self) -> Option<Unit> {
        let unit = self.frames.pop_front()?;
        self.bytes -= unit.data.len();
        Some(unit)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Format {
    hevc: bool,
    ten_bit: bool,
    chroma444: bool,
    width: u32,
    height: u32,
}

// Serialize callback batches with mode and lifecycle changes. Callbacks may
// re-enter a handle, so never invoke one while holding the state mutex.
enum Delivery {
    Input(InputCallback, Vec<CoreInputEvent>),
    Closed(Callback),
}

struct State {
    pending: VecDeque<Delivery>,
    dispatching: bool,
    telemetry: StreamTelemetry,
    mode: KeymapMode,
    mouse: MouseMode,
    input: input::Input,
    send: Option<InputCallback>,
    audio: Option<AudioSink>,
    on_closed: Option<Callback>,
    shortcut: Option<Shortcut>,
    hud: Option<HudHook>,
    format: Option<Format>,
    generation: u64,
    queue: Queue,
    closed: bool,
    error: Option<String>,
    caps: Option<u32>,
}
impl State {
    fn new(host: OsKind) -> Self {
        Self {
            pending: VecDeque::new(),
            dispatching: false,
            telemetry: StreamTelemetry {
                host_os: Some(host),
                show_hud: true,
                ..Default::default()
            },
            mode: KeymapMode::OfficeSmart,
            mouse: MouseMode::FreeAbsolute,
            input: Default::default(),
            send: None,
            audio: None,
            on_closed: None,
            shortcut: None,
            hud: None,
            format: None,
            generation: 0,
            queue: Default::default(),
            closed: false,
            error: None,
            caps: None,
        }
    }
    fn enqueue(&mut self, events: Vec<CoreInputEvent>) {
        if !events.is_empty() {
            if let Some(send) = self.send.clone() {
                self.pending.push_back(Delivery::Input(send, events));
            }
        }
    }
    fn reset(&mut self) {
        let releases = self.input.reset();
        self.enqueue(releases);
    }
    fn restart(&mut self) {
        self.queue = Queue::default();
        self.generation = self.generation.wrapping_add(1);
        self.telemetry.active = false;
    }
}
struct Shared {
    state: Mutex<State>,
    wake: Callback,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn update(&self, f: impl FnOnce(&mut State)) {
        {
            let mut s = self.lock();
            if s.closed {
                return;
            }
            f(&mut s);
        }
        (self.wake)();
    }
    fn dispatch(&self) {
        let mut state = self.lock();
        if state.dispatching {
            return;
        }
        state.dispatching = true;
        while let Some(batch) = state.pending.pop_front() {
            drop(state);
            match batch {
                Delivery::Input(send, events) => {
                    for event in events {
                        send(event);
                    }
                }
                Delivery::Closed(hook) => hook(),
            }
            state = self.lock();
        }
        state.dispatching = false;
    }
    fn end(&self, by_user: bool) {
        {
            let mut s = self.lock();
            if s.closed {
                return;
            }
            s.closed = true;
            s.restart();
            s.reset();
            if let Some(h) = s.on_closed.take() {
                if by_user {
                    s.pending.push_back(Delivery::Closed(h));
                }
            }
        }
        self.dispatch();
        (self.wake)();
    }
    fn change_mode(&self, f: impl FnOnce(&mut State)) {
        {
            let mut s = self.lock();
            if s.closed {
                return;
            }
            s.reset();
            f(&mut s);
        }
        self.dispatch();
        (self.wake)();
    }
}

#[derive(Clone)]
pub struct LinuxFeeder(Arc<Shared>);
impl NativeVideoFeeder for LinuxFeeder {
    fn submit_video(&self, annexb: &[u8], idr: bool, _frame_id: u32, pts_us: u64) -> bool {
        let (wake, need) = {
            let mut s = self.0.lock();
            if s.closed || s.format.is_none() {
                return true;
            }
            let wake = s.queue.frames.is_empty();
            let need = s.queue.push(annexb, idr, pts_us);
            (wake, need)
        };
        if wake && !need {
            (self.0.wake)();
        }
        need
    }
}
impl NativeMediaFeeder for LinuxFeeder {
    fn submit_audio(&self, opus: &[u8]) {
        let cb = {
            let s = self.0.lock();
            if s.closed || s.telemetry.audio_muted {
                return;
            }
            s.audio.clone()
        };
        if let Some(cb) = cb {
            cb(opus);
        }
    }
}

pub struct LinuxStreamHandle(Arc<Shared>);
pub struct LinuxAuxStreamHandle(LinuxStreamHandle);
impl LinuxStreamHandle {
    /// The embedding application supplies its own Opus audio sink.
    pub fn set_audio_sink(&self, sink: Option<AudioSink>) {
        self.0.lock().audio = sink;
    }
    pub fn close(&self) {
        self.0.end(false);
    }
    /// True only after the first draw and the import probe have completed.
    pub fn ready(&self) -> bool {
        self.0.lock().caps.is_some()
    }
    pub fn is_closed(&self) -> bool {
        self.0.lock().closed
    }
    pub fn set_host_os(&self, os: OsKind) {
        self.0.change_mode(|s| s.telemetry.host_os = Some(os));
    }
    pub fn probe_local_decoder_caps(&self) -> Result<LocalDecoderCaps, &'static str> {
        decoder_caps(self.0.lock().caps.ok_or("Window not ready")?)
    }
    pub fn last_error(&self) -> Option<String> {
        self.0.lock().error.clone()
    }
}
impl Drop for LinuxStreamHandle {
    fn drop(&mut self) {
        self.close()
    }
}
impl NativeAuxStreamHandle for LinuxAuxStreamHandle {
    type Feeder = LinuxFeeder;
    fn feeder(&self) -> LinuxFeeder {
        self.0.core_feeder()
    }
    fn close(&self) {
        self.0.close()
    }
}

impl NativeStreamHandle for LinuxStreamHandle {
    type Feeder = LinuxFeeder;
    fn core_feeder(&self) -> LinuxFeeder {
        LinuxFeeder(self.0.clone())
    }
    // There is no webview child or absolute top-level positioning on Wayland.
    fn resize_orb(&self, expanded: bool, _: f64, _: f64) {
        if expanded {
            self.0.change_mode(|_| {});
        }
    }
    fn set_topbar_dragging(&self, dragging: bool) {
        if dragging {
            self.0.change_mode(|_| {});
        }
    }
    fn move_stream_by(&self, _: f64, _: f64) {}
    fn toggle_fullscreen(&self) {
        self.0
            .change_mode(|s| s.telemetry.is_fullscreen = !s.telemetry.is_fullscreen)
    }
    fn update_options(
        &self,
        keymap: KeymapMode,
        mouse: MouseMode,
        privacy: bool,
        virtual_display: bool,
        _chroma444: bool,
        show: bool,
        muted: bool,
    ) {
        self.0.change_mode(|s| {
            s.mode = keymap;
            s.mouse = mouse;
            let t = &mut s.telemetry;
            t.keymap_mode = format!("{keymap:?}");
            t.mouse_mode = format!("{mouse:?}");
            t.privacy_screen = privacy;
            t.virtual_display = virtual_display;
            t.show_hud = show;
            t.audio_muted = muted;
        });
    }
    fn set_hud_prefs(&self, show: Option<bool>, _: Option<f32>) {
        if let Some(v) = show {
            self.0.change_mode(|s| s.telemetry.show_hud = v);
        }
    }
    fn set_display_filter(&self, _: i32, _: f32) {}
    fn set_appearance(&self, _: i32) {}
    fn set_window_options(&self, _: i32, top: bool, mini: bool, read_only: bool, pin: bool) {
        self.0.change_mode(|s| {
            let t = &mut s.telemetry;
            t.always_on_top = top;
            t.mini_mode = mini;
            t.read_only = read_only;
            t.fs_pin_topbar = pin;
        });
    }
    fn set_topbar_hover(&self, hovered: bool) {
        if hovered {
            self.0.change_mode(|_| {});
        }
    }
    fn restart_stream(
        &self,
        virtual_display: bool,
        _: bool,
        fps: u32,
        kbps: u32,
        _: &LaunchSessionInfo,
    ) {
        self.0.change_mode(|s| {
            s.restart();
            s.telemetry.virtual_display = virtual_display;
            s.telemetry.target_fps = fps;
            s.telemetry.target_bitrate_kbps = kbps;
        });
    }
    fn set_route_info(
        &self,
        link: String,
        region: String,
        kind: String,
        label: String,
        rtt: Option<u32>,
    ) {
        self.0.update(|s| {
            let t = &mut s.telemetry;
            t.link_mode = link;
            t.relay_region = region;
            t.active_route_kind = kind;
            t.active_route_label = label;
            t.active_rtt_ms = rtt;
        });
    }
    fn set_target_bitrate_kbps(&self, kbps: u32) {
        self.0.lock().telemetry.target_bitrate_kbps = kbps;
    }
    fn set_display_mode(&self, mode: DisplayMode) {
        self.0.change_mode(|s| s.telemetry.display_mode = mode);
    }
    fn set_stream_engine(&self, engine: &str) {
        self.0.lock().telemetry.stream_engine = engine.into();
    }
    fn attach_core_session(
        &self,
        width: u32,
        height: u32,
        fps: u32,
        hevc: bool,
        chroma444: bool,
        ten_bit: bool,
        input_cb: InputCallback,
    ) {
        self.0.change_mode(|s| {
            s.restart();
            s.error = None;
            s.send = Some(input_cb);
            s.format = Some(Format {
                hevc,
                ten_bit,
                chroma444,
                width,
                height,
            });
            let t = &mut s.telemetry;
            t.width = width;
            t.height = height;
            t.target_fps = fps;
            t.chroma = if chroma444 { "4:4:4" } else { "4:2:0" }.into();
        });
    }
    fn update_core_rtt(&self, rtt: u32) {
        self.0.lock().telemetry.active_rtt_ms = Some(rtt);
    }
    fn set_on_closed_hook(&self, hook: Callback) {
        self.0.lock().on_closed = Some(hook);
    }
    fn set_display_shortcut_hook(&self, hook: Shortcut) {
        self.0.lock().shortcut = Some(hook);
    }
    fn set_orb_state_hook(&self, hook: HudHook) {
        self.0.lock().hud = Some(hook);
    }
    fn set_hide_local_cursor(&self, hide: bool) {
        self.0.update(|s| s.telemetry.hide_local_cursor = hide);
    }
    fn update_video_size(&self, width: u32, height: u32) {
        self.0.change_mode(|s| {
            s.telemetry.width = width;
            s.telemetry.height = height;
            if let Some(fmt) = s.format.as_mut() {
                fmt.width = width;
                fmt.height = height;
            }
        });
    }
    fn set_core_color_full_range(&self, value: bool) {
        self.0.update(|s| s.telemetry.color_full_range = value);
    }
    fn take_cancel_on_close(&self) -> Option<(String, u16)> {
        None
    }
    fn telemetry(&self) -> StreamTelemetry {
        self.0.lock().telemetry.clone()
    }
}

fn pointer(x: f64, y: f64, win: (u32, u32), video: (u32, u32)) -> Option<CoreInputEvent> {
    let (w, h) = (f64::from(win.0), f64::from(win.1));
    let (vw, vh) = (f64::from(video.0), f64::from(video.1));
    if !x.is_finite()
        || !y.is_finite()
        || w == 0.
        || h == 0.
        || vw == 0.
        || vh == 0.
        || vw > 32767.
        || vh > 32767.
    {
        return None;
    }
    let scale = (w / vw).min(h / vh);
    let axis = |v: f64, screen: f64, size: f64| {
        ((v - (screen - size * scale) * 0.5) / scale).clamp(0., size - 1.) as i16
    };
    Some(CoreInputEvent::MouseMoveAbs {
        x: axis(x, w, vw),
        y: axis(y, h, vh),
        ref_w: video.0 as u16,
        ref_h: video.1 as u16,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    fn handle() -> LinuxStreamHandle {
        LinuxStreamHandle(Arc::new(Shared {
            state: Mutex::new(State::new(OsKind::Windows)),
            wake: Arc::new(|| {}),
        }))
    }
    #[test]
    fn baseline_and_depth_gate() {
        assert!(decoder_caps(14).is_err());
        assert!(!decoder_caps(11).unwrap().hevc_444);
        assert!(decoder_caps(15).unwrap().hevc_444);
        assert!(!decoder_caps(1).unwrap().hevc);
    }
    #[test]
    fn bounded_queue_resync() {
        let mut q = Queue::default();
        assert!(q.push(&[1], false, 0));
        for i in 0..Queue::MAX_FRAMES {
            assert!(!q.push(&[1, 2], i == 0, i as u64));
        }
        assert!(q.push(&[2], false, 6));
        assert!(q.pop().is_none());
        assert!(!q.push(&[7], true, 11));
        let unit = q.pop().unwrap();
        assert_eq!((unit.data, unit.pts), (vec![7], 11));
        assert_eq!(q.bytes, 0);
        assert!(q.push(&[], true, 0));
        assert!(q.push(&[1], true, u64::MAX));
    }
    #[test]
    fn resets_before_switch_and_close_once() {
        let h = handle();
        let count = Arc::new(AtomicUsize::new(0));
        let n = count.clone();
        h.attach_core_session(
            1920,
            1080,
            60,
            false,
            false,
            false,
            Arc::new(move |e| {
                assert_eq!(
                    e,
                    CoreInputEvent::MouseButton {
                        button: 1,
                        down: false
                    }
                );
                n.fetch_add(1, Ordering::SeqCst);
            }),
        );
        h.0.lock().input.button(1, true);
        h.set_window_options(0, false, false, true, false);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let n = count.clone();
        h.set_on_closed_hook(Arc::new(move || {
            n.fetch_add(1, Ordering::SeqCst);
        }));
        let f = h.core_feeder();
        h.0.end(true);
        h.0.end(true);
        h.close();
        assert!(f.submit_video(&[1], true, 2, 0));
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }
    #[test]
    fn auxiliary_programmatic_close_suppresses_callback() {
        let h = handle();
        h.set_on_closed_hook(Arc::new(|| panic!("wrong close")));
        let aux = LinuxAuxStreamHandle(h);
        aux.close();
        aux.0 .0.end(true);
    }
    #[test]
    fn reentrant_close_releases_in_order_before_hook() {
        let h = handle();
        let order = Arc::new(Mutex::new(Vec::new()));
        let weak = Arc::downgrade(&h.0);
        let log = order.clone();
        h.attach_core_session(
            640,
            480,
            30,
            false,
            false,
            false,
            Arc::new(move |e| {
                let CoreInputEvent::MouseButton { button, down } = e else {
                    panic!("unexpected key")
                };
                log.lock()
                    .unwrap()
                    .push(if down { button } else { button + 10 });
                if down {
                    weak.upgrade().unwrap().end(true);
                }
            }),
        );
        let log = order.clone();
        h.set_on_closed_hook(Arc::new(move || log.lock().unwrap().push(99)));
        {
            let mut state = h.0.lock();
            let mut batch = state.input.button(1, true);
            batch.extend(state.input.button(2, true));
            state.enqueue(batch);
        }
        h.0.dispatch();
        assert_eq!(*order.lock().unwrap(), [1, 2, 11, 12, 99]);
    }
    #[test]
    fn letterbox_physical_coordinates() {
        assert_eq!(
            pointer(750., 750., (1500, 1500), (1920, 1080)),
            Some(CoreInputEvent::MouseMoveAbs {
                x: 960,
                y: 540,
                ref_w: 1920,
                ref_h: 1080
            })
        );
        assert!(pointer(0., 0., (0, 1), (2, 3)).is_none());
        assert!(pointer(f64::NAN, 0., (1, 1), (2, 3)).is_none());
    }
}

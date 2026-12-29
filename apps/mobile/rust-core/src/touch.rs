use serde::{Deserialize, Serialize};
use std::collections::HashMap;

mod keys;
pub mod magnet;
mod motion;
mod swipe;
pub use keys::Place;
use motion::PointerMotion;

#[cfg(test)]
mod hand_tests;
#[cfg(test)]
mod trackpad_tests;

pub const BUTTON_ACTION_PRESS: u8 = 0x07;
pub const BUTTON_ACTION_RELEASE: u8 = 0x08;
pub const BUTTON_LEFT: u8 = 0x01;
pub const BUTTON_MIDDLE: u8 = 0x02;
pub const BUTTON_RIGHT: u8 = 0x03;

/// A tap presses the left button at once and lets go after this long. A finger that
/// lands in between keeps the button down, so tap-and-hold drags with a single press.
const TAP_HOLD_MS: u64 = 180;

pub const MOD_SHIFT: u8 = 0x01;
pub const MOD_CTRL: u8 = 0x02;
pub const MOD_ALT: u8 = 0x04;
pub const MOD_META: u8 = 0x08;
pub const MOD_EXTENDED: u8 = 0x10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum TouchMode {
    TrackpadRelative = 0,
    DirectTouch = 1,
    FullTrackpad = 2,
}

impl TouchMode {
    pub fn from_code(code: i32) -> Self {
        match code {
            1 => Self::DirectTouch,
            2 => Self::FullTrackpad,
            _ => Self::TrackpadRelative,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum TouchPhase {
    Began = 0,
    Moved = 1,
    Ended = 2,
    Cancelled = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TouchPoint {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub phase: TouchPhase,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MoonlightInputEvent {
    MouseMoveRel { dx: i16, dy: i16 },
    MouseMoveAbs { x: i16, y: i16, ref_w: i16, ref_h: i16 },
    MouseButton { action: u8, button: u8 },
    HighResScroll { delta_v: i16, delta_h: i16 },
    Keyboard { vk: i16, down: bool, modifiers: u8 },
    ViewportChanged { zoom: f32, pan_x: f32, pan_y: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileShortcut {
    Ctrl,
    Alt,
    Win,
    Esc,
    Tab,
    Del,
    Copy,
    Paste,
    TaskMgr,
    CtrlAltDel,
    WinD,
    WinL,
}

pub fn shortcut_to_events(shortcut: MobileShortcut) -> Vec<MoonlightInputEvent> {
    match shortcut {
        MobileShortcut::Ctrl => vec![
            MoonlightInputEvent::Keyboard { vk: 0xA2, down: true, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0xA2, down: false, modifiers: 0 },
        ],
        MobileShortcut::Alt => vec![
            MoonlightInputEvent::Keyboard { vk: 0xA4, down: true, modifiers: MOD_ALT },
            MoonlightInputEvent::Keyboard { vk: 0xA4, down: false, modifiers: 0 },
        ],
        MobileShortcut::Win => vec![
            MoonlightInputEvent::Keyboard { vk: 0x5B, down: true, modifiers: MOD_META },
            MoonlightInputEvent::Keyboard { vk: 0x5B, down: false, modifiers: 0 },
        ],
        MobileShortcut::Esc => vec![
            MoonlightInputEvent::Keyboard { vk: 0x1B, down: true, modifiers: 0 },
            MoonlightInputEvent::Keyboard { vk: 0x1B, down: false, modifiers: 0 },
        ],
        MobileShortcut::Tab => vec![
            MoonlightInputEvent::Keyboard { vk: 0x09, down: true, modifiers: 0 },
            MoonlightInputEvent::Keyboard { vk: 0x09, down: false, modifiers: 0 },
        ],
        MobileShortcut::Del => vec![
            MoonlightInputEvent::Keyboard { vk: 0x2E, down: true, modifiers: MOD_EXTENDED },
            MoonlightInputEvent::Keyboard { vk: 0x2E, down: false, modifiers: MOD_EXTENDED },
        ],
        MobileShortcut::Copy => vec![
            MoonlightInputEvent::Keyboard { vk: 0xA2, down: true, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0x43, down: true, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0x43, down: false, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0xA2, down: false, modifiers: 0 },
        ],
        MobileShortcut::Paste => vec![
            MoonlightInputEvent::Keyboard { vk: 0xA2, down: true, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0x56, down: true, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0x56, down: false, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0xA2, down: false, modifiers: 0 },
        ],
        MobileShortcut::TaskMgr => vec![
            MoonlightInputEvent::Keyboard { vk: 0xA2, down: true, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0xA0, down: true, modifiers: MOD_CTRL | MOD_SHIFT },
            MoonlightInputEvent::Keyboard { vk: 0x1B, down: true, modifiers: MOD_CTRL | MOD_SHIFT },
            MoonlightInputEvent::Keyboard { vk: 0x1B, down: false, modifiers: MOD_CTRL | MOD_SHIFT },
            MoonlightInputEvent::Keyboard { vk: 0xA0, down: false, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0xA2, down: false, modifiers: 0 },
        ],
        MobileShortcut::CtrlAltDel => vec![
            MoonlightInputEvent::Keyboard { vk: 0xA2, down: true, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0xA4, down: true, modifiers: MOD_CTRL | MOD_ALT },
            MoonlightInputEvent::Keyboard { vk: 0x2E, down: true, modifiers: MOD_CTRL | MOD_ALT },
            MoonlightInputEvent::Keyboard { vk: 0x2E, down: false, modifiers: MOD_CTRL | MOD_ALT },
            MoonlightInputEvent::Keyboard { vk: 0xA4, down: false, modifiers: MOD_CTRL },
            MoonlightInputEvent::Keyboard { vk: 0xA2, down: false, modifiers: 0 },
        ],
        MobileShortcut::WinD => vec![
            MoonlightInputEvent::Keyboard { vk: 0x5B, down: true, modifiers: MOD_META },
            MoonlightInputEvent::Keyboard { vk: 0x44, down: true, modifiers: MOD_META },
            MoonlightInputEvent::Keyboard { vk: 0x44, down: false, modifiers: MOD_META },
            MoonlightInputEvent::Keyboard { vk: 0x5B, down: false, modifiers: 0 },
        ],
        MobileShortcut::WinL => vec![
            MoonlightInputEvent::Keyboard { vk: 0x5B, down: true, modifiers: MOD_META },
            MoonlightInputEvent::Keyboard { vk: 0x4C, down: true, modifiers: MOD_META },
            MoonlightInputEvent::Keyboard { vk: 0x4C, down: false, modifiers: MOD_META },
            MoonlightInputEvent::Keyboard { vk: 0x5B, down: false, modifiers: 0 },
        ],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScrollAxis {
    Both,
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone)]
struct TrackedFinger {
    start_x: f32,
    start_y: f32,
    last_x: f32,
    last_y: f32,
    down_ms: u64,
    moved_beyond_tap: bool,
    /// It landed on a mouse key or on the strip, which are never part of the picture.
    beside: bool,
    motion: PointerMotion,
}

#[derive(Debug, Clone)]
pub struct TouchInputTranslator {
    pub mode: TouchMode,
    pub view_w: f32,
    pub view_h: f32,
    /// The touch surface includes the pad below or beside the video.
    pub input_width: f32,
    pub input_height: f32,
    pub stream_w: u16,
    pub stream_h: u16,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub trackpad_sensitivity: f32,
    /// How far the picture lies past its border because it followed the mouse there. Fingers can only
    /// make this less.
    beyond: (f32, f32),
    /// UIKit points or Android physical pixels per logical point.
    pub trackpad_units_per_point: f32,
    pub scroll_sensitivity: f32,
    pub drag_lock_active: bool,
    /// The computer at the other end is a Mac. Its trackpad swipes differ from those of Windows.
    pub remote_mac: bool,

    /// Fingers about to begin on something else than the picture or the open pad.
    landed: HashMap<u32, Place>,
    keys: HashMap<u32, keys::KeyFinger>,
    /// Touched a key and lifted while one other finger rested on the pad.
    brushed: Option<(u32, keys::KeyFinger)>,
    /// A quick tap on a mouse key keeps its button down until this time.
    key_tap_release: Option<(u8, u64)>,
    swipe: Option<swipe::Swipe>,
    /// The view that the last swipe up or down opened.
    shown: Option<swipe::Way>,
    fingers: HashMap<u32, TrackedFinger>,
    max_fingers_in_gesture: usize,
    // During a drag the original contact owns the remote button. Only the
    // two additional contacts contribute to the local viewport transform.
    drag_owner: Option<u32>,
    drag_anchor: Option<(i16, i16)>,
    drag_offset: (i32, i32),
    two_finger_moved: bool,
    last_two_finger_dist: Option<f32>,
    last_two_finger_mid: Option<(f32, f32)>,
    // Latch the surface at touch-down; crossing the pad boundary mid-scroll
    // must not switch between scrolling a document and moving the viewport.
    pair_on_pad: bool,
    // The first finger landed on the picture, not on a pad. The picture answers
    // like a tablet and a pad like a laptop's.
    on_picture: bool,
    picture_tap: Option<(i16, i16)>,
    // Where the current tap goes instead of the spot under the finger.
    tap_target: Option<(i16, i16)>,
    scroll_axis: ScrollAxis,
    pinch_anchor: Option<(f32, f32, f32)>,
    pinching: bool,
    display_scale: f32,
    last_tap_up_ms: Option<(u64, f32, f32)>,
    // The left button is still down from the last tap until this time.
    tap_release: Option<u64>,
    // This contact landed while it was down: it drags, or taps again.
    second_touch: bool,
    // Persists across Tap 2 even if TAP_HOLD_MS expired before Tap 2 landed.
    follows_recent_tap: bool,
    direct_dragging: bool,
    // A held button can outlive its contact only at the edge of a full pad.
    edge_deadline: Option<u64>,
    edge_pan_ms: u64,
    /// The finger went down in the strip of the full-screen trackpad that scrolls.
    in_scroll_strip: bool,
    // UIKit / ViewConfiguration defaults supplied by the native client.
    hold_ms: u64,
    touch_slop: f32,
    edge_slop: f32,
    double_tap_ms: u64,
    double_tap_slop: f32,
    accum_scroll_v: f32,
    accum_scroll_h: f32,
}

impl TouchInputTranslator {
    pub fn new(mode: TouchMode, view_w: f32, view_h: f32, stream_w: u16, stream_h: u16) -> Self {
        Self {
            mode,
            view_w: view_w.max(1.0),
            view_h: view_h.max(1.0),
            input_width: 0.0,
            input_height: 0.0,
            stream_w: stream_w.max(1),
            stream_h: stream_h.max(1),
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            trackpad_sensitivity: 1.0,
            beyond: (0.0, 0.0),
            trackpad_units_per_point: 1.0,
            scroll_sensitivity: 2.4,
            drag_lock_active: false,
            remote_mac: false,
            landed: HashMap::new(),
            keys: HashMap::new(),
            brushed: None,
            key_tap_release: None,
            swipe: None,
            shown: None,
            fingers: HashMap::new(),
            max_fingers_in_gesture: 0,
            drag_owner: None,
            drag_anchor: None,
            drag_offset: (0, 0),
            two_finger_moved: false,
            last_two_finger_dist: None,
            last_two_finger_mid: None,
            pair_on_pad: false,
            on_picture: false,
            picture_tap: None,
            tap_target: None,
            scroll_axis: ScrollAxis::Both,
            pinch_anchor: None,
            pinching: false,
            display_scale: 1.0,
            last_tap_up_ms: None,
            tap_release: None,
            second_touch: false,
            follows_recent_tap: false,
            direct_dragging: false,
            edge_deadline: None,
            edge_pan_ms: 0,
            in_scroll_strip: false,
            hold_ms: 500,
            touch_slop: 10.0,
            edge_slop: 20.0,
            double_tap_ms: 300,
            double_tap_slop: 48.0,
            accum_scroll_v: 0.0,
            accum_scroll_h: 0.0,
        }
    }

    pub fn set_mode(&mut self, mode: TouchMode) {
        self.mode = mode;
        self.reset_gesture_state();
    }

    pub fn set_mode_releasing(&mut self, mode: TouchMode) -> Vec<MoonlightInputEvent> {
        let mut out = self.release_active_drag_events();
        out.extend(self.end_swipe());
        out.extend(self.release_keys());
        if (mode != self.mode || mode == TouchMode::DirectTouch) && self.drag_lock_active {
            self.drag_lock_active = false;
            out.push(MoonlightInputEvent::MouseButton {
                action: BUTTON_ACTION_RELEASE,
                button: BUTTON_LEFT,
            });
        }
        self.mode = mode;
        self.reset_gesture_state();
        out.shrink_to_fit();
        out
    }

    /// A gesture, not a mouse key, keeps the left button down.
    fn holds_left(&self) -> bool {
        self.direct_dragging || self.second_touch || self.tap_release.is_some()
    }

    fn release_active_drag_events(&mut self) -> Vec<MoonlightInputEvent> {
        let mut out = Vec::new();
        if self.holds_left() && !self.drag_lock_active {
            out.push(left_button(BUTTON_ACTION_RELEASE));
        }
        self.direct_dragging = false;
        self.edge_deadline = None;
        self.tap_release = None;
        self.second_touch = false;
        out
    }

    pub fn set_viewport(&mut self, view_w: f32, view_h: f32, stream_w: u16, stream_h: u16) {
        self.view_w = view_w.max(1.0);
        self.view_h = view_h.max(1.0);
        self.stream_w = stream_w.max(1);
        self.stream_h = stream_h.max(1);
        self.clamp_viewport();
    }

    /// The left mouse key beside a pad goes down or up. Other fingers may already
    /// move the pointer; they continue, but can no longer count as a tap.
    pub fn set_drag_lock(&mut self, enabled: bool) -> Vec<MoonlightInputEvent> {
        if self.drag_lock_active == enabled {
            return Vec::new();
        }
        self.drag_lock_active = enabled;
        let already_held = self.holds_left();
        self.direct_dragging = false;
        self.second_touch = false;
        self.follows_recent_tap = false;
        self.tap_release = None;
        self.edge_deadline = None;
        self.last_tap_up_ms = None;
        self.picture_tap = None;
        self.two_finger_moved = true;
        for finger in self.fingers.values_mut() {
            finger.moved_beyond_tap = true;
        }
        if enabled && already_held {
            return Vec::new();
        }
        vec![left_button(if enabled { BUTTON_ACTION_PRESS } else { BUTTON_ACTION_RELEASE })]
    }

    pub fn reset_zoom(&mut self) -> MoonlightInputEvent {
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        MoonlightInputEvent::ViewportChanged {
            zoom: self.zoom,
            pan_x: self.pan_x,
            pan_y: self.pan_y,
        }
    }

    fn reset_gesture_state(&mut self) {
        self.fingers.clear();
        self.landed.clear();
        self.keys.clear();
        self.brushed = None;
        self.key_tap_release = None;
        self.swipe = None;
        self.shown = None;
        self.drag_owner = None;
        self.drag_anchor = None;
        self.drag_offset = (0, 0);
        self.last_tap_up_ms = None;
        self.max_fingers_in_gesture = 0;
        self.two_finger_moved = false;
        self.last_two_finger_dist = None;
        self.last_two_finger_mid = None;
        self.second_touch = false;
        self.follows_recent_tap = false;
        self.tap_release = None;
        self.direct_dragging = false;
        self.edge_deadline = None;
        self.pair_on_pad = false;
        self.on_picture = false;
        self.picture_tap = None;
        self.tap_target = None;
        self.scroll_axis = ScrollAxis::Both;
        self.pinch_anchor = None;
        self.pinching = false;
        self.accum_scroll_v = 0.0;
        self.accum_scroll_h = 0.0;
    }

    fn fit_rect(&self) -> (f32, f32, f32, f32) {
        let sw = self.stream_w as f32;
        let sh = self.stream_h as f32;
        let scale = (self.view_w / sw).min(self.view_h / sh);
        let fit_w = sw * scale;
        let fit_h = sh * scale;
        let fit_x = (self.view_w - fit_w) * 0.5;
        let fit_y = (self.view_h - fit_h) * 0.5;
        (fit_x, fit_y, fit_w, fit_h)
    }

    fn clamp_viewport(&mut self) {
        self.zoom = self.zoom.clamp(1.0, 5.0);
        if (self.zoom - 1.0).abs() < 0.005 {
            self.zoom = 1.0;
            self.pan_x = 0.0;
            self.pan_y = 0.0;
            self.beyond = (0.0, 0.0);
            return;
        }
        let (_, _, fit_w, fit_h) = self.fit_rect();
        let scaled_w = fit_w * self.zoom;
        let scaled_h = fit_h * self.zoom;
        // Where fingers touch the picture, even a letterboxed edge can be brought to the
        // viewport centre. The full-screen trackpad has no need for that, so its picture
        // stops at the border. Only the mouse takes it further, see `follow`.
        let border = (((scaled_w - self.view_w) * 0.5).max(0.0), ((scaled_h - self.view_h) * 0.5).max(0.0));
        let (max_pan_x, max_pan_y) = if self.mode == TouchMode::FullTrackpad {
            (border.0 + self.beyond.0, border.1 + self.beyond.1)
        } else {
            (scaled_w * 0.5, scaled_h * 0.5)
        };
        self.pan_x = self.pan_x.clamp(-max_pan_x, max_pan_x);
        self.pan_y = self.pan_y.clamp(-max_pan_y, max_pan_y);
        self.beyond = ((self.pan_x.abs() - border.0).max(0.0), (self.pan_y.abs() - border.1).max(0.0));
    }

    /// Moves the picture along with the mouse. An empty strip may appear beside it: at the edge of the
    /// desktop the mouse would otherwise end at the edge of the screen, where nobody sees it.
    pub fn follow(&mut self, pan_x: f32, pan_y: f32) -> MoonlightInputEvent {
        if self.zoom > 1.0 && pan_x.is_finite() && pan_y.is_finite() {
            let (_, _, w, h) = self.fit_rect();
            self.pan_x = pan_x.clamp(-w * self.zoom * 0.5, w * self.zoom * 0.5);
            self.pan_y = pan_y.clamp(-h * self.zoom * 0.5, h * self.zoom * 0.5);
            self.beyond = (self.view_w, self.view_h);
        }
        self.apply_pinch_pan(1.0, 0.0, 0.0)
    }

    pub fn view_to_stream_coords(&self, view_x: f32, view_y: f32) -> (i16, i16) {
        let (fit_x, fit_y, fit_w, fit_h) = self.fit_rect();
        let cx = self.view_w * 0.5;
        let cy = self.view_h * 0.5;
        let ux = cx + (view_x - self.pan_x - cx) / self.zoom;
        let uy = cy + (view_y - self.pan_y - cy) / self.zoom;
        let u = ((ux - fit_x) / fit_w).clamp(0.0, 1.0);
        let v = ((uy - fit_y) / fit_h).clamp(0.0, 1.0);
        let rx = (u * self.stream_w as f32).round().clamp(0.0, self.stream_w as f32) as i16;
        let ry = (v * self.stream_h as f32).round().clamp(0.0, self.stream_h as f32) as i16;
        (rx, ry)
    }

    /// Direct touch has no pad. The full-screen pad covers the picture. A separate
    /// pad lies beside it.
    fn hits_picture(&self, x: f32, y: f32) -> bool {
        match self.mode {
            TouchMode::DirectTouch => true,
            TouchMode::FullTrackpad => false,
            TouchMode::TrackpadRelative => {
                (self.input_width > self.view_w || self.input_height > self.view_h)
                    && x < self.view_w && y < self.view_h
            }
        }
    }

    fn covers(&self, x: f32, y: f32) -> bool {
        let (_, _, w, h) = self.fit_rect();
        (x - self.view_w * 0.5 - self.pan_x).abs() <= w * self.zoom * 0.5
            && (y - self.view_h * 0.5 - self.pan_y).abs() <= h * self.zoom * 0.5
    }

    /// Scrolls the remote page along the picture without moving the viewport.
    /// Enlarged pictures are panned and zoomed with two fingers so single-finger scrolling never conflicts.
    pub fn slide_picture(&mut self, dx: f32, dy: f32) -> Vec<MoonlightInputEvent> {
        let mut out = Vec::new();
        if !dx.is_finite() || !dy.is_finite() {
            return out;
        }
        let units = self.trackpad_units_per_point.clamp(0.5, 8.0);
        if self.scroll_axis != ScrollAxis::Horizontal {
            self.accum_scroll_v += dy / units * self.scroll_sensitivity;
        }
        if self.scroll_axis != ScrollAxis::Vertical {
            self.accum_scroll_h += dx / units * self.scroll_sensitivity;
        }
        out.extend(self.whole_scroll());
        out
    }

    fn whole_scroll(&mut self) -> Option<MoonlightInputEvent> {
        let delta_v = self.accum_scroll_v.trunc() as i16;
        let delta_h = self.accum_scroll_h.trunc() as i16;
        if delta_v == 0 && delta_h == 0 {
            return None;
        }
        self.accum_scroll_v -= delta_v as f32;
        self.accum_scroll_h -= delta_h as f32;
        Some(MoonlightInputEvent::HighResScroll { delta_v, delta_h })
    }

    /// Moves an enlarged picture on after two fingers let go of it, no further than to its border.
    pub fn coast_picture(&mut self, dx: f32, dy: f32) -> Option<MoonlightInputEvent> {
        let (dx, dy) = self.room_for_picture(dx, dy);
        (dx != 0.0 || dy != 0.0).then(|| self.apply_pinch_pan(1.0, dx, dy))
    }

    /// How much of this way an enlarged picture can go before its border comes into view.
    fn room_for_picture(&self, dx: f32, dy: f32) -> (f32, f32) {
        fn take(pan: f32, by: f32, limit: f32) -> f32 {
            let limit = limit.max(0.0);
            if by > 0.0 { by.min((limit - pan).max(0.0)) } else { by.max((-limit - pan).min(0.0)) }
        }
        if self.zoom <= 1.0 || !dx.is_finite() || !dy.is_finite() {
            return (0.0, 0.0);
        }
        let (_, _, w, h) = self.fit_rect();
        (
            take(self.pan_x, dx, (w * self.zoom - self.view_w) * 0.5),
            take(self.pan_y, dy, (h * self.zoom - self.view_h) * 0.5),
        )
    }

    pub fn apply_pinch_pan(&mut self, scale_delta: f32, pan_dx: f32, pan_dy: f32) -> MoonlightInputEvent {
        if scale_delta.is_finite() && scale_delta > 0.0 && pan_dx.is_finite() && pan_dy.is_finite() {
            self.zoom *= scale_delta;
            self.pan_x += pan_dx;
            self.pan_y += pan_y_adjust(pan_dy);
        }
        self.clamp_viewport();
        MoonlightInputEvent::ViewportChanged {
            zoom: self.zoom,
            pan_x: self.pan_x,
            pan_y: self.pan_y,
        }
    }

    pub fn set_gesture_metrics(
        &mut self,
        hold_ms: u64,
        touch_slop: f32,
        edge_slop: f32,
        double_tap_ms: u64,
        double_tap_slop: f32,
        wheel_per_point: f32,
    ) {
        self.hold_ms = hold_ms;
        self.touch_slop = touch_slop;
        self.edge_slop = edge_slop.max(touch_slop);
        self.double_tap_ms = double_tap_ms;
        self.double_tap_slop = double_tap_slop;
        self.scroll_sensitivity = wheel_per_point;
    }

    pub fn set_display_scale(&mut self, scale: f32) {
        self.display_scale = scale.max(1.0);
    }

    pub fn needs_release_tick(&self) -> bool {
        self.edge_deadline.is_some() || self.tap_release.is_some() || self.key_tap_release.is_some()
            || self.swipe.is_some() || self.holds_key(BUTTON_LEFT) || self.holds_key(BUTTON_RIGHT)
            || self.has_resting_key() || self.second_touch
    }

    fn expire_hold(&mut self, now_ms: u64) -> Vec<MoonlightInputEvent> {
        let mut out = if self.edge_deadline.or(self.tap_release).is_some_and(|deadline| now_ms >= deadline) {
            self.release_active_drag_events()
        } else {
            Vec::new()
        };
        if self.key_tap_release.is_some_and(|(_, deadline)| now_ms >= deadline) {
            out.extend(self.flush_key_tap());
        }
        out
    }

    pub fn tick_long_press(&mut self, now_ms: u64) -> Vec<MoonlightInputEvent> {
        let mut out = self.expire_hold(now_ms);
        out.extend(self.press_rested(now_ms));
        self.note_clicks(&out);
        // After a pause on the second touch past the double-tap window, drag lock engages right away.
        let second_hold_ms = self.double_tap_ms.min(self.hold_ms);
        if self.second_touch && self.fingers.len() == 1
            && self.fingers.values().all(|f| now_ms.saturating_sub(f.down_ms) >= second_hold_ms)
        {
            self.second_touch = false;
            self.follows_recent_tap = false;
            self.direct_dragging = true;
        }
        out.extend(self.follow_drag_past_edge(now_ms));
        out
    }

    /// Dragging or selecting near the edge of the view brings in the rest of an enlarged
    /// picture, faster the closer the finger is to the edge.
    fn follow_drag_past_edge(&mut self, now_ms: u64) -> Vec<MoonlightInputEvent> {
        let elapsed = now_ms.saturating_sub(std::mem::replace(&mut self.edge_pan_ms, now_ms)).min(50);
        if !self.on_picture || !self.direct_dragging || self.fingers.len() != 1 || self.zoom <= 1.0 {
            return Vec::new();
        }
        let Some(f) = self.fingers.values().next().filter(|f| f.moved_beyond_tap) else {
            return Vec::new();
        };
        let units = self.trackpad_units_per_point.clamp(0.5, 8.0);
        let (_, _, w, h) = self.fit_rect();
        let step = |at: f32, start: f32, view: f32, picture: f32, pan: f32| {
            let zone = (EDGE_PAN_ZONE * units).min(view * 0.2);
            let limit = ((picture * self.zoom - view) * 0.5).max(0.0);
            // A drag that starts beside the edge and moves away from it must not pan.
            let (depth, room) = if at < zone && at < start.min(zone) {
                (zone - at, (limit - pan).max(0.0))
            } else if at > view - zone && at > start.max(view - zone) {
                (view - zone - at, (-limit - pan).min(0.0))
            } else {
                return 0.0;
            };
            let speed = (depth / zone).clamp(-1.0, 1.0) * EDGE_PAN_SPEED * units;
            let by = speed * elapsed as f32 / 1000.0;
            if by > 0.0 { by.min(room) } else { by.max(room) }
        };
        let (x, y) = (f.last_x, f.last_y);
        let dx = step(x, f.start_x, self.view_w, w, self.pan_x);
        let dy = step(y, f.start_y, self.view_h, h, self.pan_y);
        if dx == 0.0 && dy == 0.0 {
            return Vec::new();
        }
        let moved = self.apply_pinch_pan(1.0, dx, dy);
        let (sx, sy) = self.drag_coords(x, y);
        vec![
            moved,
            MoonlightInputEvent::MouseMoveAbs {
                x: sx,
                y: sy,
                ref_w: self.stream_w as i16,
                ref_h: self.stream_h as i16,
            },
        ]
    }

    /// Before the only finger lifts at `(x, y)`: where its tap would land and how far a small
    /// target may attract it, as fractions of the desktop. `None` when no tap will follow, or
    /// when it repeats the previous one.
    pub fn tap_ahead(&self, x: f32, y: f32) -> Option<(f32, f32, f32)> {
        let f = self.fingers.values().next()?;
        if self.fingers.len() != 1 || self.max_fingers_in_gesture != 1 || !self.on_picture
            || f.moved_beyond_tap || self.second_touch || self.direct_dragging
            || self.drag_lock_active || self.picture_tap.is_some() || !self.covers(x, y)
        {
            return None;
        }
        let (sx, sy) = self.view_to_stream_coords(x, y);
        let (_, _, w, _) = self.fit_rect();
        let units = self.trackpad_units_per_point.clamp(0.5, 8.0);
        Some((f32::from(sx) / self.stream_w as f32, f32::from(sy) / self.stream_h as f32,
              TAP_REACH * units / (w * self.zoom)))
    }

    /// Sends the coming tap to this spot, a fraction of the desktop, instead.
    pub fn aim_tap(&mut self, u: f32, v: f32) {
        let on = |f: f32, size: u16| (f.clamp(0.0, 1.0) * f32::from(size)).round() as i16;
        self.tap_target = Some((on(u, self.stream_w), on(v, self.stream_h)));
    }

    fn drag_coords(&self, x: f32, y: f32) -> (i16, i16) {
        let (sx, sy) = self.view_to_stream_coords(x, y);
        (
            (i32::from(sx) + self.drag_offset.0).clamp(0, i32::from(self.stream_w)) as i16,
            (i32::from(sy) + self.drag_offset.1).clamp(0, i32::from(self.stream_h)) as i16,
        )
    }

    fn helper_pair(&self) -> Option<(f32, f32, f32)> {
        let mut others = self.fingers.iter()
            .filter_map(|(&id, f)| (Some(id) != self.drag_owner).then_some(f));
        let a = others.next()?;
        let b = others.next()?;
        Some(((a.last_x - b.last_x).hypot(a.last_y - b.last_y),
              (a.last_x + b.last_x) * 0.5, (a.last_y + b.last_y) * 0.5))
    }

    fn adjust_during_drag(&mut self, slop: f32) -> Option<MoonlightInputEvent> {
        let (dist, x, y) = self.helper_pair()?;
        let (base, px, py) = self.pinch_anchor?;
        if !self.pinching && (dist - base).abs() < slop && (x - px).hypot(y - py) < slop {
            return None;
        }
        self.pinching = true;
        self.pinch_anchor = Some((dist, x, y));
        let ratio = if base > slop && dist > 0.0 { dist / base } else { 1.0 };
        let scale = (self.zoom * ratio).clamp(1.0, 5.0) / self.zoom;
        let dx = x - px + (1.0 - scale) * (px - self.view_w * 0.5 - self.pan_x);
        let dy = y - py + (1.0 - scale) * (py - self.view_h * 0.5 - self.pan_y);
        if dx == 0.0 && dy == 0.0 && scale == 1.0 { return None; }
        Some(self.apply_pinch_pan(scale, dx, dy))
    }

    fn process_fingers(
        &mut self,
        points: &[TouchPoint],
        now_ms: u64,
    ) -> Vec<MoonlightInputEvent> {
        let mut out = self.expire_hold(now_ms);
        let units = self.trackpad_units_per_point.clamp(0.5, 8.0);

        // Track deltas per incoming frame
        let mut moved_single = None;
        let mut drag_origin = None;
        let mut slide_origin = None;

        for pt in points {
            match pt.phase {
                TouchPhase::Began => {
                    let place = self.landed.remove(&pt.id);
                    let strip = place == Some(Place::Strip);
                    if self.fingers.is_empty() {
                        self.drag_owner = Some(pt.id);
                        self.drag_anchor = None;
                        self.drag_offset = (0, 0);
                        self.edge_deadline = None;
                        self.max_fingers_in_gesture = 1;
                        self.two_finger_moved = false;
                        self.last_two_finger_dist = None;
                        self.last_two_finger_mid = None;
                        self.on_picture = place.is_none() && self.hits_picture(pt.x, pt.y);
                        self.tap_target = None;
                        let double_slop = if self.on_picture {
                            self.double_tap_slop
                        } else {
                            self.double_tap_slop.max(88.0)
                        };
                        let follows_tap = self.last_tap_up_ms.take().is_some_and(|(up, x, y)| {
                            !strip && now_ms.saturating_sub(up) <= self.double_tap_ms
                                && (pt.x - x).hypot(pt.y - y) <= double_slop * units
                                && self.on_picture == self.picture_tap.is_some()
                        });
                        self.follows_recent_tap = follows_tap;
                        if !follows_tap {
                            self.picture_tap = None;
                        }
                        if self.tap_release.take().is_some() {
                            if follows_tap {
                                self.second_touch = true;
                                // The button went down at the first tap. Drag from there.
                                if let Some((sx, sy)) = self.picture_tap {
                                    let (x, y) = self.view_to_stream_coords(pt.x, pt.y);
                                    self.drag_offset = (i32::from(sx) - i32::from(x), i32::from(sy) - i32::from(y));
                                }
                            } else if !self.drag_lock_active {
                                out.push(left_button(BUTTON_ACTION_RELEASE));
                            }
                        }
                        self.scroll_axis = ScrollAxis::Both;
                        self.accum_scroll_v = 0.0;
                        self.accum_scroll_h = 0.0;
                        self.in_scroll_strip = strip || (self.mode == TouchMode::FullTrackpad
                            && !self.second_touch
                            && self.input_width <= self.view_w + 1.0
                            && pt.x >= self.view_w - SCROLL_STRIP * units);
                    }
                    self.fingers.insert(
                        pt.id,
                        TrackedFinger {
                            start_x: pt.x,
                            start_y: pt.y,
                            last_x: pt.x,
                            last_y: pt.y,
                            down_ms: now_ms,
                            // The strip scrolls at once and cannot be tapped.
                            moved_beyond_tap: strip,
                            beside: place.is_some(),
                            motion: PointerMotion::new(now_ms),
                        },
                    );
                    self.max_fingers_in_gesture =
                        self.max_fingers_in_gesture.max(self.fingers.len());
                    if self.fingers.len() == 3 && (self.direct_dragging || self.drag_lock_active) {
                        self.pinching = false;
                        self.pinch_anchor = self.helper_pair();
                        self.two_finger_moved = true;
                        moved_single = None;
                        continue;
                    }
                    if self.fingers.len() == 2 {
                        self.last_tap_up_ms = None;
                        self.accum_scroll_v = 0.0;
                        self.accum_scroll_h = 0.0;
                        if self.direct_dragging {
                            // Freeze the hit point until the auxiliary fingers lift.
                            if let Some(owner) = self.drag_owner.and_then(|id| self.fingers.get(&id)) {
                                self.drag_anchor = Some(self.drag_coords(owner.last_x, owner.last_y));
                            }
                            moved_single = None;
                            self.two_finger_moved = true;
                            continue;
                        }
                        let vals: Vec<&TrackedFinger> = self.fingers.values().collect();
                        let dx = vals[0].last_x - vals[1].last_x;
                        let dy = vals[0].last_y - vals[1].last_y;
                        self.last_two_finger_dist = Some((dx * dx + dy * dy).sqrt());
                        self.last_two_finger_mid = Some((
                            (vals[0].last_x + vals[1].last_x) * 0.5,
                            (vals[0].last_y + vals[1].last_y) * 0.5,
                        ));
                        self.pair_on_pad = self.mode == TouchMode::TrackpadRelative
                            && vals.iter().any(|finger| {
                                finger.beside || finger.start_y >= self.view_h || finger.start_x >= self.view_w
                            });
                        self.pinching = false;
                        self.pinch_anchor = self.last_two_finger_dist
                            .zip(self.last_two_finger_mid)
                            .map(|(d, (x, y))| (d, x, y));
                        // A new pair ends the tap before it scrolls or zooms.
                        if self.second_touch {
                            out.extend(self.release_active_drag_events());
                        }
                    }
                }
                TouchPhase::Moved => {
                    if let Some(f) = self.fingers.get_mut(&pt.id) {
                        let was_beyond = f.moved_beyond_tap;
                        let was_second = self.second_touch;
                        let (prev_x, prev_y) = (f.last_x, f.last_y);
                        f.last_x = pt.x;
                        f.last_y = pt.y;
                        let slop = if self.on_picture || self.second_touch || (self.follows_recent_tap && !self.direct_dragging) {
                            self.touch_slop * units
                        } else {
                            1.0 * units
                        };
                        let dist_sq = (pt.x - f.start_x).powi(2) + (pt.y - f.start_y).powi(2);
                        if !was_beyond && dist_sq <= slop * slop {
                            f.motion.note_rest(now_ms);
                        }
                        if !was_beyond && dist_sq > slop * slop {
                            let held = now_ms.saturating_sub(f.down_ms);
                            let one = self.max_fingers_in_gesture == 1;
                            if self.second_touch {
                                self.second_touch = false;
                                self.follows_recent_tap = false;
                                self.direct_dragging = true;
                            } else if self.on_picture && one && !self.direct_dragging
                                && !self.drag_lock_active && held >= self.hold_ms
                            {
                                // Classify once. A swipe that started immediately may slow down
                                // or pause over an icon; it must never turn into a drag later.
                                drag_origin = Some((f.start_x, f.start_y));
                            }
                            f.moved_beyond_tap = true;
                            if self.on_picture && one && !self.direct_dragging && drag_origin.is_none() {
                                slide_origin = Some((f.start_x, f.start_y));
                                // Like a page on a tablet, a clearly straight stroke stays straight.
                                let (across, down) = ((pt.x - f.start_x).abs(), (pt.y - f.start_y).abs());
                                self.scroll_axis = if down > across * 2.0 {
                                    ScrollAxis::Vertical
                                } else if across > down * 2.0 {
                                    ScrollAxis::Horizontal
                                } else {
                                    ScrollAxis::Both
                                };
                            }
                        }
                        let f_moved_beyond = f.moved_beyond_tap;
                        let (f_start_x, f_start_y) = (f.start_x, f.start_y);
                        if self.fingers.len() == 1 && self.max_fingers_in_gesture == 1 {
                            if was_beyond {
                                moved_single = Some((pt.x - prev_x, pt.y - prev_y, pt.x, pt.y));
                            } else if f_moved_beyond {
                                if !self.on_picture && !self.in_scroll_strip && !was_second && !self.direct_dragging {
                                    let dist = dist_sq.sqrt();
                                    let excess = ((dist - slop) / dist).max(0.0);
                                    moved_single = Some((
                                        (pt.x - f_start_x) * excess,
                                        (pt.y - f_start_y) * excess,
                                        pt.x,
                                        pt.y,
                                    ));
                                } else {
                                    moved_single = Some((pt.x - f_start_x, pt.y - f_start_y, pt.x, pt.y));
                                }
                            }
                        }
                    }
                }
                TouchPhase::Ended | TouchPhase::Cancelled => {
                    if pt.phase == TouchPhase::Cancelled && self.edge_deadline.is_some() {
                        out.extend(self.release_active_drag_events());
                    }
                    let removed = self.fingers.remove(&pt.id);
                    if let Some(f) = removed {
                        let held = self.direct_dragging || self.drag_lock_active;
                        let helper_gesture = self.max_fingers_in_gesture >= 3;
                        if held && !self.fingers.is_empty() && self.max_fingers_in_gesture >= 2 {
                            moved_single = None;
                            if pt.phase == TouchPhase::Cancelled
                                || (Some(pt.id) == self.drag_owner && (helper_gesture || self.on_picture))
                            {
                                out.extend(self.release_active_drag_events());
                                self.max_fingers_in_gesture = 3;
                                self.drag_owner = None;
                                continue;
                            }
                        }
                        if pt.phase == TouchPhase::Ended && self.fingers.len() == 1
                            && (self.direct_dragging || (self.drag_lock_active && helper_gesture))
                            && self.drag_owner.is_some()
                        {
                            let (&id, next) = self.fingers.iter().next().unwrap();
                            if self.on_picture {
                                if let Some((sx, sy)) = self.drag_anchor {
                                    let (x, y) = self.view_to_stream_coords(next.last_x, next.last_y);
                                    self.drag_offset = (i32::from(sx) - i32::from(x), i32::from(sy) - i32::from(y));
                                }
                            }
                            self.drag_owner = Some(id);
                            self.drag_anchor = None;
                            self.follows_recent_tap = false;
                            let next = self.fingers.get_mut(&id).unwrap();
                            next.start_x = next.last_x;
                            next.start_y = next.last_y;
                            next.down_ms = now_ms;
                            next.moved_beyond_tap = false;
                            next.motion = PointerMotion::new(now_ms);
                            self.max_fingers_in_gesture = 1;
                            self.last_two_finger_dist = None;
                            self.last_two_finger_mid = None;
                            moved_single = None;
                            continue;
                        }
                        if pt.phase == TouchPhase::Ended && self.fingers.is_empty() {
                            if self.max_fingers_in_gesture == 1 {
                                if self.direct_dragging {
                                    let margin = self.edge_slop * units;
                                    let on_side = f.start_x >= self.view_w && self.input_width > self.view_w;
                                    let on_bottom = f.start_y >= self.view_h && self.input_height > self.view_h;
                                    if !self.on_picture && f.moved_beyond_tap {
                                        let right_bound = if self.mode == TouchMode::FullTrackpad {
                                            self.view_w
                                        } else {
                                            self.input_width.max(self.view_w)
                                        };
                                        if pt.x <= margin || pt.x >= right_bound - margin
                                            || pt.y <= margin || pt.y >= self.input_height.max(self.view_h) - margin
                                            || (on_side && pt.x <= self.view_w + margin)
                                            || (on_bottom && pt.y <= self.view_h + margin)
                                        {
                                            self.edge_deadline = Some(now_ms.saturating_add(self.double_tap_ms));
                                            self.max_fingers_in_gesture = 0;
                                            continue;
                                        }
                                    }
                                    self.direct_dragging = false;
                                    if self.on_picture {
                                        let (sx, sy) = self.drag_coords(pt.x, pt.y);
                                        out.push(MoonlightInputEvent::MouseMoveAbs {
                                            x: sx,
                                            y: sy,
                                            ref_w: self.stream_w as i16,
                                            ref_h: self.stream_h as i16,
                                        });
                                    }
                                    if !self.drag_lock_active {
                                        out.push(MoonlightInputEvent::MouseButton {
                                            action: BUTTON_ACTION_RELEASE,
                                            button: BUTTON_LEFT,
                                        });
                                    }
                                } else {
                                    let held = now_ms.saturating_sub(f.down_ms);
                                    let second = std::mem::take(&mut self.second_touch);
                                    if second {
                                        out.push(left_button(BUTTON_ACTION_RELEASE));
                                    }
                                    let quick = held <= self.double_tap_ms;
                                    let long = !second && self.on_picture && held >= self.hold_ms;
                                    if !self.drag_lock_active
                                        && !f.moved_beyond_tap
                                        && (pt.x - f.start_x).hypot(pt.y - f.start_y) <= self.touch_slop * units
                                        && (quick || long)
                                        // The empty area around the picture is not part of the desktop.
                                        && (!self.on_picture || self.covers(pt.x, pt.y))
                                    {
                                        if self.on_picture {
                                            // The host only sees a double click when both hit the same spot.
                                            let (sx, sy) = self
                                                .picture_tap
                                                .take()
                                                .or(self.tap_target.take())
                                                .unwrap_or_else(|| self.view_to_stream_coords(pt.x, pt.y));
                                            out.push(MoonlightInputEvent::MouseMoveAbs {
                                                x: sx,
                                                y: sy,
                                                ref_w: self.stream_w as i16,
                                                ref_h: self.stream_h as i16,
                                            });
                                            if !long {
                                                self.picture_tap = Some((sx, sy));
                                            }
                                        }
                                        if long {
                                            for action in [BUTTON_ACTION_PRESS, BUTTON_ACTION_RELEASE] {
                                                out.push(MoonlightInputEvent::MouseButton { action, button: BUTTON_RIGHT });
                                            }
                                        } else {
                                            out.push(left_button(BUTTON_ACTION_PRESS));
                                            self.tap_release = Some(now_ms.saturating_add(TAP_HOLD_MS));
                                            self.last_tap_up_ms = Some((now_ms, pt.x, pt.y));
                                        }
                                    }
                                }
                            } else if self.max_fingers_in_gesture == 2
                                && !self.drag_lock_active
                                && !self.two_finger_moved
                                && now_ms.saturating_sub(f.down_ms) <= self.double_tap_ms
                            {
                                if self.on_picture && !self.pair_on_pad {
                                    let (sx, sy) = self.view_to_stream_coords(pt.x, pt.y);
                                    out.push(MoonlightInputEvent::MouseMoveAbs {
                                        x: sx,
                                        y: sy,
                                        ref_w: self.stream_w as i16,
                                        ref_h: self.stream_h as i16,
                                    });
                                }
                                out.push(MoonlightInputEvent::MouseButton {
                                    action: BUTTON_ACTION_PRESS,
                                    button: BUTTON_RIGHT,
                                });
                                out.push(MoonlightInputEvent::MouseButton {
                                    action: BUTTON_ACTION_RELEASE,
                                    button: BUTTON_RIGHT,
                                });
                            }
                            self.max_fingers_in_gesture = 0;
                            self.two_finger_moved = false;
                            self.follows_recent_tap = false;
                            self.last_two_finger_dist = None;
                            self.last_two_finger_mid = None;
                        } else if pt.phase == TouchPhase::Cancelled {
                            // A surviving finger must not complete the cancelled pair as a tap.
                            self.two_finger_moved = true;
                            self.last_tap_up_ms = None;
                            out.extend(self.release_active_drag_events());
                            if self.fingers.is_empty() {
                                self.max_fingers_in_gesture = 0;
                                self.two_finger_moved = false;
                                self.follows_recent_tap = false;
                                self.last_two_finger_dist = None;
                                self.last_two_finger_mid = None;
                            }
                        }
                    }
                }
            }
        }

        if self.fingers.len() < 3 || self.direct_dragging || self.drag_lock_active {
            out.extend(self.end_swipe());
        } else {
            out.extend(self.swipe(now_ms));
            return out;
        }

        if self.fingers.len() == 3 && self.max_fingers_in_gesture == 3
            && self.drag_owner.is_some() && (self.direct_dragging || self.drag_lock_active)
        {
            if let Some(event) = self.adjust_during_drag(self.touch_slop * units) {
                out.push(event);
            }
            return out;
        }

        // Single-finger movement handling
        if let Some((dx, dy, cur_x, cur_y)) = moved_single {
            if self.fingers.len() == 1 {
                let f_moved = self
                    .fingers
                    .values()
                    .next()
                    .is_some_and(|f| f.moved_beyond_tap);
                if self.on_picture && !self.direct_dragging && drag_origin.is_none() {
                    if let Some((x, y)) = slide_origin {
                        // The host scrolls what is under its pointer. Start from here, without
                        // a jump, and leave the pointer alone while a button is held.
                        if !self.drag_lock_active && self.covers(x, y) {
                            let (sx, sy) = self.view_to_stream_coords(x, y);
                            out.push(MoonlightInputEvent::MouseMoveAbs {
                                x: sx,
                                y: sy,
                                ref_w: self.stream_w as i16,
                                ref_h: self.stream_h as i16,
                            });
                        }
                    } else if f_moved {
                        out.extend(self.slide_picture(dx, dy));
                    }
                    return out;
                }
                if !self.on_picture {
                        if !f_moved {
                            return out;
                        }
                        if self.in_scroll_strip {
                            // The strip beside the pad is short, so it covers more of the page.
                            let gain = if self.mode == TouchMode::FullTrackpad { 1.0 } else { STRIP_GAIN };
                            self.accum_scroll_v += dy / units * self.scroll_sensitivity * gain;
                            out.extend(self.whole_scroll());
                            return out;
                        }
                        let finger = self.fingers.values_mut().next().unwrap();
                        let delta = (dx / units, dy / units);
                        let (ix, iy) = finger.motion.translate(
                            delta,
                            now_ms,
                            self.stream_w.max(self.stream_h),
                            self.trackpad_sensitivity / self.zoom,
                        );
                        if ix != 0 || iy != 0 {
                            out.push(MoonlightInputEvent::MouseMoveRel { dx: ix, dy: iy });
                        }
                } else {
                        let (sx, sy) = self.drag_coords(cur_x, cur_y);
                        if let Some((x, y)) = drag_origin.filter(|_| f_moved && !self.direct_dragging) {
                            let (start_x, start_y) = self.view_to_stream_coords(x, y);
                            self.direct_dragging = true;
                            out.push(MoonlightInputEvent::MouseMoveAbs {
                                x: start_x,
                                y: start_y,
                                ref_w: self.stream_w as i16,
                                ref_h: self.stream_h as i16,
                            });
                            out.push(MoonlightInputEvent::MouseButton {
                                action: BUTTON_ACTION_PRESS,
                                button: BUTTON_LEFT,
                            });
                        }
                        if f_moved || self.direct_dragging {
                            out.push(MoonlightInputEvent::MouseMoveAbs {
                                x: sx,
                                y: sy,
                                ref_w: self.stream_w as i16,
                                ref_h: self.stream_h as i16,
                            });
                        }
                }
            }
        }

        // Two-finger gesture handling (Pinch-zoom / Pan / Scroll)
        if self.fingers.len() == 2 && !self.direct_dragging && self.max_fingers_in_gesture == 2 {
            let vals: Vec<&TrackedFinger> = self.fingers.values().collect();
            let dist = {
                let ddx = vals[0].last_x - vals[1].last_x;
                let ddy = vals[0].last_y - vals[1].last_y;
                (ddx * ddx + ddy * ddy).sqrt()
            };
            let mid = (
                (vals[0].last_x + vals[1].last_x) * 0.5,
                (vals[0].last_y + vals[1].last_y) * 0.5,
            );
            if let (Some(prev_dist), Some((pmx, pmy))) =
                (self.last_two_finger_dist, self.last_two_finger_mid)
            {
                let pan_dx = mid.0 - pmx;
                let pan_dy = mid.1 - pmy;
                let slop = self.touch_slop * units;
                let can_move_view = !self.pair_on_pad && !self.drag_lock_active;
                let (start_dist, start_x, start_y) = self.pinch_anchor.unwrap_or((dist, mid.0, mid.1));
                let spread = (dist - start_dist).abs();
                let travel = (mid.0 - start_x).hypot(mid.1 - start_y);
                let start_pinch = !self.pinching && can_move_view && start_dist > slop
                    && spread > slop && spread > travel;
                if start_pinch {
                    self.pinching = true;
                }
                if spread > slop || travel > slop {
                    self.two_finger_moved = true;
                }
                if self.pinching || (can_move_view && self.zoom > 1.0) {
                    // Keep the desktop point under the previous midpoint beneath
                    // the new midpoint. Scale and translation are one operation.
                    let base = if start_pinch { start_dist } else { prev_dist };
                    // At zoom > 1 the earlier midpoint travel was already applied.
                    let (x, y) = if start_pinch && self.zoom == 1.0 {
                        (start_x, start_y)
                    } else {
                        (pmx, pmy)
                    };
                    let scale = if self.pinching && base > 0.0 {
                        (self.zoom * dist / base).clamp(1.0, 5.0) / self.zoom
                    } else { 1.0 };
                    if scale != 1.0 || pan_dx != 0.0 || pan_dy != 0.0 {
                        self.two_finger_moved = true;
                        let dx = mid.0 - x + (1.0 - scale) * (x - self.view_w * 0.5 - self.pan_x);
                        let dy = mid.1 - y + (1.0 - scale) * (y - self.view_h * 0.5 - self.pan_y);
                        out.push(self.apply_pinch_pan(scale, dx, dy));
                    }
                } else if self.mode != TouchMode::FullTrackpad
                    // There two fingers only ever zoom and move the picture. The strip scrolls.
                    && pan_dx.hypot(pan_dy) > 0.25 * units
                    && (!can_move_view || spread <= travel)
                {
                    self.two_finger_moved = true;
                    // Finger travel is linear. The native scroll engine owns
                    // velocity and inertia, so never accelerate the same stroke twice.
                    self.accum_scroll_v += pan_dy / units * self.scroll_sensitivity;
                    self.accum_scroll_h += pan_dx / units * self.scroll_sensitivity;
                    out.extend(self.whole_scroll());
                }
            }
            self.last_two_finger_dist = Some(dist);
            self.last_two_finger_mid = Some(mid);
        }

        out
    }
}

/// Points around a tap within which a small target attracts it.
const TAP_REACH: f32 = 8.0;
/// Width in points of the strip along the edge that moves the picture during a drag.
const EDGE_PAN_ZONE: f32 = 44.0;
/// Width in points of the strip along the right side of the full-screen trackpad that scrolls.
const SCROLL_STRIP: f32 = 48.0;
/// How much further than two fingers one finger scrolls on the strip beside the pad.
const STRIP_GAIN: f32 = 2.0;
/// Points per second with the finger on the edge.
const EDGE_PAN_SPEED: f32 = 520.0;

fn left_button(action: u8) -> MoonlightInputEvent {
    MoonlightInputEvent::MouseButton { action, button: BUTTON_LEFT }
}

#[inline]
fn pan_y_adjust(v: f32) -> f32 {
    v
}

#[cfg(test)]
mod gesture_tests {
    use super::*;
    use TouchPhase::*;

    fn point(id: u32, x: f32, y: f32, phase: TouchPhase) -> TouchPoint {
        TouchPoint { id, x, y, phase }
    }

    #[test]
    fn slow_scroll_or_partial_cancel_cannot_finish_as_a_right_click() {
        for mode in [TouchMode::DirectTouch, TouchMode::TrackpadRelative] {
            for cancel in [false, true] {
                let mut tr = TouchInputTranslator::new(mode, 500., 400., 1920, 1080);
                tr.process_touches(&[point(1, 10., 20., Began), point(2, 75., 20., Began)], 0);
                if !cancel {
                    let events = tr.process_touches(
                        &[point(1, 10., 21., Moved), point(2, 75., 21., Moved)],
                        16,
                    );
                    assert!(matches!(
                        events.as_slice(),
                        [MoonlightInputEvent::HighResScroll { .. }]
                    ));
                }
                let release = if cancel { Cancelled } else { Ended };
                tr.process_touches(&[point(1, 10., 21., release)], 32);
                assert!(tr
                    .process_touches(&[point(2, 75., 21., Ended)], 45)
                    .is_empty());
            }
        }
    }

    fn pad() -> TouchInputTranslator {
        TouchInputTranslator::new(TouchMode::from_code(2), 390., 844., 1920, 1080)
    }

    fn left(action: u8) -> MoonlightInputEvent {
        MoonlightInputEvent::MouseButton { action, button: BUTTON_LEFT }
    }

    const DOWN: u8 = BUTTON_ACTION_PRESS;
    const UP: u8 = BUTTON_ACTION_RELEASE;

    fn begin_second(tr: &mut TouchInputTranslator) {
        assert!(tr.process_touches(&[point(1, 40., 30., Began)], 0).is_empty());
        assert_eq!(tr.process_touches(&[point(1, 40., 30., Ended)], 70), [left(DOWN)]);
        assert!(tr.process_touches(&[point(1, 40., 30., Began)], 140).is_empty());
    }

    #[test]
    fn one_tap_clicks_and_two_taps_double_click() {
        let mut tr = pad();
        tr.process_touches(&[point(1, 40., 30., Began)], 0);
        assert_eq!(tr.process_touches(&[point(1, 40., 30., Ended)], 70), [left(DOWN)]);
        assert!(tr.tick_long_press(200).is_empty());
        assert_eq!(tr.tick_long_press(250), [left(UP)]);
        assert!(!tr.needs_release_tick());

        let mut tr = pad();
        begin_second(&mut tr);
        assert_eq!(tr.process_touches(&[point(1, 40., 30., Ended)], 190), [left(UP), left(DOWN)]);
        assert_eq!(tr.tick_long_press(400), [left(UP)]);
        // A finger resting on the pad does nothing.
        tr.process_touches(&[point(1, 50., 30., Began)], 2000);
        assert!(tr.tick_long_press(3500).is_empty());
        assert!(tr.process_touches(&[point(1, 50., 30., Ended)], 3600).is_empty());
    }

    #[test]
    fn a_tap_ends_before_two_fingers_or_a_far_finger_land() {
        let mut tr = pad();
        begin_second(&mut tr);
        assert_eq!(tr.process_touches(&[point(2, 90., 30., Began)], 150), [left(UP)]);
        assert!(tr.process_touches(&[point(1, 40., 60., Moved), point(2, 90., 60., Moved)], 170).is_empty());

        let mut tr = pad();
        tr.process_touches(&[point(1, 40., 30., Began)], 0);
        tr.process_touches(&[point(1, 40., 30., Ended)], 70);
        assert_eq!(tr.process_touches(&[point(1, 300., 600., Began)], 140), [left(UP)]);
        assert!(matches!(tr.process_touches(&[point(1, 330., 600., Moved)], 160).as_slice(),
            [MoonlightInputEvent::MouseMoveRel { .. }]));
    }

    #[test]
    fn full_pad_drag_starts_at_pointer_and_always_releases() {
        for stationary in [false, true] {
            for phase in [Ended, Cancelled] {
                let mut tr = pad();
                begin_second(&mut tr);
                assert!(tr.process_touches(&[point(1, 43., 30., Moved)], 150).is_empty());
                if stationary {
                    assert!(tr.tick_long_press(660).is_empty());
                }
                let events = tr.process_touches(&[point(1, 60., 30., Moved)], 720);
                // Replay the entire 20-point displacement at precision speed.
                assert_eq!(events, [MoonlightInputEvent::MouseMoveRel { dx: 17, dy: 0 }]);
                assert_eq!(tr.process_touches(&[point(1, 60., 30., phase)], 780), [left(UP)]);
                assert!(tr.set_mode_releasing(TouchMode::DirectTouch).is_empty());
            }
        }
    }

    #[test]
    fn a_held_mouse_key_survives_lifting_and_scrolling_until_released_or_switched() {
        let mut tr = pad();
        assert_eq!(tr.set_drag_lock(true), [left(DOWN)]);
        for time in [0, 300] {
            tr.process_touches(&[point(1, 20., 20., Began)], time);
            assert!(matches!(tr.process_touches(&[point(1, 70., 50., Moved)], time + 40).as_slice(),
                             [MoonlightInputEvent::MouseMoveRel { .. }]));
            assert!(tr.process_touches(&[point(1, 70., 50., Ended)], time + 60).is_empty());
        }
        tr.process_touches(&[point(1, 380., 20., Began)], 800);
        assert!(matches!(tr.process_touches(&[point(1, 380., 40., Moved)], 840).as_slice(),
                         [MoonlightInputEvent::HighResScroll { .. }]));
        assert_eq!(tr.set_mode_releasing(TouchMode::TrackpadRelative), [left(UP)]);
        assert!(tr.set_drag_lock(false).is_empty());
    }

    #[test]
    fn a_mouse_key_pressed_mid_stroke_keeps_the_pointer_moving() {
        let mut tr = pad();
        tr.process_touches(&[point(1, 40., 30., Began)], 0);
        assert_eq!(tr.set_drag_lock(true), [left(DOWN)]);
        assert!(matches!(tr.process_touches(&[point(1, 80., 30., Moved)], 40).as_slice(),
            [MoonlightInputEvent::MouseMoveRel { .. }]));
        assert_eq!(tr.set_drag_lock(false), [left(UP)]);
        assert!(matches!(tr.process_touches(&[point(1, 120., 30., Moved)], 80).as_slice(),
            [MoonlightInputEvent::MouseMoveRel { .. }]));
        // Lifting right after the key is not a tap.
        assert!(tr.process_touches(&[point(1, 120., 30., Ended)], 90).is_empty());
        // A key pressed while a tap still holds the button takes it over.
        tr.process_touches(&[point(1, 40., 30., Began)], 1000);
        assert_eq!(tr.process_touches(&[point(1, 40., 30., Ended)], 1050), [left(DOWN)]);
        assert!(tr.set_drag_lock(true).is_empty());
        assert!(tr.tick_long_press(1500).is_empty());
        assert_eq!(tr.set_drag_lock(false), [left(UP)]);
    }

    #[test]
    fn the_full_pad_scrolls_along_its_right_side_only() {
        for zoomed in [false, true] {
            let mut tr = pad();
            tr.scroll_sensitivity = 1.0;
            if zoomed {
                tr.apply_pinch_pan(2.0, 0.0, 0.0);
            }
            // One finger along the side scrolls, also when it wanders off or the picture is enlarged.
            tr.process_touches(&[point(1, 360., 500., Began)], 0);
            assert_eq!(tr.process_touches(&[point(1, 340., 460., Moved)], 40),
                [MoonlightInputEvent::HighResScroll { delta_v: -40, delta_h: 0 }]);
            assert_eq!(tr.process_touches(&[point(1, 200., 450., Moved)], 60),
                [MoonlightInputEvent::HighResScroll { delta_v: -10, delta_h: 0 }]);
            assert!(tr.process_touches(&[point(1, 200., 450., Ended)], 80).is_empty());
            // A stroke that comes from elsewhere moves the pointer all the way, and a tap clicks.
            tr.process_touches(&[point(1, 300., 500., Began)], 1000);
            assert!(tr.process_touches(&[point(1, 380., 520., Moved)], 1040).iter()
                .all(|e| matches!(e, MoonlightInputEvent::MouseMoveRel { .. })));
            tr.process_touches(&[point(1, 380., 520., Ended)], 1060);
            tr.process_touches(&[point(1, 370., 500., Began)], 2000);
            assert_eq!(tr.process_touches(&[point(1, 370., 500., Ended)], 2060), [left(DOWN)]);
        }
    }

    #[test]
    fn two_fingers_on_the_full_pad_zoom_and_move_but_never_scroll() {
        let mut tr = pad();
        tr.process_touches(&[point(1, 100., 400., Began), point(2, 200., 400., Began)], 0);
        assert!(tr.process_touches(&[point(1, 100., 480., Moved), point(2, 200., 480., Moved)], 40).is_empty());
        // Moving together is no tap either.
        assert!(tr.process_touches(&[point(1, 100., 480., Ended), point(2, 200., 480., Ended)], 60).is_empty());
        tr.apply_pinch_pan(2.0, 0.0, 0.0);
        tr.process_touches(&[point(1, 100., 400., Began), point(2, 200., 400., Began)], 1000);
        let events = tr.process_touches(&[point(1, 60., 400., Moved), point(2, 160., 400., Moved)], 1040);
        assert!(!events.is_empty() && events.iter().all(|e| matches!(e, MoonlightInputEvent::ViewportChanged { .. })));
    }

    #[test]
    fn full_pad_two_finger_tap_clicks_right_at_pointer() {
        let mut tr = pad();
        tr.process_touches(&[point(1, 10., 20., Began), point(2, 75., 20., Began)], 0);
        let events = tr.process_touches(&[point(1, 10., 20., Ended), point(2, 75., 20., Ended)], 75);
        assert_eq!(events, [BUTTON_ACTION_PRESS, BUTTON_ACTION_RELEASE].map(|action| {
            MoonlightInputEvent::MouseButton { action, button: BUTTON_RIGHT }
        }));
    }

    #[test]
    fn previous_session_tap_cannot_begin_a_drag() {
        let mode = TouchMode::TrackpadRelative;
        let mut tr = TouchInputTranslator::new(mode, 500., 400., 1920, 1080);
        tr.process_touches(&[point(1, 50., 50., Began)], 0);
        tr.process_touches(&[point(1, 50., 50., Ended)], 40);
        tr.set_mode_releasing(mode);
        tr.process_touches(&[point(2, 50., 50., Began)], 100);
        let events = tr.process_touches(&[point(2, 75., 50., Moved)], 134);
        assert!(matches!(
            events.as_slice(),
            [MoonlightInputEvent::MouseMoveRel { .. }]
        ));
    }

    #[test]
    fn resized_zoomed_viewport_preserves_reachable_pan_and_visible_edges() {
        let mut tr = TouchInputTranslator::new(TouchMode::DirectTouch, 2377., 1060., 1920, 1080);
        tr.apply_pinch_pan(1.5, 150., 0.);
        tr.set_viewport(1426., 307., 1920, 1080);
        // Preserve the 150-point offset even when the keyboard letterboxes the desktop.
        assert_eq!(tr.pan_x, 150.);
        let center = 713. + tr.pan_x;
        assert_eq!(tr.view_to_stream_coords(center, 153.5), (960, 540));
        let edge = 307. * 1.5 * 1920. / 1080. / 2.;
        assert_eq!(tr.view_to_stream_coords(center - edge, 0.), (0, 180));
        assert_eq!(tr.view_to_stream_coords(center + edge, 307.), (1920, 900));
        tr.set_viewport(1200., 2377., 1920, 1080);
        assert_eq!(tr.view_to_stream_coords(750., 1188.5), (960, 540));
    }

    // A phone in portrait: the picture fills the top 220 points, the pad is below.
    fn split() -> TouchInputTranslator {
        let mut tr = TouchInputTranslator::new(TouchMode::TrackpadRelative, 390., 220., 1920, 1080);
        (tr.input_width, tr.input_height) = (390., 844.);
        tr
    }

    fn at(x: i16, y: i16) -> MoonlightInputEvent {
        MoonlightInputEvent::MouseMoveAbs { x, y, ref_w: 1920, ref_h: 1080 }
    }

    fn button(action: u8, button: u8) -> MoonlightInputEvent {
        MoonlightInputEvent::MouseButton { action, button }
    }

    #[test]
    fn a_tap_on_the_picture_clicks_there_and_twice_hits_the_same_spot() {
        let mut tr = split();
        tr.process_touches(&[point(1, 195., 110., Began)], 0);
        let click = [at(960, 540), left(DOWN)];
        assert_eq!(tr.process_touches(&[point(1, 197., 110., Moved)], 20), []);
        assert_eq!(tr.process_touches(&[point(1, 195., 110., Ended)], 60), click);
        tr.process_touches(&[point(2, 202., 114., Began)], 160);
        assert_eq!(tr.process_touches(&[point(2, 202., 114., Ended)], 200), [left(UP), at(960, 540), left(DOWN)]);
        // A slower second tap still hits the same spot.
        assert_eq!(tr.tick_long_press(400), [left(UP)]);
        tr.process_touches(&[point(2, 198., 114., Began)], 440);
        assert_eq!(tr.process_touches(&[point(2, 198., 114., Ended)], 480), click);
        tr.process_touches(&[point(3, 300., 114., Began)], 2000);
        let far = tr.process_touches(&[point(3, 300., 114., Ended)], 2050);
        assert_ne!(far[0], at(960, 540));
        // A quick stroke on the pad after it only moves the pointer.
        assert_eq!(tr.process_touches(&[point(4, 300., 240., Began)], 2150), [left(UP)]);
        assert!(matches!(tr.process_touches(&[point(4, 330., 240., Moved)], 2180).as_slice(),
            [MoonlightInputEvent::MouseMoveRel { .. }]));
    }

    #[test]
    fn a_slide_on_the_picture_scrolls_what_is_under_the_finger() {
        let mut tr = split();
        tr.process_touches(&[point(1, 195., 110., Began)], 0);
        assert_eq!(tr.process_touches(&[point(1, 196., 98., Moved)], 16), [at(960, 540)]);
        // It keeps scrolling over the pad and never moves the pointer or turns sideways.
        for (i, y) in [88., 60., 240., 300.].into_iter().enumerate() {
            let events = tr.process_touches(&[point(1, 200., y, Moved)], 700 + i as u64 * 16);
            assert!(matches!(events.as_slice(),
                [MoonlightInputEvent::HighResScroll { delta_h: 0, delta_v }] if *delta_v != 0), "{events:?}");
        }
        assert_eq!(tr.process_touches(&[point(1, 200., 300., Ended)], 800), []);
    }

    #[test]
    fn only_the_pad_moves_the_pointer() {
        let mut tr = split();
        tr.process_touches(&[point(1, 200., 500., Began)], 0);
        for y in [470., 300., 100.] {
            assert!(matches!(tr.process_touches(&[point(1, 200., y, Moved)], 16).as_slice(),
                [MoonlightInputEvent::MouseMoveRel { .. }]));
        }
        tr.process_touches(&[point(1, 200., 100., Ended)], 60);
        tr.process_touches(&[point(1, 200., 500., Began)], 900);
        assert_eq!(tr.process_touches(&[point(1, 200., 500., Ended)], 950), [left(DOWN)]);
    }

    #[test]
    fn holding_the_picture_drags_or_opens_the_menu() {
        let mut tr = split();
        tr.process_touches(&[point(1, 195., 110., Began)], 0);
        assert!(tr.tick_long_press(600).is_empty());
        assert_eq!(tr.process_touches(&[point(1, 195., 110., Ended)], 700),
                   [at(960, 540), button(BUTTON_ACTION_PRESS, BUTTON_RIGHT), button(BUTTON_ACTION_RELEASE, BUTTON_RIGHT)]);
        tr.process_touches(&[point(1, 195., 110., Began)], 2000);
        let drag = tr.process_touches(&[point(1, 234., 110., Moved)], 2600);
        assert_eq!(drag, [at(960, 540), left(BUTTON_ACTION_PRESS), at(1152, 540)]);
        assert_eq!(tr.process_touches(&[point(1, 234., 110., Ended)], 2700),
                   [at(1152, 540), left(BUTTON_ACTION_RELEASE)]);
    }

    #[test]
    fn on_enlarged_picture_one_finger_only_scrolls_and_two_fingers_pan_in_both_modes() {
        for mode in [TouchMode::DirectTouch, TouchMode::TrackpadRelative] {
            let mut tr = if mode == TouchMode::TrackpadRelative {
                split()
            } else {
                TouchInputTranslator::new(mode, 390., 220., 1920, 1080)
            };
            tr.apply_pinch_pan(2., 0., 0.);
            // One finger sliding on the zoomed picture must only scroll and never pan the viewport.
            tr.process_touches(&[point(1, 195., 110., Began)], 0);
            assert_eq!(tr.process_touches(&[point(1, 195., 98., Moved)], 16), [at(960, 540)]);
            let evs = tr.process_touches(&[point(1, 195., 58., Moved)], 32);
            assert!(
                matches!(evs.as_slice(), [MoonlightInputEvent::HighResScroll { delta_h: 0, delta_v }] if *delta_v < 0),
                "{mode:?}: {evs:?}"
            );
            assert_eq!((tr.pan_x, tr.pan_y), (0., 0.), "{mode:?}");
            // Inertia coasting via slide_picture also only scrolls.
            let coast = tr.slide_picture(0., -20.);
            assert!(
                matches!(coast.as_slice(), [MoonlightInputEvent::HighResScroll { delta_h: 0, delta_v }] if *delta_v < 0),
                "{mode:?}: {coast:?}"
            );
            assert_eq!((tr.pan_x, tr.pan_y), (0., 0.), "{mode:?}");
            tr.process_touches(&[point(1, 195., 58., Ended)], 48);

            // Two fingers on the zoomed picture pan the viewport cleanly.
            tr.process_touches(&[point(2, 150., 110., Began), point(3, 240., 110., Began)], 200);
            let pan_evs = tr.process_touches(&[point(2, 150., 70., Moved), point(3, 240., 70., Moved)], 220);
            assert!(
                matches!(pan_evs.as_slice(), [MoonlightInputEvent::ViewportChanged { pan_y, .. }] if *pan_y < -20.),
                "{mode:?}: {pan_evs:?}"
            );
        }
    }

    #[test]
    fn dragging_to_the_edge_brings_in_the_rest_of_an_enlarged_picture() {
        let pan = |events: &[MoonlightInputEvent]| match events {
            [MoonlightInputEvent::ViewportChanged { pan_y, .. }, MoonlightInputEvent::MouseMoveAbs { y, .. }] => (*pan_y, *y),
            other => panic!("{other:?}"),
        };
        let mut tr = TouchInputTranslator::new(TouchMode::DirectTouch, 390., 844., 1080, 2337);
        // Without enlargement there is nothing to bring in.
        for zoom in [1., 2.] {
            tr.apply_pinch_pan(zoom, 0., 0.);
            tr.process_touches(&[point(1, 195., 420., Began)], 0);
            tr.process_touches(&[point(1, 195., 838., Moved)], 600);
            tr.tick_long_press(610);
            if zoom == 1. {
                assert!(tr.tick_long_press(640).is_empty());
                tr.process_touches(&[point(1, 195., 838., Ended)], 700);
            }
        }
        let (first, y1) = pan(&tr.tick_long_press(640));
        let (second, y2) = pan(&tr.tick_long_press(670));
        assert!(second < first && y2 > y1, "the page moves up and the selection grows");
        // It stops with the end of the desktop at the edge of the view.
        for t in 0..200 {
            tr.tick_long_press(700 + t * 30);
        }
        assert!((tr.pan_y + 422.).abs() < 0.5, "{}", tr.pan_y);
        assert!(tr.tick_long_press(7000).is_empty());
        // A second finger or a lifted one ends it.
        tr.process_touches(&[point(1, 195., 838., Ended)], 7010);
        assert!(tr.tick_long_press(7040).is_empty());
        // Leaving the edge zone where the drag began does not pan.
        tr.process_touches(&[point(1, 195., 20., Began)], 8000);
        tr.process_touches(&[point(1, 195., 32., Moved)], 8600);
        tr.tick_long_press(8610);
        assert!(tr.tick_long_press(8640).is_empty());
    }

    #[test]
    fn a_tap_can_be_sent_to_the_small_target_beside_it() {
        let mut tr = TouchInputTranslator::new(TouchMode::DirectTouch, 390., 844., 1080, 2337);
        tr.process_touches(&[point(1, 195., 422., Began)], 0);
        let (u, v, reach) = tr.tap_ahead(195., 422.).unwrap();
        assert!((u - 0.5).abs() < 0.01 && (v - 0.5).abs() < 0.01 && (reach * 390. - 8.).abs() < 0.1);
        tr.aim_tap(0.52, 0.5);
        let first = tr.process_touches(&[point(1, 195., 422., Ended)], 60);
        assert!(matches!(first[0], MoonlightInputEvent::MouseMoveAbs { x: 562, .. }), "{first:?}");
        // The second tap of a double click goes to the same spot.
        tr.process_touches(&[point(1, 198., 420., Began)], 120);
        assert_eq!(tr.tap_ahead(198., 420.), None);
        let second = tr.process_touches(&[point(1, 198., 420., Ended)], 160);
        assert!(second.contains(&first[0]), "{second:?}");
        // A new tap elsewhere starts afresh, and a slide is no tap.
        tr.process_touches(&[point(1, 100., 100., Began)], 2000);
        assert!(tr.tap_ahead(100., 100.).is_some());
        tr.process_touches(&[point(1, 100., 140., Moved)], 2016);
        assert_eq!(tr.tap_ahead(100., 140.), None);
    }

    #[test]
    fn a_held_button_stays_put_while_the_picture_scrolls() {
        let mut tr = split();
        tr.set_drag_lock(true);
        tr.process_touches(&[point(1, 195., 110., Began)], 0);
        assert!(tr.process_touches(&[point(1, 195., 98., Moved)], 700).is_empty());
        assert!(matches!(tr.process_touches(&[point(1, 195., 70., Moved)], 716).as_slice(),
            [MoonlightInputEvent::HighResScroll { .. }]));
        assert!(tr.process_touches(&[point(1, 195., 70., Ended)], 730).is_empty());
        assert_eq!(tr.set_drag_lock(false), [left(BUTTON_ACTION_RELEASE)]);
    }

    #[test]
    fn empty_space_beside_the_picture_does_not_click() {
        let mut tr = TouchInputTranslator::new(TouchMode::TrackpadRelative, 390., 400., 1920, 1080);
        (tr.input_width, tr.input_height) = (390., 844.);
        tr.process_touches(&[point(1, 195., 20., Began)], 0);
        assert!(tr.process_touches(&[point(1, 195., 20., Ended)], 60).is_empty());
    }
}

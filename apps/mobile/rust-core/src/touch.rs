use serde::{Deserialize, Serialize};
use std::collections::HashMap;

mod motion;
use motion::PointerMotion;

#[cfg(test)]
mod trackpad_tests;

pub const BUTTON_ACTION_PRESS: u8 = 0x07;
pub const BUTTON_ACTION_RELEASE: u8 = 0x08;
pub const BUTTON_LEFT: u8 = 0x01;
pub const BUTTON_MIDDLE: u8 = 0x02;
pub const BUTTON_RIGHT: u8 = 0x03;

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

#[derive(Debug, Clone)]
struct TrackedFinger {
    start_x: f32,
    start_y: f32,
    last_x: f32,
    last_y: f32,
    down_ms: u64,
    moved_beyond_tap: bool,
    long_press_fired: bool,
    motion: PointerMotion,
}

#[derive(Debug, Clone)]
pub struct TouchInputTranslator {
    pub mode: TouchMode,
    pub view_w: f32,
    pub view_h: f32,
    pub stream_w: u16,
    pub stream_h: u16,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub trackpad_sensitivity: f32,
    /// UIKit points or Android physical pixels per logical point.
    pub trackpad_units_per_point: f32,
    pub scroll_sensitivity: f32,
    pub drag_lock_active: bool,

    fingers: HashMap<u32, TrackedFinger>,
    max_fingers_in_gesture: usize,
    two_finger_moved: bool,
    last_two_finger_dist: Option<f32>,
    last_two_finger_mid: Option<(f32, f32)>,
    last_tap_up_ms: Option<(u64, f32, f32)>,
    double_tap_drag_holding: bool,
    direct_dragging: bool,
    accum_scroll_v: f32,
    accum_scroll_h: f32,
}

impl TouchInputTranslator {
    pub fn new(mode: TouchMode, view_w: f32, view_h: f32, stream_w: u16, stream_h: u16) -> Self {
        Self {
            mode,
            view_w: view_w.max(1.0),
            view_h: view_h.max(1.0),
            stream_w: stream_w.max(1),
            stream_h: stream_h.max(1),
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            trackpad_sensitivity: 1.0,
            trackpad_units_per_point: 1.0,
            scroll_sensitivity: 2.4,
            drag_lock_active: false,
            fingers: HashMap::new(),
            max_fingers_in_gesture: 0,
            two_finger_moved: false,
            last_two_finger_dist: None,
            last_two_finger_mid: None,
            last_tap_up_ms: None,
            double_tap_drag_holding: false,
            direct_dragging: false,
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

    fn release_active_drag_events(&mut self) -> Vec<MoonlightInputEvent> {
        let mut out = Vec::new();
        if self.direct_dragging && !self.drag_lock_active {
            out.push(MoonlightInputEvent::MouseButton {
                action: BUTTON_ACTION_RELEASE,
                button: BUTTON_LEFT,
            });
        }
        self.direct_dragging = false;
        self.double_tap_drag_holding = false;
        out
    }

    pub fn set_viewport(&mut self, view_w: f32, view_h: f32, stream_w: u16, stream_h: u16) {
        self.view_w = view_w.max(1.0);
        self.view_h = view_h.max(1.0);
        self.stream_w = stream_w.max(1);
        self.stream_h = stream_h.max(1);
        self.clamp_viewport();
    }

    pub fn set_drag_lock(&mut self, enabled: bool) -> Vec<MoonlightInputEvent> {
        let mut out = Vec::new();
        if self.drag_lock_active != enabled {
            self.drag_lock_active = enabled;
            let already_held = self.direct_dragging;
            self.reset_gesture_state();
            if enabled && already_held {
                return out;
            }
            out.push(MoonlightInputEvent::MouseButton {
                action: if enabled {
                    BUTTON_ACTION_PRESS
                } else {
                    BUTTON_ACTION_RELEASE
                },
                button: BUTTON_LEFT,
            });
        }
        out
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
        self.last_tap_up_ms = None;
        self.max_fingers_in_gesture = 0;
        self.two_finger_moved = false;
        self.last_two_finger_dist = None;
        self.last_two_finger_mid = None;
        self.double_tap_drag_holding = false;
        self.direct_dragging = false;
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
            return;
        }
        let (_, _, fit_w, fit_h) = self.fit_rect();
        let scaled_w = fit_w * self.zoom;
        let scaled_h = fit_h * self.zoom;
        let max_pan_x = ((scaled_w - self.view_w.min(scaled_w)) * 0.5).max(0.0);
        let max_pan_y = ((scaled_h - self.view_h.min(scaled_h)) * 0.5).max(0.0);
        self.pan_x = self.pan_x.clamp(-max_pan_x, max_pan_x);
        self.pan_y = self.pan_y.clamp(-max_pan_y, max_pan_y);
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

    pub fn apply_pinch_pan(&mut self, scale_delta: f32, pan_dx: f32, pan_dy: f32) -> MoonlightInputEvent {
        self.zoom *= scale_delta.clamp(0.5, 2.0);
        self.pan_x += pan_dx;
        self.pan_y += pan_y_adjust(pan_dy);
        self.clamp_viewport();
        MoonlightInputEvent::ViewportChanged {
            zoom: self.zoom,
            pan_x: self.pan_x,
            pan_y: self.pan_y,
        }
    }

    pub fn tick_long_press(&mut self, now_ms: u64) -> Vec<MoonlightInputEvent> {
        let mut out = Vec::new();
        if self.fingers.len() != 1 || self.max_fingers_in_gesture != 1 {
            return out;
        }
        let Some((&id, finger)) = self.fingers.iter().next() else {
            return out;
        };
        if self.drag_lock_active {
            return out;
        }
        if self.mode == TouchMode::FullTrackpad {
            // A stationary second touch becomes a held button. A lone resting
            // finger must never open a context menu while reading.
            if self.double_tap_drag_holding && !self.direct_dragging
                && now_ms.saturating_sub(finger.down_ms) >= 160
            {
                self.direct_dragging = true;
                out.push(MoonlightInputEvent::MouseButton {
                    action: BUTTON_ACTION_PRESS,
                    button: BUTTON_LEFT,
                });
            }
            return out;
        }
        if finger.moved_beyond_tap || finger.long_press_fired || self.double_tap_drag_holding {
            return out;
        }
        if now_ms.saturating_sub(finger.down_ms) >= 480 {
            let fx = finger.last_x;
            let fy = finger.last_y;
            if let Some(f) = self.fingers.get_mut(&id) {
                f.long_press_fired = true;
            }
            if self.mode == TouchMode::DirectTouch {
                let (sx, sy) = self.view_to_stream_coords(fx, fy);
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
        out
    }

    pub fn process_touches(
        &mut self,
        points: &[TouchPoint],
        now_ms: u64,
    ) -> Vec<MoonlightInputEvent> {
        let mut out = Vec::new();
        let units = self.trackpad_units_per_point.clamp(0.5, 8.0);

        // Track deltas per incoming frame
        let mut moved_single = None;

        for pt in points {
            match pt.phase {
                TouchPhase::Began => {
                    if self.fingers.is_empty() {
                        self.max_fingers_in_gesture = 1;
                        self.two_finger_moved = false;
                        self.last_two_finger_dist = None;
                        self.last_two_finger_mid = None;
                        self.double_tap_drag_holding = self.mode != TouchMode::DirectTouch
                            && !self.drag_lock_active
                            && self.last_tap_up_ms.take().is_some_and(|(up, x, y)| {
                                now_ms.saturating_sub(up) <= 300
                                    && (pt.x - x).hypot(pt.y - y) <= 48.0 * units
                            });
                    }
                    self.fingers.insert(
                        pt.id,
                        TrackedFinger {
                            start_x: pt.x,
                            start_y: pt.y,
                            last_x: pt.x,
                            last_y: pt.y,
                            down_ms: now_ms,
                            moved_beyond_tap: false,
                            long_press_fired: false,
                            motion: PointerMotion::new(now_ms),
                        },
                    );
                    self.max_fingers_in_gesture =
                        self.max_fingers_in_gesture.max(self.fingers.len());
                    if self.fingers.len() == 2 {
                        self.last_tap_up_ms = None;
                        let vals: Vec<&TrackedFinger> = self.fingers.values().collect();
                        let dx = vals[0].last_x - vals[1].last_x;
                        let dy = vals[0].last_y - vals[1].last_y;
                        self.last_two_finger_dist = Some((dx * dx + dy * dy).sqrt());
                        self.last_two_finger_mid = Some((
                            (vals[0].last_x + vals[1].last_x) * 0.5,
                            (vals[0].last_y + vals[1].last_y) * 0.5,
                        ));
                        // If a second finger lands during double-tap drag, release drag
                        if self.double_tap_drag_holding && !self.drag_lock_active {
                            self.double_tap_drag_holding = false;
                        }
                        if self.direct_dragging {
                            self.two_finger_moved = true;
                            self.direct_dragging = false;
                            out.push(MoonlightInputEvent::MouseButton {
                                action: BUTTON_ACTION_RELEASE,
                                button: BUTTON_LEFT,
                            });
                        }
                    }
                }
                TouchPhase::Moved => {
                    if let Some(f) = self.fingers.get_mut(&pt.id) {
                        // Replay the small initial displacement once a stroke
                        // starts. Tap jitter must neither move nor drag a target.
                        let (x, y) = if f.moved_beyond_tap {
                            (f.last_x, f.last_y)
                        } else {
                            (f.start_x, f.start_y)
                        };
                        f.last_x = pt.x;
                        f.last_y = pt.y;
                        let slop = if self.mode == TouchMode::DirectTouch {
                            10.0
                        } else if self.double_tap_drag_holding && !self.direct_dragging {
                            10.0 * units
                        } else {
                            1.5 * units
                        };
                        let dist_sq = (pt.x - f.start_x).powi(2) + (pt.y - f.start_y).powi(2);
                        if dist_sq > slop * slop {
                            f.moved_beyond_tap = true;
                        }
                        if self.fingers.len() == 1 && self.max_fingers_in_gesture == 1 {
                            moved_single = Some((pt.x - x, pt.y - y, pt.x, pt.y));
                        }
                    }
                }
                TouchPhase::Ended | TouchPhase::Cancelled => {
                    let removed = self.fingers.remove(&pt.id);
                    if let Some(f) = removed {
                        if pt.phase == TouchPhase::Ended && self.fingers.is_empty() {
                            if self.max_fingers_in_gesture == 1 {
                                if self.direct_dragging {
                                    self.direct_dragging = false;
                                    self.double_tap_drag_holding = false;
                                    if self.mode == TouchMode::DirectTouch {
                                        let (sx, sy) = self.view_to_stream_coords(pt.x, pt.y);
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
                                } else if !self.drag_lock_active
                                    && !f.moved_beyond_tap
                                    && !f.long_press_fired
                                    && now_ms.saturating_sub(f.down_ms) <= 260
                                {
                                    let second = self.double_tap_drag_holding;
                                    self.double_tap_drag_holding = false;
                                    if self.mode == TouchMode::DirectTouch {
                                        let (sx, sy) = self.view_to_stream_coords(pt.x, pt.y);
                                        out.push(MoonlightInputEvent::MouseMoveAbs {
                                            x: sx,
                                            y: sy,
                                            ref_w: self.stream_w as i16,
                                            ref_h: self.stream_h as i16,
                                        });
                                    }
                                    if self.mode != TouchMode::FullTrackpad || second {
                                        out.push(MoonlightInputEvent::MouseButton {
                                            action: BUTTON_ACTION_PRESS,
                                            button: BUTTON_LEFT,
                                        });
                                        out.push(MoonlightInputEvent::MouseButton {
                                            action: BUTTON_ACTION_RELEASE,
                                            button: BUTTON_LEFT,
                                        });
                                    }
                                    if self.mode != TouchMode::FullTrackpad || !second {
                                        self.last_tap_up_ms = Some((now_ms, pt.x, pt.y));
                                    }
                                } else {
                                    self.double_tap_drag_holding = false;
                                }
                            } else if self.max_fingers_in_gesture == 2
                                && !self.drag_lock_active
                                && !self.two_finger_moved
                                && now_ms.saturating_sub(f.down_ms) <= 320
                            {
                                if self.mode == TouchMode::DirectTouch {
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
                            self.last_two_finger_dist = None;
                            self.last_two_finger_mid = None;
                        } else if pt.phase == TouchPhase::Cancelled {
                            // A surviving finger must not complete the cancelled pair as a tap.
                            self.two_finger_moved = true;
                            self.last_tap_up_ms = None;
                            if self.direct_dragging && !self.drag_lock_active {
                                out.push(MoonlightInputEvent::MouseButton {
                                    action: BUTTON_ACTION_RELEASE,
                                    button: BUTTON_LEFT,
                                });
                            }
                            self.direct_dragging = false;
                            self.double_tap_drag_holding = false;
                            if self.fingers.is_empty() {
                                self.max_fingers_in_gesture = 0;
                                self.two_finger_moved = false;
                                self.last_two_finger_dist = None;
                                self.last_two_finger_mid = None;
                            }
                        }
                    }
                }
            }
        }

        // Single-finger movement handling
        if let Some((dx, dy, cur_x, cur_y)) = moved_single {
            if self.fingers.len() == 1 {
                let f_moved = self
                    .fingers
                    .values()
                    .next()
                    .is_some_and(|f| f.moved_beyond_tap && !f.long_press_fired);
                match self.mode {
                    TouchMode::TrackpadRelative | TouchMode::FullTrackpad => {
                        if !f_moved {
                            return out;
                        }
                        if self.double_tap_drag_holding && !self.direct_dragging {
                            self.direct_dragging = true;
                            out.push(MoonlightInputEvent::MouseButton {
                                action: BUTTON_ACTION_PRESS,
                                button: BUTTON_LEFT,
                            });
                        }
                        let finger = self.fingers.values_mut().next().unwrap();
                        let (ix, iy) = finger.motion.translate(
                            (dx / units, dy / units),
                            now_ms,
                            self.stream_w.max(self.stream_h),
                            self.direct_dragging || self.drag_lock_active,
                            self.trackpad_sensitivity,
                        );
                        if ix != 0 || iy != 0 {
                            out.push(MoonlightInputEvent::MouseMoveRel { dx: ix, dy: iy });
                        }
                    }
                    TouchMode::DirectTouch => {
                        let (sx, sy) = self.view_to_stream_coords(cur_x, cur_y);
                        if f_moved && !self.direct_dragging {
                            self.direct_dragging = true;
                            out.push(MoonlightInputEvent::MouseMoveAbs {
                                x: sx,
                                y: sy,
                                ref_w: self.stream_w as i16,
                                ref_h: self.stream_h as i16,
                            });
                            out.push(MoonlightInputEvent::MouseButton {
                                action: BUTTON_ACTION_PRESS,
                                button: BUTTON_LEFT,
                            });
                        } else if self.direct_dragging {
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
        }

        // Two-finger gesture handling (Pinch-zoom / Pan / Scroll)
        if self.fingers.len() == 2 {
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
                let dist_delta = dist - prev_dist;
                let scale_ratio = if prev_dist > 12.0 { dist / prev_dist } else { 1.0 };

                if dist_delta.abs() > 2.0 || pan_dx.hypot(pan_dy) > 2.0 {
                    self.two_finger_moved = true;
                }

                let is_pinch = self.mode != TouchMode::FullTrackpad
                    && !self.drag_lock_active && (scale_ratio - 1.0).abs() > 0.035;
                if is_pinch {
                    self.two_finger_moved = true;
                    out.push(self.apply_pinch_pan(scale_ratio, pan_dx, pan_dy));
                } else if pan_dx.hypot(pan_dy) > 0.25 {
                    // Even sub-2px deltas can produce scroll events. Once a pan or
                    // scroll starts, lifting both fingers must not also right-click.
                    self.two_finger_moved = true;
                    match self.mode {
                        TouchMode::TrackpadRelative | TouchMode::FullTrackpad => {
                            self.accum_scroll_v += pan_dy * self.scroll_sensitivity;
                            self.accum_scroll_h += pan_dx * self.scroll_sensitivity;
                            let sv = self.accum_scroll_v.trunc() as i16;
                            let sh = self.accum_scroll_h.trunc() as i16;
                            if sv != 0 || sh != 0 {
                                self.accum_scroll_v -= sv as f32;
                                self.accum_scroll_h -= sh as f32;
                                out.push(MoonlightInputEvent::HighResScroll {
                                    delta_v: sv,
                                    delta_h: sh,
                                });
                            }
                        }
                        TouchMode::DirectTouch => {
                            if self.zoom > 1.01 {
                                out.push(self.apply_pinch_pan(1.0, pan_dx, pan_dy));
                            } else {
                                self.accum_scroll_v += pan_dy * self.scroll_sensitivity;
                                self.accum_scroll_h += pan_dx * self.scroll_sensitivity;
                                let sv = self.accum_scroll_v.trunc() as i16;
                                let sh = self.accum_scroll_h.trunc() as i16;
                                if sv != 0 || sh != 0 {
                                    self.accum_scroll_v -= sv as f32;
                                    self.accum_scroll_h -= sh as f32;
                                    out.push(MoonlightInputEvent::HighResScroll {
                                        delta_v: sv,
                                        delta_h: sh,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            self.last_two_finger_dist = Some(dist);
            self.last_two_finger_mid = Some(mid);
        }

        out
    }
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

    fn begin_second(tr: &mut TouchInputTranslator) {
        for (phase, ts) in [(Began, 0), (Ended, 70), (Began, 140)] {
            assert!(tr.process_touches(&[point(1, 40., 30., phase)], ts).is_empty());
        }
    }

    #[test]
    fn full_pad_double_tap_clicks_once_and_single_taps_never_reposition() {
        let mut tr = pad();
        begin_second(&mut tr);
        assert_eq!(tr.process_touches(&[point(1, 40., 30., Ended)], 190),
                   [left(BUTTON_ACTION_PRESS), left(BUTTON_ACTION_RELEASE)]);
        tr.process_touches(&[point(1, 50., 30., Began)], 210);
        assert!(tr.tick_long_press(1700).is_empty());
        assert!(tr.process_touches(&[point(1, 50., 30., Ended)], 1800).is_empty());
    }

    #[test]
    fn full_pad_drag_starts_at_pointer_and_always_releases() {
        for stationary in [false, true] {
            for phase in [Ended, Cancelled] {
                let mut tr = pad();
                begin_second(&mut tr);
                assert!(tr.process_touches(&[point(1, 43., 30., Moved)], 150).is_empty());
                if stationary {
                    assert_eq!(tr.tick_long_press(360), [left(BUTTON_ACTION_PRESS)]);
                    assert!(tr.tick_long_press(560).is_empty());
                }
                let events = tr.process_touches(&[point(1, 60., 30., Moved)], 600);
                if !stationary {
                    assert_eq!(events[0], left(BUTTON_ACTION_PRESS));
                    // Replay the entire 20-point displacement at precision speed.
                    assert_eq!(events[1], MoonlightInputEvent::MouseMoveRel { dx: 16, dy: 0 });
                } else {
                    assert_eq!(events.len(), 1);
                }
                assert_eq!(tr.process_touches(&[point(1, 60., 30., phase)], 700),
                           [left(BUTTON_ACTION_RELEASE)]);
                assert!(tr.set_mode_releasing(TouchMode::DirectTouch).is_empty());
            }
        }
    }

    #[test]
    fn drag_lock_survives_lifting_and_scrolling_until_released_or_switched() {
        let mut tr = pad();
        assert_eq!(tr.set_drag_lock(true), [left(BUTTON_ACTION_PRESS)]);
        for time in [0, 300] {
            tr.process_touches(&[point(1, 20., 20., Began)], time);
            assert!(matches!(tr.process_touches(&[point(1, 70., 50., Moved)], time + 40).as_slice(),
                             [MoonlightInputEvent::MouseMoveRel { .. }]));
            assert!(tr.process_touches(&[point(1, 70., 50., Ended)], time + 60).is_empty());
        }
        tr.process_touches(&[point(1, 10., 20., Began), point(2, 75., 20., Began)], 800);
        assert!(matches!(tr.process_touches(&[point(1, 10., 40., Moved),
            point(2, 75., 40., Moved)], 840).as_slice(), [MoonlightInputEvent::HighResScroll { .. }]));
        assert_eq!(tr.set_mode_releasing(TouchMode::TrackpadRelative), [left(BUTTON_ACTION_RELEASE)]);
        assert!(tr.set_drag_lock(false).is_empty());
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
    fn resized_zoomed_viewport_preserves_center_and_visible_edges() {
        let mut tr = TouchInputTranslator::new(TouchMode::DirectTouch, 2377., 1060., 1920, 1080);
        tr.apply_pinch_pan(1.5, 150., 0.);
        tr.set_viewport(1426., 307., 1920, 1080);
        // The narrower scaled image has no horizontal pan remaining.
        assert_eq!(tr.view_to_stream_coords(713., 153.5), (960, 540));
        let edge = 307. * 1.5 * 1920. / 1080. / 2.;
        assert_eq!(tr.view_to_stream_coords(713. - edge, 0.), (0, 180));
        assert_eq!(tr.view_to_stream_coords(713. + edge, 307.), (1920, 900));
        tr.set_viewport(1200., 2377., 1920, 1080);
        assert_eq!(tr.view_to_stream_coords(600., 1188.5), (960, 540));
    }
}

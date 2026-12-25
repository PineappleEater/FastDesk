//! Three or more fingers swipe anywhere, on the picture as well as on the pad, and do what the
//! trackpad of the computer at the other end does. They arrive as its usual key combinations.
//!
//! Up shows all windows. Down shows the desktop, or on a Mac the windows of the app. The other way
//! brings back what was there. Sideways goes to the next window, or on a Mac to the next space. Four
//! fingers sideways go to the next desktop of Windows.

use super::{
    MoonlightInputEvent, TouchInputTranslator, BUTTON_ACTION_PRESS, MOD_ALT, MOD_CTRL, MOD_EXTENDED,
    MOD_META, MOD_SHIFT,
};

/// Points until a swipe counts.
const START: f32 = 32.0;
/// Points back until the same stroke undoes it.
const BACK: f32 = 48.0;
/// Points from one window to the next while the switcher is open.
const STEP: f32 = 36.0;
/// A quick swipe goes to the previous window only. The fingers travel further than one step then.
const SETTLE_MS: u64 = 200;

const VK_TAB: i16 = 0x09;
const VK_LEFT: i16 = 0x25;
const VK_UP: i16 = 0x26;
const VK_RIGHT: i16 = 0x27;
const VK_DOWN: i16 = 0x28;
const VK_D: i16 = 0x44;

const MODIFIER_KEYS: [(u8, i16); 4] = [(MOD_CTRL, 0xA2), (MOD_ALT, 0xA4), (MOD_META, 0x5B), (MOD_SHIFT, 0xA0)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone)]
pub(super) struct Swipe {
    fingers: Vec<u32>,
    most: usize,
    at: (f32, f32),
    travel: (f32, f32),
    done: Option<Way>,
    /// The switcher of Windows is open, with Alt held down, since then.
    switching: Option<u64>,
}

fn key(vk: i16, down: bool, modifiers: u8) -> MoonlightInputEvent {
    MoonlightInputEvent::Keyboard { vk, down, modifiers }
}

/// Presses `vk` with `modifiers`, of which the computer already sees `held`.
fn chord(held: u8, modifiers: u8, vk: i16) -> Vec<MoonlightInputEvent> {
    let extra = if (VK_LEFT..=VK_DOWN).contains(&vk) { MOD_EXTENDED } else { 0 };
    let keys = MODIFIER_KEYS.iter().filter(|(bit, _)| modifiers & !held & bit != 0);
    let mut out = Vec::new();
    let mut active = held;
    for &(bit, vk) in keys.clone() {
        active |= bit;
        out.push(key(vk, true, active));
    }
    out.push(key(vk, true, active | extra));
    out.push(key(vk, false, active | extra));
    for &(bit, vk) in keys.rev() {
        active &= !bit;
        out.push(key(vk, false, active));
    }
    out
}

impl TouchInputTranslator {
    /// Follows three or more fingers. Call once per batch while they are down.
    pub(super) fn swipe(&mut self, now_ms: u64) -> Vec<MoonlightInputEvent> {
        let units = self.trackpad_units_per_point.clamp(0.5, 8.0);
        let count = self.fingers.len() as f32;
        let at = self.fingers.values().fold((0.0, 0.0), |sum, f| (sum.0 + f.last_x / count, sum.1 + f.last_y / count));
        let mut fingers: Vec<u32> = self.fingers.keys().copied().collect();
        fingers.sort_unstable();
        let swipe = self.swipe.get_or_insert_with(|| Swipe {
            fingers: Vec::new(), most: 0, at, travel: (0.0, 0.0), done: None, switching: None,
        });
        // The middle jumps when a finger comes or goes.
        if swipe.fingers == fingers {
            swipe.travel.0 += (at.0 - swipe.at.0) / units;
            swipe.travel.1 += (at.1 - swipe.at.1) / units;
        }
        swipe.most = swipe.most.max(fingers.len());
        swipe.fingers = fingers;
        swipe.at = at;

        if let Some(since) = swipe.switching {
            let mut out = Vec::new();
            if now_ms.saturating_sub(since) < SETTLE_MS {
                swipe.travel.0 = 0.0;
            }
            for _ in 0..4 {
                if swipe.travel.0.abs() < STEP {
                    break;
                }
                let back = swipe.travel.0 < 0.0;
                swipe.travel.0 -= STEP.copysign(swipe.travel.0);
                out.extend(chord(MOD_ALT, if back { MOD_ALT | MOD_SHIFT } else { MOD_ALT }, VK_TAB));
            }
            return out;
        }

        // Going on the same way adds nothing, so turning back counts from where the fingers turn.
        let (x, y) = &mut swipe.travel;
        match swipe.done {
            Some(Way::Up) => (*x, *y) = (0.0, y.max(0.0)),
            Some(Way::Down) => (*x, *y) = (0.0, y.min(0.0)),
            Some(Way::Left) => (*x, *y) = (x.max(0.0), 0.0),
            Some(Way::Right) => (*x, *y) = (x.min(0.0), 0.0),
            None => {}
        }
        let enough = if swipe.done.is_some() { BACK } else { START };
        if x.abs().max(y.abs()) < enough {
            return Vec::new();
        }
        let way = match (x.abs() > y.abs(), *x > 0.0, *y > 0.0) {
            (true, true, _) => Way::Right,
            (true, false, _) => Way::Left,
            (false, _, true) => Way::Down,
            (false, _, false) => Way::Up,
        };
        swipe.travel = (0.0, 0.0);
        swipe.done = Some(way);
        // The desktops move with the fingers, so a swipe to the left brings the one on the right.
        let beside = if way == Way::Left { VK_RIGHT } else { VK_LEFT };
        match way {
            Way::Up | Way::Down => self.swipe_upright(way),
            _ if self.remote_mac => chord(0, MOD_CTRL, beside),
            _ if swipe.most > 3 => chord(0, MOD_CTRL | MOD_META, beside),
            _ => {
                swipe.switching = Some(now_ms);
                self.shown = None;
                let mut out = vec![key(0xA4, true, MOD_ALT)];
                out.extend(chord(MOD_ALT, MOD_ALT, VK_TAB));
                out
            }
        }
    }

    fn swipe_upright(&mut self, way: Way) -> Vec<MoonlightInputEvent> {
        // The same keys open a view and close it. A swipe the other way closes what is open.
        let open = self.shown.take();
        if open.is_none() {
            self.shown = Some(way);
        }
        match (open.unwrap_or(way), self.remote_mac) {
            (Way::Up, true) => chord(0, MOD_CTRL, VK_UP),
            (_, true) => chord(0, MOD_CTRL, VK_DOWN),
            (Way::Up, false) => chord(0, MOD_META, VK_TAB),
            (_, false) => chord(0, MOD_META, VK_D),
        }
    }

    /// Fewer than three fingers are left. The window chosen in the switcher comes to the front.
    pub(super) fn end_swipe(&mut self) -> Option<MoonlightInputEvent> {
        self.swipe.take()?.switching.map(|_| key(0xA4, false, 0))
    }

    /// A click leaves the view of all windows or puts a window on the desktop.
    pub(super) fn note_clicks(&mut self, events: &[MoonlightInputEvent]) {
        if events.iter().any(|event| matches!(event, MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_PRESS, .. })) {
            self.shown = None;
        }
    }
}

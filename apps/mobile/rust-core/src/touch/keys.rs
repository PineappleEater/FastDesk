//! The portrait mouse keys are part of the pad. A finger that lands on one and slides moves the
//! pointer like anywhere else. A quick tap clicks on lift, and resting presses and holds it. The
//! landscape left button beside the controls presses immediately on touch.

use super::{
    left_button, MoonlightInputEvent, PointerMotion, TouchInputTranslator, TouchPhase, TouchPoint,
    BUTTON_ACTION_PRESS, BUTTON_ACTION_RELEASE, BUTTON_LEFT, BUTTON_RIGHT,
};

/// What a finger landed on, when that is not simply the picture or the pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    LeftKey,
    RightKey,
    /// The strip beside the pad on which one finger scrolls.
    Strip,
    /// The standalone left button in the upper half of the left bezel in landscape.
    SideLeftKey,
    /// The standalone right button in the lower half of the left bezel in landscape.
    SideRightKey,
}

impl Place {
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::LeftKey),
            2 => Some(Self::RightKey),
            3 => Some(Self::Strip),
            4 => Some(Self::SideLeftKey),
            5 => Some(Self::SideRightKey),
            _ => None,
        }
    }
}

fn is_side_key(place: Place) -> bool {
    matches!(place, Place::SideLeftKey | Place::SideRightKey)
}

/// Natural press-settle delay before a resting thumb holds a portrait key down.
const REST_MS: u64 = 190;
/// Minimum hold/highlight duration for a quick tap so remote apps and the eye register it.
const KEY_TAP_FLASH_MS: u64 = 65;
/// Points a finger may roll while it rests.
const ROLL: f32 = 6.0;

/// A finger on a key that has not become an ordinary finger on the pad.
#[derive(Debug, Clone)]
pub(super) struct KeyFinger {
    place: Place,
    start: (f32, f32),
    last: (f32, f32),
    down_ms: u64,
    held: bool,
    /// It will not press, however long it rests.
    idle: bool,
    dragging: bool,
    motion: PointerMotion,
}

impl KeyFinger {
    fn button(&self) -> u8 {
        if matches!(self.place, Place::RightKey | Place::SideRightKey) { BUTTON_RIGHT } else { BUTTON_LEFT }
    }
}

impl TouchInputTranslator {
    /// Call before the finger `id` begins, when it is about to land on one of these.
    pub fn land(&mut self, id: u32, place: Place) {
        self.landed.insert(id, place);
    }

    pub fn holds_key(&self, button: u8) -> bool {
        self.keys.values().any(|key| key.held && key.button() == button)
            || self.key_tap_release.is_some_and(|(b, _)| b == button)
    }

    pub(super) fn has_resting_key(&self) -> bool {
        self.keys.values().any(|key| !key.held && !key.idle)
    }

    pub(super) fn flush_key_tap(&mut self) -> Option<MoonlightInputEvent> {
        let (button, _) = self.key_tap_release.take()?;
        if button == BUTTON_LEFT && (self.keys.values().any(|k| k.held && k.button() == BUTTON_LEFT) || self.drag_lock_active) {
            return None;
        }
        if button == BUTTON_RIGHT && self.keys.values().any(|k| k.held && k.button() == BUTTON_RIGHT) {
            return None;
        }
        Some(MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_RELEASE, button })
    }

    /// Bits 0 and 1: the left and right key are down. Bit 2: a finger scrolls on the strip.
    /// Bit 3: left-button drag is engaged (for double-tap-hold haptic feedback).
    /// From bit 8: how many fingers move the pointer, the page or the picture.
    pub fn state_code(&self) -> u32 {
        u32::from(self.holds_key(BUTTON_LEFT))
            | u32::from(self.holds_key(BUTTON_RIGHT)) << 1
            | u32::from(self.in_scroll_strip && self.fingers.len() == 1 && self.max_fingers_in_gesture == 1) << 2
            | u32::from(self.direct_dragging) << 3
            | (self.fingers.len() as u32) << 8
    }

    pub fn process_touches(&mut self, points: &[TouchPoint], now_ms: u64) -> Vec<MoonlightInputEvent> {
        let mut out = self.press_rested(now_ms);
        let mut lifted = Vec::new();
        let mut pass = Vec::with_capacity(points.len() + 2);
        for &pt in points {
            match pt.phase {
                TouchPhase::Began => {
                    self.brushed = None;
                    out.extend(self.flush_key_tap());
                    if let Some(place) = self.landed.get(&pt.id).copied().filter(|&at| at != Place::Strip) {
                        self.landed.remove(&pt.id);
                        if is_side_key(place) {
                            self.keys.insert(pt.id, KeyFinger {
                                place,
                                start: (pt.x, pt.y),
                                last: (pt.x, pt.y),
                                down_ms: now_ms,
                                held: true,
                                idle: false,
                                dragging: false,
                                motion: PointerMotion::new(now_ms),
                            });
                            if place == Place::SideLeftKey {
                                out.extend(self.set_drag_lock(true));
                            } else if self.keys.values().filter(|k| k.held && k.button() == BUTTON_RIGHT).count() == 1 {
                                out.push(MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_PRESS, button: BUTTON_RIGHT });
                            }
                        } else {
                            let idle = self.swipe.is_some() || self.fingers.values().any(|f| f.moved_beyond_tap);
                            self.keys.insert(pt.id, KeyFinger {
                                place,
                                start: (pt.x, pt.y),
                                last: (pt.x, pt.y),
                                down_ms: now_ms,
                                held: false,
                                idle,
                                dragging: false,
                                motion: PointerMotion::new(now_ms),
                            });
                        }
                    } else {
                        pass.push(pt);
                    }
                }
                TouchPhase::Moved => match self.keys.remove(&pt.id) {
                    Some(key) => out.extend(self.key_moved(key, pt, now_ms, &mut pass)),
                    None => pass.push(pt),
                },
                TouchPhase::Ended | TouchPhase::Cancelled => match self.keys.remove(&pt.id) {
                    Some(key) if key.held => {
                        let button = key.button();
                        if !self.keys.values().any(|other| other.held && other.button() == button) {
                            if is_side_key(key.place)
                                && pt.phase == TouchPhase::Ended
                                && now_ms.saturating_sub(key.down_ms) < KEY_TAP_FLASH_MS
                                && !self.fingers.values().any(|f| f.moved_beyond_tap)
                            {
                                if key.place == Place::SideLeftKey {
                                    self.drag_lock_active = false;
                                }
                                self.key_tap_release = Some((button, key.down_ms + KEY_TAP_FLASH_MS));
                            } else {
                                lifted.push(button);
                            }
                        }
                    }
                    Some(key) if pt.phase == TouchPhase::Ended && !key.idle => {
                        if self.fingers.len() == 1 && self.fingers.values().all(|f| !f.moved_beyond_tap) {
                            self.brushed = Some((pt.id, key));
                        } else if self.fingers.is_empty() && self.keys.is_empty() && self.swipe.is_none() {
                            let button = key.button();
                            if button == BUTTON_LEFT && self.drag_lock_active {
                                out.extend(self.set_drag_lock(false));
                            } else {
                                out.push(MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_PRESS, button });
                                self.key_tap_release = Some((button, now_ms + KEY_TAP_FLASH_MS));
                            }
                        }
                    }
                    Some(_) => {}
                    None => {
                        if pt.phase == TouchPhase::Ended {
                            self.pair_with_key(pt.id, &mut pass);
                        }
                        pass.push(pt);
                    }
                },
            }
        }
        if pass.is_empty() {
            out.extend(self.expire_hold(now_ms));
        } else {
            out.extend(self.process_fingers(&pass, now_ms));
        }
        for button in lifted {
            out.extend(self.release_key(button));
        }
        self.note_clicks(&out);
        out
    }

    fn key_moved(&mut self, mut key: KeyFinger, pt: TouchPoint, now_ms: u64, pass: &mut Vec<TouchPoint>) -> Option<MoonlightInputEvent> {
        // The landscape side buttons are strictly buttons; moving a thumb on them never moves the pointer.
        if is_side_key(key.place) {
            key.last = (pt.x, pt.y);
            self.keys.insert(pt.id, key);
            return None;
        }
        let units = self.trackpad_units_per_point.clamp(0.5, 8.0);
        let mut event = None;
        let rolled = (pt.x - key.start.0).hypot(pt.y - key.start.1) > ROLL * units;
        if !key.held {
            if rolled {
                self.join(pt.id, &key, pass);
                pass.push(pt);
                return None;
            }
            key.motion.note_rest(now_ms);
        } else if !self.fingers.is_empty() {
            // Another finger moves the pointer. The one on the key may roll meanwhile.
            key.start = (pt.x, pt.y);
            key.dragging = false;
            key.motion.note_rest(now_ms);
        } else if key.dragging {
            let delta = ((pt.x - key.last.0) / units, (pt.y - key.last.1) / units);
            let (dx, dy) = key.motion.translate(
                delta,
                now_ms,
                self.stream_w.max(self.stream_h),
                self.trackpad_sensitivity / self.zoom,
            );
            event = (dx != 0 || dy != 0).then_some(MoonlightInputEvent::MouseMoveRel { dx, dy });
        } else if rolled {
            key.dragging = true;
            key.motion.note_rest(now_ms);
        }
        key.last = (pt.x, pt.y);
        self.keys.insert(pt.id, key);
        event
    }

    /// The finger counts like any other from now on.
    fn join(&mut self, id: u32, key: &KeyFinger, pass: &mut Vec<TouchPoint>) {
        self.landed.insert(id, key.place);
        pass.push(TouchPoint { id, x: key.start.0, y: key.start.1, phase: TouchPhase::Began });
    }

    /// Before the finger `id` lifts: when another one touched a key meanwhile, both together are a
    /// tap with two fingers and not a click.
    fn pair_with_key(&mut self, id: u32, pass: &mut Vec<TouchPoint>) {
        if self.fingers.len() != 1 || self.fingers.get(&id).map_or(true, |f| f.moved_beyond_tap) {
            return;
        }
        if let Some((other, key)) = self.brushed.take() {
            self.join(other, &key, pass);
            pass.push(TouchPoint { id: other, x: key.last.0, y: key.last.1, phase: TouchPhase::Ended });
        } else if let Some(other) = self.keys.iter().find_map(|(&other, key)| (!key.held && !is_side_key(key.place)).then_some(other)) {
            let key = self.keys.remove(&other).expect("found above");
            self.join(other, &key, pass);
        }
    }

    pub(super) fn press_rested(&mut self, now_ms: u64) -> Vec<MoonlightInputEvent> {
        // A hand that swipes with three fingers may rest its thumb there, also after the swipe.
        if self.swipe.is_some() {
            self.keys.values_mut().for_each(|key| key.idle |= !key.held);
        }
        let mut buttons = Vec::new();
        for key in self.keys.values_mut().filter(|key| !key.held && !key.idle && now_ms.saturating_sub(key.down_ms) >= REST_MS) {
            key.held = true;
            key.start = key.last;
            buttons.push(key.button());
        }
        let mut out = Vec::new();
        for button in buttons {
            if self.key_tap_release.is_some_and(|(b, _)| b == button) {
                out.extend(self.flush_key_tap());
            }
            if button == BUTTON_LEFT {
                out.extend(self.set_drag_lock(true));
            } else if self.keys.values().filter(|key| key.held && key.button() == button).count() == 1 {
                out.push(MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_PRESS, button });
            }
        }
        out
    }

    fn release_key(&mut self, button: u8) -> Vec<MoonlightInputEvent> {
        if button == BUTTON_LEFT {
            return self.set_drag_lock(false);
        }
        vec![MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_RELEASE, button }]
    }

    /// The input goes away while fingers are still on the keys.
    pub(super) fn release_keys(&mut self) -> Vec<MoonlightInputEvent> {
        let mut out = Vec::new();
        let left_held = self.keys.values().any(|k| k.held && k.button() == BUTTON_LEFT);
        let right_held = self.keys.values().any(|k| k.held && k.button() == BUTTON_RIGHT);
        if left_held && std::mem::take(&mut self.drag_lock_active) {
            out.push(left_button(BUTTON_ACTION_RELEASE));
        }
        if right_held {
            out.push(MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_RELEASE, button: BUTTON_RIGHT });
        }
        out.extend(self.flush_key_tap());
        self.keys.clear();
        out
    }
}

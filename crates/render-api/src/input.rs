use std::collections::BTreeSet;

use fastdesk_core_proto::control::CoreInputEvent;

/// Tracks the keys and buttons forwarded from one native stream window.
#[derive(Default)]
pub struct HeldInput {
    mouse_buttons: BTreeSet<u8>,
    keys: BTreeSet<(u16, u16)>,
}

impl HeldInput {
    /// Records a native event queued for forwarding.
    pub fn record(&mut self, ev: CoreInputEvent) {
        match ev {
            CoreInputEvent::MouseButton { button, down: true } => {
                self.mouse_buttons.insert(button);
            }
            CoreInputEvent::MouseButton {
                button,
                down: false,
            } => {
                self.mouse_buttons.remove(&button);
            }
            CoreInputEvent::Key {
                vk,
                scancode,
                down: true,
                ..
            } => {
                self.keys.insert((vk, scancode));
            }
            CoreInputEvent::Key {
                vk,
                scancode,
                down: false,
                ..
            } => {
                self.keys.remove(&(vk, scancode));
            }
            CoreInputEvent::ResetInput => {
                self.mouse_buttons.clear();
                self.keys.clear();
            }
            CoreInputEvent::MouseMoveAbs { .. }
            | CoreInputEvent::MouseMoveRel { .. }
            | CoreInputEvent::MouseScroll { .. }
            | CoreInputEvent::SpecialCombo { .. } => {}
        }
    }

    /// Drains the tracked state, ending mouse drags before releasing modifiers.
    pub fn take_releases(&mut self) -> Vec<CoreInputEvent> {
        if self.mouse_buttons.is_empty() && self.keys.is_empty() {
            return Vec::new();
        }
        let mut releases = Vec::with_capacity(self.mouse_buttons.len() + self.keys.len());
        releases.extend(
            std::mem::take(&mut self.mouse_buttons)
                .into_iter()
                .map(|button| CoreInputEvent::MouseButton {
                    button,
                    down: false,
                }),
        );

        for priority in 0..=4 {
            releases.extend(
                self.keys
                    .iter()
                    .copied()
                    .filter(|&(vk, _)| release_priority(vk) == priority)
                    .map(|(vk, scancode)| CoreInputEvent::Key {
                        vk,
                        scancode,
                        down: false,
                        mods: 0,
                    }),
            );
        }
        self.keys.clear();
        releases
    }
}

fn release_priority(vk: u16) -> u8 {
    // Release Alt before Ctrl to avoid activating the remote Windows menu.
    match vk & 0x00ff {
        0x12 | 0xa4 | 0xa5 => 1,
        0x10 | 0xa0 | 0xa1 => 2,
        0x11 | 0xa2 | 0xa3 => 3,
        0x5b | 0x5c => 4,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(vk: u16, scancode: u16, down: bool, mods: u8) -> CoreInputEvent {
        CoreInputEvent::Key {
            vk,
            scancode,
            down,
            mods,
        }
    }

    fn button(button: u8, down: bool) -> CoreInputEvent {
        CoreInputEvent::MouseButton { button, down }
    }

    #[test]
    fn repeated_presses_produce_one_release_per_key_or_button() {
        let mut held = HeldInput::default();
        held.record(key(0xa2, 0x1d, true, 2));
        held.record(key(0x41, 0x1e, true, 2));
        held.record(key(0x41, 0x1e, true, 3));
        held.record(button(1, true));
        held.record(button(1, true));

        assert_eq!(
            held.take_releases(),
            [
                button(1, false),
                key(0x41, 0x1e, false, 0),
                key(0xa2, 0x1d, false, 0),
            ]
        );
        assert!(held.take_releases().is_empty());
    }

    #[test]
    fn alt_is_released_before_control_even_with_extended_vk_codes() {
        let mut held = HeldInput::default();
        held.record(key(0x11, 0, true, 2));
        held.record(key(0x80a5, 0, true, 6));
        assert_eq!(
            held.take_releases(),
            [key(0x80a5, 0, false, 0), key(0x11, 0, false, 0)]
        );
    }

    #[test]
    fn forwarded_releases_remove_only_the_matching_press() {
        let mut held = HeldInput::default();
        held.record(key(0x0d, 0x1c, true, 2));
        held.record(key(0x0d, 0xe01c, true, 2));
        held.record(key(0x0d, 0x1c, false, 0));
        held.record(button(2, true));
        held.record(button(2, false));
        held.record(button(1, false));

        assert_eq!(held.take_releases(), [key(0x0d, 0xe01c, false, 0)]);
    }

    #[test]
    fn window_states_drain_and_reset_independently() {
        let mut primary = HeldInput::default();
        let mut auxiliary = HeldInput::default();
        primary.record(button(1, true));
        primary.record(key(0x41, 0x1e, true, 0));
        auxiliary.record(button(3, true));
        auxiliary.record(key(0xa1, 0x36, true, 1));

        assert_eq!(
            primary.take_releases(),
            [button(1, false), key(0x41, 0x1e, false, 0)]
        );

        primary.record(button(2, true));
        primary.record(key(0x42, 0x30, true, 0));
        primary.record(CoreInputEvent::ResetInput);
        assert!(primary.take_releases().is_empty());
        assert_eq!(
            auxiliary.take_releases(),
            [button(3, false), key(0xa1, 0x36, false, 0)]
        );
    }

    #[test]
    fn non_persistent_input_produces_no_releases() {
        let mut held = HeldInput::default();
        held.record(CoreInputEvent::MouseMoveAbs {
            x: 10,
            y: 20,
            ref_w: 100,
            ref_h: 100,
        });
        held.record(CoreInputEvent::MouseMoveRel { dx: 1, dy: -1 });
        held.record(CoreInputEvent::MouseScroll {
            vertical: 1,
            horizontal: 0,
        });
        held.record(CoreInputEvent::SpecialCombo { combo_id: 1 });

        assert!(held.take_releases().is_empty());
    }
}

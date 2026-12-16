use std::collections::BTreeMap;

use fastdesk_core_proto::control::CoreInputEvent;
use fastdesk_input_map::{KeyAction, Modifiers, ShortcutMapper};
use fastdesk_proto::{KeymapMode, OsKind};
use fastdesk_render_api::HeldInput;

const SHIFT: u8 = 0x01;
const CTRL: u8 = 0x02;
const ALT: u8 = 0x04;
const META: u8 = 0x08;

#[derive(Clone, Copy)]
enum Press {
    Local,
    Remote { vk: u16, ctrl_as_cmd: bool },
}

#[derive(Default)]
pub(crate) struct Input {
    presses: BTreeMap<u32, Press>,
    buttons: u8,
    held: HeldInput,
}

impl Input {
    /// Translate an evdev scancode from winit's Linux physical key API.
    pub fn key(
        &mut self,
        scan: u32,
        down: bool,
        host: OsKind,
        mode: KeymapMode,
    ) -> Vec<CoreInputEvent> {
        if !down {
            let Some(Press::Remote { vk, ctrl_as_cmd }) = self.presses.remove(&scan) else {
                return Vec::new();
            };
            // Main Enter and keypad Enter share a host VK.
            if self
                .presses
                .values()
                .any(|press| matches!(press, Press::Remote { vk: held, .. } if *held == vk))
            {
                return Vec::new();
            }
            return self.emit_key(vk, ctrl_as_cmd, false);
        }

        if self.presses.contains_key(&scan) {
            return self.repeat(scan);
        }

        let Some(vk) = evdev_vk(scan) else {
            return Vec::new();
        };
        let mods = self.modifiers();
        let mapper = ShortcutMapper::new(OsKind::Linux, host, mode);
        let action = mapper.map_key(
            shortcut_name(vk, &mut [0; 4]),
            Modifiers {
                shift: mods & SHIFT != 0,
                ctrl: mods & CTRL != 0,
                alt_or_opt: mods & ALT != 0,
                meta_or_cmd: mods & META != 0,
            },
        );
        match action {
            KeyAction::LocalGuard { .. } => {
                self.presses.insert(scan, Press::Local);
                Vec::new()
            }
            KeyAction::Forward { modifiers, .. } => {
                let ctrl_as_cmd = mods & CTRL != 0 && !modifiers.ctrl && modifiers.meta_or_cmd;
                self.presses.insert(scan, Press::Remote { vk, ctrl_as_cmd });
                self.emit_key(vk, ctrl_as_cmd, true)
            }
        }
    }

    /// Repeat only keys whose initial press was forwarded.
    pub fn repeat(&mut self, scan: u32) -> Vec<CoreInputEvent> {
        match self.presses.get(&scan).copied() {
            Some(Press::Remote { vk, ctrl_as_cmd }) if modifier_bit(vk) == 0 => {
                self.emit_key(vk, ctrl_as_cmd, true)
            }
            _ => Vec::new(),
        }
    }

    /// Accept Moonlight buttons (left, middle, right, back, forward).
    pub fn button(&mut self, button: u8, down: bool) -> Vec<CoreInputEvent> {
        if !(1..=5).contains(&button) {
            return Vec::new();
        }
        let bit = 1 << (button - 1);
        if (self.buttons & bit != 0) == down {
            return Vec::new();
        }
        self.buttons ^= bit;
        let event = CoreInputEvent::MouseButton { button, down };
        self.held.record(event);
        vec![event]
    }

    pub fn reset(&mut self) -> Vec<CoreInputEvent> {
        self.presses.clear();
        self.buttons = 0;
        self.held.take_releases()
    }

    fn modifiers(&self) -> u8 {
        self.presses.values().fold(0, |bits, press| match press {
            Press::Local => bits,
            Press::Remote { vk, .. } => bits | modifier_bit(*vk),
        })
    }

    fn emit_key(&mut self, vk: u16, ctrl_as_cmd: bool, down: bool) -> Vec<CoreInputEvent> {
        let mut mods = self.modifiers();
        if ctrl_as_cmd && mods & CTRL != 0 {
            // The macOS host uses the event's mask for non-modifier keys.
            mods = (mods & !CTRL) | META;
        }
        let event = CoreInputEvent::Key {
            vk,
            // Both native hosts translate VKs to platform keycodes.
            scancode: 0,
            down,
            mods,
        };
        self.held.record(event);
        vec![event]
    }
}

fn modifier_bit(vk: u16) -> u8 {
    match vk {
        0xa0 | 0xa1 => SHIFT,
        0xa2 | 0xa3 => CTRL,
        0xa4 | 0xa5 => ALT,
        0x5b | 0x5c => META,
        _ => 0,
    }
}

fn shortcut_name(vk: u16, letter: &mut [u8; 4]) -> &str {
    match vk {
        0x41..=0x5a => char::from(vk as u8).encode_utf8(letter),
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0d => "Enter",
        0xbb => "=",
        0xbd => "-",
        0xbf => "/",
        0xdb => "[",
        0xdd => "]",
        _ => "",
    }
}

fn evdev_vk(scan: u32) -> Option<u16> {
    let vk = match scan {
        1 => 0x1b, // Escape
        2..=10 => 0x31 + (scan - 2) as u16,
        11 => 0x30,
        12 => 0xbd, // Minus
        13 => 0xbb, // Equal
        14 => 0x08, // Backspace
        15 => 0x09, // Tab
        16..=25 => u16::from(b"QWERTYUIOP"[(scan - 16) as usize]),
        26 => 0xdb,      // Left bracket
        27 => 0xdd,      // Right bracket
        28 | 96 => 0x0d, // Enter
        29 => 0xa2,      // Left Ctrl
        30..=38 => u16::from(b"ASDFGHJKL"[(scan - 30) as usize]),
        39 => 0xba, // Semicolon
        40 => 0xde, // Apostrophe
        41 => 0xc0, // Grave
        42 => 0xa0, // Left Shift
        43 => 0xdc, // Backslash
        44..=50 => u16::from(b"ZXCVBNM"[(scan - 44) as usize]),
        51 => 0xbc,                           // Comma
        52 => 0xbe,                           // Period
        53 => 0xbf,                           // Slash
        54 => 0xa1,                           // Right Shift
        55 => 0x6a,                           // Numpad Multiply
        56 => 0xa4,                           // Left Alt
        57 => 0x20,                           // Space
        58 => 0x14,                           // Caps Lock
        59..=68 => 0x70 + (scan - 59) as u16, // F1–F10
        69 => 0x90,                           // Num Lock
        70 => 0x91,                           // Scroll Lock
        71..=73 => 0x67 + (scan - 71) as u16,
        74 => 0x6d, // Numpad Subtract
        75..=77 => 0x64 + (scan - 75) as u16,
        78 => 0x6b, // Numpad Add
        79..=81 => 0x61 + (scan - 79) as u16,
        82 => 0x60,                              // Numpad 0
        83 => 0x6e,                              // Numpad Decimal
        86 => 0xe2,                              // ISO extra key
        87..=88 => 0x7a + (scan - 87) as u16,    // F11–F12
        97 => 0xa3,                              // Right Ctrl
        98 => 0x6f,                              // Numpad Divide
        99 => 0x2c,                              // Print Screen
        100 => 0xa5,                             // Right Alt
        102 => 0x24,                             // Home
        103 => 0x26,                             // Up
        104 => 0x21,                             // Page Up
        105 => 0x25,                             // Left
        106 => 0x27,                             // Right
        107 => 0x23,                             // End
        108 => 0x28,                             // Down
        109 => 0x22,                             // Page Down
        110 => 0x2d,                             // Insert
        111 => 0x2e,                             // Delete
        113..=115 => 0xad + (scan - 113) as u16, // Mute, Volume Down, Volume Up
        119 => 0x13,                             // Pause
        125..=126 => 0x5b + (scan - 125) as u16, // Left and right Super
        127 | 139 => 0x5d,                       // Context Menu
        158..=159 => 0xa6 + (scan - 158) as u16, // Browser Back and Forward
        163 => 0xb0,                             // Next Track
        164 => 0xb3,                             // Play/Pause
        165 => 0xb1,                             // Previous Track
        166 => 0xb2,                             // Stop Media
        172 => 0xac,                             // Browser Home
        183..=194 => 0x7c + (scan - 183) as u16, // F13–F24
        _ => return None,
    };
    Some(vk)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(vk: u16, down: bool, mods: u8) -> CoreInputEvent {
        CoreInputEvent::Key {
            vk,
            scancode: 0,
            down,
            mods,
        }
    }

    #[test]
    fn linux_office_shortcut_remaps_only_the_mac_key_mask() {
        for (host, mode, expected) in [
            (OsKind::MacOS, KeymapMode::OfficeSmart, META),
            (OsKind::MacOS, KeymapMode::Passthrough, CTRL),
            (OsKind::Windows, KeymapMode::OfficeSmart, CTRL),
        ] {
            let mut input = Input::default();
            assert_eq!(input.key(97, true, host, mode), [key(0xa3, true, CTRL)]);
            assert_eq!(input.key(47, true, host, mode), [key(0x56, true, expected)]);
            assert_eq!(input.repeat(47), [key(0x56, true, expected)]);
            assert_eq!(input.key(97, false, host, mode), [key(0xa3, false, 0)]);
            assert_eq!(input.key(47, false, host, mode), [key(0x56, false, 0)]);
            assert!(input.reset().is_empty());
        }
    }

    #[test]
    fn local_alt_tab_consumes_repeats_and_release_after_alt_goes_up() {
        let host = OsKind::Windows;
        let mut input = Input::default();
        let mode = KeymapMode::OfficeSmart;
        assert_eq!(input.key(56, true, host, mode), [key(0xa4, true, ALT)]);
        assert!(input.key(15, true, host, mode).is_empty());
        assert_eq!(input.key(56, false, host, mode), [key(0xa4, false, 0)]);
        assert!(input.repeat(15).is_empty());
        assert!(input.key(15, false, host, mode).is_empty());
        assert_eq!(input.key(15, true, host, mode), [key(0x09, true, 0)]);
        assert_eq!(input.reset(), [key(0x09, false, 0)]);
    }

    #[test]
    fn both_modifier_sides_and_shared_virtual_keys_release_independently() {
        let mut input = Input::default();
        let mut event =
            |scan, down| input.key(scan, down, OsKind::Windows, KeymapMode::Passthrough);
        assert_eq!(event(42, true), [key(0xa0, true, SHIFT)]);
        assert_eq!(event(54, true), [key(0xa1, true, SHIFT)]);
        assert_eq!(event(42, false), [key(0xa0, false, SHIFT)]);
        assert_eq!(event(28, true), [key(0x0d, true, SHIFT)]);
        assert_eq!(event(96, true), [key(0x0d, true, SHIFT)]);
        assert!(event(28, false).is_empty());
        assert_eq!(event(96, false), [key(0x0d, false, SHIFT)]);
        assert_eq!(input.reset(), [key(0xa1, false, 0)]);
    }

    #[test]
    fn reset_drains_only_forwarded_keys_and_buttons_once() {
        let mut input = Input::default();
        let host = OsKind::Windows;
        let mode = KeymapMode::OfficeSmart;
        assert!(input.key(u32::MAX, true, host, mode).is_empty());
        assert!(input.key(16, false, host, mode).is_empty());
        assert!(input.button(0, true).is_empty());
        assert!(input.button(6, true).is_empty());
        assert!(input.button(1, false).is_empty());
        input.button(1, true);
        assert!(input.button(1, true).is_empty());
        input.key(29, true, host, mode);
        input.key(56, true, host, mode);
        input.key(103, true, host, mode);
        input.key(15, true, host, mode);
        assert_eq!(
            input.reset(),
            [
                CoreInputEvent::MouseButton {
                    button: 1,
                    down: false,
                },
                key(0x26, false, 0),
                key(0xa4, false, 0),
                key(0xa2, false, 0),
            ],
        );
        assert!(input.key(15, false, host, mode).is_empty());
        assert!(input.key(56, false, host, mode).is_empty());
        assert!(input.repeat(103).is_empty());
        assert!(input.repeat(15).is_empty());
        assert!(input.button(1, false).is_empty());
        assert!(input.reset().is_empty());
    }
}

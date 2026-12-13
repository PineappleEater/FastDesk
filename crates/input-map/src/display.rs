use std::sync::Arc;

use fastdesk_proto::{KeymapMode, OsKind};

use crate::Modifiers;

/// The primary Core window installs a handler for its enabled displays.
/// Remember the physical number keys we consumed until release, even if
/// the user releases a modifier first or a display disappears meanwhile.
#[derive(Default)]
pub struct DisplayShortcuts {
    action: Option<Arc<dyn Fn(usize) -> bool + Send + Sync>>,
    held: u16,
}

impl DisplayShortcuts {
    pub fn install(&mut self, action: Arc<dyn Fn(usize) -> bool + Send + Sync>) {
        self.action = Some(action);
    }

    pub fn matches(client: OsKind, mode: KeymapMode, mods: Modifiers) -> bool {
        mode == KeymapMode::OfficeSmart
            && mods.ctrl
            && !mods.shift
            && match client {
                OsKind::Windows => mods.alt_or_opt && !mods.meta_or_cmd,
                OsKind::MacOS => mods.meta_or_cmd && !mods.alt_or_opt,
                _ => false,
            }
    }

    pub fn handle(&mut self, vk: u16, down: bool, repeat: bool, chord: bool) -> bool {
        if !(0x31..=0x39).contains(&vk) {
            return false;
        }
        let index = (vk - 0x31) as usize;
        let bit = 1 << index;
        let intercepted = self.held & bit != 0;
        if !down {
            self.held &= !bit;
            return intercepted;
        }
        if repeat {
            return intercepted;
        }
        // AppKit can omit key-up while Command is held. A fresh press is
        // always a new decision, independent of the last gesture.
        self.held &= !bit;
        if chord && self.action.as_ref().is_some_and(|select| select(index)) {
            self.held |= bit;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn shortcuts_are_local_only_in_office_mode_with_exact_modifiers() {
        let win = Modifiers {
            ctrl: true,
            alt_or_opt: true,
            ..Default::default()
        };
        let mac = Modifiers {
            ctrl: true,
            meta_or_cmd: true,
            ..Default::default()
        };
        for (os, mods, other) in [(OsKind::Windows, win, mac), (OsKind::MacOS, mac, win)] {
            assert!(DisplayShortcuts::matches(os, KeymapMode::OfficeSmart, mods));
            assert!(!DisplayShortcuts::matches(
                os,
                KeymapMode::Passthrough,
                mods
            ));
            assert!(!DisplayShortcuts::matches(
                os,
                KeymapMode::OfficeSmart,
                other
            ));
            assert!(!DisplayShortcuts::matches(
                os,
                KeymapMode::OfficeSmart,
                Modifiers {
                    shift: true,
                    ..mods
                }
            ));
        }
    }

    #[test]
    fn only_consume_keys_with_an_available_target_and_their_releases() {
        let mut keys = DisplayShortcuts::default();
        assert!(!keys.handle(0x35, true, false, true));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let events = requests.clone();
        keys.install(Arc::new(move |index| {
            events.lock().unwrap().push(index);
            index < 5
        }));
        assert!(keys.handle(0x35, true, false, true));
        assert!(keys.handle(0x35, true, true, false));
        assert!(keys.handle(0x35, false, false, false));
        assert!(!keys.handle(0x35, false, false, false));
        assert!(!keys.handle(0x36, true, false, true));
        assert!(!keys.handle(0x36, true, true, true));
        assert!(!keys.handle(0x36, false, false, true));
        assert!(!keys.handle(0x30, true, false, true));
        assert!(!keys.handle(0x65, true, false, true));
        assert_eq!(*requests.lock().unwrap(), vec![4, 5]);
    }

    #[test]
    fn missing_command_keyup_does_not_swallow_later_typing() {
        let mut keys = DisplayShortcuts::default();
        keys.install(Arc::new(|_| true));
        assert!(keys.handle(0x32, true, false, true));
        assert!(!keys.handle(0x32, true, false, false));
        assert!(!keys.handle(0x32, false, false, false));
    }
}

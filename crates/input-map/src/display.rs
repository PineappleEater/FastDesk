use std::sync::Arc;

use fastdesk_proto::{KeymapMode, OsKind};

use crate::Modifiers;

/// Callback installed by the primary Core window to switch to an enabled display index.
pub type DisplayShortcutHook = Arc<dyn Fn(usize) -> bool + Send + Sync>;

/// Outcome of inspecting a key event under a lock before running any external hook.
pub enum DisplayShortcutStep {
    /// Not a display shortcut; continue normal key handling.
    PassThrough,
    /// Release or auto-repeat of an already-intercepted shortcut key; swallow locally.
    Consumed,
    /// Fresh shortcut press matching the chord. Drop any mutex protecting `DisplayShortcuts`,
    /// invoke `hook(index)`, and if it returns `true`, call `DisplayShortcuts::confirm_trigger`.
    Invoke {
        index: usize,
        hook: DisplayShortcutHook,
    },
}

/// The primary Core window installs a handler for its enabled displays.
/// Remember the physical number keys we consumed until release, even if
/// the user releases a modifier first or a display disappears meanwhile.
#[derive(Default)]
pub struct DisplayShortcuts {
    action: Option<DisplayShortcutHook>,
    held: u16,
}

impl DisplayShortcuts {
    pub fn install(&mut self, action: DisplayShortcutHook) {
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

    pub fn prepare(
        &mut self,
        vk: u16,
        down: bool,
        repeat: bool,
        chord: bool,
    ) -> DisplayShortcutStep {
        if !(0x31..=0x39).contains(&vk) {
            return DisplayShortcutStep::PassThrough;
        }
        let index = (vk - 0x31) as usize;
        let bit = 1 << index;
        let intercepted = self.held & bit != 0;
        if !down {
            self.held &= !bit;
            return if intercepted {
                DisplayShortcutStep::Consumed
            } else {
                DisplayShortcutStep::PassThrough
            };
        }
        if repeat {
            return if intercepted {
                DisplayShortcutStep::Consumed
            } else {
                DisplayShortcutStep::PassThrough
            };
        }
        // AppKit can omit key-up while Command is held. A fresh press is
        // always a new decision, independent of the last gesture.
        self.held &= !bit;
        if chord {
            if let Some(hook) = self.action.clone() {
                return DisplayShortcutStep::Invoke { index, hook };
            }
        }
        DisplayShortcutStep::PassThrough
    }

    pub fn confirm_trigger(&mut self, vk: u16) {
        if (0x31..=0x39).contains(&vk) {
            self.held |= 1 << (vk - 0x31);
        }
    }

    pub fn handle(&mut self, vk: u16, down: bool, repeat: bool, chord: bool) -> bool {
        match self.prepare(vk, down, repeat, chord) {
            DisplayShortcutStep::PassThrough => false,
            DisplayShortcutStep::Consumed => true,
            DisplayShortcutStep::Invoke { index, hook } => {
                if hook(index) {
                    self.confirm_trigger(vk);
                    true
                } else {
                    false
                }
            }
        }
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

    #[test]
    fn prepare_allows_invoking_hook_without_holding_lock_and_tracks_release() {
        let state = Arc::new(Mutex::new(DisplayShortcuts::default()));
        let state_for_hook = Arc::clone(&state);
        state.lock().unwrap().install(Arc::new(move |index| {
            // Proves the caller dropped the mutex before invoking the hook.
            assert!(state_for_hook.try_lock().is_ok());
            index == 1
        }));

        let step = state.lock().unwrap().prepare(0x32, true, false, true);
        match step {
            DisplayShortcutStep::Invoke { index, hook } => {
                assert_eq!(index, 1);
                assert!(hook(index));
                state.lock().unwrap().confirm_trigger(0x32);
            }
            _ => panic!("expected Invoke step for matched display shortcut"),
        }

        assert!(matches!(
            state.lock().unwrap().prepare(0x32, true, true, false),
            DisplayShortcutStep::Consumed
        ));
        assert!(matches!(
            state.lock().unwrap().prepare(0x32, false, false, false),
            DisplayShortcutStep::Consumed
        ));
        assert!(matches!(
            state.lock().unwrap().prepare(0x32, false, false, false),
            DisplayShortcutStep::PassThrough
        ));

        // Out-of-range monitor index: hook returns false, so key is not marked held.
        let miss = state.lock().unwrap().prepare(0x35, true, false, true);
        match miss {
            DisplayShortcutStep::Invoke { index, hook } => {
                assert_eq!(index, 4);
                assert!(!hook(index));
            }
            _ => panic!("expected Invoke step for chord with installed hook"),
        }
        assert!(matches!(
            state.lock().unwrap().prepare(0x35, true, true, true),
            DisplayShortcutStep::PassThrough
        ));
        assert!(matches!(
            state.lock().unwrap().prepare(0x35, false, false, true),
            DisplayShortcutStep::PassThrough
        ));
    }
}

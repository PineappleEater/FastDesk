pub mod display;

use fastdesk_proto::{KeymapMode, MouseMode, OsKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt_or_opt: bool,
    pub meta_or_cmd: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyAction {
    /// Handle locally by FastDesk client (do NOT forward to remote host)
    LocalGuard { reason: String },
    /// Forward key to remote host with possibly remapped modifiers
    Forward {
        key: String,
        modifiers: Modifiers,
        label: String,
    },
}

/// Maps desktop controller shortcuts for macOS and Windows hosts.
pub struct ShortcutMapper {
    pub client_os: OsKind,
    pub host_os: OsKind,
    pub mode: KeymapMode,
    pub forward_app_switch: bool,
}

impl ShortcutMapper {
    pub fn new(client_os: OsKind, host_os: OsKind, mode: KeymapMode) -> Self {
        Self {
            client_os,
            host_os,
            mode,
            forward_app_switch: false,
        }
    }

    pub fn map_key(&self, key: &str, mods: Modifiers) -> KeyAction {
        let k = key.to_ascii_uppercase();

        // Passthrough mode forwards every key combination verbatim without local guards
        if self.mode == KeymapMode::Passthrough {
            return KeyAction::Forward {
                key: k.clone(),
                modifiers: mods,
                label: format_combo(&k, mods, self.host_os),
            };
        }

        // Always guard Cmd+Q / Cmd+H on macOS client in Office mode so users don't accidentally quit FastDesk
        if self.client_os == OsKind::MacOS
            && self.mode == KeymapMode::OfficeSmart
            && mods.meta_or_cmd
            && !mods.ctrl
            && !mods.alt_or_opt
            && matches!(k.as_str(), "Q" | "H")
        {
            return KeyAction::LocalGuard {
                reason: format!("已拦截 Cmd+{k} 防误退（直通模式可发送）"),
            };
        }

        // Keep local app switching unless explicitly forwarding it.
        if !self.forward_app_switch && k == "TAB" {
            if self.client_os == OsKind::MacOS && mods.meta_or_cmd {
                return KeyAction::LocalGuard {
                    reason: "本机 Cmd+Tab 保持切换".into(),
                };
            }
            if matches!(self.client_os, OsKind::Windows | OsKind::Linux) && mods.alt_or_opt {
                return KeyAction::LocalGuard {
                    reason: "本机 Alt+Tab 保持切换".into(),
                };
            }
        }

        let mapped = match (self.client_os, self.host_os) {
            // Mac -> Windows: translate Cmd for office shortcuts and keep physical Ctrl.
            (OsKind::MacOS, OsKind::Windows)
                if mods.meta_or_cmd && !mods.ctrl && is_office_shortcut(&k) =>
            {
                Modifiers {
                    ctrl: true,
                    meta_or_cmd: false,
                    ..mods
                }
            }
            // Windows/Linux -> Mac: translate Ctrl for office shortcuts.
            (OsKind::Windows | OsKind::Linux, OsKind::MacOS)
                if mods.ctrl && !mods.meta_or_cmd && is_office_shortcut(&k) =>
            {
                Modifiers {
                    ctrl: false,
                    meta_or_cmd: true,
                    ..mods
                }
            }
            // This includes Linux -> Windows, where Ctrl stays Ctrl and Super acts as Win.
            _ => mods,
        };

        let destination = format_combo(&k, mapped, self.host_os);
        let label = if mapped == mods {
            destination
        } else {
            let source = format_combo(&k, mods, self.client_os);
            format!("{source} -> {destination}")
        };
        KeyAction::Forward {
            key: k,
            modifiers: mapped,
            label,
        }
    }
}

fn is_office_shortcut(key_upper: &str) -> bool {
    matches!(
        key_upper,
        "A" | "C"
            | "V"
            | "X"
            | "Z"
            | "Y"
            | "S"
            | "F"
            | "R"
            | "T"
            | "W"
            | "L"
            | "N"
            | "P"
            | "O"
            | "K"
            | "B"
            | "I"
            | "/"
            | "["
            | "]"
            | "="
            | "-"
            | "ENTER"
            | "BACKSPACE"
    )
}

fn format_combo(key: &str, m: Modifiers, os: OsKind) -> String {
    let mut parts = Vec::new();
    if m.ctrl {
        parts.push("Ctrl");
    }
    if m.alt_or_opt {
        parts.push(if os == OsKind::MacOS { "Opt" } else { "Alt" });
    }
    if m.shift {
        parts.push("Shift");
    }
    if m.meta_or_cmd {
        parts.push(if os == OsKind::MacOS { "Cmd" } else { "Win" });
    }
    parts.push(key);
    parts.join("+")
}

/// Free-mouse vs locked-relative pointer state machine.
pub struct PointerController {
    pub mode: MouseMode,
    pub inside: bool,
    pub norm_x: f64,
    pub norm_y: f64,
}

impl PointerController {
    pub fn new(mode: MouseMode) -> Self {
        Self {
            mode,
            inside: false,
            norm_x: 0.5,
            norm_y: 0.5,
        }
    }

    pub fn update_absolute(&mut self, x: f64, y: f64, w: f64, h: f64) -> Option<(f64, f64)> {
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let nx = (x / w).clamp(0.0, 1.0);
        let ny = (y / h).clamp(0.0, 1.0);
        self.inside = x >= 0.0 && x <= w && y >= 0.0 && y <= h;
        self.norm_x = nx;
        self.norm_y = ny;
        if self.inside {
            Some((nx, ny))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_to_win_maps_cmd_c_but_preserves_terminal_ctrl_c() {
        let mapper = ShortcutMapper::new(OsKind::MacOS, OsKind::Windows, KeymapMode::OfficeSmart);

        let cmd_c = mapper.map_key(
            "c",
            Modifiers {
                meta_or_cmd: true,
                ..Default::default()
            },
        );
        match cmd_c {
            KeyAction::Forward {
                modifiers, label, ..
            } => {
                assert!(modifiers.ctrl && !modifiers.meta_or_cmd);
                assert_eq!(label, "Cmd+C -> Ctrl+C");
            }
            _ => panic!("expected Forward"),
        }

        // Terminal Ctrl+C must remain Ctrl+C untouched
        let ctrl_c = mapper.map_key(
            "c",
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        );
        match ctrl_c {
            KeyAction::Forward {
                modifiers, label, ..
            } => {
                assert!(modifiers.ctrl && !modifiers.meta_or_cmd);
                assert_eq!(label, "Ctrl+C");
            }
            _ => panic!("expected Forward"),
        }

        // Cmd+Q must be guarded locally
        let cmd_q = mapper.map_key(
            "q",
            Modifiers {
                meta_or_cmd: true,
                ..Default::default()
            },
        );
        assert!(matches!(cmd_q, KeyAction::LocalGuard { .. }));
    }

    #[test]
    fn win_to_mac_maps_ctrl_v_to_cmd_v() {
        let mapper = ShortcutMapper::new(OsKind::Windows, OsKind::MacOS, KeymapMode::OfficeSmart);
        let res = mapper.map_key(
            "v",
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        );
        match res {
            KeyAction::Forward {
                modifiers, label, ..
            } => {
                assert!(modifiers.meta_or_cmd && !modifiers.ctrl);
                assert_eq!(label, "Ctrl+V -> Cmd+V");
            }
            _ => panic!("expected Forward"),
        }
    }

    #[test]
    fn mac_to_mac_passes_cmd_c_verbatim() {
        let mapper = ShortcutMapper::new(OsKind::MacOS, OsKind::MacOS, KeymapMode::OfficeSmart);
        let res = mapper.map_key(
            "c",
            Modifiers {
                meta_or_cmd: true,
                ..Default::default()
            },
        );
        match res {
            KeyAction::Forward {
                modifiers, label, ..
            } => {
                assert!(modifiers.meta_or_cmd && !modifiers.ctrl);
                assert_eq!(label, "Cmd+C");
            }
            _ => panic!("expected Forward"),
        }
    }

    #[test]
    fn linux_to_mac_maps_office_shortcuts_and_preserves_other_modifiers() {
        let mapper = ShortcutMapper::new(OsKind::Linux, OsKind::MacOS, KeymapMode::OfficeSmart);
        let mods = Modifiers {
            ctrl: true,
            alt_or_opt: true,
            shift: true,
            ..Default::default()
        };
        for key in ["v", "[", "Enter", "Backspace"] {
            let uppercase = key.to_ascii_uppercase();
            assert_eq!(
                mapper.map_key(key, mods),
                KeyAction::Forward {
                    key: uppercase.clone(),
                    modifiers: Modifiers {
                        ctrl: false,
                        meta_or_cmd: true,
                        ..mods
                    },
                    label: format!("Ctrl+Alt+Shift+{uppercase} -> Opt+Shift+Cmd+{uppercase}"),
                }
            );
        }
        assert_eq!(
            mapper.map_key("F5", mods),
            KeyAction::Forward {
                key: "F5".into(),
                modifiers: mods,
                label: "Ctrl+Opt+Shift+F5".into(),
            }
        );
        let ctrl_super = Modifiers {
            ctrl: true,
            meta_or_cmd: true,
            ..Default::default()
        };
        assert_eq!(
            mapper.map_key("c", ctrl_super),
            KeyAction::Forward {
                key: "C".into(),
                modifiers: ctrl_super,
                label: "Ctrl+Cmd+C".into(),
            }
        );
    }

    #[test]
    fn linux_to_windows_preserves_ctrl_and_super() {
        let mapper = ShortcutMapper::new(OsKind::Linux, OsKind::Windows, KeymapMode::OfficeSmart);
        let ctrl = Modifiers {
            ctrl: true,
            ..Default::default()
        };
        assert_eq!(
            mapper.map_key("c", ctrl),
            KeyAction::Forward {
                key: "C".into(),
                modifiers: ctrl,
                label: "Ctrl+C".into(),
            }
        );
        let super_key = Modifiers {
            meta_or_cmd: true,
            ..Default::default()
        };
        assert_eq!(
            mapper.map_key("e", super_key),
            KeyAction::Forward {
                key: "E".into(),
                modifiers: super_key,
                label: "Win+E".into(),
            }
        );
    }

    #[test]
    fn linux_alt_tab_stays_local_until_forwarding_is_enabled() {
        let alt = Modifiers {
            alt_or_opt: true,
            ..Default::default()
        };
        for (host, target_modifier) in [(OsKind::MacOS, "Opt"), (OsKind::Windows, "Alt")] {
            let mut mapper = ShortcutMapper::new(OsKind::Linux, host, KeymapMode::OfficeSmart);
            for (mods, suffix) in [
                (alt, "TAB"),
                (Modifiers { shift: true, ..alt }, "Shift+TAB"),
            ] {
                assert!(matches!(
                    mapper.map_key("Tab", mods),
                    KeyAction::LocalGuard { .. }
                ));
                let forwarded = KeyAction::Forward {
                    key: "TAB".into(),
                    modifiers: mods,
                    label: format!("{target_modifier}+{suffix}"),
                };
                mapper.forward_app_switch = true;
                assert_eq!(mapper.map_key("Tab", mods), forwarded);
                mapper.forward_app_switch = false;
                let passthrough = ShortcutMapper::new(OsKind::Linux, host, KeymapMode::Passthrough);
                assert_eq!(passthrough.map_key("Tab", mods), forwarded);
            }
            assert_eq!(
                mapper.map_key("Tab", Modifiers::default()),
                KeyAction::Forward {
                    key: "TAB".into(),
                    modifiers: Modifiers::default(),
                    label: "TAB".into(),
                }
            );
        }
    }

    #[test]
    fn linux_passthrough_preserves_terminal_ctrl_c_on_mac() {
        let mapper = ShortcutMapper::new(OsKind::Linux, OsKind::MacOS, KeymapMode::Passthrough);
        let ctrl = Modifiers {
            ctrl: true,
            ..Default::default()
        };
        assert_eq!(
            mapper.map_key("c", ctrl),
            KeyAction::Forward {
                key: "C".into(),
                modifiers: ctrl,
                label: "Ctrl+C".into(),
            }
        );
    }
}

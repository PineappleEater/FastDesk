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

/// Core 2x2 shortcut mapper (Mac<->Win, Mac<->Mac, Win<->Win).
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

        // App-switcher guard (Cmd+Tab on Mac / Alt+Tab on Win) unless explicitly forwarding
        if !self.forward_app_switch && k == "TAB" {
            if self.client_os == OsKind::MacOS && mods.meta_or_cmd {
                return KeyAction::LocalGuard {
                    reason: "本机 Cmd+Tab 保持切换".into(),
                };
            }
            if self.client_os == OsKind::Windows && mods.alt_or_opt {
                return KeyAction::LocalGuard {
                    reason: "本机 Alt+Tab 保持切换".into(),
                };
            }
        }

        if self.client_os == self.host_os {
            return KeyAction::Forward {
                key: k.clone(),
                modifiers: mods,
                label: format_combo(&k, mods, self.host_os),
            };
        }

        match (self.client_os, self.host_os) {
            // Mac -> Windows:
            // - Cmd + office shortcuts => Ctrl + key
            // - Physical Ctrl stays Ctrl (so Ctrl+C in Windows Terminal / WSL works natively!)
            (OsKind::MacOS, OsKind::Windows) => {
                if mods.meta_or_cmd && !mods.ctrl && is_office_shortcut(&k) {
                    let out = Modifiers {
                        shift: mods.shift,
                        ctrl: true,
                        alt_or_opt: mods.alt_or_opt,
                        meta_or_cmd: false,
                    };
                    let src = format_combo(&k, mods, OsKind::MacOS);
                    let dst = format_combo(&k, out, OsKind::Windows);
                    return KeyAction::Forward {
                        key: k,
                        modifiers: out,
                        label: format!("{src} -> {dst}"),
                    };
                }
                KeyAction::Forward {
                    key: k.clone(),
                    modifiers: mods,
                    label: format_combo(&k, mods, OsKind::Windows),
                }
            }
            // Windows -> Mac:
            // - Ctrl + office shortcuts => Cmd + key
            (OsKind::Windows, OsKind::MacOS) => {
                if mods.ctrl && !mods.meta_or_cmd && is_office_shortcut(&k) {
                    let out = Modifiers {
                        shift: mods.shift,
                        ctrl: false,
                        alt_or_opt: mods.alt_or_opt,
                        meta_or_cmd: true,
                    };
                    let src = format_combo(&k, mods, OsKind::Windows);
                    let dst = format_combo(&k, out, OsKind::MacOS);
                    return KeyAction::Forward {
                        key: k,
                        modifiers: out,
                        label: format!("{src} -> {dst}"),
                    };
                }
                KeyAction::Forward {
                    key: k.clone(),
                    modifiers: mods,
                    label: format_combo(&k, mods, OsKind::MacOS),
                }
            }
            _ => KeyAction::Forward {
                key: k.clone(),
                modifiers: mods,
                label: format_combo(&k, mods, self.host_os),
            },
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
            KeyAction::Forward { modifiers, label, .. } => {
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
            KeyAction::Forward { modifiers, label, .. } => {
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
            KeyAction::Forward { modifiers, label, .. } => {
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
            KeyAction::Forward { modifiers, label, .. } => {
                assert!(modifiers.meta_or_cmd && !modifiers.ctrl);
                assert_eq!(label, "Cmd+C");
            }
            _ => panic!("expected Forward"),
        }
    }
}

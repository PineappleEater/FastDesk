use fastdesk_input_map::{KeyAction, Modifiers, ShortcutMapper};
use fastdesk_proto::{KeymapMode, OsKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinMappedKey {
    pub forward: bool,
    pub vk_code: u16,
    pub modifiers: u8,
}

pub fn modifiers_to_moonlight_mask(m: Modifiers) -> u8 {
    let mut out = 0u8;
    if m.shift {
        out |= 0x01;
    }
    if m.ctrl {
        out |= 0x02;
    }
    if m.alt_or_opt {
        out |= 0x04;
    }
    if m.meta_or_cmd {
        out |= 0x08;
    }
    out
}

pub fn vk_to_key_name(vk: u16) -> String {
    match vk {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x1B => "Escape".into(),
        0x20 => "Space".into(),
        0x25 => "ArrowLeft".into(),
        0x26 => "ArrowUp".into(),
        0x27 => "ArrowRight".into(),
        0x28 => "ArrowDown".into(),
        0x2E => "Delete".into(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        0xBB => "=".into(),
        0xBD => "-".into(),
        0xBF => "/".into(),
        0xDB => "[".into(),
        0xDD => "]".into(),
        _ => format!("VK_{vk:02X}"),
    }
}

pub fn map_win_key(
    vk: u16,
    host_os: OsKind,
    mode: KeymapMode,
    mods: Modifiers,
) -> (WinMappedKey, Option<String>) {
    let mapper = ShortcutMapper::new(OsKind::Windows, host_os, mode);
    let name = vk_to_key_name(vk);
    match mapper.map_key(&name, mods) {
        KeyAction::LocalGuard { reason } => (
            WinMappedKey {
                forward: false,
                vk_code: 0,
                modifiers: 0,
            },
            Some(format!("[本地保护] {reason}")),
        ),
        KeyAction::Forward {
            modifiers, label, ..
        } => {
            let note = if mods.ctrl || mods.alt_or_opt || mods.meta_or_cmd || mods.shift {
                Some(label)
            } else {
                None
            };
            (
                WinMappedKey {
                    forward: true,
                    vk_code: vk,
                    modifiers: modifiers_to_moonlight_mask(modifiers),
                },
                note,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_ctrl_v_between_windows_endpoints() {
        let (mapped, label) = map_win_key(
            0x56, // V
            OsKind::Windows,
            KeymapMode::OfficeSmart,
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        );
        assert!(mapped.forward);
        assert_eq!(mapped.vk_code, 0x56);
        assert_eq!(mapped.modifiers, 0x02);
        assert!(label.is_some());
    }

    #[test]
    fn key_names_cover_common_navigation_and_fkeys() {
        assert_eq!(vk_to_key_name(0x41), "A");
        assert_eq!(vk_to_key_name(0x70), "F1");
        assert_eq!(vk_to_key_name(0x0D), "Enter");
        assert_eq!(vk_to_key_name(0xBB), "=");
        assert_eq!(vk_to_key_name(0xBD), "-");
        assert_eq!(vk_to_key_name(0xBF), "/");
        assert_eq!(vk_to_key_name(0xDB), "[");
        assert_eq!(vk_to_key_name(0xDD), "]");
    }

    #[test]
    fn maps_win_oem_shortcuts_to_mac_cmd() {
        let ctrl = Modifiers {
            ctrl: true,
            ..Default::default()
        };
        for (vk, expected_sym) in [
            (0xBFu16, "/"),
            (0xBBu16, "="),
            (0xBDu16, "-"),
            (0xDBu16, "["),
            (0xDDu16, "]"),
        ] {
            let (mapped, label) =
                map_win_key(vk, OsKind::MacOS, KeymapMode::OfficeSmart, ctrl);
            assert!(mapped.forward, "expected OEM shortcut {expected_sym} to forward");
            assert_eq!(mapped.vk_code, vk);
            assert_eq!(
                mapped.modifiers, 0x08,
                "expected Ctrl+{expected_sym} on Windows -> Cmd+{expected_sym} (0x08) on macOS"
            );
            let lbl = label.expect("expected shortcut label");
            assert!(
                lbl.contains(&format!("Cmd+{expected_sym}")),
                "unexpected label for {expected_sym}: {lbl}"
            );
        }
    }
}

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

/// All modifier virtual-key codes that may have been forwarded to the remote host,
/// including generic Win32 VKs (`VK_SHIFT`/`VK_CONTROL`/`VK_MENU`) alongside left/right VKs.
/// Alt/Menu is ordered before Ctrl so releasing Alt on a Windows host never looks like a
/// standalone Alt tap that focuses the foreground application's menu bar.
pub const ALL_MODIFIER_RELEASE_VKS: [u16; 11] = [
    0x12, 0xA4, 0xA5, // VK_MENU, VK_LMENU, VK_RMENU
    0x10, 0xA0, 0xA1, // VK_SHIFT, VK_LSHIFT, VK_RSHIFT
    0x11, 0xA2, 0xA3, // VK_CONTROL, VK_LCONTROL, VK_RCONTROL
    0x5B, 0x5C, // VK_LWIN, VK_RWIN
];

/// Plan `(vk, remaining_moonlight_mods)` key-up events to proactively release any modifiers
/// currently pressed when a local shortcut (such as display switching) intercepts a chord.
/// Alt is released before Ctrl while Ctrl is still logically held.
pub fn pressed_modifier_release_plan(mods: Modifiers) -> Vec<(u16, u8)> {
    let mut out = Vec::with_capacity(ALL_MODIFIER_RELEASE_VKS.len());
    let mut remaining = modifiers_to_moonlight_mask(mods);
    if mods.alt_or_opt {
        remaining &= !0x04;
        for vk in [0x12u16, 0xA4, 0xA5] {
            out.push((vk, remaining));
        }
    }
    if mods.shift {
        remaining &= !0x01;
        for vk in [0x10u16, 0xA0, 0xA1] {
            out.push((vk, remaining));
        }
    }
    if mods.ctrl {
        remaining &= !0x02;
        for vk in [0x11u16, 0xA2, 0xA3] {
            out.push((vk, remaining));
        }
    }
    if mods.meta_or_cmd {
        remaining &= !0x08;
        for vk in [0x5Bu16, 0x5C] {
            out.push((vk, remaining));
        }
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

    #[test]
    fn all_modifier_release_vks_cover_generic_and_sided_keys_alt_before_ctrl() {
        for vk in [
            0x10u16, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C,
        ] {
            assert!(
                ALL_MODIFIER_RELEASE_VKS.contains(&vk),
                "missing modifier VK 0x{vk:02X}"
            );
        }
        let last_alt = [0x12u16, 0xA4, 0xA5]
            .into_iter()
            .map(|vk| ALL_MODIFIER_RELEASE_VKS.iter().position(|&v| v == vk).unwrap())
            .max()
            .unwrap();
        let first_ctrl = [0x11u16, 0xA2, 0xA3]
            .into_iter()
            .map(|vk| ALL_MODIFIER_RELEASE_VKS.iter().position(|&v| v == vk).unwrap())
            .min()
            .unwrap();
        assert!(
            last_alt < first_ctrl,
            "Alt VKs must be released before Ctrl VKs to avoid lone Alt menu activation"
        );
    }

    #[test]
    fn pressed_modifier_release_plan_releases_alt_before_ctrl_for_display_chord() {
        let plan = pressed_modifier_release_plan(Modifiers {
            ctrl: true,
            alt_or_opt: true,
            ..Default::default()
        });
        assert_eq!(
            plan,
            vec![
                (0x12, 0x02),
                (0xA4, 0x02),
                (0xA5, 0x02),
                (0x11, 0x00),
                (0xA2, 0x00),
                (0xA3, 0x00),
            ]
        );
        assert!(pressed_modifier_release_plan(Modifiers::default()).is_empty());
    }
}

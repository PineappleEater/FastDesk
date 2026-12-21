//! Windows 11 backdrops are applied to HWNDs, not DOM elements. The floating
//! toolbar owns a transparent window as wide as the stream, so restrict its
//! background and hit-testing to the union of the visible controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plate {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    diameter: i32,
}

fn plates(rects: &[[f64; 5]], width: f64, pixels: i32) -> (u32, Vec<Plate>) {
    let mut result = Vec::new();
    let mut mask = 0;
    if !(1.0..=65536.0).contains(&width) || pixels <= 0 || rects.len() > 5 {
        return (0, result);
    }
    // This ratio includes both the monitor DPI and the WebView zoom.
    let scale = f64::from(pixels) / width;
    if !(0.25..=8.0).contains(&scale) {
        return (0, result);
    }
    for (i, &[x, y, w, h, radius]) in rects.iter().enumerate() {
        if !rects[i].iter().all(|n| n.abs() <= 65536.0) || w <= 0.0 || h <= 0.0 {
            continue;
        }
        let left = (x * scale).floor() as i32;
        let top = (y * scale).floor() as i32;
        let right = ((x + w) * scale).ceil() as i32;
        let bottom = ((y + h) * scale).ceil() as i32;
        if right <= 0 || left >= pixels || bottom <= 0 {
            continue;
        }
        let diameter = ((2.0 * radius.max(0.0)).min(w).min(h) * scale).round() as i32;
        result.push(Plate {
            left,
            top,
            right,
            bottom,
            diameter,
        });
        mask |= 1 << i;
    }
    (mask, result)
}

// Keep the release paired with its press across a WebView resize. A new
// press clears any stale bit if the window lost mouse capture.
#[derive(Default)]
pub(crate) struct MenuClicks(u8);

impl MenuClicks {
    pub(crate) fn consume(&mut self, button: i32, down: bool, dismiss: bool) -> bool {
        let bit = 1u8 << button;
        let held = self.0 & bit != 0;
        if down && dismiss {
            self.0 |= bit;
            true
        } else {
            self.0 &= !bit;
            !down && held
        }
    }
}

#[cfg(target_os = "windows")]
pub use native::sync_window_glass;

#[cfg(target_os = "windows")]
mod native {
    use super::{plates, Plate};
    use crate::win32_native::{apply_dwm_appearance, personalization_value};
    use std::ffi::c_void;
    use std::mem::size_of;
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmIsCompositionEnabled, DwmSetWindowAttribute,
        DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
        DWM_SYSTEMBACKDROP_TYPE,
    };
    use windows::Win32::Graphics::Gdi::{
        CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, EqualRgn, GetWindowRgn,
        SetWindowRgn, HRGN, RGN_OR,
    };
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::Controls::MARGINS;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, SystemParametersInfoW, SPI_GETHIGHCONTRAST,
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    struct Region(HRGN);
    impl Drop for Region {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteObject(self.0.into());
            }
        }
    }

    fn clip(hwnd: HWND, items: &[Plate]) -> bool {
        unsafe {
            let union = Region(CreateRectRgn(0, 0, 0, 0));
            if union.0.is_invalid() {
                return false;
            }
            for p in items {
                let item = Region(if p.diameter > 1 {
                    CreateRoundRectRgn(
                        p.left,
                        p.top,
                        p.right + 1,
                        p.bottom + 1,
                        p.diameter,
                        p.diameter,
                    )
                } else {
                    CreateRectRgn(p.left, p.top, p.right, p.bottom)
                });
                if item.0.is_invalid()
                    || CombineRgn(Some(union.0), Some(union.0), Some(item.0), RGN_OR).0 == 0
                {
                    return false;
                }
            }
            let previous = Region(CreateRectRgn(0, 0, 0, 0));
            if !previous.0.is_invalid()
                && GetWindowRgn(hwnd, previous.0).0 != 0
                && EqualRgn(previous.0, union.0).as_bool()
            {
                return true;
            }
            if SetWindowRgn(hwnd, Some(union.0), true) == 0 {
                return false;
            }
            // User32 takes ownership only on success.
            std::mem::forget(union);
            true
        }
    }

    fn effects_allowed() -> bool {
        let mut contrast = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        unsafe {
            DwmIsCompositionEnabled().is_ok_and(|v| v.as_bool())
                && SystemParametersInfoW(
                    SPI_GETHIGHCONTRAST,
                    contrast.cbSize,
                    Some((&mut contrast as *mut HIGHCONTRASTW).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )
                .is_ok()
                && (contrast.dwFlags.0 & HCF_HIGHCONTRASTON.0) == 0
                && personalization_value(w!("EnableTransparency")) != Some(0)
        }
    }

    fn backdrop(hwnd: HWND, material: DWM_SYSTEMBACKDROP_TYPE) -> bool {
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&material as *const DWM_SYSTEMBACKDROP_TYPE).cast(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            )
            .is_ok()
        }
    }

    fn clear(hwnd: HWND, orb: bool) -> u32 {
        // Remove the material before unclipping, otherwise the entire stream
        // can flash with Acrylic while a popup is closing.
        if backdrop(hwnd, DWMSBT_NONE) {
            unsafe {
                let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS::default());
            }
        }
        if orb {
            unsafe {
                let _ = SetWindowRgn(hwnd, None, true);
            }
        }
        0
    }

    /// Must run on the owning window's thread. The host supplies only its own
    /// main or overlay handle, never the decoder's HWND.
    pub fn sync_window_glass(
        handle: *mut c_void,
        orb: bool,
        rects: &[[f64; 5]],
        width: f64,
        dark: bool,
        material: &str,
    ) -> u32 {
        let hwnd = HWND(handle);
        if hwnd.is_invalid() {
            return 0;
        }
        if !matches!(material, "mica" | "acrylic") || !effects_allowed() {
            return clear(hwnd, orb);
        }
        let mask = if orb {
            let mut client = RECT::default();
            if unsafe { GetClientRect(hwnd, &mut client) }.is_err() {
                return clear(hwnd, true);
            }
            let (mask, items) = plates(rects, width, client.right - client.left);
            if mask == 0 || !clip(hwnd, &items) {
                return clear(hwnd, true);
            }
            mask
        } else {
            // One continuous native surface for sidebar and main content.
            1
        };
        apply_dwm_appearance(handle, if dark { 2 } else { 1 });
        let kind = if orb || material == "acrylic" {
            DWMSBT_TRANSIENTWINDOW
        } else {
            DWMSBT_MAINWINDOW
        };
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        if !backdrop(hwnd, kind) || unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) }.is_err()
        {
            return clear(hwnd, orb);
        }
        mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_click_stays_local_after_dismissal() {
        let mut clicks = MenuClicks::default();
        assert!(clicks.consume(1, true, true));
        assert!(!clicks.consume(3, false, false));
        assert!(clicks.consume(1, false, false));
        assert!(!clicks.consume(1, true, false));
        assert!(!clicks.consume(1, false, false));
        assert!(clicks.consume(1, true, true));
        assert!(!clicks.consume(1, true, false));
        assert!(!clicks.consume(1, false, false));
    }

    #[test]
    fn glass_scales_positions_and_keeps_sparse_slot_indices() {
        let (mask, items) = plates(
            &[
                [100.2, 8.0, 199.3, 38.0, 80.0],
                [0.0; 5],
                [200.0, 48.0, 130.0, 80.0, 8.0],
            ],
            800.0,
            1200,
        );
        assert_eq!(mask, 0b101);
        assert_eq!(
            items[0],
            Plate {
                left: 150,
                top: 12,
                right: 450,
                bottom: 69,
                diameter: 57
            }
        );
        assert_eq!(
            items[1],
            Plate {
                left: 300,
                top: 72,
                right: 495,
                bottom: 192,
                diameter: 24
            }
        );
    }

    #[test]
    fn hidden_invalid_and_offscreen_plates_cannot_cover_the_stream() {
        assert_eq!(plates(&[[0.0; 5]; 5], 640.0, 640).0, 0);
        assert_eq!(plates(&[[f64::NAN, 0.0, 40.0, 40.0, 8.0]], 640.0, 640).0, 0);
        assert_eq!(plates(&[[640.0, 0.0, 40.0, 40.0, 8.0]], 640.0, 640).0, 0);
        assert_eq!(plates(&[[0.0, 0.0, 640.0, 38.0, 0.0]], 0.0, 640).0, 0);
    }
}

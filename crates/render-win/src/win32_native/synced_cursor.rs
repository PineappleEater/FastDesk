use fastdesk_core_proto::cursor::{CursorBitmap, CursorShape};
use std::{mem::size_of, ptr::NonNull, slice};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, DeleteObject, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, RGBQUAD,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyCursor, GetCursor, LoadCursorW, SetCursor, HCURSOR, ICONINFO,
    IDC_APPSTARTING, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_HELP, IDC_IBEAM, IDC_NO, IDC_SIZEALL,
    IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, IDC_UPARROW, IDC_WAIT,
};

// One-based wire IDs in the order defined by host-win/csrc/win_cursor.h.
const SYSTEM_CURSORS: [PCWSTR; 14] = [
    IDC_ARROW,
    IDC_IBEAM,
    IDC_WAIT,
    IDC_CROSS,
    IDC_UPARROW,
    IDC_SIZENWSE,
    IDC_SIZENESW,
    IDC_SIZEWE,
    IDC_SIZENS,
    IDC_SIZEALL,
    IDC_NO,
    IDC_HAND,
    IDC_APPSTARTING,
    IDC_HELP,
];

/// Owns cursor resources on the window thread. The caller decides where to apply them.
#[derive(Default)]
pub(super) struct SyncedCursor(CursorState);

#[derive(Default)]
enum CursorState {
    #[default]
    Host,
    Hidden,
    Standard(HCURSOR),
    Custom(OwnedCursor),
}

impl SyncedCursor {
    pub(super) fn update(&mut self, shape: Option<CursorShape>) -> Result<(), String> {
        // Release the previous custom handle before creating a new one. An error
        // leaves control with the existing host-video cursor path.
        self.0 = CursorState::Host;
        let Some(shape) = shape else {
            return Ok(());
        };
        shape.validate()?;
        self.0 = match shape {
            CursorShape::Hidden => CursorState::Hidden,
            CursorShape::Standard(id) => {
                let resource = SYSTEM_CURSORS[usize::from(id - 1)];
                let shared = unsafe { LoadCursorW(None, resource) }
                    .map_err(|err| format!("LoadCursorW for cursor {id}: {err}"))?;
                CursorState::Standard(shared)
            }
            CursorShape::Custom(bitmap) => CursorState::Custom(OwnedCursor::new(&bitmap)?),
        };
        Ok(())
    }

    pub(super) fn apply(&self) -> bool {
        let handle = match &self.0 {
            CursorState::Host => return false,
            CursorState::Hidden => None,
            CursorState::Standard(shared) => Some(*shared),
            CursorState::Custom(owned) => Some(owned.0),
        };
        unsafe { SetCursor(handle) };
        true
    }
}

struct OwnedCursor(HCURSOR);

impl OwnedCursor {
    fn new(bitmap: &CursorBitmap) -> Result<Self, String> {
        let mut color = Dib::new(bitmap.width, bitmap.height, 32)?;
        let mut mask = Dib::new(bitmap.width, bitmap.height, 1)?;
        paint_pixels(bitmap, color.pixels_mut(), mask.pixels_mut());

        let info = ICONINFO {
            fIcon: false.into(),
            xHotspot: u32::from(bitmap.hot_x),
            yHotspot: u32::from(bitmap.hot_y),
            hbmMask: mask.handle,
            hbmColor: color.handle,
        };
        // CreateIconIndirect copies both bitmaps. Their local owners release them.
        let icon = unsafe { CreateIconIndirect(&info) }
            .map_err(|err| format!("CreateIconIndirect for cursor: {err}"))?;
        Ok(Self(HCURSOR(icon.0)))
    }
}

impl Drop for OwnedCursor {
    fn drop(&mut self) {
        unsafe {
            if GetCursor() == self.0 {
                SetCursor(None);
            }
            let _ = DestroyCursor(self.0);
        }
    }
}

struct Dib {
    handle: HBITMAP,
    bits: NonNull<u8>,
    len: usize,
}

impl Dib {
    fn new(width: u16, height: u16, depth: u16) -> Result<Self, String> {
        #[repr(C)]
        struct BitmapInfo {
            header: BITMAPINFOHEADER,
            colors: [RGBQUAD; 2],
        }

        // The mask needs a two-entry palette. Both DIBs run top to bottom.
        let info = BitmapInfo {
            header: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: i32::from(width),
                biHeight: -i32::from(height),
                biPlanes: 1,
                biBitCount: depth,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            colors: [
                RGBQUAD::default(),
                RGBQUAD {
                    rgbBlue: 255,
                    rgbGreen: 255,
                    rgbRed: 255,
                    rgbReserved: 0,
                },
            ],
        };
        let mut bits = std::ptr::null_mut();
        let handle = unsafe {
            CreateDIBSection(
                None,
                (&info as *const BitmapInfo).cast(),
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )
        }
        .map_err(|err| format!("CreateDIBSection for {depth}-bit cursor bitmap: {err}"))?;
        let Some(bits) = NonNull::<u8>::new(bits.cast()) else {
            let _ = unsafe { DeleteObject(handle.into()) };
            return Err("CreateDIBSection returned no cursor bitmap buffer".into());
        };
        let len = dib_stride(width, depth) * usize::from(height);
        // Initialize all bytes, including the padding and unset bits in the AND mask.
        unsafe { bits.as_ptr().write_bytes(0, len) };
        Ok(Self { handle, bits, len })
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        // The DIB owns this initialized buffer and is not selected into a DC.
        unsafe { slice::from_raw_parts_mut(self.bits.as_ptr(), self.len) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.handle.into()) };
    }
}

fn dib_stride(width: u16, depth: u16) -> usize {
    (usize::from(width) * usize::from(depth)).div_ceil(32) * 4
}

fn paint_pixels(bitmap: &CursorBitmap, color: &mut [u8], mask: &mut [u8]) {
    let color_stride = dib_stride(bitmap.width, 32);
    let mask_stride = dib_stride(bitmap.width, 1);
    for ((src, dst), and_row) in bitmap
        .rgba
        .chunks_exact(color_stride)
        .zip(color.chunks_exact_mut(color_stride))
        .zip(mask.chunks_exact_mut(mask_stride))
    {
        for (x, (rgba, bgra)) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)).enumerate() {
            let alpha = u16::from(rgba[3]);
            let premultiply = |channel| ((u16::from(channel) * alpha + 127) / 255) as u8;
            bgra.copy_from_slice(&[
                premultiply(rgba[2]),
                premultiply(rgba[1]),
                premultiply(rgba[0]),
                rgba[3],
            ]);
            if alpha == 0 {
                and_row[x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, HICON};

    fn sample_bitmap() -> CursorBitmap {
        CursorBitmap {
            width: 3,
            height: 2,
            hot_x: 1,
            hot_y: 1,
            dpi: 96,
            rgba: vec![
                10, 20, 30, 255, 200, 101, 50, 128, 200, 100, 40, 0, 1, 2, 3, 0, 11, 22, 33, 255,
                255, 255, 255, 1,
            ],
        }
    }

    #[test]
    fn standard_cursor_ids_match_the_host() {
        assert_eq!(
            SYSTEM_CURSORS.map(|resource| resource.0 as usize),
            [
                32512, 32513, 32514, 32515, 32516, 32642, 32643, 32644, 32645, 32646, 32648, 32649,
                32650, 32651,
            ]
        );
    }

    #[test]
    fn converts_straight_rgba_and_packs_transparent_pixels_in_the_and_mask() {
        let bitmap = sample_bitmap();
        let mut color = [0; 24];
        let mut mask = [0; 8];
        paint_pixels(&bitmap, &mut color, &mut mask);
        assert_eq!(
            color,
            [
                30, 20, 10, 255, 25, 51, 100, 128, 0, 0, 0, 0, 0, 0, 0, 0, 33, 22, 11, 255, 1, 1,
                1, 1,
            ]
        );
        assert_eq!(mask, [0b0010_0000, 0, 0, 0, 0b1000_0000, 0, 0, 0]);
    }

    #[test]
    fn releases_custom_cursor_on_replacement_and_keeps_shared_cursor_valid() {
        fn icon_hotspot(handle: HCURSOR) -> Option<(u32, u32)> {
            let mut info = ICONINFO::default();
            unsafe {
                GetIconInfo(HICON(handle.0), &mut info).ok()?;
                let _ = DeleteObject(info.hbmMask.into());
                let _ = DeleteObject(info.hbmColor.into());
            }
            Some((info.xHotspot, info.yHotspot))
        }

        let mut cursor = SyncedCursor::default();
        assert!(!cursor.apply());
        cursor
            .update(Some(CursorShape::Custom(Arc::new(sample_bitmap()))))
            .unwrap();
        let CursorState::Custom(owned) = &cursor.0 else {
            panic!("expected an owned custom cursor");
        };
        let custom = owned.0;
        assert_eq!(icon_hotspot(custom), Some((1, 1)));

        cursor.update(Some(CursorShape::Standard(1))).unwrap();
        let CursorState::Standard(shared) = cursor.0 else {
            panic!("expected a shared system cursor");
        };
        assert_eq!(icon_hotspot(custom), None);
        cursor.update(Some(CursorShape::Hidden)).unwrap();
        assert!(matches!(cursor.0, CursorState::Hidden));
        assert!(icon_hotspot(shared).is_some());
        assert!(cursor.update(Some(CursorShape::Standard(0))).is_err());
        assert!(!cursor.apply());
    }
}

use arboard::{Clipboard, ImageData};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::io::Cursor;

pub const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_PNG_BYTES: usize = 24 * 1024 * 1024;
const MAX_IMAGE_PIXELS: usize = 3840 * 2160;
const MAX_PNG_BASE64_BYTES: usize = 32 * 1024 * 1024;

pub const CLIP_KIND_TEXT: u8 = 1;
pub const CLIP_KIND_PNG: u8 = 2;

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn fd_mac_clipboard_change_count() -> i64;
    fn fd_mac_clipboard_read_fast(out_buf: *mut *mut u8, out_len: *mut usize, out_kind: *mut u8) -> i32;
    fn fd_mac_clipboard_write_fast(buf: *const u8, len: usize, kind: u8, out_ok: *mut i32) -> i64;
    fn fd_mac_clipboard_free(buf: *mut u8);
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn clipboard_seq_from_win32(raw: u32) -> Option<u64> {
    std::num::NonZeroU32::new(raw).map(|n| u64::from(n.get()))
}

fn clipboard_change_seq_direct() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        let cnt = unsafe { fd_mac_clipboard_change_count() };
        (cnt >= 0).then_some(cnt as u64)
    }
    #[cfg(target_os = "windows")]
    {
        clipboard_seq_from_win32(unsafe { win_clip_ffi::GetClipboardSequenceNumber() })
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

#[cfg(target_os = "windows")]
mod win_clip_ffi {
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn GetClipboardSequenceNumber() -> u32;
        pub fn OpenInputDesktop(dw_flags: u32, f_inherit: i32, dw_desired_access: u32) -> isize;
        pub fn GetThreadDesktop(dw_thread_id: u32) -> isize;
        pub fn GetUserObjectInformationW(
            h_obj: isize,
            n_index: i32,
            pv_info: *mut u8,
            n_length: u32,
            lpn_length_needed: *mut u32,
        ) -> i32;
        pub fn SetThreadDesktop(h_desktop: isize) -> i32;
        pub fn CloseDesktop(h_desktop: isize) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetCurrentThreadId() -> u32;
    }
}

/// Fast OS clipboard change sequence counter (zero clipboard lock, zero payload copy).
/// Increments monotonically whenever the OS clipboard owner changes.
pub fn clipboard_change_seq() -> Option<u64> {
    #[cfg(target_os = "windows")]
    {
        win_worker::change_seq()
    }
    #[cfg(not(target_os = "windows"))]
    {
        clipboard_change_seq_direct()
    }
}

fn retry_clipboard_op<T>(
    cb: &mut Clipboard,
    mut op: impl FnMut(&mut Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, arboard::Error> {
    const BACKOFF_MS: [u64; 5] = [15, 30, 50, 80, 120];
    let mut attempt = 0usize;
    loop {
        match op(cb) {
            Ok(v) => return Ok(v),
            Err(arboard::Error::ClipboardOccupied) if attempt < BACKOFF_MS.len() => {
                std::thread::sleep(std::time::Duration::from_millis(BACKOFF_MS[attempt]));
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

fn write_with_arboard(
    operation: &str,
    write: impl FnMut(&mut Clipboard) -> Result<(), arboard::Error>,
) -> Result<(), String> {
    let mut clipboard = open_clipboard_with_retry()?;
    retry_clipboard_op(&mut clipboard, write).map_err(|err| format!("{operation}: {err}"))?;

    #[cfg(target_os = "linux")]
    {
        // The last X11 handle serves paste requests, including on XWayland.
        // Release the previous handle outside the mutex because its drop can do X11 I/O.
        static OWNER: std::sync::Mutex<Option<Clipboard>> = std::sync::Mutex::new(None);
        let previous = OWNER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .replace(clipboard);
        drop(previous);
    }

    Ok(())
}

fn open_clipboard_with_retry() -> Result<Clipboard, String> {
    const BACKOFF_MS: [u64; 5] = [10, 20, 40, 80, 120];
    let mut last_err = String::new();
    for attempt in 0..=BACKOFF_MS.len() {
        match Clipboard::new() {
            Ok(cb) => return Ok(cb),
            Err(e) => {
                last_err = e.to_string();
                if attempt < BACKOFF_MS.len() {
                    std::thread::sleep(std::time::Duration::from_millis(BACKOFF_MS[attempt]));
                }
            }
        }
    }
    Err(format!("open clipboard: {last_err}"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardPayload {
    /// "text" or "image"
    pub kind: String,
    pub sha256: String,
    pub text: Option<String>,
    pub png_base64: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ClipboardRaw {
    pub kind: u8,
    pub sha256: [u8; 32],
    pub sha256_hex: String,
    pub bytes: Vec<u8>,
    pub change_seq: Option<u64>,
}

impl ClipboardRaw {
    pub fn from_parts(kind: u8, bytes: Vec<u8>, change_seq: Option<u64>) -> Result<Self, String> {
        match kind {
            CLIP_KIND_TEXT => {
                if bytes.is_empty() || bytes.len() > MAX_TEXT_BYTES {
                    return Err(format!("clipboard text length out of range ({} bytes)", bytes.len()));
                }
            }
            CLIP_KIND_PNG => {
                if bytes.is_empty() || bytes.len() > MAX_PNG_BYTES {
                    return Err(format!("clipboard png length out of range ({} bytes)", bytes.len()));
                }
            }
            other => return Err(format!("unknown raw clipboard kind: {other}")),
        }
        let digest = sha256_bytes(&bytes);
        Ok(Self {
            kind,
            sha256: digest,
            sha256_hex: hex::encode(digest),
            bytes,
            change_seq,
        })
    }

    pub fn to_payload(&self) -> Option<ClipboardPayload> {
        match self.kind {
            CLIP_KIND_TEXT => Some(ClipboardPayload {
                kind: "text".into(),
                sha256: self.sha256_hex.clone(),
                text: String::from_utf8(self.bytes.clone()).ok(),
                png_base64: None,
            }),
            CLIP_KIND_PNG => Some(ClipboardPayload {
                kind: "image".into(),
                sha256: self.sha256_hex.clone(),
                text: None,
                png_base64: Some(base64::engine::general_purpose::STANDARD.encode(&self.bytes)),
            }),
            _ => None,
        }
    }

    pub fn from_payload(payload: &ClipboardPayload) -> Result<Self, String> {
        match payload.kind.as_str() {
            "text" => {
                let txt = payload
                    .text
                    .as_deref()
                    .ok_or_else(|| "missing text field".to_string())?;
                if txt.len() > MAX_TEXT_BYTES {
                    return Err(format!("clipboard text too large ({} bytes)", txt.len()));
                }
                Self::from_parts(CLIP_KIND_TEXT, txt.as_bytes().to_vec(), None)
            }
            "image" => {
                let b64 = payload
                    .png_base64
                    .as_deref()
                    .ok_or_else(|| "missing png_base64 field".to_string())?;
                if b64.len() > MAX_PNG_BASE64_BYTES {
                    return Err(format!("clipboard image base64 too large ({} bytes)", b64.len()));
                }
                let png_bytes = base64::engine::general_purpose::STANDARD
                    .decode(b64)
                    .map_err(|e| format!("base64 decode: {e}"))?;
                Self::from_parts(CLIP_KIND_PNG, png_bytes, None)
            }
            other => Err(format!("unknown clipboard kind: {other}")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClipboardWriteReceipt {
    pub sha256: String,
    pub sha256_bytes: [u8; 32],
    pub change_seq: Option<u64>,
}

fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(bytes);
    let out = h.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

fn encode_rgba_to_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width as u32, height as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().map_err(|e| format!("png header: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("png data: {e}"))?;
    }
    Ok(out)
}

fn decode_png_to_rgba(png_bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let mut dec = png::Decoder::new(Cursor::new(png_bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| format!("png read_info: {e}"))?;
    let hdr = reader.info();
    let w_u64 = hdr.width as u64;
    let h_u64 = hdr.height as u64;
    let pixels = w_u64
        .checked_mul(h_u64)
        .ok_or_else(|| "png dimensions overflow".to_string())?;
    if pixels == 0 || pixels > MAX_IMAGE_PIXELS as u64 {
        return Err(format!(
            "png dimensions exceed limit: {}x{} ({pixels} > {MAX_IMAGE_PIXELS})",
            hdr.width, hdr.height
        ));
    }
    let out_size = reader.output_buffer_size();
    let max_out_bytes = MAX_IMAGE_PIXELS.saturating_mul(4);
    if out_size == 0 || out_size > max_out_bytes {
        return Err(format!(
            "png decoded buffer size exceeds limit: {out_size} > {max_out_bytes}"
        ));
    }
    let mut buf = vec![0u8; out_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("png next_frame: {e}"))?;
    let raw = &buf[..info.buffer_size()];
    let w = info.width as usize;
    let h = info.height as usize;
    let expected_pixels = w
        .checked_mul(h)
        .ok_or_else(|| "png pixel count overflow".to_string())?;
    if expected_pixels == 0 || expected_pixels > MAX_IMAGE_PIXELS {
        return Err(format!("png decoded dimensions exceed limit: {w}x{h}"));
    }

    let rgba = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(w * h * 4);
            for chunk in raw.chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(w * h * 4);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(w * h * 4);
            for chunk in raw.chunks_exact(2) {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            out
        }
        other => return Err(format!("unsupported png color type: {other:?}")),
    };
    Ok((w, h, rgba))
}

#[cfg(target_os = "windows")]
mod win_worker {
    use super::*;
    use std::cell::Cell;
    use std::sync::{mpsc, OnceLock};

    enum WinClipJob {
        ChangeSeq {
            reply: mpsc::Sender<Option<u64>>,
        },
        Read {
            reply: mpsc::Sender<Option<ClipboardRaw>>,
        },
        WriteRaw {
            kind: u8,
            bytes: Vec<u8>,
            reply: mpsc::Sender<Result<ClipboardWriteReceipt, String>>,
        },
    }

    thread_local! {
        static HELD_DESK: Cell<isize> = const { Cell::new(0) };
    }

    fn sync_win_input_desktop() {
        const UOI_NAME: i32 = 2;
        const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
        const DESKTOP_READOBJECTS: u32 = 0x0001;
        const DESKTOP_CREATEWINDOW: u32 = 0x0002;
        const DESKTOP_WRITEOBJECTS: u32 = 0x0080;

        unsafe {
            let cur = win_clip_ffi::GetThreadDesktop(win_clip_ffi::GetCurrentThreadId());
            let mut inp = win_clip_ffi::OpenInputDesktop(
                0,
                0,
                DESKTOP_READOBJECTS | DESKTOP_CREATEWINDOW | DESKTOP_WRITEOBJECTS,
            );
            if inp == 0 {
                inp = win_clip_ffi::OpenInputDesktop(0, 0, MAXIMUM_ALLOWED);
            }
            if inp == 0 {
                return;
            }
            let mut cur_name = [0u8; 256];
            let mut inp_name = [0u8; 256];
            let mut n1 = 0u32;
            let mut n2 = 0u32;
            let have_cur = cur != 0
                && win_clip_ffi::GetUserObjectInformationW(
                    cur,
                    UOI_NAME,
                    cur_name.as_mut_ptr(),
                    cur_name.len() as u32,
                    &mut n1,
                ) != 0;
            let have_inp = win_clip_ffi::GetUserObjectInformationW(
                inp,
                UOI_NAME,
                inp_name.as_mut_ptr(),
                inp_name.len() as u32,
                &mut n2,
            ) != 0;
            if !have_cur
                || !have_inp
                || n1 != n2
                || cur_name[..n1 as usize] != inp_name[..n2 as usize]
            {
                if win_clip_ffi::SetThreadDesktop(inp) != 0 {
                    let prev = HELD_DESK.replace(inp);
                    if prev != 0 && prev != inp {
                        win_clip_ffi::CloseDesktop(prev);
                    }
                    return;
                }
            }
            win_clip_ffi::CloseDesktop(inp);
        }
    }

    fn worker_tx() -> &'static mpsc::Sender<WinClipJob> {
        static TX: OnceLock<mpsc::Sender<WinClipJob>> = OnceLock::new();
        TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<WinClipJob>();
            let _ = std::thread::Builder::new()
                .name("fastdesk-win-clip".into())
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        match job {
                            WinClipJob::ChangeSeq { reply } => {
                                let mut seq = super::clipboard_change_seq_direct();
                                if seq.is_none() || HELD_DESK.with(|d| d.get() == 0) {
                                    sync_win_input_desktop();
                                    seq = super::clipboard_change_seq_direct();
                                }
                                let _ = reply.send(seq);
                            }
                            WinClipJob::Read { reply } => {
                                sync_win_input_desktop();
                                let _ = reply.send(super::read_clipboard_raw_direct());
                            }
                            WinClipJob::WriteRaw { kind, bytes, reply } => {
                                sync_win_input_desktop();
                                let _ = reply.send(super::write_clipboard_raw_direct(kind, &bytes));
                            }
                        }
                    }
                });
            tx
        })
    }

    pub fn change_seq() -> Option<u64> {
        let (tx, rx) = mpsc::channel();
        if worker_tx().send(WinClipJob::ChangeSeq { reply: tx }).is_err() {
            return None;
        }
        rx.recv().ok().flatten()
    }

    pub fn read_raw() -> Option<ClipboardRaw> {
        let (tx, rx) = mpsc::channel();
        if worker_tx().send(WinClipJob::Read { reply: tx }).is_err() {
            return None;
        }
        rx.recv().ok().flatten()
    }

    pub fn write_raw(kind: u8, bytes: &[u8]) -> Result<ClipboardWriteReceipt, String> {
        let (tx, rx) = mpsc::channel();
        worker_tx()
            .send(WinClipJob::WriteRaw {
                kind,
                bytes: bytes.to_vec(),
                reply: tx,
            })
            .map_err(|_| "windows clipboard worker channel closed".to_string())?;
        rx.recv()
            .map_err(|_| "windows clipboard worker reply dropped".to_string())?
    }
}

fn canonical_png_digest(w: usize, h: usize, rgba: &[u8], fallback: [u8; 32]) -> [u8; 32] {
    encode_rgba_to_png(w, h, rgba)
        .map(|p| sha256_bytes(&p))
        .unwrap_or(fallback)
}

fn read_clipboard_raw_direct() -> Option<ClipboardRaw> {
    #[cfg(target_os = "macos")]
    {
        let seq = clipboard_change_seq_direct();
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let mut len: usize = 0;
        let mut kind: u8 = 0;
        let ok = unsafe { fd_mac_clipboard_read_fast(&mut ptr, &mut len, &mut kind) };
        if ok == 1 && !ptr.is_null() && len > 0 {
            let bytes = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
            unsafe { fd_mac_clipboard_free(ptr) };
            if let Ok(raw) = ClipboardRaw::from_parts(kind, bytes, seq) {
                return Some(raw);
            }
        }
    }

    let seq = clipboard_change_seq_direct();
    let mut cb = open_clipboard_with_retry().ok()?;

    if let Ok(text) = retry_clipboard_op(&mut cb, |c| c.get_text()) {
        if !text.is_empty() && text.len() <= MAX_TEXT_BYTES {
            if let Ok(raw) = ClipboardRaw::from_parts(CLIP_KIND_TEXT, text.into_bytes(), seq) {
                return Some(raw);
            }
        }
    }

    if let Ok(img) = retry_clipboard_op(&mut cb, |c| c.get_image()) {
        let pixels = img.width.checked_mul(img.height).unwrap_or(usize::MAX);
        if img.width > 0 && img.height > 0 && pixels <= MAX_IMAGE_PIXELS {
            if let Ok(png_bytes) = encode_rgba_to_png(img.width, img.height, &img.bytes) {
                if png_bytes.len() <= MAX_PNG_BYTES {
                    if let Ok(raw) = ClipboardRaw::from_parts(CLIP_KIND_PNG, png_bytes, seq) {
                        return Some(raw);
                    }
                }
            }
        }
    }

    None
}

fn write_clipboard_raw_direct(kind: u8, bytes: &[u8]) -> Result<ClipboardWriteReceipt, String> {
    let digest = sha256_bytes(bytes);
    let sha_hex = hex::encode(digest);

    #[cfg(target_os = "macos")]
    {
        match kind {
            CLIP_KIND_TEXT => {
                if bytes.is_empty() || bytes.len() > MAX_TEXT_BYTES {
                    return Err(format!("clipboard text length out of range ({} bytes)", bytes.len()));
                }
                let _ = std::str::from_utf8(bytes)
                    .map_err(|e| format!("clipboard text utf-8 invalid: {e}"))?;
            }
            CLIP_KIND_PNG => {
                if bytes.is_empty() || bytes.len() > MAX_PNG_BYTES {
                    return Err(format!("clipboard png length out of range ({} bytes)", bytes.len()));
                }
                let _ = decode_png_to_rgba(bytes)?;
            }
            other => return Err(format!("unknown clipboard kind: {other}")),
        }
        let mut ok: i32 = 0;
        let seq = unsafe {
            fd_mac_clipboard_write_fast(bytes.as_ptr(), bytes.len(), kind, &mut ok)
        };
        if ok == 1 {
            let change_seq = (seq >= 0)
                .then_some(seq as u64)
                .or_else(clipboard_change_seq_direct);
            return Ok(ClipboardWriteReceipt {
                sha256: sha_hex,
                sha256_bytes: digest,
                change_seq,
            });
        }
    }

    match kind {
        CLIP_KIND_TEXT => {
            if bytes.is_empty() || bytes.len() > MAX_TEXT_BYTES {
                return Err(format!("clipboard text too large ({} bytes)", bytes.len()));
            }
            let txt = String::from_utf8(bytes.to_vec())
                .map_err(|e| format!("clipboard text utf-8 invalid: {e}"))?;
            write_with_arboard("set_text", |c| c.set_text(txt.clone()))?;
            Ok(ClipboardWriteReceipt {
                sha256: sha_hex,
                sha256_bytes: digest,
                change_seq: clipboard_change_seq_direct(),
            })
        }
        CLIP_KIND_PNG => {
            if bytes.is_empty() || bytes.len() > MAX_PNG_BYTES {
                return Err(format!("clipboard png too large ({} bytes)", bytes.len()));
            }
            let (w, h, rgba) = decode_png_to_rgba(bytes)?;
            write_with_arboard("set_image", |c| {
                c.set_image(ImageData {
                    width: w,
                    height: h,
                    bytes: Cow::Owned(rgba.clone()),
                })
            })?;
            let canonical_sha = canonical_png_digest(w, h, &rgba, digest);
            Ok(ClipboardWriteReceipt {
                sha256: hex::encode(canonical_sha),
                sha256_bytes: canonical_sha,
                change_seq: clipboard_change_seq_direct(),
            })
        }
        other => Err(format!("unknown clipboard kind: {other}")),
    }
}

/// Read current OS clipboard directly into raw binary bytes (text or PNG) plus OS change sequence.
pub fn read_clipboard_raw() -> Option<ClipboardRaw> {
    #[cfg(target_os = "windows")]
    {
        win_worker::read_raw()
    }
    #[cfg(not(target_os = "windows"))]
    {
        read_clipboard_raw_direct()
    }
}

/// Write raw binary clipboard item (`CLIP_KIND_TEXT` or `CLIP_KIND_PNG`) and return an echo-proof
/// receipt with post-write `sha256` and OS `change_seq`.
pub fn write_clipboard_raw(kind: u8, bytes: &[u8]) -> Result<ClipboardWriteReceipt, String> {
    #[cfg(target_os = "windows")]
    {
        win_worker::write_raw(kind, bytes)
    }
    #[cfg(not(target_os = "windows"))]
    {
        write_clipboard_raw_direct(kind, bytes)
    }
}

/// Read current OS clipboard (smart image/text priority). Returns None if empty or unsupported.
pub fn read_clipboard() -> Option<ClipboardPayload> {
    read_clipboard_raw().and_then(|raw| raw.to_payload())
}

/// Write a received text or PNG image payload into the local OS clipboard and return its
/// post-write receipt (`sha256` + OS `change_seq`).
pub fn write_clipboard_with_receipt(
    payload: &ClipboardPayload,
) -> Result<ClipboardWriteReceipt, String> {
    match payload.kind.as_str() {
        "text" => {
            let txt = payload
                .text
                .as_deref()
                .ok_or_else(|| "missing text field".to_string())?;
            write_clipboard_raw(CLIP_KIND_TEXT, txt.as_bytes())
        }
        "image" => {
            let b64 = payload
                .png_base64
                .as_deref()
                .ok_or_else(|| "missing png_base64 field".to_string())?;
            if b64.len() > MAX_PNG_BASE64_BYTES {
                return Err(format!("clipboard image base64 too large ({} bytes)", b64.len()));
            }
            let png_bytes = base64::engine::general_purpose::STANDARD
                .decode(b64)
                .map_err(|e| format!("base64 decode: {e}"))?;
            write_clipboard_raw(CLIP_KIND_PNG, &png_bytes)
        }
        other => Err(format!("unknown clipboard kind: {other}")),
    }
}

/// Write a received text or PNG image payload into the local OS clipboard.
pub fn write_clipboard(payload: &ClipboardPayload) -> Result<(), String> {
    write_clipboard_with_receipt(payload).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_rgba_roundtrip() {
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255,
            0, 0, 255, 255, 255, 255, 255, 128,
        ];
        let encoded = encode_rgba_to_png(2, 2, &rgba).unwrap();
        let (w, h, decoded) = decode_png_to_rgba(&encoded).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(decoded, rgba);
    }

    #[test]
    fn clipboard_raw_payload_conversion_and_bounds() {
        let raw = ClipboardRaw::from_parts(CLIP_KIND_TEXT, b"hello fastdesk".to_vec(), Some(42))
            .unwrap();
        let payload = raw.to_payload().unwrap();
        assert_eq!(payload.kind, "text");
        assert_eq!(payload.text.as_deref(), Some("hello fastdesk"));
        let back = ClipboardRaw::from_payload(&payload).unwrap();
        assert_eq!(back.kind, CLIP_KIND_TEXT);
        assert_eq!(back.sha256, raw.sha256);

        let too_big = vec![b'a'; MAX_TEXT_BYTES + 1];
        assert!(ClipboardRaw::from_parts(CLIP_KIND_TEXT, too_big, None).is_err());

        #[cfg(target_os = "macos")]
        assert!(clipboard_change_seq().is_some());

        #[cfg(target_os = "windows")]
        {
            // In headless CI / Session 0 SSH without an interactive desktop, Win32
            // GetClipboardSequenceNumber() returns 0 which intentionally maps to None.
            let seq = clipboard_change_seq();
            if let Some(v) = seq {
                assert!(v > 0);
            } else {
                assert_eq!(unsafe { win_clip_ffi::GetClipboardSequenceNumber() }, 0);
            }
        }
    }

    #[test]
    fn rejects_png_decompression_bomb_before_allocating() {
        // Minimal PNG header claiming 65535x65535 RGBA (~17 GB) — must fail cleanly without OOM
        let mut fake_ihdr = Vec::new();
        fake_ihdr.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        // Chunk length 13, type IHDR
        fake_ihdr.extend_from_slice(&13u32.to_be_bytes());
        let crc32 = |bytes: &[u8]| -> u32 {
            let mut c: u32 = 0xFFFF_FFFF;
            for &b in bytes {
                c ^= b as u32;
                for _ in 0..8 {
                    c = if (c & 1) != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                }
            }
            !c
        };
        let mut ihdr_body = Vec::new();
        ihdr_body.extend_from_slice(b"IHDR");
        ihdr_body.extend_from_slice(&65535u32.to_be_bytes());
        ihdr_body.extend_from_slice(&65535u32.to_be_bytes());
        ihdr_body.extend_from_slice(&[8, 6, 0, 0, 0]);
        fake_ihdr.extend_from_slice(&ihdr_body);
        fake_ihdr.extend_from_slice(&crc32(&ihdr_body).to_be_bytes());
        // Minimal 1-byte IDAT chunk so png::Decoder::read_info() finishes header parsing
        fake_ihdr.extend_from_slice(&1u32.to_be_bytes());
        let idat_body = b"IDAT\x00";
        fake_ihdr.extend_from_slice(idat_body);
        fake_ihdr.extend_from_slice(&crc32(idat_body).to_be_bytes());
        // IEND chunk
        fake_ihdr.extend_from_slice(&0u32.to_be_bytes());
        fake_ihdr.extend_from_slice(b"IEND");
        fake_ihdr.extend_from_slice(&crc32(b"IEND").to_be_bytes());
        let err = decode_png_to_rgba(&fake_ihdr).unwrap_err();
        assert!(err.contains("exceed limit"), "unexpected error: {err}");
    }

    #[test]
    fn win32_zero_seq_maps_to_none_and_canonical_png_is_deterministic() {
        assert_eq!(clipboard_seq_from_win32(0), None);
        assert_eq!(clipboard_seq_from_win32(1), Some(1));
        assert_eq!(clipboard_seq_from_win32(u32::MAX), Some(u64::from(u32::MAX)));

        let rgba = vec![
            10, 20, 30, 255, 40, 50, 60, 255,
            70, 80, 90, 255, 100, 110, 120, 255,
        ];
        let p1 = encode_rgba_to_png(2, 2, &rgba).unwrap();
        let d1 = canonical_png_digest(2, 2, &rgba, [0u8; 32]);
        let d2 = sha256_bytes(&p1);
        assert_eq!(d1, d2);
    }
}

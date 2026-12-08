use arboard::{Clipboard, ImageData};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::io::Cursor;

const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_IMAGE_PIXELS: usize = 3840 * 2160;
const MAX_PNG_BASE64_BYTES: usize = 32 * 1024 * 1024;

fn open_clipboard_with_retry() -> Result<Clipboard, String> {
    let mut last_err = String::new();
    for attempt in 0..3 {
        match Clipboard::new() {
            Ok(cb) => return Ok(cb),
            Err(e) => {
                last_err = e.to_string();
                if attempt < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(15));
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

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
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

/// Read current OS clipboard (text first, then image). Returns None if empty or unsupported.
pub fn read_clipboard() -> Option<ClipboardPayload> {
    let mut cb = open_clipboard_with_retry().ok()?;

    if let Ok(text) = cb.get_text() {
        if !text.is_empty() && text.len() <= MAX_TEXT_BYTES {
            let hash = sha256_hex(text.as_bytes());
            return Some(ClipboardPayload {
                kind: "text".into(),
                sha256: hash,
                text: Some(text),
                png_base64: None,
            });
        }
    }

    if let Ok(img) = cb.get_image() {
        let pixels = img.width.checked_mul(img.height).unwrap_or(usize::MAX);
        if img.width > 0 && img.height > 0 && pixels <= MAX_IMAGE_PIXELS {
            if let Ok(png_bytes) = encode_rgba_to_png(img.width, img.height, &img.bytes) {
                let hash = sha256_hex(&png_bytes);
                let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
                return Some(ClipboardPayload {
                    kind: "image".into(),
                    sha256: hash,
                    text: None,
                    png_base64: Some(b64),
                });
            }
        }
    }

    None
}

/// Write a received text or PNG image payload into the local OS clipboard.
pub fn write_clipboard(payload: &ClipboardPayload) -> Result<(), String> {
    let mut cb = open_clipboard_with_retry()?;
    match payload.kind.as_str() {
        "text" => {
            let txt = payload
                .text
                .as_deref()
                .ok_or_else(|| "missing text field".to_string())?;
            if txt.len() > MAX_TEXT_BYTES {
                return Err(format!("clipboard text too large ({} bytes)", txt.len()));
            }
            cb.set_text(txt.to_string())
                .map_err(|e| format!("set_text: {e}"))?;
            Ok(())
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
            let (w, h, rgba) = decode_png_to_rgba(&png_bytes)?;
            cb.set_image(ImageData {
                width: w,
                height: h,
                bytes: Cow::Owned(rgba),
            })
            .map_err(|e| format!("set_image: {e}"))?;
            Ok(())
        }
        other => Err(format!("unknown clipboard kind: {other}")),
    }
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
}

use arboard::{Clipboard, ImageData};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::io::Cursor;

const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_IMAGE_PIXELS: usize = 3840 * 2160;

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
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("png next_frame: {e}"))?;
    let raw = &buf[..info.buffer_size()];
    let w = info.width as usize;
    let h = info.height as usize;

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
    let mut cb = Clipboard::new().ok()?;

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
        if img.width > 0 && img.height > 0 && img.width * img.height <= MAX_IMAGE_PIXELS {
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
    let mut cb = Clipboard::new().map_err(|e| format!("open clipboard: {e}"))?;
    match payload.kind.as_str() {
        "text" => {
            let txt = payload
                .text
                .as_deref()
                .ok_or_else(|| "missing text field".to_string())?;
            cb.set_text(txt.to_string())
                .map_err(|e| format!("set_text: {e}"))?;
            Ok(())
        }
        "image" => {
            let b64 = payload
                .png_base64
                .as_deref()
                .ok_or_else(|| "missing png_base64 field".to_string())?;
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
}

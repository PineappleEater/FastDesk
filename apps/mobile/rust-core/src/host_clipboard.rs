//! What the user copied on the computer, waiting for the app to put it on this device.

use crate::sidecar::{build_png_clipboard_payload, build_text_clipboard_payload, ClipboardPayload};
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use tokio::io::{AsyncRead, AsyncReadExt};

const TEXT: u8 = 1;
const PNG: u8 = 2;
const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
const MAX_PNG_BYTES: usize = 24 * 1024 * 1024;

/// The session it came from and the content. A newer copy replaces an older one.
static WAITING: Mutex<Option<(u64, ClipboardPayload)>> = Mutex::new(None);

fn waiting() -> std::sync::MutexGuard<'static, Option<(u64, ClipboardPayload)>> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads one clipboard stream after its type byte.
pub(crate) async fn read<R: AsyncRead + Unpin>(stream: &mut R) -> Result<ClipboardPayload, String> {
    let mut header = [0u8; 47];
    stream.read_exact(&mut header).await.map_err(|e| e.to_string())?;
    let len = u32::from_be_bytes([header[43], header[44], header[45], header[46]]) as usize;
    let max = match header[0] {
        TEXT => MAX_TEXT_BYTES,
        PNG => MAX_PNG_BYTES,
        kind => return Err(format!("unknown clipboard kind {kind}")),
    };
    if len == 0 || len > max {
        return Err(format!("clipboard length {len} is out of range"));
    }
    let mut data = vec![0u8; len];
    stream.read_exact(&mut data).await.map_err(|e| e.to_string())?;
    if Sha256::digest(&data)[..] != header[11..43] {
        return Err("clipboard checksum does not match".into());
    }
    if header[0] == PNG {
        return Ok(build_png_clipboard_payload(&data));
    }
    let text = String::from_utf8(data).map_err(|_| "clipboard text is not UTF-8")?;
    Ok(build_text_clipboard_payload(&text))
}

pub(crate) fn put(session: u64, copied: ClipboardPayload) {
    *waiting() = Some((session, copied));
}

pub(crate) fn has(session: u64) -> bool {
    waiting().as_ref().is_some_and(|(from, _)| *from == session)
}

/// Hands the content to the app once. Content from an earlier session is dropped.
pub(crate) fn take(session: u64) -> Option<ClipboardPayload> {
    waiting().take().filter(|(from, _)| *from == session).map(|(_, copied)| copied)
}

pub(crate) fn clear() {
    *waiting() = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(kind: u8, data: &[u8]) -> Vec<u8> {
        let mut out = vec![kind, 0, 0];
        out.extend(7u64.to_be_bytes());
        out.extend(Sha256::digest(data));
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(data);
        out
    }

    #[tokio::test]
    async fn reads_text_and_images_and_refuses_damaged_content() {
        let text = read(&mut &stream(TEXT, "进度 87%\r\nok".as_bytes())[..]).await.unwrap();
        assert_eq!(text.text.as_deref(), Some("进度 87%\r\nok"));
        let png = read(&mut &stream(PNG, &[0x89, 0x50])[..]).await.unwrap();
        assert_eq!(png.png_base64.as_deref(), Some("iVA="));

        let mut damaged = stream(TEXT, b"hello");
        *damaged.last_mut().unwrap() = b'!';
        assert!(read(&mut &damaged[..]).await.is_err());
        let mut huge = stream(TEXT, b"hello");
        huge[43..47].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(read(&mut &huge[..]).await.is_err());
        assert!(read(&mut &stream(9, b"hello")[..]).await.is_err());
        assert!(read(&mut &stream(TEXT, &[0xff, 0xfe])[..]).await.is_err());
    }
}

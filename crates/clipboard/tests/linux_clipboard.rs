#![cfg(target_os = "linux")]

use fastdesk_clipboard::{write_clipboard_raw, CLIP_KIND_TEXT};

#[test]
fn x11_clipboard_remains_available_after_write_returns() {
    // CI sets this inside a private Xvfb session so the test owns the clipboard.
    if std::env::var_os("FASTDESK_TEST_X11_CLIPBOARD").is_none() {
        return;
    }

    for text in ["FastDesk selection", "FastDesk replacement selection"] {
        write_clipboard_raw(CLIP_KIND_TEXT, text.as_bytes()).unwrap();
        let mut reader = arboard::Clipboard::new().unwrap();
        assert_eq!(reader.get_text().unwrap(), text);
    }
}

//! System notifications, for when the main window is hidden or behind others.
use super::*;
use std::collections::HashSet;

/// Join requests that already had a notification.
#[derive(Default)]
pub struct Announced(HashSet<String>);

impl Announced {
    /// The first pending request the user has not been told about.
    pub fn next<'a>(&mut self, pending: impl Iterator<Item = &'a str>) -> Option<String> {
        let pending: Vec<&str> = pending.collect();
        let new = pending
            .iter()
            .find(|id| !self.0.contains(**id))
            .map(|id| id.to_string());
        self.0 = pending.into_iter().map(str::to_string).collect();
        new
    }
}

/// Asks for permission once and opens the main window when a notice is clicked.
pub fn prepare(app: &AppHandle) {
    static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();
    let _ = APP.set(app.clone());
    #[cfg(target_os = "macos")]
    {
        extern "C" fn clicked() {
            if let Some(app) = APP.get() {
                let target = app.clone();
                let _ = app.run_on_main_thread(move || show_main_window(&target));
            }
        }
        fastdesk_render_mac::notice_prepare(clicked);
    }
    // Windows drops notices from an app ID it does not know. The portable
    // build has no Start menu shortcut to register one.
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let key = format!(
            r"HKCU\Software\Classes\AppUserModelId\{}",
            app.config().identifier
        );
        let _ = Command::new("reg.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "add",
                &key,
                "/v",
                "DisplayName",
                "/t",
                "REG_SZ",
                "/d",
                "FastDesk",
                "/f",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Tells the user about a waiting device. The question itself is in the main
/// window, so that window opens by itself when the system shows no notice.
pub async fn join_request(app: &AppHandle, name: &str, code: &str, english: bool) {
    let main = app.get_webview_window("main");
    let on = |r: Option<tauri::Result<bool>>| matches!(r, Some(Ok(true)));
    if on(main.as_ref().map(|w| w.is_visible())) && on(main.as_ref().map(|w| w.is_focused())) {
        return;
    }
    let (title, body) = if english {
        (
            "A new device wants to join",
            format!("{name} · {code}. Click to check it."),
        )
    } else {
        (
            "新设备想加入“我的设备”",
            format!("{name} · {code}，点击核对"),
        )
    };
    let target = app.clone();
    let shown = tokio::task::spawn_blocking(move || post(&target, title, &body))
        .await
        .unwrap_or(false);
    if !shown {
        show_main_window(app);
    }
}

#[cfg(target_os = "macos")]
fn post(_: &AppHandle, title: &str, body: &str) -> bool {
    fastdesk_render_mac::notice_post(title, body)
}

#[cfg(target_os = "windows")]
fn post(app: &AppHandle, title: &str, body: &str) -> bool {
    let target = app.clone();
    tauri_winrt_notification::Toast::new(&app.config().identifier)
        .title(title)
        .text1(body)
        .on_activated(move |_| {
            show_main_window(&target);
            Ok(())
        })
        .show()
        .is_ok()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn post(_: &AppHandle, _: &str, _: &str) -> bool {
    false
}

/// Removes a notice that has nothing left to ask.
pub fn clear() {
    #[cfg(target_os = "macos")]
    fastdesk_render_mac::notice_clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_request_is_announced_once() {
        let mut told = Announced::default();
        assert_eq!(told.next(["a"].into_iter()).as_deref(), Some("a"));
        assert_eq!(told.next(["a"].into_iter()), None);
        assert_eq!(told.next(["a", "b"].into_iter()).as_deref(), Some("b"));
        // "a" was answered on another device.
        assert_eq!(told.next(["b"].into_iter()), None);
        assert_eq!(told.next([].into_iter()), None);
        assert_eq!(told.next(["a"].into_iter()).as_deref(), Some("a"));
    }
}

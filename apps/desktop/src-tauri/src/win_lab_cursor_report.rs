//! The Windows validation launcher requests a report by run ID, never by path.

#[cfg(debug_assertions)]
use std::{
    fs::{File, OpenOptions},
    io::Write,
    sync::{Mutex, OnceLock},
};

#[cfg(debug_assertions)]
static REPORT: OnceLock<Mutex<Option<File>>> = OnceLock::new();

pub(super) enum Event {
    ExistingInstance,
    AppReady,
    StreamAttempt,
    SelfTarget,
    HostNotReady,
    CoreDisabled,
    CoreEndpointMissing,
    CoreRuntimeUnavailable,
    CoreWorkspaceUnavailable,
    CoreDial,
    CoreDialFailed,
    CoreHandshake,
    CoreHandshakeFailed,
    OptInDisabled,
    OptInWrongMouseMode,
    OptInOffered,
    NotNegotiated,
    Negotiated,
    CoreWindowUnavailable,
    CoreReady,
    CompatibilityPath,
}

#[cfg(debug_assertions)]
impl Event {
    fn line(self) -> &'static str {
        match self {
            Self::ExistingInstance => "client_start=existing_instance",
            Self::AppReady => "client_ready",
            Self::StreamAttempt => "stream_attempt",
            Self::SelfTarget => "stream_blocked=self_target",
            Self::HostNotReady => "stream_blocked=host_not_ready",
            Self::CoreDisabled => "core=compatibility_selected",
            Self::CoreEndpointMissing => "core=endpoint_unavailable",
            Self::CoreRuntimeUnavailable => "core=runtime_unavailable",
            Self::CoreWorkspaceUnavailable => "core=workspace_unavailable",
            Self::CoreDial => "core=dial_started",
            Self::CoreDialFailed => "core=dial_failed",
            Self::CoreHandshake => "core=handshake_started",
            Self::CoreHandshakeFailed => "core=handshake_failed",
            Self::OptInDisabled => "cursor_opt_in=disabled",
            Self::OptInWrongMouseMode => "cursor_opt_in=not_free_absolute",
            Self::OptInOffered => "cursor_opt_in=offered",
            Self::NotNegotiated => "negotiated=false",
            Self::Negotiated => "negotiated=true",
            Self::CoreWindowUnavailable => "core=window_unavailable",
            Self::CoreReady => "core=ready",
            Self::CompatibilityPath => "stream_path=compatibility",
        }
    }
}

#[cfg(debug_assertions)]
pub(super) fn start() {
    let Some(name) = std::env::var("FASTDESK_WIN_LAB_RUN")
        .ok()
        .as_deref()
        .and_then(report_name)
    else {
        eprintln!("[FastDesk Cursor] start from Start-Lab.cmd to create a client report");
        return;
    };
    let file = std::env::current_exe().and_then(|exe| {
        let path = exe.with_file_name(name);
        OpenOptions::new().write(true).create_new(true).open(path)
    });
    let Ok(file) = file else {
        eprintln!("[FastDesk Cursor] client report could not be created");
        return;
    };
    if REPORT.set(Mutex::new(Some(file))).is_ok() {
        let enabled = std::env::var("FASTDESK_CURSOR_SYNC").as_deref() == Ok("1");
        write_line(if enabled {
            "client_start report_version=1 mode=C cursor_sync=enabled"
        } else {
            "client_start report_version=1 mode=B cursor_sync=disabled"
        });
    }
}

#[cfg(debug_assertions)]
fn report_name(run: &str) -> Option<String> {
    let (first, second) = run.split_once('-')?;
    let valid =
        |part: &str| (1..=5).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    (valid(first) && valid(second)).then(|| format!("Cursor-client-{run}.txt"))
}

#[cfg(debug_assertions)]
fn write_line(line: &'static str) {
    if let Some(report) = REPORT.get() {
        if let Ok(mut slot) = report.lock() {
            if let Some(file) = slot.as_mut() {
                if writeln!(file, "{line}").is_ok() {
                    return;
                }
                *slot = None;
                eprintln!("[FastDesk Cursor] client report write failed");
            }
        }
        eprintln!("[FastDesk Cursor] {line}");
    }
}

pub(super) fn record(event: Event) {
    #[cfg(debug_assertions)]
    write_line(event.line());
    #[cfg(not(debug_assertions))]
    let _ = event;
}

#[cfg(debug_assertions)]
pub(super) fn active() -> bool {
    REPORT
        .get()
        .is_some_and(|r| r.lock().is_ok_and(|s| s.is_some()))
}

#[cfg(debug_assertions)]
pub(super) fn record_window(event: &'static str) {
    if is_window_event(event) {
        write_line(event);
    }
}

#[cfg(debug_assertions)]
fn is_window_event(event: &str) -> bool {
    matches!(
        event,
        "receiver=attached"
            | "receiver=no_runtime"
            | "receiver=window_ineligible"
            | "receiver=first_shape"
            | "receiver=stream_cleared"
            | "receiver=closed"
            | "receiver=withdrawn"
            | "receiver=post_failed"
            | "render_failed fallback=embedded"
            | "window=embedded"
            | "window=hidden"
            | "window=custom"
            | "window=standard=1"
            | "window=standard=2"
            | "window=standard=3"
            | "window=standard=4"
            | "window=standard=5"
            | "window=standard=6"
            | "window=standard=7"
            | "window=standard=8"
            | "window=standard=9"
            | "window=standard=10"
            | "window=standard=11"
            | "window=standard=12"
            | "window=standard=13"
            | "window=standard=14"
    )
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;

    #[test]
    fn derives_only_local_numeric_report_names() {
        assert_eq!(
            report_name("12345-7").as_deref(),
            Some("Cursor-client-12345-7.txt")
        );
        for bad in [
            "", "-7", "12-", "1-2-3", "123456-1", "1-123456", "1-2.txt", "..\\1-2", "C:\\1-2",
            "1-2\n", "１-2",
        ] {
            assert_eq!(report_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn emits_only_known_window_states_and_negotiation_values() {
        for id in 1..=14 {
            assert!(is_window_event(&format!("window=standard={id}")));
        }
        assert!(is_window_event("receiver=closed"));
        assert!(!is_window_event("window=standard=0"));
        assert!(!is_window_event("window=standard=15"));
        assert!(!is_window_event("window=standard=01"));
        assert!(!is_window_event("window=custom\nextra text"));
        assert_eq!(Event::Negotiated.line(), "negotiated=true");
        assert_eq!(Event::NotNegotiated.line(), "negotiated=false");
    }
}

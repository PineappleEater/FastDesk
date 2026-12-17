//! A native window owns the watch receiver. Only the window thread creates
//! cursors. WM_FD_REFRESH_CURSOR carries no pointers or bitmap allocations.
use super::{NativeWinHost, WindowCtx, WM_FD_REFRESH_CURSOR};
use fastdesk_core_proto::cursor::CursorShape;
use fastdesk_core_proto::cursor_stream::WindowCursor;
use fastdesk_proto::MouseMode;
use std::sync::Arc;
use tokio::{sync::watch, task::AbortHandle};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::PostMessageW,
};

type CursorReport = fn(&'static str);

#[derive(Default)]
pub(super) struct CursorInbox {
    worker: Option<AbortHandle>,
    // An outer None is an empty queue. Some(None) restores the embedded cursor.
    pending: Option<Option<WindowCursor>>,
    retired: bool,
    report: Option<CursorReport>,
    #[cfg(test)]
    visible_prepared: bool,
}

impl CursorInbox {
    pub(super) fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    fn push(&mut self, value: Option<WindowCursor>) -> bool {
        !self.retired && self.pending.replace(value).is_none()
    }

    pub(super) fn withdraw(&mut self) -> bool {
        if self.retired {
            return false;
        }
        self.retired = true;
        if let Some(worker) = self.worker.take() {
            worker.abort();
            self.pending = Some(None);
            if let Some(report) = self.report {
                report("receiver=withdrawn");
            }
            return true;
        }
        false
    }
}

impl Drop for CursorInbox {
    fn drop(&mut self) {
        self.withdraw();
    }
}

#[cfg(debug_assertions)]
impl crate::WinStreamHandle {
    /// Attach the native cursor receiver with fixed status events for a lab report.
    pub fn attach_cursor_with_report(
        &self,
        rx: watch::Receiver<Option<WindowCursor>>,
        report: fn(&'static str),
    ) {
        self.native.attach_cursor_inner(rx, Some(report));
    }
}

impl NativeWinHost {
    #[cfg(test)]
    pub(crate) fn lab_cursor_prepared(&self) -> bool {
        self.cursor_inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .visible_prepared
    }

    pub(crate) fn attach_cursor(&self, rx: watch::Receiver<Option<WindowCursor>>) {
        self.attach_cursor_inner(rx, None);
    }

    fn attach_cursor_inner(
        &self,
        mut rx: watch::Receiver<Option<WindowCursor>>,
        report: Option<CursorReport>,
    ) {
        let hwnd_raw = self.hwnd_raw;
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            if let Some(report) = report {
                report("receiver=no_runtime");
            }
            return;
        };
        let mut inbox = self.cursor_inbox.lock().unwrap_or_else(|e| e.into_inner());
        if hwnd_raw == 0
            || inbox.retired
            || inbox.worker.is_some()
            || !self.shared.lock().is_ok_and(|g| {
                !g.is_aux_window
                    && !g.read_only
                    && !g.mini_mode
                    && !g.closed
                    && g.mouse_mode == MouseMode::FreeAbsolute
            })
        {
            drop(inbox);
            if let Some(report) = report {
                report("receiver=window_ineligible");
            }
            return;
        }
        inbox.report = report;
        if let Some(report) = report {
            report("receiver=attached");
        }
        let weak = Arc::downgrade(&self.cursor_inbox);
        let worker = runtime.spawn(async move {
            let mut receiving = false;
            loop {
                // The first shape may arrive before the video window exists.
                let closed = rx.has_changed().is_err();
                let value = if closed {
                    None
                } else {
                    rx.borrow_and_update().clone()
                };
                if let Some(report) = report {
                    if closed {
                        report("receiver=closed");
                    } else if value.is_some() && !receiving {
                        report("receiver=first_shape");
                    } else if value.is_none() && receiving {
                        report("receiver=stream_cleared");
                    }
                    receiving = value.is_some();
                }
                {
                    let Some(inbox) = weak.upgrade() else { break };
                    let mut current = inbox.lock().unwrap_or_else(|e| e.into_inner());
                    if current.retired {
                        break;
                    }
                    if current.push(value) {
                        let hwnd = HWND(hwnd_raw as *mut _);
                        if unsafe {
                            PostMessageW(Some(hwnd), WM_FD_REFRESH_CURSOR, WPARAM(0), LPARAM(0))
                        }
                        .is_err()
                        {
                            current.pending = Some(None);
                            drop(current);
                            if let Some(report) = report {
                                report("receiver=post_failed");
                            }
                            break;
                        }
                    }
                }
                if closed {
                    break;
                }
                // On close, loop once more to clear the last local shape.
                let _ = rx.changed().await;
            }
        });
        inbox.worker = Some(worker.abort_handle());
    }

    pub(crate) fn withdraw_cursor(&self) {
        let changed = self
            .cursor_inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .withdraw();
        if changed {
            self.refresh_cursor();
        }
    }
}

impl WindowCtx {
    pub(super) fn consume_cursor(&self) {
        let (next, report) = {
            let mut inbox = self.cursor_inbox.lock().unwrap_or_else(|e| e.into_inner());
            (inbox.pending.take(), inbox.report)
        };
        let Some(update) = next else { return };
        let shape = update.as_ref().map(|message| message.shape.clone());
        let event = cursor_window_event(shape.as_ref());
        let event = if self.cursor.borrow_mut().update(shape).is_err() {
            // A rejected shape must not leave the host suppressing its pointer.
            self.cursor_inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .withdraw();
            "render_failed fallback=embedded"
        } else {
            if let Some(message) = update {
                #[cfg(test)]
                let visible = !matches!(&message.shape, CursorShape::Hidden);
                message.prepared();
                #[cfg(test)]
                if visible {
                    self.cursor_inbox
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .visible_prepared = true;
                }
            }
            event
        };
        if let Some(report) = report {
            report(event);
        } else {
            eprintln!("[FastDesk Cursor] {event}");
        }
    }
}

fn cursor_window_event(shape: Option<&CursorShape>) -> &'static str {
    const STANDARDS: [&str; 14] = [
        "window=standard=1",
        "window=standard=2",
        "window=standard=3",
        "window=standard=4",
        "window=standard=5",
        "window=standard=6",
        "window=standard=7",
        "window=standard=8",
        "window=standard=9",
        "window=standard=10",
        "window=standard=11",
        "window=standard=12",
        "window=standard=13",
        "window=standard=14",
    ];
    match shape {
        Some(CursorShape::Standard(id @ 1..=14)) => STANDARDS[usize::from(*id - 1)],
        Some(CursorShape::Hidden) => "window=hidden",
        Some(CursorShape::Custom(_)) => "window=custom",
        Some(CursorShape::Standard(_)) | None => "window=embedded",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn withdrawing_drops_idle_receiver_and_invalidates_queued_shape() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static WITHDRAWALS: AtomicUsize = AtomicUsize::new(0);
        fn record(event: &'static str) {
            assert_eq!(event, "receiver=withdrawn");
            WITHDRAWALS.fetch_add(1, Ordering::Relaxed);
        }

        let (tx, rx) = watch::channel(());
        let task = tokio::spawn(async move {
            let _held = rx;
            std::future::pending::<()>().await;
        });
        let mut inbox = CursorInbox::default();
        inbox.worker = Some(task.abort_handle());
        inbox.report = Some(record);
        assert!(inbox.push(None));
        assert!(!inbox.push(None));
        assert!(inbox.withdraw());
        assert!(!inbox.push(None));
        assert!(matches!(inbox.pending.take(), Some(None)));
        assert!(!inbox.withdraw());
        drop(inbox);
        assert_eq!(WITHDRAWALS.load(Ordering::Relaxed), 1);
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(tx.is_closed());
    }

    #[test]
    fn reports_only_fixed_window_labels() {
        assert_eq!(cursor_window_event(None), "window=embedded");
        assert_eq!(
            cursor_window_event(Some(&CursorShape::Hidden)),
            "window=hidden"
        );
        for id in 1..=14 {
            assert_eq!(
                cursor_window_event(Some(&CursorShape::Standard(id))),
                format!("window=standard={id}")
            );
        }
    }
}

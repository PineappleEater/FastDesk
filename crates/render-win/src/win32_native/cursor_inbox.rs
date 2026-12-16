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

#[derive(Default)]
pub(super) struct CursorInbox {
    worker: Option<AbortHandle>,
    // An outer None is an empty queue. Some(None) restores the embedded cursor.
    pending: Option<Option<WindowCursor>>,
    retired: bool,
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

impl NativeWinHost {
    pub(crate) fn attach_cursor(&self, mut rx: watch::Receiver<Option<WindowCursor>>) {
        let hwnd_raw = self.hwnd_raw;
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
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
            return;
        }
        let weak = Arc::downgrade(&self.cursor_inbox);
        let worker = runtime.spawn(async move {
            loop {
                // The first shape may arrive before the video window exists.
                let closed = rx.has_changed().is_err();
                let value = if closed {
                    None
                } else {
                    rx.borrow_and_update().clone()
                };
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
        let next = self
            .cursor_inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending
            .take();
        let Some(update) = next else { return };
        let shape = update.as_ref().map(|message| message.shape.clone());
        let event = match &shape {
            Some(CursorShape::Standard(id)) => format!("standard={id}"),
            Some(CursorShape::Hidden) => "hidden".into(),
            Some(CursorShape::Custom(_)) => "custom".into(),
            None => "embedded".into(),
        };
        if self.cursor.borrow_mut().update(shape).is_err() {
            // A rejected shape must not leave the host suppressing its pointer.
            self.cursor_inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .withdraw();
            eprintln!("[FastDesk Cursor] render_failed fallback=embedded");
        } else {
            if let Some(message) = update {
                message.prepared();
            }
            eprintln!("[FastDesk Cursor] window={event}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn withdrawing_drops_idle_receiver_and_invalidates_queued_shape() {
        let (tx, rx) = watch::channel(());
        let task = tokio::spawn(async move {
            let _held = rx;
            std::future::pending::<()>().await;
        });
        let mut inbox = CursorInbox {
            worker: Some(task.abort_handle()),
            pending: None,
            retired: false,
        };
        assert!(inbox.push(None));
        assert!(!inbox.push(None));
        assert!(inbox.withdraw());
        assert!(!inbox.push(None));
        assert!(matches!(inbox.pending.take(), Some(None)));
        assert!(!inbox.withdraw());
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(tx.is_closed());
    }
}

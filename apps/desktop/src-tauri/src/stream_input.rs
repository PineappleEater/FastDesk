//! One queue per native window. A release marker never crosses the wire.
use fastdesk_core_proto::control::CoreInputEvent;
use fastdesk_render_api::HeldInput;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

const CLOSE_RELEASE_TIMEOUT: Duration = Duration::from_millis(400);
// A display update can queue behind a paste, which waits up to 360 ms for the
// clipboard lock and another 350 ms for its ACK, plus local and network I/O.
const DISPLAY_RELEASE_TIMEOUT: Duration = Duration::from_millis(1_200);

enum Pending {
    Event(CoreInputEvent),
    Release {
        finish: bool,
        ack: oneshot::Sender<Result<(), String>>,
    },
}

pub(super) struct WindowInput(mpsc::UnboundedSender<Pending>);

pub(super) struct InputQueue {
    rx: mpsc::UnboundedReceiver<Pending>,
    held: HeldInput,
    retry: HeldInput,
}

impl WindowInput {
    pub(super) fn channel() -> (Self, InputQueue) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            Self(tx),
            InputQueue {
                rx,
                held: HeldInput::default(),
                retry: HeldInput::default(),
            },
        )
    }

    pub(super) fn callback(&self) -> Arc<dyn Fn(CoreInputEvent) + Send + Sync> {
        let tx = self.0.clone();
        Arc::new(move |ev| {
            let _ = tx.send(Pending::Event(ev));
        })
    }

    // Serialize releases behind earlier presses and wait for the input stream write.
    // A lost peer must not prevent local teardown.
    pub(super) async fn release(&self, finish: bool) -> Result<(), String> {
        let (ack, rx) = oneshot::channel();
        self.0
            .send(Pending::Release { finish, ack })
            .map_err(|_| "输入窗口已关闭")?;
        let timeout = if finish {
            CLOSE_RELEASE_TIMEOUT
        } else {
            DISPLAY_RELEASE_TIMEOUT
        };
        tokio::time::timeout(timeout, rx)
            .await
            .map_err(|_| "等待输入释放超时")?
            .map_err(|_| "输入转发已停止")?
    }
}

impl InputQueue {
    // A write can fail after the peer received a press. Retry only releases,
    // ahead of the next batch or display switch, without replaying user actions.
    pub(super) fn retry_releases(&mut self, events: &[CoreInputEvent]) {
        for &event in events {
            let mut press = event;
            match &mut press {
                CoreInputEvent::Key { down, .. } | CoreInputEvent::MouseButton { down, .. }
                    if !*down =>
                {
                    *down = true
                }
                _ => continue,
            }
            self.retry.record(press);
        }
    }

    pub(super) async fn next_batch(&mut self, batch: &mut Vec<CoreInputEvent>) -> Option<BatchEnd> {
        let mut pending = self.rx.recv().await?;
        batch.clear();
        batch.extend(self.retry.take_releases());
        for index in 0..128 {
            match pending {
                Pending::Event(CoreInputEvent::ResetInput) => {
                    batch.extend(self.held.take_releases())
                }
                Pending::Event(event) => {
                    self.held.record(event);
                    batch.push(event);
                }
                Pending::Release { finish, ack } if finish || !ack.is_closed() => {
                    batch.extend(self.held.take_releases());
                    if finish {
                        self.rx.close();
                    }
                    return Some(BatchEnd {
                        finish,
                        ack: Some(ack),
                    });
                }
                // A display update can time out before its marker reaches the
                // input pump. Preserve input for the still-active display.
                Pending::Release { .. } => {}
            }
            if batch.len() >= 128 || index == 127 {
                break;
            }
            let Ok(next) = self.rx.try_recv() else { break };
            pending = next;
        }
        Some(BatchEnd {
            finish: false,
            ack: None,
        })
    }
}

pub(super) struct BatchEnd {
    finish: bool,
    ack: Option<oneshot::Sender<Result<(), String>>>,
}

impl BatchEnd {
    pub(super) fn complete(self, result: Result<(), String>) -> bool {
        if let Some(tx) = self.ack {
            let _ = tx.send(result);
        }
        self.finish
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn button(down: bool) -> CoreInputEvent {
        CoreInputEvent::MouseButton { button: 1, down }
    }

    #[tokio::test]
    async fn focus_loss_is_local_and_ordered() {
        let (window, mut input) = WindowInput::channel();
        let send = window.callback();
        send(button(true));
        send(CoreInputEvent::ResetInput);
        send(CoreInputEvent::ResetInput);
        send(button(true));
        let mut batch = vec![];
        assert!(!input.next_batch(&mut batch).await.unwrap().complete(Ok(())));
        assert_eq!(batch, [button(true), button(false), button(true)]);
        let (result, finished) = tokio::join!(window.release(true), async {
            let end = input.next_batch(&mut batch).await.unwrap();
            assert_eq!(batch, [button(false)]);
            end.complete(Ok(()))
        });
        result.unwrap();
        assert!(finished);
        send(button(true));
        assert!(input.next_batch(&mut batch).await.is_none());
    }

    #[tokio::test]
    async fn release_marker_at_batch_boundary_is_not_lost() {
        let (window, mut input) = WindowInput::channel();
        let send = window.callback();
        send(button(true));
        for _ in 1..128 {
            send(CoreInputEvent::MouseMoveRel { dx: 1, dy: 0 });
        }
        send(CoreInputEvent::ResetInput);
        drop(send);
        drop(window);
        let mut batch = vec![];
        let _ = input.next_batch(&mut batch).await.unwrap();
        assert_eq!(batch.len(), 128);
        let _ = input.next_batch(&mut batch).await.unwrap();
        assert_eq!(batch, [button(false)]);
    }

    #[tokio::test]
    async fn switch_waits_for_write_and_reports_failure() {
        let (window, mut input) = WindowInput::channel();
        window.callback()(button(true));
        let mut batch = vec![];
        let (result, finished) = tokio::join!(window.release(false), async {
            let end = input.next_batch(&mut batch).await.unwrap();
            assert_eq!(batch, [button(true), button(false)]);
            input.retry_releases(&batch);
            end.complete(Err("offline".to_owned()))
        });
        assert_eq!(result, Err("offline".to_owned()));
        assert!(!finished);
        let (result, finished) = tokio::join!(window.release(false), async {
            let end = input.next_batch(&mut batch).await.unwrap();
            assert_eq!(batch, [button(false)]);
            end.complete(Ok(()))
        });
        result.unwrap();
        assert!(!finished);
    }

    #[tokio::test]
    async fn switch_waits_behind_a_delayed_paste() {
        let (window, mut input) = WindowInput::channel();
        let paste = CoreInputEvent::Key {
            vk: 0x56,
            scancode: 0,
            down: true,
            mods: 0x02,
        };
        window.callback()(paste);
        let mut batch = vec![];
        let paste_end = input.next_batch(&mut batch).await.unwrap();
        assert_eq!(batch, [paste]);

        let (result, finished) = tokio::join!(window.release(false), async {
            // Simulate the input pump waiting for the clipboard lock and ACK.
            tokio::time::sleep(Duration::from_millis(710)).await;
            assert!(!paste_end.complete(Ok(())));
            let end = input.next_batch(&mut batch).await.unwrap();
            assert_eq!(
                batch,
                [CoreInputEvent::Key {
                    vk: 0x56,
                    scancode: 0,
                    down: false,
                    mods: 0,
                }]
            );
            end.complete(Ok(()))
        });
        result.unwrap();
        assert!(!finished);
    }

    #[tokio::test]
    async fn timed_out_switch_does_not_later_release_input() {
        let (window, mut input) = WindowInput::channel();
        let send = window.callback();
        send(button(true));
        assert_eq!(window.release(false).await, Err("等待输入释放超时".into()));

        let mut batch = vec![];
        let end = input.next_batch(&mut batch).await.unwrap();
        assert_eq!(batch, [button(true)]);
        assert!(!end.complete(Ok(())));
        send(button(false));
        let end = input.next_batch(&mut batch).await.unwrap();
        assert_eq!(batch, [button(false)]);
        assert!(!end.complete(Ok(())));
    }

    #[tokio::test]
    async fn timed_out_close_still_stops_input_when_the_pump_resumes() {
        let (window, mut input) = WindowInput::channel();
        let send = window.callback();
        send(button(true));
        assert_eq!(window.release(true).await, Err("等待输入释放超时".into()));

        let mut batch = vec![];
        let end = input.next_batch(&mut batch).await.unwrap();
        assert_eq!(batch, [button(true), button(false)]);
        assert!(end.complete(Ok(())));
        send(button(true));
        assert!(input.next_batch(&mut batch).await.is_none());
    }
}

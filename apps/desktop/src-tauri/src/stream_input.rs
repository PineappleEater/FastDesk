//! One queue per native window. A release marker never crosses the wire.
use fastdesk_core_proto::control::CoreInputEvent;
use fastdesk_render_api::HeldInput;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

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
        tokio::time::timeout(Duration::from_millis(400), rx)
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
                Pending::Release { finish, ack } => {
                    batch.extend(self.held.take_releases());
                    if finish {
                        self.rx.close();
                    }
                    return Some(BatchEnd {
                        finish,
                        ack: Some(ack),
                    });
                }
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
}

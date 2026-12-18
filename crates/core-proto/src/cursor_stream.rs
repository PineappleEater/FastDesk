//! Client side of the optional Core cursor stream, shared with mobile.
//! Only a consumer that can render a free absolute pointer may opt in.
use crate::cursor::{read_cursor_packet, CursorShape, CursorShapeCache};
use iroh::endpoint::{Connection, RecvStream};
use std::sync::{Arc, Mutex};
use tokio::sync::{oneshot, watch, Notify};
use tokio::time::{timeout, Duration};

/// A window-scoped opt-in. Dropping the receiver (e.g. on relative lock)
/// stops the QUIC stream and withdraws the offer on subsequent handshakes.
pub struct CursorTarget {
    state: Arc<Mutex<State>>,
}

struct State {
    revoke: Option<oneshot::Sender<()>>,
    epoch: u64,
    tx: Delivery,
}

/// A window must build its native handle before permitting the first receipt.
/// The notifier belongs to this update alone, never to a reused window or connection.
#[derive(Clone)]
pub struct WindowCursor {
    pub shape: CursorShape,
    ready: Option<Arc<Notify>>,
}

impl WindowCursor {
    pub fn prepared(self) {
        if let Some(ready) = self.ready {
            ready.notify_one();
        }
    }
}

#[derive(Clone)]
enum Delivery {
    Decoded(watch::Sender<Option<CursorShape>>),
    Window(watch::Sender<Option<WindowCursor>>),
}

impl Delivery {
    fn is_closed(&self) -> bool {
        match self {
            Self::Decoded(tx) => tx.is_closed(),
            Self::Window(tx) => tx.is_closed(),
        }
    }

    async fn closed(&self) {
        match self {
            Self::Decoded(tx) => tx.closed().await,
            Self::Window(tx) => tx.closed().await,
        }
    }

    fn clear(&self) {
        match self {
            Self::Decoded(tx) => tx.send_if_modified(|v| v.take().is_some()),
            Self::Window(tx) => tx.send_if_modified(|v| v.take().is_some()),
        };
    }

    fn send(&self, shape: Option<CursorShape>, ready: Option<Arc<Notify>>) -> bool {
        match self {
            Self::Decoded(tx) => tx.send(shape).is_ok(),
            Self::Window(tx) => tx
                .send(shape.map(|shape| WindowCursor { shape, ready }))
                .is_ok(),
        }
    }
}

impl CursorTarget {
    /// None means the host owns the pointer. Hidden means an explicit hide.
    /// Consume each watch value by cloning it before dispatching to the UI.
    pub fn free_absolute() -> (Self, watch::Receiver<Option<CursorShape>>) {
        let (tx, rx) = watch::channel(None);
        (Self::new(Delivery::Decoded(tx)), rx)
    }

    /// Only for a free-absolute native window. Dropping the receiver restores
    /// video composition, including when native resource creation fails.
    pub fn free_absolute_window() -> (Self, watch::Receiver<Option<WindowCursor>>) {
        let (tx, rx) = watch::channel(None);
        (Self::new(Delivery::Window(tx)), rx)
    }

    fn new(tx: Delivery) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                epoch: 0,
                tx,
                revoke: None,
            })),
        }
    }

    pub(crate) fn available(&self) -> bool {
        !self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tx
            .is_closed()
    }

    pub(crate) fn bind(&self, negotiated: bool) -> Option<Arc<CursorRoute>> {
        let mut current = self.state.lock().unwrap_or_else(|e| e.into_inner());
        // Dropping this sender also wakes a parked reader with no new shapes.
        current.revoke = None;
        current.epoch = current.epoch.wrapping_add(1);
        current.tx.clear();
        (negotiated && !current.tx.is_closed()).then(|| {
            let (revoke, revoked) = oneshot::channel();
            current.revoke = Some(revoke);
            Arc::new(CursorRoute {
                state: self.state.clone(),
                epoch: current.epoch,
                revoked: Mutex::new(Some(revoked)),
            })
        })
    }

    pub(crate) fn clear(&self) {
        self.bind(false);
    }
}

impl Drop for CursorTarget {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Exactly one ordered stream and one LRU per accepted connection. Ignore
/// detached readers from a migrated connection, including their cleanup.
pub(crate) struct CursorRoute {
    state: Arc<Mutex<State>>,
    epoch: u64,
    revoked: Mutex<Option<oneshot::Receiver<()>>>,
}

impl CursorRoute {
    fn publish(&self, value: Option<CursorShape>) -> bool {
        self.publish_with_receipt(value, None)
    }

    fn publish_with_receipt(&self, value: Option<CursorShape>, ready: Option<Arc<Notify>>) -> bool {
        let current = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.epoch == current.epoch && current.tx.send(value, ready)
    }

    pub(crate) async fn receive(&self, mut stream: RecvStream, conn: Connection) {
        let Some(mut revoked) = self
            .revoked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        else {
            let _ = stream.stop(1u32.into());
            return;
        };
        let tx = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tx
            .clone();
        let read = async {
            let mut cache = CursorShapeCache::default();
            let mut confirmed = false;
            while let Ok(packet) = read_cursor_packet(&mut stream).await {
                let Ok(shape) = cache.decode(&packet) else {
                    break;
                };
                let visible = shape != CursorShape::Hidden;
                let ready = (!confirmed && visible && matches!(&tx, Delivery::Window(_)))
                    .then(|| Arc::new(Notify::new()));
                if !self.publish_with_receipt(Some(shape), ready.clone()) {
                    break;
                }
                if !confirmed && visible {
                    let mut receipt = [crate::cursor::MAGIC_CURSOR_STREAM; 5];
                    receipt[1..].copy_from_slice(&packet[1..5]);
                    let acknowledge = async {
                        if let Some(ready) = ready {
                            ready.notified().await;
                        }
                        let mut send = conn.open_uni().await.ok()?;
                        send.write_all(&receipt).await.ok()?;
                        send.finish().ok()
                    };
                    if !matches!(
                        timeout(Duration::from_secs(2), acknowledge).await,
                        Ok(Some(()))
                    ) {
                        break;
                    }
                    confirmed = true;
                }
            }
        };
        tokio::select! {
            biased;
            _ = &mut revoked => {},
            _ = tx.closed() => {},
            _ = read => {},
        }
        self.publish(None);
        // A malformed or abandoned extension only tears down this stream.
        let _ = stream.stop(1u32.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn native_receipt_waits_for_the_matching_window_update() {
        let (target, rx) = CursorTarget::free_absolute_window();
        let first = target.bind(true).unwrap();
        let old = Arc::new(Notify::new());
        assert!(first.publish_with_receipt(Some(CursorShape::Standard(2)), Some(old.clone())));
        let stale = rx.borrow().clone().unwrap();
        let second = target.bind(true).unwrap();
        assert!(rx.borrow().is_none());
        let current = Arc::new(Notify::new());
        assert!(second.publish_with_receipt(Some(CursorShape::Standard(1)), Some(current.clone())));
        stale.prepared();
        timeout(Duration::from_secs(1), old.notified())
            .await
            .unwrap();
        assert!(timeout(Duration::from_millis(5), current.notified())
            .await
            .is_err());
        rx.borrow().clone().unwrap().prepared();
        timeout(Duration::from_secs(1), current.notified())
            .await
            .unwrap();
        drop(rx);
        assert!(!target.available());
    }

    #[tokio::test]
    async fn withdrawal_wakes_idle_reader_without_dropping_the_window() {
        let (target, _rx) = CursorTarget::free_absolute();
        let first = target.bind(true).unwrap();
        let revoked = first.revoked.lock().unwrap().take().unwrap();
        target.clear();
        assert!(revoked.await.is_err());
        assert!(target.available());
    }

    #[test]
    fn no_unsolicited_or_stale_cursor_on_downgrade_or_migration() {
        let (target, rx) = CursorTarget::free_absolute();
        assert!(target.bind(false).is_none());
        let first = target.bind(true).unwrap();
        assert!(first.publish(Some(CursorShape::Standard(2))));
        assert_eq!(*rx.borrow(), Some(CursorShape::Standard(2)));
        let next = target.bind(true).unwrap();
        assert_eq!(*rx.borrow(), None);
        assert!(next.publish(Some(CursorShape::Hidden)));
        assert!(!first.publish(None));
        assert!(!first.publish(Some(CursorShape::Standard(4))));
        assert_eq!(*rx.borrow(), Some(CursorShape::Hidden));
        assert!(target.bind(false).is_none());
        assert_eq!(*rx.borrow(), None);
        assert!(!next.publish(Some(CursorShape::Standard(4))));
        drop(rx);
        assert!(!target.available());
        assert!(target.bind(true).is_none());
    }
}

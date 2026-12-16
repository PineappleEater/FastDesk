//! The capture thread publishes snapshots only. Encoding, compression and
//! QUIC backpressure live on a dedicated task, independent of the video queue.
use crate::cursor::{CursorEncoder, CursorShape, MAGIC_CURSOR_STREAM};
use iroh::endpoint::Connection;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use tokio::{
    sync::{oneshot, watch},
    task::JoinHandle,
    time::timeout,
};

#[derive(Default)]
pub(crate) struct CursorPublisher {
    ready: AtomicU64,
    confirmed: AtomicU64,
    link: Mutex<Option<Link>>,
}

struct Link {
    epoch: u64,
    connection: usize,
    receipt: Option<oneshot::Sender<u32>>,
    tx: watch::Sender<Option<CursorShape>>,
    task: JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl CursorPublisher {
    pub(crate) fn epoch(&self) -> u64 {
        self.ready.load(Ordering::Acquire)
    }

    pub(crate) fn confirmed(&self) -> bool {
        let epoch = self.epoch();
        epoch != 0 && epoch == self.confirmed.load(Ordering::Acquire)
    }

    pub(crate) fn acknowledge(&self, connection: usize, seq: u32) {
        let mut slot = self.link.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(link) = slot.as_mut().filter(|l| l.connection == connection) {
            if let Some(tx) = link.receipt.take() {
                let _ = tx.send(seq);
            }
        }
    }

    pub(crate) fn disable(&self) {
        let mut link = self.link.lock().unwrap_or_else(|e| e.into_inner());
        self.ready.store(0, Ordering::Release);
        *link = None;
    }

    pub(crate) fn submit(&self, shape: CursorShape) -> bool {
        if self.epoch() == 0 || shape.validate().is_err() {
            return false;
        }
        let guard = self.link.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .as_ref()
            .is_some_and(|link| link.epoch == self.epoch() && link.tx.send(Some(shape)).is_ok())
    }

    pub(crate) fn enable(self: &Arc<Self>, conn: Connection, epoch: u64) {
        let mut slot = self.link.lock().unwrap_or_else(|e| e.into_inner());
        self.ready.store(0, Ordering::Release);
        let (receipt, mut ack) = oneshot::channel();
        let connection = conn.stable_id();
        let (tx, mut updates) = watch::channel(None);
        let weak = Arc::downgrade(self);
        let task = tokio::spawn(async move {
            const LIMIT: Duration = Duration::from_secs(2);
            let Ok(Ok(mut stream)) = timeout(LIMIT, conn.open_uni()).await else {
                return;
            };
            let _ = stream.set_priority(7);
            if !matches!(
                timeout(LIMIT, stream.write_all(&[MAGIC_CURSOR_STREAM])).await,
                Ok(Ok(()))
            ) {
                return;
            }
            {
                let Some(publisher) = weak.upgrade() else {
                    return;
                };
                let link = publisher.link.lock().unwrap_or_else(|e| e.into_inner());
                if link.as_ref().map(|l| l.epoch) != Some(epoch) {
                    return;
                }
                publisher.ready.store(epoch, Ordering::Release);
            }
            let mut encoder = CursorEncoder::default();
            let mut confirmed = false;
            let stopped = stream.stopped();
            tokio::pin!(stopped);
            loop {
                tokio::select! {
                    biased;
                    _ = &mut stopped => break,
                    changed = updates.changed() => if changed.is_err() { break },
                }
                // Coalesce before encoding. Never skip an encoded definition
                // that a subsequent cache reference depends on.
                let Some(shape) = updates.borrow_and_update().clone() else {
                    continue;
                };
                let Ok(packet) = encoder.encode(&shape) else {
                    break;
                };
                if let Some(bytes) = packet {
                    if !matches!(timeout(LIMIT, stream.write_all(&bytes)).await, Ok(Ok(()))) {
                        break;
                    }
                    // Never suppress the embedded pointer merely because a
                    // snapshot is queued. The first visible one must reach
                    // the decoder on this very connection.
                    if !confirmed && shape != CursorShape::Hidden {
                        let seq = u32::from_be_bytes(bytes[1..5].try_into().unwrap());
                        tokio::select! {
                            _ = &mut stopped => break,
                            reply = timeout(LIMIT, &mut ack) => {
                                if !matches!(reply, Ok(Ok(n)) if n == seq) { break; }
                            },
                        }
                        let Some(publisher) = weak.upgrade() else {
                            break;
                        };
                        let link = publisher.link.lock().unwrap_or_else(|e| e.into_inner());
                        if link.as_ref().map(|l| l.epoch) != Some(epoch) {
                            break;
                        }
                        publisher.confirmed.store(epoch, Ordering::Release);
                        confirmed = true;
                    }
                }
            }
            if let Some(publisher) = weak.upgrade() {
                let _ =
                    publisher
                        .ready
                        .compare_exchange(epoch, 0, Ordering::AcqRel, Ordering::Relaxed);
            }
            let _ = stream.reset(1u32.into());
        });
        *slot = Some(Link {
            epoch,
            connection,
            receipt: Some(receipt),
            tx,
            task,
        });
    }
}

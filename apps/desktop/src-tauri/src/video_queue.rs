use std::future::poll_fn;
use std::sync::{Arc, Mutex, Weak};

use tokio::sync::mpsc::Receiver;

pub(crate) struct VideoQueue<T>(Arc<Mutex<Receiver<T>>>);

pub(crate) struct VideoQueueDepth<T>(Weak<Mutex<Receiver<T>>>);

impl<T> VideoQueue<T> {
    pub(crate) fn new(receiver: Receiver<T>) -> (Self, VideoQueueDepth<T>) {
        let receiver = Arc::new(Mutex::new(receiver));
        let depth = VideoQueueDepth(Arc::downgrade(&receiver));
        (Self(receiver), depth)
    }

    pub(crate) async fn recv(&mut self) -> Option<T> {
        // Keep the lock inside one poll, so telemetry can sample while the pump
        // awaits a frame or submits a frame to the native decoder.
        poll_fn(|cx| {
            self.0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .poll_recv(cx)
        })
        .await
    }
}

impl<T> VideoQueueDepth<T> {
    /// Complete frames waiting for submission to the native decoder.
    pub(crate) fn sample(&self) -> Option<usize> {
        let receiver = self.0.upgrade()?;
        let receiver = receiver.try_lock().ok()?;
        Some(receiver.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn measures_frames_arriving_while_decoder_submission_is_paused() {
        let (sender, receiver) = tokio::sync::mpsc::channel(8);
        let (mut queue, depth) = VideoQueue::new(receiver);
        assert_eq!(depth.sample(), Some(0));

        sender.send(0).await.unwrap();
        assert_eq!(queue.recv().await, Some(0));
        // Pause the consumer after taking the frame it would submit. The
        // observer must see arrivals even when the consumer does not poll.
        for frame in 1..=5 {
            sender.send(frame).await.unwrap();
        }
        assert_eq!(depth.sample(), Some(5));

        for frame in 1..=5 {
            assert_eq!(queue.recv().await, Some(frame));
            assert_eq!(depth.sample(), Some(5 - frame));
        }

        drop(queue);
        assert_eq!(depth.sample(), None);
        assert!(sender.is_closed());
    }
}

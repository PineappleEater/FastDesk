use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::{Arc, Mutex, Weak};

use tokio::sync::mpsc::Receiver;

struct Frames<T> {
    incoming: Receiver<T>,
    startup: VecDeque<T>,
}

/// Wait for the first keyframe, for at most `limit`. Frames before it cannot be decoded and are dropped.
pub(crate) async fn first_keyframe<T>(
    receiver: &mut Receiver<T>,
    keyframe: impl Fn(&T) -> bool,
    limit: std::time::Duration,
) -> Option<T> {
    tokio::time::timeout(limit, async {
        while let Some(frame) = receiver.recv().await {
            if keyframe(&frame) {
                return Some(frame);
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
}

pub(crate) struct VideoQueue<T>(Arc<Mutex<Frames<T>>>);

pub(crate) struct VideoQueueDepth<T>(Weak<Mutex<Frames<T>>>);

impl<T> VideoQueue<T> {
    pub(crate) fn new(receiver: Receiver<T>) -> (Self, VideoQueueDepth<T>) {
        let receiver = Arc::new(Mutex::new(Frames {
            incoming: receiver,
            startup: VecDeque::new(),
        }));
        let depth = VideoQueueDepth(Arc::downgrade(&receiver));
        (Self(receiver), depth)
    }

    /// The host can start sending before the window and decoder exist. Skip
    /// complete obsolete GOPs, but never drop a reference inside the last GOP.
    pub(crate) fn prime(&mut self, seed: Option<T>, keyframe: impl Fn(&T) -> bool) {
        let mut frames = self.0.lock().unwrap_or_else(|e| e.into_inner());
        frames.startup.extend(seed);
        // Bound the drain even if the sender is producing continuously.
        for _ in 0..frames.incoming.len() {
            let Ok(frame) = frames.incoming.try_recv() else {
                break;
            };
            if keyframe(&frame) {
                frames.startup.clear();
            }
            frames.startup.push_back(frame);
        }
    }

    pub(crate) async fn recv(&mut self) -> Option<T> {
        // Keep the lock inside one poll, so telemetry can sample while the pump
        // awaits a frame or submits a frame to the native decoder.
        poll_fn(|cx| {
            let mut frames = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(frame) = frames.startup.pop_front() {
                return std::task::Poll::Ready(Some(frame));
            }
            frames.incoming.poll_recv(cx)
        })
        .await
    }
}

impl<T> VideoQueueDepth<T> {
    /// Complete frames waiting for submission to the native decoder.
    pub(crate) fn sample(&self) -> Option<usize> {
        let receiver = self.0.upgrade()?;
        let receiver = receiver.try_lock().ok()?;
        Some(receiver.incoming.len() + receiver.startup.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn first_keyframe_skips_undecodable_frames_and_gives_up_in_time() {
        let limit = std::time::Duration::from_millis(50);
        let (sender, mut receiver) = tokio::sync::mpsc::channel(8);
        for frame in [1, 2, 10, 3] {
            sender.send(frame).await.unwrap();
        }
        let key = |f: &i32| *f >= 10;
        assert_eq!(first_keyframe(&mut receiver, key, limit).await, Some(10));
        // Later frames stay queued for the decoder.
        assert_eq!(receiver.try_recv(), Ok(3));
        // A silent host must not block the window for ever, nor must a closed connection.
        assert_eq!(first_keyframe(&mut receiver, key, limit).await, None);
        drop(sender);
        assert_eq!(first_keyframe(&mut receiver, key, limit).await, None);
    }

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

    #[tokio::test]
    async fn cold_decoder_starts_on_latest_complete_keyframe() {
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        let (mut queue, depth) = VideoQueue::new(rx);
        for frame in 1..=10 {
            tx.try_send(frame).unwrap();
        }
        queue.prime(Some(0), |frame| matches!(frame, 4 | 8));
        assert_eq!(depth.sample(), Some(3));
        tx.try_send(11).unwrap();
        drop(tx);
        for expected in 8..=11 {
            assert_eq!(queue.recv().await, Some(expected));
        }
        assert_eq!(queue.recv().await, None);
    }

    #[tokio::test]
    async fn retains_seed_and_dependents_when_no_new_keyframe_exists() {
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        let (mut queue, _) = VideoQueue::new(rx);
        tx.try_send(2).unwrap();
        tx.try_send(3).unwrap();
        queue.prime(Some(1), |_| false);
        for expected in 1..=3 {
            assert_eq!(queue.recv().await, Some(expected));
        }
    }
}

//! Where the mouse of the computer is. It is part of the picture. This device needs its position to
//! move an enlarged picture along with it.

use crate::touch::MoonlightInputEvent;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

struct Cursor {
    /// Fractions of the desktop.
    at: (f64, f64),
    /// The computer says where the mouse is while asked to. Only it knows what became of the motion.
    watched: bool,
    count: u64,
}

impl Cursor {
    const fn new() -> Self {
        Self { at: (0.5, 0.5), watched: false, count: 0 }
    }

    fn sent(&mut self, events: &[MoonlightInputEvent], desktop: (u32, u32)) {
        let (w, h) = (f64::from(desktop.0.max(1)), f64::from(desktop.1.max(1)));
        for event in events {
            let to = match *event {
                MoonlightInputEvent::MouseMoveAbs { x, y, ref_w, ref_h } => {
                    (f64::from(x) / f64::from(ref_w.max(1)), f64::from(y) / f64::from(ref_h.max(1)))
                }
                // Without reports this is the best guess. With them it would only fight.
                MoonlightInputEvent::MouseMoveRel { dx, dy } if !self.watched => {
                    (self.at.0 + f64::from(dx) / w, self.at.1 + f64::from(dy) / h)
                }
                _ => continue,
            };
            self.at = (to.0.clamp(0.0, 1.0), to.1.clamp(0.0, 1.0));
        }
    }
}

static CURSOR: Mutex<Cursor> = Mutex::new(Cursor::new());
static CHANGED: Condvar = Condvar::new();

fn shared() -> MutexGuard<'static, Cursor> {
    CURSOR.lock().unwrap_or_else(|e| e.into_inner())
}

fn change(action: impl FnOnce(&mut Cursor)) {
    let mut cursor = shared();
    let before = cursor.at;
    action(&mut cursor);
    if cursor.at != before {
        cursor.count += 1;
        CHANGED.notify_all();
    }
}

/// A new connection. The place stays until the computer reports it.
pub fn begin() {
    change(|cursor| cursor.watched = false);
}

pub fn watch(enabled: bool) {
    change(|cursor| cursor.watched = enabled);
}

pub fn is_watched() -> bool {
    shared().watched
}

pub fn reported(at: (f64, f64)) {
    change(|cursor| cursor.at = at);
}

/// These events are on their way. `desktop` is its size in pixels.
pub fn sent(events: &[MoonlightInputEvent], desktop: (u32, u32)) {
    change(|cursor| cursor.sent(events, desktop));
}

/// Fractions of the desktop, and a number that rises with every change.
pub fn place() -> ((f64, f64), u64) {
    let cursor = shared();
    (cursor.at, cursor.count)
}

/// Returns after the next change since `seen`, or after `patience`.
pub fn wait(seen: u64, patience: Duration) -> u64 {
    let end = Instant::now() + patience;
    let mut cursor = shared();
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if cursor.count != seen || left.is_zero() {
            return cursor.count;
        }
        cursor = CHANGED.wait_timeout(cursor, left).unwrap_or_else(|e| e.into_inner()).0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MoonlightInputEvent::{MouseMoveAbs, MouseMoveRel};

    #[test]
    fn a_guess_counts_until_the_computer_reports() {
        let mut cursor = Cursor::new();
        cursor.sent(&[MouseMoveRel { dx: 100, dy: -50 }], (2000, 1000));
        assert_eq!(cursor.at, (0.55, 0.45));
        cursor.watched = true;
        cursor.sent(&[MouseMoveRel { dx: 100, dy: -50 }], (2000, 1000));
        assert_eq!(cursor.at, (0.55, 0.45));
        // A tap on the picture puts it there in any case.
        cursor.sent(&[MouseMoveAbs { x: 200, y: 900, ref_w: 2000, ref_h: 1000 }], (2000, 1000));
        assert_eq!(cursor.at, (0.1, 0.9));
        cursor.watched = false;
        cursor.sent(&[MouseMoveRel { dx: -900, dy: 900 }], (2000, 1000));
        assert_eq!(cursor.at, (0.0, 1.0));
    }
}

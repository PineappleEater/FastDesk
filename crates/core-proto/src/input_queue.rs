use crate::control::CoreInputEvent;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const DEFAULT_MAX_JOURNAL_ENTRIES: usize = 512;
const DEFAULT_JOURNAL_TTL: Duration = Duration::from_secs(10);

/// Client-side unacknowledged discrete input journal for zero-drop recovery across
/// QUIC stream resets and hot path switches.
#[derive(Debug)]
pub struct ClientInputJournal {
    next_seq: u64,
    unacked: VecDeque<(u64, Instant, CoreInputEvent)>,
    max_entries: usize,
    ttl: Duration,
}

impl Default for ClientInputJournal {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_JOURNAL_ENTRIES, DEFAULT_JOURNAL_TTL)
    }
}

impl ClientInputJournal {
    pub fn new(max_entries: usize, ttl: Duration) -> Self {
        Self {
            next_seq: 1,
            unacked: VecDeque::with_capacity(max_entries.min(512)),
            max_entries: max_entries.max(16),
            ttl,
        }
    }

    pub fn unacked_len(&self) -> usize {
        self.unacked.len()
    }

    fn prune_expired(&mut self, now: Instant) {
        while let Some((_, ts, _)) = self.unacked.front() {
            if now.duration_since(*ts) > self.ttl {
                self.unacked.pop_front();
            } else {
                break;
            }
        }
    }

    /// Assign monotonic sequence numbers to discrete events in `events` while coalescing
    /// stale mouse motion, and retain discrete events in the unacked replay ring buffer.
    pub fn record_batch(&mut self, events: &[CoreInputEvent]) -> Vec<(Option<u64>, CoreInputEvent)> {
        let now = Instant::now();
        self.prune_expired(now);

        let coalesced = coalesce_input_slice(events);
        let mut out = Vec::with_capacity(coalesced.len());
        for ev in coalesced {
            if ev.is_discrete() {
                let seq = self.next_seq;
                self.next_seq = self.next_seq.saturating_add(1);
                if self.unacked.len() >= self.max_entries {
                    self.unacked.pop_front();
                }
                self.unacked.push_back((seq, now, ev));
                out.push((Some(seq), ev));
            } else {
                out.push((None, ev));
            }
        }
        out
    }

    /// Discard all journaled entries with sequence `<= last_seq`.
    pub fn ack(&mut self, last_seq: u64) {
        while let Some(&(seq, _, _)) = self.unacked.front() {
            if seq <= last_seq {
                self.unacked.pop_front();
            } else {
                break;
            }
        }
    }

    /// Return all non-expired unacked discrete events in strict FIFO order for replay.
    pub fn pending_replay(&mut self) -> Vec<(u64, CoreInputEvent)> {
        self.prune_expired(Instant::now());
        self.unacked
            .iter()
            .map(|(seq, _, ev)| (*seq, *ev))
            .collect()
    }
}

/// Coalesce consecutive or redundant mouse moves in a client batch without ever dropping,
/// reordering, or coalescing discrete key/button/combo events.
pub fn coalesce_input_slice(events: &[CoreInputEvent]) -> Vec<CoreInputEvent> {
    let mut out: Vec<CoreInputEvent> = Vec::with_capacity(events.len());
    for &ev in events {
        match (out.last_mut(), ev) {
            (
                Some(CoreInputEvent::MouseMoveAbs { x, y, ref_w, ref_h }),
                CoreInputEvent::MouseMoveAbs {
                    x: nx,
                    y: ny,
                    ref_w: nrw,
                    ref_h: nrh,
                },
            ) => {
                *x = nx;
                *y = ny;
                *ref_w = nrw;
                *ref_h = nrh;
            }
            (
                Some(CoreInputEvent::MouseMoveRel { dx, dy }),
                CoreInputEvent::MouseMoveRel { dx: ndx, dy: ndy },
            ) => {
                *dx = dx.saturating_add(ndx);
                *dy = dy.saturating_add(ndy);
            }
            _ => out.push(ev),
        }
    }
    out
}

/// Server-side deduplicator for sequenced input events across connection hot-switches or retries.
#[derive(Debug, Default)]
pub struct HostInputDeduper {
    last_applied_seq: u64,
}

impl HostInputDeduper {
    pub fn accept(&mut self, seq: Option<u64>) -> bool {
        match seq {
            None => true,
            Some(s) => {
                if s <= self.last_applied_seq {
                    false
                } else {
                    self.last_applied_seq = s;
                    true
                }
            }
        }
    }

    pub fn last_seq(&self) -> u64 {
        self.last_applied_seq
    }
}

/// Collapse queued consecutive mouse motion events ahead of/between keystrokes on the host
/// without ever dropping or reordering discrete key/button events.
pub fn coalesce_host_queue<T, FGet, FPut>(
    queue: &mut VecDeque<T>,
    get_ev: FGet,
    mut put_ev: FPut,
) where
    FGet: Fn(&T) -> CoreInputEvent,
    FPut: FnMut(&mut T, CoreInputEvent),
{
    if queue.len() < 2 {
        return;
    }
    let drained: Vec<T> = queue.drain(..).collect();
    for item in drained {
        let ev = get_ev(&item);
        if let Some(prev) = queue.back_mut() {
            let pev = get_ev(prev);
            match (pev, ev) {
                (
                    CoreInputEvent::MouseMoveAbs { .. },
                    CoreInputEvent::MouseMoveAbs { x, y, ref_w, ref_h },
                ) => {
                    put_ev(
                        prev,
                        CoreInputEvent::MouseMoveAbs { x, y, ref_w, ref_h },
                    );
                    continue;
                }
                (
                    CoreInputEvent::MouseMoveRel { dx, dy },
                    CoreInputEvent::MouseMoveRel { dx: ndx, dy: ndy },
                ) => {
                    put_ev(
                        prev,
                        CoreInputEvent::MouseMoveRel {
                            dx: dx.saturating_add(ndx),
                            dy: dy.saturating_add(ndy),
                        },
                    );
                    continue;
                }
                _ => {}
            }
        }
        queue.push_back(item);
    }
}

/// Adaptive key-burst pacer on the host input thread:
/// - **0 ms added latency** when typing smoothly (`queued_ahead == 0` and spacing >= 8 ms)
/// - Ensures minimum hold dwell (4 ms) and inter-key separation (3–5 ms) when a network
///   stutter releases a rapid burst of digits all at once, preventing Win32/IME/game drops.
#[derive(Debug, Default)]
pub struct HostInputPacer {
    last_key_time: Option<Instant>,
    last_key_vk: u16,
    last_key_down: bool,
}

impl HostInputPacer {
    pub fn delay_before_event(
        &self,
        ev: &CoreInputEvent,
        queued_ahead: usize,
        now: Instant,
    ) -> Duration {
        let CoreInputEvent::Key { vk, down, .. } = *ev else {
            return Duration::ZERO;
        };
        let Some(prev_at) = self.last_key_time else {
            return Duration::ZERO;
        };
        let elapsed = now.saturating_duration_since(prev_at);
        if queued_ahead == 0 && elapsed >= Duration::from_millis(8) {
            return Duration::ZERO;
        }
        let min_gap = if vk == self.last_key_vk {
            if self.last_key_down && !down {
                Duration::from_millis(4)
            } else if !self.last_key_down && down {
                Duration::from_millis(5)
            } else {
                Duration::from_millis(2)
            }
        } else {
            Duration::from_millis(3)
        };
        min_gap.saturating_sub(elapsed)
    }

    pub fn record_injected(&mut self, ev: &CoreInputEvent, now: Instant) {
        if let CoreInputEvent::Key { vk, down, .. } = *ev {
            self.last_key_time = Some(now);
            self.last_key_vk = vk;
            self.last_key_down = down;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_digit_burst_interleaved_with_mouse_preserves_all_digits_in_order() {
        let mut raw = Vec::new();
        for d in 0u16..10 {
            let vk = 0x30 + ((d + 1) % 10);
            raw.push(CoreInputEvent::MouseMoveAbs {
                x: (100 + d * 2) as i16,
                y: 200,
                ref_w: 1920,
                ref_h: 1080,
            });
            raw.push(CoreInputEvent::MouseMoveAbs {
                x: (101 + d * 2) as i16,
                y: 202,
                ref_w: 1920,
                ref_h: 1080,
            });
            raw.push(CoreInputEvent::Key {
                vk,
                scancode: 0,
                down: true,
                mods: 0,
            });
            raw.push(CoreInputEvent::Key {
                vk,
                scancode: 0,
                down: false,
                mods: 0,
            });
        }

        let mut journal = ClientInputJournal::default();
        let batched = journal.record_batch(&raw);
        let keys: Vec<u16> = batched
            .iter()
            .filter_map(|(_, e)| match e {
                CoreInputEvent::Key { vk, .. } => Some(*vk),
                _ => None,
            })
            .collect();
        assert_eq!(keys.len(), 20);
        assert_eq!(journal.unacked_len(), 20);

        // Consecutive MouseMoveAbs pairs were coalesced down to 10 (from 20) without dropping any key!
        let moves = batched
            .iter()
            .filter(|(_, e)| matches!(e, CoreInputEvent::MouseMoveAbs { .. }))
            .count();
        assert_eq!(moves, 10);
    }

    #[test]
    fn replay_and_host_deduper_prevent_drops_and_duplicates() {
        let mut journal = ClientInputJournal::default();
        let mut deduper = HostInputDeduper::default();

        let mut events = Vec::new();
        for vk in 0x31u16..=0x39u16 {
            events.push(CoreInputEvent::Key {
                vk,
                scancode: 0,
                down: true,
                mods: 0,
            });
            events.push(CoreInputEvent::Key {
                vk,
                scancode: 0,
                down: false,
                mods: 0,
            });
        }
        events.push(CoreInputEvent::Key {
            vk: 0x30,
            scancode: 0,
            down: true,
            mods: 0,
        });
        events.push(CoreInputEvent::Key {
            vk: 0x30,
            scancode: 0,
            down: false,
            mods: 0,
        });

        let sent = journal.record_batch(&events);
        let mut applied = Vec::new();

        // Simulate only first 12 events arriving before stutter/hot-switch
        for (seq, ev) in sent.iter().take(12) {
            if deduper.accept(*seq) {
                applied.push(*ev);
            }
        }
        // Host only acked up to seq 8 before connection switched
        journal.ack(8);

        // Replay unacked (9..=20) on new connection; host deduper skips 9..=12 and applies 13..=20
        for (seq, ev) in journal.pending_replay() {
            if deduper.accept(Some(seq)) {
                applied.push(ev);
            }
        }

        assert_eq!(applied, events, "exact 20/20 key events with zero drops and zero dups");
        journal.ack(deduper.last_seq());
        assert_eq!(journal.unacked_len(), 0);
    }

    #[test]
    fn host_pacer_is_zero_ms_when_smooth_and_paces_stutter_burst() {
        let mut pacer = HostInputPacer::default();
        let t0 = Instant::now();
        let k1_down = CoreInputEvent::Key {
            vk: 0x31,
            scancode: 0,
            down: true,
            mods: 0,
        };
        let k1_up = CoreInputEvent::Key {
            vk: 0x31,
            scancode: 0,
            down: false,
            mods: 0,
        };
        let k2_down = CoreInputEvent::Key {
            vk: 0x32,
            scancode: 0,
            down: true,
            mods: 0,
        };

        assert_eq!(pacer.delay_before_event(&k1_down, 0, t0), Duration::ZERO);
        pacer.record_injected(&k1_down, t0);

        // Smooth typing (15ms later, nothing queued): 0ms delay
        assert_eq!(
            pacer.delay_before_event(&k1_up, 0, t0 + Duration::from_millis(15)),
            Duration::ZERO
        );

        // Stutter burst (0ms later, 4ms dwell needed before keyUp)
        assert_eq!(
            pacer.delay_before_event(&k1_up, 3, t0 + Duration::from_millis(1)),
            Duration::from_millis(3)
        );
        pacer.record_injected(&k1_up, t0 + Duration::from_millis(4));

        // Repeat same key down right after up -> 5ms separation
        assert_eq!(
            pacer.delay_before_event(&k1_down, 2, t0 + Duration::from_millis(4)),
            Duration::from_millis(5)
        );
        // Distinct key right after up -> 3ms separation
        assert_eq!(
            pacer.delay_before_event(&k2_down, 2, t0 + Duration::from_millis(4)),
            Duration::from_millis(3)
        );
    }

    #[test]
    fn coalesce_host_queue_collapses_adjacent_mouse_moves_without_reordering_keys() {
        let mut q = VecDeque::new();
        q.push_back(CoreInputEvent::MouseMoveAbs { x: 1, y: 1, ref_w: 100, ref_h: 100 });
        q.push_back(CoreInputEvent::MouseMoveAbs { x: 50, y: 50, ref_w: 100, ref_h: 100 });
        q.push_back(CoreInputEvent::Key { vk: 0x31, scancode: 0, down: true, mods: 0 });
        q.push_back(CoreInputEvent::MouseMoveRel { dx: 3, dy: -2 });
        q.push_back(CoreInputEvent::MouseMoveRel { dx: 4, dy: 5 });
        q.push_back(CoreInputEvent::Key { vk: 0x31, scancode: 0, down: false, mods: 0 });

        coalesce_host_queue(&mut q, |x| *x, |dst, ev| *dst = ev);
        assert_eq!(q.len(), 4);
        assert_eq!(q[0], CoreInputEvent::MouseMoveAbs { x: 50, y: 50, ref_w: 100, ref_h: 100 });
        assert_eq!(q[1], CoreInputEvent::Key { vk: 0x31, scancode: 0, down: true, mods: 0 });
        assert_eq!(q[2], CoreInputEvent::MouseMoveRel { dx: 7, dy: 3 });
        assert_eq!(q[3], CoreInputEvent::Key { vk: 0x31, scancode: 0, down: false, mods: 0 });
    }
}

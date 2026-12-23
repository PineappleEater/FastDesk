use std::collections::VecDeque;
use std::time::{Duration, Instant};

// The mobile Core client probes every two seconds.
const TTL: Duration = Duration::from_secs(6);

#[derive(Default)]
pub(super) struct NetworkStats {
    path: Option<(String, u32, Instant)>,
    ping: Option<(u32, Instant)>,
    pending: VecDeque<(u64, Instant)>,
}

#[derive(Default)]
pub(super) struct Readings<'a> {
    pub mode: &'a str,
    pub path_ms: Option<u32>,
    pub ping_ms: Option<u32>,
}

impl Readings<'_> {
    pub fn primary(&self) -> (u32, &'static str) {
        match (self.path_ms, self.ping_ms) {
            (Some(ms), _) => (ms, "quic"),
            (_, Some(ms)) => (ms, "ping"),
            _ => (0, "none"),
        }
    }
}

impl NetworkStats {
    pub fn observe(&mut self, mode: String, ms: u32, now: Instant) {
        if self
            .path
            .as_ref()
            .is_some_and(|(old, _, at)| old != &mode || now.duration_since(*at) >= TTL)
        {
            self.ping = None;
            self.pending.clear();
        }
        self.path = Some((mode, ms, now));
    }

    pub fn probe(&mut self, seq: u64, mode: String, ms: u32, now: Instant) {
        self.observe(mode, ms, now);
        if self.pending.len() == 3 {
            self.pending.pop_front();
        }
        self.pending.push_back((seq, now));
    }

    // A Pong carries a wall-clock timestamp supplied by the peer. Only correlate by
    // sequence and measure time locally, including time spent on the control queue.
    pub fn pong(&mut self, seq: u64, now: Instant) {
        let Some(i) = self.pending.iter().position(|(s, _)| *s == seq) else {
            return;
        };
        let (_, sent) = self.pending[i];
        self.pending.drain(..=i);
        let elapsed = now.duration_since(sent);
        if elapsed < TTL {
            self.ping = Some((elapsed.as_millis().max(1) as u32, now));
        }
    }

    pub fn felt_rtt(&self, path_ms: u32, now: Instant) -> Option<u32> {
        let ping = self.ping.filter(|(_, at)| now.duration_since(*at) < Duration::from_secs(2));
        let late = self.pending.front().map(|(_, at)| now.duration_since(*at).as_millis() as u32);
        [(path_ms > 0).then_some(path_ms), ping.map(|(ms, _)| ms), late.filter(|ms| *ms >= 1_100)]
            .into_iter()
            .flatten()
            .max()
    }

    pub fn readings(&self, now: Instant) -> Readings<'_> {
        let (mode, path_ms) = match &self.path {
            Some((mode, ms, at)) if now.duration_since(*at) < TTL => {
                (mode.as_str(), (*ms > 0).then_some(*ms))
            }
            _ => ("", None),
        };
        let ping_ms = self
            .ping
            .filter(|(_, at)| now.duration_since(*at) < TTL)
            .map(|(ms, _)| ms);
        Readings {
            mode,
            path_ms,
            ping_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_pong_does_not_overwrite_quic_or_a_newer_pong() {
        let mut s = NetworkStats::default();
        let t = Instant::now();
        s.probe(1, "relay".into(), 7, t);
        s.probe(2, "relay".into(), 9, t + Duration::from_secs(2));
        s.pong(2, t + Duration::from_millis(2042));
        s.pong(1, t + Duration::from_millis(2060));
        s.pong(2, t + Duration::from_secs(3));
        let r = s.readings(t + Duration::from_secs(4));
        assert_eq!(r.primary(), (9, "quic"));
        assert_eq!(r.ping_ms, Some(42));
        assert_eq!(
            s.readings(t + Duration::from_secs(8)).primary(),
            (42, "ping")
        );
        assert_eq!(
            s.readings(t + Duration::from_secs(9)).primary(),
            (0, "none")
        );
    }

    #[test]
    fn ping_works_without_a_path_and_cannot_leak_across_modes() {
        let t = Instant::now();
        let mut s = NetworkStats::default();
        s.probe(1, String::new(), 0, t);
        s.pong(99, t);
        assert_eq!(s.readings(t).primary(), (0, "none"));
        s.pong(1, t + Duration::from_millis(50));
        let next = t + Duration::from_secs(2);
        assert_eq!(s.readings(next).primary(), (50, "ping"));
        s.probe(2, String::new(), 0, next);
        s.observe("direct".into(), 0, next);
        s.pong(2, next);
        assert_eq!(s.readings(next).primary(), (0, "none"));
        assert!(s.readings(next + TTL).mode.is_empty());
    }

    #[test]
    fn unacknowledged_probes_are_bounded_and_expire() {
        let mut s = NetworkStats::default();
        let t = Instant::now();
        for i in 0..100 {
            s.probe(i, "direct".into(), 0, t);
        }
        assert_eq!(s.pending.len(), 3);
        s.pong(99, t + TTL);
        assert_eq!(s.readings(t + TTL).ping_ms, None);
    }

    #[test]
    fn felt_rtt_grows_while_an_answer_is_missing() {
        let mut s = NetworkStats::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(s.felt_rtt(0, t), None);
        s.probe(1, "relay".into(), 60, t);
        s.pong(1, at(90));
        assert_eq!(s.felt_rtt(60, at(100)), Some(90));
        s.probe(2, "relay".into(), 60, at(1_000));
        assert_eq!(s.felt_rtt(60, at(2_000)), Some(90));
        assert_eq!(s.felt_rtt(60, at(3_000)), Some(2_000));
    }
}

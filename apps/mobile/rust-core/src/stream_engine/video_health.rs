use std::time::{Duration, Instant};

// Hosts may be idle or reduce their frame rate on a static desktop. Give them
// time to send a picture after each refresh request before reporting a stall.
const QUIET: Duration = Duration::from_secs(5);
const GRACE: Duration = Duration::from_secs(3);
const RETRY: Duration = Duration::from_secs(30);

pub(super) struct VideoHealth {
    started: Instant,
    last_frame: Option<Instant>,
    first_probe: Option<Instant>,
    last_probe: Option<Instant>,
}

impl VideoHealth {
    pub fn new(started: Instant) -> Self {
        Self {
            started,
            last_frame: None,
            first_probe: None,
            last_probe: None,
        }
    }

    pub fn frame(&mut self, now: Instant) {
        self.last_frame = Some(now);
        self.first_probe = None;
        self.last_probe = None;
    }

    pub fn age_ms(&self, now: Instant) -> Option<u64> {
        self.last_frame
            .map(|at| now.duration_since(at).as_millis() as u64)
    }

    pub fn state(&self, now: Instant) -> &'static str {
        match self.first_probe {
            Some(first) if now.duration_since(first) >= GRACE * 2 => "stalled",
            Some(_) => "probing",
            None if self.last_frame.is_some() => "receiving",
            None => "waiting",
        }
    }

    pub fn probe_due(&mut self, now: Instant) -> bool {
        if now.duration_since(self.last_frame.unwrap_or(self.started)) < QUIET {
            return false;
        }
        if let Some(last) = self.last_probe {
            let delay = if self.first_probe == Some(last) {
                GRACE
            } else {
                RETRY
            };
            if now.duration_since(last) < delay {
                return false;
            }
        }
        self.first_probe.get_or_insert(now);
        self.last_probe = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_first_frame_probes_twice_then_backs_off() {
        let start = Instant::now();
        let mut h = VideoHealth::new(start);
        assert_eq!(h.state(start), "waiting");
        assert_eq!(h.age_ms(start), None);
        assert!(!h.probe_due(start + QUIET - Duration::from_millis(1)));
        let first = start + QUIET;
        assert!(h.probe_due(first));
        assert!(!h.probe_due(first));
        assert_eq!(h.state(first), "probing");
        assert!(h.probe_due(first + GRACE));
        assert_eq!(h.state(first + GRACE * 2), "stalled");
        assert!(!h.probe_due(first + GRACE * 2));
        assert!(h.probe_due(first + GRACE + RETRY));
        h.frame(first + GRACE + RETRY);
        assert_eq!(h.state(first + GRACE + RETRY), "receiving");
    }

    #[test]
    fn active_stream_and_static_desktop_response_clear_suspicion() {
        let start = Instant::now();
        let mut h = VideoHealth::new(start);
        h.frame(start);
        h.frame(start + QUIET);
        assert!(!h.probe_due(start + QUIET));
        let now = start + QUIET * 2;
        assert_eq!(h.age_ms(now), Some(5000));
        assert!(h.probe_due(now));
        h.frame(now + Duration::from_millis(500));
        assert_eq!(h.state(now + GRACE), "receiving");
        assert!(!h.probe_due(now + GRACE));
        assert!(h.probe_due(now + GRACE * 2));
        assert_eq!(h.state(now + GRACE * 2), "probing");
    }
}

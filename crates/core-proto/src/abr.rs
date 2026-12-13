//! Adaptive Bitrate & FEC Controller tailored for FastDesk's coding/office + high-refresh workloads.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkSample {
    pub rtt_ms: u32,
    pub loss_ppm: u32,
    pub is_relay: bool,
    /// Complete frames waiting to enter the native decoder, when sampled.
    pub client_queue_frames: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbrDecision {
    pub target_bitrate_kbps: u32,
    pub fec_group_size: u8,
    pub changed: bool,
}

pub struct AdaptiveBitrateController {
    min_kbps: u32,
    max_direct_kbps: u32,
    max_relay_kbps: u32,
    current_kbps: u32,
    fec_group_size: u8,
    baseline_rtt_ms: Option<u32>,
    ema_rtt_ms: Option<f64>,
    was_relay: bool,
    clean_ticks: u32,
    consec_congested: u32,
    consec_queue_backed_up: u32,
    ticks_since_bitrate_change: u32,
}

impl AdaptiveBitrateController {
    pub fn new(configured_cap_kbps: u32, chroma444: bool, initial_is_relay: bool) -> Self {
        let max_direct = if configured_cap_kbps > 0 {
            configured_cap_kbps.clamp(4_000, 250_000)
        } else if chroma444 {
            80_000
        } else {
            50_000
        };
        let max_relay = if configured_cap_kbps > 0 {
            configured_cap_kbps.min(20_000).max(4_000)
        } else {
            16_000
        };
        // Start Direct near steady-state (65% of cap, e.g. 52 Mbps for 4:4:4) so ABR does not
        // spam nvEncReconfigureEncoder every second during startup while keeping bursts safe.
        let initial = if initial_is_relay {
            max_relay
        } else if configured_cap_kbps > 0 {
            max_direct
        } else {
            ((max_direct * 65) / 100).max(32_000)
        };
        Self {
            min_kbps: 4_000,
            max_direct_kbps: max_direct,
            max_relay_kbps: max_relay,
            current_kbps: initial,
            fec_group_size: 4,
            baseline_rtt_ms: None,
            ema_rtt_ms: None,
            was_relay: initial_is_relay,
            clean_ticks: 0,
            consec_congested: 0,
            consec_queue_backed_up: 0,
            ticks_since_bitrate_change: 4,
        }
    }

    pub fn current_bitrate_kbps(&self) -> u32 {
        self.current_kbps
    }

    pub fn current_fec_group_size(&self) -> u8 {
        self.fec_group_size
    }

    /// Discard queue history when sampling is interrupted.
    pub fn reset_client_queue_streak(&mut self) {
        self.consec_queue_backed_up = 0;
    }

    pub fn on_sample(&mut self, sample: NetworkSample) -> AbrDecision {
        let prev_kbps = self.current_kbps;
        let prev_fec = self.fec_group_size;

        let cap = if sample.is_relay {
            self.max_relay_kbps
        } else {
            self.max_direct_kbps
        };

        // Track clean baseline RTT (reset baseline on Relay <-> Direct migration)
        if sample.is_relay != self.was_relay {
            let r = sample.rtt_ms.max(1);
            self.baseline_rtt_ms = Some(r);
            self.ema_rtt_ms = Some(r as f64);
            self.clean_ticks = 0;
            self.consec_congested = 0;
            self.reset_client_queue_streak();
            self.ticks_since_bitrate_change = 0;
            if self.was_relay && !sample.is_relay {
                // Relay -> Direct promotion: jump immediately to 65% of Direct cap
                self.current_kbps = self.current_kbps.max((cap * 65) / 100).min(cap);
                self.fec_group_size = 4;
            } else {
                // Direct -> Relay downgrade: clamp immediately to Relay cap
                self.current_kbps = self.current_kbps.min(cap);
                self.fec_group_size = 4;
            }
            self.was_relay = sample.is_relay;
            return AbrDecision {
                target_bitrate_kbps: self.current_kbps,
                fec_group_size: self.fec_group_size,
                changed: self.current_kbps != prev_kbps || self.fec_group_size != prev_fec,
            };
        }

        let cur_rtt = sample.rtt_ms.max(1);
        let ema = match self.ema_rtt_ms {
            Some(prev) => prev * 0.65 + (cur_rtt as f64) * 0.35,
            None => cur_rtt as f64,
        };
        self.ema_rtt_ms = Some(ema);

        let base_rtt = match self.baseline_rtt_ms {
            Some(b) => {
                // Slowly allow baseline to relax if path shifted slightly
                let next = if cur_rtt < b { cur_rtt } else { b };
                self.baseline_rtt_ms = Some(next);
                next
            }
            None => {
                self.baseline_rtt_ms = Some(cur_rtt);
                cur_rtt
            }
        };

        self.ticks_since_bitrate_change = self.ticks_since_bitrate_change.saturating_add(1);

        let severe_loss = sample.loss_ppm >= 20_000; // >= 2.0%
        let moderate_loss = sample.loss_ppm >= 5_000; // >= 0.5%
        let rtt_bloat = (ema as u32) > base_rtt.saturating_mul(2).saturating_add(30);
        let queue_backed_up = sample.client_queue_frames.is_some_and(|depth| depth >= 4);
        if queue_backed_up {
            self.consec_queue_backed_up = self.consec_queue_backed_up.saturating_add(1);
        } else {
            self.reset_client_queue_streak();
        }
        let queue_backoff =
            self.consec_queue_backed_up >= 2 && self.ticks_since_bitrate_change >= 3;

        if severe_loss || queue_backoff {
            self.clean_ticks = 0;
            self.current_kbps = ((self.current_kbps as u64 * 75) / 100)
                .clamp(self.min_kbps as u64, cap as u64) as u32;
            if severe_loss {
                self.consec_congested = self.consec_congested.saturating_add(1);
                self.fec_group_size = 4;
            } else {
                self.consec_congested = 0;
            }
            self.ticks_since_bitrate_change = 0;
        } else if moderate_loss || rtt_bloat {
            self.clean_ticks = 0;
            self.consec_congested = self.consec_congested.saturating_add(1);
            // Ignore isolated 1-tick Wi-Fi RTT blips: require 2 consecutive ticks before cutting bitrate
            // so NVENC doesn't repeatedly flush its async pipeline on campus Wi-Fi jitter!
            if self.consec_congested >= 2 && self.ticks_since_bitrate_change >= 3 {
                self.current_kbps = ((self.current_kbps as u64 * 86) / 100)
                    .clamp(self.min_kbps as u64, cap as u64) as u32;
                self.fec_group_size = 4;
                self.ticks_since_bitrate_change = 0;
            }
        } else if queue_backed_up {
            // Wait for another backed-up sample and keep the bitrate from ramping up.
            self.clean_ticks = 0;
            self.consec_congested = 0;
        } else {
            self.consec_congested = 0;
            self.clean_ticks = self.clean_ticks.saturating_add(1);
            // Ramp up smoothly with >=6s cooldown and >=15% deadband (prevents encoder flush spikes!)
            if self.current_kbps < cap && self.ticks_since_bitrate_change >= 6 && self.clean_ticks >= 3 {
                let candidate = if cap.saturating_sub(self.current_kbps) <= (cap / 6) {
                    cap
                } else {
                    (self.current_kbps + ((cap - self.current_kbps) / 2).max(8_000)).min(cap)
                };
                let delta_pct = ((candidate.saturating_sub(self.current_kbps) as u64) * 100)
                    / (self.current_kbps.max(1) as u64);
                if candidate == cap || delta_pct >= 15 {
                    self.current_kbps = candidate;
                    self.ticks_since_bitrate_change = 0;
                }
            }
            // Keep 25% stride-interleaved XOR-FEC (group=4) on Wi-Fi/WAN so burst drops recover in 0ms;
            // only relax slightly to group=6 on rock-solid <=2ms wired LAN after 8 clean seconds.
            if self.clean_ticks >= 8 && !sample.is_relay && (ema as u32) <= 2 {
                self.fec_group_size = 6;
            } else {
                self.fec_group_size = 4;
            }
        }

        AbrDecision {
            target_bitrate_kbps: self.current_kbps,
            fec_group_size: self.fec_group_size,
            changed: self.current_kbps != prev_kbps || self.fec_group_size != prev_fec,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_to_direct_steps_up_smoothly_and_loss_backs_off() {
        let mut abr = AdaptiveBitrateController::new(0, true, true);
        assert_eq!(abr.current_bitrate_kbps(), 16_000);
        assert_eq!(abr.current_fec_group_size(), 4);

        // Relay -> Direct (2ms LAN): immediate smooth promotion without stalling
        let d1 = abr.on_sample(NetworkSample {
            rtt_ms: 2,
            loss_ppm: 0,
            is_relay: false,
            client_queue_frames: Some(0),
        });
        assert!(d1.changed);
        assert_eq!(d1.target_bitrate_kbps, 52_000);
        assert_eq!(d1.fec_group_size, 4);

        // Single-tick Wi-Fi RTT spike (45ms) must NOT trigger spurious NVENC bitrate reconfigure!
        let blip = abr.on_sample(NetworkSample {
            rtt_ms: 45,
            loss_ppm: 0,
            is_relay: false,
            client_queue_frames: Some(0),
        });
        assert!(!blip.changed, "single RTT blip should not thrash NVENC bitrate");

        // After cooldown (>=6 ticks), ramps cleanly up toward 80 Mbps cap
        let mut last = blip;
        for _ in 0..7 {
            last = abr.on_sample(NetworkSample {
                rtt_ms: 2,
                loss_ppm: 0,
                is_relay: false,
                client_queue_frames: Some(0),
            });
        }
        assert!(last.target_bitrate_kbps > 52_000);

        // Sudden 2.5% severe packet loss: immediate multiplicative backoff + keep FEC=4
        let d3 = abr.on_sample(NetworkSample {
            rtt_ms: 35,
            loss_ppm: 25_000,
            is_relay: false,
            client_queue_frames: None,
        });
        assert!(d3.changed);
        assert!(d3.target_bitrate_kbps < last.target_bitrate_kbps);
        assert_eq!(d3.fec_group_size, 4);
    }

    #[test]
    fn decode_queue_backoff_requires_consecutive_samples_and_a_cooldown() {
        let mut abr = AdaptiveBitrateController::new(40_000, false, false);
        let sample = |client_queue_frames| NetworkSample {
            rtt_ms: 10,
            loss_ppm: 0,
            is_relay: false,
            client_queue_frames,
        };

        for depth in [Some(4), None, Some(4), Some(0), Some(4)] {
            assert!(!abr.on_sample(sample(depth)).changed);
        }
        abr.reset_client_queue_streak();
        assert!(!abr.on_sample(sample(Some(5))).changed);
        assert_eq!(abr.on_sample(sample(Some(4))).target_bitrate_kbps, 30_000);

        assert!(!abr.on_sample(sample(Some(8))).changed);
        assert!(!abr.on_sample(sample(Some(6))).changed);
        assert_eq!(abr.on_sample(sample(Some(4))).target_bitrate_kbps, 22_500);

        for _ in 0..5 {
            assert!(!abr.on_sample(sample(Some(0))).changed);
        }
        assert!(abr.on_sample(sample(Some(0))).target_bitrate_kbps > 22_500);
    }
}

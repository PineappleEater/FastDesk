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

const BURST_FEC_GROUP_SIZE: u8 = 3;
const BURST_FEC_HOLD_TICKS: u8 = 8;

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
    after_network_backoff: bool,
    burst_fec_ticks: u8,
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
            after_network_backoff: false,
            burst_fec_ticks: 0,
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
        self.on_sample_with_nack_recoveries(sample, 0)
    }

    /// Observe frames with a previously NACKed shard since the preceding sample.
    pub fn on_sample_with_nack_recoveries(
        &mut self,
        sample: NetworkSample,
        nack_recovered_frames: u64,
    ) -> AbrDecision {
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
            self.after_network_backoff = false;
            self.burst_fec_ticks = 0;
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

        let severe_loss = sample.loss_ppm >= 20_000;
        let moderate_loss = sample.loss_ppm >= 5_000;
        // A fixed doubling test misses a full shallow datagram queue on higher-RTT paths.
        let rtt_headroom_ms = (base_rtt / 3).max(12);
        let rtt_growth_ms = cur_rtt.saturating_sub(base_rtt);
        let rtt_bloat = rtt_growth_ms > rtt_headroom_ms
            && ema > f64::from(base_rtt.saturating_add(rtt_headroom_ms));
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
            // Severe frame loss together with an inflated RTT indicates that the
            // current bitrate is feeding a congested network queue.
            let retained_pct = if severe_loss && rtt_bloat { 60 } else { 75 };
            self.current_kbps = ((self.current_kbps as u64 * retained_pct) / 100)
                .clamp(self.min_kbps as u64, cap as u64) as u32;
            if severe_loss {
                self.after_network_backoff = true;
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
                let retained_pct = if rtt_bloat && rtt_growth_ms >= (base_rtt / 2).max(20) {
                    75
                } else {
                    86
                };
                self.current_kbps = ((self.current_kbps as u64 * retained_pct) / 100)
                    .clamp(self.min_kbps as u64, cap as u64)
                    as u32;
                self.after_network_backoff = true;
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
            // Limit the cadence of encoder changes and step up after several clean samples.
            if self.current_kbps < cap
                && self.ticks_since_bitrate_change >= 6
                && self.clean_ticks >= 3
            {
                let candidate = if self.after_network_backoff {
                    // Limit the next probe to a fraction of the cap after a network cut.
                    let step = if !sample.is_relay && self.clean_ticks >= 12 {
                        // A sustained clean direct path can test more headroom on the same cadence.
                        (self.current_kbps / 2).clamp(cap / 10, cap / 6)
                    } else {
                        (self.current_kbps / 4).clamp(cap / 16, cap / 8)
                    };
                    (self.current_kbps + step).min(cap)
                } else if cap.saturating_sub(self.current_kbps) <= (cap / 6) {
                    cap
                } else {
                    (self.current_kbps + ((cap - self.current_kbps) / 2).max(8_000)).min(cap)
                };
                let delta_pct = ((candidate.saturating_sub(self.current_kbps) as u64) * 100)
                    / (self.current_kbps.max(1) as u64);
                if self.after_network_backoff || candidate == cap || delta_pct >= 15 {
                    self.current_kbps = candidate;
                    self.after_network_backoff &= candidate < cap;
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

        // NACK recoveries expose bursts that frame-loss feedback can hide. Add parity
        // on a stable direct path. Keep parity stable while probing after a network cut.
        if sample.is_relay
            || self.after_network_backoff
            || severe_loss
            || rtt_growth_ms > rtt_headroom_ms
            || queue_backed_up
        {
            self.burst_fec_ticks = 0;
        } else if nack_recovered_frames >= 3
            || (nack_recovered_frames > 0 && self.burst_fec_ticks > 0)
        {
            self.burst_fec_ticks = BURST_FEC_HOLD_TICKS;
        } else {
            self.burst_fec_ticks = self.burst_fec_ticks.saturating_sub(1);
        }
        if self.burst_fec_ticks > 0 {
            self.fec_group_size = BURST_FEC_GROUP_SIZE;
        } else if self.fec_group_size == BURST_FEC_GROUP_SIZE {
            self.fec_group_size = 4;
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
        assert!(
            !blip.changed,
            "single RTT blip should not thrash NVENC bitrate"
        );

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

    #[test]
    fn sustained_queue_delay_backs_off_relay_before_rtt_doubles() {
        let mut abr = AdaptiveBitrateController::new(0, false, true);
        let sample = |rtt_ms| NetworkSample {
            rtt_ms,
            loss_ppm: 0,
            is_relay: true,
            client_queue_frames: None,
        };

        assert!(!abr.on_sample(sample(60)).changed);
        assert!(!abr.on_sample(sample(110)).changed);
        assert!(!abr.on_sample(sample(60)).changed);
        assert!(!abr.on_sample(sample(110)).changed);
        let backoff = abr.on_sample(sample(110));
        assert_eq!(backoff.target_bitrate_kbps, 12_000);
        assert_eq!(backoff.fec_group_size, 4);
        for _ in 0..5 {
            assert!(!abr.on_sample(sample(60)).changed);
        }
        assert_eq!(abr.on_sample(sample(60)).target_bitrate_kbps, 14_000);
    }

    #[test]
    fn direct_burst_fec_expires_and_respects_congestion_and_relay() {
        let mut abr = AdaptiveBitrateController::new(40_000, false, false);
        let direct = NetworkSample {
            rtt_ms: 24,
            loss_ppm: 0,
            is_relay: false,
            client_queue_frames: Some(0),
        };

        assert!(!abr.on_sample_with_nack_recoveries(direct, 2).changed);
        let boosted = abr.on_sample_with_nack_recoveries(direct, 3);
        assert_eq!(boosted.target_bitrate_kbps, 40_000);
        assert_eq!(boosted.fec_group_size, 3);
        for _ in 0..BURST_FEC_HOLD_TICKS - 1 {
            assert!(!abr.on_sample(direct).changed);
        }
        assert_eq!(abr.on_sample(direct).fec_group_size, 4);

        assert_eq!(
            abr.on_sample_with_nack_recoveries(direct, 3).fec_group_size,
            3
        );
        let backed_up = NetworkSample {
            client_queue_frames: Some(4),
            ..direct
        };
        let queue_sample = abr.on_sample_with_nack_recoveries(backed_up, 10);
        assert_eq!(queue_sample.target_bitrate_kbps, 40_000);
        assert_eq!(queue_sample.fec_group_size, 4);

        let inflated_rtt = NetworkSample {
            rtt_ms: 50,
            ..direct
        };
        assert_eq!(
            abr.on_sample_with_nack_recoveries(inflated_rtt, 10)
                .fec_group_size,
            4
        );

        let relay = NetworkSample {
            is_relay: true,
            ..direct
        };
        assert_eq!(
            abr.on_sample_with_nack_recoveries(relay, 10).fec_group_size,
            4
        );
        assert_eq!(
            abr.on_sample_with_nack_recoveries(relay, 10).fec_group_size,
            4
        );
    }
}

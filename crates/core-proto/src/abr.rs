//! Adaptive Bitrate & FEC Controller tailored for FastDesk's coding/office + high-refresh workloads.

use std::sync::Mutex;
use std::time::{Duration, Instant};

const RX_SLOT: Duration = Duration::from_millis(100);

/// Counts the video that arrives, on average and in the busiest tenth of a second.
pub struct RxMeter(Mutex<RxCount>);

struct RxCount {
    since: Instant,
    bytes: u64,
    slot: Instant,
    slot_bytes: u64,
    peak_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RxRate {
    pub average_kbps: u32,
    pub peak_kbps: u32,
}

impl Default for RxMeter {
    fn default() -> Self {
        Self::starting(Instant::now())
    }
}

impl RxMeter {
    fn starting(now: Instant) -> Self {
        Self(Mutex::new(RxCount { since: now, bytes: 0, slot: now, slot_bytes: 0, peak_bytes: 0 }))
    }

    pub fn add(&self, bytes: usize) {
        self.add_at(bytes, Instant::now());
    }

    fn add_at(&self, bytes: usize, now: Instant) {
        let mut rx = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if now.saturating_duration_since(rx.slot) >= RX_SLOT {
            (rx.slot, rx.slot_bytes) = (now, 0);
        }
        rx.bytes += bytes as u64;
        rx.slot_bytes += bytes as u64;
        rx.peak_bytes = rx.peak_bytes.max(rx.slot_bytes);
    }

    /// The rates since the last call.
    pub fn take(&self) -> RxRate {
        self.take_at(Instant::now())
    }

    fn take_at(&self, now: Instant) -> RxRate {
        let mut rx = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let kbps = |bytes: u64, over: Duration| (bytes * 8 / over.as_millis().max(1) as u64).min(u32::MAX as u64) as u32;
        let rate = RxRate {
            average_kbps: kbps(rx.bytes, now.saturating_duration_since(rx.since)),
            peak_kbps: kbps(rx.peak_bytes, RX_SLOT),
        };
        *rx = RxCount { since: now, bytes: 0, slot: now, slot_bytes: 0, peak_bytes: 0 };
        rate
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkSample {
    pub rtt_ms: u32,
    pub loss_ppm: u32,
    pub is_relay: bool,
    /// Both devices are in the same local network.
    pub is_lan: bool,
    /// Complete frames waiting to enter the native decoder, when sampled.
    pub client_queue_frames: Option<usize>,
    /// Actual received video bitrate (kbps) over the last sampling window, when available.
    /// A quiet desktop cannot establish that the path can carry a higher rate.
    pub observed_rx_kbps: Option<u32>,
    /// The busiest tenth of a second in that window, as a rate. A window that opens is sharp
    /// again long before an average over a second shows what the path carried.
    pub peak_rx_kbps: Option<u32>,
}

impl NetworkSample {
    fn app_limited(&self, target_kbps: u32) -> bool {
        // A relay delivers a whole frame at once, so its busiest moment says little.
        let peak = self.peak_rx_kbps.filter(|_| !self.is_relay);
        self.observed_rx_kbps
            .max(peak)
            .is_some_and(|rx| rx < target_kbps.saturating_mul(55) / 100)
    }

    /// So little arrives that a lower bitrate could not make the path any better.
    fn quiet(&self) -> bool {
        self.observed_rx_kbps.is_some_and(|rx| rx < QUIET_KBPS)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbrDecision {
    pub target_bitrate_kbps: u32,
    pub fec_group_size: u8,
    pub changed: bool,
}

const BURST_FEC_GROUP_SIZE: u8 = 3;
const BURST_FEC_HOLD_TICKS: u8 = 8;
const RELAY_AUTO_INITIAL_KBPS: u32 = 6_000;
// Relays across the border have carried as little as 500 kbps. A desktop that mostly
// stands still is usable at that rate, a queue of old pictures is not.
const RELAY_MIN_KBPS: u32 = 400;
const DIRECT_MIN_KBPS: u32 = 600;
/// A still desktop needs next to nothing at any setting. This only decides how quickly a
/// window that opens becomes sharp.
const AUTO_DIRECT_KBPS: u32 = 200_000;
const AUTO_RELAY_KBPS: u32 = 16_000;
const QUIET_KBPS: u32 = 300;

/// A local network gets the full rate at once. The host sees within a tenth of a second when
/// that is too much, and encodes less until its send queue is short again.
fn direct_start(cap: u32, rtt_ms: Option<u32>, lan: bool) -> u32 {
    match rtt_ms {
        _ if lan => cap,
        Some(1..=40) => cap.min(60_000),
        _ => cap.min(30_000),
    }
}

pub struct AdaptiveBitrateController {
    min_direct_kbps: u32,
    min_relay_kbps: u32,
    max_direct_kbps: u32,
    max_relay_kbps: u32,
    auto_mode: bool,
    current_kbps: u32,
    fec_group_size: u8,
    baseline_rtt_ms: Option<u32>,
    ema_rtt_ms: Option<f64>,
    was_relay: bool,
    was_lan: bool,
    clean_ticks: u32,
    direct_demand_ticks: u8,
    consec_congested: u32,
    consec_queue_backed_up: u32,
    ticks_since_bitrate_change: u32,
    after_network_backoff: bool,
    burst_fec_ticks: u8,
    startup_samples: u8,
    /// The most that lately arrived in good order over a direct path, in its busiest moment.
    proven_kbps: u32,
}

impl AdaptiveBitrateController {
    pub fn new(configured_cap_kbps: u32, initial_is_relay: bool) -> Self {
        let auto_mode = configured_cap_kbps == 0;
        let max_direct = if configured_cap_kbps > 0 {
            configured_cap_kbps.clamp(DIRECT_MIN_KBPS, 250_000)
        } else {
            AUTO_DIRECT_KBPS
        };
        let max_relay = if configured_cap_kbps > 0 {
            configured_cap_kbps.clamp(RELAY_MIN_KBPS, 20_000)
        } else {
            AUTO_RELAY_KBPS
        };
        // Start Auto Relay conservatively at 6 Mbps so cross-border / VPN-tunneled relays do
        // not trigger multi-second TCP/QUIC bufferbloat on second 0, then probe up smoothly.
        let initial = if initial_is_relay {
            if auto_mode {
                RELAY_AUTO_INITIAL_KBPS.min(max_relay)
            } else {
                max_relay
            }
        } else if configured_cap_kbps > 0 {
            max_direct
        } else {
            direct_start(max_direct, None, false)
        };
        Self {
            min_direct_kbps: DIRECT_MIN_KBPS,
            min_relay_kbps: RELAY_MIN_KBPS,
            max_direct_kbps: max_direct,
            max_relay_kbps: max_relay,
            auto_mode,
            current_kbps: initial,
            fec_group_size: 4,
            baseline_rtt_ms: None,
            ema_rtt_ms: None,
            was_relay: initial_is_relay,
            was_lan: false,
            clean_ticks: 0,
            direct_demand_ticks: 0,
            consec_congested: 0,
            consec_queue_backed_up: 0,
            ticks_since_bitrate_change: 4,
            after_network_backoff: false,
            burst_fec_ticks: 0,
            proven_kbps: 0,
            startup_samples: 0,
        }
    }

    /// The initial IDR and the first screen refresh share a cold path. Use
    /// the pre-media RTT before encoder traffic can inflate the baseline.
    pub fn for_stream_start(
        configured_cap_kbps: u32,
        is_relay: bool,
        is_lan: bool,
        path_rtt_ms: Option<u32>,
    ) -> Self {
        let mut abr = Self::new(configured_cap_kbps, is_relay);
        abr.was_lan = is_lan;
        if abr.auto_mode {
            let rtt = path_rtt_ms.filter(|v| *v > 0);
            abr.baseline_rtt_ms = rtt;
            abr.ema_rtt_ms = rtt.map(f64::from);
            abr.current_kbps = match (is_relay, rtt) {
                // Far relays often carry little more than this. Too high a start takes many
                // seconds to work off, while a clean path raises the rate by itself.
                (true, Some(100..)) => 2_000,
                (true, _) => 4_000,
                (false, _) => direct_start(abr.max_direct_kbps, rtt, is_lan),
            };
            abr.startup_samples = 6;
        }
        abr
    }

    /// The chosen quality sets the most this stream may use.
    pub fn set_ceiling(&mut self, kbps: u32) {
        self.max_direct_kbps = kbps.max(self.min_direct_kbps);
        self.max_relay_kbps = kbps.clamp(self.min_relay_kbps, AUTO_RELAY_KBPS);
        self.current_kbps = if self.was_relay {
            self.current_kbps.min(self.max_relay_kbps)
        } else {
            let start = direct_start(self.max_direct_kbps, self.baseline_rtt_ms, self.was_lan);
            self.current_kbps.clamp(start, self.max_direct_kbps)
        };
    }

    /// Goes on with the rate of the connection before this one.
    pub fn start_at(&mut self, kbps: u32) {
        let (floor, cap) = if self.was_relay {
            (self.min_relay_kbps, self.max_relay_kbps)
        } else {
            (self.min_direct_kbps, self.max_direct_kbps)
        };
        self.current_kbps = kbps.clamp(floor, cap.max(floor));
    }

    pub fn current_bitrate_kbps(&self) -> u32 {
        self.current_kbps
    }

    pub fn current_fec_group_size(&self) -> u8 {
        self.fec_group_size
    }

    /// Discard consecutive observations when sampling is interrupted.
    pub fn reset_client_queue_streak(&mut self) {
        self.consec_queue_backed_up = 0;
        self.direct_demand_ticks = 0;
    }

    /// The path carried the current rate more than once, so half as much again is worth a try.
    fn next_step(&self, cap: u32) -> u32 {
        let next = self.current_kbps + (self.current_kbps / 2).max(3_000);
        if next + cap / 6 >= cap { cap } else { next }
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
        let starting = self.startup_samples > 0;
        self.startup_samples = self.startup_samples.saturating_sub(1);
        let prev_kbps = self.current_kbps;
        let prev_fec = self.fec_group_size;
        self.was_lan = sample.is_lan;

        let (min_floor, cap) = if sample.is_relay {
            (self.min_relay_kbps, self.max_relay_kbps)
        } else {
            (self.min_direct_kbps, self.max_direct_kbps)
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
            self.proven_kbps = 0;
            if self.was_relay && !sample.is_relay {
                let entry = direct_start(cap, Some(r), sample.is_lan);
                self.current_kbps = self.current_kbps.max(entry).min(cap);
                self.fec_group_size = 4;
            } else {
                // Direct -> Relay downgrade: clamp safely to Relay startup ceiling in auto mode
                let relay_entry_cap = if self.auto_mode {
                    RELAY_AUTO_INITIAL_KBPS.min(cap)
                } else {
                    cap
                };
                self.current_kbps = self.current_kbps.min(relay_entry_cap).max(min_floor);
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

        // A fixed doubling test misses a full shallow datagram queue on higher-RTT paths.
        let rtt_headroom_ms = (base_rtt / 3).max(12);
        let rtt_growth_ms = cur_rtt.saturating_sub(base_rtt);
        let rtt_elevated = rtt_growth_ms > rtt_headroom_ms;
        let rtt_bloat = rtt_elevated && ema > f64::from(base_rtt.saturating_add(rtt_headroom_ms));
        let queue_backed_up = sample.client_queue_frames.is_some_and(|depth| depth >= 4);
        if queue_backed_up {
            self.consec_queue_backed_up = self.consec_queue_backed_up.saturating_add(1);
        } else {
            self.consec_queue_backed_up = 0;
        }
        let queue_backoff =
            self.consec_queue_backed_up >= 2 && self.ticks_since_bitrate_change >= 3;

        if sample.is_relay {
            self.after_network_backoff = false;
            self.burst_fec_ticks = 0;
            // Relay runs video over a reliable TCP-backed QUIC stream, so frame-loss ppm stays 0
            // while queueing delay shows up directly in RTT / Ping-Pong bloat.
            // The average takes many seconds to forget a stall. Once answers come quickly again the
            // queue is gone, and a lower rate would only blur the picture.
            let ema_u32 = if cur_rtt <= base_rtt.saturating_add(25) { cur_rtt } else { ema as u32 };
            let relay_emergency_bloat = cur_rtt >= base_rtt.saturating_add(180);
            let relay_severe_bloat = cur_rtt >= base_rtt.saturating_add(120)
                || ema_u32 > base_rtt.saturating_add(base_rtt / 2).saturating_add(55);
            let relay_moderate_bloat =
                ema_u32 > base_rtt.saturating_add(base_rtt / 3).saturating_add(25);

            if severe_loss
                || queue_backoff
                || (relay_emergency_bloat && self.ticks_since_bitrate_change >= 1)
            {
                self.clean_ticks = 0;
                self.consec_congested = self.consec_congested.saturating_add(1);
                let cut = self.current_kbps as u64 * 72 / 100;
                // With a queue this long, what arrives is what the path can carry.
                let carried = sample.observed_rx_kbps.filter(|rx| relay_emergency_bloat && *rx > 0);
                self.current_kbps = carried
                    .map_or(cut, |rx| cut.min(rx as u64 * 85 / 100))
                    .clamp(min_floor as u64, cap as u64) as u32;
                self.fec_group_size = 4;
                self.ticks_since_bitrate_change = 0;
            } else if relay_severe_bloat {
                self.clean_ticks = 0;
                self.consec_congested = self.consec_congested.saturating_add(1);
                if self.ticks_since_bitrate_change >= 2 {
                    self.current_kbps = ((self.current_kbps as u64 * 75) / 100)
                        .clamp(min_floor as u64, cap as u64)
                        as u32;
                    self.fec_group_size = 4;
                    self.ticks_since_bitrate_change = 0;
                }
            } else if moderate_loss || relay_moderate_bloat {
                self.clean_ticks = 0;
                self.consec_congested = self.consec_congested.saturating_add(1);
                if self.consec_congested >= 2 && self.ticks_since_bitrate_change >= 2 {
                    self.current_kbps = ((self.current_kbps as u64 * 84) / 100)
                        .clamp(min_floor as u64, cap as u64)
                        as u32;
                    self.fec_group_size = 4;
                    self.ticks_since_bitrate_change = 0;
                }
            } else if queue_backed_up {
                self.clean_ticks = 0;
                self.consec_congested = 0;
            } else {
                self.consec_congested = 0;
                self.clean_ticks = self.clean_ticks.saturating_add(1);
                // Probe upward conservatively on Relay: never jump +8 Mbps in one cliff step,
                // and do not probe higher while the screen is static (app-limited).
                let app_limited = sample.app_limited(self.current_kbps);
                let rtt_calm = ema_u32 <= base_rtt.saturating_add(25);
                if !app_limited
                    && rtt_calm
                    && self.current_kbps < cap
                    && self.ticks_since_bitrate_change >= 8
                    && self.clean_ticks >= 8
                {
                    let step = ((self.current_kbps as u64 * 20) / 100).clamp(1_000, 2_000) as u32;
                    let candidate = self.current_kbps.saturating_add(step).min(cap);
                    if candidate > self.current_kbps {
                        self.current_kbps = candidate;
                        self.ticks_since_bitrate_change = 0;
                    }
                }
                self.fec_group_size = 4;
            }

            return AbrDecision {
                target_bitrate_kbps: self.current_kbps,
                fec_group_size: self.fec_group_size,
                changed: self.current_kbps != prev_kbps || self.fec_group_size != prev_fec,
            };
        }

        // An isolated keyframe after idle is a poor capacity probe. Keep demand
        // separate from clean_ticks so idle wired paths can still relax FEC.
        // Windows open now and then with quiet seconds between them, which say nothing.
        if rtt_elevated || moderate_loss || queue_backed_up {
            self.direct_demand_ticks = 0;
        } else if !sample.app_limited(self.current_kbps) {
            self.direct_demand_ticks = self.direct_demand_ticks.saturating_add(1);
        }
        let startup_bloat = starting && rtt_bloat && rtt_growth_ms >= 80;
        // A few packets get lost on any Wi-Fi. As long as answers come in time, that is no reason
        // to go below what has just worked. When it goes on, less and less counts as proven.
        let peak = sample.peak_rx_kbps.unwrap_or(0);
        if !moderate_loss && !rtt_bloat && !queue_backed_up {
            self.proven_kbps = self.proven_kbps.max(peak);
        } else if (moderate_loss || rtt_bloat) && !sample.quiet() {
            self.proven_kbps = ((self.proven_kbps as u64 * if severe_loss { 80 } else { 92 }) / 100) as u32;
        }
        // A fifth of what arrives is there to repair the rest.
        let proven = if rtt_bloat || queue_backoff {
            0
        } else {
            ((self.proven_kbps as u64 * 80) / 100).min(self.current_kbps as u64) as u32
        };
        if sample.quiet() && (moderate_loss || rtt_elevated) {
            // Wi-Fi that dozes off between two keystrokes answers late as well. Lowering the
            // rate for that only blurs the next window that opens.
            self.clean_ticks = 0;
            self.consec_congested = 0;
        } else if severe_loss || queue_backoff || startup_bloat {
            self.clean_ticks = 0;
            // Severe frame loss together with an inflated RTT indicates that the
            // current bitrate is feeding a congested network queue.
            let retained_pct = if (severe_loss && rtt_bloat) || startup_bloat {
                60
            } else {
                75
            };
            let kept = self.current_kbps as u64 * retained_pct / 100;
            // With this much lost at full speed, what arrives is what the path can carry.
            let saturated = sample.loss_ppm >= 80_000
                && peak > 0
                && (rtt_bloat
                    || (peak > self.current_kbps / 3
                        && sample.observed_rx_kbps.is_some_and(|avg| avg >= peak / 2)));
            self.current_kbps = if saturated {
                self.proven_kbps = self.proven_kbps.min(peak);
                kept.min(peak as u64 * 85 / 100)
            } else {
                kept.max(proven as u64)
            }
            .clamp(min_floor as u64, cap as u64) as u32;
            if severe_loss || startup_bloat {
                self.after_network_backoff = true;
                self.consec_congested = self.consec_congested.saturating_add(1);
                self.fec_group_size = 4;
            } else {
                self.consec_congested = 0;
            }
            self.ticks_since_bitrate_change = 0;
        } else if moderate_loss || rtt_elevated {
            self.clean_ticks = 0;
            self.consec_congested = self.consec_congested.saturating_add(1);
            // Hold immediately. Only cut on persistent pressure confirmed by
            // loss or the RTT average, avoiding reconfiguration on one spike.
            if (moderate_loss || rtt_bloat)
                && self.consec_congested >= 2
                && self.ticks_since_bitrate_change >= 3
            {
                let retained_pct = if rtt_bloat && rtt_growth_ms >= (base_rtt / 2).max(20) {
                    75
                } else {
                    86
                };
                self.current_kbps = ((self.current_kbps as u64 * retained_pct) / 100)
                    .max(proven as u64)
                    .clamp(min_floor as u64, cap as u64) as u32;
                self.after_network_backoff = true;
                self.fec_group_size = 4;
                self.ticks_since_bitrate_change = 0;
            }
        } else if sample.is_lan && !queue_backed_up && !self.after_network_backoff && self.current_kbps < cap {
            self.consec_congested = 0;
            self.clean_ticks = self.clean_ticks.saturating_add(1);
            self.current_kbps = cap;
            self.ticks_since_bitrate_change = 0;
        } else if starting && !self.after_network_backoff {
            // Probe in bounded steps. Don't count a full decoder queue or an
            // RTT excursion as evidence that the next step is safe.
            self.consec_congested = 0;
            if queue_backed_up || nack_recovered_frames > 0 {
                self.clean_ticks = 0;
            } else {
                self.clean_ticks += 1;
                if self.clean_ticks >= 2
                    && self.direct_demand_ticks >= 2
                    && self.ticks_since_bitrate_change >= 2
                {
                    self.current_kbps = self.next_step(cap);
                    self.ticks_since_bitrate_change = 0;
                    self.clean_ticks = 0;
                    self.direct_demand_ticks = 0;
                }
            }
        } else if queue_backed_up {
            // Wait for another backed-up sample and keep the bitrate from ramping up.
            self.clean_ticks = 0;
            self.consec_congested = 0;
        } else {
            self.consec_congested = 0;
            self.clean_ticks = self.clean_ticks.saturating_add(1);
            // Limit the cadence of encoder changes and step up after several clean samples.
            let demand = if self.after_network_backoff { 3 } else { 2 };
            if self.current_kbps < cap
                && self.ticks_since_bitrate_change >= 6
                && self.clean_ticks >= 3
                && self.direct_demand_ticks >= demand
            {
                self.current_kbps = if self.after_network_backoff {
                    // The rate that was too much is not known, so stay close to the one that
                    // works. A sustained clean path can test more headroom on the same cadence.
                    let part = if self.clean_ticks >= 12 { 2 } else { 4 };
                    (self.current_kbps + (self.current_kbps / part).max(1_000)).min(cap)
                } else {
                    self.next_step(cap)
                };
                self.after_network_backoff &= self.current_kbps < cap;
                self.ticks_since_bitrate_change = 0;
                self.direct_demand_ticks = 0;
            }
            if sample.is_lan && self.clean_ticks >= 3 {
                // On a calm local network, clear transient backoff quickly so screen switches
                // and big UI updates snap back to full LAN sharpness without a 12+ second lag.
                self.after_network_backoff = false;
                if self.current_kbps < cap && self.ticks_since_bitrate_change >= 3 {
                    self.current_kbps = cap;
                    self.ticks_since_bitrate_change = 0;
                    self.direct_demand_ticks = 0;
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
            || rtt_elevated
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
    fn direct_only_probes_after_sustained_demand() {
        let mut abr = AdaptiveBitrateController::for_stream_start(0, false, false, Some(5));
        let sample = |rx| NetworkSample {
            rtt_ms: 7,
            loss_ppm: 0,
            is_relay: false,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: Some(rx),
            peak_rx_kbps: None,
        };
        let initial = abr.current_bitrate_kbps();
        assert_eq!(initial, 60_000);
        for rx in [0, 0, 500, 800, 0, 0, 15_000, 12_000, 40_000, 10_000] {
            assert_eq!(abr.on_sample(sample(rx)).target_bitrate_kbps, initial);
        }
        assert_eq!(abr.on_sample(sample(40_000)).target_bitrate_kbps, 90_000);
        for _ in 0..24 {
            assert_eq!(abr.on_sample(sample(40_000)).target_bitrate_kbps, 90_000);
        }
        for _ in 0..12 {
            abr.on_sample(sample(abr.current_bitrate_kbps()));
        }
        assert_eq!(abr.current_bitrate_kbps(), 200_000);
    }

    #[test]
    fn a_short_burst_shows_in_the_peak_and_hardly_in_the_average() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let rx = RxMeter::starting(start);
        for ms in (430..510).step_by(2) {
            rx.add_at(25_000, at(ms));
        }
        rx.add_at(200, at(900));
        assert_eq!(rx.take_at(at(1_000)), RxRate { average_kbps: 8_001, peak_kbps: 80_000 });
        assert_eq!(rx.take_at(at(2_000)), RxRate { average_kbps: 0, peak_kbps: 0 });
    }

    /// A window that opens fills a tenth of a second and hardly shows in the average.
    #[test]
    fn windows_that_open_now_and_then_raise_the_rate() {
        let mut abr = AdaptiveBitrateController::for_stream_start(0, false, false, Some(12));
        let sample = |kbps, peak| NetworkSample {
            rtt_ms: 12,
            loss_ppm: 0,
            is_relay: false,
            is_lan: false,
            client_queue_frames: None,
            observed_rx_kbps: Some(kbps),
            peak_rx_kbps: Some(peak),
        };
        for _ in 0..8 {
            abr.on_sample(sample(8_000, abr.current_bitrate_kbps() * 8 / 10));
            for _ in 0..3 {
                abr.on_sample(sample(40, 200));
            }
        }
        assert_eq!(abr.current_bitrate_kbps(), 200_000);
    }

    #[test]
    fn a_local_network_gets_the_full_rate_and_keeps_it_when_wifi_dozes_off() {
        let mut abr = AdaptiveBitrateController::for_stream_start(0, true, false, Some(90));
        let sample = |rtt_ms, loss_ppm, rx| NetworkSample {
            rtt_ms,
            loss_ppm,
            is_relay: false,
            is_lan: true,
            client_queue_frames: None,
            observed_rx_kbps: Some(rx),
            peak_rx_kbps: Some(rx),
        };
        assert_eq!(abr.on_sample(sample(5, 0, 60)).target_bitrate_kbps, 200_000);
        for (rtt, loss) in [(70, 0), (95, 0), (120, 500_000), (80, 0), (60, 250_000), (90, 0)] {
            assert_eq!(abr.on_sample(sample(rtt, loss, 60)).target_bitrate_kbps, 200_000);
        }
        // A real loss under load costs the rate, but not for long after things calm down.
        assert!(abr.on_sample(sample(6, 40_000, 90_000)).target_bitrate_kbps < 200_000);
        for _ in 0..13 {
            abr.on_sample(sample(6, 0, 60));
        }
        assert_eq!(abr.current_bitrate_kbps(), 200_000);
        // When most of it gets lost, one step is enough to reach what arrives.
        assert_eq!(abr.on_sample(sample(6, 90_000, 80_000)).target_bitrate_kbps, 68_000);
    }

    #[test]
    fn a_little_loss_does_not_go_below_what_has_just_worked() {
        let sample = |loss_ppm, peak| NetworkSample {
            rtt_ms: 5,
            loss_ppm,
            is_relay: false,
            is_lan: true,
            client_queue_frames: None,
            observed_rx_kbps: Some(peak / 8),
            peak_rx_kbps: Some(peak),
        };
        // A window opens every few seconds, and each time a picture or two get lost.
        let mut abr = AdaptiveBitrateController::for_stream_start(0, true, false, Some(5));
        for _ in 0..30 {
            abr.on_sample(sample(0, 90_000));
            abr.on_sample(sample(30_000, 40_000));
            abr.on_sample(sample(0, 20_000));
        }
        assert!(abr.current_bitrate_kbps() >= 50_000, "{}", abr.current_bitrate_kbps());
        // The same loss without an end is not chance any more.
        for _ in 0..20 {
            abr.on_sample(sample(30_000, 4_000));
        }
        assert!(abr.current_bitrate_kbps() <= 2_000, "{}", abr.current_bitrate_kbps());
    }

    #[test]
    fn a_new_quality_applies_at_once_as_far_as_the_path_is_known() {
        let mut abr = AdaptiveBitrateController::for_stream_start(0, false, false, Some(12));
        abr.set_ceiling(8_000);
        assert_eq!(abr.current_bitrate_kbps(), 8_000);
        abr.set_ceiling(200_000);
        assert_eq!(abr.current_bitrate_kbps(), 60_000);
        let mut lan = AdaptiveBitrateController::for_stream_start(0, false, true, Some(12));
        assert_eq!(lan.current_bitrate_kbps(), 200_000);
        lan.set_ceiling(8_000);
        lan.set_ceiling(200_000);
        assert_eq!(lan.current_bitrate_kbps(), 200_000);
    }

    #[test]
    fn direct_delay_spike_postpones_probe_without_cutting_on_one_sample() {
        let mut abr = AdaptiveBitrateController::new(0, false);
        let sample = |rtt_ms| NetworkSample {
            rtt_ms,
            loss_ppm: 0,
            is_relay: false,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: Some(45_000),
            peak_rx_kbps: None,
        };
        let initial = abr.current_bitrate_kbps();
        // The instantaneous RTT crosses the headroom before the EMA does.
        for rtt in [8, 34, 8, 8] {
            assert_eq!(abr.on_sample(sample(rtt)).target_bitrate_kbps, initial);
        }
        let raised = abr.on_sample(sample(8)).target_bitrate_kbps;
        assert!(raised > initial);
        for rtt in [8, 8, 8, 8, 34, 44] {
            abr.on_sample(sample(rtt));
        }
        assert!(abr.current_bitrate_kbps() < raised);
    }

    #[test]
    fn quiet_direct_path_still_relaxes_fec_and_forgets_load_on_reconnect() {
        let mut abr = AdaptiveBitrateController::for_stream_start(0, false, false, Some(2));
        let mut sample = NetworkSample {
            rtt_ms: 2,
            loss_ppm: 0,
            is_relay: false,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: Some(0),
            peak_rx_kbps: None,
        };
        let initial = abr.current_bitrate_kbps();
        for _ in 0..12 {
            assert_eq!(abr.on_sample(sample).target_bitrate_kbps, initial);
        }
        assert_eq!(abr.current_fec_group_size(), 6);
        sample.observed_rx_kbps = Some(initial);
        abr.on_sample(sample);
        abr.reset_client_queue_streak();
        assert_eq!(abr.on_sample(sample).target_bitrate_kbps, initial);
    }

    #[test]
    fn cold_stream_uses_pre_media_rtt_and_respects_manual_rate() {
        let start = AdaptiveBitrateController::for_stream_start;
        assert_eq!(start(0, true, false, Some(85)).current_bitrate_kbps(), 4_000);
        assert_eq!(start(0, false, false, None).current_bitrate_kbps(), 30_000);
        assert_eq!(start(0, false, false, Some(85)).current_bitrate_kbps(), 30_000);
        assert_eq!(start(0, false, true, Some(8)).current_bitrate_kbps(), 200_000);
        assert_eq!(start(32_000, false, false, Some(22)).current_bitrate_kbps(), 32_000);
        let mut abr = start(0, false, false, Some(22));
        let first = abr.current_bitrate_kbps();
        assert_eq!(first, 60_000);
        let bloat = abr.on_sample(NetworkSample {
            rtt_ms: 145,
            loss_ppm: 0,
            is_relay: false,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: None,
            peak_rx_kbps: None,
        });
        assert!(bloat.changed && bloat.target_bitrate_kbps < first);
    }

    #[test]
    fn startup_avoids_promotion_bursts_and_recovers_on_a_clean_path() {
        let mut abr = AdaptiveBitrateController::for_stream_start(0, true, false, Some(80));
        let clean = NetworkSample {
            rtt_ms: 15,
            loss_ppm: 0,
            is_relay: false,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: None,
            peak_rx_kbps: None,
        };
        let promoted = abr.on_sample(clean).target_bitrate_kbps;
        assert_eq!(promoted, 60_000);
        let queued = NetworkSample {
            client_queue_frames: Some(6),
            ..clean
        };
        assert!(!abr.on_sample(queued).changed);
        assert!(abr.on_sample(queued).target_bitrate_kbps <= promoted);
        for _ in 0..4 {
            let old = abr.current_bitrate_kbps();
            assert!(abr.on_sample(clean).target_bitrate_kbps <= old * 3 / 2);
        }
        for _ in 0..45 {
            abr.on_sample(clean);
        }
        assert_eq!(abr.current_bitrate_kbps(), 200_000);
    }

    #[test]
    fn relay_to_direct_steps_up_smoothly_and_loss_backs_off() {
        let mut abr = AdaptiveBitrateController::new(0, true);
        // Auto Relay starts safely at 6 Mbps to avoid second-0 bufferbloat on congested WAN relays.
        assert_eq!(abr.current_bitrate_kbps(), 6_000);
        assert_eq!(abr.current_fec_group_size(), 4);

        // Relay -> Direct (2ms LAN): immediate smooth promotion without stalling
        let d1 = abr.on_sample(NetworkSample {
            rtt_ms: 2,
            loss_ppm: 0,
            is_relay: false,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: None,
            peak_rx_kbps: None,
        });
        assert!(d1.changed);
        assert_eq!(d1.target_bitrate_kbps, 60_000);
        assert_eq!(d1.fec_group_size, 4);

        // Single-tick Wi-Fi RTT spike (45ms) must NOT trigger spurious NVENC bitrate reconfigure!
        let blip = abr.on_sample(NetworkSample {
            rtt_ms: 45,
            loss_ppm: 0,
            is_relay: false,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: None,
            peak_rx_kbps: None,
        });
        assert!(
            !blip.changed,
            "single RTT blip should not thrash NVENC bitrate"
        );

        // After the cooldown, ramps cleanly up toward the cap
        let mut last = blip;
        for _ in 0..7 {
            last = abr.on_sample(NetworkSample {
                rtt_ms: 2,
                loss_ppm: 0,
                is_relay: false,
                is_lan: false,
                client_queue_frames: Some(0),
                observed_rx_kbps: None,
                peak_rx_kbps: None,
            });
        }
        assert!(last.target_bitrate_kbps > 60_000);

        // Sudden 2.5% severe packet loss: immediate multiplicative backoff + keep FEC=4
        let d3 = abr.on_sample(NetworkSample {
            rtt_ms: 35,
            loss_ppm: 25_000,
            is_relay: false,
            is_lan: false,
            client_queue_frames: None,
            observed_rx_kbps: None,
            peak_rx_kbps: None,
        });
        assert!(d3.changed);
        assert!(d3.target_bitrate_kbps < last.target_bitrate_kbps);
        assert_eq!(d3.fec_group_size, 4);
    }

    #[test]
    fn relay_backs_off_fast_on_rtt_bloat_and_allows_low_floor() {
        let mut abr = AdaptiveBitrateController::new(0, true);
        assert_eq!(abr.current_bitrate_kbps(), 6_000);

        // Establish 60ms baseline RTT on cross-border relay
        let base = abr.on_sample(NetworkSample {
            rtt_ms: 60,
            loss_ppm: 0,
            is_relay: true,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: Some(5_000),
            peak_rx_kbps: None,
        });
        assert!(!base.changed);

        // Sudden 300ms RTT spike (+240ms queue bloat, 0 loss over TCP-backed relay) cuts immediately
        let d1 = abr.on_sample(NetworkSample {
            rtt_ms: 300,
            loss_ppm: 0,
            is_relay: true,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: Some(5_800),
            peak_rx_kbps: None,
        });
        assert!(d1.changed);
        assert_eq!(d1.target_bitrate_kbps, 4_320);

        // Sustained emergency bloat continues stepping cleanly down to the relay floor
        let mut cur = d1.target_bitrate_kbps;
        for _ in 0..10 {
            cur = abr
                .on_sample(NetworkSample {
                    rtt_ms: 320,
                    loss_ppm: 0,
                    is_relay: true,
                    is_lan: false,
                    client_queue_frames: Some(0),
                    observed_rx_kbps: Some(cur),
                    peak_rx_kbps: None,
                })
                .target_bitrate_kbps;
        }
        assert_eq!(cur, RELAY_MIN_KBPS);
    }

    #[test]
    fn a_single_stall_on_a_relay_costs_the_rate_once() {
        let mut abr = AdaptiveBitrateController::for_stream_start(0, true, false, Some(80));
        let mut at = |rtt_ms| {
            let sample = NetworkSample { rtt_ms, loss_ppm: 0, is_relay: true, is_lan: false, client_queue_frames: None, observed_rx_kbps: Some(3_500), peak_rx_kbps: None };
            abr.on_sample(sample).target_bitrate_kbps
        };
        assert_eq!((at(82), at(83)), (4_000, 4_000));
        let after = at(2_200);
        assert!(after < 4_000);
        let later: Vec<u32> = [84, 83, 85, 82, 84, 83, 82, 84, 83, 82].map(&mut at).into();
        assert!(later.iter().all(|kbps| *kbps >= after), "{later:?}");
        assert!(*later.last().unwrap() > after, "{later:?}");
    }

    #[test]
    fn relay_holds_bitrate_when_idle_and_probes_gently_under_load() {
        let mut abr = AdaptiveBitrateController::new(0, true);
        assert_eq!(abr.current_bitrate_kbps(), 6_000);

        // 15 clean ticks on a static desktop (1.2 Mbps < 55% of 6 Mbps): must NOT falsely ramp to 16 Mbps!
        for _ in 0..15 {
            let d = abr.on_sample(NetworkSample {
                rtt_ms: 60,
                loss_ppm: 0,
                is_relay: true,
                is_lan: false,
                client_queue_frames: Some(0),
                observed_rx_kbps: Some(1_200),
                peak_rx_kbps: None,
            });
            assert!(
                !d.changed,
                "idle screen must not trigger blind Relay ramp-up"
            );
        }
        assert_eq!(abr.current_bitrate_kbps(), 6_000);

        // Active motion using >55% of current budget with flat RTT probes up gently (+20%, max +2 Mbps)
        let d_up = abr.on_sample(NetworkSample {
            rtt_ms: 60,
            loss_ppm: 0,
            is_relay: true,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: Some(5_200),
            peak_rx_kbps: None,
        });
        assert!(d_up.changed);
        assert_eq!(d_up.target_bitrate_kbps, 7_200);
    }

    #[test]
    fn relay_manual_bitrate_cap_is_honored_at_startup() {
        let abr = AdaptiveBitrateController::new(12_000, true);
        assert_eq!(abr.current_bitrate_kbps(), 12_000);
        let abr_high = AdaptiveBitrateController::new(50_000, true);
        assert_eq!(abr_high.current_bitrate_kbps(), 20_000);
    }

    #[test]
    fn decode_queue_backoff_requires_consecutive_samples_and_a_cooldown() {
        let mut abr = AdaptiveBitrateController::new(40_000, false);
        let sample = |client_queue_frames| NetworkSample {
            rtt_ms: 10,
            loss_ppm: 0,
            is_relay: false,
            is_lan: false,
            client_queue_frames,
            observed_rx_kbps: None,
            peak_rx_kbps: None,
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
        let mut abr = AdaptiveBitrateController::new(0, true);
        let sample = |rtt_ms| NetworkSample {
            rtt_ms,
            loss_ppm: 0,
            is_relay: true,
            is_lan: false,
            client_queue_frames: None,
            observed_rx_kbps: None,
            peak_rx_kbps: None,
        };

        // Auto Relay starts conservatively at 6 Mbps; sustained queue bloat well below 2x RTT
        // (60ms -> 115ms) backs off cleanly, then probes gently upward after 8 calm ticks.
        assert_eq!(abr.current_bitrate_kbps(), 6_000);
        assert!(!abr.on_sample(sample(60)).changed);
        assert!(!abr.on_sample(sample(115)).changed);
        assert!(!abr.on_sample(sample(60)).changed);
        assert!(!abr.on_sample(sample(115)).changed);
        let mut backoff = abr.on_sample(sample(115));
        for _ in 0..4 {
            if backoff.changed {
                break;
            }
            backoff = abr.on_sample(sample(115));
        }
        assert!(backoff.changed);
        assert!(backoff.target_bitrate_kbps < 6_000);
        assert_eq!(backoff.fec_group_size, 4);
        let reduced = backoff.target_bitrate_kbps;
        for _ in 0..7 {
            assert!(!abr.on_sample(sample(60)).changed);
        }
        assert!(abr.on_sample(sample(60)).target_bitrate_kbps > reduced);
    }

    #[test]
    fn direct_burst_fec_expires_and_respects_congestion_and_relay() {
        let mut abr = AdaptiveBitrateController::new(40_000, false);
        let direct = NetworkSample {
            rtt_ms: 24,
            loss_ppm: 0,
            is_relay: false,
            is_lan: false,
            client_queue_frames: Some(0),
            observed_rx_kbps: None,
            peak_rx_kbps: None,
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
            is_lan: false,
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

    #[test]
    fn a_chosen_quality_is_a_ceiling_and_a_long_queue_drops_to_what_arrives() {
        let mut abr = AdaptiveBitrateController::for_stream_start(0, true, false, Some(200));
        abr.set_ceiling(8_000);
        assert_eq!(abr.current_bitrate_kbps(), 2_000);
        let sample = |rtt_ms, rx| NetworkSample {
            rtt_ms,
            loss_ppm: 0,
            is_relay: true,
            is_lan: false,
            client_queue_frames: None,
            observed_rx_kbps: Some(rx),
            peak_rx_kbps: None,
        };
        for _ in 0..200 {
            let now = abr.current_bitrate_kbps();
            abr.on_sample(sample(200, now));
        }
        assert_eq!(abr.current_bitrate_kbps(), 8_000);
        assert_eq!(abr.on_sample(sample(900, 2_000)).target_bitrate_kbps, 1_700);
        abr.set_ceiling(1_200);
        assert_eq!(abr.current_bitrate_kbps(), 1_200);
    }
}

use std::collections::VecDeque;

pub const FPS: u64 = 60;
pub const PRIMARY_OWD_US: u64 = 5_000;
pub const TRAIN_US: u64 = 4_000;
pub const JITTER_US: u64 = 2_000;
pub const HOLE_US: u64 = 200_000;
pub const OPPORTUNITIES: usize = 256;

pub fn capture_time(index: usize) -> u64 {
    index as u64 * 1_000_000 / FPS
}

#[derive(Clone, Copy, Debug)]
pub struct Scenario {
    pub loss_ppm: u32,
    pub delta_ms: u64,
    pub blackhole: bool,
    pub frames: usize,
    pub seed: u64,
}

impl Scenario {
    pub fn hole_start(self) -> u64 {
        capture_time(self.frames / 2)
    }

    pub fn blackholed(self, path: usize, now: u64) -> bool {
        self.blackhole
            && path == 0
            && (self.hole_start()..self.hole_start() + HOLE_US).contains(&now)
    }
}

/// Gilbert–Elliott with loss only in the bad state, stationary P(bad)=loss_ppm,
/// and mean bad run of four packet opportunities. Each direction/path has its own
/// process. Unused opportunities still advance that process so strategies share
/// the same exogenous sample at a given frame, slot, direction and path.
pub struct LossTrace {
    losses: [Vec<bool>; 4],
    seed: u64,
}

impl LossTrace {
    pub fn new(scenario: Scenario) -> Self {
        let stationary_loss = f64::from(scenario.loss_ppm) / 1_000_000.0;
        let recover = 0.25;
        let worsen = recover * stationary_loss / (1.0 - stationary_loss);
        let losses = std::array::from_fn(|i| {
            let mut state = scenario.seed ^ mix(i as u64 + 1);
            let mut draw = || {
                state = state.wrapping_add(0x9e3779b97f4a7c15);
                (mix(state) >> 11) as f64 / (1u64 << 53) as f64
            };
            let mut bad = draw() < stationary_loss;
            (0..(scenario.frames + 64) * OPPORTUNITIES)
                .map(|_| {
                    let lost = bad;
                    let sample = draw();
                    bad = if bad {
                        sample >= recover
                    } else {
                        sample < worsen
                    };
                    lost
                })
                .collect()
        });
        Self {
            losses,
            seed: scenario.seed,
        }
    }

    pub fn dropped(&self, path: usize, reverse: bool, frame: usize, slot: usize) -> bool {
        self.losses[2 * path + usize::from(reverse)][frame * OPPORTUNITIES + slot]
    }

    pub fn jitter(&self, path: usize, reverse: bool, frame: usize, slot: usize) -> u64 {
        let key = (frame * OPPORTUNITIES + slot) as u64;
        mix(self.seed ^ (key << 2) ^ (path * 2 + usize::from(reverse)) as u64) % (JITTER_US + 1)
    }
}

fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

pub const PEAK_WINDOW_US: u64 = 100_000;
pub const SECONDARY_CAP_BPS: u64 = 12_000_000;
const SECONDARY_CAP_BYTES: u64 = SECONDARY_CAP_BPS * PEAK_WINDOW_US / 8_000_000;
const DYNAMIC_RESERVE_BYTES: u64 = 117_000;

#[derive(Default)]
pub struct TrafficWindow {
    packets: VecDeque<(u64, u64)>,
    pub active_bytes: u64,
    pub peak_bytes: u64,
}

impl TrafficWindow {
    pub fn advance(&mut self, now: u64) {
        while let Some(&(then, bytes)) = self.packets.front() {
            if now - then < PEAK_WINDOW_US {
                break;
            }
            self.packets.pop_front();
            self.active_bytes -= bytes;
        }
    }

    pub fn allows(&self, bytes: u64, dynamic: bool) -> bool {
        // Reserve headroom for a future IDR even if the protection window is busy.
        let cap = if dynamic {
            SECONDARY_CAP_BYTES - DYNAMIC_RESERVE_BYTES
        } else {
            SECONDARY_CAP_BYTES
        };
        self.active_bytes + bytes <= cap
    }

    pub fn record(&mut self, now: u64, bytes: u64) {
        self.active_bytes += bytes;
        self.peak_bytes = self.peak_bytes.max(self.active_bytes);
        self.packets.push_back((now, bytes));
    }

    pub fn peak_mbps(&self) -> f64 {
        self.peak_bytes as f64 * 8.0 / PEAK_WINDOW_US as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gilbert_elliott_is_reproducible_bursty_and_independent() {
        let scenario = Scenario {
            loss_ppm: 20_000,
            delta_ms: 0,
            blackhole: false,
            frames: 1000,
            seed: 42,
        };
        let first = LossTrace::new(scenario);
        let second = LossTrace::new(scenario);
        assert_eq!(first.losses, second.losses);
        let primary = &first.losses[0];
        let drops = primary.iter().filter(|&&drop| drop).count();
        let repeats = primary.windows(2).filter(|pair| pair[0] && pair[1]).count();
        let overlap = primary
            .iter()
            .zip(&first.losses[2])
            .filter(|(a, b)| **a && **b)
            .count();
        assert!((0.017..0.023).contains(&(drops as f64 / primary.len() as f64)));
        assert!((0.70..0.80).contains(&(repeats as f64 / drops as f64)));
        assert!(overlap < drops / 12);
    }

    #[test]
    fn quota_and_peak_use_a_half_open_window() {
        let mut window = TrafficWindow::default();
        window.record(10, 50_000);
        window.advance(PEAK_WINDOW_US + 9);
        assert!(!window.allows(1, true));
        assert!(window.allows(100_000, false));
        window.record(PEAK_WINDOW_US + 9, 100_000);
        assert!(!window.allows(1, false));
        assert_eq!(window.peak_mbps(), 12.0);
        window.advance(PEAK_WINDOW_US + 10);
        assert_eq!(window.active_bytes, 100_000);
    }
}

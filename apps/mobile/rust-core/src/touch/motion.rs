//! Relative motion for one finger stroke, matching Apple's macOS trackpad
//! `IOHIDParametricAcceleration` (`HIDAccelCurves` at `com.apple.trackpad.scaling = 1.0`,
//! `ReportInterval = 8000 us` / `125 Hz`). Lifting the finger ends all motion immediately.

const L: f32 = 60293.0 / 65536.0;
const P: f32 = 75366.0 / 65536.0;
const C: f32 = 11796.0 / 65536.0;
const T1: f32 = 7.0;
const T2: f32 = 16.0;
// C1-continuous tangent segment [T1, T2] and parabolic-root segment (T2, inf):
const G_T1: f32 = L * T1 + (P * T1) * (P * T1) + (C * T1) * (C * T1) * (C * T1);
const M0: f32 = L + 2.0 * T1 * P * P + 3.0 * T1 * T1 * C * C * C;
const B0: f32 = G_T1 - M0 * T1;
const Y_T2: f32 = M0 * T2 + B0;
const M1: f32 = 2.0 * Y_T2 * M0;
const B1: f32 = Y_T2 * Y_T2 - M1 * T2;

const PT_PER_INCH: f32 = 155.0;
const REPORT_HZ: f32 = 125.0;
const REF_FPS: f32 = 67.0;
const MAC_DPI: f32 = 96.0;
const MAC_REF_LONG_EDGE: f32 = 1512.0;

fn apple_gain_mac_points(speed_pt_per_sec: f32) -> f32 {
    if speed_pt_per_sec <= 1e-4 {
        return (MAC_DPI / PT_PER_INCH) * L;
    }
    let v = (speed_pt_per_sec / PT_PER_INCH) * (REF_FPS / REPORT_HZ);
    let fv_over_v = if v <= T1 {
        L + (P * P) * v + (C * C * C) * (v * v)
    } else if v <= T2 {
        (M0 * v + B0) / v
    } else {
        (M1 * v + B1).sqrt() / v
    };
    (MAC_DPI / PT_PER_INCH) * fv_over_v
}

#[derive(Debug, Clone)]
pub(super) struct PointerMotion {
    last_ms: u64,
    previous: (f32, f32),
    speed: Option<f32>,
    remainder: (f32, f32),
}

impl PointerMotion {
    pub(super) fn new(down_ms: u64) -> Self {
        Self {
            last_ms: down_ms,
            previous: (0.0, 0.0),
            speed: None,
            remainder: (0.0, 0.0),
        }
    }

    pub(super) fn note_rest(&mut self, now_ms: u64) {
        self.last_ms = now_ms;
    }

    pub(super) fn translate(
        &mut self,
        delta: (f32, f32),
        now_ms: u64,
        long_edge: u16,
        sensitivity: f32,
    ) -> (i16, i16) {
        let (dx, dy) = delta;
        let elapsed = now_ms.saturating_sub(self.last_ms);
        self.last_ms = now_ms;
        let step = dx.hypot(dy);
        if step == 0.0 {
            return (0, 0);
        }
        let reversed = dx * self.previous.0 + dy * self.previous.1 < 0.0;
        self.previous = delta;
        let instant = step * 1000.0 / elapsed.max(3) as f32;

        let speed = match self.speed {
            previous if reversed || elapsed >= 80 => {
                if previous.is_some_and(|v| v > 120.0) {
                    self.remainder = (0.0, 0.0);
                }
                instant
            }
            previous if elapsed == 0 => previous.unwrap_or(0.0),
            Some(previous) => {
                let tau = if instant < previous { 6.0 } else { 10.0 };
                let alpha = 1.0 - (-(elapsed as f32) / tau).exp();
                previous + alpha * (instant - previous)
            }
            None => instant,
        };
        self.speed = Some(speed);

        let res_scale = (f32::from(long_edge) / MAC_REF_LONG_EDGE).clamp(0.5, 3.0);
        let gain = sensitivity * res_scale * apple_gain_mac_points(speed);
        (
            quantize(dx * gain, &mut self.remainder.0),
            quantize(dy * gain, &mut self.remainder.1),
        )
    }
}

fn quantize(delta: f32, remainder: &mut f32) -> i16 {
    let total = delta + *remainder;
    let whole = total.round_ties_even();
    *remainder = total - whole;
    whole as i16
}

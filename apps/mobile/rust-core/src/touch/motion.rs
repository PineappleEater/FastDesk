//! Relative motion for one finger stroke. Filter the gain only. Each input
//! delta is delivered immediately and lifting the finger ends all motion.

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

    pub(super) fn linear(&mut self, delta: (f32, f32), gain: f32) -> (i16, i16) {
        (
            quantize(delta.0 * gain, &mut self.remainder.0),
            quantize(delta.1 * gain, &mut self.remainder.1),
        )
    }

    pub(super) fn translate(
        &mut self,
        delta: (f32, f32),
        now_ms: u64,
        long_edge: u16,
        dragging: bool,
        sensitivity: f32,
    ) -> (i16, i16) {
        let (dx, dy) = delta;
        let elapsed = now_ms.saturating_sub(self.last_ms);
        self.last_ms = now_ms;
        let reversed = dx * self.previous.0 + dy * self.previous.1 < 0.0;
        self.previous = delta;
        let instant = dx.hypot(dy) * 1000.0 / elapsed.max(4) as f32;
        // Time-based smoothing makes the response comparable at 60 and 120 Hz.
        // Brake faster than we accelerate. Never carry a flick into a correction.
        let speed = match self.speed {
            previous if reversed || elapsed >= 80 => {
                // Start fine correction without any fractional overshoot from
                // a flick. Keep accumulating very slow sub-pixel steps.
                const CORRECTION_SPEED: f32 = 100.0;
                if previous.is_some_and(|v| v > CORRECTION_SPEED) {
                    self.remainder = (0.0, 0.0);
                }
                instant.min(CORRECTION_SPEED)
            }
            previous if elapsed == 0 => previous.unwrap_or(0.0),
            Some(previous) => {
                let tau = if instant < previous { 10.0 } else { 24.0 };
                let alpha = 1.0 - (-(elapsed as f32) / tau).exp();
                (previous + alpha * (instant - previous)).min(instant * 1.35)
            }
            None => instant,
        };
        self.speed = Some(speed);

        // Slow motion stays precise even on a 4K desktop. At high speed aim
        // for a long-edge traversal in roughly one phone-width stroke.
        let fast = (f32::from(long_edge) / 285.0).clamp(4.0, 12.0);
        let v = (speed - 50.0).max(0.0) / 540.0;
        let blend = v * v / (1.0 + v * v);
        let boost = if dragging { 0.55 } else { 1.0 };
        let gain = sensitivity * (0.8 + (fast - 0.8) * blend * boost);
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

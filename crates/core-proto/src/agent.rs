//! Coordinate-only metadata for native focus animation. Each component is a
//! fraction of the active stream in units of 1/65535. Never include pixels here.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentFocusRoi {
    #[serde(default)]
    pub x: u16,
    #[serde(default)]
    pub y: u16,
    #[serde(default)]
    pub w: u16,
    #[serde(default)]
    pub h: u16,
    #[serde(default)]
    pub step_label: String,
    #[serde(default)]
    pub requires_confirm: bool,
}

impl AgentFocusRoi {
    pub fn from_native(value: &Value) -> Option<Self> {
        let n = |key: &str| {
            value
                .get(key)?
                .as_f64()
                .filter(|x| (0.0..=1.0).contains(x))
                .map(|x| (x * 65535.).round() as u16)
        };
        let x = n("x")?;
        let y = n("y")?;
        let result = Self {
            x,
            y,
            w: n("w")?.min(u16::MAX - x),
            h: n("h")?.min(u16::MAX - y),
            step_label: value
                .get("step_label")?
                .as_str()?
                .chars()
                .take(96)
                .collect(),
            requires_confirm: value
                .get("requires_confirm")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        };
        result.native().map(|_| result)
    }

    pub fn native(&self) -> Option<Value> {
        if self.w == 0
            || self.h == 0
            || self.x.checked_add(self.w).is_none()
            || self.y.checked_add(self.h).is_none()
            || self.step_label.len() > 384
        {
            return None;
        }
        let f = |n: u16| f64::from(n) / 65535.;
        Some(
            json!({"x":f(self.x),"y":f(self.y),"w":f(self.w),"h":f(self.h),
            "step_label":self.step_label,"requires_confirm":self.requires_confirm}),
        )
    }
}

/// Reliable priority stop followed by the big-endian action sequence.
pub const MAGIC_TAKEOVER: u8 = 0xf8;

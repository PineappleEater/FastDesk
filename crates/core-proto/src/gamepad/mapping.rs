//! Raw joystick mappings and per-slot state coalescing for Core gamepad clients.

use std::fmt;
use std::time::Duration;

use super::GamepadState;

/// Position-based face button names and the stable Core button mask.
pub mod buttons {
    pub const DPAD_UP: u32 = 1 << 0;
    pub const DPAD_DOWN: u32 = 1 << 1;
    pub const DPAD_LEFT: u32 = 1 << 2;
    pub const DPAD_RIGHT: u32 = 1 << 3;
    pub const START: u32 = 1 << 4;
    pub const BACK: u32 = 1 << 5;
    pub const LEFT_STICK: u32 = 1 << 6;
    pub const RIGHT_STICK: u32 = 1 << 7;
    pub const LEFT_SHOULDER: u32 = 1 << 8;
    pub const RIGHT_SHOULDER: u32 = 1 << 9;
    pub const GUIDE: u32 = 1 << 10;
    pub const TOUCHPAD: u32 = 1 << 11;
    pub const A: u32 = 1 << 12;
    pub const B: u32 = 1 << 13;
    pub const X: u32 = 1 << 14;
    pub const Y: u32 = 1 << 15;
    /// SDL's first auxiliary button. The physical label varies by device.
    pub const MISC1: u32 = 1 << 16;
    pub const SHARE: u32 = MISC1;
    pub const PADDLE1: u32 = 1 << 17;
    pub const PADDLE2: u32 = 1 << 18;
    pub const PADDLE3: u32 = 1 << 19;
    pub const PADDLE4: u32 = 1 << 20;
    pub const ALL: u32 = (PADDLE4 << 1) - 1;
}

const DATABASE: &str = include_str!("gamecontrollerdb.txt");
const BUTTON_COUNT: usize = buttons::ALL.count_ones() as usize;

/// A complete snapshot indexed in the SDL raw joystick order for this mapping.
/// Axes use the full i16 range and hats are bitmasks (up/right/down/left = 1/2/4/8).
#[derive(Clone, Copy, Debug)]
pub struct RawGamepad<'a> {
    pub axes: &'a [i16],
    pub buttons: &'a [bool],
    pub hats: &'a [u8],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AxisRange {
    Full,
    Positive,
    Negative,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Source {
    Button(u8),
    Hat(u8, u8),
    Axis(u8, AxisRange, bool),
}

impl Source {
    fn parse(value: &str) -> Option<Self> {
        if let Some(index) = value.strip_prefix('b') {
            return Some(Self::Button(parse_index(index)?));
        }
        if let Some(hat) = value.strip_prefix('h') {
            let (index, mask) = hat.split_once('.')?;
            let mask = parse_index(mask)?;
            return matches!(mask, 1 | 2 | 4 | 8).then_some(Self::Hat(parse_index(index)?, mask));
        }
        let (range, axis) = if let Some(axis) = value.strip_prefix('+') {
            (AxisRange::Positive, axis)
        } else if let Some(axis) = value.strip_prefix('-') {
            (AxisRange::Negative, axis)
        } else {
            (AxisRange::Full, value)
        };
        let axis = axis.strip_prefix('a')?;
        let (index, inverted) = match axis.strip_suffix('~') {
            Some(index) => (index, true),
            None => (axis, false),
        };
        Some(Self::Axis(parse_index(index)?, range, inverted))
    }

    fn level(self, raw: RawGamepad<'_>, stick: bool) -> Option<f32> {
        match self {
            Self::Button(index) => Some(f32::from(u8::from(*raw.buttons.get(usize::from(index))?))),
            Self::Hat(index, mask) => {
                let pressed = raw.hats.get(usize::from(index))? & mask != 0;
                Some(f32::from(u8::from(pressed)))
            }
            Self::Axis(index, range, inverted) => {
                let value = signed_axis(*raw.axes.get(usize::from(index))?);
                let magnitude = match range {
                    AxisRange::Full => {
                        let signed = if inverted { -value } else { value };
                        return Some(if stick { signed } else { signed * 0.5 + 0.5 });
                    }
                    AxisRange::Positive if value >= 0.0 => value,
                    AxisRange::Negative if value <= 0.0 => -value,
                    _ => return Some(0.0),
                };
                Some(if inverted { 1.0 - magnitude } else { magnitude })
            }
        }
    }
}

fn parse_index(value: &str) -> Option<u8> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn signed_axis(raw: i16) -> f32 {
    if raw < 0 {
        f32::from(raw) / 32_768.0
    } else {
        f32::from(raw) / 32_767.0
    }
}

enum Destination {
    Button(u32),
    Stick(usize),
    Trigger(usize),
}

impl Destination {
    fn parse(name: &str) -> Option<Self> {
        use buttons::*;

        let bit = match name {
            "dpup" => DPAD_UP,
            "dpdown" => DPAD_DOWN,
            "dpleft" => DPAD_LEFT,
            "dpright" => DPAD_RIGHT,
            "start" => START,
            "back" => BACK,
            "leftstick" => LEFT_STICK,
            "rightstick" => RIGHT_STICK,
            "leftshoulder" => LEFT_SHOULDER,
            "rightshoulder" => RIGHT_SHOULDER,
            "guide" => GUIDE,
            "touchpad" => TOUCHPAD,
            "a" => A,
            "b" => B,
            "x" => X,
            "y" => Y,
            "misc1" => MISC1,
            "paddle1" => PADDLE1,
            "paddle2" => PADDLE2,
            "paddle3" => PADDLE3,
            "paddle4" => PADDLE4,
            "leftx" => return Some(Self::Stick(0)),
            "lefty" => return Some(Self::Stick(1)),
            "rightx" => return Some(Self::Stick(2)),
            "righty" => return Some(Self::Stick(3)),
            "lefttrigger" => return Some(Self::Trigger(0)),
            "righttrigger" => return Some(Self::Trigger(1)),
            _ => return None,
        };
        Some(Self::Button(bit))
    }
}

/// An SDL mapping using the exact device GUID and optionally a platform name.
#[derive(Clone, Debug)]
pub struct GamepadMapping<'a> {
    guid: &'a str,
    name: &'a str,
    platform: Option<&'a str>,
    buttons: [Option<Source>; BUTTON_COUNT],
    sticks: [Option<Source>; 4],
    triggers: [Option<Source>; 2],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MappingError {
    MissingIdentity,
    MissingBindings,
    DuplicateBinding,
    InvalidBinding,
    UnsupportedBinding,
}

impl fmt::Display for MappingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::MissingIdentity => "expected a 32-digit hex GUID and a device name",
            Self::MissingBindings => "no gamepad controls mapped",
            Self::DuplicateBinding => "duplicate gamepad binding or platform",
            Self::InvalidBinding => "invalid gamepad binding",
            Self::UnsupportedBinding => "unsupported SDL mapping field or output range",
        })
    }
}

impl std::error::Error for MappingError {}

impl<'a> GamepadMapping<'a> {
    /// Parse one SDL database row. Reject unsupported fields and output ranges so
    /// a mapping cannot silently select the wrong controls. The common raw inputs
    /// are buttons, cardinal hat bits, full axes and signed input half-axes.
    pub fn parse(line: &'a str) -> Result<Self, MappingError> {
        let mut fields = line.trim().split(',');
        let guid = fields.next().ok_or(MappingError::MissingIdentity)?;
        let name = fields.next().ok_or(MappingError::MissingIdentity)?;
        if guid.len() != 32 || !guid.bytes().all(|byte| byte.is_ascii_hexdigit()) || name.is_empty()
        {
            return Err(MappingError::MissingIdentity);
        }
        let mut mapping = Self {
            guid,
            name,
            platform: None,
            buttons: [None; BUTTON_COUNT],
            sticks: [None; 4],
            triggers: [None; 2],
        };
        let mut has_binding = false;
        for field in fields.filter(|field| !field.is_empty()) {
            let (key, value) = field.split_once(':').ok_or(MappingError::InvalidBinding)?;
            if key == "platform" {
                if value.is_empty() {
                    return Err(MappingError::InvalidBinding);
                }
                if mapping.platform.replace(value).is_some() {
                    return Err(MappingError::DuplicateBinding);
                }
                continue;
            }
            let destination = Destination::parse(key).ok_or(MappingError::UnsupportedBinding)?;
            let source = Source::parse(value).ok_or(MappingError::InvalidBinding)?;
            let binding = match destination {
                Destination::Button(bit) => &mut mapping.buttons[bit.trailing_zeros() as usize],
                Destination::Stick(index) => {
                    if matches!(
                        source,
                        Source::Axis(_, AxisRange::Positive | AxisRange::Negative, _)
                    ) {
                        return Err(MappingError::UnsupportedBinding);
                    }
                    &mut mapping.sticks[index]
                }
                Destination::Trigger(index) => &mut mapping.triggers[index],
            };
            if binding.replace(source).is_some() {
                return Err(MappingError::DuplicateBinding);
            }
            has_binding = true;
        }
        if !has_binding {
            return Err(MappingError::MissingBindings);
        }
        Ok(mapping)
    }

    pub fn guid(&self) -> &'a str {
        self.guid
    }

    pub fn name(&self) -> &'a str {
        self.name
    }

    pub fn platform(&self) -> Option<&'a str> {
        self.platform
    }

    /// Map a snapshot and apply radial stick and scalar trigger dead zones.
    /// An undersized raw snapshot is rejected instead of synthesizing input.
    /// Sticks use the SDL sign convention (up/left is negative).
    pub fn normalize(
        &self,
        raw: RawGamepad<'_>,
        slot: u8,
        dead_zones: DeadZones,
    ) -> Option<GamepadState> {
        let mut buttons = 0;
        for (index, source) in self.buttons.iter().enumerate() {
            if let Some(source) = source {
                if source.level(raw, false)? > 0.5 {
                    buttons |= 1 << index;
                }
            }
        }
        let mut sticks = [0.0; 4];
        for (value, source) in sticks.iter_mut().zip(self.sticks) {
            if let Some(source) = source {
                *value = source.level(raw, true)?;
            }
        }
        let mut triggers = [0; 2];
        for (value, source) in triggers.iter_mut().zip(self.triggers) {
            if let Some(source) = source {
                *value =
                    (rescale(source.level(raw, false)?, dead_zones.trigger) * 255.0).round() as u8;
            }
        }
        let [lx, ly, rx, ry] = sticks;
        let (lx, ly) = apply_stick_dead_zone(lx, ly, dead_zones.stick);
        let (rx, ry) = apply_stick_dead_zone(rx, ry, dead_zones.stick);
        let [left_trigger, right_trigger] = triggers;
        Some(GamepadState {
            slot,
            buttons,
            left_trigger,
            right_trigger,
            lx,
            ly,
            rx,
            ry,
            ..Default::default()
        })
    }
}

/// Match an embedded row by complete SDL GUID and platform. HID layouts for
/// other platforms, transports and firmware variants require their own mapping.
pub fn find_builtin(guid: &str, platform: &str) -> Option<GamepadMapping<'static>> {
    DATABASE
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| GamepadMapping::parse(line).ok())
        .find(|mapping| {
            mapping.guid.eq_ignore_ascii_case(guid)
                && mapping
                    .platform
                    .is_some_and(|value| value.eq_ignore_ascii_case(platform))
        })
}

/// Normalized dead-zone thresholds, where 0.0 disables the corresponding zone.
#[derive(Clone, Copy, Debug)]
pub struct DeadZones {
    stick: f32,
    trigger: f32,
}

impl DeadZones {
    pub fn new(stick: f32, trigger: f32) -> Option<Self> {
        ((0.0..1.0).contains(&stick) && (0.0..1.0).contains(&trigger))
            .then_some(Self { stick, trigger })
    }
}

impl Default for DeadZones {
    fn default() -> Self {
        Self {
            stick: 0.08,
            trigger: 0.03,
        }
    }
}

fn rescale(value: f32, dead_zone: f32) -> f32 {
    ((value - dead_zone) / (1.0 - dead_zone)).clamp(0.0, 1.0)
}

fn apply_stick_dead_zone(x: f32, y: f32, dead_zone: f32) -> (i16, i16) {
    let magnitude = x.hypot(y);
    if magnitude <= dead_zone {
        return (0, 0);
    }
    let gain = rescale(magnitude, dead_zone) / magnitude;
    (encode_stick(x * gain), encode_stick(y * gain))
}

fn encode_stick(value: f32) -> i16 {
    let scale = if value < 0.0 { 32_768.0 } else { 32_767.0 };
    (value * scale).round() as i16
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnalogRate {
    Hz120,
    Hz250,
}

impl AnalogRate {
    fn interval(self) -> Duration {
        match self {
            Self::Hz120 => Duration::from_nanos(8_333_334),
            Self::Hz250 => Duration::from_millis(4),
        }
    }
}

/// Own one coalescer for each arrived slot until it disconnects. Use durations
/// from the same monotonic clock origin for reports and deadline polling.
pub struct GamepadCoalescer {
    interval: Duration,
    sent: GamepadState,
    sent_at: Option<Duration>,
    pending: Option<GamepadState>,
    next_sequence: u16,
}

impl GamepadCoalescer {
    pub fn new(slot: u8, rate: AnalogRate) -> Option<Self> {
        (slot < 4).then(|| Self {
            interval: rate.interval(),
            sent: GamepadState {
                slot,
                ..Default::default()
            },
            sent_at: None,
            pending: None,
            next_sequence: 0,
        })
    }

    /// Publish button edges immediately, including releases, and collapse analog
    /// changes within the send interval to the latest sample. Only emitted
    /// reports consume a sequence number.
    pub fn submit(&mut self, mut state: GamepadState, now: Duration) -> Option<GamepadState> {
        if state.slot != self.sent.slot {
            return None;
        }
        state.seq = self.sent.seq;
        state.client_ts_ms = self.sent.client_ts_ms;
        if state == self.sent {
            self.pending = None;
            return None;
        }
        state.client_ts_ms = now.as_millis() as u32;
        let immediate = state.buttons != self.sent.buttons || state.flags != self.sent.flags;
        self.pending = Some(state);
        if immediate {
            return self.emit(now);
        }
        self.flush(now)
    }

    /// The next pending analog send, if any. A caller should arm a timer so that
    /// the last changed sample can be sent even after hardware events stop.
    pub fn next_deadline(&self) -> Option<Duration> {
        self.pending?;
        Some(
            self.sent_at
                .unwrap_or_default()
                .saturating_add(self.interval),
        )
    }

    pub fn flush(&mut self, now: Duration) -> Option<GamepadState> {
        if self.sent_at.is_none() || now >= self.next_deadline()? {
            return self.emit(now);
        }
        None
    }

    fn emit(&mut self, now: Duration) -> Option<GamepadState> {
        let mut state = self.pending.take()?;
        state.seq = self.next_sequence;
        self.next_sequence = self.next_sequence.wrapping_add(1);
        self.sent = state;
        self.sent_at = Some(now);
        Some(state)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const GUID: &str = "0123456789abcdef0123456789abcdef";

    fn mapping(bindings: &str) -> String {
        format!("{GUID},Synthetic,{bindings}")
    }

    #[test]
    fn all_builtin_rows_parse_and_match_only_the_complete_guid_and_platform() {
        let mut identities = HashSet::new();
        for line in DATABASE.lines().filter(|line| !line.starts_with('#')) {
            let entry = GamepadMapping::parse(line).unwrap();
            let platform = entry.platform().unwrap();
            assert!(identities.insert((entry.guid(), platform)));
            assert_eq!(
                find_builtin(&entry.guid().to_ascii_uppercase(), platform)
                    .unwrap()
                    .name(),
                entry.name()
            );
        }
        assert_eq!(identities.len(), 17);
        assert!(find_builtin("030000005e0400008e02000000000000", "Linux").is_none());
        assert!(find_builtin("030000005e0400008e02000000000001", "Windows").is_none());
        assert_eq!(
            find_builtin("050000007e05000009200000ff070000", "Mac OS X")
                .unwrap()
                .name(),
            "Nintendo Switch Pro Controller"
        );
    }

    #[test]
    fn rejects_bad_and_unsupported_mappings() {
        for (bindings, error) in [
            ("", MappingError::MissingBindings),
            ("platform:Linux,", MappingError::MissingBindings),
            ("a:b0,a:b1,", MappingError::DuplicateBinding),
            (
                "a:b0,platform:Linux,platform:Windows,",
                MappingError::DuplicateBinding,
            ),
            ("a:b256,", MappingError::InvalidBinding),
            ("a:b+0,", MappingError::InvalidBinding),
            ("a:h0.0,", MappingError::InvalidBinding),
            ("a:h0.3,", MappingError::InvalidBinding),
            ("a:h0.1x,", MappingError::InvalidBinding),
            ("a:a0~~,", MappingError::InvalidBinding),
            ("a:,", MappingError::InvalidBinding),
            ("a:b0,platform:,", MappingError::InvalidBinding),
            ("+leftx:a0,", MappingError::UnsupportedBinding),
            ("leftx:-a0,", MappingError::UnsupportedBinding),
            ("special:b0,", MappingError::UnsupportedBinding),
            ("a:b0,crc:1234,", MappingError::UnsupportedBinding),
        ] {
            assert_eq!(
                GamepadMapping::parse(&mapping(bindings)).unwrap_err(),
                error,
                "{bindings}"
            );
        }
        assert_eq!(
            GamepadMapping::parse("xinput,Generic,a:b0,").unwrap_err(),
            MappingError::MissingIdentity
        );
    }

    #[test]
    fn real_xbox_row_maps_hat_diagonals_and_split_triggers() {
        let mapping = find_builtin("030000005e0400008e02000000000000", "Windows").unwrap();
        let mut buttons = [false; 10];
        buttons[0] = true;
        buttons[8] = true;
        for (trigger, left_trigger, right_trigger) in
            [(0, 0, 0), (i16::MAX, 255, 0), (i16::MIN, 0, 255)]
        {
            let axes = [i16::MIN, 0, trigger, 0, i16::MAX];
            let snapshot = mapping
                .normalize(
                    RawGamepad {
                        axes: &axes,
                        buttons: &buttons,
                        hats: &[3],
                    },
                    2,
                    DeadZones::default(),
                )
                .unwrap();
            assert_eq!(
                snapshot,
                GamepadState {
                    slot: 2,
                    buttons: buttons::A
                        | buttons::LEFT_STICK
                        | buttons::DPAD_UP
                        | buttons::DPAD_RIGHT,
                    left_trigger,
                    right_trigger,
                    lx: i16::MIN,
                    ry: i16::MAX,
                    ..Default::default()
                }
            );
        }
    }

    #[test]
    fn real_switch_and_sony_rows_preserve_button_and_axis_meaning() {
        let switch = find_builtin("030000007e0500000920000000000000", "Windows").unwrap();
        let sony = find_builtin("030000004c050000e60c000000000000", "Windows").unwrap();
        let mut buttons = [false; 15];
        buttons[1] = true;
        buttons[6] = true;
        buttons[13] = true;
        let raw = RawGamepad {
            axes: &[0, 0, 0, i16::MIN, i16::MAX, 0],
            buttons: &buttons,
            hats: &[0],
        };
        let switch = switch.normalize(raw, 0, DeadZones::default()).unwrap();
        assert_eq!(switch.buttons, buttons::B | buttons::SHARE);
        assert_eq!((switch.left_trigger, switch.right_trigger), (255, 0));
        let sony = sony.normalize(raw, 1, DeadZones::default()).unwrap();
        assert_eq!(sony.buttons, buttons::A | buttons::TOUCHPAD);
        assert_eq!((sony.left_trigger, sony.right_trigger), (0, 255));
    }

    #[test]
    fn inversion_dead_zones_and_incomplete_reports() {
        let text = mapping("leftx:a0,lefty:a1~,lefttrigger:a2,righttrigger:-a3,a:+a4,");
        let mapping = GamepadMapping::parse(&text).unwrap();
        let dead_zones = DeadZones::new(0.1, 0.1).unwrap();
        let sample = |axes: &[i16]| {
            mapping.normalize(
                RawGamepad {
                    axes,
                    buttons: &[],
                    hats: &[],
                },
                0,
                dead_zones,
            )
        };
        assert!(DeadZones::new(f32::NAN, 0.0).is_none());
        assert!(DeadZones::new(0.0, 1.0).is_none());
        assert!(sample(&[0, 0, 0, 0]).is_none());
        assert_eq!(
            sample(&[2_000, 2_000, -30_000, 500, 8_000]),
            Some(GamepadState::default())
        );

        let state = sample(&[0, i16::MIN, i16::MAX, i16::MIN, i16::MAX]).unwrap();
        assert_eq!(state.ly, i16::MAX);
        assert_eq!((state.left_trigger, state.right_trigger), (255, 255));
        assert_eq!(state.buttons, buttons::A);

        let state = sample(&[3_000, 3_000, i16::MIN, 0, -20_000]).unwrap();
        assert!(state.lx > 0);
        assert_eq!(state.lx, -state.ly);
        assert_eq!(state.buttons, 0);
    }

    #[test]
    fn synthetic_fast_analog_reports_coalesce_at_both_rates_and_idle_stays_silent() {
        let text = mapping("leftx:a0,lefttrigger:+a1,");
        let mapping = GamepadMapping::parse(&text).unwrap();
        for (rate, expected_in_second) in [(AnalogRate::Hz120, 120), (AnalogRate::Hz250, 250)] {
            let mut coalescer = GamepadCoalescer::new(0, rate).unwrap();
            let mut sent = 0;
            for tick in 0..1_000 {
                let axes = [8_000 + tick * 12, 5_000 + tick * 12];
                let state = mapping
                    .normalize(
                        RawGamepad {
                            axes: &axes,
                            buttons: &[],
                            hats: &[],
                        },
                        0,
                        DeadZones::default(),
                    )
                    .unwrap();
                let now = Duration::from_millis(tick as u64);
                if let Some(report) = coalescer.submit(state, now) {
                    assert_eq!(report.seq, sent);
                    sent += 1;
                }
                // Mirror a timer between controller reports. With 1 ms input
                // spacing, the next deadline can fall between samples at 120 Hz.
                if let Some(deadline) = coalescer.next_deadline() {
                    if deadline < now + Duration::from_millis(1) {
                        assert_eq!(coalescer.flush(deadline).unwrap().seq, sent);
                        sent += 1;
                    }
                }
            }
            assert_eq!(sent, expected_in_second, "{rate:?}");
            if let Some(deadline) = coalescer.next_deadline() {
                let report = coalescer.flush(deadline).unwrap();
                assert_eq!(report.client_ts_ms, 999);
            }
            let idle = Duration::from_secs(2);
            assert!(coalescer.flush(idle).is_none());
            let neutral = GamepadState::default();
            assert!(coalescer.submit(neutral, idle).is_some());
            for tick in 0..1_000 {
                let now = idle + Duration::from_millis(tick);
                assert!(coalescer.submit(neutral, now).is_none());
                assert!(coalescer.flush(now).is_none());
            }
        }
    }

    #[test]
    fn button_edges_bypass_analog_timer_and_use_latest_snapshot() {
        let mut coalescer = GamepadCoalescer::new(0, AnalogRate::Hz250).unwrap();
        let at = Duration::from_millis;
        let mut state = GamepadState::default();
        assert!(coalescer.submit(state, at(0)).is_none());
        state.lx = 10_000;
        assert_eq!(coalescer.submit(state, at(0)).unwrap().seq, 0);
        state.lx = 16_000;
        assert!(coalescer.submit(state, at(1)).is_none());
        assert_eq!(coalescer.next_deadline(), Some(at(4)));
        state.lx = 22_000;
        state.buttons = buttons::B;
        let edge = coalescer.submit(state, at(2)).unwrap();
        assert_eq!((edge.seq, edge.buttons, edge.lx), (1, buttons::B, 22_000));
        state.buttons = 0;
        let edge = coalescer.submit(state, at(3)).unwrap();
        assert_eq!((edge.seq, edge.buttons, edge.client_ts_ms), (2, 0, 3));
        assert!(coalescer.flush(at(4)).is_none());
        assert!(coalescer.next_deadline().is_none());
    }

    #[test]
    fn flushes_last_sample_and_discards_a_reverted_pending_state() {
        let mut coalescer = GamepadCoalescer::new(3, AnalogRate::Hz250).unwrap();
        let at = Duration::from_millis;
        let state = |lx| GamepadState {
            slot: 3,
            lx,
            ..Default::default()
        };
        assert!(coalescer.submit(state(10_000), at(0)).is_some());
        assert!(coalescer.submit(state(20_000), at(1)).is_none());
        assert!(coalescer.submit(state(10_000), at(2)).is_none());
        assert!(coalescer.flush(at(4)).is_none());
        assert!(coalescer.submit(state(30_000), at(4)).is_some());
        assert!(coalescer.submit(state(15_000), at(5)).is_none());
        assert!(coalescer.submit(state(17_000), at(6)).is_none());
        assert!(coalescer.flush(at(7)).is_none());
        let sent = coalescer.flush(at(8)).unwrap();
        assert_eq!((sent.seq, sent.lx, sent.client_ts_ms), (2, 17_000, 6));
        assert!(coalescer.submit(GamepadState::default(), at(8)).is_none());
        assert!(GamepadCoalescer::new(4, AnalogRate::Hz250).is_none());
    }

    #[test]
    fn sequence_and_timestamp_wrap_on_emitted_states() {
        let mut coalescer = GamepadCoalescer::new(0, AnalogRate::Hz250).unwrap();
        coalescer.next_sequence = u16::MAX;
        let first = GamepadState {
            buttons: buttons::A,
            ..Default::default()
        };
        let at_wrap = u64::from(u32::MAX);
        let report = coalescer
            .submit(first, Duration::from_millis(at_wrap))
            .unwrap();
        assert_eq!((report.seq, report.client_ts_ms), (u16::MAX, u32::MAX));
        let report = coalescer
            .submit(GamepadState::default(), Duration::from_millis(at_wrap + 1))
            .unwrap();
        assert_eq!((report.seq, report.client_ts_ms), (0, 0));
    }
}

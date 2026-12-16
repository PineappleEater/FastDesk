//! Negotiated Core v1 gamepad payloads. Wire integers are big endian.
//! Each slot incarnation gets a new nonzero tag; an old datagram cannot press
//! buttons on a newly attached device. The two-byte FD/kind envelope is extra.
use bytes::Bytes;
mod link;
pub mod mapping;
pub(crate) use link::Feedback;
pub use link::GamepadClient;

/// One bounded, nonblocking backend instance per authenticated connection.
/// The host sends a neutral state before unplug, including timeout and Drop.
pub trait VirtualGamepadBackend: Send + 'static {
    fn arrive(&mut self, a: GamepadArrival) -> Result<(), String>;
    fn inject(&mut self, s: GamepadState) -> Result<(), String>;
    fn unplug(&mut self, slot: u8);
    fn poll_rumble(&mut self) -> Option<GamepadRumble>;
}

pub const STATE: u8 = 6;
pub const RUMBLE: u8 = 7;
pub const MAGIC: u8 = 0xfd;
pub const SLOTS: usize = 4;
pub const MOTORS: u16 = 1;
pub const TRIGGER_MOTORS: u16 = 2;
pub const WATCHDOG_MS: u64 = 1500;
pub(crate) const STREAM_MAGIC: u8 = 0xf9;
pub(crate) const ARRIVAL: u8 = 1;
pub(crate) const DISCONNECT: u8 = 2;
pub(crate) const REFRESH: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GamepadKind {
    Xbox360 = 1,
    DualShock4 = 2,
    DualSense = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GamepadArrival {
    pub slot: u8,
    pub kind: GamepadKind,
    pub capabilities: u16,
    pub tag: u8,
}

impl GamepadArrival {
    pub fn encode(self) -> Option<[u8; 6]> {
        let [hi, lo] = self.capabilities.to_be_bytes();
        (valid_slot(self.slot, self.tag) && self.capabilities & !0x1f == 0).then_some([
            ARRIVAL,
            self.slot,
            self.tag,
            self.kind as u8,
            hi,
            lo,
        ])
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let &[ARRIVAL, slot, tag, kind, hi, lo] = b else {
            return None;
        };
        let kind = match kind {
            1 => GamepadKind::Xbox360,
            2 => GamepadKind::DualShock4,
            3 => GamepadKind::DualSense,
            _ => return None,
        };
        let a = Self {
            slot,
            tag,
            kind,
            capabilities: u16::from_be_bytes([hi, lo]),
        };
        a.encode()?;
        Some(a)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GamepadDisconnect {
    pub slot: u8,
    pub tag: u8,
}
impl GamepadDisconnect {
    pub fn encode(self) -> Option<[u8; 3]> {
        valid_slot(self.slot, self.tag).then_some([DISCONNECT, self.slot, self.tag])
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let &[DISCONNECT, slot, tag] = b else {
            return None;
        };
        valid_slot(slot, tag).then_some(Self { slot, tag })
    }
}
fn valid_slot(slot: u8, tag: u8) -> bool {
    (slot as usize) < SLOTS && tag != 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GamepadState {
    pub slot: u8,
    /// Incarnation of the slot on this connection, assigned by GamepadClient.
    pub flags: u8,
    pub seq: u16,
    pub buttons: u32,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub client_ts_ms: u32,
}
impl GamepadState {
    pub fn encode(self) -> Option<[u8; 22]> {
        if !valid_slot(self.slot, self.flags) || self.buttons & !mapping::buttons::ALL != 0 {
            return None;
        }
        let mut b = [0; 22];
        b[0] = self.slot;
        b[1] = self.flags;
        b[2..4].copy_from_slice(&self.seq.to_be_bytes());
        b[4..8].copy_from_slice(&self.buttons.to_be_bytes());
        b[8] = self.left_trigger;
        b[9] = self.right_trigger;
        for (dst, v) in b[10..18]
            .chunks_exact_mut(2)
            .zip([self.lx, self.ly, self.rx, self.ry])
        {
            dst.copy_from_slice(&v.to_be_bytes());
        }
        b[18..].copy_from_slice(&self.client_ts_ms.to_be_bytes());
        Some(b)
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b: &[u8; 22] = b.try_into().ok()?;
        let axis = |i: usize| i16::from_be_bytes([b[i], b[i + 1]]);
        let s = Self {
            slot: b[0],
            flags: b[1],
            seq: u16::from_be_bytes([b[2], b[3]]),
            buttons: u32::from_be_bytes(b[4..8].try_into().ok()?),
            left_trigger: b[8],
            right_trigger: b[9],
            lx: axis(10),
            ly: axis(12),
            rx: axis(14),
            ry: axis(16),
            client_ts_ms: u32::from_be_bytes(b[18..].try_into().ok()?),
        };
        s.encode()?;
        Some(s)
    }
    pub fn after(self, prev: u16) -> bool {
        (1..0x8000).contains(&self.seq.wrapping_sub(prev))
    }
    pub fn datagram(self) -> Option<Bytes> {
        Some(envelope(STATE, &self.encode()?))
    }
    pub fn from_datagram(raw: &[u8]) -> Option<Self> {
        Self::decode(raw.strip_prefix(&[MAGIC, STATE])?)
    }
}
fn envelope(kind: u8, payload: &[u8]) -> Bytes {
    let mut out = Vec::with_capacity(2 + payload.len());
    out.extend_from_slice(&[MAGIC, kind]);
    out.extend_from_slice(payload);
    out.into()
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GamepadRumble {
    pub slot: u8,
    pub tag: u8,
    pub low: u16,
    pub high: u16,
    pub left_trigger: u16,
    pub right_trigger: u16,
}
impl GamepadRumble {
    pub fn encode(self) -> Option<[u8; 10]> {
        if !valid_slot(self.slot, self.tag) {
            return None;
        }
        let mut b = [0; 10];
        b[0] = self.slot;
        b[1] = self.tag;
        for (dst, v) in b[2..].chunks_exact_mut(2).zip([
            self.low,
            self.high,
            self.left_trigger,
            self.right_trigger,
        ]) {
            dst.copy_from_slice(&v.to_be_bytes());
        }
        Some(b)
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b: &[u8; 10] = b.try_into().ok()?;
        let motor = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
        valid_slot(b[0], b[1]).then_some(Self {
            slot: b[0],
            tag: b[1],
            low: motor(2),
            high: motor(4),
            left_trigger: motor(6),
            right_trigger: motor(8),
        })
    }
    pub fn datagram(self) -> Option<Bytes> {
        Some(envelope(RUMBLE, &self.encode()?))
    }
    pub fn from_datagram(raw: &[u8]) -> Option<Self> {
        Self::decode(raw.strip_prefix(&[MAGIC, RUMBLE])?)
    }
    pub fn supported(self, caps: u16) -> bool {
        (caps & MOTORS != 0 || (self.low == 0 && self.high == 0))
            && (caps & TRIGGER_MOTORS != 0 || (self.left_trigger == 0 && self.right_trigger == 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_v1_gamepad_vectors() {
        let a = GamepadArrival {
            slot: 2,
            tag: 1,
            kind: GamepadKind::DualSense,
            capabilities: 3,
        };
        assert_eq!(a.encode(), Some([1, 2, 1, 3, 0, 3]));
        assert_eq!(GamepadArrival::decode(&[1, 2, 1, 3, 0, 3]), Some(a));
        assert_eq!(
            GamepadDisconnect::decode(&[2, 2, 1]).unwrap().encode(),
            Some([2, 2, 1])
        );
        let s = GamepadState {
            slot: 2,
            flags: 1,
            seq: 65535,
            buttons: 0x1001,
            left_trigger: 255,
            right_trigger: 7,
            lx: -32768,
            ly: 32767,
            rx: -1,
            ry: 2,
            client_ts_ms: 0x11223344,
        };
        let wire = hex::decode("fd060201ffff00001001ff0780007fffffff000211223344").unwrap();
        assert_eq!(s.datagram().as_deref(), Some(wire.as_slice()));
        assert_eq!(GamepadState::from_datagram(&wire), Some(s));
        for i in 0..wire.len() {
            assert!(GamepadState::from_datagram(&wire[..i]).is_none());
        }
        assert!(GamepadState { seq: 0, ..s }.after(65535));
        assert!(!s.after(0));
        assert!(!s.after(65535));
        assert!(!s.after(32767));
        let r = GamepadRumble {
            slot: 2,
            tag: 1,
            low: 1,
            high: 0xabcd,
            left_trigger: 0x1234,
            right_trigger: 65535,
        };
        let wire = hex::decode("fd0702010001abcd1234ffff").unwrap();
        assert_eq!(r.datagram().as_deref(), Some(wire.as_slice()));
        assert_eq!(GamepadRumble::from_datagram(&wire), Some(r));
        assert!(!r.supported(1));
        assert!(r.supported(3));
        for i in 0..wire.len() {
            assert!(GamepadRumble::from_datagram(&wire[..i]).is_none());
        }
        assert!(GamepadArrival::decode(&[1, 4, 1, 1, 0, 1]).is_none());
        assert!(GamepadArrival::decode(&[1, 0, 0, 1, 0, 1]).is_none());
        assert!(GamepadArrival::decode(&[1, 0, 1, 0, 0, 1]).is_none());
        assert!(GamepadArrival::decode(&[1, 0, 1, 1, 0, 32]).is_none());
        assert!(GamepadDisconnect::decode(&[2, 0, 0]).is_none());
        assert!(GamepadState {
            buttons: u32::MAX,
            ..s
        }
        .encode()
        .is_none());
        assert!(GamepadRumble { slot: 4, ..r }.encode().is_none());
    }
}

//! Fixed-format uplink only. Never feed this to the downstream audio decoder.
//! DTX is a voiced-stream pause, not permission to start a microphone.
use bytes::{BufMut, Bytes, BytesMut};
use std::collections::VecDeque;

pub const DGRAM_KIND_MIC_OPUS: u8 = 0x05;
pub const MIC_RATE: u32 = 48_000;
pub const FRAME_SAMPLES: usize = 960;
pub const FRAME_US: u32 = 20_000;
pub const DTX: u8 = 1;
/// The source encoder has FEC enabled. A given packet need not contain LBRR.
pub const FEC: u8 = 2;
const HEADER: usize = 9;
const MAX_PAYLOAD: usize = 512;
const WINDOW: u16 = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicPacket {
    pub seq: u16,
    pub capture_ts_us: u32,
    pub flags: u8,
    pub opus_payload: Bytes,
}

impl MicPacket {
    fn valid(&self) -> bool {
        let Some(&toc) = self.opus_payload.first() else {
            return false;
        };
        // The prototype encoder emits exactly one 20 ms mono Opus frame.
        // RFC 6716 section 3.1: SILK 1/5/9, hybrid 13/15 and CELT 19/23/27/31.
        self.opus_payload.len() <= MAX_PAYLOAD
            && self.flags & !(DTX | FEC) == 0
            && (self.flags & DTX == 0 || self.opus_payload.len() == 1)
            && toc & 7 == 0
            && matches!(toc >> 3, 1 | 5 | 9 | 13 | 15 | 19 | 23 | 27 | 31)
    }

    pub fn encode(&self) -> Result<Bytes, String> {
        if !self.valid() {
            return Err("invalid microphone frame".into());
        }
        let mut out = BytesMut::with_capacity(HEADER + self.opus_payload.len());
        out.put_u8(0xfd);
        out.put_u8(DGRAM_KIND_MIC_OPUS);
        out.put_u16(self.seq);
        out.put_u8(self.flags);
        out.put_u32(self.capture_ts_us);
        out.extend_from_slice(&self.opus_payload);
        Ok(out.freeze())
    }

    pub fn decode(raw: Bytes) -> Option<Self> {
        if !(HEADER + 1..=HEADER + MAX_PAYLOAD).contains(&raw.len())
            || raw[..2] != [0xfd, DGRAM_KIND_MIC_OPUS]
        {
            return None;
        }
        let packet = Self {
            seq: u16::from_be_bytes([raw[2], raw[3]]),
            flags: raw[4],
            capture_ts_us: u32::from_be_bytes(raw[5..9].try_into().ok()?),
            opus_payload: raw.slice(HEADER..),
        };
        packet.valid().then_some(packet)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Playout {
    Frame(Bytes),
    /// Recover this slot from the next packet, which stays queued for normal decoding.
    Fec(Bytes),
    Plc,
    Silence,
}

/// One queue per accepted connection. The playout clock, never packet arrival,
/// advances the 20 ms sequence, including intentional holes between DTX updates.
#[derive(Default)]
pub struct MicJitterBuffer {
    next: Option<u16>,
    next_ts: Option<u32>,
    queue: VecDeque<MicPacket>,
    silent: bool,
    empty_ticks: u8,
}

impl MicJitterBuffer {
    /// Explicit start when the consumer knows the initial sequence. This
    /// keeps the first late packet from shifting the entire playout timeline.
    pub fn starting_at(seq: u16, capture_ts_us: u32) -> Self {
        Self {
            next: Some(seq),
            next_ts: Some(capture_ts_us),
            ..Self::default()
        }
    }

    pub fn push(&mut self, packet: MicPacket) -> bool {
        if !packet.valid() {
            return false;
        }
        let next = *self.next.get_or_insert(packet.seq);
        self.next_ts.get_or_insert(packet.capture_ts_us);
        let distance = packet.seq.wrapping_sub(next);
        if self.empty_ticks >= 25 && (WINDOW..0x8000).contains(&distance) {
            // After a long gap only a *forward* discontinuity can re-anchor.
            // A late heartbeat must never move the render clock backwards.
            self.next = Some(packet.seq);
            self.next_ts = Some(packet.capture_ts_us);
            self.empty_ticks = 0;
            self.silent = false;
            self.queue.push_back(packet);
            return true;
        }
        if distance >= WINDOW || self.queue.iter().any(|p| p.seq == packet.seq) {
            return false;
        }
        let index = self
            .queue
            .iter()
            .position(|p| p.seq.wrapping_sub(next) > distance)
            .unwrap_or(self.queue.len());
        self.queue.insert(index, packet);
        true
    }

    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// Use the source timestamp of the packet being rendered. During loss
    /// advance the previous source timeline until a new packet anchors it.
    pub fn capture_timestamp(&self) -> Option<u32> {
        self.queue
            .front()
            .filter(|p| Some(p.seq) == self.next)
            .map(|p| p.capture_ts_us)
            .or(self.next_ts)
    }

    pub fn tick(&mut self) -> Playout {
        let Some(seq) = self.next else {
            return Playout::Silence;
        };
        self.next_ts = self.capture_timestamp().map(|ts| ts.wrapping_add(FRAME_US));
        self.next = Some(seq.wrapping_add(1));
        if let Some(packet) = self.queue.front() {
            self.empty_ticks = 0;
            if packet.seq == seq {
                let packet = self.queue.pop_front().unwrap();
                self.silent = packet.flags & DTX != 0;
                return Playout::Frame(packet.opus_payload);
            }
            if !self.silent
                && packet.seq == seq.wrapping_add(1)
                && packet.flags & (DTX | FEC) == FEC
            {
                return Playout::Fec(packet.opus_payload.clone());
            }
        } else {
            self.empty_ticks = self.empty_ticks.saturating_add(1);
        }
        if self.silent || self.empty_ticks > 3 {
            Playout::Silence
        } else {
            Playout::Plc
        }
    }
}

/// Track drift in *sample* units against an independent render clock. Slew by
/// at most one sample per 960, including across the source timestamp wrap.
#[derive(Default)]
pub struct MicClock {
    last_ts: Option<u32>,
    source_us: u64,
    corrected: i64,
}
impl MicClock {
    /// Host time is relative to the first playout slot. Return the requested
    /// output length for linear resampling, or reset on a clock discontinuity.
    pub fn output_len(&mut self, ts: u32, host_us: u64) -> usize {
        if let Some(prev) = self.last_ts.replace(ts) {
            let delta = ts.wrapping_sub(prev);
            if delta > FRAME_US * 25 {
                self.source_us = host_us;
                self.corrected = 0;
                return FRAME_SAMPLES;
            }
            self.source_us = self.source_us.saturating_add(delta as u64);
        } else {
            self.source_us = host_us;
        }
        let error = ((host_us as i128 - self.source_us as i128) * MIC_RATE as i128 / 1_000_000)
            - self.corrected as i128;
        let step = error.clamp(-1, 1) as i64;
        self.corrected += step;
        (FRAME_SAMPLES as i64 + step) as usize
    }

    pub fn resample(input: &[i16; FRAME_SAMPLES], output: &mut [i16]) {
        assert!(output.len().abs_diff(FRAME_SAMPLES) <= 1);
        let denom = (output.len() - 1) as i32;
        for (i, y) in output.iter_mut().enumerate() {
            let pos = (i * (FRAME_SAMPLES - 1)) as i32;
            let a = (pos / denom) as usize;
            let frac = pos % denom;
            *y = ((input[a] as i32 * (denom - frac)
                + input[(a + 1).min(FRAME_SAMPLES - 1)] as i32 * frac)
                / denom) as i16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(seq: u16) -> MicPacket {
        MicPacket {
            seq,
            capture_ts_us: 0x12345678,
            flags: FEC,
            opus_payload: Bytes::from_static(&[0x48, 0x51]),
        }
    }

    #[test]
    fn mic_uplink_golden_and_rejection() {
        let packet = frame(0xffe0);
        let wire =
            Bytes::from_static(&[0xfd, 5, 0xff, 0xe0, 2, 0x12, 0x34, 0x56, 0x78, 0x48, 0x51]);
        assert_eq!(packet.encode().unwrap(), wire);
        assert_eq!(MicPacket::decode(wire.clone()), Some(packet));
        for n in 0..=HEADER {
            assert!(MicPacket::decode(wire.slice(..n)).is_none());
        }
        for (i, v) in [
            (0, 0),
            (1, 3),
            (4, 0x80),
            (4, DTX),
            (9, 0x4c),
            (9, 0x41),
            (9, 0x40),
        ] {
            let mut bad = wire.to_vec();
            bad[i] = v;
            assert!(MicPacket::decode(bad.into()).is_none());
        }
        let mut large = wire.to_vec();
        large.resize(HEADER + MAX_PAYLOAD + 1, 0);
        assert!(MicPacket::decode(large.into()).is_none());
    }

    #[test]
    fn mic_reorder_wrap_fec_plc_and_outage() {
        let mut q = MicJitterBuffer::default();
        assert!(q.push(frame(65534)));
        assert!(!q.push(frame(65534)));
        assert!(!q.push(frame(12)));
        assert!(q.push(frame(1)));
        assert!(q.push(frame(0)));
        assert!(matches!(q.tick(), Playout::Frame(_)));
        assert!(matches!(q.tick(), Playout::Fec(_)));
        assert!(matches!(q.tick(), Playout::Frame(_)));
        assert!(matches!(q.tick(), Playout::Frame(_)));
        assert!(!q.push(frame(0)));
        assert_eq!(q.tick(), Playout::Plc);
        for _ in 0..26 {
            q.tick();
        }
        let mut silent = frame(140);
        silent.flags = DTX;
        silent.opus_payload = Bytes::from_static(&[0x48]);
        assert!(q.push(silent));
        q.tick();
        for _ in 0..19 {
            assert_eq!(q.tick(), Playout::Silence);
        }
        assert!(q.push(frame(160)));
        assert!(matches!(q.tick(), Playout::Frame(_)));
    }

    #[test]
    fn late_heartbeat_after_gap_cannot_shift_the_render_clock() {
        let mut queue = MicJitterBuffer::starting_at(65530, u32::MAX - 19_999);
        for _ in 0..40 {
            queue.tick();
        }
        assert!(!queue.push(frame(33)));
        assert_eq!(queue.capture_timestamp(), Some(780_000));
        let mut current = frame(34);
        current.capture_ts_us = 780_000;
        assert!(queue.push(current));
        assert!(matches!(queue.tick(), Playout::Frame(_)));
        assert_eq!(queue.capture_timestamp(), Some(800_000));
    }

    #[test]
    fn playout_uses_source_time_across_loss_and_refresh() {
        let mut q = MicJitterBuffer::starting_at(0, u32::MAX - 19_999);
        assert_eq!(q.tick(), Playout::Plc);
        assert_eq!(q.capture_timestamp(), Some(0));
        assert!(!q.push(frame(0)));
        let mut fresh = frame(1);
        fresh.capture_ts_us = 75;
        assert!(q.push(fresh));
        assert_eq!(q.capture_timestamp(), Some(75));
        q.tick();
        assert_eq!(q.capture_timestamp(), Some(20_075));
    }

    #[test]
    fn thirty_minute_independent_clocks_track_both_directions() {
        for ppm in [-100_i64, -50, 0, 50, 100] {
            let mut clock = MicClock::default();
            let mut total = 0_i64;
            for slot in 0..90_000_i64 {
                let src = slot * 20_000;
                let host = src + src * ppm / 1_000_000;
                let len =
                    clock.output_len((src as u32).wrapping_add(u32::MAX - 1_000_000), host as u64);
                assert!(len.abs_diff(FRAME_SAMPLES) <= 1);
                total += len as i64;
                let residual = total - (slot + 1) * 960 - (host - src) * 48 / 1000;
                assert!(residual.abs() <= 1);
            }
            let mut out = [0; 961];
            MicClock::resample(&[500; 960], &mut out);
            assert_eq!(out, [500; 961]);
        }
    }
}

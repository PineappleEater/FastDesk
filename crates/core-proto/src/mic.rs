//! Fixed-format uplink only. Never feed this to the downstream audio decoder.
//! DTX is a voiced-stream pause, not permission to start a microphone.
use bytes::{BufMut, Bytes, BytesMut};
use std::collections::VecDeque;

pub const DGRAM_KIND_MIC_OPUS: u8 = 0x05;
pub const MIC_RATE: u32 = 48_000;
pub const FRAME_SAMPLES: usize = 960;
pub const FRAME_US: u32 = 20_000;
pub const FAST_FRAME_SAMPLES: usize = 480;
pub const FAST_FRAME_US: u32 = 10_000;
pub const DTX: u8 = 1;
/// The source encoder has FEC enabled. A given packet need not contain LBRR.
pub const FEC: u8 = 2;
/// Explicit 10 ms (480-sample @ 48 kHz) low-latency Opus frame flag.
/// Legacy packets omit this bit and strictly carry 20 ms (960-sample) frames.
pub const LOW_LATENCY_10MS: u8 = 4;
const HEADER: usize = 9;
const MAX_PAYLOAD: usize = 512;
const WINDOW_20MS: u16 = 8;
const WINDOW_10MS: u16 = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicPacket {
    pub seq: u16,
    pub capture_ts_us: u32,
    pub flags: u8,
    pub opus_payload: Bytes,
}

impl MicPacket {
    pub fn is_10ms(&self) -> bool {
        self.flags & LOW_LATENCY_10MS != 0
    }

    pub fn frame_samples(&self) -> usize {
        if self.is_10ms() {
            FAST_FRAME_SAMPLES
        } else {
            FRAME_SAMPLES
        }
    }

    pub fn frame_us(&self) -> u32 {
        if self.is_10ms() {
            FAST_FRAME_US
        } else {
            FRAME_US
        }
    }

    fn valid(&self) -> bool {
        let Some(&toc) = self.opus_payload.first() else {
            return false;
        };
        let valid_toc = if self.is_10ms() {
            // RFC 6716 section 3.1 10 ms mono configs:
            // SILK 0/4/8, hybrid 12/14 and CELT 18/22/26/30.
            matches!(toc >> 3, 0 | 4 | 8 | 12 | 14 | 18 | 22 | 26 | 30)
        } else {
            // RFC 6716 section 3.1 20 ms mono configs:
            // SILK 1/5/9, hybrid 13/15 and CELT 19/23/27/31.
            matches!(toc >> 3, 1 | 5 | 9 | 13 | 15 | 19 | 23 | 27 | 31)
        };
        self.opus_payload.len() <= MAX_PAYLOAD
            && self.flags & !(DTX | FEC | LOW_LATENCY_10MS) == 0
            && (self.flags & DTX == 0 || self.opus_payload.len() == 1)
            && toc & 7 == 0
            && valid_toc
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
/// advances the frame sequence (10 ms or 20 ms), including intentional holes between DTX updates.
pub struct MicJitterBuffer {
    next: Option<u16>,
    next_ts: Option<u32>,
    queue: VecDeque<MicPacket>,
    silent: bool,
    empty_ticks: u8,
    step_us: u32,
}

impl Default for MicJitterBuffer {
    fn default() -> Self {
        Self {
            next: None,
            next_ts: None,
            queue: VecDeque::new(),
            silent: false,
            empty_ticks: 0,
            step_us: FRAME_US,
        }
    }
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

    pub fn step_us(&self) -> u32 {
        self.step_us
    }

    pub fn step_samples(&self) -> usize {
        if self.step_us == FAST_FRAME_US {
            FAST_FRAME_SAMPLES
        } else {
            FRAME_SAMPLES
        }
    }

    pub fn is_silent(&self) -> bool {
        self.silent
    }

    fn window(&self) -> u16 {
        if self.step_us == FAST_FRAME_US {
            WINDOW_10MS
        } else {
            WINDOW_20MS
        }
    }

    fn reanchor_ticks(&self) -> u8 {
        if self.step_us == FAST_FRAME_US {
            50
        } else {
            25
        }
    }

    pub fn push(&mut self, packet: MicPacket) -> bool {
        if !packet.valid() {
            return false;
        }
        self.step_us = packet.frame_us();
        let win = self.window();
        let next = *self.next.get_or_insert(packet.seq);
        self.next_ts.get_or_insert(packet.capture_ts_us);
        let distance = packet.seq.wrapping_sub(next);
        if self.empty_ticks >= self.reanchor_ticks() && (win..0x8000).contains(&distance) {
            // After a long gap only a *forward* discontinuity can re-anchor.
            // A late heartbeat must never move the render clock backwards.
            self.next = Some(packet.seq);
            self.next_ts = Some(packet.capture_ts_us);
            self.empty_ticks = 0;
            self.silent = false;
            self.queue.push_back(packet);
            return true;
        }
        if distance >= win || self.queue.iter().any(|p| p.seq == packet.seq) {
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

    /// True when the exact next expected sequence is already buffered at the head.
    pub fn next_ready(&self) -> bool {
        self.next
            .is_some_and(|seq| self.queue.front().is_some_and(|p| p.seq == seq))
    }

    /// Drop excess DTX silence or oldest buffered frames if a severe network burst
    /// caused the queue to exceed `max_queued` slots, keeping live speech latency bounded.
    pub fn trim_excess_backlog(&mut self, max_queued: usize) -> usize {
        let mut dropped = 0;
        while self.queue.len() > max_queued.max(2) {
            if let Some(front) = self.queue.pop_front() {
                self.next = Some(front.seq.wrapping_add(1));
                self.next_ts = Some(front.capture_ts_us.wrapping_add(self.step_us));
                self.silent = front.flags & DTX != 0;
                dropped += 1;
            }
        }
        dropped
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
        let step_us = self.step_us;
        self.next_ts = self.capture_timestamp().map(|ts| ts.wrapping_add(step_us));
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
        let max_plc = if step_us == FAST_FRAME_US { 6 } else { 3 };
        if self.silent || self.empty_ticks > max_plc {
            Playout::Silence
        } else {
            Playout::Plc
        }
    }
}

/// Track drift in *sample* units against an independent render clock. Slew by
/// at most one sample per frame, including across the source timestamp wrap.
#[derive(Default)]
pub struct MicClock {
    last_ts: Option<u32>,
    source_us: u64,
    corrected: i64,
}
impl MicClock {
    /// Host time is relative to the first playout slot. Return the requested
    /// output length for linear resampling (20 ms default), or reset on discontinuity.
    pub fn output_len(&mut self, ts: u32, host_us: u64) -> usize {
        self.output_len_for_frame(ts, host_us, FRAME_SAMPLES, FRAME_US)
    }

    pub fn output_len_for_frame(
        &mut self,
        ts: u32,
        host_us: u64,
        frame_samples: usize,
        frame_us: u32,
    ) -> usize {
        let max_gap = if frame_us == FAST_FRAME_US {
            frame_us * 50
        } else {
            frame_us * 25
        };
        if let Some(prev) = self.last_ts.replace(ts) {
            let delta = ts.wrapping_sub(prev);
            if delta > max_gap {
                self.source_us = host_us;
                self.corrected = 0;
                return frame_samples;
            }
            self.source_us = self.source_us.saturating_add(delta as u64);
        } else {
            self.source_us = host_us;
        }
        let error = ((host_us as i128 - self.source_us as i128) * MIC_RATE as i128 / 1_000_000)
            - self.corrected as i128;
        let step = error.clamp(-1, 1) as i64;
        self.corrected += step;
        (frame_samples as i64 + step) as usize
    }

    pub fn resample(input: &[i16; FRAME_SAMPLES], output: &mut [i16]) {
        Self::resample_slice(input, output);
    }

    pub fn resample_slice(input: &[i16], output: &mut [i16]) {
        assert!(!input.is_empty() && output.len().abs_diff(input.len()) <= 2);
        if output.len() == input.len() {
            output.copy_from_slice(input);
            return;
        }
        if output.len() <= 1 {
            if let Some(first) = output.first_mut() {
                *first = input[0];
            }
            return;
        }
        let n_in = input.len();
        let denom = (output.len() - 1) as i32;
        for (i, y) in output.iter_mut().enumerate() {
            let pos = (i * (n_in - 1)) as i32;
            let a = (pos / denom) as usize;
            let frac = pos % denom;
            *y = ((input[a] as i32 * (denom - frac) + input[(a + 1).min(n_in - 1)] as i32 * frac)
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

    fn fast_frame(seq: u16) -> MicPacket {
        MicPacket {
            seq,
            capture_ts_us: u32::from(seq) * FAST_FRAME_US,
            flags: FEC | LOW_LATENCY_10MS,
            opus_payload: Bytes::from_static(&[0x40, 0x51]),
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
    fn mic_10ms_low_latency_frames_roundtrip_and_backlog_trim() {
        let pkt = fast_frame(7);
        assert!(pkt.is_10ms());
        assert_eq!(pkt.frame_samples(), FAST_FRAME_SAMPLES);
        assert_eq!(pkt.frame_us(), FAST_FRAME_US);
        let wire = pkt.encode().unwrap();
        assert_eq!(MicPacket::decode(wire), Some(pkt.clone()));

        // A 20 ms TOC must be rejected when LOW_LATENCY_10MS flag is set.
        let mut mismatch = pkt;
        mismatch.opus_payload = Bytes::from_static(&[0x48, 0x51]);
        assert!(mismatch.encode().is_err());

        let mut jb = MicJitterBuffer::default();
        for seq in 0..6 {
            assert!(jb.push(fast_frame(seq)));
        }
        assert_eq!(jb.step_us(), FAST_FRAME_US);
        assert_eq!(jb.step_samples(), FAST_FRAME_SAMPLES);
        assert!(jb.next_ready());
        assert_eq!(jb.trim_excess_backlog(3), 3);
        assert_eq!(jb.queued(), 3);
        assert!(matches!(jb.tick(), Playout::Frame(_)));
        assert_eq!(jb.capture_timestamp(), Some(40_000));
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

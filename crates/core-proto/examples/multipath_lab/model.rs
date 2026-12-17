use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};
use std::time::Duration;

use bytes::{BufMut, Bytes, BytesMut};
use fastdesk_core_proto::control::{ControlMessage, CoreInputEvent};
use fastdesk_core_proto::wire::{
    encode_audio_datagram, encode_video_nack_datagram, packetize_video_frame, parse_media_datagram,
    AudioPacket, ParsedMediaDatagram, VideoCodec, VideoFrame, VideoFrameMeta, VideoNackPacket,
    VideoReassembler, VideoShardHeader, DGRAM_KIND_VIDEO_DATA, VIDEO_FLAG_CONFIG,
    VIDEO_FLAG_KEYFRAME,
};

use crate::network::{
    capture_time, LossTrace, Scenario, TrafficWindow, FPS, JITTER_US, PRIMARY_OWD_US, TRAIN_US,
};

const SHARD_BYTES: usize = 1080;
const FEC_GROUP: u8 = 4;
const IDR_BYTES: usize = 92_000;
const P_BYTES: [usize; 2] = [12 * SHARD_BYTES - 37, 22 * SHARD_BYTES - 37];
const GOP_FRAMES: usize = 180;
const REORDER_US: u64 = 24_000;
const P_DEADLINE_US: u64 = PRIMARY_OWD_US + TRAIN_US + REORDER_US;
const IDR_DEADLINE_US: u64 = 80_000;
const PRIMARY_OBSERVATION_US: u64 = PRIMARY_OWD_US + TRAIN_US + JITTER_US + 2_000;
const IDR_RETRY_US: u64 = 65_000;
const PROTECTION_US: u64 = 1_000_000;
const NACK_POLL_US: u64 = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    S0,
    S1,
    S2,
    S3,
    S4,
}

impl Strategy {
    pub const ALL: [Self; 5] = [Self::S0, Self::S1, Self::S2, Self::S3, Self::S4];
}

#[derive(Debug, Default, PartialEq)]
pub struct Metrics {
    pub primary_video_sent: u64,
    pub primary_video_lost: u64,
    pub data_shards: u64,
    pub missing_data_shards: u64,
    pub assembled_frames: u64,
    pub fec_frames: u64,
    pub idr_requests: u64,
    pub forced_idrs: u64,
    pub idr_recoveries: u64,
    pub forced_idr_recoveries: u64,
    pub stalls: u64,
    pub stall_us: u64,
    pub nack_requests: u64,
    pub retransmitted_shards: u64,
    pub protection_windows: u64,
    pub protected_frames: u64,
    pub capped_secondary_bytes: u64,
    pub dynamic_secondary_bytes: u64,
    pub channel_sent: [u64; 2],
    pub channel_lost: [u64; 2],
    pub channel_bytes: [u64; 2],
    pub secondary_peak_mbps: f64,
    pub video_latency_us: Vec<u64>,
    pub audio_sent: u64,
    pub audio_delivered: u64,
    pub input_sent: u64,
    pub input_delivered: u64,
}

impl Metrics {
    pub fn p_ms(&self, percentile: usize) -> Option<f64> {
        let n = self.video_latency_us.len();
        (n > 0).then(|| self.video_latency_us[(n * percentile).div_ceil(100) - 1] as f64 / 1000.0)
    }

    pub fn total_bytes(&self) -> u64 {
        self.channel_bytes.iter().sum()
    }
}

pub type Trace = [Vec<Bytes>; 4];

pub enum Crossing {
    Virtual,
    Record(Trace),
    Replay([VecDeque<Bytes>; 4]),
}

impl Crossing {
    fn transit(&mut self, path: usize, reverse: bool, raw: Bytes) -> Bytes {
        let lane = path * 2 + usize::from(reverse);
        match self {
            Self::Virtual => raw,
            Self::Record(trace) => {
                trace[lane].push(raw.clone());
                raw
            }
            Self::Replay(trace) => {
                let packet = trace[lane].pop_front().expect("loopback replay truncated");
                assert_eq!(
                    packet, raw,
                    "loopback replay payload or event order changed"
                );
                packet
            }
        }
    }
}

struct RxFrame {
    capture: u64,
    deadline: u64,
    retransmit: Vec<Bytes>,
    idr: bool,
    forced: bool,
    wire: Option<VideoReassembler>,
    data: u128,
    parity: u128,
    parity_count: usize,
    last_seen: Option<u64>,
    last_nack: Option<u64>,
    nacked: u128,
    primary_sent: u64,
    primary_seen: u64,
    completed: bool,
    emitted: bool,
}

impl RxFrame {
    fn new(meta: VideoFrameMeta, capture: u64, packets: &[Bytes], forced: bool) -> Self {
        let idr = meta.is_keyframe();
        let deadline = capture + if idr { IDR_DEADLINE_US } else { P_DEADLINE_US };
        let data = packets
            .iter()
            .take_while(|raw| raw[1] == DGRAM_KIND_VIDEO_DATA)
            .count();
        let mut wire = VideoReassembler::new(Duration::MAX, 12);
        // A one-frame instance supplies wire parsing, XOR and assembly. Seed the
        // predecessor to avoid its wall-clock reorder/timer path. The shared virtual
        // decoder below applies ordering and dependency gating across actual frames.
        if !idr {
            wire.push_external_frame(VideoFrame {
                meta: VideoFrameMeta {
                    frame_id: meta.frame_id - 1,
                    flags: VIDEO_FLAG_KEYFRAME,
                    ..meta
                },
                payload: Bytes::new(),
                recovered_via_fec: false,
            });
        }
        Self {
            capture,
            deadline,
            retransmit: packets[..data].to_vec(),
            idr,
            forced,
            wire: Some(wire),
            data: 0,
            parity: 0,
            parity_count: packets.len() - data,
            last_seen: None,
            last_nack: None,
            nacked: 0,
            primary_sent: 0,
            primary_seen: 0,
            completed: false,
            emitted: false,
        }
    }

    fn push(&mut self, now: u64, header: VideoShardHeader, payload: Bytes) -> Option<VideoFrame> {
        if now >= self.deadline {
            return None;
        }
        let wire = self.wire.as_mut()?;
        let bit = 1u128 << header.shard_idx;
        let received = if header.kind == DGRAM_KIND_VIDEO_DATA {
            &mut self.data
        } else {
            &mut self.parity
        };
        if *received & bit != 0 {
            return None;
        }
        *received |= bit;
        self.last_seen = Some(now);
        let done = wire.push_shard(header, payload).frames.into_iter().next()?;
        self.wire = None;
        self.completed = true;
        Some(done)
    }

    fn missing(&self) -> u128 {
        let shard_count = self.retransmit.len();
        let mut missing = ((1u128 << shard_count) - 1) & !self.data;
        if self.completed {
            return 0;
        }
        // Count residual ORIGINAL data shards, excluding each stripe's single
        // recoverable hole. The recovered frame bytes themselves come from wire.rs.
        for stripe in 0..self.parity_count {
            if (1u128 << stripe) & self.parity == 0 {
                continue;
            }
            let group = (stripe..shard_count)
                .step_by(self.parity_count)
                .fold(0, |bits, index| bits | (1u128 << index));
            let holes = missing & group;
            if holes.is_power_of_two() {
                missing &= !holes;
            }
        }
        missing
    }

    fn nack(&mut self, now: u64, index: usize) -> Option<VideoNackPacket> {
        let idle = now - self.last_seen?;
        if self.wire.is_none()
            || now + 2 * PRIMARY_OWD_US >= self.deadline
            || idle < NACK_POLL_US
            || self.last_nack.is_some_and(|sent| now - sent < 8_000)
        {
            return None;
        }
        let missing = self.missing();
        let count = missing.count_ones();
        if count == 0 || count > 48 {
            return None;
        }
        let large = count > 16;
        if large
            && (idle < 4_000
                || self.parity == 0
                || self.data == 0
                || self
                    .last_nack
                    .zip(self.last_seen)
                    .is_some_and(|(sent, received)| sent >= received))
        {
            return None;
        }
        let candidates = if large {
            missing & !self.nacked
        } else {
            missing
        };
        let include_tail = self.parity != 0 || idle >= 4_000;
        let highest_data = u128::BITS - self.data.leading_zeros();
        let missing_shards: Vec<_> = (0..self.retransmit.len() as u16)
            .filter(|&shard| {
                (include_tail || u32::from(shard) < highest_data)
                    && candidates & (1u128 << shard) != 0
            })
            .take(16)
            .collect();
        if missing_shards.is_empty() {
            return None;
        }
        for &shard in &missing_shards {
            self.nacked |= 1u128 << shard;
        }
        self.last_nack = Some(now);
        Some(VideoNackPacket {
            frame_id: index as u32 + 1,
            missing_shards,
        })
    }
}

#[derive(Clone, Copy)]
enum PacketKind {
    Video { frame: usize, original: bool },
    Nack { emission: usize },
    Audio { sequence: usize },
    Input { sequence: usize },
    ForceIdr { sequence: u64 },
    Observation { frame: usize },
}

#[derive(Clone)]
struct Packet {
    kind: PacketKind,
    raw: Bytes,
    reverse: bool,
    frame: usize,
    slot: usize,
    dynamic: bool,
}

enum Action {
    Capture(usize),
    Send(usize, Packet),
    Arrive(usize, Packet),
    Observe(usize),
    Deadline(usize),
    Poll,
    Audio(usize),
    Input(usize),
}

struct Event {
    time: u64,
    order: usize,
    action: Action,
}

impl Ord for Event {
    fn cmp(&self, other: &Self) -> Ordering {
        (other.time, other.order).cmp(&(self.time, self.order))
    }
}
impl PartialOrd for Event {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Event {
    fn eq(&self, other: &Self) -> bool {
        (self.time, self.order) == (other.time, other.order)
    }
}
impl Eq for Event {}

#[derive(Default)]
struct Decoder {
    next: usize,
    waiting: bool,
    stall_start: Option<u64>,
    last_request: Option<u64>,
}

#[derive(Default)]
struct Protection {
    until: u64,
    last_observed: Option<usize>,
    last_nacked: Option<usize>,
    observations: VecDeque<(u64, u64)>,
    window_lost: u64,
    window_total: u64,
}

impl Protection {
    fn feedback(&mut self, now: u64, frame: usize, lost: u64, total: u64) -> bool {
        if self.last_observed.is_some_and(|last| last >= frame) {
            return false;
        }
        self.last_observed = Some(frame);
        self.observations.push_back((lost, total));
        self.window_lost += lost;
        self.window_total += total;
        if self.observations.len() > FPS as usize {
            let (lost, total) = self.observations.pop_front().unwrap();
            self.window_lost -= lost;
            self.window_total -= total;
        }
        let threshold = self.observations.len() >= 12
            && self.window_lost * 1_000_000 >= 5_000 * self.window_total;
        threshold && self.arm(now)
    }

    fn nack(&mut self, now: u64, frame: usize) -> bool {
        if self.last_nacked.is_some_and(|last| last >= frame) {
            return false;
        }
        let consecutive = self.last_nacked.is_some_and(|last| last + 1 == frame);
        self.last_nacked = Some(frame);
        consecutive && self.arm(now)
    }

    fn arm(&mut self, now: u64) -> bool {
        let opened = now >= self.until;
        self.until = now + PROTECTION_US;
        opened
    }
}

struct Lab {
    scenario: Scenario,
    strategy: Strategy,
    trace: LossTrace,
    crossing: Crossing,
    events: BinaryHeap<Event>,
    order: usize,
    now: u64,
    frames: Vec<RxFrame>,
    idr_payload: Vec<u8>,
    p_payloads: [Vec<u8>; 2],
    decoder: Decoder,
    protection: Protection,
    peak: TrafficWindow,
    metrics: Metrics,
    pending_idr: bool,
    newest_force: Option<u64>,
    last_nack_received: Vec<Option<usize>>,
    audio_received: Vec<bool>,
    input_received: Vec<bool>,
}

pub fn run(scenario: Scenario, strategy: Strategy, crossing: Crossing) -> (Metrics, Crossing) {
    let mut lab = Lab {
        scenario,
        strategy,
        trace: LossTrace::new(scenario),
        crossing,
        events: BinaryHeap::new(),
        order: 0,
        now: 0,
        frames: Vec::with_capacity(scenario.frames),
        idr_payload: payload(IDR_BYTES, 77),
        p_payloads: [payload(P_BYTES[0], 16), payload(P_BYTES[1], 230)],
        decoder: Decoder {
            waiting: true,
            ..Decoder::default()
        },
        protection: Protection::default(),
        peak: TrafficWindow::default(),
        metrics: Metrics::default(),
        pending_idr: false,
        newest_force: None,
        last_nack_received: vec![None; scenario.frames],
        audio_received: vec![false; capture_time(scenario.frames).div_ceil(20_000) as usize],
        input_received: vec![false; scenario.frames * 2],
    };
    let duration = capture_time(scenario.frames);
    for frame in 0..scenario.frames {
        lab.enqueue(capture_time(frame), Action::Capture(frame));
    }
    for seq in 0..lab.audio_received.len() {
        lab.enqueue(seq as u64 * 20_000, Action::Audio(seq));
    }
    for seq in 0..lab.input_received.len() {
        lab.enqueue(seq as u64 * 1_000_000 / (FPS * 2), Action::Input(seq));
    }
    for tick in (NACK_POLL_US..duration + IDR_DEADLINE_US).step_by(NACK_POLL_US as usize) {
        lab.enqueue(tick, Action::Poll);
    }
    while let Some(Event { time, action, .. }) = lab.events.pop() {
        lab.now = time;
        match action {
            Action::Capture(frame) => lab.capture(frame),
            Action::Send(path, packet) => lab.send(path, packet),
            Action::Arrive(path, packet) => lab.arrive(path, packet),
            Action::Observe(frame) => lab.observe(frame),
            Action::Deadline(frame) => lab.deadline(frame),
            Action::Poll => lab.poll(),
            Action::Audio(seq) => lab.audio(seq),
            Action::Input(seq) => lab.input(seq),
        }
    }
    if let Some(start) = lab.decoder.stall_start {
        lab.metrics.stall_us += (duration + IDR_DEADLINE_US).saturating_sub(start);
    }
    lab.metrics.secondary_peak_mbps = lab.peak.peak_mbps();
    lab.metrics.video_latency_us.sort_unstable();
    if let Crossing::Replay(ref trace) = lab.crossing {
        assert!(
            trace.iter().all(VecDeque::is_empty),
            "unused loopback replay payloads"
        );
    }
    (lab.metrics, lab.crossing)
}

fn payload(length: usize, salt: u8) -> Vec<u8> {
    (0..length)
        .map(|i| ((i as u32).wrapping_mul(0x9e3779b9) >> 13) as u8 ^ salt)
        .collect()
}

impl Lab {
    fn enqueue(&mut self, time: u64, action: Action) {
        self.events.push(Event {
            time,
            order: self.order,
            action,
        });
        self.order += 1;
    }

    fn payload(&self, frame: usize, idr: bool) -> &[u8] {
        if idr {
            &self.idr_payload
        } else {
            &self.p_payloads[(frame / 30) % 2]
        }
    }

    fn capture(&mut self, frame: usize) {
        let forced = std::mem::take(&mut self.pending_idr);
        let idr = forced || frame % GOP_FRAMES == 0;
        self.metrics.forced_idrs += u64::from(forced);
        let meta = VideoFrameMeta {
            frame_id: frame as u32 + 1,
            codec: VideoCodec::Hevc,
            flags: if idr {
                VIDEO_FLAG_KEYFRAME | VIDEO_FLAG_CONFIG
            } else {
                0
            },
            capture_ts_us: self.now as u32,
        };
        let raw = packetize_video_frame(meta, self.payload(frame, idr), SHARD_BYTES, FEC_GROUP);
        self.frames.push(RxFrame::new(meta, self.now, &raw, forced));
        self.metrics.data_shards += self.frames[frame].retransmit.len() as u64;
        self.enqueue(self.frames[frame].deadline, Action::Deadline(frame));
        self.enqueue(self.now + PRIMARY_OBSERVATION_US, Action::Observe(frame));
        let protecting = self.strategy == Strategy::S4 && self.now < self.protection.until;
        self.metrics.protected_frames += u64::from(protecting);
        self.peak.advance(self.now);
        let dynamic_bytes = if protecting && !idr {
            raw.iter().map(|chunk| chunk.len() as u64).sum()
        } else {
            0
        };
        let dynamic = dynamic_bytes > 0 && self.peak.allows(dynamic_bytes, true);
        if !dynamic {
            self.metrics.capped_secondary_bytes += dynamic_bytes;
        }
        let count = raw.len() as u64;
        for (slot, raw) in raw.into_iter().enumerate() {
            let parity = raw[1] != DGRAM_KIND_VIDEO_DATA;
            let split = self.strategy == Strategy::S3 && parity;
            let packet = Packet {
                kind: PacketKind::Video {
                    frame,
                    original: true,
                },
                raw,
                reverse: false,
                frame,
                slot,
                dynamic: false,
            };
            let time = self.now + slot as u64 * TRAIN_US / count;
            if !split {
                self.frames[frame].primary_sent += 1;
                self.enqueue(time, Action::Send(0, packet.clone()));
            }
            let mirror = self.strategy == Strategy::S1
                || (idr && matches!(self.strategy, Strategy::S2 | Strategy::S4));
            if split || mirror || dynamic {
                self.enqueue(time, Action::Send(1, Packet { dynamic, ..packet }));
            }
        }
    }

    fn critical(&mut self, kind: PacketKind, raw: Bytes, reverse: bool, frame: usize, slot: usize) {
        let packet = Packet {
            kind,
            raw,
            reverse,
            frame,
            slot,
            dynamic: false,
        };
        if self.strategy != Strategy::S0 {
            self.enqueue(self.now, Action::Send(1, packet.clone()));
        }
        self.enqueue(self.now, Action::Send(0, packet));
    }

    fn send(&mut self, path: usize, mut packet: Packet) {
        let bytes = packet.raw.len() as u64;
        if path == 1 {
            self.peak.advance(self.now);
            // Admission budgets a whole P-frame at capture. Critical traffic may
            // interleave during the train, so enforce the window at each send too.
            if self.strategy == Strategy::S4 && !self.peak.allows(bytes, packet.dynamic) {
                self.metrics.capped_secondary_bytes += bytes;
                return;
            }
            self.peak.record(self.now, bytes);
            if packet.dynamic {
                self.metrics.dynamic_secondary_bytes += bytes;
            }
        }
        self.metrics.channel_bytes[path] += bytes;
        self.metrics.channel_sent[path] += 1;
        let original_primary =
            path == 0 && matches!(packet.kind, PacketKind::Video { original: true, .. });
        self.metrics.primary_video_sent += u64::from(original_primary);
        if self.scenario.blackholed(path, self.now)
            || self
                .trace
                .dropped(path, packet.reverse, packet.frame, packet.slot)
        {
            self.metrics.primary_video_lost += u64::from(original_primary);
            self.metrics.channel_lost[path] += 1;
            return;
        }
        let delay = PRIMARY_OWD_US
            + path as u64 * self.scenario.delta_ms * 1000
            + self
                .trace
                .jitter(path, packet.reverse, packet.frame, packet.slot);
        packet.raw = self.crossing.transit(path, packet.reverse, packet.raw);
        self.enqueue(self.now + delay, Action::Arrive(path, packet));
    }

    fn arrive(&mut self, path: usize, packet: Packet) {
        match packet.kind {
            PacketKind::Video { frame, original } => {
                if path == 0 && original {
                    self.frames[frame].primary_seen += 1;
                }
                self.video(frame, packet.raw);
            }
            PacketKind::Nack { emission } => {
                let Some(ParsedMediaDatagram::VideoNack(nack)) = parse_media_datagram(packet.raw)
                else {
                    panic!("loopback NACK failed wire decoding");
                };
                self.retransmit(emission, nack);
            }
            PacketKind::Audio { sequence } => {
                let Some(ParsedMediaDatagram::Audio(audio)) = parse_media_datagram(packet.raw)
                else {
                    panic!("loopback audio failed wire decoding");
                };
                assert_eq!(audio.seq, sequence as u16);
                if self.now < u64::from(audio.capture_ts_us) + 60_000
                    && !std::mem::replace(&mut self.audio_received[sequence], true)
                {
                    self.metrics.audio_delivered += 1;
                }
            }
            PacketKind::Input { sequence } => {
                let decoded = u64::from_be_bytes(packet.raw[1..9].try_into().unwrap());
                assert_eq!(decoded, sequence as u64);
                let deadline = sequence as u64 * 1_000_000 / (FPS * 2) + 80_000;
                if self.now < deadline
                    && !std::mem::replace(&mut self.input_received[sequence], true)
                {
                    self.metrics.input_delivered += 1;
                }
            }
            PacketKind::ForceIdr { sequence } => {
                let message = serde_json::from_slice::<ControlMessage>(&packet.raw[4..]).unwrap();
                assert!(matches!(message, ControlMessage::ForceIdr { .. }));
                if self.newest_force.is_none_or(|old| sequence > old) {
                    self.pending_idr = true;
                    self.newest_force = Some(sequence);
                }
            }
            PacketKind::Observation { frame } => {
                let total = u64::from(packet.raw[0]);
                let lost = u64::from(packet.raw[1]);
                if self.protection.feedback(self.now, frame, lost, total) {
                    self.metrics.protection_windows += 1;
                }
            }
        }
    }

    fn video(&mut self, frame: usize, raw: Bytes) {
        if frame < self.decoder.next {
            return;
        }
        let Some(ParsedMediaDatagram::VideoShard { header, payload }) = parse_media_datagram(raw)
        else {
            panic!("loopback video failed wire decoding");
        };
        assert_eq!(header.frame_id, frame as u32 + 1);
        if let Some(done) = self.frames[frame].push(self.now, header, payload) {
            assert_eq!(
                done.payload.as_ref(),
                self.payload(frame, done.meta.is_keyframe())
            );
            self.metrics.assembled_frames += 1;
            self.metrics.fec_frames += u64::from(done.recovered_via_fec);
            if done.meta.is_keyframe() && frame >= self.decoder.next {
                if let Some(start) = self.decoder.stall_start.take() {
                    self.metrics.stall_us += self.now - start;
                    self.metrics.idr_recoveries += 1;
                    self.metrics.forced_idr_recoveries += u64::from(self.frames[frame].forced);
                }
                self.decoder.waiting = false;
                self.decoder.next = frame;
            }
            self.drain_ready();
        }
    }

    fn drain_ready(&mut self) {
        if self.decoder.waiting {
            return;
        }
        while let Some(frame) = self.frames.get_mut(self.decoder.next) {
            if self.now >= frame.deadline {
                self.stall();
                return;
            }
            if !frame.completed {
                return;
            }
            assert!(!frame.emitted);
            frame.emitted = true;
            self.metrics.video_latency_us.push(self.now - frame.capture);
            self.decoder.next += 1;
        }
    }

    fn deadline(&mut self, frame: usize) {
        let rx = &mut self.frames[frame];
        self.metrics.missing_data_shards += u64::from(rx.missing().count_ones());
        rx.wire = None;
        rx.retransmit.clear();
        if frame == self.decoder.next {
            self.stall();
        }
    }

    fn stall(&mut self) {
        if self.decoder.stall_start.is_none() {
            self.metrics.stalls += 1;
            self.decoder.stall_start = Some(self.now);
        }
        self.decoder.waiting = true;
        self.request_idr();
    }

    fn timer_frame(&self) -> usize {
        (self.now * FPS / 1_000_000) as usize
    }

    fn request_idr(&mut self) {
        if self.now >= capture_time(self.scenario.frames)
            || self
                .decoder
                .last_request
                .is_some_and(|last| self.now - last < IDR_RETRY_US)
        {
            return;
        }
        self.decoder.last_request = Some(self.now);
        let sequence = self.metrics.idr_requests;
        self.metrics.idr_requests += 1;
        let message = ControlMessage::ForceIdr {
            reason: "multipath_lab".into(),
        };
        let body = serde_json::to_vec(&message).unwrap();
        let mut framed = BytesMut::with_capacity(4 + body.len());
        framed.put_u32(body.len() as u32);
        framed.put_slice(&body);
        self.critical(
            PacketKind::ForceIdr { sequence },
            framed.freeze(),
            true,
            self.timer_frame(),
            132,
        );
    }

    fn poll(&mut self) {
        let latest = self.frames.len().saturating_sub(1);
        for frame in latest.saturating_sub(6).max(self.decoder.next)..=latest {
            if let Some(nack) = self
                .frames
                .get_mut(frame)
                .and_then(|rx| rx.nack(self.now, frame))
            {
                self.metrics.nack_requests += 1;
                let emission = self.order;
                self.critical(
                    PacketKind::Nack { emission },
                    encode_video_nack_datagram(&nack),
                    true,
                    self.timer_frame(),
                    136 + frame % 8,
                );
            }
        }
        if self.decoder.stall_start.is_some() {
            self.request_idr();
        }
    }

    fn retransmit(&mut self, emission: usize, nack: VideoNackPacket) {
        let frame = nack.frame_id as usize - 1;
        let newest = &mut self.last_nack_received[frame];
        if newest.is_some_and(|last| last >= emission) {
            return;
        }
        *newest = Some(emission);
        if self.strategy == Strategy::S4 && self.protection.nack(self.now, frame) {
            self.metrics.protection_windows += 1;
        }
        if self.now + PRIMARY_OWD_US >= self.frames[frame].deadline {
            return;
        }
        for shard in nack.missing_shards {
            let Some(raw) = self.frames[frame].retransmit.get(shard as usize).cloned() else {
                continue;
            };
            self.metrics.retransmitted_shards += 1;
            let packet = Packet {
                kind: PacketKind::Video {
                    frame,
                    original: false,
                },
                raw,
                reverse: false,
                frame: self.timer_frame(),
                slot: 144 + shard as usize,
                dynamic: false,
            };
            if self.strategy == Strategy::S1
                || (self.frames[frame].idr && matches!(self.strategy, Strategy::S2 | Strategy::S4))
            {
                self.enqueue(self.now, Action::Send(1, packet.clone()));
            }
            self.enqueue(self.now, Action::Send(0, packet));
        }
    }

    fn observe(&mut self, frame: usize) {
        if self.strategy == Strategy::S4 {
            let rx = &self.frames[frame];
            let lost = rx.primary_sent - rx.primary_seen;
            let raw = Bytes::from(vec![rx.primary_sent as u8, lost as u8]);
            self.critical(PacketKind::Observation { frame }, raw, true, frame, 133);
        }
    }

    fn audio(&mut self, sequence: usize) {
        let packet = AudioPacket {
            seq: sequence as u16,
            sample_rate: 48_000,
            capture_ts_us: self.now as u32,
            opus_payload: Bytes::from_static(&[0xab; 240]),
        };
        self.metrics.audio_sent += 1;
        self.critical(
            PacketKind::Audio { sequence },
            encode_audio_datagram(&packet),
            false,
            self.timer_frame(),
            128,
        );
    }

    fn input(&mut self, sequence: usize) {
        let mut raw = BytesMut::new();
        CoreInputEvent::MouseMoveRel { dx: 3, dy: -1 }
            .encode_sequenced_into(sequence as u64, &mut raw);
        self.metrics.input_sent += 1;
        self.critical(
            PacketKind::Input { sequence },
            raw.freeze(),
            true,
            self.timer_frame(),
            129 + sequence % 2,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scenario() -> Scenario {
        Scenario {
            loss_ppm: 0,
            delta_ms: 0,
            blackhole: false,
            frames: 72,
            seed: 311,
        }
    }

    #[test]
    fn mirror_deduplicates_video_audio_and_input() {
        let scenario = scenario();
        let (single, _) = run(scenario, Strategy::S0, Crossing::Virtual);
        let (mirror, _) = run(scenario, Strategy::S1, Crossing::Virtual);
        assert_eq!(single.video_latency_us.len(), scenario.frames);
        assert_eq!(mirror.video_latency_us.len(), scenario.frames);
        assert_eq!(mirror.audio_sent, mirror.audio_delivered);
        assert_eq!(mirror.input_sent, mirror.input_delivered);
        assert_eq!(mirror.total_bytes(), 2 * single.total_bytes());
        assert_eq!(mirror.primary_video_sent, single.primary_video_sent);
        assert!(mirror.p_ms(99) <= single.p_ms(99));
    }

    #[test]
    fn blackhole_breaks_chain_until_a_requested_idr_is_delivered() {
        let scenario = Scenario {
            blackhole: true,
            ..scenario()
        };
        let (single, _) = run(scenario, Strategy::S0, Crossing::Virtual);
        let (mirror, _) = run(scenario, Strategy::S1, Crossing::Virtual);
        assert_eq!(single.stalls, 1);
        assert!(single.stall_us >= 150_000);
        assert!(single.idr_requests > single.forced_idrs);
        assert_eq!(single.idr_recoveries, 1);
        assert_eq!(single.forced_idr_recoveries, 1);
        assert_eq!(single.primary_video_lost, mirror.primary_video_lost);
        assert!(single.missing_data_shards > 0);
        assert_eq!(mirror.missing_data_shards, 0);
        assert_eq!(mirror.video_latency_us.len(), scenario.frames);
        assert_eq!(mirror.stalls, 0);
    }

    #[test]
    fn split_fec_moves_wire_parity_and_repairs_a_missing_shard_on_time() {
        let scenario = scenario();
        let (split, _) = run(scenario, Strategy::S3, Crossing::Virtual);
        let (single, _) = run(scenario, Strategy::S0, Crossing::Virtual);
        assert!(split.primary_video_sent < single.primary_video_sent);
        assert_eq!(split.video_latency_us.len(), scenario.frames);

        let source = payload(8 * SHARD_BYTES - 13, 37);
        let meta = VideoFrameMeta {
            frame_id: 1,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME,
            capture_ts_us: 0,
        };
        let raws = packetize_video_frame(meta, &source, SHARD_BYTES, FEC_GROUP);
        let mut rx = RxFrame::new(meta, 0, &raws, false);
        let mut complete = None;
        for (index, raw) in raws.iter().enumerate().filter(|(i, _)| *i != 7) {
            let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
                parse_media_datagram(raw.clone())
            else {
                panic!("invalid video");
            };
            complete = rx.push(index as u64 + 6_000, header, payload).or(complete);
        }
        let complete = complete.unwrap();
        assert!(complete.recovered_via_fec);
        assert_eq!(complete.payload.as_ref(), source);
        assert_eq!(rx.missing(), 0);
        let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
            parse_media_datagram(raws[7].clone())
        else {
            panic!("invalid video");
        };
        let mut expired = RxFrame::new(meta, 0, &raws, false);
        assert!(expired
            .push(IDR_DEADLINE_US, header.clone(), payload.clone())
            .is_none());
        assert_eq!(expired.missing().count_ones(), 8);
        assert!(rx.push(7_000, header, payload).is_none());
    }

    #[test]
    fn s4_only_protects_after_feedback_and_never_exceeds_the_cap() {
        let pristine = scenario();
        let impaired = Scenario {
            blackhole: true,
            frames: 180,
            ..pristine
        };
        let (clean, _) = run(pristine, Strategy::S4, Crossing::Virtual);
        let (first, _) = run(impaired, Strategy::S4, Crossing::Virtual);
        let (second, _) = run(impaired, Strategy::S4, Crossing::Virtual);
        assert_eq!(first, second);
        assert_eq!(clean.dynamic_secondary_bytes, 0);
        assert_eq!(clean.protected_frames, 0);
        assert!(first.protection_windows > 0);
        assert!((1..impaired.frames as u64 / 2).contains(&first.protected_frames));
        assert!(first.dynamic_secondary_bytes > 0 && first.capped_secondary_bytes > 0);
        assert!(first.secondary_peak_mbps <= 12.0);
    }

    #[test]
    fn consecutive_nack_feedback_triggers_protection_on_the_second_received_frame() {
        let mut protection = Protection::default();
        assert!(!protection.nack(20, 5));
        assert!(!protection.nack(22, 5));
        assert_eq!(protection.until, 0);
        assert!(protection.nack(40, 6));
        assert_eq!(protection.until, 40 + PROTECTION_US);
        assert!(!protection.nack(50, 7));
        assert_eq!(protection.until, 50 + PROTECTION_US);
    }
}

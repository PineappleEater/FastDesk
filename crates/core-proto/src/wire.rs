use bytes::{BufMut, Bytes, BytesMut};
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

pub const MAGIC_GOP_VIDEO_STREAM: u8 = 0xFB;
pub const MAGIC_CLIPBOARD_STREAM: u8 = 0xFC;
pub const MAGIC_MEDIA_DGRAM: u8 = 0xFD;
pub const MAGIC_UNI_VIDEO: u8 = 0xFE;

pub const CLIP_KIND_TEXT: u8 = 1;
pub const CLIP_KIND_PNG: u8 = 2;
pub const MAX_CLIP_TEXT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_CLIP_PNG_BYTES: usize = 24 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreClipboardPacket {
    pub kind: u8,
    pub seq: u64,
    pub sha256: [u8; 32],
    pub data: Bytes,
}

pub const DGRAM_KIND_VIDEO_DATA: u8 = 0x01;
pub const DGRAM_KIND_VIDEO_PARITY: u8 = 0x02;
pub const DGRAM_KIND_AUDIO_OPUS: u8 = 0x03;
pub const DGRAM_KIND_VIDEO_NACK: u8 = 0x04;
pub const DGRAM_KIND_MIC_AUDIO: u8 = 0x05;

pub const MIC_CODEC_PCM16: u8 = 0;
pub const MIC_CODEC_IMA_ADPCM: u8 = 1;
pub const MIC_AUDIO_DGRAM_HEADER_LEN: usize = 10;

pub const VIDEO_FLAG_KEYFRAME: u8 = 1 << 0;
pub const VIDEO_FLAG_CONFIG: u8 = 1 << 1;
pub const VIDEO_FLAG_FULL_RANGE: u8 = 1 << 2;
pub const VIDEO_FLAG_CHROMA_444: u8 = 1 << 3;
pub const VIDEO_FLAG_BIT_DEPTH_10: u8 = 1 << 4;

pub const VIDEO_DGRAM_HEADER_LEN: usize = 20;
pub const AUDIO_DGRAM_HEADER_LEN: usize = 12;

/// Default MTU-safe payload cap (fits inside 1280-byte WireGuard/IPv6 MTU after QUIC + UDP overhead).
pub const DEFAULT_MAX_VIDEO_SHARD_PAYLOAD: usize = 1120;

/// Parity shards carry the XOR of the stripe's payload lengths before the XOR bytes.
/// Reserve it before sending any data shard, or a late TooLarge can resend the whole frame.
pub(crate) fn video_shard_capacity(max_datagram: usize, fec_group_size: u8) -> Option<usize> {
    let parity_prefix = if fec_group_size == 0 {
        0
    } else {
        std::mem::size_of::<u16>()
    };
    let capacity = max_datagram.checked_sub(VIDEO_DGRAM_HEADER_LEN + parity_prefix)?;
    (capacity >= 256).then_some(capacity.min(DEFAULT_MAX_VIDEO_SHARD_PAYLOAD))
}

/// Above this shard count (~134 KB), prefer a reliable QUIC uni-stream instead of blasting
/// hundreds of unreliable datagrams. Covers up to ~130 Mbps @ 120fps P-frames over datagrams
/// while routing giant keyframes & scene-cut frames reliably in-order.
pub const MAX_DATAGRAM_SHARDS_PER_FRAME: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum VideoCodec {
    H264 = 0,
    Hevc = 1,
    Av1 = 2,
}

impl VideoCodec {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::H264),
            1 => Some(Self::Hevc),
            2 => Some(Self::Av1),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFrameMeta {
    pub frame_id: u32,
    pub codec: VideoCodec,
    pub flags: u8,
    pub capture_ts_us: u32,
}

impl VideoFrameMeta {
    pub fn is_keyframe(&self) -> bool {
        (self.flags & VIDEO_FLAG_KEYFRAME) != 0
    }
    pub fn is_chroma_444(&self) -> bool {
        (self.flags & VIDEO_FLAG_CHROMA_444) != 0
    }
    pub fn is_10bit(&self) -> bool {
        (self.flags & VIDEO_FLAG_BIT_DEPTH_10) != 0
    }
    pub fn is_full_range(&self) -> bool {
        (self.flags & VIDEO_FLAG_FULL_RANGE) != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub meta: VideoFrameMeta,
    pub payload: Bytes,
    pub recovered_via_fec: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioPacket {
    pub seq: u16,
    pub sample_rate: u32,
    pub capture_ts_us: u32,
    pub opus_payload: Bytes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicAudioPacket {
    pub seq: u16,
    pub codec: u8,
    pub channels: u8,
    pub sample_rate: u32,
    pub payload: Bytes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoShardHeader {
    pub kind: u8,
    pub flags: u8,
    pub codec: VideoCodec,
    pub frame_id: u32,
    pub shard_idx: u16,
    pub data_shards: u16,
    pub parity_shards: u16,
    pub payload_len: u16,
    pub capture_ts_us: u32,
}

#[inline]
fn xor_slice_in_place(dst: &mut [u8], src: &[u8]) {
    let n = dst.len().min(src.len());
    let mut i = 0usize;
    while i + 8 <= n {
        let a = u64::from_ne_bytes(dst[i..i + 8].try_into().unwrap());
        let b = u64::from_ne_bytes(src[i..i + 8].try_into().unwrap());
        dst[i..i + 8].copy_from_slice(&(a ^ b).to_ne_bytes());
        i += 8;
    }
    while i < n {
        dst[i] ^= src[i];
        i += 1;
    }
}

/// Split an encoded video access unit into MTU-safe datagrams, optionally appending stripe XOR-FEC
/// parity shards (1 parity shard per `fec_group_size` data shards).
pub fn packetize_video_frame(
    meta: VideoFrameMeta,
    payload: &[u8],
    max_shard_payload: usize,
    fec_group_size: u8,
) -> Vec<Bytes> {
    let chunk_cap = max_shard_payload.clamp(256, 60_000);
    let data_chunks: Vec<&[u8]> = if payload.is_empty() {
        vec![&[]]
    } else {
        payload.chunks(chunk_cap).collect()
    };
    let data_shards = data_chunks.len() as u16;
    let group_sz = fec_group_size as usize;
    let parity_shards: u16 = if group_sz > 0 && data_chunks.len() > 1 {
        data_chunks.len().div_ceil(group_sz) as u16
    } else {
        0
    };

    let mut out = Vec::with_capacity(data_chunks.len() + parity_shards as usize);

    for (idx, chunk) in data_chunks.iter().enumerate() {
        let mut buf = BytesMut::with_capacity(VIDEO_DGRAM_HEADER_LEN + chunk.len());
        buf.put_u8(MAGIC_MEDIA_DGRAM);
        buf.put_u8(DGRAM_KIND_VIDEO_DATA);
        buf.put_u8(meta.flags);
        buf.put_u8(meta.codec as u8);
        buf.put_u32(meta.frame_id);
        buf.put_u16(idx as u16);
        buf.put_u16(data_shards);
        buf.put_u16(parity_shards);
        buf.put_u16(chunk.len() as u16);
        buf.put_u32(meta.capture_ts_us);
        buf.put_slice(chunk);
        out.push(buf.freeze());
    }

    if parity_shards > 0 {
        // Stride-interleaved XOR-FEC: parity stripe `g` protects shards `{g, g+P, g+2P, ...}`
        // where `P = parity_shards`. Any contiguous Wi-Fi burst drop of up to `P` consecutive
        // UDP packets (e.g. 15 consecutive packets = 17 KB!) hits at most 1 shard per stripe
        // and recovers 100% in 0.0ms with ZERO QUIC retransmit and ZERO HoL blocking!
        let p = parity_shards as usize;
        for g in 0..p {
            let mut max_len = 0usize;
            let mut idx = g;
            while idx < data_chunks.len() {
                max_len = max_len.max(data_chunks[idx].len());
                idx += p;
            }
            if g >= data_chunks.len() {
                break;
            }
            let mut xor_len: u16 = 0;
            let mut xor_bytes = vec![0u8; max_len];
            let mut idx = g;
            while idx < data_chunks.len() {
                let c = data_chunks[idx];
                xor_len ^= c.len() as u16;
                xor_slice_in_place(&mut xor_bytes, c);
                idx += p;
            }
            let parity_payload_len = 2 + max_len;
            let mut buf = BytesMut::with_capacity(VIDEO_DGRAM_HEADER_LEN + parity_payload_len);
            buf.put_u8(MAGIC_MEDIA_DGRAM);
            buf.put_u8(DGRAM_KIND_VIDEO_PARITY);
            buf.put_u8(meta.flags);
            buf.put_u8(meta.codec as u8);
            buf.put_u32(meta.frame_id);
            buf.put_u16(g as u16);
            buf.put_u16(data_shards);
            buf.put_u16(parity_shards);
            buf.put_u16(parity_payload_len as u16);
            buf.put_u32(meta.capture_ts_us);
            buf.put_u16(xor_len);
            buf.put_slice(&xor_bytes);
            out.push(buf.freeze());
        }
    }

    out
}

pub fn encode_audio_datagram(pkt: &AudioPacket) -> Bytes {
    let mut buf = BytesMut::with_capacity(AUDIO_DGRAM_HEADER_LEN + pkt.opus_payload.len());
    buf.put_u8(MAGIC_MEDIA_DGRAM);
    buf.put_u8(DGRAM_KIND_AUDIO_OPUS);
    buf.put_u16(pkt.seq);
    buf.put_u32(pkt.sample_rate);
    buf.put_u32(pkt.capture_ts_us);
    buf.put_slice(&pkt.opus_payload);
    buf.freeze()
}

/// Encode an uplink client-to-host microphone audio datagram (`DGRAM_KIND_MIC_AUDIO`).
pub fn encode_mic_audio_datagram(pkt: &MicAudioPacket) -> Bytes {
    let mut buf = BytesMut::with_capacity(MIC_AUDIO_DGRAM_HEADER_LEN + pkt.payload.len());
    buf.put_u8(MAGIC_MEDIA_DGRAM);
    buf.put_u8(DGRAM_KIND_MIC_AUDIO);
    buf.put_u16(pkt.seq);
    buf.put_u8(pkt.codec);
    buf.put_u8(pkt.channels);
    buf.put_u32(pkt.sample_rate);
    buf.put_slice(&pkt.payload);
    buf.freeze()
}

const IMA_INDEX_TABLE: [i8; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

/// Stateless per-packet 4-bit IMA-ADPCM encoder for mono 16-bit PCM.
/// Each packet carries its own initial sample and step index, so a dropped UDP datagram
/// never corrupts the following packets.
pub fn encode_ima_adpcm_mono(pcm: &[i16]) -> Bytes {
    if pcm.is_empty() {
        return Bytes::new();
    }
    let deltas = pcm.len() - 1;
    let pad_flag = (deltas & 1) as u8;
    let mut predictor = i32::from(pcm[0]);
    let mut index: i32 = if deltas > 0 {
        let d0 = (i32::from(pcm[1]) - predictor).abs();
        IMA_STEP_TABLE
            .iter()
            .position(|&s| s >= d0)
            .unwrap_or(IMA_STEP_TABLE.len() - 1) as i32
    } else {
        0
    };
    let mut out = BytesMut::with_capacity(4 + deltas.div_ceil(2));
    out.put_i16_le(pcm[0]);
    out.put_u8(index as u8);
    out.put_u8(pad_flag);

    let mut cur_byte = 0u8;
    let mut has_low = false;
    for &sample in &pcm[1..] {
        let step = IMA_STEP_TABLE[index as usize];
        let mut diff = i32::from(sample) - predictor;
        let mut code = 0u8;
        if diff < 0 {
            code = 8;
            diff = -diff;
        }
        let mut delta = step >> 3;
        if diff >= step {
            code |= 4;
            diff -= step;
            delta += step;
        }
        let step2 = step >> 1;
        if diff >= step2 {
            code |= 2;
            diff -= step2;
            delta += step2;
        }
        let step4 = step >> 2;
        if diff >= step4 {
            code |= 1;
            delta += step4;
        }
        predictor = if (code & 8) != 0 {
            predictor - delta
        } else {
            predictor + delta
        }
        .clamp(i32::from(i16::MIN), i32::from(i16::MAX));
        index = (index + i32::from(IMA_INDEX_TABLE[code as usize])).clamp(0, 88);
        if !has_low {
            cur_byte = code;
            has_low = true;
        } else {
            out.put_u8(cur_byte | (code << 4));
            has_low = false;
        }
    }
    if has_low {
        out.put_u8(cur_byte);
    }
    out.freeze()
}

/// Decode a stateless mono IMA-ADPCM packet produced by [`encode_ima_adpcm_mono`].
pub fn decode_ima_adpcm_mono(data: &[u8]) -> Option<Vec<i16>> {
    if data.len() < 4 {
        return None;
    }
    let first = i16::from_le_bytes([data[0], data[1]]);
    let mut index = i32::from(data[2]);
    let pad_flag = data[3];
    if index > 88 || pad_flag > 1 {
        return None;
    }
    let body = &data[4..];
    let total_nibbles = body.len() * 2;
    if pad_flag == 1 && total_nibbles == 0 {
        return None;
    }
    let delta_count = total_nibbles.saturating_sub(pad_flag as usize);
    let mut out = Vec::with_capacity(1 + delta_count);
    out.push(first);
    let mut predictor = i32::from(first);
    let mut decoded = 0usize;
    for &byte in body {
        for shift in [0u8, 4u8] {
            if decoded >= delta_count {
                break;
            }
            let code = (byte >> shift) & 0x0F;
            let step = IMA_STEP_TABLE[index as usize];
            let mut delta = step >> 3;
            if (code & 4) != 0 {
                delta += step;
            }
            if (code & 2) != 0 {
                delta += step >> 1;
            }
            if (code & 1) != 0 {
                delta += step >> 2;
            }
            predictor = if (code & 8) != 0 {
                predictor - delta
            } else {
                predictor + delta
            }
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX));
            index = (index + i32::from(IMA_INDEX_TABLE[code as usize])).clamp(0, 88);
            out.push(predictor as i16);
            decoded += 1;
        }
    }
    Some(out)
}

/// Decode a received uplink [`MicAudioPacket`] into signed 16-bit PCM samples.
pub fn decode_mic_audio_pcm16(pkt: &MicAudioPacket) -> Option<Vec<i16>> {
    match pkt.codec {
        MIC_CODEC_PCM16 => {
            if pkt.payload.len() % 2 != 0 {
                return None;
            }
            let mut out = Vec::with_capacity(pkt.payload.len() / 2);
            for chunk in pkt.payload.chunks_exact(2) {
                out.push(i16::from_le_bytes([chunk[0], chunk[1]]));
            }
            Some(out)
        }
        MIC_CODEC_IMA_ADPCM if pkt.channels == 1 => decode_ima_adpcm_mono(&pkt.payload),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoNackPacket {
    pub frame_id: u32,
    pub missing_shards: Vec<u16>,
}

/// Encode a lightweight receiver-to-host per-shard NACK request (`DGRAM_KIND_VIDEO_NACK`).
/// Caps shard indices per packet at 48 so a single tiny UDP datagram fits cleanly in 102 bytes.
pub fn encode_video_nack_datagram(pkt: &VideoNackPacket) -> Bytes {
    let count = pkt.missing_shards.len().min(48);
    let mut buf = BytesMut::with_capacity(8 + count * 2);
    buf.put_u8(MAGIC_MEDIA_DGRAM);
    buf.put_u8(DGRAM_KIND_VIDEO_NACK);
    buf.put_u32(pkt.frame_id);
    buf.put_u16(count as u16);
    for &idx in pkt.missing_shards.iter().take(count) {
        buf.put_u16(idx);
    }
    buf.freeze()
}

pub enum ParsedMediaDatagram {
    VideoShard {
        header: VideoShardHeader,
        payload: Bytes,
    },
    Audio(AudioPacket),
    VideoNack(VideoNackPacket),
    MicAudio(MicAudioPacket),
}

pub fn parse_media_datagram(raw: Bytes) -> Option<ParsedMediaDatagram> {
    if raw.len() < 2 || raw[0] != MAGIC_MEDIA_DGRAM {
        return None;
    }
    match raw[1] {
        DGRAM_KIND_VIDEO_DATA | DGRAM_KIND_VIDEO_PARITY => {
            if raw.len() < VIDEO_DGRAM_HEADER_LEN {
                return None;
            }
            let codec = VideoCodec::from_u8(raw[3])?;
            let frame_id = u32::from_be_bytes(raw[4..8].try_into().ok()?);
            let shard_idx = u16::from_be_bytes(raw[8..10].try_into().ok()?);
            let data_shards = u16::from_be_bytes(raw[10..12].try_into().ok()?);
            let parity_shards = u16::from_be_bytes(raw[12..14].try_into().ok()?);
            let payload_len = u16::from_be_bytes(raw[14..16].try_into().ok()?);
            let capture_ts_us = u32::from_be_bytes(raw[16..20].try_into().ok()?);
            let body = raw.slice(VIDEO_DGRAM_HEADER_LEN..);
            if body.len() != payload_len as usize || data_shards == 0 {
                return None;
            }
            Some(ParsedMediaDatagram::VideoShard {
                header: VideoShardHeader {
                    kind: raw[1],
                    flags: raw[2],
                    codec,
                    frame_id,
                    shard_idx,
                    data_shards,
                    parity_shards,
                    payload_len,
                    capture_ts_us,
                },
                payload: body,
            })
        }
        DGRAM_KIND_AUDIO_OPUS => {
            if raw.len() < AUDIO_DGRAM_HEADER_LEN {
                return None;
            }
            let seq = u16::from_be_bytes(raw[2..4].try_into().ok()?);
            let sample_rate = u32::from_be_bytes(raw[4..8].try_into().ok()?);
            let capture_ts_us = u32::from_be_bytes(raw[8..12].try_into().ok()?);
            Some(ParsedMediaDatagram::Audio(AudioPacket {
                seq,
                sample_rate,
                capture_ts_us,
                opus_payload: raw.slice(AUDIO_DGRAM_HEADER_LEN..),
            }))
        }
        DGRAM_KIND_VIDEO_NACK => {
            if raw.len() < 8 {
                return None;
            }
            let frame_id = u32::from_be_bytes(raw[2..6].try_into().ok()?);
            let count = u16::from_be_bytes(raw[6..8].try_into().ok()?) as usize;
            if count == 0 || count > 48 || raw.len() != 8 + count * 2 {
                return None;
            }
            let mut missing_shards = Vec::with_capacity(count);
            for i in 0..count {
                let off = 8 + i * 2;
                missing_shards.push(u16::from_be_bytes([raw[off], raw[off + 1]]));
            }
            Some(ParsedMediaDatagram::VideoNack(VideoNackPacket {
                frame_id,
                missing_shards,
            }))
        }
        DGRAM_KIND_MIC_AUDIO => {
            if raw.len() <= MIC_AUDIO_DGRAM_HEADER_LEN || raw.len() > 1450 {
                return None;
            }
            let seq = u16::from_be_bytes([raw[2], raw[3]]);
            let codec = raw[4];
            let channels = raw[5];
            let sample_rate = u32::from_be_bytes(raw[6..10].try_into().ok()?);
            if !(1..=2).contains(&channels) || !(8_000..=48_000).contains(&sample_rate) {
                return None;
            }
            Some(ParsedMediaDatagram::MicAudio(MicAudioPacket {
                seq,
                codec,
                channels,
                sample_rate,
                payload: raw.slice(MIC_AUDIO_DGRAM_HEADER_LEN..),
            }))
        }
        _ => None,
    }
}

/// Encode a complete video frame for reliable QUIC uni-stream delivery (used for giant keyframes
/// exceeding `MAX_DATAGRAM_SHARDS_PER_FRAME` or tiny MTU paths).
pub fn encode_uni_video_frame(meta: VideoFrameMeta, payload: &[u8]) -> Bytes {
    let mut buf = BytesMut::with_capacity(16 + payload.len());
    buf.put_u8(MAGIC_UNI_VIDEO);
    buf.put_u8(meta.flags);
    buf.put_u8(meta.codec as u8);
    buf.put_u8(0);
    buf.put_u32(meta.frame_id);
    buf.put_u32(meta.capture_ts_us);
    buf.put_u32(payload.len() as u32);
    buf.put_slice(payload);
    buf.freeze()
}

pub fn decode_uni_video_frame(raw: Bytes) -> Option<VideoFrame> {
    if raw.len() < 16 || raw[0] != MAGIC_UNI_VIDEO {
        return None;
    }
    let flags = raw[1];
    let codec = VideoCodec::from_u8(raw[2])?;
    let frame_id = u32::from_be_bytes(raw[4..8].try_into().ok()?);
    let capture_ts_us = u32::from_be_bytes(raw[8..12].try_into().ok()?);
    let payload_len = u32::from_be_bytes(raw[12..16].try_into().ok()?) as usize;
    if raw.len() != 16 + payload_len {
        return None;
    }
    Some(VideoFrame {
        meta: VideoFrameMeta {
            frame_id,
            codec,
            flags,
            capture_ts_us,
        },
        payload: raw.slice(16..),
        recovered_via_fec: false,
    })
}

/// Encode a single video frame inside a persistent GOP-framed QUIC uni-stream
/// (`MAGIC_GOP_VIDEO_STREAM`). Each frame carries a self-syncing 16-byte header followed by
/// `payload.len()` bytes so consecutive frames stream back-to-back with zero per-frame stream
/// setup overhead, zero datagram burst loss, and zero FEC bandwidth tax.
pub fn encode_gop_stream_frame(meta: VideoFrameMeta, payload: &[u8]) -> Bytes {
    let mut buf = BytesMut::with_capacity(16 + payload.len());
    buf.put_u8(MAGIC_GOP_VIDEO_STREAM);
    buf.put_u8(meta.flags);
    buf.put_u8(meta.codec as u8);
    buf.put_u8(0);
    buf.put_u32(meta.frame_id);
    buf.put_u32(meta.capture_ts_us);
    buf.put_u32(payload.len() as u32);
    buf.put_slice(payload);
    buf.freeze()
}

/// Parse the 16-byte per-frame header from a persistent GOP-framed QUIC uni-stream.
/// Returns `(meta, payload_len)` capped at 16 MiB to guard against malformed framing.
pub fn decode_gop_stream_header(hdr: &[u8; 16]) -> Option<(VideoFrameMeta, usize)> {
    if hdr[0] != MAGIC_GOP_VIDEO_STREAM {
        return None;
    }
    let flags = hdr[1];
    let codec = VideoCodec::from_u8(hdr[2])?;
    let frame_id = u32::from_be_bytes(hdr[4..8].try_into().ok()?);
    let capture_ts_us = u32::from_be_bytes(hdr[8..12].try_into().ok()?);
    let payload_len = u32::from_be_bytes(hdr[12..16].try_into().ok()?) as usize;
    if payload_len > 16 * 1024 * 1024 {
        return None;
    }
    Some((
        VideoFrameMeta {
            frame_id,
            codec,
            flags,
            capture_ts_us,
        },
        payload_len,
    ))
}

pub fn encode_clipboard_stream(pkt: &CoreClipboardPacket) -> Result<Bytes, String> {
    let max_len = match pkt.kind {
        CLIP_KIND_TEXT => MAX_CLIP_TEXT_BYTES,
        CLIP_KIND_PNG => MAX_CLIP_PNG_BYTES,
        other => return Err(format!("invalid clipboard kind: {other}")),
    };
    if pkt.data.is_empty() || pkt.data.len() > max_len {
        return Err(format!("clipboard payload length out of range: {}", pkt.data.len()));
    }
    let mut buf = BytesMut::with_capacity(48 + pkt.data.len());
    buf.put_u8(MAGIC_CLIPBOARD_STREAM);
    buf.put_u8(pkt.kind);
    buf.put_u16(0);
    buf.put_u64(pkt.seq);
    buf.put_slice(&pkt.sha256);
    buf.put_u32(pkt.data.len() as u32);
    buf.put_slice(&pkt.data);
    Ok(buf.freeze())
}

pub async fn read_clipboard_stream_after_magic<R: tokio::io::AsyncRead + Unpin>(
    r: &mut R,
) -> Result<CoreClipboardPacket, String> {
    use tokio::io::AsyncReadExt;
    let mut hdr = [0u8; 47];
    r.read_exact(&mut hdr)
        .await
        .map_err(|e| format!("read clipboard header: {e}"))?;
    let kind = hdr[0];
    let max_len = match kind {
        CLIP_KIND_TEXT => MAX_CLIP_TEXT_BYTES,
        CLIP_KIND_PNG => MAX_CLIP_PNG_BYTES,
        other => return Err(format!("invalid clipboard kind: {other}")),
    };
    let seq = u64::from_be_bytes(hdr[3..11].try_into().map_err(|_| "clip seq slice")?);
    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&hdr[11..43]);
    let data_len = u32::from_be_bytes(hdr[43..47].try_into().map_err(|_| "clip len slice")?) as usize;
    if data_len == 0 || data_len > max_len {
        return Err(format!(
            "clipboard payload length out of range: {data_len} > {max_len}"
        ));
    }
    let mut body = vec![0u8; data_len];
    r.read_exact(&mut body)
        .await
        .map_err(|e| format!("read clipboard body: {e}"))?;
    Ok(CoreClipboardPacket {
        kind,
        seq,
        sha256,
        data: Bytes::from(body),
    })
}

struct InFlightFrame {
    meta: VideoFrameMeta,
    data_shards: usize,
    parity_shards: usize,
    received_data: usize,
    received_parity: usize,
    max_data_shard_seen: usize,
    data: Vec<Option<Bytes>>,
    parity: Vec<Option<Bytes>>,
    first_seen: Instant,
    last_seen: Instant,
    used_fec: bool,
    nacked_shards: HashSet<u16>,
    last_nack_sent: Option<Instant>,
    used_nack: bool,
}

impl InFlightFrame {
    fn try_recover_with_fec(&mut self) {
        if self.received_parity == 0 || self.received_data >= self.data_shards {
            return;
        }
        let p = self.parity_shards;
        for g in 0..p {
            let Some(ref parity_buf) = self.parity[g] else {
                continue;
            };
            if parity_buf.len() < 2 || g >= self.data_shards {
                continue;
            }
            let mut missing_idx: Option<usize> = None;
            let mut missing_count = 0usize;
            let mut i = g;
            while i < self.data_shards {
                if self.data[i].is_none() {
                    missing_idx = Some(i);
                    missing_count += 1;
                }
                i += p;
            }
            if missing_count != 1 {
                continue;
            }
            let m = missing_idx.unwrap();
            let mut rec_len = u16::from_be_bytes([parity_buf[0], parity_buf[1]]);
            let mut rec = parity_buf[2..].to_vec();
            let mut i = g;
            while i < self.data_shards {
                if i != m {
                    if let Some(ref other) = self.data[i] {
                        rec_len ^= other.len() as u16;
                        xor_slice_in_place(&mut rec, other);
                    }
                }
                i += p;
            }
            let final_len = rec_len as usize;
            if final_len <= rec.len() {
                rec.truncate(final_len);
                self.data[m] = Some(Bytes::from(rec));
                self.received_data += 1;
                self.used_fec = true;
            }
        }
    }

    fn assemble(self) -> VideoFrame {
        let total: usize = self
            .data
            .iter()
            .filter_map(|s| s.as_ref().map(|b| b.len()))
            .sum();
        let mut out = BytesMut::with_capacity(total);
        for shard in self.data.into_iter().flatten() {
            out.put_slice(&shard);
        }
        VideoFrame {
            meta: self.meta,
            payload: out.freeze(),
            recovered_via_fec: self.used_fec,
        }
    }
}

#[derive(Debug, Default)]
pub struct ReassembleEvent {
    pub frames: Vec<VideoFrame>,
    pub dropped_frames: u32,
    pub request_idr: bool,
    pub nacks: Vec<VideoNackPacket>,
}

/// Jitter-tolerant video frame reassembler with instant balanced XOR-FEC recovery,
/// per-shard UDP NACK fast retransmission, short-window in-order reorder buffer
/// (so a tiny 2-shard frame N+1 never murders a healthy 22-shard frame N still in flight!),
/// strict post-loss keyframe gating, and real packet-loss accounting for ABR.
pub struct VideoReassembler {
    in_flight: BTreeMap<u32, InFlightFrame>,
    ready: BTreeMap<u32, (VideoFrame, Instant)>,
    gap_nacks: BTreeMap<u32, Instant>,
    last_emitted_frame_id: Option<u32>,
    last_keyframe_id: Option<u32>,
    awaiting_keyframe: bool,
    interval_emitted: u64,
    interval_dropped: u64,
    max_frame_age: Duration,
    max_reorder_wait: Duration,
    max_in_flight: usize,
    nack_delay: Duration,
    nack_retry_interval: Duration,
    path_rtt: Duration,
    nack_recovered_total: u64,
    idr_requested_total: u64,
    #[cfg(test)]
    test_time: Option<Instant>,
}

impl Default for VideoReassembler {
    fn default() -> Self {
        Self::new(Duration::from_millis(80), 12)
    }
}

impl VideoReassembler {
    pub fn new(max_frame_age: Duration, max_in_flight: usize) -> Self {
        Self {
            in_flight: BTreeMap::new(),
            ready: BTreeMap::new(),
            gap_nacks: BTreeMap::new(),
            last_emitted_frame_id: None,
            last_keyframe_id: None,
            awaiting_keyframe: true,
            interval_emitted: 0,
            interval_dropped: 0,
            max_frame_age,
            max_reorder_wait: Duration::from_millis(24),
            max_in_flight: max_in_flight.max(6),
            nack_delay: Duration::from_millis(2),
            nack_retry_interval: Duration::from_millis(8),
            path_rtt: Duration::ZERO,
            nack_recovered_total: 0,
            idr_requested_total: 0,
            #[cfg(test)]
            test_time: None,
        }
    }

    fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(t) = self.test_time {
            return t;
        }
        Instant::now()
    }

    // Freeze only the reassembler under test, never the live QUIC loopback.
    #[cfg(test)]
    fn advance_ms(&mut self, ms: u64) {
        self.test_time = Some(self.now() + Duration::from_millis(ms));
    }

    /// A resent shard needs a round trip to arrive. On a long path the short limits meant
    /// for a LAN give up on every frame before that, and no picture ever completes.
    pub fn set_path_rtt(&mut self, rtt: Duration) {
        self.path_rtt = rtt.min(Duration::from_millis(300));
    }

    fn reorder_wait(&self) -> Duration {
        self.max_reorder_wait.max(self.path_rtt * 5 / 4)
    }

    fn frame_age_limit(&self) -> Duration {
        self.max_frame_age.max(self.path_rtt * 3 / 2 + Duration::from_millis(20))
    }

    /// How many frames can wait for a missing one, at up to 120 frames a second.
    fn waiting_limit(&self, short: usize) -> usize {
        short.max(self.reorder_wait().as_millis() as usize / 8 + 2)
    }

    /// A slow link needs many round trips for a keyframe, and some time for a window that opens.
    /// Keep a frame that still makes progress, because replacing it would start the same
    /// transfer over.
    fn expired(&self, f: &InFlightFrame, now: Instant) -> bool {
        let limit = self.frame_age_limit();
        let longest = if f.meta.is_keyframe() { Duration::from_millis(1500) } else { limit * 3 };
        now.saturating_duration_since(f.last_seen) > limit || now.saturating_duration_since(f.first_seen) > longest
    }

    fn keyframe_arriving(&self) -> bool {
        self.arriving_keyframe().is_some()
    }

    fn arriving_keyframe(&self) -> Option<u32> {
        let now = self.now();
        let mut arriving = self.in_flight.iter().filter(|(_, f)| f.meta.is_keyframe() && !self.expired(f, now));
        arriving.next_back().map(|(&id, _)| id)
    }

    /// After a loss, only a keyframe and what follows it can be drawn.
    fn is_of_use(&self, frame_id: u32, is_keyframe: bool) -> bool {
        !self.awaiting_keyframe
            || is_keyframe
            || self.arriving_keyframe().is_some_and(|key| frame_id > key && frame_id - key < 10_000)
    }

    /// The least time between two keyframe requests. An earlier one cannot have been answered.
    pub fn keyframe_request_gap(&self) -> Duration {
        Duration::from_millis(65).max(self.path_rtt * 5 / 4 + Duration::from_millis(20))
    }

    pub fn smoothness_stats(&self) -> (u64, u64) {
        (self.nack_recovered_total, self.idr_requested_total)
    }

    fn collect_pending_nacks(&mut self, ev: &mut ReassembleEvent) {
        const MAX_PER_NACK: usize = 16;
        let now = self.now();
        let retry = self.nack_retry_interval.max(self.path_rtt * 9 / 8);
        let max_seen_id = self
            .in_flight
            .keys()
            .copied()
            .chain(self.ready.keys().copied())
            .max();
        for (&frame_id, f) in self.in_flight.iter_mut() {
            let missing_cnt = f.data_shards.saturating_sub(f.received_data);
            // At most three batches fit the normal reorder window (4 + 8 + 8 ms).
            if missing_cnt == 0 || missing_cnt > 3 * MAX_PER_NACK {
                continue;
            }
            let large_gap = missing_cnt > MAX_PER_NACK;
            if large_gap && (f.received_parity == 0 || f.received_data == 0) {
                continue;
            }
            let has_newer = max_seen_id
                .map(|m| m > frame_id && m.wrapping_sub(frame_id) < 10_000)
                .unwrap_or(false);
            // Measure stall from the MOST RECENT shard received for this frame (`last_seen`),
            // NOT `first_seen`: a large 4K/4:4:4 frame's datagram train naturally spans 2–6ms
            // in flight. NACKing while shards are still arriving causes a self-amplifying
            // duplicate-retransmission storm that collapses QUIC CWND!
            let idle = now.saturating_duration_since(f.last_seen);
            let stalled = idle >= self.nack_delay
                || (has_newer && idle >= Duration::from_millis(2));
            if !stalled {
                continue;
            }
            // A parity shard confirms the sender reached the end of the data train.
            // For a large burst, wait twice as long and require progress between batches.
            if large_gap
                && (idle < self.nack_delay.saturating_mul(2)
                    || f.last_nack_sent.is_some_and(|sent| sent >= f.last_seen))
            {
                continue;
            }
            if let Some(prev) = f.last_nack_sent {
                if now.saturating_duration_since(prev) < retry {
                    continue;
                }
            }
            // Only NACK trailing shards beyond `max_data_shard_seen` once parity shards,
            // a newer frame, or a slightly longer idle gap confirms the tail actually dropped.
            // On a long path the sender may only be slow, and then it would send them twice.
            let include_tail = f.received_parity > 0
                || has_newer
                || idle >= self.nack_delay.saturating_mul(2).max(self.path_rtt / 4);
            let mut missing_shards = Vec::with_capacity(missing_cnt.min(MAX_PER_NACK));
            for (idx, slot) in f.data.iter().enumerate() {
                if slot.is_none() && (include_tail || idx < f.max_data_shard_seen) {
                    let s_idx = idx as u16;
                    if !f.nacked_shards.insert(s_idx) && large_gap {
                        continue;
                    }
                    missing_shards.push(s_idx);
                    if missing_shards.len() == MAX_PER_NACK {
                        break;
                    }
                }
            }
            if !missing_shards.is_empty() {
                f.last_nack_sent = Some(now);
                ev.nacks.push(VideoNackPacket {
                    frame_id,
                    missing_shards,
                });
            }
        }
        // A small frame whose datagrams all got lost never enters `in_flight`.
        // Ask for its first shards as soon as a later frame has waited `nack_delay`.
        if !self.awaiting_keyframe {
            if let Some(last) = self.last_emitted_frame_id {
                let first_ready = self.ready.iter().next().map(|(&id, &(_, at))| (id, at));
                let first_in_flight = self
                    .in_flight
                    .iter()
                    .find(|(&id, _)| {
                        let d = id.wrapping_sub(last);
                        d > 0 && d < 10_000
                    })
                    .map(|(&id, f)| (id, f.first_seen));
                let first_after = match (first_ready, first_in_flight) {
                    (Some((r_id, r_at)), Some((f_id, f_at))) => {
                        if r_id.wrapping_sub(last) <= f_id.wrapping_sub(last) {
                            Some((r_id, r_at))
                        } else {
                            Some((f_id, f_at))
                        }
                    }
                    (a, b) => a.or(b),
                };
                if let Some((next_seen, seen_at)) = first_after {
                    let gap = next_seen.wrapping_sub(last).saturating_sub(1);
                    if gap > 0 && gap <= 8 && now.saturating_duration_since(seen_at) >= self.nack_delay {
                        for offset in 1..=gap {
                            let missing_id = last.wrapping_add(offset);
                            if self.in_flight.contains_key(&missing_id)
                                || self.ready.contains_key(&missing_id)
                            {
                                continue;
                            }
                            if let Some(&prev) = self.gap_nacks.get(&missing_id) {
                                if now.saturating_duration_since(prev) < retry {
                                    continue;
                                }
                            }
                            self.gap_nacks.insert(missing_id, now);
                            ev.nacks.push(VideoNackPacket {
                                frame_id: missing_id,
                                missing_shards: vec![0, 1],
                            });
                        }
                    }
                }
            }
        }
    }

    /// Periodic poll used by the media receiver loop to emit targeted NACKs for stalled
    /// frames even when no subsequent datagram has arrived yet, and expire stale frames.
    pub fn poll_nacks(&mut self) -> ReassembleEvent {
        let mut ev = ReassembleEvent::default();
        self.gc_expired(&mut ev);
        self.check_reorder_timeout(&mut ev);
        self.collect_pending_nacks(&mut ev);
        if ev.request_idr {
            self.idr_requested_total += 1;
        }
        ev
    }

    pub fn mark_awaiting_keyframe(&mut self) {
        self.awaiting_keyframe = true;
        self.ready.clear();
        self.gap_nacks.clear();
    }

    /// Reset frame-sequence watermark and jitter/reorder buffers after a remote host restart
    /// where `frame_seq` restarts at 1. Preserves cumulative smoothness diagnostics.
    pub fn reset_for_new_stream(&mut self) {
        self.in_flight.clear();
        self.ready.clear();
        self.gap_nacks.clear();
        self.last_emitted_frame_id = None;
        self.last_keyframe_id = None;
        self.awaiting_keyframe = true;
        self.interval_emitted = 0;
        self.interval_dropped = 0;
    }

    /// Return frame-loss ratio in parts-per-million over the last measurement interval and reset counters.
    pub fn take_loss_ppm(&mut self) -> u32 {
        let total = self.interval_emitted + self.interval_dropped;
        let ppm = if total > 0 {
            ((self.interval_dropped.saturating_mul(1_000_000)) / total).min(1_000_000) as u32
        } else {
            0
        };
        self.interval_emitted = 0;
        self.interval_dropped = 0;
        ppm
    }

    fn drain_ready_in_order(&mut self, ev: &mut ReassembleEvent) {
        while let Some(last) = self.last_emitted_frame_id {
            let next_id = last.wrapping_add(1);
            if let Some((f, _)) = self.ready.remove(&next_id) {
                self.in_flight.remove(&next_id);
                self.gap_nacks.remove(&next_id);
                self.last_emitted_frame_id = Some(next_id);
                self.interval_emitted += 1;
                ev.frames.push(f);
            } else {
                break;
            }
        }
    }

    fn check_reorder_timeout(&mut self, ev: &mut ReassembleEvent) {
        if self.ready.is_empty() || self.awaiting_keyframe {
            return;
        }
        let now = self.now();
        let oldest_age = self
            .ready
            .values()
            .map(|(_, ts)| now.duration_since(*ts))
            .max()
            .unwrap_or_default();
        if oldest_age >= self.reorder_wait() || self.ready.len() >= self.waiting_limit(5) {
            #[cfg(test)]
            eprintln!(
                "reorder limit: last={:?} age={oldest_age:?} ready={:?}",
                self.last_emitted_frame_id,
                self.ready.keys()
            );
            // Genuine unrecoverable gap before the buffered ready frames:
            // prune dead older in-flight/ready frames and request a clean IDR.
            let drop_cnt = self.ready.len().max(1) as u32;
            self.ready.clear();
            self.gap_nacks.clear();
            self.in_flight.retain(|_, f| f.meta.is_keyframe());
            ev.dropped_frames += drop_cnt;
            self.interval_dropped += drop_cnt as u64;
            self.awaiting_keyframe = true;
            ev.request_idr = !self.keyframe_arriving();
        }
    }

    fn on_frame_completed(&mut self, frame: VideoFrame, ev: &mut ReassembleEvent) {
        let completed_id = frame.meta.frame_id;
        let is_kf = frame.meta.is_keyframe();

        if is_kf {
            if let Some(last_kf) = self.last_keyframe_id {
                if completed_id <= last_kf && last_kf.wrapping_sub(completed_id) < 10_000 {
                    return;
                }
            }
            // Keyframe resets the reference chain cleanly: discard any older incomplete frames
            let stale_if: Vec<u32> = self
                .in_flight
                .keys()
                .copied()
                .filter(|&k| k <= completed_id && completed_id.wrapping_sub(k) < 10_000)
                .collect();
            for k in stale_if {
                self.in_flight.remove(&k);
            }
            let stale_r: Vec<u32> = self
                .ready
                .keys()
                .copied()
                .filter(|&k| k <= completed_id && completed_id.wrapping_sub(k) < 10_000)
                .collect();
            for k in stale_r {
                self.ready.remove(&k);
            }
            self.gap_nacks
                .retain(|&k, _| !(k <= completed_id && completed_id.wrapping_sub(k) < 10_000));
            // Frames the host skipped to catch up are lost as well.
            if let Some(last) = self.last_emitted_frame_id {
                let skipped = completed_id.wrapping_sub(last).wrapping_sub(1);
                if skipped < 1_000 {
                    self.interval_dropped += u64::from(skipped);
                }
            }
            self.awaiting_keyframe = false;
            self.last_keyframe_id = Some(completed_id);
            self.last_emitted_frame_id = Some(completed_id);
            self.interval_emitted += 1;
            ev.frames.push(frame);
            self.drain_ready_in_order(ev);
            return;
        }

        if let Some(last) = self.last_emitted_frame_id {
            if completed_id <= last && last.wrapping_sub(completed_id) < 10_000 {
                return;
            }
        }

        if self.awaiting_keyframe {
            // Never feed broken P-frames into VideoToolbox / D3D11!
            if self.is_of_use(completed_id, false) {
                let now = self.now();
                self.ready.entry(completed_id).or_insert((frame, now));
            } else {
                ev.request_idr = !self.keyframe_arriving();
            }
            return;
        }

        let is_exact_next = self
            .last_emitted_frame_id
            .map(|prev| completed_id == prev.wrapping_add(1))
            .unwrap_or(false);
        if is_exact_next {
            self.gap_nacks.remove(&completed_id);
            self.last_emitted_frame_id = Some(completed_id);
            self.interval_emitted += 1;
            ev.frames.push(frame);
            self.drain_ready_in_order(ev);
        } else {
            // Frame completed slightly ahead of an in-flight datagram or uni-stream frame:
            // hold it briefly in the reorder buffer instead of murdering the healthy older frame!
            let now = self.now();
            self.ready.entry(completed_id).or_insert((frame, now));
            self.check_reorder_timeout(ev);
        }
    }

    pub fn push_shard(&mut self, header: VideoShardHeader, payload: Bytes) -> ReassembleEvent {
        let mut ev = ReassembleEvent::default();

        if let Some(last) = self.last_emitted_frame_id {
            // Drop stale shards belonging to frames already emitted or superseded
            if header.frame_id <= last && (last.wrapping_sub(header.frame_id) < 10_000) {
                return ev;
            }
        }
        if self.ready.contains_key(&header.frame_id) {
            return ev;
        }

        let ds = header.data_shards as usize;
        let ps = header.parity_shards as usize;
        if ds == 0 || ds > 4096 || ps > 2048 {
            return ev;
        }
        if !self.is_of_use(header.frame_id, header.flags & VIDEO_FLAG_KEYFRAME != 0) {
            // Asking for the rest of it would only delay the keyframe.
            self.gc_expired(&mut ev);
            ev.request_idr = !self.keyframe_arriving();
            self.idr_requested_total += u64::from(ev.request_idr);
            return ev;
        }

        let now = self.now();
        let from_gap = self.gap_nacks.remove(&header.frame_id).is_some();
        let entry = self.in_flight.entry(header.frame_id).or_insert_with(|| {
            InFlightFrame {
                meta: VideoFrameMeta {
                    frame_id: header.frame_id,
                    codec: header.codec,
                    flags: header.flags,
                    capture_ts_us: header.capture_ts_us,
                },
                data_shards: ds,
                parity_shards: ps,
                received_data: 0,
                received_parity: 0,
                max_data_shard_seen: 0,
                data: vec![None; ds],
                parity: vec![None; ps],
                first_seen: now,
                last_seen: now,
                used_fec: false,
                nacked_shards: HashSet::new(),
                last_nack_sent: None,
                used_nack: from_gap,
            }
        });

        let idx = header.shard_idx as usize;
        match header.kind {
            DGRAM_KIND_VIDEO_DATA if idx < entry.data_shards => {
                if entry.data[idx].is_none() {
                    if entry.nacked_shards.contains(&(idx as u16)) {
                        entry.used_nack = true;
                    }
                    entry.data[idx] = Some(payload);
                    entry.received_data += 1;
                    entry.last_seen = now;
                    if idx > entry.max_data_shard_seen {
                        entry.max_data_shard_seen = idx;
                    }
                }
            }
            DGRAM_KIND_VIDEO_PARITY if idx < entry.parity_shards => {
                if entry.parity[idx].is_none() {
                    entry.parity[idx] = Some(payload);
                    entry.received_parity += 1;
                    entry.last_seen = now;
                }
            }
            _ => return ev,
        }

        entry.try_recover_with_fec();

        if entry.received_data == entry.data_shards {
            let completed = self.in_flight.remove(&header.frame_id).unwrap();
            if completed.used_nack {
                self.nack_recovered_total += 1;
            }
            self.on_frame_completed(completed.assemble(), &mut ev);
        } else {
            self.gc_expired(&mut ev);
            self.check_reorder_timeout(&mut ev);
            self.collect_pending_nacks(&mut ev);
        }

        if ev.request_idr {
            self.idr_requested_total += 1;
        }
        ev
    }

    /// Submit a complete frame delivered out-of-band over a reliable QUIC uni-stream
    /// through the exact same reorder buffer & keyframe gate as datagram frames.
    pub fn push_external_frame(&mut self, frame: VideoFrame) -> ReassembleEvent {
        let mut ev = ReassembleEvent::default();
        self.in_flight.remove(&frame.meta.frame_id);
        self.on_frame_completed(frame, &mut ev);
        if ev.request_idr {
            self.idr_requested_total += 1;
        }
        ev
    }

    fn gc_expired(&mut self, ev: &mut ReassembleEvent) {
        let now = self.now();
        let expired: Vec<u32> = self
            .in_flight
            .iter()
            .filter(|(_, f)| self.expired(f, now))
            .map(|(&k, _)| k)
            .collect();
        for k in expired {
            #[cfg(test)]
            if let Some(f) = self.in_flight.get(&k) {
                eprintln!(
                    "expired: fid={k} age={:?} idle={:?} data={}/{} parity={}/{} nacked={:?}",
                    now.duration_since(f.first_seen),
                    now.duration_since(f.last_seen),
                    f.received_data,
                    f.data_shards,
                    f.received_parity,
                    f.parity_shards,
                    f.nacked_shards
                );
            }
            self.in_flight.remove(&k);
            ev.dropped_frames += 1;
            self.interval_dropped += 1;
            self.awaiting_keyframe = true;
            self.ready.clear();
            self.gap_nacks.clear();
            ev.request_idr |= !self.keyframe_arriving();
        }
        while self.in_flight.len() > self.waiting_limit(self.max_in_flight) {
            let oldest = self.in_flight.iter().find(|(_, f)| !f.meta.is_keyframe()).map(|(&k, _)| k);
            if let Some(oldest) = oldest.or_else(|| self.in_flight.keys().next().copied()) {
                self.in_flight.remove(&oldest);
                ev.dropped_frames += 1;
                self.interval_dropped += 1;
                self.awaiting_keyframe = true;
                self.ready.clear();
                self.gap_nacks.clear();
                ev.request_idr |= !self.keyframe_arriving();
            } else {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_video_datagrams_fit_negotiated_limit_including_fec_length() {
        let meta = VideoFrameMeta {
            frame_id: 1,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME,
            capture_ts_us: 0,
        };
        let payload = [0x5a; 4500];
        assert_eq!(video_shard_capacity(277, 4), None);
        assert_eq!(video_shard_capacity(1140, 0), Some(1120));
        assert_eq!(video_shard_capacity(1140, 4), Some(1118));
        for limit in [278, 1139, 1140, 1141, 1142, 1250] {
            for fec in [0, 4] {
                let cap = video_shard_capacity(limit, fec).unwrap();
                let packets = packetize_video_frame(meta, &payload, cap, fec);
                assert_eq!(
                    packets.iter().any(|p| p[1] == DGRAM_KIND_VIDEO_PARITY),
                    fec != 0
                );
                assert!(
                    packets.iter().all(|p| p.len() <= limit),
                    "limit={limit} fec={fec}"
                );
            }
        }
    }

    fn shards(id: u32, key: bool, len: usize) -> Vec<(VideoShardHeader, Bytes)> {
        let flags = if key { VIDEO_FLAG_KEYFRAME } else { 0 };
        let meta = VideoFrameMeta { frame_id: id, codec: VideoCodec::Hevc, flags, capture_ts_us: 0 };
        packetize_video_frame(meta, &vec![7; len], 1000, 0)
            .into_iter()
            .map(|p| match parse_media_datagram(p) {
                Some(ParsedMediaDatagram::VideoShard { header, payload }) => (header, payload),
                _ => panic!("expected video shard"),
            })
            .collect()
    }

    #[test]
    fn a_slow_keyframe_completes_while_it_makes_progress() {
        let mut r = VideoReassembler::default();
        r.test_time = Some(Instant::now());
        r.set_path_rtt(Duration::from_millis(80));
        let key = shards(1, true, 20_000);
        let last = key.len() - 1;
        for (i, (header, payload)) in key.into_iter().enumerate() {
            let ev = r.push_shard(header, payload);
            assert!(!ev.request_idr, "asked again at shard {i}");
            assert_eq!(ev.frames.len(), usize::from(i == last));
            r.advance_ms(40);
            assert!(!r.poll_nacks().request_idr);
        }
        // One that stopped arriving is given up on.
        let (header, payload) = shards(2, true, 20_000).remove(0);
        r.push_shard(header, payload);
        r.advance_ms(300);
        assert!(r.poll_nacks().request_idr);
    }

    #[test]
    fn after_a_loss_only_what_can_be_drawn_is_asked_for() {
        let mut r = VideoReassembler::default();
        r.test_time = Some(Instant::now());
        r.set_path_rtt(Duration::from_millis(80));
        let push = |r: &mut VideoReassembler, shards: Vec<(VideoShardHeader, Bytes)>| {
            let events: Vec<_> = shards.into_iter().map(|(header, payload)| r.push_shard(header, payload)).collect();
            let shown: Vec<u32> = events.iter().flat_map(|ev| &ev.frames).map(|f| f.meta.frame_id).collect();
            (shown, events.iter().any(|ev| ev.request_idr), events.iter().any(|ev| !ev.nacks.is_empty()))
        };
        assert_eq!(push(&mut r, shards(1, true, 3_000)).0, [1]);
        // Picture 2 never arrives as a whole.
        push(&mut r, shards(2, false, 5_000).split_off(4));
        r.advance_ms(300);
        assert!(r.poll_nacks().request_idr);
        // The host still sends shards of it. They are of no use any more.
        assert_eq!(push(&mut r, shards(2, false, 5_000).split_off(3)), (vec![], true, false));
        r.advance_ms(40);
        assert!(r.poll_nacks().nacks.is_empty());
        // A keyframe misses a shard. What comes after it waits, and appears together with it.
        let mut key = shards(3, true, 5_000);
        let missing = key.remove(1);
        assert!(push(&mut r, key).0.is_empty());
        assert_eq!(push(&mut r, shards(4, false, 900)), (vec![], false, false));
        assert_eq!(push(&mut r, shards(5, false, 900)), (vec![], false, false));
        r.advance_ms(3);
        assert_eq!(r.poll_nacks().nacks, [VideoNackPacket { frame_id: 3, missing_shards: vec![1] }]);
        r.advance_ms(90);
        assert_eq!(push(&mut r, vec![missing]).0, [3, 4, 5]);
    }

    #[test]
    fn a_missing_single_shard_frame_is_asked_for_by_nack() {
        let mut r = VideoReassembler::default();
        r.test_time = Some(Instant::now());
        r.set_path_rtt(Duration::from_millis(6));
        for (h, p) in shards(1, true, 900) {
            assert_eq!(r.push_shard(h, p).frames.len(), 1);
        }
        // Frame 2 (one shard) is lost; frame 3 arrives.
        let lost = shards(2, false, 400).remove(0);
        for (h, p) in shards(3, false, 400) {
            assert!(r.push_shard(h, p).frames.is_empty());
        }
        r.advance_ms(1);
        assert!(r.poll_nacks().nacks.is_empty());
        r.advance_ms(1);
        let ev = r.poll_nacks();
        assert!(!ev.request_idr);
        assert_eq!(ev.nacks, [VideoNackPacket { frame_id: 2, missing_shards: vec![0, 1] }]);
        // Retransmitting frame 2 flushes both 2 and 3 in order without requesting an IDR.
        let ev = r.push_shard(lost.0, lost.1);
        assert!(!ev.request_idr);
        let ids: Vec<u32> = ev.frames.iter().map(|f| f.meta.frame_id).collect();
        assert_eq!(ids, [2, 3]);
        assert_eq!(r.take_loss_ppm(), 0);
        assert_eq!(r.smoothness_stats(), (1, 0));
    }

    #[test]
    fn a_resent_shard_has_a_round_trip_to_arrive() {
        for (rtt, survives) in [(0, false), (100, true)] {
            let mut r = VideoReassembler::default();
            r.test_time = Some(Instant::now());
            r.set_path_rtt(Duration::from_millis(rtt));
            for (h, p) in shards(1, true, 900) {
                r.push_shard(h, p);
            }
            let mut missing = shards(2, false, 1_900);
            let late = missing.pop().unwrap();
            for (h, p) in missing {
                r.push_shard(h, p);
            }
            let mut nacks = 0;
            for id in 3..9 {
                r.advance_ms(16);
                for (h, p) in shards(id, false, 900) {
                    r.push_shard(h, p);
                }
                nacks += r.poll_nacks().nacks.len();
            }
            assert_eq!(r.push_shard(late.0, late.1).frames.len(), if survives { 7 } else { 0 });
            if survives {
                assert_eq!(nacks, 1, "one request per round trip");
            }
        }
    }

    #[test]
    fn frames_the_host_skipped_count_as_lost() {
        let mut r = VideoReassembler::default();
        for id in [1, 11] {
            for (h, p) in shards(id, true, 900) {
                r.push_shard(h, p);
            }
        }
        assert_eq!(r.take_loss_ppm(), 9 * 1_000_000 / 11);
    }

    #[test]
    fn packetize_and_reassemble_with_single_shard_loss_recovers_byte_for_byte() {
        // Non-multiple of shard size to verify exact trailing shard length recovery via XOR-FEC!
        let original: Vec<u8> = (0..13_579u32).map(|i| ((i * 31 + 7) & 0xFF) as u8).collect();
        let meta = VideoFrameMeta {
            frame_id: 42,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME | VIDEO_FLAG_CHROMA_444 | VIDEO_FLAG_BIT_DEPTH_10 | VIDEO_FLAG_FULL_RANGE,
            capture_ts_us: 987_654,
        };
        let dgrams = packetize_video_frame(meta, &original, 1000, 4);
        // 14 data shards (13x1000 + 1x579) + ceil(14/4)=4 parity shards = 18 datagrams
        assert_eq!(dgrams.len(), 18);

        let mut reasm = VideoReassembler::default();
        let mut recovered = None;
        for (idx, pkt) in dgrams.into_iter().enumerate() {
            // Drop shard 2 (middle of group 0) AND shard 13 (short trailing shard in group 3!)
            if idx == 2 || idx == 13 {
                continue;
            }
            let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
                parse_media_datagram(pkt)
            else {
                panic!("expected video shard");
            };
            let ev = reasm.push_shard(header, payload);
            if let Some(f) = ev.frames.into_iter().next() {
                recovered = Some(f);
            }
        }
        let frame = recovered.expect("FEC should recover both dropped shards across separate stripes");
        assert!(frame.recovered_via_fec);
        assert_eq!(frame.meta, meta);
        assert_eq!(frame.payload.as_ref(), original.as_slice());
    }

    #[test]
    fn unrecoverable_loss_signals_idr_on_next_frame() {
        let mut reasm = VideoReassembler::default();
        // Establish clean baseline with Keyframe #0
        let m0 = VideoFrameMeta {
            frame_id: 0,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME,
            capture_ts_us: 500,
        };
        let p0 = packetize_video_frame(m0, &[9u8; 500], 1000, 0);
        if let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
            parse_media_datagram(p0[0].clone())
        {
            assert_eq!(reasm.push_shard(header, payload).frames.len(), 1);
        }

        // Test 1: mild out-of-order completion (#2 finishes 1ms before #1) MUST NOT drop #1!
        let m1 = VideoFrameMeta {
            frame_id: 1,
            codec: VideoCodec::Hevc,
            flags: 0,
            capture_ts_us: 1000,
        };
        let p1 = packetize_video_frame(m1, &vec![1u8; 2000], 1000, 0);
        assert_eq!(p1.len(), 2);
        if let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
            parse_media_datagram(p1[0].clone())
        {
            assert!(reasm.push_shard(header, payload).frames.is_empty());
        }
        let m2 = VideoFrameMeta {
            frame_id: 2,
            codec: VideoCodec::Hevc,
            flags: 0,
            capture_ts_us: 2000,
        };
        let p2 = packetize_video_frame(m2, &vec![2u8; 500], 1000, 0);
        if let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
            parse_media_datagram(p2[0].clone())
        {
            let ev = reasm.push_shard(header, payload);
            assert!(ev.frames.is_empty(), "#2 must wait cleanly in reorder buffer for #1");
            assert!(!ev.request_idr, "1ms reorder must NOT trigger false IDR!");
        }
        if let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
            parse_media_datagram(p1[1].clone())
        {
            let ev = reasm.push_shard(header, payload);
            assert_eq!(ev.frames.len(), 2, "completing #1 must flush [#1, #2] in exact order");
            assert_eq!(ev.frames[0].meta.frame_id, 1);
            assert_eq!(ev.frames[1].meta.frame_id, 2);
            assert!(!ev.request_idr);
        }
        assert_eq!(reasm.take_loss_ppm(), 0);

        // Test 2: genuine unrecoverable gap (#3 lost, #4..#8 arrive) triggers IDR & suppresses broken P-frames
        let mut saw_idr = false;
        for fid in 4..=8u32 {
            let mf = VideoFrameMeta {
                frame_id: fid,
                codec: VideoCodec::Hevc,
                flags: 0,
                capture_ts_us: fid * 1000,
            };
            let pf = packetize_video_frame(mf, &vec![fid as u8; 500], 1000, 0);
            if let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
                parse_media_datagram(pf[0].clone())
            {
                let ev = reasm.push_shard(header, payload);
                assert!(ev.frames.is_empty(), "broken P-frame must be suppressed until IDR");
                if ev.request_idr {
                    saw_idr = true;
                }
            }
        }
        assert!(saw_idr, "genuine gap must trigger IDR");
        assert!(reasm.take_loss_ppm() > 0);

        // Clean Keyframe #9 clears awaiting_keyframe immediately
        let m9 = VideoFrameMeta {
            frame_id: 9,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME,
            capture_ts_us: 9000,
        };
        let p9 = packetize_video_frame(m9, &vec![9u8; 500], 1000, 0);
        if let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
            parse_media_datagram(p9[0].clone())
        {
            let ev = reasm.push_shard(header, payload);
            assert_eq!(ev.frames.len(), 1);
            assert!(!ev.request_idr);
        }
    }

    #[test]
    fn uni_video_and_audio_roundtrip() {
        let meta = VideoFrameMeta {
            frame_id: 99,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME | VIDEO_FLAG_CHROMA_444,
            capture_ts_us: 55_000,
        };
        let raw = encode_uni_video_frame(meta, b"hevc-idr-bytes");
        let dec = decode_uni_video_frame(raw).unwrap();
        assert_eq!(dec.meta, meta);
        assert_eq!(dec.payload.as_ref(), b"hevc-idr-bytes");

        let audio = AudioPacket {
            seq: 7,
            sample_rate: 48_000,
            capture_ts_us: 12_345,
            opus_payload: Bytes::from_static(b"opus-frame"),
        };
        let a_raw = encode_audio_datagram(&audio);
        match parse_media_datagram(a_raw).unwrap() {
            ParsedMediaDatagram::Audio(a) => assert_eq!(a, audio),
            _ => panic!("expected audio"),
        }
    }

    #[test]
    fn gop_stream_frame_roundtrip() {
        let meta = VideoFrameMeta {
            frame_id: 4242,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME | VIDEO_FLAG_CHROMA_444 | VIDEO_FLAG_BIT_DEPTH_10,
            capture_ts_us: 987_654,
        };
        let payload = b"hevc-10bit-444-gop-payload";
        let framed = encode_gop_stream_frame(meta, payload);
        let hdr: [u8; 16] = framed[..16].try_into().unwrap();
        let (dec_meta, dec_len) = decode_gop_stream_header(&hdr).unwrap();
        assert_eq!(dec_meta, meta);
        assert_eq!(dec_len, payload.len());
        assert_eq!(&framed[16..], payload);
    }

    #[tokio::test]
    async fn clipboard_stream_roundtrip_and_bounds() {
        let pkt = CoreClipboardPacket {
            kind: CLIP_KIND_TEXT,
            seq: 99,
            sha256: [0xAB; 32],
            data: Bytes::from_static(b"clip-text-123"),
        };
        let encoded = encode_clipboard_stream(&pkt).unwrap();
        assert_eq!(encoded[0], MAGIC_CLIPBOARD_STREAM);
        let mut cur = std::io::Cursor::new(encoded.slice(1..));
        let dec = read_clipboard_stream_after_magic(&mut cur).await.unwrap();
        assert_eq!(dec, pkt);

        // Oversized header must be rejected before allocating
        let mut bad = BytesMut::new();
        bad.put_u8(CLIP_KIND_TEXT);
        bad.put_u16(0);
        bad.put_u64(1);
        bad.put_slice(&[0u8; 32]);
        bad.put_u32((MAX_CLIP_TEXT_BYTES + 1) as u32);
        let mut bad_cur = std::io::Cursor::new(bad.freeze());
        assert!(read_clipboard_stream_after_magic(&mut bad_cur).await.is_err());
    }

    #[test]
    fn fec_recovers_every_shard_count_and_group_size_byte_for_byte() {
        for fec_group in [2u8, 4, 8] {
            for shard_count in [2usize, 3, 5, 7, 8, 9, 10, 11, 13, 15, 16, 17, 23, 25, 33] {
                let payload_len = (shard_count - 1) * 512 + 173;
                let payload: Vec<u8> = (0..payload_len)
                    .map(|i| ((i.wrapping_mul(37) ^ (i >> 3)) & 0xFF) as u8)
                    .collect();
                let meta = VideoFrameMeta {
                    frame_id: 100,
                    codec: VideoCodec::Hevc,
                    flags: VIDEO_FLAG_KEYFRAME,
                    capture_ts_us: 123_456,
                };
                let dgrams = packetize_video_frame(meta, &payload, 512, fec_group);
                for drop_idx in [0usize, shard_count / 2, shard_count - 1] {
                    let mut r = VideoReassembler::default();
                    let mut recovered = None;
                    for (i, pkt) in dgrams.iter().enumerate() {
                        if i == drop_idx {
                            continue;
                        }
                        if let Some(ParsedMediaDatagram::VideoShard { header, payload: p }) =
                            parse_media_datagram(pkt.clone())
                        {
                            let ev = r.push_shard(header, p);
                            if let Some(f) = ev.frames.into_iter().next() {
                                recovered = Some(f);
                            }
                        }
                    }
                    let frame = recovered.unwrap_or_else(|| {
                        panic!("FEC failed for fec_group={fec_group} shards={shard_count} drop={drop_idx}")
                    });
                    assert!(frame.recovered_via_fec);
                    assert_eq!(
                        frame.payload.as_ref(),
                        payload.as_slice(),
                        "FEC byte mismatch for fec_group={fec_group} shards={shard_count} drop={drop_idx}"
                    );
                }
            }
        }
    }

    #[test]
    fn interleaved_fec_recovers_full_consecutive_wifi_burst_drop() {
        // 60 data shards + 15 parity shards (25% overhead) -> must recover 15 CONSECUTIVE dropped packets!
        let payload_len = 59 * 1024 + 333;
        let payload: Vec<u8> = (0..payload_len)
            .map(|i: usize| ((i.wrapping_mul(131) ^ (i >> 5)) & 0xFF) as u8)
            .collect();
        let meta = VideoFrameMeta {
            frame_id: 777,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME,
            capture_ts_us: 999_000,
        };
        let dgrams = packetize_video_frame(meta, &payload, 1024, 4);
        assert_eq!(dgrams.len(), 60 + 15);
        // Drop 15 consecutive data shards (#10..#25) in a single Wi-Fi interference burst!
        let mut r = VideoReassembler::default();
        let mut recovered = None;
        for (i, pkt) in dgrams.iter().enumerate() {
            if (10..25).contains(&i) {
                continue;
            }
            if let Some(ParsedMediaDatagram::VideoShard { header, payload: p }) =
                parse_media_datagram(pkt.clone())
            {
                let ev = r.push_shard(header, p);
                if let Some(f) = ev.frames.into_iter().next() {
                    recovered = Some(f);
                }
            }
        }
        let frame = recovered.expect("interleaved FEC must recover 15 consecutive dropped packets!");
        assert!(frame.recovered_via_fec);
        assert_eq!(frame.payload.as_ref(), payload.as_slice());
    }

    #[test]
    fn nack_datagram_roundtrip_and_bounds() {
        let pkt = VideoNackPacket {
            frame_id: 98_765,
            missing_shards: vec![0, 3, 7, 19],
        };
        let raw = encode_video_nack_datagram(&pkt);
        match parse_media_datagram(raw).unwrap() {
            ParsedMediaDatagram::VideoNack(dec) => assert_eq!(dec, pkt),
            _ => panic!("expected VideoNack"),
        }

        let empty_raw = encode_video_nack_datagram(&VideoNackPacket {
            frame_id: 1,
            missing_shards: vec![],
        });
        assert!(parse_media_datagram(empty_raw).is_none());
    }

    #[test]
    fn mic_audio_datagram_and_ima_adpcm_roundtrip() {
        // 20 ms at 24 kHz mono: mixed speech-band tones (440 Hz + 1200 Hz).
        let pcm: Vec<i16> = (0..480)
            .map(|i| {
                let t = i as f64 / 24_000.0;
                let s = (2.0 * std::f64::consts::PI * 440.0 * t).sin() * 0.55
                    + (2.0 * std::f64::consts::PI * 1200.0 * t).sin() * 0.25;
                (s * 24_000.0).round() as i16
            })
            .collect();
        let encoded = encode_ima_adpcm_mono(&pcm);
        assert_eq!(encoded.len(), 4 + 479usize.div_ceil(2));

        let pkt = MicAudioPacket {
            seq: 42,
            codec: MIC_CODEC_IMA_ADPCM,
            channels: 1,
            sample_rate: 24_000,
            payload: encoded,
        };
        let wire = encode_mic_audio_datagram(&pkt);
        let ParsedMediaDatagram::MicAudio(dec_pkt) = parse_media_datagram(wire).unwrap() else {
            panic!("expected MicAudio");
        };
        assert_eq!(dec_pkt, pkt);

        let dec = decode_mic_audio_pcm16(&dec_pkt).unwrap();
        assert_eq!(dec.len(), pcm.len());
        let signal: f64 = pcm.iter().map(|&x| (x as f64).powi(2)).sum();
        let noise: f64 = pcm
            .iter()
            .zip(&dec)
            .map(|(&a, &b)| ((a as f64) - (b as f64)).powi(2))
            .sum();
        let snr_db = 10.0 * (signal / noise.max(1.0)).log10();
        assert!(snr_db > 30.0, "expected clean speech SNR > 30 dB, got {snr_db:.1} dB");

        // Odd sample counts (exact length preserved) and silence roundtrip cleanly.
        for n in [1usize, 2, 3, 17, 320, 321] {
            let v: Vec<i16> = (0..n).map(|i| ((i as i32 * 97 - 500) % 10000) as i16).collect();
            let rt = decode_ima_adpcm_mono(&encode_ima_adpcm_mono(&v)).unwrap();
            assert_eq!(rt.len(), n);
        }
    }

    #[test]
    fn reassembler_emits_nack_and_recovers_without_idr_on_multi_shard_loss() {
        let payload: Vec<u8> = (0..11_500u32).map(|i| ((i * 17 + 5) & 0xFF) as u8).collect();
        let meta = VideoFrameMeta {
            frame_id: 100,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME,
            capture_ts_us: 123_456,
        };
        // No FEC parity (fec_group=0): losing 2 shards can ONLY be healed by NACK!
        let dgrams = packetize_video_frame(meta, &payload, 1000, 0);
        assert_eq!(dgrams.len(), 12);

        let mut reasm = VideoReassembler::default();
        reasm.advance_ms(0);
        for (idx, pkt) in dgrams.iter().enumerate() {
            if idx == 3 || idx == 7 {
                continue;
            }
            if let Some(ParsedMediaDatagram::VideoShard { header, payload: p }) =
                parse_media_datagram(pkt.clone())
            {
                let ev = reasm.push_shard(header, p);
                assert!(ev.frames.is_empty());
                assert!(!ev.request_idr);
            }
        }

        // A hole inside the received range is eligible exactly at nack_delay.
        reasm.advance_ms(1);
        assert!(reasm.poll_nacks().nacks.is_empty());
        reasm.advance_ms(1);
        let poll_ev = reasm.poll_nacks();
        assert!(!poll_ev.request_idr);
        assert_eq!(poll_ev.nacks.len(), 1);
        assert_eq!(poll_ev.nacks[0].frame_id, 100);
        assert_eq!(poll_ev.nacks[0].missing_shards, vec![3, 7]);

        // Retransmit shard 3, then shard 7 -> recovers complete byte-exact frame cleanly!
        for &missing_idx in &poll_ev.nacks[0].missing_shards {
            if let Some(ParsedMediaDatagram::VideoShard { header, payload: p }) =
                parse_media_datagram(dgrams[missing_idx as usize].clone())
            {
                let ev = reasm.push_shard(header, p);
                if missing_idx == 7 {
                    assert_eq!(ev.frames.len(), 1);
                    assert!(!ev.request_idr);
                    assert_eq!(ev.frames[0].payload.as_ref(), payload.as_slice());
                }
            }
        }
        let (nack_rec, idr_req) = reasm.smoothness_stats();
        assert_eq!(nack_rec, 1);
        assert_eq!(idr_req, 0);
    }

    #[test]
    fn stalled_burst_loss_recovers_in_bounded_nack_batches() {
        let meta = VideoFrameMeta {
            frame_id: 11,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME,
            capture_ts_us: 123,
        };
        let original: Vec<_> = (0..45 * 1024).map(|i| (i % 251) as u8).collect();
        let packets = packetize_video_frame(meta, &original, 1120, 4);
        let mut rx = VideoReassembler::default();
        rx.advance_ms(0);
        let deliver = |rx: &mut VideoReassembler, index: usize| {
            let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
                parse_media_datagram(packets[index].clone())
            else {
                panic!("expected video shard");
            };
            rx.push_shard(header, payload)
        };
        // Reproduce an observed 42-data / 11-parity train with only two of each delivered.
        for i in [0, 1] {
            assert!(deliver(&mut rx, i).nacks.is_empty());
        }
        rx.advance_ms(5);
        assert!(rx.poll_nacks().nacks.is_empty(), "tail may still be in flight");
        for i in [42, 43] {
            assert!(deliver(&mut rx, i).nacks.is_empty());
        }
        let mut requested = HashSet::new();
        for round in 0..3 {
            rx.advance_ms(if round == 0 { 4 } else { 8 });
            let nacks = rx.poll_nacks().nacks;
            assert_eq!(nacks.len(), 1, "round {round}");
            assert!(nacks[0].missing_shards.len() <= 16);
            if round == 0 {
                rx.advance_ms(8);
                assert!(rx.poll_nacks().nacks.is_empty(), "no progress since NACK");
            }
            rx.advance_ms(1);
            for &idx in &nacks[0].missing_shards {
                assert!(requested.insert(idx));
                let ev = deliver(&mut rx, idx as usize);
                assert!(!ev.request_idr);
                if let Some(frame) = ev.frames.first() {
                    assert_eq!(frame.meta, meta);
                    assert_eq!(frame.payload.as_ref(), original.as_slice());
                    assert_eq!(rx.smoothness_stats(), (1, 0));
                    return;
                }
            }
        }
        panic!("burst loss did not recover within three bounded rounds");
    }

    #[test]
    fn reassembler_does_not_nack_active_in_flight_tail_shards() {
        let payload: Vec<u8> = (0..11_500u32).map(|i| ((i * 19 + 3) & 0xFF) as u8).collect();
        let meta = VideoFrameMeta {
            frame_id: 200,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME,
            capture_ts_us: 222_333,
        };
        let dgrams = packetize_video_frame(meta, &payload, 1000, 0);
        assert_eq!(dgrams.len(), 12);

        let mut reasm = VideoReassembler::default();
        reasm.advance_ms(0);
        // The train spans longer than nack_delay, but the last shard is fresh.
        for (idx, pkt) in dgrams.iter().take(10).enumerate() {
            if idx == 5 {
                reasm.advance_ms(3);
            }
            if let Some(ParsedMediaDatagram::VideoShard { header, payload: p }) =
                parse_media_datagram(pkt.clone())
            {
                let ev = reasm.push_shard(header, p);
                assert!(
                    ev.nacks.is_empty(),
                    "must not prematurely NACK in-flight tail shards at idx={idx}: {:?}",
                    ev.nacks
                );
            }
        }
        // Only once the tail actually stalls for >= 2*nack_delay (4ms+) should tail shards be NACKed.
        reasm.advance_ms(3);
        assert!(reasm.poll_nacks().nacks.is_empty());
        reasm.advance_ms(1);
        let poll_ev = reasm.poll_nacks();
        assert_eq!(poll_ev.nacks.len(), 1);
        assert_eq!(poll_ev.nacks[0].missing_shards, vec![10, 11]);
    }
}

#[cfg(test)]
#[path = "wire/weak_network.rs"]
mod weak_network;

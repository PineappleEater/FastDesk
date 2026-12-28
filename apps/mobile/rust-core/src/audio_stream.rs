use crate::core_client::AudioPacket;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const MAX_QUEUED_PACKETS: usize = 12;
const MAX_PACKET_AGE: Duration = Duration::from_millis(80);
#[cfg(feature = "moonlight-fallback")]
pub(crate) const MAX_MOONLIGHT_OPUS_BYTES: usize = 1400;
#[cfg(feature = "moonlight-fallback")]
const MAX_OPUS_FRAME_BYTES: usize = 1275;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum AudioState {
    #[default]
    Inactive,
    Core,
    #[cfg(feature = "moonlight-fallback")]
    StartingMoonlight,
    #[cfg(feature = "moonlight-fallback")]
    Moonlight,
}

#[derive(Default)]
struct AudioQueueState {
    session_generation: u64,
    playback_generation: u64,
    mode: AudioState,
    packets: VecDeque<(Instant, AudioPacket)>,
    last_packet: Option<(Instant, u16)>,
}

impl AudioQueueState {
    fn reset(&mut self, session_generation: u64, mode: AudioState) {
        self.session_generation = session_generation;
        self.mode = mode;
        self.packets.clear();
        self.last_packet = None;
        if Self::is_active_mode(mode) {
            self.playback_generation += 1;
        }
    }

    fn is_active_mode(mode: AudioState) -> bool {
        match mode {
            AudioState::Core => true,
            #[cfg(feature = "moonlight-fallback")]
            AudioState::Moonlight => true,
            AudioState::Inactive => false,
            #[cfg(feature = "moonlight-fallback")]
            AudioState::StartingMoonlight => false,
        }
    }

    fn generation(&self) -> u64 {
        if Self::is_active_mode(self.mode) {
            self.playback_generation
        } else {
            0
        }
    }
}

#[derive(Default)]
pub(crate) struct AudioQueue {
    state: Mutex<AudioQueueState>,
    ready: Condvar,
}

impl AudioQueue {
    pub fn reset(&self, generation: u64, mode: AudioState) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if generation < state.session_generation {
            return;
        }
        state.reset(generation, mode);
        self.ready.notify_all();
    }

    #[cfg(feature = "moonlight-fallback")]
    pub fn fallback_to_moonlight(&self, generation: u64) {
        self.transition(generation, AudioState::Core, AudioState::StartingMoonlight);
    }

    #[cfg(feature = "moonlight-fallback")]
    pub fn start_moonlight(&self, generation: u64) {
        self.transition(
            generation,
            AudioState::StartingMoonlight,
            AudioState::Moonlight,
        );
    }

    pub fn stop(&self, generation: u64, mode: AudioState) {
        self.transition(generation, mode, AudioState::Inactive);
    }

    fn transition(&self, generation: u64, from: AudioState, to: AudioState) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.session_generation != generation || state.mode != from {
            return;
        }
        state.reset(generation, to);
        self.ready.notify_all();
    }

    pub fn generation(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .generation()
    }

    pub fn push(&self, generation: u64, mode: AudioState, packet: AudioPacket) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.generation() == 0
            || state.mode != mode
            || state.session_generation != generation
            || packet.opus_payload.is_empty()
        {
            return;
        }
        let now = Instant::now();
        if let Some((previous_at, previous_seq)) = state.last_packet {
            let distance = packet.seq.wrapping_sub(previous_seq);
            if now.duration_since(previous_at) < MAX_PACKET_AGE && !(1..0x8000).contains(&distance)
            {
                return;
            }
        }
        state.last_packet = Some((now, packet.seq));
        if state.packets.len() == MAX_QUEUED_PACKETS {
            state.packets.pop_front();
        }
        state.packets.push_back((now, packet));
        self.ready.notify_one();
    }

    pub fn poll(&self, generation: u64, timeout: Duration) -> Option<AudioPacket> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let (mut state, _) = self
            .ready
            .wait_timeout_while(state, timeout, |state| {
                if generation == 0 {
                    state.generation() == 0
                } else {
                    state.generation() == generation && state.packets.is_empty()
                }
            })
            .unwrap_or_else(|e| e.into_inner());
        if generation == 0 || state.generation() != generation {
            return None;
        }
        while let Some((received_at, packet)) = state.packets.pop_front() {
            if received_at.elapsed() <= MAX_PACKET_AGE {
                return Some(packet);
            }
        }
        None
    }
}

/// Validate the RFC 6716 packet framing for the negotiated single coupled stream.
/// Per RFC 6716 §3.1, a stereo encoder (e.g. Apollo/Sunshine with `OPUS_AUTO`)
/// may emit mono-coded TOC frames (`s = 0`) for silence or mono segments, which
/// stereo Opus decoders decode into stereo PCM.
/// The consumer still validates the encoded frames while decoding.
#[cfg(feature = "moonlight-fallback")]
pub(crate) fn is_moonlight_stereo_opus(packet: &[u8], samples_per_packet: usize) -> bool {
    opus_packet_layout(packet) == Some(samples_per_packet)
}

#[cfg(feature = "moonlight-fallback")]
fn opus_packet_layout(packet: &[u8]) -> Option<usize> {
    let (&toc, mut frames) = packet.split_first()?;
    if packet.len() > MAX_MOONLIGHT_OPUS_BYTES {
        return None;
    }
    let config = usize::from(toc >> 3);
    let samples_per_frame = match config {
        0..=11 => [480, 960, 1920, 2880][config & 3],
        12..=15 => 480 << (config & 1),
        _ => 120 << (config & 3),
    };
    let (count, vbr) = match toc & 3 {
        0 => (1, false),
        1 => (2, false),
        2 => (2, true),
        _ => {
            let (&control, rest) = frames.split_first()?;
            frames = rest;
            if control & 0x40 != 0 {
                loop {
                    let (&padding, rest) = frames.split_first()?;
                    let bytes = if padding == 255 {
                        254
                    } else {
                        usize::from(padding)
                    };
                    frames = rest.get(..rest.len().checked_sub(bytes)?)?;
                    if padding != 255 {
                        break;
                    }
                }
            }
            (usize::from(control & 0x3f), control & 0x80 != 0)
        }
    };
    let samples = samples_per_frame * count;
    if count == 0 || samples > 5760 {
        return None;
    }
    if vbr {
        let mut explicit_bytes = 0;
        for _ in 1..count {
            let (&first, rest) = frames.split_first()?;
            frames = rest;
            explicit_bytes += usize::from(first);
            if first >= 252 {
                let (&second, rest) = frames.split_first()?;
                frames = rest;
                explicit_bytes += usize::from(second) * 4;
            }
        }
        if frames.len().checked_sub(explicit_bytes)? > MAX_OPUS_FRAME_BYTES {
            return None;
        }
    } else if frames.len() % count != 0 || frames.len() / count > MAX_OPUS_FRAME_BYTES {
        return None;
    }
    Some(samples)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;

    fn packet(seq: u16) -> AudioPacket {
        AudioPacket {
            seq,
            sample_rate: 48_000,
            capture_ts_us: 0,
            opus_payload: Bytes::from_static(&[0xec, 0x5a]),
        }
    }

    #[test]
    fn core_audio_generation_isolates_sessions_and_drops_stale_packets() {
        let queue = AudioQueue::default();
        queue.reset(10, AudioState::Core);
        let gen1 = queue.generation();
        assert_ne!(gen1, 0);
        queue.push(10, AudioState::Core, packet(1));
        assert_eq!(queue.poll(gen1, Duration::ZERO), Some(packet(1)));

        queue.reset(11, AudioState::Core);
        let gen2 = queue.generation();
        assert_ne!(gen1, gen2);
        queue.push(10, AudioState::Core, packet(2));
        queue.push(11, AudioState::Core, packet(3));
        assert_eq!(queue.poll(gen1, Duration::ZERO), None);
        assert_eq!(queue.poll(gen2, Duration::ZERO), Some(packet(3)));
        queue.stop(11, AudioState::Core);
        assert_eq!(queue.generation(), 0);
    }

    #[cfg(feature = "moonlight-fallback")]
    #[test]
    fn validates_opus_stereo_and_mono_toc_framing_and_negotiated_duration() {
        let five_ms_packets: &[&[u8]] = &[
            &[0xec, 0x5a],                      // One 5 ms stereo-coded frame
            &[0xe8, 0x5a],                      // One 5 ms mono-coded frame (OPUS_AUTO)
            &[0xe5, 0x5a, 0x5b],                // Two stereo CBR frames (2x2.5 ms)
            &[0xe1, 0x5a, 0x5b],                // Two mono-coded CBR frames (2x2.5 ms)
            &[0xe6, 1, 0x5a, 0x5b, 0x5c],       // Two stereo VBR frames
            &[0xe2, 1, 0x5a, 0x5b, 0x5c],       // Two mono-coded VBR frames
            &[0xe7, 0xc2, 1, 1, 0x5a, 0x5b, 0], // Two padded stereo VBR frames
            &[0xe3, 0xc2, 1, 1, 0x5a, 0x5b, 0], // Two padded mono-coded VBR frames
        ];
        for packet in five_ms_packets {
            assert!(is_moonlight_stereo_opus(packet, 240));
            assert!(!is_moonlight_stereo_opus(packet, 480));
        }
        assert!(is_moonlight_stereo_opus(&[0xf4, 0x5a], 480)); // 10 ms stereo
        assert!(is_moonlight_stereo_opus(&[0xf0, 0x5a], 480)); // 10 ms mono-coded
        assert!(is_moonlight_stereo_opus(&[0xf8, 0x5a], 960)); // 20 ms mono-coded
    }

    #[cfg(feature = "moonlight-fallback")]
    #[test]
    fn rejects_malformed_and_oversized_opus() {
        let invalid_packets: &[&[u8]] = &[
            &[],
            &[0xe5, 0x5a],            // Uneven CBR split (stereo)
            &[0xe1, 0x5a],            // Uneven CBR split (mono-coded)
            &[0xe6, 252],             // Truncated VBR length
            &[0xe6, 3, 0x5a, 0x5b],   // VBR length beyond the packet end
            &[0xe7, 0],               // Zero frames
            &[0xe7, 0x42, 3, 0x5a],   // Padding beyond the packet end
            &[0xe7, 0x42, 255, 0x5a], // Truncated padding continuation
            &[0x1f, 3, 1, 2, 3],      // Duration > 120 ms (3x60 ms = 8640 samples)
        ];
        for packet in invalid_packets {
            assert!(!is_moonlight_stereo_opus(packet, 240));
        }
        // Single frame exceeds 1275-byte RFC 6716 per-frame limit (1 TOC + 1276 bytes).
        assert!(!is_moonlight_stereo_opus(&[0xec; 1277], 240));
        assert!(!is_moonlight_stereo_opus(&[0xe8; 1277], 240));
        // Packet exceeds MAX_MOONLIGHT_OPUS_BYTES (1400).
        let mut oversized_cbr = vec![0x5a; MAX_MOONLIGHT_OPUS_BYTES + 1];
        oversized_cbr[0] = 0xe5; // 2x2.5 ms CBR = 240 samples, even payload (1400 bytes -> 700/frame)
        assert!(!is_moonlight_stereo_opus(&oversized_cbr, 240));
    }

    #[cfg(feature = "moonlight-fallback")]
    #[test]
    fn same_session_fallback_restarts_playback_and_rejects_old_core_audio() {
        let queue = AudioQueue::default();
        queue.reset(12, AudioState::Core);
        let core_playback = queue.generation();
        queue.push(12, AudioState::Core, packet(15));

        queue.fallback_to_moonlight(12);
        assert_eq!(queue.generation(), 0);
        queue.push(12, AudioState::Moonlight, packet(0));
        queue.start_moonlight(12);
        let moonlight_playback = queue.generation();
        assert_ne!(core_playback, moonlight_playback);

        queue.stop(12, AudioState::Core);
        queue.push(12, AudioState::Core, packet(16));
        queue.push(12, AudioState::Moonlight, packet(1));
        assert_eq!(queue.poll(core_playback, Duration::ZERO), None);
        assert_eq!(
            queue.poll(moonlight_playback, Duration::ZERO),
            Some(packet(1))
        );
        assert_eq!(queue.poll(moonlight_playback, Duration::ZERO), None);
    }

    #[cfg(feature = "moonlight-fallback")]
    #[test]
    fn late_moonlight_callbacks_cannot_reopen_or_write_to_another_session() {
        let queue = AudioQueue::default();
        queue.reset(12, AudioState::StartingMoonlight);
        queue.start_moonlight(12);
        queue.stop(12, AudioState::Moonlight);
        queue.start_moonlight(12);
        assert_eq!(queue.generation(), 0);
        queue.reset(13, AudioState::StartingMoonlight);
        queue.start_moonlight(12);
        assert_eq!(queue.generation(), 0);

        queue.start_moonlight(13);
        let playback = queue.generation();
        queue.stop(12, AudioState::Moonlight);
        queue.push(12, AudioState::Moonlight, packet(0));
        queue.push(13, AudioState::Moonlight, packet(1));
        assert_eq!(queue.poll(playback, Duration::ZERO), Some(packet(1)));
        assert_eq!(queue.poll(playback, Duration::ZERO), None);
    }
}

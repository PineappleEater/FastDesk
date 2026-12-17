//! Low-latency Windows host microphone Opus decode, adaptive jitter playout,
//! reference-energy echo suppression, and automatic Virtual Audio Cable routing.

use fastdesk_core_proto::mic::{
    MicClock, MicJitterBuffer, MicPacket, Playout, DTX, FAST_FRAME_SAMPLES, FAST_FRAME_US,
    FRAME_SAMPLES, MIC_RATE,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Mutex, OnceLock,
};
use tokio::sync::mpsc;

#[derive(Clone, Debug, Default)]
pub struct WinMicTelemetry {
    pub active: bool,
    pub virtual_cable_installed: bool,
    pub target_device: String,
    pub is_virtual_cable: bool,
    pub frame_us: u32,
    pub packets_rx: u64,
    pub frames_decoded: u64,
    pub fec_frames: u64,
    pub plc_frames: u64,
    pub estimated_host_delay_us: u32,
    pub peak_permille: u32,
}

struct GlobalMicState {
    active: AtomicBool,
    is_virtual: AtomicBool,
    frame_us: AtomicU32,
    packets_rx: AtomicU64,
    frames_decoded: AtomicU64,
    fec_frames: AtomicU64,
    plc_frames: AtomicU64,
    host_delay_us: AtomicU32,
    peak_permille: AtomicU32,
    target_device: Mutex<String>,
}

impl GlobalMicState {
    fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            is_virtual: AtomicBool::new(false),
            frame_us: AtomicU32::new(FAST_FRAME_US),
            packets_rx: AtomicU64::new(0),
            frames_decoded: AtomicU64::new(0),
            fec_frames: AtomicU64::new(0),
            plc_frames: AtomicU64::new(0),
            host_delay_us: AtomicU32::new(0),
            peak_permille: AtomicU32::new(0),
            target_device: Mutex::new(String::new()),
        }
    }
}

fn mic_state() -> &'static GlobalMicState {
    static STATE: OnceLock<GlobalMicState> = OnceLock::new();
    STATE.get_or_init(GlobalMicState::new)
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::ffi::{c_char, c_void, CString};
    use std::ptr::NonNull;
    use std::time::{Duration, Instant};

    #[link(name = "opus", kind = "static")]
    extern "C" {
        fn opus_decoder_create(rate: i32, channels: i32, error: *mut i32) -> *mut c_void;
        fn opus_decoder_destroy(state: *mut c_void);
        fn opus_decode(
            state: *mut c_void,
            data: *const u8,
            len: i32,
            output: *mut i16,
            frame_size: i32,
            decode_fec: i32,
        ) -> i32;
        #[cfg(test)]
        fn opus_encoder_create(
            rate: i32,
            channels: i32,
            application: i32,
            error: *mut i32,
        ) -> *mut c_void;
        #[cfg(test)]
        fn opus_encoder_ctl(state: *mut c_void, request: i32, ...) -> i32;
        #[cfg(test)]
        fn opus_encode(
            state: *mut c_void,
            pcm: *const i16,
            frame_size: i32,
            data: *mut u8,
            max_data_bytes: i32,
        ) -> i32;
        #[cfg(test)]
        fn opus_encoder_destroy(state: *mut c_void);
    }

    extern "C" {
        fn fd_win_mic_probe_virtual_cable(name_utf8: *mut u8, cap: i32) -> i32;
        fn fd_win_mic_render_open(
            preferred_utf8: *const c_char,
            allow_speaker_fallback: i32,
            selected_name_utf8: *mut u8,
            name_cap: i32,
            out_is_virtual: *mut i32,
            out_period_frames: *mut i32,
            out_buffer_frames: *mut i32,
        ) -> *mut c_void;
        fn fd_win_mic_render_write(
            ctx: *mut c_void,
            mono_pcm: *const i16,
            samples: i32,
            out_buffered_frames: *mut i32,
        ) -> i32;
        fn fd_win_mic_speaker_peak(ctx: *mut c_void) -> f32;
        fn fd_win_mic_render_close(ctx: *mut c_void);
    }

    struct OpusDecoder(NonNull<c_void>);

    impl OpusDecoder {
        fn new() -> Result<Self, String> {
            let mut err = 0;
            let ptr = unsafe { opus_decoder_create(MIC_RATE as i32, 1, &mut err) };
            NonNull::new(ptr)
                .map(Self)
                .ok_or_else(|| format!("opus_decoder_create failed: {err}"))
        }

        fn decode_slot(
            &mut self,
            slot: Playout,
            expected_samples: usize,
            out: &mut [i16; FRAME_SAMPLES],
        ) -> usize {
            let n = expected_samples.clamp(FAST_FRAME_SAMPLES, FRAME_SAMPLES);
            let (data, len, fec) = match &slot {
                Playout::Silence => {
                    out[..n].fill(0);
                    return n;
                }
                Playout::Plc => (std::ptr::null(), 0, 0),
                Playout::Frame(b) => (b.as_ptr(), b.len() as i32, 0),
                Playout::Fec(b) => (b.as_ptr(), b.len() as i32, 1),
            };
            let decoded =
                unsafe { opus_decode(self.0.as_ptr(), data, len, out.as_mut_ptr(), n as i32, fec) };
            if decoded <= 0 {
                out[..n].fill(0);
                n
            } else {
                (decoded as usize).min(FRAME_SAMPLES)
            }
        }
    }

    impl Drop for OpusDecoder {
        fn drop(&mut self) {
            unsafe { opus_decoder_destroy(self.0.as_ptr()) };
        }
    }

    struct RenderGuard {
        ptr: *mut c_void,
        is_virtual: bool,
    }

    impl RenderGuard {
        fn open() -> Self {
            let preferred = std::env::var("FASTDESK_MIC_OUTPUT_DEVICE").unwrap_or_default();
            let allow_spk = i32::from(
                std::env::var("FASTDESK_MIC_ALLOW_SPEAKER_MONITOR")
                    .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    .unwrap_or(false),
            );
            let pref_c = CString::new(preferred).unwrap_or_default();
            let mut dev_buf = [0u8; 256];
            let mut is_virtual = 0i32;
            let mut period_frames = 480i32;
            let mut buffer_frames = 960i32;
            let ptr = unsafe {
                fd_win_mic_render_open(
                    pref_c.as_ptr(),
                    allow_spk,
                    dev_buf.as_mut_ptr(),
                    dev_buf.len() as i32,
                    &mut is_virtual,
                    &mut period_frames,
                    &mut buffer_frames,
                )
            };
            let end = dev_buf
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(dev_buf.len());
            let dev_name = String::from_utf8_lossy(&dev_buf[..end]).into_owned();
            let st = mic_state();
            st.is_virtual.store(is_virtual != 0, Ordering::Release);
            if let Ok(mut g) = st.target_device.lock() {
                *g = dev_name;
            }
            Self {
                ptr,
                is_virtual: is_virtual != 0,
            }
        }
    }

    impl Drop for RenderGuard {
        fn drop(&mut self) {
            if !self.ptr.is_null() {
                unsafe { fd_win_mic_render_close(self.ptr) };
            }
            let st = mic_state();
            st.active.store(false, Ordering::Release);
            st.host_delay_us.store(0, Ordering::Relaxed);
            st.peak_permille.store(0, Ordering::Relaxed);
        }
    }

    pub fn probe_virtual_cable_name() -> Option<String> {
        let mut buf = [0u8; 256];
        let found = unsafe { fd_win_mic_probe_virtual_cable(buf.as_mut_ptr(), buf.len() as i32) };
        if found == 0 {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        let name = String::from_utf8_lossy(&buf[..end]).trim().to_string();
        (!name.is_empty()).then_some(name)
    }

    pub fn open_sink() -> Option<mpsc::Sender<MicPacket>> {
        if std::env::var_os("FASTDESK_DISABLE_MIC").is_some() {
            return None;
        }
        let (tx, mut rx) = mpsc::channel::<MicPacket>(32);
        std::thread::Builder::new()
            .name("fastdesk-win-mic".into())
            .spawn(move || {
                let Ok(mut decoder) = OpusDecoder::new() else {
                    return;
                };
                let st = mic_state();
                st.active.store(false, Ordering::Release);
                st.packets_rx.store(0, Ordering::Relaxed);
                st.frames_decoded.store(0, Ordering::Relaxed);
                st.fec_frames.store(0, Ordering::Relaxed);
                st.plc_frames.store(0, Ordering::Relaxed);
                st.host_delay_us.store(0, Ordering::Relaxed);
                st.peak_permille.store(0, Ordering::Relaxed);

                // Outer loop parks with zero WASAPI/timer overhead whenever phone mic is muted.
                while let Some(first) = rx.blocking_recv() {
                    st.packets_rx.fetch_add(1, Ordering::Relaxed);
                    if first.flags & DTX != 0 {
                        continue;
                    }
                    let render = RenderGuard::open();
                    st.active.store(true, Ordering::Release);
                    let keep_listening = run_voiced_burst(&mut rx, &mut decoder, &render, first);
                    drop(render);
                    if !keep_listening {
                        break;
                    }
                }
            })
            .ok()?;
        Some(tx)
    }

    fn run_voiced_burst(
        rx: &mut mpsc::Receiver<MicPacket>,
        decoder: &mut OpusDecoder,
        render: &RenderGuard,
        first: MicPacket,
    ) -> bool {
        let st = mic_state();
        let mut jitter = MicJitterBuffer::default();
        let step_us = first.frame_us();
        st.frame_us.store(step_us, Ordering::Relaxed);
        let _ = jitter.push(first);

        let mut clock = MicClock::default();
        let prefill_us: u64 = if step_us == FAST_FRAME_US {
            10_000
        } else {
            15_000
        };
        let origin = Instant::now();
        let mut next_due = origin + Duration::from_micros(prefill_us);
        let mut last_rx_at = origin;
        let mut held_last_slot = false;
        let mut dry_underrun_slots = 0u32;
        let mut echo_gain = 1.0_f32;
        let mut raw_pcm = [0i16; FRAME_SAMPLES];
        let mut resampled = [0i16; FRAME_SAMPLES + 2];

        loop {
            let mut closed = false;
            loop {
                match rx.try_recv() {
                    Ok(pkt) => {
                        last_rx_at = Instant::now();
                        st.packets_rx.fetch_add(1, Ordering::Relaxed);
                        st.frame_us.store(pkt.frame_us(), Ordering::Relaxed);
                        let _ = jitter.push(pkt);
                    }
                    Err(mpsc::error::TryRecvError::Empty) => break,
                    Err(mpsc::error::TryRecvError::Disconnected) => {
                        closed = true;
                        break;
                    }
                }
            }
            if closed && jitter.queued() == 0 {
                return false;
            }
            // Auto-park WASAPI & privacy indicator 700 ms after phone mutes microphone.
            if !closed && jitter.queued() == 0 && last_rx_at.elapsed() > Duration::from_millis(700)
            {
                return true;
            }

            let now = Instant::now();
            if now < next_due {
                let wait = next_due - now;
                if wait > Duration::from_micros(1_200) {
                    std::thread::sleep(wait - Duration::from_micros(500));
                } else {
                    std::thread::yield_now();
                }
                continue;
            }

            if !jitter.next_ready() && !jitter.is_silent() && !held_last_slot && !closed {
                let hold_deadline = Instant::now() + Duration::from_millis(3);
                while !jitter.next_ready() && Instant::now() < hold_deadline {
                    match rx.try_recv() {
                        Ok(pkt) => {
                            last_rx_at = Instant::now();
                            st.packets_rx.fetch_add(1, Ordering::Relaxed);
                            let _ = jitter.push(pkt);
                        }
                        Err(mpsc::error::TryRecvError::Empty) => {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        Err(mpsc::error::TryRecvError::Disconnected) => {
                            closed = true;
                            break;
                        }
                    }
                }
                held_last_slot = !jitter.next_ready();
            } else {
                held_last_slot = false;
            }

            let max_backlog = if jitter.step_us() == FAST_FRAME_US {
                3
            } else {
                2
            };
            jitter.trim_excess_backlog(max_backlog);

            let cur_step_us = jitter.step_us();
            let cur_samples = jitter.step_samples();

            if jitter.queued() == 0 && !closed {
                if dry_underrun_slots >= 1 || jitter.is_silent() {
                    raw_pcm[..cur_samples].fill(0);
                    st.peak_permille.store(0, Ordering::Relaxed);
                    let mut buffered_frames = 0i32;
                    let _ = unsafe {
                        fd_win_mic_render_write(
                            render.ptr,
                            raw_pcm.as_ptr(),
                            cur_samples as i32,
                            &mut buffered_frames,
                        )
                    };
                    let wasapi_us =
                        ((buffered_frames.max(0) as u64) * 1_000_000 / u64::from(MIC_RATE)) as u32;
                    st.host_delay_us.store(wasapi_us, Ordering::Relaxed);
                    next_due += Duration::from_micros(u64::from(cur_step_us));
                    continue;
                }
                dry_underrun_slots += 1;
            } else {
                dry_underrun_slots = 0;
            }

            let src_ts = jitter.capture_timestamp();
            let slot = jitter.tick();
            match &slot {
                Playout::Frame(_) => {
                    st.frames_decoded.fetch_add(1, Ordering::Relaxed);
                }
                Playout::Fec(_) => {
                    st.fec_frames.fetch_add(1, Ordering::Relaxed);
                    st.frames_decoded.fetch_add(1, Ordering::Relaxed);
                }
                Playout::Plc => {
                    st.plc_frames.fetch_add(1, Ordering::Relaxed);
                }
                Playout::Silence => {}
            }

            let decoded_n = decoder.decode_slot(slot, cur_samples, &mut raw_pcm);
            let host_us = Instant::now().duration_since(origin).as_micros() as u64;
            let out_n = if let Some(ts) = src_ts {
                clock.output_len_for_frame(ts, host_us, decoded_n, cur_step_us)
            } else {
                decoded_n
            };
            MicClock::resample_slice(&raw_pcm[..decoded_n], &mut resampled[..out_n]);

            if !render.is_virtual && !render.ptr.is_null() {
                let spk_peak = unsafe { fd_win_mic_speaker_peak(render.ptr) };
                let target_gain = if spk_peak > 0.08 {
                    (1.0 - spk_peak * 0.78).clamp(0.22, 1.0)
                } else {
                    1.0
                };
                let alpha = if target_gain < echo_gain { 0.45 } else { 0.12 };
                echo_gain += alpha * (target_gain - echo_gain);
                if echo_gain < 0.995 {
                    for s in &mut resampled[..out_n] {
                        *s = (*s as f32 * echo_gain) as i16;
                    }
                }
            }

            let mut peak: i32 = 0;
            for &s in &resampled[..out_n] {
                peak = peak.max(i32::from(s).abs());
            }
            st.peak_permille
                .store(((peak as u32) * 1000 / 32768).min(1000), Ordering::Relaxed);

            let mut buffered_frames = 0i32;
            let _ = unsafe {
                fd_win_mic_render_write(
                    render.ptr,
                    resampled.as_ptr(),
                    out_n as i32,
                    &mut buffered_frames,
                )
            };
            let wasapi_us =
                ((buffered_frames.max(0) as u64) * 1_000_000 / u64::from(MIC_RATE)) as u32;
            let jitter_us = (jitter.queued() as u32).saturating_mul(cur_step_us);
            st.host_delay_us
                .store(wasapi_us.saturating_add(jitter_us), Ordering::Relaxed);

            next_due += Duration::from_micros(u64::from(cur_step_us));
            let after = Instant::now();
            if after > next_due + Duration::from_micros(u64::from(cur_step_us) * 2) {
                next_due = after + Duration::from_micros(u64::from(cur_step_us) / 2);
            }

            if closed && jitter.queued() == 0 {
                return false;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use bytes::Bytes;
        use fastdesk_core_proto::mic::{FEC, LOW_LATENCY_10MS};

        #[test]
        fn low_latency_10ms_opus_sink_decodes_under_40ms_host_budget() {
            let mut err = 0;
            let enc = unsafe { opus_encoder_create(MIC_RATE as i32, 1, 2048, &mut err) };
            assert!(!enc.is_null(), "opus_encoder_create failed: {err}");
            for (ctl, val) in [
                (4002, 24_000i32),
                (4006, 1),
                (4012, 1),
                (4014, 5),
                (4016, 1),
            ] {
                assert_eq!(unsafe { opus_encoder_ctl(enc, ctl, val) }, 0);
            }

            let tx = open_sink().expect("open_sink");
            assert!(
                !win_mic_telemetry().active,
                "must remain idle before first packet"
            );
            let mut phase = 0.0_f32;
            let step = std::f32::consts::TAU * 440.0 / (MIC_RATE as f32);
            let mut max_host_delay_us = 0u32;
            let send_origin = Instant::now();

            for seq in 0..50u16 {
                let mut pcm = [0i16; FAST_FRAME_SAMPLES];
                for s in &mut pcm {
                    *s = (phase.sin() * 12_000.0) as i16;
                    phase += step;
                }
                let mut out = [0u8; 256];
                let len = unsafe {
                    opus_encode(
                        enc,
                        pcm.as_ptr(),
                        FAST_FRAME_SAMPLES as i32,
                        out.as_mut_ptr(),
                        out.len() as i32,
                    )
                };
                assert!(len > 0);
                let flags = LOW_LATENCY_10MS | if len == 1 { DTX } else { FEC };
                let pkt = MicPacket {
                    seq,
                    capture_ts_us: u32::from(seq) * FAST_FRAME_US,
                    flags,
                    opus_payload: Bytes::copy_from_slice(&out[..len as usize]),
                };
                tx.blocking_send(pkt).unwrap();
                let target_next = send_origin
                    + Duration::from_micros(u64::from(seq + 1) * u64::from(FAST_FRAME_US));
                let now = Instant::now();
                if target_next > now {
                    std::thread::sleep(target_next - now);
                }
                if seq >= 8 {
                    let snap = win_mic_telemetry();
                    max_host_delay_us = max_host_delay_us.max(snap.estimated_host_delay_us);
                }
            }
            unsafe { opus_encoder_destroy(enc) };
            std::thread::sleep(Duration::from_millis(65));
            let snap = win_mic_telemetry();
            drop(tx);
            std::thread::sleep(Duration::from_millis(25));
            assert!(
                !win_mic_telemetry().active,
                "must clear active flag on disconnect"
            );

            assert_eq!(snap.packets_rx, 50);
            assert!(
                snap.frames_decoded >= 43,
                "expected >=43/50 direct 10ms frames decoded (<=7 in active WASAPI/jitter window), got {}",
                snap.frames_decoded
            );
            assert!(
                max_host_delay_us <= 40_000,
                "expected steady-state host buffer delay <= 40 ms, got {max_host_delay_us} us"
            );
        }
    }
}

pub fn virtual_cable_name() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        imp::probe_virtual_cable_name()
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

pub fn open_win_mic_sink() -> Option<mpsc::Sender<MicPacket>> {
    #[cfg(target_os = "windows")]
    {
        imp::open_sink()
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

pub fn win_mic_telemetry() -> WinMicTelemetry {
    let st = mic_state();
    let cable = virtual_cable_name();
    let target_device = st
        .target_device
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    WinMicTelemetry {
        active: st.active.load(Ordering::Acquire),
        virtual_cable_installed: cable.is_some(),
        target_device: if target_device.is_empty() {
            cable.unwrap_or_default()
        } else {
            target_device
        },
        is_virtual_cable: st.is_virtual.load(Ordering::Acquire),
        frame_us: st.frame_us.load(Ordering::Relaxed),
        packets_rx: st.packets_rx.load(Ordering::Relaxed),
        frames_decoded: st.frames_decoded.load(Ordering::Relaxed),
        fec_frames: st.fec_frames.load(Ordering::Relaxed),
        plc_frames: st.plc_frames.load(Ordering::Relaxed),
        estimated_host_delay_us: st.host_delay_us.load(Ordering::Relaxed),
        peak_permille: st.peak_permille.load(Ordering::Relaxed),
    }
}

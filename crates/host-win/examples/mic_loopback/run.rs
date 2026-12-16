#[path = "capture.rs"]
mod capture;
#[path = "codec.rs"]
mod codec;

use fastdesk_core_proto::control::{CoreInputEvent, HostCapabilities, StreamSpec};
use fastdesk_core_proto::mic::{
    MicClock, MicJitterBuffer, MicPacket, Playout, DTX, FRAME_SAMPLES, FRAME_US,
};
use fastdesk_core_proto::session::{
    CoreClientSession, CoreEncoderSession, CoreFrameSink, CoreHostConfig, CoreHostServer,
    CoreMediaBackend,
};
use fastdesk_core_proto::CORE_ALPN;
use fastdesk_proto::{DisplayMode, OsKind, RemoteDisplayInfo};
use iroh::endpoint::{presets, BindOpts, NetReportConfig, PortmapperConfig};
use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr};
use std::{
    io::Write,
    net::Ipv4Addr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
struct NoVideo;
impl CoreEncoderSession for NoVideo {
    fn set_bitrate(&self, _: u32) -> std::result::Result<(), String> {
        Ok(())
    }
    fn force_idr(&self) {}
    fn set_display(
        &self,
        _: u32,
        _: u32,
        _: u32,
        _: DisplayMode,
        _: Option<u32>,
        _: Option<String>,
    ) -> std::result::Result<
        (
            u32,
            u32,
            u32,
            DisplayMode,
            Option<u32>,
            String,
            Vec<RemoteDisplayInfo>,
        ),
        String,
    > {
        Err("audio-only test".into())
    }
    fn set_privacy_screen(&self, _: bool) -> std::result::Result<(), String> {
        Err("audio-only test".into())
    }
    fn stop(&self) {}
}
struct Host(mpsc::Sender<MicPacket>);
impl CoreMediaBackend for Host {
    fn host_name(&self) -> String {
        "mic-loopback".into()
    }
    fn host_os(&self) -> OsKind {
        OsKind::Windows
    }
    fn capabilities(&self) -> HostCapabilities {
        let mut caps = HostCapabilities::default();
        caps.extensions.supports_mic_passthrough = true;
        caps
    }
    fn open_mic_sink(&self) -> Option<mpsc::Sender<MicPacket>> {
        Some(self.0.clone())
    }
    fn start_session(
        &self,
        spec: StreamSpec,
        _: CoreFrameSink,
    ) -> std::result::Result<(StreamSpec, Box<dyn CoreEncoderSession>), String> {
        Ok((spec, Box::new(NoVideo)))
    }
    fn handle_input(&self, _: CoreInputEvent) {}
}
async fn bind() -> Result<Endpoint> {
    let ep = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .clear_ip_transports()
        .relay_mode(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .net_report_config(NetReportConfig::minimal())
        .bind_addr_with_opts(
            (Ipv4Addr::LOCALHOST, 0),
            BindOpts::default()
                .set_prefix_len(32)
                .set_is_default_route(false)
                .set_is_required(true),
        )?
        .alpns(vec![CORE_ALPN.to_vec()])
        .bind()
        .await?;
    let sockets = ep.bound_sockets();
    if sockets.len() != 1 || sockets[0].ip() != Ipv4Addr::LOCALHOST {
        return Err("loopback sockets required".into());
    }
    Ok(ep)
}

// Deterministic sampling without replacement, including occasional bursts.
fn losses(slots: usize, percent: u32) -> Vec<bool> {
    let mut indices: Vec<usize> = (1..slots).collect();
    let mut rng = 0x09bb_6f2fu32;
    let mut mask = vec![false; slots];
    for i in 0..slots * percent as usize / 100 {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        let j = i + rng as usize % (indices.len() - i);
        indices.swap(i, j);
        mask[indices[i]] = true;
    }
    mask
}

#[derive(Default)]
struct DtxGate {
    last_sent: Option<u32>,
}
impl DtxGate {
    // libopus emits periodic SID updates. Do not send an additional
    // heartbeat if a SID update has just refreshed the receiver.
    fn send(&mut self, slot: u32, dtx: bool) -> bool {
        if dtx && self.last_sent.is_some_and(|s| slot.wrapping_sub(s) < 20) {
            return false;
        }
        self.last_sent = dtx.then_some(slot);
        true
    }
}

pub async fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mut pcm = Vec::new();
    let mut host_ppm = 0i64;
    let mut out = None;
    let mut output_path = None;
    let (seconds, loss, buffered, live) = match args.as_slice() {
        [mode, sec] if mode == "--capture" => (sec.parse::<u32>()?, 0, false, true),
        [mode, sec] if mode == "--silence" => (sec.parse()?, 0, false, false),
        [mode, sec, file, percent, delay, rest @ ..]
            if (mode == "--speech" && rest.len() <= 1)
                || (mode == "--drift" && rest.is_empty()) =>
        {
            let raw = std::fs::read(file)?;
            pcm = raw
                .chunks_exact(2)
                .map(|x| i16::from_le_bytes([x[0], x[1]]))
                .collect();
            if pcm.len() < FRAME_SAMPLES || raw.len() % 2 != 0 {
                return Err("expected 48 kHz mono s16le".into());
            }
            output_path = rest.first();
            let buffered = match delay.as_str() {
                s if mode == "--drift" => {
                    host_ppm = s.parse()?;
                    if !(-100..=100).contains(&host_ppm) {
                        return Err("drift must be in +/-100 ppm".into());
                    }
                    false
                }
                "low" => false,
                "fec" => true,
                _ => return Err("choose low or fec".into()),
            };
            (sec.parse()?, percent.parse::<u32>()?, buffered, false)
        }
        _ => {
            return Err(concat!(
                "use --capture seconds | --silence seconds | ",
                "--speech seconds input.s16le loss_percent low|fec [new_output.s16le] | ",
                "--drift seconds input.s16le loss_percent host_ppm"
            )
            .into())
        }
    };
    if !(1..=3600).contains(&seconds) || loss > 10 {
        return Err("invalid time or loss".into());
    }
    let (tx, mut rx) = mpsc::channel(8);
    let (host, client) = (bind().await?, bind().await?);
    let address = EndpointAddr::from_parts(host.id(), [TransportAddr::Ip(host.bound_sockets()[0])]);
    let auth_key = iroh::SecretKey::generate().to_bytes();
    let server = CoreHostServer::new(
        Arc::new(Host(tx)),
        CoreHostConfig {
            auth_key,
            allowed_clients: Some([client.id().to_string()].into_iter().collect()),
        },
    );
    let listener = host.clone();
    let task = tokio::spawn(async move {
        if let Some(inc) = listener.accept().await {
            if let Ok(conn) = inc.await {
                let _ = server
                    .handle_connection(conn, *listener.id().as_bytes())
                    .await;
            }
        }
    });
    let (session, _streams) = tokio::time::timeout(Duration::from_secs(10), async {
        let conn = client
            .connect(address, CORE_ALPN)
            .await
            .map_err(|e| e.to_string())?;
        CoreClientSession::attach_with_mic(
            conn,
            *client.id().as_bytes(),
            auth_key,
            "mic-loopback".into(),
            OsKind::Windows,
            StreamSpec::default(),
        )
        .await
    })
    .await??;
    if !session
        .server_hello
        .capabilities
        .extensions
        .supports_mic_passthrough
    {
        return Err("microphone negotiation failed".into());
    }
    let (mut enc, mut dec) = (codec::Encoder::new()?, codec::Decoder::new()?);
    let lookahead = enc.lookahead()?;
    let mut jitter = MicJitterBuffer::starting_at(0, 0);
    let mut clock = MicClock::default();
    let mut latencies = Vec::with_capacity(seconds as usize * 50);
    let mut direct_us = Vec::with_capacity(seconds as usize * 50);
    let (
        mut frames,
        mut sent,
        mut received,
        mut dropped,
        mut bytes,
        mut late,
        mut fec,
        mut plc,
        mut peak,
    ) = (0u32, 0, 0, 0, 0usize, 0, 0, 0, 0);
    let mut rendered = 0u64;
    let mut max_sample_error = 0;
    let mut clipped = 0usize;
    let mut transmitted_losses = 0;
    if let Some(path) = output_path {
        out = Some(std::io::BufWriter::new(std::fs::File::create_new(path)?));
    }
    let mut dtx = DtxGate::default();
    // Count actual outgoing packets before injecting packet loss. This pass
    // uses synthetic fixture input only and never opens the microphone.
    let eligible = if loss != 0 {
        let mut predict = codec::Encoder::new()?;
        let mut gate = DtxGate::default();
        let mut count = 0;
        for i in 0..seconds * 50 {
            let samples =
                std::array::from_fn(|j| pcm[(i as usize * FRAME_SAMPLES + j) % pcm.len()]);
            let packet = predict.packet(&samples, i as u16, i.wrapping_mul(FRAME_US))?;
            count += usize::from(gate.send(i, packet.flags == DTX));
        }
        count
    } else {
        0
    };
    let loss_mask = losses(eligible, loss);
    let start = Instant::now();
    let period = Duration::from_micros(FRAME_US.into());
    let mut feed = |samples: Option<&[i16; FRAME_SAMPLES]>| -> std::result::Result<(), String> {
        let ready = if live {
            Instant::now()
        } else {
            start + period * (frames + 1)
        };
        std::thread::sleep(ready.saturating_duration_since(Instant::now()));
        if let Some(samples) = samples {
            let packet = enc.packet(samples, frames as u16, frames.wrapping_mul(FRAME_US))?;
            let transmit = dtx.send(frames, packet.flags == DTX);
            if !transmit {
                dropped += 1;
            } else if loss != 0
                && *loss_mask
                    .get(sent as usize + transmitted_losses)
                    .ok_or("DTX schedule changed")?
            {
                transmitted_losses += 1;
            } else {
                bytes += packet.encode()?.len();
                session.send_mic(&packet)?;
                sent += 1;
            }
        }
        frames += 1;
        if buffered && frames == 1 {
            return Ok(());
        }
        let slot = frames - 1 - u32::from(buffered);
        let deadline = ready + Duration::from_millis(5);
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        while let Ok(p) = rx.try_recv() {
            received += 1;
            if !jitter.push(p) {
                late += 1;
            }
        }
        peak = peak.max(jitter.queued());
        let source_ts = jitter
            .capture_timestamp()
            .unwrap_or_else(|| slot.wrapping_mul(FRAME_US));
        let frame = jitter.tick();
        let direct = matches!(frame, Playout::Frame(_));
        match frame {
            Playout::Fec(_) => fec += 1,
            Playout::Plc => plc += 1,
            _ => {}
        }
        let decoded = dec.decode(frame)?;
        let src_us = i64::from(slot) * i64::from(FRAME_US);
        let drift_us = src_us * host_ppm / 1_000_000;
        let host_us = if live {
            ready.duration_since(start).as_micros() as u64
        } else {
            (src_us + drift_us) as u64
        };
        let len = clock.output_len(source_ts, host_us);
        let mut output = [0; FRAME_SAMPLES + 1];
        MicClock::resample(&decoded, &mut output[..len]);
        rendered += len as u64;
        let target = (i64::from(slot) + 1) * 960 + drift_us * 48 / 1000;
        max_sample_error = max_sample_error.max(rendered.abs_diff(target as u64));
        clipped += output[..len]
            .iter()
            .filter(|&&s| s == i16::MIN || s == i16::MAX)
            .count();
        let us = ready.elapsed().as_micros() as u64
            + 20_000 * (1 + u64::from(buffered))
            + u64::from(lookahead) * 1_000_000 / 48000;
        latencies.push(us);
        if direct {
            direct_us.push(us);
        }
        if let Some(out) = out.as_mut() {
            for x in &output[..len] {
                out.write_all(&x.to_le_bytes()).map_err(|e| e.to_string())?;
            }
        }
        if frames % 3000 == 0 {
            println!("MIC_PROGRESS elapsed_ms={} slots={frames} sent={sent} rx={received} queue_peak={peak} samples={rendered}",start.elapsed().as_millis());
        }
        Ok(())
    };
    if live {
        capture::capture(seconds, |frame| feed(Some(frame)))?;
    } else {
        let mut samples = [0; FRAME_SAMPLES];
        for i in 0..seconds as usize * 50 {
            if !pcm.is_empty() {
                for (j, x) in samples.iter_mut().enumerate() {
                    *x = pcm[(i * FRAME_SAMPLES + j) % pcm.len()];
                }
            }
            feed(Some(&samples))?;
        }
        if buffered {
            feed(None)?;
        }
    }
    session.stop_mic();
    session.close(false).await;
    task.abort();
    client.close().await;
    host.close().await;
    if let Some(mut out) = out {
        out.flush()?;
    }
    latencies.sort_unstable();
    let n = latencies.len();
    if n == 0 || received == 0 {
        return Err("no microphone data received".into());
    }
    direct_us.sort_unstable();
    let m = direct_us.len();
    if m == 0 {
        return Err("no microphone frames decoded".into());
    }
    println!("MIC_RESULT slots={n} loss_pct={loss} buffered={buffered} lookahead={lookahead} sent={sent} rx={received} suppressed={dropped} dropped_packets={transmitted_losses} late={late} fec_attempts={fec} plc={plc} queue_peak={peak} samples={rendered} host_ppm={host_ppm} max_sample_error={max_sample_error} clipped={clipped} bps={} direct_frames={m} pcm_p50_us={} pcm_p95_us={} pcm_p99_us={} pcm_max_us={} all_slots_p95_us={}",bytes*400/n,direct_us[m/2],direct_us[m*95/100],direct_us[m*99/100],direct_us[m-1],latencies[n*95/100]);
    if !live && max_sample_error > u64::from(host_ppm != 0) {
        return Err("unexpected residual drift".into());
    }
    if loss != 0 && sent as usize + transmitted_losses != eligible {
        return Err("DTX schedule changed".into());
    }
    Ok(())
}

#[test]
fn speech_loss_and_silence_budget() {
    for percent in [0, 2, 5] {
        let mask = losses(3000, percent);
        assert!(!mask[0]);
        assert_eq!(mask.iter().filter(|&&x| x).count(), 30 * percent as usize);
    }
    let mut enc = codec::Encoder::new().unwrap();
    let mut gate = DtxGate::default();
    let mut bytes = 0;
    let mut prev = 0;
    for i in 0..3000 {
        let p = enc.packet(&[0; 960], i as u16, i * FRAME_US).unwrap();
        if gate.send(i, p.flags == DTX) {
            assert!(i - prev <= 20);
            prev = i;
            bytes += p.encode().unwrap().len();
        }
    }
    assert!(
        bytes * 8 < 60_000,
        "one minute of silence used {bytes} bytes"
    );
}

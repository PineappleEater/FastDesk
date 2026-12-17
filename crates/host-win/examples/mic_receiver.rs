//! One-shot Android QA receiver. No audio sink, recording or desktop capture.
#[cfg(windows)]
use fastdesk_core_proto::mic::{MicJitterBuffer, MicPacket, FRAME_US};
#[cfg(windows)]
use fastdesk_host_win as _;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "mic_loopback/codec.rs"]
mod codec;
#[cfg(windows)]
#[path = "mic_loopback/qa_host.rs"]
mod qa_host;
#[cfg(windows)]
#[path = "mic_loopback/usb.rs"]
mod usb;

#[cfg(windows)]
#[path = "mic_loopback/scheduler.rs"]
mod scheduler;
#[cfg(windows)]
use scheduler::prioritize_current_thread;
#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    prioritize_current_thread();
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .on_thread_start(prioritize_current_thread)
        .enable_all()
        .build()?
        .block_on(receive())
}
#[cfg(windows)]
async fn receive() -> Result<(), Box<dyn std::error::Error>> {
    use fastdesk_core_proto::{
        mic::{Playout, FRAME_SAMPLES},
        session::{CoreHostConfig, CoreHostServer},
        CORE_ALPN,
    };
    use iroh::{
        endpoint::{presets, BindOpts, NetReportConfig, PortmapperConfig},
        Endpoint, EndpointAddr, RelayMode,
    };
    use std::{
        net::{Ipv4Addr, SocketAddrV4},
        sync::Arc,
        time::Duration,
    };
    use tokio::{
        io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
        sync::mpsc,
        time::{timeout, Instant},
    };

    let mut args = std::env::args().skip(1);
    let ip: Ipv4Addr = args.next().ok_or("expected local IPv4")?.parse()?;
    if !ip.is_private() && !ip.is_loopback() {
        return Err("use a private LAN or loopback address".into());
    }
    let lan_prefill_ms: u64 = args.next().map_or(Ok(20), |value| value.parse())?;
    if ![10, 20, 40, 60].contains(&lan_prefill_ms) {
        return Err("LAN prefill must be 10, 20, 40 or 60 ms".into());
    }
    // Supplied only to this process and the foreground probe. Never print either key.
    let ticket = std::env::var("FASTDESK_QA_TICKET")?;
    if !valid_hex(&ticket) {
        return Err("expected a 256-bit QA ticket".into());
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 27997)).await?;
    println!("MIC_QA waiting for foreground probe");
    let (socket, _) = timeout(Duration::from_secs(60), listener.accept()).await??;
    drop(listener);
    let mut request = String::new();
    let mut reader = BufReader::new(socket.take(130));
    timeout(Duration::from_secs(3), reader.read_line(&mut request)).await??;
    let (presented, id) = request
        .strip_suffix('\n')
        .and_then(|s| s.split_once(' '))
        .ok_or("invalid QA request")?;
    if presented != ticket || !valid_hex(id) {
        return Err("invalid QA request".into());
    }
    let client: iroh::EndpointId = id.parse()?;
    let mut socket = reader.into_inner().into_inner();
    let ep = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .clear_ip_transports()
        .relay_mode(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .net_report_config(NetReportConfig::minimal())
        .bind_addr_with_opts(
            (ip, 0),
            BindOpts::default()
                .set_prefix_len(if ip.is_loopback() { 32 } else { 0 })
                .set_is_default_route(!ip.is_loopback())
                .set_is_required(true),
        )?
        .alpns(vec![CORE_ALPN.to_vec()])
        .bind()
        .await?;
    let sockets = ep.bound_sockets();
    if sockets.len() != 1 || sockets[0].ip() != ip {
        return Err("expected exactly one QA socket".into());
    }
    let auth_key = iroh::SecretKey::generate().to_bytes();
    let (tx, mut rx) = mpsc::channel(8);
    let server = CoreHostServer::new(
        Arc::new(qa_host::Host(tx)),
        CoreHostConfig {
            auth_key,
            allowed_clients: Some([client.to_string()].into_iter().collect()),
        },
    );
    let hex: String = auth_key.iter().map(|b| format!("{b:02x}")).collect();
    let config = format!(
        "{{\"endpoint_id\":\"{}\",\"direct_addr\":\"{}\",\"auth_key_hex\":\"{}\"}}\n",
        ep.id(),
        sockets[0],
        hex
    );
    let _pipe = if ip.is_loopback() {
        println!("MIC_QA transport=usb");
        Some(usb::listen(sockets[0], ticket).await?)
    } else {
        println!("MIC_QA transport=lan");
        None
    };
    socket.write_all(config.as_bytes()).await?;
    println!("MIC_QA waiting for pinned QUIC peer");
    let connection = if ip.is_loopback() {
        socket.shutdown().await?;
        drop(socket);
        timeout(Duration::from_secs(15), async {
            let incoming = ep.accept().await.ok_or("endpoint closed")?;
            let conn = incoming.await.map_err(|_| "QUIC rejected")?;
            if conn.remote_id() != client {
                return Err("unexpected peer");
            }
            Ok::<_, &'static str>(conn)
        })
        .await??
    } else {
        let mut address = String::new();
        timeout(
            Duration::from_secs(5),
            BufReader::new(socket.take(32)).read_line(&mut address),
        )
        .await??;
        let phone: SocketAddrV4 = address
            .strip_suffix('\n')
            .ok_or("missing phone LAN socket")?
            .parse()
            .map_err(|_| "invalid phone LAN socket")?;
        if !phone.ip().is_private() || phone.port() == 0 || *phone.ip() == ip {
            return Err("expected a private phone LAN socket".into());
        }
        // The authenticated Core session keeps its normal client/host roles.
        // Initiating QUIC from the receiver also works on stateful inbound firewalls.
        timeout(
            Duration::from_secs(8),
            ep.connect(
                EndpointAddr::new(client).with_ip_addr(phone.into()),
                CORE_ALPN,
            ),
        )
        .await?
        .map_err(|_| "could not connect to the pinned LAN peer")?
    };
    let host_id = *ep.id().as_bytes();
    let close = connection.clone();
    let task = tokio::spawn(async move {
        server.handle_connection(connection, host_id).await;
    });
    let first = timeout(Duration::from_secs(8), rx.recv())
        .await?
        .ok_or("no negotiated microphone packet")?;
    let start = Instant::now();
    let mut jitter = MicJitterBuffer::default();
    let first_capture_ts = first.capture_ts_us;
    let mut arrivals = ArrivalStats::default();
    arrivals.seen.insert(first.seq);
    if !jitter.push(first) {
        return Err("invalid first frame".into());
    }
    let mut decoded = 0;
    let mut received = 1;
    let mut fec_attempts = 0;
    let mut plc_slots = 0;
    let mut silence_slots = 0;
    let mut nonzero = 0;
    let mut arrival_phase_us = Vec::with_capacity(300);
    let mut pcm_ready_overdue_us = Vec::with_capacity(300);
    let mut decoder = codec::Decoder::new()?;
    // Scope the Windows timer request to active playout. Coarse timer wakeups
    // used to add up to a full scheduling quantum to otherwise on-time PCM.
    let timer_resolution = TimerResolution::request();
    // The USB bridge adds TCP head-of-line blocking and phone capture bursts.
    // Keep one extra Opus frame in reserve on that path. Never include the
    // bridged playout clock in the native loopback latency measurement.
    let prefill_ms = if ip.is_loopback() { 40 } else { lan_prefill_ms };
    println!("MIC_QA prefill_ms={prefill_ms}");
    let first_playout = start + Duration::from_millis(prefill_ms);
    let mut tick = tokio::time::interval_at(first_playout, Duration::from_micros(FRAME_US.into()));
    let deadline = start + Duration::from_secs(6);
    loop {
        tokio::select! {
            biased;
            _ = tokio::time::sleep_until(deadline) => break,
            p = rx.recv(), if received < usize::from(PROBE_FRAMES) => {
                let Some(p) = p else {break;};
                received += 1;
                if let Some(offset) = packet_playout_offset_us(&p, first_capture_ts) {
                    let elapsed = Instant::now().duration_since(start).as_micros() as i64;
                    let phase = elapsed - offset as i64;
                    arrival_phase_us.push(phase);
                    arrivals.after_nominal_deadline += usize::from(phase > prefill_ms as i64 * 1_000);
                }
                arrivals.push(&mut jitter, p);
            }
            due = tick.tick() => {
                if jitter.queued() == 0 && (close.close_reason().is_some() || received == usize::from(PROBE_FRAMES)) { break; }
                let slot = jitter.tick();
                let direct = matches!(slot, Playout::Frame(_));
                match &slot {
                    Playout::Frame(_) => {},
                    Playout::Fec(_) => fec_attempts += 1,
                    Playout::Plc => plc_slots += 1,
                    Playout::Silence => silence_slots += 1,
                }
                let pcm = decoder.decode(slot)?;
                pcm_ready_overdue_us.push(Instant::now().saturating_duration_since(due).as_micros());
                if direct {
                    decoded += 1;
                    if pcm.iter().any(|&v|v != 0) {nonzero += 1;}
                }
            }
        }
    }
    drop(timer_resolution);
    let jitter_remaining = jitter.queued();
    let rx_queue_remaining = rx.len();
    close.close(0u32.into(), b"QA complete");
    task.abort();
    ep.close().await;
    let concealed = fec_attempts + plc_slots + silence_slots;
    println!(
        "MIC_QA rx={received} decoded={decoded} samples={} nonzero_frames={nonzero} rejected={} other_slots={concealed}",
        decoded * FRAME_SAMPLES,
        arrivals.rejected(),
    );
    pcm_ready_overdue_us.sort_unstable();
    let p95 = pcm_ready_overdue_us
        .get(pcm_ready_overdue_us.len() * 95 / 100)
        .copied()
        .unwrap_or_default();
    let max = pcm_ready_overdue_us.last().copied().unwrap_or_default();
    arrival_phase_us.sort_unstable();
    let arrival_p95 = arrival_phase_us
        .get(arrival_phase_us.len() * 95 / 100)
        .copied()
        .unwrap_or_default();
    let arrival_max = arrival_phase_us.last().copied().unwrap_or_default();
    let overdue_by_frame = pcm_ready_overdue_us.len()
        - pcm_ready_overdue_us.partition_point(|&us| us < u128::from(FRAME_US));
    println!(
        "MIC_QA_PLAYOUT rejected_late={} rejected_ahead={} rejected_duplicate={} rejected_other={} \
         rx_after_nominal_deadline={} arrival_phase_p95_us={arrival_p95} arrival_phase_max_us={arrival_max} \
         pcm_ready_p95_overdue_us={p95} pcm_ready_max_overdue_us={max} \
         pcm_ready_slots_overdue_by_frame={overdue_by_frame} fec_attempts={fec_attempts} plc_slots={plc_slots} \
         silence_slots={silence_slots} jitter_remaining={jitter_remaining} rx_queue_remaining={rx_queue_remaining}",
        arrivals.late,
        arrivals.ahead,
        arrivals.duplicate,
        arrivals.other,
        arrivals.after_nominal_deadline,
    );
    if decoded == 0 {
        return Err("no direct frames decoded".into());
    }
    Ok(())
}

#[cfg(windows)]
struct TimerResolution;

#[cfg(windows)]
impl TimerResolution {
    fn request() -> Option<Self> {
        let acquired = unsafe { timeBeginPeriod(1) == 0 };
        println!("MIC_QA high_resolution_timer_requested={acquired}");
        acquired.then(|| Self)
    }
}

#[cfg(windows)]
impl Drop for TimerResolution {
    fn drop(&mut self) {
        unsafe { timeEndPeriod(1) };
    }
}

#[cfg(windows)]
#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(period_ms: u32) -> u32;
    fn timeEndPeriod(period_ms: u32) -> u32;
}

#[cfg(windows)]
const PROBE_FRAMES: u16 = 250;

#[cfg(windows)]
fn packet_playout_offset_us(packet: &MicPacket, first_capture_ts: u32) -> Option<u64> {
    // Android's one-shot QA sender numbers each 20 ms source frame from zero.
    // Resolve playout offsets relative to the receiver's first packet, using no shared clock.
    (packet.seq < PROBE_FRAMES && packet.capture_ts_us == u32::from(packet.seq) * FRAME_US)
        .then(|| packet.capture_ts_us.checked_sub(first_capture_ts))
        .flatten()
        .map(u64::from)
}

#[cfg(windows)]
#[derive(Default)]
struct ArrivalStats {
    seen: std::collections::HashSet<u16>,
    late: usize,
    ahead: usize,
    duplicate: usize,
    other: usize,
    after_nominal_deadline: usize,
}

#[cfg(windows)]
impl ArrivalStats {
    fn push(&mut self, jitter: &mut MicJitterBuffer, packet: MicPacket) {
        let next_ts = jitter.capture_timestamp();
        let repeated = !self.seen.insert(packet.seq);
        let probe_ts = packet_playout_offset_us(&packet, 0);
        if jitter.push(packet) {
            return;
        }
        match (repeated, probe_ts, next_ts.map(u64::from)) {
            (true, _, _) => self.duplicate += 1,
            (false, Some(ts), Some(next)) if ts < next => self.late += 1,
            (false, Some(ts), Some(next)) if ts > next => self.ahead += 1,
            _ => self.other += 1,
        }
    }

    fn rejected(&self) -> usize {
        self.late + self.ahead + self.duplicate + self.other
    }
}

#[cfg(any(test, windows))]
fn valid_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("mic_receiver requires Windows");
    std::process::exit(1);
}

#[test]
fn qa_fixed_length_fields() {
    assert!(valid_hex(&"ab".repeat(32)));
    for bad in [
        "ab".repeat(33),
        "00".repeat(31),
        "xx".repeat(32),
        format!("{}\n", "a".repeat(63)),
    ] {
        assert!(!valid_hex(&bad));
    }
}

#[cfg(all(test, windows))]
#[test]
fn qa_arrival_rejections_follow_the_playout_position() {
    let packet = |seq| MicPacket {
        seq,
        capture_ts_us: u32::from(seq) * FRAME_US,
        flags: 0,
        opus_payload: bytes::Bytes::from_static(&[0x48, 0x00]),
    };
    let mut jitter = MicJitterBuffer::default();
    let mut arrivals = ArrivalStats::default();
    arrivals.push(&mut jitter, packet(0));
    jitter.tick();
    jitter.tick();

    arrivals.push(&mut jitter, packet(1));
    arrivals.push(&mut jitter, packet(16));
    arrivals.push(&mut jitter, packet(2));
    arrivals.push(&mut jitter, packet(2));
    let mut off_timeline = packet(17);
    off_timeline.capture_ts_us += 1;
    arrivals.push(&mut jitter, off_timeline);

    assert_eq!(arrivals.late, 1);
    assert_eq!(arrivals.ahead, 1);
    assert_eq!(arrivals.duplicate, 1);
    assert_eq!(arrivals.other, 1);
    assert_eq!(arrivals.rejected(), 4);
    assert_eq!(jitter.queued(), 1);
    assert_eq!(packet_playout_offset_us(&packet(2), FRAME_US), Some(20_000));
    assert_eq!(packet_playout_offset_us(&packet(0), FRAME_US), None);
}

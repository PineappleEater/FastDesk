//! One-shot Android QA receiver. No audio sink, recording or desktop capture.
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
        mic::{MicJitterBuffer, Playout, FRAME_SAMPLES},
        session::{CoreHostConfig, CoreHostServer},
        CORE_ALPN,
    };
    use iroh::{
        endpoint::{presets, BindOpts, NetReportConfig, PortmapperConfig},
        Endpoint, RelayMode,
    };
    use std::{net::Ipv4Addr, sync::Arc, time::Duration};
    use tokio::{
        io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
        sync::mpsc,
        time::{timeout, Instant},
    };

    let ip: Ipv4Addr = std::env::args()
        .nth(1)
        .ok_or("expected local IPv4")?
        .parse()?;
    if !ip.is_private() && !ip.is_loopback() {
        return Err("use a private LAN or loopback address".into());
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
    socket.shutdown().await?;
    drop(socket);
    println!("MIC_QA waiting for pinned QUIC peer");
    let connection = timeout(Duration::from_secs(15), async {
        let incoming = ep.accept().await.ok_or("endpoint closed")?;
        let conn = incoming.await.map_err(|_| "QUIC rejected")?;
        if conn.remote_id() != client {
            return Err("unexpected peer");
        }
        Ok::<_, &'static str>(conn)
    })
    .await??;
    let host_id = *ep.id().as_bytes();
    let close = connection.clone();
    let task = tokio::spawn(async move {
        server.handle_connection(connection, host_id).await;
    });
    let first = timeout(Duration::from_secs(8), rx.recv())
        .await?
        .ok_or("no negotiated microphone packet")?;
    let mut jitter = MicJitterBuffer::default();
    if !jitter.push(first) {
        return Err("invalid first frame".into());
    }
    let mut decoded = 0;
    let mut received = 1;
    let mut rejected = 0;
    let mut concealed = 0;
    let mut nonzero = 0;
    let mut decoder = codec::Decoder::new()?;
    let start = Instant::now();
    // The USB bridge adds TCP head-of-line blocking and phone capture bursts.
    // Keep one extra Opus frame in reserve on that path. Never include the
    // bridged playout clock in the native loopback latency measurement.
    let prefill_ms = if ip.is_loopback() { 40 } else { 20 };
    println!("MIC_QA prefill_ms={prefill_ms}");
    let mut tick = tokio::time::interval_at(
        start + Duration::from_millis(prefill_ms),
        Duration::from_millis(20),
    );
    let deadline = start + Duration::from_secs(6);
    loop {
        tokio::select! {
            biased;
            _ = tokio::time::sleep_until(deadline) => break,
            p = rx.recv(), if received < 250 => {
                let Some(p) = p else {break;};
                received += 1;
                if !jitter.push(p) {rejected += 1;}
            }
            _ = tick.tick() => {
                if jitter.queued() == 0 && (close.close_reason().is_some() || received == 250) { break; }
                let slot = jitter.tick();
                let direct = matches!(slot,Playout::Frame(_));
                let pcm = decoder.decode(slot)?;
                if direct {
                    decoded += 1;
                    if pcm.iter().any(|&v|v != 0) {nonzero += 1;}
                } else {concealed += 1;}
            }
        }
    }
    close.close(0u32.into(), b"QA complete");
    task.abort();
    ep.close().await;
    println!("MIC_QA rx={received} decoded={decoded} samples={} nonzero_frames={nonzero} rejected={rejected} other_slots={concealed}", decoded * FRAME_SAMPLES);
    if decoded == 0 {
        return Err("no direct frames decoded".into());
    }
    Ok(())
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

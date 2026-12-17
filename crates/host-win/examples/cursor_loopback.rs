//! Run from an interactive Windows desktop:
//! cargo run --release -p fastdesk-host-win --example cursor_loopback

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    windows::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("cursor_loopback requires an interactive Windows desktop");
    std::process::exit(1);
}

#[cfg(windows)]
mod windows {
    use std::error::Error;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use fastdesk_core_proto::cursor::{
        read_cursor_packet, CursorBitmap, CursorEncoder, CursorShape, CursorShapeCache,
        MAGIC_CURSOR_STREAM,
    };
    use fastdesk_host_win::probe_cursor;
    use iroh::endpoint::{
        presets, BindOpts, Connection, NetReportConfig, PortmapperConfig, SendStream,
    };
    use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr};
    use tokio::sync::mpsc;
    use tokio::task::JoinHandle;
    use tokio::time::{interval, sleep, sleep_until, timeout, MissedTickBehavior};
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    type Result<T> = std::result::Result<T, Box<dyn Error>>;

    const ALPN: &[u8] = b"fastdesk-cursor-loopback/1";
    const IO_TIMEOUT: Duration = Duration::from_secs(5);
    const STANDARD_PASSES: usize = 20;
    const OFFICE_EVENTS: usize = 20;
    const OFFICE_INTERVAL: Duration = Duration::from_millis(400);
    const CPU_WINDOW: Duration = Duration::from_secs(2);
    const POLL_INTERVAL: Duration = Duration::from_micros(8_333);
    // CursorCustomRef occupies 1 byte kind, 4 bytes sequence and 8 bytes shape hash.
    const CUSTOM_REF_BYTES: usize = 13;

    async fn bind_loopback() -> Result<(Endpoint, SocketAddr)> {
        let endpoint = Endpoint::builder(presets::Minimal)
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
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await?;
        let addresses = endpoint.bound_sockets();
        let [address] = addresses.as_slice() else {
            return Err("expected exactly one bound UDP socket".into());
        };
        if address.ip() != Ipv4Addr::LOCALHOST {
            return Err("bound UDP socket is outside IPv4 loopback".into());
        }
        Ok((endpoint, *address))
    }

    #[derive(Debug, PartialEq, Eq)]
    enum FrameKind {
        Hidden,
        Standard,
        CustomRef,
        CustomBitmap,
    }

    struct Sample {
        started_at: Instant,
        latency: Duration,
        bytes: usize,
        kind: FrameKind,
    }

    struct DecodeCallback {
        shape: CursorShape,
        called_at: Instant,
    }

    fn on_cursor_shape(shape: CursorShape) -> DecodeCallback {
        DecodeCallback {
            shape,
            called_at: Instant::now(),
        }
    }

    struct CursorStream {
        send: SendStream,
        encoder: CursorEncoder,
        callbacks: mpsc::Receiver<std::result::Result<DecodeCallback, String>>,
        reader: JoinHandle<()>,
    }

    impl CursorStream {
        async fn open(host: &Connection, client: &Connection) -> Result<Self> {
            let mut send = timeout(IO_TIMEOUT, host.open_uni()).await??;
            send.write_all(&[MAGIC_CURSOR_STREAM]).await?;
            let mut recv = timeout(IO_TIMEOUT, client.accept_uni()).await??;
            let mut magic = [0];
            timeout(IO_TIMEOUT, recv.read_exact(&mut magic)).await??;
            if magic != [MAGIC_CURSOR_STREAM] {
                return Err("unexpected cursor UniStream magic".into());
            }

            let (callback_tx, callbacks) = mpsc::channel(1);
            let reader = tokio::spawn(async move {
                let mut cache = CursorShapeCache::default();
                loop {
                    let callback = async {
                        let packet = read_cursor_packet(&mut recv).await?;
                        let shape = cache.decode(&packet)?;
                        Ok(on_cursor_shape(shape))
                    }
                    .await;
                    let failed = callback.is_err();
                    if callback_tx.send(callback).await.is_err() || failed {
                        break;
                    }
                }
            });
            Ok(Self {
                send,
                encoder: CursorEncoder::default(),
                callbacks,
                reader,
            })
        }

        async fn exchange(
            &mut self,
            capture: impl FnOnce() -> std::result::Result<CursorShape, String>,
        ) -> Result<(CursorShape, Option<Sample>)> {
            let started_at = Instant::now();
            let shape = capture()?;
            let Some(packet) = self.encoder.encode(&shape)? else {
                return Ok((shape, None));
            };
            let bytes = packet.len();
            let kind = match &shape {
                CursorShape::Hidden => FrameKind::Hidden,
                CursorShape::Standard(_) => FrameKind::Standard,
                CursorShape::Custom(_) if bytes == CUSTOM_REF_BYTES => FrameKind::CustomRef,
                CursorShape::Custom(_) => FrameKind::CustomBitmap,
            };
            let decoded = timeout(IO_TIMEOUT, async {
                self.send.write_all(&packet).await?;
                let callback = self
                    .callbacks
                    .recv()
                    .await
                    .ok_or("cursor decoder stopped before callback")??;
                Ok::<_, Box<dyn Error>>(callback)
            })
            .await??;
            if decoded.shape != shape {
                return Err("decoded cursor shape differs from the captured shape".into());
            }
            let sample = Sample {
                started_at,
                latency: decoded.called_at.duration_since(started_at),
                bytes,
                kind,
            };
            Ok((shape, Some(sample)))
        }

        async fn finish(mut self) -> Result<()> {
            self.send.finish()?;
            timeout(IO_TIMEOUT, self.reader).await??;
            Ok(())
        }
    }

    fn required(sample: Option<Sample>) -> Result<Sample> {
        sample.ok_or_else(|| "expected a changed shape and a decode callback".into())
    }

    fn report(label: &str, samples: &[Sample]) {
        let mut latencies: Vec<_> = samples.iter().map(|sample| sample.latency).collect();
        latencies.sort_unstable();
        let ms = |duration: Duration| duration.as_secs_f64() * 1_000.0;
        let percentile = |rank: usize| ms(latencies[(samples.len() * rank).div_ceil(100) - 1]);
        let count = samples.len();
        let average_ms = latencies.iter().map(|&latency| ms(latency)).sum::<f64>() / count as f64;
        let average_bytes =
            samples.iter().map(|sample| sample.bytes).sum::<usize>() as f64 / count as f64;
        let max_bytes = samples.iter().map(|sample| sample.bytes).max().unwrap();
        let count_kind = |kind| samples.iter().filter(|sample| sample.kind == kind).count();
        let standard = count_kind(FrameKind::Standard);
        let cache_ref = count_kind(FrameKind::CustomRef);
        let custom = cache_ref + count_kind(FrameKind::CustomBitmap);

        println!(
            "{label} ({count} callbacks): latency ms p50={:.3} p95={:.3} p99={:.3} mean={average_ms:.3} max={:.3}",
            percentile(50), percentile(95), percentile(99), percentile(100)
        );
        println!(
            "  Frames mean={average_bytes:.1} B max={max_bytes} B, standard={standard}/{count} ({:.1}%), standard or LRU={}/{count} ({:.1}%)",
            standard as f64 / count as f64 * 100.0,
            standard + cache_ref,
            (standard + cache_ref) as f64 / count as f64 * 100.0,
        );
        if custom > 0 {
            println!(
                "  LRU references={cache_ref}/{custom} custom frames ({:.1}%)",
                cache_ref as f64 / custom as f64 * 100.0
            );
        } else {
            println!("  LRU references=0 (no custom frames)");
        }
    }

    fn office_custom(variant: usize) -> CursorShape {
        let mut rgba = vec![0; 32 * 32 * 4];
        for y in 0..20 {
            for x in 0..=y / 2 {
                let offset = (y * 32 + x) * 4;
                rgba[offset..offset + 4].copy_from_slice(if x == 0 || x == y / 2 || y == 19 {
                    &[25, 25, 25, 255]
                } else if variant == 0 {
                    &[210, 240, 255, 255]
                } else {
                    &[255, 215, 120, 255]
                });
            }
        }
        CursorShape::Custom(Arc::new(CursorBitmap {
            width: 32,
            height: 32,
            hot_x: 0,
            hot_y: 0,
            dpi: 96,
            rgba,
        }))
    }

    async fn office(host: &Connection, client: &Connection) -> Result<()> {
        let mut stream = CursorStream::open(host, client).await?;
        stream.exchange(|| Ok(CursorShape::Hidden)).await?;
        let custom = [office_custom(0), office_custom(1)];
        let mut samples = Vec::with_capacity(OFFICE_EVENTS);
        let start = Instant::now();
        for index in 0..OFFICE_EVENTS {
            sleep_until((start + OFFICE_INTERVAL * index as u32).into()).await;
            let (_, sample) = stream
                .exchange(|| match index {
                    4 | 11 => Ok(custom[0].clone()),
                    6 | 16 => Ok(custom[1].clone()),
                    _ => probe_cursor(Some((index % 3 + 1) as u8)),
                })
                .await?;
            samples.push(required(sample)?);
        }
        sleep_until((start + OFFICE_INTERVAL * OFFICE_EVENTS as u32).into()).await;
        let elapsed = start.elapsed().as_secs_f64();
        stream.finish().await?;
        report(
            "Fixed office replay (16 Windows standard shapes, 4 synthetic custom events)",
            &samples,
        );
        let bytes = samples.iter().map(|sample| sample.bytes).sum::<usize>();
        let peak_one_second = samples
            .iter()
            .enumerate()
            .map(|(index, first)| {
                samples[index..]
                    .iter()
                    .take_while(|sample| {
                        sample.started_at.duration_since(first.started_at) < Duration::from_secs(1)
                    })
                    .map(|sample| sample.bytes)
                    .sum::<usize>()
            })
            .max()
            .unwrap();
        let modeled_rate = 1.0 / OFFICE_INTERVAL.as_secs_f64();
        println!(
            "  Replay over {elapsed:.3} s at {:.3} events/s: {bytes} B, mean={:.1} B/s, peak sliding 1 s={peak_one_second} B",
            OFFICE_EVENTS as f64 / elapsed,
            bytes as f64 / elapsed,
        );
        println!(
            "  Model at {modeled_rate:.1} events/s: {:.1} B/s from the measured mean frame size",
            bytes as f64 / OFFICE_EVENTS as f64 * modeled_rate,
        );
        Ok(())
    }

    fn process_cpu() -> std::io::Result<Duration> {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut creation, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: GetCurrentProcess returns a pseudo-handle and each output is writable FILETIME.
        if unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut creation,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let ticks =
            |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        Ok(Duration::from_nanos((ticks(kernel) + ticks(user)) * 100))
    }

    struct CpuSample {
        cpu: Duration,
        wall: Duration,
        probes: usize,
        updates: usize,
    }

    impl CpuSample {
        fn one_core_percent(&self) -> f64 {
            100.0 * self.cpu.as_secs_f64() / self.wall.as_secs_f64()
        }
    }

    async fn measure_cpu(stream: Option<&mut CursorStream>) -> Result<CpuSample> {
        let cpu_before = process_cpu()?;
        let start = Instant::now();
        let deadline = start + CPU_WINDOW;
        let (mut probes, mut updates) = (0, 0);
        if let Some(stream) = stream {
            let mut clock = interval(POLL_INTERVAL);
            clock.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                clock.tick().await;
                if Instant::now() >= deadline {
                    break;
                }
                probes += 1;
                let (_, sample) = stream.exchange(|| probe_cursor(None)).await?;
                updates += usize::from(sample.is_some());
            }
        } else {
            sleep_until(deadline.into()).await;
        }
        let cpu = process_cpu()?
            .checked_sub(cpu_before)
            .ok_or("CPU clock regressed")?;
        Ok(CpuSample {
            cpu,
            wall: start.elapsed(),
            probes,
            updates,
        })
    }

    async fn idle_cpu(host: &Connection, client: &Connection) -> Result<()> {
        println!(
            "CPU (GetProcessTimes kernel + user, percent of one logical CPU, three paired 2 s windows per mode)"
        );
        println!(
            "  Connected baseline, connected cursor stream parked with zero source events, and active probing at nominal 120 Hz."
        );
        println!("  Active probing measures this harness's sampling cost. It is separate from the parked stream.");
        for pair in 1..=3 {
            sleep(Duration::from_millis(250)).await;
            let baseline = measure_cpu(None).await?;
            let mut stream = CursorStream::open(host, client).await?;
            stream.exchange(|| probe_cursor(None)).await?;
            sleep(Duration::from_millis(250)).await;
            let parked = measure_cpu(None).await?;
            let polling = measure_cpu(Some(&mut stream)).await?;
            stream.finish().await?;
            println!(
                "  Pair {pair}: baseline={:.3}% ({:.3} ms CPU/{:.3} s), parked={:.3}% ({:+.3} pp, {:.3} ms CPU/{:.3} s), polling={:.3}% ({:+.3} pp, {:.3} ms CPU/{:.3} s, {} probes, {} updates)",
                baseline.one_core_percent(),
                baseline.cpu.as_secs_f64() * 1_000.0,
                baseline.wall.as_secs_f64(),
                parked.one_core_percent(),
                parked.one_core_percent() - baseline.one_core_percent(),
                parked.cpu.as_secs_f64() * 1_000.0,
                parked.wall.as_secs_f64(),
                polling.one_core_percent(),
                polling.one_core_percent() - baseline.one_core_percent(),
                polling.cpu.as_secs_f64() * 1_000.0,
                polling.wall.as_secs_f64(),
                polling.probes,
                polling.updates,
            );
        }
        println!("  A zero CPU delta is below the resolution of this run.");
        Ok(())
    }

    #[tokio::main(worker_threads = 2)]
    pub(super) async fn run() -> Result<()> {
        let (host_ep, _) = bind_loopback().await?;
        let (client_ep, address) = bind_loopback().await?;
        let target = EndpointAddr::from_parts(client_ep.id(), [TransportAddr::Ip(address)]);
        let host = host_ep.connect(target, ALPN);
        let client = async {
            let incoming = client_ep.accept().await.ok_or("endpoint closed")?;
            Ok::<_, Box<dyn Error>>(incoming.await?)
        };
        let (host, client) = timeout(IO_TIMEOUT, async {
            tokio::try_join!(async { Ok::<_, Box<dyn Error>>(host.await?) }, client)
        })
        .await??;
        println!("Windows cursor capture to decode callback, iroh QUIC UniStream over 127.0.0.1");
        println!("Frame counts include cursor protocol framing and exclude the one-time stream marker and QUIC/UDP/IP overhead.");

        let mut stream = CursorStream::open(&host, &client).await?;
        let (current, sample) = stream.exchange(|| probe_cursor(None)).await?;
        let descriptor = match current {
            CursorShape::Hidden => "hidden".to_owned(),
            CursorShape::Standard(id) => format!("standard ID {id}"),
            CursorShape::Custom(bitmap) => {
                format!("custom bitmap {}×{}", bitmap.width, bitmap.height)
            }
        };
        report(
            &format!("Current GetCursorInfo shape ({descriptor})"),
            &[required(sample)?],
        );
        stream.finish().await?;

        let mut stream = CursorStream::open(&host, &client).await?;
        stream.exchange(|| Ok(CursorShape::Hidden)).await?;
        let mut standard = Vec::with_capacity(14 * STANDARD_PASSES);
        for _ in 0..STANDARD_PASSES {
            for id in 1..=14 {
                let (shape, sample) = stream.exchange(|| probe_cursor(Some(id))).await?;
                if shape != CursorShape::Standard(id) {
                    return Err(
                        format!("Windows standard cursor probe did not match ID {id}").into(),
                    );
                }
                standard.push(required(sample)?);
            }
        }
        report(
            "14 Windows system HCURSORs cycled as fast as callbacks permit",
            &standard,
        );
        stream.finish().await?;
        office(&host, &client).await?;
        idle_cpu(&host, &client).await?;
        tokio::join!(host_ep.close(), client_ep.close());
        Ok(())
    }
}

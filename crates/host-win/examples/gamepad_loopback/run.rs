use fastdesk_core_proto::control::{CoreInputEvent, HostCapabilities, StreamSpec};
use fastdesk_core_proto::gamepad::mapping::{
    buttons, AnalogRate, DeadZones, GamepadCoalescer, GamepadMapping, RawGamepad,
};
use fastdesk_core_proto::gamepad::{
    GamepadArrival, GamepadClient, GamepadKind, GamepadRumble, GamepadState, VirtualGamepadBackend,
    MOTORS, TRIGGER_MOTORS, WATCHDOG_MS,
};
use fastdesk_core_proto::session::{
    CoreClientSession, CoreEncoderSession, CoreFrameSink, CoreHostConfig, CoreHostServer,
    CoreMediaBackend,
};
use fastdesk_core_proto::CORE_ALPN;
use fastdesk_host_win::gamepad::{
    vigembus_status, GamepadEvent, MemoryGamepadBackend, MemoryGamepadProbe, ObservedGamepadEvent,
};
use fastdesk_proto::{DisplayMode, OsKind, RemoteDisplayInfo};
use iroh::endpoint::{presets, BindOpts, NetReportConfig, PortmapperConfig};
use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const EVENT_TIMEOUT: Duration = Duration::from_millis(750);
const CAPABILITIES: u16 = MOTORS | TRIGGER_MOTORS;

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
        Err("synthetic gamepad test has no display".into())
    }

    fn set_privacy_screen(&self, _: bool) -> std::result::Result<(), String> {
        Err("synthetic gamepad test has no display".into())
    }

    fn stop(&self) {}
}

struct Host {
    backend: Mutex<Option<MemoryGamepadBackend>>,
}

impl CoreMediaBackend for Host {
    fn host_name(&self) -> String {
        "gamepad-loopback".into()
    }

    fn host_os(&self) -> OsKind {
        OsKind::Windows
    }

    fn capabilities(&self) -> HostCapabilities {
        let mut capabilities = HostCapabilities::default();
        capabilities.extensions.supports_gamepad = true;
        capabilities
    }

    fn open_gamepad_backend(&self) -> Option<Box<dyn VirtualGamepadBackend>> {
        let backend = self.backend.lock().ok()?.take()?;
        Some(Box::new(backend))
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
        .alpns(vec![CORE_ALPN.to_vec()])
        .bind()
        .await?;
    let sockets = endpoint.bound_sockets();
    if sockets.len() != 1 || sockets[0].ip() != Ipv4Addr::LOCALHOST {
        return Err("loopback sockets required".into());
    }
    Ok(endpoint)
}

struct Report {
    due: Duration,
    state: GamepadState,
}

/// Feed synthetic joystick snapshots using a deterministic clock. The resulting
/// deadlines are replayed through a real Core QUIC connection.
fn reports(slot: u8, rate: AnalogRate) -> Result<Vec<Report>> {
    let mapping = GamepadMapping::parse(concat!(
        "0123456789abcdef0123456789abcdef,Synthetic,",
        "a:b0,leftx:a0,lefty:a1,lefttrigger:+a2,",
    ))?;
    let mut coalescer = GamepadCoalescer::new(slot, rate).ok_or("invalid synthetic slot")?;
    let dead_zones = DeadZones::default();
    let sample = |axes: &[i16], pressed| {
        mapping
            .normalize(
                RawGamepad {
                    axes,
                    buttons: &[pressed],
                    hats: &[],
                },
                slot,
                dead_zones,
            )
            .ok_or("synthetic snapshot does not match the mapping")
    };

    for tick in 0..100 {
        let now = Duration::from_millis(tick);
        if coalescer
            .submit(sample(&[700, -700, 500], false)?, now)
            .is_some()
            || coalescer.next_deadline().is_some()
        {
            return Err("stationary input inside the dead zones emitted a report".into());
        }
    }

    let mut reports = Vec::new();
    for tick in 0..1_000 {
        let due = Duration::from_millis(100 + tick);
        let axis = 8_000 + tick as i16 * 12;
        if let Some(state) = coalescer.submit(sample(&[axis, 0, axis], false)?, due) {
            reports.push(Report { due, state });
        }
        if let Some(deadline) = coalescer.next_deadline() {
            if deadline < due + Duration::from_millis(1) {
                let state = coalescer
                    .flush(deadline)
                    .ok_or("coalescer missed deadline")?;
                reports.push(Report {
                    due: deadline,
                    state,
                });
            }
        }
    }
    let expected = match rate {
        AnalogRate::Hz120 => 120,
        AnalogRate::Hz250 => 250,
    };
    if reports.len() != expected {
        return Err(format!("expected {expected} analog reports, got {}", reports.len()).into());
    }

    for (tick, pressed) in [(1_100, true), (1_101, false), (1_102, true)] {
        let due = Duration::from_millis(tick);
        let state = coalescer
            .submit(sample(&[20_000, 0, 20_000], pressed)?, due)
            .ok_or("coalescer deferred a button edge")?;
        if state.buttons != if pressed { buttons::A } else { 0 } {
            return Err("incorrect normalized button edge".into());
        }
        reports.push(Report { due, state });
    }
    Ok(reports)
}

async fn next_event(
    rx: &mut mpsc::Receiver<ObservedGamepadEvent>,
    timeout: Duration,
) -> Result<ObservedGamepadEvent> {
    Ok(tokio::time::timeout(timeout, rx.recv())
        .await?
        .ok_or("gamepad event receiver closed")?)
}

async fn arrive(
    pad: &mut GamepadClient,
    rx: &mut mpsc::Receiver<ObservedGamepadEvent>,
    slot: u8,
) -> Result<GamepadArrival> {
    pad.arrive(slot, GamepadKind::DualSense, CAPABILITIES)
        .await?;
    match next_event(rx, EVENT_TIMEOUT).await?.event {
        GamepadEvent::Arrived(arrival)
            if arrival.slot == slot
                && arrival.tag != 0
                && arrival.kind == GamepadKind::DualSense
                && arrival.capabilities == CAPABILITIES =>
        {
            Ok(arrival)
        }
        event => Err(format!("unexpected gamepad arrival event: {event:?}").into()),
    }
}

async fn replay(
    pad: &mut GamepadClient,
    rx: &mut mpsc::Receiver<ObservedGamepadEvent>,
    arrival: GamepadArrival,
    rate: AnalogRate,
    latencies: &mut Vec<Duration>,
) -> Result<()> {
    let reports = reports(arrival.slot, rate)?;
    let begin = tokio::time::Instant::now();
    for report in reports {
        tokio::time::sleep_until(begin + report.due).await;
        let sent = Instant::now();
        pad.send(report.state)?;
        let observed = next_event(rx, EVENT_TIMEOUT).await?;
        let expected = GamepadState {
            flags: arrival.tag,
            ..report.state
        };
        if observed.event != GamepadEvent::State(expected) {
            return Err(format!("expected state {expected:?}, got {:?}", observed.event).into());
        }
        latencies.push(observed.at.duration_since(sent));
    }
    Ok(())
}

async fn check_release(
    rx: &mut mpsc::Receiver<ObservedGamepadEvent>,
    probe: &MemoryGamepadProbe,
    arrival: GamepadArrival,
    timeout: Duration,
) -> Result<Instant> {
    let neutral = next_event(rx, timeout).await?;
    let GamepadEvent::State(state) = neutral.event else {
        return Err(format!(
            "expected neutral report before unplug, got {:?}",
            neutral.event
        )
        .into());
    };
    if (GamepadState {
        seq: 0,
        client_ts_ms: 0,
        ..state
    }) != (GamepadState {
        slot: arrival.slot,
        flags: arrival.tag,
        ..Default::default()
    }) {
        return Err(format!("expected neutral state for active slot, got {state:?}").into());
    }
    let unplug = next_event(rx, EVENT_TIMEOUT).await?;
    if unplug.event != GamepadEvent::Unplugged(arrival.slot) || probe.state(arrival.slot).is_some()
    {
        return Err("unplug did not remove the neutralized slot".into());
    }
    Ok(neutral.at)
}

pub async fn run() -> Result<()> {
    match vigembus_status() {
        Ok(status) => println!("ViGEmBus service status: {status:?}"),
        Err(error) => println!("ViGEmBus service status unavailable: {error}"),
    }
    let (tx, mut rx) = mpsc::channel(32);
    let (backend, probe) = MemoryGamepadBackend::new(move |event| {
        let _ = tx.try_send(event);
    });
    let host_backend = Arc::new(Host {
        backend: Mutex::new(Some(backend)),
    });
    let (host, client) = (bind().await?, bind().await?);
    let address = EndpointAddr::from_parts(host.id(), [TransportAddr::Ip(host.bound_sockets()[0])]);
    let auth_key = iroh::SecretKey::generate().to_bytes();
    let server = CoreHostServer::new(
        host_backend.clone(),
        CoreHostConfig {
            auth_key,
            allowed_clients: Some([client.id().to_string()].into_iter().collect()),
        },
    );
    let listener = host.clone();
    let task = tokio::spawn(async move {
        while let Some(incoming) = listener.accept().await {
            if let Ok(connection) = incoming.await {
                let server = server.clone();
                let host_id = *listener.id().as_bytes();
                tokio::spawn(server.handle_connection(connection, host_id));
            }
        }
    });
    let (legacy, legacy_streams) = tokio::time::timeout(Duration::from_secs(10), async {
        let connection = client
            .connect(address.clone(), CORE_ALPN)
            .await
            .map_err(|error| error.to_string())?;
        CoreClientSession::attach(
            connection,
            *client.id().as_bytes(),
            auth_key,
            "gamepad-loopback-legacy".into(),
            OsKind::Windows,
            StreamSpec::default(),
        )
        .await
    })
    .await??;
    if legacy.server_hello.capabilities.extensions.supports_gamepad
        || legacy.take_gamepad().is_some()
        || host_backend
            .backend
            .lock()
            .map_err(|_| "test host failed")?
            .is_none()
    {
        return Err("legacy connection reached the gamepad backend".into());
    }
    legacy.close(false).await;
    drop((legacy, legacy_streams));

    let (session, _streams) = tokio::time::timeout(Duration::from_secs(10), async {
        let connection = client
            .connect(address, CORE_ALPN)
            .await
            .map_err(|error| error.to_string())?;
        CoreClientSession::attach_with_gamepad(
            connection,
            *client.id().as_bytes(),
            auth_key,
            "gamepad-loopback".into(),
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
        .supports_gamepad
    {
        return Err("gamepad negotiation failed".into());
    }
    let mut pad = session
        .take_gamepad()
        .ok_or("gamepad capability had no client channel")?;

    let first = arrive(&mut pad, &mut rx, 0).await?;
    let mut hz120 = Vec::new();
    replay(&mut pad, &mut rx, first, AnalogRate::Hz120, &mut hz120).await?;
    let rumble = GamepadRumble {
        slot: first.slot,
        tag: first.tag,
        low: 100,
        high: 200,
        left_trigger: 300,
        right_trigger: 400,
    };
    let rumble_start = Instant::now();
    probe.request_rumble(rumble)?;
    let received = tokio::time::timeout(EVENT_TIMEOUT, pad.rumble())
        .await?
        .ok_or("rumble channel closed")?;
    let rumble_elapsed = rumble_start.elapsed();
    if received != rumble {
        return Err(format!("wrong synthetic rumble {received:?}").into());
    }

    // Refresh part way through the inactivity window so the watchdog must use
    // the reliable refresh instead of the time of the last state datagram.
    tokio::time::sleep(Duration::from_millis(WATCHDOG_MS / 3)).await;
    let refresh_start = Instant::now();
    pad.refresh(first.slot).await?;
    let expired = check_release(
        &mut rx,
        &probe,
        first,
        Duration::from_millis(WATCHDOG_MS + 1_000),
    )
    .await?;
    let watchdog_elapsed = expired.duration_since(refresh_start);
    if watchdog_elapsed < Duration::from_millis(WATCHDOG_MS.saturating_sub(20)) {
        return Err(format!("watchdog expired early: {watchdog_elapsed:?} after refresh").into());
    }

    let second = arrive(&mut pad, &mut rx, 1).await?;
    let mut hz250 = Vec::new();
    replay(&mut pad, &mut rx, second, AnalogRate::Hz250, &mut hz250).await?;
    let disconnect_start = Instant::now();
    pad.disconnect(second.slot).await?;
    let disconnected = check_release(&mut rx, &probe, second, EVENT_TIMEOUT).await?;
    let disconnect_elapsed = disconnected.duration_since(disconnect_start);

    drop(pad);
    session.close(false).await;
    task.abort();
    client.close().await;
    host.close().await;

    summarize("120", &mut hz120);
    summarize("250", &mut hz250);
    println!(
        "GAMEPAD_LIFECYCLE rumble_us={} watchdog_after_refresh_ms={} disconnect_us={}",
        rumble_elapsed.as_micros(),
        watchdog_elapsed.as_millis(),
        disconnect_elapsed.as_micros(),
    );
    Ok(())
}

fn summarize(rate: &str, times: &mut [Duration]) {
    times.sort_unstable();
    let n = times.len();
    println!(
        "GAMEPAD_LOOPBACK analog_hz={rate} analog_packets={} button_edges=3 \
         state_send_to_memory_p50_us={} p95_us={} p99_us={} max_us={}",
        n - 3,
        times[(n - 1) / 2].as_micros(),
        times[(n * 95).div_ceil(100) - 1].as_micros(),
        times[(n * 99).div_ceil(100) - 1].as_micros(),
        times[n - 1].as_micros(),
    );
}

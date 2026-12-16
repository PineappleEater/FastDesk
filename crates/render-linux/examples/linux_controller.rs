#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("The native controller example requires Linux.");
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    match linux::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use fastdesk_core_proto::{
        control::{ControlMessage, CoreInputEvent, LocalDecoderCaps, StreamSpec},
        session::{CoreClientSession, CoreClientStreams},
        wire::VideoCodec,
        CORE_ALPN,
    };
    use fastdesk_proto::{DisplayMode, OsKind, WorkspaceConfig};
    use fastdesk_render_api::{HeldInput, NativeStreamHandle, NativeVideoFeeder};
    use fastdesk_render_linux::{LinuxRuntime, LinuxStreamHandle};
    use iroh::{
        endpoint::presets::Minimal, Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey,
    };
    use std::{
        ffi::OsString,
        fs::File,
        io::Read,
        net::SocketAddr,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        sync::Arc,
        time::Duration,
    };
    use tokio::{
        sync::{mpsc, watch, Notify},
        time::{interval, sleep, timeout, Instant, MissedTickBehavior},
    };

    const USAGE: &str = "Usage: linux_controller --smoke\n       linux_controller <workspace.json> <paired-host-endpoint-id> <direct-ip:port> [--identity <client-key-file>]";
    const WINDOW_START: Duration = Duration::from_secs(8);
    const NETWORK_START: Duration = Duration::from_secs(12);
    const IO_TIMEOUT: Duration = Duration::from_secs(2);

    enum Command {
        Smoke,
        Connect {
            workspace: PathBuf,
            host: EndpointId,
            address: SocketAddr,
            identity: Option<PathBuf>,
        },
    }

    pub fn run() -> Result<(), String> {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        if args == ["--help"] || args == ["-h"] {
            println!("{USAGE}");
            return Ok(());
        }
        let command = if args == ["--smoke"] {
            Command::Smoke
        } else {
            let (workspace, host, address, identity) = match args.as_slice() {
                [workspace, host, address] => (workspace, host, address, None),
                [workspace, host, address, flag, identity] if flag == "--identity" => {
                    (workspace, host, address, Some(PathBuf::from(identity)))
                }
                _ => return Err(USAGE.into()),
            };
            Command::Connect {
                workspace: PathBuf::from(workspace),
                host: parse_arg(host, "Invalid paired host endpoint ID")?,
                address: parse_arg(address, "Expected a numeric direct IP address and port")?,
                identity,
            }
        };
        let (runtime, windows) = LinuxRuntime::new()?;
        let worker = tokio::runtime::Runtime::new().map_err(|_| "Could not start Core worker")?;
        let handle = windows.open("FastDesk Linux controller", OsKind::Unknown)?;
        let (finished, window_finished) = watch::channel(false);
        let task = worker.spawn(async move {
            let result = controller(command, &handle, window_finished).await;
            handle.close();
            result
        });
        let ui = runtime.run();
        finished.send_replace(true);
        let controller = worker
            .block_on(task)
            .map_err(|_| "Core worker exited unexpectedly")?;
        ui.and(controller)
    }

    fn parse_arg<T: std::str::FromStr>(
        arg: &OsString,
        error: &'static str,
    ) -> Result<T, &'static str> {
        arg.to_str().and_then(|text| text.parse().ok()).ok_or(error)
    }

    async fn controller(
        command: Command,
        handle: &LinuxStreamHandle,
        mut finished: watch::Receiver<bool>,
    ) -> Result<(), String> {
        let started = timeout(WINDOW_START, async {
            while !handle.ready() && !handle.is_closed() {
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await;
        let caps = match started {
            Ok(()) => handle.probe_local_decoder_caps(),
            Err(_) => Err("Native window and decoder probe timed out"),
        };

        if matches!(command, Command::Smoke) {
            if !handle.ready() || handle.is_closed() {
                return Err(handle.last_error().unwrap_or_else(|| {
                    "Linux smoke test did not complete the first window draw".into()
                }));
            }
            handle.set_hud_prefs(Some(true), None);
            sleep(Duration::from_millis(250)).await;
            if handle.is_closed() {
                return Err(handle
                    .last_error()
                    .unwrap_or_else(|| "Linux smoke test window closed before completion".into()));
            }
            match caps {
                Ok(caps) => println!("Linux window and HUD ready. Decoder capabilities: {caps:?}"),
                Err(reason) => println!("Linux smoke test gated: {reason}"),
            }
            return Ok(());
        }
        if handle.is_closed() {
            return Ok(());
        }
        let caps = caps?;
        let Command::Connect {
            workspace,
            host,
            address,
            identity,
        } = command
        else {
            unreachable!()
        };
        let cfg: WorkspaceConfig = serde_json::from_reader(
            File::open(workspace).map_err(|_| "Could not open workspace file")?,
        )
        .map_err(|_| "Invalid workspace configuration JSON")?;
        let stored_os = cfg
            .known_peers
            .iter()
            .find(|peer| peer.endpoint_id.parse::<EndpointId>().ok() == Some(host))
            .ok_or("Host endpoint must already be paired in the workspace file")?
            .os;
        let keys = fastdesk_p2p::crypto::workspace_keys(&cfg.passphrase, cfg.kdf_version)
            .await
            .map_err(|_| "Could not derive workspace keys")?;

        let mut endpoint = Endpoint::builder(Minimal).relay_mode(RelayMode::Disabled);
        if let Some(path) = identity {
            endpoint = endpoint.secret_key(read_identity(&path)?);
        }
        if handle.is_closed() {
            return Ok(());
        }
        let endpoint = timeout(NETWORK_START, endpoint.bind())
            .await
            .map_err(|_| "Direct client endpoint bind timed out")?
            .map_err(|_| "Could not bind direct client endpoint")?;

        let mut requested = StreamSpec {
            width: 1280,
            height: 720,
            fps: 60,
            bitrate_kbps: 8_000,
            virtual_display: false,
            privacy_screen: false,
            display_mode: DisplayMode::Physical,
            ..StreamSpec::default()
        };
        requested.clamp_to_decoder_caps(caps);
        let attach = async {
            let connection = endpoint
                .connect(EndpointAddr::new(host).with_ip_addr(address), CORE_ALPN)
                .await
                .map_err(|_| "Could not connect to the paired host's direct Core socket")?;
            CoreClientSession::attach(
                connection,
                *endpoint.id().as_bytes(),
                keys.auth_key,
                cfg.device_name,
                OsKind::Linux,
                requested,
            )
            .await
            .map_err(|_| "Core attach failed. Check workspace credentials and host allowlist.")
        };
        let result = tokio::select! {
            // The sender publishes just one terminal transition. Do not hold
            // a watch Ref across the stream branch's mutable receiver borrow.
            _ = finished.changed() => Ok(()),
            attached = timeout(NETWORK_START, attach) => match attached {
                Ok(Ok((client, streams))) => {
                    stream(handle, &client, streams, caps, stored_os, &mut finished).await
                }
                Ok(Err(error)) => Err(error.into()),
                Err(_) => Err("Direct Core connection or authentication timed out".into()),
            },
        };
        let _ = timeout(IO_TIMEOUT, endpoint.close()).await;
        result
    }

    fn read_identity(path: &Path) -> Result<SecretKey, &'static str> {
        let mut file = File::open(path).map_err(|_| "Could not open the client identity file")?;
        let metadata = file
            .metadata()
            .map_err(|_| "Could not inspect the client identity file")?;
        if !metadata.is_file() || metadata.len() != 32 || metadata.permissions().mode() & 0o077 != 0
        {
            return Err("Client identity must be a private 32-byte file (mode 0600 or stricter)");
        }
        let mut bytes = [0; 32];
        file.read_exact(&mut bytes)
            .map_err(|_| "Could not read client identity")?;
        Ok(SecretKey::from_bytes(&bytes))
    }

    async fn stream(
        handle: &LinuxStreamHandle,
        client: &CoreClientSession,
        mut streams: CoreClientStreams,
        caps: LocalDecoderCaps,
        stored_os: OsKind,
        finished: &mut watch::Receiver<bool>,
    ) -> Result<(), String> {
        let spec = &client.server_hello.negotiated;
        let mut checked = spec.clone();
        checked.clamp_to_decoder_caps(caps);
        if checked != *spec
            || (spec.chroma444 && !spec.ten_bit)
            || !(1..=32767).contains(&spec.width)
            || !(1..=32767).contains(&spec.height)
            || spec.fps == 0
            || spec.virtual_display
            || spec.privacy_screen
            || spec.display_mode != DisplayMode::Physical
        {
            let _ = timeout(IO_TIMEOUT, client.close(false)).await;
            return Err("The host did not negotiate a usable physical-display format".into());
        }
        let host = match client.server_hello.host_os {
            OsKind::Unknown => stored_os,
            os => os,
        };
        handle.set_host_os(host);
        handle.set_stream_engine("core");
        handle.set_display_mode(DisplayMode::Physical);

        let (input_tx, mut input_rx) = mpsc::channel(512);
        let overflow = Arc::new(Notify::new());
        let report_overflow = overflow.clone();
        handle.attach_core_session(
            spec.width,
            spec.height,
            spec.fps,
            spec.codec == VideoCodec::Hevc,
            spec.chroma444,
            spec.ten_bit,
            Arc::new(move |event| {
                if matches!(
                    input_tx.try_send(event),
                    Err(mpsc::error::TrySendError::Full(_))
                ) {
                    report_overflow.notify_one();
                }
            }),
        );
        handle.set_core_color_full_range(spec.color_full_range);
        let feeder = handle.core_feeder();
        let mut held = HeldInput::default();
        let mut batch = Vec::with_capacity(64);
        let mut ping = interval(Duration::from_secs(2));
        ping.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let started = Instant::now();
        let mut seq = 0;
        let ctrl_c = tokio::signal::ctrl_c();
        tokio::pin!(ctrl_c);
        let result = loop {
            tokio::select! {
                _ = finished.changed() => break Ok(()),
                _ = &mut ctrl_c => break Ok(()),
                _ = overflow.notified() => break Err("Core input queue overflowed"),
                count = input_rx.recv_many(&mut batch, 64) => {
                    if count == 0 { break Ok(()); }
                    let delivered = send_input(client, &mut held, &batch).await;
                    batch.clear();
                    if delivered.is_err() { break delivered; }
                }
                frame = streams.video_rx.recv() => {
                    let Some(frame) = frame else { break Err("Core video stream ended"); };
                    if feeder.submit_video(
                        &frame.payload, frame.meta.is_keyframe(), frame.meta.frame_id,
                        u64::from(frame.meta.capture_ts_us),
                    ) && timeout(IO_TIMEOUT, client.request_idr_throttled("linux_decoder_resync")).await.is_err() {
                        break Err("Core IDR request timed out");
                    }
                }
                Some(_) = streams.audio_rx.recv() => {
                    // The example has no Opus playback device.
                }
                Some(_) = streams.clipboard_rx.recv() => {
                    // Keep the sample client detached from the local clipboard.
                }
                control = streams.control_rx.recv() => match control {
                    Some(ControlMessage::DisplayChanged { width, height, .. }) => {
                        handle.update_video_size(width, height);
                    }
                    Some(ControlMessage::Pong { client_ts_us, .. }) => {
                        let elapsed_ms = (elapsed_micros(started).saturating_sub(client_ts_us)) / 1_000;
                        handle.update_core_rtt(elapsed_ms.min(u64::from(u32::MAX)) as u32);
                    }
                    Some(_) => {}
                    None => break Err("Core control stream ended"),
                },
                _ = ping.tick() => {
                    seq += 1;
                    let ping = ControlMessage::Ping { seq, client_ts_us: elapsed_micros(started) };
                    if client.is_connection_broken()
                        || !matches!(timeout(IO_TIMEOUT, client.send_control(ping)).await, Ok(Ok(())))
                    {
                        break Err("Core transport disconnected");
                    }
                }
            }
        };

        handle.close();
        // The window loop exits after dispatching its final input releases,
        // including when a native close races the worker's close request.
        let _ = timeout(IO_TIMEOUT, finished.wait_for(|closed| *closed)).await;
        input_rx.close();
        let mut result = result;
        if result.is_ok() {
            while let Ok(event) = input_rx.try_recv() {
                batch.push(event);
            }
            result = send_input(client, &mut held, &batch).await;
        }
        let releases = held.take_releases();
        if !releases.is_empty()
            && !matches!(
                timeout(IO_TIMEOUT, client.send_input_batch(&releases)).await,
                Ok(Ok(()))
            )
        {
            result = result.and(Err("Could not release Core input on close"));
        }
        let _ = timeout(Duration::from_millis(500), async {
            while client.unacked_input_count() != 0 && !client.is_connection_broken() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        let _ = timeout(IO_TIMEOUT, client.close(false)).await;
        result.map_err(str::to_owned)
    }

    async fn send_input(
        client: &CoreClientSession,
        held: &mut HeldInput,
        batch: &[CoreInputEvent],
    ) -> Result<(), &'static str> {
        // Retain every down event that could have been delivered on a partial write.
        for &event in batch {
            if matches!(
                event,
                CoreInputEvent::Key { down: true, .. }
                    | CoreInputEvent::MouseButton { down: true, .. }
            ) {
                held.record(event);
            }
        }
        if !matches!(
            timeout(IO_TIMEOUT, client.send_input_batch(batch)).await,
            Ok(Ok(()))
        ) {
            return Err("Could not send Core input");
        }
        for &event in batch {
            held.record(event);
        }
        Ok(())
    }

    fn elapsed_micros(started: Instant) -> u64 {
        started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64
    }
}

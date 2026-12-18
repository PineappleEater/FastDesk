use crate::mf_d3d11::{D3d11MfDecoder, MftPixelFmt};
use crate::WinStreamHandle;
use fastdesk_core_proto::control::StreamSpec;
use fastdesk_core_proto::cursor_stream::CursorTarget;
use fastdesk_core_proto::session::{CoreClientSession, CoreClientStreams};
use fastdesk_core_proto::wire::VideoCodec;
use fastdesk_p2p::crypto::workspace_keys;
use fastdesk_p2p::tunnel::{
    load_or_create_secret_key, read_windows_service_host_endpoint_id, NodeOptions, P2pNode,
    TunnelDialMode,
};
use fastdesk_proto::{normalize_relay_url, DisplayMode, KeymapMode, MouseMode, OsKind, RouteKind};
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::Duration;
use tokio::time::{timeout, Instant};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const FPS: u32 = 30;
const BITRATE_KBPS: u32 = 12_000;

#[test]
#[ignore = "live WinLab test: requires an authorized paired Windows host and an Intel Iris Xe client"]
fn verify_paired_windows_lab_stream() {
    let mode = match std::env::var("FASTDESK_WINLAB_STREAM_MODE").as_deref() {
        Ok("baseline") => ("baseline", false),
        Ok("cursor444") => ("cursor444", true),
        _ => panic!("Set FASTDESK_WINLAB_STREAM_MODE to baseline or cursor444"),
    };
    let endpoint = std::env::var("FASTDESK_WINLAB_PEER_ENDPOINT")
        .expect("Set FASTDESK_WINLAB_PEER_ENDPOINT to the authorized paired Windows endpoint");
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("start WinLab runtime");
    if let Err(reason) = rt.block_on(run(&endpoint, mode.0, mode.1)) {
        panic!("WinLab stream: {reason}");
    }
}

fn read_only_client_identity() -> Result<(PathBuf, File), &'static str> {
    let service_host = read_windows_service_host_endpoint_id();
    let path = if let Some(custom_dir) = std::env::var("FASTDESK_DATA_DIR")
        .ok()
        .filter(|dir| !dir.trim().is_empty())
    {
        PathBuf::from(custom_dir.trim()).join("p2p_identity.key")
    } else {
        let data_dir = dirs::data_local_dir().ok_or("No Windows local data directory")?;
        let file = if service_host.is_some()
            || std::env::var_os("ProgramData")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
                .join("FastDesk/p2p_identity.key")
                .exists()
        {
            "p2p_client_identity.key"
        } else {
            "p2p_identity.key"
        };
        data_dir.join("FastDesk").join(file)
    };
    // Keep the existing file open with FILE_SHARE_READ until bind completes.
    // P2pNode's load-or-create fallback cannot replace or modify its contents.
    let existing = OpenOptions::new()
        .read(true)
        .share_mode(0x1)
        .open(&path)
        .map_err(|_| "Existing FastDesk client identity is required")?;
    if existing.metadata().map(|meta| meta.len()).ok() != Some(32) {
        return Err("Existing FastDesk client identity has an invalid length");
    }
    let key =
        load_or_create_secret_key(Some(&path)).map_err(|_| "Could not read client identity")?;
    if service_host.as_deref() == Some(key.public().to_string().as_str()) {
        return Err("WinLab requires a client identity distinct from the host service");
    }
    Ok((path, existing))
}

async fn run(endpoint: &str, mode: &str, cursor444: bool) -> Result<(), &'static str> {
    let path = dirs::config_dir()
        .ok_or("No Windows config directory")?
        .join("FastDesk-WinLab/workspace.json");
    let document = std::fs::read_to_string(path).map_err(|_| "Could not read WinLab workspace")?;
    let cfg: fastdesk_proto::WorkspaceConfig =
        serde_json::from_str(document.trim_start_matches('\u{feff}'))
            .map_err(|_| "Could not parse WinLab workspace")?;
    let endpoint = endpoint.trim();
    let local_override = std::env::var_os("FASTDESK_WINLAB_PEER_ADDR").is_some();
    if !cfg.trusted_endpoint_ids.iter().any(|id| id == endpoint) {
        return Err("The WinLab peer is no longer trusted");
    }
    let peer = cfg
        .known_peers
        .iter()
        .find(|peer| {
            !endpoint.is_empty()
                && peer.os == OsKind::Windows
                && peer.endpoint_id.trim() == endpoint
        })
        .ok_or("Selected endpoint is not a paired Windows peer in WinLab")?;
    let route = cfg
        .peer_route_prefs
        .get(endpoint)
        .copied()
        .unwrap_or_default();
    let dial_mode = match route {
        RouteKind::Auto | RouteKind::LanDirect | RouteKind::P2pDirect => {
            TunnelDialMode::DirectPreferred
        }
        RouteKind::P2pRelay if !cfg.direct_only => TunnelDialMode::RelayOnly,
        _ => return Err("Selected peer route does not allow this Core probe"),
    };
    let relay_url = if cfg.direct_only {
        None
    } else {
        peer.relay_url
            .as_deref()
            .map(normalize_relay_url)
            .filter(|url| !url.is_empty())
            .or_else(|| cfg.primary_relay_url())
            .or_else(|| cfg.effective_relay_url().map(str::to_string))
    };
    let relay_invites = cfg
        .all_relay_servers()
        .into_iter()
        .filter(|entry| !entry.invite_code.trim().is_empty())
        .map(|entry| (normalize_relay_url(&entry.url), entry.invite_code))
        .collect();
    let keys = workspace_keys(&cfg.passphrase, cfg.kdf_version)
        .await
        .map_err(|_| "Could not derive the WinLab workspace keys")?;
    let (key_path, identity_file) = read_only_client_identity()?;
    let node = timeout(
        Duration::from_secs(10),
        P2pNode::bind_multi(
            NodeOptions {
                relay_url: relay_url.clone(),
                invite_code: Some(cfg.invite_code.clone()).filter(|value| !value.trim().is_empty()),
                direct_only: cfg.direct_only || local_override,
                insecure_relay_tls: false,
                key_path: Some(key_path),
                ephemeral_key: false,
            },
            Vec::new(),
            cfg.relay_selection_mode.clone(),
            relay_invites,
        ),
    )
    .await
    .map_err(|_| "Timed out opening the paired client endpoint")?
    .map_err(|_| "Could not open the paired client endpoint")?;
    drop(identity_file);

    let result = async {
        if node.endpoint_id().to_string() == endpoint {
            return Err("Selected endpoint belongs to this client");
        }
        // QUIC ports change on app restart. Refresh just this paired endpoint
        // from authenticated workspace announcements, without rewriting the profile.
        let mut direct = peer.direct_addrs.clone();
        if cfg.enable_lan_mdns && !matches!(dial_mode, TunnelDialMode::RelayOnly) {
            let beacon_keys = keys.clone();
            let announcements = tokio::task::spawn_blocking(move || {
                fastdesk_p2p::lan::scan_lan_once(&beacon_keys, Duration::from_secs(3))
            })
            .await
            .map_err(|_| "WinLab LAN discovery failed")?;
            if let Some(fresh) = announcements
                .into_iter()
                .find(|a| a.endpoint_id == endpoint)
            {
                if !fresh.direct_addrs.is_empty() {
                    direct.clear();
                }
                let before = direct.len();
                for addr in fresh.direct_addrs {
                    if !direct.contains(&addr) {
                        direct.insert(0, addr);
                    }
                }
                eprintln!("WINLAB_LAN paired=1 added={}", direct.len() - before);
            } else {
                eprintln!("WINLAB_LAN paired=0");
            }
        }
        if !cfg.direct_only
            && matches!(
                route,
                RouteKind::Auto | RouteKind::P2pDirect | RouteKind::P2pRelay
            )
            && std::env::var_os("FASTDESK_WINLAB_PEER_ADDR").is_none()
        {
            let list = fastdesk_p2p::rendezvous::fetch_workspace_peers_via(
                node.bypass_proxy_url(),
                cfg.effective_rendezvous_url(),
                &cfg.invite_code,
                &keys,
            )
            .await;
            match list {
                Ok(peers) => {
                    if let Some(fresh) = peers.into_iter().find(|a| a.endpoint_id == endpoint) {
                        let before = direct.len();
                        for addr in fresh.direct_addrs {
                            if !direct.contains(&addr) {
                                direct.insert(0, addr);
                            }
                        }
                        eprintln!("WINLAB_RV paired=1 added={}", direct.len() - before);
                    } else {
                        eprintln!("WINLAB_RV paired=0");
                    }
                }
                Err(_) => eprintln!("WINLAB_RV unavailable"),
            }
        }
        if let Ok(value) = std::env::var("FASTDESK_WINLAB_PEER_ADDR") {
            direct.clear();
            for value in value.split(',').take(6) {
                let addr = value
                    .parse::<std::net::SocketAddrV4>()
                    .map_err(|_| "Invalid WinLab LAN socket")?;
                if !addr.ip().is_private()
                    || addr.port() == 0
                    || matches!(dial_mode, TunnelDialMode::RelayOnly)
                {
                    return Err("WinLab address refresh requires a LAN route and private address");
                }
                direct.insert(0, addr.to_string());
            }
        }
        let dialed = timeout(
            Duration::from_secs(22),
            node.connect_core(endpoint, &direct, relay_url.as_deref(), dial_mode),
        )
        .await
        .map_err(|_| "Timed out connecting to the paired host")?
        .map_err(|e| {
            if e.contains("超时") {
                "paired route timeout"
            } else if e.contains("certificate") {
                "The responding endpoint did not match the paired identity"
            } else {
                "paired host connection failed"
            }
        })?;
        let (cursor_target, cursor_rx) = cursor444.then(CursorTarget::free_absolute_window).unzip();
        let spec = StreamSpec {
            width: WIDTH,
            height: HEIGHT,
            fps: FPS,
            bitrate_kbps: BITRATE_KBPS,
            codec: VideoCodec::Hevc,
            chroma444: cursor444,
            ten_bit: cursor444,
            color_full_range: true,
            virtual_display: false,
            privacy_screen: false,
            display_mode: DisplayMode::Physical,
            dpi_percent: None,
            target_display_id: None,
            secondary_display: false,
            vfr_enabled: false,
            fec_group_size: 4,
        };
        let result = match timeout(
            Duration::from_secs(12),
            CoreClientSession::attach_with_cursor(
                dialed.conn.clone(),
                *node.endpoint_id().as_bytes(),
                keys.auth_key,
                "FastDesk WinLab".into(),
                OsKind::Windows,
                spec,
                None,
                cursor_target,
            ),
        )
        .await
        {
            Ok(Ok((session, mut streams))) => {
                let window = cursor_rx.map(|rx| {
                    let window = WinStreamHandle::open(
                        "FastDesk WinLab cursor",
                        "WinLab host".into(),
                        OsKind::Windows,
                        640.0,
                        360.0,
                        std::ptr::null_mut(),
                        KeymapMode::Passthrough,
                        MouseMode::FreeAbsolute,
                        false,
                        false,
                        cursor444,
                        String::new(),
                        String::new(),
                        FPS,
                        BITRATE_KBPS,
                        None,
                    );
                    window.attach_cursor(rx);
                    window
                });
                let result =
                    receive(&session, &mut streams, window.as_ref(), mode, cursor444).await;
                if let Some(window) = window {
                    window.native.withdraw_cursor();
                }
                let _ = timeout(Duration::from_secs(2), session.close(false)).await;
                result
            }
            Ok(Err(_)) => Err("Paired host refused the Core handshake"),
            Err(_) => Err("Timed out waiting for the Core handshake"),
        };
        dialed.conn.close(0u32.into(), b"winlab_complete");
        result
    }
    .await;
    let _ = timeout(Duration::from_secs(2), node.endpoint.close()).await;
    result
}

async fn receive(
    session: &CoreClientSession,
    streams: &mut CoreClientStreams,
    window: Option<&WinStreamHandle>,
    mode: &str,
    cursor444: bool,
) -> Result<(), &'static str> {
    let hello = &session.server_hello;
    let spec = &hello.negotiated;
    let caps = &hello.capabilities;
    let cursor = caps.extensions.supports_cursor_sync;
    println!(
        "[WINLAB_HELLO] mode={mode} host_hevc={} host_444={} host_10bit={} codec={:?} chroma444={} ten_bit={} cursor_sync={} width={} height={} fps={}",
        caps.codecs.contains(&VideoCodec::Hevc),
        caps.supports_444,
        caps.supports_10bit,
        spec.codec,
        spec.chroma444,
        spec.ten_bit,
        cursor,
        spec.width,
        spec.height,
        spec.fps,
    );
    if spec.display_mode != DisplayMode::Physical || spec.virtual_display || spec.privacy_screen {
        return Err("Host did not negotiate ordinary physical capture");
    }
    if spec.codec != VideoCodec::Hevc
        || spec.chroma444 != cursor444
        || spec.ten_bit != cursor444
        || cursor != cursor444
        || (cursor444 && !(caps.supports_444 && caps.supports_10bit))
    {
        return Err("Host did not negotiate the requested video and cursor mode");
    }
    if !(64..=3840).contains(&spec.width) || !(64..=2400).contains(&spec.height) {
        return Err("Negotiated video dimensions are outside the WinLab decoder bounds");
    }
    let mut decoder = D3d11MfDecoder::new_offscreen("intel", spec.width, spec.height)
        .map_err(|_| "Could not create the offscreen Intel D3D11 decoder")?;
    let adapter = decoder.adapter_name().to_ascii_lowercase();
    if !adapter.contains("iris") || !adapter.contains("xe") {
        return Err("The selected Intel D3D11 adapter is not Iris Xe");
    }
    let (vfmt, expected_format) = if cursor444 {
        (0x0800, MftPixelFmt::Y410)
    } else {
        (0x0100, MftPixelFmt::Nv12)
    };
    decoder
        .configure(
            vfmt,
            spec.width,
            spec.height,
            spec.fps,
            spec.color_full_range,
        )
        .map_err(|_| "Could not configure the offscreen decoder")?;

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut frames = 0;
    let mut keyframes = 0;
    let mut decoded = 0;
    let mut ready_since = None;
    while Instant::now() < deadline {
        let cursor_prepared = window.is_some_and(|win| win.native.lab_cursor_prepared());
        if decoded >= 3 && (!cursor444 || cursor_prepared) {
            // Leave time for Core to write the receipt after the window signals preparation.
            let since = ready_since.get_or_insert_with(Instant::now);
            let observation = if cursor444 { 5_000 } else { 500 };
            if since.elapsed() >= Duration::from_millis(observation) {
                break;
            }
        }
        let frame = match timeout(Duration::from_millis(200), streams.video_rx.recv()).await {
            Ok(Some(frame)) => frame,
            Ok(None) => break,
            Err(_) => continue,
        };
        let is_keyframe = frame.meta.is_keyframe() && has_hevc_random_access_nal(&frame.payload);
        if keyframes == 0 && !is_keyframe {
            continue;
        }
        if frame.meta.codec != VideoCodec::Hevc
            || frame.meta.is_chroma_444() != cursor444
            || frame.meta.is_10bit() != cursor444
        {
            return Err("Received frame flags do not match the requested HEVC profile");
        }
        frames += 1;
        keyframes += usize::from(is_keyframe);
        if decoder
            .submit_annexb(&frame.payload, u64::from(frame.meta.capture_ts_us))
            .map_err(|_| "Intel D3D11 rejected a received HEVC frame")?
        {
            decoded += 1;
        }
    }
    decoded += usize::from(decoder.drain_remaining());
    let cursor_prepared = window.is_some_and(|win| win.native.lab_cursor_prepared());
    let format = decoder.pixel_fmt();
    println!(
        "[WINLAB_RESULT] mode={mode} adapter=Intel_Iris_Xe format={format:?} frames={frames} keyframes={keyframes} decoded={decoded} cursor_window_prepared={cursor_prepared}"
    );
    if keyframes == 0 || decoded < 3 || format != expected_format {
        return Err(
            "Required HEVC keyframe, decoded frame count, or D3D11 output format was missing",
        );
    }
    if cursor444 && !cursor_prepared {
        return Err("No visible cursor shape was prepared on the native window");
    }
    Ok(())
}

fn has_hevc_random_access_nal(annexb: &[u8]) -> bool {
    annexb
        .windows(4)
        .any(|bytes| bytes[..3] == [0, 0, 1] && matches!((bytes[3] >> 1) & 0x3f, 16..=21))
}

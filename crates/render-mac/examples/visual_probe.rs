#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("visual_probe requires macOS and VideoToolbox");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
fn main() {
    use fastdesk_moonlight_client::{cancel_session, launch_desktop_session_with_https};
    use fastdesk_p2p::crypto::derive_workspace_keys;
    use fastdesk_p2p::tunnel::{NodeOptions, P2pNode, TunnelBridge, TunnelDialMode};
    use fastdesk_proto::{KeymapMode, MouseMode, OsKind, WorkspaceConfig};
    use fastdesk_render_mac::{stop_moonlight_sync, MacStreamHandle, NativeStreamHandle};
    use std::ffi::c_void;
    use std::process::Command;

    extern "C" {
        fn fastdesk_mac_pump_app(seconds: f64);
        fn fastdesk_mac_get_window_id(handle: *mut c_void) -> u32;
        fn fd_ml_send_mouse_pos(x: i16, y: i16, ref_w: i16, ref_h: i16);
        fn fd_ml_send_mouse_btn(pressed: bool, button: i32);
        fn fd_ml_send_key(vk: i16, down: bool, mods: i8);
    }

    // Run as a Dock-less background Accessory agent so automated acceptance tests
    // never steal focus, spawn a Dock icon, or trigger macOS Stage Manager exit.
    std::env::set_var("FASTDESK_PROBE_ACCESSORY", "1");
    let out_png = std::env::var("FASTDESK_WINDOW_PNG").unwrap_or_else(|_| {
        std::env::temp_dir()
            .join("fastdesk_visual_probe.png")
            .to_string_lossy()
            .into_owned()
    });
    let w: u32 = std::env::var("FASTDESK_TEST_W")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3024);
    let h: u32 = std::env::var("FASTDESK_TEST_H")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1964);
    let bitrate: u32 = std::env::var("FASTDESK_TEST_BITRATE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(160_000);
    let chroma444: bool = std::env::var("FASTDESK_TEST_444")
        .map(|v| v != "0")
        .unwrap_or(true);
    let use_direct_ip = std::env::var("FASTDESK_TEST_HOST_IP").ok();

    let rt = tokio::runtime::Runtime::new().unwrap();
    let cfg_path = std::path::PathBuf::from(std::env::var("HOME").unwrap())
        .join("Library/Application Support/FastDesk/workspace.json");
    let cfg: WorkspaceConfig =
        serde_json::from_str(&std::fs::read_to_string(&cfg_path).expect("read workspace.json"))
            .expect("parse workspace.json");
    let peer = cfg.known_peers.first().expect("no known_peer").clone();
    let keys = derive_workspace_keys(&cfg.passphrase).unwrap();

    let (_node_opt, bridge_opt, launch) = if let Some(ip) = use_direct_ip {
        let l = launch_desktop_session_with_https(&ip, 37989, None, w, h, 120, bitrate, true)
            .expect("direct launch");
        (None, None, l)
    } else {
        let (node, br, l) = rt.block_on(async {
            let node = P2pNode::bind(NodeOptions {
                relay_url: Some(cfg.relay_url.clone()).filter(|s| !s.is_empty()),
                direct_only: cfg.direct_only,
                key_path: None,
                ephemeral_key: false,
                insecure_relay_tls: false,
                invite_code: Some(cfg.invite_code.clone()).filter(|s| !s.is_empty()),
            })
            .await
            .expect("bind P2pNode");
            let dial_mode = if std::env::var("FASTDESK_TEST_RELAY").ok().as_deref() == Some("1") {
                TunnelDialMode::RelayOnly
            } else {
                TunnelDialMode::DirectPreferred
            };
            let br = TunnelBridge::connect_with_mode(
                &node,
                &peer.endpoint_id,
                &peer.direct_addrs,
                peer.relay_url.as_deref().or(Some(cfg.relay_url.as_str())),
                &keys.auth_key,
                peer.media_port,
                peer.sidecar_port,
                dial_mode,
            )
            .await
            .expect("connect P2P bridge");
            let local_ip = br.local_ip.clone();
            let local_mport = br.local_tcp_port(peer.media_port);
            let local_https = br.local_tcp_port(peer.media_port.saturating_sub(5));
            let mut l = tokio::task::spawn_blocking(move || {
                launch_desktop_session_with_https(
                    &local_ip,
                    local_mport,
                    Some(local_https),
                    w,
                    h,
                    120,
                    bitrate,
                    true,
                )
            })
            .await
            .unwrap()
            .expect("launch via P2P");
            let remote_rtsp = peer.media_port.saturating_add(21);
            let local_rtsp = br.ensure_tcp_port(remote_rtsp).await.unwrap();
            let (scheme, path) = if let Some((s, rest)) = l.rtsp_session_url.split_once("://") {
                let p_idx = rest.find('/').unwrap_or(rest.len());
                (s.to_string(), rest[p_idx..].to_string())
            } else {
                ("rtsp".to_string(), "/489847083".to_string())
            };
            l.rtsp_session_url = format!("{scheme}://{}:{local_rtsp}{path}", br.local_ip);
            let (uv, uc, ua) = br.local_media_udp_ports();
            l.local_udp_video_port = uv;
            l.local_udp_control_port = uc;
            l.local_udp_audio_port = ua;
            (node, br, l)
        });
        (Some(node), Some(br), l)
    };

    eprintln!(
        "[VisualProbe] Opening REAL FastDeskStreamWindow: rtsp={} codec_mask=0x{:x} {}x{} @ 120Hz {}kbps 444={}",
        launch.rtsp_session_url, launch.codec_mask, w, h, bitrate, chroma444
    );

    // Initialize NSApplication on main thread first
    unsafe { fastdesk_mac_pump_app(0.05) };

    let handle = MacStreamHandle::open(
        "FastDesk Visual Probe",
        peer.name.clone(),
        OsKind::Windows,
        1280.0,
        820.0,
        std::ptr::null_mut(),
        KeymapMode::OfficeSmart,
        MouseMode::FreeAbsolute,
        false,
        true,
        chroma444,
        "direct".into(),
        String::new(),
        120,
        bitrate,
        Some(&launch),
    );

    unsafe { fastdesk_mac_pump_app(3.0) };

    let tel = handle.telemetry();
    eprintln!(
        "[VisualProbe] Telemetry after 3.0s: active={} codec='{}' fps={:.1} mbps={:.1} {}x{}",
        tel.active, tel.chroma, tel.measured_fps, tel.bitrate_mbps, tel.width, tel.height
    );

    // Capture REAL composited macOS window via screencapture -l <wid>
    let wid = unsafe { fastdesk_mac_get_window_id(handle.raw_ptr()) };
    eprintln!("[VisualProbe] Capturing real NSWindow wid={wid} -> {out_png}");
    let sc = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-o", "-l", &wid.to_string(), &out_png])
        .status()
        .expect("screencapture");
    eprintln!("[VisualProbe] screencapture exit={sc}");

    // Optional real click-interaction acceptance test (e.g. clicking Windows Lock Screen to trigger Winlogon!)
    if let Ok(after_png) = std::env::var("FASTDESK_WINDOW_AFTER_CLICK_PNG") {
        eprintln!("[VisualProbe] Sending real mouse move + left click at center...");
        unsafe {
            fd_ml_send_mouse_pos((w / 2) as i16, (h / 2) as i16, w as i16, h as i16);
            fastdesk_mac_pump_app(0.15);
            fd_ml_send_mouse_btn(true, 1);
            fastdesk_mac_pump_app(0.08);
            fd_ml_send_mouse_btn(false, 1);
            fastdesk_mac_pump_app(2.2);
        }
        let tel2 = handle.telemetry();
        eprintln!(
            "[VisualProbe] Telemetry AFTER CLICK (+2.2s): active={} codec='{}' fps={:.1} mbps={:.1} {}x{}",
            tel2.active, tel2.chroma, tel2.measured_fps, tel2.bitrate_mbps, tel2.width, tel2.height
        );
        let sc2 = Command::new("/usr/sbin/screencapture")
            .args(["-x", "-o", "-l", &wid.to_string(), &after_png])
            .status()
            .expect("screencapture after click");
        eprintln!("[VisualProbe] after-click screencapture exit={sc2} -> {after_png}");

        // Send Escape to cleanly return from login prompt back to lock screen if still on Winlogon
        if std::env::var("FASTDESK_SEND_ESC_AFTER").ok().as_deref() == Some("1") {
            unsafe {
                fd_ml_send_key(0x1B, true, 0);
                fastdesk_mac_pump_app(0.06);
                fd_ml_send_key(0x1B, false, 0);
                fastdesk_mac_pump_app(0.4);
            }
        }
    }

    let _ = cancel_session(&launch.ip, launch.https_port);
    stop_moonlight_sync();
    drop(handle);
    unsafe { fastdesk_mac_pump_app(0.2) };
    if let Some(br) = bridge_opt {
        rt.block_on(async { br.close().await });
    }
}

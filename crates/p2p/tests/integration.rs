use fastdesk_p2p::crypto::{decrypt_meta, derive_workspace_keys, encrypt_meta};
use fastdesk_p2p::rendezvous::{announce_self, fetch_workspace_peers};
use fastdesk_p2p::tunnel::{
    inspect_connection_path, probe_relay_urls_rtt, spawn_host_acceptor, spawn_host_acceptor_full,
    HostTunnelConfig, NodeOptions, P2pNode, TunnelBridge, TunnelDialMode,
};
use fastdesk_proto::{normalize_relay_url, DeviceAnnouncement, OsKind};
use fastdesk_relay_server::{start_fastdesk_server, RelayServerSettings};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

#[tokio::test]
async fn end_to_end_zk_rendezvous_and_iroh_tcp_udp_tunnel() {
    // 1. Boot self-hosted FastDesk blinded rendezvous + iroh relay with invite gating
    let srv = start_fastdesk_server(RelayServerSettings {
        relay_bind: "127.0.0.1:0".into(),
        rendezvous_bind: "127.0.0.1:0".into(),
        require_invite: true,
        invite_codes: vec!["INV-TEST-2026".into()],
        relay_client_max_mbps: 0,
        monthly_quota_gb: 5,
        ..Default::default()
    })
    .await
    .expect("start fastdesk server");

    let relay_url = srv.relay_url.to_string();
    let rv_url = srv.rendezvous_url.clone();

    let friend_keys = derive_workspace_keys("friend-passphrase-123").unwrap();
    let admin_wrong_keys = derive_workspace_keys("admin-own-passphrase-999").unwrap();

    // 2. Bind two iroh nodes (Friend Host & Friend Client) backed by self-hosted relay
    let host_node = P2pNode::bind(NodeOptions {
        relay_url: Some(relay_url.clone()),
        invite_code: Some("INV-TEST-2026".into()),
        direct_only: false,
        insecure_relay_tls: false,
        key_path: None,
        ephemeral_key: true,
    })
    .await
    .expect("bind host iroh node");

    let client_node = P2pNode::bind(NodeOptions {
        relay_url: Some(relay_url.clone()),
        invite_code: Some("INV-TEST-2026".into()),
        direct_only: false,
        insecure_relay_tls: false,
        key_path: None,
        ephemeral_key: true,
    })
    .await
    .expect("bind client iroh node");

    // 3. Spin up local echo TCP + UDP servers simulating Sidecar/Apollo on host
    let echo_tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let sidecar_port = echo_tcp.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = echo_tcp.accept().await {
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                if let Ok(n) = s.read(&mut buf).await {
                    let _ = s.write_all(&buf[..n]).await;
                }
            });
        }
    });

    // Pick a free base port `media_port` such that media_port + 9 is unused on localhost
    let udp_mock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let udp_port = udp_mock.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut buf = vec![0u8; 2048];
        while let Ok((n, src)) = udp_mock.recv_from(&mut buf).await {
            let mut reply = b"ACK:".to_vec();
            reply.extend_from_slice(&buf[..n]);
            let _ = udp_mock.send_to(&reply, src).await;
        }
    });
    let fake_media_port = udp_port.saturating_sub(9);

    let mut host_cfg = HostTunnelConfig::for_native_host_and_sidecar(
        friend_keys.auth_key,
        37989,
        sidecar_port,
        Some("LOCAL-SECRET-XYZ".into()),
    );
    host_cfg.allowed_udp_ports.insert(udp_port);
    let slot = std::sync::Arc::new(tokio::sync::Mutex::new(Some(host_cfg)));
    let _accept = spawn_host_acceptor(host_node.endpoint.clone(), slot);

    // 4. Friend Host announces encrypted metadata to server; verify Server Admin CANNOT decrypt it!
    let ann = DeviceAnnouncement {
        device_id: host_node.endpoint_id().to_string(),
        hostname: "Friends-Secret-PC".into(),
        os: OsKind::Windows,
        endpoint_id: host_node.endpoint_id().to_string(),
        direct_addrs: host_node.direct_addrs(),
        relay_url: Some(relay_url.clone()),
        relay_urls: vec![relay_url.clone()],
        media_port: fake_media_port,
        sidecar_port,
        codec_summary: "HEVC 10-bit 4:4:4".into(),
        ssh_user: None,
        mac_addrs: vec!["AA:BB:CC:DD:EE:FF".into()],
        media_ready: Some(true),
        media_engine: "FastDesk Native".into(),
        updated_at: 0,
    };
    announce_self(&rv_url, "INV-TEST-2026", &friend_keys, &ann, 90)
        .await
        .expect("announce failed");

    // Server room only holds ciphertext; wrong passphrase yields 0 peers!
    let admin_view = fetch_workspace_peers(&rv_url, "INV-TEST-2026", &admin_wrong_keys)
        .await
        .expect("fetch peers");
    assert!(admin_view.is_empty());

    // Ensure raw server store cannot be decrypted with wrong key
    {
        let room = srv.state.rooms.get(&friend_keys.namespace_id).unwrap();
        let stored = room.get(&ann.device_id).unwrap();
        assert!(!stored.ciphertext_b64.contains("Friends-Secret-PC"));
        assert!(decrypt_meta::<DeviceAnnouncement>(&admin_wrong_keys.meta_key, &stored.ciphertext_b64).is_err());
    }

    // Friend fetches & decrypts cleanly
    let peers = fetch_workspace_peers(&rv_url, "INV-TEST-2026", &friend_keys)
        .await
        .expect("friend fetch peers");
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].hostname, "Friends-Secret-PC");

    // 5. Unauthorized client with wrong auth_key MUST be rejected at Stream #0
    let bad_dial = TunnelBridge::connect(
        &client_node,
        &ann.endpoint_id,
        &ann.direct_addrs,
        ann.relay_url.as_deref(),
        &admin_wrong_keys.auth_key,
        fake_media_port,
        sidecar_port,
    )
    .await;
    assert!(bad_dial.is_err());

    // 6. Authorized client dials host & exchanges TCP HTTP (with sidecar token injection) + UDP bursts
    let bridge = TunnelBridge::connect(
        &client_node,
        &ann.endpoint_id,
        &ann.direct_addrs,
        ann.relay_url.as_deref(),
        &friend_keys.auth_key,
        fake_media_port,
        sidecar_port,
    )
    .await
    .expect("authorized bridge connect");

    // Verify TCP forwarding & automatic X-FastDesk-Token injection
    let local_tcp = bridge.local_tcp_port(sidecar_port);
    let mut tcp = tokio::net::TcpStream::connect(format!("{}:{local_tcp}", bridge.local_ip))
        .await
        .expect("connect bridged tcp");
    tcp.write_all(b"GET /v1/health HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let mut resp = vec![0u8; 1024];
    let n = tokio::time::timeout(std::time::Duration::from_secs(3), tcp.read(&mut resp))
        .await
        .unwrap()
        .unwrap();
    let resp_str = String::from_utf8_lossy(&resp[..n]);
    assert!(resp_str.contains("X-FastDesk-Token: LOCAL-SECRET-XYZ"));

    // Verify 25 x 1024-byte UDP datagrams roundtrip cleanly through iroh datagram tunnel
    let local_udp = bridge.local_udp_port(udp_port);
    let cli_udp = UdpSocket::bind(format!("{}:0", bridge.local_ip))
        .await
        .unwrap();
    cli_udp
        .connect(format!("{}:{local_udp}", bridge.local_ip))
        .await
        .unwrap();
    let mut ok_count = 0usize;
    let payload = vec![0xABu8; 1024];
    for seq in 0u8..25 {
        let mut msg = vec![seq];
        msg.extend_from_slice(&payload[..1000]);
        cli_udp.send(&msg).await.unwrap();
        let mut rbuf = vec![0u8; 1500];
        if let Ok(Ok(rn)) = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            cli_udp.recv(&mut rbuf),
        )
        .await
        {
            if &rbuf[..4] == b"ACK:" && rbuf[4] == seq && rn == 4 + 1001 {
                ok_count += 1;
            }
        }
    }
    assert!(ok_count >= 20, "expected >=20 UDP echoed datagrams, got {ok_count}");

    let _unused = encrypt_meta(&friend_keys.meta_key, &ann);
    drop(bridge);
    srv.shutdown().await;
}

#[tokio::test]
async fn direct_only_and_allowlist_isolation() {
    let keys = derive_workspace_keys("DIRECT-ONLY-TEST-9F4X2-8H7K3").unwrap();

    // Bind host and two clients with ZERO relay server (`direct_only = true`)
    let host = P2pNode::bind(NodeOptions {
        direct_only: true,
        ephemeral_key: true,
        ..Default::default()
    })
    .await
    .expect("bind direct-only host");

    let trusted_client = P2pNode::bind(NodeOptions {
        direct_only: true,
        ephemeral_key: true,
        ..Default::default()
    })
    .await
    .expect("bind trusted client");

    let rogue_client = P2pNode::bind(NodeOptions {
        direct_only: true,
        ephemeral_key: true,
        ..Default::default()
    })
    .await
    .expect("bind rogue client");

    let echo_tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let sidecar_port = echo_tcp.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = echo_tcp.accept().await {
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                if let Ok(n) = s.read(&mut buf).await {
                    let _ = s.write_all(&buf[..n]).await;
                }
            });
        }
    });

    let mut host_cfg = HostTunnelConfig::for_native_host_and_sidecar(
        keys.auth_key,
        37989,
        sidecar_port,
        Some("TRUSTED-SIDECAR-SECRET".into()),
    );
    let mut allow = std::collections::HashSet::new();
    allow.insert(trusted_client.endpoint_id().to_string());
    host_cfg.allowed_endpoint_ids = Some(allow);
    let slot = std::sync::Arc::new(tokio::sync::Mutex::new(Some(host_cfg)));
    let _accept = spawn_host_acceptor(host.endpoint.clone(), slot);

    let host_ep = host.endpoint_id().to_string();
    let host_addrs = host.direct_addrs();
    assert!(!host_addrs.is_empty(), "direct-only host must bind direct addresses");

    // 1. Rogue client knows the SAME passphrase, yet MUST be rejected by Ed25519 allowlist!
    let rogue_res = TunnelBridge::connect(
        &rogue_client,
        &host_ep,
        &host_addrs,
        None,
        &keys.auth_key,
        37989,
        sidecar_port,
    )
    .await;
    assert!(rogue_res.is_err(), "untrusted endpoint must be rejected despite valid HMAC");

    // 2. Trusted client connects directly without any relay and injects both auth headers
    let bridge = TunnelBridge::connect(
        &trusted_client,
        &host_ep,
        &host_addrs,
        None,
        &keys.auth_key,
        37989,
        sidecar_port,
    )
    .await
    .expect("direct-only trusted connect");

    let local_tcp = bridge.local_tcp_port(sidecar_port);
    let mut tcp = tokio::net::TcpStream::connect(format!("{}:{local_tcp}", bridge.local_ip))
        .await
        .expect("connect direct bridged tcp");
    tcp.write_all(b"GET /v1/health HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let mut resp = vec![0u8; 1024];
    let n = tokio::time::timeout(std::time::Duration::from_secs(3), tcp.read(&mut resp))
        .await
        .unwrap()
        .unwrap();
    let resp_str = String::from_utf8_lossy(&resp[..n]);
    assert!(resp_str.contains("Authorization: Bearer TRUSTED-SIDECAR-SECRET"));
    assert!(resp_str.contains("X-FastDesk-Token: TRUSTED-SIDECAR-SECRET"));
}

#[tokio::test]
async fn relay_only_mode_forces_relay_and_prewarm_switches_cleanly() {
    let srv = start_fastdesk_server(RelayServerSettings {
        relay_bind: "127.0.0.1:0".into(),
        rendezvous_bind: "127.0.0.1:0".into(),
        require_invite: false,
        ..Default::default()
    })
    .await
    .expect("start local relay");
    let relay_url = srv.relay_url.to_string();
    let keys = derive_workspace_keys("SWITCH-TEST-9G4M2-7X8K1-3P5Q9").unwrap();

    let host = P2pNode::bind(NodeOptions {
        relay_url: Some(relay_url.clone()),
        ephemeral_key: true,
        ..Default::default()
    })
    .await
    .expect("bind host");

    let client = P2pNode::bind(NodeOptions {
        relay_url: Some(relay_url.clone()),
        ephemeral_key: true,
        ..Default::default()
    })
    .await
    .expect("bind client");

    let echo_tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let sidecar_port = echo_tcp.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = echo_tcp.accept().await {
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                if let Ok(n) = s.read(&mut buf).await {
                    let _ = s.write_all(&buf[..n]).await;
                }
            });
        }
    });

    let host_cfg = HostTunnelConfig::for_native_host_and_sidecar(
        keys.auth_key,
        37989,
        sidecar_port,
        Some("SWITCH-TOK".into()),
    );
    let slot = std::sync::Arc::new(tokio::sync::Mutex::new(Some(host_cfg)));
    let _accept = spawn_host_acceptor(host.endpoint.clone(), slot);

    let host_ep = host.endpoint_id().to_string();
    let host_addrs = host.direct_addrs();

    // 1. Force RelayOnly even though both nodes are on loopback!
    let relay_bridge = TunnelBridge::connect_with_mode(
        &client,
        &host_ep,
        &host_addrs,
        Some(&relay_url),
        &keys.auth_key,
        37989,
        sidecar_port,
        TunnelDialMode::RelayOnly,
    )
    .await
    .expect("relay-only connect");
    let relay_st = relay_bridge.path_status();
    assert!(relay_st.is_relay, "RelayOnly MUST use relay path, got {:?}", relay_st);
    assert_eq!(relay_st.link_mode, "relay");

    // 2. Background prewarm DirectPreferred while relay_bridge is still alive (zero local port collision!)
    let prewarmed = TunnelBridge::prewarm_connect(
        &client,
        &host_ep,
        &host_addrs,
        Some(&relay_url),
        &keys.auth_key,
        TunnelDialMode::DirectPreferred,
    )
    .await
    .expect("prewarm direct");
    assert!(
        !prewarmed.status.is_relay,
        "DirectPreferred on localhost should reach direct IP, got {:?}",
        prewarmed.status
    );

    // 3. Drop old bridge and activate prewarmed direct bridge cleanly
    drop(relay_bridge);
    let direct_bridge = TunnelBridge::activate_prewarmed(prewarmed, 37989, sidecar_port)
        .await
        .expect("activate prewarmed direct");
    assert!(!direct_bridge.path_status().is_relay);

    drop(direct_bridge);
    srv.shutdown().await;
}

#[tokio::test]
async fn same_port_local_host_and_strict_tunnel_coexist_with_rtsp_rewrite() {
    let keys = derive_workspace_keys("COEXIST-TEST-7H9K2-4M6P8-1Q3W5").unwrap();

    // Pick a free base_port block and deliberately bind ALL its media TCP/UDP ports on 0.0.0.0
    // (simulating a local FastDesk Native host running on the SAME machine as the viewer).
    let (base_port, rtsp_tcp, video_udp, control_udp, audio_udp) = {
        let mut found = None;
        for cand in (44100u16..44900)
            .chain(24100..25000)
            .chain(32100..33000)
            .chain(18100..19000)
        {
            let Ok(rtsp) = TcpListener::bind(("0.0.0.0", cand + 21)).await else { continue };
            let Ok(v) = UdpSocket::bind(("0.0.0.0", cand + 9)).await else { continue };
            let Ok(c) = UdpSocket::bind(("0.0.0.0", cand + 10)).await else { continue };
            let Ok(a) = UdpSocket::bind(("0.0.0.0", cand + 11)).await else { continue };
            found = Some((cand, rtsp, v, c, a));
            break;
        }
        found.expect("find free test media port block")
    };
    let remote_video = base_port + 9;
    let _remote_control = base_port + 10;
    let _remote_audio = base_port + 11;
    let remote_rtsp = base_port + 21;

    // Mock RTSP SETUP responder on remote_rtsp (returns Transport: unicast;server_port=<remote_video>)
    tokio::spawn(async move {
        while let Ok((mut s, _)) = rtsp_tcp.accept().await {
            tokio::spawn(async move {
                let mut req = vec![0u8; 1024];
                let _ = s.read(&mut req).await;
                let resp = format!(
                    "RTSP/1.0 200 OK\r\nCSeq: 3\r\nSession: DEADBEEFCAFE;timeout=90\r\nTransport: unicast;server_port={remote_video}\r\n\r\n"
                );
                let _ = s.write_all(resp.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    // Mock UDP video echo on remote_video (keep control_udp & audio_udp held to test port contention!)
    tokio::spawn(async move {
        let _hold = (control_udp, audio_udp);
        let mut buf = vec![0u8; 2048];
        while let Ok((n, src)) = video_udp.recv_from(&mut buf).await {
            let mut reply = b"VID:".to_vec();
            reply.extend_from_slice(&buf[..n]);
            let _ = video_udp.send_to(&reply, src).await;
        }
    });

    let host = P2pNode::bind(NodeOptions {
        direct_only: true,
        ephemeral_key: true,
        ..Default::default()
    })
    .await
    .expect("bind host");
    let client = P2pNode::bind(NodeOptions {
        direct_only: true,
        ephemeral_key: true,
        ..Default::default()
    })
    .await
    .expect("bind client");

    let host_cfg = HostTunnelConfig::for_native_host_and_sidecar(
        keys.auth_key,
        base_port,
        27995,
        None,
    );
    let slot = std::sync::Arc::new(tokio::sync::Mutex::new(Some(host_cfg)));
    let _accept = spawn_host_acceptor(host.endpoint.clone(), slot);

    let prewarmed = TunnelBridge::prewarm_connect(
        &client,
        &host.endpoint_id().to_string(),
        &host.direct_addrs(),
        None,
        &keys.auth_key,
        TunnelDialMode::DirectPreferred,
    )
    .await
    .expect("prewarm coexist");

    // Strict activation MUST succeed even though 0.0.0.0:(base+9,+10,+11,+21) are ALL already bound!
    let bridge = TunnelBridge::activate_prewarmed_strict(prewarmed, base_port, 27995)
        .await
        .expect("strict activate must not collide with local host ports");

    let local_rtsp = bridge.ensure_tcp_port(remote_rtsp).await.expect("ensure rtsp port");
    assert_ne!(local_rtsp, remote_rtsp, "RTSP proxy should use ephemeral port");

    // 1. Send RTSP SETUP through the bridge and verify server_port= is rewritten to local ephemeral UDP
    let mut tcp = tokio::net::TcpStream::connect(format!("{}:{local_rtsp}", bridge.local_ip))
        .await
        .expect("connect bridged rtsp");
    tcp.write_all(b"SETUP streamid=video/0/0 RTSP/1.0\r\nCSeq: 3\r\n\r\n")
        .await
        .unwrap();
    let mut resp_bytes = Vec::new();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        tcp.read_to_end(&mut resp_bytes),
    )
    .await
    .expect("rtsp resp timeout")
    .expect("rtsp resp read");
    let resp_str = String::from_utf8(resp_bytes).unwrap();
    let expected_local_video = bridge.local_udp_port(remote_video);
    assert_ne!(expected_local_video, remote_video);
    assert!(
        resp_str.contains(&format!("server_port={expected_local_video}")),
        "expected rewritten server_port={expected_local_video}, got: {resp_str}"
    );

    // 2. Send a UDP packet to the rewritten server_port and verify it reaches remote_video & echoes back!
    let cli_udp = UdpSocket::bind(format!("{}:0", bridge.local_ip))
        .await
        .unwrap();
    cli_udp
        .connect(format!("{}:{expected_local_video}", bridge.local_ip))
        .await
        .unwrap();
    cli_udp.send(b"HELLO-FRAME").await.unwrap();
    let mut rbuf = vec![0u8; 256];
    let n = tokio::time::timeout(std::time::Duration::from_secs(2), cli_udp.recv(&mut rbuf))
        .await
        .expect("udp echo timeout")
        .expect("udp echo recv");
    assert_eq!(&rbuf[..n], b"VID:HELLO-FRAME");

    bridge.close().await;
}

#[tokio::test]
#[ignore]
async fn verify_live_paired_peer_p2p_and_relay() {
    let ws_path = dirs::config_dir()
        .unwrap()
        .join("FastDesk")
        .join("workspace.json");
    let raw = std::fs::read_to_string(&ws_path).expect("read local workspace.json");
    let cfg: fastdesk_proto::WorkspaceConfig =
        serde_json::from_str(&raw).expect("parse workspace.json");
    let peer = cfg
        .known_peers
        .first()
        .expect("at least one known_peer in workspace.json");
    let keys = derive_workspace_keys(&cfg.passphrase).expect("derive workspace keys");

    let bypass = fastdesk_transport::net_bypass::inspect_network_bypass();
    println!(
        "[NET BYPASS] vpn_active={} vpn_ifaces={:?} primary_nic={:?}",
        bypass.vpn_active, bypass.vpn_ifaces, bypass.primary_nic
    );

    let eff_relay = if cfg.relay_url.trim().is_empty() {
        peer.relay_url.clone()
    } else {
        Some(cfg.relay_url.trim().to_string())
    };
    let node = P2pNode::bind(NodeOptions {
        relay_url: eff_relay.clone(),
        invite_code: if cfg.invite_code.trim().is_empty() {
            None
        } else {
            Some(cfg.invite_code.trim().to_string())
        },
        ephemeral_key: true,
        ..Default::default()
    })
    .await
    .expect("bind local node");
    println!(
        "[LOCAL NODE] bound_physical_nic={:?} bound_physical_ip={:?} relay={:?} direct_addrs={:?}",
        node.bound_physical_nic,
        node.bound_physical_ip,
        node.relay_url,
        node.direct_addrs()
    );

    let pw_direct = TunnelBridge::prewarm_connect(
        &node,
        &peer.endpoint_id,
        &peer.direct_addrs,
        eff_relay.as_deref(),
        &keys.auth_key,
        TunnelDialMode::DirectPreferred,
    )
    .await
    .expect("live DirectPreferred connect to paired peer");
    println!(
        "[LIVE P2P DirectPreferred initial] peer={} link_mode={} is_relay={} rtt_ms={:?} remote={:?}",
        peer.name,
        pw_direct.status.link_mode,
        pw_direct.status.is_relay,
        pw_direct.status.rtt_ms,
        pw_direct.status.remote_addr
    );
    let br = TunnelBridge::activate_prewarmed_strict(pw_direct, peer.media_port, peer.sidecar_port)
        .await
        .expect("activate live strict bridge (must coexist with local :37989 host)");
    let local_sp = br.local_tcp_port(peer.sidecar_port);
    let local_mp = br.local_tcp_port(peer.media_port);
    let local_rtsp = br.ensure_tcp_port(peer.media_port + 21).await.expect("ensure rtsp");
    println!(
        "[LIVE BRIDGE PORTS] local_ip={} sidecar={} media={} rtsp={} udp_video={} udp_ctrl={} udp_audio={}",
        br.local_ip,
        local_sp,
        local_mp,
        local_rtsp,
        br.local_udp_port(peer.media_port + 9),
        br.local_udp_port(peer.media_port + 10),
        br.local_udp_port(peer.media_port + 11),
    );
    if let Ok(mut s) = tokio::net::TcpStream::connect(format!("{}:{local_mp}", br.local_ip)).await {
        let _ = s.write_all(b"GET /serverinfo HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await;
        let mut buf = Vec::new();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(3), s.read_to_end(&mut buf)).await;
        let text = String::from_utf8_lossy(&buf);
        println!("[LIVE /serverinfo] {}", text.lines().last().unwrap_or(""));
        assert!(text.contains("status_code=\"200\""), "expected 200 /serverinfo, got: {text}");
    } else {
        panic!("failed to connect to bridged media port {local_mp}");
    }
    if let Ok(mut s) = tokio::net::TcpStream::connect(format!("{}:{local_rtsp}", br.local_ip)).await {
        let _ = s.write_all(b"SETUP streamid=video/0/0 RTSP/1.0\r\nCSeq: 3\r\n\r\n").await;
        let mut buf = Vec::new();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(3), s.read_to_end(&mut buf)).await;
        let text = String::from_utf8_lossy(&buf);
        let expected_v = br.local_udp_port(peer.media_port + 9);
        println!("[LIVE RTSP SETUP] {}", text.replace("\r\n", " | "));
        assert!(
            text.contains(&format!("server_port={expected_v}")),
            "expected rewritten server_port={expected_v}, got: {text}"
        );
    } else {
        panic!("failed to connect to bridged rtsp port {local_rtsp}");
    }
    for i in 1..=5 {
        let t0 = std::time::Instant::now();
        if let Ok(mut s) = tokio::net::TcpStream::connect(format!("{}:{local_sp}", br.local_ip)).await {
            let _ = s.write_all(b"GET /v1/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await;
            let mut buf = vec![0u8; 512];
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), s.read(&mut buf)).await;
            let dt = t0.elapsed().as_secs_f64() * 1000.0;
            let st = br.path_status();
            println!(
                "  [P2P ping #{i}] app_rtt={dt:.2}ms path_rtt={:?}ms link={} remote={:?}",
                st.rtt_ms, st.link_mode, st.remote_addr
            );
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    br.close().await;

    let pw_relay = TunnelBridge::prewarm_connect(
        &node,
        &peer.endpoint_id,
        &[],
        eff_relay.as_deref(),
        &keys.auth_key,
        TunnelDialMode::RelayOnly,
    )
    .await
    .expect("live RelayOnly connect to paired peer");
    println!(
        "[LIVE P2P RelayOnly] peer={} link_mode={} is_relay={} rtt_ms={:?} remote={:?}",
        peer.name,
        pw_relay.status.link_mode,
        pw_relay.status.is_relay,
        pw_relay.status.rtt_ms,
        pw_relay.status.remote_addr
    );
    assert!(pw_relay.status.is_relay, "RelayOnly must flow over relay");
    pw_relay.close();
}

#[tokio::test]
#[ignore]
async fn verify_live_zero_tailscale_direct_p2p() {
    struct TempKeyGuard(std::path::PathBuf);
    impl Drop for TempKeyGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    let ws_path = dirs::config_dir()
        .unwrap()
        .join("FastDesk")
        .join("workspace.json");
    let raw = std::fs::read_to_string(&ws_path).expect("read local workspace.json");
    let cfg: fastdesk_proto::WorkspaceConfig =
        serde_json::from_str(&raw).expect("parse workspace.json");
    let keys = derive_workspace_keys(&cfg.passphrase).expect("derive workspace keys");

    let bypass = fastdesk_transport::net_bypass::inspect_network_bypass();
    println!(
        "[NET BYPASS] vpn_active={} vpn_ifaces={:?} primary_nic={:?}",
        bypass.vpn_active, bypass.vpn_ifaces, bypass.primary_nic
    );

    let key_guard = TempKeyGuard(
        std::env::temp_dir().join(format!("fastdesk-live-test-{}.key", std::process::id())),
    );
    let eff_relay = if cfg.relay_url.trim().is_empty() {
        cfg.known_peers.first().and_then(|p| p.relay_url.clone())
    } else {
        Some(cfg.relay_url.trim().to_string())
    };
    let invite_code = if cfg.invite_code.trim().is_empty() {
        None
    } else {
        Some(cfg.invite_code.trim().to_string())
    };

    let node = P2pNode::bind(NodeOptions {
        relay_url: eff_relay.clone(),
        invite_code: invite_code.clone(),
        key_path: Some(key_guard.0.clone()),
        ephemeral_key: false,
        ..Default::default()
    })
    .await
    .expect("bind live test P2pNode");

    // Allow background initial PortMap catch-up (450ms) to finish if needed
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;

    let diag = node.route_diagnostics();
    println!(
        "[LOCAL NODE] endpoint={} nat_type={} portmap={:?} mapped={:?} stun={:?} phys_udp={:?} predicted={:?} ipv6={:?} direct_addrs={:?}",
        node.endpoint_id(),
        diag.nat_type,
        diag.portmap_protocol,
        diag.mapped_addr,
        diag.stun_addr,
        diag.phys_udp_addr,
        diag.predicted_addrs,
        diag.ipv6_addrs,
        node.direct_addrs(),
    );

    let rv_peers = if !cfg.rendezvous_url.trim().is_empty() {
        fastdesk_p2p::rendezvous::fetch_workspace_peers_via(
            node.bypass_proxy_url(),
            &cfg.rendezvous_url,
            &cfg.invite_code,
            &keys,
        )
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };

    let local_eid = node.endpoint_id().to_string();
    let target_from_rv = rv_peers
        .iter()
        .find(|p| p.endpoint_id != local_eid && p.hostname.contains("LAPTOP-0TDEH0M7"))
        .or_else(|| rv_peers.iter().find(|p| p.endpoint_id != local_eid))
        .cloned();

    let (peer_name, peer_eid, peer_addrs, peer_relay) = if let Some(p) = target_from_rv {
        (p.hostname, p.endpoint_id, p.direct_addrs, p.relay_url)
    } else {
        let kp = cfg
            .known_peers
            .iter()
            .find(|p| p.name.contains("LAPTOP-0TDEH0M7"))
            .or_else(|| cfg.known_peers.first())
            .expect("at least one remote peer in rendezvous or known_peers");
        (
            kp.name.clone(),
            kp.endpoint_id.clone(),
            kp.direct_addrs.clone(),
            kp.relay_url.clone(),
        )
    };

    let target_relay = peer_relay.or(eff_relay.clone());
    println!(
        "[TARGET PEER] name={} direct_addrs={:?}",
        peer_name, peer_addrs
    );

    let mut dialed = node
        .connect_core(
            &peer_eid,
            &peer_addrs,
            target_relay.as_deref(),
            TunnelDialMode::DirectPreferred,
        )
        .await
        .expect("connect_core DirectPreferred to target peer");

    println!(
        "[CORE INITIAL] link_mode={} is_relay={} rtt_ms={:?} remote={:?}",
        dialed.status.link_mode,
        dialed.status.is_relay,
        dialed.status.rtt_ms,
        dialed.status.remote_addr
    );

    if dialed.status.is_relay {
        for tick in 0..10 {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let st = fastdesk_p2p::tunnel::inspect_connection_path(&dialed.conn);
            if !st.is_relay {
                println!(
                    "[CORE UPGRADED tick={}] link_mode={} rtt_ms={:?} remote={:?}",
                    tick, st.link_mode, st.rtt_ms, st.remote_addr
                );
                dialed.status = st;
                break;
            }
        }
    }

    if dialed.status.is_relay {
        println!("[CORE] still on relay; triggering attempt_birthday_punch...");
        if let Some(won) = node
            .attempt_birthday_punch(
                &peer_eid,
                &peer_addrs,
                target_relay.as_deref(),
                &keys.auth_key,
            )
            .await
        {
            println!("[BIRTHDAY PUNCH] won custom_addr={:?}", won);
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            dialed.status = fastdesk_p2p::tunnel::inspect_connection_path(&dialed.conn);
        }
    }

    println!(
        "[CORE FINAL] link_mode={} is_relay={} rtt_ms={:?} remote={:?}",
        dialed.status.link_mode,
        dialed.status.is_relay,
        dialed.status.rtt_ms,
        dialed.status.remote_addr
    );
    dialed.conn.close(0u32.into(), b"live_test_done");

    let pw = TunnelBridge::prewarm_connect(
        &node,
        &peer_eid,
        &peer_addrs,
        target_relay.as_deref(),
        &keys.auth_key,
        TunnelDialMode::DirectPreferred,
    )
    .await
    .expect("TunnelBridge::prewarm_connect DirectPreferred");
    println!(
        "[BRIDGE PREWARM] link_mode={} is_relay={} rtt_ms={:?} remote={:?}",
        pw.status.link_mode, pw.status.is_relay, pw.status.rtt_ms, pw.status.remote_addr
    );
    let bridge_direct = !pw.status.is_relay;
    let core_direct = !dialed.status.is_relay;
    pw.close();

    assert!(
        core_direct || bridge_direct,
        "Expected Zero-Tailscale Direct P2P (is_relay=false), but both Core and Bridge stayed on Relay"
    );
}

#[tokio::test]
#[ignore]
async fn verify_live_hk_public_relay_and_rendezvous() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, UdpSocket};

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let pass = format!("LIVE-HK-DEFAULT-{nonce:x}");
    let keys = derive_workspace_keys(&pass).expect("derive keys");
    let wrong_keys = derive_workspace_keys("WRONG-LIVE-HK-PASSPHRASE-000").expect("wrong keys");

    let tcp_mock = TcpListener::bind("127.0.0.1:0").await.expect("bind tcp mock");
    let sidecar_port = tcp_mock.local_addr().unwrap().port();
    let _tcp_task = tokio::spawn(async move {
        while let Ok((mut sock, _)) = tcp_mock.accept().await {
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let body = String::from_utf8_lossy(&buf[..n]).to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let udp_mock = UdpSocket::bind("127.0.0.1:0").await.expect("bind udp mock");
    let udp_port = udp_mock.local_addr().unwrap().port();
    let _udp_task = tokio::spawn(async move {
        let mut buf = vec![0u8; 2048];
        while let Ok((n, src)) = udp_mock.recv_from(&mut buf).await {
            let mut reply = b"ACK:".to_vec();
            reply.extend_from_slice(&buf[..n]);
            let _ = udp_mock.send_to(&reply, src).await;
        }
    });
    let fake_media_port = udp_port.saturating_sub(9);

    let relay_url = fastdesk_proto::DEFAULT_PUBLIC_RELAY_URL.to_string();
    let rv_url = fastdesk_proto::DEFAULT_PUBLIC_RENDEZVOUS_URL.to_string();

    let host = P2pNode::bind(NodeOptions {
        relay_url: Some(relay_url.clone()),
        direct_only: false,
        ephemeral_key: true,
        ..Default::default()
    })
    .await
    .expect("bind host against HK public relay");

    let client = P2pNode::bind(NodeOptions {
        relay_url: Some(relay_url.clone()),
        direct_only: false,
        ephemeral_key: true,
        ..Default::default()
    })
    .await
    .expect("bind client against HK public relay");

    // Allow iroh home relay TLS/WebSocket connection to settle on both endpoints.
    tokio::time::sleep(std::time::Duration::from_millis(800)).await;

    let mut host_cfg = HostTunnelConfig::for_native_host_and_sidecar(
        keys.auth_key,
        fake_media_port,
        sidecar_port,
        Some("HK-LIVE-TOK".into()),
    );
    host_cfg.allowed_udp_ports.insert(udp_port);
    let slot = std::sync::Arc::new(tokio::sync::Mutex::new(Some(host_cfg)));
    let _accept = spawn_host_acceptor(host.endpoint.clone(), slot);

    let ann = DeviceAnnouncement {
        device_id: host.endpoint_id().to_string(),
        hostname: format!("HK-E2E-Host-{nonce:x}"),
        os: OsKind::MacOS,
        endpoint_id: host.endpoint_id().to_string(),
        direct_addrs: vec![],
        relay_url: Some(relay_url.clone()),
        relay_urls: vec![relay_url.clone()],
        media_port: fake_media_port,
        sidecar_port,
        codec_summary: "HEVC".into(),
        ssh_user: None,
        mac_addrs: vec![],
        media_ready: Some(true),
        media_engine: "FastDesk Native".into(),
        updated_at: 0,
    };
    let t_rv = std::time::Instant::now();
    announce_self(&rv_url, "", &keys, &ann, 30)
        .await
        .expect("announce to HK public rendezvous");

    let wrong_peers = fetch_workspace_peers(&rv_url, "", &wrong_keys)
        .await
        .expect("wrong key fetch");
    assert!(wrong_peers.is_empty(), "wrong workspace key must yield 0 peers");

    let peers = fetch_workspace_peers(&rv_url, "", &keys)
        .await
        .expect("fetch from HK public rendezvous");
    let rv_ms = t_rv.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(peers.len(), 1, "expected 1 decrypted peer from HK rendezvous");
    assert_eq!(peers[0].endpoint_id, ann.endpoint_id);
    println!(
        "[LIVE HK RV] url={} peers={} rtt={rv_ms:.1}ms",
        rv_url,
        peers.len()
    );

    let t_conn = std::time::Instant::now();
    let bridge = TunnelBridge::connect_with_mode(
        &client,
        &ann.endpoint_id,
        &[],
        Some(&relay_url),
        &keys.auth_key,
        fake_media_port,
        sidecar_port,
        TunnelDialMode::RelayOnly,
    )
    .await
    .expect("live HK RelayOnly TunnelBridge connect");
    let conn_ms = t_conn.elapsed().as_secs_f64() * 1000.0;
    let st = bridge.path_status();
    println!(
        "[LIVE HK RELAY] url={} link_mode={} is_relay={} rtt_ms={:?} remote={:?} connect_ms={conn_ms:.1}ms",
        relay_url, st.link_mode, st.is_relay, st.rtt_ms, st.remote_addr
    );
    assert!(st.is_relay, "RelayOnly live test must traverse HK relay");

    let t_tcp = std::time::Instant::now();
    let local_tcp = bridge.local_tcp_port(sidecar_port);
    let mut tcp = tokio::net::TcpStream::connect(format!("{}:{local_tcp}", bridge.local_ip))
        .await
        .expect("connect bridged tcp");
    tcp.write_all(b"GET /v1/health HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let mut resp = vec![0u8; 1024];
    let n = tokio::time::timeout(std::time::Duration::from_secs(5), tcp.read(&mut resp))
        .await
        .expect("tcp read timeout")
        .expect("tcp read ok");
    let tcp_ms = t_tcp.elapsed().as_secs_f64() * 1000.0;
    let resp_str = String::from_utf8_lossy(&resp[..n]);
    assert!(
        resp_str.contains("X-FastDesk-Token: HK-LIVE-TOK"),
        "expected injected sidecar token in TCP echo over HK relay, got {resp_str}"
    );
    println!("[LIVE HK TCP ECHO] rtt={tcp_ms:.1}ms bytes={n}");

    let local_udp = bridge.local_udp_port(udp_port);
    let cli_udp = UdpSocket::bind(format!("{}:0", bridge.local_ip))
        .await
        .unwrap();
    cli_udp
        .connect(format!("{}:{local_udp}", bridge.local_ip))
        .await
        .unwrap();
    let mut ok_count = 0usize;
    let payload = vec![0xCDu8; 1000];
    let t_udp = std::time::Instant::now();
    for seq in 0u8..12 {
        let mut msg = vec![seq];
        msg.extend_from_slice(&payload);
        cli_udp.send(&msg).await.unwrap();
        let mut rbuf = vec![0u8; 1500];
        if let Ok(Ok(rn)) = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            cli_udp.recv(&mut rbuf),
        )
        .await
        {
            if &rbuf[..4] == b"ACK:" && rbuf[4] == seq && rn == 4 + 1001 {
                ok_count += 1;
            }
        }
    }
    let udp_ms = t_udp.elapsed().as_secs_f64() * 1000.0;
    println!("[LIVE HK UDP ECHO] ok={ok_count}/12 total_ms={udp_ms:.1}ms");
    assert!(
        ok_count >= 10,
        "expected >=10/12 echoed UDP datagrams through live HK relay, got {ok_count}"
    );

    bridge.close().await;
}

#[tokio::test]
async fn multi_relay_auto_select_and_manual_relay_switching() {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex as StdMutex};

    let srv_a = start_fastdesk_server(RelayServerSettings {
        relay_bind: "127.0.0.1:0".into(),
        rendezvous_bind: "127.0.0.1:0".into(),
        require_invite: true,
        invite_codes: vec!["INV-RELAY-A".into()],
        relay_client_max_mbps: 0,
        monthly_quota_gb: 5,
        ..Default::default()
    })
    .await
    .expect("start relay A");

    let srv_b = start_fastdesk_server(RelayServerSettings {
        relay_bind: "127.0.0.1:0".into(),
        rendezvous_bind: "127.0.0.1:0".into(),
        require_invite: true,
        invite_codes: vec!["INV-RELAY-B".into()],
        relay_client_max_mbps: 0,
        monthly_quota_gb: 5,
        ..Default::default()
    })
    .await
    .expect("start relay B");

    let url_a = normalize_relay_url(srv_a.relay_url.as_str());
    let url_b = normalize_relay_url(srv_b.relay_url.as_str());
    let mut invites = HashMap::new();
    invites.insert(url_a.clone(), "INV-RELAY-A".to_string());
    invites.insert(url_b.clone(), "INV-RELAY-B".to_string());

    let probed = probe_relay_urls_rtt(&[url_a.clone(), url_b.clone()], None).await;
    assert!(probed.get(&url_a).copied().flatten().is_some(), "relay A should be reachable");
    assert!(probed.get(&url_b).copied().flatten().is_some(), "relay B should be reachable");

    let host_node = P2pNode::bind_multi(
        NodeOptions {
            relay_url: Some(url_a.clone()),
            invite_code: Some("INV-RELAY-A".into()),
            direct_only: false,
            insecure_relay_tls: true,
            key_path: None,
            ephemeral_key: true,
        },
        vec![url_a.clone(), url_b.clone()],
        "manual".into(),
        invites.clone(),
    )
    .await
    .expect("bind multi-relay host");

    let standby_b = host_node
        .bind_standby_relay_endpoint(&url_b, Some("INV-RELAY-B"))
        .await
        .expect("bind standby relay B endpoint");
    assert_eq!(
        standby_b.id(),
        host_node.endpoint_id(),
        "standby relay endpoint must share identical EndpointId"
    );

    let keys = derive_workspace_keys("multi-relay-test-2026").unwrap();
    let echo_tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let sidecar_port = echo_tcp.local_addr().unwrap().port();
    let _echo_task = tokio::spawn(async move {
        while let Ok((mut s, _)) = echo_tcp.accept().await {
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                if let Ok(n) = s.read(&mut buf).await {
                    let body = String::from_utf8_lossy(&buf[..n]).to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = s.write_all(resp.as_bytes()).await;
                }
            });
        }
    });

    let host_cfg = HostTunnelConfig::for_native_host_and_sidecar(
        keys.auth_key,
        37989,
        sidecar_port,
        Some("MULTI-TOK".into()),
    );
    let slot = Arc::new(tokio::sync::Mutex::new(Some(host_cfg)));
    let active_conns = Arc::new(StdMutex::new(Vec::new()));
    let core_disp = Arc::new(StdMutex::new(None));
    let punch_ctx = Arc::new(StdMutex::new(None));
    let _acc_a = spawn_host_acceptor_full(
        host_node.endpoint.clone(),
        Arc::clone(&slot),
        Arc::clone(&active_conns),
        Arc::clone(&core_disp),
        Arc::clone(&punch_ctx),
    );
    let _acc_b = spawn_host_acceptor_full(
        standby_b.clone(),
        Arc::clone(&slot),
        Arc::clone(&active_conns),
        Arc::clone(&core_disp),
        Arc::clone(&punch_ctx),
    );

    let client_node = P2pNode::bind_multi(
        NodeOptions {
            relay_url: Some(url_a.clone()),
            invite_code: Some("INV-RELAY-A".into()),
            direct_only: false,
            insecure_relay_tls: true,
            key_path: None,
            ephemeral_key: true,
        },
        vec![url_a.clone(), url_b.clone()],
        "auto".into(),
        invites,
    )
    .await
    .expect("bind multi-relay client");

    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let host_ep_str = host_node.endpoint_id().to_string();

    // 1. Explicitly dial via Relay A and inspect active relay URL
    let pw_a = TunnelBridge::prewarm_connect(
        &client_node,
        &host_ep_str,
        &[],
        Some(&url_a),
        &keys.auth_key,
        TunnelDialMode::RelayOnly,
    )
    .await
    .expect("relay A prewarm");
    let st_a = inspect_connection_path(&pw_a.conn);
    assert!(st_a.is_relay);
    assert_eq!(
        st_a.remote_addr.as_deref().map(normalize_relay_url).as_deref(),
        Some(url_a.as_str())
    );
    let br_a = TunnelBridge::activate_prewarmed(pw_a, 37989, sidecar_port)
        .await
        .expect("start bridge A");
    let port_a = br_a.local_tcp_port(sidecar_port);
    let mut s_a = tokio::net::TcpStream::connect(format!("{}:{port_a}", br_a.local_ip))
        .await
        .expect("tcp relay A");
    s_a.write_all(b"GET /relay-a HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let mut r_a = [0u8; 1024];
    let n_a = tokio::time::timeout(std::time::Duration::from_secs(5), s_a.read(&mut r_a))
        .await
        .expect("relay A read timeout")
        .expect("relay A read ok");
    let body_a = String::from_utf8_lossy(&r_a[..n_a]);
    assert!(body_a.contains("GET /relay-a") && body_a.contains("X-FastDesk-Token: MULTI-TOK"), "unexpected relay A resp: {body_a}");
    br_a.close().await;

    // 2. Explicitly switch / dial via Standby Relay B (different invite code!) and inspect active relay URL
    let pw_b = TunnelBridge::prewarm_connect(
        &client_node,
        &host_ep_str,
        &[],
        Some(&url_b),
        &keys.auth_key,
        TunnelDialMode::RelayOnly,
    )
    .await
    .expect("relay B prewarm via standby endpoint");
    let st_b = inspect_connection_path(&pw_b.conn);
    assert!(st_b.is_relay);
    assert_eq!(
        st_b.remote_addr.as_deref().map(normalize_relay_url).as_deref(),
        Some(url_b.as_str())
    );
    let br_b = TunnelBridge::activate_prewarmed(pw_b, 37989, sidecar_port)
        .await
        .expect("start bridge B");
    let port_b = br_b.local_tcp_port(sidecar_port);
    let mut s_b = tokio::net::TcpStream::connect(format!("{}:{port_b}", br_b.local_ip))
        .await
        .expect("tcp relay B");
    s_b.write_all(b"GET /relay-b HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let mut r_b = [0u8; 1024];
    let n_b = tokio::time::timeout(std::time::Duration::from_secs(5), s_b.read(&mut r_b))
        .await
        .expect("relay B read timeout")
        .expect("relay B read ok");
    let body_b = String::from_utf8_lossy(&r_b[..n_b]);
    assert!(body_b.contains("GET /relay-b") && body_b.contains("X-FastDesk-Token: MULTI-TOK"), "unexpected relay B resp: {body_b}");
    br_b.close().await;
    standby_b.close().await;
}

/// Both computers register with the relay over UDP, so their connection does not depend on TCP.
#[tokio::test]
async fn a_relayed_connection_uses_udp_where_it_can() {
    for udp in [true, false] {
        let server = start_fastdesk_server(RelayServerSettings {
            relay_bind: "127.0.0.1:0".into(),
            rendezvous_bind: "127.0.0.1:0".into(),
            require_invite: true,
            invite_codes: vec!["INV-UDP".into()],
            udp_relay_bind: (!udp).then(String::new),
            ..Default::default()
        })
        .await
        .expect("start relay");
        let url = normalize_relay_url(server.relay_url.as_str());
        let options = || NodeOptions {
            relay_url: Some(url.clone()),
            invite_code: Some("INV-UDP".into()),
            direct_only: false,
            insecure_relay_tls: true,
            key_path: None,
            ephemeral_key: true,
        };
        let host = P2pNode::bind(options()).await.expect("bind host");
        let client = P2pNode::bind(options()).await.expect("bind client");
        let acceptor = host.endpoint.clone();
        // The first packets may take either way.
        let settled = move |conn: iroh::endpoint::Connection| async move {
            for _ in 0..100 {
                if inspect_connection_path(&conn).over_tcp == !udp {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            inspect_connection_path(&conn)
        };
        let accepted = tokio::spawn(async move {
            let conn = acceptor.accept().await.expect("incoming").await.expect("accepted");
            conn.send_datagram(vec![7; 1000].into()).expect("datagram");
            (settled(conn.clone()).await, conn)
        });
        let dialed = client
            .connect_core(&host.endpoint_id().to_string(), &[], Some(&url), TunnelDialMode::RelayOnly)
            .await
            .expect("connect");
        assert_eq!(dialed.conn.read_datagram().await.expect("datagram").len(), 1000);
        let (at_host, _open) = accepted.await.unwrap();
        for path in [settled(dialed.conn.clone()).await, at_host] {
            assert_eq!((path.is_relay, path.over_tcp, path.link_mode.as_str()), (true, !udp, "relay"));
            assert_eq!(path.remote_addr.as_deref(), Some(url.as_str()));
        }
        drop(dialed);
        server.shutdown().await;
    }
}

use fastdesk_p2p::crypto::{decrypt_meta, derive_workspace_keys, encrypt_meta};
use fastdesk_p2p::rendezvous::{announce_self, fetch_workspace_peers};
use fastdesk_p2p::tunnel::{
    spawn_host_acceptor, HostTunnelConfig, NodeOptions, P2pNode, TunnelBridge, TunnelDialMode,
};
use fastdesk_proto::{DeviceAnnouncement, OsKind};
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

    let mut host_cfg = HostTunnelConfig::for_apollo_and_sidecar(
        friend_keys.auth_key,
        27989,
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
        media_port: fake_media_port,
        sidecar_port,
        codec_summary: "HEVC 10-bit 4:4:4".into(),
        ssh_user: None,
        media_ready: Some(true),
        media_engine: "Apollo".into(),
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

    let mut host_cfg = HostTunnelConfig::for_apollo_and_sidecar(
        keys.auth_key,
        47989,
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
        47989,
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
        47989,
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

    let host_cfg = HostTunnelConfig::for_apollo_and_sidecar(
        keys.auth_key,
        27989,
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
        27989,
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
    let direct_bridge = TunnelBridge::activate_prewarmed(prewarmed, 27989, sidecar_port)
        .await
        .expect("activate prewarmed direct");
    assert!(!direct_bridge.path_status().is_relay);

    drop(direct_bridge);
    srv.shutdown().await;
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

    let node = P2pNode::bind(NodeOptions {
        ephemeral_key: false,
        ..Default::default()
    })
    .await
    .expect("bind local node");
    println!(
        "[LOCAL NODE] bound_physical_nic={:?} bound_physical_ip={:?} direct_addrs={:?}",
        node.bound_physical_nic,
        node.bound_physical_ip,
        node.direct_addrs()
    );

    let pw_direct = TunnelBridge::prewarm_connect(
        &node,
        &peer.endpoint_id,
        &peer.direct_addrs,
        peer.relay_url.as_deref(),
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
    let br = TunnelBridge::activate_prewarmed(pw_direct, peer.media_port, peer.sidecar_port)
        .await
        .expect("activate live direct bridge");
    let local_sp = br.local_tcp_port(peer.sidecar_port);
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
        peer.relay_url.as_deref(),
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

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use fastdesk_relay_server::{
    start_fastdesk_server, InviteRelayAccess, RelayServerSettings, ServerState,
};
use iroh_base::{EndpointId, RelayUrl, SecretKey};
use iroh_dns::dns::DnsResolver;
use iroh_relay::{
    client::{Client, ClientBuilder, ConnectError},
    protos::{
        handshake,
        relay::{ClientToRelayMsg, Datagrams, RelayToClientMsg},
    },
    server::{
        Access, AccessControl, ClientRequest, ConnectionId, RelayConfig, Server, ServerConfig,
    },
    tls::{default_provider, CaTlsConfig},
};
use n0_future::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::mpsc,
    time::timeout,
};

const ALPHA: &str = "LOOPBACK-ALPHA";
const BETA: &str = "LOOPBACK-BETA";
const WAIT: Duration = Duration::from_secs(10);

fn settings() -> RelayServerSettings {
    RelayServerSettings {
        relay_bind: "127.0.0.1:0".into(),
        rendezvous_bind: "127.0.0.1:0".into(),
        quic_bind: String::new(),
        require_invite: true,
        invite_codes: vec![ALPHA.into(), BETA.into()],
        ..Default::default()
    }
}

async fn connect(
    relay_url: &RelayUrl,
    key: &SecretKey,
    invite: Option<&str>,
) -> Result<Client, ConnectError> {
    // The relay client prepares its TLS configuration even for a loopback ws URL.
    let tls = CaTlsConfig::embedded()
        .client_config(default_provider())
        .expect("configure relay test client crypto provider");
    let mut builder = ClientBuilder::new(relay_url.clone(), key.clone(), DnsResolver::new())
        .tls_client_config(tls);
    if let Some(invite) = invite {
        builder = builder.auth_token(invite);
    }
    timeout(WAIT, builder.connect())
        .await
        .expect("relay handshake timed out")
}

async fn next_message(client: &mut Client) -> RelayToClientMsg {
    client
        .next()
        .await
        .expect("relay connection ended prematurely")
        .expect("relay message failed")
}

async fn check_relay_ready(client: &mut Client) {
    timeout(WAIT, async {
        let nonce = [1; 8];
        client.send(ClientToRelayMsg::Ping(nonce)).await.unwrap();
        loop {
            if let RelayToClientMsg::Pong(received) = next_message(client).await {
                assert_eq!(received, nonce);
                break;
            }
        }
    })
    .await
    .expect("relay client did not finish registration");
}

async fn check_forwarding(
    sender: &mut Client,
    sender_id: EndpointId,
    receiver: &mut Client,
    receiver_id: EndpointId,
    payload: &[u8],
) {
    timeout(WAIT, async {
        sender
            .send(ClientToRelayMsg::Datagrams {
                dst_endpoint_id: receiver_id,
                datagrams: Datagrams::from(payload.to_vec()),
            })
            .await
            .unwrap();
        loop {
            if let RelayToClientMsg::Datagrams {
                remote_endpoint_id,
                datagrams,
            } = next_message(receiver).await
            {
                assert_eq!(remote_endpoint_id, sender_id);
                assert_eq!(datagrams.contents.as_ref(), payload);
                break;
            }
        }
    })
    .await
    .expect("relay did not forward the datagram");
}

#[tokio::test]
async fn authenticated_relay_payload_and_rendezvous_use_separate_paths() {
    let server = start_fastdesk_server(settings()).await.unwrap();
    let alpha_key = SecretKey::generate();
    let beta_key = SecretKey::generate();

    for invite in [None, Some("UNKNOWN-LOOPBACK-INVITE")] {
        let error = connect(&server.relay_url, &alpha_key, invite)
            .await
            .expect_err("relay admitted a client without a valid invite");
        assert!(
            matches!(
                error,
                ConnectError::Handshake {
                    source: handshake::Error::ServerDeniedAuth { .. },
                    ..
                }
            ),
            "expected relay admission denial, got {error:?}"
        );
    }

    let mut alpha = connect(&server.relay_url, &alpha_key, Some(ALPHA))
        .await
        .unwrap();
    let mut beta = connect(&server.relay_url, &beta_key, Some(BETA))
        .await
        .unwrap();
    check_relay_ready(&mut alpha).await;
    check_relay_ready(&mut beta).await;

    let metrics = &server.relay_server.as_ref().unwrap().metrics().server;
    let relay_payload = || (metrics.bytes_recv.get(), metrics.bytes_sent.get());
    let baseline = relay_payload();
    let alpha_payload = [0xA7; 193];
    let beta_payload = [0xB3; 311];
    check_forwarding(
        &mut alpha,
        alpha_key.public(),
        &mut beta,
        beta_key.public(),
        &alpha_payload,
    )
    .await;
    let alpha_bytes = alpha_payload.len() as u64;
    assert_eq!(
        relay_payload(),
        (baseline.0 + alpha_bytes, baseline.1 + alpha_bytes)
    );
    check_forwarding(
        &mut beta,
        beta_key.public(),
        &mut alpha,
        alpha_key.public(),
        &beta_payload,
    )
    .await;
    // The iroh counters track relay payload in each direction across the whole server.
    let transferred = alpha_bytes + beta_payload.len() as u64;
    let after_relay = (baseline.0 + transferred, baseline.1 + transferred);
    assert_eq!(relay_payload(), after_relay);

    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(WAIT)
        .build()
        .unwrap();
    let room_url = format!("{}/v1/rooms/abcd", server.rendezvous_url);
    http.post(format!("{room_url}/announce"))
        .header("X-Invite-Code", ALPHA)
        .json(&json!({ "device_id": "1234", "ciphertext_b64": "ZmFrZQ==" }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let reply: Value = http
        .get(format!("{room_url}/peers"))
        .header("X-Invite-Code", ALPHA)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(reply["peers"][0]["device_id"], "1234");
    assert_eq!(relay_payload(), after_relay);

    server.shutdown().await;
}

#[derive(Debug, PartialEq, Eq)]
enum ConnectionEvent {
    Admitted(EndpointId, ConnectionId, Option<String>),
    Disconnected(EndpointId, ConnectionId),
}

#[derive(Debug)]
struct ObservedInviteAccess {
    access: InviteRelayAccess,
    events: mpsc::UnboundedSender<ConnectionEvent>,
}

impl AccessControl for ObservedInviteAccess {
    async fn on_connect(&self, request: &ClientRequest) -> Access {
        let decision = self.access.on_connect(request).await;
        if matches!(&decision, Access::Allow) {
            let _ = self.events.send(ConnectionEvent::Admitted(
                request.endpoint_id(),
                request.connection_id(),
                request.auth_token(),
            ));
        }
        decision
    }

    fn on_disconnect(&self, endpoint_id: EndpointId, connection_id: ConnectionId) {
        self.access.on_disconnect(endpoint_id, connection_id);
        let _ = self
            .events
            .send(ConnectionEvent::Disconnected(endpoint_id, connection_id));
    }
}

async fn next_event(events: &mut mpsc::UnboundedReceiver<ConnectionEvent>) -> ConnectionEvent {
    timeout(WAIT, events.recv())
        .await
        .expect("relay lifecycle event timed out")
        .expect("relay lifecycle observer closed")
}

#[tokio::test]
async fn connections_using_the_same_endpoint_keep_distinct_invite_attribution() {
    let (event_sender, mut events) = mpsc::unbounded_channel();
    let mut relay = RelayConfig::new(([127, 0, 0, 1], 0));
    relay.access = Arc::new(ObservedInviteAccess {
        access: InviteRelayAccess {
            state: ServerState::new(settings()),
        },
        events: event_sender,
    });
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    let server = Server::spawn(config).await.unwrap();
    let relay_url = format!("http://{}", server.http_addr().unwrap())
        .parse()
        .unwrap();

    let key = SecretKey::generate();
    let endpoint_id = key.public();
    let mut alpha = connect(&relay_url, &key, Some(ALPHA)).await.unwrap();
    check_relay_ready(&mut alpha).await;
    let ConnectionEvent::Admitted(alpha_endpoint, alpha_id, alpha_invite) =
        next_event(&mut events).await
    else {
        panic!("expected first connection admission");
    };
    assert_eq!(alpha_endpoint, endpoint_id);
    assert_eq!(alpha_invite.as_deref(), Some(ALPHA));

    let mut beta = connect(&relay_url, &key, Some(BETA)).await.unwrap();
    check_relay_ready(&mut beta).await;
    let ConnectionEvent::Admitted(beta_endpoint, beta_id, beta_invite) =
        next_event(&mut events).await
    else {
        panic!("expected second connection admission");
    };
    assert_eq!(beta_endpoint, endpoint_id);
    assert_eq!(beta_invite.as_deref(), Some(BETA));
    assert_ne!(alpha_id, beta_id);

    let clients = server.relay_service().unwrap().clients();
    assert!(clients.disconnect(endpoint_id, Some(alpha_id)));
    assert_eq!(
        next_event(&mut events).await,
        ConnectionEvent::Disconnected(endpoint_id, alpha_id)
    );
    check_relay_ready(&mut beta).await;
    assert!(clients.disconnect(endpoint_id, Some(beta_id)));
    assert_eq!(
        next_event(&mut events).await,
        ConnectionEvent::Disconnected(endpoint_id, beta_id)
    );

    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn payload_meter_tracks_invites_across_reconnect_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("usage.json");
    let mut cfg = settings();
    cfg.usage_ledger_path = Some(file.clone());
    // Also exercise the independently supervised QAD listener.
    cfg.quic_bind = "127.0.0.1:0".into();
    let server = start_fastdesk_server(cfg.clone()).await.unwrap();
    assert!(server.quic_addr.is_some());
    let a = SecretKey::generate();
    let b = SecretKey::generate();
    for token in [None, Some("unknown")] {
        assert!(connect(&server.relay_url, &a, token).await.is_err());
    }
    let mut sender = connect(&server.relay_url, &a, Some(ALPHA)).await.unwrap();
    let mut other = connect(&server.relay_url, &b, Some(BETA)).await.unwrap();
    check_relay_ready(&mut sender).await;
    check_relay_ready(&mut other).await;

    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(WAIT)
        .build()
        .unwrap();
    let room = format!("{}/v1/rooms/abcd", server.rendezvous_url);
    http.post(format!("{room}/announce"))
        .header("X-Invite-Code", ALPHA)
        .json(&json!({"device_id": "1234", "ciphertext_b64": "ZmFrZQ=="}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    http.get(format!("{room}/peers"))
        .header("X-Invite-Code", ALPHA)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    // Direct payload takes no relay socket. Probe/control traffic and the
    // room operations above must not mint any relay usage either.
    let left = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let right = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    left.send_to(&[1; 519], right.local_addr().unwrap())
        .await
        .unwrap();
    assert_eq!(
        timeout(WAIT, right.recv(&mut [0; 1024]))
            .await
            .unwrap()
            .unwrap(),
        519
    );
    assert_eq!(server.state.used_bytes_for(ALPHA), 0);
    assert_eq!(server.state.used_bytes_for(BETA), 0);

    check_forwarding(&mut sender, a.public(), &mut other, b.public(), &[7; 193]).await;
    check_forwarding(&mut other, b.public(), &mut sender, a.public(), &[8; 311]).await;
    assert_eq!(server.state.used_bytes_for(ALPHA), 193);
    assert_eq!(server.state.used_bytes_for(BETA), 311);

    // The sender spent ingress even when the recipient was offline.
    sender
        .send(ClientToRelayMsg::Datagrams {
            dst_endpoint_id: SecretKey::generate().public(),
            datagrams: Datagrams::from(vec![0x23; 17]),
        })
        .await
        .unwrap();
    check_relay_ready(&mut sender).await;
    let quota: Value = http
        .get(format!("{}/v1/quota", server.rendezvous_url))
        .header("X-Invite-Code", ALPHA)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(quota["used_bytes"], 210);

    // Same endpoint, different invite, overlapping old and new connections.
    let mut replacement = connect(&server.relay_url, &a, Some(BETA)).await.unwrap();
    check_relay_ready(&mut replacement).await;
    check_forwarding(
        &mut replacement,
        a.public(),
        &mut other,
        b.public(),
        &[0x11; 83],
    )
    .await;
    assert_eq!(server.state.used_bytes_for(ALPHA), 210);
    // Leave the last 83 bytes unread by /quota and both sockets open at shutdown.
    timeout(WAIT, server.shutdown()).await.unwrap();
    let raw = std::fs::read_to_string(&file).unwrap();
    assert!(!raw.contains(ALPHA) && !raw.contains(BETA));
    let next = start_fastdesk_server(cfg).await.unwrap();
    assert_eq!(next.state.used_bytes_for(ALPHA), 210);
    assert_eq!(next.state.used_bytes_for(BETA), 394);
    next.shutdown().await;
}

#[tokio::test]
async fn exhausted_invite_stops_sending_and_cannot_reconnect() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cap.json");
    let mut cfg = settings();
    cfg.monthly_quota_gb = 1;
    cfg.usage_ledger_path = Some(path.clone());
    let initial = start_fastdesk_server(cfg.clone()).await.unwrap();
    initial.shutdown().await;
    let mut ledger: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let limit = 1u64 << 30;
    ledger["ingress_bytes"][blake3::hash(ALPHA.as_bytes()).to_hex().as_str()] = json!(limit - 193);
    std::fs::write(&path, serde_json::to_vec(&ledger).unwrap()).unwrap();
    let server = start_fastdesk_server(cfg.clone()).await.unwrap();
    let a = SecretKey::generate();
    let b = SecretKey::generate();
    let mut sender = connect(&server.relay_url, &a, Some(ALPHA)).await.unwrap();
    let mut peer = connect(&server.relay_url, &b, Some(BETA)).await.unwrap();
    check_relay_ready(&mut sender).await;
    check_relay_ready(&mut peer).await;
    check_forwarding(&mut sender, a.public(), &mut peer, b.public(), &[0x97; 193]).await;
    assert_eq!(server.state.used_bytes_for(ALPHA), limit);
    assert!(!server.state.is_invite_allowed(Some(ALPHA)));
    assert!(connect(&server.relay_url, &a, Some(ALPHA)).await.is_err());
    let _ = sender
        .send(ClientToRelayMsg::Datagrams {
            dst_endpoint_id: b.public(),
            datagrams: Datagrams::from(vec![1; 11]),
        })
        .await;
    timeout(WAIT, async {
        while let Some(Ok(_)) = sender.next().await {}
    })
    .await
    .expect("over-quota sender remains connected");
    check_relay_ready(&mut peer).await;
    assert_eq!(server.state.used_bytes_for(ALPHA), limit);

    // /v1/invite/verify must still report current usage alongside HTTP 403 when exhausted.
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(WAIT)
        .build()
        .unwrap();
    let verify_header = http
        .post(format!("{}/v1/invite/verify", server.rendezvous_url))
        .header("X-Invite-Code", ALPHA)
        .send()
        .await
        .unwrap();
    assert_eq!(verify_header.status(), reqwest::StatusCode::FORBIDDEN);
    let body_header: Value = verify_header.json().await.unwrap();
    assert_eq!(body_header["valid"], false);
    assert_eq!(body_header["quota_limit_gb"], 1);
    assert_eq!(body_header["limit_bytes"], limit);
    assert_eq!(body_header["used_bytes"], limit);

    let verify_json = http
        .post(format!("{}/v1/invite/verify", server.rendezvous_url))
        .json(&json!({ "invite_code": ALPHA }))
        .send()
        .await
        .unwrap();
    assert_eq!(verify_json.status(), reqwest::StatusCode::FORBIDDEN);
    let body_json: Value = verify_json.json().await.unwrap();
    assert_eq!(body_json["valid"], false);
    assert_eq!(body_json["used_bytes"], limit);
    assert_eq!(body_json["limit_bytes"], limit);

    let verify_beta = http
        .post(format!("{}/v1/invite/verify", server.rendezvous_url))
        .header("X-Invite-Code", BETA)
        .send()
        .await
        .unwrap();
    assert_eq!(verify_beta.status(), reqwest::StatusCode::OK);
    let body_beta: Value = verify_beta.json().await.unwrap();
    assert_eq!(body_beta["valid"], true);
    assert_eq!(body_beta["used_bytes"], 0);

    server.shutdown().await;
    let next = start_fastdesk_server(cfg).await.unwrap();
    assert!(!next.state.is_invite_allowed(Some(ALPHA)));
    assert!(next.state.is_invite_allowed(Some(BETA)));
    next.shutdown().await;
}

#[tokio::test]
async fn metering_requires_invites_and_a_reachable_url_and_preserves_http_probes() {
    let dir = tempfile::tempdir().unwrap();
    let ledger_path = dir.path().join("usage.json");
    let lock_path = ledger_path.with_added_extension("lock");
    let mut cfg = settings();
    cfg.usage_ledger_path = Some(ledger_path.clone());

    // Invalid configs must fail BEFORE creating a ledger or `.lock` file.
    let mut anonymous = cfg.clone();
    anonymous.invite_codes.clear();
    assert!(start_fastdesk_server(anonymous).await.is_err());
    assert!(!ledger_path.exists() && !lock_path.exists());

    let mut wildcard = cfg.clone();
    wildcard.public_relay_url = Some("http://0.0.0.0:3340/".into());
    assert!(start_fastdesk_server(wildcard).await.is_err());
    assert!(!ledger_path.exists() && !lock_path.exists());

    let mut zero_conns = cfg.clone();
    zero_conns.max_conns_per_invite = 0;
    assert!(start_fastdesk_server(zero_conns).await.is_err());
    assert!(!ledger_path.exists() && !lock_path.exists());

    let dir_target = dir.path().join("existing-dir");
    std::fs::create_dir(&dir_target).unwrap();
    let mut dir_cfg = cfg.clone();
    dir_cfg.usage_ledger_path = Some(dir_target.clone());
    assert!(start_fastdesk_server(dir_cfg).await.is_err());
    assert!(!dir_target.with_added_extension("lock").exists());

    // Both trailing-slash and no-trailing-slash path prefixes must expose `/{prefix}/generate_204`.
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(WAIT)
        .build()
        .unwrap();
    for public_url in [
        "https://relay.example.org/desk/",
        "https://relay.example.org/desk",
    ] {
        let mut prefix_cfg = cfg.clone();
        prefix_cfg.public_relay_url = Some(public_url.into());
        let server = start_fastdesk_server(prefix_cfg).await.unwrap();
        let base = format!("http://{}", server.relay_addr);
        for probe_prefix in ["", "/desk"] {
            if public_url.ends_with('/') || probe_prefix.is_empty() {
                let url = format!(
                    "{base}{probe_prefix}/{}",
                    iroh_relay::http::RELAY_PROBE_RELATIVE_PATH
                );
                let response = http.get(url).send().await.unwrap();
                assert!(response.status().is_success());
                assert_eq!(response.headers()["access-control-allow-origin"], "*");
            }
            let reply = http
                .get(format!("{base}{probe_prefix}/generate_204"))
                .header("x-iroh-challenge", "ping.1")
                .send()
                .await
                .unwrap();
            assert_eq!(
                reply.status(),
                204,
                "expected 204 for {public_url} -> {probe_prefix}/generate_204"
            );
            assert_eq!(reply.headers()["x-iroh-response"], "response ping.1");
        }
        assert_eq!(server.state.used_bytes_for(ALPHA), 0);
        timeout(WAIT, server.shutdown()).await.unwrap();
    }
}

#[tokio::test]
async fn metered_relay_enforces_client_max_mbps_rate_limit() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = settings();
    cfg.usage_ledger_path = Some(dir.path().join("rate.json"));
    // 1 Mbps = 125,000 bytes/sec, initial burst = 12,500 bytes, 100ms refill intervals.
    cfg.relay_client_max_mbps = 1;
    let server = start_fastdesk_server(cfg).await.unwrap();

    let a = SecretKey::generate();
    let b = SecretKey::generate();
    let mut sender = connect(&server.relay_url, &a, Some(ALPHA)).await.unwrap();
    let mut receiver = connect(&server.relay_url, &b, Some(BETA)).await.unwrap();
    check_relay_ready(&mut sender).await;
    check_relay_ready(&mut receiver).await;

    let chunk = vec![0x5Au8; 10_000];
    let started = Instant::now();
    for _ in 0..8 {
        check_forwarding(&mut sender, a.public(), &mut receiver, b.public(), &chunk).await;
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(350),
        "expected 1 Mbps cap to throttle 80 KB transfer, elapsed={elapsed:?}"
    );
    assert_eq!(server.state.used_bytes_for(ALPHA), 80_000);
    timeout(WAIT, server.shutdown()).await.unwrap();
}

#[tokio::test]
async fn metered_relay_enforces_max_conns_per_invite_with_http_429() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = settings();
    cfg.usage_ledger_path = Some(dir.path().join("conns.json"));
    cfg.max_conns_per_invite = 2;
    let server = start_fastdesk_server(cfg).await.unwrap();

    let k1 = SecretKey::generate();
    let k2 = SecretKey::generate();
    let k3 = SecretKey::generate();
    let kb = SecretKey::generate();
    let mut c1 = connect(&server.relay_url, &k1, Some(ALPHA)).await.unwrap();
    let mut c2 = connect(&server.relay_url, &k2, Some(ALPHA)).await.unwrap();
    check_relay_ready(&mut c1).await;
    check_relay_ready(&mut c2).await;

    // A 3rd WebSocket upgrade request for ALPHA must be rejected with HTTP 429 before upgrading.
    let mut raw = TcpStream::connect(server.relay_addr).await.unwrap();
    let req = format!(
        "GET /{} HTTP/1.1\r\n\
         Host: {}\r\n\
         Connection: Upgrade\r\n\
         Upgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Protocol: {}\r\n\
         Authorization: Bearer {}\r\n\r\n",
        iroh_relay::http::RELAY_RELATIVE_PATH,
        server.relay_addr,
        iroh_relay::http::ProtocolVersion::V3.to_str(),
        ALPHA,
    );
    raw.write_all(req.as_bytes()).await.unwrap();
    let mut resp_buf = [0u8; 256];
    let n = timeout(WAIT, raw.read(&mut resp_buf))
        .await
        .unwrap()
        .unwrap();
    let status_line = std::str::from_utf8(&resp_buf[..n]).unwrap();
    assert!(
        status_line.starts_with("HTTP/1.1 429"),
        "expected HTTP 429 Too Many Requests, got: {status_line:?}"
    );
    drop(raw);

    // iroh client connection also fails cleanly while ALPHA is at capacity.
    assert!(connect(&server.relay_url, &k3, Some(ALPHA)).await.is_err());

    // Another invite code has an independent connection allowance.
    let mut beta_conn = connect(&server.relay_url, &kb, Some(BETA)).await.unwrap();
    check_relay_ready(&mut beta_conn).await;

    // Closing one ALPHA connection releases its slot so a new connection succeeds.
    drop(c1);
    let mut c3 = None;
    for _ in 0..40 {
        if let Ok(client) = connect(&server.relay_url, &k3, Some(ALPHA)).await {
            c3 = Some(client);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut c3 = c3.expect("new ALPHA connection should succeed after a previous one closes");
    check_relay_ready(&mut c3).await;
    check_forwarding(
        &mut c3,
        k3.public(),
        &mut beta_conn,
        kb.public(),
        &[0x42; 64],
    )
    .await;
    assert_eq!(server.state.used_bytes_for(ALPHA), 64);

    timeout(WAIT, server.shutdown()).await.unwrap();
}

#[tokio::test]
async fn slow_unauthenticated_http_connection_does_not_stall_shutdown_or_drop_final_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let ledger_path = dir.path().join("slow-shutdown.json");
    let mut cfg = settings();
    cfg.usage_ledger_path = Some(ledger_path.clone());
    let server = start_fastdesk_server(cfg.clone()).await.unwrap();

    let a = SecretKey::generate();
    let b = SecretKey::generate();
    let mut sender = connect(&server.relay_url, &a, Some(ALPHA)).await.unwrap();
    let mut peer = connect(&server.relay_url, &b, Some(BETA)).await.unwrap();
    check_relay_ready(&mut sender).await;
    check_relay_ready(&mut peer).await;
    check_forwarding(&mut sender, a.public(), &mut peer, b.public(), &[0x33; 257]).await;

    // Hold three stalled/unauthenticated sockets open across shutdown:
    // 1. Silent TCP connection that never sends bytes.
    let _silent = TcpStream::connect(server.relay_addr).await.unwrap();
    // 2. Partial HTTP request that never sends the terminating CRLFCRLF.
    let mut partial = TcpStream::connect(server.relay_addr).await.unwrap();
    partial
        .write_all(b"GET /relay HTTP/1.1\r\nHost: localhost\r\n")
        .await
        .unwrap();
    // 3. Complete WebSocket upgrade request that never sends the iroh relay handshake.
    let mut stalled_ws = TcpStream::connect(server.relay_addr).await.unwrap();
    let upgrade_req = format!(
        "GET /{} HTTP/1.1\r\n\
         Host: {}\r\n\
         Connection: Upgrade\r\n\
         Upgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Protocol: {}\r\n\r\n",
        iroh_relay::http::RELAY_RELATIVE_PATH,
        server.relay_addr,
        iroh_relay::http::ProtocolVersion::V3.to_str(),
    );
    stalled_ws.write_all(upgrade_req.as_bytes()).await.unwrap();
    // Let the server accept the raw sockets before initiating shutdown.
    tokio::time::sleep(Duration::from_millis(50)).await;

    // Shutdown must complete well before the 30s HTTP handshake timeout and persist the ledger.
    let started = Instant::now();
    timeout(Duration::from_secs(6), server.try_shutdown())
        .await
        .expect("shutdown stalled on slow unauthenticated HTTP connection")
        .expect("final usage checkpoint must succeed");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "shutdown took too long: {:?}",
        started.elapsed()
    );

    // Keep the slow sockets alive past try_shutdown to prove shutdown did not wait for client close.
    drop(partial);
    drop(stalled_ws);

    let saved: Value = serde_json::from_slice(&std::fs::read(&ledger_path).unwrap()).unwrap();
    let alpha_hash = blake3::hash(ALPHA.as_bytes()).to_hex().to_string();
    assert_eq!(saved["ingress_bytes"][&alpha_hash], 257);

    let restarted = start_fastdesk_server(cfg).await.unwrap();
    assert_eq!(restarted.state.used_bytes_for(ALPHA), 257);
    restarted.shutdown().await;
}

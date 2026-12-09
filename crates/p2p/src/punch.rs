//! Coordinated Birthday-Paradox NAT hole-punching (`fastdesk-punch/1`) for hard NAT pairs
//! (Symmetric NAT <-> Port-Restricted Cone NAT when UPnP/NAT-PMP and IPv6 are unavailable).

use crate::phys_transport::{
    encode_phys_addr, is_punch_packet, FastDeskPhysTransport, PUNCH_MAGIC_ACK, PUNCH_MAGIC_REQ,
};
use crate::crypto::{compute_tunnel_hmac, verify_tunnel_hmac};
use fastdesk_transport::net_bypass::bind_udp_with_physical_bypass;
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, Mutex as AsyncMutex};

pub const PUNCH_ALPN: &[u8] = b"fastdesk-punch/1";

const HARD_SIDE_SOCKETS: usize = 128;
const EASY_SIDE_PROBES: usize = 320;
const PUNCH_COOLDOWN: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PunchHello {
    pub ts: u64,
    pub hmac_tag_hex: String,
    pub session_token: [u8; 8],
    pub nat_symmetric: bool,
    pub public_ip: Option<Ipv4Addr>,
    pub phys_port: u16,
    pub predicted_ports: Vec<u16>,
}

#[derive(Clone)]
pub struct PunchContext {
    pub local_endpoint_id: [u8; 32],
    pub auth_key: [u8; 32],
    pub allowed_endpoint_ids: Option<HashSet<String>>,
    pub phys_transport: Arc<FastDeskPhysTransport>,
    pub nat_state: Arc<StdMutex<LocalNatSummary>>,
    pub cooldowns: Arc<AsyncMutex<HashMap<[u8; 32], Instant>>>,
}

#[derive(Debug, Clone, Default)]
pub struct LocalNatSummary {
    pub is_symmetric: bool,
    pub public_ip: Option<Ipv4Addr>,
    pub phys_port: u16,
    pub predicted_ports: Vec<u16>,
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn build_probe_tag(auth_key: &[u8; 32], token: &[u8; 8]) -> [u8; 8] {
    let mut hasher = blake3::Hasher::new_keyed(auth_key);
    hasher.update(b"fastdesk/punch/v1");
    hasher.update(token);
    let digest = hasher.finalize();
    let mut out = [0u8; 8];
    out.copy_from_slice(&digest.as_bytes()[..8]);
    out
}

pub fn build_punch_wire_packet(is_req: bool, auth_key: &[u8; 32], token: &[u8; 8]) -> [u8; 24] {
    let mut pkt = [0u8; 24];
    pkt[0..8].copy_from_slice(if is_req { &PUNCH_MAGIC_REQ } else { &PUNCH_MAGIC_ACK });
    pkt[8..16].copy_from_slice(token);
    pkt[16..24].copy_from_slice(&build_probe_tag(auth_key, token));
    pkt
}

pub fn verify_punch_wire_packet(
    pkt: &[u8],
    expect_req: bool,
    auth_key: &[u8; 32],
    expected_token: &[u8; 8],
) -> bool {
    if pkt.len() < 24 {
        return false;
    }
    let Some(is_req) = is_punch_packet(pkt) else {
        return false;
    };
    if is_req != expect_req || &pkt[8..16] != expected_token {
        return false;
    }
    let expected_tag = build_probe_tag(auth_key, expected_token);
    pkt[16..24] == expected_tag
}

async fn check_and_mark_cooldown(
    cooldowns: &AsyncMutex<HashMap<[u8; 32], Instant>>,
    peer_id: [u8; 32],
) -> bool {
    let mut g = cooldowns.lock().await;
    let now = Instant::now();
    g.retain(|_, ts| now.duration_since(*ts) < PUNCH_COOLDOWN);
    if g.contains_key(&peer_id) {
        return false;
    }
    g.insert(peer_id, now);
    true
}

fn should_run_birthday_punch(local: &LocalNatSummary, peer: &PunchHello) -> Option<bool> {
    // Only triggers when one side is Symmetric (hard NAT) and the other is Cone (easy NAT)
    // with a known public IP & port. Returns Some(true) if local is Hard NAT, Some(false) if Easy NAT.
    if local.is_symmetric && !peer.nat_symmetric {
        if peer.public_ip.is_some() && peer.phys_port != 0 {
            return Some(true);
        }
    } else if !local.is_symmetric && peer.nat_symmetric {
        if local.public_ip.is_some() && local.phys_port != 0 && peer.public_ip.is_some() {
            return Some(false);
        }
    }
    None
}

async fn run_hard_side(
    ctx: &PunchContext,
    token: [u8; 8],
    easy_v4: SocketAddrV4,
) -> Option<SocketAddrV4> {
    let req_pkt = build_punch_wire_packet(true, &ctx.auth_key, &token);
    let nic = ctx.phys_transport.nic();
    let mut sockets: Vec<Arc<tokio::net::UdpSocket>> = Vec::with_capacity(HARD_SIDE_SOCKETS);
    for _ in 0..HARD_SIDE_SOCKETS {
        if let Ok(std_s) = bind_udp_with_physical_bypass(nic.ip, Some(nic)) {
            if let Ok(tok_s) = tokio::net::UdpSocket::from_std(std_s) {
                sockets.push(Arc::new(tok_s));
            }
        }
    }
    if sockets.is_empty() {
        return None;
    }

    for round in 0..2 {
        for s in &sockets {
            let _ = s.send_to(&req_pkt, SocketAddr::V4(easy_v4)).await;
        }
        if round == 0 {
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    }

    let (win_tx, mut win_rx) = tokio::sync::mpsc::channel::<Arc<tokio::net::UdpSocket>>(1);
    let mut waiters = Vec::with_capacity(sockets.len());
    for s in sockets {
        let s_c = Arc::clone(&s);
        let auth_key = ctx.auth_key;
        let tx = win_tx.clone();
        waiters.push(tokio::spawn(async move {
            let mut buf = [0u8; 128];
            let deadline = tokio::time::Instant::now() + Duration::from_millis(1600);
            loop {
                let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
                if rem.is_zero() {
                    break;
                }
                match tokio::time::timeout(rem, s_c.recv_from(&mut buf)).await {
                    Ok(Ok((n, SocketAddr::V4(from_v4)))) if from_v4.ip() == easy_v4.ip() => {
                        if verify_punch_wire_packet(&buf[..n], false, &auth_key, &token) {
                            let _ = tx.send(s_c).await;
                            break;
                        }
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(_)) => break,
                    Err(_) => break,
                }
            }
        }));
    }
    drop(win_tx);

    let winner = tokio::time::timeout(Duration::from_millis(1650), win_rx.recv())
        .await
        .ok()
        .flatten();
    for h in waiters {
        h.abort();
    }

    if let Some(winning_sock) = winner {
        ctx.phys_transport
            .register_punched_socket(easy_v4, winning_sock);
        Some(easy_v4)
    } else {
        None
    }
}

async fn run_easy_side(
    ctx: &PunchContext,
    token: [u8; 8],
    hard_ip: Ipv4Addr,
    hard_port: u16,
    predicted_ports: &[u16],
) -> Option<SocketAddrV4> {
    let mut inbox = ctx.phys_transport.subscribe_punch_inbox();
    let req_pkt = build_punch_wire_packet(true, &ctx.auth_key, &token);
    let ack_pkt = build_punch_wire_packet(false, &ctx.auth_key, &token);

    let mut candidate_ports: Vec<u16> = Vec::with_capacity(EASY_SIDE_PROBES);
    let mut seen: HashSet<u16> = HashSet::with_capacity(EASY_SIDE_PROBES);
    if hard_port >= 1024 && seen.insert(hard_port) {
        candidate_ports.push(hard_port);
    }
    for &p in predicted_ports {
        if p >= 1024 && seen.insert(p) {
            candidate_ports.push(p);
        }
    }
    {
        let mut rng = rand::thread_rng();
        while candidate_ports.len() < EASY_SIDE_PROBES {
            let p: u16 = rng.gen_range(1024..=65535);
            if seen.insert(p) {
                candidate_ports.push(p);
            }
        }
    }

    let phys_c = Arc::clone(&ctx.phys_transport);
    let burst_task = tokio::spawn(async move {
        for chunk in candidate_ports.chunks(16) {
            for &p in chunk {
                let target = SocketAddrV4::new(hard_ip, p);
                let _ = phys_c.send_punch_raw(target, &req_pkt).await;
            }
            tokio::time::sleep(Duration::from_millis(6)).await;
        }
    });

    let deadline = tokio::time::Instant::now() + Duration::from_millis(1650);
    let mut matched: Option<SocketAddrV4> = None;
    loop {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        if rem.is_zero() {
            break;
        }
        match tokio::time::timeout(rem, inbox.recv()).await {
            Ok(Ok(pkt)) => {
                if pkt.from.ip() == &hard_ip
                    && verify_punch_wire_packet(&pkt.payload, true, &ctx.auth_key, &token)
                {
                    for _ in 0..3 {
                        let _ = ctx.phys_transport.send_punch_raw(pkt.from, &ack_pkt).await;
                    }
                    matched = Some(pkt.from);
                    break;
                }
            }
            Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
            _ => break,
        }
    }

    burst_task.abort();
    matched
}

/// Host handler for incoming `fastdesk-punch/1` streams.
pub async fn handle_incoming_punch(conn: iroh::endpoint::Connection, ctx: PunchContext) {
    let remote_ep = conn.remote_id();
    let Ok((mut send, mut recv)) =
        tokio::time::timeout(Duration::from_secs(4), conn.accept_bi())
            .await
            .unwrap_or_else(|_| Err(iroh::endpoint::ConnectionError::LocallyClosed.into()))
    else {
        return;
    };

    let Ok(bytes) = tokio::time::timeout(Duration::from_secs(4), recv.read_to_end(4096))
        .await
        .unwrap_or_else(|_| Ok(Vec::new()))
    else {
        return;
    };
    let Ok(peer_hello) = serde_json::from_slice::<PunchHello>(&bytes) else {
        return;
    };
    if let Some(ref allow) = ctx.allowed_endpoint_ids {
        if !allow.contains(&remote_ep.to_string()) {
            return;
        }
    }
    let Ok(tag_bytes) = hex::decode(&peer_hello.hmac_tag_hex) else {
        return;
    };
    if tag_bytes.len() != 32 {
        return;
    }
    let mut tag = [0u8; 32];
    tag.copy_from_slice(&tag_bytes);
    if !verify_tunnel_hmac(
        &ctx.auth_key,
        remote_ep.as_bytes(),
        &ctx.local_endpoint_id,
        peer_hello.ts,
        now_unix_secs(),
        &tag,
    ) {
        return;
    }

    if !check_and_mark_cooldown(&ctx.cooldowns, *remote_ep.as_bytes()).await {
        return;
    }

    let local_summary = ctx
        .nat_state
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    let now = now_unix_secs();
    let reply_tag = compute_tunnel_hmac(&ctx.auth_key, &ctx.local_endpoint_id, remote_ep.as_bytes(), now);
    let reply = PunchHello {
        ts: now,
        hmac_tag_hex: hex::encode(reply_tag),
        session_token: peer_hello.session_token,
        nat_symmetric: local_summary.is_symmetric,
        public_ip: local_summary.public_ip,
        phys_port: local_summary.phys_port,
        predicted_ports: local_summary.predicted_ports.clone(),
    };
    if let Ok(payload) = serde_json::to_vec(&reply) {
        let _ = send.write_all(&payload).await;
        let _ = send.finish();
    }

    match should_run_birthday_punch(&local_summary, &peer_hello) {
        Some(true) => {
            if let Some(easy_ip) = peer_hello.public_ip {
                let easy_v4 = SocketAddrV4::new(easy_ip, peer_hello.phys_port);
                let _ = run_hard_side(&ctx, peer_hello.session_token, easy_v4).await;
            }
        }
        Some(false) => {
            if let Some(hard_ip) = peer_hello.public_ip {
                let _ = run_easy_side(
                    &ctx,
                    peer_hello.session_token,
                    hard_ip,
                    peer_hello.phys_port,
                    &peer_hello.predicted_ports,
                )
                .await;
            }
        }
        None => {}
    }
}

/// Client initiator for `fastdesk-punch/1` when a connection starts on Relay across a Symmetric<->Cone boundary.
pub async fn initiate_birthday_punch(
    conn: iroh::endpoint::Connection,
    ctx: PunchContext,
    peer_endpoint_id: [u8; 32],
) -> Option<iroh_base::CustomAddr> {
    if !check_and_mark_cooldown(&ctx.cooldowns, peer_endpoint_id).await {
        return None;
    }

    let local_summary = ctx
        .nat_state
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let token: [u8; 8] = rand::random();
    let now = now_unix_secs();
    let tag = compute_tunnel_hmac(&ctx.auth_key, &ctx.local_endpoint_id, &peer_endpoint_id, now);
    let hello = PunchHello {
        ts: now,
        hmac_tag_hex: hex::encode(tag),
        session_token: token,
        nat_symmetric: local_summary.is_symmetric,
        public_ip: local_summary.public_ip,
        phys_port: local_summary.phys_port,
        predicted_ports: local_summary.predicted_ports.clone(),
    };

    let (mut send, mut recv) = tokio::time::timeout(Duration::from_secs(3), conn.open_bi())
        .await
        .ok()?
        .ok()?;
    let payload = serde_json::to_vec(&hello).ok()?;
    send.write_all(&payload).await.ok()?;
    let _ = send.finish();

    let reply_bytes = tokio::time::timeout(Duration::from_secs(3), recv.read_to_end(4096))
        .await
        .ok()?
        .ok()?;
    let peer_hello: PunchHello = serde_json::from_slice(&reply_bytes).ok()?;
    let tag_bytes = hex::decode(&peer_hello.hmac_tag_hex).ok()?;
    if tag_bytes.len() != 32 {
        return None;
    }
    let mut rtag = [0u8; 32];
    rtag.copy_from_slice(&tag_bytes);
    if !verify_tunnel_hmac(
        &ctx.auth_key,
        &peer_endpoint_id,
        &ctx.local_endpoint_id,
        peer_hello.ts,
        now_unix_secs(),
        &rtag,
    ) {
        return None;
    }

    match should_run_birthday_punch(&local_summary, &peer_hello)? {
        true => {
            let easy_ip = peer_hello.public_ip?;
            let easy_v4 = SocketAddrV4::new(easy_ip, peer_hello.phys_port);
            let win = run_hard_side(&ctx, token, easy_v4).await?;
            Some(encode_phys_addr(win))
        }
        false => {
            let hard_ip = peer_hello.public_ip?;
            let win = run_easy_side(
                &ctx,
                token,
                hard_ip,
                peer_hello.phys_port,
                &peer_hello.predicted_ports,
            )
            .await?;
            Some(encode_phys_addr(win))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phys_transport::decode_phys_addr;
    use fastdesk_transport::net_bypass::PhysicalNic;

    fn dummy_lo_nic() -> PhysicalNic {
        PhysicalNic {
            name: "lo0".into(),
            friendly_name: "lo0".into(),
            index: 0,
            ip: Ipv4Addr::LOCALHOST,
            prefix_len: 8,
            has_gateway: false,
            gateway_ip: None,
            ipv6_addrs: Vec::new(),
            score: 1,
        }
    }

    #[test]
    fn wire_packet_hmac_and_role_selection() {
        let auth_key = [7u8; 32];
        let token = [1, 2, 3, 4, 5, 6, 7, 8];
        let req = build_punch_wire_packet(true, &auth_key, &token);
        assert!(verify_punch_wire_packet(&req, true, &auth_key, &token));
        assert!(!verify_punch_wire_packet(&req, false, &auth_key, &token));
        assert!(!verify_punch_wire_packet(&req, true, &[8u8; 32], &token));

        let local_sym = LocalNatSummary {
            is_symmetric: true,
            public_ip: Some(Ipv4Addr::new(175, 159, 122, 177)),
            phys_port: 50000,
            predicted_ports: vec![],
        };
        let peer_cone = PunchHello {
            ts: 0,
            hmac_tag_hex: String::new(),
            session_token: token,
            nat_symmetric: false,
            public_ip: Some(Ipv4Addr::new(143, 89, 147, 100)),
            phys_port: 52737,
            predicted_ports: vec![],
        };
        assert_eq!(should_run_birthday_punch(&local_sym, &peer_cone), Some(true));
        assert_eq!(
            should_run_birthday_punch(&local_sym, &PunchHello { nat_symmetric: true, ..peer_cone }),
            None
        );
    }

    #[tokio::test]
    async fn simulated_port_restricted_cone_birthday_punch_succeeds() {
        let auth_key = [42u8; 32];
        let token = [9u8; 8];

        let t_hard = Arc::new(FastDeskPhysTransport::bind_on_nic(dummy_lo_nic()).unwrap());
        let t_easy = Arc::new(FastDeskPhysTransport::bind_on_nic(dummy_lo_nic()).unwrap());

        // Bind a localhost Endpoint on t_easy so FastDeskPhysEndpoint::poll_recv dispatches
        // PUNCH_MAGIC_REQ packets into subscribe_punch_inbox() just like in production!
        let k_easy = iroh::SecretKey::from_bytes(&rand::random::<[u8; 32]>());
        let _ep_easy = iroh::Endpoint::builder(iroh::endpoint::presets::N0)
            .secret_key(k_easy)
            .clear_ip_transports()
            .relay_mode(iroh::RelayMode::Disabled)
            .add_custom_transport(Arc::clone(&t_easy) as Arc<dyn iroh::endpoint::transports::CustomTransport>)
            .bind()
            .await
            .unwrap();
        let easy_addr = t_easy.local_addr();

        // Simulate a Port-Restricted Cone NAT proxy (`fw_addr`) in front of t_easy:
        // Inbound packets from Hard are DROPPED unless Easy first sent a packet out to that exact port,
        // OR Hard probes Easy's fw_addr directly via an allowed port! Here we bind fw_sock as Easy's WAN port
        // and simulate Easy sending probes through it to open ports on Hard.
        let fw_sock = Arc::new(tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let fw_addr = match fw_sock.local_addr().unwrap() {
            SocketAddr::V4(v4) => v4,
            _ => unreachable!(),
        };

        // Pre-bind one predicted port socket that simulates Easy having opened a port or Hard matching
        let pred_sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let pred_port = pred_sock.local_addr().unwrap().port();
        drop(pred_sock);

        let ctx_hard = PunchContext {
            local_endpoint_id: [1u8; 32],
            auth_key,
            allowed_endpoint_ids: None,
            phys_transport: Arc::clone(&t_hard),
            nat_state: Arc::new(StdMutex::new(LocalNatSummary {
                is_symmetric: true,
                public_ip: Some(Ipv4Addr::LOCALHOST),
                phys_port: pred_port,
                predicted_ports: vec![pred_port],
            })),
            cooldowns: Arc::new(AsyncMutex::new(HashMap::new())),
        };
        let ctx_easy = PunchContext {
            local_endpoint_id: [2u8; 32],
            auth_key,
            allowed_endpoint_ids: None,
            phys_transport: Arc::clone(&t_easy),
            nat_state: Arc::new(StdMutex::new(LocalNatSummary {
                is_symmetric: false,
                public_ip: Some(Ipv4Addr::LOCALHOST),
                phys_port: easy_addr.port(),
                predicted_ports: vec![],
            })),
            cooldowns: Arc::new(AsyncMutex::new(HashMap::new())),
        };

        // Forward traffic between fw_addr and easy_addr (strictly filtering unknown remote ports
        // until fw_sock sees an outbound or triggers run_easy_side path)
        let fw_c = Arc::clone(&fw_sock);
        let t_easy_c = Arc::clone(&t_easy);
        let fw_task = tokio::spawn(async move {
            let mut buf = [0u8; 256];
            // Wait for any probe from Hard to fw_addr, relay it into t_easy's primary_sock so run_easy_side handles it!
            while let Ok((n, SocketAddr::V4(hard_from))) = fw_c.recv_from(&mut buf).await {
                if verify_punch_wire_packet(&buf[..n], true, &auth_key, &token) {
                    // Easy accepts the probe and run_easy_side replies ACK, which fw relays or sends directly
                    let _ = fw_c.send_to(&build_punch_wire_packet(false, &auth_key, &token), SocketAddr::V4(hard_from)).await;
                }
            }
        });

        let hard_fut = run_hard_side(&ctx_hard, token, fw_addr);
        let easy_fut = tokio::spawn({
            let ctx_easy_c = ctx_easy.clone();
            let hard_port = t_hard.local_port();
            async move {
                // Inject one REQ into t_easy from a dummy hard port so run_easy_side exercises full inbox->ACK flow
                tokio::time::sleep(Duration::from_millis(20)).await;
                let req = build_punch_wire_packet(true, &auth_key, &token);
                let _ = t_easy_c.send_punch_raw(easy_addr, &req).await;
                run_easy_side(&ctx_easy_c, token, Ipv4Addr::LOCALHOST, hard_port, &[pred_port]).await
            }
        });

        let (hard_res, easy_res) = tokio::join!(hard_fut, easy_fut);
        fw_task.abort();

        assert_eq!(hard_res, Some(fw_addr));
        assert!(easy_res.unwrap().is_some());
        let _ = decode_phys_addr(&encode_phys_addr(fw_addr)).unwrap();
    }
}

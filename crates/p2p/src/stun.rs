//! Zero-dependency RFC 5389 STUN pre-bind probe for immediate public WAN address discovery.
//!
//! Runs a quick bounded (<600 ms) UDP STUN probe before binding `iroh`'s QUIC endpoint so peers
//! learn their public WAN `IP:port` immediately even when a custom HTTP-only relay is active,
//! without blocking on QAD or dragging Tailscale into the path.

use fastdesk_transport::net_bypass::{bind_udp_with_physical_bypass, PhysicalNic};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};

const STUN_MAGIC_COOKIE: u32 = 0x2112_A442;
const STUN_BINDING_REQUEST: u16 = 0x0001;
const STUN_BINDING_SUCCESS: u16 = 0x0101;
const ATTR_MAPPED_ADDRESS: u16 = 0x0001;
const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

const STUN_SERVERS: &[&str] = &[
    "stun.cloudflare.com:3478",
    "stun.miwifi.com:3478",
    "stun.l.google.com:19302",
];

const STUN_FALLBACK_ADDRS: &[SocketAddrV4] = &[
    SocketAddrV4::new(Ipv4Addr::new(162, 159, 207, 0), 3478), // stun.cloudflare.com
    SocketAddrV4::new(Ipv4Addr::new(111, 206, 174, 2), 3478), // stun.miwifi.com
    SocketAddrV4::new(Ipv4Addr::new(74, 125, 250, 129), 19302), // stun.l.google.com
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StunPrebindResult {
    pub local_port: u16,
    pub external_addr: Option<SocketAddrV4>,
    pub public_ip: Option<Ipv4Addr>,
    pub is_symmetric: bool,
    pub predicted_addrs: Vec<SocketAddrV4>,
    pub port_delta: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StunPrediction {
    pub external_addr: Option<SocketAddrV4>,
    pub public_ip: Option<Ipv4Addr>,
    pub is_symmetric: bool,
    pub predicted_addrs: Vec<SocketAddrV4>,
    pub port_delta: Option<i32>,
}

pub fn build_binding_request(tx_id: [u8; 12]) -> [u8; 20] {
    let mut pkt = [0u8; 20];
    pkt[0..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    pkt[2..4].copy_from_slice(&0u16.to_be_bytes());
    pkt[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    pkt[8..20].copy_from_slice(&tx_id);
    pkt
}

pub fn is_routable_public_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    if ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_documentation()
    {
        return false;
    }
    // Exclude Tailscale CGNAT (100.64.0.0/10) and Clash/Mihomo fake-IP (198.18.0.0/15)
    if (o[0] == 100 && (64..=127).contains(&o[1])) || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) {
        return false;
    }
    true
}

pub fn parse_binding_response(packet: &[u8], expected_tx: &[u8; 12]) -> Option<SocketAddrV4> {
    if packet.len() < 20 {
        return None;
    }
    let msg_type = u16::from_be_bytes([packet[0], packet[1]]);
    if msg_type != STUN_BINDING_SUCCESS {
        return None;
    }
    let msg_len = u16::from_be_bytes([packet[2], packet[3]]) as usize;
    let cookie = u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]);
    if cookie != STUN_MAGIC_COOKIE || &packet[8..20] != expected_tx {
        return None;
    }

    let body_end = (20 + msg_len).min(packet.len());
    let mut off = 20usize;
    let mut xor_mapped: Option<SocketAddrV4> = None;
    let mut plain_mapped: Option<SocketAddrV4> = None;

    while off + 4 <= body_end {
        let attr_type = u16::from_be_bytes([packet[off], packet[off + 1]]);
        let attr_len = u16::from_be_bytes([packet[off + 2], packet[off + 3]]) as usize;
        off += 4;
        if off + attr_len > body_end {
            break;
        }
        let val = &packet[off..off + attr_len];
        if attr_type == ATTR_XOR_MAPPED_ADDRESS && attr_len >= 8 && val[1] == 0x01 {
            let xport = u16::from_be_bytes([val[2], val[3]]) ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
            let xip = u32::from_be_bytes([val[4], val[5], val[6], val[7]]) ^ STUN_MAGIC_COOKIE;
            let ip = Ipv4Addr::from(xip);
            if xport != 0 && is_routable_public_ipv4(ip) {
                xor_mapped = Some(SocketAddrV4::new(ip, xport));
            }
        } else if attr_type == ATTR_MAPPED_ADDRESS && attr_len >= 8 && val[1] == 0x01 {
            let port = u16::from_be_bytes([val[2], val[3]]);
            let ip = Ipv4Addr::new(val[4], val[5], val[6], val[7]);
            if port != 0 && is_routable_public_ipv4(ip) {
                plain_mapped = Some(SocketAddrV4::new(ip, port));
            }
        }
        let padded = (attr_len + 3) & !3;
        off += padded;
    }

    xor_mapped.or(plain_mapped)
}

pub fn classify_stun_with_prediction(observations: &[SocketAddrV4]) -> StunPrediction {
    let Some(first) = observations.first().copied() else {
        return StunPrediction {
            external_addr: None,
            public_ip: None,
            is_symmetric: false,
            predicted_addrs: Vec::new(),
            port_delta: None,
        };
    };
    if observations.len() == 1 || observations.iter().all(|a| *a == first) {
        return StunPrediction {
            external_addr: Some(first),
            public_ip: Some(*first.ip()),
            is_symmetric: false,
            predicted_addrs: Vec::new(),
            port_delta: None,
        };
    }

    let same_public_ip = observations.iter().all(|a| a.ip() == first.ip());
    let mut port_delta = None;
    let mut predicted_addrs = Vec::new();
    if same_public_ip && observations.len() >= 2 {
        let d1 = observations[1].port() as i32 - observations[0].port() as i32;
        let consistent = if (1..=32).contains(&d1.abs()) {
            if observations.len() >= 3 {
                let d2 = observations[2].port() as i32 - observations[1].port() as i32;
                d2.signum() == d1.signum() && (1..=32).contains(&d2.abs())
            } else {
                true
            }
        } else {
            false
        };
        if consistent {
            port_delta = Some(d1);
            let last = observations.last().copied().unwrap_or(first);
            let step = if observations.len() >= 3 {
                observations[2].port() as i32 - observations[1].port() as i32
            } else {
                d1
            };
            for k in 1..=4i32 {
                let candidate_port = last.port() as i32 + k * step;
                if (1024..=65535).contains(&candidate_port) {
                    let cand = SocketAddrV4::new(*last.ip(), candidate_port as u16);
                    if !observations.contains(&cand) && !predicted_addrs.contains(&cand) {
                        predicted_addrs.push(cand);
                    }
                }
            }
        }
    }

    // Different STUN servers observed different external ports from the same local socket -> Symmetric NAT
    // Still advertise one observed public IP:port so Address-Restricted Cone peers send a UDP disco ping
    // to our public IP and open their firewall for our outbound hole-punch packets.
    StunPrediction {
        external_addr: Some(first),
        public_ip: Some(*first.ip()),
        is_symmetric: true,
        predicted_addrs,
        port_delta,
    }
}

pub fn classify_stun_observations(
    observations: &[SocketAddrV4],
) -> (Option<SocketAddrV4>, Option<Ipv4Addr>, bool) {
    let pred = classify_stun_with_prediction(observations);
    (pred.external_addr, pred.public_ip, pred.is_symmetric)
}

pub async fn resolve_stun_targets() -> Vec<SocketAddrV4> {
    let mut set = tokio::task::JoinSet::new();
    for &srv in STUN_SERVERS {
        set.spawn(async move {
            let Ok(Ok(addrs)) =
                tokio::time::timeout(Duration::from_millis(350), tokio::net::lookup_host(srv))
                    .await
            else {
                return None;
            };
            addrs.into_iter().find_map(|sa| match sa {
                SocketAddr::V4(v4) if is_routable_public_ipv4(*v4.ip()) => Some(v4),
                _ => None,
            })
        });
    }
    let mut out = Vec::new();
    while let Some(res) = set.join_next().await {
        if let Ok(Some(v4)) = res {
            if !out.contains(&v4) {
                out.push(v4);
            }
        }
    }
    if out.len() < 2 {
        for &fb in STUN_FALLBACK_ADDRS {
            if !out.contains(&fb) {
                out.push(fb);
            }
        }
    }
    out
}

pub async fn probe_stun_on_socket(sock: &tokio::net::UdpSocket) -> Option<StunPrebindResult> {
    let targets = resolve_stun_targets().await;
    if targets.is_empty() {
        return None;
    }

    let local_port = sock.local_addr().ok()?.port();
    if local_port == 0 {
        return None;
    }

    let mut tx_to_target: HashMap<[u8; 12], SocketAddrV4> = HashMap::new();
    let mut target_reqs: Vec<(SocketAddrV4, [u8; 12], [u8; 20])> =
        Vec::with_capacity(targets.len());
    for target in &targets {
        let tx: [u8; 12] = rand::random();
        let pkt = build_binding_request(tx);
        tx_to_target.insert(tx, *target);
        target_reqs.push((*target, tx, pkt));
        let _ = sock.send_to(&pkt, SocketAddr::V4(*target)).await;
    }

    let mut obs_by_target: HashMap<SocketAddrV4, SocketAddrV4> = HashMap::new();
    let deadline = tokio::time::Instant::now() + Duration::from_millis(600);
    let retry_at = tokio::time::Instant::now() + Duration::from_millis(200);
    let mut retried = false;
    let mut first_reply_at: Option<Instant> = None;
    let mut second_reply_at: Option<Instant> = None;
    let mut buf = [0u8; 1024];

    loop {
        if obs_by_target.len() >= targets.len() {
            break;
        }
        if let Some(t2) = second_reply_at {
            if t2.elapsed() >= Duration::from_millis(50) {
                break;
            }
        } else if let Some(t1) = first_reply_at {
            if t1.elapsed() >= Duration::from_millis(250) {
                break;
            }
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }

        let grace_deadline = if let Some(t2) = second_reply_at {
            let rem = Duration::from_millis(50).saturating_sub(t2.elapsed());
            now + rem
        } else if let Some(t1) = first_reply_at {
            let rem = Duration::from_millis(250).saturating_sub(t1.elapsed());
            now + rem
        } else {
            deadline
        }
        .min(deadline);

        tokio::select! {
            recv_res = sock.recv_from(&mut buf) => {
                if let Ok((n, _from)) = recv_res {
                    let slice = &buf[..n];
                    if slice.len() >= 20 {
                        let mut rx_tx = [0u8; 12];
                        rx_tx.copy_from_slice(&slice[8..20]);
                        if let Some(&target) = tx_to_target.get(&rx_tx) {
                            if let Some(mapped) = parse_binding_response(slice, &rx_tx) {
                                if first_reply_at.is_none() {
                                    first_reply_at = Some(Instant::now());
                                }
                                obs_by_target.insert(target, mapped);
                                if obs_by_target.len() >= 2 && second_reply_at.is_none() {
                                    second_reply_at = Some(Instant::now());
                                }
                            }
                        }
                    }
                }
            }
            _ = tokio::time::sleep_until(retry_at), if !retried => {
                retried = true;
                for (target, _tx, pkt) in &target_reqs {
                    if !obs_by_target.contains_key(target) {
                        let _ = sock.send_to(pkt, SocketAddr::V4(*target)).await;
                    }
                }
            }
            _ = tokio::time::sleep_until(grace_deadline) => {
                if first_reply_at.is_some() || tokio::time::Instant::now() >= deadline {
                    break;
                }
            }
        }
    }

    let observations: Vec<SocketAddrV4> = targets
        .iter()
        .filter_map(|t| obs_by_target.get(t).copied())
        .collect();
    let pred = classify_stun_with_prediction(&observations);
    Some(StunPrebindResult {
        local_port,
        external_addr: pred.external_addr,
        public_ip: pred.public_ip,
        is_symmetric: pred.is_symmetric,
        predicted_addrs: pred.predicted_addrs,
        port_delta: pred.port_delta,
    })
}

pub async fn probe_stun_for_bind(
    bind_ip: Ipv4Addr,
    nic: Option<&PhysicalNic>,
) -> Option<StunPrebindResult> {
    probe_stun_for_bind_port(bind_ip, 0, nic).await
}

pub async fn probe_stun_for_bind_port(
    bind_ip: Ipv4Addr,
    preferred_port: u16,
    nic: Option<&PhysicalNic>,
) -> Option<StunPrebindResult> {
    let std_sock = if preferred_port != 0 {
        let target_ip = if bind_ip.is_unspecified() {
            nic.map_or(bind_ip, |n| n.ip)
        } else {
            bind_ip
        };
        std::net::UdpSocket::bind((target_ip, preferred_port))
            .and_then(|s| {
                s.set_nonblocking(true)?;
                Ok(s)
            })
            .or_else(|_| bind_udp_with_physical_bypass(bind_ip, nic))
            .ok()?
    } else {
        bind_udp_with_physical_bypass(bind_ip, nic).ok()?
    };
    let sock = tokio::net::UdpSocket::from_std(std_sock).ok()?;
    probe_stun_on_socket(&sock).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_stun_response(tx: [u8; 12], attr_type: u16, ip: Ipv4Addr, port: u16) -> Vec<u8> {
        let mut pkt = vec![0u8; 32];
        pkt[0..2].copy_from_slice(&STUN_BINDING_SUCCESS.to_be_bytes());
        pkt[2..4].copy_from_slice(&12u16.to_be_bytes());
        pkt[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
        pkt[8..20].copy_from_slice(&tx);
        pkt[20..22].copy_from_slice(&attr_type.to_be_bytes());
        pkt[22..24].copy_from_slice(&8u16.to_be_bytes());
        pkt[24] = 0;
        pkt[25] = 0x01; // IPv4
        if attr_type == ATTR_XOR_MAPPED_ADDRESS {
            let xport = port ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
            let xip = u32::from(ip) ^ STUN_MAGIC_COOKIE;
            pkt[26..28].copy_from_slice(&xport.to_be_bytes());
            pkt[28..32].copy_from_slice(&xip.to_be_bytes());
        } else {
            pkt[26..28].copy_from_slice(&port.to_be_bytes());
            pkt[28..32].copy_from_slice(&ip.octets());
        }
        pkt
    }

    #[test]
    fn binding_request_and_response_roundtrip() {
        let tx = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let req = build_binding_request(tx);
        assert_eq!(&req[0..2], &[0x00, 0x01]);
        assert_eq!(&req[4..8], &STUN_MAGIC_COOKIE.to_be_bytes());
        assert_eq!(&req[8..20], &tx);

        let xor_resp = mk_stun_response(
            tx,
            ATTR_XOR_MAPPED_ADDRESS,
            Ipv4Addr::new(143, 89, 147, 100),
            41641,
        );
        assert_eq!(
            parse_binding_response(&xor_resp, &tx),
            Some(SocketAddrV4::new(Ipv4Addr::new(143, 89, 147, 100), 41641))
        );

        let plain_resp = mk_stun_response(
            tx,
            ATTR_MAPPED_ADDRESS,
            Ipv4Addr::new(203, 0, 114, 15),
            51820,
        );
        assert_eq!(
            parse_binding_response(&plain_resp, &tx),
            Some(SocketAddrV4::new(Ipv4Addr::new(203, 0, 114, 15), 51820))
        );

        // Wrong tx id is ignored
        assert_eq!(parse_binding_response(&xor_resp, &[9u8; 12]), None);
    }

    #[test]
    fn filters_private_cgnat_and_fake_ip_addresses() {
        let tx = [7u8; 12];
        for bad in [
            Ipv4Addr::new(10, 0, 1, 237),
            Ipv4Addr::new(192, 168, 1, 10),
            Ipv4Addr::new(100, 126, 239, 125),
            Ipv4Addr::new(198, 18, 0, 1),
            Ipv4Addr::new(127, 0, 0, 1),
        ] {
            let pkt = mk_stun_response(tx, ATTR_XOR_MAPPED_ADDRESS, bad, 40000);
            assert_eq!(parse_binding_response(&pkt, &tx), None);
        }
    }

    #[test]
    fn classifies_cone_vs_symmetric_nat_accurately() {
        let a = SocketAddrV4::new(Ipv4Addr::new(143, 89, 147, 100), 41641);
        let b = SocketAddrV4::new(Ipv4Addr::new(143, 89, 147, 100), 41641);
        assert_eq!(
            classify_stun_observations(&[a, b]),
            (Some(a), Some(Ipv4Addr::new(143, 89, 147, 100)), false)
        );

        let c1 = SocketAddrV4::new(Ipv4Addr::new(175, 159, 122, 177), 15860);
        let c2 = SocketAddrV4::new(Ipv4Addr::new(175, 159, 122, 177), 33345);
        assert_eq!(
            classify_stun_observations(&[c1, c2]),
            (Some(c1), Some(Ipv4Addr::new(175, 159, 122, 177)), true)
        );

        assert_eq!(classify_stun_observations(&[]), (None, None, false));

        for fb in STUN_FALLBACK_ADDRS {
            assert!(is_routable_public_ipv4(*fb.ip()));
        }
    }

    #[test]
    fn predicts_sequential_symmetric_nat_ports_with_bounds() {
        let ip = Ipv4Addr::new(175, 159, 122, 177);
        // Delta +1 symmetric NAT
        let p1 = classify_stun_with_prediction(&[
            SocketAddrV4::new(ip, 30000),
            SocketAddrV4::new(ip, 30001),
            SocketAddrV4::new(ip, 30002),
        ]);
        assert!(p1.is_symmetric);
        assert_eq!(p1.port_delta, Some(1));
        assert_eq!(
            p1.predicted_addrs,
            vec![
                SocketAddrV4::new(ip, 30003),
                SocketAddrV4::new(ip, 30004),
                SocketAddrV4::new(ip, 30005),
                SocketAddrV4::new(ip, 30006),
            ]
        );

        // Delta +2 symmetric NAT
        let p2 = classify_stun_with_prediction(&[
            SocketAddrV4::new(ip, 40000),
            SocketAddrV4::new(ip, 40002),
        ]);
        assert_eq!(p2.port_delta, Some(2));
        assert_eq!(
            p2.predicted_addrs,
            vec![
                SocketAddrV4::new(ip, 40004),
                SocketAddrV4::new(ip, 40006),
                SocketAddrV4::new(ip, 40008),
                SocketAddrV4::new(ip, 40010),
            ]
        );

        // Delta -1 symmetric NAT with lower bound clamp (<1024 omitted)
        let p_neg = classify_stun_with_prediction(&[
            SocketAddrV4::new(ip, 1026),
            SocketAddrV4::new(ip, 1025),
        ]);
        assert_eq!(p_neg.port_delta, Some(-1));
        assert_eq!(p_neg.predicted_addrs, vec![SocketAddrV4::new(ip, 1024)]);

        // Random jump > 32 -> no prediction
        let p_rand = classify_stun_with_prediction(&[
            SocketAddrV4::new(ip, 15860),
            SocketAddrV4::new(ip, 33345),
        ]);
        assert!(p_rand.is_symmetric);
        assert_eq!(p_rand.port_delta, None);
        assert!(p_rand.predicted_addrs.is_empty());
    }
}

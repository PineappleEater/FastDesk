//! Physical-NIC router port mapping (NAT-PMP RFC 6886, PCP RFC 6887, UPnP IGD).
//!
//! Explicitly binds all UDP/TCP traffic to the primary physical NIC (`IP_BOUND_IF`,
//! `IP_UNICAST_IF`, `SO_BINDTODEVICE`) and talks directly to the physical router gateway so
//! Clash/Mihomo TUN (`198.18.0.0/15`) and corporate VPNs (`utun*`) cannot hijack router
//! discovery or prevent UPnP/NAT-PMP hole opening.

use crate::stun::is_routable_public_ipv4;
use fastdesk_transport::net_bypass::{
    bind_udp_with_physical_bypass, connect_tcp_with_physical_bypass, PhysicalNic,
};
use rand::RngCore;
use reqwest::Url;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortMapProtocol {
    NatPmp,
    Pcp,
    UpnpIgd,
}

impl PortMapProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NatPmp => "NAT-PMP",
            Self::Pcp => "PCP",
            Self::UpnpIgd => "UPnP",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortMapLease {
    pub protocol: PortMapProtocol,
    pub local_port: u16,
    pub external_addr: SocketAddrV4,
    pub lifetime_secs: u32,
    pub gateway_ip: Ipv4Addr,
    pub upnp_control_url: Option<String>,
    pub upnp_service_type: Option<String>,
}

const NATPMP_PORT: u16 = 5351;
const PCP_PORT: u16 = 5351;
const SSDP_MULTICAST_V4: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SSDP_PORT: u16 = 1900;

/// Build RFC 6886 NAT-PMP external address request (2 bytes).
pub fn build_natpmp_ext_addr_request() -> [u8; 2] {
    [0, 0]
}

/// Parse RFC 6886 NAT-PMP external address response.
pub fn parse_natpmp_ext_addr_response(resp: &[u8]) -> Option<Ipv4Addr> {
    if resp.len() < 12 || resp[0] != 0 || resp[1] != 128 {
        return None;
    }
    let status = u16::from_be_bytes([resp[2], resp[3]]);
    if status != 0 {
        return None;
    }
    let ip = Ipv4Addr::new(resp[8], resp[9], resp[10], resp[11]);
    is_routable_public_ipv4(ip).then_some(ip)
}

/// Build RFC 6886 NAT-PMP UDP mapping request (12 bytes).
pub fn build_natpmp_map_request(local_port: u16, ext_port: u16, lifetime_secs: u32) -> [u8; 12] {
    let mut pkt = [0u8; 12];
    pkt[0] = 0; // version 0
    pkt[1] = 1; // MAP UDP
    pkt[4..6].copy_from_slice(&local_port.to_be_bytes());
    pkt[6..8].copy_from_slice(&ext_port.to_be_bytes());
    pkt[8..12].copy_from_slice(&lifetime_secs.to_be_bytes());
    pkt
}

/// Parse RFC 6886 NAT-PMP UDP mapping response returning `(mapped_ext_port, lifetime_secs)`.
pub fn parse_natpmp_map_response(resp: &[u8], expected_local_port: u16) -> Option<(u16, u32)> {
    if resp.len() < 16 || resp[0] != 0 || resp[1] != 129 {
        return None;
    }
    let status = u16::from_be_bytes([resp[2], resp[3]]);
    if status != 0 {
        return None;
    }
    let int_port = u16::from_be_bytes([resp[8], resp[9]]);
    let ext_port = u16::from_be_bytes([resp[10], resp[11]]);
    let lifetime = u32::from_be_bytes([resp[12], resp[13], resp[14], resp[15]]);
    if int_port != expected_local_port || ext_port == 0 {
        return None;
    }
    Some((ext_port, lifetime))
}

/// Build RFC 6887 PCP MAP UDP request (60 bytes).
pub fn build_pcp_map_request(
    client_ip: Ipv4Addr,
    nonce: [u8; 12],
    local_port: u16,
    suggested_ext_port: u16,
    lifetime_secs: u32,
) -> [u8; 60] {
    let mut pkt = [0u8; 60];
    pkt[0] = 2; // PCP version 2
    pkt[1] = 1; // R=0, Opcode=1 (MAP)
    pkt[4..8].copy_from_slice(&lifetime_secs.to_be_bytes());
    pkt[8..24].copy_from_slice(&client_ip.to_ipv6_mapped().octets());
    pkt[24..36].copy_from_slice(&nonce);
    pkt[36] = 17; // UDP protocol
    pkt[40..42].copy_from_slice(&local_port.to_be_bytes());
    pkt[42..44].copy_from_slice(&suggested_ext_port.to_be_bytes());
    pkt[44..60].copy_from_slice(&Ipv4Addr::UNSPECIFIED.to_ipv6_mapped().octets());
    pkt
}

/// Parse RFC 6887 PCP MAP response returning `(external_addr, lifetime_secs)`.
pub fn parse_pcp_map_response(
    resp: &[u8],
    expected_nonce: &[u8; 12],
    expected_local_port: u16,
) -> Option<(SocketAddrV4, u32)> {
    if resp.len() < 60 || resp[0] != 2 || resp[1] != 0x81 || resp[3] != 0 {
        return None;
    }
    if &resp[24..36] != expected_nonce || resp[36] != 17 {
        return None;
    }
    let lifetime = u32::from_be_bytes([resp[4], resp[5], resp[6], resp[7]]);
    let int_port = u16::from_be_bytes([resp[40], resp[41]]);
    let ext_port = u16::from_be_bytes([resp[42], resp[43]]);
    if int_port != expected_local_port || ext_port == 0 {
        return None;
    }
    let mut ip_bytes = [0u8; 16];
    ip_bytes.copy_from_slice(&resp[44..60]);
    let ext_ip = Ipv6Addr::from(ip_bytes).to_ipv4_mapped()?;
    if !is_routable_public_ipv4(ext_ip) {
        return None;
    }
    Some((SocketAddrV4::new(ext_ip, ext_port), lifetime))
}

async fn udp_gateway_roundtrip(
    nic: &PhysicalNic,
    target: SocketAddrV4,
    req: &[u8],
    total_timeout_ms: u64,
    retry_after_ms: Option<u64>,
) -> Option<Vec<u8>> {
    let std_sock = bind_udp_with_physical_bypass(nic.ip, Some(nic)).ok()?;
    let sock = tokio::net::UdpSocket::from_std(std_sock).ok()?;
    let _ = sock.send_to(req, SocketAddr::V4(target)).await.ok()?;

    let deadline = tokio::time::Instant::now() + Duration::from_millis(total_timeout_ms);
    let mut retry_timer = retry_after_ms.map(|ms| tokio::time::Instant::now() + Duration::from_millis(ms));
    let mut buf = [0u8; 256];

    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return None;
        }
        let retry_deadline = retry_timer.unwrap_or(deadline).min(deadline);
        let retry_armed = retry_timer.is_some();

        tokio::select! {
            res = sock.recv_from(&mut buf) => {
                if let Ok((n, from)) = res {
                    if from == SocketAddr::V4(target) && n > 0 {
                        return Some(buf[..n].to_vec());
                    }
                }
            }
            _ = tokio::time::sleep_until(retry_deadline), if retry_armed => {
                retry_timer = None;
                let _ = sock.send_to(req, SocketAddr::V4(target)).await;
            }
            _ = tokio::time::sleep_until(deadline) => {
                return None;
            }
        }
    }
}

async fn try_natpmp(
    local_port: u16,
    nic: &PhysicalNic,
    gateway_ip: Ipv4Addr,
    lifetime_secs: u32,
) -> Option<PortMapLease> {
    let target = SocketAddrV4::new(gateway_ip, NATPMP_PORT);
    let ext_req = build_natpmp_ext_addr_request();
    let ext_resp = udp_gateway_roundtrip(nic, target, &ext_req, 320, Some(140)).await?;
    let ext_ip = parse_natpmp_ext_addr_response(&ext_resp)?;

    let map_req = build_natpmp_map_request(local_port, local_port, lifetime_secs);
    let map_resp = udp_gateway_roundtrip(nic, target, &map_req, 320, Some(140)).await?;
    let (ext_port, actual_life) = parse_natpmp_map_response(&map_resp, local_port)?;

    Some(PortMapLease {
        protocol: PortMapProtocol::NatPmp,
        local_port,
        external_addr: SocketAddrV4::new(ext_ip, ext_port),
        lifetime_secs: actual_life,
        gateway_ip,
        upnp_control_url: None,
        upnp_service_type: None,
    })
}

async fn try_pcp(
    local_port: u16,
    nic: &PhysicalNic,
    gateway_ip: Ipv4Addr,
    lifetime_secs: u32,
) -> Option<PortMapLease> {
    let target = SocketAddrV4::new(gateway_ip, PCP_PORT);
    let mut nonce = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce);
    let req = build_pcp_map_request(nic.ip, nonce, local_port, local_port, lifetime_secs);
    let resp = udp_gateway_roundtrip(nic, target, &req, 280, None).await?;
    let (ext_addr, actual_life) = parse_pcp_map_response(&resp, &nonce, local_port)?;

    Some(PortMapLease {
        protocol: PortMapProtocol::Pcp,
        local_port,
        external_addr: ext_addr,
        lifetime_secs: actual_life,
        gateway_ip,
        upnp_control_url: None,
        upnp_service_type: None,
    })
}

/// Extract SSRF-safe private/link-local UPnP LOCATION URL from an SSDP HTTP response.
pub fn parse_ssdp_location(raw: &str) -> Option<(Url, SocketAddrV4)> {
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some((name, value)) = trimmed.split_once(':') else {
            continue;
        };
        if !name.trim().eq_ignore_ascii_case("location") {
            continue;
        }
        let loc_str = value.trim();
        let Ok(url) = Url::parse(loc_str) else {
            continue;
        };
        if url.scheme() != "http" {
            continue;
        }
        let Some(host) = url.host_str() else {
            continue;
        };
        let Ok(ip) = host.trim_matches(['[', ']']).parse::<Ipv4Addr>() else {
            continue;
        };
        if !(ip.is_private() || ip.is_link_local()) || ip.is_loopback() || ip.is_unspecified() {
            continue;
        }
        let port = url.port_or_known_default().unwrap_or(80);
        if port == 0 {
            continue;
        }
        return Some((url, SocketAddrV4::new(ip, port)));
    }
    None
}

fn extract_xml_tag(xml: &str, tag_name: &str) -> Option<String> {
    let lower = xml.to_ascii_lowercase();
    let needle_start = format!("<{}", tag_name.to_ascii_lowercase());
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(&needle_start) {
        let idx = search_from + rel;
        let after = idx + needle_start.len();
        let next_ch = lower.as_bytes().get(after).copied();
        if !matches!(next_ch, Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n')) {
            search_from = after;
            continue;
        }
        let Some(gt_rel) = lower[after..].find('>') else {
            return None;
        };
        let content_start = after + gt_rel + 1;
        let close_tag = format!("</{}>", tag_name.to_ascii_lowercase());
        let Some(end_rel) = lower[content_start..].find(&close_tag) else {
            return None;
        };
        return Some(xml[content_start..content_start + end_rel].trim().to_string());
    }
    None
}

/// Extract `(service_type, control_url, control_socket)` for `WANIPConnection` or `WANPPPConnection`.
pub fn parse_upnp_igd_control(desc_xml: &str, desc_url: &Url) -> Option<(String, Url, SocketAddrV4)> {
    const TARGET_SERVICES: &[&str] = &[
        "urn:schemas-upnp-org:service:WANIPConnection:2",
        "urn:schemas-upnp-org:service:WANIPConnection:1",
        "urn:schemas-upnp-org:service:WANPPPConnection:2",
        "urn:schemas-upnp-org:service:WANPPPConnection:1",
    ];
    let url_base = extract_xml_tag(desc_xml, "URLBase")
        .and_then(|s| Url::parse(&s).ok())
        .filter(|u| u.scheme() == "http");
    let base_url = url_base.as_ref().unwrap_or(desc_url);

    let lower = desc_xml.to_ascii_lowercase();
    let mut pos = 0usize;
    let mut best_match: Option<(usize, String, Url, SocketAddrV4)> = None;

    while let Some(s_rel) = lower[pos..].find("<service>") {
        let s_start = pos + s_rel + "<service>".len();
        let Some(e_rel) = lower[s_start..].find("</service>") else {
            break;
        };
        let block = &desc_xml[s_start..s_start + e_rel];
        pos = s_start + e_rel + "</service>".len();

        let Some(stype) = extract_xml_tag(block, "serviceType") else {
            continue;
        };
        let Some(priority) = TARGET_SERVICES
            .iter()
            .position(|t| stype.eq_ignore_ascii_case(t))
        else {
            continue;
        };
        let Some(ctrl_raw) = extract_xml_tag(block, "controlURL") else {
            continue;
        };
        let Ok(ctrl_url) = base_url.join(ctrl_raw.trim()) else {
            continue;
        };
        if ctrl_url.scheme() != "http" {
            continue;
        }
        let Some(host) = ctrl_url.host_str() else {
            continue;
        };
        let Ok(ip) = host.trim_matches(['[', ']']).parse::<Ipv4Addr>() else {
            continue;
        };
        if !(ip.is_private() || ip.is_link_local()) || ip.is_loopback() || ip.is_unspecified() {
            continue;
        }
        let port = ctrl_url.port_or_known_default().unwrap_or(80);
        if port == 0 {
            continue;
        }
        let sa = SocketAddrV4::new(ip, port);
        if best_match
            .as_ref()
            .map(|(best_prio, ..)| priority < *best_prio)
            .unwrap_or(true)
        {
            best_match = Some((priority, stype, ctrl_url, sa));
        }
    }

    best_match.map(|(_, stype, url, sa)| (stype, url, sa))
}

fn http_physical_exchange_sync(
    addr: SocketAddrV4,
    raw_req: &str,
    timeout: Duration,
) -> Option<(u16, String)> {
    let mut stream = connect_tcp_with_physical_bypass(SocketAddr::V4(addr), timeout).ok()?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    stream.write_all(raw_req.as_bytes()).ok()?;
    let mut resp_bytes = Vec::with_capacity(8192);
    let _ = stream.take(128 * 1024).read_to_end(&mut resp_bytes);
    let text = String::from_utf8_lossy(&resp_bytes).into_owned();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .or_else(|| text.split_once("\n\n"))
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    Some((status, body))
}

fn url_path_and_query(url: &Url) -> String {
    match url.query() {
        Some(q) => format!("{}?{}", url.path(), q),
        None => url.path().to_string(),
    }
}

fn soap_call_sync(
    addr: SocketAddrV4,
    ctrl_url: &Url,
    service_type: &str,
    action: &str,
    body_xml: &str,
) -> Option<(u16, String)> {
    let path = url_path_and_query(ctrl_url);
    let envelope = format!(
        "<?xml version=\"1.0\"?>\r\n\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\r\n\
         <s:Body>{body_xml}</s:Body>\r\n\
         </s:Envelope>"
    );
    let req = format!(
        "POST {path} HTTP/1.1\r\n\
         Host: {addr}\r\n\
         Content-Type: text/xml; charset=\"utf-8\"\r\n\
         SOAPAction: \"{service_type}#{action}\"\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n\
         {envelope}",
        envelope.len()
    );
    http_physical_exchange_sync(addr, &req, Duration::from_millis(450))
}

pub fn parse_upnp_external_ip(soap_body: &str) -> Option<Ipv4Addr> {
    let raw = extract_xml_tag(soap_body, "NewExternalIPAddress")?;
    let ip = raw.trim().parse::<Ipv4Addr>().ok()?;
    is_routable_public_ipv4(ip).then_some(ip)
}

async fn try_upnp_igd(
    local_port: u16,
    nic: &PhysicalNic,
    gateway_ip: Ipv4Addr,
    lifetime_secs: u32,
) -> Option<PortMapLease> {
    let std_sock = bind_udp_with_physical_bypass(nic.ip, Some(nic)).ok()?;
    let sock = tokio::net::UdpSocket::from_std(std_sock).ok()?;

    const ST_TARGETS: &[&str] = &[
        "urn:schemas-upnp-org:device:InternetGatewayDevice:1",
        "urn:schemas-upnp-org:device:InternetGatewayDevice:2",
    ];
    for st in ST_TARGETS {
        let msg = format!(
            "M-SEARCH * HTTP/1.1\r\n\
             HOST: 239.255.255.250:1900\r\n\
             MAN: \"ssdp:discover\"\r\n\
             MX: 1\r\n\
             ST: {st}\r\n\r\n"
        );
        let _ = sock
            .send_to(msg.as_bytes(), SocketAddr::V4(SocketAddrV4::new(gateway_ip, SSDP_PORT)))
            .await;
        let _ = sock
            .send_to(
                msg.as_bytes(),
                SocketAddr::V4(SocketAddrV4::new(SSDP_MULTICAST_V4, SSDP_PORT)),
            )
            .await;
    }

    let deadline = tokio::time::Instant::now() + Duration::from_millis(450);
    let mut seen_urls: HashSet<String> = HashSet::new();
    let mut candidates: Vec<(Url, SocketAddrV4)> = Vec::new();
    let mut buf = [0u8; 4096];

    while tokio::time::Instant::now() < deadline && candidates.len() < 4 {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(rem, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, _from))) => {
                let text = String::from_utf8_lossy(&buf[..n]);
                if let Some((u, sa)) = parse_ssdp_location(&text) {
                    if seen_urls.insert(u.to_string()) {
                        candidates.push((u, sa));
                    }
                }
            }
            _ => break,
        }
    }
    drop(sock);

    for (desc_url, desc_sa) in candidates {
        let path = url_path_and_query(&desc_url);
        let get_req = format!(
            "GET {path} HTTP/1.1\r\nHost: {desc_sa}\r\nConnection: close\r\n\r\n"
        );
        let xml_res = tokio::task::spawn_blocking(move || {
            http_physical_exchange_sync(desc_sa, &get_req, Duration::from_millis(450))
        })
        .await
        .ok()
        .flatten();
        let Some((200, desc_xml)) = xml_res else {
            continue;
        };
        let Some((stype, ctrl_url, ctrl_sa)) = parse_upnp_igd_control(&desc_xml, &desc_url) else {
            continue;
        };

        let nic_ip = nic.ip;
        let ctrl_url_c = ctrl_url.clone();
        let stype_c = stype.clone();
        let map_res = tokio::task::spawn_blocking(move || {
            let add_body = |dur: u32| {
                format!(
                    "<u:AddPortMapping xmlns:u=\"{stype_c}\">\
                     <NewRemoteHost></NewRemoteHost>\
                     <NewExternalPort>{local_port}</NewExternalPort>\
                     <NewProtocol>UDP</NewProtocol>\
                     <NewInternalPort>{local_port}</NewInternalPort>\
                     <NewInternalClient>{nic_ip}</NewInternalClient>\
                     <NewEnabled>1</NewEnabled>\
                     <NewPortMappingDescription>FastDesk P2P</NewPortMappingDescription>\
                     <NewLeaseDuration>{dur}</NewLeaseDuration>\
                     </u:AddPortMapping>"
                )
            };
            let res1 = soap_call_sync(ctrl_sa, &ctrl_url_c, &stype_c, "AddPortMapping", &add_body(lifetime_secs));
            let (used_life, ok) = match res1 {
                Some((200, _)) => (lifetime_secs, true),
                Some((_, ref body)) if body.contains("725") => {
                    match soap_call_sync(ctrl_sa, &ctrl_url_c, &stype_c, "AddPortMapping", &add_body(0)) {
                        Some((200, _)) => (0, true),
                        _ => (lifetime_secs, false),
                    }
                }
                _ => (lifetime_secs, false),
            };
            if !ok {
                return None;
            }

            let ext_req_body = format!("<u:GetExternalIPAddress xmlns:u=\"{stype_c}\"/>");
            let (_, ext_xml) = soap_call_sync(ctrl_sa, &ctrl_url_c, &stype_c, "GetExternalIPAddress", &ext_req_body)?;
            let ext_ip = parse_upnp_external_ip(&ext_xml)?;
            Some((ext_ip, used_life))
        })
        .await
        .ok()
        .flatten();

        if let Some((ext_ip, used_life)) = map_res {
            return Some(PortMapLease {
                protocol: PortMapProtocol::UpnpIgd,
                local_port,
                external_addr: SocketAddrV4::new(ext_ip, local_port),
                lifetime_secs: used_life,
                gateway_ip,
                upnp_control_url: Some(ctrl_url.to_string()),
                upnp_service_type: Some(stype),
            });
        }
    }

    None
}

/// Request a physical-NIC UDP port mapping via NAT-PMP -> PCP -> UPnP IGD.
pub async fn map_udp_port(
    local_port: u16,
    nic: &PhysicalNic,
    lifetime_secs: u32,
) -> Option<PortMapLease> {
    if local_port == 0 {
        return None;
    }
    let gw = nic.gateway_ip?;
    let life = lifetime_secs.clamp(60, 7200);

    if let Some(lease) = try_natpmp(local_port, nic, gw, life).await {
        return Some(lease);
    }
    if let Some(lease) = try_pcp(local_port, nic, gw, life).await {
        return Some(lease);
    }
    try_upnp_igd(local_port, nic, gw, life).await
}

/// Best-effort lease release on shutdown or port rotation.
pub async fn release_udp_port(lease: &PortMapLease, nic: &PhysicalNic) {
    match lease.protocol {
        PortMapProtocol::NatPmp => {
            let req = build_natpmp_map_request(lease.local_port, 0, 0);
            let target = SocketAddrV4::new(lease.gateway_ip, NATPMP_PORT);
            if let Ok(std_sock) = bind_udp_with_physical_bypass(nic.ip, Some(nic)) {
                if let Ok(sock) = tokio::net::UdpSocket::from_std(std_sock) {
                    let _ = sock.send_to(&req, SocketAddr::V4(target)).await;
                }
            }
        }
        PortMapProtocol::Pcp => {
            let mut nonce = [0u8; 12];
            rand::thread_rng().fill_bytes(&mut nonce);
            let req = build_pcp_map_request(nic.ip, nonce, lease.local_port, 0, 0);
            let target = SocketAddrV4::new(lease.gateway_ip, PCP_PORT);
            if let Ok(std_sock) = bind_udp_with_physical_bypass(nic.ip, Some(nic)) {
                if let Ok(sock) = tokio::net::UdpSocket::from_std(std_sock) {
                    let _ = sock.send_to(&req, SocketAddr::V4(target)).await;
                }
            }
        }
        PortMapProtocol::UpnpIgd => {
            if let (Some(ref ctrl_str), Some(ref stype)) =
                (&lease.upnp_control_url, &lease.upnp_service_type)
            {
                if let Ok(ctrl_url) = Url::parse(ctrl_str) {
                    if let Some(host) = ctrl_url.host_str().and_then(|h| h.parse::<Ipv4Addr>().ok()) {
                        let port = ctrl_url.port_or_known_default().unwrap_or(80);
                        let sa = SocketAddrV4::new(host, port);
                        let ext_port = lease.external_addr.port();
                        let stype_c = stype.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            let body = format!(
                                "<u:DeletePortMapping xmlns:u=\"{stype_c}\">\
                                 <NewRemoteHost></NewRemoteHost>\
                                 <NewExternalPort>{ext_port}</NewExternalPort>\
                                 <NewProtocol>UDP</NewProtocol>\
                                 </u:DeletePortMapping>"
                            );
                            let _ = soap_call_sync(sa, &ctrl_url, &stype_c, "DeletePortMapping", &body);
                        })
                        .await;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natpmp_packet_roundtrip_and_cgnat_rejection() {
        let req = build_natpmp_map_request(52737, 52737, 1800);
        assert_eq!(req[0], 0);
        assert_eq!(req[1], 1);
        assert_eq!(u16::from_be_bytes([req[4], req[5]]), 52737);
        assert_eq!(u32::from_be_bytes([req[8], req[9], req[10], req[11]]), 1800);

        let mut ext_resp = [0u8; 12];
        ext_resp[0] = 0;
        ext_resp[1] = 128;
        ext_resp[8..12].copy_from_slice(&[143, 89, 147, 100]);
        assert_eq!(
            parse_natpmp_ext_addr_response(&ext_resp),
            Some(Ipv4Addr::new(143, 89, 147, 100))
        );

        // Reject double-NAT CGNAT 100.64.x.x or private 192.168.x.x WAN
        ext_resp[8..12].copy_from_slice(&[100, 64, 10, 1]);
        assert_eq!(parse_natpmp_ext_addr_response(&ext_resp), None);
        ext_resp[8..12].copy_from_slice(&[192, 168, 1, 1]);
        assert_eq!(parse_natpmp_ext_addr_response(&ext_resp), None);

        let mut map_resp = [0u8; 16];
        map_resp[0] = 0;
        map_resp[1] = 129;
        map_resp[8..10].copy_from_slice(&52737u16.to_be_bytes());
        map_resp[10..12].copy_from_slice(&52737u16.to_be_bytes());
        map_resp[12..16].copy_from_slice(&1800u32.to_be_bytes());
        assert_eq!(parse_natpmp_map_response(&map_resp, 52737), Some((52737, 1800)));
        assert_eq!(parse_natpmp_map_response(&map_resp, 12345), None);
    }

    #[test]
    fn pcp_request_and_response_roundtrip() {
        let nonce = [9u8; 12];
        let req = build_pcp_map_request(Ipv4Addr::new(10, 0, 1, 237), nonce, 54000, 54000, 1200);
        assert_eq!(req.len(), 60);
        assert_eq!(req[0], 2);
        assert_eq!(req[1], 1);
        assert_eq!(req[36], 17);
        assert_eq!(u16::from_be_bytes([req[40], req[41]]), 54000);

        let mut resp = req;
        resp[1] = 0x81;
        resp[3] = 0;
        resp[42..44].copy_from_slice(&54111u16.to_be_bytes());
        resp[44..60].copy_from_slice(&Ipv4Addr::new(143, 89, 147, 100).to_ipv6_mapped().octets());
        assert_eq!(
            parse_pcp_map_response(&resp, &nonce, 54000),
            Some((SocketAddrV4::new(Ipv4Addr::new(143, 89, 147, 100), 54111), 1200))
        );

        // Wrong nonce or private mapped IP rejected
        let mut bad_nonce = resp;
        bad_nonce[24] ^= 1;
        assert_eq!(parse_pcp_map_response(&bad_nonce, &nonce, 54000), None);
        resp[44..60].copy_from_slice(&Ipv4Addr::new(10, 0, 0, 1).to_ipv6_mapped().octets());
        assert_eq!(parse_pcp_map_response(&resp, &nonce, 54000), None);
    }

    #[test]
    fn ssdp_and_upnp_igd_xml_soap_parsing() {
        let ssdp = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=120\r\n\
            LOCATION: http://10.0.1.1:48952/rootDesc.xml\r\nSERVER: AsusWRT/4.1\r\n\r\n";
        let (desc_url, desc_sa) = parse_ssdp_location(ssdp).expect("valid ssdp location");
        assert_eq!(desc_sa, SocketAddrV4::new(Ipv4Addr::new(10, 0, 1, 1), 48952));

        // SSRF guard rejects public/loopback LOCATION hosts
        let ssdp_pub = "HTTP/1.1 200 OK\r\nLOCATION: http://8.8.8.8:80/evil.xml\r\n\r\n";
        assert!(parse_ssdp_location(ssdp_pub).is_none());
        let ssdp_lo = "HTTP/1.1 200 OK\r\nLOCATION: http://127.0.0.1:80/lo.xml\r\n\r\n";
        assert!(parse_ssdp_location(ssdp_lo).is_none());

        let xml = r#"<root><device><serviceList>
            <service>
                <serviceType>urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1</serviceType>
                <controlURL>/ctl/CmnIfCfg</controlURL>
            </service>
            <service>
                <serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType>
                <controlURL>/ctl/IPConn</controlURL>
            </service>
        </serviceList></device></root>"#;
        let (stype, ctrl_url, ctrl_sa) =
            parse_upnp_igd_control(xml, &desc_url).expect("parse wanip ctrl");
        assert_eq!(stype, "urn:schemas-upnp-org:service:WANIPConnection:1");
        assert_eq!(ctrl_url.as_str(), "http://10.0.1.1:48952/ctl/IPConn");
        assert_eq!(ctrl_sa, SocketAddrV4::new(Ipv4Addr::new(10, 0, 1, 1), 48952));

        let soap = r#"<s:Envelope><s:Body><u:GetExternalIPAddressResponse>
            <NewExternalIPAddress>143.89.147.100</NewExternalIPAddress>
        </u:GetExternalIPAddressResponse></s:Body></s:Envelope>"#;
        assert_eq!(
            parse_upnp_external_ip(soap),
            Some(Ipv4Addr::new(143, 89, 147, 100))
        );
    }
}

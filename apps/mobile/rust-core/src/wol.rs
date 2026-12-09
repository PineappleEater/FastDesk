//! Wake-on-LAN (WoL) 102-byte Magic Packet builder & UDP broadcaster.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

pub const WOL_MAGIC_PACKET_LEN: usize = 102;
pub const WOL_PORT_PRIMARY: u16 = 9;
pub const WOL_PORT_SECONDARY: u16 = 7;

/// Parse a MAC address string in colon (`AA:BB:CC:DD:EE:FF`), hyphen (`AA-BB-CC-DD-EE-FF`),
/// Cisco dot (`AABB.CCDD.EEFF`), or compact 12-hex (`AABBCCDDEEFF`) notation.
pub fn parse_mac_address(mac: &str) -> Result<[u8; 6], String> {
    let s = mac.trim();
    if s.is_empty() {
        return Err("MAC address cannot be empty".into());
    }
    let mut out = [0u8; 6];
    let has_colon = s.contains(':');
    let has_dash = s.contains('-');
    let has_dot = s.contains('.');

    if has_colon && !has_dash && !has_dot {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() != 6 {
            return Err(format!("invalid MAC address '{mac}'"));
        }
        for (i, part) in parts.into_iter().enumerate() {
            if part.is_empty() || part.len() > 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("invalid MAC octet '{part}' in '{mac}'"));
            }
            out[i] = u8::from_str_radix(part, 16)
                .map_err(|e| format!("invalid MAC hex '{mac}': {e}"))?;
        }
    } else if has_dash && !has_colon && !has_dot {
        let parts: Vec<&str> = s.split('-').collect();
        if parts.len() != 6 {
            return Err(format!("invalid MAC address '{mac}'"));
        }
        for (i, part) in parts.into_iter().enumerate() {
            if part.is_empty() || part.len() > 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("invalid MAC octet '{part}' in '{mac}'"));
            }
            out[i] = u8::from_str_radix(part, 16)
                .map_err(|e| format!("invalid MAC hex '{mac}': {e}"))?;
        }
    } else if has_dot && !has_colon && !has_dash {
        let parts: Vec<&str> = s.split('.').collect();
        if parts.len() != 3 {
            return Err(format!("invalid MAC address '{mac}'"));
        }
        for (i, part) in parts.into_iter().enumerate() {
            if part.len() != 4 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("invalid MAC group '{part}' in '{mac}'"));
            }
            out[i * 2] = u8::from_str_radix(&part[0..2], 16)
                .map_err(|e| format!("invalid MAC hex '{mac}': {e}"))?;
            out[i * 2 + 1] = u8::from_str_radix(&part[2..4], 16)
                .map_err(|e| format!("invalid MAC hex '{mac}': {e}"))?;
        }
    } else if !has_colon && !has_dash && !has_dot && s.len() == 12 {
        if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("invalid MAC hex '{mac}'"));
        }
        let raw = hex::decode(s).map_err(|e| format!("invalid MAC hex '{mac}': {e}"))?;
        out.copy_from_slice(&raw);
    } else {
        return Err(format!("invalid MAC address '{mac}'"));
    }

    if out == [0u8; 6] || out == [0xFFu8; 6] {
        return Err(format!(
            "all-zero or broadcast MAC address '{mac}' is not valid for Wake-on-LAN"
        ));
    }
    Ok(out)
}

/// Build the standard 102-byte Wake-on-LAN magic packet:
/// 6 bytes of `0xFF` followed by 16 repetitions of the 6-byte target MAC address.
pub fn build_magic_packet(mac_bytes: &[u8; 6]) -> [u8; WOL_MAGIC_PACKET_LEN] {
    let mut pkt = [0u8; WOL_MAGIC_PACKET_LEN];
    pkt[..6].fill(0xFF);
    for i in 0..16 {
        let off = 6 + i * 6;
        pkt[off..off + 6].copy_from_slice(mac_bytes);
    }
    pkt
}

/// Broadcast a 102-byte Wake-on-LAN magic packet over UDP.
///
/// - When `broadcast_addr` is `None` or empty, sends to `255.255.255.255:9` and `255.255.255.255:7`.
/// - When `broadcast_addr` is an IP (e.g. `"192.168.1.255"`), sends to `<ip>:9` and `<ip>:7`.
/// - When `broadcast_addr` includes a port (e.g. `"192.168.1.255:9"` or `"127.0.0.1:40009"`), sends directly to that socket address.
pub fn send_magic_packet(mac: &str, broadcast_addr: Option<&str>) -> Result<usize, String> {
    let mac_bytes = parse_mac_address(mac)?;
    let packet = build_magic_packet(&mac_bytes);

    let targets: Vec<SocketAddr> = match broadcast_addr.map(str::trim).filter(|s| !s.is_empty()) {
        None => vec![
            SocketAddr::from((Ipv4Addr::BROADCAST, WOL_PORT_PRIMARY)),
            SocketAddr::from((Ipv4Addr::BROADCAST, WOL_PORT_SECONDARY)),
        ],
        Some(raw) => {
            if let Ok(sa) = raw.parse::<SocketAddr>() {
                vec![sa]
            } else if let Ok(ip) = raw.parse::<IpAddr>() {
                vec![
                    SocketAddr::new(ip, WOL_PORT_PRIMARY),
                    SocketAddr::new(ip, WOL_PORT_SECONDARY),
                ]
            } else {
                return Err(format!("invalid broadcast address '{raw}'"));
            }
        }
    };

    let bind_addr = if targets.iter().all(|t| t.is_ipv6()) {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let sock = UdpSocket::bind(bind_addr).map_err(|e| format!("bind WoL UDP socket: {e}"))?;
    sock.set_broadcast(true)
        .map_err(|e| format!("enable SO_BROADCAST: {e}"))?;

    let mut total_sent = 0usize;
    let mut last_err: Option<String> = None;
    for target in targets {
        match sock.send_to(&packet, target) {
            Ok(n) => total_sent += n,
            Err(e) => last_err = Some(format!("send WoL to {target}: {e}")),
        }
    }

    if total_sent == 0 {
        Err(last_err.unwrap_or_else(|| "failed to send WoL magic packet".into()))
    } else {
        Ok(total_sent)
    }
}

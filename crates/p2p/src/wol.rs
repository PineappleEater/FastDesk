//! Wake-on-LAN (WOL) magic packet construction, transmission, and physical NIC MAC discovery.

use netdev::interface::types::InterfaceType;
use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};

const MAX_LOCAL_MACS: usize = 6;

/// Parse a MAC address string in common formats (`AA:BB:CC:DD:EE:FF`, `AA-BB-CC-DD-EE-FF`,
/// `AABB.CCDD.EEFF`, or `AABBCCDDEEFF`) into raw 6-byte form.
///
/// Rejects all-zero (`00:00:00:00:00:00`) and broadcast (`FF:FF:FF:FF:FF:FF`) addresses.
pub fn normalize_mac(raw: &str) -> Option<[u8; 6]> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }

    let mut out = [0u8; 6];
    let has_colon = s.contains(':');
    let has_dash = s.contains('-');
    let has_dot = s.contains('.');

    if has_colon && !has_dash && !has_dot {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() != 6 {
            return None;
        }
        for (i, part) in parts.into_iter().enumerate() {
            if part.is_empty() || part.len() > 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            out[i] = u8::from_str_radix(part, 16).ok()?;
        }
    } else if has_dash && !has_colon && !has_dot {
        let parts: Vec<&str> = s.split('-').collect();
        if parts.len() != 6 {
            return None;
        }
        for (i, part) in parts.into_iter().enumerate() {
            if part.is_empty() || part.len() > 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            out[i] = u8::from_str_radix(part, 16).ok()?;
        }
    } else if has_dot && !has_colon && !has_dash {
        let parts: Vec<&str> = s.split('.').collect();
        if parts.len() != 3 {
            return None;
        }
        for (i, part) in parts.into_iter().enumerate() {
            if part.len() != 4 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            out[i * 2] = u8::from_str_radix(&part[0..2], 16).ok()?;
            out[i * 2 + 1] = u8::from_str_radix(&part[2..4], 16).ok()?;
        }
    } else if !has_colon && !has_dash && !has_dot && s.len() == 12 {
        if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        for i in 0..6 {
            out[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
        }
    } else {
        return None;
    }

    if out == [0u8; 6] || out == [0xFFu8; 6] {
        return None;
    }

    Some(out)
}

/// Format a 6-byte MAC address as canonical uppercase colon-separated hex (`AA:BB:CC:DD:EE:FF`).
pub fn format_mac(bytes: &[u8; 6]) -> String {
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5]
    )
}

fn has_virtual_or_vpn_keyword(text: &str) -> bool {
    let s = text.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "utun",
        "wintun",
        "tap-windows",
        "wireguard",
        "tailscale",
        "corplink",
        "mihomo",
        "clash",
        "meta tunnel",
        "zerotier",
        "openvpn",
        "anyconnect",
        "globalprotect",
        "fortinet",
        "shadowrocket",
        "sing-box",
        "stash",
        "surge",
        "tunnel",
        "vpn",
        "hyper-v",
        "vethernet",
        "vmware",
        "virtualbox",
        "virtual",
        "wsl",
        "docker",
        "virbr",
        "veth",
        "vmnet",
        "awdl",
        "llw",
        "anpi",
        "bridge",
        "feth",
        "gif",
        "stf",
        "bluetooth",
        "npcap",
        "loopback",
        "ipsec",
    ];
    if PATTERNS.iter().any(|p| s.contains(p)) {
        return true;
    }
    s == "lo"
        || s == "lo0"
        || s.starts_with("tun")
        || s.starts_with("tap")
        || s.starts_with("ppp")
        || s.starts_with("wg")
        || s.starts_with("br-")
        || s.starts_with("ap")
}

fn iface_label(iface: &netdev::Interface) -> String {
    let mut parts = Vec::with_capacity(3);
    if !iface.name.is_empty() {
        parts.push(iface.name.as_str());
    }
    if let Some(ref f) = iface.friendly_name {
        if !f.is_empty() {
            parts.push(f.as_str());
        }
    }
    if let Some(ref d) = iface.description {
        if !d.is_empty() {
            parts.push(d.as_str());
        }
    }
    parts.join(" | ")
}

fn is_physical_nic_for_wol(iface: &netdev::Interface) -> bool {
    if iface.is_loopback() || iface.is_point_to_point() || iface.is_tun() {
        return false;
    }
    if matches!(
        iface.if_type,
        InterfaceType::Tunnel
            | InterfaceType::ProprietaryVirtual
            | InterfaceType::Loopback
            | InterfaceType::Ppp
            | InterfaceType::Bridge
    ) {
        return false;
    }
    if has_virtual_or_vpn_keyword(&iface_label(iface)) {
        return false;
    }
    true
}

fn nic_priority_score(iface: &netdev::Interface) -> u8 {
    let active_penalty = if iface.is_up() && (iface.is_running() || iface.is_oper_up()) {
        0u8
    } else if iface.is_up() {
        10u8
    } else {
        30u8
    };
    let gw_penalty = if iface
        .gateway
        .as_ref()
        .map(|g| !g.ipv4.is_empty())
        .unwrap_or(false)
    {
        0u8
    } else {
        15u8
    };
    let type_rank = match iface.if_type {
        InterfaceType::Ethernet | InterfaceType::GigabitEthernet | InterfaceType::FastEthernetT => {
            0
        }
        InterfaceType::Wireless80211 => 2,
        _ => {
            let n = iface.name.to_ascii_lowercase();
            if n == "en0" {
                1
            } else if n.starts_with("en") || n.starts_with("eth") || n.starts_with("wl") {
                3
            } else {
                8
            }
        }
    };
    active_penalty
        .saturating_add(gw_penalty)
        .saturating_add(type_rank)
}

/// Collect real non-zero, non-loopback physical NIC MAC addresses on the local host
/// (macOS, Windows, Linux), ranked by physical Ethernet/Wi-Fi priority, deduplicated,
/// and capped at 6 entries. Returns an empty `Vec` gracefully on failure and never panics.
pub fn collect_local_mac_addrs() -> Vec<String> {
    std::panic::catch_unwind(collect_local_mac_addrs_inner).unwrap_or_default()
}

fn collect_local_mac_addrs_inner() -> Vec<String> {
    let ifaces = netdev::interface::get_interfaces();
    let mut ranked: Vec<(u8, u32, String)> = Vec::new();

    for iface in &ifaces {
        if !is_physical_nic_for_wol(iface) {
            continue;
        }
        let Some(mac) = iface.mac_addr else {
            continue;
        };
        let octets = mac.octets();
        // Reject all-zero, broadcast, and multicast MAC addresses (bit 0 of first octet set).
        if octets == [0u8; 6] || octets == [0xFFu8; 6] || (octets[0] & 0x01) != 0 {
            continue;
        }
        ranked.push((nic_priority_score(iface), iface.index, format_mac(&octets)));
    }

    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (_, _, mac) in ranked {
        if seen.insert(mac.clone()) {
            out.push(mac);
            if out.len() >= MAX_LOCAL_MACS {
                break;
            }
        }
    }
    out
}

/// Collect directed IPv4 subnet broadcast addresses for active physical NICs so WOL reaches
/// physical LANs even when a VPN/TUN hijacks the default route.
fn local_physical_subnet_broadcasts() -> Vec<Ipv4Addr> {
    std::panic::catch_unwind(|| {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for iface in netdev::interface::get_interfaces() {
            if !iface.is_up() || !is_physical_nic_for_wol(&iface) {
                continue;
            }
            for net in &iface.ipv4 {
                let ip = net.addr();
                if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
                    continue;
                }
                let bcast = net.broadcast();
                if !bcast.is_unspecified()
                    && !bcast.is_loopback()
                    && bcast != Ipv4Addr::BROADCAST
                    && seen.insert(bcast)
                {
                    out.push(bcast);
                }
            }
        }
        out
    })
    .unwrap_or_default()
}

/// Build the standard 102-byte Wake-on-LAN Magic Packet (`6 x 0xFF` followed by `16 x MAC`).
pub fn build_magic_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut pkt = [0u8; 102];
    pkt[0..6].fill(0xFF);
    for i in 0..16 {
        let start = 6 + i * 6;
        pkt[start..start + 6].copy_from_slice(&mac);
    }
    pkt
}

/// Send Wake-on-LAN Magic Packets for `mac_str` over UDP broadcast (`255.255.255.255:9` and
/// `255.255.255.255:7`, active local subnet broadcasts, plus an optional custom `broadcast_addr`
/// as `IP` or `IP:PORT`). Returns the number of packets successfully transmitted.
pub fn send_magic_packet(mac_str: &str, broadcast_addr: Option<&str>) -> Result<usize, String> {
    let mac = normalize_mac(mac_str).ok_or_else(|| format!("invalid MAC address: {mac_str}"))?;
    let packet = build_magic_packet(mac);

    let mut targets: Vec<SocketAddr> = Vec::new();
    let mut seen: HashSet<SocketAddr> = HashSet::new();
    let mut push_target = |addr: SocketAddr| {
        if seen.insert(addr) {
            targets.push(addr);
        }
    };

    push_target(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, 9)));
    push_target(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, 7)));

    if let Some(raw_bcast) = broadcast_addr.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(sa) = raw_bcast.parse::<SocketAddr>() {
            push_target(sa);
        } else if let Ok(ip) = raw_bcast.parse::<Ipv4Addr>() {
            push_target(SocketAddr::V4(SocketAddrV4::new(ip, 9)));
            push_target(SocketAddr::V4(SocketAddrV4::new(ip, 7)));
        } else {
            return Err(format!("invalid broadcast address: {raw_bcast}"));
        }
    }

    for subnet_bcast in local_physical_subnet_broadcasts() {
        push_target(SocketAddr::V4(SocketAddrV4::new(subnet_bcast, 9)));
    }

    let sock = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)))
        .map_err(|e| format!("bind UDP socket for WOL failed: {e}"))?;
    sock.set_broadcast(true)
        .map_err(|e| format!("enable SO_BROADCAST failed: {e}"))?;

    let mut sent = 0usize;
    let mut last_err: Option<String> = None;
    for target in targets {
        match sock.send_to(&packet, target) {
            Ok(n) if n == packet.len() => sent += 1,
            Ok(n) => last_err = Some(format!("short WOL send to {target}: {n}/{}", packet.len())),
            Err(e) => last_err = Some(format!("WOL send to {target} failed: {e}")),
        }
    }

    if sent > 0 {
        Ok(sent)
    } else {
        Err(last_err.unwrap_or_else(|| "failed to send WOL magic packet".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn normalize_and_format_mac_formats() {
        let expected = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
        assert_eq!(normalize_mac("aa:bb:cc:dd:ee:ff"), Some(expected));
        assert_eq!(normalize_mac("AA:BB:CC:DD:EE:FF"), Some(expected));
        assert_eq!(normalize_mac("  aa-bb-cc-dd-ee-ff \n"), Some(expected));
        assert_eq!(normalize_mac("aabb.ccdd.eeff"), Some(expected));
        assert_eq!(normalize_mac("aabbccddeeff"), Some(expected));
        assert_eq!(
            normalize_mac("a:b:c:d:e:f"),
            Some([0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F])
        );
        assert_eq!(format_mac(&expected), "AA:BB:CC:DD:EE:FF");
        assert_eq!(
            format_mac(&[0x01, 0x02, 0x03, 0x0A, 0x0B, 0x0C]),
            "01:02:03:0A:0B:0C"
        );
    }

    #[test]
    fn normalize_mac_rejects_invalid_zero_and_broadcast() {
        assert_eq!(normalize_mac(""), None);
        assert_eq!(normalize_mac("00:00:00:00:00:00"), None);
        assert_eq!(normalize_mac("ff:ff:ff:ff:ff:ff"), None);
        assert_eq!(normalize_mac("FF-FF-FF-FF-FF-FF"), None);
        assert_eq!(normalize_mac("AA:BB:CC:DD:EE"), None);
        assert_eq!(normalize_mac("AA:BB:CC:DD:EE:FF:00"), None);
        assert_eq!(normalize_mac("AA:BB-CC:DD:EE:FF"), None);
        assert_eq!(normalize_mac("GG:BB:CC:DD:EE:FF"), None);
        assert_eq!(normalize_mac("12345"), None);
    }

    #[test]
    fn magic_packet_has_exact_102_byte_wol_layout() {
        let mac = [0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC];
        let pkt = build_magic_packet(mac);
        assert_eq!(pkt.len(), 102);
        assert_eq!(&pkt[0..6], &[0xFF; 6]);
        for i in 0..16 {
            let offset = 6 + i * 6;
            assert_eq!(&pkt[offset..offset + 6], &mac);
        }
    }

    #[test]
    fn send_magic_packet_delivers_exact_payload_and_validates_inputs() {
        assert!(send_magic_packet("not-a-mac", None).is_err());
        assert!(send_magic_packet("AA:BB:CC:DD:EE:FF", Some("bad-addr")).is_err());

        let recv = UdpSocket::bind("127.0.0.1:0").expect("bind local test udp socket");
        recv.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let target = recv.local_addr().unwrap().to_string();

        let sent = send_magic_packet("12-34-56-78-9a-bc", Some(&target)).expect("send wol");
        assert!(sent >= 1);

        let mut buf = [0u8; 256];
        let (n, _) = recv.recv_from(&mut buf).expect("receive wol packet");
        assert_eq!(n, 102);
        assert_eq!(&buf[..102], &build_magic_packet([0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC]));
    }

    #[test]
    fn collect_local_mac_addrs_is_valid_deduped_and_capped() {
        let macs = collect_local_mac_addrs();
        assert!(macs.len() <= MAX_LOCAL_MACS);
        let mut uniq = HashSet::new();
        for m in &macs {
            let parsed = normalize_mac(m).expect("collected MAC must be valid");
            assert_eq!(format_mac(&parsed), *m);
            assert_eq!(parsed[0] & 0x01, 0, "collected MAC must be unicast");
            assert!(uniq.insert(m.clone()), "collected MACs must be unique");
        }
    }
}

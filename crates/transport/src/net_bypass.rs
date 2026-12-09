//! Physical NIC enumeration and VPN/TUN bypass utilities.
//!
//! When corporate or proxy VPNs (e.g. CorpLink `utun5`, Clash/Mihomo `MihomoTun`,
//! Wintun/OpenVPN) hijack the system default route (`0.0.0.0/0` or `128.0.0.0/1`),
//! direct LAN/campus traffic and `iroh` P2P hole-punching get routed through slow
//! overseas VPN exits (e.g. `4 ms` campus -> `328 ms` VPN).
//!
//! This module discovers the active primary physical NIC (`en0`, `WLAN`, `eth0`, etc.)
//! and provides:
//! 1. `inspect_network_bypass()` for `iroh` `Endpoint` physical-interface binding.
//! 2. `connect_tcp_with_physical_bypass()` using `IP_BOUND_IF` (macOS),
//!    `IP_UNICAST_IF` (Windows), or `SO_BINDTODEVICE` (Linux) + physical source IP
//!    binding, with automatic fallback to default OS routing for VPN-only targets.

use netdev::interface::types::InterfaceType;
use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalNic {
    pub name: String,
    pub friendly_name: String,
    pub index: u32,
    pub ip: Ipv4Addr,
    pub prefix_len: u8,
    pub has_gateway: bool,
    pub score: u8,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkBypassReport {
    /// True when a non-Tailscale VPN / TUN adapter with an active IPv4 address is detected.
    pub vpn_active: bool,
    /// Human-readable names of detected VPN/TUN adapters (for logging/diagnostics).
    pub vpn_ifaces: Vec<String>,
    /// Best active physical IPv4 interface (preferring Ethernet/Wi-Fi with an IPv4 gateway).
    pub primary_nic: Option<PhysicalNic>,
    /// All usable active physical IPv4 interfaces sorted by preference.
    pub all_nics: Vec<PhysicalNic>,
}

/// Returns true if an IPv4 address is a usable host address on a physical interface
/// (excludes loopback, link-local, unspecified, multicast, Tailscale CGNAT 100.64/10,
/// and proxy TUN fake-IP 198.18/15).
pub fn is_usable_physical_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    if o[0] == 100 && (64..=127).contains(&o[1]) {
        return false;
    }
    if o[0] == 198 && (o[1] == 18 || o[1] == 19) {
        return false;
    }
    true
}

fn is_tailscale_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (64..=127).contains(&o[1])
}

fn has_vpn_or_virtual_keyword(text: &str) -> bool {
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
    // Exact/prefix short names common on Unix
    s == "lo"
        || s == "lo0"
        || s.starts_with("tun")
        || s.starts_with("tap")
        || s.starts_with("ppp")
        || s.starts_with("wg")
        || s.starts_with("br-")
        || s.starts_with("ap")
}

fn iface_combined_label(iface: &netdev::Interface) -> String {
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

fn is_tailscale_iface(iface: &netdev::Interface) -> bool {
    let label = iface_combined_label(iface).to_ascii_lowercase();
    if label.contains("tailscale") {
        return true;
    }
    !iface.ipv4.is_empty() && iface.ipv4.iter().all(|n| is_tailscale_ipv4(n.addr()))
}

fn is_active_hijacking_vpn(iface: &netdev::Interface) -> bool {
    if !iface.is_up() || iface.is_loopback() || is_tailscale_iface(iface) {
        return false;
    }
    // Must carry at least one non-loopback, non-link-local IPv4 (idle/unassigned utun0/utun1 do not hijack routes)
    let has_routable_v4 = iface
        .ipv4
        .iter()
        .any(|n| !n.addr().is_loopback() && !n.addr().is_link_local() && !n.addr().is_unspecified());
    if !has_routable_v4 {
        return false;
    }
    let label = iface_combined_label(iface).to_ascii_lowercase();
    let is_tun_type = iface.is_tun()
        || iface.is_point_to_point()
        || matches!(
            iface.if_type,
            InterfaceType::Tunnel | InterfaceType::ProprietaryVirtual | InterfaceType::Ppp
        );
    let is_vpn_named = [
        "utun",
        "tun",
        "tap",
        "wintun",
        "corplink",
        "mihomo",
        "clash",
        "meta tunnel",
        "wireguard",
        "openvpn",
        "anyconnect",
        "globalprotect",
        "vpn",
        "tunnel",
        "stash",
        "surge",
        "sing-box",
        "zerotier",
        "ppp",
        "ipsec",
    ]
    .iter()
    .any(|k| label.contains(k));
    is_tun_type || is_vpn_named
}

fn is_physical_candidate(iface: &netdev::Interface) -> bool {
    if !iface.is_up() || iface.is_loopback() || iface.is_point_to_point() || iface.is_tun() {
        return false;
    }
    if !(iface.is_running() || iface.is_oper_up()) {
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
    let label = iface_combined_label(iface);
    if has_vpn_or_virtual_keyword(&label) {
        return false;
    }
    true
}

fn physical_rank_score(iface: &netdev::Interface, has_gateway: bool) -> u8 {
    let gw_penalty = if has_gateway { 0u8 } else { 20u8 };
    let type_rank = match iface.if_type {
        InterfaceType::Ethernet | InterfaceType::GigabitEthernet | InterfaceType::FastEthernetT => 0,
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
    gw_penalty.saturating_add(type_rank)
}

/// Inspect active OS network interfaces to determine whether a VPN/TUN is active
/// and identify the primary physical IPv4 interface for direct bypass.
pub fn inspect_network_bypass() -> NetworkBypassReport {
    let ifaces = netdev::interface::get_interfaces();
    let mut vpn_ifaces = Vec::new();
    let mut all_nics = Vec::new();

    for iface in &ifaces {
        if is_active_hijacking_vpn(iface) {
            let tag = iface
                .friendly_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(iface.name.as_str());
            let ip_s = iface
                .ipv4
                .first()
                .map(|n| n.addr().to_string())
                .unwrap_or_default();
            vpn_ifaces.push(if ip_s.is_empty() {
                tag.to_string()
            } else {
                format!("{tag} ({ip_s})")
            });
            continue;
        }
        if !is_physical_candidate(iface) {
            continue;
        }
        let has_gateway = iface
            .gateway
            .as_ref()
            .map(|g| !g.ipv4.is_empty())
            .unwrap_or(false);
        let score = physical_rank_score(iface, has_gateway);
        for net in &iface.ipv4 {
            let ip = net.addr();
            if !is_usable_physical_ipv4(ip) {
                continue;
            }
            all_nics.push(PhysicalNic {
                name: iface.name.clone(),
                friendly_name: iface
                    .friendly_name
                    .clone()
                    .unwrap_or_else(|| iface.name.clone()),
                index: iface.index,
                ip,
                prefix_len: net.prefix_len(),
                has_gateway,
                score,
            });
        }
    }

    all_nics.sort_by_key(|n| (n.score, n.index, n.ip));
    all_nics.dedup_by_key(|n| n.ip);
    let primary_nic = all_nics.first().cloned();
    NetworkBypassReport {
        vpn_active: !vpn_ifaces.is_empty(),
        vpn_ifaces,
        primary_nic,
        all_nics,
    }
}

fn apply_interface_binding(sock: &Socket, nic: &PhysicalNic) -> io::Result<()> {
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    {
        if let Some(idx) = std::num::NonZeroU32::new(nic.index) {
            sock.bind_device_by_index_v4(Some(idx))?;
        }
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::io::AsRawSocket;
        const IPPROTO_IP_WIN: i32 = 0;
        const IP_UNICAST_IF_WIN: i32 = 31;
        #[link(name = "ws2_32")]
        extern "system" {
            fn setsockopt(
                s: usize,
                level: i32,
                optname: i32,
                optval: *const u8,
                optlen: i32,
            ) -> i32;
        }
        if nic.index > 0 {
            let idx_be = nic.index.to_be();
            unsafe {
                let _ = setsockopt(
                    sock.as_raw_socket() as usize,
                    IPPROTO_IP_WIN,
                    IP_UNICAST_IF_WIN,
                    (&idx_be as *const u32).cast::<u8>(),
                    std::mem::size_of::<u32>() as i32,
                );
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // SO_BINDTODEVICE requires CAP_NET_RAW on older kernels; ignore EPERM and rely on source IP bind.
        let _ = sock.bind_device(Some(nic.name.as_bytes()));
    }

    Ok(())
}

/// Bind an IPv4 `socket2::Socket` to a specific physical network interface so packets
/// bypass VPN/TUN default routes (`IP_BOUND_IF` on macOS, `IP_UNICAST_IF` on Windows,
/// `SO_BINDTODEVICE` on Linux) and bind source IP to `nic.ip:0`.
pub fn bind_socket_to_physical_nic(sock: &Socket, nic: &PhysicalNic) -> io::Result<()> {
    apply_interface_binding(sock, nic)?;
    let local = SockAddr::from(SocketAddrV4::new(nic.ip, 0));
    sock.bind(&local)
}

/// Bind a non-blocking IPv4 UDP socket optionally pinned to a physical NIC so STUN
/// probes bypass VPN/TUN default routes and reserve a reusable local UDP port.
pub fn bind_udp_with_physical_bypass(
    bind_ip: Ipv4Addr,
    nic: Option<&PhysicalNic>,
) -> io::Result<std::net::UdpSocket> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    if let Some(physical) = nic {
        apply_interface_binding(&sock, physical)?;
    }
    let local = SockAddr::from(SocketAddrV4::new(bind_ip, 0));
    sock.bind(&local)?;
    sock.set_nonblocking(true)?;
    Ok(std::net::UdpSocket::from(sock))
}

/// Connect TCP to `addr`, bypassing active VPN/TUN interfaces via the primary physical NIC
/// for non-loopback, non-Tailscale IPv4 targets. If the physical-NIC attempt fails
/// (for instance, a peer reachable only inside the VPN), transparently falls back to
/// default OS routing.
pub fn connect_tcp_with_physical_bypass(
    addr: SocketAddr,
    timeout: Duration,
) -> io::Result<TcpStream> {
    let should_bypass = match addr.ip() {
        IpAddr::V4(v4) => !v4.is_loopback() && !is_tailscale_ipv4(v4),
        IpAddr::V6(_) => false,
    };

    if should_bypass {
        let report = inspect_network_bypass();
        if report.vpn_active {
            if let Some(nic) = report.primary_nic {
                if let Ok(sock) = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)) {
                    if bind_socket_to_physical_nic(&sock, &nic).is_ok() {
                        let fast_timeout = timeout.min(Duration::from_millis(450));
                        if sock.connect_timeout(&SockAddr::from(addr), fast_timeout).is_ok() {
                            return Ok(TcpStream::from(sock));
                        }
                    }
                }
            }
        }
    }

    TcpStream::connect_timeout(&addr, timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_vpn_and_virtual_keywords() {
        assert!(has_vpn_or_virtual_keyword("utun5"));
        assert!(has_vpn_or_virtual_keyword("本地连接 6 | CorpLink Tunnel"));
        assert!(has_vpn_or_virtual_keyword("MihomoTun | Meta Tunnel"));
        assert!(has_vpn_or_virtual_keyword("Tailscale | Tailscale Tunnel"));
        assert!(has_vpn_or_virtual_keyword("vEthernet (WSL)"));
        assert!(!has_vpn_or_virtual_keyword("en0"));
        assert!(!has_vpn_or_virtual_keyword(
            "WLAN | Intel(R) Wi-Fi 7 BE200 320MHz"
        ));
        assert!(!has_vpn_or_virtual_keyword(
            "以太网 | Realtek PCIe 2.5GbE Family Controller"
        ));
    }

    #[test]
    fn usable_physical_ipv4_excludes_special_ranges() {
        assert!(is_usable_physical_ipv4(Ipv4Addr::new(10, 79, 64, 177)));
        assert!(is_usable_physical_ipv4(Ipv4Addr::new(192, 168, 1, 20)));
        assert!(!is_usable_physical_ipv4(Ipv4Addr::new(127, 0, 0, 1)));
        assert!(!is_usable_physical_ipv4(Ipv4Addr::new(169, 254, 10, 1)));
        assert!(!is_usable_physical_ipv4(Ipv4Addr::new(100, 126, 239, 125)));
        assert!(!is_usable_physical_ipv4(Ipv4Addr::new(198, 18, 0, 1)));
    }

    #[test]
    fn inspect_network_bypass_returns_valid_report() {
        let rep = inspect_network_bypass();
        if let Some(ref nic) = rep.primary_nic {
            assert!(is_usable_physical_ipv4(nic.ip));
            assert!(nic.index > 0);
        }
    }
}

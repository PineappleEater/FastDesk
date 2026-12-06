use fastdesk_proto::{OsKind, PeerDevice};
use serde::Deserialize;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Debug, Deserialize)]
struct TsStatus {
    #[serde(rename = "Self")]
    self_node: Option<TsNode>,
    #[serde(rename = "Peer")]
    peer: Option<std::collections::HashMap<String, TsNode>>,
}

#[derive(Debug, Deserialize)]
struct TsNode {
    #[serde(rename = "ID")]
    id: Option<String>,
    #[serde(rename = "HostName")]
    host_name: Option<String>,
    #[serde(rename = "OS")]
    os: Option<String>,
    #[serde(rename = "TailscaleIPs")]
    ips: Option<Vec<String>>,
    #[serde(rename = "Online")]
    online: Option<bool>,
    #[serde(rename = "CurAddr")]
    cur_addr: Option<String>,
    #[serde(rename = "Relay")]
    relay: Option<String>,
}

fn is_private_ipv4_addr(addr: &str) -> bool {
    let ip_part = addr
        .rsplit_once(':')
        .map(|(h, _)| h)
        .unwrap_or(addr)
        .trim_matches(['[', ']']);
    if let Ok(v4) = ip_part.parse::<Ipv4Addr>() {
        return v4.is_private() || v4.is_loopback() || v4.is_link_local();
    }
    false
}

/// Classify Tailscale peer link path ("offline" | "local" | "lan" | "direct" | "relay").
pub fn classify_link_mode(
    online: bool,
    is_self: bool,
    cur_addr: Option<&str>,
    relay: Option<&str>,
) -> String {
    if !online {
        return "offline".into();
    }
    if is_self {
        return "local".into();
    }
    if let Some(addr) = cur_addr.map(str::trim).filter(|s| !s.is_empty()) {
        if is_private_ipv4_addr(addr) {
            return "lan".into();
        }
        return "direct".into();
    }
    if relay.map(str::trim).filter(|s| !s.is_empty()).is_some() {
        return "relay".into();
    }
    "direct".into()
}

fn parse_os(s: &str) -> OsKind {
    match s.to_lowercase().as_str() {
        "macos" | "darwin" => OsKind::MacOS,
        "windows" => OsKind::Windows,
        "linux" => OsKind::Linux,
        _ => OsKind::Unknown,
    }
}

/// Decode Moonlight/Apollo ServerCodecModeSupport bitmask into a concise label.
pub fn summarize_codec_mask(mask: u32) -> String {
    let mut tags = Vec::new();
    if mask & 0x100000 != 0 {
        tags.push("HEVC 10-bit 4:4:4");
    } else if mask & 0x080000 != 0 {
        tags.push("HEVC 8-bit 4:4:4");
    } else if mask & 0x000200 != 0 {
        tags.push("HEVC 10-bit");
    } else if mask & 0x000100 != 0 {
        tags.push("HEVC");
    }
    if mask & 0x020000 != 0 {
        tags.push("AV1 10-bit");
    }
    if tags.is_empty() {
        "H.264".into()
    } else {
        tags.join(" · ")
    }
}

/// Lightweight direct TCP HTTP probe against Apollo `/serverinfo` (bypasses system proxy).
/// Returns `(media_port, codec_summary, tcp_connect_rtt_ms)`.
pub fn probe_apollo(ip: &str, ports: &[u16]) -> Option<(u16, String, u32)> {
    for &port in ports {
        let addr: SocketAddr = format!("{ip}:{port}").parse().ok()?;
        let t0 = Instant::now();
        let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(600)) else {
            continue;
        };
        let rtt_ms = (t0.elapsed().as_millis() as u32).max(1);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        let req = format!(
            "GET /serverinfo HTTP/1.1\r\nHost: {ip}:{port}\r\nConnection: close\r\n\r\n"
        );
        if stream.write_all(req.as_bytes()).is_err() {
            continue;
        }
        let mut resp = String::new();
        let _ = stream.read_to_string(&mut resp);
        if resp.contains("status_code=\"200\"") {
            let mask = extract_xml_tag(&resp, "ServerCodecModeSupport")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);
            return Some((port, summarize_codec_mask(mask), rtt_ms));
        }
    }
    None
}

fn extract_xml_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(&xml[start..end])
}

fn run_tailscale_status_json() -> Option<TsStatus> {
    let candidates = ["tailscale", "/usr/local/bin/tailscale", "/opt/homebrew/bin/tailscale"];
    for bin in candidates {
        if let Ok(out) = Command::new(bin).args(["status", "--json"]).output() {
            if out.status.success() {
                if let Ok(st) = serde_json::from_slice::<TsStatus>(&out.stdout) {
                    return Some(st);
                }
            }
        }
    }
    None
}

/// Read local node's preferred DERP relay region (e.g. `("default", true)`).
pub fn get_tailscale_relay_summary() -> (String, bool) {
    let Some(st) = run_tailscale_status_json() else {
        return ("default".into(), false);
    };
    let region = st
        .self_node
        .and_then(|n| n.relay)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default".into());
    (region, true)
}

/// Discover desktop peers via local Tailscale CLI (non-fatal if Tailscale is absent).
pub fn discover_tailscale_peers() -> Vec<PeerDevice> {
    let Some(status) = run_tailscale_status_json() else {
        return Vec::new();
    };

    let mut devices = Vec::new();
    let mut push_node = |node: TsNode, is_self: bool| {
        let os = parse_os(node.os.as_deref().unwrap_or(""));
        if !matches!(os, OsKind::MacOS | OsKind::Windows) {
            return;
        }
        let ip = node
            .ips
            .as_ref()
            .and_then(|v| v.iter().find(|s| !s.contains(':')))
            .cloned()
            .unwrap_or_default();
        if ip.is_empty() {
            return;
        }
        let online = is_self || node.online.unwrap_or(false);
        let relay_region = node
            .relay
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("default")
            .to_string();
        let link_mode = classify_link_mode(
            online,
            is_self,
            node.cur_addr.as_deref(),
            node.relay.as_deref(),
        );

        let (apollo_ready, media_port, codec_summary, rtt_ms) = if online && !is_self {
            match probe_apollo(&ip, &[27989, 47989]) {
                Some((p, codecs, rtt)) => (true, p, codecs, Some(rtt)),
                None => (false, 27989, "未检测到媒体服务".into(), None),
            }
        } else if is_self {
            (
                false,
                27989,
                match os {
                    OsKind::MacOS => "macOS 本机 · HEVC 10-bit 4:4:4".into(),
                    OsKind::Windows => "Windows 本机 · HEVC 10-bit 4:4:4".into(),
                    _ => "本机 · HEVC 10-bit 4:4:4".into(),
                },
                Some(1),
            )
        } else {
            (false, 27989, "离线".into(), None)
        };

        devices.push(PeerDevice {
            id: node.id.unwrap_or_else(|| ip.clone()),
            name: node.host_name.unwrap_or_else(|| ip.clone()),
            os,
            ip,
            media_port,
            sidecar_port: 27995,
            online,
            is_self,
            apollo_ready,
            codec_summary,
            transport_kind: "Tailscale".into(),
            link_mode,
            relay_region,
            rtt_ms,
            endpoint_id: None,
            direct_addrs: Vec::new(),
            relay_url: None,
            ssh_user: None,
        });
    };

    if let Some(peers) = status.peer {
        for (_, node) in peers {
            push_node(node, false);
        }
    }
    if let Some(self_node) = status.self_node {
        push_node(self_node, true);
    }

    // Sort: online remote ready hosts first, then online, then self, then offline
    devices.sort_by(|a, b| {
        let rank = |d: &PeerDevice| -> u8 {
            if !d.is_self && d.apollo_ready {
                0
            } else if !d.is_self && d.online {
                1
            } else if d.is_self {
                2
            } else {
                3
            }
        };
        rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name))
    });

    devices
}

/// Merge zero-knowledge P2P / LAN discovered peers with optional Tailscale peers.
/// Deduplicates by device ID or hostname and prefers active P2P/LAN paths.
pub fn merge_discovered_peers(
    p2p_peers: Vec<PeerDevice>,
    tailscale_peers: Vec<PeerDevice>,
) -> Vec<PeerDevice> {
    let mut out = p2p_peers;
    let mut seen_names: std::collections::HashSet<String> =
        out.iter().map(|d| d.name.to_lowercase()).collect();

    for ts in tailscale_peers {
        let norm = ts.name.to_lowercase();
        if !ts.is_self && seen_names.contains(&norm) {
            continue;
        }
        seen_names.insert(norm);
        out.push(ts);
    }

    out.sort_by(|a, b| {
        let rank = |d: &PeerDevice| -> u8 {
            if !d.is_self && d.apollo_ready {
                0
            } else if !d.is_self && d.online {
                1
            } else if d.is_self {
                2
            } else {
                3
            }
        };
        rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_rtx5090_codec_mask() {
        let s = summarize_codec_mask(2032385);
        assert!(s.contains("HEVC 10-bit 4:4:4"));
        assert!(s.contains("AV1 10-bit"));
    }

    #[test]
    fn classifies_lan_direct_and_relay_links() {
        assert_eq!(classify_link_mode(false, false, Some("198.51.100.1:1"), Some("default")), "offline");
        assert_eq!(classify_link_mode(true, true, None, Some("default")), "local");
        assert_eq!(classify_link_mode(true, false, Some("192.168.1.20:41641"), Some("default")), "lan");
        assert_eq!(classify_link_mode(true, false, Some("203.0.113.100:41641"), Some("default")), "direct");
        assert_eq!(classify_link_mode(true, false, None, Some("default")), "relay");
    }

    #[test]
    fn merge_prefers_p2p_over_tailscale_duplicate() {
        let p2p = vec![PeerDevice {
            id: "ep123".into(),
            name: "laptop-rog".into(),
            os: OsKind::Windows,
            ip: "ep123".into(),
            media_port: 27989,
            sidecar_port: 27995,
            online: true,
            is_self: false,
            apollo_ready: true,
            codec_summary: "HEVC 10-bit 4:4:4".into(),
            transport_kind: "P2P".into(),
            link_mode: "lan".into(),
            relay_region: "default".into(),
            rtt_ms: Some(1),
            endpoint_id: Some("ep123".into()),
            direct_addrs: vec![],
            relay_url: None,
            ssh_user: None,
        }];
        let ts = vec![PeerDevice {
            id: "ts1".into(),
            name: "LAPTOP-ROG".into(),
            os: OsKind::Windows,
            ip: "100.64.1.2".into(),
            media_port: 27989,
            sidecar_port: 27995,
            online: true,
            is_self: false,
            apollo_ready: true,
            codec_summary: "HEVC".into(),
            transport_kind: "Tailscale".into(),
            link_mode: "direct".into(),
            relay_region: "default".into(),
            rtt_ms: Some(12),
            endpoint_id: None,
            direct_addrs: vec![],
            relay_url: None,
            ssh_user: None,
        }];
        let merged = merge_discovered_peers(p2p, ts);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].transport_kind, "P2P");
    }
}

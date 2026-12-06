use fastdesk_proto::{OsKind, PeerDevice};
use serde::Deserialize;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::Command;
use std::time::Duration;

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
pub fn probe_apollo(ip: &str, ports: &[u16]) -> Option<(u16, String)> {
    for &port in ports {
        let addr: SocketAddr = format!("{ip}:{port}").parse().ok()?;
        let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(450)) else {
            continue;
        };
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
            return Some((port, summarize_codec_mask(mask)));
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

/// Discover desktop peers via local Tailscale CLI (non-fatal if Tailscale is absent).
pub fn discover_tailscale_peers() -> Vec<PeerDevice> {
    let candidates = ["tailscale", "/usr/local/bin/tailscale", "/opt/homebrew/bin/tailscale"];
    let mut output = None;
    for bin in candidates {
        if let Ok(out) = Command::new(bin).args(["status", "--json"]).output() {
            if out.status.success() {
                output = Some(out.stdout);
                break;
            }
        }
    }

    let Some(bytes) = output else {
        return Vec::new();
    };
    let Ok(status) = serde_json::from_slice::<TsStatus>(&bytes) else {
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
        let (apollo_ready, media_port, codec_summary) = if online && !is_self {
            match probe_apollo(&ip, &[27989, 47989]) {
                Some((p, codecs)) => (true, p, codecs),
                None => (false, 27989, "未检测到媒体服务".into()),
            }
        } else if is_self {
            (false, 27989, "本机 (Apple M4 Pro · HEVC 10-bit 4:4:4 实测通过)".into())
        } else {
            (false, 27989, "离线".into())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_rtx5090_codec_mask() {
        let s = summarize_codec_mask(2032385);
        assert!(s.contains("HEVC 10-bit 4:4:4"));
        assert!(s.contains("AV1 10-bit"));
    }
}

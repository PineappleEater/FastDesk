use fastdesk_proto::{OsKind, PeerDevice, RouteCandidate, RouteKind};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub mod net_bypass;

#[derive(Debug, Clone, Deserialize)]
struct TsStatus {
    #[serde(rename = "Self")]
    self_node: Option<TsNode>,
    #[serde(rename = "Peer")]
    peer: Option<std::collections::HashMap<String, TsNode>>,
}

#[derive(Debug, Clone, Deserialize)]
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
    #[serde(rename = "Active")]
    active: Option<bool>,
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

/// Returns true if an IPv4 is a candidate for direct LAN/campus TCP probing
/// (excludes loopback, link-local, Tailscale CGNAT 100.64/10, and Clash/Mihomo fake-IP 198.18/15).
pub fn is_lan_probe_candidate_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    // Exclude Tailscale CGNAT 100.64.0.0/10
    if o[0] == 100 && (64..=127).contains(&o[1]) {
        return false;
    }
    // Exclude proxy TUN / benchmark range 198.18.0.0/15 (MihomoTun, Clash, etc.)
    if o[0] == 198 && (o[1] == 18 || o[1] == 19) {
        return false;
    }
    ip.is_private()
}

/// Fast concurrent TCP probe over private IPv4 addresses advertised by a peer to find a true low-latency
/// LAN/campus direct route. Rejects slow VPN overlay addresses (`> 45 ms`) so enterprise VPN tunnels
/// are never misclassified as LAN.
fn extract_xml_tag_value(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = xml.find(&open)? + open.len();
    let e = xml[s..].find(&close)? + s;
    Some(xml[s..e].trim().to_string())
}

fn normalize_host_label(s: &str) -> String {
    let trimmed = s.trim();
    let no_local = trimmed
        .strip_suffix(".local")
        .or_else(|| trimmed.strip_suffix(".LOCAL"))
        .unwrap_or(trimmed);
    no_local.to_ascii_lowercase()
}

/// Probe candidate LAN/campus IPv4 addresses directly on TCP `media_port` and confirm `/serverinfo`.
/// Optionally validates expected peer hostname and excludes local interface IPv4 addresses to prevent
/// RFC1918 IP collisions from hijacking Auto route selection to a different host.
pub fn probe_fast_lan_candidate(
    direct_addrs: &[String],
    media_port: u16,
    sidecar_port: u16,
) -> RouteCandidate {
    probe_fast_lan_candidate_verified(direct_addrs, media_port, sidecar_port, None, &[])
}

fn extract_json_string_field(json_str: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let idx = json_str.find(&needle)?;
    let rest = &json_str[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    let quote_start = after_colon.strip_prefix('"')?;
    let end = quote_start.find('"')?;
    Some(quote_start[..end].to_string())
}

fn probe_tcp_http_endpoint(
    ip: Ipv4Addr,
    port: u16,
    path: &str,
    timeout_ms: u64,
) -> Option<(u32, String)> {
    let sa = SocketAddr::from((ip, port));
    let t0 = Instant::now();
    // Must probe using the OS default routing table (same path as moonlight-common-c).
    // Bypassing an active VPN/Clash TUN here creates a false positive for raw LanDirect
    // that steals Auto selection from FastDesk P2P (which DOES bypass VPN TUN end-to-end).
    let mut stream =
        std::net::TcpStream::connect_timeout(&sa, Duration::from_millis(timeout_ms)).ok()?;
    let ms = (t0.elapsed().as_millis() as u32).max(1);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(220)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(220)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: {ip}:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = String::new();
    let _ = stream.take(16 * 1024).read_to_string(&mut resp);
    Some((ms, resp))
}

fn hostname_matches_expected(actual: Option<String>, expected: Option<&str>) -> bool {
    let Some(exp) = expected else {
        return true;
    };
    let Some(raw) = actual else {
        return true;
    };
    let norm = normalize_host_label(&raw);
    norm.is_empty() || norm == exp
}

pub fn probe_fast_lan_candidate_verified(
    direct_addrs: &[String],
    media_port: u16,
    sidecar_port: u16,
    expected_hostname: Option<&str>,
    exclude_ips: &[Ipv4Addr],
) -> RouteCandidate {
    let expected_norm = expected_hostname
        .map(normalize_host_label)
        .filter(|s| !s.is_empty());
    let mut ips: Vec<Ipv4Addr> = Vec::new();
    for raw in direct_addrs {
        let host = raw
            .rsplit_once(':')
            .map(|(h, _)| h)
            .unwrap_or(raw)
            .trim()
            .trim_matches(['[', ']']);
        if let Ok(v4) = host.parse::<Ipv4Addr>() {
            if is_lan_probe_candidate_ipv4(v4)
                && !exclude_ips.contains(&v4)
                && !ips.contains(&v4)
            {
                ips.push(v4);
            }
        }
    }

    if ips.is_empty() {
        return RouteCandidate {
            id: "lan_direct".into(),
            kind: RouteKind::LanDirect,
            label: "局域网直连".into(),
            target: String::new(),
            detail: "未发现同网段局域网地址".into(),
            link_mode: "lan".into(),
            available: false,
            rtt_ms: None,
            media_port,
            sidecar_port,
            relay_url: None,
            relay_region: String::new(),
            direct_addrs: Vec::new(),
        };
    }

    let handles: Vec<_> = ips
        .into_iter()
        .take(6)
        .map(|ip| {
            let exp_clone = expected_norm.clone();
            std::thread::spawn(move || {
                if let Some((ms, resp)) = probe_tcp_http_endpoint(ip, media_port, "/serverinfo", 240)
                {
                    if resp.contains("status_code=\"200\"")
                        && hostname_matches_expected(
                            extract_xml_tag_value(&resp, "hostname"),
                            exp_clone.as_deref(),
                        )
                    {
                        return Some((ip, ms, media_port));
                    }
                }
                if sidecar_port > 0 && sidecar_port != media_port {
                    if let Some((ms, resp)) =
                        probe_tcp_http_endpoint(ip, sidecar_port, "/v1/health", 200)
                    {
                        if resp.contains("\"ok\":true")
                            && hostname_matches_expected(
                                extract_json_string_field(&resp, "hostname"),
                                exp_clone.as_deref(),
                            )
                        {
                            return Some((ip, ms, sidecar_port));
                        }
                    }
                }
                None
            })
        })
        .collect();

    let mut best: Option<(Ipv4Addr, u32, u16)> = None;
    let mut saw_slow_vpn = false;
    for h in handles {
        if let Ok(Some((ip, ms, probe_port))) = h.join() {
            if ms <= 45 {
                if best.map(|(_, bms, _)| ms < bms).unwrap_or(true) {
                    best = Some((ip, ms, probe_port));
                }
            } else {
                saw_slow_vpn = true;
            }
        }
    }

    if let Some((ip, ms, probe_port)) = best {
        RouteCandidate {
            id: "lan_direct".into(),
            kind: RouteKind::LanDirect,
            label: "局域网直连".into(),
            target: ip.to_string(),
            detail: format!("{ip}:{probe_port} · 裸直连零隧道开销"),
            link_mode: "lan".into(),
            available: true,
            rtt_ms: Some(ms),
            media_port,
            sidecar_port,
            relay_url: None,
            relay_region: "lan-direct".into(),
            direct_addrs: vec![format!("{ip}:{media_port}")],
        }
    } else {
        let vpn_hijack = net_bypass::inspect_network_bypass().vpn_active;
        RouteCandidate {
            id: "lan_direct".into(),
            kind: RouteKind::LanDirect,
            label: "局域网直连".into(),
            target: String::new(),
            detail: if saw_slow_vpn {
                "跨子网隔离（仅检测到高延迟 VPN 虚拟网）".into()
            } else if vpn_hijack {
                "局域网受代理/VPN 虚拟网卡接管，已交由 P2P 物理网卡直连".into()
            } else {
                "跨子网或被路由器隔离".into()
            },
            link_mode: "lan".into(),
            available: false,
            rtt_ms: None,
            media_port,
            sidecar_port,
            relay_url: None,
            relay_region: String::new(),
            direct_addrs: Vec::new(),
        }
    }
}

/// Classify Tailscale peer link path ("offline" | "local" | "lan" | "direct" | "relay").
pub fn classify_link_mode(
    online: bool,
    is_self: bool,
    cur_addr: Option<&str>,
    relay: Option<&str>,
) -> String {
    classify_link_mode_with_rtt(online, is_self, cur_addr, relay, None)
}

pub fn classify_link_mode_with_rtt(
    online: bool,
    is_self: bool,
    cur_addr: Option<&str>,
    relay: Option<&str>,
    rtt_ms: Option<u32>,
) -> String {
    classify_tailscale_link(online, is_self, true, cur_addr, relay, rtt_ms)
}

/// Truth-aware Tailscale link classifier:
/// - Tailscale clears `CurAddr` when a peer is merely idle (`active == false`), while always keeping
///   the peer's home `Relay` region populated. Idle peers must NOT be mislabeled as `"relay"`.
/// - Private RFC-1918 addresses with low RTT (`<= 25ms`) are `"lan"`; public/routed direct paths
///   and high-RTT private overlays are `"direct"`.
pub fn classify_tailscale_link(
    online: bool,
    is_self: bool,
    active: bool,
    cur_addr: Option<&str>,
    relay: Option<&str>,
    rtt_ms: Option<u32>,
) -> String {
    if !online {
        return "offline".into();
    }
    if is_self {
        return "local".into();
    }
    if let Some(addr) = cur_addr.map(str::trim).filter(|s| !s.is_empty()) {
        if is_private_ipv4_addr(addr) {
            if rtt_ms.map(|ms| ms > 25).unwrap_or(false) {
                return "direct".into();
            }
            return "lan".into();
        }
        return "direct".into();
    }
    if active && relay.map(str::trim).filter(|s| !s.is_empty()).is_some() {
        return "relay".into();
    }
    "direct".into()
}

/// Query fresh Tailscale live state for a specific peer by IP or hostname (returns `(link_mode, cur_addr, relay_region)`).
pub fn inspect_live_tailscale_peer(
    ip_or_name: &str,
    rtt_ms: Option<u32>,
) -> Option<(String, Option<String>, String)> {
    // Use a short 110ms TTL (< 120ms post-wakeup sleep) so concurrent peer probes coalesce
    // into a single invisible `tailscale status --json` call while still seeing fresh CurAddr.
    let status = run_tailscale_status_json_cached(Duration::from_millis(110))?;
    let needle = ip_or_name.trim().to_lowercase();
    for (_, node) in status.peer? {
        let name_match = node
            .host_name
            .as_deref()
            .map(|h| h.to_lowercase() == needle)
            .unwrap_or(false);
        let ip_match = node
            .ips
            .as_ref()
            .map(|ips| ips.iter().any(|x| x.to_lowercase() == needle))
            .unwrap_or(false);
        if name_match || ip_match {
            let online = node.online.unwrap_or(false);
            let active = node.active.unwrap_or(false);
            let cur = node
                .cur_addr
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let relay_region = node
                .relay
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("")
                .to_string();
            let mode = classify_tailscale_link(
                online,
                false,
                active,
                cur.as_deref(),
                node.relay.as_deref(),
                rtt_ms,
            );
            return Some((mode, cur, relay_region));
        }
    }
    None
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

/// Lightweight direct TCP HTTP probe against FastDesk native host `/serverinfo` (bypasses system proxy).
/// Returns `(media_port, codec_summary, tcp_connect_rtt_ms)`.
pub fn probe_host_media(ip: &str, ports: &[u16]) -> Option<(u16, String, u32)> {
    let clean = ip.trim_matches(&['[', ']'][..]);
    let host_part = if clean.contains(':') {
        format!("[{clean}]")
    } else {
        clean.to_string()
    };
    for &port in ports {
        let addr: SocketAddr = format!("{host_part}:{port}").parse().ok()?;
        let t0 = Instant::now();
        let Ok(mut stream) =
            net_bypass::connect_tcp_with_physical_bypass(addr, Duration::from_millis(600))
        else {
            continue;
        };
        let rtt_ms = (t0.elapsed().as_millis() as u32).max(1);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        let req = format!(
            "GET /serverinfo HTTP/1.1\r\nHost: {host_part}:{port}\r\nConnection: close\r\n\r\n"
        );
        if stream.write_all(req.as_bytes()).is_err() {
            continue;
        }
        let mut resp = String::new();
        let _ = stream.take(64 * 1024).read_to_string(&mut resp);
        if resp.contains("status_code=\"200\"") {
            let mask = extract_xml_tag(&resp, "ServerCodecModeSupport")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);
            return Some((port, summarize_codec_mask(mask), rtt_ms));
        }
    }
    None
}

/// Lightweight probe against `fastdesk-sidecar` `/v1/health` so Tailscale peers running FastDesk
/// without an active media host are still recognized, while unrelated Linux/WSL/VPS servers are excluded.
pub fn probe_fastdesk_sidecar(ip: &str, port: u16) -> Option<u32> {
    let clean = ip.trim_matches(&['[', ']'][..]);
    let host_part = if clean.contains(':') {
        format!("[{clean}]")
    } else {
        clean.to_string()
    };
    let addr: SocketAddr = format!("{host_part}:{port}").parse().ok()?;
    let t0 = Instant::now();
    let Ok(mut stream) =
        net_bypass::connect_tcp_with_physical_bypass(addr, Duration::from_millis(320))
    else {
        return None;
    };
    let rtt_ms = (t0.elapsed().as_millis() as u32).max(1);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
    let req = format!(
        "GET /v1/health HTTP/1.1\r\nHost: {host_part}:{port}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return None;
    }
    let mut resp = String::new();
    let _ = stream.take(8 * 1024).read_to_string(&mut resp);
    if resp.contains("\"ok\":true") && resp.contains("\"media_engine\"") {
        Some(rtt_ms)
    } else {
        None
    }
}

fn extract_xml_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(&xml[start..end])
}

static TS_STATUS_CACHE: OnceLock<Mutex<Option<(Instant, Option<TsStatus>)>>> = OnceLock::new();

fn tailscale_binary_candidates() -> &'static [&'static str] {
    #[cfg(target_os = "windows")]
    {
        &[
            "tailscale.exe",
            r"C:\Program Files\Tailscale\tailscale.exe",
        ]
    }
    #[cfg(not(target_os = "windows"))]
    {
        &[
            "tailscale",
            "/usr/local/bin/tailscale",
            "/opt/homebrew/bin/tailscale",
        ]
    }
}

fn spawn_tailscale_status_json_uncached() -> Option<TsStatus> {
    for bin in tailscale_binary_candidates() {
        let mut cmd = Command::new(bin);
        cmd.args(["status", "--json"]).stdin(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                if let Ok(st) = serde_json::from_slice::<TsStatus>(&out.stdout) {
                    return Some(st);
                }
            }
        }
    }
    None
}

fn run_tailscale_status_json_cached(max_age: Duration) -> Option<TsStatus> {
    let lock = TS_STATUS_CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((ts, ref cached)) = *guard {
        if ts.elapsed() < max_age {
            return cached.clone();
        }
    }
    let fresh = spawn_tailscale_status_json_uncached();
    *guard = Some((Instant::now(), fresh.clone()));
    fresh
}

fn run_tailscale_status_json() -> Option<TsStatus> {
    run_tailscale_status_json_cached(Duration::from_millis(1800))
}

/// Read local node's preferred DERP relay region (e.g. `("sin", true)`).
pub fn get_tailscale_relay_summary() -> (String, bool) {
    let Some(st) = run_tailscale_status_json() else {
        return (String::new(), false);
    };
    let region = st
        .self_node
        .and_then(|n| n.relay)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    (region, true)
}

fn build_tailscale_peer_device(node: TsNode, is_self: bool) -> Option<PeerDevice> {
    let os = parse_os(node.os.as_deref().unwrap_or(""));
    if !matches!(os, OsKind::MacOS | OsKind::Windows | OsKind::Linux) {
        return None;
    }
    let ip = node
        .ips
        .as_ref()
        .and_then(|v| v.iter().find(|s| !s.contains(':')))
        .cloned()
        .unwrap_or_default();
    if ip.is_empty() {
        return None;
    }
    let online = is_self || node.online.unwrap_or(false);
    let mut relay_region = node
        .relay
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();
    let (host_ready, media_port, codec_summary, rtt_ms) = if online && !is_self {
        match probe_host_media(&ip, &[37989]) {
            Some((p, codecs, rtt)) => (true, p, codecs, Some(rtt)),
            None => match probe_fastdesk_sidecar(&ip, 27995) {
                Some(rtt) => (false, 37989, "FastDesk 在线（未启桌面推流）".into(), Some(rtt)),
                None => (false, 37989, "未检测到 FastDesk 服务".into(), None),
            },
        }
    } else if is_self {
        (
            false,
            37989,
            match os {
                OsKind::MacOS => "macOS 本机 · HEVC 10-bit 4:4:4".into(),
                OsKind::Windows => "Windows 本机 · HEVC 10-bit 4:4:4".into(),
                _ => "本机 · HEVC 10-bit 4:4:4".into(),
            },
            Some(1),
        )
    } else {
        (false, 37989, "离线".into(), None)
    };

    // If Tailscale peer had empty CurAddr before probe_host_media woke WireGuard,
    // re-read live Tailscale status once and trust the fresh post-wakeup classification.
    let mut live_cur_addr = node.cur_addr.clone();
    let mut link_mode = classify_tailscale_link(
        online,
        is_self,
        node.active.unwrap_or(false),
        live_cur_addr.as_deref(),
        node.relay.as_deref(),
        rtt_ms,
    );
    if online
        && !is_self
        && rtt_ms.is_some()
        && live_cur_addr.as_deref().map(str::trim).unwrap_or("").is_empty()
    {
        std::thread::sleep(Duration::from_millis(120));
        if let Some((fresh_mode, fresh_cur, fresh_reg)) = inspect_live_tailscale_peer(&ip, rtt_ms) {
            if fresh_mode != "offline" {
                link_mode = fresh_mode;
            }
            if fresh_cur.is_some() {
                live_cur_addr = fresh_cur;
            }
            if !fresh_reg.is_empty() {
                relay_region = fresh_reg;
            }
        }
    }

    let cur_host = live_cur_addr
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|a| a.rsplit_once(':').map(|(h, _)| h).unwrap_or(a).to_string());

    let routes = if !is_self {
        let ts_label = match link_mode.as_str() {
            "lan" => "Tailscale 局域网".to_string(),
            "relay" => {
                if relay_region.is_empty() {
                    "Tailscale DERP 中继".to_string()
                } else {
                    format!("Tailscale 中继 ({relay_region})")
                }
            }
            _ => "Tailscale 直连".to_string(),
        };
        let ts_detail = match &cur_host {
            Some(h) => format!("{ip} · 经 {h}"),
            None if link_mode == "relay" => {
                if relay_region.is_empty() {
                    format!("{ip} · 经 DERP 中继")
                } else {
                    format!("{ip} · 经 DERP {relay_region}")
                }
            }
            None => format!("{ip} · Tailscale 待唤醒"),
        };
        vec![RouteCandidate {
            id: "tailscale".into(),
            kind: RouteKind::Tailscale,
            label: ts_label,
            target: ip.clone(),
            detail: ts_detail,
            link_mode: link_mode.clone(),
            available: online,
            rtt_ms,
            media_port,
            sidecar_port: 27995,
            relay_url: None,
            relay_region: relay_region.clone(),
            direct_addrs: cur_host.into_iter().collect(),
        }]
    } else {
        Vec::new()
    };

    Some(PeerDevice {
        id: node.id.unwrap_or_else(|| ip.clone()),
        name: node.host_name.unwrap_or_else(|| ip.clone()),
        os,
        ip,
        media_port,
        sidecar_port: 27995,
        online,
        is_self,
        host_ready,
        codec_summary,
        transport_kind: "Tailscale".into(),
        link_mode,
        relay_region,
        rtt_ms,
        endpoint_id: None,
        direct_addrs: Vec::new(),
        relay_url: None,
        ssh_user: None,
        routes,
        preferred_route: RouteKind::Auto,
        preferred_relay_url: None,
        mac_addrs: Vec::new(),
    })
}

/// Probe a single Tailscale peer by hostname or IP (fast, avoids scanning the whole tailnet).
pub fn probe_single_tailscale_peer(ip_or_name: &str) -> Option<PeerDevice> {
    let status = run_tailscale_status_json()?;
    let needle = ip_or_name.trim().to_lowercase();
    for (_, node) in status.peer? {
        let name_match = node
            .host_name
            .as_deref()
            .map(|h| h.to_lowercase() == needle)
            .unwrap_or(false);
        let ip_match = node
            .ips
            .as_ref()
            .map(|ips| ips.iter().any(|x| x.to_lowercase() == needle))
            .unwrap_or(false);
        if name_match || ip_match {
            return build_tailscale_peer_device(node, false);
        }
    }
    None
}

/// Discover desktop peers via local Tailscale CLI in parallel (non-fatal if Tailscale is absent).
pub fn discover_tailscale_peers() -> Vec<PeerDevice> {
    let Some(status) = run_tailscale_status_json() else {
        return Vec::new();
    };

    let mut nodes: Vec<(TsNode, bool)> = Vec::new();
    if let Some(peers) = status.peer {
        for (_, node) in peers {
            nodes.push((node, false));
        }
    }
    if let Some(self_node) = status.self_node {
        nodes.push((self_node, true));
    }

    let mut devices: Vec<PeerDevice> = std::thread::scope(|s| {
        let handles: Vec<_> = nodes
            .into_iter()
            .map(|(node, is_self)| s.spawn(move || build_tailscale_peer_device(node, is_self)))
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    });

    // Sort: online remote ready hosts first, then online, then self, then offline
    devices.sort_by(|a, b| {
        let rank = |d: &PeerDevice| -> u8 {
            if !d.is_self && d.host_ready {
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

fn route_display_order(kind: RouteKind) -> u8 {
    match kind {
        RouteKind::LanDirect => 0,
        RouteKind::P2pDirect => 1,
        RouteKind::Tailscale => 2,
        RouteKind::P2pRelay => 3,
        RouteKind::Auto => 9,
    }
}

/// Deterministic ranking key for Auto route selection: lower is better.
pub fn route_auto_score(r: &RouteCandidate) -> (u8, u32) {
    if !r.available {
        return (9, u32::MAX);
    }
    match r.kind {
        RouteKind::LanDirect => (0, r.rtt_ms.unwrap_or(2)),
        RouteKind::P2pDirect => {
            if r.link_mode == "relay" {
                (2, r.rtt_ms.unwrap_or(120))
            } else {
                (1, r.rtt_ms.unwrap_or(22))
            }
        }
        RouteKind::Tailscale => {
            if r.link_mode == "relay" {
                // A Tailscale DERP relay is a relay like FastDesk's own: compare them by measured
                // RTT in the same tier (DERP gets a small penalty because it is rate-limited).
                (3, r.rtt_ms.unwrap_or(150).saturating_add(5))
            } else {
                // Native FastDesk P2P gets a 3ms tie-break edge over Tailscale when direct RTTs match;
                // an unmeasured candidate gets a neutral score of 22ms so a measured 4ms link wins.
                (1, r.rtt_ms.unwrap_or(22).saturating_add(3))
            }
        }
        RouteKind::P2pRelay => (3, r.rtt_ms.unwrap_or(150)),
        RouteKind::Auto => (9, u32::MAX),
    }
}

/// Choose the active route for a device given its candidate routes and user preference.
pub fn select_best_route<'a>(
    routes: &'a [RouteCandidate],
    preferred: RouteKind,
) -> Option<&'a RouteCandidate> {
    select_best_route_with_relay(routes, preferred, None)
}

/// Choose the active route while also honoring an optional per-peer preferred relay URL.
pub fn select_best_route_with_relay<'a>(
    routes: &'a [RouteCandidate],
    preferred: RouteKind,
    preferred_relay_url: Option<&str>,
) -> Option<&'a RouteCandidate> {
    if preferred == RouteKind::P2pRelay {
        if let Some(pref_url) = preferred_relay_url
            .map(fastdesk_proto::normalize_relay_url)
            .filter(|u| !u.is_empty())
        {
            if let Some(chosen) = routes.iter().find(|r| {
                r.kind == RouteKind::P2pRelay
                    && r.available
                    && r.relay_url
                        .as_deref()
                        .map(fastdesk_proto::normalize_relay_url)
                        .as_deref()
                        == Some(pref_url.as_str())
            }) {
                return Some(chosen);
            }
        }
        if let Some(chosen) = routes
            .iter()
            .filter(|r| r.kind == RouteKind::P2pRelay && r.available)
            .min_by_key(|r| route_auto_score(r))
        {
            return Some(chosen);
        }
    } else if preferred != RouteKind::Auto {
        if let Some(chosen) = routes.iter().find(|r| r.kind == preferred && r.available) {
            return Some(chosen);
        }
    }
    routes
        .iter()
        .filter(|r| r.available)
        .min_by_key(|r| route_auto_score(r))
}

fn ensure_default_route_from_peer(dev: &mut PeerDevice) {
    if dev.is_self || !dev.routes.is_empty() {
        return;
    }
    if let Some(ref ep) = dev.endpoint_id {
        dev.routes.push(RouteCandidate {
            id: "p2p_direct".into(),
            kind: RouteKind::P2pDirect,
            label: "FastDesk P2P".into(),
            target: ep.clone(),
            detail: "QUIC 打洞直连".into(),
            link_mode: dev.link_mode.clone(),
            available: dev.online,
            rtt_ms: dev.rtt_ms,
            media_port: dev.media_port,
            sidecar_port: dev.sidecar_port,
            relay_url: dev.relay_url.clone(),
            relay_region: dev.relay_region.clone(),
            direct_addrs: dev.direct_addrs.clone(),
        });
    } else if !dev.ip.is_empty() {
        dev.routes.push(RouteCandidate {
            id: "tailscale".into(),
            kind: RouteKind::Tailscale,
            label: "Tailscale 直连".into(),
            target: dev.ip.clone(),
            detail: dev.ip.clone(),
            link_mode: dev.link_mode.clone(),
            available: dev.online,
            rtt_ms: dev.rtt_ms,
            media_port: dev.media_port,
            sidecar_port: dev.sidecar_port,
            relay_url: None,
            relay_region: dev.relay_region.clone(),
            direct_addrs: Vec::new(),
        });
    }
}

fn route_candidates_match(a: &RouteCandidate, b: &RouteCandidate) -> bool {
    if a.kind != b.kind {
        return false;
    }
    if a.kind == RouteKind::P2pRelay {
        let au = a
            .relay_url
            .as_deref()
            .map(fastdesk_proto::normalize_relay_url)
            .unwrap_or_default();
        let bu = b
            .relay_url
            .as_deref()
            .map(fastdesk_proto::normalize_relay_url)
            .unwrap_or_default();
        if !au.is_empty() && !bu.is_empty() {
            return au == bu;
        }
        return a.id == b.id;
    }
    true
}

fn upsert_route(routes: &mut Vec<RouteCandidate>, cand: RouteCandidate) {
    if let Some(existing) = routes.iter_mut().find(|r| route_candidates_match(r, &cand)) {
        let replace = (!existing.available && cand.available)
            || (existing.available
                && cand.available
                && match (existing.rtt_ms, cand.rtt_ms) {
                    (None, Some(_)) => true,
                    (Some(a), Some(b)) => b < a,
                    _ => false,
                });
        if replace {
            *existing = cand;
        }
    } else {
        routes.push(cand);
    }
}

/// Merge zero-knowledge P2P / LAN discovered peers with optional Tailscale peers.
/// Combines all available transport routes onto a single unified `PeerDevice` instead of dropping alternates.
pub fn merge_discovered_peers(
    p2p_peers: Vec<PeerDevice>,
    tailscale_peers: Vec<PeerDevice>,
) -> Vec<PeerDevice> {
    merge_discovered_peers_with_relay_prefs(
        p2p_peers,
        tailscale_peers,
        &HashMap::new(),
        &HashMap::new(),
        false,
    )
}

pub fn merge_discovered_peers_with_prefs(
    p2p_peers: Vec<PeerDevice>,
    tailscale_peers: Vec<PeerDevice>,
    prefs: &HashMap<String, RouteKind>,
    probe_lan: bool,
) -> Vec<PeerDevice> {
    merge_discovered_peers_with_relay_prefs(
        p2p_peers,
        tailscale_peers,
        prefs,
        &HashMap::new(),
        probe_lan,
    )
}

pub fn merge_discovered_peers_with_relay_prefs(
    p2p_peers: Vec<PeerDevice>,
    tailscale_peers: Vec<PeerDevice>,
    prefs: &HashMap<String, RouteKind>,
    relay_prefs: &HashMap<String, String>,
    probe_lan: bool,
) -> Vec<PeerDevice> {
    let mut out: Vec<PeerDevice> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();

    for mut p in p2p_peers {
        ensure_default_route_from_peer(&mut p);
        let norm = p.name.to_lowercase();
        if !p.is_self {
            by_name.insert(norm, out.len());
        }
        out.push(p);
    }

    for mut ts in tailscale_peers {
        ensure_default_route_from_peer(&mut ts);
        let norm = ts.name.to_lowercase();
        if !ts.is_self {
            if let Some(&idx) = by_name.get(&norm) {
                let target = &mut out[idx];
                let ts_fastdesk_alive = ts.online
                    && (ts.host_ready || ts.codec_summary.starts_with("FastDesk 在线"));
                target.online = target.online || ts_fastdesk_alive;
                // Trust active Tailscale /serverinfo probe when it definitively answers or proves media absent
                if ts.online && ts.host_ready {
                    target.host_ready = true;
                    if ts.media_port > 0 {
                        target.media_port = ts.media_port;
                    }
                    if !ts.codec_summary.is_empty() && !ts.codec_summary.contains("未检测") {
                        target.codec_summary = ts.codec_summary;
                    }
                } else if ts.online
                    && (target.codec_summary == "P2P 已绑定设备"
                        || target.codec_summary == "已配对 · 当前离线")
                {
                    target.host_ready = false;
                    if ts_fastdesk_alive {
                        target.codec_summary = ts.codec_summary;
                    }
                }
                if target.ssh_user.is_none() && ts.ssh_user.is_some() {
                    target.ssh_user = ts.ssh_user;
                }
                for mut r in ts.routes {
                    if !ts_fastdesk_alive {
                        r.available = false;
                        r.rtt_ms = None;
                    }
                    upsert_route(&mut target.routes, r);
                }
                continue;
            }
            // Exclude unrelated Tailscale-only machines (Linux VPS, DERP relays, WSL VMs, stale offline nodes)
            // that are neither paired in this FastDesk workspace nor running a verified FastDesk host.
            let is_fastdesk_host =
                ts.host_ready || ts.codec_summary.starts_with("FastDesk 在线");
            if !is_fastdesk_host {
                continue;
            }
            by_name.insert(norm, out.len());
        } else if out.iter().any(|d| d.is_self) {
            continue;
        }
        out.push(ts);
    }

    let mut self_ipv4s: Vec<Ipv4Addr> = Vec::new();
    for dev in &out {
        if dev.is_self {
            for raw in dev.direct_addrs.iter().chain(std::iter::once(&dev.ip)) {
                let host = raw
                    .rsplit_once(':')
                    .map(|(h, _)| h)
                    .unwrap_or(raw)
                    .trim()
                    .trim_matches(['[', ']']);
                if let Ok(v4) = host.parse::<Ipv4Addr>() {
                    if !self_ipv4s.contains(&v4) {
                        self_ipv4s.push(v4);
                    }
                }
            }
        }
    }

    // Finalize each remote peer: probe LAN direct (when requested), ensure canonical 4-route order,
    // and select the active summary route according to user preference or Auto ranking.
    for dev in &mut out {
        if dev.is_self {
            continue;
        }
        if probe_lan {
            let mut all_addrs = dev.direct_addrs.clone();
            for r in &dev.routes {
                for a in &r.direct_addrs {
                    if !all_addrs.contains(a) {
                        all_addrs.push(a.clone());
                    }
                }
            }
            let lan_cand = probe_fast_lan_candidate_verified(
                &all_addrs,
                dev.media_port,
                dev.sidecar_port,
                Some(&dev.name),
                &self_ipv4s,
            );
            if lan_cand.available {
                dev.online = true;
                dev.host_ready = true;
            }
            upsert_route(&mut dev.routes, lan_cand);
        }

        // If peer has no P2P pairing yet, expose an informative unavailable P2P row so user sees why
        if dev.endpoint_id.is_none()
            && !dev.routes.iter().any(|r| r.kind == RouteKind::P2pDirect)
        {
            dev.routes.push(RouteCandidate {
                id: "p2p_direct".into(),
                kind: RouteKind::P2pDirect,
                label: "FastDesk P2P".into(),
                target: String::new(),
                detail: "同步工作区密钥后启用免 Tailscale 打洞".into(),
                link_mode: "direct".into(),
                available: false,
                rtt_ms: None,
                media_port: dev.media_port,
                sidecar_port: dev.sidecar_port,
                relay_url: None,
                relay_region: String::new(),
                direct_addrs: Vec::new(),
            });
        }

        dev.routes.sort_by(|a, b| {
            route_display_order(a.kind)
                .cmp(&route_display_order(b.kind))
                .then_with(|| {
                    a.rtt_ms
                        .unwrap_or(u32::MAX)
                        .cmp(&b.rtt_ms.unwrap_or(u32::MAX))
                })
                .then_with(|| a.label.cmp(&b.label))
        });

        let pref = prefs
            .get(&dev.name.to_lowercase())
            .copied()
            .unwrap_or(dev.preferred_route);
        dev.preferred_route = pref;
        let relay_pref = relay_prefs
            .get(&dev.name.to_lowercase())
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| dev.preferred_relay_url.clone());
        dev.preferred_relay_url = relay_pref.clone();

        if !dev.online {
            for r in &mut dev.routes {
                r.available = false;
                r.rtt_ms = None;
            }
        }

        if let Some(best) =
            select_best_route_with_relay(&dev.routes, pref, dev.preferred_relay_url.as_deref())
                .cloned()
        {
            if !best.target.is_empty() {
                dev.ip = best.target.clone();
            }
            dev.link_mode = best.link_mode.clone();
            dev.rtt_ms = best.rtt_ms;
            if !best.relay_region.is_empty() {
                dev.relay_region = best.relay_region.clone();
            }
            if best.relay_url.is_some() {
                dev.relay_url = best.relay_url.clone();
            }
            if best.media_port > 0 {
                dev.media_port = best.media_port;
            }
            if best.sidecar_port > 0 {
                dev.sidecar_port = best.sidecar_port;
            }
            dev.transport_kind = match best.kind {
                RouteKind::LanDirect => "LAN".into(),
                RouteKind::P2pDirect => {
                    if dev.transport_kind.is_empty() || dev.transport_kind == "Tailscale" {
                        "P2P".into()
                    } else {
                        dev.transport_kind.clone()
                    }
                }
                RouteKind::Tailscale => "Tailscale".into(),
                RouteKind::P2pRelay => "Relay".into(),
                RouteKind::Auto => dev.transport_kind.clone(),
            };
        } else if !dev.online {
            dev.link_mode = "offline".into();
            dev.rtt_ms = None;
            dev.host_ready = false;
        }
    }

    out.sort_by(|a, b| {
        let rank = |d: &PeerDevice| -> u8 {
            if !d.is_self && d.host_ready {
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
    fn decodes_hevc_444_and_av1_codec_mask() {
        let s = summarize_codec_mask(2032385);
        assert!(s.contains("HEVC 10-bit 4:4:4"));
        assert!(s.contains("AV1 10-bit"));
    }

    #[test]
    fn classifies_lan_direct_and_relay_links() {
        assert_eq!(classify_link_mode(false, false, Some("198.51.100.1:1"), Some("default")), "offline");
        assert_eq!(classify_link_mode(true, true, None, Some("default")), "local");
        assert_eq!(classify_link_mode(true, false, Some("192.168.1.20:41641"), Some("default")), "lan");
        assert_eq!(classify_link_mode(true, false, Some("10.0.1.237:41641"), Some("default")), "lan");
        assert_eq!(classify_link_mode(true, false, Some("203.0.113.100:41641"), Some("default")), "direct");
        assert_eq!(
            classify_link_mode_with_rtt(true, false, Some("203.0.113.100:41641"), Some("default"), Some(4)),
            "direct"
        );
        assert_eq!(classify_link_mode(true, false, None, Some("default")), "relay");
    }

    #[test]
    fn classify_tailscale_link_avoids_false_relay_on_idle_or_low_rtt_peers() {
        // Idle peer (Active=false, CurAddr="") with Relay="custom" must NOT be labeled relay
        assert_eq!(
            classify_tailscale_link(true, false, false, None, Some("custom"), None),
            "direct"
        );
        // Active peer with empty CurAddr and Relay set IS actively using DERP relay
        assert_eq!(
            classify_tailscale_link(true, false, true, None, Some("custom"), Some(95)),
            "relay"
        );
        // Active peer with empty CurAddr and local/close DERP relay is STILL relay (honest!)
        assert_eq!(
            classify_tailscale_link(true, false, true, None, Some("custom"), Some(14)),
            "relay"
        );
        // Active peer with populated LAN CurAddr and low RTT is lan
        assert_eq!(
            classify_tailscale_link(true, false, true, Some("192.168.1.50:41641"), Some("custom"), Some(2)),
            "lan"
        );
        // High-RTT private VPN CurAddr is direct, not lan
        assert_eq!(
            classify_tailscale_link(true, false, true, Some("10.241.181.210:41641"), Some("custom"), Some(152)),
            "direct"
        );
    }

    #[test]
    fn lan_probe_filter_rejects_vpn_and_fake_ip_ranges() {
        assert!(is_lan_probe_candidate_ipv4(Ipv4Addr::new(192, 168, 1, 50)));
        assert!(is_lan_probe_candidate_ipv4(Ipv4Addr::new(10, 79, 64, 177)));
        assert!(!is_lan_probe_candidate_ipv4(Ipv4Addr::new(100, 64, 1, 25)));
        assert!(!is_lan_probe_candidate_ipv4(Ipv4Addr::new(198, 18, 0, 1)));
        assert!(!is_lan_probe_candidate_ipv4(Ipv4Addr::new(127, 0, 0, 1)));
    }

    #[test]
    fn merge_combines_p2p_and_tailscale_routes_and_honors_preference() {
        let p2p = vec![PeerDevice {
            id: "ep123".into(),
            name: "laptop-rog".into(),
            os: OsKind::Windows,
            ip: "ep123".into(),
            media_port: 37989,
            sidecar_port: 27995,
            online: true,
            is_self: false,
            host_ready: true,
            codec_summary: "HEVC 10-bit 4:4:4".into(),
            transport_kind: "P2P".into(),
            link_mode: "lan".into(),
            relay_region: "default".into(),
            rtt_ms: Some(1),
            endpoint_id: Some("ep123".into()),
            direct_addrs: vec![],
            relay_url: None,
            ssh_user: None,
            routes: vec![],
            preferred_route: RouteKind::Auto,
            preferred_relay_url: None,
            mac_addrs: vec![],
        }];
        let ts = vec![PeerDevice {
            id: "ts1".into(),
            name: "LAPTOP-ROG".into(),
            os: OsKind::Windows,
            ip: "100.64.1.2".into(),
            media_port: 37989,
            sidecar_port: 27995,
            online: true,
            is_self: false,
            host_ready: true,
            codec_summary: "HEVC".into(),
            transport_kind: "Tailscale".into(),
            link_mode: "direct".into(),
            relay_region: "default".into(),
            rtt_ms: Some(12),
            endpoint_id: None,
            direct_addrs: vec![],
            relay_url: None,
            ssh_user: None,
            routes: vec![],
            preferred_route: RouteKind::Auto,
            preferred_relay_url: None,
            mac_addrs: vec![],
        }];
        let merged = merge_discovered_peers(p2p.clone(), ts.clone());
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].transport_kind, "P2P");
        assert!(merged[0].routes.iter().any(|r| r.kind == RouteKind::P2pDirect));
        assert!(merged[0].routes.iter().any(|r| r.kind == RouteKind::Tailscale));

        // Locking preference to Tailscale switches active target to Tailscale IP
        let mut prefs = HashMap::new();
        prefs.insert("laptop-rog".into(), RouteKind::Tailscale);
        let forced = merge_discovered_peers_with_prefs(p2p, ts, &prefs, false);
        assert_eq!(forced[0].transport_kind, "Tailscale");
        assert_eq!(forced[0].ip, "100.64.1.2");
        assert_eq!(forced[0].preferred_route, RouteKind::Tailscale);
    }

    #[test]
    fn filters_out_non_fastdesk_tailscale_servers_and_wsl_nodes() {
        let mk_ts = |name: &str, os: OsKind, online: bool, is_self: bool, host_ready: bool, summary: &str| PeerDevice {
            id: name.into(),
            name: name.into(),
            os,
            ip: "100.64.0.1".into(),
            media_port: 37989,
            sidecar_port: 27995,
            online,
            is_self,
            host_ready,
            codec_summary: summary.into(),
            transport_kind: "Tailscale".into(),
            link_mode: if is_self { "local".into() } else if online { "direct".into() } else { "offline".into() },
            relay_region: String::new(),
            rtt_ms: None,
            endpoint_id: None,
            direct_addrs: vec![],
            relay_url: None,
            ssh_user: None,
            routes: vec![],
            preferred_route: RouteKind::Auto,
            preferred_relay_url: None,
            mac_addrs: vec![],
        };

        let ts_peers = vec![
            mk_ts("BJ-Mac", OsKind::MacOS, true, true, false, "macOS 本机"),
            mk_ts("derp-sg", OsKind::Linux, true, false, false, "未检测到 FastDesk 服务"),
            mk_ts("rog-wsl", OsKind::Linux, true, false, false, "未检测到 FastDesk 服务"),
            mk_ts("ip-172-26-7-212", OsKind::Linux, false, false, false, "离线"),
            mk_ts("Workstation-Off", OsKind::Windows, false, false, false, "离线"),
            mk_ts("Studio-PC", OsKind::Windows, true, false, true, "HEVC 10-bit 4:4:4"),
            mk_ts("Office-Mac", OsKind::MacOS, true, false, false, "FastDesk 在线（未启桌面推流）"),
        ];

        let merged = merge_discovered_peers(vec![], ts_peers);
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert!(names.contains(&"BJ-Mac"));
        assert!(names.contains(&"Studio-PC"));
        assert!(names.contains(&"Office-Mac"));
        assert!(!names.contains(&"derp-sg"));
        assert!(!names.contains(&"rog-wsl"));
        assert!(!names.contains(&"ip-172-26-7-212"));
        assert!(!names.contains(&"Workstation-Off"));
    }

    #[test]
    fn tailscale_binary_candidates_match_platform() {
        let cands = tailscale_binary_candidates();
        assert!(!cands.is_empty());
        #[cfg(target_os = "windows")]
        assert!(cands.iter().any(|c| c.ends_with("tailscale.exe")));
        #[cfg(not(target_os = "windows"))]
        assert!(cands.contains(&"tailscale"));
    }

    #[test]
    fn offline_known_peer_stays_offline_unless_fastdesk_tailscale_is_alive() {
        let mk_p2p = |online: bool| PeerDevice {
            id: "ep-off".into(),
            name: "Workstation-A".into(),
            os: OsKind::Windows,
            ip: "ep-off".into(),
            media_port: 37989,
            sidecar_port: 27995,
            online,
            is_self: false,
            host_ready: online,
            codec_summary: "已配对 · 当前离线".into(),
            transport_kind: "P2P".into(),
            link_mode: if online { "direct".into() } else { "offline".into() },
            relay_region: String::new(),
            rtt_ms: None,
            endpoint_id: Some("ep-off".into()),
            direct_addrs: vec![],
            relay_url: None,
            ssh_user: None,
            routes: vec![],
            preferred_route: RouteKind::Auto,
            preferred_relay_url: None,
            mac_addrs: vec![],
        };
        let mk_ts = |online: bool, host_ready: bool, summary: &str| PeerDevice {
            id: "ts-a".into(),
            name: "workstation-a".into(),
            os: OsKind::Windows,
            ip: "100.64.2.5".into(),
            media_port: 37989,
            sidecar_port: 27995,
            online,
            is_self: false,
            host_ready,
            codec_summary: summary.into(),
            transport_kind: "Tailscale".into(),
            link_mode: if online { "direct".into() } else { "offline".into() },
            relay_region: String::new(),
            rtt_ms: if online && host_ready { Some(8) } else { None },
            endpoint_id: None,
            direct_addrs: vec![],
            relay_url: None,
            ssh_user: None,
            routes: vec![],
            preferred_route: RouteKind::Auto,
            preferred_relay_url: None,
            mac_addrs: vec![],
        };

        // 1. Offline known_peer + offline Tailscale => stays offline
        let m1 = merge_discovered_peers(vec![mk_p2p(false)], vec![mk_ts(false, false, "离线")]);
        assert!(!m1[0].online);
        assert_eq!(m1[0].link_mode, "offline");
        assert!(m1[0].routes.iter().all(|r| !r.available));

        // 2. Offline known_peer + Tailscale OS online WITHOUT FastDesk => stays offline
        let m2 = merge_discovered_peers(
            vec![mk_p2p(false)],
            vec![mk_ts(true, false, "未检测到 FastDesk 服务")],
        );
        assert!(!m2[0].online);
        assert_eq!(m2[0].link_mode, "offline");
        assert!(m2[0].routes.iter().all(|r| !r.available));

        // 3. Offline known_peer + live Tailscale FastDesk host => becomes online
        let m3 = merge_discovered_peers(
            vec![mk_p2p(false)],
            vec![mk_ts(true, true, "HEVC 10-bit 4:4:4")],
        );
        assert!(m3[0].online);
        assert!(m3[0].host_ready);
        assert_eq!(m3[0].link_mode, "direct");
    }

    #[test]
    fn route_auto_score_prefers_native_p2p_over_comparable_tailscale() {
        let mk_cand = |kind: RouteKind, mode: &str, rtt: Option<u32>| RouteCandidate {
            id: kind.as_str().into(),
            kind,
            label: String::new(),
            target: String::new(),
            detail: String::new(),
            link_mode: mode.into(),
            available: true,
            rtt_ms: rtt,
            media_port: 37989,
            sidecar_port: 27995,
            relay_url: None,
            relay_region: String::new(),
            direct_addrs: Vec::new(),
        };
        let p2p_4ms = mk_cand(RouteKind::P2pDirect, "direct", Some(4));
        let ts_4ms = mk_cand(RouteKind::Tailscale, "direct", Some(4));
        let p2p_6ms = mk_cand(RouteKind::P2pDirect, "direct", Some(6));
        let p2p_25ms = mk_cand(RouteKind::P2pDirect, "direct", Some(25));
        assert!(route_auto_score(&p2p_4ms) < route_auto_score(&ts_4ms));
        assert!(route_auto_score(&p2p_6ms) < route_auto_score(&ts_4ms));
        assert!(route_auto_score(&ts_4ms) < route_auto_score(&p2p_25ms));
    }

    #[test]
    fn route_auto_score_compares_relays_by_measured_rtt() {
        let mk_cand = |kind: RouteKind, mode: &str, rtt: Option<u32>| RouteCandidate {
            id: kind.as_str().into(),
            kind,
            label: String::new(),
            target: String::new(),
            detail: String::new(),
            link_mode: mode.into(),
            available: true,
            rtt_ms: rtt,
            media_port: 37989,
            sidecar_port: 27995,
            relay_url: None,
            relay_region: String::new(),
            direct_addrs: Vec::new(),
        };
        // Measured on a mainland-to-Hong-Kong link: Tailscale DERP 240 ms, FastDesk relay 130 ms.
        let derp = mk_cand(RouteKind::Tailscale, "relay", Some(240));
        let relay = mk_cand(RouteKind::P2pRelay, "relay", Some(130));
        assert!(route_auto_score(&relay) < route_auto_score(&derp));
        let both = [derp.clone(), relay.clone()];
        let best = select_best_route(&both, RouteKind::Auto).unwrap();
        assert_eq!(best.kind, RouteKind::P2pRelay);
        // A faster DERP path still wins, and any direct path beats both relays.
        let fast_derp = mk_cand(RouteKind::Tailscale, "relay", Some(60));
        assert!(route_auto_score(&fast_derp) < route_auto_score(&relay));
        let ts_direct = mk_cand(RouteKind::Tailscale, "direct", Some(200));
        assert!(route_auto_score(&ts_direct) < route_auto_score(&fast_derp));
    }

    #[test]
    fn lan_probe_falls_back_to_sidecar_health_for_core_hosts() {
        use std::net::TcpListener;
        let dead = TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_media_port = dead.local_addr().unwrap().port();
        drop(dead);

        let health_srv = TcpListener::bind("127.0.0.1:0").unwrap();
        let sidecar_port = health_srv.local_addr().unwrap().port();
        let jh = std::thread::spawn(move || {
            if let Ok((mut s, _)) = health_srv.accept() {
                let mut req = [0u8; 512];
                let _ = s.read(&mut req);
                let body = r#"{"ok":true,"hostname":"CORE-HOST"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });

        let got = probe_tcp_http_endpoint(Ipv4Addr::LOCALHOST, dead_media_port, "/serverinfo", 120);
        assert!(got.is_none());
        let h_got =
            probe_tcp_http_endpoint(Ipv4Addr::LOCALHOST, sidecar_port, "/v1/health", 200).unwrap();
        assert!(h_got.1.contains("\"ok\":true"));
        assert_eq!(
            extract_json_string_field(&h_got.1, "hostname").as_deref(),
            Some("CORE-HOST")
        );
        let _ = jh.join();
    }

    #[test]
    fn multi_relay_routes_coexist_and_honor_manual_relay_url() {
        let mut routes = Vec::new();
        upsert_route(
            &mut routes,
            RouteCandidate {
                id: "p2p_relay:http://39.108.69.118:3340".into(),
                kind: RouteKind::P2pRelay,
                label: "深圳 · 阿里云".into(),
                target: "ep-1".into(),
                detail: "经中继转发".into(),
                link_mode: "relay".into(),
                available: true,
                rtt_ms: Some(38),
                media_port: 37989,
                sidecar_port: 27995,
                relay_url: Some("http://39.108.69.118:3340".into()),
                relay_region: "深圳".into(),
                direct_addrs: Vec::new(),
            },
        );
        upsert_route(
            &mut routes,
            RouteCandidate {
                id: "p2p_relay:https://sh.example.com".into(),
                kind: RouteKind::P2pRelay,
                label: "上海电信".into(),
                target: "ep-1".into(),
                detail: "经中继转发".into(),
                link_mode: "relay".into(),
                available: true,
                rtt_ms: Some(14),
                media_port: 37989,
                sidecar_port: 27995,
                relay_url: Some("https://sh.example.com".into()),
                relay_region: "上海".into(),
                direct_addrs: Vec::new(),
            },
        );
        assert_eq!(routes.len(), 2);

        // Auto / P2pRelay without specific URL picks fastest relay (14ms SH)
        let fastest = select_best_route_with_relay(&routes, RouteKind::P2pRelay, None).unwrap();
        assert_eq!(fastest.relay_url.as_deref(), Some("https://sh.example.com"));

        // Manual relay URL picks explicit default relay even when slower
        let manual = select_best_route_with_relay(
            &routes,
            RouteKind::P2pRelay,
            Some("HTTP://39.108.69.118:3340/"),
        )
        .unwrap();
        assert_eq!(
            manual.relay_url.as_deref(),
            Some("http://39.108.69.118:3340")
        );
    }
}

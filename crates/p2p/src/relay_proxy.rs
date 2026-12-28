//! Loopback-only authenticated HTTP CONNECT proxy that dials outbound TCP connections
//! directly over the active physical NIC (`IP_BOUND_IF` on macOS, `IP_UNICAST_IF` on Windows,
//! `SO_BINDTODEVICE` on Linux) to prevent Clash/Mihomo/CorpLink VPN TUN interfaces from
//! hijacking `iroh-relay` HTTPS/WebSocket relay connections onto high-latency proxy routes.

use base64::engine::general_purpose::STANDARD as B64_STD;
use base64::Engine;
use fastdesk_transport::net_bypass::{bind_socket_to_physical_nic, PhysicalNic};
use rand::RngCore;
use reqwest::Url;
use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub struct PhysicalBypassProxy {
    pub url: Url,
    accept_task: tokio::task::JoinHandle<()>,
}

impl Drop for PhysicalBypassProxy {
    fn drop(&mut self) {
        self.accept_task.abort();
    }
}

fn is_fake_or_unusable_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_unspecified() || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Build a minimal RFC-1035 DNS A-record query packet for `host`.
fn build_dns_a_query(host: &str, txid: u16) -> Option<Vec<u8>> {
    let clean = host.trim().trim_end_matches('.');
    if clean.is_empty() || clean.len() > 253 {
        return None;
    }
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&txid.to_be_bytes());
    pkt.extend_from_slice(&[0x01, 0x00]); // RD=1
    pkt.extend_from_slice(&[0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]); // QDCOUNT=1
    for label in clean.split('.') {
        let lb = label.as_bytes();
        if lb.is_empty() || lb.len() > 63 {
            return None;
        }
        pkt.push(lb.len() as u8);
        pkt.extend_from_slice(lb);
    }
    pkt.push(0); // root label
    pkt.extend_from_slice(&[0x00, 0x01, 0x00, 0x01]); // QTYPE=A, QCLASS=IN
    Some(pkt)
}

/// Skip a DNS name (handling compression pointers) and return the offset after it.
fn skip_dns_name(pkt: &[u8], mut off: usize) -> Option<usize> {
    let mut jumps = 0usize;
    loop {
        let len = *pkt.get(off)?;
        if len == 0 {
            return Some(off + 1);
        }
        if (len & 0xC0) == 0xC0 {
            // Pointer consumes 2 bytes at current position
            if off + 1 >= pkt.len() {
                return None;
            }
            return Some(off + 2);
        }
        off = off.checked_add(1 + (len as usize))?;
        if off > pkt.len() || jumps > 64 {
            return None;
        }
        jumps += 1;
    }
}

/// Parse all IPv4 `A` records from an RFC-1035 DNS response matching `expected_txid`.
fn parse_dns_a_response(pkt: &[u8], expected_txid: u16) -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    if pkt.len() < 12 {
        return out;
    }
    let txid = u16::from_be_bytes([pkt[0], pkt[1]]);
    if txid != expected_txid {
        return out;
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    let mut off = 12usize;
    for _ in 0..qdcount {
        let Some(next) = skip_dns_name(pkt, off) else {
            return out;
        };
        off = next + 4; // QTYPE + QCLASS
        if off > pkt.len() {
            return out;
        }
    }
    for _ in 0..ancount {
        let Some(next) = skip_dns_name(pkt, off) else {
            break;
        };
        off = next;
        if off + 10 > pkt.len() {
            break;
        }
        let rtype = u16::from_be_bytes([pkt[off], pkt[off + 1]]);
        let rclass = u16::from_be_bytes([pkt[off + 2], pkt[off + 3]]);
        let rdlen = u16::from_be_bytes([pkt[off + 8], pkt[off + 9]]) as usize;
        off += 10;
        if off + rdlen > pkt.len() {
            break;
        }
        if rtype == 1 && rclass == 1 && rdlen == 4 {
            let ip = Ipv4Addr::new(pkt[off], pkt[off + 1], pkt[off + 2], pkt[off + 3]);
            if !is_fake_or_unusable_v4(ip) {
                out.push(ip);
            }
        }
        off += rdlen;
    }
    out
}

/// Resolve real public IPv4 addresses directly over `nic` (bypassing Clash/Mihomo fake-IP DNS).
fn resolve_a_via_physical_nic(host: &str, nic: &PhysicalNic) -> Vec<Ipv4Addr> {
    let txid: u16 = rand::random();
    let Some(query) = build_dns_a_query(host, txid) else {
        return Vec::new();
    };
    let servers = [
        Ipv4Addr::new(1, 1, 1, 1),
        Ipv4Addr::new(223, 5, 5, 5),
        Ipv4Addr::new(8, 8, 8, 8),
    ];
    for dns_ip in servers {
        let Ok(sock) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)) else {
            continue;
        };
        if bind_socket_to_physical_nic(&sock, nic).is_err() {
            continue;
        }
        let _ = sock.set_read_timeout(Some(Duration::from_millis(650)));
        let _ = sock.set_write_timeout(Some(Duration::from_millis(400)));
        let dst = SockAddr::from(SocketAddrV4::new(dns_ip, 53));
        if sock.send_to(&query, &dst).is_err() {
            continue;
        }
        let mut buf = [std::mem::MaybeUninit::<u8>::uninit(); 512];
        if let Ok((n, _)) = sock.recv_from(&mut buf) {
            let bytes: Vec<u8> = buf[..n]
                .iter()
                .map(|b| unsafe { b.assume_init() })
                .collect();
            let addrs = parse_dns_a_response(&bytes, txid);
            if !addrs.is_empty() {
                return addrs;
            }
        }
    }
    Vec::new()
}

fn connect_v4_via_physical_nic(
    addr: SocketAddrV4,
    nic: &PhysicalNic,
    timeout: Duration,
) -> std::io::Result<std::net::TcpStream> {
    let sock = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    bind_socket_to_physical_nic(&sock, nic)?;
    sock.connect_timeout(&SockAddr::from(addr), timeout)?;
    let _ = sock.set_tcp_nodelay(true);
    Ok(std::net::TcpStream::from(sock))
}

async fn dial_bypass_tcp(host: &str, port: u16, nic: &PhysicalNic) -> Result<TcpStream, String> {
    let clean_host = host.trim().trim_matches(&['[', ']'][..]);

    // 1. Collect real non-fake-IP IPv4 candidates
    let mut v4_targets: Vec<Ipv4Addr> = Vec::new();
    if let Ok(ip) = clean_host.parse::<IpAddr>() {
        if let IpAddr::V4(v4) = ip {
            if !v4.is_loopback() && !is_fake_or_unusable_v4(v4) {
                v4_targets.push(v4);
            }
        }
    } else {
        if let Ok(resolved) = tokio::net::lookup_host((clean_host, port)).await {
            for sa in resolved {
                if let IpAddr::V4(v4) = sa.ip() {
                    if !v4.is_loopback() && !is_fake_or_unusable_v4(v4) && !v4_targets.contains(&v4)
                    {
                        v4_targets.push(v4);
                    }
                }
            }
        }
        // If system DNS returned Clash/Mihomo fake-IP (198.18/15) or nothing, resolve directly over physical NIC
        if v4_targets.is_empty() {
            let h_owned = clean_host.to_string();
            let nic_c = nic.clone();
            if let Ok(real_v4) =
                tokio::task::spawn_blocking(move || resolve_a_via_physical_nic(&h_owned, &nic_c))
                    .await
            {
                v4_targets = real_v4;
            }
        }
    }

    // 2. Dial over physical NIC first (bypasses Clash/Mihomo/CorpLink TUN!)
    for v4 in v4_targets.into_iter().take(3) {
        let nic_c = nic.clone();
        let target = SocketAddrV4::new(v4, port);
        if let Ok(Ok(std_stream)) = tokio::task::spawn_blocking(move || {
            connect_v4_via_physical_nic(target, &nic_c, Duration::from_millis(1600))
        })
        .await
        {
            if std_stream.set_nonblocking(true).is_ok() {
                if let Ok(tokio_stream) = TcpStream::from_std(std_stream) {
                    let _ = tokio_stream.set_nodelay(true);
                    return Ok(tokio_stream);
                }
            }
        }
    }

    // 3. Fallback to default OS routing (covers corporate VPN-only networks & pure IPv6)
    let fallback = tokio::time::timeout(
        Duration::from_secs(4),
        TcpStream::connect((clean_host, port)),
    )
    .await
    .map_err(|_| format!("connect {clean_host}:{port} timed out"))?
    .map_err(|e| format!("connect {clean_host}:{port}: {e}"))?;
    let _ = fallback.set_nodelay(true);
    Ok(fallback)
}

fn parse_host_port(authority: &str, default_port: u16) -> Option<(String, u16)> {
    let trimmed = authority.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (ip6, tail) = rest.split_once(']')?;
        let port = tail
            .strip_prefix(':')
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(default_port);
        return Some((ip6.to_string(), port));
    }
    if let Some((h, p)) = trimmed.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            return Some((h.to_string(), port));
        }
    }
    if trimmed.is_empty() {
        None
    } else {
        Some((trimmed.to_string(), default_port))
    }
}

async fn handle_proxy_client(
    mut client: TcpStream,
    expected_auth: String,
    nic: PhysicalNic,
) {
    let _ = client.set_nodelay(true);
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 2048];
    let head_end = loop {
        if buf.len() > 16 * 1024 {
            return;
        }
        match tokio::time::timeout(Duration::from_secs(5), client.read(&mut tmp)).await {
            Ok(Ok(0)) | Err(_) | Ok(Err(_)) => return,
            Ok(Ok(n)) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            }
        }
    };

    let head = String::from_utf8_lossy(&buf[..head_end]);
    let mut lines = head.split("\r\n");
    let Some(req_line) = lines.next() else {
        return;
    };
    let mut parts = req_line.split_whitespace();
    let (Some(method), Some(target), Some(_ver)) = (parts.next(), parts.next(), parts.next())
    else {
        return;
    };

    let mut auth_ok = false;
    let mut forwarded_headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("proxy-authorization") {
                if ct_eq(v.trim().as_bytes(), expected_auth.as_bytes()) {
                    auth_ok = true;
                }
                continue;
            }
            if k.trim().eq_ignore_ascii_case("proxy-connection") {
                continue;
            }
        }
        forwarded_headers.push(line.to_string());
    }

    if !auth_ok {
        let _ = client
            .write_all(
                b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"FastDesk\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await;
        return;
    }

    if method.eq_ignore_ascii_case("CONNECT") {
        let Some((host, port)) = parse_host_port(target, 443) else {
            let _ = client
                .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
                .await;
            return;
        };
        match dial_bypass_tcp(&host, port, &nic).await {
            Ok(mut upstream) => {
                if client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await
                    .is_err()
                {
                    return;
                }
                if head_end < buf.len() && upstream.write_all(&buf[head_end..]).await.is_err() {
                    return;
                }
                let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
            }
            Err(_) => {
                let _ = client
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                    .await;
            }
        }
    } else if let Ok(parsed_url) = Url::parse(target) {
        let Some(host) = parsed_url.host_str() else {
            return;
        };
        let port = parsed_url.port_or_known_default().unwrap_or(80);
        let mut path_q = parsed_url.path().to_string();
        if let Some(q) = parsed_url.query() {
            path_q.push('?');
            path_q.push_str(q);
        }
        match dial_bypass_tcp(host, port, &nic).await {
            Ok(mut upstream) => {
                let is_upgrade = forwarded_headers.iter().any(|h| {
                    h.split_once(':')
                        .map(|(k, _)| k.trim().eq_ignore_ascii_case("upgrade"))
                        .unwrap_or(false)
                });
                let mut rebuilt = format!("{method} {path_q} HTTP/1.1\r\n");
                for h in forwarded_headers {
                    if !is_upgrade
                        && h.split_once(':')
                            .map(|(k, _)| k.trim().eq_ignore_ascii_case("connection"))
                            .unwrap_or(false)
                    {
                        continue;
                    }
                    rebuilt.push_str(&h);
                    rebuilt.push_str("\r\n");
                }
                if !is_upgrade {
                    rebuilt.push_str("Connection: close\r\n");
                }
                rebuilt.push_str("\r\n");
                if upstream.write_all(rebuilt.as_bytes()).await.is_err() {
                    return;
                }
                if head_end < buf.len() && upstream.write_all(&buf[head_end..]).await.is_err() {
                    return;
                }
                let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
            }
            Err(_) => {
                let _ = client
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                    .await;
            }
        }
    } else {
        let _ = client
            .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
            .await;
    }
}

/// Start a local authenticated HTTP CONNECT proxy that routes outbound TCP through `nic`.
///
/// Note: for plain `http://` probes, `PhysicalBypassProxy` forces `Connection: close` so each
/// request would pay a fresh TCP 3-way handshake. Use [`probe_http_path_via_physical_nic`] to
/// measure plain `http://` keep-alive latency directly over `nic` (apples-to-apples with
/// keep-alive system proxies and the live WebSocket relay tunnel).
async fn read_http_response_status(
    stream: &mut TcpStream,
    buf: &mut Vec<u8>,
    timeout: Duration,
) -> Option<(u16, bool)> {
    let mut tmp = [0u8; 1024];
    let head_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 16 * 1024 {
            return None;
        }
        let n = tokio::time::timeout(timeout, stream.read(&mut tmp))
            .await
            .ok()?
            .ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
    };

    let head = String::from_utf8_lossy(&buf[..head_end]);
    let mut lines = head.split("\r\n");
    let status_line = lines.next()?;
    let status: u16 = status_line.split_whitespace().nth(1)?.parse().ok()?;
    let mut content_len: usize = 0;
    let mut server_closed = false;
    let mut chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(n) = v.trim().parse::<usize>() {
                    content_len = n;
                }
            } else if k.trim().eq_ignore_ascii_case("connection")
                && v.to_ascii_lowercase().contains("close")
            {
                server_closed = true;
            } else if k.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
        }
    }

    buf.drain(..head_end);
    if status == 204 || status == 304 {
        content_len = 0;
    }
    if chunked {
        server_closed = true;
    } else if content_len > 0 {
        while buf.len() < content_len {
            let n = tokio::time::timeout(timeout, stream.read(&mut tmp))
                .await
                .ok()?
                .ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        buf.drain(..content_len);
    }

    Some((status, !server_closed))
}

async fn probe_http_keepalive_stream(
    mut stream: TcpStream,
    host_header: &str,
    path: &str,
    connect_ms: u32,
) -> Option<u32> {
    let timeout = Duration::from_millis(2200);
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host_header}\r\nConnection: keep-alive\r\n\r\n"
    );
    let mut buf = Vec::with_capacity(512);

    let t_first = std::time::Instant::now();
    tokio::time::timeout(timeout, stream.write_all(req.as_bytes()))
        .await
        .ok()?
        .ok()?;
    let (status, keep_alive) = read_http_response_status(&mut stream, &mut buf, timeout).await?;
    if status >= 500 || status == 404 || status == 405 {
        return None;
    }
    let first_req_ms = (t_first.elapsed().as_millis() as u32).max(1);
    let cold_ms = connect_ms.saturating_add(first_req_ms).max(1);

    let mut warm_samples: Vec<u32> = Vec::with_capacity(3);
    if keep_alive {
        for _ in 0..3 {
            let tw = std::time::Instant::now();
            if tokio::time::timeout(timeout, stream.write_all(req.as_bytes()))
                .await
                .ok()
                .and_then(Result::ok)
                .is_none()
            {
                break;
            }
            let Some((st, ka)) =
                read_http_response_status(&mut stream, &mut buf, timeout).await
            else {
                break;
            };
            if st >= 500 || st == 404 || st == 405 {
                break;
            }
            warm_samples.push((tw.elapsed().as_millis() as u32).max(1));
            if !ka {
                break;
            }
        }
    }

    let warm_ms = if warm_samples.is_empty() {
        first_req_ms
    } else {
        warm_samples.sort_unstable();
        warm_samples[warm_samples.len() / 2]
    };
    Some(warm_ms.saturating_add(cold_ms / 4).max(1))
}

/// Measure plain `http://` relay latency directly over `nic` using a single persistent
/// HTTP/1.1 keep-alive TCP socket (1 cold + median of 3 warm requests).
pub async fn probe_http_path_via_physical_nic(url: &Url, nic: &PhysicalNic) -> Option<u32> {
    if !url.scheme().eq_ignore_ascii_case("http") {
        return None;
    }
    let host = url.host_str()?.trim().trim_matches(['[', ']']);
    let port = url.port_or_known_default().unwrap_or(80);
    let host_header = if port == 80 {
        host.to_string()
    } else {
        format!("{host}:{port}")
    };
    let base_path = url.path().trim_end_matches('/');
    let probe_204_path = format!("{base_path}/generate_204");

    // Dial strictly via physical NIC (never falling back to VPN default route inside the probe)
    let mut v4_targets: Vec<Ipv4Addr> = Vec::new();
    if let Ok(ip) = host.parse::<IpAddr>() {
        if let IpAddr::V4(v4) = ip {
            if !v4.is_loopback() && !is_fake_or_unusable_v4(v4) {
                v4_targets.push(v4);
            }
        }
    } else {
        let h_owned = host.to_string();
        let nic_c = nic.clone();
        if let Ok(real_v4) =
            tokio::task::spawn_blocking(move || resolve_a_via_physical_nic(&h_owned, &nic_c)).await
        {
            v4_targets = real_v4;
        }
    }

    let target_v4 = *v4_targets.first()?;
    let nic_c = nic.clone();
    let t_conn = std::time::Instant::now();
    let std_stream = tokio::task::spawn_blocking(move || {
        connect_v4_via_physical_nic(
            SocketAddrV4::new(target_v4, port),
            &nic_c,
            Duration::from_millis(1600),
        )
    })
    .await
    .ok()?
    .ok()?;
    std_stream.set_nonblocking(true).ok()?;
    let stream = TcpStream::from_std(std_stream).ok()?;
    let _ = stream.set_nodelay(true);
    let connect_ms = (t_conn.elapsed().as_millis() as u32).max(1);

    probe_http_keepalive_stream(stream, &host_header, &probe_204_path, connect_ms).await
}

/// Start a local authenticated HTTP CONNECT proxy that routes outbound TCP through `nic`.
pub async fn start_physical_bypass_proxy(nic: PhysicalNic) -> Option<PhysicalBypassProxy> {
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .ok()?;
    let local_port = listener.local_addr().ok()?.port();

    let mut secret_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut secret_bytes);
    let pass = hex::encode(secret_bytes);
    let expected_auth = format!("Basic {}", B64_STD.encode(format!("fd:{pass}")));
    let url = Url::parse(&format!("http://fd:{pass}@127.0.0.1:{local_port}")).ok()?;

    let accept_task = tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, peer)) if peer.ip().is_loopback() => {
                    let auth = expected_auth.clone();
                    let nic_c = nic.clone();
                    tokio::spawn(handle_proxy_client(stream, auth, nic_c));
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    });

    Some(PhysicalBypassProxy { url, accept_task })
}

pub fn normalize_http_proxy_url(raw: &str) -> Option<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let parsed = Url::parse(&candidate).ok()?;
    let scheme = parsed.scheme();
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    parsed.host_str()?;
    parsed.port_or_known_default()?;
    Some(parsed)
}

#[cfg(any(target_os = "macos", test))]
fn parse_scutil_proxy_output(output: &str) -> Option<Url> {
    let mut http_enabled = false;
    let mut http_host: Option<String> = None;
    let mut http_port: Option<u16> = None;
    let mut https_enabled = false;
    let mut https_host: Option<String> = None;
    let mut https_port: Option<u16> = None;

    for line in output.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "HTTPEnable" => http_enabled = val == "1",
            "HTTPProxy" if !val.is_empty() => http_host = Some(val.to_string()),
            "HTTPPort" => http_port = val.parse::<u16>().ok().filter(|&p| p > 0),
            "HTTPSEnable" => https_enabled = val == "1",
            "HTTPSProxy" if !val.is_empty() => https_host = Some(val.to_string()),
            "HTTPSPort" => https_port = val.parse::<u16>().ok().filter(|&p| p > 0),
            _ => {}
        }
    }

    if https_enabled {
        if let (Some(h), Some(p)) = (https_host.as_deref(), https_port) {
            if let Some(u) = normalize_http_proxy_url(&format!("http://{h}:{p}")) {
                return Some(u);
            }
        }
    }
    if http_enabled {
        if let (Some(h), Some(p)) = (http_host.as_deref(), http_port) {
            if let Some(u) = normalize_http_proxy_url(&format!("http://{h}:{p}")) {
                return Some(u);
            }
        }
    }
    None
}

#[cfg(any(target_os = "windows", test))]
fn parse_windows_proxy_server(raw: &str) -> Option<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains('=') {
        return normalize_http_proxy_url(trimmed);
    }
    let mut https_val: Option<&str> = None;
    let mut http_val: Option<&str> = None;
    for part in trimmed.split(';') {
        let Some((scheme, addr)) = part.split_once('=') else {
            continue;
        };
        let s = scheme.trim();
        let a = addr.trim();
        if s.eq_ignore_ascii_case("https") && !a.is_empty() {
            https_val = Some(a);
        } else if s.eq_ignore_ascii_case("http") && !a.is_empty() {
            http_val = Some(a);
        }
    }
    https_val
        .and_then(normalize_http_proxy_url)
        .or_else(|| http_val.and_then(normalize_http_proxy_url))
}

/// Detect an HTTP CONNECT proxy from environment variables or OS system proxy settings
/// (macOS `scutil --proxy`, Windows `Internet Settings`). Used as a relay transport candidate
/// when direct physical-NIC access is degraded or blocked.
pub fn detect_system_http_proxy() -> Option<Url> {
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(val) = std::env::var(key) {
            if let Some(u) = normalize_http_proxy_url(&val) {
                return Some(u);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
            .arg("--proxy")
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(u) = parse_scutil_proxy_output(&text) {
                    return Some(u);
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
        let enabled = std::process::Command::new("reg")
            .args(["query", key, "/v", "ProxyEnable"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                let s = String::from_utf8_lossy(&o.stdout);
                s.contains("0x1") || s.split_whitespace().last() == Some("1")
            })
            .unwrap_or(false);
        if enabled {
            if let Ok(out) = std::process::Command::new("reg")
                .args(["query", key, "/v", "ProxyServer"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout);
                    for line in s.lines() {
                        if let Some(idx) = line.find("REG_SZ") {
                            let val = line[idx + "REG_SZ".len()..].trim();
                            if let Some(u) = parse_windows_proxy_server(val) {
                                return Some(u);
                            }
                        }
                    }
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_a_query_and_response_parser_roundtrip() {
        let q = build_dns_a_query("aps1-1.relay.n0.iroh.link", 0x1234).unwrap();
        assert_eq!(&q[0..2], &[0x12, 0x34]);

        // Synthetic DNS response with 1 question + 1 compressed-name A answer = 5.223.60.113
        let mut resp = q.clone();
        resp[2] = 0x81;
        resp[3] = 0x80;
        resp[7] = 0x01; // ANCOUNT = 1
        resp.extend_from_slice(&[
            0xC0, 0x0C, // pointer to QNAME
            0x00, 0x01, // TYPE A
            0x00, 0x01, // CLASS IN
            0x00, 0x00, 0x00, 0x3C, // TTL 60
            0x00, 0x04, // RDLENGTH 4
            5, 223, 60, 113,
        ]);
        let ips = parse_dns_a_response(&resp, 0x1234);
        assert_eq!(ips, vec![Ipv4Addr::new(5, 223, 60, 113)]);
        assert!(parse_dns_a_response(&resp, 0x9999).is_empty());
    }

    #[tokio::test]
    async fn connect_proxy_enforces_auth_and_tunnels_bytes() {
        let echo_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let echo_port = echo_listener.local_addr().unwrap().port();
        let echo_task = tokio::spawn(async move {
            if let Ok((mut s, _)) = echo_listener.accept().await {
                let mut buf = [0u8; 16];
                if let Ok(n) = s.read(&mut buf).await {
                    let _ = s.write_all(&buf[..n]).await;
                }
            }
        });

        let dummy_nic = PhysicalNic {
            name: "lo0".into(),
            friendly_name: "lo0".into(),
            index: 0,
            ip: Ipv4Addr::LOCALHOST,
            prefix_len: 8,
            has_gateway: false,
            gateway_ip: None,
            ipv6_addrs: Vec::new(),
            score: 1,
        };
        let proxy = start_physical_bypass_proxy(dummy_nic).await.unwrap();
        let port = proxy.url.port().unwrap();

        // 1. Missing auth must return 407
        {
            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(
                format!("CONNECT 127.0.0.1:{echo_port} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
            let mut r = [0u8; 128];
            let n = s.read(&mut r).await.unwrap();
            assert!(String::from_utf8_lossy(&r[..n]).starts_with("HTTP/1.1 407"));
        }

        // 2. Valid auth connects and relays payload cleanly
        {
            let creds = B64_STD.encode(format!(
                "{}:{}",
                proxy.url.username(),
                proxy.url.password().unwrap_or("")
            ));
            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(
                format!(
                    "CONNECT 127.0.0.1:{echo_port} HTTP/1.1\r\nHost: 127.0.0.1\r\nProxy-Authorization: Basic {creds}\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
            let mut r = [0u8; 128];
            let n = s.read(&mut r).await.unwrap();
            assert!(String::from_utf8_lossy(&r[..n]).starts_with("HTTP/1.1 200"));

            s.write_all(b"ping-sg").await.unwrap();
            let n2 = s.read(&mut r).await.unwrap();
            assert_eq!(&r[..n2], b"ping-sg");
        }

        echo_task.abort();
    }

    #[test]
    fn normalize_http_proxy_url_handles_schemes_and_rejects_socks() {
        assert_eq!(
            normalize_http_proxy_url("127.0.0.1:7890")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:7890/"
        );
        assert_eq!(
            normalize_http_proxy_url("http://127.0.0.1:7890")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:7890/"
        );
        assert!(normalize_http_proxy_url("socks5://127.0.0.1:7891").is_none());
        assert!(normalize_http_proxy_url("   ").is_none());
    }

    #[test]
    fn parse_scutil_proxy_output_prefers_https_then_http() {
        let sample = r#"
<dictionary> {
  HTTPEnable : 1
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7891
  HTTPSProxy : 127.0.0.1
  SOCKSEnable : 1
  SOCKSPort : 7892
  SOCKSProxy : 127.0.0.1
}
"#;
        assert_eq!(
            parse_scutil_proxy_output(sample).unwrap().as_str(),
            "http://127.0.0.1:7891/"
        );

        let disabled = "HTTPEnable : 0\nHTTPSEnable : 0\nHTTPProxy : 127.0.0.1\nHTTPPort : 7890\n";
        assert!(parse_scutil_proxy_output(disabled).is_none());
    }

    #[test]
    fn parse_windows_proxy_server_handles_plain_and_scoped_values() {
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:7890")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:7890/"
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:8080;https=127.0.0.1:8443;socks=127.0.0.1:1080")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:8443/"
        );
        assert!(parse_windows_proxy_server("socks=127.0.0.1:1080").is_none());
    }

    #[tokio::test]
    async fn http_keepalive_probe_reuses_single_tcp_connection() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepts = Arc::new(AtomicUsize::new(0));
        let reqs = Arc::new(AtomicUsize::new(0));
        let acc_c = Arc::clone(&accepts);
        let req_c = Arc::clone(&reqs);

        let srv = tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                acc_c.fetch_add(1, Ordering::SeqCst);
                let rc = Arc::clone(&req_c);
                tokio::spawn(async move {
                    let mut buf = [0u8; 512];
                    loop {
                        match s.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {
                                rc.fetch_add(1, Ordering::SeqCst);
                                let _ = s
                                    .write_all(
                                        b"HTTP/1.1 204 No Content\r\nConnection: keep-alive\r\n\r\n",
                                    )
                                    .await;
                            }
                        }
                    }
                });
            }
        });

        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let score = probe_http_keepalive_stream(stream, "127.0.0.1", "/generate_204", 5).await;
        srv.abort();
        assert!(score.is_some());
        assert_eq!(accepts.load(Ordering::SeqCst), 1);
        assert_eq!(reqs.load(Ordering::SeqCst), 4);
    }
}

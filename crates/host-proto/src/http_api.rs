use crate::identity::HostIdentity;
use crate::rtsp::NegotiatedStreamParams;
use openssl::ssl::{SslAcceptor, SslMethod, SslVerifyMode};
use openssl::x509::X509;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub struct LaunchRequest {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub rikey: [u8; 16],
    pub rikey_id: u32,
}

pub struct HttpApiDeps {
    pub hostname: String,
    pub http_port: u16,
    pub https_port: u16,
    pub rtsp_port: u16,
    pub codec_mask: u32,
    pub identity: Arc<HostIdentity>,
    pub internal_pin_token: Option<String>,
    pub current_game: Arc<AtomicU32>,
    pub on_launch: Arc<dyn Fn(LaunchRequest) -> Result<(), String> + Send + Sync>,
    pub on_cancel: Arc<dyn Fn() + Send + Sync>,
    pub stop: Arc<AtomicBool>,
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

fn parse_query_params(raw_path: &str) -> (String, HashMap<String, String>) {
    let mut map = HashMap::new();
    let (path, qs) = match raw_path.split_once('?') {
        Some((p, q)) => (p.to_string(), q),
        None => (raw_path.to_string(), ""),
    };
    for pair in qs.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        map.insert(k.to_ascii_lowercase(), url_decode_simple(v));
    }
    (path, map)
}

fn url_decode_simple(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(val) = u8::from_str_radix(
                std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""),
                16,
            ) {
                out.push(val);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn read_http_request<R: Read>(reader: &mut R) -> Option<(String, String, String)> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    loop {
        match reader.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 65536 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    if buf.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&buf);
    let first = text.lines().next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let raw_path = parts.next()?.to_string();
    let mut host_hdr = String::new();
    for line in text.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("host") {
                host_hdr = v.trim().to_string();
                break;
            }
        }
    }
    Some((method, raw_path, host_hdr))
}

fn write_xml_response<W: Write>(writer: &mut W, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = writer.write_all(resp.as_bytes());
    let _ = writer.flush();
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn parse_mode_triple(mode: &str) -> (u32, u32, u32) {
    let parts: Vec<u32> = mode
        .split('x')
        .filter_map(|p| p.trim().parse::<u32>().ok())
        .collect();
    if parts.len() >= 3 {
        (parts[0].max(640), parts[1].max(480), parts[2].clamp(15, 240))
    } else if parts.len() == 2 {
        (parts[0].max(640), parts[1].max(480), 60)
    } else {
        (1920, 1080, 60)
    }
}

fn handle_api_request(
    deps: &HttpApiDeps,
    raw_path: &str,
    host_hdr: &str,
    local_addr_ip: String,
    peer_is_loopback: bool,
    is_tls: bool,
    peer_cert: Option<&X509>,
) -> (&'static str, String) {
    let (path, params) = parse_query_params(raw_path);
    let paired_tls = is_tls
        && peer_cert
            .map(|c| deps.identity.is_cert_paired(c))
            .unwrap_or(false);
    let uid = params.get("uniqueid").map(|s| s.as_str()).unwrap_or("");

    match path.as_str() {
        "/serverinfo" => {
            let pair_status = if paired_tls {
                1
            } else if !is_tls && !uid.is_empty() && deps.identity.is_uid_paired(uid) {
                // Plaintext serverinfo returns 0 by Moonlight spec; client confirms via HTTPS /serverinfo
                0
            } else {
                0
            };
            let cg = deps.current_game.load(Ordering::Relaxed);
            let state_str = if cg != 0 {
                "SUNSHINE_SERVER_BUSY"
            } else {
                "SUNSHINE_SERVER_FREE"
            };
            let host_xml = xml_escape(&deps.hostname);
            let body = format!(
                concat!(
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?>",
                    "<root status_code=\"200\">",
                    "<hostname>{host}</hostname>",
                    "<appversion>7.1.431.-1</appversion>",
                    "<GfeVersion>3.23.0.74</GfeVersion>",
                    "<uniqueid>{uid}</uniqueid>",
                    "<HttpsPort>{https_p}</HttpsPort>",
                    "<ExternalPort>{http_p}</ExternalPort>",
                    "<MaxLumaPixelsHEVC>1869449984</MaxLumaPixelsHEVC>",
                    "<mac>00:00:00:00:00:00</mac>",
                    "<Permission>0</Permission>",
                    "<LocalIP>{lip}</LocalIP>",
                    "<ServerCodecModeSupport>{cmask}</ServerCodecModeSupport>",
                    "<PairStatus>{ps}</PairStatus>",
                    "<currentgame>{cg}</currentgame>",
                    "<currentgameuuid/>",
                    "<state>{st}</state>",
                    "</root>"
                ),
                host = host_xml,
                uid = deps.identity.unique_id,
                https_p = deps.https_port,
                http_p = deps.http_port,
                lip = xml_escape(&local_addr_ip),
                cmask = deps.codec_mask,
                ps = pair_status,
                cg = cg,
                st = state_str,
            );
            ("200 OK", body)
        }
        "/internal/approve-pin" => {
            if is_tls || !peer_is_loopback {
                return (
                    "403 Forbidden",
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"403\"/>".into(),
                );
            }
            let expected = deps.internal_pin_token.as_deref().unwrap_or("").trim();
            let provided = params.get("token").map(|s| s.trim()).unwrap_or("");
            let pin = params.get("pin").map(|s| s.trim()).unwrap_or("");
            if expected.is_empty()
                || !ct_eq(provided.as_bytes(), expected.as_bytes())
                || pin.len() != 4
                || !pin.bytes().all(|b| b.is_ascii_digit())
            {
                return (
                    "401 Unauthorized",
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"401\"/>".into(),
                );
            }
            deps.identity.approve_pin(pin);
            (
                "200 OK",
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"200\" approved=\"1\"/>".into(),
            )
        }
        "/pair" => {
            let body = deps.identity.handle_pair_query(&params, is_tls, peer_cert);
            ("200 OK", body)
        }
        "/unpair" => {
            if !paired_tls {
                return (
                    "401 Unauthorized",
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"401\" status_message=\"Authentication required\"/>".into(),
                );
            }
            deps.identity.unpair_uid(uid);
            (
                "200 OK",
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"200\"/>".into(),
            )
        }
        "/applist" => {
            if !paired_tls {
                return (
                    "401 Unauthorized",
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"401\" status_message=\"Client not paired\"/>".into(),
                );
            }
            let body = concat!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?>",
                "<root status_code=\"200\">",
                "<App><IsHdrSupported>1</IsHdrSupported><AppTitle>Desktop</AppTitle><ID>1</ID></App>",
                "</root>"
            )
            .to_string();
            ("200 OK", body)
        }
        "/launch" | "/resume" => {
            if !paired_tls {
                return (
                    "401 Unauthorized",
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"401\" status_message=\"Client not paired\"/>".into(),
                );
            }
            let mode = params
                .get("mode")
                .map(|s| s.as_str())
                .unwrap_or("1920x1080x60");
            let (w, h, fps) = parse_mode_triple(mode);

            let mut rikey = [0u8; 16];
            if let Some(hex_k) = params.get("rikey") {
                if let Ok(bytes) = hex::decode(hex_k.trim()) {
                    let n = bytes.len().min(16);
                    rikey[..n].copy_from_slice(&bytes[..n]);
                }
            }
            let rikey_id = params
                .get("rikeyid")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);

            match (deps.on_launch)(LaunchRequest {
                width: w,
                height: h,
                fps,
                rikey,
                rikey_id,
            }) {
                Ok(()) => {
                    deps.current_game.store(1, Ordering::Relaxed);
                    // Extract host IP from Host header if present (matches client's exact route IP,
                    // e.g. 127.0.0.2 over P2P bridge or 100.x over Tailscale!)
                    let rtsp_host = host_hdr
                        .rsplit_once(':')
                        .map(|(h, _)| h)
                        .unwrap_or(host_hdr)
                        .trim();
                    let rtsp_host = if rtsp_host.is_empty() {
                        local_addr_ip.as_str()
                    } else {
                        rtsp_host
                    };
                    let url = format!("rtsp://{rtsp_host}:{}", deps.rtsp_port);
                    let tag = if path == "/resume" { "resume" } else { "gamesession" };
                    let body = format!(
                        "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"200\"><{tag}>1</{tag}><sessionUrl0>{}</sessionUrl0></root>",
                        xml_escape(&url)
                    );
                    ("200 OK", body)
                }
                Err(e) => {
                    let esc = xml_escape(&e);
                    let body = format!(
                        "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"500\" status_message=\"{esc}\"><status_message>{esc}</status_message></root>"
                    );
                    ("200 OK", body)
                }
            }
        }
        "/cancel" => {
            if !paired_tls {
                return (
                    "401 Unauthorized",
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"401\" status_message=\"Client not paired\"/>".into(),
                );
            }
            deps.current_game.store(0, Ordering::Relaxed);
            (deps.on_cancel)();
            (
                "200 OK",
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"200\"><cancel>1</cancel></root>".into(),
            )
        }
        _ => (
            "404 Not Found",
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"404\"/>".into(),
        ),
    }
}

fn serve_plain_conn(mut stream: TcpStream, deps: Arc<HttpApiDeps>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let local_ip = stream
        .local_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into());
    let peer_is_loopback = stream
        .peer_addr()
        .map(|a| a.ip().is_loopback())
        .unwrap_or(false);
    if let Some((_method, raw_path, host_hdr)) = read_http_request(&mut stream) {
        let (status, body) = handle_api_request(
            &deps,
            &raw_path,
            &host_hdr,
            local_ip,
            peer_is_loopback,
            false,
            None,
        );
        write_xml_response(&mut stream, status, &body);
    }
}

fn serve_tls_conn(stream: TcpStream, acceptor: Arc<SslAcceptor>, deps: Arc<HttpApiDeps>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let local_ip = stream
        .local_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into());
    let peer_is_loopback = stream
        .peer_addr()
        .map(|a| a.ip().is_loopback())
        .unwrap_or(false);
    let Ok(mut tls) = acceptor.accept(stream) else {
        return;
    };
    let peer_cert = tls.ssl().peer_certificate();
    if let Some((_method, raw_path, host_hdr)) = read_http_request(&mut tls) {
        let (status, body) = handle_api_request(
            &deps,
            &raw_path,
            &host_hdr,
            local_ip,
            peer_is_loopback,
            true,
            peer_cert.as_ref(),
        );
        write_xml_response(&mut tls, status, &body);
    }
    let _ = tls.shutdown();
}

pub fn spawn_http_https_servers(
    deps: Arc<HttpApiDeps>,
) -> Result<(std::thread::JoinHandle<()>, std::thread::JoinHandle<()>), String> {
    let http_listener = TcpListener::bind(("0.0.0.0", deps.http_port))
        .map_err(|e| format!("bind host HTTP :{}: {e}", deps.http_port))?;
    let _ = http_listener.set_nonblocking(true);

    let https_listener = TcpListener::bind(("0.0.0.0", deps.https_port))
        .map_err(|e| format!("bind host HTTPS :{}: {e}", deps.https_port))?;
    let _ = https_listener.set_nonblocking(true);

    let mut builder = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls_server())
        .map_err(|e| format!("ssl acceptor init: {e}"))?;
    builder
        .set_certificate(&deps.identity.cert)
        .map_err(|e| format!("ssl set cert: {e}"))?;
    builder
        .set_private_key(&deps.identity.pkey)
        .map_err(|e| format!("ssl set key: {e}"))?;
    // Request client cert without CA verification (Moonlight uses self-signed client certs pinned by SHA-256)
    builder.set_verify_callback(SslVerifyMode::PEER, |_, _| true);
    let acceptor = Arc::new(builder.build());

    let deps_http = Arc::clone(&deps);
    let http_thread = std::thread::spawn(move || {
        while !deps_http.stop.load(Ordering::Relaxed) {
            match http_listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let d = Arc::clone(&deps_http);
                    std::thread::spawn(move || serve_plain_conn(stream, d));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => break,
            }
        }
    });

    let deps_https = Arc::clone(&deps);
    let https_thread = std::thread::spawn(move || {
        while !deps_https.stop.load(Ordering::Relaxed) {
            match https_listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let a = Arc::clone(&acceptor);
                    let d = Arc::clone(&deps_https);
                    std::thread::spawn(move || serve_tls_conn(stream, a, d));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => break,
            }
        }
    });

    Ok((http_thread, https_thread))
}

#[allow(dead_code)]
pub fn default_stream_params_from_launch(req: &LaunchRequest) -> NegotiatedStreamParams {
    NegotiatedStreamParams {
        width: req.width,
        height: req.height,
        fps: req.fps,
        bitrate_kbps: 60_000,
        packet_size: 1024,
        codec_mode: 2,
    }
}

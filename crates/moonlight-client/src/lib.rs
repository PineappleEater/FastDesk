use openssl::asn1::Asn1Time;
use openssl::bn::BigNum;
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::sign::{Signer, Verifier};
use openssl::ssl::{SslConnector, SslMethod, SslVerifyMode};
use openssl::symm::{Cipher, Crypter, Mode};
use openssl::x509::{X509Builder, X509NameBuilder, X509};
use rand::{Rng, RngCore};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostServerInfo {
    pub hostname: String,
    pub ip: String,
    pub http_port: u16,
    pub https_port: u16,
    pub app_version: String,
    pub gfe_version: String,
    pub codec_mask: u32,
    pub paired: bool,
    pub current_game: u32,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteApp {
    pub id: u32,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchSessionInfo {
    pub ip: String,
    pub http_port: u16,
    pub https_port: u16,
    pub app_version: String,
    pub gfe_version: String,
    pub rtsp_session_url: String,
    pub codec_mask: u32,
    pub rikey: [u8; 16],
    pub rikey_id: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub app_id: u32,
    #[serde(default)]
    pub local_udp_video_port: u16,
    #[serde(default)]
    pub local_udp_control_port: u16,
    #[serde(default)]
    pub local_udp_audio_port: u16,
}

pub struct ClientIdentity {
    pub unique_id: String,
    pub cert_pem: Vec<u8>,
    pub key_pem: Vec<u8>,
    pub cert: X509,
    pub pkey: PKey<Private>,
}

static IDENTITY_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn write_file_atomic(path: &Path, bytes: &[u8], secret: bool) -> Result<(), String> {
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    let mut f = fs::File::create(&tmp).map_err(|e| format!("create tmp {}: {e}", tmp.display()))?;
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::PermissionsExt;
        let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = secret;
    f.write_all(bytes).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    let _ = f.sync_all();
    drop(f);
    fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))
}

impl ClientIdentity {
    pub fn load_or_create() -> Result<Self, String> {
        let _guard = IDENTITY_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let base = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("FastDesk")
            .join("identity");
        fs::create_dir_all(&base).map_err(|e| format!("create identity dir: {e}"))?;

        let cert_path = base.join("client.pem");
        let key_path = base.join("client.key");
        let uid_path = base.join("uniqueid.txt");

        if cert_path.exists() && key_path.exists() && uid_path.exists() {
            let cert_pem = fs::read(&cert_path).map_err(|e| format!("read cert: {e}"))?;
            let key_pem = fs::read(&key_path).map_err(|e| format!("read key: {e}"))?;
            let unique_id = fs::read_to_string(&uid_path)
                .map_err(|e| format!("read uid: {e}"))?
                .trim()
                .to_string();
            let cert = X509::from_pem(&cert_pem).map_err(|e| format!("parse cert: {e}"))?;
            let pkey = PKey::private_key_from_pem(&key_pem).map_err(|e| format!("parse key: {e}"))?;
            return Ok(Self {
                unique_id,
                cert_pem,
                key_pem,
                cert,
                pkey,
            });
        }

        // Generate RSA 2048 key + self-signed X.509 cert compatible with Apollo/Sunshine
        let rsa = Rsa::generate(2048).map_err(|e| format!("rsa generate: {e}"))?;
        let pkey = PKey::from_rsa(rsa).map_err(|e| format!("pkey: {e}"))?;

        let mut name_builder = X509NameBuilder::new().map_err(|e| e.to_string())?;
        name_builder
            .append_entry_by_text("CN", "NVIDIA GameStream Client")
            .map_err(|e| e.to_string())?;
        let name = name_builder.build();

        let mut builder = X509Builder::new().map_err(|e| e.to_string())?;
        builder.set_version(2).map_err(|e| e.to_string())?;
        let serial = BigNum::from_u32(1).map_err(|e| e.to_string())?;
        let serial_asn1 = serial.to_asn1_integer().map_err(|e| e.to_string())?;
        builder.set_serial_number(&serial_asn1).map_err(|e| e.to_string())?;
        builder.set_subject_name(&name).map_err(|e| e.to_string())?;
        builder.set_issuer_name(&name).map_err(|e| e.to_string())?;
        builder.set_pubkey(&pkey).map_err(|e| e.to_string())?;
        // Backdate not_before by 1 day to avoid clock-skew rejection on remote hosts
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let not_before = Asn1Time::from_unix((now_secs - 86_400).max(0))
            .or_else(|_| Asn1Time::days_from_now(0))
            .map_err(|e| e.to_string())?;
        let not_after = Asn1Time::days_from_now(3650).map_err(|e| e.to_string())?;
        builder.set_not_before(&not_before).map_err(|e| e.to_string())?;
        builder.set_not_after(&not_after).map_err(|e| e.to_string())?;
        builder
            .sign(&pkey, MessageDigest::sha256())
            .map_err(|e| format!("sign x509: {e}"))?;

        let cert = builder.build();
        let cert_pem = cert.to_pem().map_err(|e| e.to_string())?;
        let key_pem = pkey.private_key_to_pem_pkcs8().map_err(|e| e.to_string())?;

        let mut uid_bytes = [0u8; 8];
        rand::thread_rng().fill_bytes(&mut uid_bytes);
        let unique_id = hex::encode(uid_bytes);

        write_file_atomic(&cert_path, &cert_pem, false)?;
        write_file_atomic(&key_path, &key_pem, true)?;
        write_file_atomic(&uid_path, unique_id.as_bytes(), false)?;

        Ok(Self {
            unique_id,
            cert_pem,
            key_pem,
            cert,
            pkey,
        })
    }

    pub fn cert_signature_bytes(&self) -> Vec<u8> {
        self.cert.signature().as_slice().to_vec()
    }
}

fn rand_uuid() -> String {
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
        u16::from_be_bytes([b[4], b[5]]),
        u16::from_be_bytes([b[6], b[7]]),
        u16::from_be_bytes([b[8], b[9]]),
        u64::from_be_bytes([0, 0, b[10], b[11], b[12], b[13], b[14], b[15]])
    )
}

fn resolve_socket_addr(host: &str, port: u16) -> Result<SocketAddr, String> {
    let trimmed = host.trim().trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, port));
    }
    (trimmed, port)
        .to_socket_addrs()
        .map_err(|e| format!("resolve {trimmed}:{port} failed: {e}"))?
        .next()
        .ok_or_else(|| format!("no socket address resolved for {trimmed}:{port}"))
}

fn format_host_header(host: &str, port: u16) -> String {
    let trimmed = host.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.contains(':') {
        format!("[{trimmed}]:{port}")
    } else {
        format!("{trimmed}:{port}")
    }
}

fn http_get_plain(ip: &str, port: u16, path: &str, timeout_secs: u64) -> Result<String, String> {
    let addr = resolve_socket_addr(ip, port)?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| format!("TCP connect {ip}:{port} failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(timeout_secs)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let host_hdr = format_host_header(ip, port);
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host_hdr}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("HTTP write: {e}"))?;

    let mut raw = Vec::new();
    stream
        .take(2 * 1024 * 1024)
        .read_to_end(&mut raw)
        .map_err(|e| format!("HTTP read: {e}"))?;
    extract_http_body(&raw)
}

fn pinned_certs_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("FastDesk")
        .join("moonlight_pinned_certs.json")
}

fn load_pinned_certs() -> HashMap<String, String> {
    let p = pinned_certs_path();
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<HashMap<String, String>>(&s).ok())
        .unwrap_or_default()
}

pub const CERT_PIN_MISMATCH_PREFIX: &str = "CERT_PIN_MISMATCH:";

pub fn is_cert_pin_mismatch(err: &str) -> bool {
    err.starts_with(CERT_PIN_MISMATCH_PREFIX)
}

fn is_loopback_host(ip: &str) -> bool {
    let clean = ip.trim().trim_matches(&['[', ']'][..]);
    if clean.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match clean.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.is_loopback() || v4.is_unspecified(),
        Ok(IpAddr::V6(v6)) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6
                    .to_ipv4_mapped()
                    .map(|v4| v4.is_loopback() || v4.is_unspecified())
                    .unwrap_or(false)
        }
        Err(_) => false,
    }
}

fn pinned_cert_for(ip: &str, https_port: u16) -> Option<String> {
    if is_loopback_host(ip) {
        return None;
    }
    let clean_ip = ip.trim().trim_matches(&['[', ']'][..]);
    let key = format!("{clean_ip}:{https_port}");
    let _guard = IDENTITY_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    load_pinned_certs().get(&key).cloned()
}

pub fn has_pinned_cert(ip: &str, https_port: u16) -> bool {
    pinned_cert_for(ip, https_port).is_some()
}

/// Remove a peer's TOFU-pinned TLS certificate fingerprint(s) so the user can explicitly
/// re-trust and re-pair a host whose certificate legitimately rotated (e.g. after reinstall).
pub fn clear_pinned_cert(ip: &str, https_port: u16) -> bool {
    if is_loopback_host(ip) {
        return false;
    }
    let clean_ip = ip.trim().trim_matches(&['[', ']'][..]);
    if clean_ip.is_empty() {
        return false;
    }
    let _guard = IDENTITY_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut map = load_pinned_certs();
    let exact_key = format!("{clean_ip}:{https_port}");
    let prefix = format!("{clean_ip}:");
    let before = map.len();
    map.remove(&exact_key);
    map.retain(|k, _| !k.starts_with(&prefix));
    if map.len() != before {
        let p = pinned_certs_path();
        if let Ok(bytes) = serde_json::to_vec_pretty(&map) {
            let _ = write_file_atomic(&p, &bytes, true);
        }
        true
    } else {
        false
    }
}

fn save_pinned_cert(ip: &str, port: u16, sha256_hex: &str) {
    if is_loopback_host(ip) {
        // Loopback bridges multiplex multiple iroh peers (already authenticated by Ed25519 + HMAC)
        return;
    }
    let clean_ip = ip.trim().trim_matches(&['[', ']'][..]);
    let _guard = IDENTITY_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut map = load_pinned_certs();
    let key = format!("{clean_ip}:{port}");
    if map.get(&key).map(|v| v.as_str()) == Some(sha256_hex) {
        return;
    }
    map.insert(key, sha256_hex.to_string());
    let p = pinned_certs_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&map) {
        let _ = write_file_atomic(&p, &bytes, true);
    }
}

fn verify_or_pin_peer_cert(
    ip: &str,
    port: u16,
    peer_cert: &X509,
    explicit_expected_sha256: Option<&str>,
) -> Result<(), String> {
    let der = peer_cert
        .to_der()
        .map_err(|e| format!("peer cert der: {e}"))?;
    let actual_hex = hex::encode(sha256(&der));
    if let Some(expected) = explicit_expected_sha256 {
        if actual_hex != expected {
            return Err(format!(
                "{CERT_PIN_MISMATCH_PREFIX}HTTPS 服务端证书与配对握手证书不一致，疑似中间人劫持，已中止连接"
            ));
        }
        save_pinned_cert(ip, port, &actual_hex);
        return Ok(());
    }
    if is_loopback_host(ip) {
        return Ok(());
    }
    let clean_ip = ip.trim().trim_matches(&['[', ']'][..]);
    let key = format!("{clean_ip}:{port}");
    let pinned = {
        let _guard = IDENTITY_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        load_pinned_certs().get(&key).cloned()
    };
    if let Some(expected) = pinned {
        if expected != actual_hex {
            return Err(format!(
                "{CERT_PIN_MISMATCH_PREFIX}被控端安全证书指纹发生变化（与已配对证书不匹配），如对方重装过 FastDesk 请确认设备后重新配对"
            ));
        }
    } else {
        // Legacy already-paired host before TOFU pinning: pin on first verified TLS session
        save_pinned_cert(ip, port, &actual_hex);
    }
    Ok(())
}

fn http_get_tls(
    id: &ClientIdentity,
    ip: &str,
    port: u16,
    path: &str,
    timeout_secs: u64,
) -> Result<String, String> {
    http_get_tls_pinned(id, ip, port, path, timeout_secs, None)
}

fn http_get_tls_pinned(
    id: &ClientIdentity,
    ip: &str,
    port: u16,
    path: &str,
    timeout_secs: u64,
    expected_cert_sha256: Option<&str>,
) -> Result<String, String> {
    let mut builder = SslConnector::builder(SslMethod::tls()).map_err(|e| format!("ssl ctx: {e}"))?;
    builder.set_verify(SslVerifyMode::NONE);
    builder
        .set_certificate(&id.cert)
        .map_err(|e| format!("set client cert: {e}"))?;
    builder
        .set_private_key(&id.pkey)
        .map_err(|e| format!("set client key: {e}"))?;
    let connector = builder.build();

    let addr = resolve_socket_addr(ip, port)?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| format!("HTTPS TCP connect {ip}:{port} failed: {e}"))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(timeout_secs)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));

    let mut ssl = connector
        .configure()
        .map_err(|e| format!("ssl configure: {e}"))?
        .verify_hostname(false)
        .connect(ip.trim_matches(&['[', ']'][..]), tcp)
        .map_err(|e| format!("TLS handshake {ip}:{port} failed: {e}"))?;

    let peer_cert = ssl
        .ssl()
        .peer_certificate()
        .ok_or_else(|| "TLS peer presented no certificate".to_string())?;
    verify_or_pin_peer_cert(ip, port, &peer_cert, expected_cert_sha256)?;

    let host_hdr = format_host_header(ip, port);
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host_hdr}\r\nConnection: close\r\n\r\n");
    ssl.write_all(req.as_bytes())
        .map_err(|e| format!("HTTPS write: {e}"))?;

    let mut raw = Vec::new();
    let read_res = ssl.take(2 * 1024 * 1024).read_to_end(&mut raw);
    if let Err(e) = read_res {
        // OpenSSL 3 frequently reports UnexpectedEof on HTTP/1.1 Connection: close from Sunshine/Apollo
        // when the server closes TCP without TLS close_notify; reject timeouts/incomplete reads.
        let is_eof_like = matches!(
            e.kind(),
            std::io::ErrorKind::UnexpectedEof
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::BrokenPipe
        ) || e.to_string().to_ascii_lowercase().contains("unexpected eof");
        if !is_eof_like || !http_response_looks_complete(&raw) {
            return Err(format!("HTTPS read failed: {e}"));
        }
    }
    extract_http_body(&raw)
}

fn parse_http_headers(headers: &str) -> (Option<usize>, bool) {
    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;
    for line in headers.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let name = k.trim().to_ascii_lowercase();
            let val = v.trim().to_ascii_lowercase();
            if name == "content-length" {
                content_length = val.parse::<usize>().ok();
            } else if name == "transfer-encoding"
                && val.split(',').any(|tok| tok.trim() == "chunked")
            {
                is_chunked = true;
            }
        }
    }
    (content_length, is_chunked)
}

fn http_response_looks_complete(raw: &[u8]) -> bool {
    let Some(pos) = find_bytes(raw, b"\r\n\r\n") else {
        return false;
    };
    let headers = String::from_utf8_lossy(&raw[..pos]);
    let body = &raw[pos + 4..];
    let (cl, is_chunked) = parse_http_headers(&headers);
    if is_chunked {
        find_bytes(body, b"0\r\n\r\n").is_some()
    } else if let Some(expected) = cl {
        body.len() >= expected
    } else {
        !body.is_empty()
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn extract_http_body(raw: &[u8]) -> Result<String, String> {
    let Some(pos) = find_bytes(raw, b"\r\n\r\n") else {
        let preview = String::from_utf8_lossy(&raw[..raw.len().min(120)]);
        return Err(format!("malformed HTTP response: {preview}"));
    };
    let headers = String::from_utf8_lossy(&raw[..pos]);
    let status_line = headers.lines().next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    if status_code < 200 || status_code >= 300 {
        return Err(format!("HTTP error status: {status_line}"));
    }
    let body_bytes = &raw[pos + 4..];
    let (_cl, is_chunked) = parse_http_headers(&headers);
    if is_chunked {
        let decoded = decode_chunked_bytes(body_bytes);
        Ok(String::from_utf8_lossy(&decoded).into_owned())
    } else {
        Ok(String::from_utf8_lossy(body_bytes).into_owned())
    }
}

fn decode_chunked_bytes(mut s: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(crlf) = find_bytes(s, b"\r\n") else {
            break;
        };
        let len_line = String::from_utf8_lossy(&s[..crlf]);
        let len_str = len_line.trim().split(';').next().unwrap_or("0").trim();
        let Ok(len) = usize::from_str_radix(len_str, 16) else {
            break;
        };
        if len == 0 {
            break;
        }
        let rest = &s[crlf + 2..];
        if rest.len() < len {
            out.extend_from_slice(rest);
            break;
        }
        out.extend_from_slice(&rest[..len]);
        s = rest.get(len + 2..).unwrap_or(&[]);
    }
    out
}

pub fn xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(
        xml[start..end]
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'"),
    )
}

fn xml_status_code(xml: &str) -> Option<i32> {
    let marker = "status_code=\"";
    let start = xml.find(marker)? + marker.len();
    let end = xml[start..].find('"')? + start;
    xml[start..end].parse::<i32>().ok()
}

fn sha256(data: &[u8]) -> [u8; 32] {
    let d = openssl::sha::sha256(data);
    d
}

fn aes128_ecb_no_pad(key: &[u8; 16], data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    let mode = if encrypt { Mode::Encrypt } else { Mode::Decrypt };
    let mut crypter = Crypter::new(Cipher::aes_128_ecb(), mode, key, None)
        .map_err(|e| format!("aes ecb init: {e}"))?;
    crypter.pad(false);
    let mut out = vec![0u8; data.len() + 16];
    let mut count = crypter.update(data, &mut out).map_err(|e| e.to_string())?;
    count += crypter.finalize(&mut out[count..]).map_err(|e| e.to_string())?;
    out.truncate(count);
    Ok(out)
}

/// Query `/serverinfo` over HTTPS if paired (fallback to plain HTTP to detect unpaired state).
pub fn fetch_server_info(ip: &str, http_port: u16) -> Result<HostServerInfo, String> {
    fetch_server_info_with_https(ip, http_port, None)
}

/// Same as `fetch_server_info`, allowing an explicit local forwarded HTTPS port override
/// (prevents cross-peer loopback HTTPS collisions when multiple non-exclusive bridges share 127.0.0.1).
pub fn fetch_server_info_with_https(
    ip: &str,
    http_port: u16,
    https_port_override: Option<u16>,
) -> Result<HostServerInfo, String> {
    let id = ClientIdentity::load_or_create()?;
    let path = format!("/serverinfo?uniqueid={}&uuid={}", id.unique_id, rand_uuid());

    let plain_xml = http_get_plain(ip, http_port, &path, 5)?;
    let https_port = https_port_override.filter(|&p| p > 0).unwrap_or_else(|| {
        xml_tag(&plain_xml, "HttpsPort")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(http_port.saturating_sub(5))
    });

    // Try authenticated HTTPS `/serverinfo` so Apollo recognizes our client certificate and returns PairStatus=1!
    // Never swallow a TOFU certificate pin mismatch — propagate immediately to block silent MITM fallback.
    let xml = match http_get_tls(&id, ip, https_port, &path, 5) {
        Ok(tls_xml) if tls_xml.contains("<root") => tls_xml,
        Err(e) if is_cert_pin_mismatch(&e) => return Err(e),
        _ => plain_xml,
    };

    Ok(HostServerInfo {
        hostname: xml_tag(&xml, "hostname").unwrap_or_else(|| ip.to_string()),
        ip: ip.to_string(),
        http_port,
        https_port,
        app_version: xml_tag(&xml, "appversion").unwrap_or_else(|| "7.1.431.-1".into()),
        gfe_version: xml_tag(&xml, "GfeVersion").unwrap_or_else(|| "3.23.0.74".into()),
        codec_mask: xml_tag(&xml, "ServerCodecModeSupport")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0),
        paired: xml_tag(&xml, "PairStatus").as_deref() == Some("1"),
        current_game: xml_tag(&xml, "currentgame")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0),
        state: xml_tag(&xml, "state").unwrap_or_default(),
    })
}

/// Generate a fresh unbiased random 4-digit PIN for pairing.
pub fn generate_pin() -> String {
    let mut rng = rand::thread_rng();
    format!(
        "{}{}{}{}",
        rng.gen_range(0..10u8),
        rng.gen_range(0..10u8),
        rng.gen_range(0..10u8),
        rng.gen_range(0..10u8)
    )
}

fn unpair_quiet(id: &ClientIdentity, ip: &str, http_port: u16) {
    let path = format!("/unpair?uniqueid={}&uuid={}", id.unique_id, rand_uuid());
    let _ = http_get_plain(ip, http_port, &path, 3);
}

/// Complete Gen7 Sunshine/Apollo pairing handshake using the 4-digit PIN entered in Web UI.
/// Note: step 1 (`getservercert`) blocks up to 120s waiting for the user to submit the PIN on the host.
pub fn pair_with_host(ip: &str, http_port: u16, pin: &str) -> Result<String, String> {
    pair_with_host_opts(ip, http_port, pin, None, true)
}

pub fn pair_with_host_with_https(
    ip: &str,
    http_port: u16,
    pin: &str,
    https_port_override: Option<u16>,
) -> Result<String, String> {
    pair_with_host_opts(ip, http_port, pin, https_port_override, true)
}

/// Automatic silent pairing via Sidecar — refuses to overwrite an existing TOFU cert pin.
pub fn pair_with_host_auto(
    ip: &str,
    http_port: u16,
    pin: &str,
    https_port_override: Option<u16>,
) -> Result<String, String> {
    pair_with_host_opts(ip, http_port, pin, https_port_override, false)
}

fn pair_with_host_opts(
    ip: &str,
    http_port: u16,
    pin: &str,
    https_port_override: Option<u16>,
    allow_overwrite_pin: bool,
) -> Result<String, String> {
    let id = ClientIdentity::load_or_create()?;
    let https_port = match fetch_server_info_with_https(ip, http_port, https_port_override) {
        Ok(info) => {
            if info.paired {
                return Ok("already_paired".into());
            }
            info.https_port
        }
        Err(e) if is_cert_pin_mismatch(&e) => {
            if !allow_overwrite_pin {
                return Err(e);
            }
            // Explicit manual PIN re-pairing: read plain HTTP /serverinfo to discover HttpsPort
            let path = format!("/serverinfo?uniqueid={}&uuid={}", id.unique_id, rand_uuid());
            let plain_xml = http_get_plain(ip, http_port, &path, 5)?;
            https_port_override.filter(|&p| p > 0).unwrap_or_else(|| {
                xml_tag(&plain_xml, "HttpsPort")
                    .and_then(|v| v.parse::<u16>().ok())
                    .unwrap_or(http_port.saturating_sub(5))
            })
        }
        Err(e) => return Err(e),
    };

    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let salt_hex = hex::encode(salt);
    let cert_hex = hex::encode(&id.cert_pem);

    // Derive AES-128 key = SHA256(salt || pin)[0..16]
    let mut key_in = Vec::with_capacity(16 + pin.len());
    key_in.extend_from_slice(&salt);
    key_in.extend_from_slice(pin.as_bytes());
    let key_hash = sha256(&key_in);
    let mut aes_key = [0u8; 16];
    aes_key.copy_from_slice(&key_hash[..16]);

    // Step 1: getservercert (blocks until PIN submitted on Apollo Web UI)
    let p1 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDesk&updateState=1&phrase=getservercert&salt={}&clientcert={}",
        id.unique_id,
        rand_uuid(),
        salt_hex,
        cert_hex
    );
    let r1 = http_get_plain(ip, http_port, &p1, 120)?;
    if xml_tag(&r1, "paired").as_deref() != Some("1") {
        return Err(format!("配对阶段 1 (getservercert) 被拒绝或超时: {r1}"));
    }
    let plaincert_hex = xml_tag(&r1, "plaincert")
        .ok_or_else(|| "目标设备未返回安全证书（请确认 4 位配对码一致）".to_string())?;
    let server_cert_pem = hex::decode(plaincert_hex.trim()).map_err(|e| format!("decode plaincert: {e}"))?;
    let server_cert = X509::from_pem(&server_cert_pem).map_err(|e| format!("parse server cert: {e}"))?;
    let server_cert_sig = server_cert.signature().as_slice().to_vec();

    // Step 2: clientchallenge
    let mut client_challenge = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut client_challenge);
    let enc_challenge = aes128_ecb_no_pad(&aes_key, &client_challenge, true)?;
    let p2 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDesk&updateState=1&clientchallenge={}",
        id.unique_id,
        rand_uuid(),
        hex::encode(&enc_challenge)
    );
    let r2 = http_get_plain(ip, http_port, &p2, 15)?;
    if xml_tag(&r2, "paired").as_deref() != Some("1") {
        return Err(format!("配对阶段 2 (clientchallenge) 失败: {r2}"));
    }
    let ch_resp_hex = xml_tag(&r2, "challengeresponse")
        .ok_or_else(|| "missing challengeresponse".to_string())?;
    let ch_resp_enc = hex::decode(ch_resp_hex.trim()).map_err(|e| e.to_string())?;
    let ch_resp = aes128_ecb_no_pad(&aes_key, &ch_resp_enc, false)?;
    if ch_resp.len() < 48 {
        return Err(format!("challengeresponse 长度异常 ({})", ch_resp.len()));
    }
    let server_response_hash = &ch_resp[0..32];
    let server_challenge = &ch_resp[32..48];

    // Step 3: serverchallengeresp
    let mut client_secret = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut client_secret);
    let client_cert_sig = id.cert_signature_bytes();

    let mut hash_in = Vec::with_capacity(16 + client_cert_sig.len() + 16);
    hash_in.extend_from_slice(server_challenge);
    hash_in.extend_from_slice(&client_cert_sig);
    hash_in.extend_from_slice(&client_secret);
    let client_hash = sha256(&hash_in);
    let enc_client_hash = aes128_ecb_no_pad(&aes_key, &client_hash, true)?;

    let p3 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDesk&updateState=1&serverchallengeresp={}",
        id.unique_id,
        rand_uuid(),
        hex::encode(&enc_client_hash)
    );
    let r3 = http_get_plain(ip, http_port, &p3, 15)?;
    if xml_tag(&r3, "paired").as_deref() != Some("1") {
        return Err(format!("配对阶段 3 (serverchallengeresp) 失败: {r3}"));
    }
    let pairing_secret_hex = xml_tag(&r3, "pairingsecret")
        .ok_or_else(|| "missing pairingsecret".to_string())?;
    let pairing_secret = hex::decode(pairing_secret_hex.trim()).map_err(|e| e.to_string())?;
    if pairing_secret.len() <= 16 {
        unpair_quiet(&id, ip, http_port);
        return Err("server pairingsecret missing RSA signature".into());
    }
    let server_secret = &pairing_secret[0..16];
    let server_sig = &pairing_secret[16..];

    // Verify server response hash matches SHA256(client_challenge || server_cert_sig || server_secret)
    let mut verify_in = Vec::with_capacity(16 + server_cert_sig.len() + 16);
    verify_in.extend_from_slice(&client_challenge);
    verify_in.extend_from_slice(&server_cert_sig);
    verify_in.extend_from_slice(server_secret);
    let expected_hash = sha256(&verify_in);
    if expected_hash != server_response_hash {
        unpair_quiet(&id, ip, http_port);
        return Err("PIN 校验失败（服务端摘要不匹配，请确认输入的 4 位 PIN 一致）".into());
    }

    // Verify server's RSA-SHA256 signature over server_secret against server_cert public key (prevents MITM)
    let server_pubkey = server_cert
        .public_key()
        .map_err(|e| format!("server cert pubkey: {e}"))?;
    let mut verifier =
        Verifier::new(MessageDigest::sha256(), &server_pubkey).map_err(|e| e.to_string())?;
    verifier.update(server_secret).map_err(|e| e.to_string())?;
    if !verifier.verify(server_sig).unwrap_or(false) {
        unpair_quiet(&id, ip, http_port);
        return Err("服务端证书签名验证失败，已中止配对".into());
    }

    // Step 4: clientpairingsecret = client_secret || RSA_SHA256_SIGN(client_secret)
    let mut signer = Signer::new(MessageDigest::sha256(), &id.pkey).map_err(|e| e.to_string())?;
    signer.update(&client_secret).map_err(|e| e.to_string())?;
    let sig = signer.sign_to_vec().map_err(|e| e.to_string())?;
    let mut client_pairing_secret = Vec::with_capacity(16 + sig.len());
    client_pairing_secret.extend_from_slice(&client_secret);
    client_pairing_secret.extend_from_slice(&sig);

    let p4 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDesk&updateState=1&clientpairingsecret={}",
        id.unique_id,
        rand_uuid(),
        hex::encode(&client_pairing_secret)
    );
    let r4 = http_get_plain(ip, http_port, &p4, 15)?;
    if xml_tag(&r4, "paired").as_deref() != Some("1") {
        return Err(format!("配对阶段 4 (clientpairingsecret) 失败: {r4}"));
    }

    // Step 5: HTTPS pairchallenge (strictly pin against the exact server_cert verified in Steps 1-3)
    let server_cert_sha256 = server_cert
        .to_der()
        .map(|d| hex::encode(sha256(&d)))
        .map_err(|e| format!("server cert der: {e}"))?;
    if !allow_overwrite_pin {
        if let Some(pinned) = pinned_cert_for(ip, https_port) {
            if pinned != server_cert_sha256 {
                unpair_quiet(&id, ip, http_port);
                return Err(format!(
                    "{CERT_PIN_MISMATCH_PREFIX}目标主机安全证书指纹与历史记录不一致，为防中间人劫持已拒绝静默覆盖，请确认主机状态后手动重新配对"
                ));
            }
        }
    }
    let p5 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDesk&updateState=1&phrase=pairchallenge",
        id.unique_id,
        rand_uuid()
    );
    let r5 = http_get_tls_pinned(&id, ip, https_port, &p5, 15, Some(&server_cert_sha256))?;
    if xml_tag(&r5, "paired").as_deref() != Some("1") {
        return Err(format!("配对阶段 5 (HTTPS pairchallenge) 失败: {r5}"));
    }

    Ok("paired".into())
}

pub fn fetch_app_list(ip: &str, https_port: u16) -> Result<Vec<RemoteApp>, String> {
    let id = ClientIdentity::load_or_create()?;
    let path = format!("/applist?uniqueid={}&uuid={}", id.unique_id, rand_uuid());
    let xml = http_get_tls(&id, ip, https_port, &path, 10)?;
    let mut apps = Vec::new();
    let mut rest = xml.as_str();
    while let Some(s) = rest.find("<App>") {
        rest = &rest[s + 5..];
        let Some(e) = rest.find("</App>") else {
            break;
        };
        let chunk = &rest[..e];
        if let (Some(id_s), Some(title)) = (xml_tag(chunk, "ID"), xml_tag(chunk, "AppTitle")) {
            if let Ok(app_id) = id_s.parse::<u32>() {
                apps.push(RemoteApp { id: app_id, title });
            }
        }
        rest = &rest[e + 6..];
    }
    Ok(apps)
}

pub fn launch_desktop_session(
    ip: &str,
    http_port: u16,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    virtual_display: bool,
) -> Result<LaunchSessionInfo, String> {
    launch_desktop_session_with_https(
        ip,
        http_port,
        None,
        width,
        height,
        fps,
        bitrate_kbps,
        virtual_display,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn launch_desktop_session_with_https(
    ip: &str,
    http_port: u16,
    https_port_override: Option<u16>,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    virtual_display: bool,
) -> Result<LaunchSessionInfo, String> {
    let id = ClientIdentity::load_or_create()?;
    let info = fetch_server_info_with_https(ip, http_port, https_port_override)?;
    if !info.paired {
        return Err("NOT_PAIRED".into());
    }

    let apps = fetch_app_list(ip, info.https_port)?;
    let desktop_app = if virtual_display {
        apps.iter()
            .find(|a| a.title.eq_ignore_ascii_case("Virtual Display"))
            .or_else(|| apps.iter().find(|a| a.title.eq_ignore_ascii_case("Desktop")))
            .or_else(|| apps.first())
    } else {
        apps.iter()
            .find(|a| a.title.eq_ignore_ascii_case("Desktop"))
            .or_else(|| apps.first())
    }
    .ok_or_else(|| "目标电脑暂未提供可连接的桌面会话，请确认对方已允许远程连接".to_string())?;

    let mut rikey = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut rikey);
    let rikey_hex = hex::encode(rikey);
    let mut rikey_id_bytes = [0u8; 4];
    rand::thread_rng().fill_bytes(&mut rikey_id_bytes);
    let rikey_id = u32::from_be_bytes(rikey_id_bytes) & 0x7FFF_FFFF;

    // Always cancel any prior stale session before /launch so requested resolution, FPS,
    // and virtual-vs-physical display topology are strictly re-applied (never silently /resume-d).
    if info.current_game != 0 {
        let _ = cancel_session(ip, info.https_port);
    }
    let verb = "launch";

    let vd_flag = if virtual_display { "&virtualDisplay=1" } else { "" };
    let path = format!(
        "/{verb}?uniqueid={}&uuid={}&appid={}&mode={}x{}x{}&additionalStates=1&sops=0&rikey={}&rikeyid={}&localAudioPlayMode=0&surroundAudioInfo=196610&remoteControllersBitmap=0&gcmap=0&gcpersist=0&corever=1{vd_flag}",
        id.unique_id,
        rand_uuid(),
        desktop_app.id,
        width,
        height,
        fps,
        rikey_hex,
        rikey_id
    );

    let xml = http_get_tls(&id, ip, info.https_port, &path, 20)?;
    if xml_status_code(&xml) != Some(200) {
        let msg = xml_tag(&xml, "status_message").unwrap_or_else(|| xml.clone());
        return Err(format!("远程桌面启动失败：{msg}"));
    }

    let rtsp_url = xml_tag(&xml, "sessionUrl0")
        .ok_or_else(|| format!("目标设备未返回视频流地址：{xml}"))?;

    Ok(LaunchSessionInfo {
        ip: ip.to_string(),
        http_port,
        https_port: info.https_port,
        app_version: info.app_version,
        gfe_version: info.gfe_version,
        rtsp_session_url: rtsp_url,
        codec_mask: info.codec_mask,
        rikey,
        rikey_id,
        width,
        height,
        fps,
        bitrate_kbps,
        app_id: desktop_app.id,
        local_udp_video_port: 0,
        local_udp_control_port: 0,
        local_udp_audio_port: 0,
    })
}

/// Fast route-cutover session resume: keeps the host's running desktop/virtual display and encoder
/// warm via `/resume` (avoiding `/cancel` + VDD teardown/rebuild and `/applist` round-trips),
/// automatically falling back to `/launch` if no game is running or `/resume` fails.
#[allow(clippy::too_many_arguments)]
pub fn resume_or_launch_desktop_session_with_https(
    ip: &str,
    http_port: u16,
    https_port_override: Option<u16>,
    pre_info: Option<HostServerInfo>,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    virtual_display: bool,
) -> Result<LaunchSessionInfo, String> {
    let id = ClientIdentity::load_or_create()?;
    let info = match pre_info {
        Some(i) => i,
        None => fetch_server_info_with_https(ip, http_port, https_port_override)?,
    };
    if !info.paired {
        return Err("NOT_PAIRED".into());
    }

    if info.current_game != 0 {
        let mut rikey = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut rikey);
        let rikey_hex = hex::encode(rikey);
        let mut rikey_id_bytes = [0u8; 4];
        rand::thread_rng().fill_bytes(&mut rikey_id_bytes);
        let rikey_id = u32::from_be_bytes(rikey_id_bytes) & 0x7FFF_FFFF;

        let vd_flag = if virtual_display { "&virtualDisplay=1" } else { "" };
        let resume_path = format!(
            "/resume?uniqueid={}&uuid={}&appid={}&mode={}x{}x{}&additionalStates=1&sops=0&rikey={}&rikeyid={}&localAudioPlayMode=0&surroundAudioInfo=196610&remoteControllersBitmap=0&gcmap=0&gcpersist=0&corever=1{vd_flag}",
            id.unique_id,
            rand_uuid(),
            info.current_game,
            width,
            height,
            fps,
            rikey_hex,
            rikey_id
        );
        if let Ok(xml) = http_get_tls(&id, ip, info.https_port, &resume_path, 12) {
            if xml_status_code(&xml) == Some(200) {
                if let Some(rtsp_url) = xml_tag(&xml, "sessionUrl0") {
                    return Ok(LaunchSessionInfo {
                        ip: ip.to_string(),
                        http_port,
                        https_port: info.https_port,
                        app_version: info.app_version,
                        gfe_version: info.gfe_version,
                        rtsp_session_url: rtsp_url,
                        codec_mask: info.codec_mask,
                        rikey,
                        rikey_id,
                        width,
                        height,
                        fps,
                        bitrate_kbps,
                        app_id: info.current_game,
                        local_udp_video_port: 0,
                        local_udp_control_port: 0,
                        local_udp_audio_port: 0,
                    });
                }
            }
        }
    }

    // Fallback: host has no active session (or rejected /resume), do a full /launch
    launch_desktop_session_with_https(
        ip,
        http_port,
        https_port_override,
        width,
        height,
        fps,
        bitrate_kbps,
        virtual_display,
    )
}

pub fn cancel_session(ip: &str, https_port: u16) -> Result<(), String> {
    let id = ClientIdentity::load_or_create()?;
    let path = format!("/cancel?uniqueid={}&uuid={}", id.unique_id, rand_uuid());
    let _ = http_get_tls(&id, ip, https_port, &path, 5);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_aes_ecb_roundtrip() {
        let id = ClientIdentity::load_or_create().unwrap();
        assert!(!id.unique_id.is_empty());
        assert!(!id.cert_signature_bytes().is_empty());

        let key = [0x42u8; 16];
        let pt = [0x11u8; 32];
        let ct = aes128_ecb_no_pad(&key, &pt, true).unwrap();
        let dec = aes128_ecb_no_pad(&key, &ct, false).unwrap();
        assert_eq!(dec, pt);
    }
}

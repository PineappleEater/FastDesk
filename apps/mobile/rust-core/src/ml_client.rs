//! Pure-Rust Apollo / Sunshine GameStream Gen7 pairing, mTLS HTTPS, and session launcher.
//!
//! Uses `rsa`, `rcgen`, `x509-parser`, `aes`, `sha2`, and `tokio-rustls` (ring) — zero OpenSSL
//! dependency so iOS (`aarch64-apple-ios`) and Android (`arm64-v8a` / `x86_64`) compile cleanly.

use crate::rendezvous::build_http_client;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes128;
use rand::rngs::OsRng;
use rand::{Rng, RngCore};
use rcgen::{date_time_ymd, CertificateParams, DnType, KeyPair};
use rsa::pkcs1v15::{Signature, SigningKey, VerifyingKey};
use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey, LineEnding};
use rsa::signature::{Signer as _, SignatureEncoding as _, Verifier as _};
use rsa::{RsaPrivateKey, RsaPublicKey};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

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
}

#[derive(Clone)]
pub struct MobileClientIdentity {
    pub unique_id: String,
    pub cert_pem: Vec<u8>,
    pub cert_der: Vec<u8>,
    pub key_pem: Vec<u8>,
    pub key_der: Vec<u8>,
    pub cert_sig: Vec<u8>,
    pub priv_key: RsaPrivateKey,
}

static IDENTITY_CACHE: OnceLock<Mutex<HashMap<String, MobileClientIdentity>>> = OnceLock::new();

fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    let out = h.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

fn write_file_atomic(path: &Path, bytes: &[u8], secret: bool) -> Result<(), String> {
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    let mut f =
        fs::File::create(&tmp).map_err(|e| format!("create tmp {}: {e}", tmp.display()))?;
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::PermissionsExt;
        let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = secret;
    std::io::Write::write_all(&mut f, bytes)
        .map_err(|e| format!("write {}: {e}", tmp.display()))?;
    let _ = f.sync_all();
    drop(f);
    fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))
}

fn extract_cert_signature_and_pubkey(cert_der: &[u8]) -> Result<(Vec<u8>, RsaPublicKey), String> {
    let (_, cert) = x509_parser::parse_x509_certificate(cert_der)
        .map_err(|e| format!("parse x509 cert: {e}"))?;
    let sig = cert.signature_value.data.as_ref().to_vec();
    let pub_key = RsaPublicKey::from_public_key_der(cert.public_key().raw)
        .map_err(|e| format!("parse server RSA public key: {e}"))?;
    Ok((sig, pub_key))
}

fn pem_to_der(pem_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let parsed = pem::parse(pem_bytes).map_err(|e| format!("parse PEM: {e}"))?;
    Ok(parsed.into_contents())
}

impl MobileClientIdentity {
    /// Loads persisted RSA-2048 identity from `storage_dir` (if provided) or generates and caches one.
    pub fn load_or_create(storage_dir: Option<&Path>) -> Result<Self, String> {
        let cache_key = storage_dir
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        let lock = IDENTITY_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        {
            let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = guard.get(&cache_key) {
                return Ok(existing.clone());
            }
        }

        let id = Self::load_or_generate_uncached(storage_dir)?;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(cache_key, id.clone());
        Ok(id)
    }

    fn load_or_generate_uncached(storage_dir: Option<&Path>) -> Result<Self, String> {
        if let Some(dir) = storage_dir {
            let base = dir.join("fastdesk_identity");
            let cert_path = base.join("client.pem");
            let key_path = base.join("client.key");
            let uid_path = base.join("uniqueid.txt");

            if cert_path.exists() && key_path.exists() && uid_path.exists() {
                if let (Ok(cert_pem), Ok(key_pem), Ok(uid_raw)) = (
                    fs::read(&cert_path),
                    fs::read(&key_path),
                    fs::read_to_string(&uid_path),
                ) {
                    if let Ok(loaded) = Self::from_pem_parts(&cert_pem, &key_pem, uid_raw.trim()) {
                        return Ok(loaded);
                    }
                }
            }
        }

        // Generate RSA-2048 private key + self-signed X.509 cert compatible with Apollo/Sunshine
        let priv_key = RsaPrivateKey::new(&mut OsRng, 2048)
            .map_err(|e| format!("generate RSA-2048 key: {e}"))?;
        let key_pem_str = priv_key
            .to_pkcs8_pem(LineEnding::LF)
            .map_err(|e| format!("encode PKCS8 PEM: {e}"))?
            .to_string();
        let key_der = priv_key
            .to_pkcs8_der()
            .map_err(|e| format!("encode PKCS8 DER: {e}"))?
            .as_bytes()
            .to_vec();

        let key_pair =
            KeyPair::from_pem(&key_pem_str).map_err(|e| format!("rcgen KeyPair::from_pem: {e}"))?;
        let mut params = CertificateParams::new(Vec::<String>::new())
            .map_err(|e| format!("rcgen params: {e}"))?;
        params
            .distinguished_name
            .push(DnType::CommonName, "NVIDIA GameStream Client");
        params.not_before = date_time_ymd(2024, 1, 1);
        params.not_after = date_time_ymd(2038, 12, 31);

        let cert = params
            .self_signed(&key_pair)
            .map_err(|e| format!("rcgen self_signed: {e}"))?;
        let cert_pem = cert.pem().into_bytes();
        let cert_der = cert.der().as_ref().to_vec();
        let (cert_sig, _) = extract_cert_signature_and_pubkey(&cert_der)?;

        let mut uid_bytes = [0u8; 8];
        OsRng.fill_bytes(&mut uid_bytes);
        let unique_id = hex::encode(uid_bytes);

        if let Some(dir) = storage_dir {
            let base = dir.join("fastdesk_identity");
            if fs::create_dir_all(&base).is_ok() {
                let _ = write_file_atomic(&base.join("client.pem"), &cert_pem, false);
                let _ = write_file_atomic(&base.join("client.key"), key_pem_str.as_bytes(), true);
                let _ = write_file_atomic(&base.join("uniqueid.txt"), unique_id.as_bytes(), false);
            }
        }

        Ok(Self {
            unique_id,
            cert_pem,
            cert_der,
            key_pem: key_pem_str.into_bytes(),
            key_der,
            cert_sig,
            priv_key,
        })
    }

    fn from_pem_parts(cert_pem: &[u8], key_pem: &[u8], unique_id: &str) -> Result<Self, String> {
        let cert_der = pem_to_der(cert_pem)?;
        let (cert_sig, _) = extract_cert_signature_and_pubkey(&cert_der)?;
        let key_str = std::str::from_utf8(key_pem).map_err(|e| format!("key utf8: {e}"))?;
        let priv_key = RsaPrivateKey::from_pkcs8_pem(key_str)
            .map_err(|e| format!("parse PKCS8 key: {e}"))?;
        let key_der = priv_key
            .to_pkcs8_der()
            .map_err(|e| format!("re-encode key der: {e}"))?
            .as_bytes()
            .to_vec();
        Ok(Self {
            unique_id: unique_id.to_string(),
            cert_pem: cert_pem.to_vec(),
            cert_der,
            key_pem: key_pem.to_vec(),
            key_der,
            cert_sig,
            priv_key,
        })
    }
}

fn rand_uuid() -> String {
    let mut b = [0u8; 16];
    OsRng.fill_bytes(&mut b);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
        u16::from_be_bytes([b[4], b[5]]),
        u16::from_be_bytes([b[6], b[7]]),
        u16::from_be_bytes([b[8], b[9]]),
        u64::from_be_bytes([0, 0, b[10], b[11], b[12], b[13], b[14], b[15]])
    )
}

pub fn generate_pin() -> String {
    let mut rng = OsRng;
    format!(
        "{}{}{}{}",
        rng.gen_range(0..10u8),
        rng.gen_range(0..10u8),
        rng.gen_range(0..10u8),
        rng.gen_range(0..10u8)
    )
}

pub fn aes128_ecb_no_pad(key: &[u8; 16], data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    if data.len() % 16 != 0 {
        return Err(format!(
            "AES-128-ECB input length {} is not a multiple of 16",
            data.len()
        ));
    }
    let cipher = Aes128::new_from_slice(key).map_err(|e| format!("aes128 init: {e}"))?;
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact(16) {
        let mut block = aes::Block::clone_from_slice(chunk);
        if encrypt {
            cipher.encrypt_block(&mut block);
        } else {
            cipher.decrypt_block(&mut block);
        }
        out.extend_from_slice(&block);
    }
    Ok(out)
}

#[derive(Debug)]
struct PinnedSelfSignedVerifier {
    expected_sha256: Option<String>,
}

#[allow(deprecated)]
fn tls_crypto_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

impl ServerCertVerifier for PinnedSelfSignedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if let Some(expected) = &self.expected_sha256 {
            let actual = hex::encode(sha256(end_entity.as_ref()));
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(rustls::Error::General(format!(
                    "CERT_PIN_MISMATCH: peer cert {actual} != expected {expected}"
                )));
            }
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algs = tls_crypto_provider().signature_verification_algorithms;
        verify_tls12_signature(message, cert, dss, &algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algs = tls_crypto_provider().signature_verification_algorithms;
        verify_tls13_signature(message, cert, dss, &algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        tls_crypto_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn format_host_header(host: &str, port: u16) -> String {
    let trimmed = host.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.contains(':') {
        format!("[{trimmed}]:{port}")
    } else {
        format!("{trimmed}:{port}")
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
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
    if !(200..300).contains(&status_code) {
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

async fn http_get_plain(ip: &str, port: u16, path: &str, timeout_secs: u64) -> Result<String, String> {
    let target = format!("{}:{port}", ip.trim().trim_matches(&['[', ']'][..]));
    let mut stream = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(&target))
        .await
        .map_err(|_| format!("HTTP connect {target} timed out"))?
        .map_err(|e| format!("HTTP connect {target} failed: {e}"))?;

    let host_hdr = format_host_header(ip, port);
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host_hdr}\r\nConnection: close\r\n\r\n");
    tokio::time::timeout(Duration::from_secs(5), stream.write_all(req.as_bytes()))
        .await
        .map_err(|_| "HTTP write timed out".to_string())?
        .map_err(|e| format!("HTTP write failed: {e}"))?;

    let mut raw = Vec::new();
    let mut limited = stream.take(2 * 1024 * 1024);
    let _ = tokio::time::timeout(Duration::from_secs(timeout_secs), limited.read_to_end(&mut raw))
        .await
        .map_err(|_| format!("HTTP read {path} timed out"))?
        .map_err(|e| format!("HTTP read failed: {e}"))?;
    extract_http_body(&raw)
}

async fn http_get_tls(
    id: &MobileClientIdentity,
    ip: &str,
    port: u16,
    path: &str,
    timeout_secs: u64,
    expected_cert_sha256: Option<&str>,
) -> Result<String, String> {
    let provider = Arc::new(tls_crypto_provider());
    let verifier = Arc::new(PinnedSelfSignedVerifier {
        expected_sha256: expected_cert_sha256.map(|s| s.to_string()),
    });
    let cert_chain = vec![CertificateDer::from(id.cert_der.clone())];
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(id.key_der.clone()));
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("rustls protocol versions: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(cert_chain, key_der)
        .map_err(|e| format!("rustls client auth cert: {e}"))?;

    let clean_ip = ip.trim().trim_matches(&['[', ']'][..]);
    let target = if clean_ip.contains(':') {
        format!("[{clean_ip}]:{port}")
    } else {
        format!("{clean_ip}:{port}")
    };
    let tcp = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(&target))
        .await
        .map_err(|_| format!("HTTPS connect {target} timed out"))?
        .map_err(|e| format!("HTTPS connect {target} failed: {e}"))?;

    let server_name = if let Ok(addr) = clean_ip.parse::<IpAddr>() {
        ServerName::IpAddress(addr.into())
    } else {
        ServerName::try_from(clean_ip.to_string())
            .unwrap_or_else(|_| ServerName::try_from("localhost".to_string()).unwrap())
    };

    let connector = TlsConnector::from(Arc::new(config));
    let mut tls = tokio::time::timeout(Duration::from_secs(6), connector.connect(server_name, tcp))
        .await
        .map_err(|_| format!("TLS handshake {target} timed out"))?
        .map_err(|e| format!("TLS handshake {target} failed: {e}"))?;

    let host_hdr = format_host_header(ip, port);
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host_hdr}\r\nConnection: close\r\n\r\n");
    tokio::time::timeout(Duration::from_secs(5), tls.write_all(req.as_bytes()))
        .await
        .map_err(|_| "HTTPS write timed out".to_string())?
        .map_err(|e| format!("HTTPS write failed: {e}"))?;
    let _ = tls.flush().await;

    let mut raw = Vec::new();
    let mut limited = tls.take(2 * 1024 * 1024);
    let read_res = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        limited.read_to_end(&mut raw),
    )
    .await
    .map_err(|_| format!("HTTPS read {path} timed out"))?;

    if let Err(e) = read_res {
        let is_eof_like = matches!(
            e.kind(),
            std::io::ErrorKind::UnexpectedEof
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::BrokenPipe
        );
        if !is_eof_like || !http_response_looks_complete(&raw) {
            return Err(format!("HTTPS read failed: {e}"));
        }
    }
    extract_http_body(&raw)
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

pub async fn fetch_server_info(
    ip: &str,
    http_port: u16,
    https_port_override: Option<u16>,
    id: &MobileClientIdentity,
) -> Result<HostServerInfo, String> {
    let path = format!("/serverinfo?uniqueid={}&uuid={}", id.unique_id, rand_uuid());
    let plain_xml = http_get_plain(ip, http_port, &path, 5).await?;
    let https_port = https_port_override.filter(|&p| p > 0).unwrap_or_else(|| {
        xml_tag(&plain_xml, "HttpsPort")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(http_port.saturating_sub(5))
    });

    let xml = match http_get_tls(id, ip, https_port, &path, 5, None).await {
        Ok(tls_xml) if tls_xml.contains("<root") => tls_xml,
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

async fn unpair_quiet(id: &MobileClientIdentity, ip: &str, http_port: u16) {
    let path = format!("/unpair?uniqueid={}&uuid={}", id.unique_id, rand_uuid());
    let _ = http_get_plain(ip, http_port, &path, 3).await;
}

/// Complete Gen7 Sunshine/Apollo 5-step pairing handshake using pure-Rust crypto + mTLS.
pub async fn pair_with_host(
    ip: &str,
    http_port: u16,
    https_port_override: Option<u16>,
    pin: &str,
    id: &MobileClientIdentity,
) -> Result<String, String> {
    let info = fetch_server_info(ip, http_port, https_port_override, id).await?;
    if info.paired {
        return Ok("already_paired".into());
    }
    let https_port = info.https_port;

    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let salt_hex = hex::encode(salt);
    let cert_hex = hex::encode(&id.cert_pem);

    let mut key_in = Vec::with_capacity(16 + pin.len());
    key_in.extend_from_slice(&salt);
    key_in.extend_from_slice(pin.as_bytes());
    let key_hash = sha256(&key_in);
    let mut aes_key = [0u8; 16];
    aes_key.copy_from_slice(&key_hash[..16]);

    // Step 1: getservercert
    let p1 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDeskMobile&updateState=1&phrase=getservercert&salt={}&clientcert={}",
        id.unique_id,
        rand_uuid(),
        salt_hex,
        cert_hex
    );
    let r1 = http_get_plain(ip, http_port, &p1, 90).await?;
    if xml_tag(&r1, "paired").as_deref() != Some("1") {
        return Err(format!("配对阶段 1 (getservercert) 被拒绝或超时: {r1}"));
    }
    let plaincert_hex = xml_tag(&r1, "plaincert")
        .ok_or_else(|| "Apollo 未返回 plaincert（请确认 PIN 正确）".to_string())?;
    let server_cert_pem =
        hex::decode(plaincert_hex.trim()).map_err(|e| format!("decode plaincert: {e}"))?;
    let server_cert_der = pem_to_der(&server_cert_pem)?;
    let (server_cert_sig, server_pubkey) = extract_cert_signature_and_pubkey(&server_cert_der)?;
    let server_cert_sha256 = hex::encode(sha256(&server_cert_der));

    // Step 2: clientchallenge
    let mut client_challenge = [0u8; 16];
    OsRng.fill_bytes(&mut client_challenge);
    let enc_challenge = aes128_ecb_no_pad(&aes_key, &client_challenge, true)?;
    let p2 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDeskMobile&updateState=1&clientchallenge={}",
        id.unique_id,
        rand_uuid(),
        hex::encode(&enc_challenge)
    );
    let r2 = http_get_plain(ip, http_port, &p2, 15).await?;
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
    OsRng.fill_bytes(&mut client_secret);
    let mut hash_in = Vec::with_capacity(16 + id.cert_sig.len() + 16);
    hash_in.extend_from_slice(server_challenge);
    hash_in.extend_from_slice(&id.cert_sig);
    hash_in.extend_from_slice(&client_secret);
    let client_hash = sha256(&hash_in);
    let enc_client_hash = aes128_ecb_no_pad(&aes_key, &client_hash, true)?;

    let p3 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDeskMobile&updateState=1&serverchallengeresp={}",
        id.unique_id,
        rand_uuid(),
        hex::encode(&enc_client_hash)
    );
    let r3 = http_get_plain(ip, http_port, &p3, 15).await?;
    if xml_tag(&r3, "paired").as_deref() != Some("1") {
        return Err(format!("配对阶段 3 (serverchallengeresp) 失败: {r3}"));
    }
    let pairing_secret_hex = xml_tag(&r3, "pairingsecret")
        .ok_or_else(|| "missing pairingsecret".to_string())?;
    let pairing_secret = hex::decode(pairing_secret_hex.trim()).map_err(|e| e.to_string())?;
    if pairing_secret.len() <= 16 {
        unpair_quiet(id, ip, http_port).await;
        return Err("server pairingsecret missing RSA signature".into());
    }
    let server_secret = &pairing_secret[0..16];
    let server_sig = &pairing_secret[16..];

    let mut verify_in = Vec::with_capacity(16 + server_cert_sig.len() + 16);
    verify_in.extend_from_slice(&client_challenge);
    verify_in.extend_from_slice(&server_cert_sig);
    verify_in.extend_from_slice(server_secret);
    if sha256(&verify_in) != server_response_hash {
        unpair_quiet(id, ip, http_port).await;
        return Err("PIN 校验失败（服务端摘要不匹配）".into());
    }

    let verifier = VerifyingKey::<Sha256>::new(server_pubkey);
    let sig_obj = Signature::try_from(server_sig)
        .map_err(|e| format!("parse server RSA signature: {e}"))?;
    if verifier.verify(server_secret, &sig_obj).is_err() {
        unpair_quiet(id, ip, http_port).await;
        return Err("服务端证书签名验证失败，已中止配对".into());
    }

    // Step 4: clientpairingsecret
    let signer = SigningKey::<Sha256>::new(id.priv_key.clone());
    let sig_bytes = signer.sign(&client_secret).to_bytes();
    let mut client_pairing_secret = Vec::with_capacity(16 + sig_bytes.len());
    client_pairing_secret.extend_from_slice(&client_secret);
    client_pairing_secret.extend_from_slice(&sig_bytes);

    let p4 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDeskMobile&updateState=1&clientpairingsecret={}",
        id.unique_id,
        rand_uuid(),
        hex::encode(&client_pairing_secret)
    );
    let r4 = http_get_plain(ip, http_port, &p4, 15).await?;
    if xml_tag(&r4, "paired").as_deref() != Some("1") {
        return Err(format!("配对阶段 4 (clientpairingsecret) 失败: {r4}"));
    }

    // Step 5: pinned HTTPS pairchallenge
    let p5 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDeskMobile&updateState=1&phrase=pairchallenge",
        id.unique_id,
        rand_uuid()
    );
    let r5 = http_get_tls(id, ip, https_port, &p5, 15, Some(&server_cert_sha256)).await?;
    if xml_tag(&r5, "paired").as_deref() != Some("1") {
        return Err(format!("配对阶段 5 (HTTPS pairchallenge) 失败: {r5}"));
    }

    Ok("paired".into())
}

/// Zero-browser silent auto-pairing via FastDesk Sidecar (`/v1/auto-pair` + `/v1/grant-full-perm`).
pub async fn ensure_paired_via_sidecar(
    ip: &str,
    http_port: u16,
    https_port_override: Option<u16>,
    sidecar_base_url: &str,
    trust_token: &str,
    device_name: &str,
    id: &MobileClientIdentity,
) -> Result<(), String> {
    let info = fetch_server_info(ip, http_port, https_port_override, id).await?;
    if info.paired {
        return Ok(());
    }

    let base = sidecar_base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("尚未与宿主机配对且未提供 Sidecar 地址".into());
    }

    let pin = generate_pin();
    let ip_owned = ip.to_string();
    let pin_owned = pin.clone();
    let id_clone = id.clone();

    let pair_task = tokio::spawn(async move {
        pair_with_host(&ip_owned, http_port, https_port_override, &pin_owned, &id_clone).await
    });

    let client = build_http_client(15)?;
    let pair_url = format!("{base}/v1/auto-pair");
    let tok = trust_token.trim();
    let mut last_err = String::new();
    let mut submitted = false;

    for attempt in 0..8 {
        tokio::time::sleep(Duration::from_millis(if attempt == 0 { 450 } else { 350 })).await;
        let mut req = client.post(&pair_url).json(&json!({
            "pin": pin,
            "device_name": device_name,
        }));
        if !tok.is_empty() {
            req = req.bearer_auth(tok);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Sidecar /v1/auto-pair 请求失败: {e}"))?;
        if resp.status().is_success() {
            submitted = true;
            break;
        }
        let body = resp.text().await.unwrap_or_default();
        last_err = body.clone();
        if !body.contains("status=false") {
            pair_task.abort();
            return Err(format!("Sidecar /v1/auto-pair 失败: {body}"));
        }
    }

    if !submitted {
        pair_task.abort();
        return Err(format!("Sidecar /v1/auto-pair 失败: {last_err}"));
    }

    pair_task
        .await
        .map_err(|e| format!("pairing task failed: {e}"))??;

    // Best-effort full permission + virtual display grant
    let perm_url = format!("{base}/v1/grant-full-perm");
    let mut perm_req = client.post(&perm_url).json(&json!({
        "device_name": device_name,
        "always_virtual": true,
    }));
    if !tok.is_empty() {
        perm_req = perm_req.bearer_auth(tok);
    }
    let _ = perm_req.send().await;

    Ok(())
}

pub async fn fetch_app_list(
    ip: &str,
    https_port: u16,
    id: &MobileClientIdentity,
) -> Result<Vec<RemoteApp>, String> {
    let path = format!("/applist?uniqueid={}&uuid={}", id.unique_id, rand_uuid());
    let xml = http_get_tls(id, ip, https_port, &path, 10, None).await?;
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

pub async fn cancel_session(
    ip: &str,
    https_port: u16,
    id: &MobileClientIdentity,
) -> Result<(), String> {
    let path = format!("/cancel?uniqueid={}&uuid={}", id.unique_id, rand_uuid());
    let _ = http_get_tls(id, ip, https_port, &path, 5, None).await;
    Ok(())
}

pub async fn launch_desktop_session(
    ip: &str,
    http_port: u16,
    https_port_override: Option<u16>,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    virtual_display: bool,
    extra_query: &str,
    id: &MobileClientIdentity,
) -> Result<LaunchSessionInfo, String> {
    let info = fetch_server_info(ip, http_port, https_port_override, id).await?;
    if !info.paired {
        return Err("NOT_PAIRED".into());
    }

    let apps = fetch_app_list(ip, info.https_port, id).await?;
    let desktop_app = apps
        .iter()
        .find(|a| a.title.eq_ignore_ascii_case("Desktop"))
        .or_else(|| apps.first())
        .ok_or_else(|| "远端主机没有可用桌面应用（请检查 Launch Apps 权限）".to_string())?;

    let mut rikey = [0u8; 16];
    OsRng.fill_bytes(&mut rikey);
    let rikey_hex = hex::encode(rikey);
    let mut rikey_id_bytes = [0u8; 4];
    OsRng.fill_bytes(&mut rikey_id_bytes);
    let rikey_id = u32::from_be_bytes(rikey_id_bytes) & 0x7FFF_FFFF;

    let verb = if info.current_game == desktop_app.id && info.current_game != 0 {
        "resume"
    } else {
        if info.current_game != 0 {
            let _ = cancel_session(ip, info.https_port, id).await;
        }
        "launch"
    };

    let vd_flag = if virtual_display { "&virtualDisplay=1" } else { "" };
    let path = format!(
        "/{verb}?uniqueid={}&uuid={}&appid={}&mode={}x{}x{}&additionalStates=1&sops=0&rikey={}&rikeyid={}&localAudioPlayMode=0&surroundAudioInfo=196610&remoteControllersBitmap=0&gcmap=0&gcpersist=0&corever=1{vd_flag}{extra_query}",
        id.unique_id,
        rand_uuid(),
        desktop_app.id,
        width,
        height,
        fps,
        rikey_hex,
        rikey_id
    );

    let xml = http_get_tls(id, ip, info.https_port, &path, 20, None).await?;
    if xml_status_code(&xml) != Some(200) {
        let msg = xml_tag(&xml, "status_message").unwrap_or_else(|| xml.clone());
        return Err(format!("主机 /{verb} 失败: {msg}"));
    }

    let rtsp_url = xml_tag(&xml, "sessionUrl0")
        .ok_or_else(|| format!("主机 /{verb} 未返回 sessionUrl0: {xml}"))?;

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
    })
}

/// Rewrites an Apollo/Sunshine `sessionUrl0` (which typically contains the host's LAN IP)
/// to point at the local iroh loopback TCP RTSP forwarder (`127.0.0.1:<local_rtsp_port>`).
pub fn rewrite_rtsp_url_for_loopback(rtsp_url: &str, local_rtsp_port: u16) -> String {
    let trimmed = rtsp_url.trim();
    if local_rtsp_port == 0 {
        return trimmed.to_string();
    }
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("rtspenc://") {
        ("rtspenc://", r)
    } else if let Some(r) = trimmed.strip_prefix("rtsp://") {
        ("rtsp://", r)
    } else {
        return format!("rtsp://127.0.0.1:{local_rtsp_port}");
    };
    let path = rest.find('/').map(|i| &rest[i..]).unwrap_or("");
    format!("{scheme}127.0.0.1:{local_rtsp_port}{path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_identity_keygen_and_aes_ecb_roundtrip() {
        let dir = std::env::temp_dir().join(format!("fd-mob-id-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let id1 = MobileClientIdentity::load_or_create(Some(&dir)).unwrap();
        assert_eq!(id1.unique_id.len(), 16);
        assert!(!id1.cert_sig.is_empty());
        assert!(String::from_utf8_lossy(&id1.cert_pem).contains("BEGIN CERTIFICATE"));

        // Reload from disk uncached should match exact unique_id and cert_der
        let id2 = MobileClientIdentity::load_or_generate_uncached(Some(&dir)).unwrap();
        assert_eq!(id1.unique_id, id2.unique_id);
        assert_eq!(id1.cert_der, id2.cert_der);
        assert_eq!(id1.cert_sig, id2.cert_sig);
        let _ = fs::remove_dir_all(&dir);

        let key = [0x42u8; 16];
        let pt = [0x11u8; 32];
        let ct = aes128_ecb_no_pad(&key, &pt, true).unwrap();
        let dec = aes128_ecb_no_pad(&key, &ct, false).unwrap();
        assert_eq!(dec, pt);
    }

    #[test]
    fn test_rewrite_rtsp_url_for_loopback() {
        assert_eq!(
            rewrite_rtsp_url_for_loopback("rtsp://192.168.1.50:28010", 28010),
            "rtsp://127.0.0.1:28010"
        );
        assert_eq!(
            rewrite_rtsp_url_for_loopback("rtspenc://[fe80::1]:48010/session", 54321),
            "rtspenc://127.0.0.1:54321/session"
        );
    }

    #[test]
    fn test_mtls_https_get_and_cert_pin_verification() {
        use rustls::ServerConfig;
        use tokio::net::TcpListener;
        use tokio_rustls::TlsAcceptor;

        crate::shared_runtime().block_on(async {
            let client_id = MobileClientIdentity::load_or_create(None).unwrap();

            // Spin up a self-signed TLS server using rcgen + tokio-rustls
            let server_key = KeyPair::generate().unwrap();
            let mut srv_params = CertificateParams::new(vec!["127.0.0.1".into()]).unwrap();
            srv_params
                .distinguished_name
                .push(DnType::CommonName, "Apollo Mock Host");
            let server_cert = srv_params.self_signed(&server_key).unwrap();
            let server_cert_der = server_cert.der().as_ref().to_vec();
            let server_sha = hex::encode(sha256(&server_cert_der));

            let srv_cfg = ServerConfig::builder_with_provider(Arc::new(tls_crypto_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![CertificateDer::from(server_cert_der)],
                    PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(server_key.serialize_der())),
                )
                .unwrap();

            let acceptor = TlsAcceptor::from(Arc::new(srv_cfg));
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();

            let srv = tokio::spawn(async move {
                for _ in 0..2 {
                    let Ok((tcp, _)) = listener.accept().await else { break; };
                    let acc = acceptor.clone();
                    tokio::spawn(async move {
                        if let Ok(mut tls) = acc.accept(tcp).await {
                            let mut buf = [0u8; 512];
                            let _ = tls.read(&mut buf).await;
                            let xml = "<root status_code=\"200\"><PairStatus>1</PairStatus></root>";
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                xml.len(),
                                xml
                            );
                            let _ = tls.write_all(resp.as_bytes()).await;
                            let _ = tls.flush().await;
                        }
                    });
                }
            });

            // 1. Matching SHA-256 pin succeeds and returns XML body
            let body = http_get_tls(
                &client_id,
                "127.0.0.1",
                port,
                "/serverinfo?uniqueid=test",
                5,
                Some(&server_sha),
            )
            .await
            .unwrap();
            assert_eq!(xml_tag(&body, "PairStatus").as_deref(), Some("1"));

            // 2. Wrong SHA-256 pin is rejected with CERT_PIN_MISMATCH
            let err = http_get_tls(
                &client_id,
                "127.0.0.1",
                port,
                "/serverinfo?uniqueid=test",
                5,
                Some("0000000000000000000000000000000000000000000000000000000000000000"),
            )
            .await
            .unwrap_err();
            assert!(err.contains("CERT_PIN_MISMATCH"), "unexpected error: {err}");

            srv.abort();
        });
    }
}

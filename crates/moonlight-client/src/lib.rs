use openssl::asn1::Asn1Time;
use openssl::bn::BigNum;
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::sign::Signer;
use openssl::ssl::{SslConnector, SslMethod, SslVerifyMode};
use openssl::symm::{Cipher, Crypter, Mode};
use openssl::x509::{X509Builder, X509NameBuilder, X509};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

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

pub struct ClientIdentity {
    pub unique_id: String,
    pub cert_pem: Vec<u8>,
    pub key_pem: Vec<u8>,
    pub cert: X509,
    pub pkey: PKey<Private>,
}

impl ClientIdentity {
    pub fn load_or_create() -> Result<Self, String> {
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
        let not_before = Asn1Time::days_from_now(0).map_err(|e| e.to_string())?;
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

        fs::write(&cert_path, &cert_pem).map_err(|e| format!("write cert: {e}"))?;
        fs::write(&key_path, &key_pem).map_err(|e| format!("write key: {e}"))?;
        fs::write(&uid_path, &unique_id).map_err(|e| format!("write uid: {e}"))?;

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

fn http_get_plain(ip: &str, port: u16, path: &str, timeout_secs: u64) -> Result<String, String> {
    let addr: SocketAddr = format!("{ip}:{port}")
        .parse()
        .map_err(|e| format!("invalid addr {ip}:{port}: {e}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| format!("TCP connect {ip}:{port} failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(timeout_secs)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let req = format!("GET {path} HTTP/1.1\r\nHost: {ip}:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("HTTP write: {e}"))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("HTTP read: {e}"))?;
    extract_http_body(&raw)
}

fn http_get_tls(
    id: &ClientIdentity,
    ip: &str,
    port: u16,
    path: &str,
    timeout_secs: u64,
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

    let addr: SocketAddr = format!("{ip}:{port}")
        .parse()
        .map_err(|e| format!("invalid addr {ip}:{port}: {e}"))?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| format!("HTTPS TCP connect {ip}:{port} failed: {e}"))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(timeout_secs)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));

    let mut ssl = connector
        .configure()
        .map_err(|e| format!("ssl configure: {e}"))?
        .verify_hostname(false)
        .connect(ip, tcp)
        .map_err(|e| format!("TLS handshake {ip}:{port} failed: {e}"))?;

    let req = format!("GET {path} HTTP/1.1\r\nHost: {ip}:{port}\r\nConnection: close\r\n\r\n");
    ssl.write_all(req.as_bytes())
        .map_err(|e| format!("HTTPS write: {e}"))?;

    let mut raw = Vec::new();
    let _ = ssl.read_to_end(&mut raw);
    extract_http_body(&raw)
}

fn extract_http_body(raw: &[u8]) -> Result<String, String> {
    let text = String::from_utf8_lossy(raw);
    let Some(pos) = text.find("\r\n\r\n") else {
        return Err(format!("malformed HTTP response: {}", text.chars().take(120).collect::<String>()));
    };
    let headers = &text[..pos];
    let body = &text[pos + 4..];
    if headers.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        Ok(decode_chunked(body))
    } else {
        Ok(body.to_string())
    }
}

fn decode_chunked(mut s: &str) -> String {
    let mut out = String::new();
    loop {
        let Some(crlf) = s.find("\r\n") else {
            break;
        };
        let len_str = s[..crlf].trim().split(';').next().unwrap_or("0");
        let Ok(len) = usize::from_str_radix(len_str, 16) else {
            break;
        };
        if len == 0 {
            break;
        }
        let rest = &s[crlf + 2..];
        if rest.len() < len {
            out.push_str(rest);
            break;
        }
        out.push_str(&rest[..len]);
        s = rest.get(len + 2..).unwrap_or("");
    }
    out
}

pub fn xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].to_string())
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
    let id = ClientIdentity::load_or_create()?;
    let path = format!("/serverinfo?uniqueid={}&uuid={}", id.unique_id, rand_uuid());

    let plain_xml = http_get_plain(ip, http_port, &path, 5)?;
    let https_port = xml_tag(&plain_xml, "HttpsPort")
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(http_port.saturating_sub(5));

    // Try authenticated HTTPS `/serverinfo` so Apollo recognizes our client certificate and returns PairStatus=1!
    let xml = match http_get_tls(&id, ip, https_port, &path, 5) {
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

/// Generate a fresh random 4-digit PIN for pairing.
pub fn generate_pin() -> String {
    let mut b = [0u8; 4];
    rand::thread_rng().fill_bytes(&mut b);
    format!(
        "{}{}{}{}",
        b[0] % 10,
        b[1] % 10,
        b[2] % 10,
        b[3] % 10
    )
}

/// Complete Gen7 Sunshine/Apollo pairing handshake using the 4-digit PIN entered in Web UI.
/// Note: step 1 (`getservercert`) blocks up to 120s waiting for the user to submit the PIN on the host.
pub fn pair_with_host(ip: &str, http_port: u16, pin: &str) -> Result<String, String> {
    let id = ClientIdentity::load_or_create()?;
    let info = fetch_server_info(ip, http_port)?;
    if info.paired {
        return Ok("already_paired".into());
    }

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
        .ok_or_else(|| "Apollo 未返回 plaincert（请确认 PIN 正确）".to_string())?;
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
    if pairing_secret.len() < 16 {
        return Err("server pairingsecret too short".into());
    }
    let server_secret = &pairing_secret[0..16];

    // Verify server response hash matches SHA256(client_challenge || server_cert_sig || server_secret)
    let mut verify_in = Vec::with_capacity(16 + server_cert_sig.len() + 16);
    verify_in.extend_from_slice(&client_challenge);
    verify_in.extend_from_slice(&server_cert_sig);
    verify_in.extend_from_slice(server_secret);
    let expected_hash = sha256(&verify_in);
    if expected_hash != server_response_hash {
        return Err("PIN 校验失败（服务端摘要不匹配，请确认输入的 4 位 PIN 一致）".into());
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

    // Step 5: HTTPS pairchallenge
    let p5 = format!(
        "/pair?uniqueid={}&uuid={}&devicename=FastDesk&updateState=1&phrase=pairchallenge",
        id.unique_id,
        rand_uuid()
    );
    let r5 = http_get_tls(&id, ip, info.https_port, &p5, 15)?;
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
    let id = ClientIdentity::load_or_create()?;
    let info = fetch_server_info(ip, http_port)?;
    if !info.paired {
        return Err("NOT_PAIRED".into());
    }

    let apps = fetch_app_list(ip, info.https_port)?;
    let desktop_app = apps
        .iter()
        .find(|a| a.title.eq_ignore_ascii_case("Desktop"))
        .or_else(|| apps.first())
        .ok_or_else(|| "远端 Apollo 没有可用应用（请检查该设备在 Apollo 中的 Launch Apps 权限）".to_string())?;

    let mut rikey = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut rikey);
    let rikey_hex = hex::encode(rikey);
    let mut rikey_id_bytes = [0u8; 4];
    rand::thread_rng().fill_bytes(&mut rikey_id_bytes);
    let rikey_id = u32::from_be_bytes(rikey_id_bytes) & 0x7FFF_FFFF;

    // If a different app is running, cancel first; if Desktop is already running, resume cleanly
    let verb = if info.current_game == desktop_app.id && info.current_game != 0 {
        "resume"
    } else {
        if info.current_game != 0 {
            let _ = cancel_session(ip, info.https_port);
        }
        "launch"
    };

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
        return Err(format!("Apollo /{verb} 失败: {msg}"));
    }

    let rtsp_url = xml_tag(&xml, "sessionUrl0")
        .ok_or_else(|| format!("Apollo /{verb} 未返回 sessionUrl0: {xml}"))?;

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

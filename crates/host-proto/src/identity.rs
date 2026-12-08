use openssl::asn1::Asn1Time;
use openssl::bn::BigNum;
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::sha::sha256;
use openssl::sign::{Signer, Verifier};
use openssl::symm::{Cipher, Crypter, Mode};
use openssl::x509::{X509Builder, X509NameBuilder, X509};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedClientRecord {
    pub unique_id: String,
    pub device_name: String,
    pub cert_sha256: String,
    pub cert_pem: String,
}

pub struct HostIdentity {
    pub unique_id: String,
    pub cert_pem: Vec<u8>,
    pub key_pem: Vec<u8>,
    pub cert: X509,
    pub pkey: PKey<Private>,
    paired_path: PathBuf,
    paired_by_sha: Mutex<HashMap<String, PairedClientRecord>>,
    paired_by_uid: Mutex<HashMap<String, String>>,
    pending_pins: Mutex<VecDeque<(String, Instant)>>,
    pin_cv: Condvar,
    sessions: Mutex<HashMap<String, PendingPairSession>>,
}

struct PendingPairSession {
    aes_key: [u8; 16],
    client_cert: X509,
    client_cert_pem: Vec<u8>,
    device_name: String,
    server_secret: [u8; 16],
    server_challenge: [u8; 16],
    expected_client_hash: Option<[u8; 32]>,
    created: Instant,
}

fn write_atomic(path: &Path, data: &[u8], secret: bool) -> Result<(), String> {
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, data).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = secret;
    fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))
}

pub fn aes128_ecb_no_pad(key: &[u8; 16], data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    if data.is_empty() || data.len() % 16 != 0 {
        return Err(format!("invalid AES-ECB block len {}", data.len()));
    }
    let mode = if encrypt { Mode::Encrypt } else { Mode::Decrypt };
    let mut c = Crypter::new(Cipher::aes_128_ecb(), mode, key, None)
        .map_err(|e| format!("aes ecb init: {e}"))?;
    c.pad(false);
    let mut out = vec![0u8; data.len() + 16];
    let n = c
        .update(data, &mut out)
        .map_err(|e| format!("aes ecb update: {e}"))?;
    let f = c
        .finalize(&mut out[n..])
        .map_err(|e| format!("aes ecb finalize: {e}"))?;
    out.truncate(n + f);
    Ok(out)
}

pub fn cert_sha256_hex(cert: &X509) -> Result<String, String> {
    let der = cert.to_der().map_err(|e| format!("cert der: {e}"))?;
    Ok(hex::encode(sha256(&der)))
}

impl HostIdentity {
    pub fn load_or_create() -> Result<Self, String> {
        if let Ok(custom) = std::env::var("FASTDESK_HOST_DATA_DIR") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return Self::load_or_create_in(PathBuf::from(trimmed));
            }
        }
        #[cfg(target_os = "windows")]
        {
            let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
            let shared = PathBuf::from(pd).join("FastDesk").join("host");
            let is_system = std::env::var("USERNAME")
                .map(|u| u.ends_with('$') || u.eq_ignore_ascii_case("SYSTEM"))
                .unwrap_or(false);
            if is_system || shared.join("host.pem").exists() {
                return Self::load_or_create_in(shared);
            }
        }
        let base = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("FastDesk")
            .join("host");
        Self::load_or_create_in(base)
    }

    pub fn load_or_create_in(base: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&base).map_err(|e| format!("create host dir: {e}"))?;

        let cert_path = base.join("host.pem");
        let key_path = base.join("host.key");
        let uid_path = base.join("host_uuid.txt");
        let paired_path = base.join("paired_clients.json");

        let (cert_pem, key_pem, unique_id, cert, pkey) =
            if cert_path.exists() && key_path.exists() && uid_path.exists() {
                let cert_pem = fs::read(&cert_path).map_err(|e| format!("read host cert: {e}"))?;
                let key_pem = fs::read(&key_path).map_err(|e| format!("read host key: {e}"))?;
                let unique_id = fs::read_to_string(&uid_path)
                    .map_err(|e| format!("read host uuid: {e}"))?
                    .trim()
                    .to_string();
                let cert = X509::from_pem(&cert_pem).map_err(|e| format!("parse host cert: {e}"))?;
                let pkey =
                    PKey::private_key_from_pem(&key_pem).map_err(|e| format!("parse host key: {e}"))?;
                (cert_pem, key_pem, unique_id, cert, pkey)
            } else {
                let rsa = Rsa::generate(2048).map_err(|e| format!("host rsa: {e}"))?;
                let pkey = PKey::from_rsa(rsa).map_err(|e| format!("host pkey: {e}"))?;

                let mut name_builder = X509NameBuilder::new().map_err(|e| e.to_string())?;
                name_builder
                    .append_entry_by_text("CN", "FastDesk Native Host")
                    .map_err(|e| e.to_string())?;
                let name = name_builder.build();

                let mut builder = X509Builder::new().map_err(|e| e.to_string())?;
                builder.set_version(2).map_err(|e| e.to_string())?;
                let serial = BigNum::from_u32(1).map_err(|e| e.to_string())?;
                let serial_asn1 = serial.to_asn1_integer().map_err(|e| e.to_string())?;
                builder
                    .set_serial_number(&serial_asn1)
                    .map_err(|e| e.to_string())?;
                builder.set_subject_name(&name).map_err(|e| e.to_string())?;
                builder.set_issuer_name(&name).map_err(|e| e.to_string())?;
                builder.set_pubkey(&pkey).map_err(|e| e.to_string())?;
                let now_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs() as i64;
                let not_before = Asn1Time::from_unix((now_secs - 86_400).max(0))
                    .or_else(|_| Asn1Time::days_from_now(0))
                    .map_err(|e| e.to_string())?;
                let not_after = Asn1Time::days_from_now(3650).map_err(|e| e.to_string())?;
                builder
                    .set_not_before(&not_before)
                    .map_err(|e| e.to_string())?;
                builder
                    .set_not_after(&not_after)
                    .map_err(|e| e.to_string())?;
                builder
                    .sign(&pkey, MessageDigest::sha256())
                    .map_err(|e| format!("sign host cert: {e}"))?;

                let cert = builder.build();
                let cert_pem = cert.to_pem().map_err(|e| e.to_string())?;
                let key_pem = pkey.private_key_to_pem_pkcs8().map_err(|e| e.to_string())?;

                let mut raw = [0u8; 16];
                rand::thread_rng().fill_bytes(&mut raw);
                let unique_id = format!(
                    "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
                    raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
                    raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15]
                );

                write_atomic(&cert_path, &cert_pem, false)?;
                write_atomic(&key_path, &key_pem, true)?;
                write_atomic(&uid_path, unique_id.as_bytes(), false)?;
                (cert_pem, key_pem, unique_id, cert, pkey)
            };

        let saved: Vec<PairedClientRecord> = fs::read_to_string(&paired_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut by_sha = HashMap::new();
        let mut by_uid = HashMap::new();
        for rec in saved {
            by_uid.insert(rec.unique_id.clone(), rec.cert_sha256.clone());
            by_sha.insert(rec.cert_sha256.clone(), rec);
        }

        Ok(Self {
            unique_id,
            cert_pem,
            key_pem,
            cert,
            pkey,
            paired_path,
            paired_by_sha: Mutex::new(by_sha),
            paired_by_uid: Mutex::new(by_uid),
            pending_pins: Mutex::new(VecDeque::new()),
            pin_cv: Condvar::new(),
            sessions: Mutex::new(HashMap::new()),
        })
    }

    pub fn is_cert_paired(&self, peer_cert: &X509) -> bool {
        let Ok(sha) = cert_sha256_hex(peer_cert) else {
            return false;
        };
        self.paired_by_sha
            .lock()
            .map(|g| g.contains_key(&sha))
            .unwrap_or(false)
    }

    pub fn is_uid_paired(&self, unique_id: &str) -> bool {
        if unique_id.is_empty() {
            return false;
        }
        self.paired_by_uid
            .lock()
            .map(|g| g.contains_key(unique_id))
            .unwrap_or(false)
    }

    /// Submit a 4-digit PIN (called by `fastdesk-sidecar` `/v1/auto-pair` for zero-browser pairing).
    pub fn approve_pin(&self, pin: &str) {
        let trimmed = pin.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let mut q = self.pending_pins.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        q.retain(|(_, ts)| now.duration_since(*ts) < Duration::from_secs(60));
        q.push_back((trimmed, now));
        self.pin_cv.notify_all();
    }

    fn take_approved_pin(&self, timeout: Duration) -> Option<String> {
        let deadline = Instant::now() + timeout;
        let mut q = self.pending_pins.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let now = Instant::now();
            while let Some((pin, ts)) = q.pop_front() {
                if now.duration_since(ts) < Duration::from_secs(60) {
                    return Some(pin);
                }
            }
            if now >= deadline {
                return None;
            }
            let wait = deadline.saturating_duration_since(now);
            let (guard, res) = self
                .pin_cv
                .wait_timeout(q, wait)
                .unwrap_or_else(|e| e.into_inner());
            q = guard;
            if res.timed_out() && q.is_empty() {
                return None;
            }
        }
    }

    fn persist_paired_locked(&self, by_sha: &HashMap<String, PairedClientRecord>) {
        let list: Vec<&PairedClientRecord> = by_sha.values().collect();
        if let Ok(bytes) = serde_json::to_vec_pretty(&list) {
            let _ = write_atomic(&self.paired_path, &bytes, true);
        }
    }

    pub fn unpair_uid(&self, unique_id: &str) {
        let sha_opt = self
            .paired_by_uid
            .lock()
            .ok()
            .and_then(|mut g| g.remove(unique_id));
        if let Some(sha) = sha_opt {
            if let Ok(mut g) = self.paired_by_sha.lock() {
                g.remove(&sha);
                self.persist_paired_locked(&g);
            }
        }
        if let Ok(mut s) = self.sessions.lock() {
            s.remove(unique_id);
        }
    }

    /// Handle Gen7 HTTP `/pair` steps 1..4 (plaintext) and HTTPS step 5 (`pairchallenge`).
    pub fn handle_pair_query(
        &self,
        params: &HashMap<String, String>,
        is_tls: bool,
        peer_cert: Option<&X509>,
    ) -> String {
        let uid = params
            .get("uniqueid")
            .cloned()
            .unwrap_or_else(|| "default".into());
        let phrase = params.get("phrase").map(|s| s.as_str()).unwrap_or("");

        // Step 5: HTTPS pairchallenge
        if phrase == "pairchallenge" {
            let ok = is_tls
                && peer_cert
                    .map(|c| self.is_cert_paired(c))
                    .unwrap_or(false);
            return format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"200\"><paired>{}</paired></root>",
                if ok { 1 } else { 0 }
            );
        }

        // Step 1: getservercert (waits up to 35s for PIN approval from sidecar / user)
        if phrase == "getservercert" {
            let Some(salt_hex) = params.get("salt") else {
                return pair_fail();
            };
            let Some(cert_hex) = params.get("clientcert") else {
                return pair_fail();
            };
            let Ok(salt) = hex::decode(salt_hex.trim()) else {
                return pair_fail();
            };
            let Ok(client_cert_pem) = hex::decode(cert_hex.trim()) else {
                return pair_fail();
            };
            let Ok(client_cert) = X509::from_pem(&client_cert_pem) else {
                return pair_fail();
            };

            let Some(pin) = self.take_approved_pin(Duration::from_secs(35)) else {
                return pair_fail();
            };

            let mut key_in = Vec::with_capacity(salt.len() + pin.len());
            key_in.extend_from_slice(&salt);
            key_in.extend_from_slice(pin.as_bytes());
            let key_hash = sha256(&key_in);
            let mut aes_key = [0u8; 16];
            aes_key.copy_from_slice(&key_hash[..16]);

            let mut server_secret = [0u8; 16];
            let mut server_challenge = [0u8; 16];
            rand::thread_rng().fill_bytes(&mut server_secret);
            rand::thread_rng().fill_bytes(&mut server_challenge);

            let device_name = params
                .get("devicename")
                .cloned()
                .unwrap_or_else(|| "FastDesk".into());

            if let Ok(mut s) = self.sessions.lock() {
                let now = Instant::now();
                s.retain(|_, v| now.duration_since(v.created) < Duration::from_secs(120));
                s.insert(
                    uid,
                    PendingPairSession {
                        aes_key,
                        client_cert,
                        client_cert_pem,
                        device_name,
                        server_secret,
                        server_challenge,
                        expected_client_hash: None,
                        created: now,
                    },
                );
            }
            let plaincert = hex::encode(&self.cert_pem);
            return format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"200\"><paired>1</paired><plaincert>{plaincert}</plaincert></root>"
            );
        }

        // Step 2: clientchallenge
        if let Some(ch_hex) = params.get("clientchallenge") {
            let Ok(enc_ch) = hex::decode(ch_hex.trim()) else {
                return pair_fail();
            };
            let (aes_key, server_secret, server_challenge) = {
                let Ok(s) = self.sessions.lock() else {
                    return pair_fail();
                };
                let Some(sess) = s.get(&uid) else {
                    return pair_fail();
                };
                (sess.aes_key, sess.server_secret, sess.server_challenge)
            };
            let Ok(client_challenge) = aes128_ecb_no_pad(&aes_key, &enc_ch, false) else {
                return pair_fail();
            };
            if client_challenge.len() < 16 {
                return pair_fail();
            }
            let server_cert_sig = self.cert.signature().as_slice();
            let mut hash_in = Vec::with_capacity(16 + server_cert_sig.len() + 16);
            hash_in.extend_from_slice(&client_challenge[..16]);
            hash_in.extend_from_slice(server_cert_sig);
            hash_in.extend_from_slice(&server_secret);
            let server_response_hash = sha256(&hash_in);

            let mut resp_plain = Vec::with_capacity(48);
            resp_plain.extend_from_slice(&server_response_hash);
            resp_plain.extend_from_slice(&server_challenge);
            let Ok(resp_enc) = aes128_ecb_no_pad(&aes_key, &resp_plain, true) else {
                return pair_fail();
            };
            return format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"200\"><paired>1</paired><challengeresponse>{}</challengeresponse></root>",
                hex::encode(&resp_enc)
            );
        }

        // Step 3: serverchallengeresp
        if let Some(scr_hex) = params.get("serverchallengeresp") {
            let Ok(enc_hash) = hex::decode(scr_hex.trim()) else {
                return pair_fail();
            };
            let server_secret = {
                let Ok(mut s) = self.sessions.lock() else {
                    return pair_fail();
                };
                let Some(sess) = s.get_mut(&uid) else {
                    return pair_fail();
                };
                let Ok(plain) = aes128_ecb_no_pad(&sess.aes_key, &enc_hash, false) else {
                    return pair_fail();
                };
                if plain.len() < 32 {
                    return pair_fail();
                }
                let mut h = [0u8; 32];
                h.copy_from_slice(&plain[..32]);
                sess.expected_client_hash = Some(h);
                sess.server_secret
            };
            let Ok(mut signer) = Signer::new(MessageDigest::sha256(), &self.pkey) else {
                return pair_fail();
            };
            if signer.update(&server_secret).is_err() {
                return pair_fail();
            }
            let Ok(sig) = signer.sign_to_vec() else {
                return pair_fail();
            };
            let mut out = Vec::with_capacity(16 + sig.len());
            out.extend_from_slice(&server_secret);
            out.extend_from_slice(&sig);
            return format!(
                "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"200\"><paired>1</paired><pairingsecret>{}</pairingsecret></root>",
                hex::encode(&out)
            );
        }

        // Step 4: clientpairingsecret
        if let Some(cps_hex) = params.get("clientpairingsecret") {
            let Ok(raw) = hex::decode(cps_hex.trim()) else {
                return pair_fail();
            };
            if raw.len() <= 16 {
                return pair_fail();
            }
            let client_secret = &raw[..16];
            let client_sig = &raw[16..];

            let sess = {
                let Ok(mut s) = self.sessions.lock() else {
                    return pair_fail();
                };
                let Some(sess) = s.remove(&uid) else {
                    return pair_fail();
                };
                sess
            };
            let Some(expected_hash) = sess.expected_client_hash else {
                return pair_fail();
            };

            let client_cert_sig = sess.client_cert.signature().as_slice();
            let mut verify_in = Vec::with_capacity(16 + client_cert_sig.len() + 16);
            verify_in.extend_from_slice(&sess.server_challenge);
            verify_in.extend_from_slice(client_cert_sig);
            verify_in.extend_from_slice(client_secret);
            if sha256(&verify_in) != expected_hash {
                return pair_fail();
            }

            let Ok(client_pubkey) = sess.client_cert.public_key() else {
                return pair_fail();
            };
            let Ok(mut verifier) = Verifier::new(MessageDigest::sha256(), &client_pubkey) else {
                return pair_fail();
            };
            if verifier.update(client_secret).is_err()
                || !verifier.verify(client_sig).unwrap_or(false)
            {
                return pair_fail();
            }

            let Ok(sha_hex) = cert_sha256_hex(&sess.client_cert) else {
                return pair_fail();
            };
            let rec = PairedClientRecord {
                unique_id: uid.clone(),
                device_name: sess.device_name,
                cert_sha256: sha_hex.clone(),
                cert_pem: String::from_utf8_lossy(&sess.client_cert_pem).into_owned(),
            };
            if let Ok(mut by_sha) = self.paired_by_sha.lock() {
                by_sha.insert(sha_hex.clone(), rec);
                self.persist_paired_locked(&by_sha);
            }
            if let Ok(mut by_uid) = self.paired_by_uid.lock() {
                by_uid.insert(uid, sha_hex);
            }
            return "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"200\"><paired>1</paired></root>".into();
        }

        pair_fail()
    }
}

fn pair_fail() -> String {
    "<?xml version=\"1.0\" encoding=\"utf-8\"?><root status_code=\"200\"><paired>0</paired></root>"
        .into()
}

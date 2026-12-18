use base64::{
    engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL},
    Engine,
};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    ChaCha20Poly1305, Nonce,
};
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

pub use fastdesk_workspace_kdf::{
    derive_workspace_keys, derive_workspace_keys_v2, workspace_keys, WorkspaceKeys,
};

type HmacSha256 = Hmac<Sha256>;

/// Generate a human-readable random workspace passphrase (5 groups of 5 uppercase alphanumeric).
pub fn generate_random_passphrase() -> String {
    const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let mut rng = rand::thread_rng();
    let mut raw = [0u8; 25];
    rng.fill_bytes(&mut raw);
    let mut out = String::with_capacity(29);
    for (i, b) in raw.iter().enumerate() {
        if i > 0 && i % 5 == 0 {
            out.push('-');
        }
        let ch = ALPHABET[(*b as usize) % ALPHABET.len()] as char;
        out.push(ch);
    }
    out
}

pub fn generate_hex_secret(bytes_len: usize) -> String {
    let mut buf = vec![0u8; bytes_len.max(16)];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PassphraseStrength {
    pub entropy_bits: u32,
    pub level: String, // "weak" | "moderate" | "strong"
    pub collision_safe: bool,
    pub warning: Option<String>,
}

/// Evaluate workspace passphrase entropy to prevent accidental namespace collisions from weak manual inputs.
pub fn assess_passphrase_strength(passphrase: &str) -> PassphraseStrength {
    let trimmed = passphrase.trim();
    if trimmed.is_empty() {
        return PassphraseStrength {
            entropy_bits: 0,
            level: "weak".into(),
            collision_safe: false,
            warning: Some("请生成或输入 125-bit 工作区密钥".into()),
        };
    }

    let compact: String = trimmed
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .collect();
    let len = compact.len();
    let lower_all = compact.to_ascii_lowercase();
    let common_weak = [
        "123456",
        "12345678",
        "123456789",
        "password",
        "fastdesk",
        "test",
        "admin",
        "000000",
        "qwerty",
        "abc123",
    ];

    let mut unique_chars: Vec<char> = compact.chars().collect();
    unique_chars.sort_unstable();
    unique_chars.dedup();

    if common_weak.iter().any(|w| lower_all == *w) || unique_chars.len() <= 2 {
        return PassphraseStrength {
            entropy_bits: 16,
            level: "weak".into(),
            collision_safe: false,
            warning: Some("密钥过于简单，可能与其他设备冲突，建议点击「生成」创建随机密钥".into()),
        };
    }

    let mut has_digit = false;
    let mut has_lower = false;
    let mut has_upper = false;
    let mut has_symbol = false;
    let mut all_base32_upper = true;
    const BASE32_SET: &str = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

    for c in compact.chars() {
        if c.is_ascii_digit() {
            has_digit = true;
        } else if c.is_ascii_lowercase() {
            has_lower = true;
        } else if c.is_ascii_uppercase() {
            has_upper = true;
        } else {
            has_symbol = true;
        }
        if !BASE32_SET.contains(c) {
            all_base32_upper = false;
        }
    }

    let bits_per_char = if all_base32_upper && len >= 20 {
        5.0f64
    } else {
        let mut pool = 0u32;
        if has_digit {
            pool += 10;
        }
        if has_lower {
            pool += 26;
        }
        if has_upper {
            pool += 26;
        }
        if has_symbol {
            pool += 32;
        }
        (pool.max(2) as f64).log2()
    };

    let raw_bits = (len as f64 * bits_per_char).round() as u32;
    let capped_bits = if unique_chars.len() < 6 {
        raw_bits.min(36)
    } else {
        raw_bits
    };

    if capped_bits < 64 || len < 12 {
        PassphraseStrength {
            entropy_bits: capped_bits,
            level: "weak".into(),
            collision_safe: false,
            warning: Some(format!(
                "密钥强度较低（约 {capped_bits}-bit），建议使用至少 12 位混合字符或随机生成"
            )),
        }
    } else if capped_bits < 96 {
        PassphraseStrength {
            entropy_bits: capped_bits,
            level: "moderate".into(),
            collision_safe: false,
            warning: Some(format!(
                "密钥强度中等（约 {capped_bits}-bit），建议使用 125-bit 随机密钥"
            )),
        }
    } else {
        PassphraseStrength {
            entropy_bits: capped_bits,
            level: "strong".into(),
            collision_safe: true,
            warning: None,
        }
    }
}

/// Encrypt any JSON-serializable metadata blob with ChaCha20Poly1305:
/// base64([12-byte random nonce || ciphertext + Poly1305 tag]).
pub fn encrypt_meta<T: Serialize>(meta_key: &[u8; 32], value: &T) -> Result<String, String> {
    let plaintext = serde_json::to_vec(value).map_err(|e| format!("serialize meta: {e}"))?;
    let cipher = ChaCha20Poly1305::new(meta_key.into());
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher
        .encrypt(nonce, plaintext.as_ref())
        .map_err(|e| format!("encrypt meta: {e}"))?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(B64_STD.encode(out))
}

/// Decrypt a metadata blob produced by `encrypt_meta`. Wrong passphrase yields AEAD error.
pub fn decrypt_meta<T: for<'de> Deserialize<'de>>(
    meta_key: &[u8; 32],
    ciphertext_b64: &str,
) -> Result<T, String> {
    let raw = B64_STD
        .decode(ciphertext_b64.trim())
        .map_err(|e| format!("decode meta b64: {e}"))?;
    if raw.len() < 12 + 16 {
        return Err("ciphertext too short".into());
    }
    let (nonce_bytes, ct) = raw.split_at(12);
    let cipher = ChaCha20Poly1305::new(meta_key.into());
    let pt = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ct)
        .map_err(|_| "decryption failed (wrong passphrase)".to_string())?;
    serde_json::from_slice(&pt).map_err(|e| format!("parse decrypted meta: {e}"))
}

/// Compute tunnel Stream #0 auth HMAC over:
/// `client_endpoint_id (32B) || host_endpoint_id (32B) || (unix_secs / 60).to_be_bytes() (8B)`.
pub fn compute_tunnel_hmac(
    auth_key: &[u8; 32],
    client_ep: &[u8; 32],
    host_ep: &[u8; 32],
    unix_secs: u64,
) -> [u8; 32] {
    let bucket = (unix_secs / 60).to_be_bytes();
    let mut mac = <HmacSha256 as Mac>::new_from_slice(auth_key).expect("HMAC key len");
    mac.update(client_ep);
    mac.update(host_ep);
    mac.update(&bucket);
    mac.finalize().into_bytes().into()
}

/// Verify tunnel auth HMAC against `(now_secs / 60)` and `±1` minute clock skew buckets.
pub fn verify_tunnel_hmac(
    auth_key: &[u8; 32],
    client_ep: &[u8; 32],
    host_ep: &[u8; 32],
    claimed_unix_secs: u64,
    now_unix_secs: u64,
    tag: &[u8; 32],
) -> bool {
    if claimed_unix_secs.abs_diff(now_unix_secs) > 120 {
        return false;
    }
    let center_bucket = now_unix_secs / 60;
    for delta in [-1i64, 0, 1] {
        let b = (center_bucket as i64 + delta).max(0) as u64;
        let expected_bucket_secs = b * 60;
        let mut mac = <HmacSha256 as Mac>::new_from_slice(auth_key).expect("HMAC key len");
        mac.update(client_ep);
        mac.update(host_ep);
        mac.update(&(expected_bucket_secs / 60).to_be_bytes());
        if mac.verify_slice(tag).is_ok() {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct QrPairingPayload {
    pub v: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kdf_v: Option<u8>,
    pub passphrase: String,
    #[serde(default)]
    pub rendezvous_url: String,
    #[serde(default)]
    pub relay_url: String,
    #[serde(default)]
    pub invite_code: String,
    #[serde(default)]
    pub peer_endpoint_id: String,
    #[serde(default)]
    pub peer_name: String,
    #[serde(default)]
    pub peer_os: String,
    #[serde(default)]
    pub peer_direct_addrs: Vec<String>,
    #[serde(default)]
    pub peer_media_port: u16,
    #[serde(default)]
    pub peer_sidecar_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct RelayConfigPayload {
    pub v: u8,
    pub relay_url: String,
    #[serde(default)]
    pub rendezvous_url: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub region_label: String,
}

impl RelayConfigPayload {
    pub fn encode_uri(&self) -> Result<String, String> {
        let json = serde_json::to_vec(self).map_err(|e| format!("encode relay payload: {e}"))?;
        let b64 = B64_URL.encode(json);
        Ok(format!("fastdesk://relay?data={b64}"))
    }

    pub fn decode_uri_or_json(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        if let Some(rest) = trimmed.strip_prefix("fastdesk://relay") {
            let query = rest.split_once('?').map(|(_, q)| q).unwrap_or(rest);
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if k == "data" {
                        let raw = B64_URL
                            .decode(v.trim())
                            .map_err(|e| format!("decode relay base64url: {e}"))?;
                        return serde_json::from_slice(&raw)
                            .map_err(|e| format!("parse relay json: {e}"));
                    }
                }
            }
            return Err("missing data query param in fastdesk://relay URI".into());
        }
        serde_json::from_str(trimmed).map_err(|e| format!("parse relay payload: {e}"))
    }
}

impl QrPairingPayload {
    pub fn kdf_version(&self) -> Result<u8, String> {
        if self.passphrase.trim().is_empty() || self.passphrase.contains('\0') {
            return Err("invalid workspace passphrase".into());
        }
        fastdesk_workspace_kdf::pairing_version(self.v.into(), self.kdf_v)
    }

    pub fn encode_uri(&self) -> Result<String, String> {
        self.kdf_version()?;
        let json = serde_json::to_vec(self).map_err(|e| format!("encode qr payload: {e}"))?;
        let b64 = B64_URL.encode(json);
        Ok(format!("fastdesk://join?data={b64}"))
    }

    pub fn decode_uri_or_json(input: &str) -> Result<Self, String> {
        let payload = Self::decode_unchecked(input)?;
        payload.kdf_version()?;
        Ok(payload)
    }

    fn decode_unchecked(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        if let Some(rest) = trimmed.strip_prefix("fastdesk://join") {
            let query = rest.split_once('?').map(|(_, q)| q).unwrap_or(rest);
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if k == "data" {
                        let raw = B64_URL
                            .decode(v.trim())
                            .map_err(|e| format!("decode qr base64url: {e}"))?;
                        return serde_json::from_slice(&raw)
                            .map_err(|e| format!("parse qr json: {e}"));
                    }
                }
            }
            return Err("missing data query param in fastdesk:// URI".into());
        }
        serde_json::from_str(trimmed).map_err(|e| format!("parse pairing payload: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zk_kdf_and_aead_isolate_wrong_passphrase() {
        let k_a = derive_workspace_keys("alpha-secret-99").unwrap();
        let k_b = derive_workspace_keys("beta-secret-99").unwrap();
        assert_ne!(k_a.namespace_id, k_b.namespace_id);
        assert_ne!(k_a.meta_key, k_b.meta_key);
        assert_ne!(k_a.auth_key, k_b.auth_key);

        let ct = encrypt_meta(&k_a.meta_key, &serde_json::json!({"hostname": "Demo-PC"})).unwrap();
        let ok: serde_json::Value = decrypt_meta(&k_a.meta_key, &ct).unwrap();
        assert_eq!(ok["hostname"], "Demo-PC");
        assert!(decrypt_meta::<serde_json::Value>(&k_b.meta_key, &ct).is_err());
    }

    #[test]
    fn tunnel_hmac_accepts_minute_skew_and_rejects_wrong_key() {
        let k1 = derive_workspace_keys("room-1").unwrap();
        let k2 = derive_workspace_keys("room-2").unwrap();
        let cep = [1u8; 32];
        let hep = [2u8; 32];
        let ts = 1_796_570_040;
        let tag = compute_tunnel_hmac(&k1.auth_key, &cep, &hep, ts);
        assert!(verify_tunnel_hmac(&k1.auth_key, &cep, &hep, ts, ts + 25, &tag));
        assert!(!verify_tunnel_hmac(&k2.auth_key, &cep, &hep, ts, ts + 25, &tag));
        assert!(!verify_tunnel_hmac(&k1.auth_key, &cep, &hep, ts, ts + 300, &tag));
    }

    #[test]
    fn qr_uri_roundtrip() {
        let p = QrPairingPayload {
            kdf_v: None,
            v: 1,
            passphrase: "ABCDE-FGHIJ-KLMNP-QRSTU-VWXYZ".into(),
            rendezvous_url: "https://rv.example.com".into(),
            relay_url: "https://relay.example.com".into(),
            invite_code: "TOKEN-1".into(),
            peer_endpoint_id: "ep123".into(),
            peer_name: "MyMac".into(),
            peer_os: "macos".into(),
            peer_direct_addrs: vec!["192.168.1.10:27989".into()],
            peer_media_port: 47989,
            peer_sidecar_port: 27995,
        };
        let uri = p.encode_uri().unwrap();
        assert!(uri.starts_with("fastdesk://join?data="));
        let parsed = QrPairingPayload::decode_uri_or_json(&uri).unwrap();
        assert_eq!(parsed, p);
    }

    #[test]
    fn passphrase_strength_catches_weak_and_accepts_generated() {
        let weak = assess_passphrase_strength("123456");
        assert_eq!(weak.level, "weak");
        assert!(!weak.collision_safe);
        assert!(weak.warning.is_some());

        let gen = generate_random_passphrase();
        let strong = assess_passphrase_strength(&gen);
        assert_eq!(strong.level, "strong");
        assert!(strong.collision_safe);
        assert_eq!(strong.entropy_bits, 125);
        assert!(strong.warning.is_none());
    }

    #[test]
    fn relay_uri_roundtrip() {
        let r = RelayConfigPayload {
            v: 1,
            relay_url: "https://relay.example.com".into(),
            rendezvous_url: "https://rv.example.com".into(),
            access_token: "PRIV-TOKEN".into(),
            region_label: "tokyo".into(),
        };
        let uri = r.encode_uri().unwrap();
        assert!(uri.starts_with("fastdesk://relay?data="));
        let parsed = RelayConfigPayload::decode_uri_or_json(&uri).unwrap();
        assert_eq!(parsed, r);
    }
}

#[cfg(test)]
#[path = "../../workspace-kdf/tests/fixtures/conformance.rs"]
mod conformance;

#[test]
fn workspace_versions_match_shared_vectors() {
    conformance::check(
        |pass, version| {
            let keys = if version == 1 {
                derive_workspace_keys(pass)?
            } else {
                derive_workspace_keys_v2(pass)?
            };
            Ok((keys.namespace_id.clone(), keys.meta_key, keys.auth_key))
        },
        |uri| QrPairingPayload::decode_uri_or_json(uri)?.kdf_version(),
    );
}

#[test]
fn pairing_only_advertises_v2_for_an_explicit_v2_workspace() {
    for v in [1, 2] {
        let p = QrPairingPayload {
            v,
            kdf_v: (v == 2).then_some(2),
            passphrase: "synthetic".into(),
            ..Default::default()
        };
        let uri = p.encode_uri().unwrap();
        let json = B64_URL.decode(uri.split_once('=').unwrap().1).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(value.get("kdf_v").is_some(), v == 2);
        assert_eq!(QrPairingPayload::decode_uri_or_json(&uri).unwrap(), p);
    }
    assert!(
        QrPairingPayload::decode_uri_or_json(r#"{"v":1,"kdf_v":2,"passphrase":"synthetic"}"#)
            .is_err()
    );
}

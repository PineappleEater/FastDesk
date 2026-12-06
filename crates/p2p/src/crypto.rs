use base64::{
    engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL},
    Engine,
};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    ChaCha20Poly1305, Nonce,
};
use hmac::{Hmac, Mac};
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

const ZK_KDF_SALT: &[u8] = b"fastdesk-zk-workspace-v1";
const ZK_KDF_ITERS: u32 = 100_000;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
pub struct WorkspaceKeys {
    pub namespace_id: String,
    pub meta_key: [u8; 32],
    pub auth_key: [u8; 32],
}

impl std::fmt::Debug for WorkspaceKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceKeys")
            .field("namespace_id", &self.namespace_id)
            .finish()
    }
}

/// Derive zero-knowledge workspace keys strictly locally from user's passphrase.
/// ONLY `namespace_id` ever leaves the user's own devices; `meta_key` & `auth_key` stay local.
pub fn derive_workspace_keys(passphrase: &str) -> Result<WorkspaceKeys, String> {
    let trimmed = passphrase.trim();
    if trimmed.is_empty() {
        return Err("workspace passphrase is empty".into());
    }
    let mut master = [0u8; 64];
    pbkdf2_hmac::<Sha256>(trimmed.as_bytes(), ZK_KDF_SALT, ZK_KDF_ITERS, &mut master);

    let ns_bytes = blake3::derive_key("fastdesk/v1/namespace", &master);
    let meta_key = blake3::derive_key("fastdesk/v1/meta", &master);
    let auth_key = blake3::derive_key("fastdesk/v1/tunnel-auth", &master);

    Ok(WorkspaceKeys {
        namespace_id: hex::encode(ns_bytes),
        meta_key,
        auth_key,
    })
}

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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QrPairingPayload {
    pub v: u8,
    pub passphrase: String,
    pub rendezvous_url: String,
    pub relay_url: String,
    #[serde(default)]
    pub invite_code: String,
}

impl QrPairingPayload {
    pub fn encode_uri(&self) -> Result<String, String> {
        let json = serde_json::to_vec(self).map_err(|e| format!("encode qr payload: {e}"))?;
        let b64 = B64_URL.encode(json);
        Ok(format!("fastdesk://join?data={b64}"))
    }

    pub fn decode_uri_or_json(input: &str) -> Result<Self, String> {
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

        let ct = encrypt_meta(&k_a.meta_key, &serde_json::json!({"hostname": "Alex-PC"})).unwrap();
        let ok: serde_json::Value = decrypt_meta(&k_a.meta_key, &ct).unwrap();
        assert_eq!(ok["hostname"], "Alex-PC");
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
            v: 1,
            passphrase: "ABCDE-FGHIJ".into(),
            rendezvous_url: "http://52.220.1.233:3341".into(),
            relay_url: "http://52.220.1.233:3340".into(),
            invite_code: "FRIEND-1".into(),
        };
        let uri = p.encode_uri().unwrap();
        assert!(uri.starts_with("fastdesk://join?data="));
        let parsed = QrPairingPayload::decode_uri_or_json(&uri).unwrap();
        assert_eq!(parsed, p);
    }
}

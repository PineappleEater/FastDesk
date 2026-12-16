use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, OsRng};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use url::Url;
use zeroize::{Zeroize, ZeroizeOnDrop};

pub use fastdesk_workspace_kdf::{KDF_ITERATIONS, KDF_SALT};
pub const CTX_NAMESPACE: &str = "fastdesk/v1/namespace";
pub const CTX_META: &str = "fastdesk/v1/meta";
pub const CTX_TUNNEL_AUTH: &str = "fastdesk/v1/tunnel-auth";
pub const QR_URI_PREFIX: &str = "fastdesk://join?data=";
pub const RELAY_URI_PREFIX: &str = "fastdesk://relay?data=";

pub const FRAME_MAGIC: u8 = 0xFD;
pub const FRAME_AUTH_REQ: u8 = 0x00;
pub const FRAME_AUTH_OK: u8 = 0x01;
pub const FRAME_AUTH_DENIED: u8 = 0xFF;
pub const FRAME_TCP_PROXY: u8 = 0x01;
pub const FRAME_UDP_JUMBO: u8 = 0x02;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct WorkspaceKeys {
    namespace_id: String,
    namespace_bytes: [u8; 32],
    meta_key: [u8; 32],
    auth_key: [u8; 32],
}

impl std::fmt::Debug for WorkspaceKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceKeys")
            .field("namespace_id", &self.namespace_id)
            .finish_non_exhaustive()
    }
}

impl WorkspaceKeys {
    pub fn from_passphrase(passphrase: &str) -> Result<Self, String> {
        fastdesk_workspace_kdf::derive_workspace_keys(passphrase).map(Self::from_keys)
    }

    fn from_keys(keys: fastdesk_workspace_kdf::WorkspaceKeys) -> Self {
        Self {
            namespace_id: keys.namespace_id.clone(),
            namespace_bytes: keys.namespace_bytes,
            meta_key: keys.meta_key,
            auth_key: keys.auth_key,
        }
    }

    pub async fn cached(passphrase: &str, version: u8) -> Result<Self, String> {
        fastdesk_workspace_kdf::workspace_keys(passphrase, version)
            .await
            .map(Self::from_keys)
    }

    /// Synchronous native ABI. Kotlin/Swift dispatch these calls to a background queue.
    pub(crate) fn from_native(passphrase: &str, version: i32) -> Result<Self, String> {
        let version = u8::try_from(version).map_err(|_| "invalid workspace version")?;
        crate::shared_runtime().block_on(Self::cached(passphrase, version))
    }

    pub fn namespace_id(&self) -> &str {
        &self.namespace_id
    }

    pub fn namespace_bytes(&self) -> &[u8; 32] {
        &self.namespace_bytes
    }

    pub fn meta_key(&self) -> &[u8; 32] {
        &self.meta_key
    }

    pub fn auth_key(&self) -> &[u8; 32] {
        &self.auth_key
    }

    pub fn encrypt_announcement(&self, ann: &DeviceAnnouncement) -> Result<String, String> {
        let mut nonce = [0u8; 12];
        OsRng.fill_bytes(&mut nonce);
        self.encrypt_announcement_with_nonce(ann, &nonce)
    }

    pub fn encrypt_announcement_with_nonce(
        &self,
        ann: &DeviceAnnouncement,
        nonce_bytes: &[u8; 12],
    ) -> Result<String, String> {
        let plaintext =
            serde_json::to_vec(ann).map_err(|e| format!("serialize announcement: {e}"))?;
        encrypt_raw_with_nonce(&self.meta_key, &plaintext, nonce_bytes)
    }

    pub fn decrypt_announcement(&self, ciphertext_b64: &str) -> Result<DeviceAnnouncement, String> {
        decrypt_announcement_json(&self.meta_key, ciphertext_b64)
    }

    pub fn build_tunnel_auth_frame(
        &self,
        client_endpoint_id: &[u8; 32],
        host_endpoint_id: &[u8; 32],
        unix_secs: u64,
    ) -> [u8; 42] {
        build_tunnel_auth_frame(&self.auth_key, client_endpoint_id, host_endpoint_id, unix_secs)
    }

    pub fn verify_tunnel_auth_frame(
        &self,
        client_endpoint_id: &[u8; 32],
        host_endpoint_id: &[u8; 32],
        frame: &[u8],
        now_unix_secs: u64,
    ) -> bool {
        verify_tunnel_auth_frame(
            &self.auth_key,
            client_endpoint_id,
            host_endpoint_id,
            frame,
            now_unix_secs,
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceAnnouncement {
    pub device_id: String,
    pub hostname: String,
    pub os: String,
    pub endpoint_id: String,
    #[serde(default)]
    pub direct_addrs: Vec<String>,
    #[serde(default)]
    pub relay_url: Option<String>,
    pub media_port: u16,
    pub sidecar_port: u16,
    #[serde(default)]
    pub codec_summary: String,
    #[serde(default)]
    pub ssh_user: Option<String>,
    #[serde(default)]
    pub media_ready: Option<bool>,
    #[serde(default)]
    pub media_engine: String,
    #[serde(default)]
    pub mac_addrs: Vec<String>,
}

pub fn derive_workspace_keys(passphrase: &str) -> Result<WorkspaceKeys, String> {
    WorkspaceKeys::from_passphrase(passphrase)
}

pub fn derive_workspace_keys_v2(passphrase: &str) -> Result<WorkspaceKeys, String> {
    fastdesk_workspace_kdf::derive_workspace_keys_v2(passphrase).map(WorkspaceKeys::from_keys)
}

fn encrypt_raw_with_nonce(
    meta_key: &[u8; 32],
    plaintext: &[u8],
    nonce_bytes: &[u8; 12],
) -> Result<String, String> {
    let cipher = ChaCha20Poly1305::new(meta_key.into());
    let nonce = Nonce::from_slice(nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|_| "chacha20poly1305 encrypt failed".to_string())?;

    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    Ok(STANDARD.encode(combined))
}

pub fn encrypt_announcement_json(
    meta_key: &[u8; 32],
    ann: &DeviceAnnouncement,
) -> Result<String, String> {
    let plaintext =
        serde_json::to_vec(ann).map_err(|e| format!("serialize announcement: {e}"))?;
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut nonce);
    encrypt_raw_with_nonce(meta_key, &plaintext, &nonce)
}

pub fn decrypt_announcement_json(
    meta_key: &[u8; 32],
    ciphertext_b64: &str,
) -> Result<DeviceAnnouncement, String> {
    let raw = STANDARD
        .decode(ciphertext_b64.trim())
        .map_err(|e| format!("base64 decode ciphertext: {e}"))?;
    if raw.len() < 12 + 16 {
        return Err("ciphertext too short".into());
    }
    let (nonce_slice, ct) = raw.split_at(12);
    let cipher = ChaCha20Poly1305::new(meta_key.into());
    let nonce = Nonce::from_slice(nonce_slice);
    let plaintext = cipher
        .decrypt(nonce, ct)
        .map_err(|_| "decryption failed: wrong workspace key or tampered payload".to_string())?;
    serde_json::from_slice::<DeviceAnnouncement>(&plaintext)
        .map_err(|e| format!("parse announcement json: {e}"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct QrPairingPayload {
    pub v: u32,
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
    pub v: u32,
    pub relay_url: String,
    #[serde(default)]
    pub rendezvous_url: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub region_label: String,
}

pub fn build_qr_uri(payload: &QrPairingPayload) -> Result<String, String> {
    let trimmed_pass = payload.passphrase.trim();
    if trimmed_pass.is_empty() || trimmed_pass.contains('\0') {
        return Err("passphrase cannot be empty".into());
    }
    let v = if payload.v == 0 { 1 } else { payload.v };
    fastdesk_workspace_kdf::pairing_version(v, payload.kdf_v)?;
    let normalized = QrPairingPayload {
        v,
        kdf_v: (v == 2).then_some(2),
        passphrase: trimmed_pass.to_string(),
        rendezvous_url: payload.rendezvous_url.trim().to_string(),
        relay_url: payload.relay_url.trim().to_string(),
        invite_code: payload.invite_code.trim().to_string(),
        peer_endpoint_id: payload.peer_endpoint_id.trim().to_string(),
        peer_name: payload.peer_name.trim().to_string(),
        peer_os: payload.peer_os.trim().to_string(),
        peer_direct_addrs: payload.peer_direct_addrs.clone(),
        peer_media_port: payload.peer_media_port,
        peer_sidecar_port: payload.peer_sidecar_port,
    };
    let json = serde_json::to_vec(&normalized).map_err(|e| format!("serialize qr json: {e}"))?;
    let b64 = URL_SAFE_NO_PAD.encode(json);
    Ok(format!("{QR_URI_PREFIX}{b64}"))
}

pub fn parse_qr_uri(uri: &str) -> Result<QrPairingPayload, String> {
    let trimmed = uri.trim();
    let parsed = Url::parse(trimmed).map_err(|e| format!("invalid QR URI: {e}"))?;
    if parsed.scheme() != "fastdesk" {
        return Err(format!("unexpected URI scheme: {}", parsed.scheme()));
    }
    let is_join = parsed.host_str() == Some("join") || parsed.path() == "/join";
    if !is_join {
        return Err("URI host/path must be join".into());
    }
    let data = parsed
        .query_pairs()
        .find(|(k, _)| k == "data")
        .map(|(_, v)| v.into_owned())
        .ok_or_else(|| "missing data query parameter".to_string())?;

    let raw = URL_SAFE_NO_PAD
        .decode(data.trim())
        .map_err(|e| format!("decode base64url data: {e}"))?;
    let payload: QrPairingPayload =
        serde_json::from_slice(&raw).map_err(|e| format!("parse QR JSON: {e}"))?;
    fastdesk_workspace_kdf::pairing_version(payload.v, payload.kdf_v)?;
    if payload.passphrase.trim().is_empty() || payload.passphrase.contains('\0') {
        return Err("QR payload missing passphrase".into());
    }
    Ok(payload)
}

pub fn build_relay_uri(payload: &RelayConfigPayload) -> Result<String, String> {
    if payload.relay_url.trim().is_empty() {
        return Err("relay_url cannot be empty".into());
    }
    let normalized = RelayConfigPayload {
        v: if payload.v == 0 { 1 } else { payload.v },
        relay_url: payload.relay_url.trim().to_string(),
        rendezvous_url: payload.rendezvous_url.trim().to_string(),
        access_token: payload.access_token.trim().to_string(),
        region_label: payload.region_label.trim().to_string(),
    };
    let json = serde_json::to_vec(&normalized).map_err(|e| format!("serialize relay json: {e}"))?;
    let b64 = URL_SAFE_NO_PAD.encode(json);
    Ok(format!("{RELAY_URI_PREFIX}{b64}"))
}

pub fn parse_relay_uri(uri: &str) -> Result<RelayConfigPayload, String> {
    let trimmed = uri.trim();
    let parsed = Url::parse(trimmed).map_err(|e| format!("invalid relay URI: {e}"))?;
    if parsed.scheme() != "fastdesk" {
        return Err(format!("unexpected URI scheme: {}", parsed.scheme()));
    }
    let is_relay = parsed.host_str() == Some("relay") || parsed.path() == "/relay";
    if !is_relay {
        return Err("URI host/path must be relay".into());
    }
    let data = parsed
        .query_pairs()
        .find(|(k, _)| k == "data")
        .map(|(_, v)| v.into_owned())
        .ok_or_else(|| "missing data query parameter".to_string())?;
    let raw = URL_SAFE_NO_PAD
        .decode(data.trim())
        .map_err(|e| format!("decode relay base64url data: {e}"))?;
    let payload: RelayConfigPayload =
        serde_json::from_slice(&raw).map_err(|e| format!("parse relay JSON: {e}"))?;
    if payload.v != 1 {
        return Err(format!("unsupported relay schema version: {}", payload.v));
    }
    if payload.relay_url.trim().is_empty() {
        return Err("relay payload missing relay_url".into());
    }
    Ok(payload)
}

pub fn compute_tunnel_hmac(
    auth_key: &[u8; 32],
    client_endpoint_id: &[u8; 32],
    host_endpoint_id: &[u8; 32],
    minute_bucket: u64,
) -> [u8; 32] {
    let mut mac =
        <HmacSha256 as Mac>::new_from_slice(auth_key).expect("HMAC-SHA256 accepts any 32-byte key");
    mac.update(client_endpoint_id);
    mac.update(host_endpoint_id);
    mac.update(&minute_bucket.to_be_bytes());
    let result = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&result);
    out
}

pub fn build_tunnel_auth_frame(
    auth_key: &[u8; 32],
    client_endpoint_id: &[u8; 32],
    host_endpoint_id: &[u8; 32],
    unix_secs: u64,
) -> [u8; 42] {
    let bucket = unix_secs / 60;
    let tag = compute_tunnel_hmac(auth_key, client_endpoint_id, host_endpoint_id, bucket);
    let mut frame = [0u8; 42];
    frame[0] = FRAME_MAGIC;
    frame[1] = FRAME_AUTH_REQ;
    frame[2..10].copy_from_slice(&unix_secs.to_be_bytes());
    frame[10..42].copy_from_slice(&tag);
    frame
}

pub fn verify_tunnel_auth_frame(
    auth_key: &[u8; 32],
    client_endpoint_id: &[u8; 32],
    host_endpoint_id: &[u8; 32],
    frame: &[u8],
    now_unix_secs: u64,
) -> bool {
    if frame.len() != 42 || frame[0] != FRAME_MAGIC || frame[1] != FRAME_AUTH_REQ {
        return false;
    }
    let mut ts_bytes = [0u8; 8];
    ts_bytes.copy_from_slice(&frame[2..10]);
    let frame_unix_secs = u64::from_be_bytes(ts_bytes);
    let frame_bucket = frame_unix_secs / 60;
    let now_bucket = now_unix_secs / 60;
    if frame_bucket.abs_diff(now_bucket) > 1 {
        return false;
    }
    let expected = compute_tunnel_hmac(auth_key, client_endpoint_id, host_endpoint_id, frame_bucket);
    bool::from(frame[10..42].ct_eq(&expected))
}

/// Generate a cryptographically random 125-bit Base32 workspace key
/// (`XXXXX-XXXXX-XXXXX-XXXXX-XXXXX`), matching FastDesk Desktop.
pub fn generate_passphrase() -> String {
    const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let mut rng = OsRng;
    let mut chars = Vec::with_capacity(25);
    for _ in 0..25 {
        let idx = (rng.next_u32() as usize) % ALPHABET.len();
        chars.push(ALPHABET[idx] as char);
    }
    chars
        .chunks(5)
        .map(|chunk| chunk.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
#[path = "../../../../crates/workspace-kdf/tests/fixtures/conformance.rs"]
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
            Ok((
                keys.namespace_id().into(),
                *keys.meta_key(),
                *keys.auth_key(),
            ))
        },
        |uri| {
            let p = parse_qr_uri(uri)?;
            fastdesk_workspace_kdf::pairing_version(p.v, p.kdf_v)
        },
    );
}

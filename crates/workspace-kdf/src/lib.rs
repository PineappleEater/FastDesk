//! Local workspace credentials. No KDF selection takes place on the network.
mod argon;

use sha2::{Digest, Sha256};
use std::sync::Mutex;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

pub const V1: u8 = 1;
pub const V2: u8 = 2;
pub const KDF_SALT: &[u8] = b"fastdesk-zk-workspace-v1";
pub const KDF_ITERATIONS: u32 = 100_000;

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct WorkspaceKeys {
    pub namespace_id: String,
    pub namespace_bytes: [u8; 32],
    pub meta_key: [u8; 32],
    pub auth_key: [u8; 32],
}

impl std::fmt::Debug for WorkspaceKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceKeys").finish_non_exhaustive()
    }
}

/// A QR is an offline invitation, before any Core hello. A schema version is
/// mandatory. If a KDF is explicitly specified it may never contradict it.
pub fn pairing_version(schema: u32, kdf: Option<u8>) -> Result<u8, String> {
    match (schema, kdf) {
        (1, None | Some(V1)) => Ok(V1),
        (2, None | Some(V2)) => Ok(V2),
        _ => Err("unsupported or conflicting workspace pairing version".into()),
    }
}

pub fn derive_workspace_keys(passphrase: &str) -> Result<WorkspaceKeys, String> {
    derive(passphrase.trim().as_bytes(), V1)
}

pub fn derive_workspace_keys_v2(passphrase: &str) -> Result<WorkspaceKeys, String> {
    derive(passphrase.trim().as_bytes(), V2)
}

fn derive(pass: &[u8], version: u8) -> Result<WorkspaceKeys, String> {
    if pass.is_empty() {
        return Err("workspace passphrase is empty".into());
    }
    let master = match version {
        V1 => {
            let mut master = Zeroizing::new([0; 64]);
            pbkdf2::pbkdf2_hmac::<Sha256>(pass, KDF_SALT, KDF_ITERATIONS, &mut master[..]);
            master
        }
        V2 => argon::derive_master(pass, 32 * 1024, 3, 1)?,
        _ => return Err("unsupported workspace KDF version".into()),
    };
    let key =
        |domain: &str| blake3::derive_key(&format!("fastdesk/v{version}/{domain}"), &master[..]);
    let namespace_bytes = key("namespace");
    Ok(WorkspaceKeys {
        namespace_id: hex::encode(namespace_bytes),
        namespace_bytes,
        meta_key: key("meta"),
        auth_key: key("tunnel-auth"),
    })
}

#[derive(Zeroize, ZeroizeOnDrop)]
struct Entry {
    version: u8,
    fingerprint: [u8; 32],
    keys: WorkspaceKeys,
}

// One active workspace per process. Serialize cache misses on blocking workers
// so simultaneous LAN, rendezvous and stream starts use only one memory matrix.
static CACHE: Mutex<Option<Entry>> = Mutex::new(None);

fn cached(
    slot: &Mutex<Option<Entry>>,
    passphrase: &str,
    version: u8,
) -> Result<WorkspaceKeys, String> {
    let pass = passphrase.trim().as_bytes();
    let fingerprint = Zeroizing::new(<[u8; 32]>::from(Sha256::digest(pass)));
    let mut current = slot.lock().map_err(|_| "workspace key cache unavailable")?;
    if let Some(hit) = current.as_ref() {
        if hit.version == version && hit.fingerprint == *fingerprint {
            return Ok(hit.keys.clone());
        }
    }
    *current = None;
    let keys = derive(pass, version)?;
    *current = Some(Entry {
        version,
        fingerprint: *fingerprint,
        keys: keys.clone(),
    });
    Ok(keys)
}

pub async fn workspace_keys(passphrase: &str, version: u8) -> Result<WorkspaceKeys, String> {
    let pass = Zeroizing::new(passphrase.to_owned());
    tokio::task::spawn_blocking(move || cached(&CACHE, &pass, version))
        .await
        .map_err(|_| "workspace key worker failed".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_tracks_trimmed_passphrase_and_version_and_rejects_unknowns() {
        let cache = Mutex::new(None);
        let first = cached(&cache, " synthetic ", V2).unwrap();
        let ptr = || {
            cache
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .keys
                .namespace_id
                .as_ptr()
        };
        let before = ptr();
        let second = cached(&cache, "synthetic", V2).unwrap();
        assert_eq!(before, ptr());
        assert_eq!(first.auth_key, second.auth_key);
        assert_ne!(
            first.auth_key,
            cached(&cache, "changed", V2).unwrap().auth_key
        );
        assert_ne!(
            first.auth_key,
            cached(&cache, "synthetic", V1).unwrap().auth_key
        );
        assert!(cached(&cache, "synthetic", 3).is_err());
        assert!(cache.lock().unwrap().is_none());
        assert!(cached(&cache, "  ", V2).is_err());
        assert!(!format!("{first:?}").contains(&first.namespace_id));
    }
}

//! Zero-knowledge encrypted LAN mDNS discovery (`_fastdesk._udp.local.`).
//!
//! Matches `crates/p2p/src/lan.rs` byte-for-byte:
//! - Service type: `_fastdesk._udp.local.`
//! - TXT record `ns`: first 16 hex chars of `keys.namespace_id()`
//! - TXT records `c0..cN`: 180-byte chunks of base64 ChaCha20Poly1305 ciphertext
//! - Decrypts via `crypto::decrypt_announcement_json`
//! - Merges resolved LAN IPv4/IPv6 addresses + inherited port into `direct_addrs`
//! - Preserves `mac_addrs` for Wake-on-LAN

use crate::crypto::{
    decrypt_announcement_json, derive_workspace_keys, encrypt_announcement_json,
    DeviceAnnouncement, WorkspaceKeys,
};
use crate::rendezvous::{peer_from_announcement, DiscoveredPeer};
use mdns_sd::{ServiceDaemon, ServiceEvent, TxtProperties};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const SERVICE_TYPE: &str = "_fastdesk._udp.local.";
pub const TXT_CHUNK_SIZE: usize = 180;

pub fn split_txt_chunks(b64: &str) -> Vec<(String, String)> {
    b64.as_bytes()
        .chunks(TXT_CHUNK_SIZE)
        .enumerate()
        .map(|(i, c)| (format!("c{i}"), String::from_utf8_lossy(c).into_owned()))
        .collect()
}

pub fn build_txt_properties(
    keys: &WorkspaceKeys,
    ann: &DeviceAnnouncement,
) -> Result<Vec<(String, String)>, String> {
    let ns_prefix: String = keys.namespace_id().chars().take(16).collect();
    let ct = encrypt_announcement_json(keys.meta_key(), ann)?;
    let mut props: Vec<(String, String)> = vec![("ns".into(), ns_prefix)];
    props.extend(split_txt_chunks(&ct));
    Ok(props)
}

pub fn join_txt_chunks_from_pairs<'a, I>(pairs: I) -> Option<(String, String)>
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let mut ns: Option<String> = None;
    let mut chunks: Vec<(usize, String)> = Vec::new();
    for (k, v) in pairs {
        if k == "ns" {
            ns = Some(v.to_string());
        } else if let Some(idx_str) = k.strip_prefix('c') {
            if let Ok(idx) = idx_str.parse::<usize>() {
                chunks.push((idx, v.to_string()));
            }
        }
    }
    let ns = ns?;
    if chunks.is_empty() {
        return None;
    }
    chunks.sort_by_key(|(idx, _)| *idx);
    let mut joined = String::new();
    for (_, part) in chunks {
        joined.push_str(&part);
    }
    Some((ns, joined))
}

pub fn join_txt_chunks(props: &TxtProperties) -> Option<(String, String)> {
    let ns = props.get_property_val_str("ns")?.to_string();
    let mut chunks: Vec<(usize, String)> = Vec::new();
    for p in props.iter() {
        if let Some(idx_str) = p.key().strip_prefix('c') {
            if let Ok(idx) = idx_str.parse::<usize>() {
                chunks.push((idx, p.val_str().to_string()));
            }
        }
    }
    if chunks.is_empty() {
        return None;
    }
    chunks.sort_by_key(|(idx, _)| *idx);
    let mut joined = String::new();
    for (_, part) in chunks {
        joined.push_str(&part);
    }
    Some((ns, joined))
}

pub fn decode_txt_announcement<'a, I>(
    keys: &WorkspaceKeys,
    pairs: I,
) -> Option<DeviceAnnouncement>
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let ns_prefix: String = keys.namespace_id().chars().take(16).collect();
    let (ns, ct) = join_txt_chunks_from_pairs(pairs)?;
    if ns != ns_prefix {
        return None;
    }
    decrypt_announcement_json(keys.meta_key(), &ct).ok()
}

/// Merge mDNS-resolved LAN IP addresses into `ann.direct_addrs`, preferring IPv4 first,
/// deduplicating by exact `IpAddr`, and inheriting the peer's advertised iroh UDP port
/// (falling back to `fallback_port` only when `ann.direct_addrs` had no non-zero port).
pub fn merge_resolved_addrs(
    ann: &mut DeviceAnnouncement,
    resolved_ips: &[IpAddr],
    fallback_port: u16,
) {
    let inherited_port = ann
        .direct_addrs
        .iter()
        .filter_map(|a| a.parse::<SocketAddr>().ok())
        .map(|sa| sa.port())
        .find(|&p| p != 0)
        .unwrap_or(fallback_port);

    // Process IPv4 addresses first so direct LAN IPv4 candidates stay prioritized
    let mut ordered: Vec<IpAddr> = resolved_ips
        .iter()
        .copied()
        .filter(|ip| ip.is_ipv4() && !ip.is_unspecified() && !ip.is_multicast())
        .collect();
    ordered.extend(
        resolved_ips
            .iter()
            .copied()
            .filter(|ip| ip.is_ipv6() && !ip.is_unspecified() && !ip.is_multicast()),
    );

    for found_ip in ordered {
        let already = ann.direct_addrs.iter().any(|a| {
            if let Ok(sa) = a.parse::<SocketAddr>() {
                sa.ip() == found_ip
            } else {
                a.trim_matches(['[', ']'])
                    .parse::<IpAddr>()
                    .map(|ip| ip == found_ip)
                    .unwrap_or(false)
            }
        });
        if !already {
            let formatted = if found_ip.is_ipv6() {
                format!("[{found_ip}]:{inherited_port}")
            } else {
                format!("{found_ip}:{inherited_port}")
            };
            ann.direct_addrs.push(formatted);
        }
    }
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Perform a one-shot encrypted LAN mDNS scan on `_fastdesk._udp.local.` for up to `timeout_ms`.
///
/// Only peers matching `passphrase`'s 16-char namespace prefix AND passing ChaCha20Poly1305 AEAD
/// decryption are returned; peers from other workspaces are silently ignored.
pub fn discover_lan_peers(
    passphrase: &str,
    self_device_id: &str,
    timeout_ms: u64,
) -> Result<Vec<DiscoveredPeer>, String> {
    let keys = derive_workspace_keys(passphrase)?;
    discover_with_keys(&keys, self_device_id, timeout_ms)
}

pub(crate) fn discover_with_keys(
    keys: &WorkspaceKeys,
    self_device_id: &str,
    timeout_ms: u64,
) -> Result<Vec<DiscoveredPeer>, String> {
    let ns_prefix: String = keys.namespace_id().chars().take(16).collect();
    let meta_key = *keys.meta_key();
    let self_id = self_device_id.trim();

    let wait_ms = if timeout_ms == 0 {
        1500
    } else {
        timeout_ms.clamp(100, 15_000)
    };

    let daemon = ServiceDaemon::new().map_err(|e| format!("mdns daemon start: {e}"))?;
    let rx = daemon
        .browse(SERVICE_TYPE)
        .map_err(|e| format!("mdns browse: {e}"))?;

    let deadline = Instant::now() + Duration::from_millis(wait_ms);
    let mut found: HashMap<String, DiscoveredPeer> = HashMap::new();

    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let rem = deadline.saturating_duration_since(now);
        match rx.recv_timeout(rem) {
            Ok(ServiceEvent::ServiceResolved(resolved)) => {
                if let Some((ns, ct)) = join_txt_chunks(resolved.get_properties()) {
                    if ns == ns_prefix {
                        if let Ok(mut ann) = decrypt_announcement_json(&meta_key, &ct) {
                            if !self_id.is_empty() && ann.device_id.eq_ignore_ascii_case(self_id) {
                                continue;
                            }
                            let ips: Vec<IpAddr> = resolved
                                .get_addresses()
                                .iter()
                                .map(|a| a.to_ip_addr())
                                .collect();
                            merge_resolved_addrs(&mut ann, &ips, resolved.get_port());
                            let dev_id = ann.device_id.clone();
                            let peer = peer_from_announcement(ann, current_unix_secs(), true);
                            found.insert(dev_id, peer);
                        }
                    }
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }

    let _ = daemon.stop_browse(SERVICE_TYPE);
    if let Ok(shutdown_rx) = daemon.shutdown() {
        let _ = shutdown_rx.recv_timeout(Duration::from_millis(150));
    }

    let mut peers: Vec<DiscoveredPeer> = found.into_values().collect();
    peers.sort_by(|a, b| a.hostname.cmp(&b.hostname));
    Ok(peers)
}

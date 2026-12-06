use crate::crypto::{DeviceAnnouncement, WorkspaceKeys};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DEFAULT_ANNOUNCE_TTL_SECS: u64 = 90;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnounceBody {
    pub device_id: String,
    pub ciphertext_b64: String,
    pub ttl_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlindedPeerRecord {
    pub device_id: String,
    pub ciphertext_b64: String,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeersResponse {
    pub peers: Vec<BlindedPeerRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredPeer {
    pub device_id: String,
    pub hostname: String,
    pub os: String,
    pub endpoint_id: String,
    pub direct_addrs: Vec<String>,
    pub relay_url: String,
    pub media_port: u16,
    pub sidecar_port: u16,
    pub codec_summary: String,
    pub ssh_user: String,
    pub updated_at: u64,
    pub online: bool,
    pub link_mode: String,
    pub rtt_ms: Option<u32>,
}

pub fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("create http client: {e}"))
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn classify_announced_link(direct_addrs: &[String], relay_url: &str, online: bool) -> String {
    if !online {
        return "offline".into();
    }
    let mut has_public = false;
    for raw in direct_addrs {
        let ip_opt = raw
            .parse::<SocketAddr>()
            .map(|sa| sa.ip())
            .ok()
            .or_else(|| raw.trim_matches(['[', ']']).parse::<IpAddr>().ok());
        if let Some(ip) = ip_opt {
            match ip {
                IpAddr::V4(v4) => {
                    if v4.is_private() || v4.is_loopback() || v4.is_link_local() {
                        return "lan".into();
                    }
                    // CGNAT 100.64.0.0/10 or routed institutional networks
                    let octets = v4.octets();
                    if octets[0] == 100 && (64..=127).contains(&octets[1]) {
                        return "campus".into();
                    }
                    has_public = true;
                }
                IpAddr::V6(v6) => {
                    if v6.is_loopback() {
                        return "lan".into();
                    }
                    has_public = true;
                }
            }
        }
    }
    if has_public {
        "direct".into()
    } else if !relay_url.trim().is_empty() {
        "relay".into()
    } else {
        "direct".into()
    }
}

pub async fn announce_self(
    rendezvous_url: &str,
    invite_code: &str,
    keys: &WorkspaceKeys,
    announcement: &DeviceAnnouncement,
    ttl_secs: Option<u64>,
) -> Result<(), String> {
    let base = rendezvous_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("rendezvous_url cannot be empty".into());
    }
    let ciphertext_b64 = keys.encrypt_announcement(announcement)?;
    let body = AnnounceBody {
        device_id: announcement.device_id.clone(),
        ciphertext_b64,
        ttl_secs: ttl_secs.unwrap_or(DEFAULT_ANNOUNCE_TTL_SECS),
    };
    let url = format!("{base}/v1/rooms/{}/announce", keys.namespace_id());
    let client = build_http_client(8)?;
    let resp = client
        .post(&url)
        .header("X-Invite-Code", invite_code.trim())
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("POST {url} failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("rendezvous announce failed ({status}): {text}"));
    }
    Ok(())
}

pub async fn fetch_peers(
    rendezvous_url: &str,
    invite_code: &str,
    keys: &WorkspaceKeys,
    self_device_id: Option<&str>,
) -> Result<Vec<DiscoveredPeer>, String> {
    let base = rendezvous_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("rendezvous_url cannot be empty".into());
    }
    let url = format!("{base}/v1/rooms/{}/peers", keys.namespace_id());
    let client = build_http_client(8)?;
    let resp = client
        .get(&url)
        .header("X-Invite-Code", invite_code.trim())
        .send()
        .await
        .map_err(|e| format!("GET {url} failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("rendezvous peers failed ({status}): {text}"));
    }

    let parsed: PeersResponse = resp
        .json()
        .await
        .map_err(|e| format!("parse rendezvous peers JSON: {e}"))?;

    let now = current_unix_secs();
    let mut out = Vec::new();
    for rec in parsed.peers {
        if let Some(self_id) = self_device_id {
            if !self_id.is_empty() && rec.device_id.eq_ignore_ascii_case(self_id) {
                continue;
            }
        }
        let Ok(ann) = keys.decrypt_announcement(&rec.ciphertext_b64) else {
            // Silently ignore announcements encrypted with a different workspace key
            continue;
        };
        let online = rec.updated_at == 0 || now.saturating_sub(rec.updated_at) <= 180;
        let link_mode = classify_announced_link(&ann.direct_addrs, &ann.relay_url, online);
        out.push(DiscoveredPeer {
            device_id: ann.device_id,
            hostname: ann.hostname,
            os: ann.os,
            endpoint_id: ann.endpoint_id,
            direct_addrs: ann.direct_addrs,
            relay_url: ann.relay_url,
            media_port: ann.media_port,
            sidecar_port: ann.sidecar_port,
            codec_summary: ann.codec_summary,
            ssh_user: ann.ssh_user,
            updated_at: rec.updated_at,
            online,
            link_mode,
            rtt_ms: None,
        });
    }

    out.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.hostname.cmp(&b.hostname)));
    Ok(out)
}

use crate::crypto::{decrypt_meta, encrypt_meta, WorkspaceKeys};
use fastdesk_proto::DeviceAnnouncement;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EncryptedPeerRecord {
    pub device_id: String,
    pub ciphertext_b64: String,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct QuotaStatus {
    pub valid: bool,
    pub quota_limit_gb: u64,
    pub used_bytes: u64,
    pub limit_bytes: u64,
}

fn target_is_loopback(url: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .map(|h| h.eq_ignore_ascii_case("localhost") || h == "127.0.0.1" || h == "::1")
        .unwrap_or(false)
}

fn client_for(target_url: &str, proxy_url: Option<&reqwest::Url>) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(4));
    if let Some(pu) = proxy_url.filter(|_| !target_is_loopback(target_url)) {
        if let Ok(p) = reqwest::Proxy::all(pu.as_str()) {
            builder = builder.proxy(p);
        } else {
            builder = builder.no_proxy();
        }
    } else {
        builder = builder.no_proxy();
    }
    builder.build().map_err(|e| format!("http client: {e}"))
}

pub async fn announce_self(
    rendezvous_url: &str,
    invite_code: &str,
    keys: &WorkspaceKeys,
    info: &DeviceAnnouncement,
    ttl_secs: u64,
) -> Result<(), String> {
    announce_self_via(None, rendezvous_url, invite_code, keys, info, ttl_secs).await
}

pub async fn announce_self_via(
    proxy_url: Option<&reqwest::Url>,
    rendezvous_url: &str,
    invite_code: &str,
    keys: &WorkspaceKeys,
    info: &DeviceAnnouncement,
    ttl_secs: u64,
) -> Result<(), String> {
    let base = rendezvous_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("rendezvous_url is empty".into());
    }
    let ct = encrypt_meta(&keys.meta_key, info)?;
    let url = format!("{base}/v1/rooms/{}/announce", keys.namespace_id);
    let mut req = client_for(base, proxy_url)?.post(url).json(&json!({
        "device_id": info.device_id,
        "ciphertext_b64": ct,
        "ttl_secs": ttl_secs,
    }));
    if !invite_code.trim().is_empty() {
        req = req.header("X-Invite-Code", invite_code.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("rendezvous announce failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("rendezvous announce {code}: {body}"));
    }
    Ok(())
}

pub async fn fetch_workspace_peers(
    rendezvous_url: &str,
    invite_code: &str,
    keys: &WorkspaceKeys,
) -> Result<Vec<DeviceAnnouncement>, String> {
    fetch_workspace_peers_via(None, rendezvous_url, invite_code, keys).await
}

pub async fn fetch_workspace_peers_via(
    proxy_url: Option<&reqwest::Url>,
    rendezvous_url: &str,
    invite_code: &str,
    keys: &WorkspaceKeys,
) -> Result<Vec<DeviceAnnouncement>, String> {
    let base = rendezvous_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("{base}/v1/rooms/{}/peers", keys.namespace_id);
    let mut req = client_for(base, proxy_url)?.get(url);
    if !invite_code.trim().is_empty() {
        req = req.header("X-Invite-Code", invite_code.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("rendezvous peers failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("rendezvous peers {code}: {body}"));
    }
    let payload: Value = resp
        .json()
        .await
        .map_err(|e| format!("parse rendezvous peers json: {e}"))?;
    let records: Vec<EncryptedPeerRecord> = payload
        .get("peers")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let mut out = Vec::new();
    for rec in records {
        if let Ok(mut ann) = decrypt_meta::<DeviceAnnouncement>(&keys.meta_key, &rec.ciphertext_b64) {
            ann.updated_at = rec.updated_at;
            out.push(ann);
        }
    }
    Ok(out)
}

pub async fn verify_invite_and_quota(
    rendezvous_url: &str,
    invite_code: &str,
) -> Result<QuotaStatus, String> {
    verify_invite_and_quota_via(None, rendezvous_url, invite_code).await
}

pub async fn verify_invite_and_quota_via(
    proxy_url: Option<&reqwest::Url>,
    rendezvous_url: &str,
    invite_code: &str,
) -> Result<QuotaStatus, String> {
    let base = rendezvous_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("rendezvous_url is empty".into());
    }
    let mut req = client_for(base, proxy_url)?
        .post(format!("{base}/v1/invite/verify"))
        .json(&json!({ "invite_code": invite_code.trim() }));
    if !invite_code.trim().is_empty() {
        req = req.header("X-Invite-Code", invite_code.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("verify invite failed: {e}"))?;
    let v: Value = resp
        .json()
        .await
        .map_err(|e| format!("parse verify json: {e}"))?;
    Ok(QuotaStatus {
        valid: v.get("valid").and_then(|b| b.as_bool()).unwrap_or(false),
        quota_limit_gb: v.get("quota_limit_gb").and_then(|n| n.as_u64()).unwrap_or(0),
        used_bytes: v.get("used_bytes").and_then(|n| n.as_u64()).unwrap_or(0),
        limit_bytes: v.get("limit_bytes").and_then(|n| n.as_u64()).unwrap_or(0),
    })
}

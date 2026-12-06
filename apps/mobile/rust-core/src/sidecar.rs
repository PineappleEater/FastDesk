use crate::rendezvous::build_http_client;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreviewResponse {
    pub ok: bool,
    pub source: String,
    pub mime: String,
    pub data_base64: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClipboardPayload {
    pub kind: String,
    pub sha256: String,
    pub text: Option<String>,
    pub png_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClipboardGetResponse {
    pub changed: bool,
    pub payload: Option<ClipboardPayload>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteFileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified_ts: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteDirListing {
    pub ok: bool,
    pub current_dir: String,
    pub parent_dir: Option<String>,
    pub entries: Vec<RemoteFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UploadFileResponse {
    pub ok: bool,
    pub saved_path: String,
    pub bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SidecarHealth {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub version: String,
    #[serde(default, alias = "apollo_ready")]
    pub media_ready: Option<bool>,
    #[serde(default)]
    pub apollo_managed: bool,
    #[serde(default)]
    pub host_mode: bool,
    #[serde(default)]
    pub media_engine: String,
    #[serde(default)]
    pub media_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisplayScaleResponse {
    pub ok: bool,
    pub percent: u32,
    pub recommended: u32,
    pub available: Vec<u32>,
}

pub fn sidecar_base_url(host: &str, port: u16) -> String {
    format!("http://{host}:{port}")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

pub fn build_text_clipboard_payload(text: &str) -> ClipboardPayload {
    ClipboardPayload {
        kind: "text".into(),
        sha256: sha256_hex(text.as_bytes()),
        text: Some(text.to_string()),
        png_base64: None,
    }
}

pub fn build_png_clipboard_payload(png_bytes: &[u8]) -> ClipboardPayload {
    ClipboardPayload {
        kind: "image".into(),
        sha256: sha256_hex(png_bytes),
        text: None,
        png_base64: Some(STANDARD.encode(png_bytes)),
    }
}

fn apply_bearer(req: reqwest::RequestBuilder, trust_token: &str) -> reqwest::RequestBuilder {
    let tok = trust_token.trim();
    if tok.is_empty() {
        req
    } else {
        req.bearer_auth(tok)
    }
}

fn normalize_base(base_url: &str) -> Result<String, String> {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("sidecar base_url cannot be empty".into());
    }
    Ok(base.to_string())
}

pub async fn fetch_health(base_url: &str, trust_token: &str) -> Result<SidecarHealth, String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(4)?;
    let url = format!("{base}/v1/health");
    let resp = apply_bearer(client.get(&url), trust_token)
        .send()
        .await
        .map_err(|e| format!("GET /v1/health failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar /v1/health ({code}): {text}"));
    }
    resp.json::<SidecarHealth>()
        .await
        .map_err(|e| format!("parse /v1/health json: {e}"))
}

pub async fn fetch_preview(
    base_url: &str,
    trust_token: &str,
    refresh: bool,
    max_width: u32,
) -> Result<PreviewResponse, String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(10)?;
    let url = format!("{base}/v1/preview");
    let req = apply_bearer(client.get(&url), trust_token).query(&[
        ("refresh", if refresh { "true" } else { "false" }),
        ("max_width", &max_width.to_string()),
    ]);
    let resp = req.send().await.map_err(|e| format!("GET /v1/preview failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar /v1/preview ({code}): {text}"));
    }
    resp.json::<PreviewResponse>()
        .await
        .map_err(|e| format!("parse /v1/preview json: {e}"))
}

pub async fn get_clipboard(
    base_url: &str,
    trust_token: &str,
    since_sha: Option<&str>,
) -> Result<ClipboardGetResponse, String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(6)?;
    let url = format!("{base}/v1/clipboard");
    let mut req = apply_bearer(client.get(&url), trust_token);
    if let Some(sha) = since_sha.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.query(&[("since_sha", sha)]);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("GET /v1/clipboard failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar /v1/clipboard ({code}): {text}"));
    }
    resp.json::<ClipboardGetResponse>()
        .await
        .map_err(|e| format!("parse /v1/clipboard json: {e}"))
}

pub async fn push_clipboard(
    base_url: &str,
    trust_token: &str,
    payload: &ClipboardPayload,
) -> Result<String, String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(8)?;
    let url = format!("{base}/v1/clipboard");
    let resp = apply_bearer(client.post(&url), trust_token)
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("POST /v1/clipboard failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar POST /v1/clipboard ({code}): {text}"));
    }
    Ok(payload.sha256.clone())
}

pub async fn list_remote_files(
    base_url: &str,
    trust_token: &str,
    path: Option<&str>,
) -> Result<RemoteDirListing, String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(8)?;
    let url = format!("{base}/v1/files/list");
    let mut req = apply_bearer(client.get(&url), trust_token);
    if let Some(p) = path.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.query(&[("path", p)]);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("GET /v1/files/list failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar /v1/files/list ({code}): {text}"));
    }
    resp.json::<RemoteDirListing>()
        .await
        .map_err(|e| format!("parse /v1/files/list json: {e}"))
}

pub async fn upload_remote_file(
    base_url: &str,
    trust_token: &str,
    remote_dir: &str,
    filename: &str,
    bytes: Vec<u8>,
) -> Result<UploadFileResponse, String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(120)?;
    let url = format!("{base}/v1/files/upload");
    let dir = if remote_dir.trim().is_empty() {
        "::desktop"
    } else {
        remote_dir.trim()
    };
    let resp = apply_bearer(client.post(&url), trust_token)
        .query(&[("dir", dir), ("name", filename.trim())])
        .body(bytes)
        .send()
        .await
        .map_err(|e| format!("POST /v1/files/upload failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar /v1/files/upload ({code}): {text}"));
    }
    resp.json::<UploadFileResponse>()
        .await
        .map_err(|e| format!("parse /v1/files/upload json: {e}"))
}

pub async fn download_remote_file(
    base_url: &str,
    trust_token: &str,
    remote_path: &str,
) -> Result<Vec<u8>, String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(120)?;
    let url = format!("{base}/v1/files/download");
    let resp = apply_bearer(client.get(&url), trust_token)
        .query(&[("path", remote_path)])
        .send()
        .await
        .map_err(|e| format!("GET /v1/files/download failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar /v1/files/download ({code}): {text}"));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("read downloaded bytes: {e}"))?;
    Ok(bytes.to_vec())
}

pub async fn send_system_action(
    base_url: &str,
    trust_token: &str,
    action: &str,
    enabled: Option<bool>,
) -> Result<(), String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(6)?;
    let url = format!("{base}/v1/system-action");
    let resp = apply_bearer(client.post(&url), trust_token)
        .json(&json!({ "action": action, "enabled": enabled }))
        .send()
        .await
        .map_err(|e| format!("POST /v1/system-action failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar /v1/system-action ({code}): {text}"));
    }
    Ok(())
}

pub async fn set_privacy_screen(
    base_url: &str,
    trust_token: &str,
    enabled: bool,
) -> Result<(), String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(6)?;
    let url = format!("{base}/v1/privacy");
    let resp = apply_bearer(client.post(&url), trust_token)
        .json(&json!({ "enabled": enabled }))
        .send()
        .await
        .map_err(|e| format!("POST /v1/privacy failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar /v1/privacy ({code}): {text}"));
    }
    Ok(())
}

pub async fn get_display_scale(
    base_url: &str,
    trust_token: &str,
) -> Result<DisplayScaleResponse, String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(6)?;
    let url = format!("{base}/v1/display-scale");
    let resp = apply_bearer(client.get(&url), trust_token)
        .send()
        .await
        .map_err(|e| format!("GET /v1/display-scale failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar /v1/display-scale ({code}): {text}"));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("parse /v1/display-scale json: {e}"))?;
    parse_display_scale_value(&val)
}

pub async fn set_display_scale(
    base_url: &str,
    trust_token: &str,
    percent: u32,
) -> Result<DisplayScaleResponse, String> {
    let base = normalize_base(base_url)?;
    let client = build_http_client(6)?;
    let url = format!("{base}/v1/display-scale");
    let resp = apply_bearer(client.post(&url), trust_token)
        .json(&json!({ "percent": percent }))
        .send()
        .await
        .map_err(|e| format!("POST /v1/display-scale failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("sidecar POST /v1/display-scale ({code}): {text}"));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("parse POST /v1/display-scale json: {e}"))?;
    parse_display_scale_value(&val)
}

pub fn parse_display_scale_value(val: &Value) -> Result<DisplayScaleResponse, String> {
    serde_json::from_value::<DisplayScaleResponse>(val.clone())
        .map_err(|e| format!("invalid DisplayScaleResponse: {e}"))
}

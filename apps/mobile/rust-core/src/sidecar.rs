use crate::rendezvous::build_http_client;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

fn default_true() -> bool {
    true
}

fn build_sidecar_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("create sidecar http client: {e}"))
}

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

/// Send only to the Core session the user is viewing. An older host may
/// lack the capability, but a missing ACK is ambiguous and must not trigger
/// another write over HTTP.
pub(crate) async fn push_stream_clipboard_text(
    session_gen: u64,
    base_url: &str,
    trust_token: &str,
    text: &str,
) -> Result<&'static str, String> {
    if text.contains('\0') {
        return Err("clipboard text contains a NUL character".into());
    }
    if crate::core_client::core_push_clipboard_text(session_gen, text).await? {
        return Ok("core");
    }
    push_clipboard(base_url, trust_token, &build_text_clipboard_payload(text)).await?;
    Ok("sidecar")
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

/* =========================================================================
 * Sidecar v0.3.0: Shared Terminal, Unicode Input, Win11 Unlock & Remote WoL
 * ========================================================================= */

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalSessionInfo {
    #[serde(alias = "session_id")]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub shell: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub cols: u16,
    #[serde(default)]
    pub rows: u16,
    #[serde(default)]
    pub alive: bool,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default, alias = "created_at")]
    pub created_at_ms: u64,
    #[serde(default, alias = "last_activity_at")]
    pub last_activity_ms: u64,
    #[serde(default)]
    pub attached_clients: usize,
    #[serde(default)]
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalListResponse {
    #[serde(default = "default_true")]
    pub ok: bool,
    #[serde(default)]
    pub host_os: String,
    #[serde(default)]
    pub default_shell: String,
    #[serde(default)]
    pub available_shells: Vec<String>,
    #[serde(default)]
    pub sessions: Vec<TerminalSessionInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalCreateResponse {
    #[serde(default = "default_true")]
    pub ok: bool,
    pub session: TerminalSessionInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalOutputResponse {
    #[serde(default = "default_true")]
    pub ok: bool,
    #[serde(default)]
    pub data: String,
    #[serde(default)]
    pub data_b64: String,
    #[serde(default)]
    pub data_base64: String,
    #[serde(default)]
    pub next_offset: u64,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub alive: bool,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub cols: u16,
    #[serde(default)]
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UnlockDesktopResponse {
    #[serde(default = "default_true")]
    pub ok: bool,
    #[serde(default)]
    pub message: String,
}

fn build_terminal_session_url(
    base: &str,
    session_id: &str,
    suffix: Option<&str>,
) -> Result<String, String> {
    let sid = session_id.trim();
    if sid.is_empty() {
        return Err("terminal session_id cannot be empty".into());
    }
    let mut url = url::Url::parse(base).map_err(|e| format!("invalid sidecar base_url: {e}"))?;
    {
        let mut segs = url
            .path_segments_mut()
            .map_err(|_| "sidecar base_url cannot be a base".to_string())?;
        segs.pop_if_empty();
        segs.push("v1");
        segs.push("terminal");
        segs.push("sessions");
        segs.push(sid);
        if let Some(sub) = suffix {
            segs.push(sub);
        }
    }
    Ok(url.to_string())
}

fn extract_sidecar_error(status: reqwest::StatusCode, body: &str, endpoint: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = v.get("error").and_then(|e| e.as_str()) {
            return format!("sidecar {endpoint} ({status}): {msg}");
        }
    }
    format!("sidecar {endpoint} ({status}): {body}")
}

/// `GET /v1/terminal/sessions`
pub async fn terminal_list_sessions(
    base_url: &str,
    trust_token: &str,
) -> Result<TerminalListResponse, String> {
    let base = normalize_base(base_url)?;
    let client = build_sidecar_http_client(8)?;
    let url = format!("{base}/v1/terminal/sessions");
    let resp = apply_bearer(client.get(&url), trust_token)
        .send()
        .await
        .map_err(|e| format!("GET /v1/terminal/sessions failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_sidecar_error(status, &text, "/v1/terminal/sessions"));
    }
    let val: Value = serde_json::from_str(&text)
        .map_err(|e| format!("parse /v1/terminal/sessions json: {e}"))?;
    if val.is_array() {
        let sessions: Vec<TerminalSessionInfo> = serde_json::from_value(val)
            .map_err(|e| format!("parse terminal sessions array: {e}"))?;
        return Ok(TerminalListResponse {
            ok: true,
            host_os: String::new(),
            default_shell: String::new(),
            available_shells: Vec::new(),
            sessions,
        });
    }
    serde_json::from_value::<TerminalListResponse>(val)
        .map_err(|e| format!("parse TerminalListResponse: {e}"))
}

/// `POST /v1/terminal/sessions`
pub async fn terminal_create_session(
    base_url: &str,
    trust_token: &str,
    shell: Option<&str>,
    title: Option<&str>,
    cols: u16,
    rows: u16,
) -> Result<TerminalCreateResponse, String> {
    let base = normalize_base(base_url)?;
    let client = build_sidecar_http_client(10)?;
    let url = format!("{base}/v1/terminal/sessions");
    let eff_cols = if cols == 0 { 80 } else { cols.max(20) };
    let eff_rows = if rows == 0 { 24 } else { rows.max(5) };
    let mut body = serde_json::Map::new();
    if let Some(sh) = shell.map(str::trim).filter(|s| !s.is_empty()) {
        body.insert("shell".into(), Value::String(sh.to_string()));
    }
    if let Some(ti) = title.map(str::trim).filter(|s| !s.is_empty()) {
        body.insert("title".into(), Value::String(ti.to_string()));
    }
    body.insert("cols".into(), json!(eff_cols));
    body.insert("rows".into(), json!(eff_rows));

    let resp = apply_bearer(client.post(&url), trust_token)
        .json(&Value::Object(body))
        .send()
        .await
        .map_err(|e| format!("POST /v1/terminal/sessions failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_sidecar_error(
            status,
            &text,
            "POST /v1/terminal/sessions",
        ));
    }
    let val: Value = serde_json::from_str(&text)
        .map_err(|e| format!("parse POST /v1/terminal/sessions json: {e}"))?;
    let ok = val.get("ok").and_then(|v| v.as_bool()).unwrap_or(true);
    let session: TerminalSessionInfo = if let Some(nested) = val.get("session") {
        serde_json::from_value(nested.clone())
            .map_err(|e| format!("parse nested terminal session: {e}"))?
    } else {
        serde_json::from_value(val)
            .map_err(|e| format!("parse flattened terminal session: {e}"))?
    };
    Ok(TerminalCreateResponse { ok, session })
}

/// `POST /v1/terminal/sessions/{id}/input`
pub async fn terminal_send_input(
    base_url: &str,
    trust_token: &str,
    session_id: &str,
    data: &str,
) -> Result<Value, String> {
    let base = normalize_base(base_url)?;
    let client = build_sidecar_http_client(8)?;
    let url = build_terminal_session_url(&base, session_id, Some("input"))?;
    let resp = apply_bearer(client.post(&url), trust_token)
        .json(&json!({ "data": data }))
        .send()
        .await
        .map_err(|e| format!("POST /v1/terminal/sessions/{{id}}/input failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_sidecar_error(status, &text, "/v1/terminal/sessions/input"));
    }
    Ok(serde_json::from_str(&text).unwrap_or_else(|_| json!({ "ok": true })))
}

/// `POST /v1/terminal/sessions/{id}/resize`
pub async fn terminal_resize(
    base_url: &str,
    trust_token: &str,
    session_id: &str,
    cols: u16,
    rows: u16,
) -> Result<Value, String> {
    let base = normalize_base(base_url)?;
    let client = build_sidecar_http_client(6)?;
    let url = build_terminal_session_url(&base, session_id, Some("resize"))?;
    let resp = apply_bearer(client.post(&url), trust_token)
        .json(&json!({ "cols": cols.max(10), "rows": rows.max(4) }))
        .send()
        .await
        .map_err(|e| format!("POST /v1/terminal/sessions/{{id}}/resize failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_sidecar_error(status, &text, "/v1/terminal/sessions/resize"));
    }
    Ok(serde_json::from_str(&text).unwrap_or_else(|_| json!({ "ok": true })))
}

/// `GET /v1/terminal/sessions/{id}/output?offset={offset}`
/// Automatically populates both `data` (UTF-8 lossy) and `data_base64` regardless of
/// which encoding the remote sidecar returns.
pub async fn terminal_poll_output(
    base_url: &str,
    trust_token: &str,
    session_id: &str,
    offset: u64,
) -> Result<TerminalOutputResponse, String> {
    let base = normalize_base(base_url)?;
    let client = build_sidecar_http_client(10)?;
    let url = build_terminal_session_url(&base, session_id, Some("output"))?;
    let resp = apply_bearer(client.get(&url), trust_token)
        .query(&[("offset", offset.to_string())])
        .send()
        .await
        .map_err(|e| format!("GET /v1/terminal/sessions/{{id}}/output failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_sidecar_error(status, &text, "/v1/terminal/sessions/output"));
    }
    let mut parsed: TerminalOutputResponse = serde_json::from_str(&text)
        .map_err(|e| format!("parse /v1/terminal/sessions/output json: {e}"))?;
    let raw_b64 = if !parsed.data_b64.is_empty() {
        parsed.data_b64.clone()
    } else {
        parsed.data_base64.clone()
    };
    if !raw_b64.is_empty() {
        if parsed.data.is_empty() {
            let raw = STANDARD
                .decode(raw_b64.trim())
                .map_err(|e| format!("decode terminal output base64: {e}"))?;
            parsed.data = String::from_utf8_lossy(&raw).into_owned();
        }
        parsed.data_b64 = raw_b64.clone();
        parsed.data_base64 = raw_b64;
    } else if !parsed.data.is_empty() {
        let enc = STANDARD.encode(parsed.data.as_bytes());
        parsed.data_b64 = enc.clone();
        parsed.data_base64 = enc;
    }
    Ok(parsed)
}

/// `DELETE /v1/terminal/sessions/{id}`
pub async fn terminal_delete_session(
    base_url: &str,
    trust_token: &str,
    session_id: &str,
) -> Result<Value, String> {
    let base = normalize_base(base_url)?;
    let client = build_sidecar_http_client(8)?;
    let url = build_terminal_session_url(&base, session_id, None)?;
    let resp = apply_bearer(client.delete(&url), trust_token)
        .send()
        .await
        .map_err(|e| format!("DELETE /v1/terminal/sessions/{{id}} failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_sidecar_error(status, &text, "DELETE /v1/terminal/sessions"));
    }
    Ok(serde_json::from_str(&text).unwrap_or_else(|_| json!({ "ok": true })))
}

/// What a request to type text came to.
enum Typed {
    Yes(Value),
    /// The computer answered that it cannot, so asking again is pointless.
    Refused(String),
    /// The connection failed. The text may have been typed or not.
    Unknown,
}

/// How long a text waits for a connection that is coming back.
const TEXT_PATIENCE: Duration = Duration::from_secs(20);

/// `POST /v1/input/text`: types any text on the computer, such as Chinese or a dictated sentence.
/// A text that got lost with its connection is sent again. The id lets the computer type it once.
pub async fn sidecar_input_text(
    base_url: &str,
    trust_token: &str,
    text: &str,
) -> Result<Value, String> {
    let url = format!("{}/v1/input/text", normalize_base(base_url)?);
    let client = build_sidecar_http_client(8)?;
    let mut id = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut id);
    let body = json!({ "text": text, "id": hex::encode(id) });
    let deadline = tokio::time::Instant::now() + TEXT_PATIENCE;
    loop {
        match type_once(&client, &url, trust_token, &body).await {
            Typed::Yes(reply) => return Ok(reply),
            Typed::Refused(reason) => return Err(reason),
            Typed::Unknown => {}
        }
        // A computer with an older version would type a repeated text twice.
        loop {
            if tokio::time::Instant::now() >= deadline {
                return Err(TEXT_LOST.into());
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
            match types_once(&client, &url, trust_token).await {
                Some(true) => break,
                Some(false) => return Err(TEXT_LOST.into()),
                None => {}
            }
        }
    }
}

/// The apps say this in the language of the phone.
pub const TEXT_LOST: &str = "connection_lost";
pub const TEXT_BLOCKED: &str = "desktop_blocked";

async fn type_once(client: &reqwest::Client, url: &str, trust_token: &str, body: &Value) -> Typed {
    let Ok(reply) = apply_bearer(client.post(url), trust_token).json(body).send().await else {
        return Typed::Unknown;
    };
    let status = reply.status();
    let Ok(text) = reply.text().await else { return Typed::Unknown };
    if status.is_success() {
        return Typed::Yes(serde_json::from_str(&text).unwrap_or_else(|_| json!({ "ok": true })));
    }
    let reason = extract_sidecar_error(status, &text, "/v1/input/text");
    // Windows accepts no input for its lock screen and for programs that run as administrator.
    Typed::Refused(if reason.contains("SendInput failed") { TEXT_BLOCKED.into() } else { reason })
}

/// Whether the computer types a text with the same id only once. None while it cannot be reached.
async fn types_once(client: &reqwest::Client, url: &str, trust_token: &str) -> Option<bool> {
    let reply = apply_bearer(client.get(url), trust_token).send().await.ok()?;
    if !reply.status().is_success() {
        return Some(false);
    }
    let reply: Value = reply.json().await.ok()?;
    Some(reply["once"] == true)
}

/// `POST /v1/system/unlock` — unlock a locked Windows 11 desktop over authenticated Sidecar channel.
pub async fn sidecar_unlock_desktop(
    base_url: &str,
    trust_token: &str,
    password: &str,
) -> Result<UnlockDesktopResponse, String> {
    if password.is_empty() {
        return Err("unlock password cannot be empty".into());
    }
    let base = normalize_base(base_url)?;
    let client = build_sidecar_http_client(10)?;
    let url = format!("{base}/v1/system/unlock");
    let resp = apply_bearer(client.post(&url), trust_token)
        .json(&json!({ "password": password }))
        .send()
        .await
        .map_err(|e| format!("POST /v1/system/unlock failed: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_sidecar_error(status, &body, "/v1/system/unlock"));
    }
    let val: Value = serde_json::from_str(&body).unwrap_or_else(|_| json!({ "ok": true }));
    Ok(UnlockDesktopResponse {
        ok: val.get("ok").and_then(|v| v.as_bool()).unwrap_or(true),
        message: val
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("已解锁")
            .to_string(),
    })
}

/// `POST /v1/wol` — ask an online LAN Sidecar peer to broadcast Wake-on-LAN magic packets.
pub async fn sidecar_wol(
    base_url: &str,
    trust_token: &str,
    mac_addrs: &[String],
) -> Result<Value, String> {
    let cleaned: Vec<String> = mac_addrs
        .iter()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect();
    if cleaned.is_empty() {
        return Err("mac_addrs cannot be empty".into());
    }
    let base = normalize_base(base_url)?;
    let client = build_sidecar_http_client(8)?;
    let url = format!("{base}/v1/wol");
    let resp = apply_bearer(client.post(&url), trust_token)
        .json(&json!({ "mac_addrs": cleaned }))
        .send()
        .await
        .map_err(|e| format!("POST /v1/wol failed: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_sidecar_error(status, &body, "/v1/wol"));
    }
    Ok(serde_json::from_str(&body).unwrap_or_else(|_| json!({ "ok": true })))
}

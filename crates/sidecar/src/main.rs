use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use fastdesk_clipboard::{read_clipboard, write_clipboard, ClipboardPayload};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const APOLLO_FULL_PERM: u32 = 119_480_064;

#[derive(Debug, Clone, Deserialize)]
struct SidecarConfig {
    #[serde(default = "default_listen")]
    listen: String,
    trust_token: String,
    #[serde(default = "default_apollo_url")]
    apollo_web_url: String,
    #[serde(default = "default_apollo_user")]
    apollo_user: String,
    #[serde(default)]
    apollo_pass: String,
}

fn default_listen() -> String {
    "0.0.0.0:27995".into()
}
fn default_apollo_url() -> String {
    "https://127.0.0.1:27990".into()
}
fn default_apollo_user() -> String {
    "fastdesk".into()
}

struct SharedState {
    cfg: SidecarConfig,
    http: reqwest::Client,
    last_remote_clip_sha: Mutex<String>,
    apollo_cookie: tokio::sync::Mutex<Option<String>>,
}

async fn apollo_login(st: &SharedState) -> Result<String, String> {
    if st.cfg.apollo_pass.is_empty() {
        return Err("apollo local credentials not configured".into());
    }
    let url = format!("{}/api/login", st.cfg.apollo_web_url.trim_end_matches('/'));
    let resp = st
        .http
        .post(&url)
        .json(&json!({
            "username": st.cfg.apollo_user,
            "password": st.cfg.apollo_pass,
        }))
        .send()
        .await
        .map_err(|e| format!("apollo /api/login request failed: {e}"))?;

    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("apollo /api/login failed ({code}): {body}"));
    }

    let mut auth_cookie = None;
    for val in resp.headers().get_all(reqwest::header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            let first = s.split(';').next().unwrap_or("").trim();
            if first.starts_with("auth=") && first.len() > 5 {
                auth_cookie = Some(first.to_string());
                break;
            }
        }
    }

    let cookie = auth_cookie.ok_or_else(|| "apollo /api/login did not return Set-Cookie: auth=...".to_string())?;
    *st.apollo_cookie.lock().await = Some(cookie.clone());
    Ok(cookie)
}

async fn apollo_cookie(st: &SharedState, force_refresh: bool) -> Result<String, String> {
    if !force_refresh {
        if let Some(c) = st.apollo_cookie.lock().await.clone() {
            return Ok(c);
        }
    }
    apollo_login(st).await
}

async fn apollo_request(
    st: &SharedState,
    method: reqwest::Method,
    path: &str,
    body: Option<&Value>,
) -> Result<reqwest::Response, String> {
    let url = format!("{}{}", st.cfg.apollo_web_url.trim_end_matches('/'), path);
    for attempt in 0..2 {
        let cookie = apollo_cookie(st, attempt > 0).await?;
        let mut req = st.http.request(method.clone(), &url).header("Cookie", &cookie);
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("apollo {path} request failed: {e}"))?;
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED && attempt == 0 {
            *st.apollo_cookie.lock().await = None;
            continue;
        }
        return Ok(resp);
    }
    Err(format!("apollo {path} unauthorized after re-login"))
}

fn config_path() -> PathBuf {
    if let Ok(p) = std::env::var("FASTDESK_SIDECAR_CONFIG") {
        return PathBuf::from(p);
    }
    #[cfg(target_os = "windows")]
    {
        let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
        PathBuf::from(pd).join("FastDesk").join("sidecar.json")
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        PathBuf::from(home)
            .join("Library/Application Support/FastDesk/sidecar.json")
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn check_auth(headers: &HeaderMap, expected_token: &str) -> Result<(), (StatusCode, Json<Value>)> {
    let Some(val) = headers.get("authorization").and_then(|v| v.to_str().ok()) else {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "missing Authorization header" })),
        ));
    };
    let Some(tok) = val.strip_prefix("Bearer ") else {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "expected Bearer token" })),
        ));
    };
    if !constant_time_eq(tok.trim().as_bytes(), expected_token.trim().as_bytes()) {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid trust token" })),
        ));
    }
    Ok(())
}

async fn health(State(st): State<Arc<SharedState>>) -> Json<Value> {
    let hostname = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "FastDeskHost".into());
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "hostname": hostname,
        "apollo_managed": !st.cfg.apollo_pass.is_empty(),
    }))
}

#[derive(Deserialize)]
struct AutoPairReq {
    pin: String,
    device_name: String,
}

async fn auto_pair(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<AutoPairReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    if st.cfg.apollo_pass.is_empty() {
        return Err((
            StatusCode::PRECONDITION_FAILED,
            Json(json!({ "error": "apollo local credentials not configured" })),
        ));
    }

    let payload = json!({
        "pin": req.pin,
        "name": req.device_name,
    });
    let resp = apollo_request(&st, reqwest::Method::POST, "/api/pin", Some(&payload))
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))))?;

    let status_ok = resp.status().is_success();
    let body = resp.text().await.unwrap_or_default();
    if !status_ok {
        return Err((
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("apollo /api/pin rejected: {body}") })),
        ));
    }
    if let Ok(val) = serde_json::from_str::<Value>(&body) {
        if val.get("status").and_then(|v| v.as_bool()) == Some(false) {
            return Err((
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": format!("apollo /api/pin returned status=false: {body}") })),
            ));
        }
    }
    Ok(Json(json!({ "ok": true, "apollo_response": body })))
}

#[derive(Deserialize)]
struct GrantPermReq {
    device_name: String,
    #[serde(default = "default_true")]
    always_virtual: bool,
}
fn default_true() -> bool {
    true
}

async fn grant_full_perm(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<GrantPermReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    // Retry briefly while Apollo persists the newly paired client
    for _ in 0..10 {
        if let Ok(resp) = apollo_request(&st, reqwest::Method::GET, "/api/clients/list", None).await
        {
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(arr) = val.get("named_certs").and_then(|v| v.as_array()) {
                    if let Some(client) = arr.iter().rev().find(|c| {
                        c.get("name")
                            .and_then(|n| n.as_str())
                            .map(|n| n.eq_ignore_ascii_case(&req.device_name))
                            .unwrap_or(false)
                    }) {
                        if let Some(uuid) = client.get("uuid").and_then(|u| u.as_str()) {
                            let upd_body = json!({
                                "uuid": uuid,
                                "name": req.device_name,
                                "display_mode": "",
                                "perm": APOLLO_FULL_PERM,
                                "enable_legacy_ordering": true,
                                "allow_client_commands": true,
                                "always_use_virtual_display": req.always_virtual,
                                "do": [],
                                "undo": []
                            });
                            let upd = apollo_request(
                                &st,
                                reqwest::Method::POST,
                                "/api/clients/update",
                                Some(&upd_body),
                            )
                            .await;
                            if let Ok(r) = upd {
                                if r.status().is_success() {
                                    let body = r.json::<Value>().await.unwrap_or_default();
                                    if body.get("status").and_then(|v| v.as_bool()) != Some(false) {
                                        return Ok(Json(json!({
                                            "ok": true,
                                            "uuid": uuid,
                                            "perm": APOLLO_FULL_PERM
                                        })));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    Err((
        StatusCode::NOT_FOUND,
        Json(json!({ "error": format!("client '{}' not found in Apollo list", req.device_name) })),
    ))
}

#[derive(Deserialize)]
struct ClipQuery {
    since_sha: Option<String>,
}

#[derive(Serialize)]
struct ClipGetResp {
    changed: bool,
    payload: Option<ClipboardPayload>,
}

async fn get_clipboard(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Query(q): Query<ClipQuery>,
) -> Result<Json<ClipGetResp>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    let last_remote = st.last_remote_clip_sha.lock().unwrap().clone();
    let payload = tokio::task::spawn_blocking(read_clipboard)
        .await
        .ok()
        .flatten();

    if let Some(p) = payload {
        if q.since_sha.as_deref() == Some(p.sha256.as_str()) || p.sha256 == last_remote {
            return Ok(Json(ClipGetResp {
                changed: false,
                payload: None,
            }));
        }
        return Ok(Json(ClipGetResp {
            changed: true,
            payload: Some(p),
        }));
    }
    Ok(Json(ClipGetResp {
        changed: false,
        payload: None,
    }))
}

async fn set_clipboard(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(payload): Json<ClipboardPayload>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    let sha = payload.sha256.clone();
    let res = tokio::task::spawn_blocking(move || write_clipboard(&payload))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
        })?;
    match res {
        Ok(()) => {
            *st.last_remote_clip_sha.lock().unwrap() = sha.clone();
            Ok(Json(json!({ "ok": true, "sha256": sha })))
        }
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e })),
        )),
    }
}

#[derive(Deserialize)]
struct PrivacyReq {
    enabled: bool,
}

async fn set_privacy(
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(req): Json<PrivacyReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_auth(&headers, &st.cfg.trust_token)?;
    // Safe merge: Apollo's POST /api/config overwrites sunshine.conf with all keys provided,
    // so always GET current config first, strip read-only metadata, and update only dd_configuration_option.
    let mode = if req.enabled {
        "ensure_only_display"
    } else {
        "ensure_primary"
    };
    let get_resp = apollo_request(&st, reqwest::Method::GET, "/api/config", None)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))))?;
    let mut cfg_val = get_resp.json::<Value>().await.map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("parse apollo /api/config failed: {e}") })),
        )
    })?;
    let Some(obj) = cfg_val.as_object_mut() else {
        return Err((
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": "apollo /api/config did not return JSON object" })),
        ));
    };
    for meta_key in ["status", "platform", "version", "vdisplayStatus"] {
        obj.remove(meta_key);
    }
    obj.insert(
        "dd_configuration_option".into(),
        Value::String(mode.into()),
    );
    let save_resp = apollo_request(&st, reqwest::Method::POST, "/api/config", Some(&cfg_val))
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))))?;
    if !save_resp.status().is_success() {
        let body = save_resp.text().await.unwrap_or_default();
        return Err((
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("apollo saveConfig failed: {body}") })),
        ));
    }
    Ok(Json(json!({ "ok": true, "dd_configuration_option": mode })))
}

#[tokio::main]
async fn main() {
    let path = config_path();
    let raw = fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!("Failed to read FastDesk sidecar config at {}: {e}", path.display());
        std::process::exit(1);
    });
    let cfg: SidecarConfig = serde_json::from_str(&raw).unwrap_or_else(|e| {
        eprintln!("Invalid sidecar.json: {e}");
        std::process::exit(1);
    });

    let listen_addr: SocketAddr = cfg.listen.parse().expect("invalid listen address");
    let http = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("build reqwest client");

    let state = Arc::new(SharedState {
        cfg,
        http,
        last_remote_clip_sha: Mutex::new(String::new()),
        apollo_cookie: tokio::sync::Mutex::new(None),
    });

    let app = Router::new()
        .route("/v1/health", get(health))
        .route("/v1/auto-pair", post(auto_pair))
        .route("/v1/grant-full-perm", post(grant_full_perm))
        .route("/v1/clipboard", get(get_clipboard).post(set_clipboard))
        .route("/v1/privacy", post(set_privacy))
        .with_state(state);

    println!("FastDesk Sidecar listening on http://{listen_addr}");
    let listener = tokio::net::TcpListener::bind(listen_addr)
        .await
        .expect("bind sidecar port");
    axum::serve(listener, app).await.expect("serve sidecar");
}

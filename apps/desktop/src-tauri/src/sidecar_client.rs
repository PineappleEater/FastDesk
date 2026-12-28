use fastdesk_clipboard::{
    clipboard_change_seq, read_clipboard_raw, write_clipboard_with_receipt, ClipboardPayload,
};
use fastdesk_moonlight_client::{generate_pin, pair_with_host_auto};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static DOWNLOAD_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn load_trust_token() -> Option<String> {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let path = base.join("FastDesk").join("trust_token.txt");
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn load_trust_token_or_placeholder() -> String {
    // When running via zero-knowledge P2P tunnel, the host sidecar process injects its own
    // local X-FastDesk-Token after validating Stream #0 Workspace HMAC.
    load_trust_token().unwrap_or_else(|| "workspace-tunneled".to_string())
}

fn format_host_port(ip: &str, port: u16) -> String {
    let clean = ip.trim().trim_matches(&['[', ']'][..]);
    if clean.contains(':') {
        format!("[{clean}]:{port}")
    } else {
        format!("{clean}:{port}")
    }
}

fn sidecar_url(ip: &str, port: u16, path: &str) -> String {
    format!("http://{}{path}", format_host_port(ip, port))
}

fn build_http(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        // Disable keep-alive pooling: P2P Sidecar tunnel forces Connection: close per HTTP request,
        // so pooling idle loopback sockets risks reusing half-closed TCP connections.
        .pool_max_idle_per_host(0)
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("http client: {e}"))
}

#[cfg(target_os = "macos")]
pub async fn insert_text(
    ip: &str,
    port: u16,
    text: &str,
    windows: bool,
    current: impl Fn() -> bool,
) -> Result<(), String> {
    let client = build_http(3)?;
    let url = sidecar_url(ip, port, "/v1/input/text");
    let token = load_trust_token_or_placeholder();
    let (client, url, token) = (&client, url.as_str(), token.as_str());
    send_text_parts(text, windows, current, |part| async move {
        let body = client
            .post(url)
            .header("X-FastDesk-Token", token)
            .json(&json!({"text": part}))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|_| "Text input failed")?
            .json::<Value>()
            .await
            .map_err(|_| "Invalid text response")?;
        if body["ok"] != true
            || body["chars"]
                .as_u64()
                .is_some_and(|n| n != part.chars().count() as u64)
        {
            return Err("Text input rejected".into());
        }
        Ok(())
    })
    .await
}

// On deployed Windows hosts a fast burst of VK_PACKET events can repeat
// the last character in Notepad. Keep each Unicode scalar intact, including
// supplementary characters. No clipboard writes and no replay after an error.
#[cfg(target_os = "macos")]
async fn send_text_parts<'a, Fut>(
    mut rest: &'a str,
    windows: bool,
    current: impl Fn() -> bool,
    mut send: impl FnMut(&'a str) -> Fut,
) -> Result<(), String>
where
    Fut: std::future::Future<Output = Result<(), String>>,
{
    while !rest.is_empty() {
        if !current() {
            break;
        }
        let n = if windows {
            rest.chars().next().unwrap().len_utf8()
        } else {
            rest.len()
        };
        let (part, tail) = rest.split_at(n);
        send(part).await?;
        rest = tail;
        if !rest.is_empty() {
            // Count from the acknowledgement. A slow uplink can otherwise
            // consume the whole gap before either event reaches Windows.
            // The reply acknowledges SendInput, not consumption by the
            // focused editor. Supplementary characters take two UTF-16
            // units. Give the editor time to finish that pair before it
            // receives the next VK_PACKET (e.g. digits after an emoji).
            let gap = if part.len() == 4 || part == "\u{fe0f}" {
                Duration::from_millis(180)
            } else {
                Duration::from_millis(16)
            };
            tokio::time::sleep(gap).await;
        }
    }
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
mod text_tests {
    use super::send_text_parts;
    use std::future::ready;

    #[tokio::test]
    async fn windows_paces_scalars_and_other_hosts_keep_one_request() {
        let mixed = "FastDesk + Codex  |  Windows 远控测试  |  2026-12-21 📝";
        for windows in [true, false] {
            let mut parts = Vec::new();
            send_text_parts(
                mixed,
                windows,
                || true,
                |part| {
                    parts.push(part);
                    ready(Ok(()))
                },
            )
            .await
            .unwrap();
            assert_eq!(parts.concat(), mixed);
            assert_eq!(parts.len(), if windows { mixed.chars().count() } else { 1 });
        }
    }

    #[tokio::test]
    async fn a_delayed_response_cannot_remove_the_gap_between_characters() {
        use tokio::time::{sleep, Duration, Instant};
        let ack = std::cell::Cell::new(None);
        let ack = &ack;
        send_text_parts(
            "12",
            true,
            || true,
            |part| async move {
                if part == "1" {
                    sleep(Duration::from_millis(30)).await;
                    ack.set(Some(Instant::now()));
                } else {
                    assert!(ack.get().unwrap().elapsed() >= Duration::from_millis(15));
                }
                Ok(())
            },
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn windows_leaves_room_after_a_surrogate_pair() {
        let mut sent = Vec::new();
        send_text_parts(
            "📝 0123456789",
            true,
            || true,
            |part| {
                sent.push((part, std::time::Instant::now()));
                ready(Ok(()))
            },
        )
        .await
        .unwrap();
        assert_eq!(sent[0].0, "📝");
        assert!(sent[1].1.duration_since(sent[0].1).as_millis() >= 175);
        assert_eq!(sent.iter().map(|v| v.0).collect::<String>(), "📝 0123456789");
    }

    #[tokio::test]
    async fn never_repeat_or_continue_after_error_or_takeover() {
        let sent = std::cell::Cell::new(0);
        send_text_parts(
            "abc",
            true,
            || sent.get() == 0,
            |_| {
                sent.set(sent.get() + 1);
                ready(Ok(()))
            },
        )
        .await
        .unwrap();
        assert_eq!(sent.get(), 1);
        let mut seen = String::new();
        let result = send_text_parts(
            "abc",
            true,
            || true,
            |part| {
                seen.push_str(part);
                ready(if part == "b" {
                    Err("interrupted".into())
                } else {
                    Ok(())
                })
            },
        )
        .await;
        assert!(result.is_err());
        assert_eq!(seen, "ab");
    }
}

pub async fn fetch_sidecar_health(ip: &str, sidecar_port: u16) -> Option<Value> {
    let client = build_http(2).ok()?;
    let url = sidecar_url(ip, sidecar_port, "/v1/health");
    let resp = client.get(&url).send().await.ok()?;
    let val = resp.json::<Value>().await.ok()?;
    if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        Some(val)
    } else {
        None
    }
}

pub async fn is_sidecar_online(ip: &str, sidecar_port: u16) -> bool {
    fetch_sidecar_health(ip, sidecar_port).await.is_some()
}

/// Pause or resume the local loopback FastDesk Sidecar's host streaming engine & P2P acceptor
/// (loopback-only + authenticated with local `trust_token`, requires no UAC on Windows).
pub async fn set_local_host_active(token: &str, active: bool, persist_pause: bool) -> bool {
    if token.trim().is_empty() {
        return false;
    }
    let Ok(client) = build_http(3) else {
        return false;
    };
    let path = if active {
        "/v1/host/resume"
    } else {
        "/v1/host/stop"
    };
    let url = sidecar_url("127.0.0.1", 27995, path);
    let mut req = client.post(&url).header("X-FastDesk-Token", token.trim());
    if !active {
        req = req.json(&json!({ "persist": persist_pause }));
    }
    match req.send().await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub async fn sync_local_p2p_config(
    token: &str,
    cfg: &fastdesk_proto::WorkspaceConfig,
) -> bool {
    if token.trim().is_empty() {
        return false;
    }
    let Ok(client) = build_http(3) else {
        return false;
    };
    let url = sidecar_url("127.0.0.1", 27995, "/v1/p2p-config");
    let body = json!({
        "workspace_passphrase": cfg.passphrase,
        "device_group_id": cfg.device_group_id,
        "relay_url": cfg.relay_url,
        "rendezvous_url": cfg.rendezvous_url,
        "invite_code": cfg.invite_code,
        "direct_only": cfg.direct_only,
        "enable_lan_mdns": cfg.enable_lan_mdns,
        "relay_servers": cfg.relay_servers,
        "disabled_builtin_relays": cfg.disabled_builtin_relays,
        "relay_selection_mode": cfg.relay_selection_mode,
        "selected_relay_url": cfg.selected_relay_url,
    });
    match client
        .post(&url)
        .header("X-FastDesk-Token", token.trim())
        .json(&body)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() && !cfg.device_group_id.is_empty() => {
            resp.json::<serde_json::Value>().await.ok()
                .and_then(|v| v.get("device_group_id")?.as_str().map(str::to_owned))
                .is_some_and(|id| id == cfg.device_group_id)
        }
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub async fn local_sidecar_supports_silent_update() -> bool {
    let Some(val) = fetch_sidecar_health("127.0.0.1", 27995).await else {
        return false;
    };
    val.get("supports_silent_update")
        .and_then(|v| v.as_bool())
        == Some(true)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub async fn trigger_local_silent_update(
    token: &str,
    tag: Option<&str>,
    old_gui_pid: u32,
    relaunch_gui: bool,
) -> Result<(), String> {
    if token.trim().is_empty() {
        return Err("missing local sidecar token".into());
    }
    let client = build_http(10)?;
    let url = sidecar_url("127.0.0.1", 27995, "/v1/system/self-update");
    let resp = client
        .post(&url)
        .header("X-FastDesk-Token", token.trim())
        .json(&json!({
            "tag": tag,
            "old_gui_pid": old_gui_pid,
            "relaunch_gui": relaunch_gui,
        }))
        .send()
        .await
        .map_err(|e| format!("无法连接系统后台服务发起静默更新: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("后台服务拒绝静默更新 ({code}): {body}"));
    }
    Ok(())
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub async fn fetch_local_silent_update_status(token: &str) -> Result<Value, String> {
    if token.trim().is_empty() {
        return Err("missing local sidecar token".into());
    }
    let client = build_http(3)?;
    let url = sidecar_url("127.0.0.1", 27995, "/v1/system/self-update/status");
    let resp = client
        .get(&url)
        .header("X-FastDesk-Token", token.trim())
        .send()
        .await
        .map_err(|e| format!("读取后台更新状态失败: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("读取后台更新状态返回 {code}: {body}"));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("解析后台更新状态失败: {e}"))
}

pub async fn is_sidecar_managed(ip: &str, sidecar_port: u16) -> bool {
    let Ok(client) = build_http(2) else {
        return false;
    };
    let url = sidecar_url(ip, sidecar_port, "/v1/health");
    let Ok(resp) = client.get(&url).send().await else {
        return false;
    };
    let Ok(val) = resp.json::<Value>().await else {
        return false;
    };
    val.get("ok").and_then(|v| v.as_bool()) == Some(true)
        && (val.get("host_managed").and_then(|v| v.as_bool()) == Some(true)
            || val.get("apollo_managed").and_then(|v| v.as_bool()) == Some(true)
            || matches!(
                val.get("media_engine").and_then(|v| v.as_str()),
                Some("fastdesk-host" | "fastdesk-core")
            ))
}

/// Zero-browser silent pairing via FastDesk Sidecar (:27995) + FastDesk Native Host (:37989).
#[allow(dead_code)]
pub async fn auto_pair_via_sidecar(
    ip: &str,
    media_port: u16,
    sidecar_port: u16,
    device_name: &str,
    https_port_override: Option<u16>,
) -> Result<(), String> {
    auto_pair_via_sidecar_split(ip, media_port, ip, sidecar_port, device_name, https_port_override)
        .await
}

/// Same as `auto_pair_via_sidecar`, allowing the Moonlight media handshake (`media_ip:media_port`,
/// e.g. bare LAN/Tailscale IP) and the authenticated Sidecar PIN approval (`sidecar_ip:sidecar_port`,
/// e.g. zero-knowledge P2P tunnel to a loopback-only Mac sidecar) to traverse separate routes.
pub async fn auto_pair_via_sidecar_split(
    media_ip: &str,
    media_port: u16,
    sidecar_ip: &str,
    sidecar_port: u16,
    device_name: &str,
    https_port_override: Option<u16>,
) -> Result<(), String> {
    let token = load_trust_token_or_placeholder();
    let client = build_http(15)?;

    let pin = generate_pin();
    let ip_owned = media_ip.to_string();
    let pin_owned = pin.clone();

    // Thread A: start standard Moonlight Gen7 pairing handshake (blocks at getservercert waiting for PIN).
    // Uses pair_with_host_auto so silent Sidecar pairing NEVER overwrites an existing pinned TLS cert.
    let pair_handle = tauri::async_runtime::spawn_blocking(move || {
        pair_with_host_auto(&ip_owned, media_port, &pin_owned, https_port_override)
    });

    // Brief yield + retry loop so even a cold-start RSA-2048 keygen completes /pair?phrase=getservercert
    // before Sidecar submits the 4-digit PIN to localhost FastDesk Native Host.
    let pair_url = sidecar_url(sidecar_ip, sidecar_port, "/v1/auto-pair");
    let mut last_err = String::new();
    let mut submitted = false;
    for attempt in 0..8 {
        tokio::time::sleep(Duration::from_millis(if attempt == 0 { 450 } else { 350 })).await;
        let resp = client
            .post(&pair_url)
            .bearer_auth(&token)
            .json(&json!({
                "pin": pin,
                "device_name": device_name,
            }))
            .send()
            .await
            .map_err(|e| format!("自动安全配对请求失败: {e}"))?;

        if resp.status().is_success() {
            submitted = true;
            break;
        }
        let body = resp.text().await.unwrap_or_default();
        last_err = body.clone();
        // Retry if host hasn't registered the pending pairing session yet (status=false)
        if !body.contains("status=false") {
            return Err(format!("自动安全配对失败: {body}"));
        }
    }
    if !submitted {
        return Err(format!("自动安全配对超时或失败: {last_err}"));
    }

    // Await cryptographic pairing completion (steps 1-5)
    pair_handle
        .await
        .map_err(|e| format!("pairing task panic: {e}"))??;

    // Confirm full permissions via Sidecar -> FastDesk Native Host API.
    // Leave always_virtual=false so per-session app/query controls virtual vs physical display cleanly.
    let perm_url = sidecar_url(sidecar_ip, sidecar_port, "/v1/grant-full-perm");
    let perm_resp = client
        .post(&perm_url)
        .bearer_auth(&token)
        .json(&json!({
            "device_name": device_name,
            "always_virtual": false,
        }))
        .send()
        .await
        .map_err(|e| format!("自动授予远控权限失败: {e}"))?;

    if !perm_resp.status().is_success() {
        let body = perm_resp.text().await.unwrap_or_default();
        return Err(format!("授予权限失败: {body}"));
    }

    Ok(())
}

pub async fn ensure_client_dynamic_display(ip: &str, sidecar_port: u16, device_name: &str) {
    let token = load_trust_token_or_placeholder();
    let Ok(client) = build_http(3) else {
        return;
    };
    let url = sidecar_url(ip, sidecar_port, "/v1/grant-full-perm");
    let _ = client
        .post(&url)
        .bearer_auth(&token)
        .json(&json!({
            "device_name": device_name,
            "always_virtual": false,
        }))
        .send()
        .await;
}

pub async fn set_remote_privacy(ip: &str, sidecar_port: u16, enabled: bool) {
    let token = load_trust_token_or_placeholder();
    let Ok(client) = build_http(3) else {
        return;
    };
    let url = sidecar_url(ip, sidecar_port, "/v1/privacy");
    let _ = client
        .post(&url)
        .bearer_auth(&token)
        .json(&json!({ "enabled": enabled }))
        .send()
        .await;
}

#[derive(Clone, Serialize)]
pub struct ClipHistoryEntry {
    pub id: String,
    pub direction: String,
    pub kind: String,
    pub preview: String,
    pub sha256: String,
    pub timestamp: String,
    pub size_bytes: usize,
    pub char_count: Option<usize>,
    pub thumbnail_data_url: Option<String>,
    #[serde(skip)]
    pub full_payload: Option<ClipboardPayload>,
}

pub(crate) fn record_clip_history(
    history: &Arc<Mutex<Vec<ClipHistoryEntry>>>,
    direction: &str,
    payload: &ClipboardPayload,
) -> bool {
    let (preview, size_bytes, char_count, thumbnail_data_url) = match payload.kind.as_str() {
        "text" => {
            let raw_txt = payload.text.as_deref().unwrap_or("");
            let trimmed = raw_txt.trim();
            let chars = raw_txt.chars().count();
            let mut s: String = trimmed.chars().take(240).collect();
            if trimmed.chars().count() > 240 {
                s.push('…');
            }
            (s.replace('\r', ""), raw_txt.len(), Some(chars), None)
        }
        "image" => {
            let b64_opt = payload.png_base64.as_deref();
            let est_bytes = b64_opt.map(|b| (b.len() * 3) / 4).unwrap_or(0);
            let kb = (est_bytes / 1024).max(1);
            let thumb = b64_opt
                .filter(|b| !b.is_empty() && b.len() <= 1_500_000)
                .map(|b| format!("data:image/png;base64,{b}"));
            (format!("截图 · ~{kb} KB"), est_bytes, None, thumb)
        }
        _ => ("[剪贴板内容]".into(), 0, None, None),
    };
    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    if let Ok(mut g) = history.lock() {
        if g.first().map(|e| e.sha256.as_str()) == Some(payload.sha256.as_str()) {
            return false;
        }
        let short_sha: String = payload.sha256.chars().take(8).collect();
        g.insert(
            0,
            ClipHistoryEntry {
                id: format!("{ts_ms}-{short_sha}"),
                direction: direction.into(),
                kind: payload.kind.clone(),
                preview,
                sha256: payload.sha256.clone(),
                timestamp: ts_ms.to_string(),
                size_bytes,
                char_count,
                thumbnail_data_url,
                full_payload: Some(payload.clone()),
            },
        );
        g.truncate(24);
        return true;
    }
    false
}

#[derive(Deserialize)]
struct ClipGetResp {
    changed: bool,
    payload: Option<ClipboardPayload>,
}

#[cfg(target_os = "macos")]
pub(super) async fn remote_text(ip: &str, port: u16) -> Option<ClipboardPayload> {
    // Limit memory use even if the remote clipboard is an image. Missing
    // and echo-suppressed payloads are both ineligible for temporary paste.
    let mut response = build_http(2)
        .ok()?
        .get(sidecar_url(ip, port, "/v1/clipboard"))
        .header("X-FastDesk-Token", load_trust_token_or_placeholder())
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if data.len() + chunk.len() > 512 * 1024 {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    let reply = serde_json::from_slice::<ClipGetResp>(&data).ok()?;
    reply.changed.then_some(reply.payload).flatten()
}

pub async fn push_clipboard_payload(
    ip: &str,
    sidecar_port: u16,
    payload: &ClipboardPayload,
) -> Result<(), String> {
    let token = load_trust_token_or_placeholder();
    let client = build_http(8)?;
    let url = sidecar_url(ip, sidecar_port, "/v1/clipboard");
    let resp = client
        .post(&url)
        .bearer_auth(&token)
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("同步剪贴板失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("远端后台服务返回 {}", resp.status()));
    }
    Ok(())
}

pub async fn fetch_preview(
    ip: &str,
    sidecar_port: u16,
    refresh: bool,
    max_width: u32,
) -> Result<Value, String> {
    let token = load_trust_token_or_placeholder();
    let client = build_http(10)?;
    let url = sidecar_url(ip, sidecar_port, "/v1/preview");
    let resp = client
        .get(&url)
        .bearer_auth(&token)
        .query(&[
            ("refresh", if refresh { "true" } else { "false" }),
            ("max_width", &max_width.to_string()),
        ])
        .send()
        .await
        .map_err(|e| format!("获取画面预览失败: {e}"))?;
    let ok = resp.status().is_success();
    let val = resp
        .json::<Value>()
        .await
        .map_err(|e| format!("解析预览数据失败: {e}"))?;
    if !ok {
        let msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("获取远程桌面预览失败");
        return Err(msg.to_string());
    }
    Ok(val)
}

pub async fn send_system_action(
    ip: &str,
    sidecar_port: u16,
    action: &str,
    enabled: Option<bool>,
) -> Result<(), String> {
    let token = load_trust_token_or_placeholder();
    let client = build_http(5)?;
    let url = sidecar_url(ip, sidecar_port, "/v1/system-action");
    let resp = client
        .post(&url)
        .bearer_auth(&token)
        .json(&json!({ "action": action, "enabled": enabled }))
        .send()
        .await
        .map_err(|e| format!("执行远端操作失败: {e}"))?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("远端操作失败: {body}"));
    }
    Ok(())
}

pub async fn send_wol(ip: &str, sidecar_port: u16, mac_addrs: &[String]) -> Result<usize, String> {
    if mac_addrs.is_empty() {
        return Ok(0);
    }
    let token = load_trust_token_or_placeholder();
    let client = build_http(3)?;
    let url = sidecar_url(ip, sidecar_port, "/v1/wol");
    let resp = client
        .post(&url)
        .bearer_auth(&token)
        .header("X-FastDesk-Token", &token)
        .json(&json!({ "mac_addrs": mac_addrs }))
        .send()
        .await
        .map_err(|e| format!("代理节点唤醒请求失败: {e}"))?;
    let ok = resp.status().is_success();
    let val = resp.json::<Value>().await.unwrap_or_else(|_| json!({}));
    if !ok {
        let msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("代理节点唤醒失败");
        return Err(msg.to_string());
    }
    Ok(val.get("sent").and_then(|v| v.as_u64()).unwrap_or(0) as usize)
}

pub async fn unlock_remote_desktop(
    ip: &str,
    sidecar_port: u16,
    password: &str,
) -> Result<String, String> {
    let token = load_trust_token_or_placeholder();
    let client = build_http(8)?;
    let url = sidecar_url(ip, sidecar_port, "/v1/system/unlock");
    let resp = client
        .post(&url)
        .bearer_auth(&token)
        .json(&json!({ "password": password }))
        .send()
        .await
        .map_err(|e| format!("发送解锁请求失败: {e}"))?;
    let ok = resp.status().is_success();
    let val = resp
        .json::<Value>()
        .await
        .unwrap_or_else(|_| json!({}));
    if !ok {
        let msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("远端锁屏解锁失败");
        return Err(msg.to_string());
    }
    Ok(val
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("已解锁")
        .to_string())
}

pub async fn get_display_scale(ip: &str, sidecar_port: u16) -> Result<Value, String> {
    let token = load_trust_token_or_placeholder();
    let client = build_http(5)?;
    let url = sidecar_url(ip, sidecar_port, "/v1/display-scale");
    let resp = client
        .get(&url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("读取远端缩放失败: {e}"))?;
    let ok = resp.status().is_success();
    let val = resp
        .json::<Value>()
        .await
        .map_err(|e| format!("解析远端缩放失败: {e}"))?;
    if !ok {
        let msg = val.get("error").and_then(|v| v.as_str()).unwrap_or("读取缩放失败");
        return Err(msg.to_string());
    }
    Ok(val)
}

pub async fn set_display_scale(ip: &str, sidecar_port: u16, percent: u32) -> Result<Value, String> {
    let token = load_trust_token_or_placeholder();
    let client = build_http(5)?;
    let url = sidecar_url(ip, sidecar_port, "/v1/display-scale");
    let resp = client
        .post(&url)
        .bearer_auth(&token)
        .json(&json!({ "percent": percent }))
        .send()
        .await
        .map_err(|e| format!("修改远端缩放失败: {e}"))?;
    let ok = resp.status().is_success();
    let val = resp
        .json::<Value>()
        .await
        .map_err(|e| format!("解析远端缩放响应失败: {e}"))?;
    if !ok {
        let msg = val.get("error").and_then(|v| v.as_str()).unwrap_or("设置缩放失败");
        return Err(msg.to_string());
    }
    Ok(val)
}

#[cfg(target_os = "macos")]
pub enum Exec {
    Start(Value),
    Wait(u64),
    Stop,
}

#[cfg(target_os = "macos")]
pub enum ExecError {
    Refused(String),
    /// No answer, so the command may or may not be running.
    Lost,
}

#[cfg(target_os = "macos")]
impl std::fmt::Display for ExecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Refused(reason) => reason,
            Self::Lost => "The computer did not answer.",
        })
    }
}

/// Starts a command on the host, waits for it or stops it. The caller chooses the id.
#[cfg(target_os = "macos")]
pub async fn exec(ip: &str, port: u16, id: &str, step: Exec) -> Result<Value, ExecError> {
    let client = build_http(65).map_err(ExecError::Refused)?;
    let one = sidecar_url(ip, port, &format!("/v1/exec/{id}"));
    let starting = matches!(step, Exec::Start(_));
    let request = match step {
        Exec::Start(body) => client.post(sidecar_url(ip, port, "/v1/exec")).json(&body),
        Exec::Wait(secs) => client.get(one).query(&[("wait_secs", secs)]),
        Exec::Stop => client.delete(one),
    };
    let response = request
        .bearer_auth(load_trust_token_or_placeholder())
        .send()
        .await
        .map_err(|_| ExecError::Lost)?;
    let status = response.status();
    let body = response.json::<Value>().await;
    if status.is_success() {
        return body.map_err(|_| ExecError::Lost);
    }
    // Hosts before 0.3.21 have no such route.
    if starting && matches!(status.as_u16(), 404 | 405) {
        return Err(ExecError::Refused(
            "FastDesk on that computer is too old to run commands. Ask the user to update it there. The desktop tools still work.".into(),
        ));
    }
    let reason = body.ok().and_then(|b| b["error"].as_str().map(String::from));
    Err(ExecError::Refused(
        reason.unwrap_or_else(|| format!("The computer refused the request ({status}).")),
    ))
}

pub async fn list_remote_files(
    ip: &str,
    sidecar_port: u16,
    path: Option<String>,
) -> Result<Value, String> {
    let token = load_trust_token_or_placeholder();
    let client = build_http(8)?;
    let url = sidecar_url(ip, sidecar_port, "/v1/files/list");
    let mut req = client.get(&url).bearer_auth(&token);
    if let Some(p) = path.as_deref().filter(|s| !s.trim().is_empty()) {
        req = req.query(&[("path", p)]);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("读取远端目录失败: {e}"))?;
    let ok = resp.status().is_success();
    let val = resp
        .json::<Value>()
        .await
        .map_err(|e| format!("解析目录失败: {e}"))?;
    if !ok {
        let msg = val.get("error").and_then(|v| v.as_str()).unwrap_or("列目录失败");
        return Err(msg.to_string());
    }
    Ok(val)
}

pub async fn upload_remote_file(
    ip: &str,
    sidecar_port: u16,
    remote_dir: &str,
    filename: &str,
    bytes: Vec<u8>,
    overwrite: bool,
) -> Result<Value, String> {
    let token = load_trust_token_or_placeholder();
    let client = build_http(120)?;
    let url = sidecar_url(ip, sidecar_port, "/v1/files/upload");
    let resp = client
        .post(&url)
        .bearer_auth(&token)
        .query(&[("dir", remote_dir), ("name", filename)])
        .query(&[("overwrite", overwrite)])
        .body(bytes)
        .send()
        .await
        .map_err(|e| format!("上传文件失败: {e}"))?;
    let ok = resp.status().is_success();
    let val = resp
        .json::<Value>()
        .await
        .map_err(|e| format!("解析上传响应失败: {e}"))?;
    if !ok {
        let msg = val.get("error").and_then(|v| v.as_str()).unwrap_or("上传失败");
        return Err(msg.to_string());
    }
    Ok(val)
}

pub async fn download_remote_file(
    ip: &str,
    sidecar_port: u16,
    remote_path: &str,
    local_save_path: &Path,
) -> Result<u64, String> {
    let token = load_trust_token_or_placeholder();
    let client = build_http(120)?;
    let url = sidecar_url(ip, sidecar_port, "/v1/files/download");
    let mut resp = client
        .get(&url)
        .bearer_auth(&token)
        .query(&[("path", remote_path)])
        .send()
        .await
        .map_err(|e| format!("下载文件失败: {e}"))?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("下载失败: {body}"));
    }
    use tokio::io::AsyncWriteExt;
    let tmp_path = {
        let seq = DOWNLOAD_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let mut os = local_save_path.as_os_str().to_os_string();
        os.push(format!(".fdpart.{}.{}", std::process::id(), seq));
        std::path::PathBuf::from(os)
    };
    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| format!("创建本地文件失败: {e}"))?;
    let mut total: u64 = 0;
    let stream_res: Result<(), String> = async {
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("读取下载数据流失败: {e}"))?
        {
            file.write_all(&chunk)
                .await
                .map_err(|e| format!("写入本地文件失败: {e}"))?;
            total += chunk.len() as u64;
        }
        file.flush()
            .await
            .map_err(|e| format!("刷新本地文件失败: {e}"))?;
        Ok(())
    }
    .await;
    drop(file);
    if let Err(e) = stream_res {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(e);
    }
    if let Err(e) = tokio::fs::rename(&tmp_path, local_save_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(format!("保存本地文件失败: {e}"));
    }
    Ok(total)
}

/// Spawn bidirectional text + image (PNG) clipboard sync while stream session is active.
pub fn spawn_clipboard_sync(
    ip: String,
    sidecar_port: u16,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    history: Arc<Mutex<Vec<ClipHistoryEntry>>>,
    app: Option<tauri::AppHandle>,
) {
    use tauri::Emitter;
    let token = load_trust_token_or_placeholder();
    let Ok(client) = build_http(4) else {
        return;
    };

    tauri::async_runtime::spawn(async move {
        let mut initial_synced = false;
        let mut last_local_seq = clipboard_change_seq();
        let mut last_local_sha = String::new();
        let mut last_remote_sha = String::new();

        while !stop.load(Ordering::Relaxed) {
            if initial_synced {
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if paused.load(Ordering::Relaxed) {
                if !initial_synced {
                    initial_synced = true;
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
                continue;
            }

            // 1. Fast change-seq check before touching OS clipboard (zero lock/copy while idle)
            let cur_seq = clipboard_change_seq();
            if !initial_synced || cur_seq.is_none() || cur_seq != last_local_seq {
                if let Ok(Some(raw)) = tauri::async_runtime::spawn_blocking(read_clipboard_raw).await {
                    last_local_seq = raw.change_seq.or(cur_seq);
                    if let Some(local) = raw.to_payload() {
                        if !last_remote_sha.is_empty() && local.sha256 != last_remote_sha {
                            last_remote_sha.clear();
                        }
                        if local.sha256 != last_local_sha && local.sha256 != last_remote_sha {
                            let url = sidecar_url(&ip, sidecar_port, "/v1/clipboard");
                            if let Ok(resp) = client
                                .post(&url)
                                .bearer_auth(&token)
                                .json(&local)
                                .send()
                                .await
                            {
                                if resp.status().is_success() {
                                    initial_synced = true;
                                    last_local_seq = clipboard_change_seq().or(raw.change_seq);
                                    last_local_sha = local.sha256.clone();
                                    let echoed_sha = resp
                                        .json::<Value>()
                                        .await
                                        .ok()
                                        .and_then(|v| {
                                            v.get("sha256")
                                                .and_then(|s| s.as_str())
                                                .map(|s| s.to_string())
                                        })
                                        .unwrap_or_else(|| local.sha256.clone());
                                    last_remote_sha = echoed_sha;
                                    if record_clip_history(&history, "local->remote", &local) {
                                        if let Some(ref handle) = app {
                                            let _ = handle.emit("fastdesk-clipboard-updated", ());
                                        }
                                    }
                                }
                            }
                        } else {
                            initial_synced = true;
                        }
                    } else {
                        initial_synced = true;
                    }
                } else {
                    initial_synced = true;
                    last_local_seq = cur_seq;
                }
            }

            if stop.load(Ordering::Relaxed) {
                break;
            }
            if paused.load(Ordering::Relaxed) {
                continue;
            }

            // 2. Pull remote host clipboard changes -> local clipboard
            let url = sidecar_url(&ip, sidecar_port, "/v1/clipboard");
            let mut req = client.get(&url).bearer_auth(&token);
            if !last_remote_sha.is_empty() {
                req = req.query(&[("since_sha", last_remote_sha.as_str())]);
            }
            if let Ok(resp) = req.send().await {
                if let Ok(data) = resp.json::<ClipGetResp>().await {
                    if data.changed {
                        if let Some(payload) = data.payload {
                            if payload.sha256 != last_local_sha && payload.sha256 != last_remote_sha {
                                let hist_copy = payload.clone();
                                let receipt_opt = tauri::async_runtime::spawn_blocking(move || {
                                    write_clipboard_with_receipt(&payload)
                                })
                                .await
                                .ok()
                                .and_then(|r| r.ok());
                                if let Some(receipt) = receipt_opt {
                                    initial_synced = true;
                                    last_local_sha = receipt.sha256.clone();
                                    last_remote_sha = receipt.sha256;
                                    last_local_seq = receipt.change_seq.or_else(clipboard_change_seq);
                                    if record_clip_history(&history, "remote->local", &hist_copy) {
                                        if let Some(ref handle) = app {
                                            let _ = handle.emit("fastdesk-clipboard-updated", ());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod live_tests {
    use super::*;
    use fastdesk_moonlight_client::{fetch_app_list, fetch_server_info};

    #[test]
    #[ignore]
    fn verify_live_autopair_host() {
        tauri::async_runtime::block_on(async {
            let ip = std::env::var("FASTDESK_TEST_HOST_IP")
                .expect("Set FASTDESK_TEST_HOST_IP to run live host autopair test");
            let media_port = 37989u16;
            let sidecar_port = 27995u16;

            assert!(
                is_sidecar_managed(&ip, sidecar_port).await,
                "Sidecar on target host should be managed and healthy"
            );

            let before = fetch_server_info(&ip, media_port).expect("fetch_server_info before");
            println!("Before: paired={} https_port={}", before.paired, before.https_port);

            if !before.paired {
                auto_pair_via_sidecar(&ip, media_port, sidecar_port, "FastDesk-Mac", None)
                    .await
                    .expect("auto_pair_via_sidecar failed");
                println!("Zero-browser auto-pair + full-perm grant SUCCEEDED!");
            }

            let after = fetch_server_info(&ip, media_port).expect("fetch_server_info after");
            assert!(after.paired, "Host must report paired=true after auto-pair");
            let apps = fetch_app_list(&ip, after.https_port).expect("fetch_app_list after");
            println!("After: paired={} apps={:?}", after.paired, apps);
            assert!(
                apps.iter().any(|a| a.title.eq_ignore_ascii_case("Desktop")),
                "Desktop app must be listed and accessible"
            );
        });
    }
}

#[cfg(target_os = "windows")]
pub async fn set_temporary_share(token:&str, host:&str, auth:Option<[u8;32]>)->Result<(),String>{
 let client=build_http(4).map_err(|_|"无法连接后台服务")?;
 let url=sidecar_url("127.0.0.1",27995,"/v1/temporary-share");
 let response=client.post(url).header("X-FastDesk-Token",token.trim()).json(&json!({"host":host,"auth":auth})).send().await.map_err(|_|"无法连接后台服务")?;
 if !response.status().is_success(){return Err("请更新后台服务后再试".into())}
 Ok(())
}

use fastdesk_clipboard::{read_clipboard, write_clipboard, ClipboardPayload};
use fastdesk_moonlight_client::{generate_pin, pair_with_host};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub fn load_trust_token() -> Option<String> {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let path = base.join("FastDesk").join("trust_token.txt");
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn build_http(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("http client: {e}"))
}

pub async fn is_sidecar_managed(ip: &str, sidecar_port: u16) -> bool {
    let Ok(client) = build_http(2) else {
        return false;
    };
    let url = format!("http://{ip}:{sidecar_port}/v1/health");
    let Ok(resp) = client.get(&url).send().await else {
        return false;
    };
    let Ok(val) = resp.json::<Value>().await else {
        return false;
    };
    val.get("ok").and_then(|v| v.as_bool()) == Some(true)
        && val.get("apollo_managed").and_then(|v| v.as_bool()) == Some(true)
}

/// Zero-browser silent pairing via FastDesk Sidecar (:27995) + official Apollo local API.
pub async fn auto_pair_via_sidecar(
    ip: &str,
    media_port: u16,
    sidecar_port: u16,
    device_name: &str,
) -> Result<(), String> {
    let token = load_trust_token()
        .ok_or_else(|| "本机缺少 FastDesk trust_token.txt".to_string())?;
    let client = build_http(15)?;

    let pin = generate_pin();
    let ip_owned = ip.to_string();
    let pin_owned = pin.clone();

    // Thread A: start standard Moonlight Gen7 pairing handshake (blocks at getservercert waiting for PIN)
    let pair_handle = tauri::async_runtime::spawn_blocking(move || {
        pair_with_host(&ip_owned, media_port, &pin_owned)
    });

    // Brief yield + retry loop so even a cold-start RSA-2048 keygen completes /pair?phrase=getservercert
    // before Sidecar submits the 4-digit PIN to localhost Apollo API.
    let pair_url = format!("http://{ip}:{sidecar_port}/v1/auto-pair");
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
            .map_err(|e| format!("Sidecar /v1/auto-pair 请求失败: {e}"))?;

        if resp.status().is_success() {
            submitted = true;
            break;
        }
        let body = resp.text().await.unwrap_or_default();
        last_err = body.clone();
        // Retry if Apollo hasn't registered the pending pairing session yet (status=false)
        if !body.contains("status=false") {
            return Err(format!("Sidecar /v1/auto-pair 失败: {body}"));
        }
    }
    if !submitted {
        return Err(format!("Sidecar /v1/auto-pair 失败: {last_err}"));
    }

    // Await cryptographic pairing completion (steps 1-5)
    pair_handle
        .await
        .map_err(|e| format!("pairing task panic: {e}"))??;

    // Immediately grant full permissions + virtual display via Sidecar -> Apollo /api/clients/update
    let perm_url = format!("http://{ip}:{sidecar_port}/v1/grant-full-perm");
    let perm_resp = client
        .post(&perm_url)
        .bearer_auth(&token)
        .json(&json!({
            "device_name": device_name,
            "always_virtual": true,
        }))
        .send()
        .await
        .map_err(|e| format!("Sidecar /v1/grant-full-perm 失败: {e}"))?;

    if !perm_resp.status().is_success() {
        let body = perm_resp.text().await.unwrap_or_default();
        return Err(format!("授予权限失败: {body}"));
    }

    Ok(())
}

pub async fn set_remote_privacy(ip: &str, sidecar_port: u16, enabled: bool) {
    let Some(token) = load_trust_token() else {
        return;
    };
    let Ok(client) = build_http(3) else {
        return;
    };
    let url = format!("http://{ip}:{sidecar_port}/v1/privacy");
    let _ = client
        .post(&url)
        .bearer_auth(&token)
        .json(&json!({ "enabled": enabled }))
        .send()
        .await;
}

#[derive(Deserialize)]
struct ClipGetResp {
    changed: bool,
    payload: Option<ClipboardPayload>,
}

/// Spawn bidirectional text + image (PNG) clipboard sync while stream session is active.
pub fn spawn_clipboard_sync(ip: String, sidecar_port: u16, stop: Arc<AtomicBool>) {
    let Some(token) = load_trust_token() else {
        return;
    };
    let Ok(client) = build_http(4) else {
        return;
    };

    tauri::async_runtime::spawn(async move {
        let mut last_local_sha = tauri::async_runtime::spawn_blocking(read_clipboard)
            .await
            .ok()
            .flatten()
            .map(|p| p.sha256)
            .unwrap_or_default();
        let mut last_remote_sha = String::new();

        while !stop.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(450)).await;
            if stop.load(Ordering::Relaxed) {
                break;
            }

            // 1. Push local Mac clipboard changes -> Windows Sidecar
            if let Ok(Some(local)) = tauri::async_runtime::spawn_blocking(read_clipboard).await {
                if local.sha256 != last_local_sha && local.sha256 != last_remote_sha {
                    let url = format!("http://{ip}:{sidecar_port}/v1/clipboard");
                    if let Ok(resp) = client
                        .post(&url)
                        .bearer_auth(&token)
                        .json(&local)
                        .send()
                        .await
                    {
                        if resp.status().is_success() {
                            last_local_sha = local.sha256.clone();
                            last_remote_sha = local.sha256;
                        }
                    }
                }
            }

            if stop.load(Ordering::Relaxed) {
                break;
            }

            // 2. Pull remote Windows clipboard changes -> Mac clipboard
            let url = if last_remote_sha.is_empty() {
                format!("http://{ip}:{sidecar_port}/v1/clipboard")
            } else {
                format!("http://{ip}:{sidecar_port}/v1/clipboard?since_sha={last_remote_sha}")
            };
            if let Ok(resp) = client.get(&url).bearer_auth(&token).send().await {
                if let Ok(data) = resp.json::<ClipGetResp>().await {
                    if data.changed {
                        if let Some(payload) = data.payload {
                            if payload.sha256 != last_local_sha && payload.sha256 != last_remote_sha {
                                let sha = payload.sha256.clone();
                                let ok = tauri::async_runtime::spawn_blocking(move || {
                                    write_clipboard(&payload)
                                })
                                .await
                                .map(|r| r.is_ok())
                                .unwrap_or(false);
                                if ok {
                                    last_local_sha = sha.clone();
                                    last_remote_sha = sha;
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
    fn verify_live_autopair_win5090() {
        tauri::async_runtime::block_on(async {
            let ip = "100.126.239.125";
            let media_port = 27989u16;
            let sidecar_port = 27995u16;

            assert!(
                is_sidecar_managed(ip, sidecar_port).await,
                "Sidecar on win5090 should be managed and healthy"
            );

            let before = fetch_server_info(ip, media_port).expect("fetch_server_info before");
            println!("Before: paired={} https_port={}", before.paired, before.https_port);

            if !before.paired {
                auto_pair_via_sidecar(ip, media_port, sidecar_port, "FastDesk-Mac")
                    .await
                    .expect("auto_pair_via_sidecar failed");
                println!("Zero-browser auto-pair + full-perm grant SUCCEEDED!");
            }

            let after = fetch_server_info(ip, media_port).expect("fetch_server_info after");
            assert!(after.paired, "Host must report paired=true after auto-pair");
            let apps = fetch_app_list(ip, after.https_port).expect("fetch_app_list after");
            println!("After: paired={} apps={:?}", after.paired, apps);
            assert!(
                apps.iter().any(|a| a.title.eq_ignore_ascii_case("Desktop")),
                "Desktop app must be listed and accessible"
            );
        });
    }
}

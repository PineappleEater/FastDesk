// One receiver and one bitrate controller for phones and computers.
#[allow(dead_code)]
#[path = "../../../../crates/core-proto/src/abr.rs"]
mod abr;
#[allow(dead_code)]
#[path = "../../../../crates/core-proto/src/wire.rs"]
pub mod wire;
mod audio_stream;
pub mod core_client;
pub mod crypto;
pub mod cursor;
pub mod device_group;
pub mod ffi;
pub mod jni_bridge;
pub mod lan_mdns;
#[cfg(feature = "moonlight-fallback")]
pub mod ml_client;
#[cfg(feature = "moonlight-fallback")]
pub mod ml_crypto;
pub mod rendezvous;
mod host_clipboard;
mod lines;
mod liveness;
#[cfg(any(target_os = "android", test))]
mod route_watch;
pub mod sidecar;
pub mod stream_engine;
pub mod touch;
pub mod tunnel;
pub mod wol;

use std::sync::OnceLock;
use tokio::runtime::Runtime;
use tunnel::TunnelRegistry;

pub const DEFAULT_PUBLIC_RELAY_URL: &str = "http://39.108.69.118:3340";
pub const DEFAULT_PUBLIC_RENDEZVOUS_URL: &str = "http://39.108.69.118:3341";

pub fn addrs_are_loopback_only(addrs: &[String]) -> bool {
    !addrs.is_empty()
        && addrs.iter().all(|a| {
            let t = a.trim();
            t.starts_with("127.0.0.1:")
                || t.starts_with("[::1]:")
                || t == "127.0.0.1"
                || t == "::1"
                || t.eq_ignore_ascii_case("localhost")
        })
}

pub fn resolve_default_rendezvous_url(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        DEFAULT_PUBLIC_RENDEZVOUS_URL
    } else {
        trimmed
    }
}

pub fn resolve_default_relay_fallback<'a>(
    ws_relay: Option<&'a str>,
    peer_relay: &str,
    direct_addrs: &[String],
) -> Option<&'a str> {
    let ws = ws_relay.map(str::trim).filter(|s| !s.is_empty());
    if ws.is_some() {
        ws
    } else if peer_relay.trim().is_empty() && !addrs_are_loopback_only(direct_addrs) {
        Some(DEFAULT_PUBLIC_RELAY_URL)
    } else {
        None
    }
}

pub fn shared_runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("fastdesk-mobile-rt")
            .build()
            .expect("create tokio runtime")
    })
}

pub fn tunnel_registry() -> &'static TunnelRegistry {
    static REG: OnceLock<TunnelRegistry> = OnceLock::new();
    REG.get_or_init(TunnelRegistry::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{
        build_qr_uri, parse_qr_uri, DeviceAnnouncement, QrPairingPayload, WorkspaceKeys,
        CTX_META, CTX_NAMESPACE, CTX_TUNNEL_AUTH, FRAME_AUTH_REQ, FRAME_MAGIC, KDF_ITERATIONS,
        KDF_SALT,
    };
    use crate::rendezvous::{announce_self, fetch_peers, AnnounceBody, BlindedPeerRecord, DiscoveredPeer};
    use crate::sidecar::{
        build_png_clipboard_payload, build_text_clipboard_payload, download_remote_file,
        fetch_preview, get_clipboard, get_display_scale, list_remote_files, push_clipboard,
        send_system_action, set_display_scale, set_privacy_screen, sha256_hex,
        upload_remote_file,
    };
    use crate::touch::{
        shortcut_to_events, MobileShortcut, MoonlightInputEvent, TouchInputTranslator, TouchMode,
        TouchPhase, TouchPoint, BUTTON_ACTION_PRESS, BUTTON_ACTION_RELEASE, BUTTON_LEFT,
        BUTTON_RIGHT, MOD_CTRL, MOD_SHIFT,
    };
    use crate::tunnel::{
        authenticate_client_connection, build_endpoint_addr, build_iroh_endpoint,
        decode_tcp_proxy_header, decode_udp_datagram_frame, encode_tcp_proxy_header,
        encode_udp_datagram_frame, serve_test_host_connection, CHANNEL_AUDIO, CHANNEL_CONTROL,
        CHANNEL_VIDEO, FASTDESK_TUNNEL_ALPN,
    };
    use axum::{
        body::Bytes,
        extract::{Path, Query, State},
        http::{HeaderMap, StatusCode},
        routing::{get, post},
        Json, Router,
    };
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use hmac::{Hmac, Mac};
    use pbkdf2::pbkdf2_hmac;
    use serde_json::{json, Value};
    use sha2::Sha256;
    use std::collections::HashMap;
    use std::ffi::{CStr, CString};
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream, UdpSocket};

    #[test]
    fn test_kdf_and_domain_separation_vectors() {
        let pass = "amber-atlas-cedar-delta-42";
        let keys = WorkspaceKeys::from_passphrase(pass).unwrap();

        // Cross-check independently against raw PBKDF2-HMAC-SHA256 + BLAKE3
        let mut expected_master = [0u8; 64];
        pbkdf2_hmac::<Sha256>(pass.as_bytes(), KDF_SALT, KDF_ITERATIONS, &mut expected_master);
        assert_eq!(keys.master_key_for_test(), &expected_master);

        let expected_ns = blake3::derive_key(CTX_NAMESPACE, &expected_master);
        let expected_meta = blake3::derive_key(CTX_META, &expected_master);
        let expected_auth = blake3::derive_key(CTX_TUNNEL_AUTH, &expected_master);

        assert_eq!(keys.namespace_bytes(), &expected_ns);
        assert_eq!(keys.namespace_id(), hex::encode(expected_ns));
        assert_eq!(keys.namespace_id().len(), 64);
        assert!(keys.namespace_id().chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
        assert_eq!(keys.meta_key(), &expected_meta);
        assert_eq!(keys.auth_key(), &expected_auth);

        // Domain separation: all 3 derived keys must be distinct
        assert_ne!(keys.namespace_bytes(), keys.meta_key());
        assert_ne!(keys.meta_key(), keys.auth_key());
        assert_ne!(keys.namespace_bytes(), keys.auth_key());

        // Different passphrase produces totally different keys
        let other = WorkspaceKeys::from_passphrase("amber-atlas-cedar-delta-43").unwrap();
        assert_ne!(keys.namespace_id(), other.namespace_id());
    }

    #[test]
    fn test_chacha20poly1305_announcement_and_wrong_passphrase_isolation() {
        let keys_a = WorkspaceKeys::from_passphrase("workspace-secret-alpha").unwrap();
        let keys_b = WorkspaceKeys::from_passphrase("workspace-secret-beta").unwrap();

        let ann = DeviceAnnouncement {
            device_id: "dev-workstation".into(),
            hostname: "DEMO-WORKSTATION".into(),
            os: "Windows".into(),
            endpoint_id: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            direct_addrs: vec!["192.168.1.50:27989".into()],
            relay_url: Some("https://relay.example.com".into()),
            media_port: 27989,
            sidecar_port: 27995,
            codec_summary: "HEVC 10-bit 4:4:4".into(),
            ssh_user: Some("demo".into()),
            media_ready: Some(true),
            media_engine: "Apollo".into(),
            mac_addrs: Vec::new(),
        };

        // Also ensure Desktop announcements with null relay_url/ssh_user deserialize cleanly
        let desktop_null_json = r#"{"device_id":"mac1","hostname":"MacBook","os":"macOS","endpoint_id":"ep1","direct_addrs":[],"relay_url":null,"media_port":47989,"sidecar_port":27995,"codec_summary":"","ssh_user":null}"#;
        let parsed_desktop: DeviceAnnouncement = serde_json::from_str(desktop_null_json).unwrap();
        assert_eq!(parsed_desktop.relay_url, None);
        assert_eq!(parsed_desktop.ssh_user, None);

        let fixed_nonce = [7u8; 12];
        let b64 = keys_a.encrypt_announcement_with_nonce(&ann, &fixed_nonce).unwrap();
        let raw = STANDARD.decode(&b64).unwrap();
        assert_eq!(&raw[..12], &fixed_nonce);
        assert!(raw.len() > 12 + 16);

        let dec = keys_a.decrypt_announcement(&b64).unwrap();
        assert_eq!(dec, ann);

        // Wrong workspace key must fail AEAD authentication
        assert!(keys_b.decrypt_announcement(&b64).is_err());

        // Tampering any byte of ciphertext must fail AEAD authentication
        let mut tampered = raw.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xFF;
        let tampered_b64 = STANDARD.encode(tampered);
        assert!(keys_a.decrypt_announcement(&tampered_b64).is_err());
    }

    #[test]
    fn test_qr_uri_roundtrip_and_validation() {
        let payload = QrPairingPayload {
            device_group_id: String::new(),
            v: 1,
            passphrase: "maple-ridge-topaz-glade-88".into(),
            rendezvous_url: "https://rv.fastdesk.example".into(),
            relay_url: "https://relay.fastdesk.example".into(),
            invite_code: "INV-2026-DEMO".into(),
            peer_endpoint_id: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            peer_name: "DEMO-WORKSTATION".into(),
            peer_os: "windows".into(),
            peer_direct_addrs: vec!["192.168.1.50:27989".into()],
            peer_media_port: 27989,
            peer_sidecar_port: 27995,
        };
        let uri = build_qr_uri(&payload).unwrap();
        assert!(uri.starts_with("fastdesk://join?data="));
        let data_part = uri.strip_prefix("fastdesk://join?data=").unwrap();
        assert!(!data_part.contains('='), "QR URI data must use base64url_nopad");

        let parsed = parse_qr_uri(&uri).unwrap();
        assert_eq!(parsed, payload);

        let relay_payload = crate::crypto::RelayConfigPayload {
            v: 1,
            relay_url: "https://relay.example.com".into(),
            rendezvous_url: "https://relay.example.com".into(),
            access_token: "tok-abc".into(),
            region_label: "HK-01".into(),
        };
        let ruri = crate::crypto::build_relay_uri(&relay_payload).unwrap();
        assert_eq!(crate::crypto::parse_relay_uri(&ruri).unwrap(), relay_payload);

        assert!(parse_qr_uri("https://example.com/join?data=abc").is_err());
        assert!(parse_qr_uri("fastdesk://other?data=abc").is_err());
        assert!(parse_qr_uri("fastdesk://join?data=not_base64").is_err());
    }

    #[test]
    fn test_tunnel_hmac_frame_encoding_and_clock_skew() {
        let keys = WorkspaceKeys::from_passphrase("tunnel-auth-test-pass").unwrap();
        let client_id = [0x11u8; 32];
        let host_id = [0x22u8; 32];
        let t_now = 1_765_000_020_u64; // bucket = 29416667

        let frame = keys.build_tunnel_auth_frame(&client_id, &host_id, t_now);
        assert_eq!(frame.len(), 42);
        assert_eq!(frame[0], FRAME_MAGIC);
        assert_eq!(frame[1], FRAME_AUTH_REQ);
        assert_eq!(u64::from_be_bytes(frame[2..10].try_into().unwrap()), t_now);

        // Verify independent HMAC calculation
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(keys.auth_key()).unwrap();
        mac.update(&client_id);
        mac.update(&host_id);
        mac.update(&(t_now / 60).to_be_bytes());
        assert_eq!(&frame[10..42], mac.finalize().into_bytes().as_slice());

        // Same minute, -1 minute, +1 minute accepted
        assert!(keys.verify_tunnel_auth_frame(&client_id, &host_id, &frame, t_now));
        assert!(keys.verify_tunnel_auth_frame(&client_id, &host_id, &frame, t_now - 60));
        assert!(keys.verify_tunnel_auth_frame(&client_id, &host_id, &frame, t_now + 60));

        // +/- 2 minutes rejected
        assert!(!keys.verify_tunnel_auth_frame(&client_id, &host_id, &frame, t_now + 120));
        assert!(!keys.verify_tunnel_auth_frame(&client_id, &host_id, &frame, t_now - 120));

        // Wrong endpoint IDs or wrong passphrase rejected
        assert!(!keys.verify_tunnel_auth_frame(&[0x99u8; 32], &host_id, &frame, t_now));
        assert!(!keys.verify_tunnel_auth_frame(&client_id, &[0x88u8; 32], &frame, t_now));
        let wrong_keys = WorkspaceKeys::from_passphrase("wrong-pass").unwrap();
        assert!(!wrong_keys.verify_tunnel_auth_frame(&client_id, &host_id, &frame, t_now));
    }

    #[test]
    fn test_udp_and_tcp_frame_codecs() {
        let tcp_hdr = encode_tcp_proxy_header(27995);
        assert_eq!(tcp_hdr, [0xFD, 0x01, 0x6D, 0x5B]);
        assert_eq!(decode_tcp_proxy_header(&tcp_hdr).unwrap(), 27995);

        let udp = encode_udp_datagram_frame(CHANNEL_VIDEO, 27998, b"nalu-slice");
        assert_eq!(udp[0], 1);
        assert_eq!(u16::from_be_bytes([udp[1], udp[2]]), 27998);
        let (ch, port, payload) = decode_udp_datagram_frame(&udp).unwrap();
        assert_eq!(ch, CHANNEL_VIDEO);
        assert_eq!(port, 27998);
        assert_eq!(payload, b"nalu-slice");
        assert!(decode_udp_datagram_frame(&[9, 0, 1]).is_err());
    }

    #[test]
    fn test_touch_trackpad_and_direct_gestures() {
        // 1. Trackpad relative move + tap + double-tap drag-lock + two-finger scroll & right-click
        let mut tr = TouchInputTranslator::new(TouchMode::TrackpadRelative, 400.0, 800.0, 2560, 1600);
        let evs = tr.process_touches(
            &[TouchPoint { id: 1, x: 100.0, y: 100.0, phase: TouchPhase::Began }],
            1000,
        );
        assert!(evs.is_empty());

        let evs = tr.process_touches(
            &[TouchPoint { id: 1, x: 120.0, y: 110.0, phase: TouchPhase::Moved }],
            1020,
        );
        assert!(matches!(evs.as_slice(), [MoonlightInputEvent::MouseMoveRel { dx: 1.., dy: 1.. }]), "{evs:?}");

        // Quick single tap -> left press, released shortly after unless another touch holds it
        let _ = tr.process_touches(
            &[TouchPoint { id: 1, x: 120.0, y: 110.0, phase: TouchPhase::Cancelled }],
            1040,
        );
        let _ = tr.process_touches(
            &[TouchPoint { id: 2, x: 50.0, y: 50.0, phase: TouchPhase::Began }],
            2000,
        );
        let tap_evs = tr.process_touches(
            &[TouchPoint { id: 2, x: 51.0, y: 51.0, phase: TouchPhase::Ended }],
            2090,
        );
        assert_eq!(
            tap_evs,
            vec![MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_PRESS, button: BUTTON_LEFT }]
        );

        // Tap, then hold & drag -> the same press continues (REL moves, RELEASE on lift without MouseMoveAbs)
        let _ = tr.process_touches(
            &[TouchPoint { id: 3, x: 50.0, y: 50.0, phase: TouchPhase::Began }],
            2180,
        );
        let drag_evs = tr.process_touches(
            &[TouchPoint { id: 3, x: 80.0, y: 50.0, phase: TouchPhase::Moved }],
            2720,
        );
        assert!(matches!(drag_evs.as_slice(), [MoonlightInputEvent::MouseMoveRel { .. }]));
        let up_evs = tr.process_touches(
            &[TouchPoint { id: 3, x: 80.0, y: 50.0, phase: TouchPhase::Ended }],
            2800,
        );
        assert_eq!(
            up_evs,
            vec![MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_RELEASE, button: BUTTON_LEFT }]
        );

        // Two-finger tap -> right click
        let _ = tr.process_touches(
            &[
                TouchPoint { id: 4, x: 100.0, y: 200.0, phase: TouchPhase::Began },
                TouchPoint { id: 5, x: 140.0, y: 200.0, phase: TouchPhase::Began },
            ],
            3000,
        );
        let _ = tr.process_touches(
            &[TouchPoint { id: 4, x: 100.0, y: 200.0, phase: TouchPhase::Ended }],
            3060,
        );
        let right_evs = tr.process_touches(
            &[TouchPoint { id: 5, x: 140.0, y: 200.0, phase: TouchPhase::Ended }],
            3070,
        );
        assert_eq!(
            right_evs,
            vec![
                MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_PRESS, button: BUTTON_RIGHT },
                MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_RELEASE, button: BUTTON_RIGHT },
            ]
        );

        // Two-finger parallel scroll -> HighResScroll
        let _ = tr.process_touches(
            &[
                TouchPoint { id: 6, x: 100.0, y: 200.0, phase: TouchPhase::Began },
                TouchPoint { id: 7, x: 140.0, y: 200.0, phase: TouchPhase::Began },
            ],
            4000,
        );
        let scroll_evs = tr.process_touches(
            &[
                TouchPoint { id: 6, x: 100.0, y: 220.0, phase: TouchPhase::Moved },
                TouchPoint { id: 7, x: 140.0, y: 220.0, phase: TouchPhase::Moved },
            ],
            4030,
        );
        assert!(matches!(scroll_evs[0], MoonlightInputEvent::HighResScroll { delta_v, .. } if delta_v > 0));

        // 2. DirectTouch exact center & pinch-zoom projection
        let mut dt = TouchInputTranslator::new(TouchMode::DirectTouch, 800.0, 600.0, 2560, 1600);
        // Fit rect: 2560x1600 (1.6 aspect) inside 800x600 -> width=800, height=500, fit_y=50..550
        assert_eq!(dt.view_to_stream_coords(400.0, 300.0), (1280, 800));
        assert_eq!(dt.view_to_stream_coords(0.0, 50.0), (0, 0));
        assert_eq!(dt.view_to_stream_coords(800.0, 550.0), (2560, 1600));

        // Zoom 2x centered -> point at (600, 300) is +200px from center -> +100px unzoomed -> 500/800 = 62.5% = 1600
        let zp = dt.apply_pinch_pan(2.0, 0.0, 0.0);
        assert!(matches!(zp, MoonlightInputEvent::ViewportChanged { zoom, .. } if (zoom - 2.0).abs() < 0.01));
        assert_eq!(dt.view_to_stream_coords(600.0, 300.0), (1600, 800));
        assert_eq!(dt.view_to_stream_coords(800.0, 300.0), (1920, 800));

        // Pan all the way left (negative pan_x exposes right edge of desktop)
        let _ = dt.apply_pinch_pan(1.0, -800.0, 0.0);
        assert_eq!(dt.view_to_stream_coords(800.0, 300.0), (2560, 800));

        // Virtual shortcut sequence check
        let tm = shortcut_to_events(MobileShortcut::TaskMgr);
        assert_eq!(tm.len(), 6);
        assert_eq!(
            tm[2],
            MoonlightInputEvent::Keyboard {
                vk: 0x1B,
                down: true,
                modifiers: MOD_CTRL | MOD_SHIFT
            }
        );

        // Cancelled during DirectTouch drag must release held left mouse button
        let mut dt_cancel = TouchInputTranslator::new(TouchMode::DirectTouch, 800.0, 600.0, 2560, 1600);
        let _ = dt_cancel.process_touches(
            &[TouchPoint { id: 10, x: 100.0, y: 100.0, phase: TouchPhase::Began }],
            1000,
        );
        let drag_start = dt_cancel.process_touches(
            &[TouchPoint { id: 10, x: 160.0, y: 100.0, phase: TouchPhase::Moved }],
            1550,
        );
        assert!(drag_start.iter().any(|e| matches!(
            e,
            MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_PRESS, button: BUTTON_LEFT }
        )));
        let cancel_evs = dt_cancel.process_touches(
            &[TouchPoint { id: 10, x: 160.0, y: 100.0, phase: TouchPhase::Cancelled }],
            1590,
        );
        assert!(cancel_evs.iter().any(|e| matches!(
            e,
            MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_RELEASE, button: BUTTON_LEFT }
        )));
    }

    #[test]
    fn test_sidecar_payload_formatting() {
        let text_p = build_text_clipboard_payload("hello fastdesk");
        assert_eq!(text_p.kind, "text");
        assert_eq!(text_p.text.as_deref(), Some("hello fastdesk"));
        assert!(text_p.png_base64.is_none());
        assert_eq!(text_p.sha256, sha256_hex(b"hello fastdesk"));

        let png_bytes = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        let img_p = build_png_clipboard_payload(&png_bytes);
        assert_eq!(img_p.kind, "image");
        assert_eq!(img_p.sha256, sha256_hex(&png_bytes));
        assert_eq!(img_p.png_base64.as_deref(), Some(STANDARD.encode(&png_bytes).as_str()));
    }

    #[test]
    fn test_blinded_rendezvous_and_sidecar_http_end_to_end() {
        #[derive(Default)]
        struct MockState {
            rooms: Mutex<HashMap<String, Vec<BlindedPeerRecord>>>,
            last_invite: Mutex<String>,
            clip: Mutex<Option<crate::sidecar::ClipboardPayload>>,
            files: Mutex<HashMap<String, Vec<u8>>>,
            scale: Mutex<u32>,
            privacy: Mutex<bool>,
            last_action: Mutex<String>,
        }

        async fn post_announce(
            State(st): State<Arc<MockState>>,
            Path(ns): Path<String>,
            headers: HeaderMap,
            Json(body): Json<AnnounceBody>,
        ) -> StatusCode {
            let invite = headers
                .get("x-invite-code")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            *st.last_invite.lock().unwrap() = invite;
            let mut rooms = st.rooms.lock().unwrap();
            let list = rooms.entry(ns).or_default();
            list.retain(|p| p.device_id != body.device_id);
            list.push(BlindedPeerRecord {
                device_id: body.device_id,
                ciphertext_b64: body.ciphertext_b64,
                updated_at: 0,
            });
            StatusCode::OK
        }

        async fn get_peers(
            State(st): State<Arc<MockState>>,
            Path(ns): Path<String>,
        ) -> Json<Value> {
            let list = st
                .rooms
                .lock()
                .unwrap()
                .get(&ns)
                .cloned()
                .unwrap_or_default();
            Json(json!({ "peers": list }))
        }

        async fn sc_preview(Query(_q): Query<HashMap<String, String>>) -> Json<Value> {
            Json(json!({
                "ok": true,
                "source": "live",
                "mime": "image/jpeg",
                "data_base64": STANDARD.encode(b"fakejpeg"),
                "sha256": sha256_hex(b"fakejpeg"),
            }))
        }

        async fn sc_get_clip(State(st): State<Arc<MockState>>) -> Json<Value> {
            let p = st.clip.lock().unwrap().clone();
            Json(json!({ "changed": p.is_some(), "payload": p }))
        }

        async fn sc_post_clip(
            State(st): State<Arc<MockState>>,
            Json(p): Json<crate::sidecar::ClipboardPayload>,
        ) -> Json<Value> {
            *st.clip.lock().unwrap() = Some(p);
            Json(json!({ "ok": true }))
        }

        async fn sc_files_list(State(st): State<Arc<MockState>>) -> Json<Value> {
            let entries: Vec<Value> = st
                .files
                .lock()
                .unwrap()
                .iter()
                .map(|(name, bytes)| {
                    json!({
                        "name": name,
                        "path": format!("/desktop/{name}"),
                        "is_dir": false,
                        "size": bytes.len(),
                        "modified_ts": 1765000000u64,
                    })
                })
                .collect();
            Json(json!({
                "ok": true,
                "current_dir": "/desktop",
                "parent_dir": "/",
                "entries": entries,
            }))
        }

        async fn sc_files_upload(
            State(st): State<Arc<MockState>>,
            Query(q): Query<HashMap<String, String>>,
            body: Bytes,
        ) -> Json<Value> {
            let name = q.get("name").cloned().unwrap_or_else(|| "file.bin".into());
            let len = body.len();
            st.files.lock().unwrap().insert(name.clone(), body.to_vec());
            Json(json!({ "ok": true, "saved_path": format!("/desktop/{name}"), "bytes": len }))
        }

        async fn sc_files_download(
            State(st): State<Arc<MockState>>,
            Query(q): Query<HashMap<String, String>>,
        ) -> Result<Bytes, StatusCode> {
            let p = q.get("path").cloned().unwrap_or_default();
            let name = p.rsplit('/').next().unwrap_or(&p);
            st.files
                .lock()
                .unwrap()
                .get(name)
                .cloned()
                .map(Bytes::from)
                .ok_or(StatusCode::NOT_FOUND)
        }

        async fn sc_scale_get(State(st): State<Arc<MockState>>) -> Json<Value> {
            let p = *st.scale.lock().unwrap();
            Json(json!({ "ok": true, "percent": p, "recommended": 150, "available": [100, 125, 150, 175, 200] }))
        }

        async fn sc_scale_post(
            State(st): State<Arc<MockState>>,
            Json(v): Json<Value>,
        ) -> Json<Value> {
            let p = v.get("percent").and_then(|x| x.as_u64()).unwrap_or(100) as u32;
            *st.scale.lock().unwrap() = p;
            Json(json!({ "ok": true, "percent": p, "recommended": 150, "available": [100, 125, 150, 175, 200] }))
        }

        async fn sc_privacy(State(st): State<Arc<MockState>>, Json(v): Json<Value>) -> Json<Value> {
            let en = v.get("enabled").and_then(|x| x.as_bool()).unwrap_or(false);
            *st.privacy.lock().unwrap() = en;
            Json(json!({ "ok": true }))
        }

        async fn sc_action(State(st): State<Arc<MockState>>, Json(v): Json<Value>) -> Json<Value> {
            let act = v.get("action").and_then(|x| x.as_str()).unwrap_or("").to_string();
            *st.last_action.lock().unwrap() = act;
            Json(json!({ "ok": true }))
        }

        shared_runtime().block_on(async {
            let state = Arc::new(MockState {
                scale: Mutex::new(125),
                ..Default::default()
            });
            let app = Router::new()
                .route("/v1/rooms/{ns}/announce", post(post_announce))
                .route("/v1/rooms/{ns}/peers", get(get_peers))
                .route("/v1/preview", get(sc_preview))
                .route("/v1/clipboard", get(sc_get_clip).post(sc_post_clip))
                .route("/v1/files/list", get(sc_files_list))
                .route("/v1/files/upload", post(sc_files_upload))
                .route("/v1/files/download", get(sc_files_download))
                .route("/v1/display-scale", get(sc_scale_get).post(sc_scale_post))
                .route("/v1/privacy", post(sc_privacy))
                .route("/v1/system-action", post(sc_action))
                .with_state(state.clone());

            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                axum::serve(listener, app).await.unwrap();
            });
            let base = format!("http://{addr}");

            // Test Blinded Rendezvous + wrong-passphrase filtering in same room
            let keys = WorkspaceKeys::from_passphrase("studio-lab-pass").unwrap();
            let wrong = WorkspaceKeys::from_passphrase("intruder-pass").unwrap();

            let ann_host = DeviceAnnouncement {
                device_id: "host-demo".into(),
                hostname: "workstation-01".into(),
                os: "Windows".into(),
                endpoint_id: "ep-host".into(),
                direct_addrs: vec!["192.168.50.10:27989".into()],
                relay_url: Some("https://relay.example.com".into()),
                media_port: 27989,
                sidecar_port: 27995,
                codec_summary: "HEVC 10-bit 4:4:4".into(),
                ssh_user: Some("demo".into()),
                media_ready: Some(true),
                media_engine: "Apollo".into(),
                mac_addrs: Vec::new(),
            };
            announce_self(&base, "INV-999", &keys, &ann_host, Some(90))
                .await
                .unwrap();
            assert_eq!(state.last_invite.lock().unwrap().as_str(), "INV-999");

            // Inject a peer encrypted with wrong key into the same namespace bucket
            let rogue_ct = wrong
                .encrypt_announcement(&DeviceAnnouncement {
                    device_id: "rogue".into(),
                    ..ann_host.clone()
                })
                .unwrap();
            state
                .rooms
                .lock()
                .unwrap()
                .get_mut(keys.namespace_id())
                .unwrap()
                .push(BlindedPeerRecord {
                    device_id: "rogue".into(),
                    ciphertext_b64: rogue_ct,
                    updated_at: 0,
                });

            let peers = fetch_peers(&base, "INV-999", &keys, Some("mobile-ios"))
                .await
                .unwrap();
            assert_eq!(peers.len(), 1);
            assert_eq!(peers[0].hostname, "workstation-01");
            assert_eq!(peers[0].link_mode, "lan");

            // Test Sidecar REST helpers
            let prev = fetch_preview(&base, "tok-123", true, 640).await.unwrap();
            assert!(prev.ok);
            assert_eq!(prev.source, "live");

            let clip_payload = build_text_clipboard_payload("synced from iphone");
            push_clipboard(&base, "tok-123", &clip_payload).await.unwrap();
            let got_clip = get_clipboard(&base, "tok-123", None).await.unwrap();
            assert!(got_clip.changed);
            assert_eq!(got_clip.payload.unwrap().text.as_deref(), Some("synced from iphone"));

            upload_remote_file(&base, "tok-123", "::desktop", "notes.txt", b"fastdesk-mobile".to_vec())
                .await
                .unwrap();
            let listed = list_remote_files(&base, "tok-123", Some("::desktop")).await.unwrap();
            assert_eq!(listed.entries.len(), 1);
            assert_eq!(listed.entries[0].name, "notes.txt");
            let dl = download_remote_file(&base, "tok-123", "/desktop/notes.txt")
                .await
                .unwrap();
            assert_eq!(dl, b"fastdesk-mobile");

            set_privacy_screen(&base, "tok-123", true).await.unwrap();
            assert!(*state.privacy.lock().unwrap());
            send_system_action(&base, "tok-123", "lock", None).await.unwrap();
            assert_eq!(state.last_action.lock().unwrap().as_str(), "lock");

            let sc1 = get_display_scale(&base, "tok-123").await.unwrap();
            assert_eq!(sc1.percent, 125);
            let sc2 = set_display_scale(&base, "tok-123", 175).await.unwrap();
            assert_eq!(sc2.percent, 175);
        });
    }

    #[test]
    fn test_iroh_tunnel_auth_tcp_proxy_and_udp_datagrams() {
        shared_runtime().block_on(async {
            let keys = WorkspaceKeys::from_passphrase("iroh-tunnel-e2e-pass").unwrap();
            let wrong_keys = WorkspaceKeys::from_passphrase("iroh-tunnel-wrong-pass").unwrap();

            // Local TCP echo service simulating Sidecar/Apollo
            let tcp_echo_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let echo_addr: SocketAddr = tcp_echo_listener.local_addr().unwrap();
            tokio::spawn(async move {
                while let Ok((mut sock, _)) = tcp_echo_listener.accept().await {
                    tokio::spawn(async move {
                        let mut buf = [0u8; 1024];
                        while let Ok(n) = sock.read(&mut buf).await {
                            if n == 0 || sock.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                        }
                    });
                }
            });

            // Host iroh endpoint (loopback direct addr, no external network dependency)
            let host_ep = build_iroh_endpoint(None, true).await.unwrap();
            let host_id = host_ep.id();
            let host_bound_addrs = host_ep.bound_sockets();
            let direct_addrs: Vec<String> = host_bound_addrs
                .into_iter()
                .map(|sa| {
                    if sa.ip().is_unspecified() {
                        SocketAddr::from(([127, 0, 0, 1], sa.port())).to_string()
                    } else {
                        sa.to_string()
                    }
                })
                .collect();

            let host_ep_clone = host_ep.clone();
            let keys_clone = keys.clone();
            let host_conns = Arc::new(std::sync::Mutex::new(Vec::new()));
            let host_conns_clone = host_conns.clone();
            tokio::spawn(async move {
                while let Some(incoming) = host_ep_clone.accept().await {
                    if let Ok(conn) = incoming.await {
                        host_conns_clone.lock().unwrap().push(conn.clone());
                        let ep_c = host_ep_clone.clone();
                        let k_c = keys_clone.clone();
                        tokio::spawn(async move {
                            let _ = serve_test_host_connection(
                                ep_c,
                                conn,
                                k_c,
                                Some(echo_addr),
                                true,
                            )
                            .await;
                        });
                    }
                }
            });

            // 1. Wrong passphrase must be denied on Stream #0
            let bad_client = build_iroh_endpoint(None, false).await.unwrap();
            let addr = build_endpoint_addr(&host_id.to_string(), &direct_addrs, None).unwrap();
            let bad_conn = bad_client.connect(addr.clone(), FASTDESK_TUNNEL_ALPN).await.unwrap();
            let auth_res =
                authenticate_client_connection(&bad_client, &bad_conn, &wrong_keys, host_id).await;
            assert!(auth_res.is_err(), "wrong workspace key must fail Stream #0 auth");
            bad_client.close().await;

            // 2. Valid passphrase connects via TunnelRegistry, opens loopback TCP + UDP proxies
            let peer = DiscoveredPeer {
                device_id: "host-1".into(),
                hostname: "win-local".into(),
                os: "Windows".into(),
                endpoint_id: host_id.to_string(),
                direct_addrs,
                relay_url: String::new(),
                media_port: 27989,
                sidecar_port: 27995,
                codec_summary: "HEVC 10-bit 4:4:4".into(),
                ssh_user: "demo".into(),
                media_ready: Some(true),
                media_engine: "Apollo".into(),
                mac_addrs: Vec::new(),
                updated_at: 0,
                online: true,
                link_mode: "lan".into(),
                rtt_ms: None,
            };

            let reg = TunnelRegistry::new();
            let conn_res = reg.connect_peer(&keys, &peer).await.unwrap();
            assert!(conn_res.local_sidecar_port > 0);
            assert!(conn_res.local_video_udp_port > 0);

            // Verify TCP proxy BiStream -> echo server roundtrip
            let mut tcp = TcpStream::connect(("127.0.0.1", conn_res.local_sidecar_port))
                .await
                .unwrap();
            tcp.write_all(b"GET /v1/health HTTP/1.1\r\n\r\n").await.unwrap();
            let mut tcp_buf = [0u8; 64];
            let n = tcp.read(&mut tcp_buf).await.unwrap();
            assert_eq!(&tcp_buf[..n], b"GET /v1/health HTTP/1.1\r\n\r\n");

            // Verify UDP datagram channel 1 (video), 2 (control), 3 (audio) roundtrips
            for (udp_port, _ch) in [
                (conn_res.local_video_udp_port, CHANNEL_VIDEO),
                (conn_res.local_control_udp_port, CHANNEL_CONTROL),
                (conn_res.local_audio_udp_port, CHANNEL_AUDIO),
            ] {
                let u = UdpSocket::bind("127.0.0.1:0").await.unwrap();
                u.connect(("127.0.0.1", udp_port)).await.unwrap();
                u.send(b"fastdesk-udp-ping").await.unwrap();
                let mut rbuf = [0u8; 64];
                let rn = tokio::time::timeout(
                    std::time::Duration::from_secs(3),
                    u.recv(&mut rbuf),
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(&rbuf[..rn], b"fastdesk-udp-ping");
            }

            // Verify jumbo UDP (> 1300 bytes) roundtrip via QUIC UniStream fallback
            {
                let u = UdpSocket::bind("127.0.0.1:0").await.unwrap();
                u.connect(("127.0.0.1", conn_res.local_video_udp_port)).await.unwrap();
                let jumbo = vec![0xA5u8; 1600];
                u.send(&jumbo).await.unwrap();
                let mut rbuf = vec![0u8; 2048];
                let rn = tokio::time::timeout(
                    std::time::Duration::from_secs(3),
                    u.recv(&mut rbuf),
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(&rbuf[..rn], jumbo.as_slice());
            }

            let status = reg.status(conn_res.session_id).unwrap();
            assert!(status.connected);
            assert!(status.tx_bytes > 0 && status.rx_bytes > 0);

            // A connection that ended comes back with the next request, on the same local port.
            for _ in 0..2 {
                for old in host_conns.lock().unwrap().drain(..) {
                    old.close(0u32.into(), b"gone");
                }
                while reg.status(conn_res.session_id).unwrap().connected {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                let mut again = Vec::new();
                for n in 0..3u8 {
                    again.push(tokio::spawn(async move {
                        let mut tcp = TcpStream::connect(("127.0.0.1", conn_res.local_sidecar_port)).await.unwrap();
                        tcp.write_all(&[n; 9]).await.unwrap();
                        let mut back = [0u8; 9];
                        tcp.read_exact(&mut back).await.unwrap();
                        assert_eq!(back, [n; 9]);
                    }));
                }
                for one in again {
                    one.await.unwrap();
                }
                assert!(reg.status(conn_res.session_id).unwrap().connected);
                assert_eq!(host_conns.lock().unwrap().len(), 1, "requests that come together share one connection");
            }
            assert!(reg.disconnect(conn_res.session_id).await);

            host_ep.close().await;
        });
    }

    /// A computer that loses the first `cut` answers. An older one does not know the question
    /// whether it types a repeated text once.
    async fn losing_host(cut: usize, old: bool) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Value>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let texts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = texts.clone();
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = listener.accept().await {
                let mut got = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = tcp.read(&mut buf).await.unwrap_or(0);
                    got.extend_from_slice(&buf[..n]);
                    if n == 0 || got.starts_with(b"GET") || got.ends_with(b"}") {
                        break;
                    }
                }
                let got = String::from_utf8_lossy(&got).into_owned();
                let (status, body) = if got.starts_with("GET") {
                    if old { ("405 Method Not Allowed", "") } else { ("200 OK", r#"{"once":true}"#) }
                } else {
                    let mut seen = seen.lock().unwrap();
                    seen.push(serde_json::from_str(&got[got.find("\r\n\r\n").unwrap() + 4..]).unwrap());
                    if seen.len() <= cut {
                        continue;
                    }
                    ("200 OK", r#"{"ok":true}"#)
                };
                let reply = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                let _ = tcp.write_all(reply.as_bytes()).await;
            }
        });
        (base, texts)
    }

    #[test]
    fn a_text_lost_with_its_connection_is_sent_again() {
        shared_runtime().block_on(async {
            let (base, texts) = losing_host(2, false).await;
            assert_eq!(crate::sidecar::sidecar_input_text(&base, "t", "你好").await.unwrap()["ok"], true);
            let texts = texts.lock().unwrap();
            assert_eq!(texts.len(), 3);
            assert!(texts.iter().all(|t| t == &texts[0] && t["text"] == "你好" && t["id"].as_str().unwrap().len() == 32));
        });
    }

    #[test]
    fn an_older_computer_never_gets_a_text_twice() {
        shared_runtime().block_on(async {
            let (base, texts) = losing_host(1, true).await;
            assert_eq!(crate::sidecar::sidecar_input_text(&base, "t", "你好").await.unwrap_err(), crate::sidecar::TEXT_LOST);
            assert_eq!(texts.lock().unwrap().len(), 1);
        });
    }

    #[test]
    fn test_c_abi_ffi_smoke() {
        let pass = CString::new("c-abi-passphrase").unwrap();
        let ws_ptr = ffi::fastdesk_mobile_derive_workspace_json(pass.as_ptr());
        let ws_json: Value = serde_json::from_str(
            unsafe { CStr::from_ptr(ws_ptr) }.to_str().unwrap(),
        )
        .unwrap();
        ffi::fastdesk_mobile_free_string(ws_ptr);
        assert_eq!(ws_json["ok"], true);
        assert_eq!(ws_json["namespace_id"].as_str().unwrap().len(), 64);

        let payload_json = CString::new(
            json!({
                "v": 1,
                "passphrase": "c-abi-passphrase",
                "rendezvous_url": "https://rv.fastdesk.test",
                "relay_url": "https://relay.fastdesk.test",
                "invite_code": "DEMO-01"
            })
            .to_string(),
        )
        .unwrap();
        let built_ptr = ffi::fastdesk_mobile_build_qr_uri(payload_json.as_ptr());
        let built: Value = serde_json::from_str(
            unsafe { CStr::from_ptr(built_ptr) }.to_str().unwrap(),
        )
        .unwrap();
        ffi::fastdesk_mobile_free_string(built_ptr);
        let uri_c = CString::new(built["uri"].as_str().unwrap()).unwrap();

        let parsed_ptr = ffi::fastdesk_mobile_parse_qr_uri(uri_c.as_ptr());
        let parsed: Value = serde_json::from_str(
            unsafe { CStr::from_ptr(parsed_ptr) }.to_str().unwrap(),
        )
        .unwrap();
        ffi::fastdesk_mobile_free_string(parsed_ptr);
        assert_eq!(parsed["ok"], true);
        assert_eq!(parsed["invite_code"], "DEMO-01");

        // Touch translator C ABI
        let tr = ffi::fastdesk_mobile_touch_create(1, 1000.0, 500.0, 2000, 1000);
        assert!(!tr.is_null());
        let pts = [
            ffi::FdTouchPoint { id: 1, x: 500.0, y: 250.0, phase: 0 },
            ffi::FdTouchPoint { id: 1, x: 500.0, y: 250.0, phase: 2 },
        ];
        let mut out = [ffi::FdInputEvent {
            kind: 0,
            a: 0,
            b: 0,
            c: 0,
            d: 0,
            u8_a: 0,
            u8_b: 0,
            f_a: 0.0,
            f_b: 0.0,
            f_c: 0.0,
        }; 8];
        let count = ffi::fastdesk_mobile_touch_process(tr, pts.as_ptr(), pts.len(), 100, out.as_mut_ptr(), 8);
        assert_eq!(count, 2); // The tap's button is released by a later tick.
        assert!(ffi::fastdesk_mobile_touch_pending_release(tr));
        assert_eq!(out[0].kind, 1); // MouseMoveAbs
        assert_eq!((out[0].a, out[0].b), (1000, 500));

        // A finger that rests on the left key holds the button until the input goes away.
        let _ = ffi::fastdesk_mobile_touch_set_mode_releasing(tr, 0, out.as_mut_ptr(), 8);
        ffi::fastdesk_mobile_touch_land(tr, 2, 1);
        assert_eq!(ffi::fastdesk_mobile_touch_process(tr, &ffi::FdTouchPoint { id: 2, ..pts[0] }, 1, 500, out.as_mut_ptr(), 8), 0);
        assert_eq!(ffi::fastdesk_mobile_touch_tick_long_press(tr, 750, out.as_mut_ptr(), 8), 1);
        assert_eq!(ffi::fastdesk_mobile_touch_state(tr), 1);
        let rel_cnt = ffi::fastdesk_mobile_touch_set_mode_releasing(tr, 1, out.as_mut_ptr(), 8);
        assert_eq!(rel_cnt, 1);
        assert_eq!(out[0].kind, 2); // MouseButton
        assert_eq!(out[0].u8_a, BUTTON_ACTION_RELEASE);
        ffi::fastdesk_mobile_touch_destroy(tr);

        // SidecarHealth deserializes modern media_ready, legacy apollo_ready, and absent legacy field
        let h_new: crate::sidecar::SidecarHealth = serde_json::from_str(
            r#"{"ok":true,"os":"macos","hostname":"mbp","version":"0.2.5","media_ready":false,"apollo_managed":false,"host_mode":true,"media_engine":"none","media_port":47989}"#,
        )
        .unwrap();
        assert_eq!(h_new.media_ready, Some(false));
        assert_eq!(h_new.media_engine, "none");

        let h_old: crate::sidecar::SidecarHealth = serde_json::from_str(
            r#"{"ok":true,"os":"windows","hostname":"demo-win","version":"0.2.0","apollo_ready":true,"media_engine":"apollo","media_port":27989}"#,
        )
        .unwrap();
        assert_eq!(h_old.media_ready, Some(true));

        let h_legacy: crate::sidecar::SidecarHealth = serde_json::from_str(
            r#"{"ok":true,"os":"windows","hostname":"demo-win","version":"0.1.0"}"#,
        )
        .unwrap();
        assert_eq!(h_legacy.media_ready, None);

        // parse_relay_uri C ABI
        let ruri = crate::crypto::build_relay_uri(&crate::crypto::RelayConfigPayload {
            v: 1,
            relay_url: "https://relay.example.org".into(),
            rendezvous_url: "https://rv.example.org".into(),
            access_token: "tok-99".into(),
            region_label: "HK".into(),
        })
        .unwrap();
        let ruri_c = CString::new(ruri).unwrap();
        let rparsed_ptr = ffi::fastdesk_mobile_parse_relay_uri(ruri_c.as_ptr());
        let rparsed: Value = serde_json::from_str(
            unsafe { CStr::from_ptr(rparsed_ptr) }.to_str().unwrap(),
        )
        .unwrap();
        ffi::fastdesk_mobile_free_string(rparsed_ptr);
        assert_eq!(rparsed["ok"], true);
        assert_eq!(rparsed["access_token"], "tok-99");
    }

    static STREAM_ENGINE_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn test_stream_c_abi_status_callback_and_poll_roundtrip() {
        let _guard = STREAM_ENGINE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        ffi::fastdesk_mobile_stream_stop();
        use std::ffi::c_void;
        use std::sync::atomic::{AtomicUsize, Ordering};

        // 1. Stream status JSON C ABI smoke check
        let st_ptr = ffi::fastdesk_mobile_stream_status();
        let st: Value = serde_json::from_str(
            unsafe { CStr::from_ptr(st_ptr) }.to_str().unwrap(),
        )
        .unwrap();
        ffi::fastdesk_mobile_free_string(st_ptr);
        assert_eq!(st["ok"], true);
        assert!(st["stage"].is_string());

        // 2. Callback registration + clearing roundtrip
        static CB_HITS: AtomicUsize = AtomicUsize::new(0);
        extern "C" fn on_frame(
            _user: *mut c_void,
            _ptr: *const u8,
            len: usize,
            _pts: u64,
            _flags: u8,
            w: u32,
            h: u32,
        ) {
            if len > 0 && w == 1920 && h == 1080 {
                CB_HITS.fetch_add(1, Ordering::SeqCst);
            }
        }
        ffi::fastdesk_mobile_stream_set_video_callback(Some(on_frame), std::ptr::null_mut());
        ffi::fastdesk_mobile_stream_set_video_callback(None, std::ptr::null_mut());

        // 3. Poll frame returns empty buffer cleanly on 0ms timeout when idle
        let empty = ffi::fastdesk_mobile_stream_poll_frame(0);
        assert!(empty.ptr.is_null());
        assert_eq!(empty.len, 0);
        ffi::fastdesk_mobile_free_bytes(empty);
        let stale = ffi::fastdesk_mobile_stream_poll_frame_for_session(999, 0);
        assert!(stale.ptr.is_null());
        assert_eq!(stale.len, 0);
        ffi::fastdesk_mobile_free_bytes(stale);

        // 4. Send input when disconnected safely returns 0 without crashing
        let ev = ffi::FdInputEvent {
            kind: 0,
            a: 10,
            b: -5,
            c: 0,
            d: 0,
            u8_a: 0,
            u8_b: 0,
            f_a: 0.0,
            f_b: 0.0,
            f_c: 0.0,
        };
        assert_eq!(ffi::fastdesk_mobile_stream_send_input(&ev, 1), 0);
        ffi::fastdesk_mobile_stream_stop();
    }

    #[test]
    fn test_core_wire_fec_hello_and_binary_input_roundtrip() {
        use crate::core_client::{
            decode_gop_stream_header, decode_uni_video_frame, encode_audio_datagram,
            encode_gop_stream_frame, encode_uni_video_frame, moonlight_event_to_core_input,
            packetize_video_frame, parse_media_datagram, read_json_frame, write_json_frame,
            AudioPacket, ClientHello, ControlMessage, CoreInputEvent, DesktopState, DisplayMode,
            HostCapabilities, OsKind, ParsedMediaDatagram, RemoteDisplayInfo, ServerHello,
            StreamSpec, VideoCodec, VideoFrameMeta, VideoReassembler, CORE_ALPN,
            CORE_PROTOCOL_VERSION, DGRAM_KIND_VIDEO_DATA, DGRAM_KIND_VIDEO_PARITY,
            MAGIC_MEDIA_DGRAM, VIDEO_DGRAM_HEADER_LEN, VIDEO_FLAG_BIT_DEPTH_10,
            VIDEO_FLAG_CHROMA_444, VIDEO_FLAG_FULL_RANGE, VIDEO_FLAG_KEYFRAME,
        };
        use bytes::BytesMut;
        use std::io::Cursor;

        assert_eq!(CORE_ALPN, b"fastdesk-core/1");
        assert_eq!(CORE_PROTOCOL_VERSION, 1);

        // 1. Wire header + stride-interleaved XOR-FEC recovery across separate stripes
        //    (including non-multiple trailing short shard length!)
        let original: Vec<u8> = (0..13_579u32).map(|i| ((i * 31 + 7) & 0xFF) as u8).collect();
        let meta = VideoFrameMeta {
            frame_id: 42,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME
                | VIDEO_FLAG_CHROMA_444
                | VIDEO_FLAG_BIT_DEPTH_10
                | VIDEO_FLAG_FULL_RANGE,
            capture_ts_us: 987_654,
        };
        let dgrams = packetize_video_frame(meta, &original, 1000, 4);
        assert_eq!(dgrams.len(), 18); // 14 data + 4 parity
        // Verify raw 20-byte header layout matches crates/core-proto/src/wire.rs byte-for-byte
        assert_eq!(dgrams[0][0], MAGIC_MEDIA_DGRAM);
        assert_eq!(dgrams[0][1], DGRAM_KIND_VIDEO_DATA);
        assert_eq!(dgrams[0][2], meta.flags);
        assert_eq!(dgrams[0][3], 1); // VideoCodec::Hevc = 1
        assert_eq!(u32::from_be_bytes(dgrams[0][4..8].try_into().unwrap()), 42);
        assert_eq!(u16::from_be_bytes(dgrams[0][8..10].try_into().unwrap()), 0);
        assert_eq!(u16::from_be_bytes(dgrams[0][10..12].try_into().unwrap()), 14);
        assert_eq!(u16::from_be_bytes(dgrams[0][12..14].try_into().unwrap()), 4);
        assert_eq!(u16::from_be_bytes(dgrams[0][14..16].try_into().unwrap()), 1000);
        assert_eq!(
            u32::from_be_bytes(dgrams[0][16..20].try_into().unwrap()),
            987_654
        );
        assert_eq!(dgrams[0].len(), VIDEO_DGRAM_HEADER_LEN + 1000);
        assert_eq!(dgrams[14][1], DGRAM_KIND_VIDEO_PARITY);

        let mut reasm = VideoReassembler::default();
        let mut recovered = None;
        for (idx, pkt) in dgrams.into_iter().enumerate() {
            // Drop shard 2 (stripe 2) AND trailing short shard 13 (stripe 1)
            if idx == 2 || idx == 13 {
                continue;
            }
            let Some(ParsedMediaDatagram::VideoShard { header, payload }) =
                parse_media_datagram(pkt)
            else {
                panic!("expected video shard");
            };
            let ev = reasm.push_shard(header, payload);
            if let Some(f) = ev.frames.into_iter().next() {
                recovered = Some(f);
            }
        }
        let frame = recovered.expect("XOR-FEC must recover dropped shards byte-for-byte");
        assert!(frame.recovered_via_fec);
        assert_eq!(frame.meta, meta);
        assert_eq!(frame.payload.as_ref(), original.as_slice());

        // 2. Audio datagram + uni-video (0xFE) + persistent GOP stream (0xFB) round-trip
        let apkt = AudioPacket {
            seq: 77,
            sample_rate: 48_000,
            capture_ts_us: 123_456,
            opus_payload: Bytes::from_static(b"opus-frame-20ms"),
        };
        let raw_audio = encode_audio_datagram(&apkt);
        match parse_media_datagram(raw_audio).unwrap() {
            ParsedMediaDatagram::Audio(dec) => assert_eq!(dec, apkt),
            _ => panic!("expected audio packet"),
        }

        let uni_raw = encode_uni_video_frame(meta, b"giant-idr-payload");
        let uni_dec = decode_uni_video_frame(uni_raw).unwrap();
        assert_eq!(uni_dec.meta, meta);
        assert_eq!(uni_dec.payload.as_ref(), b"giant-idr-payload");

        let gop_raw = encode_gop_stream_frame(meta, b"gop-slice");
        let hdr_arr: [u8; 16] = gop_raw[..16].try_into().unwrap();
        let (gop_meta, gop_len) = decode_gop_stream_header(&hdr_arr).unwrap();
        assert_eq!(gop_meta, meta);
        assert_eq!(gop_len, 9);
        assert_eq!(&gop_raw[16..], b"gop-slice");

        // 3. ClientHello / ServerHello / ControlMessage JSON + framed stream round-trip
        let keys = crate::crypto::derive_workspace_keys("core-proto-parity-key").unwrap();
        let cep = [0x11u8; 32];
        let hep = [0x22u8; 32];
        let ts = 1_796_570_040u64;
        let hmac_tag = crate::crypto::compute_tunnel_hmac(keys.auth_key(), &cep, &hep, ts / 60);
        // Cross-check exact raw HMAC matching crates/p2p/src/crypto.rs::compute_tunnel_hmac
        let mut raw_mac = <Hmac<Sha256> as Mac>::new_from_slice(keys.auth_key()).unwrap();
        raw_mac.update(&cep);
        raw_mac.update(&hep);
        raw_mac.update(&(ts / 60).to_be_bytes());
        assert_eq!(hmac_tag.as_slice(), raw_mac.finalize().into_bytes().as_slice());

        let hello = ClientHello { last_drop: None,
            protocol_version: CORE_PROTOCOL_VERSION,
            client_name: "iPhone-16-Pro".into(),
            client_os: OsKind::Unknown,
            timestamp_secs: ts,
            hmac_hex: hex::encode(hmac_tag),
            resume_session_id: None,
            requested: StreamSpec::default(),
            unlock_password: Some("pin-9527".into()),
            knows_takeover: true,
            automatic: false,
        };
        let dbg_str = format!("{hello:?}");
        assert!(dbg_str.contains("[REDACTED]"));
        assert!(!dbg_str.contains("pin-9527"));

        let hello_val = serde_json::to_value(&hello).unwrap();
        assert_eq!(hello_val["client_os"], "unknown");
        assert_eq!(hello_val["requested"]["codec"], "Hevc");
        assert_eq!(hello_val["requested"]["display_mode"], "super_screen");

        let server_hello = ServerHello {
            accepted: true,
            reject_reason: String::new(),
            session_id: 99,
            resumed: false,
            host_name: "Studio-Mac".into(),
            host_os: OsKind::MacOS,
            capabilities: HostCapabilities {
                codecs: vec![VideoCodec::Hevc, VideoCodec::H264],
                supports_444: true,
                supports_10bit: true,
                supports_virtual_display: true,
                supports_privacy_screen: true,
                supports_dynamic_bitrate: true,
                supports_vfr: true,
                supports_clipboard: false,
                supports_pointer: false,
                supports_microphone: false,
            },
            negotiated: StreamSpec::default(),
            displays: vec![RemoteDisplayInfo {
                id: "cg:1".into(),
                name: "Built-in Retina".into(),
                width: 2560,
                height: 1600,
                fps: 120,
                left: 0,
                top: 0,
                bounds_width: 2560,
                bounds_height: 1600,
                is_primary: true,
                is_virtual: false,
                enabled: true,
            }],
            active_display_id: "cg:1".into(),
            pre_unlock_attempted: false,
            pre_unlock_ok: false,
            deferred_display_pending: false,
        };

        shared_runtime().block_on(async {
            let mut wire_buf = Vec::new();
            write_json_frame(&mut wire_buf, &hello).await.unwrap();
            write_json_frame(&mut wire_buf, &server_hello).await.unwrap();
            let ctrl_msg = ControlMessage::SetDisplay {
                width: 2560,
                height: 1600,
                fps: 120,
                virtual_display: true,
                dpi_percent: Some(150),
                display_mode: Some(DisplayMode::SuperScreen),
                target_display_id: Some("cg:1".into()),
            };
            write_json_frame(&mut wire_buf, &ctrl_msg).await.unwrap();
            let stats_msg = ControlMessage::EncoderStats {
                actual_bitrate_kbps: 45_000,
                actual_fps_x10: 600,
                encode_ms_x10: 25,
                width: 2560,
                height: 1600,
                desktop_state: DesktopState::LockScreen,
            };
            write_json_frame(&mut wire_buf, &stats_msg).await.unwrap();

            // Verify 4-byte BE length prefix on first frame
            let first_len = u32::from_be_bytes(wire_buf[..4].try_into().unwrap()) as usize;
            assert!(first_len > 20 && first_len < wire_buf.len());

            let mut cur = Cursor::new(wire_buf);
            let dec_hello: ClientHello = read_json_frame(&mut cur).await.unwrap();
            assert_eq!(dec_hello.hmac_hex, hello.hmac_hex);
            assert_eq!(dec_hello.unlock_password.as_deref(), Some("pin-9527"));
            let dec_srv: ServerHello = read_json_frame(&mut cur).await.unwrap();
            assert_eq!(dec_srv.session_id, 99);
            assert_eq!(dec_srv.displays.len(), 1);
            let dec_ctrl: ControlMessage = read_json_frame(&mut cur).await.unwrap();
            assert_eq!(dec_ctrl, ctrl_msg);
            let dec_stats: ControlMessage = read_json_frame(&mut cur).await.unwrap();
            assert_eq!(dec_stats, stats_msg);

            // 4. Binary CoreInputEvent round-trip across all 7 variants (tags 1..=7)
            let input_events = [
                CoreInputEvent::MouseMoveAbs {
                    x: 1280,
                    y: 800,
                    ref_w: 2560,
                    ref_h: 1600,
                },
                CoreInputEvent::MouseMoveRel { dx: -15, dy: 24 },
                CoreInputEvent::MouseButton {
                    button: 1,
                    down: true,
                },
                CoreInputEvent::MouseScroll {
                    vertical: -120,
                    horizontal: 60,
                },
                CoreInputEvent::Key {
                    vk: 0x43,
                    scancode: 0x2E,
                    down: true,
                    mods: 0x02,
                },
                CoreInputEvent::SpecialCombo { combo_id: 1 },
                CoreInputEvent::ResetInput,
            ];
            let mut in_buf = BytesMut::new();
            for ev in &input_events {
                ev.encode_into(&mut in_buf);
            }
            // Exact byte lengths: 9 + 5 + 3 + 5 + 7 + 2 + 1 = 32 bytes
            assert_eq!(in_buf.len(), 32);
            assert_eq!(in_buf[0], 1); // INPUT_TAG_MOUSE_ABS
            let mut in_cur = Cursor::new(in_buf.freeze());
            for expected in &input_events {
                let got = CoreInputEvent::read_from(&mut in_cur).await.unwrap();
                assert_eq!(&got, expected);
            }
        });

        // Moonlight -> CoreInputEvent conversion sanity
        assert_eq!(
            moonlight_event_to_core_input(MoonlightInputEvent::MouseButton {
                action: BUTTON_ACTION_PRESS,
                button: BUTTON_RIGHT,
            }),
            Some(CoreInputEvent::MouseButton {
                button: BUTTON_RIGHT,
                down: true,
            })
        );
        assert_eq!(
            moonlight_event_to_core_input(MoonlightInputEvent::ViewportChanged {
                zoom: 2.0,
                pan_x: 1.0,
                pan_y: 2.0,
            }),
            None
        );
    }

    #[test]
    fn test_core_client_e2e_loopback_streaming_controls_and_fallback() {
        let _guard = STREAM_ENGINE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use crate::core_client::{
            connect_core, core_force_idr, core_get_displays, core_push_clipboard_text,
            core_set_bitrate, core_set_display, core_set_privacy, encode_gop_stream_frame,
            encode_uni_video_frame, packetize_video_frame, read_json_frame, write_json_frame,
            ClientHello, ControlMessage, CoreInputEvent, CoreStreamStartRequest, DisplayMode,
            HostCapabilities, OsKind, RemoteDisplayInfo, ServerHello, VideoCodec, VideoFrameMeta,
            CORE_ALPN, CORE_PROTOCOL_VERSION, MAGIC_GOP_VIDEO_STREAM, VIDEO_FLAG_KEYFRAME,
        };
        use crate::stream_engine::{
            poll_next_frame, send_input_events, stop_stream, stream_status, FRAME_FLAG_CONFIG,
            FRAME_FLAG_HEVC, FRAME_FLAG_IDR, WIRE_HVCC_AVCC,
        };
        use iroh::endpoint::presets;
        use iroh::Endpoint;
        use std::time::Duration;
        use tokio::io::AsyncReadExt;

        shared_runtime().block_on(async {
            let pass = "mobile-core-e2e-passphrase-2026";
            // One stereo 5 ms Opus silence frame. Request it only once the
            // consumer is waiting, so the playback age limit remains meaningful.
            const AUDIO_FRAME: &[u8] = &[0xec, 0xff, 0xfe];
            let audio_ready = Arc::new(tokio::sync::Notify::new());
            let audio_host = Arc::clone(&audio_ready);
            let clipboard_received = Arc::new(tokio::sync::Notify::new());
            let clipboard_ack_ready = Arc::new(tokio::sync::Notify::new());
            let clipboard_host_received = Arc::clone(&clipboard_received);
            let clipboard_host_ack_ready = Arc::clone(&clipboard_ack_ready);
            const CLIPBOARD_TEXT: &str = "Clipboard \u{4f60}\u{597d} \u{1f680}\nsecond line";
            let keys = crate::crypto::derive_workspace_keys(pass).unwrap();

            // Mock native FastDesk Core host on loopback iroh endpoint
            let host_ep = Endpoint::builder(presets::Minimal)
                .alpns(vec![CORE_ALPN.to_vec()])
                .bind()
                .await
                .unwrap();
            let host_id = host_ep.id();
            let host_addrs: Vec<String> = host_ep
                .bound_sockets()
                .into_iter()
                .map(|sa| {
                    if sa.ip().is_unspecified() {
                        SocketAddr::from(([127, 0, 0, 1], sa.port())).to_string()
                    } else {
                        sa.to_string()
                    }
                })
                .collect();

            let received_controls: Arc<Mutex<Vec<ControlMessage>>> = Arc::new(Mutex::new(Vec::new()));
            let received_inputs: Arc<Mutex<Vec<CoreInputEvent>>> = Arc::new(Mutex::new(Vec::new()));
            let rc_host = Arc::clone(&received_controls);
            let ri_host = Arc::clone(&received_inputs);
            let resume = Arc::new(tokio::sync::Notify::new());
            let host_resume = Arc::clone(&resume);
            let host_ep_bg = host_ep.clone();
            let auth_key = *keys.auth_key();

            let host_task = tokio::spawn(async move {
                while let Some(inc) = host_ep_bg.accept().await {
                    let Ok(conn) = inc.await else { continue; };
                    let rc = Arc::clone(&rc_host);
                    let ri = Arc::clone(&ri_host);
                    let resume = Arc::clone(&host_resume);
                    let audio = Arc::clone(&audio_host);
                    let clip_received = Arc::clone(&clipboard_host_received);
                    let clip_ack_ready = Arc::clone(&clipboard_host_ack_ready);
                    let host_bytes = *host_ep_bg.id().as_bytes();
                    tokio::spawn(async move {
                        let Ok((mut ctrl_send, mut ctrl_recv)) = conn.accept_bi().await else {
                            return;
                        };
                        let Ok(hello) = read_json_frame::<_, ClientHello>(&mut ctrl_recv).await else {
                            return;
                        };
                        let expected = crate::crypto::compute_tunnel_hmac(
                            &auth_key,
                            conn.remote_id().as_bytes(),
                            &host_bytes,
                            hello.timestamp_secs / 60,
                        );
                        let valid = hello.protocol_version == CORE_PROTOCOL_VERSION
                            && hex::encode(expected) == hello.hmac_hex;
                        let reply = ServerHello {
                            accepted: valid,
                            reject_reason: if valid {
                                String::new()
                            } else {
                                "auth rejected".into()
                            },
                            session_id: 777,
                            resumed: hello.resume_session_id == Some(777),
                            host_name: "Win11-CoreHost".into(),
                            host_os: OsKind::Windows,
                            capabilities: HostCapabilities {
                                codecs: vec![VideoCodec::Hevc, VideoCodec::H264],
                                supports_444: true,
                                supports_10bit: true,
                                supports_virtual_display: true,
                                supports_privacy_screen: true,
                                supports_dynamic_bitrate: true,
                                supports_vfr: true,
                                supports_clipboard: hello.client_name != "Test legacy Core",
                                supports_pointer: false,
                                supports_microphone: false,
                            },
                            negotiated: hello.requested.clone(),
                            displays: vec![
                                RemoteDisplayInfo {
                                    id: "\\\\.\\DISPLAY1".into(),
                                    name: "Primary OLED".into(),
                                    width: 2560,
                                    height: 1600,
                                    fps: 120,
                                    left: 0,
                                    top: 0,
                                    bounds_width: 2560,
                                    bounds_height: 1600,
                                    is_primary: true,
                                    is_virtual: false,
                                    enabled: true,
                                },
                                RemoteDisplayInfo {
                                    id: "\\\\.\\DISPLAY2".into(),
                                    name: "Virtual Display".into(),
                                    width: 1920,
                                    height: 1200,
                                    fps: 60,
                                    left: 2560,
                                    top: 0,
                                    bounds_width: 1920,
                                    bounds_height: 1200,
                                    is_primary: false,
                                    is_virtual: true,
                                    enabled: true,
                                },
                            ],
                            active_display_id: if hello.requested.secondary_display {
                                hello.requested.target_display_id.clone().unwrap()
                            } else { "\\\\.\\DISPLAY2".into() },
                            pre_unlock_attempted: false,
                            pre_unlock_ok: false,
                            deferred_display_pending: false,
                        };
                        let _ = write_json_frame(&mut ctrl_send, &reply).await;
                        if !valid {
                            return;
                        }

                        if hello.requested.secondary_display {
                            assert_eq!(hello.requested.display_mode, DisplayMode::Physical);
                            assert!(!hello.requested.ten_bit && !hello.requested.chroma444);
                            assert!(!hello.requested.virtual_display && !hello.requested.privacy_screen);
                            assert!(hello.unlock_password.is_none());
                            let mut video = conn.open_uni().await.unwrap();
                            let meta = VideoFrameMeta {
                                frame_id: 1, codec: VideoCodec::H264,
                                flags: VIDEO_FLAG_KEYFRAME, capture_ts_us: 20_000,
                            };
                            let packet = encode_uni_video_frame(meta,
                                &[0,0,1,0x67,1,0,0,1,0x68,2,0,0,1,0x65,3]);
                            video.write_all(&packet).await.unwrap();
                            video.finish().unwrap();
                            let _ = conn.closed().await;
                            return;
                        }
                        let ctrl_send = Arc::new(tokio::sync::Mutex::new(ctrl_send));
                        let ctrl_uni = Arc::clone(&ctrl_send);
                        let conn_in = conn.clone();
                        let ri_in = Arc::clone(&ri);
                        tokio::spawn(async move {
                            while let Ok(mut u) = conn_in.accept_uni().await {
                                let ctrl = Arc::clone(&ctrl_uni);
                                let received = Arc::clone(&clip_received);
                                let ack_ready = Arc::clone(&clip_ack_ready);
                                let ri_u = Arc::clone(&ri_in);
                                tokio::spawn(async move {
                                    let mut first = [0];
                                    if u.read_exact(&mut first).await.is_err() {
                                        return;
                                    }
                                    if first[0] == 0xfc {
                                        let mut header = [0; 47];
                                        u.read_exact(&mut header).await.unwrap();
                                        assert_eq!(&header[..3], &[1, 0, 0]);
                                        assert_eq!(&header[3..11], &1u64.to_be_bytes());
                                        assert_eq!(
                                            &header[43..47],
                                            &(CLIPBOARD_TEXT.len() as u32).to_be_bytes()
                                        );
                                        let mut body = vec![0; CLIPBOARD_TEXT.len()];
                                        u.read_exact(&mut body).await.unwrap();
                                        let sha256 = hex::encode(&header[11..43]);
                                        assert_eq!(body, CLIPBOARD_TEXT.as_bytes());
                                        assert_eq!(sha256, crate::sidecar::sha256_hex(&body));

                                        let wrong = ControlMessage::ClipboardAck {
                                            sha256: "00".repeat(32),
                                        };
                                        write_json_frame(&mut *ctrl.lock().await, &wrong)
                                            .await
                                            .unwrap();
                                        received.notify_one();
                                        ack_ready.notified().await;
                                        let ack = ControlMessage::ClipboardAck { sha256 };
                                        write_json_frame(&mut *ctrl.lock().await, &ack)
                                            .await
                                            .unwrap();
                                        return;
                                    }
                                    let mut input = std::io::Cursor::new(first).chain(u);
                                    while let Ok(ev) = CoreInputEvent::read_from(&mut input).await {
                                        ri_u.lock().unwrap().push(ev);
                                    }
                                });
                            }
                        });

                        // Send Frame #1 (HEVC IDR with VPS+SPS+PPS+IDR slice) via XOR-FEC datagrams
                        // with shard #1 intentionally dropped to exercise FEC recovery end-to-end!
                        let mut idr = Vec::new();
                        idr.extend_from_slice(&[0, 0, 0, 1, 0x40, 0x01, 0xAA, 0xBB]); // VPS
                        idr.extend_from_slice(&[0, 0, 0, 1, 0x42, 0x01, 0xCC, 0xDD]); // SPS
                        idr.extend_from_slice(&[0, 0, 0, 1, 0x44, 0x01, 0xEE]); // PPS
                        idr.extend_from_slice(&[0, 0, 0, 1, 0x26, 0x01]);
                        idr.extend_from_slice(&vec![0x5Au8; 1_800]); // IDR slice payload
                        let m1 = VideoFrameMeta {
                            frame_id: 1,
                            codec: VideoCodec::Hevc,
                            flags: VIDEO_FLAG_KEYFRAME,
                            capture_ts_us: 10_000,
                        };
                        let dgrams = packetize_video_frame(m1, &idr, 512, 4);
                        for (i, pkt) in dgrams.into_iter().enumerate() {
                            if i == 1 {
                                continue; // drop data shard 1 -> must recover via parity
                            }
                            let _ = conn.send_datagram(pkt);
                        }

                        // Give client reader tasks 40ms to establish Keyframe #1 before streaming P-frame #2
                        tokio::time::sleep(Duration::from_millis(40)).await;

                        // Send Frame #2 (HEVC P-frame) via persistent GOP uni-stream (0xFB)
                        if let Ok(mut gop_send) = conn.open_uni().await {
                            let _ = gop_send.write_all(&[MAGIC_GOP_VIDEO_STREAM]).await;
                            let pframe = vec![0, 0, 0, 1, 0x02, 0x01, 0x99, 0x88, 0x77];
                            let m2 = VideoFrameMeta {
                                frame_id: 2,
                                codec: VideoCodec::Hevc,
                                flags: 0,
                                capture_ts_us: 26_666,
                            };
                            let framed = encode_gop_stream_frame(m2, &pframe);
                            let _ = gop_send.write_all(&framed).await;
                            let _ = gop_send.finish();
                        }

                        // Send Frame #3 (giant IDR) via one-shot uni-stream fallback (0xFE)
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        if let Ok(mut uni_send) = conn.open_uni().await {
                            let mut big_idr = Vec::new();
                            big_idr.extend_from_slice(&[0, 0, 0, 1, 0x40, 0x01, 0xAA, 0xBB]);
                            big_idr.extend_from_slice(&[0, 0, 0, 1, 0x42, 0x01, 0xCC, 0xDD]);
                            big_idr.extend_from_slice(&[0, 0, 0, 1, 0x44, 0x01, 0xEE]);
                            big_idr.extend_from_slice(&[0, 0, 0, 1, 0x26, 0x01, 0xDE, 0xAD, 0xBE, 0xEF]);
                            let m3 = VideoFrameMeta {
                                frame_id: 3,
                                codec: VideoCodec::Hevc,
                                flags: VIDEO_FLAG_KEYFRAME,
                                capture_ts_us: 43_333,
                            };
                            let framed3 = encode_uni_video_frame(m3, &big_idr);
                            let _ = uni_send.write_all(&framed3).await;
                            let _ = uni_send.finish();
                        }

                        audio.notified().await;
                        conn.send_datagram(crate::core_client::encode_audio_datagram(
                            &crate::core_client::AudioPacket {
                                seq: 1,
                                sample_rate: 48_000,
                                capture_ts_us: 48_333,
                                opus_payload: bytes::Bytes::from_static(AUDIO_FRAME),
                            },
                        ))
                        .unwrap();

                        // Text copied on the host while the phone is connected
                        let copied = "从电脑复制 \u{1f680}".as_bytes();
                        let mut clip = vec![0xfc, 1, 0, 0];
                        clip.extend(1u64.to_be_bytes());
                        clip.extend(hex::decode(crate::sidecar::sha256_hex(copied)).unwrap());
                        clip.extend((copied.len() as u32).to_be_bytes());
                        clip.extend(copied);
                        let mut uni = conn.open_uni().await.unwrap();
                        uni.write_all(&clip).await.unwrap();
                        uni.finish().unwrap();

                        // Pump control messages
                        while let Ok(msg) = read_json_frame::<_, ControlMessage>(&mut ctrl_recv).await {
                            if matches!(&msg, ControlMessage::ForceIdr { reason } if reason == "mobile_video_quiet") {
                                // Ignore the first refresh, then simulate a host that resumes
                                // after the subscription has been quiet for both grace periods.
                                let retried = rc.lock().unwrap().iter().any(|c| {
                                    matches!(c, ControlMessage::ForceIdr { reason } if reason == "mobile_video_quiet")
                                });
                                if retried {
                                    let mut uni = conn.open_uni().await.unwrap();
                                    let meta = VideoFrameMeta {
                                        frame_id: 4,
                                        codec: VideoCodec::Hevc,
                                        flags: VIDEO_FLAG_KEYFRAME,
                                        capture_ts_us: 12_000_000,
                                    };
                                    resume.notified().await;
                                    uni.write_all(&encode_uni_video_frame(meta, &idr)).await.unwrap();
                                    uni.finish().unwrap();
                                }
                            }
                            if let ControlMessage::SetDisplay {
                                width: 984, height: 1920, target_display_id: None, fps,
                                display_mode: Some(DisplayMode::SuperScreen), virtual_display: true, ..
                            } = &msg {
                                write_json_frame(&mut *ctrl_send.lock().await,
                                    &ControlMessage::DisplayChanged {
                                        width: 984, height: 1920, fps: *fps, virtual_display: true,
                                        display_mode: DisplayMode::SuperScreen, dpi_percent: Some(125),
                                        active_display_id: "\\\\.\\DISPLAY2".into(),
                                        displays: reply.displays.clone(),
                                    }).await.unwrap();
                                continue;
                            }
                            let is_set_disp = matches!(msg, ControlMessage::SetDisplay { .. });
                            rc.lock().unwrap().push(msg);
                            if is_set_disp {
                                let _ = write_json_frame(
                                    &mut *ctrl_send.lock().await,
                                    &ControlMessage::DisplayChanged {
                                        width: 2560,
                                        height: 1600,
                                        fps: 120,
                                        virtual_display: false,
                                        display_mode: DisplayMode::Physical,
                                        dpi_percent: Some(125),
                                        active_display_id: "\\\\.\\DISPLAY1".into(),
                                        displays: reply.displays.clone(),
                                    },
                                )
                                .await;
                            }
                        }
                    });
                }
            });

            // 1. Connect cleanly with valid passphrase
            let req = CoreStreamStartRequest { network: None, line: String::new(),
                passphrase: pass.into(),
                peer_endpoint_id: host_id.to_string(),
                direct_addrs: host_addrs.clone(),
                relay_url: None,
                invite_code: None,
                secret_key_hex: None,
                client_name: "Test-iPhone".into(),
                client_os: Some("ios".into()),
                width: 1920,
                height: 1200,
                fps: 60,
                bitrate_kbps: 30_000,
                codec: "hevc".into(),
                chroma444: false,
                ten_bit: false,
                color_full_range: true,
                display_mode: Some(DisplayMode::SuperScreen),
                virtual_display: Some(true),
                privacy_screen: Some(true),
                dpi_percent: Some(150),
                target_display_id: None,
                vfr_enabled: Some(true),
                fec_group_size: Some(4),
                unlock_password: None,
                wire_format: WIRE_HVCC_AVCC,
                automatic: false,
                fallback_moonlight: None,
            };

            let res = connect_core(req.clone()).await.expect("connect_core should succeed");
            assert!(res.ok);
            assert_eq!(res.session_id, 777);
            assert_eq!(res.host_name, "Win11-CoreHost");
            assert_eq!(res.displays.len(), 2);
            assert_eq!(res.active_display_id, "\\\\.\\DISPLAY2");

            // 2. Receive HVCC config frame + IDR slice (FEC-recovered) + P-frame (GOP uni-stream) + giant IDR (0xFE uni-stream)
            let f_cfg = poll_next_frame(2000).expect("must receive HVCC config frame");
            assert_eq!(f_cfg.flags, FRAME_FLAG_CONFIG | FRAME_FLAG_IDR | FRAME_FLAG_HEVC);
            let f_idr = poll_next_frame(2000).expect("must receive HVCC IDR slice frame");
            assert_eq!(f_idr.flags, FRAME_FLAG_IDR | FRAME_FLAG_HEVC);
            let f_p = poll_next_frame(2000).expect("must receive HVCC P-frame from GOP uni-stream");
            assert_eq!(f_p.flags, FRAME_FLAG_HEVC);
            assert_eq!(f_p.payload, vec![0, 0, 0, 5, 0x02, 0x01, 0x99, 0x88, 0x77]);
            let f_uni = poll_next_frame(2000).expect("must receive HVCC giant IDR from 0xFE uni-stream");
            assert_eq!(f_uni.flags, FRAME_FLAG_IDR | FRAME_FLAG_HEVC);
            assert_eq!(f_uni.payload, vec![0, 0, 0, 6, 0x26, 0x01, 0xDE, 0xAD, 0xBE, 0xEF]);

            let st = stream_status();
            assert!(st.connected);
            assert_eq!(st.engine, "core");
            assert!(st.frames_received >= 3);
            assert!(st.idr_frames >= 2);
            assert_eq!(st.video_health, "receiving");
            assert!(st.last_video_frame_age_ms.is_some());

            // Verify the QUIC datagram reader, session pump and native consumer ABI together.
            let generation = ffi::fastdesk_mobile_core_audio_generation();
            assert_ne!(generation, 0);
            let mut buf = [0u8; 64];
            audio_ready.notify_one();
            let poll_audio = |dst: &mut [u8]| unsafe {
                ffi::fastdesk_mobile_core_audio_poll(generation, 100, dst.as_mut_ptr(), dst.len())
            };
            let mut len = 0;
            for _ in 0..20 {
                len = poll_audio(&mut buf);
                if len != 0 {
                    break;
                }
            }
            assert_eq!(&buf[..len], AUDIO_FRAME);

            // 3. Send touch/mouse/keyboard input via unified send_input_events -> Stream 1
            let sent = send_input_events(&[
                MoonlightInputEvent::MouseMoveRel { dx: 12, dy: -8 },
                MoonlightInputEvent::MouseButton {
                    action: BUTTON_ACTION_PRESS,
                    button: BUTTON_LEFT,
                },
            ]);
            assert_eq!(sent, 2);

            let session_gen = res.session_gen;
            assert!(core_push_clipboard_text(0, CLIPBOARD_TEXT).await.is_err());
            assert!(core_push_clipboard_text(session_gen + 1, CLIPBOARD_TEXT).await.is_err());
            assert!(core_push_clipboard_text(session_gen, "").await.is_err());
            let clipboard_send = core_push_clipboard_text(session_gen, CLIPBOARD_TEXT);
            tokio::pin!(clipboard_send);
            tokio::select! {
                _ = clipboard_received.notified() => {}
                result = &mut clipboard_send => panic!("clipboard returned before host ACK: {result:?}"),
            }
            let busy = core_push_clipboard_text(session_gen, "concurrent send").await.unwrap_err();
            assert!(busy.contains("already in progress"));
            assert!(tokio::time::timeout(Duration::from_millis(40), &mut clipboard_send).await.is_err());
            clipboard_ack_ready.notify_one();
            assert_eq!(clipboard_send.await, Ok(true));

            // The overview reads a second video stream without retargeting
            // the desktop being controlled or replacing the primary decoder.
            let other = r"\\.\DISPLAY1";
            let wire = crate::stream_engine::WIRE_HVCC_AVCC;
            assert_eq!(core_client::overview::open(session_gen + 1, other, wire), 0);
            assert_eq!(core_client::overview::open(session_gen, r"\\.\DISPLAY2", wire), 0);
            let tile = core_client::overview::open(session_gen, other, wire);
            assert_ne!(tile, 0);
            assert_eq!(core_client::overview::open(session_gen, other, wire), 0);
            let frames = tokio::task::spawn_blocking(move || {
                (0..125).filter_map(|_| core_client::overview::poll(tile)).take(2).collect::<Vec<_>>()
            }).await.unwrap();
            assert_eq!(frames.len(), 2);
            assert_ne!(frames[0].flags & crate::stream_engine::FRAME_FLAG_CONFIG, 0);
            assert_eq!(frames[1].payload, [0, 0, 0, 2, 0x65, 3]);
            core_client::overview::close(tile);
            assert!(core_client::overview::poll(tile).is_none());
            assert_eq!(core_get_displays().active_display_id, r"\\.\DISPLAY2");

            assert!(core_client::resize_virtual_display(session_gen + 1, 984, 1920).await.is_err());
            core_client::resize_virtual_display(session_gen, 984, 1920).await.unwrap();
            let portrait = core_get_displays();
            assert_eq!((portrait.width, portrait.height), (984, 1920));
            // A display switch must wait for the target named by the host.
            let target = r"\\.\DISPLAY1";
            assert!(core_client::core_switch_display(session_gen + 1, target).await.is_err());
            assert!(core_client::core_switch_display(session_gen, "missing").await.is_err());
            core_client::core_switch_display(session_gen, target).await.unwrap();
            assert_eq!(core_get_displays().active_display_id, target);

            // 4. Live controls over Stream 0
            core_set_bitrate(45_000).await.unwrap();
            core_set_privacy(false).await.unwrap();
            core_force_idr().await.unwrap();
            core_set_display("physical", Some("\\\\.\\DISPLAY1"), 2560, 1600, 120, Some(125))
                .await
                .unwrap();

            tokio::time::sleep(Duration::from_millis(120)).await;

            // Verify DisplayChanged updated core_get_displays()
            let disp = core_get_displays();
            assert!(disp.active);
            assert_eq!(disp.active_display_id, "\\\\.\\DISPLAY1");
            assert_eq!(disp.display_mode, DisplayMode::Physical);
            assert!(core_client::resize_virtual_display(session_gen, 984, 1920).await.is_err());
            assert_eq!(disp.width, 2560);
            assert_eq!(disp.height, 1600);

            tokio::time::timeout(Duration::from_secs(2), async {
                while !stream_status().clipboard_waiting {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("text copied on the host reaches the phone");
            let copied = host_clipboard::take(session_gen).unwrap();
            assert_eq!(copied.text.as_deref(), Some("从电脑复制 \u{1f680}"));
            assert!(!stream_status().clipboard_waiting);

            // Keep the QUIC session alive while the host sends no new pictures.
            tokio::time::timeout(Duration::from_secs(25), async {
                for expected in ["probing", "stalled", "receiving"] {
                    loop {
                        let status = stream_status();
                        assert!(status.connected);
                        if status.video_health == expected {
                            if expected == "stalled" {
                                resume.notify_one();
                            }
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(40)).await;
                    }
                }
            })
            .await
            .expect("missing quiet-video probe, stall detection or recovery");
            assert!(stream_status().frames_received > st.frames_received);
            assert_eq!(ffi::fastdesk_mobile_core_audio_generation(), generation);

            // Verify host received input and controls
            assert!(received_inputs.lock().unwrap().iter().any(|e| matches!(
                e,
                CoreInputEvent::MouseMoveRel { dx: 12, dy: -8 }
            )));
            let ctrls = received_controls.lock().unwrap();
            assert!(ctrls.iter().any(|c| matches!(
                c,
                ControlMessage::SetBitrate { bitrate_kbps: 45_000 }
            )));
            assert!(ctrls
                .iter()
                .any(|c| matches!(c, ControlMessage::SetPrivacyScreen { enabled: false })));
            assert!(ctrls
                .iter()
                .any(|c| matches!(c, ControlMessage::ForceIdr { .. })));
            drop(ctrls);

            stop_stream();
            assert_eq!(stream_status().video_health, "inactive");
            assert!(stream_status().last_video_frame_age_ms.is_none());
            assert_eq!(ffi::fastdesk_mobile_core_audio_generation(), 0);
            assert_eq!(poll_audio(&mut buf), 0);
            tokio::time::sleep(Duration::from_millis(50)).await;

            let legacy_core_req = CoreStreamStartRequest {
                client_name: "Test legacy Core".into(),
                ..req
            };
            let legacy_again = legacy_core_req.clone();
            let legacy_core = connect_core(legacy_core_req).await.unwrap();
            assert_eq!(
                core_push_clipboard_text(legacy_core.session_gen, CLIPBOARD_TEXT).await,
                Ok(false)
            );
            assert!(core_push_clipboard_text(session_gen, CLIPBOARD_TEXT).await.is_err());

            stop_stream();

            // Another line takes over without ending the session.
            let again = CoreStreamStartRequest { client_name: "Test again".into(), ..legacy_again };
            let running = connect_core(again).await.unwrap();
            let moved = |from: Option<usize>| async move {
                for _ in 0..200 {
                    let line = stream_status().line;
                    if !line.failed.is_empty() || core_client::active_connection_id() != from && !line.switching {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                (core_client::active_connection_id(), stream_status().line)
            };
            let first = core_client::active_connection_id();
            assert_eq!(stream_status().line.chosen, "auto");
            assert!(core_client::core_set_line("direct"));
            let (second, line) = moved(first).await;
            assert!(second.is_some() && second != first, "{line:?}");
            assert_eq!((line.chosen.as_str(), line.failed.as_str()), ("direct", ""));
            assert_eq!(stream_engine::current_session_gen(), running.session_gen);
            assert!(stream_status().connected && core_client::core_get_displays().active);
            // Taking over ends the old connection. Nothing may mistake that for a lost session.
            tokio::time::sleep(Duration::from_millis(1500)).await;
            assert!(stream_status().connected);
            assert_eq!(core_client::active_connection_id(), second);

            // A line that cannot be opened leaves everything as it was.
            assert!(core_client::core_set_line("tailscale"));
            let (third, line) = moved(second).await;
            assert_eq!(third, second);
            assert_eq!((line.chosen.as_str(), line.failed.as_str()), ("direct", "tailscale"));
            stop_stream();
            assert!(!core_client::core_set_line("auto"));

            // 5. Verify peer without `fastdesk-core/1` ALPN recommends fallback cleanly
            let legacy_ep = Endpoint::builder(presets::Minimal)
                .alpns(vec![FASTDESK_TUNNEL_ALPN.to_vec()])
                .bind()
                .await
                .unwrap();
            // A running host answers and turns the unknown protocol down.
            let legacy_accept = tokio::spawn({
                let ep = legacy_ep.clone();
                async move {
                    while let Some(incoming) = ep.accept().await {
                        let _ = incoming.await;
                    }
                }
            });
            let legacy_addrs: Vec<String> = legacy_ep
                .bound_sockets()
                .into_iter()
                .map(|sa| {
                    if sa.ip().is_unspecified() {
                        SocketAddr::from(([127, 0, 0, 1], sa.port())).to_string()
                    } else {
                        sa.to_string()
                    }
                })
                .collect();
            let legacy_req = CoreStreamStartRequest { network: None, line: String::new(),
                passphrase: pass.into(),
                peer_endpoint_id: legacy_ep.id().to_string(),
                direct_addrs: legacy_addrs,
                relay_url: None,
                invite_code: None,
                secret_key_hex: None,
                client_name: "Test-iPhone".into(),
                client_os: None,
                width: 1920,
                height: 1200,
                fps: 60,
                bitrate_kbps: 20_000,
                codec: "hevc".into(),
                chroma444: false,
                ten_bit: false,
                color_full_range: true,
                display_mode: None,
                virtual_display: None,
                privacy_screen: None,
                dpi_percent: None,
                target_display_id: None,
                vfr_enabled: None,
                fec_group_size: None,
                unlock_password: None,
                wire_format: WIRE_HVCC_AVCC,
                automatic: false,
                fallback_moonlight: None,
            };
            let err = connect_core(legacy_req)
                .await
                .expect_err("legacy tunnel-only peer must reject fastdesk-core/1");
            assert!(err.fallback_recommended, "expected fallback_recommended=true, got err={}", err.message);

            host_task.abort();
            legacy_accept.abort();
            host_ep.close().await;
            legacy_ep.close().await;
        });
    }

    #[test]
    fn test_lan_mdns_txt_chunks_encryption_and_addr_merge() {
        use crate::lan_mdns::{
            build_txt_properties, decode_txt_announcement, join_txt_chunks_from_pairs,
            merge_resolved_addrs, split_txt_chunks, TXT_CHUNK_SIZE,
        };
        use std::net::IpAddr;

        let keys_ok = crate::crypto::derive_workspace_keys("lan-mdns-workspace-secret").unwrap();
        let keys_wrong = crate::crypto::derive_workspace_keys("lan-mdns-other-workspace").unwrap();

        let mut ann = DeviceAnnouncement {
            device_id: "mac-studio-01".into(),
            hostname: "Studio-Mac".into(),
            os: "macos".into(),
            endpoint_id: "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789".into(),
            direct_addrs: vec!["192.168.10.20:54321".into()],
            relay_url: Some("https://relay.example.com".into()),
            media_port: 37989,
            sidecar_port: 27995,
            codec_summary: "HEVC 10-bit 4:4:4 · fastdesk-host".into(),
            ssh_user: Some("alice".into()),
            media_ready: Some(true),
            media_engine: "fastdesk-host".into(),
            mac_addrs: vec!["AA:BB:CC:DD:EE:FF".into(), "11:22:33:44:55:66".into()],
        };

        let props = build_txt_properties(&keys_ok, &ann).unwrap();
        assert_eq!(props[0].0, "ns");
        assert_eq!(props[0].1.len(), 16);
        assert_eq!(props[0].1, &keys_ok.namespace_id()[..16]);
        // Must split into multiple <= 180-byte chunks c0, c1, ...
        assert!(props.len() >= 3);
        for (k, v) in &props[1..] {
            assert!(k.starts_with('c'));
            assert!(v.len() <= TXT_CHUNK_SIZE);
        }

        // Reversed / out-of-order TXT chunks must reassemble identically
        let mut reversed = props.clone();
        reversed.reverse();
        let pair_refs: Vec<(&str, &str)> = reversed
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let (ns_joined, ct_joined) = join_txt_chunks_from_pairs(pair_refs.clone()).unwrap();
        assert_eq!(ns_joined, &keys_ok.namespace_id()[..16]);
        assert!(!ct_joined.is_empty());

        let decoded = decode_txt_announcement(&keys_ok, pair_refs.clone()).unwrap();
        assert_eq!(decoded, ann);
        assert_eq!(
            decoded.mac_addrs,
            vec!["AA:BB:CC:DD:EE:FF".to_string(), "11:22:33:44:55:66".to_string()]
        );

        // Wrong workspace key must be silently rejected
        assert!(decode_txt_announcement(&keys_wrong, pair_refs).is_none());

        // Raw chunk split check
        let long_str = "A".repeat(400);
        let chunks = split_txt_chunks(&long_str);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].0, "c0");
        assert_eq!(chunks[0].1.len(), 180);
        assert_eq!(chunks[2].0, "c2");
        assert_eq!(chunks[2].1.len(), 40);

        // Merge resolved LAN IPs inherits existing iroh UDP port (54321) and deduplicates exact IP
        let resolved: Vec<IpAddr> = vec![
            "192.168.10.20".parse().unwrap(), // already present
            "192.168.10.21".parse().unwrap(), // new IPv4
            "fe80::1".parse().unwrap(),       // new IPv6
        ];
        merge_resolved_addrs(&mut ann, &resolved, 27995);
        assert_eq!(ann.direct_addrs.len(), 3);
        assert_eq!(ann.direct_addrs[0], "192.168.10.20:54321");
        assert_eq!(ann.direct_addrs[1], "192.168.10.21:54321");
        assert_eq!(ann.direct_addrs[2], "[fe80::1]:54321");
    }

    #[test]
    fn test_wol_magic_packet_validation_and_udp_send() {
        use crate::wol::{build_magic_packet, parse_mac_address, send_magic_packet, WOL_MAGIC_PACKET_LEN};

        let m1 = parse_mac_address("aa:bb:cc:dd:ee:ff").unwrap();
        let m2 = parse_mac_address("AA-BB-CC-DD-EE-FF").unwrap();
        let m3 = parse_mac_address("aabb.ccdd.eeff").unwrap();
        let m4 = parse_mac_address("AABBCCDDEEFF").unwrap();
        assert_eq!(m1, [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]);
        assert_eq!(m1, m2);
        assert_eq!(m1, m3);
        assert_eq!(m1, m4);

        assert!(parse_mac_address("00:00:00:00:00:00").is_err());
        assert!(parse_mac_address("FF:FF:FF:FF:FF:FF").is_err());
        assert!(parse_mac_address("invalid-mac").is_err());
        assert!(parse_mac_address("AA:BB:CC:DD:EE").is_err());

        let pkt = build_magic_packet(&m1);
        assert_eq!(pkt.len(), WOL_MAGIC_PACKET_LEN);
        assert_eq!(&pkt[..6], &[0xFF; 6]);
        for i in 0..16 {
            let off = 6 + i * 6;
            assert_eq!(&pkt[off..off + 6], &m1);
        }

        // Send over real loopback UDP socket and verify 102 bytes arrive intact
        let rx = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let target = rx.local_addr().unwrap().to_string();
        let sent = send_magic_packet("AA:BB:CC:DD:EE:FF", Some(&target)).unwrap();
        assert_eq!(sent, 102);

        let mut buf = [0u8; 256];
        let (n, _) = rx.recv_from(&mut buf).unwrap();
        assert_eq!(n, 102);
        assert_eq!(&buf[..n], &pkt);

        // C ABI smoke check for fastdesk_mobile_send_wol
        let c_mac = CString::new("AA:BB:CC:DD:EE:FF").unwrap();
        let c_target = CString::new(target).unwrap();
        let ptr = ffi::fastdesk_mobile_send_wol(c_mac.as_ptr(), c_target.as_ptr());
        let resp: Value = serde_json::from_str(
            unsafe { CStr::from_ptr(ptr) }.to_str().unwrap(),
        )
        .unwrap();
        ffi::fastdesk_mobile_free_string(ptr);
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["bytes_sent"], 102);
    }

    #[test]
    fn test_sidecar_v030_terminal_input_unlock_and_wol_mock_server() {
        use crate::sidecar::{
            sidecar_input_text, sidecar_unlock_desktop, sidecar_wol, terminal_create_session,
            terminal_delete_session, terminal_list_sessions, terminal_poll_output,
            terminal_resize, terminal_send_input,
        };
        use axum::routing::delete;

        #[derive(Clone)]
        struct TermSess {
            id: String,
            title: String,
            shell: String,
            cols: u16,
            rows: u16,
            alive: bool,
            buf: Vec<u8>,
        }

        #[derive(Default)]
        struct V030Mock {
            sessions: Mutex<HashMap<String, TermSess>>,
            typed_texts: Mutex<Vec<String>>,
            unlock_passwords: Mutex<Vec<String>>,
            wol_macs: Mutex<Vec<String>>,
        }

        async fn list_sess(State(st): State<Arc<V030Mock>>) -> Json<Value> {
            let list: Vec<Value> = st
                .sessions
                .lock()
                .unwrap()
                .values()
                .map(|s| {
                    json!({
                        "id": s.id,
                        "title": s.title,
                        "shell": s.shell,
                        "cwd": "/Users/demo",
                        "cols": s.cols,
                        "rows": s.rows,
                        "alive": s.alive,
                        "exit_code": Value::Null,
                        "created_at_ms": 1765000000000u64,
                        "last_activity_ms": 1765000010000u64,
                        "attached_clients": 0,
                        "total_bytes": s.buf.len() as u64,
                    })
                })
                .collect();
            Json(json!({
                "ok": true,
                "host_os": "macos",
                "default_shell": "zsh",
                "available_shells": ["zsh", "bash"],
                "sessions": list,
            }))
        }

        async fn create_sess(
            State(st): State<Arc<V030Mock>>,
            Json(body): Json<Value>,
        ) -> Json<Value> {
            let id = format!("term-{}", st.sessions.lock().unwrap().len() + 1);
            let title = body
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Shell")
                .to_string();
            let shell = body
                .get("shell")
                .and_then(|v| v.as_str())
                .unwrap_or("/bin/zsh")
                .to_string();
            let cols = body.get("cols").and_then(|v| v.as_u64()).unwrap_or(80) as u16;
            let rows = body.get("rows").and_then(|v| v.as_u64()).unwrap_or(24) as u16;
            let sess = TermSess {
                id: id.clone(),
                title: title.clone(),
                shell: shell.clone(),
                cols,
                rows,
                alive: true,
                buf: b"FastDesk PTY Ready\r\n".to_vec(),
            };
            st.sessions.lock().unwrap().insert(id.clone(), sess);
            Json(json!({
                "ok": true,
                "session": {
                    "id": id,
                    "title": title,
                    "shell": shell,
                    "cols": cols,
                    "rows": rows,
                    "alive": true,
                    "exit_code": Value::Null,
                }
            }))
        }

        async fn send_in(
            State(st): State<Arc<V030Mock>>,
            Path(id): Path<String>,
            Json(body): Json<Value>,
        ) -> Result<Json<Value>, StatusCode> {
            let data = body.get("data").and_then(|v| v.as_str()).unwrap_or("");
            let mut g = st.sessions.lock().unwrap();
            let s = g.get_mut(&id).ok_or(StatusCode::NOT_FOUND)?;
            s.buf.extend_from_slice(data.as_bytes());
            Ok(Json(json!({ "ok": true, "written": data.len() })))
        }

        async fn do_resize(
            State(st): State<Arc<V030Mock>>,
            Path(id): Path<String>,
            Json(body): Json<Value>,
        ) -> Result<Json<Value>, StatusCode> {
            let cols = body.get("cols").and_then(|v| v.as_u64()).unwrap_or(80) as u16;
            let rows = body.get("rows").and_then(|v| v.as_u64()).unwrap_or(24) as u16;
            let mut g = st.sessions.lock().unwrap();
            let s = g.get_mut(&id).ok_or(StatusCode::NOT_FOUND)?;
            s.cols = cols;
            s.rows = rows;
            Ok(Json(json!({ "ok": true, "cols": cols, "rows": rows })))
        }

        async fn poll_out(
            State(st): State<Arc<V030Mock>>,
            Path(id): Path<String>,
            Query(q): Query<HashMap<String, String>>,
        ) -> Result<Json<Value>, StatusCode> {
            let off: usize = q
                .get("offset")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let g = st.sessions.lock().unwrap();
            let s = g.get(&id).ok_or(StatusCode::NOT_FOUND)?;
            let slice = if off < s.buf.len() { &s.buf[off..] } else { &[] };
            // Match real crates/sidecar/src/terminal.rs::TerminalOutputPage (`data_b64` + `truncated`)!
            Ok(Json(json!({
                "ok": true,
                "data_b64": STANDARD.encode(slice),
                "next_offset": s.buf.len() as u64,
                "truncated": false,
                "alive": s.alive,
                "exit_code": Value::Null,
                "cols": s.cols,
                "rows": s.rows,
            })))
        }

        async fn del_sess(
            State(st): State<Arc<V030Mock>>,
            Path(id): Path<String>,
        ) -> Result<Json<Value>, StatusCode> {
            st.sessions
                .lock()
                .unwrap()
                .remove(&id)
                .ok_or(StatusCode::NOT_FOUND)?;
            Ok(Json(json!({ "ok": true })))
        }

        async fn input_text(
            State(st): State<Arc<V030Mock>>,
            Json(body): Json<Value>,
        ) -> Json<Value> {
            let txt = body.get("text").and_then(|v| v.as_str()).unwrap_or("");
            st.typed_texts.lock().unwrap().push(txt.to_string());
            Json(json!({ "ok": true, "chars": txt.chars().count() }))
        }

        async fn unlock(
            State(st): State<Arc<V030Mock>>,
            Json(body): Json<Value>,
        ) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
            let pw = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
            st.unlock_passwords.lock().unwrap().push(pw.to_string());
            if pw == "secret-pin-1234" {
                Ok(Json(json!({ "ok": true, "message": "已解锁远端桌面" })))
            } else {
                Err((
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": "密码错误" })),
                ))
            }
        }

        async fn do_wol(
            State(st): State<Arc<V030Mock>>,
            Json(body): Json<Value>,
        ) -> Json<Value> {
            let macs: Vec<String> = body
                .get("mac_addrs")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(ToString::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let cnt = macs.len();
            st.wol_macs.lock().unwrap().extend(macs);
            Json(json!({ "ok": true, "sent": cnt }))
        }

        let (base, tok) = shared_runtime().block_on(async {
            let st = Arc::new(V030Mock::default());
            let app = Router::new()
                .route("/v1/terminal/sessions", get(list_sess).post(create_sess))
                .route("/v1/terminal/sessions/{id}", delete(del_sess))
                .route("/v1/terminal/sessions/{id}/input", post(send_in))
                .route("/v1/terminal/sessions/{id}/resize", post(do_resize))
                .route("/v1/terminal/sessions/{id}/output", get(poll_out))
                .route("/v1/input/text", post(input_text))
                .route("/v1/system/unlock", post(unlock))
                .route("/v1/wol", post(do_wol))
                .with_state(st.clone());

            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                axum::serve(listener, app).await.unwrap();
            });
            let base = format!("http://{addr}");
            let tok = "test-trust-token-v030";

            // 1. Terminal CRUD + resize + poll
            let created = terminal_create_session(
                &base,
                tok,
                Some("/bin/zsh"),
                Some("Mobile Shell"),
                100,
                32,
            )
            .await
            .unwrap();
            assert!(created.ok);
            let sid = created.session.id.clone();
            assert_eq!(created.session.cols, 100);
            assert_eq!(created.session.rows, 32);

            let listed = terminal_list_sessions(&base, tok).await.unwrap();
            assert_eq!(listed.host_os, "macos");
            assert_eq!(listed.default_shell, "zsh");
            assert_eq!(listed.available_shells, vec!["zsh", "bash"]);
            assert_eq!(listed.sessions.len(), 1);
            assert_eq!(listed.sessions[0].id, sid);
            assert_eq!(listed.sessions[0].cwd, "/Users/demo");

            terminal_send_input(&base, tok, &sid, "echo 你好FastDesk\n")
                .await
                .unwrap();
            terminal_resize(&base, tok, &sid, 120, 40).await.unwrap();

            let out1 = terminal_poll_output(&base, tok, &sid, 0).await.unwrap();
            assert!(out1.ok);
            assert!(out1.alive);
            assert!(!out1.truncated);
            assert_eq!(out1.cols, 120);
            assert_eq!(out1.rows, 40);
            assert!(out1.data.contains("FastDesk PTY Ready"));
            assert!(out1.data.contains("echo 你好FastDesk"));
            assert!(!out1.data_b64.is_empty());
            assert_eq!(out1.data_b64, out1.data_base64);
            assert!(out1.next_offset > 0);

            // Second poll at next_offset returns empty incremental output
            let out2 = terminal_poll_output(&base, tok, &sid, out1.next_offset)
                .await
                .unwrap();
            assert!(out2.data.is_empty());
            assert_eq!(out2.next_offset, out1.next_offset);

            terminal_delete_session(&base, tok, &sid).await.unwrap();
            let listed_after = terminal_list_sessions(&base, tok).await.unwrap();
            assert!(listed_after.sessions.is_empty());

            // 2. Unicode IME text injection
            let txt_res = sidecar_input_text(&base, tok, "你好世界 🚀 FastDesk").await.unwrap();
            assert_eq!(txt_res["ok"], true);
            assert_eq!(
                st.typed_texts.lock().unwrap().last().map(String::as_str),
                Some("你好世界 🚀 FastDesk")
            );

            // 3. Win11 unlock success & error
            let unl_ok = sidecar_unlock_desktop(&base, tok, "secret-pin-1234")
                .await
                .unwrap();
            assert!(unl_ok.ok);
            assert_eq!(unl_ok.message, "已解锁远端桌面");
            assert!(sidecar_unlock_desktop(&base, tok, "wrong-pin").await.is_err());

            // 4. Remote Sidecar WoL
            let wol_res = sidecar_wol(
                &base,
                tok,
                &["AA:BB:CC:DD:EE:FF".into(), "11:22:33:44:55:66".into()],
            )
            .await
            .unwrap();
            assert_eq!(wol_res["ok"], true);
            assert_eq!(wol_res["sent"], 2);
            assert_eq!(st.wol_macs.lock().unwrap().len(), 2);

            (base, tok.to_string())
        });

        // 5. C ABI FFI smoke round-trip (invoked outside block_on, matching real mobile threads)
        let c_base = CString::new(base).unwrap();
        let c_tok = CString::new(tok).unwrap();
        let c_shell = CString::new("/bin/bash").unwrap();
        let c_title = CString::new("FFI Term").unwrap();

        let p_create = ffi::fastdesk_mobile_terminal_create_session(
            c_base.as_ptr(),
            c_tok.as_ptr(),
            c_shell.as_ptr(),
            c_title.as_ptr(),
            90,
            28,
        );
        let v_create: Value =
            serde_json::from_str(unsafe { CStr::from_ptr(p_create) }.to_str().unwrap()).unwrap();
        ffi::fastdesk_mobile_free_string(p_create);
        assert_eq!(v_create["ok"], true);
        let ffi_sid = v_create["id"].as_str().unwrap().to_string();
        let c_sid = CString::new(ffi_sid).unwrap();

        let p_list = ffi::fastdesk_mobile_terminal_list_sessions(c_base.as_ptr(), c_tok.as_ptr());
        let v_list: Value =
            serde_json::from_str(unsafe { CStr::from_ptr(p_list) }.to_str().unwrap()).unwrap();
        ffi::fastdesk_mobile_free_string(p_list);
        assert_eq!(v_list["sessions"].as_array().unwrap().len(), 1);

        let c_in = CString::new("pwd\n").unwrap();
        let p_in = ffi::fastdesk_mobile_terminal_send_input(
            c_base.as_ptr(),
            c_tok.as_ptr(),
            c_sid.as_ptr(),
            c_in.as_ptr(),
        );
        let v_in: Value =
            serde_json::from_str(unsafe { CStr::from_ptr(p_in) }.to_str().unwrap()).unwrap();
        ffi::fastdesk_mobile_free_string(p_in);
        assert_eq!(v_in["ok"], true);

        let p_rsz = ffi::fastdesk_mobile_terminal_resize(
            c_base.as_ptr(),
            c_tok.as_ptr(),
            c_sid.as_ptr(),
            100,
            30,
        );
        let v_rsz: Value =
            serde_json::from_str(unsafe { CStr::from_ptr(p_rsz) }.to_str().unwrap()).unwrap();
        ffi::fastdesk_mobile_free_string(p_rsz);
        assert_eq!(v_rsz["ok"], true);

        let p_out = ffi::fastdesk_mobile_terminal_poll_output(
            c_base.as_ptr(),
            c_tok.as_ptr(),
            c_sid.as_ptr(),
            0,
        );
        let v_out: Value =
            serde_json::from_str(unsafe { CStr::from_ptr(p_out) }.to_str().unwrap()).unwrap();
        ffi::fastdesk_mobile_free_string(p_out);
        assert_eq!(v_out["ok"], true);
        assert!(v_out["data"].as_str().unwrap().contains("pwd"));

        let p_del = ffi::fastdesk_mobile_terminal_delete_session(
            c_base.as_ptr(),
            c_tok.as_ptr(),
            c_sid.as_ptr(),
        );
        let v_del: Value =
            serde_json::from_str(unsafe { CStr::from_ptr(p_del) }.to_str().unwrap()).unwrap();
        ffi::fastdesk_mobile_free_string(p_del);
        assert_eq!(v_del["ok"], true);

        let c_txt = CString::new("FFI测试✨").unwrap();
        let p_txt = ffi::fastdesk_mobile_sidecar_input_text(
            c_base.as_ptr(),
            c_tok.as_ptr(),
            c_txt.as_ptr(),
        );
        let v_txt: Value =
            serde_json::from_str(unsafe { CStr::from_ptr(p_txt) }.to_str().unwrap()).unwrap();
        ffi::fastdesk_mobile_free_string(p_txt);
        assert_eq!(v_txt["ok"], true);

        let c_pw = CString::new("secret-pin-1234").unwrap();
        let p_unl = ffi::fastdesk_mobile_sidecar_unlock_desktop(
            c_base.as_ptr(),
            c_tok.as_ptr(),
            c_pw.as_ptr(),
        );
        let v_unl: Value =
            serde_json::from_str(unsafe { CStr::from_ptr(p_unl) }.to_str().unwrap()).unwrap();
        ffi::fastdesk_mobile_free_string(p_unl);
        assert_eq!(v_unl["ok"], true);

        let c_macs = CString::new(r#"["AA:BB:CC:DD:EE:FF"]"#).unwrap();
        let p_wol = ffi::fastdesk_mobile_sidecar_wol(
            c_base.as_ptr(),
            c_tok.as_ptr(),
            c_macs.as_ptr(),
        );
        let v_wol: Value =
            serde_json::from_str(unsafe { CStr::from_ptr(p_wol) }.to_str().unwrap()).unwrap();
        ffi::fastdesk_mobile_free_string(p_wol);
        assert_eq!(v_wol["ok"], true);

        let p_disp = ffi::fastdesk_mobile_core_get_displays();
        let v_disp: Value =
            serde_json::from_str(unsafe { CStr::from_ptr(p_disp) }.to_str().unwrap()).unwrap();
        ffi::fastdesk_mobile_free_string(p_disp);
        assert_eq!(v_disp["ok"], true);
        assert!(v_disp["displays"].is_array());
    }
}

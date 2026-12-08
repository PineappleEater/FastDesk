pub mod crypto;
pub mod ffi;
pub mod jni_bridge;
pub mod ml_client;
pub mod ml_crypto;
pub mod rendezvous;
pub mod sidecar;
pub mod stream_engine;
pub mod touch;
pub mod tunnel;

use std::sync::OnceLock;
use tokio::runtime::Runtime;
use tunnel::TunnelRegistry;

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
        assert!(matches!(evs[0], MoonlightInputEvent::MouseMoveRel { dx, dy } if dx >= 25 && dy >= 14));

        // Quick single tap -> left press + release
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
            vec![
                MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_PRESS, button: BUTTON_LEFT },
                MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_RELEASE, button: BUTTON_LEFT },
            ]
        );

        // Double tap & drag -> Drag-lock (PRESS on move, REL moves, RELEASE on lift without MouseMoveAbs)
        let _ = tr.process_touches(
            &[TouchPoint { id: 3, x: 50.0, y: 50.0, phase: TouchPhase::Began }],
            2180,
        );
        let drag_evs = tr.process_touches(
            &[TouchPoint { id: 3, x: 80.0, y: 50.0, phase: TouchPhase::Moved }],
            2220,
        );
        assert_eq!(
            drag_evs[0],
            MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_PRESS, button: BUTTON_LEFT }
        );
        assert!(matches!(drag_evs[1], MoonlightInputEvent::MouseMoveRel { .. }));
        let up_evs = tr.process_touches(
            &[TouchPoint { id: 3, x: 80.0, y: 50.0, phase: TouchPhase::Ended }],
            2300,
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
            1020,
        );
        assert!(drag_start.iter().any(|e| matches!(
            e,
            MoonlightInputEvent::MouseButton { action: BUTTON_ACTION_PRESS, button: BUTTON_LEFT }
        )));
        let cancel_evs = dt_cancel.process_touches(
            &[TouchPoint { id: 10, x: 160.0, y: 100.0, phase: TouchPhase::Cancelled }],
            1040,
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
            tokio::spawn(async move {
                while let Some(incoming) = host_ep_clone.accept().await {
                    if let Ok(conn) = incoming.await {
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
            assert!(reg.disconnect(conn_res.session_id).await);

            host_ep.close().await;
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
        assert_eq!(count, 3);
        assert_eq!(out[0].kind, 1); // MouseMoveAbs
        assert_eq!((out[0].a, out[0].b), (1000, 500));

        // set_mode_releasing releases active drag-lock when switching to DirectTouch
        let _ = ffi::fastdesk_mobile_touch_set_mode_releasing(tr, 0, out.as_mut_ptr(), 8);
        let lock_cnt = ffi::fastdesk_mobile_touch_set_drag_lock(tr, true, out.as_mut_ptr(), 8);
        assert_eq!(lock_cnt, 1);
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

    #[test]
    fn test_stream_c_abi_status_callback_and_poll_roundtrip() {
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
}

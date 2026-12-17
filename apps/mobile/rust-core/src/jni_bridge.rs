#![cfg(target_os = "android")]

use crate::core_client::{
    connect_core, core_force_idr, core_gamepad_arrive, core_gamepad_disconnect,
    core_gamepad_poll_rumble, core_gamepad_refresh, core_gamepad_send_state, core_get_displays,
    core_mic_has_native_opus, core_mic_push_pcm, core_mic_send_opus, core_mic_set_enabled,
    core_set_bitrate, core_set_display_enabled, core_set_privacy, core_unlock_desktop,
    start_core_stream, CoreStreamStartRequest,
};
use crate::crypto::{
    build_qr_uri, generate_passphrase, parse_qr_uri, parse_relay_uri, DeviceAnnouncement,
    QrPairingPayload, WorkspaceKeys,
};
use crate::lan_mdns::discover_with_keys;
use crate::rendezvous::{announce_self, fetch_peers, DiscoveredPeer};
use crate::sidecar::{
    build_text_clipboard_payload, download_remote_file, fetch_health, fetch_preview, get_clipboard,
    get_display_scale, list_remote_files, push_clipboard, send_system_action, set_display_scale,
    set_privacy_screen, sidecar_input_text, sidecar_unlock_desktop, sidecar_wol,
    terminal_create_session, terminal_delete_session, terminal_list_sessions, terminal_poll_output,
    terminal_resize, terminal_send_input, upload_remote_file,
};
use crate::stream_engine::{
    core_audio_generation, poll_core_audio_packet, poll_next_frame_for_session, request_idr_frame,
    send_input_events, start_stream, stop_stream, stream_status, StreamStartRequest,
};
use crate::touch::{
    shortcut_to_events, MobileShortcut, MoonlightInputEvent, TouchInputTranslator, TouchMode,
    TouchPoint,
};
use crate::wol::send_magic_packet;
use crate::{shared_runtime, tunnel_registry};
use jni::objects::{JByteArray, JClass, JObject, JShortArray, JString};
use jni::sys::{jboolean, jfloat, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use serde_json::{json, Value};

fn get_str(env: &mut JNIEnv, s: &JString) -> String {
    // JNI stores supplementary characters as modified UTF-8 surrogate pairs.
    // JavaStr's conversion decodes these before hashing or transmitting text.
    env.get_string(s).map(String::from).unwrap_or_default()
}

fn ret_str(env: &mut JNIEnv, val: String) -> jstring {
    env.new_string(val)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn json_err(env: &mut JNIEnv, err: impl std::fmt::Display) -> jstring {
    ret_str(
        env,
        json!({ "ok": false, "error": err.to_string() }).to_string(),
    )
}

fn json_ok(env: &mut JNIEnv, val: Value) -> jstring {
    ret_str(env, val.to_string())
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_notifyNetworkChange(
    _env: JNIEnv,
    _obj: JObject,
) {
    crate::route_watch::notify_network_change();
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_deriveWorkspaceJson(
    env: JNIEnv,
    _cls: JClass,
    passphrase: JString,
) -> jstring {
    Java_com_fastdesk_mobile_NativeCore_deriveWorkspaceJsonWithKdf(env, _cls, passphrase, 1)
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_deriveWorkspaceJsonWithKdf(
    mut env: JNIEnv,
    _cls: JClass,
    passphrase: JString,
    kdf_version: jint,
) -> jstring {
    let pass = get_str(&mut env, &passphrase);
    match WorkspaceKeys::from_native(&pass, kdf_version) {
        Ok(k) => json_ok(
            &mut env,
            json!({
                "ok": true,
                "namespace_id": k.namespace_id(),
                "meta_key_hex": hex::encode(k.meta_key()),
                "auth_key_hex": hex::encode(k.auth_key()),
            }),
        ),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_generatePassphrase(
    mut env: JNIEnv,
    _cls: JClass,
) -> jstring {
    ret_str(&mut env, generate_passphrase())
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_parseQrUri(
    mut env: JNIEnv,
    _cls: JClass,
    uri: JString,
) -> jstring {
    let raw = get_str(&mut env, &uri);
    match parse_qr_uri(&raw) {
        Ok(p) => json_ok(
            &mut env,
            json!({
                "ok": true,
                "v": p.v,
                "passphrase": p.passphrase,
                "rendezvous_url": p.rendezvous_url,
                "relay_url": p.relay_url,
                "invite_code": p.invite_code,
                "peer_endpoint_id": p.peer_endpoint_id,
                "peer_name": p.peer_name,
                "peer_os": p.peer_os,
                "peer_direct_addrs": p.peer_direct_addrs,
                "peer_media_port": p.peer_media_port,
                "peer_sidecar_port": p.peer_sidecar_port,
            }),
        ),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_parseRelayUri(
    mut env: JNIEnv,
    _cls: JClass,
    uri: JString,
) -> jstring {
    let raw = get_str(&mut env, &uri);
    match parse_relay_uri(&raw) {
        Ok(p) => json_ok(
            &mut env,
            json!({
                "ok": true,
                "v": p.v,
                "relay_url": p.relay_url,
                "rendezvous_url": p.rendezvous_url,
                "access_token": p.access_token,
                "region_label": p.region_label,
            }),
        ),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_buildQrUri(
    mut env: JNIEnv,
    _cls: JClass,
    payload_json: JString,
) -> jstring {
    let raw = get_str(&mut env, &payload_json);
    let payload: QrPairingPayload = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => return json_err(&mut env, e),
    };
    match build_qr_uri(&payload) {
        Ok(uri) => json_ok(&mut env, json!({ "ok": true, "uri": uri })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_rendezvousAnnounce(
    env: JNIEnv,
    _cls: JClass,
    rendezvous_url: JString,
    invite_code: JString,
    passphrase: JString,
    announcement_json: JString,
    ttl_secs: jlong,
) -> jstring {
    Java_com_fastdesk_mobile_NativeCore_rendezvousAnnounceWithKdf(
        env,
        _cls,
        rendezvous_url,
        invite_code,
        passphrase,
        announcement_json,
        ttl_secs,
        1,
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_rendezvousAnnounceWithKdf(
    mut env: JNIEnv,
    _cls: JClass,
    rendezvous_url: JString,
    invite_code: JString,
    passphrase: JString,
    announcement_json: JString,
    ttl_secs: jlong,
    kdf_version: jint,
) -> jstring {
    let rv_url = get_str(&mut env, &rendezvous_url);
    let invite = get_str(&mut env, &invite_code);
    let pass = get_str(&mut env, &passphrase);
    let ann_raw = get_str(&mut env, &announcement_json);
    let keys = match WorkspaceKeys::from_native(&pass, kdf_version) {
        Ok(k) => k,
        Err(e) => return json_err(&mut env, e),
    };
    let ann: DeviceAnnouncement = match serde_json::from_str(&ann_raw) {
        Ok(v) => v,
        Err(e) => return json_err(&mut env, e),
    };
    let ttl = if ttl_secs <= 0 {
        None
    } else {
        Some(ttl_secs as u64)
    };
    let eff_rv = crate::resolve_default_rendezvous_url(&rv_url);
    match shared_runtime().block_on(announce_self(eff_rv, &invite, &keys, &ann, ttl)) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_rendezvousPeers(
    env: JNIEnv,
    _cls: JClass,
    rendezvous_url: JString,
    invite_code: JString,
    passphrase: JString,
    self_device_id: JString,
) -> jstring {
    Java_com_fastdesk_mobile_NativeCore_rendezvousPeersWithKdf(
        env,
        _cls,
        rendezvous_url,
        invite_code,
        passphrase,
        self_device_id,
        1,
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_rendezvousPeersWithKdf(
    mut env: JNIEnv,
    _cls: JClass,
    rendezvous_url: JString,
    invite_code: JString,
    passphrase: JString,
    self_device_id: JString,
    kdf_version: jint,
) -> jstring {
    let rv_url = get_str(&mut env, &rendezvous_url);
    let invite = get_str(&mut env, &invite_code);
    let pass = get_str(&mut env, &passphrase);
    let self_id = get_str(&mut env, &self_device_id);
    let keys = match WorkspaceKeys::from_native(&pass, kdf_version) {
        Ok(k) => k,
        Err(e) => return json_err(&mut env, e),
    };
    let self_opt = if self_id.is_empty() {
        None
    } else {
        Some(self_id.as_str())
    };
    let eff_rv = crate::resolve_default_rendezvous_url(&rv_url);
    match shared_runtime().block_on(fetch_peers(eff_rv, &invite, &keys, self_opt)) {
        Ok(peers) => json_ok(&mut env, json!({ "ok": true, "peers": peers })),
        Err(e) => json_err(&mut env, e),
    }
}

#[derive(serde::Deserialize)]
struct ConnectPeerEnvelope {
    #[serde(flatten)]
    peer: DiscoveredPeer,
    #[serde(default)]
    invite_code: Option<String>,
    #[serde(default)]
    secret_key_hex: Option<String>,
    #[serde(default)]
    workspace_relay_url: Option<String>,
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_connectPeer(
    env: JNIEnv,
    _cls: JClass,
    passphrase: JString,
    peer_json: JString,
) -> jstring {
    Java_com_fastdesk_mobile_NativeCore_connectPeerWithKdf(env, _cls, passphrase, peer_json, 1)
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_connectPeerWithKdf(
    mut env: JNIEnv,
    _cls: JClass,
    passphrase: JString,
    peer_json: JString,
    kdf_version: jint,
) -> jstring {
    let pass = get_str(&mut env, &passphrase);
    let peer_raw = get_str(&mut env, &peer_json);
    let keys = match WorkspaceKeys::from_native(&pass, kdf_version) {
        Ok(k) => k,
        Err(e) => return json_err(&mut env, e),
    };
    let req: ConnectPeerEnvelope = match serde_json::from_str(&peer_raw) {
        Ok(p) => p,
        Err(e) => return json_err(&mut env, e),
    };
    let sk = req
        .secret_key_hex
        .as_deref()
        .and_then(|s| hex::decode(s.trim()).ok())
        .and_then(|b| <[u8; 32]>::try_from(b).ok());
    let relay_fallback = crate::resolve_default_relay_fallback(
        req.workspace_relay_url.as_deref(),
        &req.peer.relay_url,
        &req.peer.direct_addrs,
    );
    match shared_runtime().block_on(tunnel_registry().connect_peer_with_options(
        &keys,
        &req.peer,
        req.invite_code.as_deref(),
        sk,
        relay_fallback,
    )) {
        Ok(res) => match serde_json::to_value(&res) {
            Ok(mut val) => {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("ok".into(), Value::Bool(true));
                }
                json_ok(&mut env, val)
            }
            Err(e) => json_err(&mut env, e),
        },
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarHealth(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    match shared_runtime().block_on(fetch_health(&base, &tok)) {
        Ok(res) => json_ok(&mut env, json!(res)),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_tunnelStatus(
    mut env: JNIEnv,
    _cls: JClass,
    session_id: jlong,
) -> jstring {
    match tunnel_registry().status(session_id.max(0) as u64) {
        Some(status) => json_ok(&mut env, json!({ "ok": true, "status": status })),
        None => json_err(&mut env, "tunnel session not found"),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_disconnectPeer(
    _env: JNIEnv,
    _cls: JClass,
    session_id: jlong,
) -> jboolean {
    let ok = shared_runtime().block_on(tunnel_registry().disconnect(session_id.max(0) as u64));
    if ok {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarPreview(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    refresh: jboolean,
    max_width: jint,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let w = if max_width <= 0 {
        640
    } else {
        max_width as u32
    };
    match shared_runtime().block_on(fetch_preview(&base, &tok, refresh == JNI_TRUE, w)) {
        Ok(res) => json_ok(&mut env, json!(res)),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarGetClipboard(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    since_sha: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let since = get_str(&mut env, &since_sha);
    let since_opt = if since.is_empty() {
        None
    } else {
        Some(since.as_str())
    };
    match shared_runtime().block_on(get_clipboard(&base, &tok, since_opt)) {
        Ok(res) => json_ok(
            &mut env,
            json!({ "ok": true, "changed": res.changed, "payload": res.payload }),
        ),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamPushClipboardText(
    mut env: JNIEnv,
    _cls: JClass,
    session_gen: jlong,
    base_url: JString,
    trust_token: JString,
    text: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let token = get_str(&mut env, &trust_token);
    let txt = get_str(&mut env, &text);
    match shared_runtime().block_on(crate::sidecar::push_stream_clipboard_text(
        session_gen as u64,
        &base,
        &token,
        &txt,
    )) {
        Ok(transport) => json_ok(&mut env, json!({ "ok": true, "transport": transport })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarPushClipboardText(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    text: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let txt = get_str(&mut env, &text);
    let payload = build_text_clipboard_payload(&txt);
    match shared_runtime().block_on(push_clipboard(&base, &tok, &payload)) {
        Ok(sha) => json_ok(&mut env, json!({ "ok": true, "sha256": sha })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarListFiles(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    path: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let p = get_str(&mut env, &path);
    let p_opt = if p.is_empty() { None } else { Some(p.as_str()) };
    match shared_runtime().block_on(list_remote_files(&base, &tok, p_opt)) {
        Ok(res) => json_ok(&mut env, json!(res)),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarUploadFile(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    remote_dir: JString,
    filename: JString,
    bytes: JByteArray,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let dir = get_str(&mut env, &remote_dir);
    let name = get_str(&mut env, &filename);
    let data = env.convert_byte_array(&bytes).unwrap_or_default();
    match shared_runtime().block_on(upload_remote_file(&base, &tok, &dir, &name, data)) {
        Ok(res) => json_ok(&mut env, json!(res)),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarDownloadFile(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    remote_path: JString,
) -> jni::sys::jbyteArray {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let rpath = get_str(&mut env, &remote_path);
    match shared_runtime().block_on(download_remote_file(&base, &tok, &rpath)) {
        Ok(data) => env
            .byte_array_from_slice(&data)
            .map(|arr| arr.into_raw())
            .unwrap_or(std::ptr::null_mut()),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarSystemAction(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    action: JString,
    enabled_tri: jint,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let act = get_str(&mut env, &action);
    let en = match enabled_tri {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    match shared_runtime().block_on(send_system_action(&base, &tok, &act, en)) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true, "action": act })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarSetPrivacy(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    enabled: jboolean,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let en = enabled == JNI_TRUE;
    match shared_runtime().block_on(set_privacy_screen(&base, &tok, en)) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true, "enabled": en })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarGetDisplayScale(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    match shared_runtime().block_on(get_display_scale(&base, &tok)) {
        Ok(res) => json_ok(&mut env, json!(res)),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarSetDisplayScale(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    percent: jint,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    match shared_runtime().block_on(set_display_scale(&base, &tok, percent.max(100) as u32)) {
        Ok(res) => json_ok(&mut env, json!(res)),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchCreate(
    _env: JNIEnv,
    _cls: JClass,
    mode: jint,
    view_w: jfloat,
    view_h: jfloat,
    stream_w: jint,
    stream_h: jint,
) -> jlong {
    let m = if mode == 1 {
        TouchMode::DirectTouch
    } else {
        TouchMode::TrackpadRelative
    };
    let t = TouchInputTranslator::new(
        m,
        view_w,
        view_h,
        stream_w.max(1) as u16,
        stream_h.max(1) as u16,
    );
    Box::into_raw(Box::new(t)) as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchDestroy(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) {
    if handle != 0 {
        unsafe {
            let _ = Box::from_raw(handle as *mut TouchInputTranslator);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchSetMode(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    mode: jint,
) {
    if let Some(t) = unsafe { (handle as *mut TouchInputTranslator).as_mut() } {
        let _ = t.set_mode_releasing(if mode == 1 {
            TouchMode::DirectTouch
        } else {
            TouchMode::TrackpadRelative
        });
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchSetModeReleasingJson(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    mode: jint,
) -> jstring {
    let Some(t) = (unsafe { (handle as *mut TouchInputTranslator).as_mut() }) else {
        return ret_str(&mut env, "[]".into());
    };
    let events = t.set_mode_releasing(if mode == 1 {
        TouchMode::DirectTouch
    } else {
        TouchMode::TrackpadRelative
    });
    ret_str(
        &mut env,
        serde_json::to_string(&events).unwrap_or_else(|_| "[]".into()),
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchSetViewport(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    view_w: jfloat,
    view_h: jfloat,
    stream_w: jint,
    stream_h: jint,
) {
    if let Some(t) = unsafe { (handle as *mut TouchInputTranslator).as_mut() } {
        t.set_viewport(
            view_w,
            view_h,
            stream_w.max(1) as u16,
            stream_h.max(1) as u16,
        );
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchProcessJson(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    points_json: JString,
    now_ms: jlong,
) -> jstring {
    let Some(t) = (unsafe { (handle as *mut TouchInputTranslator).as_mut() }) else {
        return ret_str(&mut env, "[]".into());
    };
    let raw = get_str(&mut env, &points_json);
    let pts: Vec<TouchPoint> = serde_json::from_str(&raw).unwrap_or_default();
    let events = t.process_touches(&pts, now_ms.max(0) as u64);
    ret_str(
        &mut env,
        serde_json::to_string(&events).unwrap_or_else(|_| "[]".into()),
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchTickLongPressJson(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    now_ms: jlong,
) -> jstring {
    let Some(t) = (unsafe { (handle as *mut TouchInputTranslator).as_mut() }) else {
        return ret_str(&mut env, "[]".into());
    };
    let events = t.tick_long_press(now_ms.max(0) as u64);
    ret_str(
        &mut env,
        serde_json::to_string(&events).unwrap_or_else(|_| "[]".into()),
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchSetDragLockJson(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    enabled: jboolean,
) -> jstring {
    let Some(t) = (unsafe { (handle as *mut TouchInputTranslator).as_mut() }) else {
        return ret_str(&mut env, "[]".into());
    };
    let events = t.set_drag_lock(enabled == JNI_TRUE);
    ret_str(
        &mut env,
        serde_json::to_string(&events).unwrap_or_else(|_| "[]".into()),
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchApplyPinchPanJson(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    scale_delta: jfloat,
    pan_dx: jfloat,
    pan_dy: jfloat,
) -> jstring {
    let Some(t) = (unsafe { (handle as *mut TouchInputTranslator).as_mut() }) else {
        return ret_str(&mut env, "{}".into());
    };
    let ev = t.apply_pinch_pan(scale_delta, pan_dx, pan_dy);
    ret_str(
        &mut env,
        serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into()),
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchResetZoomJson(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jstring {
    let Some(t) = (unsafe { (handle as *mut TouchInputTranslator).as_mut() }) else {
        return ret_str(&mut env, "{}".into());
    };
    let ev = t.reset_zoom();
    ret_str(
        &mut env,
        serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into()),
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_shortcutEventsJson(
    mut env: JNIEnv,
    _cls: JClass,
    shortcut_name: JString,
) -> jstring {
    let name = get_str(&mut env, &shortcut_name);
    let sc = match name.trim().to_ascii_lowercase().as_str() {
        "ctrl" => Some(MobileShortcut::Ctrl),
        "alt" => Some(MobileShortcut::Alt),
        "win" => Some(MobileShortcut::Win),
        "esc" => Some(MobileShortcut::Esc),
        "tab" => Some(MobileShortcut::Tab),
        "del" => Some(MobileShortcut::Del),
        "copy" => Some(MobileShortcut::Copy),
        "paste" => Some(MobileShortcut::Paste),
        "taskmgr" => Some(MobileShortcut::TaskMgr),
        "ctrl_alt_del" => Some(MobileShortcut::CtrlAltDel),
        "win_d" => Some(MobileShortcut::WinD),
        "win_l" => Some(MobileShortcut::WinL),
        _ => None,
    };
    let events = sc.map(shortcut_to_events).unwrap_or_default();
    ret_str(
        &mut env,
        serde_json::to_string(&events).unwrap_or_else(|_| "[]".into()),
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamStart(
    mut env: JNIEnv,
    _cls: JClass,
    request_json: JString,
) -> jstring {
    let raw = get_str(&mut env, &request_json);
    let req: StreamStartRequest = match serde_json::from_str(&raw) {
        Ok(r) => r,
        Err(e) => return json_err(&mut env, format!("parse StreamStartRequest: {e}")),
    };
    let session_gen = start_stream(req);
    json_ok(&mut env, json!({ "ok": true, "session_gen": session_gen }))
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamStop(_env: JNIEnv, _cls: JClass) {
    stop_stream();
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamRequestIdr(
    _env: JNIEnv,
    _cls: JClass,
) {
    request_idr_frame();
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamStatusJson(
    mut env: JNIEnv,
    _cls: JClass,
) -> jstring {
    let snap = stream_status();
    match serde_json::to_value(&snap) {
        Ok(mut val) => {
            if let Some(obj) = val.as_object_mut() {
                obj.insert("ok".into(), Value::Bool(true));
            }
            json_ok(&mut env, val)
        }
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamSendInputJson(
    mut env: JNIEnv,
    _cls: JClass,
    events_json: JString,
) -> jint {
    let raw = get_str(&mut env, &events_json);
    let events: Vec<MoonlightInputEvent> = serde_json::from_str(&raw).unwrap_or_default();
    send_input_events(&events) as jint
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamNextFrame(
    env: JNIEnv,
    _cls: JClass,
    session_gen: jlong,
    timeout_ms: jlong,
) -> jni::sys::jbyteArray {
    let expected_gen = session_gen.max(0) as u64;
    let ms = timeout_ms.clamp(0, 5000) as u64;
    match poll_next_frame_for_session(expected_gen, ms) {
        Some(frame) => {
            let wire = frame.to_wire_bytes();
            env.byte_array_from_slice(&wire)
                .map(|arr| arr.into_raw())
                .unwrap_or(std::ptr::null_mut())
        }
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamAudioGeneration(
    _env: JNIEnv,
    _cls: JClass,
) -> jlong {
    core_audio_generation() as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamNextAudioPacket(
    env: JNIEnv,
    _cls: JClass,
    generation: jlong,
    timeout_ms: jlong,
) -> jni::sys::jbyteArray {
    let timeout = std::time::Duration::from_millis(timeout_ms.clamp(0, 5000) as u64);
    let Some(packet) = poll_core_audio_packet(generation as u64, timeout) else {
        return std::ptr::null_mut();
    };
    // Audio sample rate in little-endian, followed by a complete Opus packet.
    let mut wire = Vec::with_capacity(4 + packet.opus_payload.len());
    wire.extend_from_slice(&packet.sample_rate.to_le_bytes());
    wire.extend_from_slice(&packet.opus_payload);
    env.byte_array_from_slice(&wire)
        .map(|arr| arr.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/* =========================================================================
 * v0.3.0: Native FastDesk Core (`fastdesk-core/1`) Streaming & Live Controls
 * ========================================================================= */

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreStartStream(
    mut env: JNIEnv,
    _cls: JClass,
    request_json: JString,
) -> jstring {
    let raw = get_str(&mut env, &request_json);
    let req: CoreStreamStartRequest = match serde_json::from_str(&raw) {
        Ok(r) => r,
        Err(e) => return json_err(&mut env, format!("parse CoreStreamStartRequest: {e}")),
    };
    let session_gen = start_core_stream(req);
    json_ok(&mut env, json!({ "ok": true, "session_gen": session_gen }))
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreConnect(
    mut env: JNIEnv,
    _cls: JClass,
    request_json: JString,
) -> jstring {
    let raw = get_str(&mut env, &request_json);
    let req: CoreStreamStartRequest = match serde_json::from_str(&raw) {
        Ok(r) => r,
        Err(e) => return json_err(&mut env, format!("parse CoreStreamStartRequest: {e}")),
    };
    match shared_runtime().block_on(connect_core(req)) {
        Ok(res) => json_ok(&mut env, json!(res)),
        Err(err) => json_ok(
            &mut env,
            json!({
                "ok": false,
                "fallback_recommended": err.fallback_recommended,
                "error": err.message,
            }),
        ),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreSetDisplay(
    env: JNIEnv,
    _cls: JClass,
    display_mode: JString,
    target_display_id: JString,
    width: jint,
    height: jint,
    fps: jint,
    dpi_percent: jint,
) -> jstring {
    set_display(
        env,
        display_mode,
        target_display_id,
        width,
        height,
        fps,
        dpi_percent,
        None,
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreSetDisplayForGeneration(
    env: JNIEnv,
    _cls: JClass,
    expected_gen: jlong,
    display_mode: JString,
    target_display_id: JString,
    width: jint,
    height: jint,
    fps: jint,
    dpi_percent: jint,
) -> jstring {
    set_display(
        env,
        display_mode,
        target_display_id,
        width,
        height,
        fps,
        dpi_percent,
        Some(expected_gen.max(0) as u64),
    )
}

fn set_display(
    mut env: JNIEnv,
    display_mode: JString,
    target_display_id: JString,
    width: jint,
    height: jint,
    fps: jint,
    dpi_percent: jint,
    expected: Option<u64>,
) -> jstring {
    let mode = get_str(&mut env, &display_mode);
    let target = get_str(&mut env, &target_display_id);
    let target_opt = if target.trim().is_empty() {
        None
    } else {
        Some(target.as_str())
    };
    let dpi_opt = if dpi_percent > 0 {
        Some(dpi_percent as u32)
    } else {
        None
    };
    match shared_runtime().block_on(crate::core_client::core_set_display_for_generation(
        expected,
        &mode,
        target_opt,
        width.max(0) as u32,
        height.max(0) as u32,
        fps.max(0) as u32,
        dpi_opt,
    )) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreSetDisplayEnabled(
    mut env: JNIEnv,
    _cls: JClass,
    display_id: JString,
    enabled: jboolean,
) -> jstring {
    let did = get_str(&mut env, &display_id);
    let en = enabled == JNI_TRUE;
    match shared_runtime().block_on(core_set_display_enabled(&did, en)) {
        Ok(()) => json_ok(
            &mut env,
            json!({ "ok": true, "display_id": did, "enabled": en }),
        ),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreSetPrivacy(
    mut env: JNIEnv,
    _cls: JClass,
    enabled: jboolean,
) -> jstring {
    let en = enabled == JNI_TRUE;
    match shared_runtime().block_on(core_set_privacy(en)) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true, "enabled": en })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreSetBitrate(
    mut env: JNIEnv,
    _cls: JClass,
    bitrate_kbps: jint,
) -> jstring {
    let kbps = bitrate_kbps.max(1_000) as u32;
    match shared_runtime().block_on(core_set_bitrate(kbps)) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true, "bitrate_kbps": kbps })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreForceIdr(
    mut env: JNIEnv,
    _cls: JClass,
) -> jstring {
    match shared_runtime().block_on(core_force_idr()) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreGetDisplays(
    mut env: JNIEnv,
    _cls: JClass,
) -> jstring {
    let snap = core_get_displays();
    json_ok(&mut env, json!(snap))
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreUnlockDesktop(
    mut env: JNIEnv,
    _cls: JClass,
    password: JString,
) -> jstring {
    let pw = get_str(&mut env, &password);
    match shared_runtime().block_on(core_unlock_desktop(&pw)) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true })),
        Err(e) => json_err(&mut env, e),
    }
}

/* =========================================================================
 * v0.3.0: Encrypted LAN mDNS Discovery & Wake-on-LAN
 * ========================================================================= */

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_discoverLanPeers(
    env: JNIEnv,
    _cls: JClass,
    passphrase: JString,
    self_device_id: JString,
    timeout_ms: jlong,
) -> jstring {
    Java_com_fastdesk_mobile_NativeCore_discoverLanPeersWithKdf(
        env,
        _cls,
        passphrase,
        self_device_id,
        timeout_ms,
        1,
    )
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_discoverLanPeersWithKdf(
    mut env: JNIEnv,
    _cls: JClass,
    passphrase: JString,
    self_device_id: JString,
    timeout_ms: jlong,
    kdf_version: jint,
) -> jstring {
    let pass = get_str(&mut env, &passphrase);
    let self_id = get_str(&mut env, &self_device_id);
    match WorkspaceKeys::from_native(&pass, kdf_version)
        .and_then(|keys| discover_with_keys(&keys, &self_id, timeout_ms.max(0) as u64))
    {
        Ok(peers) => json_ok(&mut env, json!({ "ok": true, "peers": peers })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sendWol(
    mut env: JNIEnv,
    _cls: JClass,
    mac_addr: JString,
    broadcast_addr: JString,
) -> jstring {
    let mac = get_str(&mut env, &mac_addr);
    let bcast = get_str(&mut env, &broadcast_addr);
    let bcast_opt = if bcast.trim().is_empty() {
        None
    } else {
        Some(bcast.as_str())
    };
    match send_magic_packet(&mac, bcast_opt) {
        Ok(bytes_sent) => json_ok(&mut env, json!({ "ok": true, "bytes_sent": bytes_sent })),
        Err(e) => json_err(&mut env, e),
    }
}

/* =========================================================================
 * v0.3.0: Sidecar Shared Terminal, Unicode Input, Win11 Unlock & Remote WoL
 * ========================================================================= */

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_terminalListSessions(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    match shared_runtime().block_on(terminal_list_sessions(&base, &tok)) {
        Ok(res) => json_ok(&mut env, json!(res)),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_terminalCreateSession(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    shell: JString,
    title: JString,
    cols: jint,
    rows: jint,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let sh = get_str(&mut env, &shell);
    let ti = get_str(&mut env, &title);
    let sh_opt = if sh.trim().is_empty() {
        None
    } else {
        Some(sh.as_str())
    };
    let ti_opt = if ti.trim().is_empty() {
        None
    } else {
        Some(ti.as_str())
    };
    match shared_runtime().block_on(terminal_create_session(
        &base,
        &tok,
        sh_opt,
        ti_opt,
        cols.clamp(0, u16::MAX as i32) as u16,
        rows.clamp(0, u16::MAX as i32) as u16,
    )) {
        Ok(res) => json_ok(
            &mut env,
            json!({
                "ok": res.ok,
                "id": res.session.id,
                "session": res.session,
            }),
        ),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_terminalSendInput(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    session_id: JString,
    data: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let sid = get_str(&mut env, &session_id);
    let input = get_str(&mut env, &data);
    match shared_runtime().block_on(terminal_send_input(&base, &tok, &sid, &input)) {
        Ok(val) => json_ok(&mut env, val),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_terminalResize(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    session_id: JString,
    cols: jint,
    rows: jint,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let sid = get_str(&mut env, &session_id);
    match shared_runtime().block_on(terminal_resize(
        &base,
        &tok,
        &sid,
        cols.clamp(1, u16::MAX as i32) as u16,
        rows.clamp(1, u16::MAX as i32) as u16,
    )) {
        Ok(val) => json_ok(&mut env, val),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_terminalPollOutput(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    session_id: JString,
    offset: jlong,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let sid = get_str(&mut env, &session_id);
    match shared_runtime().block_on(terminal_poll_output(
        &base,
        &tok,
        &sid,
        offset.max(0) as u64,
    )) {
        Ok(res) => json_ok(&mut env, json!(res)),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_terminalDeleteSession(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    session_id: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let sid = get_str(&mut env, &session_id);
    match shared_runtime().block_on(terminal_delete_session(&base, &tok, &sid)) {
        Ok(val) => json_ok(&mut env, val),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarInputText(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    text: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let txt = get_str(&mut env, &text);
    match shared_runtime().block_on(sidecar_input_text(&base, &tok, &txt)) {
        Ok(val) => json_ok(&mut env, val),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarUnlockDesktop(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    password: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let pw = get_str(&mut env, &password);
    match shared_runtime().block_on(sidecar_unlock_desktop(&base, &tok, &pw)) {
        Ok(res) => json_ok(&mut env, json!(res)),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_sidecarWol(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    mac_addrs_json: JString,
) -> jstring {
    let base = get_str(&mut env, &base_url);
    let tok = get_str(&mut env, &trust_token);
    let raw_macs = get_str(&mut env, &mac_addrs_json);
    let macs: Vec<String> = serde_json::from_str::<Vec<String>>(&raw_macs).unwrap_or_else(|_| {
        raw_macs
            .split([',', ';', '\n', ' '])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect()
    });
    match shared_runtime().block_on(sidecar_wol(&base, &tok, &macs)) {
        Ok(val) => json_ok(&mut env, val),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_precisionCreate(
    _env: JNIEnv,
    _cls: JClass,
) -> jlong {
    crate::ffi::fastdesk_mobile_precision_create() as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_precisionDestroy(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) {
    crate::ffi::fastdesk_mobile_precision_destroy(handle as *mut crate::touch::PrecisionPad);
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_precisionProcess(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    payload: JString,
) -> jstring {
    let Some(pad) = (unsafe { (handle as *mut crate::touch::PrecisionPad).as_mut() }) else {
        return json_err(&mut env, "pad closed");
    };
    let raw = get_str(&mut env, &payload);
    ret_str(&mut env, pad.process_json(&raw))
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_mobileAction(
    mut env: JNIEnv,
    _cls: JClass,
    base_url: JString,
    trust_token: JString,
    operation: JString,
    payload: JString,
) -> jstring {
    let result = shared_runtime().block_on(crate::sidecar::mobile_action(
        &get_str(&mut env, &base_url),
        &get_str(&mut env, &trust_token),
        &get_str(&mut env, &operation),
        &get_str(&mut env, &payload),
    ));
    match result {
        Ok(v) => json_ok(&mut env, v),
        Err(err) => json_err(&mut env, err),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_agentGeneration(
    mut env: JNIEnv,
    _cls: JClass,
) -> jstring {
    ret_str(&mut env, crate::core_client::agent_generation())
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_agentIdentity(
    mut env: JNIEnv,
    _cls: JClass,
    secret: JString,
) -> jstring {
    let Ok(raw) = env.get_string(&secret).map(String::from) else {
        return json_err(&mut env, "无效标识");
    };
    json_ok(
        &mut env,
        crate::core_client::agent_identity(&zeroize::Zeroizing::new(raw)),
    )
}

/* =========================================================================
 * v0.3.14: Low-Latency 10ms Opus Microphone Uplink & Gamepad Passthrough
 * ========================================================================= */

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreMicHasNativeOpus(
    _env: JNIEnv,
    _cls: JClass,
) -> jboolean {
    if core_mic_has_native_opus() {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreMicSetEnabled(
    mut env: JNIEnv,
    _cls: JClass,
    enabled: jboolean,
) -> jstring {
    match core_mic_set_enabled(enabled == JNI_TRUE) {
        Ok(val) => json_ok(&mut env, val),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreMicPushPcm(
    env: JNIEnv,
    _cls: JClass,
    samples: JShortArray,
    count: jint,
) -> jint {
    if count <= 0 || samples.is_null() {
        return 0;
    }
    let len = (count as usize).min(4800);
    let mut buf = vec![0i16; len];
    if env.get_short_array_region(&samples, 0, &mut buf).is_err() {
        return -1;
    }
    match core_mic_push_pcm(&buf) {
        Ok(sent) => sent as jint,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreMicSendOpus(
    env: JNIEnv,
    _cls: JClass,
    payload: JByteArray,
    length: jint,
    flags: jint,
    capture_ts_us: jint,
) -> jint {
    if length <= 0 || length > 512 || payload.is_null() {
        return -1;
    }
    let mut buf = vec![0i8; length as usize];
    if env.get_byte_array_region(&payload, 0, &mut buf).is_err() {
        return -1;
    }
    let bytes: &[u8] = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, buf.len()) };
    match core_mic_send_opus(bytes, (flags & 0xff) as u8, capture_ts_us as u32) {
        Ok(()) => 1,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreGamepadArrive(
    mut env: JNIEnv,
    _cls: JClass,
    slot: jint,
    kind: jint,
    capabilities: jint,
) -> jstring {
    if !(0..4).contains(&slot) {
        return json_err(&mut env, "invalid gamepad slot");
    }
    match shared_runtime().block_on(core_gamepad_arrive(
        slot as u8,
        kind.clamp(1, 3) as u8,
        (capabilities & 0x1f) as u16,
    )) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true, "slot": slot })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreGamepadDisconnect(
    mut env: JNIEnv,
    _cls: JClass,
    slot: jint,
) -> jstring {
    if !(0..4).contains(&slot) {
        return json_err(&mut env, "invalid gamepad slot");
    }
    match shared_runtime().block_on(core_gamepad_disconnect(slot as u8)) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true, "slot": slot })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreGamepadRefresh(
    _env: JNIEnv,
    _cls: JClass,
    slot: jint,
) -> jint {
    if !(0..4).contains(&slot) {
        return -1;
    }
    if shared_runtime()
        .block_on(core_gamepad_refresh(slot as u8))
        .is_ok()
    {
        1
    } else {
        -2
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreGamepadSendState(
    _env: JNIEnv,
    _cls: JClass,
    slot: jint,
    seq: jint,
    buttons: jint,
    lt: jint,
    rt: jint,
    lx: jint,
    ly: jint,
    rx: jint,
    ry: jint,
    ts_ms: jlong,
) -> jint {
    if !(0..4).contains(&slot) {
        return -1;
    }
    let state = crate::gamepad::GamepadState {
        slot: slot as u8,
        flags: 1,
        seq: (seq & 0xffff) as u16,
        buttons: (buttons as u32) & crate::gamepad::mapping::buttons::ALL,
        left_trigger: lt.clamp(0, 255) as u8,
        right_trigger: rt.clamp(0, 255) as u8,
        lx: lx.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ly: ly.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        rx: rx.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ry: ry.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        client_ts_ms: (ts_ms as u64 & 0xffff_ffff) as u32,
    };
    if core_gamepad_send_state(state).is_ok() {
        1
    } else {
        -2
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreGamepadPollRumble(
    mut env: JNIEnv,
    _cls: JClass,
) -> jstring {
    match shared_runtime().block_on(core_gamepad_poll_rumble()) {
        Some(r) => json_ok(
            &mut env,
            json!({
                "ok": true,
                "has_rumble": true,
                "slot": r.slot,
                "low": r.low,
                "high": r.high,
                "left_trigger": r.left_trigger,
                "right_trigger": r.right_trigger,
            }),
        ),
        None => json_ok(&mut env, json!({ "ok": true, "has_rumble": false })),
    }
}

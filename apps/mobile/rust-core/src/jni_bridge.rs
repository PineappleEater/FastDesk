#![cfg(target_os = "android")]

use crate::core_client::{
    connect_core, core_force_idr, core_get_displays, core_set_bitrate, core_set_display,
    core_set_display_enabled, core_set_privacy, core_unlock_desktop, start_core_stream,
    CoreStreamStartRequest,
};
use crate::crypto::{
    build_qr_uri, generate_passphrase, parse_qr_uri, parse_relay_uri, DeviceAnnouncement,
    QrPairingPayload, WorkspaceKeys,
};
use crate::lan_mdns::discover_lan_peers;
use crate::rendezvous::{announce_self, fetch_peers, DiscoveredPeer};
use crate::sidecar::{
    build_text_clipboard_payload, download_remote_file, fetch_health, fetch_preview, get_clipboard,
    get_display_scale, list_remote_files, push_clipboard, send_system_action, set_display_scale,
    set_privacy_screen, sidecar_input_text, sidecar_unlock_desktop, sidecar_wol,
    terminal_create_session, terminal_delete_session, terminal_list_sessions,
    terminal_poll_output, terminal_resize, terminal_send_input, upload_remote_file,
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
use jni::objects::{JByteArray, JClass, JObject, JString};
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
    mut env: JNIEnv,
    _cls: JClass,
    passphrase: JString,
) -> jstring {
    let pass = get_str(&mut env, &passphrase);
    match WorkspaceKeys::from_passphrase(&pass) {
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
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_generateDeviceIdentity(
    mut env: JNIEnv, _cls: JClass,
) -> jstring {
    ret_str(&mut env, crate::device_group::new_identity())
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_setDeviceIdentity(
    mut env: JNIEnv, _cls: JClass, raw: JString,
) -> jboolean {
    if crate::device_group::configure_identity(&get_str(&mut env, &raw)) { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_deviceGroupAction(
    mut env: JNIEnv, _cls: JClass, raw: JString,
) -> jstring {
    let raw = get_str(&mut env, &raw);
    match crate::device_group::run_json(&raw) {
        Ok(mut result) => { result["ok"] = json!(true); json_ok(&mut env, result) }
        Err(error) => json_err(&mut env, error),
    }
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
                "device_group_id": p.device_group_id,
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
    mut env: JNIEnv,
    _cls: JClass,
    rendezvous_url: JString,
    invite_code: JString,
    passphrase: JString,
    announcement_json: JString,
    ttl_secs: jlong,
) -> jstring {
    let rv_url = get_str(&mut env, &rendezvous_url);
    let invite = get_str(&mut env, &invite_code);
    let pass = get_str(&mut env, &passphrase);
    let ann_raw = get_str(&mut env, &announcement_json);
    let keys = match WorkspaceKeys::from_passphrase(&pass) {
        Ok(k) => k,
        Err(e) => return json_err(&mut env, e),
    };
    let ann: DeviceAnnouncement = match serde_json::from_str(&ann_raw) {
        Ok(v) => v,
        Err(e) => return json_err(&mut env, e),
    };
    let ttl = if ttl_secs <= 0 { None } else { Some(ttl_secs as u64) };
    let eff_rv = crate::resolve_default_rendezvous_url(&rv_url);
    match shared_runtime().block_on(announce_self(eff_rv, &invite, &keys, &ann, ttl)) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_rendezvousPeers(
    mut env: JNIEnv,
    _cls: JClass,
    rendezvous_url: JString,
    invite_code: JString,
    passphrase: JString,
    self_device_id: JString,
) -> jstring {
    let rv_url = get_str(&mut env, &rendezvous_url);
    let invite = get_str(&mut env, &invite_code);
    let pass = get_str(&mut env, &passphrase);
    let self_id = get_str(&mut env, &self_device_id);
    let keys = match WorkspaceKeys::from_passphrase(&pass) {
        Ok(k) => k,
        Err(e) => return json_err(&mut env, e),
    };
    let self_opt = if self_id.is_empty() { None } else { Some(self_id.as_str()) };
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
    mut env: JNIEnv,
    _cls: JClass,
    passphrase: JString,
    peer_json: JString,
) -> jstring {
    let pass = get_str(&mut env, &passphrase);
    let peer_raw = get_str(&mut env, &peer_json);
    let keys = match WorkspaceKeys::from_passphrase(&pass) {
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
    if ok { JNI_TRUE } else { JNI_FALSE }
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
    let w = if max_width <= 0 { 640 } else { max_width as u32 };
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
    let since_opt = if since.is_empty() { None } else { Some(since.as_str()) };
    match shared_runtime().block_on(get_clipboard(&base, &tok, since_opt)) {
        Ok(res) => json_ok(&mut env, json!({ "ok": true, "changed": res.changed, "payload": res.payload })),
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
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamTakeClipboard(
    mut env: JNIEnv,
    _cls: JClass,
    session_gen: jlong,
) -> jstring {
    let copied = crate::host_clipboard::take(session_gen as u64);
    json_ok(&mut env, json!({ "ok": true, "changed": copied.is_some(), "payload": copied }))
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
    pixels_per_point: jfloat,
    hold_ms: jint,
    slop_px: jint,
    edge_px: jint,
    double_tap_ms: jint,
    double_tap_slop_px: jint,
    wheel_per_pixel: jfloat,
) -> jlong {
    let m = TouchMode::from_code(mode);
    let mut t = TouchInputTranslator::new(
        m,
        view_w,
        view_h,
        stream_w.max(1) as u16,
        stream_h.max(1) as u16,
    );
    let density = pixels_per_point.clamp(0.5, 8.0);
    t.trackpad_units_per_point = density;
    t.set_display_scale(density);
    t.set_gesture_metrics(
        hold_ms as u64,
        slop_px as f32 / density,
        edge_px as f32 / density,
        double_tap_ms as u64,
        double_tap_slop_px as f32 / density,
        wheel_per_pixel * density,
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
        let _ = t.set_mode_releasing(TouchMode::from_code(mode));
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
    let events = t.set_mode_releasing(TouchMode::from_code(mode));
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
    input_width: jfloat,
    input_height: jfloat,
) {
    if let Some(t) = unsafe { (handle as *mut TouchInputTranslator).as_mut() } {
        t.input_width = input_width;
        t.input_height = input_height;
        t.set_viewport(view_w, view_h, stream_w.max(1) as u16, stream_h.max(1) as u16);
    }
}

/// Scales the motion of the pointer on the trackpads. 1 is the usual speed.
#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchSetPointerSpeed(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    speed: jfloat,
) {
    if let Some(t) = unsafe { (handle as *mut TouchInputTranslator).as_mut() } {
        t.trackpad_sensitivity = speed.clamp(0.25, 4.0);
    }
}

/// Call before a finger begins on the left key (1), the right key (2) or the scroll strip (3).
#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchLand(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    id: jint,
    place: jint,
) {
    if let (Some(t), Some(place)) = (
        unsafe { (handle as *mut TouchInputTranslator).as_mut() },
        crate::touch::Place::from_code(place as u8),
    ) {
        t.land(id as u32, place);
    }
}

/// See `TouchInputTranslator::state_code`.
#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchState(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
) -> jint {
    unsafe { (handle as *const TouchInputTranslator).as_ref() }.map_or(0, |t| t.state_code() as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchSetRemoteMac(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    mac: jboolean,
) {
    if let Some(t) = unsafe { (handle as *mut TouchInputTranslator).as_mut() } {
        t.remote_mac = mac == JNI_TRUE;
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
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchSetScrollSpeed(
    _env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    wheel_per_pixel: jfloat,
) {
    if let Some(t) = unsafe { (handle as *mut TouchInputTranslator).as_mut() } {
        t.scroll_sensitivity = wheel_per_pixel * t.trackpad_units_per_point;
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchSlidePictureJson(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    dx: jfloat,
    dy: jfloat,
) -> jstring {
    let Some(t) = (unsafe { (handle as *mut TouchInputTranslator).as_mut() }) else {
        return ret_str(&mut env, "[]".into());
    };
    let events = t.slide_picture(dx, dy);
    ret_str(
        &mut env,
        serde_json::to_string(&events).unwrap_or_else(|_| "[]".into()),
    )
}

/// Moves an enlarged picture along with the mouse. Unlike fingers this may go past its border.
#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchFollowJson(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    pan_x: jfloat,
    pan_y: jfloat,
) -> jstring {
    let Some(t) = (unsafe { (handle as *mut TouchInputTranslator).as_mut() }) else {
        return ret_str(&mut env, "{}".into());
    };
    ret_str(&mut env, serde_json::to_string(&t.follow(pan_x, pan_y)).unwrap_or_else(|_| "{}".into()))
}

/// Continues after two fingers let go of an enlarged picture.
#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_touchCoastPictureJson(
    mut env: JNIEnv,
    _cls: JClass,
    handle: jlong,
    dx: jfloat,
    dy: jfloat,
) -> jstring {
    let events: Vec<_> = unsafe { (handle as *mut TouchInputTranslator).as_mut() }
        .and_then(|t| t.coast_picture(dx, dy))
        .into_iter()
        .collect();
    ret_str(&mut env, serde_json::to_string(&events).unwrap_or_else(|_| "[]".into()))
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
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_streamStop(
    _env: JNIEnv,
    _cls: JClass,
) {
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
    mut env: JNIEnv,
    _cls: JClass,
    display_mode: JString,
    target_display_id: JString,
    width: jint,
    height: jint,
    fps: jint,
    dpi_percent: jint,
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
    match shared_runtime().block_on(core_set_display(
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
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_monitorOpen(
    mut env: JNIEnv, _cls: JClass, generation: jlong, id: JString,
) -> jlong {
    let id = get_str(&mut env, &id);
    crate::core_client::overview::open(generation as u64, &id, crate::stream_engine::WIRE_ANNEX_B) as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_monitorNext(
    env: JNIEnv, _cls: JClass, token: jlong,
) -> jni::sys::jbyteArray {
    crate::core_client::overview::poll(token as u64)
        .and_then(|frame| env.byte_array_from_slice(&frame.to_wire_bytes()).ok())
        .map(|arr| arr.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_monitorRefresh(
    _env: JNIEnv, _cls: JClass, token: jlong,
) {
    crate::core_client::overview::refresh(token as u64);
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_monitorClose(
    _env: JNIEnv, _cls: JClass, token: jlong,
) {
    crate::core_client::overview::close(token as u64);
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_resizeVirtualDisplay(
    mut env: JNIEnv,
    _cls: JClass,
    session_gen: jlong,
    width: jint,
    height: jint,
) -> jstring {
    let request = crate::core_client::resize_virtual_display(session_gen as u64, width as u32, height as u32);
    match shared_runtime().block_on(request) {
        Ok(()) => json_ok(&mut env, json!({ "ok": true })),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreSwitchDisplay(
    mut env: JNIEnv,
    _cls: JClass,
    session_gen: jlong,
    display_id: JString,
) -> jstring {
    let id = get_str(&mut env, &display_id);
    match shared_runtime().block_on(crate::core_client::core_switch_display(session_gen as u64, &id)) {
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
        Ok(()) => json_ok(&mut env, json!({ "ok": true, "display_id": did, "enabled": en })),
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
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreSetLine(
    mut env: JNIEnv,
    _cls: JClass,
    line: JString,
) -> jboolean {
    let line = get_str(&mut env, &line);
    u8::from(crate::core_client::core_set_line(&line))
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
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreWatchPointer(
    _env: JNIEnv,
    _cls: JClass,
    enabled: jboolean,
) -> jboolean {
    crate::core_client::core_watch_pointer(enabled != 0) as jboolean
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreSetMicrophone(
    mut env: JNIEnv,
    _cls: JClass,
    enabled: jboolean,
) -> jstring {
    match crate::shared_runtime().block_on(crate::core_client::core_set_microphone(enabled != 0)) {
        Ok((active, device_name, message)) => json_ok(
            &mut env,
            json!({
                "ok": true,
                "active": active,
                "device_name": device_name,
                "message": message,
            }),
        ),
        Err(e) => json_err(&mut env, e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_coreSendMicPcm(
    env: JNIEnv,
    _cls: JClass,
    samples: jni::objects::JShortArray,
    sample_rate: jint,
) -> jboolean {
    if sample_rate <= 0 {
        return 0;
    }
    let Ok(len) = env.get_array_length(&samples) else {
        return 0;
    };
    if len <= 0 || len > 1600 {
        return 0;
    }
    let mut buf = vec![0i16; len as usize];
    if env.get_short_array_region(&samples, 0, &mut buf).is_err() {
        return 0;
    }
    crate::core_client::core_send_mic_pcm(sample_rate as u32, &buf) as jboolean
}

/// Mouse x and y, then caret x and y, as fractions of the desktop. The caret is -1 when unknown.
#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_corePointer(
    env: JNIEnv,
    _cls: JClass,
) -> jni::sys::jfloatArray {
    let Some(at) = crate::core_client::core_pointer() else { return std::ptr::null_mut() };
    let Ok(out) = env.new_float_array(4) else { return std::ptr::null_mut() };
    let _ = env.set_float_array_region(&out, 0, &at.floats());
    out.into_raw()
}

/// The mouse of the computer as fractions of the desktop, and a number that rises with every change.
#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_cursor(
    env: JNIEnv,
    _cls: JClass,
) -> jni::sys::jdoubleArray {
    let ((x, y), count) = crate::cursor::place();
    let Ok(out) = env.new_double_array(3) else { return std::ptr::null_mut() };
    let _ = env.set_double_array_region(&out, 0, &[x, y, count as f64]);
    out.into_raw()
}

/// Blocks until the mouse moves again, or for `patience_ms`.
#[no_mangle]
pub extern "system" fn Java_com_fastdesk_mobile_NativeCore_cursorWait(
    _env: JNIEnv,
    _cls: JClass,
    seen: jlong,
    patience_ms: jint,
) -> jlong {
    crate::cursor::wait(seen.max(0) as u64, std::time::Duration::from_millis(patience_ms.max(0) as u64)) as jlong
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
    mut env: JNIEnv,
    _cls: JClass,
    passphrase: JString,
    self_device_id: JString,
    timeout_ms: jlong,
) -> jstring {
    let pass = get_str(&mut env, &passphrase);
    let self_id = get_str(&mut env, &self_device_id);
    match discover_lan_peers(&pass, &self_id, timeout_ms.max(0) as u64) {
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
    let sh_opt = if sh.trim().is_empty() { None } else { Some(sh.as_str()) };
    let ti_opt = if ti.trim().is_empty() { None } else { Some(ti.as_str()) };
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

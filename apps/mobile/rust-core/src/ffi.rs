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
    build_png_clipboard_payload, build_text_clipboard_payload, download_remote_file, fetch_health,
    fetch_preview, get_clipboard, get_display_scale, list_remote_files, push_clipboard,
    send_system_action, set_display_scale, set_privacy_screen, sidecar_input_text,
    sidecar_unlock_desktop, sidecar_wol, terminal_create_session, terminal_delete_session,
    terminal_list_sessions, terminal_poll_output, terminal_resize, terminal_send_input,
    upload_remote_file,
};
use crate::stream_engine::{
    core_audio_generation, poll_core_audio_packet, poll_next_frame, poll_next_frame_for_session,
    register_video_callback, request_idr_frame, send_input_events, start_stream, stop_stream,
    stream_status, FdVideoFrameCallback, StreamStartRequest,
};
use crate::touch::{
    shortcut_to_events, MobileShortcut, MoonlightInputEvent, TouchInputTranslator, TouchMode,
    TouchPhase, TouchPoint,
};
use crate::wol::send_magic_packet;
use crate::{shared_runtime, tunnel_registry};
use serde_json::{json, Value};
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::null_mut;

#[repr(C)]
pub struct FdByteBuffer {
    pub ptr: *mut u8,
    pub len: usize,
    pub error: *mut c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FdTouchPoint {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub phase: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FdInputEvent {
    pub kind: u8,
    pub a: i16,
    pub b: i16,
    pub c: i16,
    pub d: i16,
    pub u8_a: u8,
    pub u8_b: u8,
    pub f_a: f32,
    pub f_b: f32,
    pub f_c: f32,
}

pub struct FdTouchTranslator(pub TouchInputTranslator);

fn c_str_to_string(ptr: *const c_char) -> Result<String, String> {
    if ptr.is_null() {
        return Err("null C string pointer".into());
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .map(|s| s.to_string())
        .map_err(|e| format!("invalid UTF-8 C string: {e}"))
}

fn c_str_opt(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(ptr) }
            .to_str()
            .ok()
            .map(|s| s.to_string())
    }
}

fn to_c_string(s: String) -> *mut c_char {
    let sanitized = s.replace('\0', "");
    CString::new(sanitized)
        .unwrap_or_else(|_| CString::new("{\"ok\":false,\"error\":\"cstring error\"}").unwrap())
        .into_raw()
}

fn json_ok(val: Value) -> *mut c_char {
    to_c_string(val.to_string())
}

fn json_err(err: impl std::fmt::Display) -> *mut c_char {
    to_c_string(json!({ "ok": false, "error": err.to_string() }).to_string())
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_free_bytes(buf: FdByteBuffer) {
    if !buf.ptr.is_null() && buf.len > 0 {
        unsafe {
            let slice_ptr = std::ptr::slice_from_raw_parts_mut(buf.ptr, buf.len);
            let _ = Box::from_raw(slice_ptr);
        }
    }
    fastdesk_mobile_free_string(buf.error);
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_derive_workspace_json(passphrase: *const c_char) -> *mut c_char {
    let Ok(pass) = c_str_to_string(passphrase) else {
        return json_err("invalid passphrase string");
    };
    match WorkspaceKeys::from_passphrase(&pass) {
        Ok(keys) => json_ok(json!({
            "ok": true,
            "namespace_id": keys.namespace_id(),
            "meta_key_hex": hex::encode(keys.meta_key()),
            "auth_key_hex": hex::encode(keys.auth_key()),
        })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_generate_passphrase() -> *mut c_char {
    to_c_string(generate_passphrase())
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_generate_device_identity() -> *mut c_char {
    to_c_string(crate::device_group::new_identity())
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_set_device_identity(raw: *const c_char) -> bool {
    c_str_to_string(raw).ok().is_some_and(|v| crate::device_group::configure_identity(&v))
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_device_group_action(raw: *const c_char) -> *mut c_char {
    let Ok(raw) = c_str_to_string(raw) else { return json_err("invalid device group request"); };
    match crate::device_group::run_json(&raw) {
        Ok(mut result) => { result["ok"] = json!(true); json_ok(result) }
        Err(error) => json_err(error),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_parse_qr_uri(uri: *const c_char) -> *mut c_char {
    let Ok(raw) = c_str_to_string(uri) else {
        return json_err("invalid uri string");
    };
    match parse_qr_uri(&raw) {
        Ok(p) => json_ok(json!({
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
        })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_parse_relay_uri(uri: *const c_char) -> *mut c_char {
    let Ok(raw) = c_str_to_string(uri) else {
        return json_err("invalid uri string");
    };
    match parse_relay_uri(&raw) {
        Ok(p) => json_ok(json!({
            "ok": true,
            "v": p.v,
            "relay_url": p.relay_url,
            "rendezvous_url": p.rendezvous_url,
            "access_token": p.access_token,
            "region_label": p.region_label,
        })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_build_qr_uri(payload_json: *const c_char) -> *mut c_char {
    let Ok(raw) = c_str_to_string(payload_json) else {
        return json_err("invalid payload_json");
    };
    let payload: QrPairingPayload = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => return json_err(format!("parse QrPairingPayload: {e}")),
    };
    match build_qr_uri(&payload) {
        Ok(uri) => json_ok(json!({ "ok": true, "uri": uri })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_encrypt_announcement(
    passphrase: *const c_char,
    announcement_json: *const c_char,
) -> *mut c_char {
    let Ok(pass) = c_str_to_string(passphrase) else {
        return json_err("invalid passphrase");
    };
    let Ok(ann_raw) = c_str_to_string(announcement_json) else {
        return json_err("invalid announcement_json");
    };
    let keys = match WorkspaceKeys::from_passphrase(&pass) {
        Ok(k) => k,
        Err(e) => return json_err(e),
    };
    let ann: DeviceAnnouncement = match serde_json::from_str(&ann_raw) {
        Ok(v) => v,
        Err(e) => return json_err(format!("parse DeviceAnnouncement: {e}")),
    };
    match keys.encrypt_announcement(&ann) {
        Ok(ciphertext_b64) => json_ok(json!({ "ok": true, "ciphertext_b64": ciphertext_b64 })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_decrypt_announcement(
    passphrase: *const c_char,
    ciphertext_b64: *const c_char,
) -> *mut c_char {
    let Ok(pass) = c_str_to_string(passphrase) else {
        return json_err("invalid passphrase");
    };
    let Ok(ct) = c_str_to_string(ciphertext_b64) else {
        return json_err("invalid ciphertext_b64");
    };
    let keys = match WorkspaceKeys::from_passphrase(&pass) {
        Ok(k) => k,
        Err(e) => return json_err(e),
    };
    match keys.decrypt_announcement(&ct) {
        Ok(ann) => json_ok(json!({ "ok": true, "announcement": ann })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_rendezvous_announce(
    rendezvous_url: *const c_char,
    invite_code: *const c_char,
    passphrase: *const c_char,
    announcement_json: *const c_char,
    ttl_secs: u64,
) -> *mut c_char {
    let Ok(rv_url) = c_str_to_string(rendezvous_url) else {
        return json_err("invalid rendezvous_url");
    };
    let eff_rv = crate::resolve_default_rendezvous_url(&rv_url);
    let invite = c_str_opt(invite_code).unwrap_or_default();
    let Ok(pass) = c_str_to_string(passphrase) else {
        return json_err("invalid passphrase");
    };
    let Ok(ann_raw) = c_str_to_string(announcement_json) else {
        return json_err("invalid announcement_json");
    };
    let keys = match WorkspaceKeys::from_passphrase(&pass) {
        Ok(k) => k,
        Err(e) => return json_err(e),
    };
    let ann: DeviceAnnouncement = match serde_json::from_str(&ann_raw) {
        Ok(v) => v,
        Err(e) => return json_err(format!("parse announcement_json: {e}")),
    };
    let ttl = if ttl_secs == 0 { None } else { Some(ttl_secs) };
    match shared_runtime().block_on(announce_self(eff_rv, &invite, &keys, &ann, ttl)) {
        Ok(()) => json_ok(json!({ "ok": true })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_rendezvous_peers(
    rendezvous_url: *const c_char,
    invite_code: *const c_char,
    passphrase: *const c_char,
    self_device_id: *const c_char,
) -> *mut c_char {
    let Ok(rv_url) = c_str_to_string(rendezvous_url) else {
        return json_err("invalid rendezvous_url");
    };
    let eff_rv = crate::resolve_default_rendezvous_url(&rv_url);
    let invite = c_str_opt(invite_code).unwrap_or_default();
    let Ok(pass) = c_str_to_string(passphrase) else {
        return json_err("invalid passphrase");
    };
    let self_id = c_str_opt(self_device_id);
    let keys = match WorkspaceKeys::from_passphrase(&pass) {
        Ok(k) => k,
        Err(e) => return json_err(e),
    };
    match shared_runtime().block_on(fetch_peers(eff_rv, &invite, &keys, self_id.as_deref())) {
        Ok(peers) => json_ok(json!({ "ok": true, "peers": peers })),
        Err(e) => json_err(e),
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

fn decode_secret_key_hex(raw: Option<&str>) -> Option<[u8; 32]> {
    let s = raw?.trim();
    let bytes = hex::decode(s).ok()?;
    let arr: [u8; 32] = bytes.try_into().ok()?;
    Some(arr)
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_connect_peer(
    passphrase: *const c_char,
    peer_json: *const c_char,
) -> *mut c_char {
    let Ok(pass) = c_str_to_string(passphrase) else {
        return json_err("invalid passphrase");
    };
    let Ok(peer_raw) = c_str_to_string(peer_json) else {
        return json_err("invalid peer_json");
    };
    let keys = match WorkspaceKeys::from_passphrase(&pass) {
        Ok(k) => k,
        Err(e) => return json_err(e),
    };
    let env: ConnectPeerEnvelope = match serde_json::from_str(&peer_raw) {
        Ok(p) => p,
        Err(e) => return json_err(format!("parse peer_json: {e}")),
    };
    let sk = decode_secret_key_hex(env.secret_key_hex.as_deref());
    let default_relay_fallback = crate::resolve_default_relay_fallback(
        env.workspace_relay_url.as_deref(),
        &env.peer.relay_url,
        &env.peer.direct_addrs,
    );
    match shared_runtime().block_on(tunnel_registry().connect_peer_with_options(
        &keys,
        &env.peer,
        env.invite_code.as_deref(),
        sk,
        default_relay_fallback,
    )) {
        Ok(res) => match serde_json::to_value(&res) {
            Ok(mut val) => {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("ok".into(), Value::Bool(true));
                }
                json_ok(val)
            }
            Err(e) => json_err(e),
        },
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_health(
    base_url: *const c_char,
    trust_token: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    match shared_runtime().block_on(fetch_health(&base, &tok)) {
        Ok(v) => json_ok(json!(v)),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_tunnel_status(session_id: u64) -> *mut c_char {
    match tunnel_registry().status(session_id) {
        Some(status) => json_ok(json!({ "ok": true, "status": status })),
        None => json_err("tunnel session not found"),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_disconnect_peer(session_id: u64) -> bool {
    shared_runtime().block_on(tunnel_registry().disconnect(session_id))
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_preview(
    base_url: *const c_char,
    trust_token: *const c_char,
    refresh: bool,
    max_width: u32,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let w = if max_width == 0 { 640 } else { max_width };
    match shared_runtime().block_on(fetch_preview(&base, &tok, refresh, w)) {
        Ok(v) => json_ok(json!(v)),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_get_clipboard(
    base_url: *const c_char,
    trust_token: *const c_char,
    since_sha: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let since = c_str_opt(since_sha);
    match shared_runtime().block_on(get_clipboard(&base, &tok, since.as_deref())) {
        Ok(res) => json_ok(json!({ "ok": true, "changed": res.changed, "payload": res.payload })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_stream_push_clipboard_text(
    session_gen: u64,
    base_url: *const c_char,
    trust_token: *const c_char,
    text: *const c_char,
) -> *mut c_char {
    let Ok(txt) = c_str_to_string(text) else {
        return json_err("invalid text");
    };
    let base = c_str_opt(base_url).unwrap_or_default();
    let token = c_str_opt(trust_token).unwrap_or_default();
    match shared_runtime().block_on(crate::sidecar::push_stream_clipboard_text(
        session_gen,
        &base,
        &token,
        &txt,
    )) {
        Ok(transport) => json_ok(json!({ "ok": true, "transport": transport })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_stream_take_clipboard(session_gen: u64) -> *mut c_char {
    let copied = crate::host_clipboard::take(session_gen);
    json_ok(json!({ "ok": true, "changed": copied.is_some(), "payload": copied }))
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_push_clipboard_text(
    base_url: *const c_char,
    trust_token: *const c_char,
    text: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let Ok(txt) = c_str_to_string(text) else {
        return json_err("invalid text");
    };
    let payload = build_text_clipboard_payload(&txt);
    match shared_runtime().block_on(push_clipboard(&base, &tok, &payload)) {
        Ok(sha) => json_ok(json!({ "ok": true, "sha256": sha })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_push_clipboard_png(
    base_url: *const c_char,
    trust_token: *const c_char,
    png_ptr: *const u8,
    png_len: usize,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    if png_ptr.is_null() || png_len == 0 {
        return json_err("empty PNG payload");
    }
    let slice = unsafe { std::slice::from_raw_parts(png_ptr, png_len) };
    let payload = build_png_clipboard_payload(slice);
    match shared_runtime().block_on(push_clipboard(&base, &tok, &payload)) {
        Ok(sha) => json_ok(json!({ "ok": true, "sha256": sha })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_list_files(
    base_url: *const c_char,
    trust_token: *const c_char,
    path: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let p = c_str_opt(path);
    match shared_runtime().block_on(list_remote_files(&base, &tok, p.as_deref())) {
        Ok(listing) => json_ok(json!(listing)),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_upload_file(
    base_url: *const c_char,
    trust_token: *const c_char,
    remote_dir: *const c_char,
    filename: *const c_char,
    data_ptr: *const u8,
    data_len: usize,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let dir = c_str_opt(remote_dir).unwrap_or_else(|| "::desktop".into());
    let Ok(name) = c_str_to_string(filename) else {
        return json_err("invalid filename");
    };
    let bytes = if data_ptr.is_null() || data_len == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(data_ptr, data_len) }.to_vec()
    };
    match shared_runtime().block_on(upload_remote_file(&base, &tok, &dir, &name, bytes)) {
        Ok(res) => json_ok(json!(res)),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_download_file(
    base_url: *const c_char,
    trust_token: *const c_char,
    remote_path: *const c_char,
) -> FdByteBuffer {
    let Ok(base) = c_str_to_string(base_url) else {
        return FdByteBuffer {
            ptr: null_mut(),
            len: 0,
            error: to_c_string("invalid base_url".into()),
        };
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let Ok(rpath) = c_str_to_string(remote_path) else {
        return FdByteBuffer {
            ptr: null_mut(),
            len: 0,
            error: to_c_string("invalid remote_path".into()),
        };
    };
    match shared_runtime().block_on(download_remote_file(&base, &tok, &rpath)) {
        Ok(data) => {
            let len = data.len();
            let ptr = if len == 0 {
                null_mut()
            } else {
                let boxed: Box<[u8]> = data.into_boxed_slice();
                Box::into_raw(boxed) as *mut u8
            };
            FdByteBuffer {
                ptr,
                len,
                error: null_mut(),
            }
        }
        Err(e) => FdByteBuffer {
            ptr: null_mut(),
            len: 0,
            error: to_c_string(e),
        },
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_system_action(
    base_url: *const c_char,
    trust_token: *const c_char,
    action: *const c_char,
    enabled_tri: i32,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let Ok(act) = c_str_to_string(action) else {
        return json_err("invalid action");
    };
    let enabled = match enabled_tri {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    match shared_runtime().block_on(send_system_action(&base, &tok, &act, enabled)) {
        Ok(()) => json_ok(json!({ "ok": true, "action": act })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_set_privacy(
    base_url: *const c_char,
    trust_token: *const c_char,
    enabled: bool,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    match shared_runtime().block_on(set_privacy_screen(&base, &tok, enabled)) {
        Ok(()) => json_ok(json!({ "ok": true, "enabled": enabled })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_get_display_scale(
    base_url: *const c_char,
    trust_token: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    match shared_runtime().block_on(get_display_scale(&base, &tok)) {
        Ok(res) => json_ok(json!(res)),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_set_display_scale(
    base_url: *const c_char,
    trust_token: *const c_char,
    percent: u32,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    match shared_runtime().block_on(set_display_scale(&base, &tok, percent)) {
        Ok(res) => json_ok(json!(res)),
        Err(e) => json_err(e),
    }
}

/* =========================================================================
 * Touch / Trackpad / Gesture Translator C ABI
 * ========================================================================= */

fn to_c_event(ev: MoonlightInputEvent) -> FdInputEvent {
    match ev {
        MoonlightInputEvent::MouseMoveRel { dx, dy } => FdInputEvent {
            kind: 0,
            a: dx,
            b: dy,
            c: 0,
            d: 0,
            u8_a: 0,
            u8_b: 0,
            f_a: 0.0,
            f_b: 0.0,
            f_c: 0.0,
        },
        MoonlightInputEvent::MouseMoveAbs { x, y, ref_w, ref_h } => FdInputEvent {
            kind: 1,
            a: x,
            b: y,
            c: ref_w,
            d: ref_h,
            u8_a: 0,
            u8_b: 0,
            f_a: 0.0,
            f_b: 0.0,
            f_c: 0.0,
        },
        MoonlightInputEvent::MouseButton { action, button } => FdInputEvent {
            kind: 2,
            a: 0,
            b: 0,
            c: 0,
            d: 0,
            u8_a: action,
            u8_b: button,
            f_a: 0.0,
            f_b: 0.0,
            f_c: 0.0,
        },
        MoonlightInputEvent::HighResScroll { delta_v, delta_h } => FdInputEvent {
            kind: 3,
            a: delta_v,
            b: delta_h,
            c: 0,
            d: 0,
            u8_a: 0,
            u8_b: 0,
            f_a: 0.0,
            f_b: 0.0,
            f_c: 0.0,
        },
        MoonlightInputEvent::Keyboard {
            vk,
            down,
            modifiers,
        } => FdInputEvent {
            kind: 4,
            a: vk,
            b: 0,
            c: 0,
            d: 0,
            u8_a: if down { 1 } else { 0 },
            u8_b: modifiers,
            f_a: 0.0,
            f_b: 0.0,
            f_c: 0.0,
        },
        MoonlightInputEvent::ViewportChanged { zoom, pan_x, pan_y } => FdInputEvent {
            kind: 5,
            a: 0,
            b: 0,
            c: 0,
            d: 0,
            u8_a: 0,
            u8_b: 0,
            f_a: zoom,
            f_b: pan_x,
            f_c: pan_y,
        },
    }
}

fn write_c_events(events: Vec<MoonlightInputEvent>, out_ptr: *mut FdInputEvent, cap: usize) -> usize {
    if out_ptr.is_null() || cap == 0 {
        return 0;
    }
    let count = events.len().min(cap);
    let out_slice = unsafe { std::slice::from_raw_parts_mut(out_ptr, count) };
    for (i, ev) in events.into_iter().take(count).enumerate() {
        out_slice[i] = to_c_event(ev);
    }
    count
}

fn touch_mode_from_u8(m: u8) -> TouchMode {
    TouchMode::from_code(i32::from(m))
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_create(
    mode: u8,
    view_w: f32,
    view_h: f32,
    stream_w: u16,
    stream_h: u16,
) -> *mut FdTouchTranslator {
    let t = TouchInputTranslator::new(touch_mode_from_u8(mode), view_w, view_h, stream_w, stream_h);
    Box::into_raw(Box::new(FdTouchTranslator(t)))
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_destroy(ptr: *mut FdTouchTranslator) {
    if !ptr.is_null() {
        unsafe {
            let _ = Box::from_raw(ptr);
        }
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_set_mode(ptr: *mut FdTouchTranslator, mode: u8) {
    if let Some(t) = unsafe { ptr.as_mut() } {
        let _ = t.0.set_mode_releasing(touch_mode_from_u8(mode));
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_set_mode_releasing(
    ptr: *mut FdTouchTranslator,
    mode: u8,
    out_events_ptr: *mut FdInputEvent,
    out_capacity: usize,
) -> usize {
    let Some(t) = (unsafe { ptr.as_mut() }) else {
        return 0;
    };
    let events = t.0.set_mode_releasing(touch_mode_from_u8(mode));
    write_c_events(events, out_events_ptr, out_capacity)
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_set_viewport(
    ptr: *mut FdTouchTranslator,
    view_w: f32,
    view_h: f32,
    stream_w: u16,
    stream_h: u16,
) {
    if let Some(t) = unsafe { ptr.as_mut() } {
        t.0.set_viewport(view_w, view_h, stream_w, stream_h);
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_process(
    ptr: *mut FdTouchTranslator,
    points_ptr: *const FdTouchPoint,
    points_len: usize,
    now_ms: u64,
    out_events_ptr: *mut FdInputEvent,
    out_capacity: usize,
) -> usize {
    let Some(t) = (unsafe { ptr.as_mut() }) else {
        return 0;
    };
    let raw_pts = if points_ptr.is_null() || points_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(points_ptr, points_len) }
    };
    let pts: Vec<TouchPoint> = raw_pts
        .iter()
        .map(|p| TouchPoint {
            id: p.id,
            x: p.x,
            y: p.y,
            phase: match p.phase {
                0 => TouchPhase::Began,
                1 => TouchPhase::Moved,
                2 => TouchPhase::Ended,
                _ => TouchPhase::Cancelled,
            },
        })
        .collect();
    let events = t.0.process_touches(&pts, now_ms);
    write_c_events(events, out_events_ptr, out_capacity)
}

/// Call before a finger begins on the left key (1), the right key (2) or the scroll strip (3).
#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_land(ptr: *mut FdTouchTranslator, id: u32, place: u8) {
    if let (Some(t), Some(place)) = (unsafe { ptr.as_mut() }, crate::touch::Place::from_code(place)) {
        t.0.land(id, place);
    }
}

/// See `TouchInputTranslator::state_code`.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_state(ptr: *const FdTouchTranslator) -> u32 {
    unsafe { ptr.as_ref() }.map_or(0, |t| t.0.state_code())
}

/// Swipes with three fingers do what the trackpad of that computer does.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_set_remote_mac(ptr: *mut FdTouchTranslator, mac: bool) {
    if let Some(t) = unsafe { ptr.as_mut() } {
        t.0.remote_mac = mac;
    }
}

/// Continues a one-finger slide on the picture after the finger lifts.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_slide_picture(
    ptr: *mut FdTouchTranslator,
    dx: f32,
    dy: f32,
    out_events_ptr: *mut FdInputEvent,
    out_capacity: usize,
) -> usize {
    let Some(t) = (unsafe { ptr.as_mut() }) else {
        return 0;
    };
    write_c_events(t.0.slide_picture(dx, dy), out_events_ptr, out_capacity)
}

/// Moves an enlarged picture along with the mouse. Unlike fingers this may go past its border.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_follow(ptr: *mut FdTouchTranslator, pan_x: f32, pan_y: f32) -> FdInputEvent {
    to_c_event(match unsafe { ptr.as_mut() } {
        Some(t) => t.0.follow(pan_x, pan_y),
        None => MoonlightInputEvent::ViewportChanged { zoom: 1.0, pan_x: 0.0, pan_y: 0.0 },
    })
}

/// Continues after two fingers let go of an enlarged picture. False when it is at its border.
///
/// # Safety
/// `out` must have room for one event.
#[no_mangle]
pub unsafe extern "C" fn fastdesk_mobile_touch_coast_picture(
    ptr: *mut FdTouchTranslator,
    dx: f32,
    dy: f32,
    out: *mut FdInputEvent,
) -> bool {
    let (Some(t), Some(out)) = (ptr.as_mut(), out.as_mut()) else { return false };
    let Some(event) = t.0.coast_picture(dx, dy) else { return false };
    *out = to_c_event(event);
    true
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_set_input_size(
    ptr: *mut FdTouchTranslator,
    width: f32,
    height: f32,
) {
    if let Some(t) = unsafe { ptr.as_mut() } {
        t.0.input_width = width;
        t.0.input_height = height;
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_configure_ios(
    ptr: *mut FdTouchTranslator,
    hold_ms: u64,
    slop: f32,
    edge: f32,
    wheel_per_point: f32,
    display_scale: f32,
    input_height: f32,
) {
    if let Some(t) = unsafe { ptr.as_mut() } {
        // UIKit's double-tap window/tolerance are wider than a single tap slop so rapid second taps
        // don't drop back to 1pt trackpad slop after slight finger drift.
        let double_tap_ms = hold_ms.min(350);
        let double_tap_slop = (slop * 4.8).max(48.0);
        t.0.set_gesture_metrics(hold_ms, slop, edge, double_tap_ms, double_tap_slop, wheel_per_point);
        t.0.set_display_scale(display_scale);
        t.0.input_height = input_height;
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_set_pointer_speed(ptr: *mut FdTouchTranslator, speed: f32) {
    if let Some(t) = unsafe { ptr.as_mut() } {
        t.0.trackpad_sensitivity = speed.clamp(0.25, 4.0);
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_pending_release(ptr: *const FdTouchTranslator) -> bool {
    unsafe { ptr.as_ref() }.is_some_and(|t| t.0.needs_release_tick())
}

/// Where the finger about to lift at `(x, y)` would tap: `out` receives u, v and the reach of a
/// small target, as fractions of the desktop. False when no new tap will follow.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_tap_ahead(ptr: *const FdTouchTranslator, x: f32, y: f32, out: *mut f32) -> bool {
    let (Some(t), false) = (unsafe { ptr.as_ref() }, out.is_null()) else {
        return false;
    };
    let Some((u, v, reach)) = t.0.tap_ahead(x, y) else {
        return false;
    };
    unsafe { std::slice::from_raw_parts_mut(out, 3) }.copy_from_slice(&[u, v, reach]);
    true
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_aim_tap(ptr: *mut FdTouchTranslator, u: f32, v: f32) {
    if let Some(t) = unsafe { ptr.as_mut() } {
        t.0.aim_tap(u, v);
    }
}

/// Finds a small target within `reach` pixels of `(x, y)` in a brightness patch and stores its
/// position in `x` and `y`. False to leave the tap where it is.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_tap_attract(
    luma: *const u8,
    width: usize,
    height: usize,
    reach: f32,
    x: *mut usize,
    y: *mut usize,
) -> bool {
    let (Some(size), Some(x), Some(y)) = (width.checked_mul(height), unsafe { x.as_mut() }, unsafe { y.as_mut() }) else {
        return false;
    };
    if luma.is_null() {
        return false;
    }
    let luma = unsafe { std::slice::from_raw_parts(luma, size) };
    let Some(to) = crate::touch::magnet::attract(&crate::touch::magnet::Patch { luma, width, height }, *x, *y, reach) else {
        return false;
    };
    (*x, *y) = to;
    true
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_tick_long_press(
    ptr: *mut FdTouchTranslator,
    now_ms: u64,
    out_events_ptr: *mut FdInputEvent,
    out_capacity: usize,
) -> usize {
    let Some(t) = (unsafe { ptr.as_mut() }) else {
        return 0;
    };
    let events = t.0.tick_long_press(now_ms);
    write_c_events(events, out_events_ptr, out_capacity)
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_apply_pinch_pan(
    ptr: *mut FdTouchTranslator,
    scale_delta: f32,
    pan_dx: f32,
    pan_dy: f32,
) -> FdInputEvent {
    if let Some(t) = unsafe { ptr.as_mut() } {
        to_c_event(t.0.apply_pinch_pan(scale_delta, pan_dx, pan_dy))
    } else {
        to_c_event(MoonlightInputEvent::ViewportChanged {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        })
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_touch_reset_zoom(ptr: *mut FdTouchTranslator) -> FdInputEvent {
    if let Some(t) = unsafe { ptr.as_mut() } {
        to_c_event(t.0.reset_zoom())
    } else {
        to_c_event(MoonlightInputEvent::ViewportChanged {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        })
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_shortcut_events(
    shortcut_name: *const c_char,
    out_events_ptr: *mut FdInputEvent,
    out_capacity: usize,
) -> usize {
    let Ok(name) = c_str_to_string(shortcut_name) else {
        return 0;
    };
    let shortcut = match name.trim().to_ascii_lowercase().as_str() {
        "ctrl" => MobileShortcut::Ctrl,
        "alt" => MobileShortcut::Alt,
        "win" => MobileShortcut::Win,
        "esc" => MobileShortcut::Esc,
        "tab" => MobileShortcut::Tab,
        "del" => MobileShortcut::Del,
        "copy" => MobileShortcut::Copy,
        "paste" => MobileShortcut::Paste,
        "taskmgr" => MobileShortcut::TaskMgr,
        "ctrl_alt_del" => MobileShortcut::CtrlAltDel,
        "win_d" => MobileShortcut::WinD,
        "win_l" => MobileShortcut::WinL,
        _ => return 0,
    };
    write_c_events(shortcut_to_events(shortcut), out_events_ptr, out_capacity)
}

/* =========================================================================
 * Live Moonlight Video Streaming & Real-Time ENet Input C ABI
 * ========================================================================= */

fn from_c_event(ev: FdInputEvent) -> Option<MoonlightInputEvent> {
    match ev.kind {
        0 => Some(MoonlightInputEvent::MouseMoveRel { dx: ev.a, dy: ev.b }),
        1 => Some(MoonlightInputEvent::MouseMoveAbs {
            x: ev.a,
            y: ev.b,
            ref_w: ev.c,
            ref_h: ev.d,
        }),
        2 => Some(MoonlightInputEvent::MouseButton {
            action: ev.u8_a,
            button: ev.u8_b,
        }),
        3 => Some(MoonlightInputEvent::HighResScroll {
            delta_v: ev.a,
            delta_h: ev.b,
        }),
        4 => Some(MoonlightInputEvent::Keyboard {
            vk: ev.a,
            down: ev.u8_a != 0,
            modifiers: ev.u8_b,
        }),
        5 => Some(MoonlightInputEvent::ViewportChanged {
            zoom: ev.f_a,
            pan_x: ev.f_b,
            pan_y: ev.f_c,
        }),
        _ => None,
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_stream_set_video_callback(
    cb: Option<FdVideoFrameCallback>,
    user_data: *mut c_void,
) {
    register_video_callback(cb, user_data);
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_stream_start(request_json: *const c_char) -> *mut c_char {
    let Ok(raw) = c_str_to_string(request_json) else {
        return json_err("invalid request_json");
    };
    let req: StreamStartRequest = match serde_json::from_str(&raw) {
        Ok(r) => r,
        Err(e) => return json_err(format!("parse StreamStartRequest: {e}")),
    };
    let session_gen = start_stream(req);
    json_ok(json!({ "ok": true, "session_gen": session_gen }))
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_stream_stop() {
    stop_stream();
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_stream_request_idr() {
    request_idr_frame();
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_stream_status() -> *mut c_char {
    let snap = stream_status();
    match serde_json::to_value(&snap) {
        Ok(mut val) => {
            if let Some(obj) = val.as_object_mut() {
                obj.insert("ok".into(), Value::Bool(true));
            }
            json_ok(val)
        }
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_stream_send_input(
    events_ptr: *const FdInputEvent,
    events_len: usize,
) -> usize {
    if events_ptr.is_null() || events_len == 0 {
        return 0;
    }
    let slice = unsafe { std::slice::from_raw_parts(events_ptr, events_len) };
    let events: Vec<MoonlightInputEvent> = slice.iter().copied().filter_map(from_c_event).collect();
    send_input_events(&events)
}

fn frame_to_byte_buffer(frame: Option<crate::stream_engine::EncodedVideoFrame>) -> FdByteBuffer {
    match frame {
        Some(frame) => {
            let data = frame.to_wire_bytes();
            let len = data.len();
            let boxed: Box<[u8]> = data.into_boxed_slice();
            let ptr = Box::into_raw(boxed) as *mut u8;
            FdByteBuffer {
                ptr,
                len,
                error: null_mut(),
            }
        }
        None => FdByteBuffer {
            ptr: null_mut(),
            len: 0,
            error: null_mut(),
        },
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_stream_poll_frame(timeout_ms: u64) -> FdByteBuffer {
    frame_to_byte_buffer(poll_next_frame(timeout_ms))
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_stream_poll_frame_for_session(
    session_gen: u64,
    timeout_ms: u64,
) -> FdByteBuffer {
    frame_to_byte_buffer(poll_next_frame_for_session(session_gen, timeout_ms))
}

/* =========================================================================
 * v0.3.0: Native FastDesk Core (`fastdesk-core/1`) Streaming & Live Controls
 * ========================================================================= */

#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_audio_generation() -> u64 {
    core_audio_generation()
}

/// # Safety
/// `dst` must point to `capacity` writable bytes owned by the caller for this call.
#[no_mangle]
pub unsafe extern "C" fn fastdesk_mobile_core_audio_poll(
    generation: u64,
    timeout_ms: u64,
    dst: *mut u8,
    capacity: usize,
) -> usize {
    if generation == 0 || dst.is_null() || capacity == 0 {
        return 0;
    }
    let timeout = std::time::Duration::from_millis(timeout_ms.min(100));
    let Some(packet) = poll_core_audio_packet(generation, timeout) else {
        return 0;
    };
    if packet.sample_rate != 48_000 || packet.opus_payload.len() > capacity {
        return 0;
    }
    let payload = packet.opus_payload;
    unsafe { std::ptr::copy_nonoverlapping(payload.as_ptr(), dst, payload.len()) };
    payload.len()
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_start_stream(request_json: *const c_char) -> *mut c_char {
    let Ok(raw) = c_str_to_string(request_json) else {
        return json_err("invalid request_json");
    };
    let req: CoreStreamStartRequest = match serde_json::from_str(&raw) {
        Ok(r) => r,
        Err(e) => return json_err(format!("parse CoreStreamStartRequest: {e}")),
    };
    let session_gen = start_core_stream(req);
    json_ok(json!({ "ok": true, "session_gen": session_gen }))
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_connect(request_json: *const c_char) -> *mut c_char {
    let Ok(raw) = c_str_to_string(request_json) else {
        return json_err("invalid request_json");
    };
    let req: CoreStreamStartRequest = match serde_json::from_str(&raw) {
        Ok(r) => r,
        Err(e) => return json_err(format!("parse CoreStreamStartRequest: {e}")),
    };
    match shared_runtime().block_on(connect_core(req)) {
        Ok(res) => json_ok(json!(res)),
        Err(err) => json_ok(json!({
            "ok": false,
            "fallback_recommended": err.fallback_recommended,
            "error": err.message,
        })),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_set_display(
    display_mode: *const c_char,
    target_display_id: *const c_char,
    width: u32,
    height: u32,
    fps: u32,
    dpi_percent: i32,
) -> *mut c_char {
    let mode = c_str_opt(display_mode).unwrap_or_default();
    let target = c_str_opt(target_display_id);
    let dpi = if dpi_percent > 0 {
        Some(dpi_percent as u32)
    } else {
        None
    };
    match shared_runtime().block_on(core_set_display(
        &mode,
        target.as_deref(),
        width,
        height,
        fps,
        dpi,
    )) {
        Ok(()) => json_ok(json!({ "ok": true })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_monitor_open(generation: u64, id: *const c_char) -> u64 {
    let Ok(id) = c_str_to_string(id) else { return 0 };
    crate::core_client::overview::open(generation, &id, crate::stream_engine::WIRE_HVCC_AVCC)
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_monitor_next(token: u64) -> FdByteBuffer {
    frame_to_byte_buffer(crate::core_client::overview::poll(token))
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_monitor_refresh(token: u64) {
    crate::core_client::overview::refresh(token)
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_monitor_close(token: u64) {
    crate::core_client::overview::close(token)
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_resize_virtual_display(
    session_gen: u64,
    width: u32,
    height: u32,
) -> *mut c_char {
    match shared_runtime().block_on(crate::core_client::resize_virtual_display(session_gen, width, height)) {
        Ok(()) => json_ok(json!({ "ok": true })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_switch_display(
    session_gen: u64,
    display_id: *const c_char,
) -> *mut c_char {
    let Ok(id) = c_str_to_string(display_id) else {
        return json_err("invalid display_id");
    };
    match shared_runtime().block_on(crate::core_client::core_switch_display(session_gen, &id)) {
        Ok(()) => json_ok(json!({ "ok": true })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_set_display_enabled(
    display_id: *const c_char,
    enabled: bool,
) -> *mut c_char {
    let Ok(did) = c_str_to_string(display_id) else {
        return json_err("invalid display_id");
    };
    match shared_runtime().block_on(core_set_display_enabled(&did, enabled)) {
        Ok(()) => json_ok(json!({ "ok": true, "display_id": did, "enabled": enabled })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_set_privacy(enabled: bool) -> *mut c_char {
    match shared_runtime().block_on(core_set_privacy(enabled)) {
        Ok(()) => json_ok(json!({ "ok": true, "enabled": enabled })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_set_bitrate(bitrate_kbps: u32) -> *mut c_char {
    match shared_runtime().block_on(core_set_bitrate(bitrate_kbps)) {
        Ok(()) => json_ok(json!({ "ok": true, "bitrate_kbps": bitrate_kbps })),
        Err(e) => json_err(e),
    }
}

/// "auto", "direct", "tailscale", "relay" or "relay:<url>". False without a running session.
/// The stream status tells how the switch went.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_set_line(line: *const c_char) -> bool {
    c_str_to_string(line).is_ok_and(|line| crate::core_client::core_set_line(&line))
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_force_idr() -> *mut c_char {
    match shared_runtime().block_on(core_force_idr()) {
        Ok(()) => json_ok(json!({ "ok": true })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_get_displays() -> *mut c_char {
    let snap = core_get_displays();
    json_ok(json!(snap))
}

/// While enabled, the host reports where the pointer and the caret are. False when it cannot.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_watch_pointer(enabled: bool) -> bool {
    crate::core_client::core_watch_pointer(enabled)
}

/// Ask the host to take over or release its virtual microphone input device.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_set_microphone(enabled: bool) -> *mut c_char {
    match crate::shared_runtime().block_on(crate::core_client::core_set_microphone(enabled)) {
        Ok((active, device_name, message)) => json_ok(json!({
            "ok": true,
            "active": active,
            "device_name": device_name,
            "message": message,
        })),
        Err(e) => json_err(e),
    }
}

/// Send one chunk of mono 16-bit PCM microphone audio to the connected host.
///
/// # Safety
/// `pcm` must point to at least `sample_count` readable `i16` samples.
#[no_mangle]
pub unsafe extern "C" fn fastdesk_mobile_core_send_mic_pcm(
    pcm: *const i16,
    sample_count: usize,
    sample_rate: u32,
) -> bool {
    if pcm.is_null() || sample_count == 0 || sample_count > 1600 {
        return false;
    }
    let slice = std::slice::from_raw_parts(pcm, sample_count);
    crate::core_client::core_send_mic_pcm(sample_rate, slice)
}

/// Mouse x and y, then caret x and y, as fractions of the desktop. The caret is -1 when unknown.
///
/// # Safety
/// `out` must have room for four floats.
#[no_mangle]
pub unsafe extern "C" fn fastdesk_mobile_core_pointer(out: *mut f32) -> bool {
    let Some(at) = crate::core_client::core_pointer() else { return false };
    if out.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(at.floats().as_ptr(), out, 4);
    true
}

/// The mouse of the computer as fractions of the desktop. Returns a number that rises with every change.
///
/// # Safety
/// `out` must point to two numbers.
#[no_mangle]
pub unsafe extern "C" fn fastdesk_mobile_cursor(out: *mut f64) -> u64 {
    let (at, count) = crate::cursor::place();
    if !out.is_null() {
        out.write(at.0);
        out.add(1).write(at.1);
    }
    count
}

/// Blocks until the mouse moves again, or for `patience_ms`.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_cursor_wait(seen: u64, patience_ms: u32) -> u64 {
    crate::cursor::wait(seen, std::time::Duration::from_millis(patience_ms.into()))
}

/// Waits for the answer of the host.
#[no_mangle]
pub extern "C" fn fastdesk_mobile_core_unlock_desktop(password: *const c_char) -> *mut c_char {
    let Ok(pw) = c_str_to_string(password) else {
        return json_err("invalid password");
    };
    match shared_runtime().block_on(core_unlock_desktop(&pw)) {
        Ok(()) => json_ok(json!({ "ok": true })),
        Err(e) => json_err(e),
    }
}

/* =========================================================================
 * v0.3.0: Encrypted LAN mDNS Discovery & Wake-on-LAN
 * ========================================================================= */

#[no_mangle]
pub extern "C" fn fastdesk_mobile_discover_lan_peers(
    passphrase: *const c_char,
    self_device_id: *const c_char,
    timeout_ms: u64,
) -> *mut c_char {
    let Ok(pass) = c_str_to_string(passphrase) else {
        return json_err("invalid passphrase");
    };
    let self_id = c_str_opt(self_device_id).unwrap_or_default();
    match discover_lan_peers(&pass, &self_id, timeout_ms) {
        Ok(peers) => json_ok(json!({ "ok": true, "peers": peers })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_send_wol(
    mac_addr: *const c_char,
    broadcast_addr: *const c_char,
) -> *mut c_char {
    let Ok(mac) = c_str_to_string(mac_addr) else {
        return json_err("invalid mac_addr");
    };
    let bcast = c_str_opt(broadcast_addr);
    match send_magic_packet(&mac, bcast.as_deref()) {
        Ok(bytes_sent) => json_ok(json!({ "ok": true, "bytes_sent": bytes_sent })),
        Err(e) => json_err(e),
    }
}

/* =========================================================================
 * v0.3.0: Sidecar Shared Terminal, Unicode Input, Win11 Unlock & Remote WoL
 * ========================================================================= */

#[no_mangle]
pub extern "C" fn fastdesk_mobile_terminal_list_sessions(
    base_url: *const c_char,
    trust_token: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    match shared_runtime().block_on(terminal_list_sessions(&base, &tok)) {
        Ok(res) => json_ok(json!(res)),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_terminal_create_session(
    base_url: *const c_char,
    trust_token: *const c_char,
    shell: *const c_char,
    title: *const c_char,
    cols: u16,
    rows: u16,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let sh = c_str_opt(shell);
    let ti = c_str_opt(title);
    match shared_runtime().block_on(terminal_create_session(
        &base,
        &tok,
        sh.as_deref(),
        ti.as_deref(),
        cols,
        rows,
    )) {
        Ok(res) => json_ok(json!({
            "ok": res.ok,
            "id": res.session.id,
            "session": res.session,
        })),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_terminal_send_input(
    base_url: *const c_char,
    trust_token: *const c_char,
    session_id: *const c_char,
    data: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let Ok(sid) = c_str_to_string(session_id) else {
        return json_err("invalid session_id");
    };
    let Ok(input) = c_str_to_string(data) else {
        return json_err("invalid data");
    };
    match shared_runtime().block_on(terminal_send_input(&base, &tok, &sid, &input)) {
        Ok(val) => json_ok(val),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_terminal_resize(
    base_url: *const c_char,
    trust_token: *const c_char,
    session_id: *const c_char,
    cols: u16,
    rows: u16,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let Ok(sid) = c_str_to_string(session_id) else {
        return json_err("invalid session_id");
    };
    match shared_runtime().block_on(terminal_resize(&base, &tok, &sid, cols, rows)) {
        Ok(val) => json_ok(val),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_terminal_poll_output(
    base_url: *const c_char,
    trust_token: *const c_char,
    session_id: *const c_char,
    offset: u64,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let Ok(sid) = c_str_to_string(session_id) else {
        return json_err("invalid session_id");
    };
    match shared_runtime().block_on(terminal_poll_output(&base, &tok, &sid, offset)) {
        Ok(res) => json_ok(json!(res)),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_terminal_delete_session(
    base_url: *const c_char,
    trust_token: *const c_char,
    session_id: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let Ok(sid) = c_str_to_string(session_id) else {
        return json_err("invalid session_id");
    };
    match shared_runtime().block_on(terminal_delete_session(&base, &tok, &sid)) {
        Ok(val) => json_ok(val),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_input_text(
    base_url: *const c_char,
    trust_token: *const c_char,
    text: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let Ok(txt) = c_str_to_string(text) else {
        return json_err("invalid text");
    };
    match shared_runtime().block_on(sidecar_input_text(&base, &tok, &txt)) {
        Ok(val) => json_ok(val),
        Err(e) => json_err(e),
    }
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_unlock_desktop(
    base_url: *const c_char,
    trust_token: *const c_char,
    password: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let Ok(pw) = c_str_to_string(password) else {
        return json_err("invalid password");
    };
    match shared_runtime().block_on(sidecar_unlock_desktop(&base, &tok, &pw)) {
        Ok(res) => json_ok(json!(res)),
        Err(e) => json_err(e),
    }
}

fn parse_mac_list_json_or_csv(raw: &str) -> Vec<String> {
    if let Ok(list) = serde_json::from_str::<Vec<String>>(raw) {
        return list;
    }
    raw.split([',', ';', '\n', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

#[no_mangle]
pub extern "C" fn fastdesk_mobile_sidecar_wol(
    base_url: *const c_char,
    trust_token: *const c_char,
    mac_addrs_json: *const c_char,
) -> *mut c_char {
    let Ok(base) = c_str_to_string(base_url) else {
        return json_err("invalid base_url");
    };
    let tok = c_str_opt(trust_token).unwrap_or_default();
    let Ok(raw_macs) = c_str_to_string(mac_addrs_json) else {
        return json_err("invalid mac_addrs_json");
    };
    let macs = parse_mac_list_json_or_csv(&raw_macs);
    match shared_runtime().block_on(sidecar_wol(&base, &tok, &macs)) {
        Ok(val) => json_ok(val),
        Err(e) => json_err(e),
    }
}

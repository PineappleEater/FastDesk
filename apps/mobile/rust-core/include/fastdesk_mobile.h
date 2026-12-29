#ifndef FASTDESK_MOBILE_H
#define FASTDESK_MOBILE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* =========================================================================
 * Memory & Buffer Types
 * ========================================================================= */

typedef struct {
    uint8_t *ptr;
    size_t len;
    char *error;
} FdByteBuffer;

void fastdesk_mobile_free_string(char *ptr);
void fastdesk_mobile_free_bytes(FdByteBuffer buf);

/* =========================================================================
 * Zero-Knowledge Workspace Crypto & QR URI
 * ========================================================================= */

/* Derives workspace keys via PBKDF2-HMAC-SHA256 + BLAKE3.
 * Returns JSON: {"ok":true,"namespace_id":"<64-hex>","meta_key_hex":"...","auth_key_hex":"..."} */
char *fastdesk_mobile_derive_workspace_json(const char *passphrase);

/* Generates a high-entropy readable workspace passphrase. */
char *fastdesk_mobile_generate_passphrase(void);
char *fastdesk_mobile_generate_device_identity(void);
bool fastdesk_mobile_set_device_identity(const char *secret_key_hex);
char *fastdesk_mobile_device_group_action(const char *request_json);

/* Parses "fastdesk://join?data=<base64url_nopad_json>".
 * Returns JSON: {"ok":true,"v":1,"passphrase":"...","rendezvous_url":"...","relay_url":"...","invite_code":"...","peer_endpoint_id":"..."} */
char *fastdesk_mobile_parse_qr_uri(const char *uri);

/* Parses "fastdesk://relay?data=<base64url_nopad_json>".
 * Returns JSON: {"ok":true,"v":1,"relay_url":"...","rendezvous_url":"...","access_token":"...","region_label":"..."} */
char *fastdesk_mobile_parse_relay_uri(const char *uri);

/* Builds "fastdesk://join?data=<base64url_nopad_json>" from QrPairingPayload JSON. */
char *fastdesk_mobile_build_qr_uri(const char *payload_json);

/* Encrypts DeviceAnnouncement JSON with ChaCha20Poly1305 ([12B nonce || ciphertext+tag]). */
char *fastdesk_mobile_encrypt_announcement(
    const char *passphrase,
    const char *announcement_json
);

/* Decrypts base64 ciphertext into DeviceAnnouncement JSON. */
char *fastdesk_mobile_decrypt_announcement(
    const char *passphrase,
    const char *ciphertext_b64
);

/* =========================================================================
 * Blinded Rendezvous Discovery
 * ========================================================================= */

char *fastdesk_mobile_rendezvous_announce(
    const char *rendezvous_url,
    const char *invite_code,
    const char *passphrase,
    const char *announcement_json,
    uint64_t ttl_secs
);

char *fastdesk_mobile_rendezvous_peers(
    const char *rendezvous_url,
    const char *invite_code,
    const char *passphrase,
    const char *self_device_id
);

/* =========================================================================
 * iroh 1.6.0 QUIC Tunnel + Loopback Proxy
 * ========================================================================= */

/* Connects to peer via iroh (ALPN "fastdesk/tunnel/1"), runs Stream #0 HMAC auth,
 * binds local loopback TCP/UDP proxies, and returns TunnelConnectResult JSON. */
char *fastdesk_mobile_connect_peer(
    const char *passphrase,
    const char *peer_json
);

/* Returns live TunnelStatus JSON (link_mode, rtt_ms, tx_bytes, rx_bytes, ports). */
char *fastdesk_mobile_tunnel_status(uint64_t session_id);

/* Closes active iroh tunnel & loopback listeners for session_id. */
bool fastdesk_mobile_disconnect_peer(uint64_t session_id);

/* =========================================================================
 * Sidecar (:27995) REST Helpers (works over loopback proxy or direct LAN)
 * ========================================================================= */

char *fastdesk_mobile_sidecar_health(
    const char *base_url,
    const char *trust_token
);

char *fastdesk_mobile_sidecar_preview(
    const char *base_url,
    const char *trust_token,
    bool refresh,
    uint32_t max_width
);

char *fastdesk_mobile_sidecar_get_clipboard(
    const char *base_url,
    const char *trust_token,
    const char *since_sha
);

/* Send UTF-8 text to this active Core generation. Only hosts without
 * clipboard support fall back to the provided authenticated Sidecar. */
char *fastdesk_mobile_stream_push_clipboard_text(
    uint64_t session_gen,
    const char *base_url,
    const char *trust_token,
    const char *text
);

/* Take what was copied on the computer during this Core generation, once.
 * Same shape as the sidecar clipboard; "changed" is false when nothing waits. */
char *fastdesk_mobile_stream_take_clipboard(uint64_t session_gen);

char *fastdesk_mobile_sidecar_push_clipboard_text(
    const char *base_url,
    const char *trust_token,
    const char *text
);

char *fastdesk_mobile_sidecar_push_clipboard_png(
    const char *base_url,
    const char *trust_token,
    const uint8_t *png_ptr,
    size_t png_len
);

char *fastdesk_mobile_sidecar_list_files(
    const char *base_url,
    const char *trust_token,
    const char *path
);

char *fastdesk_mobile_sidecar_upload_file(
    const char *base_url,
    const char *trust_token,
    const char *remote_dir,
    const char *filename,
    const uint8_t *data_ptr,
    size_t data_len
);

FdByteBuffer fastdesk_mobile_sidecar_download_file(
    const char *base_url,
    const char *trust_token,
    const char *remote_path
);

/* enabled_tri: -1 = null, 0 = false, 1 = true */
char *fastdesk_mobile_sidecar_system_action(
    const char *base_url,
    const char *trust_token,
    const char *action,
    int32_t enabled_tri
);

char *fastdesk_mobile_sidecar_set_privacy(
    const char *base_url,
    const char *trust_token,
    bool enabled
);

char *fastdesk_mobile_sidecar_get_display_scale(
    const char *base_url,
    const char *trust_token
);

char *fastdesk_mobile_sidecar_set_display_scale(
    const char *base_url,
    const char *trust_token,
    uint32_t percent
);

/* =========================================================================
 * Mobile Touch / Trackpad / Gesture Translator -> Moonlight Events
 * ========================================================================= */

typedef struct FdTouchTranslator FdTouchTranslator;

/* mode values */
#define FD_TOUCH_MODE_TRACKPAD_RELATIVE 0
#define FD_TOUCH_MODE_DIRECT_TOUCH      1
#define FD_TOUCH_MODE_FULL_TRACKPAD     2

/* phase values */
#define FD_TOUCH_PHASE_BEGAN     0
#define FD_TOUCH_PHASE_MOVED     1
#define FD_TOUCH_PHASE_ENDED     2
#define FD_TOUCH_PHASE_CANCELLED 3

/* MoonlightInputEvent kind values */
#define FD_INPUT_MOUSE_MOVE_REL   0
#define FD_INPUT_MOUSE_MOVE_ABS   1
#define FD_INPUT_MOUSE_BUTTON     2
#define FD_INPUT_HIGH_RES_SCROLL  3
#define FD_INPUT_KEYBOARD         4
#define FD_INPUT_VIEWPORT_CHANGED 5

typedef struct {
    uint32_t id;
    float x;
    float y;
    uint8_t phase;
} FdTouchPoint;

typedef struct {
    uint8_t kind;
    int16_t a;     /* dx | x | delta_v | vk */
    int16_t b;     /* dy | y | delta_h */
    int16_t c;     /* ref_w */
    int16_t d;     /* ref_h */
    uint8_t u8_a;  /* button action (0x07/0x08) | key down (1/0) */
    uint8_t u8_b;  /* mouse button (1/2/3) | key modifiers */
    float f_a;     /* zoom */
    float f_b;     /* pan_x */
    float f_c;     /* pan_y */
} FdInputEvent;

FdTouchTranslator *fastdesk_mobile_touch_create(
    uint8_t mode,
    float view_w,
    float view_h,
    uint16_t stream_w,
    uint16_t stream_h
);

void fastdesk_mobile_touch_destroy(FdTouchTranslator *ptr);

void fastdesk_mobile_touch_set_mode(FdTouchTranslator *ptr, uint8_t mode);

size_t fastdesk_mobile_touch_set_mode_releasing(
    FdTouchTranslator *ptr,
    uint8_t mode,
    FdInputEvent *out_events_ptr,
    size_t out_capacity
);

void fastdesk_mobile_touch_set_viewport(
    FdTouchTranslator *ptr,
    float view_w,
    float view_h,
    uint16_t stream_w,
    uint16_t stream_h
);

size_t fastdesk_mobile_touch_process(
    FdTouchTranslator *ptr,
    const FdTouchPoint *points_ptr,
    size_t points_len,
    uint64_t now_ms,
    FdInputEvent *out_events_ptr,
    size_t out_capacity
);

/* Call before a finger begins on the left key (1), the right key (2) or the scroll strip (3). */
void fastdesk_mobile_touch_land(FdTouchTranslator *ptr, uint32_t id, uint8_t place);
/* Bits 0 and 1: the left and right key are down. Bit 2: a finger scrolls on the strip.
 * Bit 3: left-button drag is engaged (double-tap-hold haptic transition).
 * From bit 8: how many fingers move the pointer, the page or the picture. */
uint32_t fastdesk_mobile_touch_state(const FdTouchTranslator *ptr);
/* Swipes with three fingers do what the trackpad of that computer does. */
void fastdesk_mobile_touch_set_remote_mac(FdTouchTranslator *ptr, bool mac);

/* Continues a one-finger slide on the picture after the finger lifts. */
size_t fastdesk_mobile_touch_slide_picture(
    FdTouchTranslator *ptr,
    float dx,
    float dy,
    FdInputEvent *out_events_ptr,
    size_t out_capacity
);
/* Moves an enlarged picture along with the mouse. Unlike fingers this may go past its border. */
FdInputEvent fastdesk_mobile_touch_follow(FdTouchTranslator *ptr, float pan_x, float pan_y);
/* Continues after two fingers let go of an enlarged picture. False when it is at its border. */
bool fastdesk_mobile_touch_coast_picture(FdTouchTranslator *ptr, float dx, float dy, FdInputEvent *out);

void fastdesk_mobile_touch_set_input_size(FdTouchTranslator *ptr, float width, float height);
/* Scales the motion of the pointer on the trackpads. 1 is the usual speed. */
void fastdesk_mobile_touch_set_pointer_speed(FdTouchTranslator *ptr, float speed);

void fastdesk_mobile_touch_configure_ios(FdTouchTranslator *ptr, uint64_t hold_ms,
    float slop, float edge, float wheel_per_point, float display_scale, float input_height);

bool fastdesk_mobile_touch_pending_release(const FdTouchTranslator *ptr);

/* Before the only finger lifts: out receives u, v and the reach of a small
 * target as fractions of the desktop. False when no new tap will follow. */
bool fastdesk_mobile_touch_tap_ahead(const FdTouchTranslator *ptr, float x, float y, float *out);
void fastdesk_mobile_touch_aim_tap(FdTouchTranslator *ptr, float u, float v);
/* Moves x and y to a small target within reach in a brightness patch. */
bool fastdesk_mobile_tap_attract(const uint8_t *luma, size_t width, size_t height,
                                 float reach, size_t *x, size_t *y);

size_t fastdesk_mobile_touch_tick_long_press(
    FdTouchTranslator *ptr,
    uint64_t now_ms,
    FdInputEvent *out_events_ptr,
    size_t out_capacity
);

FdInputEvent fastdesk_mobile_touch_apply_pinch_pan(
    FdTouchTranslator *ptr,
    float scale_delta,
    float pan_dx,
    float pan_dy
);

FdInputEvent fastdesk_mobile_touch_reset_zoom(FdTouchTranslator *ptr);

/* shortcut_name: "ctrl"|"alt"|"win"|"esc"|"tab"|"del"|"copy"|"paste"|"taskmgr"|"ctrl_alt_del"|"win_d"|"win_l" */
size_t fastdesk_mobile_shortcut_events(
    const char *shortcut_name,
    FdInputEvent *out_events_ptr,
    size_t out_capacity
);

/* =========================================================================
 * Live Moonlight Video Streaming & Real-Time ENet Input
 * ========================================================================= */

#define FD_WIRE_HVCC_AVCC    0
#define FD_WIRE_ANNEX_B      1

#define FD_FRAME_FLAG_CONFIG 0x01
#define FD_FRAME_FLAG_IDR    0x02
#define FD_FRAME_FLAG_HEVC   0x04

typedef void (*FdVideoFrameCallback)(
    void *user_data,
    const uint8_t *data_ptr,
    size_t data_len,
    uint64_t pts_us,
    uint8_t flags,
    uint32_t width,
    uint32_t height
);

/* Registers (or clears with NULL) a zero-copy push callback for decoded access units. */
void fastdesk_mobile_stream_set_video_callback(
    FdVideoFrameCallback cb,
    void *user_data
);

/* Starts or restarts a live Moonlight streaming session asynchronously.
 * request_json: StreamStartRequest JSON. Returns {"ok":true,"session_gen":N}. */
char *fastdesk_mobile_stream_start(const char *request_json);

/* Stops the active Moonlight streaming session cleanly. */
void fastdesk_mobile_stream_stop(void);

/* Requests an immediate IDR keyframe from the remote encoder. */
void fastdesk_mobile_stream_request_idr(void);

/* Returns live StreamStatusSnapshot JSON (stage, connected, codec, fps, bitrate, rtt_ms). */
char *fastdesk_mobile_stream_status(void);

/* Sends translated input events directly over the Moonlight ENet control channel. */
size_t fastdesk_mobile_stream_send_input(
    const FdInputEvent *events_ptr,
    size_t events_len
);

/* Polls next queued video frame ([u8 flags][u32 BE w][u32 BE h][u64 BE pts_us][payload...]).
 * Free the returned buffer via fastdesk_mobile_free_bytes(). */
FdByteBuffer fastdesk_mobile_stream_poll_frame(uint64_t timeout_ms);

/* Session-isolated variant of fastdesk_mobile_stream_poll_frame.
 * Only pops frames belonging to `session_gen` (0 matches any active session) and
 * returns an empty buffer immediately if the session has stopped or restarted.
 * Free the returned buffer via fastdesk_mobile_free_bytes(). */
FdByteBuffer fastdesk_mobile_stream_poll_frame_for_session(
    uint64_t session_gen,
    uint64_t timeout_ms
);

/* =========================================================================
 * v0.3.0: Native FastDesk Core (fastdesk-core/1) Streaming & Live Controls
 * ========================================================================= */

/* Starts a native FastDesk Core (fastdesk-core/1) stream asynchronously.
 * Reassembled frames flow through the same callback / poll queue as Moonlight.
 * If request_json contains optional "fallback_moonlight", automatically falls back
 * when the remote peer rejects fastdesk-core/1.
 * Returns JSON: {"ok":true,"session_gen":N}. */
char *fastdesk_mobile_core_start_stream(const char *request_json);

/* Returns the generation of the native audio queue, or zero if inactive. */
uint64_t fastdesk_mobile_core_audio_generation(void);

/* Copies one complete 48 kHz stereo Opus packet into a caller-owned buffer.
 * Returns its byte count, or zero if unavailable, stale, or too large for dst.
 * timeout_ms is capped at 100. Pass zero to poll without waiting. */
size_t fastdesk_mobile_core_audio_poll(
    uint64_t generation,
    uint64_t timeout_ms,
    uint8_t *dst,
    size_t capacity
);

/* Connects over fastdesk-core/1 and awaits ServerHello before returning.
 * On success: {"ok":true,"session_gen":N,"session_id":...,"host_name":...,"codec":...,
 *              "width":...,"height":...,"fps":...,"link_mode":...,"rtt_ms":...,
 *              "display_mode":...,"active_display_id":...,"displays":[...]}.
 * On failure: {"ok":false,"fallback_recommended":true|false,"error":"..."}. */
char *fastdesk_mobile_core_connect(const char *request_json);

/* Live display mode / monitor / resolution / DPI switch over Stream 0 (ControlMessage::SetDisplay).
 * display_mode: "super_screen" | "virtual_extended" | "physical" | "physical_privacy" (or "" to keep current).
 * target_display_id: optional monitor ID (NULL or "" to keep default).
 * width/height/fps: 0 keeps current negotiated value.
 * dpi_percent: <= 0 omits DPI override. */
char *fastdesk_mobile_core_set_display(
    const char *display_mode,
    const char *target_display_id,
    uint32_t width,
    uint32_t height,
    uint32_t fps,
    int32_t dpi_percent
);

/* Overview-only video. Poll on a worker, free every packet with fastdesk_mobile_free_bytes. */
uint64_t fastdesk_mobile_monitor_open(uint64_t generation, const char *id);
FdByteBuffer fastdesk_mobile_monitor_next(uint64_t token);
void fastdesk_mobile_monitor_refresh(uint64_t token);
void fastdesk_mobile_monitor_close(uint64_t token);

/* Resize the current virtual display without changing privacy or selecting another monitor. */
char *fastdesk_mobile_resize_virtual_display(uint64_t session_gen, uint32_t width, uint32_t height);

/* Select an enabled monitor in this session. Blocks for host confirmation (up to 4s). */
char *fastdesk_mobile_core_switch_display(uint64_t session_gen, const char *display_id);

/* Enable or disable an individual host display over Stream 0 (ControlMessage::SetDisplayEnabled). */
char *fastdesk_mobile_core_set_display_enabled(
    const char *display_id,
    bool enabled
);

/* Toggle host privacy screen in-place over Stream 0 (ControlMessage::SetPrivacyScreen). */
char *fastdesk_mobile_core_set_privacy(bool enabled);

/* Dynamically adjust encoder target bitrate in-place over Stream 0 (ControlMessage::SetBitrate). */
char *fastdesk_mobile_core_set_bitrate(uint32_t bitrate_kbps);

/* Force an immediate IDR keyframe over Stream 0 (ControlMessage::ForceIdr). */
char *fastdesk_mobile_core_force_idr(void);

/* Returns live display topology & active codec snapshot from ServerHello / DisplayChanged updates.
 * JSON: {"ok":true,"active":bool,"session_id":...,"displays":[...],"active_display_id":"...",
 *        "display_mode":"...","codec":"...","width":...,"height":...,"fps":...,...} */
char *fastdesk_mobile_core_get_displays(void);
/* Moves the running session to another line: "auto", "direct", "tailscale", "relay" or "relay:<url>".
 * The stream status ("line") tells how that went. False without a running session. */
bool fastdesk_mobile_core_set_line(const char *line);
/* While enabled, the host reports where the pointer and the caret are. False when it cannot. */
bool fastdesk_mobile_core_watch_pointer(bool enabled);
/* Ask the host to take over or release its virtual microphone. Returns JSON {ok, active, device_name, message}. */
char *fastdesk_mobile_core_set_microphone(bool enabled);
/* Send one chunk of mono 16-bit PCM microphone audio to the connected host. */
bool fastdesk_mobile_core_send_mic_pcm(const int16_t *pcm, size_t sample_count, uint32_t sample_rate);
/* Four floats: mouse x and y, then caret x and y, as fractions of the desktop. The caret is -1 when unknown. */
bool fastdesk_mobile_core_pointer(float *out);

/* Two numbers: the mouse of the computer as fractions of the desktop. Returns a number that rises with every change. */
uint64_t fastdesk_mobile_cursor(double *out);
/* Blocks until the mouse moves again, or for patience_ms. */
uint64_t fastdesk_mobile_cursor_wait(uint64_t seen, uint32_t patience_ms);

/* End-to-end encrypted desktop unlock over QUIC Stream 0 (ControlMessage::UnlockDesktop). */
char *fastdesk_mobile_core_unlock_desktop(const char *password);

/* =========================================================================
 * v0.3.0: Encrypted LAN mDNS Discovery & Wake-on-LAN
 * ========================================================================= */

/* One-shot encrypted LAN mDNS scan on _fastdesk._udp.local. matching passphrase namespace.
 * timeout_ms == 0 defaults to 1500 ms.
 * Returns JSON: {"ok":true,"peers":[...]} (same DiscoveredPeer schema including mac_addrs). */
char *fastdesk_mobile_discover_lan_peers(
    const char *passphrase,
    const char *self_device_id,
    uint64_t timeout_ms
);

/* Broadcasts a 102-byte Wake-on-LAN UDP magic packet.
 * broadcast_addr: NULL or "" broadcasts to 255.255.255.255:9 & :7;
 *                 IP string sends to <ip>:9 & :7; IP:port sends to that exact address.
 * Returns JSON: {"ok":true,"bytes_sent":N}. */
char *fastdesk_mobile_send_wol(
    const char *mac_addr,
    const char *broadcast_addr
);

/* =========================================================================
 * v0.3.0: Sidecar Shared Terminal, Unicode Input, Win11 Unlock & Remote WoL
 * ========================================================================= */

/* GET /v1/terminal/sessions -> {"ok":true,"sessions":[...]} */
char *fastdesk_mobile_terminal_list_sessions(
    const char *base_url,
    const char *trust_token
);

/* POST /v1/terminal/sessions -> {"ok":true,"id":"...","session":{...}}
 * shell / title may be NULL or "". cols/rows == 0 defaults to 80x24. */
char *fastdesk_mobile_terminal_create_session(
    const char *base_url,
    const char *trust_token,
    const char *shell,
    const char *title,
    uint16_t cols,
    uint16_t rows
);

/* POST /v1/terminal/sessions/{id}/input */
char *fastdesk_mobile_terminal_send_input(
    const char *base_url,
    const char *trust_token,
    const char *session_id,
    const char *data
);

/* POST /v1/terminal/sessions/{id}/resize */
char *fastdesk_mobile_terminal_resize(
    const char *base_url,
    const char *trust_token,
    const char *session_id,
    uint16_t cols,
    uint16_t rows
);

/* GET /v1/terminal/sessions/{id}/output?offset={offset}
 * Returns JSON: {"ok":true,"data":"...","data_b64":"...","data_base64":"...","next_offset":N,"truncated":bool,"alive":bool,"exit_code":null|N,"cols":N,"rows":N}. */
char *fastdesk_mobile_terminal_poll_output(
    const char *base_url,
    const char *trust_token,
    const char *session_id,
    uint64_t offset
);

/* DELETE /v1/terminal/sessions/{id} */
char *fastdesk_mobile_terminal_delete_session(
    const char *base_url,
    const char *trust_token,
    const char *session_id
);

/* POST /v1/input/text — injects arbitrary Unicode / CJK / IME text into remote desktop. */
char *fastdesk_mobile_sidecar_input_text(
    const char *base_url,
    const char *trust_token,
    const char *text
);

/* POST /v1/system/unlock — unlocks a locked Windows 11 desktop via authenticated Sidecar. */
char *fastdesk_mobile_sidecar_unlock_desktop(
    const char *base_url,
    const char *trust_token,
    const char *password
);

/* POST /v1/wol — asks an online LAN Sidecar peer to wake offline hosts.
 * mac_addrs_json: JSON string array ["AA:BB:CC:DD:EE:FF", ...] (or comma-separated MACs). */
char *fastdesk_mobile_sidecar_wol(
    const char *base_url,
    const char *trust_token,
    const char *mac_addrs_json
);

#ifdef __cplusplus
}
#endif

#endif /* FASTDESK_MOBILE_H */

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

size_t fastdesk_mobile_touch_tick_long_press(
    FdTouchTranslator *ptr,
    uint64_t now_ms,
    FdInputEvent *out_events_ptr,
    size_t out_capacity
);

size_t fastdesk_mobile_touch_set_drag_lock(
    FdTouchTranslator *ptr,
    bool enabled,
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

#ifdef __cplusplus
}
#endif

#endif /* FASTDESK_MOBILE_H */

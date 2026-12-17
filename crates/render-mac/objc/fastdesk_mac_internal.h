#pragma once

#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <Metal/Metal.h>
#import <stdatomic.h>
#include <stdint.h>
#include <stdbool.h>

typedef struct {
    bool forward;
    uint16_t vk_code;
    uint8_t modifiers; // Moonlight MODIFIER_* bitmask
    bool release_modifiers; // True when a local shortcut intercepted a chord and held remote modifiers must be released
} FastDeskMappedKey;

typedef FastDeskMappedKey (*FastDeskKeyCallback)(
    void *ctx,
    const char *key,
    uint16_t default_vk,
    bool is_down,
    bool is_repeat,
    bool read_only,
    bool shift,
    bool ctrl,
    bool opt,
    bool cmd
);

typedef void (*FastDeskClosedCallback)(void *ctx);

typedef void (*FastDeskOrbStateCallback)(void *ctx, bool is_fullscreen, bool bar_visible);

// Shared process-wide cursor visibility flag (default true) so aux windows follow primary toggle
bool fd_mac_get_hide_local_cursor_global(void);

// kind: 1=MouseAbs(x,y,rw,rh), 2=MouseRel(dx,dy,0,0), 3=MouseBtn(btn,down,0,0),
//       4=Scroll(v,h,0,0), 5=Key(vk,down,mods,0), 6=SpecialCombo(combo_id,0,0,0)
//       7=local ResetInput; consumed by the desktop input pump.
enum { FASTDESK_CORE_INPUT_RESET = 7 };

typedef void (*FastDeskCoreInputCallback)(
    uint8_t kind,
    int32_t a,
    int32_t b,
    int32_t c,
    int32_t d
);

typedef struct {
    bool active;
    bool stream_connected;
    double measured_fps;
    double frame_time_ms;
    double bitrate_mbps;
    uint32_t width;
    uint32_t height;
    bool mouse_inside;
    double mouse_norm_x;
    double mouse_norm_y;
    uint64_t elapsed_secs;
    bool is_fullscreen;
    bool always_on_top;
    bool mini_mode;
    bool read_only;
    bool fs_pin_topbar;
    int scale_mode;
    uint32_t net_rtt_ms;
    uint32_t net_rtt_var_ms;
    double host_proc_ms;
    double rx_assemble_ms;
    double loss_pct;
    double frame_time_p99_ms;
    double fps_1pct_low;
    char status_text[128];
    char codec_label[64];
} FastDeskMacStats;

typedef struct {
    const char *address;
    const char *app_version;
    const char *gfe_version;
    const char *rtsp_session_url;
    int codec_mask;
    int width;
    int height;
    int fps;
    int bitrate_kbps;
    bool chroma444;
    uint8_t rikey[16];
    uint32_t rikey_id;
    uint16_t local_udp_video_port;
    uint16_t local_udp_control_port;
    uint16_t local_udp_audio_port;
} FastDeskMoonlightParams;

@protocol FastDeskVideoTarget <NSObject>
- (AVSampleBufferDisplayLayer *)videoDisplayLayer;
- (AVSampleBufferDisplayLayer *)recreateVideoDisplayLayer;
- (void)setLiveVideoActive:(BOOL)active width:(uint32_t)w height:(uint32_t)h;
@optional
- (BOOL)enqueueDecodedPixelBuffer:(CVPixelBufferRef)pb frameId:(uint32_t)frameId ptsUs:(uint64_t)ptsUs;
- (void)resetMetalVideoQueue;
- (void)getMetalPacingStats:(double *)outFps frameMs:(double *)outFrameMs p99Ms:(double *)outP99Ms low1Fps:(double *)outLow1Fps;
@end

// Implemented in moonlight_engine.m
void fd_ml_start_async(id<FastDeskVideoTarget> view, const FastDeskMoonlightParams *params);
void fd_ml_stop_async(void);
void fd_ml_stop_sync(void);
void fd_ml_stop(void);
void fd_ml_set_audio_muted(bool muted);
void fd_ml_send_mouse_pos(short x, short y, short refW, short refH);
void fd_ml_send_mouse_rel(short dx, short dy);
void fd_ml_send_mouse_btn(bool pressed, int button);
void fd_ml_send_scroll(short v_amount, short h_amount);
void fd_ml_send_key(short vk, bool down, char mods);
void fd_ml_send_special_combo(int combo_id);
void fd_ml_get_stream_state(bool *connected, double *fps, double *frame_ms, double *mbps,
                            uint32_t *vid_w, uint32_t *vid_h,
                            uint32_t *rtt_ms, uint32_t *rtt_var_ms,
                            double *host_proc_ms, double *rx_ms, double *loss_pct,
                            char *status_buf, size_t status_sz,
                            char *codec_buf, size_t codec_sz);

// FastDesk Core v1 direct single-QUIC media + input hooks (moonlight_engine.m)
void fd_core_start(id<FastDeskVideoTarget> view,
                   int width,
                   int height,
                   int fps,
                   bool is_hevc,
                   bool chroma444,
                   bool ten_bit,
                   FastDeskCoreInputCallback input_cb);
bool fd_core_reset_input(id<FastDeskVideoTarget> view);
int fd_core_submit_video(const uint8_t *data, size_t len, bool is_idr, uint32_t frame_id, uint64_t pts_us);
void fd_core_submit_audio(const uint8_t *opus_data, size_t len);
void fd_core_set_rtt(uint32_t rtt_ms);
void fd_core_set_status(const char *msg);
void fd_ml_get_smoothness_stats(double *p99_ms, double *low1_fps);

// Self-contained Apple Silicon GPU test helper (used by cargo test in render-mac)
bool fd_mac_test_vt_metal_pipeline(int width, int height, bool is_10bit, bool is_444, double *out_r, double *out_g, double *out_b);

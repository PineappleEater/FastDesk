#include "Limelight.h"

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* Event kinds delivered to Rust via fd_mob_rust_on_conn_event */
#define FD_MOB_EV_STAGE_STARTING 1
#define FD_MOB_EV_STAGE_FAILED   2
#define FD_MOB_EV_CONNECTED      3
#define FD_MOB_EV_TERMINATED     4
#define FD_MOB_EV_CONN_STATUS    5

typedef struct {
    const char *address;
    const char *app_version;
    const char *gfe_version;
    const char *rtsp_session_url;
    uint32_t codec_mask;
    uint32_t width;
    uint32_t height;
    uint32_t fps;
    uint32_t bitrate_kbps;
    uint8_t chroma444;
    uint8_t rikey[16];
    uint32_t rikey_id;
    uint64_t session_gen;
} FdMobMlParams;

/* Callbacks implemented in Rust (src/stream_engine.rs) */
extern void fd_mob_rust_on_video_setup(int video_format, int width, int height, int redraw_rate);
extern void fd_mob_rust_on_video_cleanup(void);
extern int fd_mob_rust_on_video_unit(
    const uint8_t *data,
    size_t len,
    int frame_type,
    int frame_number,
    uint64_t pts_us,
    uint32_t rtp_ts
);
extern void fd_mob_rust_on_conn_event(int event_kind, int code, const char *detail);
extern void fd_mob_rust_on_moonlight_audio_start(uint64_t generation);
extern void fd_mob_rust_on_moonlight_audio_stop(uint64_t generation);
extern void fd_mob_rust_on_moonlight_audio_packet(
    uint64_t generation,
    uint16_t sequence,
    int samples_per_packet,
    const uint8_t *data,
    size_t len
);

/* Reusable frame reassembly buffer (accessed exclusively on moonlight's video receive thread) */
static uint8_t *g_frame_buf = NULL;
static size_t g_frame_cap = 0;

static bool ensure_frame_cap(size_t needed) {
    if (needed <= g_frame_cap) {
        return true;
    }
    size_t next_cap = g_frame_cap == 0 ? (256 * 1024) : g_frame_cap;
    while (next_cap < needed) {
        if (next_cap > (size_t)16 * 1024 * 1024) {
            next_cap = needed;
            break;
        }
        next_cap *= 2;
    }
    uint8_t *nb = (uint8_t *)realloc(g_frame_buf, next_cap);
    if (!nb) {
        return false;
    }
    g_frame_buf = nb;
    g_frame_cap = next_cap;
    return true;
}

static bool has_annexb_start_code(const uint8_t *buf, size_t len) {
    if (len >= 3 && buf[0] == 0x00 && buf[1] == 0x00 && buf[2] == 0x01) {
        return true;
    }
    if (len >= 4 && buf[0] == 0x00 && buf[1] == 0x00 && buf[2] == 0x00 && buf[3] == 0x01) {
        return true;
    }
    return false;
}

static int mob_dr_setup(int video_format, int width, int height, int redraw_rate, void *context, int dr_flags) {
    (void)context;
    (void)dr_flags;
    fd_mob_rust_on_video_setup(video_format, width, height, redraw_rate);
    return 0;
}

static void mob_dr_cleanup(void) {
    fd_mob_rust_on_video_cleanup();
    if (g_frame_buf) {
        free(g_frame_buf);
        g_frame_buf = NULL;
        g_frame_cap = 0;
    }
}

static int mob_dr_submit_decode_unit(PDECODE_UNIT du) {
    if (!du || !du->bufferList || du->fullLength <= 0) {
        return DR_OK;
    }

    /* Count worst-case extra bytes if VPS/SPS/PPS entries lack Annex-B start codes */
    size_t extra_start_codes = 0;
    for (PLENTRY e = du->bufferList; e != NULL; e = e->next) {
        if (e->length > 0 &&
            (e->bufferType == BUFFER_TYPE_VPS ||
             e->bufferType == BUFFER_TYPE_SPS ||
             e->bufferType == BUFFER_TYPE_PPS)) {
            extra_start_codes += 4;
        }
    }

    size_t total_cap = (size_t)du->fullLength + extra_start_codes + 16;
    if (!ensure_frame_cap(total_cap)) {
        return DR_NEED_IDR;
    }

    /* Concatenate all LENTRY chunks into one contiguous Annex-B frame BEFORE NAL splitting.
     * moonlight-common-c splits large NAL units across ~1024-byte BUFFER_TYPE_PICDATA entries. */
    size_t offset = 0;
    for (PLENTRY e = du->bufferList; e != NULL; e = e->next) {
        if (!e->data || e->length <= 0) {
            continue;
        }
        const uint8_t *src = (const uint8_t *)e->data;
        size_t len = (size_t)e->length;

        bool is_ps = (e->bufferType == BUFFER_TYPE_VPS ||
                      e->bufferType == BUFFER_TYPE_SPS ||
                      e->bufferType == BUFFER_TYPE_PPS);
        if (is_ps && !has_annexb_start_code(src, len)) {
            if (!ensure_frame_cap(offset + 4 + len)) {
                return DR_NEED_IDR;
            }
            g_frame_buf[offset++] = 0x00;
            g_frame_buf[offset++] = 0x00;
            g_frame_buf[offset++] = 0x00;
            g_frame_buf[offset++] = 0x01;
        } else {
            if (!ensure_frame_cap(offset + len)) {
                return DR_NEED_IDR;
            }
        }
        memcpy(g_frame_buf + offset, src, len);
        offset += len;
    }

    if (offset == 0) {
        return DR_OK;
    }

    return fd_mob_rust_on_video_unit(
        g_frame_buf,
        offset,
        du->frameType,
        du->frameNumber,
        du->presentationTimeUs,
        du->rtpTimestamp
    );
}

static void mob_cl_stage_starting(int stage) {
    fd_mob_rust_on_conn_event(FD_MOB_EV_STAGE_STARTING, stage, LiGetStageName(stage));
}

static void mob_cl_stage_failed(int stage, int error_code) {
    fd_mob_rust_on_conn_event(FD_MOB_EV_STAGE_FAILED, error_code, LiGetStageName(stage));
}

static void mob_cl_connection_started(void) {
    fd_mob_rust_on_conn_event(FD_MOB_EV_CONNECTED, 0, "connected");
}

static void mob_cl_connection_terminated(int error_code) {
    fd_mob_rust_on_conn_event(FD_MOB_EV_TERMINATED, error_code, "terminated");
}

static void mob_cl_status_update(int conn_status) {
    fd_mob_rust_on_conn_event(
        FD_MOB_EV_CONN_STATUS,
        conn_status,
        conn_status == CONN_STATUS_POOR ? "poor" : "okay"
    );
}

static void mob_cl_log(const char *fmt, ...) {
    (void)fmt;
}

/* Moonlight serializes connection setup/teardown. init runs before the audio
 * receive thread starts, and cleanup runs after it joins. stop can run while
 * decode is active, so it only closes the matching Rust queue. */
static uint64_t g_audio_generation;
static int g_audio_samples_per_packet;
static uint16_t g_audio_sequence;

static int mob_ar_init(int audio_cfg, const POPUS_MULTISTREAM_CONFIGURATION opus_cfg, void *ctx, int flags) {
    (void)flags;
    g_audio_generation = 0;
    if (audio_cfg == AUDIO_CONFIGURATION_STEREO && opus_cfg && ctx &&
        opus_cfg->sampleRate == 48000 && opus_cfg->channelCount == 2 &&
        opus_cfg->streams == 1 && opus_cfg->coupledStreams == 1 &&
        opus_cfg->mapping[0] == 0 && opus_cfg->mapping[1] == 1 &&
        opus_cfg->samplesPerFrame > 0 && opus_cfg->samplesPerFrame <= 5760) {
        g_audio_generation = *(const uint64_t *)ctx;
        g_audio_samples_per_packet = opus_cfg->samplesPerFrame;
        g_audio_sequence = 0;
        fd_mob_rust_on_moonlight_audio_start(g_audio_generation);
    }
    /* Unsupported audio layouts can still stream video. */
    return 0;
}

static void mob_ar_stop(void) {
    if (g_audio_generation != 0) {
        fd_mob_rust_on_moonlight_audio_stop(g_audio_generation);
    }
}

static void mob_ar_cleanup(void) {
    g_audio_generation = 0;
}

static void mob_ar_decode(char *sample_data, int sample_length) {
    if (g_audio_generation != 0 && sample_data != NULL && sample_length > 0) {
        fd_mob_rust_on_moonlight_audio_packet(
            g_audio_generation, g_audio_sequence++, g_audio_samples_per_packet,
            (const uint8_t *)sample_data, (size_t)sample_length);
    }
}

int fd_mob_ml_start(const FdMobMlParams *params) {
    if (!params || !params->address || !params->rtsp_session_url) {
        return -1;
    }

    SERVER_INFORMATION sinfo;
    LiInitializeServerInformation(&sinfo);
    sinfo.address = params->address;
    sinfo.serverInfoAppVersion = (params->app_version && params->app_version[0]) ? params->app_version : "7.1.431.-1";
    sinfo.serverInfoGfeVersion = (params->gfe_version && params->gfe_version[0]) ? params->gfe_version : "3.23.0.74";
    sinfo.rtspSessionUrl = params->rtsp_session_url;
    sinfo.serverCodecModeSupport = (int)params->codec_mask;

    STREAM_CONFIGURATION scfg;
    LiInitializeStreamConfiguration(&scfg);
    scfg.width = (int)params->width;
    scfg.height = (int)params->height;
    scfg.fps = (int)params->fps;
    scfg.bitrate = (int)params->bitrate_kbps;
    scfg.packetSize = 1024;
    scfg.streamingRemotely = STREAM_CFG_AUTO;
    scfg.audioConfiguration = AUDIO_CONFIGURATION_STEREO;
    scfg.colorSpace = COLORSPACE_REC_709;
    scfg.colorRange = COLOR_RANGE_FULL;
    scfg.encryptionFlags = ENCFLG_NONE;
    if (params->chroma444) {
        scfg.supportedVideoFormats =
            VIDEO_FORMAT_H265_REXT10_444 |
            VIDEO_FORMAT_H265_REXT8_444 |
            VIDEO_FORMAT_H265_MAIN10 |
            VIDEO_FORMAT_H265 |
            VIDEO_FORMAT_H264;
    } else {
        scfg.supportedVideoFormats =
            VIDEO_FORMAT_H265_MAIN10 |
            VIDEO_FORMAT_H265 |
            VIDEO_FORMAT_H264;
    }

    memcpy(scfg.remoteInputAesKey, params->rikey, 16);
    memset(scfg.remoteInputAesIv, 0, 16);
    scfg.remoteInputAesIv[0] = (char)((params->rikey_id >> 24) & 0xFF);
    scfg.remoteInputAesIv[1] = (char)((params->rikey_id >> 16) & 0xFF);
    scfg.remoteInputAesIv[2] = (char)((params->rikey_id >> 8) & 0xFF);
    scfg.remoteInputAesIv[3] = (char)(params->rikey_id & 0xFF);

    CONNECTION_LISTENER_CALLBACKS cl;
    LiInitializeConnectionCallbacks(&cl);
    cl.stageStarting = mob_cl_stage_starting;
    cl.stageFailed = mob_cl_stage_failed;
    cl.connectionStarted = mob_cl_connection_started;
    cl.connectionTerminated = mob_cl_connection_terminated;
    cl.connectionStatusUpdate = mob_cl_status_update;
    cl.logMessage = mob_cl_log;

    DECODER_RENDERER_CALLBACKS dr;
    LiInitializeVideoCallbacks(&dr);
    dr.setup = mob_dr_setup;
    dr.cleanup = mob_dr_cleanup;
    dr.submitDecodeUnit = mob_dr_submit_decode_unit;
    dr.capabilities = CAPABILITY_DIRECT_SUBMIT |
                      CAPABILITY_REFERENCE_FRAME_INVALIDATION_HEVC |
                      CAPABILITY_REFERENCE_FRAME_INVALIDATION_AVC;

    AUDIO_RENDERER_CALLBACKS ar;
    LiInitializeAudioCallbacks(&ar);
    ar.init = mob_ar_init;
    ar.stop = mob_ar_stop;
    ar.cleanup = mob_ar_cleanup;
    ar.decodeAndPlaySample = mob_ar_decode;
    ar.capabilities = CAPABILITY_DIRECT_SUBMIT;

    uint64_t session_gen = params->session_gen;
    return LiStartConnection(&sinfo, &scfg, &cl, &dr, &ar, NULL, 0, &session_gen, 0);
}

void fd_mob_ml_interrupt(void) {
    LiInterruptConnection();
}

void fd_mob_ml_stop(void) {
    LiStopConnection();
}

void fd_mob_ml_request_idr(void) {
    LiRequestIdrFrame();
}

int fd_mob_ml_get_rtt(uint32_t *rtt_ms, uint32_t *rtt_var_ms) {
    uint32_t rtt = 0;
    uint32_t var = 0;
    if (!LiGetEstimatedRttInfo(&rtt, &var)) {
        return 0;
    }
    if (rtt_ms) *rtt_ms = rtt;
    if (rtt_var_ms) *rtt_var_ms = var;
    return 1;
}

int fd_mob_ml_send_mouse_rel(int16_t dx, int16_t dy) {
    return LiSendMouseMoveEvent(dx, dy);
}

int fd_mob_ml_send_mouse_abs(int16_t x, int16_t y, int16_t ref_w, int16_t ref_h) {
    return LiSendMousePositionEvent(x, y, ref_w, ref_h);
}

int fd_mob_ml_send_mouse_btn(uint8_t action, uint8_t button) {
    return LiSendMouseButtonEvent((char)action, (int)button);
}

int fd_mob_ml_send_scroll(int16_t delta_v, int16_t delta_h) {
    int rc = 0;
    if (delta_v != 0) {
        rc = LiSendHighResScrollEvent(delta_v);
    }
    if (delta_h != 0) {
        int rc_h = LiSendHighResHScrollEvent(delta_h);
        if (rc == 0) rc = rc_h;
    }
    return rc;
}

int fd_mob_ml_send_key(int16_t vk, uint8_t down, uint8_t modifiers) {
    return LiSendKeyboardEvent(vk, down ? KEY_ACTION_DOWN : KEY_ACTION_UP, (char)modifiers);
}

const char *fd_mob_ml_launch_query_params(void) {
    return LiGetLaunchUrlQueryParameters();
}

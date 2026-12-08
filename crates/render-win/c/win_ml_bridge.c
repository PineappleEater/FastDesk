#include "Limelight.h"
#include <stdint.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <winsock2.h>
#endif
#if defined(__has_include)
#  if __has_include(<opus/opus_multistream.h>)
#    include <opus/opus_multistream.h>
#    define FD_HAS_OPUS 1
#  endif
#endif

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
    bool has_hevc_decoder;
    bool has_hevc_444_decoder;
    uint8_t rikey[16];
    uint32_t rikey_id;
    uint16_t local_udp_video_port;
    uint16_t local_udp_control_port;
    uint16_t local_udp_audio_port;
} FastDeskWinMlParams;

typedef int (*fd_win_setup_cb)(void *ctx, int video_format, int width, int height, int fps);
typedef int (*fd_win_video_cb)(void *ctx, const uint8_t *annexb, size_t len, uint64_t pts_us, bool is_idr);
typedef void (*fd_win_audio_init_cb)(void *ctx, int sample_rate, int channels, int streams, int coupled, int spf, const uint8_t *mapping);
typedef void (*fd_win_audio_pcm_cb)(void *ctx, const int16_t *pcm, int total_samples);
typedef void (*fd_win_audio_cleanup_cb)(void *ctx);
typedef void (*fd_win_state_cb)(void *ctx, bool connected, int err_code);

typedef struct {
    void *ctx;
    fd_win_setup_cb on_setup;
    fd_win_video_cb on_video;
    fd_win_audio_init_cb on_audio_init;
    fd_win_audio_pcm_cb on_audio_pcm;
    fd_win_audio_cleanup_cb on_audio_cleanup;
    fd_win_state_cb on_state;
} FastDeskWinMlCallbacks;

static FastDeskWinMlCallbacks g_cbs = {0};
static uint8_t *g_pic_buf = NULL;
static size_t g_pic_cap = 0;
#ifdef FD_HAS_OPUS
static OpusMSDecoder *g_opus_dec = NULL;
static int g_opus_ch = 2;
static int g_opus_spf = 240;
static int16_t *g_pcm_buf = NULL;
static size_t g_pcm_cap = 0;
#endif

static bool ensure_buf(size_t needed) {
    if (needed <= g_pic_cap && g_pic_buf != NULL) {
        return true;
    }
    if (needed > 32 * 1024 * 1024) {
        return false;
    }
    size_t next = needed + 65536;
    uint8_t *p = (uint8_t *)realloc(g_pic_buf, next);
    if (!p) {
        return false;
    }
    g_pic_buf = p;
    g_pic_cap = next;
    return true;
}

static int win_dr_setup(int videoFormat, int width, int height, int redrawRate, void *ctx, int drFlags) {
    (void)ctx; (void)drFlags;
    if (g_cbs.on_setup) {
        return g_cbs.on_setup(g_cbs.ctx, videoFormat, width, height, redrawRate);
    }
    return 0;
}

static void win_dr_cleanup(void) {
    free(g_pic_buf);
    g_pic_buf = NULL;
    g_pic_cap = 0;
}

static int win_dr_submit(PDECODE_UNIT du) {
    if (!du || !g_cbs.on_video) return DR_OK;
    size_t total = (size_t)du->fullLength + 64;
    if (!ensure_buf(total)) return DR_NEED_IDR;

    size_t off = 0;
    for (PLENTRY e = du->bufferList; e != NULL; e = e->next) {
        if (e->length > 0 && e->data) {
            size_t chunk = (size_t)e->length;
            if (!ensure_buf(off + chunk)) return DR_NEED_IDR;
            memcpy(g_pic_buf + off, e->data, chunk);
            off += chunk;
        }
    }
    if (off > 0) {
        int rc = g_cbs.on_video(
            g_cbs.ctx,
            g_pic_buf,
            off,
            (uint64_t)du->presentationTimeUs,
            du->frameType == FRAME_TYPE_IDR
        );
        return (rc == 0) ? DR_OK : DR_NEED_IDR;
    }
    return DR_OK;
}

static int win_ar_init(int audioConfig, const POPUS_MULTISTREAM_CONFIGURATION opusConfig, void *ctx, int arFlags) {
    (void)audioConfig; (void)ctx; (void)arFlags;
#ifdef FD_HAS_OPUS
    if (g_opus_dec) {
        opus_multistream_decoder_destroy(g_opus_dec);
        g_opus_dec = NULL;
    }
    free(g_pcm_buf);
    g_pcm_buf = NULL;
    g_pcm_cap = 0;

    if (opusConfig && opusConfig->channelCount > 0 && opusConfig->samplesPerFrame > 0) {
        size_t need = (size_t)opusConfig->channelCount * (size_t)opusConfig->samplesPerFrame;
        if (need <= 65536) {
            g_pcm_buf = (int16_t *)malloc(need * sizeof(int16_t));
            if (g_pcm_buf) {
                g_pcm_cap = need;
                int err = 0;
                g_opus_ch = opusConfig->channelCount;
                g_opus_spf = opusConfig->samplesPerFrame;
                g_opus_dec = opus_multistream_decoder_create(
                    opusConfig->sampleRate,
                    opusConfig->channelCount,
                    opusConfig->streams,
                    opusConfig->coupledStreams,
                    opusConfig->mapping,
                    &err
                );
            }
        }
    }
#endif
    if (g_cbs.on_audio_init && opusConfig) {
        g_cbs.on_audio_init(
            g_cbs.ctx,
            opusConfig->sampleRate,
            opusConfig->channelCount,
            opusConfig->streams,
            opusConfig->coupledStreams,
            opusConfig->samplesPerFrame,
            opusConfig->mapping
        );
    }
    return 0;
}

static void win_ar_cleanup(void) {
#ifdef FD_HAS_OPUS
    if (g_opus_dec) {
        opus_multistream_decoder_destroy(g_opus_dec);
        g_opus_dec = NULL;
    }
    free(g_pcm_buf);
    g_pcm_buf = NULL;
    g_pcm_cap = 0;
#endif
    if (g_cbs.on_audio_cleanup) {
        g_cbs.on_audio_cleanup(g_cbs.ctx);
    }
}

static void win_ar_play(char *sampleData, int sampleLength) {
#ifdef FD_HAS_OPUS
    if (g_opus_dec && g_pcm_buf && g_cbs.on_audio_pcm) {
        if ((size_t)g_opus_spf * (size_t)g_opus_ch <= g_pcm_cap) {
            // Allow (NULL, 0) calls from moonlight-common-c for native Opus Packet Loss Concealment (PLC).
            const unsigned char *in_ptr = (sampleData && sampleLength > 0)
                ? (const unsigned char *)sampleData
                : NULL;
            int in_len = in_ptr ? sampleLength : 0;
            int decoded = opus_multistream_decode(
                g_opus_dec,
                in_ptr,
                in_len,
                g_pcm_buf,
                g_opus_spf,
                0
            );
            if (decoded > 0) {
                g_cbs.on_audio_pcm(g_cbs.ctx, g_pcm_buf, decoded * g_opus_ch);
            }
        }
    }
#else
    (void)sampleData; (void)sampleLength;
#endif
}

extern uint16_t VideoPortNumber;
extern uint16_t ControlPortNumber;
extern uint16_t AudioPortNumber;

static volatile uint16_t g_win_override_video_port = 0;
static volatile uint16_t g_win_override_control_port = 0;
static volatile uint16_t g_win_override_audio_port = 0;

static void win_cl_stage_complete(int stage) {
    if (stage == STAGE_RTSP_HANDSHAKE) {
        if (g_win_override_video_port)   VideoPortNumber   = g_win_override_video_port;
        if (g_win_override_control_port) ControlPortNumber = g_win_override_control_port;
        if (g_win_override_audio_port)   AudioPortNumber   = g_win_override_audio_port;
    }
}

static void win_cl_connected(void) {
    if (g_cbs.on_state) g_cbs.on_state(g_cbs.ctx, true, 0);
}

static void win_cl_terminated(int err) {
    if (g_cbs.on_state) g_cbs.on_state(g_cbs.ctx, false, err);
}

int fd_win_ml_start(const FastDeskWinMlParams *params, const FastDeskWinMlCallbacks *cbs) {
    if (!params || !cbs) return -1;
    g_cbs = *cbs;

    SERVER_INFORMATION sinfo;
    LiInitializeServerInformation(&sinfo);
    sinfo.address = params->address;
    sinfo.serverInfoAppVersion = params->app_version;
    sinfo.serverInfoGfeVersion = params->gfe_version;
    sinfo.rtspSessionUrl = params->rtsp_session_url;
    sinfo.serverCodecModeSupport = params->codec_mask;

    STREAM_CONFIGURATION scfg;
    LiInitializeStreamConfiguration(&scfg);
    scfg.width = params->width;
    scfg.height = params->height;
    scfg.fps = params->fps;
    scfg.bitrate = params->bitrate_kbps;
    scfg.packetSize = 1024;
    scfg.streamingRemotely = STREAM_CFG_AUTO;
    scfg.audioConfiguration = AUDIO_CONFIGURATION_STEREO;
    scfg.colorSpace = COLORSPACE_REC_709;
    scfg.colorRange = COLOR_RANGE_FULL;
    scfg.encryptionFlags = ENCFLG_NONE;
    if (params->has_hevc_decoder) {
        if (params->chroma444 && params->has_hevc_444_decoder) {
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
    } else {
        scfg.supportedVideoFormats = VIDEO_FORMAT_H264;
    }
    memcpy(scfg.remoteInputAesKey, params->rikey, 16);
    uint32_t ivBe = htonl(params->rikey_id);
    memset(scfg.remoteInputAesIv, 0, 16);
    memcpy(scfg.remoteInputAesIv, &ivBe, 4);

    CONNECTION_LISTENER_CALLBACKS cl;
    LiInitializeConnectionCallbacks(&cl);
    g_win_override_video_port = params->local_udp_video_port;
    g_win_override_control_port = params->local_udp_control_port;
    g_win_override_audio_port = params->local_udp_audio_port;
    cl.stageComplete = win_cl_stage_complete;
    cl.connectionStarted = win_cl_connected;
    cl.connectionTerminated = win_cl_terminated;

    DECODER_RENDERER_CALLBACKS dr;
    LiInitializeVideoCallbacks(&dr);
    dr.setup = win_dr_setup;
    dr.cleanup = win_dr_cleanup;
    dr.submitDecodeUnit = win_dr_submit;
    // Let Moonlight run its own video decode thread instead of blocking UDP receive on D3D11/MFT
    dr.capabilities = 0;

    AUDIO_RENDERER_CALLBACKS ar;
    LiInitializeAudioCallbacks(&ar);
    ar.init = win_ar_init;
    ar.cleanup = win_ar_cleanup;
    ar.decodeAndPlaySample = win_ar_play;
    ar.capabilities = CAPABILITY_DIRECT_SUBMIT;

    return LiStartConnection(&sinfo, &scfg, &cl, &dr, &ar, NULL, 0, NULL, 0);
}

void fd_win_ml_interrupt(void) {
    LiInterruptConnection();
}

void fd_win_ml_stop(void) {
    LiInterruptConnection();
    LiStopConnection();
    memset(&g_cbs, 0, sizeof(g_cbs));
}

// FastDesk Core v1 standalone stereo Opus decoder helpers (reuses linked libopus)
#ifdef FD_HAS_OPUS
static OpusMSDecoder *g_core_opus_dec = NULL;
static int g_core_opus_ch = 2;
static int g_core_opus_spf = 240;
#endif

void fd_win_core_audio_init(int sample_rate, int channels, int spf) {
#ifdef FD_HAS_OPUS
    if (g_core_opus_dec) {
        opus_multistream_decoder_destroy(g_core_opus_dec);
        g_core_opus_dec = NULL;
    }
    unsigned char mapping[2] = { 0, 1 };
    int err = 0;
    g_core_opus_ch = (channels >= 1 && channels <= 2) ? channels : 2;
    g_core_opus_spf = (spf > 0 && spf <= 5760) ? spf : 240;
    g_core_opus_dec = opus_multistream_decoder_create(
        sample_rate > 0 ? sample_rate : 48000,
        g_core_opus_ch,
        1,
        g_core_opus_ch == 2 ? 1 : 0,
        mapping,
        &err
    );
    if (err != OPUS_OK && g_core_opus_dec) {
        opus_multistream_decoder_destroy(g_core_opus_dec);
        g_core_opus_dec = NULL;
    }
#else
    (void)sample_rate; (void)channels; (void)spf;
#endif
}

int fd_win_core_audio_decode(const uint8_t *opus_data, int opus_len, int16_t *out_pcm, int max_frame_samples) {
#ifdef FD_HAS_OPUS
    if (!g_core_opus_dec || !out_pcm || max_frame_samples <= 0) return 0;
    const unsigned char *in_ptr = (opus_data && opus_len > 0) ? (const unsigned char *)opus_data : NULL;
    int in_len = in_ptr ? opus_len : 0;
    int decoded = opus_multistream_decode(
        g_core_opus_dec,
        in_ptr,
        in_len,
        out_pcm,
        max_frame_samples,
        0
    );
    return (decoded > 0) ? (decoded * g_core_opus_ch) : 0;
#else
    (void)opus_data; (void)opus_len; (void)out_pcm; (void)max_frame_samples;
    return 0;
#endif
}

void fd_win_core_audio_cleanup(void) {
#ifdef FD_HAS_OPUS
    if (g_core_opus_dec) {
        opus_multistream_decoder_destroy(g_core_opus_dec);
        g_core_opus_dec = NULL;
    }
#endif
}

bool fd_win_ml_get_rtt(uint32_t *rtt_ms, uint32_t *rtt_var_ms) {
    uint32_t r = 0, rv = 0;
    if (!LiGetEstimatedRttInfo(&r, &rv) || r == 0) {
        return false;
    }
    if (rtt_ms) *rtt_ms = r;
    if (rtt_var_ms) *rtt_var_ms = rv;
    return true;
}

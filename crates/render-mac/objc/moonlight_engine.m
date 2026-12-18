#import "fastdesk_mac_internal.h"
#import <VideoToolbox/VideoToolbox.h>
#include "Limelight.h"
#include <opus/opus_multistream.h>
#import <AudioToolbox/AudioToolbox.h>
#import <mach/mach_time.h>
#import <os/lock.h>
#include <pthread.h>
#include <stdint.h>
#include <string.h>

static double ml_ticks_ms(uint64_t t) {
    static mach_timebase_info_data_t info = {0};
    if (info.denom == 0) mach_timebase_info(&info);
    return (double)t * (double)info.numer / (double)info.denom / 1e6;
}

// ================= GLOBAL SINGLE-SESSION MOONLIGHT ENGINE =================
// Limelight (`moonlight-common-c`) supports one active session per process.

static pthread_mutex_t g_ml_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t g_core_video_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t g_core_audio_lock = PTHREAD_MUTEX_INITIALIZER;
static os_unfair_lock g_layer_lock = OS_UNFAIR_LOCK_INIT;
static __weak id<FastDeskVideoTarget> g_view = nil;
static _Atomic bool g_running = false;
static _Atomic bool g_connected = false;
static _Atomic bool g_core_active = false;
static _Atomic uint32_t g_core_rtt_ms = 0;
static _Atomic uintptr_t g_core_input_cb_ptr = 0;
static _Atomic bool g_audio_muted = false;
static _Atomic uint64_t g_session_gen = 0;
static _Atomic uint64_t g_active_setup_gen = 0;
static _Atomic uint32_t g_vid_w = 0;
static _Atomic uint32_t g_vid_h = 0;
static _Atomic double g_dec_fps = 0.0;
static _Atomic double g_dec_frame_ms = 0.0;
static _Atomic double g_dec_mbps = 0.0;
static _Atomic double g_host_proc_ms = 0.0;
static _Atomic double g_rx_assemble_ms = 0.0;
static _Atomic double g_loss_pct = 0.0;
static char g_status_text[128] = "待连接";
static char g_codec_label[64] = "HEVC 10-bit 4:4:4";

static int g_video_format = 0;
static CMVideoFormatDescriptionRef g_fmt_desc = NULL;
static _Atomic bool g_first_idr_shown = false;
static _Atomic uint64_t g_last_frame_tick = 0;
static uint64_t g_stat_win_tick = 0;
static uint64_t g_loss_win_tick = 0;
static int g_stat_frames = 0;
static uint64_t g_stat_bytes = 0;
static int g_last_frame_num = -1;
static uint64_t g_loss_rx_frames = 0;
static uint64_t g_loss_drop_frames = 0;

// Persistent VPS/SPS/PPS storage for IDR format description rebuild
static NSMutableArray<NSData *> *g_vps_list = nil;
static NSMutableArray<NSData *> *g_sps_list = nil;
static NSMutableArray<NSData *> *g_pps_list = nil;

extern bool fd_metal_render_pixel_buffer_offscreen(CVPixelBufferRef pb, int outW, int outH,
                                                   double *outR, double *outG, double *outB);

typedef struct {
    uint64_t setupGen;
    uint32_t frameId;
    uint64_t ptsUs;
    bool isIDR;
} FdLiveVtFrameCtx;

static pthread_mutex_t g_live_vt_lock = PTHREAD_MUTEX_INITIALIZER;
static VTDecompressionSessionRef g_live_vt_session = NULL;
static CMVideoFormatDescriptionRef g_live_vt_fmt = NULL;
static _Atomic bool g_live_vt_failed = false;
static _Atomic bool g_live_vt_need_idr = false;
static _Atomic uint32_t g_live_vt_consec_err = 0;

static pthread_mutex_t g_fb_stats_lock = PTHREAD_MUTEX_INITIALIZER;
static double g_fb_dts[120];
static int g_fb_dt_count = 0;
static int g_fb_dt_write = 0;
static _Atomic double g_fb_p99_ms = 0.0;
static _Atomic double g_fb_low1_fps = 0.0;

static int fd_engine_cmp_dbl(const void *a, const void *b) {
    double da = *(const double *)a;
    double db = *(const double *)b;
    return (da > db) - (da < db);
}

// Audio state (Opus -> CoreAudio AudioQueue)
#define AUDIO_NUM_BUFFERS 12
static OpusMSDecoder *g_opus = NULL;
static AudioQueueRef g_audio_q = NULL;
static AudioQueueBufferRef g_audio_bufs[AUDIO_NUM_BUFFERS];
static _Atomic int g_audio_buf_busy[AUDIO_NUM_BUFFERS];
static int g_audio_channels = 2;
static int g_audio_samples_per_frame = 240;

static void set_status(const char *msg) {
    pthread_mutex_lock(&g_ml_lock);
    snprintf(g_status_text, sizeof(g_status_text), "%s", msg ? msg : "");
    pthread_mutex_unlock(&g_ml_lock);
}

static void set_codec_label(int videoFormat) {
    const char *lbl = "H.264";
    if (videoFormat == VIDEO_FORMAT_H265_REXT10_444) lbl = "HEVC 10-bit 4:4:4";
    else if (videoFormat == VIDEO_FORMAT_H265_REXT8_444) lbl = "HEVC 8-bit 4:4:4";
    else if (videoFormat == VIDEO_FORMAT_H265_MAIN10) lbl = "HEVC 10-bit 4:2:0";
    else if (videoFormat == VIDEO_FORMAT_H265) lbl = "HEVC 8-bit 4:2:0";
    else if (videoFormat == VIDEO_FORMAT_AV1_MAIN10) lbl = "AV1 10-bit";
    else if (videoFormat == VIDEO_FORMAT_AV1_MAIN8) lbl = "AV1 8-bit";
    else if (videoFormat == VIDEO_FORMAT_H264_HIGH8_444) lbl = "H.264 4:4:4";
    pthread_mutex_lock(&g_ml_lock);
    snprintf(g_codec_label, sizeof(g_codec_label), "%s", lbl);
    pthread_mutex_unlock(&g_ml_lock);
}

// ================= ANNEX-B NAL SPLITTER =================

static uint8_t *g_pic_scratch = NULL;
static size_t g_pic_scratch_cap = 0;
static _Atomic bool g_layer_recreating = false;

static size_t find_start_code(const uint8_t *buf, size_t len, size_t from, size_t *sc_len) {
    size_t i = from;
    while (i + 3 <= len) {
        const uint8_t *z = (const uint8_t *)memchr(buf + i, 0, len - i - 2);
        if (!z) break;
        i = (size_t)(z - buf);
        if (buf[i + 1] == 0) {
            if (buf[i + 2] == 1) {
                *sc_len = 3;
                return i;
            }
            if (i + 4 <= len && buf[i + 2] == 0 && buf[i + 3] == 1) {
                *sc_len = 4;
                return i;
            }
        }
        i++;
    }
    *sc_len = 0;
    return len;
}

static void extract_nals(const uint8_t *data, size_t len, void (^onNal)(const uint8_t *nal, size_t nalLen)) {
    size_t scLen = 0;
    size_t pos = find_start_code(data, len, 0, &scLen);
    if (scLen == 0) {
        if (len > 0) onNal(data, len);
        return;
    }
    while (pos < len) {
        size_t nalStart = pos + scLen;
        size_t nextScLen = 0;
        size_t nextPos = find_start_code(data, len, nalStart, &nextScLen);
        if (nextPos > nalStart) {
            onNal(data + nalStart, nextPos - nalStart);
        }
        if (nextScLen == 0) break;
        pos = nextPos;
        scLen = nextScLen;
    }
}

// ================= VIDEO DECODER CALLBACKS =================

static void fd_destroy_live_vt_session(void) {
    VTDecompressionSessionRef sess = NULL;
    CMVideoFormatDescriptionRef fmt = NULL;
    pthread_mutex_lock(&g_live_vt_lock);
    sess = g_live_vt_session;
    fmt = g_live_vt_fmt;
    g_live_vt_session = NULL;
    g_live_vt_fmt = NULL;
    pthread_mutex_unlock(&g_live_vt_lock);
    if (sess) {
        VTDecompressionSessionWaitForAsynchronousFrames(sess);
        VTDecompressionSessionInvalidate(sess);
        CFRelease(sess);
    }
    if (fmt) CFRelease(fmt);
}

static void fd_live_vt_cb(void *decompressionOutputRefCon,
                          void *sourceFrameRefCon,
                          OSStatus status,
                          VTDecodeInfoFlags infoFlags,
                          CVImageBufferRef imageBuffer,
                          CMTime pts,
                          CMTime duration) {
    (void)decompressionOutputRefCon; (void)infoFlags; (void)pts; (void)duration;
    FdLiveVtFrameCtx *fctx = (FdLiveVtFrameCtx *)sourceFrameRefCon;
    if (!fctx) return;
    uint64_t setupGen = fctx->setupGen;
    uint32_t frameId = fctx->frameId;
    uint64_t ptsUs = fctx->ptsUs;
    bool isIDR = fctx->isIDR;
    free(fctx);

    if (atomic_load(&g_session_gen) != setupGen || !atomic_load(&g_running)) {
        return;
    }
    if (status != noErr || !imageBuffer) {
        uint32_t errs = atomic_fetch_add(&g_live_vt_consec_err, 1) + 1;
        if (isIDR || errs >= 3) {
            atomic_store(&g_live_vt_need_idr, true);
        }
        return;
    }
    atomic_store(&g_live_vt_consec_err, 0);

    id<FastDeskVideoTarget> v = g_view;
    if (!v || ![v respondsToSelector:@selector(enqueueDecodedPixelBuffer:frameId:ptsUs:)]) {
        return;
    }
    BOOL accepted = [v enqueueDecodedPixelBuffer:imageBuffer frameId:frameId ptsUs:ptsUs];
    if (!accepted) {
        atomic_store(&g_live_vt_failed, true);
        atomic_store(&g_live_vt_need_idr, true);
        return;
    }
    if (isIDR && !atomic_exchange(&g_first_idr_shown, true)) {
        [v setLiveVideoActive:YES width:atomic_load(&g_vid_w) height:atomic_load(&g_vid_h)];
    }
}

static OSType fd_preferred_cv_pixfmt(int videoFormat) {
    if (videoFormat == VIDEO_FORMAT_H265_REXT10_444) {
        return kCVPixelFormatType_444YpCbCr10BiPlanarFullRange;
    }
    if (videoFormat == VIDEO_FORMAT_H265_REXT8_444 || videoFormat == VIDEO_FORMAT_H264_HIGH8_444) {
        return kCVPixelFormatType_444YpCbCr8BiPlanarFullRange;
    }
    if (videoFormat == VIDEO_FORMAT_H265_MAIN10) {
        return kCVPixelFormatType_420YpCbCr10BiPlanarFullRange;
    }
    return kCVPixelFormatType_420YpCbCr8BiPlanarFullRange;
}

static VTDecompressionSessionRef fd_ensure_live_vt_session(CMVideoFormatDescriptionRef fmt) {
    if (!fmt) return NULL;
    pthread_mutex_lock(&g_live_vt_lock);
    if (g_live_vt_session && g_live_vt_fmt && CFEqual(g_live_vt_fmt, fmt)) {
        VTDecompressionSessionRef ret = (VTDecompressionSessionRef)CFRetain(g_live_vt_session);
        pthread_mutex_unlock(&g_live_vt_lock);
        return ret;
    }
    VTDecompressionSessionRef oldSess = g_live_vt_session;
    CMVideoFormatDescriptionRef oldFmt = g_live_vt_fmt;
    g_live_vt_session = NULL;
    g_live_vt_fmt = NULL;
    pthread_mutex_unlock(&g_live_vt_lock);

    if (oldSess) {
        VTDecompressionSessionWaitForAsynchronousFrames(oldSess);
        VTDecompressionSessionInvalidate(oldSess);
        CFRelease(oldSess);
    }
    if (oldFmt) CFRelease(oldFmt);

    OSType candidates[2] = { fd_preferred_cv_pixfmt(g_video_format), kCVPixelFormatType_32BGRA };
    VTDecompressionSessionRef created = NULL;
    NSDictionary *decSpec = @{ (id)kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder: @YES };
    VTDecompressionOutputCallbackRecord rec = { fd_live_vt_cb, NULL };
    for (int i = 0; i < 2; i++) {
        NSDictionary *destAttrs = @{
            (id)kCVPixelBufferPixelFormatTypeKey: @(candidates[i]),
            (id)kCVPixelBufferMetalCompatibilityKey: @YES,
            (id)kCVPixelBufferIOSurfacePropertiesKey: @{},
        };
        OSStatus st = VTDecompressionSessionCreate(
            kCFAllocatorDefault, fmt, (__bridge CFDictionaryRef)decSpec,
            (__bridge CFDictionaryRef)destAttrs, &rec, &created);
        if (st == noErr && created) {
            VTSessionSetProperty(created, kVTDecompressionPropertyKey_RealTime, kCFBooleanTrue);
            break;
        }
        if (created) { CFRelease(created); created = NULL; }
    }
    if (!created) return NULL;

    pthread_mutex_lock(&g_live_vt_lock);
    if (!g_live_vt_session) {
        g_live_vt_session = created;
        g_live_vt_fmt = (CMVideoFormatDescriptionRef)CFRetain(fmt);
        VTDecompressionSessionRef ret = (VTDecompressionSessionRef)CFRetain(g_live_vt_session);
        pthread_mutex_unlock(&g_live_vt_lock);
        return ret;
    }
    VTDecompressionSessionRef ret = (VTDecompressionSessionRef)CFRetain(g_live_vt_session);
    pthread_mutex_unlock(&g_live_vt_lock);
    VTDecompressionSessionInvalidate(created);
    CFRelease(created);
    return ret;
}

static int ml_dr_setup(int videoFormat, int width, int height, int redrawRate, void *context, int drFlags) {
    (void)redrawRate; (void)context; (void)drFlags;
    g_video_format = videoFormat;
    atomic_store(&g_vid_w, (uint32_t)width);
    atomic_store(&g_vid_h, (uint32_t)height);
    set_codec_label(videoFormat);

    fd_destroy_live_vt_session();
    if (g_fmt_desc) { CFRelease(g_fmt_desc); g_fmt_desc = NULL; }
    uint64_t setupGen = atomic_load(&g_session_gen);
    atomic_store(&g_active_setup_gen, setupGen);
    atomic_store(&g_first_idr_shown, false);
    atomic_store(&g_layer_recreating, false);
    atomic_store(&g_live_vt_failed, false);
    atomic_store(&g_live_vt_need_idr, false);
    atomic_store(&g_live_vt_consec_err, 0);
    pthread_mutex_lock(&g_fb_stats_lock);
    g_fb_dt_count = 0;
    g_fb_dt_write = 0;
    pthread_mutex_unlock(&g_fb_stats_lock);
    atomic_store(&g_fb_p99_ms, 0.0);
    atomic_store(&g_fb_low1_fps, 0.0);
    g_vps_list = [NSMutableArray array];
    g_sps_list = [NSMutableArray array];
    g_pps_list = [NSMutableArray array];
    uint64_t initTick = mach_absolute_time();
    atomic_store(&g_last_frame_tick, initTick);
    g_stat_win_tick = initTick;
    g_loss_win_tick = initTick;
    g_stat_frames = 0;
    g_stat_bytes = 0;
    g_last_frame_num = -1;
    g_loss_rx_frames = 0;
    g_loss_drop_frames = 0;
    atomic_store(&g_host_proc_ms, 0.0);
    atomic_store(&g_rx_assemble_ms, 0.0);
    atomic_store(&g_loss_pct, 0.0);

    fprintf(stderr, "[FastDesk] ml_dr_setup: format=0x%x %dx%d @ %dHz\n",
            videoFormat, width, height, redrawRate);

    id<FastDeskVideoTarget> v = g_view;
    if (v) {
        dispatch_async(dispatch_get_main_queue(), ^{
            os_unfair_lock_lock(&g_layer_lock);
            bool still_pending = (atomic_load(&g_session_gen) == setupGen) && !atomic_load(&g_first_idr_shown);
            if (still_pending) {
                AVSampleBufferDisplayLayer *layer = [v videoDisplayLayer];
                [layer flushAndRemoveImage];
            }
            os_unfair_lock_unlock(&g_layer_lock);
            if (still_pending) {
                [v setLiveVideoActive:NO width:(uint32_t)width height:(uint32_t)height];
            }
        });
    }
    return 0;
}

static void ml_dr_cleanup(void) {
    fd_destroy_live_vt_session();
    if (g_fmt_desc) { CFRelease(g_fmt_desc); g_fmt_desc = NULL; }
    uint64_t mySetupGen = atomic_load(&g_active_setup_gen);
    atomic_store(&g_first_idr_shown, false);
    atomic_store(&g_layer_recreating, false);
    atomic_store(&g_live_vt_failed, false);
    atomic_store(&g_live_vt_need_idr, false);
    g_vps_list = nil;
    g_sps_list = nil;
    g_pps_list = nil;
    free(g_pic_scratch);
    g_pic_scratch = NULL;
    g_pic_scratch_cap = 0;
    atomic_store(&g_layer_recreating, false);
    id<FastDeskVideoTarget> v = g_view;
    if (v) {
        dispatch_async(dispatch_get_main_queue(), ^{
            os_unfair_lock_lock(&g_layer_lock);
            // Never flush a newer session's freshly enqueued IDR during hot-restart
            bool should_flush = (atomic_load(&g_session_gen) == mySetupGen) && !atomic_load(&g_first_idr_shown);
            if (should_flush) {
                [[v videoDisplayLayer] flushAndRemoveImage];
                if ([v respondsToSelector:@selector(resetMetalVideoQueue)]) {
                    [v resetMetalVideoQueue];
                }
            }
            os_unfair_lock_unlock(&g_layer_lock);
            if (should_flush) {
                [v setLiveVideoActive:NO width:0 height:0];
            }
        });
    }
}

static bool rebuild_format_description(void) {
    if (g_fmt_desc) { CFRelease(g_fmt_desc); g_fmt_desc = NULL; }

    NSMutableArray<NSData *> *all = [NSMutableArray array];
    if (g_video_format & VIDEO_FORMAT_MASK_H265) {
        [all addObjectsFromArray:g_vps_list];
        [all addObjectsFromArray:g_sps_list];
        [all addObjectsFromArray:g_pps_list];
    } else {
        [all addObjectsFromArray:g_sps_list];
        [all addObjectsFromArray:g_pps_list];
    }
    if (all.count == 0) return false;

    const uint8_t **ptrs = malloc(sizeof(uint8_t *) * all.count);
    size_t *sizes = malloc(sizeof(size_t) * all.count);
    for (NSUInteger i = 0; i < all.count; i++) {
        ptrs[i] = (const uint8_t *)all[i].bytes;
        sizes[i] = all[i].length;
    }

    OSStatus st = noErr;
    if (g_video_format & VIDEO_FORMAT_MASK_H265) {
        st = CMVideoFormatDescriptionCreateFromHEVCParameterSets(
            kCFAllocatorDefault, all.count, ptrs, sizes, 4, NULL, &g_fmt_desc);
    } else {
        st = CMVideoFormatDescriptionCreateFromH264ParameterSets(
            kCFAllocatorDefault, all.count, ptrs, sizes, 4, &g_fmt_desc);
    }
    free(ptrs);
    free(sizes);
    if (st != noErr || g_fmt_desc == NULL) {
        fprintf(stderr, "[FastDesk] rebuild_format_description FAILED: OSStatus=%d (vps=%lu sps=%lu pps=%lu)\n",
                (int)st, (unsigned long)g_vps_list.count, (unsigned long)g_sps_list.count, (unsigned long)g_pps_list.count);
        return false;
    }
    CMVideoDimensions dims = CMVideoFormatDescriptionGetDimensions(g_fmt_desc);
    if (dims.width > 0 && dims.height > 0) {
        uint32_t oldW = atomic_exchange(&g_vid_w, (uint32_t)dims.width);
        uint32_t oldH = atomic_exchange(&g_vid_h, (uint32_t)dims.height);
        if ((oldW != (uint32_t)dims.width || oldH != (uint32_t)dims.height) && atomic_load(&g_first_idr_shown)) {
            id<FastDeskVideoTarget> v = g_view;
            if (v) {
                [v setLiveVideoActive:YES width:(uint32_t)dims.width height:(uint32_t)dims.height];
            }
        }
    }
    fprintf(stderr, "[FastDesk] format description ready: %dx%d (vps=%lu sps=%lu pps=%lu)\n",
            dims.width, dims.height,
            (unsigned long)g_vps_list.count, (unsigned long)g_sps_list.count, (unsigned long)g_pps_list.count);
    return true;
}

static int ml_dr_submit_decode_unit(PDECODE_UNIT du) {
    @autoreleasepool {
        if (!du || !atomic_load(&g_running)) return DR_OK;

        id<FastDeskVideoTarget> v = g_view;
        if (!v) return DR_OK;
        AVSampleBufferDisplayLayer *layer = [v videoDisplayLayer];
        if (!layer) return DR_OK;

        if (atomic_load(&g_layer_recreating)) {
            return DR_NEED_IDR;
        }
        if (layer.status == AVQueuedSampleBufferRenderingStatusFailed) {
            fprintf(stderr, "[FastDesk] AVSampleBufferDisplayLayer FAILED: %s — scheduling async layer recreate\n",
                    layer.error.localizedDescription.UTF8String ?: "unknown");
            bool expected = false;
            if (atomic_compare_exchange_strong(&g_layer_recreating, &expected, true)) {
                dispatch_async(dispatch_get_main_queue(), ^{
                    os_unfair_lock_lock(&g_layer_lock);
                    (void)[v recreateVideoDisplayLayer];
                    os_unfair_lock_unlock(&g_layer_lock);
                    atomic_store(&g_first_idr_shown, false);
                    atomic_store(&g_layer_recreating, false);
                });
            }
            if (g_fmt_desc) { CFRelease(g_fmt_desc); g_fmt_desc = NULL; }
            atomic_store(&g_first_idr_shown, false);
            return DR_NEED_IDR;
        }
        if (@available(macOS 11.0, *)) {
            if (layer.requiresFlushToResumeDecoding) {
                os_unfair_lock_lock(&g_layer_lock);
                [layer flush];
                os_unfair_lock_unlock(&g_layer_lock);
                atomic_store(&g_first_idr_shown, false);
                return DR_NEED_IDR;
            }
        }

        BOOL isIDR = (du->frameType == FRAME_TYPE_IDR);
        NSMutableArray<NSData *> *stagedVps = isIDR ? [NSMutableArray array] : nil;
        NSMutableArray<NSData *> *stagedSps = isIDR ? [NSMutableArray array] : nil;
        NSMutableArray<NSData *> *stagedPps = isIDR ? [NSMutableArray array] : nil;

        void (^addUnique)(NSMutableArray<NSData *> *, const uint8_t *, size_t) =
            ^(NSMutableArray<NSData *> *arr, const uint8_t *nal, size_t nlen) {
                if (!arr) return;
                NSData *d = [NSData dataWithBytes:nal length:nlen];
                if (![arr containsObject:d]) {
                    [arr addObject:d];
                }
            };

        // Concatenate PICDATA chunks into reusable scratch buffer (zero per-frame heap alloc for raw Annex-B)
        size_t needPic = (size_t)du->fullLength + 16;
        if (needPic > g_pic_scratch_cap) {
            size_t newCap = needPic < (256 * 1024) ? (256 * 1024) : (needPic + (needPic / 4));
            uint8_t *grown = (uint8_t *)realloc(g_pic_scratch, newCap);
            if (!grown) return DR_OK;
            g_pic_scratch = grown;
            g_pic_scratch_cap = newCap;
        }
        size_t picLen = 0;
        for (PLENTRY e = du->bufferList; e != NULL; e = e->next) {
            const uint8_t *buf = (const uint8_t *)e->data;
            size_t len = (size_t)e->length;
            if (len == 0) continue;
            if (e->bufferType == BUFFER_TYPE_VPS) {
                extract_nals(buf, len, ^(const uint8_t *nal, size_t nlen) {
                    addUnique(isIDR ? stagedVps : g_vps_list, nal, nlen);
                });
            } else if (e->bufferType == BUFFER_TYPE_SPS) {
                extract_nals(buf, len, ^(const uint8_t *nal, size_t nlen) {
                    addUnique(isIDR ? stagedSps : g_sps_list, nal, nlen);
                });
            } else if (e->bufferType == BUFFER_TYPE_PPS) {
                extract_nals(buf, len, ^(const uint8_t *nal, size_t nlen) {
                    addUnique(isIDR ? stagedPps : g_pps_list, nal, nlen);
                });
            } else if (e->bufferType == BUFFER_TYPE_PICDATA) {
                if (picLen + len > g_pic_scratch_cap) {
                    size_t newCap = picLen + len + 65536;
                    uint8_t *grown = (uint8_t *)realloc(g_pic_scratch, newCap);
                    if (!grown) return DR_OK;
                    g_pic_scratch = grown;
                    g_pic_scratch_cap = newCap;
                }
                memcpy(g_pic_scratch + picLen, buf, len);
                picLen += len;
            }
        }

        // Convert assembled Annex-B picture bitstream directly into a single malloc'd HVCC/AVCC buffer
        // (transferred with zero extra memcpy to CMBlockBuffer via kCFAllocatorMalloc).
        __block size_t outCap = picLen + 128;
        __block uint8_t *mem = (uint8_t *)malloc(outCap);
        if (!mem) return DR_OK;
        __block size_t dataLen = 0;
        __block int nalCount = 0;
        __block bool allocFailed = false;
        if (picLen > 0) {
            extract_nals(g_pic_scratch, picLen, ^(const uint8_t *nal, size_t nlen) {
                if (nlen == 0 || allocFailed) return;
                if ((g_video_format & VIDEO_FORMAT_MASK_H265) && nlen > 1) {
                    uint8_t nalType = (nal[0] >> 1) & 0x3F;
                    if (nalType == 32) { if (isIDR) addUnique(stagedVps, nal, nlen); return; }
                    if (nalType == 33) { if (isIDR) addUnique(stagedSps, nal, nlen); return; }
                    if (nalType == 34) { if (isIDR) addUnique(stagedPps, nal, nlen); return; }
                    if (nalType == 35) { return; } // Skip AUD
                } else if ((g_video_format & VIDEO_FORMAT_MASK_H264) && nlen > 1) {
                    uint8_t nalType = nal[0] & 0x1F;
                    if (nalType == 7) { if (isIDR) addUnique(stagedSps, nal, nlen); return; }
                    if (nalType == 8) { if (isIDR) addUnique(stagedPps, nal, nlen); return; }
                    if (nalType == 9) { return; } // Skip AUD
                }
                if (dataLen + 4 + nlen > outCap) {
                    size_t nextCap = dataLen + 4 + nlen + 4096;
                    uint8_t *grown = (uint8_t *)realloc(mem, nextCap);
                    if (!grown) { allocFailed = true; return; }
                    mem = grown;
                    outCap = nextCap;
                }
                uint32_t beLen = CFSwapInt32HostToBig((uint32_t)nlen);
                memcpy(mem + dataLen, &beLen, 4);
                memcpy(mem + dataLen + 4, nal, nlen);
                dataLen += 4 + nlen;
                nalCount++;
            });
        }
        if (allocFailed) {
            free(mem);
            return DR_OK;
        }

        if (isIDR) {
            // Only rebuild g_fmt_desc when parameter sets actually changed (or not yet built);
            // avoids tearing down VideoToolbox sessions on identical periodic/recovery IDRs!
            BOOL gotNewPs = (stagedSps.count > 0 && stagedPps.count > 0) &&
                            (!(g_video_format & VIDEO_FORMAT_MASK_H265) || stagedVps.count > 0);
            if (gotNewPs) {
                BOOL samePs = (g_fmt_desc != NULL) &&
                              [stagedVps isEqualToArray:g_vps_list] &&
                              [stagedSps isEqualToArray:g_sps_list] &&
                              [stagedPps isEqualToArray:g_pps_list];
                if (!samePs) {
                    g_vps_list = stagedVps;
                    g_sps_list = stagedSps;
                    g_pps_list = stagedPps;
                    if (!rebuild_format_description()) {
                        free(mem);
                        return DR_NEED_IDR;
                    }
                }
            } else if (!g_fmt_desc && !rebuild_format_description()) {
                free(mem);
                return DR_NEED_IDR;
            }
        }
        if (!g_fmt_desc) {
            free(mem);
            return DR_NEED_IDR;
        }
        if (dataLen == 0) {
            free(mem);
            return isIDR ? DR_NEED_IDR : DR_OK;
        }

        CMBlockBufferRef blockBuf = NULL;
        OSStatus st = CMBlockBufferCreateWithMemoryBlock(
            kCFAllocatorDefault, mem, dataLen, kCFAllocatorMalloc,
            NULL, 0, dataLen, 0, &blockBuf);
        if (st != kCMBlockBufferNoErr || !blockBuf) {
            free(mem);
            return DR_OK;
        }

        CMSampleTimingInfo timing = {
            .duration = kCMTimeInvalid,
            .presentationTimeStamp = CMTimeMake((int64_t)du->presentationTimeUs, 1000000),
            .decodeTimeStamp = kCMTimeInvalid,
        };
        CMSampleBufferRef sbuf = NULL;
        const size_t sampleSizes[1] = { dataLen };
        st = CMSampleBufferCreateReady(
            kCFAllocatorDefault, blockBuf, g_fmt_desc, 1, 1, &timing, 1, sampleSizes, &sbuf);
        CFRelease(blockBuf);
        if (st != noErr || !sbuf) {
            fprintf(stderr, "[FastDesk] CMSampleBufferCreateReady failed: %d\n", (int)st);
            return DR_NEED_IDR;
        }

        CFArrayRef attachments = CMSampleBufferGetSampleAttachmentsArray(sbuf, true);
        if (attachments && CFArrayGetCount(attachments) > 0) {
            CFMutableDictionaryRef dict = (CFMutableDictionaryRef)CFArrayGetValueAtIndex(attachments, 0);
            CFDictionarySetValue(dict, kCMSampleAttachmentKey_DisplayImmediately, kCFBooleanTrue);
            CFDictionarySetValue(dict, kCMSampleAttachmentKey_DoNotDisplay, kCFBooleanFalse);
        }

        BOOL decodedByVtMetal = NO;
        BOOL tryVtMetal = !getenv("FASTDESK_DISABLE_VT_METAL") && !atomic_load(&g_live_vt_failed) &&
                          [v respondsToSelector:@selector(enqueueDecodedPixelBuffer:frameId:ptsUs:)] &&
                          [v respondsToSelector:@selector(resetMetalVideoQueue)];
        if (tryVtMetal) {
            VTDecompressionSessionRef vtSess = fd_ensure_live_vt_session(g_fmt_desc);
            if (vtSess) {
                FdLiveVtFrameCtx *fctx = (FdLiveVtFrameCtx *)malloc(sizeof(FdLiveVtFrameCtx));
                if (fctx) {
                    fctx->setupGen = atomic_load(&g_session_gen);
                    fctx->frameId = (uint32_t)du->frameNumber;
                    fctx->ptsUs = (uint64_t)du->presentationTimeUs;
                    fctx->isIDR = isIDR ? true : false;
                    VTDecodeFrameFlags flags = kVTDecodeFrame_EnableAsynchronousDecompression | kVTDecodeFrame_1xRealTimePlayback;
                    VTDecodeInfoFlags outFlags = 0;
                    OSStatus dst = VTDecompressionSessionDecodeFrame(vtSess, sbuf, flags, fctx, &outFlags);
                    if (dst == noErr) {
                        decodedByVtMetal = YES;
                    } else {
                        free(fctx);
                        atomic_store(&g_live_vt_failed, true);
                        fprintf(stderr, "[FastDesk] VTDecompressionSessionDecodeFrame failed (%d), falling back to AVSBDL\n", (int)dst);
                    }
                }
                CFRelease(vtSess);
            }
        }

        if (!decodedByVtMetal) {
            // Fallback path: enqueue directly into AVSampleBufferDisplayLayer
            os_unfair_lock_lock(&g_layer_lock);
            if (layer.status != AVQueuedSampleBufferRenderingStatusFailed && ![layer isReadyForMoreMediaData]) {
                for (int waitIter = 0; waitIter < 4 && ![layer isReadyForMoreMediaData]; waitIter++) {
                    os_unfair_lock_unlock(&g_layer_lock);
                    usleep(500);
                    os_unfair_lock_lock(&g_layer_lock);
                }
            }
            if (layer.status == AVQueuedSampleBufferRenderingStatusFailed || ![layer isReadyForMoreMediaData]) {
                [layer flush];
                if (!isIDR) {
                    os_unfair_lock_unlock(&g_layer_lock);
                    CFRelease(sbuf);
                    return DR_NEED_IDR;
                }
            }
            [layer enqueueSampleBuffer:sbuf];
            bool idr_became_live = false;
            if (isIDR && layer.status != AVQueuedSampleBufferRenderingStatusFailed) {
                if (!atomic_load(&g_first_idr_shown)) {
                    atomic_store(&g_first_idr_shown, true);
                    idr_became_live = true;
                }
            }
            os_unfair_lock_unlock(&g_layer_lock);
            if (isIDR) {
                fprintf(stderr, "[FastDesk] IDR #%d enqueued: %zu bytes (%d NALs), layer.status=%ld err=%s\n",
                        du->frameNumber, dataLen, nalCount, (long)layer.status,
                        layer.error ? layer.error.localizedDescription.UTF8String : "none");
                if (layer.status == AVQueuedSampleBufferRenderingStatusFailed) {
                    CFRelease(sbuf);
                    return DR_NEED_IDR;
                }
                if (idr_became_live) {
                    [v setLiveVideoActive:YES width:atomic_load(&g_vid_w) height:atomic_load(&g_vid_h)];
                }
            }
        } else if (isIDR) {
            fprintf(stderr, "[FastDesk] IDR #%d -> VT+Metal VSync (%zu bytes, %d NALs)\n",
                    du->frameNumber, dataLen, nalCount);
        }
        CFRelease(sbuf);
        if (atomic_exchange(&g_live_vt_need_idr, false)) {
            return DR_NEED_IDR;
        }

        // Update real decoded FPS, frame interval ms, bitrate Mbps, host encode latency,
        // frame receive/reassembly ms, and frame-gap loss %.
        uint64_t now = mach_absolute_time();
        double dt = ml_ticks_ms(now - atomic_load(&g_last_frame_tick));
        atomic_store(&g_last_frame_tick, now);
        if (dt > 0.2 && dt < 250.0) {
            double prev = atomic_load(&g_dec_frame_ms);
            atomic_store(&g_dec_frame_ms, prev > 0.0 ? (prev * 0.85 + dt * 0.15) : dt);
            if (dt <= 120.0) {
                pthread_mutex_lock(&g_fb_stats_lock);
                g_fb_dts[g_fb_dt_write] = dt;
                g_fb_dt_write = (g_fb_dt_write + 1) % 120;
                if (g_fb_dt_count < 120) g_fb_dt_count++;
                int cnt = g_fb_dt_count;
                if (cnt >= 5) {
                    double sorted[120];
                    memcpy(sorted, g_fb_dts, (size_t)cnt * sizeof(double));
                    qsort(sorted, (size_t)cnt, sizeof(double), fd_engine_cmp_dbl);
                    int idx99 = (int)((cnt - 1) * 0.99);
                    if (idx99 < 0) idx99 = 0;
                    if (idx99 >= cnt) idx99 = cnt - 1;
                    double p99 = sorted[idx99];
                    atomic_store(&g_fb_p99_ms, p99);
                    if (p99 > 0.2) atomic_store(&g_fb_low1_fps, 1000.0 / p99);
                }
                pthread_mutex_unlock(&g_fb_stats_lock);
            }
        }
        if (du->frameHostProcessingLatency > 0) {
            double hms = (double)du->frameHostProcessingLatency / 10.0;
            if (hms > 0.0 && hms < 200.0) {
                double prevH = atomic_load(&g_host_proc_ms);
                atomic_store(&g_host_proc_ms, prevH > 0.0 ? (prevH * 0.85 + hms * 0.15) : hms);
            }
        }
        if (du->enqueueTimeUs >= du->receiveTimeUs && du->receiveTimeUs > 0) {
            double rms = (double)(du->enqueueTimeUs - du->receiveTimeUs) / 1000.0;
            if (rms >= 0.0 && rms < 200.0) {
                double prevR = atomic_load(&g_rx_assemble_ms);
                atomic_store(&g_rx_assemble_ms, prevR > 0.0 ? (prevR * 0.85 + rms * 0.15) : rms);
            }
        }
        if (g_last_frame_num >= 0 && du->frameNumber > g_last_frame_num) {
            int gap = du->frameNumber - g_last_frame_num;
            if (gap > 1 && gap < 120) {
                g_loss_drop_frames += (uint64_t)(gap - 1);
            }
        }
        g_last_frame_num = du->frameNumber;
        g_loss_rx_frames++;
        double lossWinMs = ml_ticks_ms(now - g_loss_win_tick);
        if (lossWinMs >= 1000.0) {
            uint64_t tot = g_loss_rx_frames + g_loss_drop_frames;
            double pct = (tot > 0) ? ((double)g_loss_drop_frames * 100.0 / (double)tot) : 0.0;
            atomic_store(&g_loss_pct, pct);
            g_loss_rx_frames = 0;
            g_loss_drop_frames = 0;
            g_loss_win_tick = now;
        }
        g_stat_frames++;
        g_stat_bytes += (uint64_t)du->fullLength;
        double winMs = ml_ticks_ms(now - g_stat_win_tick);
        if (winMs >= 500.0) {
            double instFps = g_stat_frames * 1000.0 / winMs;
            double instMbps = (g_stat_bytes * 8.0) / (winMs * 1000.0);
            double prevFps = atomic_load(&g_dec_fps);
            double prevMbps = atomic_load(&g_dec_mbps);
            atomic_store(&g_dec_fps, prevFps > 0.5 ? (prevFps * 0.45 + instFps * 0.55) : instFps);
            atomic_store(&g_dec_mbps, prevMbps > 0.1 ? (prevMbps * 0.55 + instMbps * 0.45) : instMbps);
            g_stat_frames = 0;
            g_stat_bytes = 0;
            g_stat_win_tick = now;
        }
        return DR_OK;
    }
}

// ================= AUDIO CALLBACKS (OPUS -> COREAUDIO) =================

static void audio_queue_cb(void *inUserData, AudioQueueRef inAQ, AudioQueueBufferRef inBuffer) {
    (void)inUserData; (void)inAQ;
    for (int i = 0; i < AUDIO_NUM_BUFFERS; i++) {
        if (g_audio_bufs[i] == inBuffer) {
            atomic_store(&g_audio_buf_busy[i], 0);
            break;
        }
    }
}

static void ml_ar_cleanup(void);

static bool g_audio_started = false;
static int g_audio_primed_count = 0;

static int ml_ar_init(int audioConfiguration, const POPUS_MULTISTREAM_CONFIGURATION opusConfig, void *context, int arFlags) {
    (void)audioConfiguration; (void)context; (void)arFlags;
    if (!opusConfig || opusConfig->channelCount <= 0 || opusConfig->channelCount > 8 ||
        opusConfig->samplesPerFrame <= 0 || opusConfig->samplesPerFrame > 5760 ||
        opusConfig->sampleRate <= 0) {
        return -1;
    }
    ml_ar_cleanup();
    int err = 0;
    g_audio_channels = opusConfig->channelCount;
    g_audio_samples_per_frame = opusConfig->samplesPerFrame;
    g_audio_started = false;
    g_audio_primed_count = 0;
    g_opus = opus_multistream_decoder_create(
        opusConfig->sampleRate,
        opusConfig->channelCount,
        opusConfig->streams,
        opusConfig->coupledStreams,
        opusConfig->mapping,
        &err);
    if (!g_opus || err != OPUS_OK) return -1;

    AudioStreamBasicDescription asbd = {0};
    asbd.mSampleRate = opusConfig->sampleRate;
    asbd.mFormatID = kAudioFormatLinearPCM;
    asbd.mFormatFlags = kLinearPCMFormatFlagIsSignedInteger | kLinearPCMFormatFlagIsPacked;
    asbd.mFramesPerPacket = 1;
    asbd.mChannelsPerFrame = (UInt32)opusConfig->channelCount;
    asbd.mBitsPerChannel = 16;
    asbd.mBytesPerFrame = (UInt32)(opusConfig->channelCount * sizeof(int16_t));
    asbd.mBytesPerPacket = asbd.mBytesPerFrame;

    if (AudioQueueNewOutput(&asbd, audio_queue_cb, NULL, NULL, NULL, 0, &g_audio_q) != noErr) {
        opus_multistream_decoder_destroy(g_opus);
        g_opus = NULL;
        return -1;
    }

    UInt32 bufBytes = (UInt32)(opusConfig->samplesPerFrame * opusConfig->channelCount * sizeof(int16_t));
    for (int i = 0; i < AUDIO_NUM_BUFFERS; i++) {
        atomic_store(&g_audio_buf_busy[i], 0);
        g_audio_bufs[i] = NULL;
        if (AudioQueueAllocateBuffer(g_audio_q, bufBytes, &g_audio_bufs[i]) != noErr || !g_audio_bufs[i]) {
            ml_ar_cleanup();
            return -1;
        }
    }
    // Defer AudioQueueStart until 2 frames (~10ms) are primed to prevent startup underrun clicks.
    return 0;
}

static void ml_ar_cleanup(void) {
    g_audio_started = false;
    g_audio_primed_count = 0;
    if (g_audio_q) {
        AudioQueueStop(g_audio_q, true);
        AudioQueueDispose(g_audio_q, true);
        g_audio_q = NULL;
    }
    memset(g_audio_bufs, 0, sizeof(g_audio_bufs));
    for (int i = 0; i < AUDIO_NUM_BUFFERS; i++) {
        atomic_store(&g_audio_buf_busy[i], 0);
    }
    if (g_opus) {
        opus_multistream_decoder_destroy(g_opus);
        g_opus = NULL;
    }
}

static void ml_ar_decode_and_play(char *sampleData, int sampleLength) {
    if (!g_opus || !g_audio_q) return;
    // Allow NULL/0 packets through to libopus for native Packet Loss Concealment (PLC).
    const unsigned char *inPtr = (sampleData && sampleLength > 0) ? (const unsigned char *)sampleData : NULL;
    int inLen = inPtr ? sampleLength : 0;

    int slot = -1;
    for (int i = 0; i < AUDIO_NUM_BUFFERS; i++) {
        int expected = 0;
        if (atomic_compare_exchange_strong(&g_audio_buf_busy[i], &expected, 1)) {
            slot = i;
            break;
        }
    }
    if (slot < 0) {
        // Queue full: still decode into a discard buffer so libopus predictor state stays synchronized!
        int16_t discardPcm[5760 * 2];
        if (g_audio_samples_per_frame * g_audio_channels <= (int)(sizeof(discardPcm) / sizeof(discardPcm[0]))) {
            (void)opus_multistream_decode(g_opus, inPtr, inLen, discardPcm, g_audio_samples_per_frame, 0);
        }
        return;
    }

    AudioQueueBufferRef buf = g_audio_bufs[slot];
    if (!buf || !buf->mAudioData) {
        atomic_store(&g_audio_buf_busy[slot], 0);
        return;
    }
    int16_t *pcm = (int16_t *)buf->mAudioData;
    int decoded = opus_multistream_decode(
        g_opus, inPtr, inLen, pcm, g_audio_samples_per_frame, 0);
    if (decoded <= 0) {
        atomic_store(&g_audio_buf_busy[slot], 0);
        return;
    }
    UInt32 bytes = (UInt32)(decoded * g_audio_channels * (int)sizeof(int16_t));
    if (atomic_load(&g_audio_muted)) {
        memset(pcm, 0, bytes);
    }
    buf->mAudioDataByteSize = bytes;
    if (AudioQueueEnqueueBuffer(g_audio_q, buf, 0, NULL) != noErr) {
        atomic_store(&g_audio_buf_busy[slot], 0);
        return;
    }
    if (!g_audio_started) {
        g_audio_primed_count++;
        if (g_audio_primed_count >= 2) {
            if (AudioQueueStart(g_audio_q, NULL) == noErr) {
                g_audio_started = true;
            }
        }
    }
}

// ================= CONNECTION LISTENER CALLBACKS =================

// Exported globals from moonlight-common-c/src/Connection.c — overridden right after
// STAGE_RTSP_HANDSHAKE when streaming through a local P2P TunnelBridge with encrypted `rtspenc://`.
extern uint16_t VideoPortNumber;
extern uint16_t ControlPortNumber;
extern uint16_t AudioPortNumber;

static _Atomic uint16_t g_override_video_port = 0;
static _Atomic uint16_t g_override_control_port = 0;
static _Atomic uint16_t g_override_audio_port = 0;

static void ml_cl_stage_starting(int stage) {
    char buf[96];
    snprintf(buf, sizeof(buf), "连接中: %s", LiGetStageName(stage));
    set_status(buf);
}

static void ml_cl_stage_complete(int stage) {
    if (stage == STAGE_RTSP_HANDSHAKE) {
        uint16_t vp = atomic_load(&g_override_video_port);
        uint16_t cp = atomic_load(&g_override_control_port);
        uint16_t ap = atomic_load(&g_override_audio_port);
        if (vp != 0) VideoPortNumber = vp;
        if (cp != 0) ControlPortNumber = cp;
        if (ap != 0) AudioPortNumber = ap;
        if ((vp || cp || ap) && getenv("FASTDESK_ML_LOG")) {
            fprintf(stderr, "[FastDesk ML] P2P local UDP port remap: video=%u control=%u audio=%u\n",
                    VideoPortNumber, ControlPortNumber, AudioPortNumber);
        }
    }
}

static void ml_cl_stage_failed(int stage, int err) {
    char buf[120];
    snprintf(buf, sizeof(buf), "失败(%s: %d)", LiGetStageName(stage), err);
    fprintf(stderr, "[FastDesk ML] stage FAILED: %s (stage=%d err=%d)\n", LiGetStageName(stage), stage, err);
    set_status(buf);
    atomic_store(&g_connected, false);
}

static void ml_cl_connection_started(void) {
    atomic_store(&g_connected, true);
    set_status("UDP P2P 已连接");
}

static void ml_cl_connection_terminated(int err) {
    atomic_store(&g_connected, false);
    fprintf(stderr, "[FastDesk ML] connection terminated: err=%d\n", err);
    char buf[96];
    snprintf(buf, sizeof(buf), "连接已中断 (%d)", err);
    set_status(buf);
}

static void ml_cl_log(const char *fmt, ...) {
    if (!getenv("FASTDESK_ML_LOG")) return;
    va_list ap;
    va_start(ap, fmt);
    vfprintf(stderr, fmt, ap);
    va_end(ap);
}

// ================= PUBLIC ENGINE API =================

static dispatch_queue_t ml_lifecycle_queue(void) {
    static dispatch_queue_t q = NULL;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        q = dispatch_queue_create("com.fastdesk.ml.lifecycle", DISPATCH_QUEUE_SERIAL);
    });
    return q;
}

// Mutated strictly on ml_lifecycle_queue() so LiStartConnection and LiStopConnection
// are serialized 1:1 and never overlap or double-stop across threads.
static bool g_li_active = false;

static void fd_ml_stop_on_queue(void) {
    atomic_store(&g_running, false);
    atomic_store(&g_connected, false);
    bool was_core = atomic_exchange(&g_core_active, false);
    if (was_core) {
        atomic_store_explicit(&g_core_input_cb_ptr, 0, memory_order_release);
        pthread_mutex_lock(&g_core_video_lock);
        ml_dr_cleanup();
        pthread_mutex_unlock(&g_core_video_lock);
        pthread_mutex_lock(&g_core_audio_lock);
        ml_ar_cleanup();
        pthread_mutex_unlock(&g_core_audio_lock);
    }
    if (g_li_active) {
        LiInterruptConnection();
        LiStopConnection();
        g_li_active = false;
    }
    g_view = nil;
    set_status("已断开");
}

static void fd_ml_start_impl(id<FastDeskVideoTarget> view,
                             const FastDeskMoonlightParams *params,
                             int (*submit_fn)(PDECODE_UNIT)) {
    if (!params) return;

    uint64_t myGen = atomic_fetch_add(&g_session_gen, 1) + 1;
    NSString *addr = [NSString stringWithUTF8String:params->address ?: ""];
    NSString *appVer = [NSString stringWithUTF8String:params->app_version ?: "7.1.431.-1"];
    NSString *gfeVer = [NSString stringWithUTF8String:params->gfe_version ?: "3.23.0.74"];
    NSString *rtsp = [NSString stringWithUTF8String:params->rtsp_session_url ?: ""];
    FastDeskMoonlightParams copy = *params;
    int (*effectiveSubmit)(PDECODE_UNIT) = submit_fn ? submit_fn : ml_dr_submit_decode_unit;

    // Immediately quiet callbacks and interrupt any active wait/handshake;
    // actual LiStopConnection() runs unconditionally on ml_lifecycle_queue() via g_li_active.
    atomic_store(&g_running, false);
    atomic_store(&g_connected, false);
    LiInterruptConnection();

    dispatch_async(ml_lifecycle_queue(), ^{
        fd_ml_stop_on_queue();
        if (atomic_load(&g_session_gen) != myGen) {
            return;
        }

        g_view = view;
        atomic_store(&g_running, true);
        atomic_store(&g_connected, false);
        atomic_store(&g_dec_fps, 0.0);
        atomic_store(&g_dec_frame_ms, 0.0);
        atomic_store(&g_dec_mbps, 0.0);
        set_status("正在建立 RTSP 会话...");

        SERVER_INFORMATION sinfo;
        LiInitializeServerInformation(&sinfo);
        sinfo.address = addr.UTF8String;
        sinfo.serverInfoAppVersion = appVer.UTF8String;
        sinfo.serverInfoGfeVersion = gfeVer.UTF8String;
        sinfo.rtspSessionUrl = rtsp.UTF8String;
        sinfo.serverCodecModeSupport = copy.codec_mask;

        STREAM_CONFIGURATION scfg;
        LiInitializeStreamConfiguration(&scfg);
        scfg.width = copy.width;
        scfg.height = copy.height;
        scfg.fps = copy.fps;
        scfg.bitrate = copy.bitrate_kbps;
        // 1024 bytes avoids UDP fragmentation across Tailscale WireGuard 1280 MTU!
        scfg.packetSize = 1024;
        scfg.streamingRemotely = STREAM_CFG_AUTO;
        scfg.audioConfiguration = AUDIO_CONFIGURATION_STEREO;
        scfg.colorSpace = COLORSPACE_REC_709;
        scfg.colorRange = COLOR_RANGE_FULL;
        scfg.encryptionFlags = ENCFLG_NONE;
        if (copy.chroma444) {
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
        memcpy(scfg.remoteInputAesKey, copy.rikey, 16);
        uint32_t ivBe = CFSwapInt32HostToBig(copy.rikey_id);
        memset(scfg.remoteInputAesIv, 0, 16);
        memcpy(scfg.remoteInputAesIv, &ivBe, 4);

        CONNECTION_LISTENER_CALLBACKS cl;
        LiInitializeConnectionCallbacks(&cl);
        atomic_store(&g_override_video_port, copy.local_udp_video_port);
        atomic_store(&g_override_control_port, copy.local_udp_control_port);
        atomic_store(&g_override_audio_port, copy.local_udp_audio_port);
        cl.stageStarting = ml_cl_stage_starting;
        cl.stageComplete = ml_cl_stage_complete;
        cl.stageFailed = ml_cl_stage_failed;
        cl.connectionStarted = ml_cl_connection_started;
        cl.connectionTerminated = ml_cl_connection_terminated;
        cl.logMessage = ml_cl_log;

        DECODER_RENDERER_CALLBACKS dr;
        LiInitializeVideoCallbacks(&dr);
        dr.setup = ml_dr_setup;
        dr.cleanup = ml_dr_cleanup;
        dr.submitDecodeUnit = effectiveSubmit;
        // Dedicated decoder thread (no CAPABILITY_DIRECT_SUBMIT) so 160 Mbps HVCC conversion
        // never blocks Moonlight's UDP video receive loop.
        dr.capabilities = CAPABILITY_REFERENCE_FRAME_INVALIDATION_HEVC |
                          CAPABILITY_REFERENCE_FRAME_INVALIDATION_AVC;

        AUDIO_RENDERER_CALLBACKS ar;
        LiInitializeAudioCallbacks(&ar);
        ar.init = ml_ar_init;
        ar.cleanup = ml_ar_cleanup;
        ar.decodeAndPlaySample = ml_ar_decode_and_play;
        ar.capabilities = 0;

        int rc = LiStartConnection(&sinfo, &scfg, &cl, &dr, &ar, NULL, 0, NULL, 0);
        if (rc == 0) {
            g_li_active = true;
            // If another start/stop superseded us during RTSP handshake, tear down immediately.
            if (atomic_load(&g_session_gen) != myGen) {
                fd_ml_stop_on_queue();
            }
        } else {
            // LiStartConnection's Cleanup label already called LiStopConnection() on error.
            g_li_active = false;
            atomic_store(&g_connected, false);
            atomic_store(&g_running, false);
        }
    });
}

void fd_ml_start_async(id<FastDeskVideoTarget> view, const FastDeskMoonlightParams *params) {
    fd_ml_start_impl(view, params, ml_dr_submit_decode_unit);
}

void fd_ml_stop_async(void) {
    atomic_fetch_add(&g_session_gen, 1);
    atomic_store(&g_running, false);
    atomic_store(&g_connected, false);
    LiInterruptConnection();
    dispatch_async(ml_lifecycle_queue(), ^{
        fd_ml_stop_on_queue();
    });
}

void fd_ml_stop_sync(void) {
    if ([NSThread isMainThread]) {
        // Never block main thread on ml_lifecycle_queue: VideoReceiveThreadProc may dispatch_sync(main).
        fd_ml_stop_async();
        return;
    }
    atomic_fetch_add(&g_session_gen, 1);
    atomic_store(&g_running, false);
    atomic_store(&g_connected, false);
    LiInterruptConnection();
    dispatch_sync(ml_lifecycle_queue(), ^{
        fd_ml_stop_on_queue();
    });
}

void fd_ml_stop(void) {
    fd_ml_stop_sync();
}

void fd_ml_set_audio_muted(bool muted) {
    atomic_store(&g_audio_muted, muted);
}

static FastDeskCoreInputCallback load_core_input_cb(void) {
    if (!atomic_load_explicit(&g_core_active, memory_order_acquire)) return NULL;
    return (FastDeskCoreInputCallback)atomic_load_explicit(&g_core_input_cb_ptr, memory_order_acquire);
}

bool fd_core_reset_input(id<FastDeskVideoTarget> view) {
    FastDeskCoreInputCallback cb = load_core_input_cb();
    if (!cb || g_view != view) return false;
    cb(FASTDESK_CORE_INPUT_RESET, 0, 0, 0, 0);
    return true;
}

void fd_core_start(id<FastDeskVideoTarget> view,
                   int width,
                   int height,
                   int fps,
                   bool is_hevc,
                   bool chroma444,
                   bool ten_bit,
                   FastDeskCoreInputCallback input_cb) {
    uint64_t myGen = atomic_fetch_add(&g_session_gen, 1) + 1;
    atomic_store(&g_running, false);
    atomic_store(&g_connected, false);
    if (g_li_active) {
        LiInterruptConnection();
    }
    dispatch_sync(ml_lifecycle_queue(), ^{
        fd_ml_stop_on_queue();
        if (atomic_load(&g_session_gen) != myGen) {
            return;
        }
        pthread_mutex_lock(&g_core_video_lock);
        pthread_mutex_lock(&g_core_audio_lock);
        g_view = view;
        atomic_store(&g_running, true);
        atomic_store(&g_connected, true);
        atomic_store(&g_core_rtt_ms, 0);
        atomic_store(&g_dec_fps, 0.0);
        atomic_store(&g_dec_frame_ms, 0.0);
        atomic_store(&g_dec_mbps, 0.0);

        int vfmt = VIDEO_FORMAT_H264;
        if (is_hevc) {
            if (chroma444 && ten_bit) vfmt = VIDEO_FORMAT_H265_REXT10_444;
            else if (chroma444) vfmt = VIDEO_FORMAT_H265_REXT8_444;
            else if (ten_bit) vfmt = VIDEO_FORMAT_H265_MAIN10;
            else vfmt = VIDEO_FORMAT_H265;
        }
        ml_dr_setup(vfmt, width > 64 ? width : 1920, height > 64 ? height : 1080, fps > 0 ? fps : 60, NULL, 0);

        // Append Core badge so HUD clearly indicates native single-QUIC FastDesk Core v1
        pthread_mutex_lock(&g_ml_lock);
        char baseLbl[64] = {0};
        snprintf(baseLbl, sizeof(baseLbl), "%s", g_codec_label);
        snprintf(g_codec_label, sizeof(g_codec_label), "%s · Core", baseLbl);
        snprintf(g_status_text, sizeof(g_status_text), "FastDesk Core QUIC");
        pthread_mutex_unlock(&g_ml_lock);
        atomic_store_explicit(&g_core_input_cb_ptr, (uintptr_t)input_cb, memory_order_release);

        OPUS_MULTISTREAM_CONFIGURATION ocfg = {0};
        ocfg.sampleRate = 48000;
        ocfg.channelCount = 2;
        ocfg.streams = 1;
        ocfg.coupledStreams = 1;
        ocfg.samplesPerFrame = 240;
        ocfg.mapping[0] = 0;
        ocfg.mapping[1] = 1;
        ml_ar_init(AUDIO_CONFIGURATION_STEREO, &ocfg, NULL, 0);

        atomic_store(&g_core_active, true);
        pthread_mutex_unlock(&g_core_audio_lock);
        pthread_mutex_unlock(&g_core_video_lock);
    });
}

int fd_core_submit_video(const uint8_t *data, size_t len, bool is_idr, uint32_t frame_id, uint64_t pts_us) {
    if (!data || len == 0 || !atomic_load(&g_core_active) || !atomic_load(&g_running)) {
        return DR_OK;
    }
    pthread_mutex_lock(&g_core_video_lock);
    int rc = DR_OK;
    if (atomic_load(&g_core_active) && atomic_load(&g_running)) {
        LENTRY entry = {0};
        entry.next = NULL;
        entry.data = (char *)data;
        entry.length = (int)len;
        entry.bufferType = BUFFER_TYPE_PICDATA;

        DECODE_UNIT du = {0};
        du.frameNumber = (int)frame_id;
        du.frameType = is_idr ? FRAME_TYPE_IDR : FRAME_TYPE_PFRAME;
        du.fullLength = (int)len;
        du.presentationTimeUs = pts_us;
        du.bufferList = &entry;
        rc = ml_dr_submit_decode_unit(&du);
    }
    pthread_mutex_unlock(&g_core_video_lock);
    return rc;
}

void fd_core_submit_audio(const uint8_t *opus_data, size_t len) {
    if (!opus_data || len == 0 || !atomic_load(&g_core_active) || !atomic_load(&g_running)) {
        return;
    }
    pthread_mutex_lock(&g_core_audio_lock);
    if (atomic_load(&g_core_active) && atomic_load(&g_running)) {
        ml_ar_decode_and_play((char *)opus_data, (int)len);
    }
    pthread_mutex_unlock(&g_core_audio_lock);
}

void fd_core_set_rtt(uint32_t rtt_ms) {
    atomic_store(&g_core_rtt_ms, rtt_ms);
}

void fd_core_set_status(const char *msg) {
    set_status(msg);
}

void fd_ml_send_mouse_pos(short x, short y, short refW, short refH) {
    FastDeskCoreInputCallback cb = load_core_input_cb();
    if (cb) {
        cb(1, x, y, refW, refH);
        return;
    }
    if (atomic_load(&g_connected)) {
        LiSendMousePositionEvent(x, y, refW, refH);
    }
}

void fd_ml_send_mouse_rel(short dx, short dy) {
    FastDeskCoreInputCallback cb = load_core_input_cb();
    if (cb) {
        cb(2, dx, dy, 0, 0);
        return;
    }
    if (atomic_load(&g_connected)) {
        LiSendMouseMoveEvent(dx, dy);
    }
}

void fd_ml_send_mouse_btn(bool pressed, int button) {
    FastDeskCoreInputCallback cb = load_core_input_cb();
    if (cb) {
        cb(3, button, pressed ? 1 : 0, 0, 0);
        return;
    }
    if (atomic_load(&g_connected)) {
        LiSendMouseButtonEvent(pressed ? BUTTON_ACTION_PRESS : BUTTON_ACTION_RELEASE, button);
    }
}

void fd_ml_send_scroll(short v_amount, short h_amount) {
    FastDeskCoreInputCallback cb = load_core_input_cb();
    if (cb) {
        if (v_amount != 0 || h_amount != 0) cb(4, v_amount, h_amount, 0, 0);
        return;
    }
    if (!atomic_load(&g_connected)) return;
    if (v_amount != 0) LiSendHighResScrollEvent(v_amount);
    if (h_amount != 0) LiSendHighResHScrollEvent(h_amount);
}

void fd_ml_send_key(short vk, bool down, char mods) {
    FastDeskCoreInputCallback cb = load_core_input_cb();
    if (cb) {
        if (vk != 0) cb(5, vk, down ? 1 : 0, (uint8_t)mods, 0);
        return;
    }
    if (atomic_load(&g_connected) && vk != 0) {
        LiSendKeyboardEvent(vk, down ? KEY_ACTION_DOWN : KEY_ACTION_UP, mods);
    }
}

void fd_ml_send_special_combo(int combo_id) {
    if (!atomic_load(&g_connected)) return;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        if (!atomic_load(&g_connected)) return;
        if (combo_id == 0) {
            // Ctrl + Alt + Delete
            char mods = MODIFIER_CTRL | MODIFIER_ALT;
            fd_ml_send_key(0xA2, true, MODIFIER_CTRL);
            fd_ml_send_key(0xA4, true, mods);
            fd_ml_send_key(0x2E, true, mods);
            usleep(25000);
            if (!atomic_load(&g_connected)) return;
            fd_ml_send_key(0x2E, false, mods);
            fd_ml_send_key(0xA4, false, MODIFIER_CTRL);
            fd_ml_send_key(0xA2, false, 0);
        } else if (combo_id == 1) {
            // Ctrl + Shift + Esc (Task Manager)
            char mods = MODIFIER_CTRL | MODIFIER_SHIFT;
            fd_ml_send_key(0xA2, true, MODIFIER_CTRL);
            fd_ml_send_key(0xA0, true, mods);
            fd_ml_send_key(0x1B, true, mods);
            usleep(25000);
            if (!atomic_load(&g_connected)) return;
            fd_ml_send_key(0x1B, false, mods);
            fd_ml_send_key(0xA0, false, MODIFIER_CTRL);
            fd_ml_send_key(0xA2, false, 0);
        } else if (combo_id == 2) {
            // Win + D (Show Desktop)
            fd_ml_send_key(0x5B, true, MODIFIER_META);
            fd_ml_send_key(0x44, true, MODIFIER_META);
            usleep(25000);
            if (!atomic_load(&g_connected)) return;
            fd_ml_send_key(0x44, false, MODIFIER_META);
            fd_ml_send_key(0x5B, false, 0);
        } else if (combo_id == 3) {
            // Win + L (Lock Screen)
            fd_ml_send_key(0x5B, true, MODIFIER_META);
            fd_ml_send_key(0x4C, true, MODIFIER_META);
            usleep(25000);
            if (!atomic_load(&g_connected)) return;
            fd_ml_send_key(0x4C, false, MODIFIER_META);
            fd_ml_send_key(0x5B, false, 0);
        }
    });
}

void fd_ml_get_stream_state(bool *connected, double *fps, double *frame_ms, double *mbps,
                            uint32_t *vid_w, uint32_t *vid_h,
                            uint32_t *rtt_ms, uint32_t *rtt_var_ms,
                            double *host_proc_ms, double *rx_ms, double *loss_pct,
                            char *status_buf, size_t status_sz,
                            char *codec_buf, size_t codec_sz) {
    bool conn = atomic_load(&g_connected);
    if (connected) *connected = conn;
    uint64_t lastFt = atomic_load(&g_last_frame_tick);
    bool stale = (lastFt > 0 && ml_ticks_ms(mach_absolute_time() - lastFt) > 1200.0);
    if (fps) *fps = stale ? 0.0 : atomic_load(&g_dec_fps);
    if (frame_ms) *frame_ms = atomic_load(&g_dec_frame_ms);
    if (mbps) *mbps = stale ? 0.0 : atomic_load(&g_dec_mbps);
    if (vid_w) *vid_w = atomic_load(&g_vid_w);
    if (vid_h) *vid_h = atomic_load(&g_vid_h);
    if (host_proc_ms) *host_proc_ms = atomic_load(&g_host_proc_ms);
    if (rx_ms) *rx_ms = atomic_load(&g_rx_assemble_ms);
    if (loss_pct) *loss_pct = atomic_load(&g_loss_pct);
    uint32_t estRtt = 0, estVar = 0;
    if (conn) {
        if (atomic_load(&g_core_active)) {
            estRtt = atomic_load(&g_core_rtt_ms);
            estVar = 0;
        } else if (!LiGetEstimatedRttInfo(&estRtt, &estVar)) {
            estRtt = 0;
            estVar = 0;
        }
    }
    if (rtt_ms) *rtt_ms = estRtt;
    if (rtt_var_ms) *rtt_var_ms = estVar;
    pthread_mutex_lock(&g_ml_lock);
    if (status_buf && status_sz > 0) snprintf(status_buf, status_sz, "%s", g_status_text);
    if (codec_buf && codec_sz > 0) snprintf(codec_buf, codec_sz, "%s", g_codec_label);
    pthread_mutex_unlock(&g_ml_lock);
}

void fd_ml_get_smoothness_stats(double *p99_ms, double *low1_fps) {
    if (p99_ms) *p99_ms = atomic_load(&g_fb_p99_ms);
    if (low1_fps) *low1_fps = atomic_load(&g_fb_low1_fps);
}

typedef struct {
    CMSampleBufferRef encodedSb;
} FdTestEncOut;

static void fd_test_vt_enc_cb(void *outputCallbackRefCon,
                               void *sourceFrameRefCon,
                               OSStatus status,
                               VTEncodeInfoFlags infoFlags,
                               CMSampleBufferRef sampleBuffer) {
    (void)sourceFrameRefCon; (void)infoFlags;
    FdTestEncOut *out = (FdTestEncOut *)outputCallbackRefCon;
    if (status == noErr && sampleBuffer && CMSampleBufferGetDataBuffer(sampleBuffer)) {
        out->encodedSb = (CMSampleBufferRef)CFRetain(sampleBuffer);
    }
}

typedef struct {
    CVPixelBufferRef decodedPb;
} FdTestDecOut;

static void fd_test_vt_dec_cb(void *decompressionOutputRefCon,
                               void *sourceFrameRefCon,
                               OSStatus status,
                               VTDecodeInfoFlags infoFlags,
                               CVImageBufferRef imageBuffer,
                               CMTime pts,
                               CMTime duration) {
    (void)sourceFrameRefCon; (void)infoFlags; (void)pts; (void)duration;
    FdTestDecOut *out = (FdTestDecOut *)decompressionOutputRefCon;
    if (status == noErr && imageBuffer) {
        out->decodedPb = CVPixelBufferRetain(imageBuffer);
    }
}

bool fd_mac_test_vt_metal_pipeline(int width, int height, bool is_10bit, bool is_444,
                                   double *out_r, double *out_g, double *out_b) {
    if (width <= 0 || height <= 0) return false;
    CVPixelBufferRef srcPb = NULL;
    NSDictionary *srcAttrs = @{
        (id)kCVPixelBufferIOSurfacePropertiesKey: @{},
    };
    if (CVPixelBufferCreate(kCFAllocatorDefault, (size_t)width, (size_t)height,
                            kCVPixelFormatType_32BGRA, (__bridge CFDictionaryRef)srcAttrs, &srcPb) != kCVReturnSuccess || !srcPb) {
        return false;
    }
    CVPixelBufferLockBaseAddress(srcPb, 0);
    uint8_t *base = (uint8_t *)CVPixelBufferGetBaseAddress(srcPb);
    size_t bpr = CVPixelBufferGetBytesPerRow(srcPb);
    for (int y = 0; y < height; y++) {
        uint8_t *row = base + (size_t)y * bpr;
        for (int x = 0; x < width; x++) {
            row[x * 4 + 0] = 220; // B
            row[x * 4 + 1] = 160; // G
            row[x * 4 + 2] = 40;  // R
            row[x * 4 + 3] = 255; // A
        }
    }
    CVPixelBufferUnlockBaseAddress(srcPb, 0);

    FdTestEncOut encOut = { NULL };
    VTCompressionSessionRef encSess = NULL;
    NSDictionary *encSpec = @{ (id)kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder: @YES };
    OSStatus est = VTCompressionSessionCreate(kCFAllocatorDefault, width, height, kCMVideoCodecType_HEVC,
                                              (__bridge CFDictionaryRef)encSpec, NULL, kCFAllocatorDefault,
                                              fd_test_vt_enc_cb, &encOut, &encSess);
    if (est != noErr || !encSess) {
        CVPixelBufferRelease(srcPb);
        return false;
    }
    VTSessionSetProperty(encSess, kVTCompressionPropertyKey_RealTime, kCFBooleanTrue);
    VTSessionSetProperty(encSess, kVTCompressionPropertyKey_ColorPrimaries, kCVImageBufferColorPrimaries_ITU_R_709_2);
    VTSessionSetProperty(encSess, kVTCompressionPropertyKey_TransferFunction, kCVImageBufferTransferFunction_ITU_R_709_2);
    VTSessionSetProperty(encSess, kVTCompressionPropertyKey_YCbCrMatrix, kCVImageBufferYCbCrMatrix_ITU_R_709_2);
    if (is_10bit && is_444) {
        VTSessionSetProperty(encSess, kVTCompressionPropertyKey_ProfileLevel, CFSTR("HEVC_Main44410_AutoLevel"));
    } else if (is_10bit) {
        VTSessionSetProperty(encSess, kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_HEVC_Main10_AutoLevel);
    } else {
        VTSessionSetProperty(encSess, kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_HEVC_Main_AutoLevel);
    }
    VTCompressionSessionEncodeFrame(encSess, srcPb, CMTimeMake(0, 60), kCMTimeInvalid,
                                    (__bridge CFDictionaryRef)@{ (id)kVTEncodeFrameOptionKey_ForceKeyFrame: @YES }, NULL, NULL);
    VTCompressionSessionCompleteFrames(encSess, kCMTimeInvalid);
    VTCompressionSessionInvalidate(encSess);
    CFRelease(encSess);
    CVPixelBufferRelease(srcPb);

    if (!encOut.encodedSb) return false;
    CMFormatDescriptionRef encFmt = CMSampleBufferGetFormatDescription(encOut.encodedSb);
    if (!encFmt) {
        CFRelease(encOut.encodedSb);
        return false;
    }

    int vfmt = is_10bit
        ? (is_444 ? VIDEO_FORMAT_H265_REXT10_444 : VIDEO_FORMAT_H265_MAIN10)
        : (is_444 ? VIDEO_FORMAT_H265_REXT8_444 : VIDEO_FORMAT_H265);
    OSType pixFmt = fd_preferred_cv_pixfmt(vfmt);

    FdTestDecOut decOut = { NULL };
    VTDecompressionSessionRef decSess = NULL;
    NSDictionary *decSpec = @{ (id)kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder: @YES };
    VTDecompressionOutputCallbackRecord drec = { fd_test_vt_dec_cb, &decOut };
    for (int i = 0; i < 2; i++) {
        OSType req = (i == 0) ? pixFmt : kCVPixelFormatType_32BGRA;
        NSDictionary *destAttrs = @{
            (id)kCVPixelBufferPixelFormatTypeKey: @(req),
            (id)kCVPixelBufferMetalCompatibilityKey: @YES,
            (id)kCVPixelBufferIOSurfacePropertiesKey: @{},
        };
        if (VTDecompressionSessionCreate(kCFAllocatorDefault, (CMVideoFormatDescriptionRef)encFmt,
                                         (__bridge CFDictionaryRef)decSpec,
                                         (__bridge CFDictionaryRef)destAttrs, &drec, &decSess) == noErr && decSess) {
            break;
        }
        if (decSess) { CFRelease(decSess); decSess = NULL; }
    }
    bool ok = false;
    if (decSess) {
        VTDecodeInfoFlags outFlags = 0;
        OSStatus dst = VTDecompressionSessionDecodeFrame(decSess, encOut.encodedSb,
                                                         kVTDecodeFrame_EnableAsynchronousDecompression, NULL, &outFlags);
        VTDecompressionSessionWaitForAsynchronousFrames(decSess);
        if (dst == noErr && decOut.decodedPb) {
            ok = fd_metal_render_pixel_buffer_offscreen(decOut.decodedPb, width, height, out_r, out_g, out_b);
            CVPixelBufferRelease(decOut.decodedPb);
        }
        VTDecompressionSessionInvalidate(decSess);
        CFRelease(decSess);
    }
    CFRelease(encOut.encodedSb);
    return ok;
}

// ================= HEADLESS LIVE DECODE PROBE (FOR AUTOMATED VERIFICATION) =================

@interface FastDeskProbeTarget : NSObject <FastDeskVideoTarget>
@property (nonatomic, strong) AVSampleBufferDisplayLayer *layer;
@property (nonatomic, assign) int recreates;
@property (nonatomic, assign) BOOL active;
@end

@implementation FastDeskProbeTarget
- (instancetype)init {
    self = [super init];
    if (self) {
        _layer = [[AVSampleBufferDisplayLayer alloc] init];
        _layer.frame = CGRectMake(0, 0, 1280, 800);
    }
    return self;
}
- (AVSampleBufferDisplayLayer *)videoDisplayLayer { return _layer; }
- (AVSampleBufferDisplayLayer *)recreateVideoDisplayLayer {
    _recreates++;
    _layer = [[AVSampleBufferDisplayLayer alloc] init];
    _layer.frame = CGRectMake(0, 0, 1280, 800);
    return _layer;
}
- (void)setLiveVideoActive:(BOOL)active width:(uint32_t)w height:(uint32_t)h {
    (void)w; (void)h;
    _active = active;
}
@end

static _Atomic int g_probe_vt_decoded = 0;
static _Atomic int g_probe_vt_errors = 0;
static _Atomic uint32_t g_probe_vt_fourcc = 0;
static _Atomic double g_probe_vt_luma = 0.0;
static VTDecompressionSessionRef g_probe_vt_session = NULL;
static CMVideoFormatDescriptionRef g_probe_vt_fmt = NULL;
static FastDeskProbeTarget *g_ml_probe_target = nil;
static FastDeskProbeTarget *g_core_probe_target = nil;

typedef struct {
    int submitted_frames;
    int vt_decoded;
    int vt_errors;
    double elapsed_s;
    double submit_fps;
    double vt_fps;
    double avg_mbps;
    double p50_ms;
    double p95_ms;
    double p99_ms;
    double max_gap_ms;
    double vt_luma;
    long layer_status;
    uint32_t vid_w;
    uint32_t vid_h;
} FastDeskProbeMetrics;

static pthread_mutex_t g_probe_metrics_lock = PTHREAD_MUTEX_INITIALIZER;
static int g_pm_submitted = 0;
static int g_pm_vt_count = 0;
static uint64_t g_pm_bytes = 0;
static uint64_t g_pm_win_start_ns = 0;
static uint64_t g_pm_last_vt_ns = 0;
static double g_pm_gaps_ms[8192];
static int g_pm_gap_count = 0;
static double g_pm_max_gap_ms = 0.0;
static bool g_pm_png_pending = false;
static char g_pm_png_path[512] = {0};

static inline uint64_t probe_now_ns(void) {
    return clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
}

static int cmp_double_asc(const void *a, const void *b) {
    double da = *(const double *)a;
    double db = *(const double *)b;
    return (da > db) - (da < db);
}

void fd_probe_reset_metrics(void) {
    pthread_mutex_lock(&g_probe_metrics_lock);
    g_pm_submitted = 0;
    g_pm_vt_count = 0;
    g_pm_bytes = 0;
    g_pm_win_start_ns = probe_now_ns();
    g_pm_last_vt_ns = 0;
    g_pm_gap_count = 0;
    g_pm_max_gap_ms = 0.0;
    pthread_mutex_unlock(&g_probe_metrics_lock);
    atomic_store(&g_probe_vt_errors, 0);
}

void fd_probe_request_png(const char *path) {
    pthread_mutex_lock(&g_probe_metrics_lock);
    if (path && path[0]) {
        snprintf(g_pm_png_path, sizeof(g_pm_png_path), "%s", path);
        g_pm_png_pending = true;
    } else {
        g_pm_png_pending = false;
        g_pm_png_path[0] = 0;
    }
    pthread_mutex_unlock(&g_probe_metrics_lock);
}

static void probe_vt_cb(void *decompressionOutputRefCon, void *sourceFrameRefCon,
                        OSStatus status, VTDecodeInfoFlags infoFlags,
                        CVImageBufferRef imageBuffer, CMTime pts, CMTime duration) {
    (void)decompressionOutputRefCon; (void)sourceFrameRefCon; (void)infoFlags; (void)pts; (void)duration;
    if (status != noErr || !imageBuffer) {
        atomic_fetch_add(&g_probe_vt_errors, 1);
        fprintf(stderr, "[FastDesk Probe] VT callback error: status=%d\n", (int)status);
        return;
    }
    int n = atomic_fetch_add(&g_probe_vt_decoded, 1) + 1;

    uint64_t now_ns = probe_now_ns();
    char save_path[512] = {0};
    pthread_mutex_lock(&g_probe_metrics_lock);
    if (g_pm_win_start_ns == 0) {
        g_pm_win_start_ns = now_ns;
    }
    g_pm_vt_count++;
    if (g_pm_last_vt_ns > 0 && now_ns >= g_pm_last_vt_ns) {
        double gap = (double)(now_ns - g_pm_last_vt_ns) / 1e6;
        if (gap > g_pm_max_gap_ms) g_pm_max_gap_ms = gap;
        if (g_pm_gap_count < 8192) {
            g_pm_gaps_ms[g_pm_gap_count++] = gap;
        }
    }
    g_pm_last_vt_ns = now_ns;
    if (g_pm_png_pending) {
        snprintf(save_path, sizeof(save_path), "%s", g_pm_png_path);
        g_pm_png_pending = false;
    }
    pthread_mutex_unlock(&g_probe_metrics_lock);

    if (n == 1 || n == 10 || (n % 20 == 0)) {
        OSType pf = CVPixelBufferGetPixelFormatType(imageBuffer);
        atomic_store(&g_probe_vt_fourcc, (uint32_t)pf);
        CVPixelBufferLockBaseAddress(imageBuffer, kCVPixelBufferLock_ReadOnly);
        size_t w = CVPixelBufferGetWidth(imageBuffer);
        size_t h = CVPixelBufferGetHeight(imageBuffer);
        const uint8_t *base = (const uint8_t *)CVPixelBufferGetBaseAddressOfPlane(imageBuffer, 0);
        size_t bpr = CVPixelBufferGetBytesPerRowOfPlane(imageBuffer, 0);
        if (!base) {
            base = (const uint8_t *)CVPixelBufferGetBaseAddress(imageBuffer);
            bpr = CVPixelBufferGetBytesPerRow(imageBuffer);
        }
        double sum = 0.0;
        int cnt = 0;
        if (base && bpr > 0) {
            for (size_t y = 0; y < h; y += 32) {
                const uint8_t *row = base + y * bpr;
                for (size_t x = 0; x < bpr && x < 2048; x += 16) {
                    sum += row[x];
                    cnt++;
                }
            }
        }
        CVPixelBufferUnlockBaseAddress(imageBuffer, kCVPixelBufferLock_ReadOnly);
        double avg = cnt > 0 ? (sum / cnt) : 0.0;
        atomic_store(&g_probe_vt_luma, avg);
        if (n == 1 || n == 30) {
            char fourcc[5] = { (char)(pf >> 24), (char)(pf >> 16), (char)(pf >> 8), (char)pf, 0 };
            CFDictionaryRef att = CVBufferCopyAttachments(imageBuffer, kCVAttachmentMode_ShouldPropagate);
            fprintf(stderr, "[FastDesk Probe] VT frame #%d: %zux%zu fmt='%s' avgByte=%.2f att=%s\n",
                    n, w, h, fourcc, avg, att ? [[(__bridge NSDictionary *)att description] UTF8String] : "nil");
            if (att) CFRelease(att);
        }
    }

    const char *dumpPath = save_path[0] ? save_path : ((n == 1) ? getenv("FASTDESK_DUMP_PNG") : NULL);
    if (dumpPath && dumpPath[0]) {
        CGImageRef cgImg = NULL;
        OSStatus cst = VTCreateCGImageFromCVPixelBuffer(imageBuffer, NULL, &cgImg);
        if (cst == noErr && cgImg) {
            NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithCGImage:cgImg];
            NSData *png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
            [png writeToFile:[NSString stringWithUTF8String:dumpPath] atomically:YES];
            CGImageRelease(cgImg);
            fprintf(stderr, "[FastDesk Probe] Saved decoded frame PNG to %s (%lu bytes)\n",
                    dumpPath, (unsigned long)png.length);
        } else {
            fprintf(stderr, "[FastDesk Probe] VTCreateCGImageFromCVPixelBuffer failed: %d\n", (int)cst);
        }
    }
}

static int probe_submit_du(PDECODE_UNIT du) {
    if (du) {
        pthread_mutex_lock(&g_probe_metrics_lock);
        if (g_pm_win_start_ns == 0) {
            g_pm_win_start_ns = probe_now_ns();
        }
        g_pm_submitted++;
        g_pm_bytes += (uint64_t)(du->fullLength > 0 ? du->fullLength : 0);
        pthread_mutex_unlock(&g_probe_metrics_lock);
    }
    // First run the real AVSampleBufferDisplayLayer path
    int rc = ml_dr_submit_decode_unit(du);
    if (rc == DR_NEED_IDR) {
        return rc;
    }
    // Also decode the same assembled frame via VTDecompressionSession to verify real pixel output
    if (g_fmt_desc && du) {
        if (g_probe_vt_fmt != g_fmt_desc) {
            if (g_probe_vt_session) { VTDecompressionSessionInvalidate(g_probe_vt_session); CFRelease(g_probe_vt_session); g_probe_vt_session = NULL; }
            if (g_probe_vt_fmt) { CFRelease(g_probe_vt_fmt); g_probe_vt_fmt = NULL; }
            g_probe_vt_fmt = (CMVideoFormatDescriptionRef)CFRetain(g_fmt_desc);
            VTDecompressionOutputCallbackRecord rec = { probe_vt_cb, NULL };
            OSStatus st = VTDecompressionSessionCreate(kCFAllocatorDefault, g_probe_vt_fmt, NULL, NULL, &rec, &g_probe_vt_session);
            fprintf(stderr, "[FastDesk Probe] VTDecompressionSessionCreate status=%d\n", (int)st);
        }
        if (g_probe_vt_session) {
            NSMutableData *rawPic = [NSMutableData dataWithCapacity:(size_t)du->fullLength + 16];
            for (PLENTRY e = du->bufferList; e != NULL; e = e->next) {
                if (e->bufferType == BUFFER_TYPE_PICDATA && e->length > 0) {
                    [rawPic appendBytes:e->data length:(size_t)e->length];
                }
            }
            NSMutableData *avcc = [NSMutableData dataWithCapacity:rawPic.length + 64];
            extract_nals((const uint8_t *)rawPic.bytes, rawPic.length, ^(const uint8_t *nal, size_t nlen) {
                if (nlen <= 1) return;
                if (g_video_format & VIDEO_FORMAT_MASK_H265) {
                    uint8_t nt = (nal[0] >> 1) & 0x3F;
                    if (nt == 32 || nt == 33 || nt == 34 || nt == 35) return;
                } else if (g_video_format & VIDEO_FORMAT_MASK_H264) {
                    uint8_t nt = nal[0] & 0x1F;
                    if (nt == 7 || nt == 8 || nt == 9) return;
                }
                uint32_t beLen = CFSwapInt32HostToBig((uint32_t)nlen);
                [avcc appendBytes:&beLen length:4];
                [avcc appendBytes:nal length:nlen];
            });
            if (avcc.length > 0) {
                void *mem = malloc(avcc.length);
                memcpy(mem, avcc.bytes, avcc.length);
                CMBlockBufferRef bb = NULL;
                if (CMBlockBufferCreateWithMemoryBlock(kCFAllocatorDefault, mem, avcc.length, kCFAllocatorMalloc, NULL, 0, avcc.length, 0, &bb) == kCMBlockBufferNoErr) {
                    CMSampleBufferRef sb = NULL;
                    const size_t sz[1] = { avcc.length };
                    CMSampleTimingInfo tm = { kCMTimeInvalid, CMTimeMake((int64_t)du->presentationTimeUs, 1000000), kCMTimeInvalid };
                    if (CMSampleBufferCreateReady(kCFAllocatorDefault, bb, g_probe_vt_fmt, 1, 1, &tm, 1, sz, &sb) == noErr) {
                        VTDecodeFrameFlags flags = kVTDecodeFrame_EnableAsynchronousDecompression;
                        VTDecodeInfoFlags outFlags = 0;
                        OSStatus dst = VTDecompressionSessionDecodeFrame(g_probe_vt_session, sb, flags, NULL, &outFlags);
                        if (dst != noErr) {
                            atomic_fetch_add(&g_probe_vt_errors, 1);
                            fprintf(stderr, "[FastDesk Probe] VTDecodeFrame err=%d\n", (int)dst);
                        }
                        CFRelease(sb);
                    }
                    CFRelease(bb);
                } else {
                    free(mem);
                }
            }
        }
    }
    return rc;
}

static void probe_cleanup_vt(void) {
    if (g_probe_vt_session) {
        VTDecompressionSessionWaitForAsynchronousFrames(g_probe_vt_session);
        VTDecompressionSessionInvalidate(g_probe_vt_session);
        CFRelease(g_probe_vt_session);
        g_probe_vt_session = NULL;
    }
    if (g_probe_vt_fmt) {
        CFRelease(g_probe_vt_fmt);
        g_probe_vt_fmt = NULL;
    }
}

void fd_probe_get_metrics(FastDeskProbeMetrics *out) {
    if (!out) return;
    memset(out, 0, sizeof(*out));
    if (g_probe_vt_session) {
        VTDecompressionSessionWaitForAsynchronousFrames(g_probe_vt_session);
    }
    uint64_t now_ns = probe_now_ns();
    double sorted[8192];
    int n_gaps = 0;
    pthread_mutex_lock(&g_probe_metrics_lock);
    out->submitted_frames = g_pm_submitted;
    out->vt_decoded = g_pm_vt_count;
    out->vt_errors = atomic_load(&g_probe_vt_errors);
    double dt_s = (g_pm_win_start_ns > 0 && now_ns > g_pm_win_start_ns)
        ? ((double)(now_ns - g_pm_win_start_ns) / 1e9)
        : 0.0;
    out->elapsed_s = dt_s;
    out->submit_fps = dt_s > 0.05 ? ((double)g_pm_submitted / dt_s) : 0.0;
    out->vt_fps = dt_s > 0.05 ? ((double)g_pm_vt_count / dt_s) : 0.0;
    out->avg_mbps = dt_s > 0.05 ? (((double)g_pm_bytes * 8.0) / (dt_s * 1e6)) : 0.0;
    out->max_gap_ms = g_pm_max_gap_ms;
    n_gaps = g_pm_gap_count;
    if (n_gaps > 0) {
        memcpy(sorted, g_pm_gaps_ms, (size_t)n_gaps * sizeof(double));
    }
    pthread_mutex_unlock(&g_probe_metrics_lock);

    if (n_gaps > 0) {
        qsort(sorted, (size_t)n_gaps, sizeof(double), cmp_double_asc);
        out->p50_ms = sorted[(n_gaps - 1) * 50 / 100];
        out->p95_ms = sorted[(n_gaps - 1) * 95 / 100];
        out->p99_ms = sorted[(n_gaps - 1) * 99 / 100];
    }
    out->vt_luma = atomic_load(&g_probe_vt_luma);
    out->vid_w = atomic_load(&g_vid_w);
    out->vid_h = atomic_load(&g_vid_h);
    FastDeskProbeTarget *tgt = atomic_load(&g_core_active) ? g_core_probe_target : g_ml_probe_target;
    out->layer_status = tgt ? (long)tgt.layer.status : -1;
}

void fd_ml_probe_start_async(const FastDeskMoonlightParams *params) {
    if (!params) return;
    fd_ml_stop_sync();
    probe_cleanup_vt();
    atomic_store(&g_probe_vt_decoded, 0);
    atomic_store(&g_probe_vt_luma, 0.0);
    fd_probe_reset_metrics();
    g_ml_probe_target = [[FastDeskProbeTarget alloc] init];
    fd_ml_start_impl(g_ml_probe_target, params, probe_submit_du);
}

void fd_ml_probe_stop_async(void) {
    fd_ml_stop_sync();
    probe_cleanup_vt();
    g_ml_probe_target = nil;
}

void fd_ml_probe_send_mouse_rel(int16_t dx, int16_t dy) {
    if (atomic_load(&g_connected) && !atomic_load(&g_core_active)) {
        LiSendMouseMoveEvent(dx, dy);
    }
}

int fd_ml_probe_session_step(const FastDeskMoonlightParams *params, int seconds, bool keep_running) {
    if (!params) return -1;
    static FastDeskProbeTarget *s_target = nil;
    if (!s_target) {
        s_target = [[FastDeskProbeTarget alloc] init];
    }
    if (!keep_running) {
        // Caller may invoke step while an earlier stream is still running (hot-restart test).
    }

    atomic_store(&g_probe_vt_decoded, 0);
    atomic_store(&g_probe_vt_luma, 0.0);
    probe_cleanup_vt();

    fd_ml_start_impl(s_target, params, probe_submit_du);

    // Wait up to `seconds` for connection + frames to decode (and at least 1.5s of active streaming).
    int maxTicks = seconds * 10;
    for (int i = 0; i < maxTicks; i++) {
        usleep(100000);
        [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]];
    }

    AVSampleBufferDisplayLayer *layer = s_target.layer;
    long layerStatus = (long)layer.status;
    NSString *layerErr = layer.error ? layer.error.localizedDescription : @"none";
    int vtDecoded = atomic_load(&g_probe_vt_decoded);
    double vtLuma = atomic_load(&g_probe_vt_luma);
    fprintf(stderr,
            "[FastDesk Probe SUMMARY keep=%d] connected=%d codec=%s fps=%.1f mbps=%.1f avsbdl_status=%ld avsbdl_err=%s recreates=%d vt_decoded=%d vt_avg_byte=%.2f\n",
            keep_running ? 1 : 0, atomic_load(&g_connected), g_codec_label,
            atomic_load(&g_dec_fps), atomic_load(&g_dec_mbps),
            layerStatus, layerErr.UTF8String, s_target.recreates, vtDecoded, vtLuma);

    if (!keep_running) {
        fd_ml_stop_sync();
        probe_cleanup_vt();
        s_target = nil;
    }
    return (layerStatus != AVQueuedSampleBufferRenderingStatusFailed && vtDecoded > 0) ? vtDecoded : -3;
}

int fd_ml_probe_live_decode(const FastDeskMoonlightParams *params, int seconds) {
    fd_ml_stop_sync();
    return fd_ml_probe_session_step(params, seconds, false);
}

// Headless FastDesk Core v1 hardware VideoToolbox decode probe (zero window, zero focus steal).
void fd_core_probe_start(int width, int height, int fps, bool is_hevc, bool chroma444, bool ten_bit) {
    fd_ml_stop_sync();
    probe_cleanup_vt();
    atomic_store(&g_probe_vt_decoded, 0);
    atomic_store(&g_probe_vt_luma, 0.0);
    fd_probe_reset_metrics();
    if (!g_core_probe_target) {
        g_core_probe_target = [[FastDeskProbeTarget alloc] init];
    }
    fd_core_start(g_core_probe_target, width, height, fps, is_hevc, chroma444, ten_bit, NULL);
}

int fd_core_probe_submit_video(const uint8_t *data, size_t len, bool is_idr, uint32_t frame_id, uint64_t pts_us) {
    if (!data || len == 0 || !atomic_load(&g_core_active) || !atomic_load(&g_running)) {
        return DR_OK;
    }
    pthread_mutex_lock(&g_core_video_lock);
    int rc = DR_OK;
    if (atomic_load(&g_core_active) && atomic_load(&g_running)) {
        LENTRY entry = {0};
        entry.next = NULL;
        entry.data = (char *)data;
        entry.length = (int)len;
        entry.bufferType = BUFFER_TYPE_PICDATA;

        DECODE_UNIT du = {0};
        du.frameNumber = (int)frame_id;
        du.frameType = is_idr ? FRAME_TYPE_IDR : FRAME_TYPE_PFRAME;
        du.fullLength = (int)len;
        du.presentationTimeUs = pts_us;
        du.bufferList = &entry;
        rc = probe_submit_du(&du);
    }
    pthread_mutex_unlock(&g_core_video_lock);
    return rc;
}

void fd_core_probe_stats(int *out_vt_decoded, double *out_vt_luma, long *out_layer_status) {
    if (g_probe_vt_session) {
        VTDecompressionSessionWaitForAsynchronousFrames(g_probe_vt_session);
    }
    if (out_vt_decoded) *out_vt_decoded = atomic_load(&g_probe_vt_decoded);
    if (out_vt_luma) *out_vt_luma = atomic_load(&g_probe_vt_luma);
    if (out_layer_status) {
        *out_layer_status = g_core_probe_target ? (long)g_core_probe_target.layer.status : -1;
    }
}

/// Bitmask of local macOS VideoToolbox hardware decode capabilities:
///   bit 0 (1): HEVC 8-bit 4:2:0
///   bit 1 (2): HEVC 10-bit 4:2:0
///   bit 2 (4): HEVC 10-bit 4:4:4 RExt (Apple Silicon Media Engine)
uint32_t fd_mac_probe_decoder_caps(void) {
    uint32_t mask = 0;
    if (VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC)) {
        mask |= 1u | 2u;
#if defined(__arm64__) || defined(__aarch64__)
        mask |= 4u;
#endif
    }
    return mask;
}

void fd_core_probe_stop(void) {
    fd_ml_stop_sync();
    probe_cleanup_vt();
    g_core_probe_target = nil;
}

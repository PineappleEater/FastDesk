#import "fastdesk_mac_internal.h"
#include "Limelight.h"
#include <opus/opus_multistream.h>
#import <AudioToolbox/AudioToolbox.h>
#import <mach/mach_time.h>
#include <pthread.h>
#include <string.h>

static double ml_ticks_ms(uint64_t t) {
    static mach_timebase_info_data_t info = {0};
    if (info.denom == 0) mach_timebase_info(&info);
    return (double)t * (double)info.numer / (double)info.denom / 1e6;
}

// ================= GLOBAL SINGLE-SESSION MOONLIGHT ENGINE =================
// Limelight (`moonlight-common-c`) supports one active session per process.

static pthread_mutex_t g_ml_lock = PTHREAD_MUTEX_INITIALIZER;
static __weak id<FastDeskVideoTarget> g_view = nil;
static _Atomic bool g_running = false;
static _Atomic bool g_connected = false;
static _Atomic bool g_audio_muted = false;
static _Atomic uint32_t g_vid_w = 0;
static _Atomic uint32_t g_vid_h = 0;
static _Atomic double g_dec_fps = 0.0;
static _Atomic double g_dec_frame_ms = 0.0;
static _Atomic double g_dec_mbps = 0.0;
static char g_status_text[128] = "待连接";
static char g_codec_label[64] = "HEVC 10-bit 4:4:4";

static int g_video_format = 0;
static CMVideoFormatDescriptionRef g_fmt_desc = NULL;
static uint64_t g_last_frame_tick = 0;
static uint64_t g_stat_win_tick = 0;
static int g_stat_frames = 0;
static uint64_t g_stat_bytes = 0;

// Persistent VPS/SPS/PPS storage for IDR format description rebuild
static NSMutableArray<NSData *> *g_vps_list = nil;
static NSMutableArray<NSData *> *g_sps_list = nil;
static NSMutableArray<NSData *> *g_pps_list = nil;

// Audio state (Opus -> CoreAudio AudioQueue)
#define AUDIO_NUM_BUFFERS 6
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

static size_t find_start_code(const uint8_t *buf, size_t len, size_t from, size_t *sc_len) {
    for (size_t i = from; i + 3 <= len; i++) {
        if (buf[i] == 0 && buf[i + 1] == 0) {
            if (buf[i + 2] == 1) {
                *sc_len = 3;
                return i;
            }
            if (i + 4 <= len && buf[i + 2] == 0 && buf[i + 3] == 1) {
                *sc_len = 4;
                return i;
            }
        }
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

static int ml_dr_setup(int videoFormat, int width, int height, int redrawRate, void *context, int drFlags) {
    (void)redrawRate; (void)context; (void)drFlags;
    g_video_format = videoFormat;
    atomic_store(&g_vid_w, (uint32_t)width);
    atomic_store(&g_vid_h, (uint32_t)height);
    set_codec_label(videoFormat);

    if (g_fmt_desc) { CFRelease(g_fmt_desc); g_fmt_desc = NULL; }
    g_vps_list = [NSMutableArray array];
    g_sps_list = [NSMutableArray array];
    g_pps_list = [NSMutableArray array];
    g_last_frame_tick = mach_absolute_time();
    g_stat_win_tick = g_last_frame_tick;
    g_stat_frames = 0;
    g_stat_bytes = 0;

    id<FastDeskVideoTarget> v = g_view;
    if (v) {
        dispatch_async(dispatch_get_main_queue(), ^{
            AVSampleBufferDisplayLayer *layer = [v videoDisplayLayer];
            [layer flushAndRemoveImage];
            [v setLiveVideoActive:YES width:(uint32_t)width height:(uint32_t)height];
        });
    }
    return 0;
}

static void ml_dr_cleanup(void) {
    if (g_fmt_desc) { CFRelease(g_fmt_desc); g_fmt_desc = NULL; }
    g_vps_list = nil;
    g_sps_list = nil;
    g_pps_list = nil;
    id<FastDeskVideoTarget> v = g_view;
    if (v) {
        dispatch_async(dispatch_get_main_queue(), ^{
            [[v videoDisplayLayer] flushAndRemoveImage];
            [v setLiveVideoActive:NO width:0 height:0];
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
    return (st == noErr && g_fmt_desc != NULL);
}

static int ml_dr_submit_decode_unit(PDECODE_UNIT du) {
    @autoreleasepool {
        if (!du || !atomic_load(&g_running)) return DR_OK;

        id<FastDeskVideoTarget> v = g_view;
        if (!v) return DR_OK;
        AVSampleBufferDisplayLayer *layer = [v videoDisplayLayer];
        if (!layer) return DR_OK;

        if (layer.status == AVQueuedSampleBufferRenderingStatusFailed) {
            dispatch_async(dispatch_get_main_queue(), ^{ [layer flush]; });
            return DR_NEED_IDR;
        }

        BOOL isIDR = (du->frameType == FRAME_TYPE_IDR);
        if (isIDR) {
            [g_vps_list removeAllObjects];
            [g_sps_list removeAllObjects];
            [g_pps_list removeAllObjects];
        }

        // Gather parameter sets & convert PICDATA NALs to 4-byte HVCC/AVCC length-prefixed block
        NSMutableData *avcc = [NSMutableData dataWithCapacity:(size_t)du->fullLength + 64];
        for (PLENTRY e = du->bufferList; e != NULL; e = e->next) {
            const uint8_t *buf = (const uint8_t *)e->data;
            size_t len = (size_t)e->length;
            if (e->bufferType == BUFFER_TYPE_VPS) {
                extract_nals(buf, len, ^(const uint8_t *nal, size_t nlen) {
                    [g_vps_list addObject:[NSData dataWithBytes:nal length:nlen]];
                });
            } else if (e->bufferType == BUFFER_TYPE_SPS) {
                extract_nals(buf, len, ^(const uint8_t *nal, size_t nlen) {
                    [g_sps_list addObject:[NSData dataWithBytes:nal length:nlen]];
                });
            } else if (e->bufferType == BUFFER_TYPE_PPS) {
                extract_nals(buf, len, ^(const uint8_t *nal, size_t nlen) {
                    [g_pps_list addObject:[NSData dataWithBytes:nal length:nlen]];
                });
            } else if (e->bufferType == BUFFER_TYPE_PICDATA) {
                extract_nals(buf, len, ^(const uint8_t *nal, size_t nlen) {
                    // Some encoders bundle VPS/SPS/PPS inside PICDATA on IDR
                    if (isIDR && (g_video_format & VIDEO_FORMAT_MASK_H265) && nlen > 1) {
                        uint8_t nalType = (nal[0] >> 1) & 0x3F;
                        if (nalType == 32) { [g_vps_list addObject:[NSData dataWithBytes:nal length:nlen]]; return; }
                        if (nalType == 33) { [g_sps_list addObject:[NSData dataWithBytes:nal length:nlen]]; return; }
                        if (nalType == 34) { [g_pps_list addObject:[NSData dataWithBytes:nal length:nlen]]; return; }
                    } else if (isIDR && (g_video_format & VIDEO_FORMAT_MASK_H264) && nlen > 1) {
                        uint8_t nalType = nal[0] & 0x1F;
                        if (nalType == 7) { [g_sps_list addObject:[NSData dataWithBytes:nal length:nlen]]; return; }
                        if (nalType == 8) { [g_pps_list addObject:[NSData dataWithBytes:nal length:nlen]]; return; }
                    }
                    uint32_t beLen = CFSwapInt32HostToBig((uint32_t)nlen);
                    [avcc appendBytes:&beLen length:4];
                    [avcc appendBytes:nal length:nlen];
                });
            }
        }

        if (isIDR) {
            if (!rebuild_format_description()) {
                return DR_NEED_IDR;
            }
        }
        if (!g_fmt_desc || avcc.length == 0) {
            return DR_OK;
        }

        size_t dataLen = avcc.length;
        void *mem = malloc(dataLen);
        if (!mem) return DR_OK;
        memcpy(mem, avcc.bytes, dataLen);

        CMBlockBufferRef blockBuf = NULL;
        OSStatus st = CMBlockBufferCreateWithMemoryBlock(
            kCFAllocatorDefault, mem, dataLen, kCFAllocatorMalloc,
            NULL, 0, dataLen, 0, &blockBuf);
        if (st != kCMBlockBufferNoErr || !blockBuf) {
            free(mem);
            return DR_OK;
        }

        CMSampleBufferRef sbuf = NULL;
        const size_t sampleSizes[1] = { dataLen };
        st = CMSampleBufferCreateReady(
            kCFAllocatorDefault, blockBuf, g_fmt_desc, 1, 0, NULL, 1, sampleSizes, &sbuf);
        CFRelease(blockBuf);
        if (st != noErr || !sbuf) return DR_OK;

        CFArrayRef attachments = CMSampleBufferGetSampleAttachmentsArray(sbuf, true);
        if (attachments && CFArrayGetCount(attachments) > 0) {
            CFMutableDictionaryRef dict = (CFMutableDictionaryRef)CFArrayGetValueAtIndex(attachments, 0);
            CFDictionarySetValue(dict, kCMSampleAttachmentKey_DisplayImmediately, kCFBooleanTrue);
            CFDictionarySetValue(dict, kCMSampleAttachmentKey_DoNotDisplay, kCFBooleanFalse);
        }

        // Enqueue directly into Apple Silicon AVSampleBufferDisplayLayer (zero-copy hardware decode!)
        [layer enqueueSampleBuffer:sbuf];
        CFRelease(sbuf);

        // Update real decoded FPS, frame interval ms, and bitrate Mbps
        uint64_t now = mach_absolute_time();
        double dt = ml_ticks_ms(now - g_last_frame_tick);
        g_last_frame_tick = now;
        if (dt > 0.2 && dt < 250.0) {
            double prev = atomic_load(&g_dec_frame_ms);
            atomic_store(&g_dec_frame_ms, prev > 0.0 ? (prev * 0.85 + dt * 0.15) : dt);
        }
        g_stat_frames++;
        g_stat_bytes += (uint64_t)du->fullLength;
        double winMs = ml_ticks_ms(now - g_stat_win_tick);
        if (winMs >= 400.0) {
            atomic_store(&g_dec_fps, g_stat_frames * 1000.0 / winMs);
            atomic_store(&g_dec_mbps, (g_stat_bytes * 8.0) / (winMs * 1000.0));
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

static int ml_ar_init(int audioConfiguration, const POPUS_MULTISTREAM_CONFIGURATION opusConfig, void *context, int arFlags) {
    (void)audioConfiguration; (void)context; (void)arFlags;
    int err = 0;
    g_audio_channels = opusConfig->channelCount;
    g_audio_samples_per_frame = opusConfig->samplesPerFrame;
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
        AudioQueueAllocateBuffer(g_audio_q, bufBytes, &g_audio_bufs[i]);
    }
    AudioQueueStart(g_audio_q, NULL);
    return 0;
}

static void ml_ar_cleanup(void) {
    if (g_audio_q) {
        AudioQueueStop(g_audio_q, true);
        AudioQueueDispose(g_audio_q, true);
        g_audio_q = NULL;
    }
    if (g_opus) {
        opus_multistream_decoder_destroy(g_opus);
        g_opus = NULL;
    }
}

static void ml_ar_decode_and_play(char *sampleData, int sampleLength) {
    if (!g_opus || !g_audio_q) return;
    int slot = -1;
    for (int i = 0; i < AUDIO_NUM_BUFFERS; i++) {
        int expected = 0;
        if (atomic_compare_exchange_strong(&g_audio_buf_busy[i], &expected, 1)) {
            slot = i;
            break;
        }
    }
    if (slot < 0) return; // drop audio frame if queue full (preserve zero latency)

    AudioQueueBufferRef buf = g_audio_bufs[slot];
    int16_t *pcm = (int16_t *)buf->mAudioData;
    int decoded = opus_multistream_decode(
        g_opus, (const unsigned char *)sampleData, sampleLength, pcm, g_audio_samples_per_frame, 0);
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
    }
}

// ================= CONNECTION LISTENER CALLBACKS =================

static void ml_cl_stage_starting(int stage) {
    char buf[96];
    snprintf(buf, sizeof(buf), "连接中: %s", LiGetStageName(stage));
    set_status(buf);
}

static void ml_cl_stage_failed(int stage, int err) {
    char buf[120];
    snprintf(buf, sizeof(buf), "失败(%s: %d)", LiGetStageName(stage), err);
    set_status(buf);
    atomic_store(&g_connected, false);
}

static void ml_cl_connection_started(void) {
    atomic_store(&g_connected, true);
    set_status("UDP P2P 已连接");
}

static void ml_cl_connection_terminated(int err) {
    atomic_store(&g_connected, false);
    char buf[96];
    snprintf(buf, sizeof(buf), "连接已中断 (%d)", err);
    set_status(buf);
}

static void ml_cl_log(const char *fmt, ...) {
    (void)fmt;
}

// ================= PUBLIC ENGINE API =================

void fd_ml_start_async(id<FastDeskVideoTarget> view, const FastDeskMoonlightParams *params) {
    if (!params) return;
    fd_ml_stop();

    g_view = view;
    atomic_store(&g_running, true);
    atomic_store(&g_connected, false);
    atomic_store(&g_dec_fps, 0.0);
    atomic_store(&g_dec_frame_ms, 0.0);
    atomic_store(&g_dec_mbps, 0.0);
    set_status("正在建立 RTSP 会话...");

    // Deep-copy strings for background thread
    NSString *addr = [NSString stringWithUTF8String:params->address ?: ""];
    NSString *appVer = [NSString stringWithUTF8String:params->app_version ?: "7.1.431.-1"];
    NSString *gfeVer = [NSString stringWithUTF8String:params->gfe_version ?: "3.23.0.74"];
    NSString *rtsp = [NSString stringWithUTF8String:params->rtsp_session_url ?: ""];
    FastDeskMoonlightParams copy = *params;

    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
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
        cl.stageStarting = ml_cl_stage_starting;
        cl.stageFailed = ml_cl_stage_failed;
        cl.connectionStarted = ml_cl_connection_started;
        cl.connectionTerminated = ml_cl_connection_terminated;
        cl.logMessage = ml_cl_log;

        DECODER_RENDERER_CALLBACKS dr;
        LiInitializeVideoCallbacks(&dr);
        dr.setup = ml_dr_setup;
        dr.cleanup = ml_dr_cleanup;
        dr.submitDecodeUnit = ml_dr_submit_decode_unit;
        dr.capabilities = CAPABILITY_DIRECT_SUBMIT |
                          CAPABILITY_REFERENCE_FRAME_INVALIDATION_HEVC |
                          CAPABILITY_REFERENCE_FRAME_INVALIDATION_AVC;

        AUDIO_RENDERER_CALLBACKS ar;
        LiInitializeAudioCallbacks(&ar);
        ar.init = ml_ar_init;
        ar.cleanup = ml_ar_cleanup;
        ar.decodeAndPlaySample = ml_ar_decode_and_play;
        ar.capabilities = CAPABILITY_DIRECT_SUBMIT;

        int rc = LiStartConnection(&sinfo, &scfg, &cl, &dr, &ar, NULL, 0, NULL, 0);
        if (rc != 0) {
            atomic_store(&g_connected, false);
            atomic_store(&g_running, false);
        }
    });
}

void fd_ml_stop(void) {
    bool was = atomic_exchange(&g_running, false);
    atomic_store(&g_connected, false);
    if (was) {
        LiInterruptConnection();
        LiStopConnection();
    }
    set_status("已断开");
}

void fd_ml_set_audio_muted(bool muted) {
    atomic_store(&g_audio_muted, muted);
}

void fd_ml_send_mouse_pos(short x, short y, short refW, short refH) {
    if (atomic_load(&g_connected)) {
        LiSendMousePositionEvent(x, y, refW, refH);
    }
}

void fd_ml_send_mouse_rel(short dx, short dy) {
    if (atomic_load(&g_connected)) {
        LiSendMouseMoveEvent(dx, dy);
    }
}

void fd_ml_send_mouse_btn(bool pressed, int button) {
    if (atomic_load(&g_connected)) {
        LiSendMouseButtonEvent(pressed ? BUTTON_ACTION_PRESS : BUTTON_ACTION_RELEASE, button);
    }
}

void fd_ml_send_scroll(short v_amount, short h_amount) {
    if (!atomic_load(&g_connected)) return;
    if (v_amount != 0) LiSendHighResScrollEvent(v_amount);
    if (h_amount != 0) LiSendHighResHScrollEvent(h_amount);
}

void fd_ml_send_key(short vk, bool down, char mods) {
    if (atomic_load(&g_connected) && vk != 0) {
        LiSendKeyboardEvent(vk, down ? KEY_ACTION_DOWN : KEY_ACTION_UP, mods);
    }
}

void fd_ml_get_stream_state(bool *connected, double *fps, double *frame_ms, double *mbps,
                            uint32_t *vid_w, uint32_t *vid_h,
                            char *status_buf, size_t status_sz,
                            char *codec_buf, size_t codec_sz) {
    if (connected) *connected = atomic_load(&g_connected);
    if (fps) *fps = atomic_load(&g_dec_fps);
    if (frame_ms) *frame_ms = atomic_load(&g_dec_frame_ms);
    if (mbps) *mbps = atomic_load(&g_dec_mbps);
    if (vid_w) *vid_w = atomic_load(&g_vid_w);
    if (vid_h) *vid_h = atomic_load(&g_vid_h);
    pthread_mutex_lock(&g_ml_lock);
    if (status_buf && status_sz > 0) snprintf(status_buf, status_sz, "%s", g_status_text);
    if (codec_buf && codec_sz > 0) snprintf(codec_buf, codec_sz, "%s", g_codec_label);
    pthread_mutex_unlock(&g_ml_lock);
}

#import "fastdesk_mac_internal.h"
#import <VideoToolbox/VideoToolbox.h>
#include "Limelight.h"
#include <opus/opus_multistream.h>
#import <AudioToolbox/AudioToolbox.h>
#import <mach/mach_time.h>
#import <os/lock.h>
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
static os_unfair_lock g_layer_lock = OS_UNFAIR_LOCK_INIT;
static __weak id<FastDeskVideoTarget> g_view = nil;
static _Atomic bool g_running = false;
static _Atomic bool g_connected = false;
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
static uint64_t g_last_frame_tick = 0;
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
    uint64_t setupGen = atomic_load(&g_session_gen);
    atomic_store(&g_active_setup_gen, setupGen);
    atomic_store(&g_first_idr_shown, false);
    g_vps_list = [NSMutableArray array];
    g_sps_list = [NSMutableArray array];
    g_pps_list = [NSMutableArray array];
    g_last_frame_tick = mach_absolute_time();
    g_stat_win_tick = g_last_frame_tick;
    g_loss_win_tick = g_last_frame_tick;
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
    if (g_fmt_desc) { CFRelease(g_fmt_desc); g_fmt_desc = NULL; }
    uint64_t mySetupGen = atomic_load(&g_active_setup_gen);
    atomic_store(&g_first_idr_shown, false);
    g_vps_list = nil;
    g_sps_list = nil;
    g_pps_list = nil;
    id<FastDeskVideoTarget> v = g_view;
    if (v) {
        dispatch_async(dispatch_get_main_queue(), ^{
            os_unfair_lock_lock(&g_layer_lock);
            // Never flush a newer session's freshly enqueued IDR during hot-restart
            bool should_flush = (atomic_load(&g_session_gen) == mySetupGen) && !atomic_load(&g_first_idr_shown);
            if (should_flush) {
                [[v videoDisplayLayer] flushAndRemoveImage];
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

        if (layer.status == AVQueuedSampleBufferRenderingStatusFailed) {
            fprintf(stderr, "[FastDesk] AVSampleBufferDisplayLayer FAILED: %s — recreating layer\n",
                    layer.error.localizedDescription.UTF8String ?: "unknown");
            layer = [v recreateVideoDisplayLayer];
            if (g_fmt_desc) { CFRelease(g_fmt_desc); g_fmt_desc = NULL; }
            atomic_store(&g_first_idr_shown, false);
            return DR_NEED_IDR;
        }
        if (@available(macOS 11.0, *)) {
            if (layer.requiresFlushToResumeDecoding) {
                [layer flush];
                atomic_store(&g_first_idr_shown, false);
                return DR_NEED_IDR;
            }
        }

        BOOL isIDR = (du->frameType == FRAME_TYPE_IDR);
        if (isIDR) {
            [g_vps_list removeAllObjects];
            [g_sps_list removeAllObjects];
            [g_pps_list removeAllObjects];
        }

        void (^addUnique)(NSMutableArray<NSData *> *, const uint8_t *, size_t) =
            ^(NSMutableArray<NSData *> *arr, const uint8_t *nal, size_t nlen) {
                NSData *d = [NSData dataWithBytes:nal length:nlen];
                if (![arr containsObject:d]) {
                    [arr addObject:d];
                }
            };

        // CRITICAL: Moonlight splits a single NAL unit across many ~1024-byte BUFFER_TYPE_PICDATA LENTRY chunks!
        // We MUST concatenate all PICDATA chunks into one contiguous Annex-B buffer BEFORE splitting NALs.
        NSMutableData *rawPic = [NSMutableData dataWithCapacity:(size_t)du->fullLength + 16];
        for (PLENTRY e = du->bufferList; e != NULL; e = e->next) {
            const uint8_t *buf = (const uint8_t *)e->data;
            size_t len = (size_t)e->length;
            if (len == 0) continue;
            if (e->bufferType == BUFFER_TYPE_VPS) {
                extract_nals(buf, len, ^(const uint8_t *nal, size_t nlen) {
                    addUnique(g_vps_list, nal, nlen);
                });
            } else if (e->bufferType == BUFFER_TYPE_SPS) {
                extract_nals(buf, len, ^(const uint8_t *nal, size_t nlen) {
                    addUnique(g_sps_list, nal, nlen);
                });
            } else if (e->bufferType == BUFFER_TYPE_PPS) {
                extract_nals(buf, len, ^(const uint8_t *nal, size_t nlen) {
                    addUnique(g_pps_list, nal, nlen);
                });
            } else if (e->bufferType == BUFFER_TYPE_PICDATA) {
                [rawPic appendBytes:buf length:len];
            }
        }

        // Convert assembled Annex-B picture bitstream into 4-byte HVCC/AVCC length-prefixed NAL units
        NSMutableData *avcc = [NSMutableData dataWithCapacity:rawPic.length + 64];
        __block int nalCount = 0;
        if (rawPic.length > 0) {
            extract_nals((const uint8_t *)rawPic.bytes, rawPic.length, ^(const uint8_t *nal, size_t nlen) {
                if (nlen == 0) return;
                if ((g_video_format & VIDEO_FORMAT_MASK_H265) && nlen > 1) {
                    uint8_t nalType = (nal[0] >> 1) & 0x3F;
                    if (nalType == 32) { if (isIDR) addUnique(g_vps_list, nal, nlen); return; }
                    if (nalType == 33) { if (isIDR) addUnique(g_sps_list, nal, nlen); return; }
                    if (nalType == 34) { if (isIDR) addUnique(g_pps_list, nal, nlen); return; }
                    if (nalType == 35) { return; } // Skip AUD
                } else if ((g_video_format & VIDEO_FORMAT_MASK_H264) && nlen > 1) {
                    uint8_t nalType = nal[0] & 0x1F;
                    if (nalType == 7) { if (isIDR) addUnique(g_sps_list, nal, nlen); return; }
                    if (nalType == 8) { if (isIDR) addUnique(g_pps_list, nal, nlen); return; }
                    if (nalType == 9) { return; } // Skip AUD
                }
                uint32_t beLen = CFSwapInt32HostToBig((uint32_t)nlen);
                [avcc appendBytes:&beLen length:4];
                [avcc appendBytes:nal length:nlen];
                nalCount++;
            });
        }

        if (isIDR) {
            if (!rebuild_format_description()) {
                return DR_NEED_IDR;
            }
        }
        if (!g_fmt_desc) {
            return DR_NEED_IDR;
        }
        if (avcc.length == 0) {
            return isIDR ? DR_NEED_IDR : DR_OK;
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

        // Enqueue directly into Apple Silicon AVSampleBufferDisplayLayer (zero-copy hardware decode!)
        // Serialized with ml_dr_setup/ml_dr_cleanup flush via g_layer_lock so IDR #1 is never flushed post-enqueue.
        os_unfair_lock_lock(&g_layer_lock);
        [layer enqueueSampleBuffer:sbuf];
        bool idr_became_live = false;
        if (isIDR && layer.status != AVQueuedSampleBufferRenderingStatusFailed) {
            if (!atomic_load(&g_first_idr_shown)) {
                atomic_store(&g_first_idr_shown, true);
                idr_became_live = true;
            }
        }
        os_unfair_lock_unlock(&g_layer_lock);
        CFRelease(sbuf);

        if (isIDR) {
            fprintf(stderr, "[FastDesk] IDR #%d enqueued: %zu bytes (%d NALs), layer.status=%ld err=%s\n",
                    du->frameNumber, dataLen, nalCount, (long)layer.status,
                    layer.error ? layer.error.localizedDescription.UTF8String : "none");
            if (layer.status == AVQueuedSampleBufferRenderingStatusFailed) {
                return DR_NEED_IDR;
            }
            if (idr_became_live) {
                [v setLiveVideoActive:YES width:atomic_load(&g_vid_w) height:atomic_load(&g_vid_h)];
            }
        }

        // Update real decoded FPS, frame interval ms, bitrate Mbps, host encode latency,
        // frame receive/reassembly ms, and frame-gap loss %.
        uint64_t now = mach_absolute_time();
        double dt = ml_ticks_ms(now - g_last_frame_tick);
        g_last_frame_tick = now;
        if (dt > 0.2 && dt < 250.0) {
            double prev = atomic_load(&g_dec_frame_ms);
            atomic_store(&g_dec_frame_ms, prev > 0.0 ? (prev * 0.85 + dt * 0.15) : dt);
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

static void ml_ar_cleanup(void);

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
    if (AudioQueueStart(g_audio_q, NULL) != noErr) {
        ml_ar_cleanup();
        return -1;
    }
    return 0;
}

static void ml_ar_cleanup(void) {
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
    if (!buf || !buf->mAudioData) {
        atomic_store(&g_audio_buf_busy[slot], 0);
        return;
    }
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
        cl.stageStarting = ml_cl_stage_starting;
        cl.stageFailed = ml_cl_stage_failed;
        cl.connectionStarted = ml_cl_connection_started;
        cl.connectionTerminated = ml_cl_connection_terminated;
        cl.logMessage = ml_cl_log;

        DECODER_RENDERER_CALLBACKS dr;
        LiInitializeVideoCallbacks(&dr);
        dr.setup = ml_dr_setup;
        dr.cleanup = ml_dr_cleanup;
        dr.submitDecodeUnit = effectiveSubmit;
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

void fd_ml_send_special_combo(int combo_id) {
    if (!atomic_load(&g_connected)) return;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        if (!atomic_load(&g_connected)) return;
        if (combo_id == 0) {
            // Ctrl + Alt + Delete
            char mods = MODIFIER_CTRL | MODIFIER_ALT;
            LiSendKeyboardEvent(0xA2, KEY_ACTION_DOWN, MODIFIER_CTRL);
            LiSendKeyboardEvent(0xA4, KEY_ACTION_DOWN, mods);
            LiSendKeyboardEvent(0x2E, KEY_ACTION_DOWN, mods);
            usleep(25000);
            if (!atomic_load(&g_connected)) return;
            LiSendKeyboardEvent(0x2E, KEY_ACTION_UP, mods);
            LiSendKeyboardEvent(0xA4, KEY_ACTION_UP, MODIFIER_CTRL);
            LiSendKeyboardEvent(0xA2, KEY_ACTION_UP, 0);
        } else if (combo_id == 1) {
            // Ctrl + Shift + Esc (Task Manager)
            char mods = MODIFIER_CTRL | MODIFIER_SHIFT;
            LiSendKeyboardEvent(0xA2, KEY_ACTION_DOWN, MODIFIER_CTRL);
            LiSendKeyboardEvent(0xA0, KEY_ACTION_DOWN, mods);
            LiSendKeyboardEvent(0x1B, KEY_ACTION_DOWN, mods);
            usleep(25000);
            if (!atomic_load(&g_connected)) return;
            LiSendKeyboardEvent(0x1B, KEY_ACTION_UP, mods);
            LiSendKeyboardEvent(0xA0, KEY_ACTION_UP, MODIFIER_CTRL);
            LiSendKeyboardEvent(0xA2, KEY_ACTION_UP, 0);
        } else if (combo_id == 2) {
            // Win + D (Show Desktop)
            LiSendKeyboardEvent(0x5B, KEY_ACTION_DOWN, MODIFIER_META);
            LiSendKeyboardEvent(0x44, KEY_ACTION_DOWN, MODIFIER_META);
            usleep(25000);
            if (!atomic_load(&g_connected)) return;
            LiSendKeyboardEvent(0x44, KEY_ACTION_UP, MODIFIER_META);
            LiSendKeyboardEvent(0x5B, KEY_ACTION_UP, 0);
        } else if (combo_id == 3) {
            // Win + L (Lock Screen)
            LiSendKeyboardEvent(0x5B, KEY_ACTION_DOWN, MODIFIER_META);
            LiSendKeyboardEvent(0x4C, KEY_ACTION_DOWN, MODIFIER_META);
            usleep(25000);
            if (!atomic_load(&g_connected)) return;
            LiSendKeyboardEvent(0x4C, KEY_ACTION_UP, MODIFIER_META);
            LiSendKeyboardEvent(0x5B, KEY_ACTION_UP, 0);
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
    if (fps) *fps = atomic_load(&g_dec_fps);
    if (frame_ms) *frame_ms = atomic_load(&g_dec_frame_ms);
    if (mbps) *mbps = atomic_load(&g_dec_mbps);
    if (vid_w) *vid_w = atomic_load(&g_vid_w);
    if (vid_h) *vid_h = atomic_load(&g_vid_h);
    if (host_proc_ms) *host_proc_ms = atomic_load(&g_host_proc_ms);
    if (rx_ms) *rx_ms = atomic_load(&g_rx_assemble_ms);
    if (loss_pct) *loss_pct = atomic_load(&g_loss_pct);
    uint32_t estRtt = 0, estVar = 0;
    if (conn) {
        if (!LiGetEstimatedRttInfo(&estRtt, &estVar)) {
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
static _Atomic uint32_t g_probe_vt_fourcc = 0;
static _Atomic double g_probe_vt_luma = 0.0;
static VTDecompressionSessionRef g_probe_vt_session = NULL;
static CMVideoFormatDescriptionRef g_probe_vt_fmt = NULL;

static void probe_vt_cb(void *decompressionOutputRefCon, void *sourceFrameRefCon,
                        OSStatus status, VTDecodeInfoFlags infoFlags,
                        CVImageBufferRef imageBuffer, CMTime pts, CMTime duration) {
    (void)decompressionOutputRefCon; (void)sourceFrameRefCon; (void)infoFlags; (void)pts; (void)duration;
    if (status != noErr || !imageBuffer) {
        fprintf(stderr, "[FastDesk Probe] VT callback error: status=%d\n", (int)status);
        return;
    }
    int n = atomic_fetch_add(&g_probe_vt_decoded, 1) + 1;
    if (n == 1 || n == 30) {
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
        char fourcc[5] = { (char)(pf >> 24), (char)(pf >> 16), (char)(pf >> 8), (char)pf, 0 };
        fprintf(stderr, "[FastDesk Probe] VT frame #%d: %zux%zu fmt='%s' avgByte=%.2f\n",
                n, w, h, fourcc, avg);
    }
}

static int probe_submit_du(PDECODE_UNIT du) {
    // First run the real AVSampleBufferDisplayLayer path
    int rc = ml_dr_submit_decode_unit(du);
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

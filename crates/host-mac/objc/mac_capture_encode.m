#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <VideoToolbox/VideoToolbox.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <mach/mach_time.h>
#import <os/lock.h>
#import <stdatomic.h>
#import <stdint.h>
#import <stdbool.h>
#import <string.h>
#import <dlfcn.h>
#import <math.h>
#ifdef FD_HAS_OPUS
#include <opus.h>
#endif

typedef void (*fd_host_frame_cb)(
    void *ctx,
    const uint8_t *annexb_data,
    size_t annexb_len,
    bool is_idr,
    uint32_t pts_90khz,
    uint16_t encode_tenths_ms
);

typedef void (*fd_host_audio_cb)(
    void *ctx,
    const uint8_t *opus_data,
    size_t opus_len
);

static uint64_t fd_now_us(void) {
    static mach_timebase_info_data_t tb = {0};
    if (tb.denom == 0) mach_timebase_info(&tb);
    return (mach_absolute_time() * tb.numer / tb.denom) / 1000ULL;
}

@interface FdMacCaptureSession : NSObject <SCStreamOutput, SCStreamDelegate> {
@public
    int _width;
    int _height;
    int _fps;
    int _bitrateKbps;
    int _codecMode; // 0=H264, 1=HEVC 8-bit, 2=HEVC 10-bit, 3=HEVC 10-bit 4:4:4
    uint32_t _targetDisplayId;
    bool _captureAudio;
    bool _isHevc;
    fd_host_frame_cb _cb;
    fd_host_audio_cb _audioCb;
    void *_cbCtx;

    dispatch_queue_t _captureQueue;
    dispatch_queue_t _audioQueue;
    dispatch_source_t _keepaliveTimer;
    SCStream *_stream;
    SCStreamConfiguration *_config;
    VTCompressionSessionRef _vt;
#ifdef FD_HAS_OPUS
    OpusEncoder *_opus;
    float _pcmFifo[4800]; // up to 50ms of 48kHz interleaved stereo floats
    size_t _pcmFifoFrames;
#endif

    os_unfair_lock _lock;
    CVPixelBufferRef _lastPixelBuf;
    uint64_t _startUs;
    uint64_t _lastEmitUs;
    uint64_t _frameSeq;
    _Atomic bool _running;
    _Atomic bool _forceIdr;
}
- (BOOL)startCapture;
- (void)stopCapture;
- (void)setCursorInPicture:(BOOL)enabled;
- (void)encodePixelBuffer:(CVPixelBufferRef)pb forceKey:(BOOL)forceKey;
@end

static void fd_vt_output_cb(void *outputCallbackRefCon,
                            void *sourceFrameRefCon,
                            OSStatus status,
                            VTEncodeInfoFlags infoFlags,
                            CMSampleBufferRef sampleBuffer) {
    (void)infoFlags;
    uint64_t submitUs = (uint64_t)(uintptr_t)sourceFrameRefCon;
    if (status != noErr || !sampleBuffer || !CMSampleBufferDataIsReady(sampleBuffer)) {
        return;
    }
    FdMacCaptureSession *sess = (__bridge FdMacCaptureSession *)outputCallbackRefCon;
    if (!sess || !atomic_load(&sess->_running)) {
        return;
    }

    uint64_t nowUs = fd_now_us();
    uint64_t encUs = (nowUs > submitUs) ? (nowUs - submitUs) : 0;
    uint16_t encTenthsMs = (uint16_t)(encUs / 100ULL);
    if (encTenthsMs > 5000) encTenthsMs = 5000;

    bool isIdr = true;
    CFArrayRef attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, false);
    if (attachments && CFArrayGetCount(attachments) > 0) {
        CFDictionaryRef dict = (CFDictionaryRef)CFArrayGetValueAtIndex(attachments, 0);
        if (dict && CFDictionaryContainsKey(dict, kCMSampleAttachmentKey_NotSync)) {
            CFBooleanRef notSync = (CFBooleanRef)CFDictionaryGetValue(dict, kCMSampleAttachmentKey_NotSync);
            if (notSync == kCFBooleanTrue) {
                isIdr = false;
            }
        }
    }

    static const uint8_t startCode[4] = {0x00, 0x00, 0x00, 0x01};
    NSMutableData *annexB = [[NSMutableData alloc] initWithCapacity:65536];

    CMFormatDescriptionRef fmt = CMSampleBufferGetFormatDescription(sampleBuffer);
    int nalLenSize = 4;

    if (sess->_isHevc) {
        if (isIdr && fmt) {
            size_t psCount = 0;
            int headerLen = 4;
            if (CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(fmt, 0, NULL, NULL, &psCount, &headerLen) == noErr) {
                nalLenSize = (headerLen > 0 && headerLen <= 4) ? headerLen : 4;
                for (size_t i = 0; i < psCount; i++) {
                    const uint8_t *psPtr = NULL;
                    size_t psLen = 0;
                    if (CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(fmt, i, &psPtr, &psLen, NULL, NULL) == noErr && psPtr && psLen > 0) {
                        [annexB appendBytes:startCode length:4];
                        [annexB appendBytes:psPtr length:psLen];
                    }
                }
            }
        } else if (fmt) {
            int headerLen = 4;
            if (CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(fmt, 0, NULL, NULL, NULL, &headerLen) == noErr && headerLen > 0 && headerLen <= 4) {
                nalLenSize = headerLen;
            }
        }
    } else {
        if (isIdr && fmt) {
            size_t psCount = 0;
            int headerLen = 4;
            if (CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, 0, NULL, NULL, &psCount, &headerLen) == noErr) {
                nalLenSize = (headerLen > 0 && headerLen <= 4) ? headerLen : 4;
                for (size_t i = 0; i < psCount; i++) {
                    const uint8_t *psPtr = NULL;
                    size_t psLen = 0;
                    if (CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, i, &psPtr, &psLen, NULL, NULL) == noErr && psPtr && psLen > 0) {
                        [annexB appendBytes:startCode length:4];
                        [annexB appendBytes:psPtr length:psLen];
                    }
                }
            }
        } else if (fmt) {
            int headerLen = 4;
            if (CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, 0, NULL, NULL, NULL, &headerLen) == noErr && headerLen > 0 && headerLen <= 4) {
                nalLenSize = headerLen;
            }
        }
    }

    CMBlockBufferRef blockBuf = CMSampleBufferGetDataBuffer(sampleBuffer);
    if (!blockBuf) return;

    size_t lengthAtOffset = 0;
    size_t totalLen = 0;
    char *dataPtr = NULL;
    NSMutableData *contigStorage = nil;
    if (CMBlockBufferGetDataPointer(blockBuf, 0, &lengthAtOffset, &totalLen, &dataPtr) != kCMBlockBufferNoErr || !dataPtr || totalLen == 0) {
        return;
    }
    if (lengthAtOffset < totalLen) {
        // Non-contiguous CMBlockBuffer: copy safely into contiguous scratch buffer before walking NALs
        contigStorage = [[NSMutableData alloc] initWithLength:totalLen];
        if (CMBlockBufferCopyDataBytes(blockBuf, 0, totalLen, contigStorage.mutableBytes) != kCMBlockBufferNoErr) {
            return;
        }
        dataPtr = (char *)contigStorage.mutableBytes;
    }

    size_t offset = 0;
    while (offset + (size_t)nalLenSize <= totalLen) {
        uint32_t nalLen = 0;
        for (int b = 0; b < nalLenSize; b++) {
            nalLen = (nalLen << 8) | (uint8_t)dataPtr[offset + (size_t)b];
        }
        offset += (size_t)nalLenSize;
        if (nalLen == 0 || offset + nalLen > totalLen) {
            break;
        }
        [annexB appendBytes:startCode length:4];
        [annexB appendBytes:(dataPtr + offset) length:nalLen];
        offset += nalLen;
    }

    if (annexB.length == 0) return;

    os_unfair_lock_lock(&sess->_lock);
    sess->_lastEmitUs = nowUs;
    uint64_t elapsedUs = (nowUs > sess->_startUs) ? (nowUs - sess->_startUs) : 0;
    os_unfair_lock_unlock(&sess->_lock);

    uint32_t pts90 = (uint32_t)((elapsedUs * 90ULL) / 1000ULL);
    if (sess->_cb) {
        sess->_cb(sess->_cbCtx, (const uint8_t *)annexB.bytes, annexB.length, isIdr, pts90, encTenthsMs);
    }
}

@implementation FdMacCaptureSession

- (instancetype)initWithWidth:(int)w height:(int)h fps:(int)fps bitrateKbps:(int)kbps codecMode:(int)mode targetDisplayId:(uint32_t)targetDisplayId captureAudio:(bool)captureAudio cb:(fd_host_frame_cb)cb audioCb:(fd_host_audio_cb)audioCb ctx:(void *)ctx {
    self = [super init];
    if (self) {
        _width = (w > 64 ? w : 1920) & ~1;
        _height = (h > 64 ? h : 1080) & ~1;
        _fps = (fps >= 15 && fps <= 240) ? fps : 60;
        _bitrateKbps = (kbps >= 1000) ? kbps : 40000;
        _codecMode = mode;
        _targetDisplayId = targetDisplayId;
        _captureAudio = captureAudio && (audioCb != NULL);
        _isHevc = (mode != 0);
        _cb = cb;
        _audioCb = audioCb;
        _cbCtx = ctx;
        _lock = OS_UNFAIR_LOCK_INIT;
        _captureQueue = dispatch_queue_create("com.fastdesk.host.mac.capture", DISPATCH_QUEUE_SERIAL);
        _audioQueue = dispatch_queue_create("com.fastdesk.host.mac.audio", DISPATCH_QUEUE_SERIAL);
#ifdef FD_HAS_OPUS
        _opus = NULL;
        _pcmFifoFrames = 0;
#endif
        _startUs = fd_now_us();
        _lastEmitUs = 0;
        atomic_store(&_running, false);
        atomic_store(&_forceIdr, true);
    }
    return self;
}

- (BOOL)setupEncoder {
    CMVideoCodecType codecType = _isHevc ? kCMVideoCodecType_HEVC : kCMVideoCodecType_H264;
    NSDictionary *encSpec = @{
        (id)kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder: @YES,
    };
    // Explicitly request Full-Range YCbCr source buffer attributes so VideoToolbox
    // always encodes and signals genuine BT.709 Full-Range VUI (including when
    // converting 10-bit ARGB2101010LEPacked for HEVC Main44410 / Main10).
    OSType vtSrcPixFmt = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange;
    if (_codecMode == 3) {
        vtSrcPixFmt = kCVPixelFormatType_444YpCbCr10BiPlanarFullRange;
    } else if (_codecMode == 2) {
        vtSrcPixFmt = kCVPixelFormatType_420YpCbCr10BiPlanarFullRange;
    }
    NSDictionary *srcAttrs = @{
        (id)kCVPixelBufferPixelFormatTypeKey: @(vtSrcPixFmt),
    };

    OSStatus st = VTCompressionSessionCreate(
        kCFAllocatorDefault,
        _width,
        _height,
        codecType,
        (__bridge CFDictionaryRef)encSpec,
        (__bridge CFDictionaryRef)srcAttrs,
        kCFAllocatorDefault,
        fd_vt_output_cb,
        (__bridge void *)self,
        &_vt
    );
    if (st != noErr || !_vt) {
        return NO;
    }

    VTSessionSetProperty(_vt, kVTCompressionPropertyKey_RealTime, kCFBooleanTrue);
    VTSessionSetProperty(_vt, kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse);
    VTSessionSetProperty(_vt, kVTCompressionPropertyKey_AllowTemporalCompression, kCFBooleanTrue);

    int maxGop = _fps * 5;
    CFNumberRef gopNum = CFNumberCreate(kCFAllocatorDefault, kCFNumberIntType, &maxGop);
    VTSessionSetProperty(_vt, kVTCompressionPropertyKey_MaxKeyFrameInterval, gopNum);
    CFRelease(gopNum);

    CFNumberRef fpsNum = CFNumberCreate(kCFAllocatorDefault, kCFNumberIntType, &_fps);
    VTSessionSetProperty(_vt, kVTCompressionPropertyKey_ExpectedFrameRate, fpsNum);
    CFRelease(fpsNum);

    int64_t avgBps = (int64_t)_bitrateKbps * 1000LL;
    CFNumberRef bpsNum = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt64Type, &avgBps);
    VTSessionSetProperty(_vt, kVTCompressionPropertyKey_AverageBitRate, bpsNum);
    CFRelease(bpsNum);

    // Smooth CBR-like peak cap at 1.35x over 250ms to prevent UDP micro-burst drops
    int64_t peakBytesPerSec = (avgBps / 8LL) * 135LL / 100LL;
    double limitSecs = 0.25;
    NSArray *limits = @[@(peakBytesPerSec), @(limitSecs)];
    VTSessionSetProperty(_vt, kVTCompressionPropertyKey_DataRateLimits, (__bridge CFArrayRef)limits);

    VTSessionSetProperty(_vt, kVTCompressionPropertyKey_ColorPrimaries, kCVImageBufferColorPrimaries_ITU_R_709_2);
    VTSessionSetProperty(_vt, kVTCompressionPropertyKey_TransferFunction, kCVImageBufferTransferFunction_ITU_R_709_2);
    VTSessionSetProperty(_vt, kVTCompressionPropertyKey_YCbCrMatrix, kCVImageBufferYCbCrMatrix_ITU_R_709_2);

    if (_isHevc) {
        if (_codecMode == 3) {
            OSStatus pSt = VTSessionSetProperty(_vt, kVTCompressionPropertyKey_ProfileLevel, CFSTR("HEVC_Main44410_AutoLevel"));
            if (pSt != noErr) {
                VTSessionSetProperty(_vt, kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_HEVC_Main10_AutoLevel);
            }
        } else if (_codecMode == 2) {
            VTSessionSetProperty(_vt, kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_HEVC_Main10_AutoLevel);
        } else {
            VTSessionSetProperty(_vt, kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_HEVC_Main_AutoLevel);
        }
    } else {
        VTSessionSetProperty(_vt, kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_H264_High_AutoLevel);
        VTSessionSetProperty(_vt, kVTCompressionPropertyKey_H264EntropyMode, kVTH264EntropyMode_CABAC);
    }

    VTCompressionSessionPrepareToEncodeFrames(_vt);
    return YES;
}

- (void)encodePixelBuffer:(CVPixelBufferRef)pb forceKey:(BOOL)forceKey {
    if (!pb || !_vt || !atomic_load(&_running)) return;
    bool wantIdr = forceKey || atomic_exchange(&_forceIdr, false);
    NSDictionary *frameProps = wantIdr
        ? @{ (id)kVTEncodeFrameOptionKey_ForceKeyFrame: @YES }
        : nil;
    uint64_t submitUs = fd_now_us();
    uint64_t relUs = (submitUs >= _startUs) ? (submitUs - _startUs) : 0;
    _frameSeq++;
    // Real wall-clock PTS prevents VideoToolbox rate-control from mis-estimating bitrate
    // across static-screen pauses where SCStream stops delivering frames.
    CMTime pts = CMTimeMake((int64_t)relUs, 1000000);
    CMTime dur = kCMTimeInvalid;
    VTCompressionSessionEncodeFrame(
        _vt,
        pb,
        pts,
        dur,
        (__bridge CFDictionaryRef)frameProps,
        (void *)(uintptr_t)submitUs,
        NULL
    );
}

- (void)handleAudioSampleBuffer:(CMSampleBufferRef)sampleBuffer {
#ifdef FD_HAS_OPUS
    if (!_opus || !_audioCb || !atomic_load(&_running)) return;
    CMFormatDescriptionRef fmt = CMSampleBufferGetFormatDescription(sampleBuffer);
    if (!fmt) return;
    const AudioStreamBasicDescription *asbd = CMAudioFormatDescriptionGetStreamBasicDescription(fmt);
    if (!asbd || asbd->mFormatID != kAudioFormatLinearPCM || !(asbd->mFormatFlags & kAudioFormatFlagIsFloat)) {
        return;
    }

    size_t numSamples = (size_t)CMSampleBufferGetNumSamples(sampleBuffer);
    if (numSamples == 0) return;

    // Reserve AudioBufferList with up to 4 buffers (handles both interleaved and planar stereo)
    uint8_t ablStorage[sizeof(AudioBufferList) + 4 * sizeof(AudioBuffer)];
    AudioBufferList *abl = (AudioBufferList *)ablStorage;
    CMBlockBufferRef retainedBlock = NULL;
    OSStatus st = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
        sampleBuffer,
        NULL,
        abl,
        sizeof(ablStorage),
        kCFAllocatorDefault,
        kCFAllocatorDefault,
        kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
        &retainedBlock
    );
    if (st != noErr || abl->mNumberBuffers == 0) {
        if (retainedBlock) CFRelease(retainedBlock);
        return;
    }

    const size_t capFrames = sizeof(_pcmFifo) / (2 * sizeof(float));
    if (abl->mNumberBuffers == 1 && abl->mBuffers[0].mData) {
        const float *src = (const float *)abl->mBuffers[0].mData;
        uint32_t ch = abl->mBuffers[0].mNumberChannels;
        size_t avail = abl->mBuffers[0].mDataByteSize / (sizeof(float) * (ch > 0 ? ch : 1));
        size_t frames = avail < numSamples ? avail : numSamples;
        for (size_t i = 0; i < frames; i++) {
            if (_pcmFifoFrames >= capFrames) {
                // Drop oldest chunk if backed up
                memmove(_pcmFifo, _pcmFifo + 480, (_pcmFifoFrames - 240) * 2 * sizeof(float));
                _pcmFifoFrames -= 240;
            }
            float l = src[i * ch];
            float r = (ch >= 2) ? src[i * ch + 1] : l;
            _pcmFifo[_pcmFifoFrames * 2] = l;
            _pcmFifo[_pcmFifoFrames * 2 + 1] = r;
            _pcmFifoFrames++;
        }
    } else if (abl->mNumberBuffers >= 2 && abl->mBuffers[0].mData && abl->mBuffers[1].mData) {
        const float *left = (const float *)abl->mBuffers[0].mData;
        const float *right = (const float *)abl->mBuffers[1].mData;
        size_t avail0 = abl->mBuffers[0].mDataByteSize / sizeof(float);
        size_t avail1 = abl->mBuffers[1].mDataByteSize / sizeof(float);
        size_t frames = numSamples;
        if (avail0 < frames) frames = avail0;
        if (avail1 < frames) frames = avail1;
        for (size_t i = 0; i < frames; i++) {
            if (_pcmFifoFrames >= capFrames) {
                memmove(_pcmFifo, _pcmFifo + 480, (_pcmFifoFrames - 240) * 2 * sizeof(float));
                _pcmFifoFrames -= 240;
            }
            _pcmFifo[_pcmFifoFrames * 2] = left[i];
            _pcmFifo[_pcmFifoFrames * 2 + 1] = right[i];
            _pcmFifoFrames++;
        }
    }
    if (retainedBlock) CFRelease(retainedBlock);

    uint8_t opusOut[512];
    while (_pcmFifoFrames >= 240) {
        int n = opus_encode_float(_opus, _pcmFifo, 240, opusOut, (opus_int32)sizeof(opusOut));
        if (n > 0) {
            _audioCb(_cbCtx, opusOut, (size_t)n);
        }
        _pcmFifoFrames -= 240;
        if (_pcmFifoFrames > 0) {
            memmove(_pcmFifo, _pcmFifo + 480, _pcmFifoFrames * 2 * sizeof(float));
        }
    }
#else
    (void)sampleBuffer;
#endif
}

- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sampleBuffer ofType:(SCStreamOutputType)type {
    (void)stream;
    if (!atomic_load(&_running)) return;
    if (type == SCStreamOutputTypeAudio) {
        [self handleAudioSampleBuffer:sampleBuffer];
        return;
    }
    if (type != SCStreamOutputTypeScreen) return;
    CVPixelBufferRef pb = CMSampleBufferGetImageBuffer(sampleBuffer);
    if (!pb) return;

    os_unfair_lock_lock(&_lock);
    if (_lastPixelBuf) {
        CVPixelBufferRelease(_lastPixelBuf);
    }
    _lastPixelBuf = CVPixelBufferRetain(pb);
    os_unfair_lock_unlock(&_lock);

    [self encodePixelBuffer:pb forceKey:NO];
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    (void)stream;
    if (error) {
        NSLog(@"[FastDesk Host-Mac] SCStream stopped: %@", error.localizedDescription);
    }
}

- (BOOL)startCapture {
    if (!CGPreflightScreenCaptureAccess()) {
        NSLog(@"[FastDesk Host-Mac] Screen Recording TCC permission not granted for current signature");
        return NO;
    }
    if (![self setupEncoder]) {
        NSLog(@"[FastDesk Host-Mac] VTCompressionSession setup failed");
        return NO;
    }

    atomic_store(&_running, true);

    __block SCDisplay *targetDisplay = nil;
    __block NSError *contentErr = nil;
    dispatch_semaphore_t sem = dispatch_semaphore_create(0);
    CGDirectDisplayID wantedId = _targetDisplayId != 0 ? (CGDirectDisplayID)_targetDisplayId : CGMainDisplayID();

    [SCShareableContent getShareableContentExcludingDesktopWindows:NO
                                               onScreenWindowsOnly:YES
                                                 completionHandler:^(SCShareableContent *content, NSError *error) {
        if (error) {
            contentErr = error;
        } else if (content) {
            for (SCDisplay *d in content.displays) {
                if (d.displayID == wantedId) {
                    targetDisplay = d;
                    break;
                }
            }
            if (!targetDisplay) {
                targetDisplay = content.displays.firstObject;
            }
        }
        dispatch_semaphore_signal(sem);
    }];

    dispatch_time_t waitT = dispatch_time(DISPATCH_TIME_NOW, (int64_t)(4 * NSEC_PER_SEC));
    if (dispatch_semaphore_wait(sem, waitT) != 0 || !targetDisplay) {
        NSLog(@"[FastDesk Host-Mac] Failed to enumerate SCDisplay: %@", contentErr);
        [self stopCapture];
        return NO;
    }

    SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:targetDisplay excludingWindows:@[]];
    SCStreamConfiguration *cfg = [[SCStreamConfiguration alloc] init];
    cfg.width = (size_t)_width;
    cfg.height = (size_t)_height;
    cfg.minimumFrameInterval = CMTimeMake(1, _fps);
    cfg.showsCursor = YES;
    cfg.scalesToFit = YES;
    if (@available(macOS 14.0, *)) {
        cfg.preservesAspectRatio = YES;
    }
    cfg.queueDepth = 3;
    cfg.capturesAudio = _captureAudio ? YES : NO;
    cfg.sampleRate = 48000;
    cfg.channelCount = 2;
    cfg.excludesCurrentProcessAudio = YES;
    cfg.colorSpaceName = kCGColorSpaceITUR_709;
    if (_codecMode == 3) {
        cfg.pixelFormat = kCVPixelFormatType_ARGB2101010LEPacked;
    } else if (_codecMode == 2) {
        cfg.pixelFormat = kCVPixelFormatType_420YpCbCr10BiPlanarFullRange;
    } else {
        cfg.pixelFormat = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange;
        cfg.colorMatrix = kCGDisplayStreamYCbCrMatrix_ITU_R_709_2;
    }

#ifdef FD_HAS_OPUS
    if (_captureAudio) {
        int opusErr = OPUS_OK;
        _opus = opus_encoder_create(48000, 2, OPUS_APPLICATION_RESTRICTED_LOWDELAY, &opusErr);
        if (opusErr == OPUS_OK && _opus) {
            // CBR 96 kbps guarantees constant packet byte length inside Moonlight's RtpAudioQueue FEC blocks
            opus_encoder_ctl(_opus, OPUS_SET_BITRATE(96000));
            opus_encoder_ctl(_opus, OPUS_SET_VBR(0));
            opus_encoder_ctl(_opus, OPUS_SET_COMPLEXITY(5));
            opus_encoder_ctl(_opus, OPUS_SET_SIGNAL(OPUS_SIGNAL_MUSIC));
        } else {
            _opus = NULL;
        }
    }
#endif

    _stream = [[SCStream alloc] initWithFilter:filter configuration:cfg delegate:self];
    NSError *addErr = nil;
    if (![_stream addStreamOutput:self type:SCStreamOutputTypeScreen sampleHandlerQueue:_captureQueue error:&addErr]) {
        NSLog(@"[FastDesk Host-Mac] addStreamOutput failed: %@", addErr);
        [self stopCapture];
        return NO;
    }
    if (_captureAudio) {
        NSError *audErr = nil;
        if (![_stream addStreamOutput:self type:SCStreamOutputTypeAudio sampleHandlerQueue:_audioQueue error:&audErr]) {
            NSLog(@"[FastDesk Host-Mac] addStreamOutput audio optional warning: %@", audErr);
        }
    }

    __block NSError *startErr = nil;
    dispatch_semaphore_t startSem = dispatch_semaphore_create(0);
    [_stream startCaptureWithCompletionHandler:^(NSError *error) {
        startErr = error;
        dispatch_semaphore_signal(startSem);
    }];
    long startWait = dispatch_semaphore_wait(startSem, waitT);
    if ((startWait != 0 || startErr) && _codecMode == 2 &&
        cfg.pixelFormat == kCVPixelFormatType_420YpCbCr10BiPlanarFullRange) {
        // Fallback for macOS builds whose SCStream rejects 'xf20': capture full-range 10-bit RGB
        // ('l10r') and let VideoToolbox convert via full-range sourceImageBufferAttributes ('xf20').
        NSLog(@"[FastDesk Host-Mac] SCStream xf20 rejected (%@), retrying with ARGB2101010LEPacked full-range", startErr);
        _stream = nil;
        cfg.pixelFormat = kCVPixelFormatType_ARGB2101010LEPacked;
        _stream = [[SCStream alloc] initWithFilter:filter configuration:cfg delegate:self];
        NSError *retryAddErr = nil;
        if (![_stream addStreamOutput:self type:SCStreamOutputTypeScreen sampleHandlerQueue:_captureQueue error:&retryAddErr]) {
            NSLog(@"[FastDesk Host-Mac] retry addStreamOutput failed: %@", retryAddErr);
            [self stopCapture];
            return NO;
        }
        if (_captureAudio) {
            NSError *audErr = nil;
            if (![_stream addStreamOutput:self type:SCStreamOutputTypeAudio sampleHandlerQueue:_audioQueue error:&audErr]) {
                NSLog(@"[FastDesk Host-Mac] retry addStreamOutput audio optional warning: %@", audErr);
            }
        }
        startErr = nil;
        dispatch_semaphore_t retrySem = dispatch_semaphore_create(0);
        [_stream startCaptureWithCompletionHandler:^(NSError *error) {
            startErr = error;
            dispatch_semaphore_signal(retrySem);
        }];
        startWait = dispatch_semaphore_wait(retrySem, waitT);
    }
    if (startWait != 0 || startErr) {
        NSLog(@"[FastDesk Host-Mac] startCapture failed: %@", startErr);
        [self stopCapture];
        return NO;
    }

    _config = cfg;

    // Keepalive timer: ensures immediate IDR delivery on static desktops & instant client IDR recovery
    __weak FdMacCaptureSession *weakSelf = self;
    _keepaliveTimer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, _captureQueue);
    dispatch_source_set_timer(_keepaliveTimer, dispatch_time(DISPATCH_TIME_NOW, 120 * NSEC_PER_MSEC), 160 * NSEC_PER_MSEC, 30 * NSEC_PER_MSEC);
    dispatch_source_set_event_handler(_keepaliveTimer, ^{
        FdMacCaptureSession *s = weakSelf;
        if (!s || !atomic_load(&s->_running)) return;
        bool needIdr = atomic_load(&s->_forceIdr);
        uint64_t now = fd_now_us();
        CVPixelBufferRef pb = NULL;
        uint64_t lastEmit = 0;
        os_unfair_lock_lock(&s->_lock);
        if (s->_lastPixelBuf) {
            pb = CVPixelBufferRetain(s->_lastPixelBuf);
        }
        lastEmit = s->_lastEmitUs;
        os_unfair_lock_unlock(&s->_lock);
        if (pb) {
            bool needInitial = (lastEmit == 0);
            bool stale = !needInitial && (now > lastEmit + 450000ULL);
            if (needIdr || needInitial || stale) {
                [s encodePixelBuffer:pb forceKey:(needIdr || needInitial)];
            }
            CVPixelBufferRelease(pb);
        }
    });
    dispatch_resume(_keepaliveTimer);
    return YES;
}

- (void)setCursorInPicture:(BOOL)enabled {
    if (!_stream || !_config || _config.showsCursor == enabled) return;
    _config.showsCursor = enabled;
    [_stream updateConfiguration:_config completionHandler:^(NSError *error) {
        if (error) NSLog(@"[FastDesk Host-Mac] showsCursor=%d failed: %@", enabled, error);
    }];
}

- (void)stopCapture {
    atomic_store(&_running, false);
    if (_keepaliveTimer) {
        dispatch_source_cancel(_keepaliveTimer);
        _keepaliveTimer = nil;
    }
    if (_stream) {
        dispatch_semaphore_t stopSem = dispatch_semaphore_create(0);
        [_stream stopCaptureWithCompletionHandler:^(NSError *error) {
            (void)error;
            dispatch_semaphore_signal(stopSem);
        }];
        dispatch_semaphore_wait(stopSem, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC));
        _stream = nil;
    }
    dispatch_sync(_captureQueue, ^{
        if (self->_vt) {
            VTCompressionSessionCompleteFrames(self->_vt, kCMTimeInvalid);
            VTCompressionSessionInvalidate(self->_vt);
            CFRelease(self->_vt);
            self->_vt = NULL;
        }
    });
    dispatch_sync(_audioQueue, ^{
#ifdef FD_HAS_OPUS
        if (self->_opus) {
            opus_encoder_destroy(self->_opus);
            self->_opus = NULL;
        }
        self->_pcmFifoFrames = 0;
#endif
    });
    os_unfair_lock_lock(&_lock);
    if (_lastPixelBuf) {
        CVPixelBufferRelease(_lastPixelBuf);
        _lastPixelBuf = NULL;
    }
    os_unfair_lock_unlock(&_lock);
}

- (void)setBitrateKbps:(int)kbps {
    int clamped = kbps < 300 ? 300 : (kbps > 250000 ? 250000 : kbps);
    dispatch_async(_captureQueue, ^{
        if (!self->_vt || !atomic_load(&self->_running)) return;
        self->_bitrateKbps = clamped;
        int64_t avgBps = (int64_t)clamped * 1000LL;
        CFNumberRef bpsNum = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt64Type, &avgBps);
        if (bpsNum) {
            VTSessionSetProperty(self->_vt, kVTCompressionPropertyKey_AverageBitRate, bpsNum);
            CFRelease(bpsNum);
        }
        int64_t peakBytesPerSec = (avgBps / 8LL) * 3LL / 2LL;
        double limitSecs = 1.0;
        NSArray *limits = @[@(peakBytesPerSec), @(limitSecs)];
        VTSessionSetProperty(self->_vt, kVTCompressionPropertyKey_DataRateLimits, (__bridge CFArrayRef)limits);
    });
}

@end

void *fd_host_mac_capture_start_ex(int width,
                                   int height,
                                   int fps,
                                   int bitrate_kbps,
                                   int codec_mode,
                                   uint32_t target_display_id,
                                   bool capture_audio,
                                   fd_host_frame_cb cb,
                                   fd_host_audio_cb audio_cb,
                                   void *ctx) {
    @autoreleasepool {
        FdMacCaptureSession *sess = [[FdMacCaptureSession alloc] initWithWidth:width
                                                                        height:height
                                                                           fps:fps
                                                                   bitrateKbps:bitrate_kbps
                                                                     codecMode:codec_mode
                                                               targetDisplayId:target_display_id
                                                                  captureAudio:capture_audio
                                                                            cb:cb
                                                                       audioCb:audio_cb
                                                                           ctx:ctx];
        if (![sess startCapture]) {
            return NULL;
        }
        return (__bridge_retained void *)sess;
    }
}

void *fd_host_mac_capture_start(int width,
                                int height,
                                int fps,
                                int bitrate_kbps,
                                int codec_mode,
                                fd_host_frame_cb cb,
                                fd_host_audio_cb audio_cb,
                                void *ctx) {
    return fd_host_mac_capture_start_ex(width, height, fps, bitrate_kbps, codec_mode, 0, true, cb, audio_cb, ctx);
}

struct FdMacDisplayInfo {
    uint32_t display_id;
    char name[128];
    int width;
    int height;
    int fps;
    int left;
    int top;
    int is_primary;
};

int fd_host_mac_list_displays(struct FdMacDisplayInfo *out_arr, int max_count) {
    if (!out_arr || max_count <= 0) return 0;
    CGDirectDisplayID ids[16];
    uint32_t count = 0;
    if (CGGetActiveDisplayList(16, ids, &count) != kCGErrorSuccess || count == 0) {
        return 0;
    }
    CGDirectDisplayID mainId = CGMainDisplayID();
    int written = 0;
    for (uint32_t i = 0; i < count && written < max_count; i++) {
        CGDirectDisplayID did = ids[i];
        // Skip mirrored slave displays so duplicate ghost screens never appear in multi-monitor lists
        if (CGDisplayMirrorsDisplay(did) != kCGNullDirectDisplay) continue;
        CGRect b = CGDisplayBounds(did);
        CGDisplayModeRef mode = CGDisplayCopyDisplayMode(did);
        int pw = mode ? (int)CGDisplayModeGetPixelWidth(mode) : (int)CGDisplayPixelsWide(did);
        int ph = mode ? (int)CGDisplayModeGetPixelHeight(mode) : (int)CGDisplayPixelsHigh(did);
        double rr = mode ? CGDisplayModeGetRefreshRate(mode) : 60.0;
        if (mode) CGDisplayModeRelease(mode);
        if (b.size.width != b.size.height && ((b.size.width > b.size.height) != (pw > ph))) {
            int tmp = pw;
            pw = ph;
            ph = tmp;
        }
        if (pw < 320 || ph < 240) continue;
        struct FdMacDisplayInfo *dst = &out_arr[written];
        memset(dst, 0, sizeof(*dst));
        dst->display_id = (uint32_t)did;
        dst->width = pw;
        dst->height = ph;
        dst->fps = (rr >= 24.0 && rr <= 240.0) ? (int)(rr + 0.5) : 60;
        dst->left = (int)b.origin.x;
        dst->top = (int)b.origin.y;
        dst->is_primary = (did == mainId) ? 1 : 0;
        if (did == mainId) {
            snprintf(dst->name, sizeof(dst->name), "主显示器");
        } else {
            snprintf(dst->name, sizeof(dst->name), "外接显示器 %d", written + 1);
        }
        written++;
    }
    return written;
}

void fd_host_mac_capture_force_idr(void *handle) {
    if (!handle) return;
    FdMacCaptureSession *sess = (__bridge FdMacCaptureSession *)handle;
    atomic_store(&sess->_forceIdr, true);
}

void fd_host_mac_capture_set_bitrate(void *handle, int bitrate_kbps) {
    if (!handle) return;
    FdMacCaptureSession *sess = (__bridge FdMacCaptureSession *)handle;
    [sess setBitrateKbps:bitrate_kbps];
}

// The viewer draws the mouse itself, or wants it in the picture again.
void fd_host_mac_capture_cursor_in_picture(void *handle, bool enabled) {
    if (!handle) return;
    FdMacCaptureSession *sess = (__bridge FdMacCaptureSession *)handle;
    [sess setCursorInPicture:enabled];
}

// Rises with every new shape of the mouse. 0 when this system does not count them.
int fd_host_mac_cursor_shape_number(void) {
    static int (*number)(void) = NULL;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ number = (int (*)(void))dlsym(RTLD_DEFAULT, "CGSCurrentCursorSeed"); });
    return number ? number() : 0;
}

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
bool fd_host_mac_cursor_visible(void) {
    return CGCursorIsVisible();
}

// Draws the shape of the mouse as premultiplied BGRA, `scale` pixels per point. Returns false when
// there is none or it does not fit.
bool fd_host_mac_cursor_shape(uint8_t *bgra, size_t cap, int *w, int *h, double *hot_x, double *hot_y, double *scale) {
    @autoreleasepool {
        NSCursor *cursor = [NSCursor currentSystemCursor];
        const NSSize size = cursor.image.size;
        if (!cursor || size.width < 1 || size.height < 1) return false;
        *scale = fmin(4.0, fmax(1.0, floor(96.0 / fmax(size.width, size.height))));
        *w = (int)ceil(size.width * *scale);
        *h = (int)ceil(size.height * *scale);
        *hot_x = cursor.hotSpot.x * *scale;
        *hot_y = cursor.hotSpot.y * *scale;
        if ((size_t)*w * (size_t)*h * 4 > cap) return false;
        memset(bgra, 0, (size_t)*w * (size_t)*h * 4);
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef ctx = CGBitmapContextCreate(bgra, (size_t)*w, (size_t)*h, 8, (size_t)*w * 4, space,
                                                 (CGBitmapInfo)kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little);
        CGColorSpaceRelease(space);
        if (!ctx) return false;
        [NSGraphicsContext saveGraphicsState];
        NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:ctx flipped:NO];
        [cursor.image drawInRect:NSMakeRect(0, 0, size.width * *scale, size.height * *scale)];
        [NSGraphicsContext restoreGraphicsState];
        CGContextRelease(ctx);
        return true;
    }
}
#pragma clang diagnostic pop

void fd_host_mac_capture_stop(void *handle) {
    if (!handle) return;
    @autoreleasepool {
        FdMacCaptureSession *sess = (__bridge_transfer FdMacCaptureSession *)handle;
        [sess stopCapture];
    }
}

bool fd_host_mac_probe_hevc444(void) {
    @autoreleasepool {
        VTCompressionSessionRef vt = NULL;
        NSDictionary *spec = @{ (id)kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder: @YES };
        if (VTCompressionSessionCreate(kCFAllocatorDefault, 1920, 1080, kCMVideoCodecType_HEVC,
                                       (__bridge CFDictionaryRef)spec, NULL, kCFAllocatorDefault, NULL, NULL, &vt) != noErr || !vt) {
            return false;
        }
        OSStatus st = VTSessionSetProperty(vt, kVTCompressionPropertyKey_ProfileLevel, CFSTR("HEVC_Main44410_AutoLevel"));
        VTCompressionSessionInvalidate(vt);
        CFRelease(vt);
        return st == noErr;
    }
}

bool fd_host_mac_has_screen_permission(void) {
    return CGPreflightScreenCaptureAccess();
}

bool fd_host_mac_has_accessibility_permission(void) {
    return AXIsProcessTrusted();
}

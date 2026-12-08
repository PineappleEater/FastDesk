#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreVideo/CoreVideo.h>
#import <CoreMedia/CoreMedia.h>
#import <VideoToolbox/VideoToolbox.h>
#import <objc/runtime.h>
#import <mach/mach_time.h>

static double machTicksToMs(uint64_t ticks) {
    static mach_timebase_info_data_t info = {0};
    if (info.denom == 0) mach_timebase_info(&info);
    return (double)ticks * (double)info.numer / (double)info.denom / 1e6;
}

static void inspectCGVirtualDisplay(void) {
    printf("=== 1. CGVirtualDisplay Runtime Inspection (Zero Screen Flicker) ===\n");
    NSArray<NSString *> *classes = @[
        @"CGVirtualDisplay",
        @"CGVirtualDisplayDescriptor",
        @"CGVirtualDisplaySettings",
        @"CGVirtualDisplayMode"
    ];
    for (NSString *name in classes) {
        Class cls = NSClassFromString(name);
        if (!cls) {
            printf("  [MISSING] %s\n", name.UTF8String);
            continue;
        }
        unsigned int count = 0;
        Method *methods = class_copyMethodList(cls, &count);
        NSMutableArray<NSString *> *sels = [NSMutableArray array];
        for (unsigned int i = 0; i < count; i++) {
            NSString *s = NSStringFromSelector(method_getName(methods[i]));
            if ([s containsString:@"hiDPI"] || [s containsString:@"Pixel"] ||
                [s containsString:@"refresh"] || [s containsString:@"Mode"] ||
                [s containsString:@"apply"] || [s containsString:@"displayID"] ||
                [s containsString:@"initWith"] || [s containsString:@"color"]) {
                [sels addObject:s];
            }
        }
        free(methods);
        printf("  [FOUND]   %-28s (total methods=%u; key=%s)\n",
               name.UTF8String, count, [[sels componentsJoinedByString:@", "] UTF8String]);
    }
    printf("\n");
}

static void listHardwareEncoders(void) {
    printf("=== 2. VideoToolbox Hardware Encoder List ===\n");
    CFArrayRef list = NULL;
    OSStatus st = VTCopyVideoEncoderList(NULL, &list);
    if (st != noErr || !list) {
        printf("  VTCopyVideoEncoderList failed: %d\n\n", (int)st);
        return;
    }
    CFIndex n = CFArrayGetCount(list);
    for (CFIndex i = 0; i < n; i++) {
        NSDictionary *d = (__bridge NSDictionary *)CFArrayGetValueAtIndex(list, i);
        NSNumber *codec = d[(__bridge NSString *)kVTVideoEncoderList_CodecType];
        NSString *eid = d[(__bridge NSString *)kVTVideoEncoderList_EncoderID];
        NSString *name = d[(__bridge NSString *)kVTVideoEncoderList_DisplayName];
        NSNumber *hw = d[(__bridge NSString *)kVTVideoEncoderList_IsHardwareAccelerated];
        uint32_t c = codec.unsignedIntValue;
        char fcc[5] = { (char)(c>>24), (char)(c>>16), (char)(c>>8), (char)c, 0 };
        if (c == kCMVideoCodecType_HEVC || c == kCMVideoCodecType_H264 || c == 'av01') {
            printf("  codec=%s hw=%-5s id=%-46s name=%s\n",
                   fcc, hw.boolValue ? "YES" : "no", eid.UTF8String, name.UTF8String);
        }
    }
    CFRelease(list);
    printf("\n");
}

typedef struct {
    FILE *fp;
    int frameCount;
    int keyFrames;
    size_t totalBytes;
    double sumMs;
    double maxMs;
    uint64_t submitTime[64];
    int decodeChecked;
    int hwDecodeSupported;
    OSStatus decodeStatus;
    double decodeMs;
} EncodeCtx;

static void writeStartCode(FILE *fp) {
    static const uint8_t sc[4] = {0, 0, 0, 1};
    fwrite(sc, 1, 4, fp);
}

static void testHWDecodeSample(CMFormatDescriptionRef fmt, CMSampleBufferRef sbuf, EncodeCtx *ctx) {
    if (ctx->decodeChecked) return;
    ctx->decodeChecked = 1;

    NSDictionary *decoderSpec = @{
        (__bridge NSString *)kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder: @YES
    };
    VTDecompressionSessionRef dec = NULL;
    OSStatus st = VTDecompressionSessionCreate(NULL, fmt, (__bridge CFDictionaryRef)decoderSpec, NULL, NULL, &dec);
    if (st != noErr || !dec) {
        ctx->hwDecodeSupported = 0;
        ctx->decodeStatus = st;
        return;
    }
    CFBooleanRef usingHW = kCFBooleanFalse;
    VTSessionCopyProperty(dec, kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder, NULL, &usingHW);
    ctx->hwDecodeSupported = (usingHW && CFBooleanGetValue(usingHW)) ? 1 : 0;
    if (usingHW) CFRelease(usingHW);

    uint64_t t0 = mach_absolute_time();
    __block OSStatus cbStatus = -1;
    __block OSType outPixFmt = 0;
    OSStatus dst = VTDecompressionSessionDecodeFrameWithOutputHandler(
        dec, sbuf, 0, NULL,
        ^(OSStatus status, VTDecodeInfoFlags flags, CVImageBufferRef imageBuffer, CMTime pts, CMTime dur) {
            cbStatus = status;
            if (imageBuffer) outPixFmt = CVPixelBufferGetPixelFormatType(imageBuffer);
        });
    VTDecompressionSessionWaitForAsynchronousFrames(dec);
    uint64_t t1 = mach_absolute_time();
    ctx->decodeMs = machTicksToMs(t1 - t0);
    ctx->decodeStatus = (dst != noErr) ? dst : cbStatus;
    VTDecompressionSessionInvalidate(dec);
    CFRelease(dec);
}

static void encodeOutputCallback(void *outputCallbackRefCon,
                                 void *sourceFrameRefCon,
                                 OSStatus status,
                                 VTEncodeInfoFlags infoFlags,
                                 CMSampleBufferRef sampleBuffer) {
    EncodeCtx *ctx = (EncodeCtx *)outputCallbackRefCon;
    if (status != noErr || !sampleBuffer) return;

    int idx = (int)(intptr_t)sourceFrameRefCon;
    uint64_t now = mach_absolute_time();
    if (idx >= 0 && idx < 64 && ctx->submitTime[idx] > 0) {
        double dt = machTicksToMs(now - ctx->submitTime[idx]);
        if (idx >= 3) { // skip warmup frames
            ctx->sumMs += dt;
            if (dt > ctx->maxMs) ctx->maxMs = dt;
        }
    }

    BOOL isKey = YES;
    CFArrayRef atts = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, false);
    if (atts && CFArrayGetCount(atts) > 0) {
        CFDictionaryRef att = CFArrayGetValueAtIndex(atts, 0);
        CFBooleanRef notSync = CFDictionaryGetValue(att, kCMSampleAttachmentKey_NotSync);
        if (notSync && CFBooleanGetValue(notSync)) isKey = NO;
    }

    CMFormatDescriptionRef fmt = CMSampleBufferGetFormatDescription(sampleBuffer);
    if (isKey) {
        ctx->keyFrames++;
        testHWDecodeSample(fmt, sampleBuffer, ctx);
        size_t paramCount = 0;
        CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(fmt, 0, NULL, NULL, &paramCount, NULL);
        for (size_t i = 0; i < paramCount; i++) {
            const uint8_t *ps = NULL;
            size_t psLen = 0;
            if (CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(fmt, i, &ps, &psLen, NULL, NULL) == noErr && ctx->fp) {
                writeStartCode(ctx->fp);
                fwrite(ps, 1, psLen, ctx->fp);
                ctx->totalBytes += 4 + psLen;
            }
        }
    }

    CMBlockBufferRef bb = CMSampleBufferGetDataBuffer(sampleBuffer);
    if (bb) {
        size_t len = 0, totalLen = 0;
        char *ptr = NULL;
        if (CMBlockBufferGetDataPointer(bb, 0, &len, &totalLen, &ptr) == kCMBlockBufferNoErr) {
            size_t offset = 0;
            while (offset + 4 <= totalLen) {
                uint32_t naluLen = 0;
                memcpy(&naluLen, ptr + offset, 4);
                naluLen = CFSwapInt32BigToHost(naluLen);
                offset += 4;
                if (offset + naluLen > totalLen) break;
                if (ctx->fp) {
                    writeStartCode(ctx->fp);
                    fwrite(ptr + offset, 1, naluLen, ctx->fp);
                }
                ctx->totalBytes += 4 + naluLen;
                offset += naluLen;
            }
        }
    }
    ctx->frameCount++;
}

static CVPixelBufferRef createPatternBuffer(int w, int h, OSType pixFmt, int frameIdx) {
    CVPixelBufferRef pb = NULL;
    NSDictionary *attrs = @{
        (__bridge NSString *)kCVPixelBufferIOSurfacePropertiesKey: @{},
        (__bridge NSString *)kCVPixelBufferMetalCompatibilityKey: @YES,
    };
    CVReturn r = CVPixelBufferCreate(kCFAllocatorDefault, w, h, pixFmt, (__bridge CFDictionaryRef)attrs, &pb);
    if (r != kCVReturnSuccess || !pb) return NULL;

    CVPixelBufferLockBaseAddress(pb, 0);
    if (CVPixelBufferIsPlanar(pb)) {
        size_t planes = CVPixelBufferGetPlaneCount(pb);
        for (size_t p = 0; p < planes; p++) {
            uint8_t *base = CVPixelBufferGetBaseAddressOfPlane(pb, p);
            size_t bpr = CVPixelBufferGetBytesPerRowOfPlane(pb, p);
            size_t ph = CVPixelBufferGetHeightOfPlane(pb, p);
            for (size_t y = 0; y < ph; y++) {
                memset(base + y * bpr, (int)((y + frameIdx * 7 + p * 60) & 0xFF), bpr);
            }
        }
    } else {
        uint8_t *base = CVPixelBufferGetBaseAddress(pb);
        size_t bpr = CVPixelBufferGetBytesPerRow(pb);
        for (int y = 0; y < h; y++) {
            uint32_t *row = (uint32_t *)(base + y * bpr);
            for (int x = 0; x < w; x++) {
                uint8_t R = (uint8_t)((x + frameIdx * 5) & 0xFF);
                uint8_t G = (uint8_t)((y * 2) & 0xFF);
                uint8_t B = (uint8_t)(((x ^ y) & 0x10) ? 240 : 20);
                row[x] = (0xFFu << 24) | ((uint32_t)R << 16) | ((uint32_t)G << 8) | B;
            }
        }
    }
    CVPixelBufferUnlockBaseAddress(pb, 0);
    return pb;
}

static void runCase(const char *caseName, const char *profileStr, OSType srcPixFmt,
                    int width, int height, int requireHW, const char *outDir) {
    char fcc[5] = { (char)(srcPixFmt>>24), (char)(srcPixFmt>>16), (char)(srcPixFmt>>8), (char)srcPixFmt, 0 };
    NSMutableDictionary *spec = [NSMutableDictionary dictionary];
    if (requireHW) {
        spec[(__bridge NSString *)kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder] = @YES;
    } else {
        spec[(__bridge NSString *)kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder] = @YES;
    }

    EncodeCtx ctx;
    memset(&ctx, 0, sizeof(ctx));

    char outPath[512];
    snprintf(outPath, sizeof(outPath), "%s/%s.h265", outDir, caseName);
    ctx.fp = fopen(outPath, "wb");

    VTCompressionSessionRef sess = NULL;
    OSStatus st = VTCompressionSessionCreate(
        NULL, width, height, kCMVideoCodecType_HEVC,
        (__bridge CFDictionaryRef)spec, NULL, NULL,
        encodeOutputCallback, &ctx, &sess);

    if (st != noErr || !sess) {
        if (ctx.fp) { fclose(ctx.fp); unlink(outPath); }
        printf("  %-26s | pix=%s reqHW=%d | CREATE_FAIL (%d)\n", caseName, fcc, requireHW, (int)st);
        return;
    }

    CFStringRef prof = CFStringCreateWithCString(NULL, profileStr, kCFStringEncodingUTF8);
    OSStatus pst = VTSessionSetProperty(sess, kVTCompressionPropertyKey_ProfileLevel, prof);
    CFRelease(prof);

    VTSessionSetProperty(sess, kVTCompressionPropertyKey_RealTime, kCFBooleanTrue);
    VTSessionSetProperty(sess, kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse);
    int bitrate = 80000000;
    CFNumberRef brNum = CFNumberCreate(NULL, kCFNumberIntType, &bitrate);
    VTSessionSetProperty(sess, kVTCompressionPropertyKey_AverageBitRate, brNum);
    CFRelease(brNum);
    int fps = 120;
    CFNumberRef fpsNum = CFNumberCreate(NULL, kCFNumberIntType, &fps);
    VTSessionSetProperty(sess, kVTCompressionPropertyKey_ExpectedFrameRate, fpsNum);
    CFRelease(fpsNum);

    OSStatus prepSt = VTCompressionSessionPrepareToEncodeFrames(sess);

    CFBooleanRef usingHW = kCFBooleanFalse;
    VTSessionCopyProperty(sess, kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder, NULL, &usingHW);
    int isHW = (usingHW && CFBooleanGetValue(usingHW)) ? 1 : 0;
    if (usingHW) CFRelease(usingHW);

    if (pst != noErr || prepSt != noErr) {
        VTCompressionSessionInvalidate(sess);
        CFRelease(sess);
        if (ctx.fp) { fclose(ctx.fp); unlink(outPath); }
        printf("  %-26s | pix=%s reqHW=%d | SET/PREP_FAIL (prof=%d prep=%d usingHW=%d)\n",
               caseName, fcc, requireHW, (int)pst, (int)prepSt, isHW);
        return;
    }

    const int N = 20;
    OSStatus encErr = noErr;
    for (int i = 0; i < N; i++) {
        CVPixelBufferRef pb = createPatternBuffer(width, height, srcPixFmt, i);
        if (!pb) { encErr = -9999; break; }
        CMTime pts = CMTimeMake(i, 120);
        ctx.submitTime[i] = mach_absolute_time();
        encErr = VTCompressionSessionEncodeFrame(sess, pb, pts, CMTimeMake(1, 120), NULL, (void *)(intptr_t)i, NULL);
        CVPixelBufferRelease(pb);
        if (encErr != noErr) break;
    }
    VTCompressionSessionCompleteFrames(sess, kCMTimeInvalid);
    VTCompressionSessionInvalidate(sess);
    CFRelease(sess);
    if (ctx.fp) fclose(ctx.fp);

    int measured = (ctx.frameCount > 3) ? (ctx.frameCount - 3) : 1;
    double avgMs = ctx.sumMs / measured;
    if (ctx.frameCount == 0) {
        unlink(outPath);
        printf("  %-26s | pix=%s reqHW=%d | ENCODE_FAIL (err=%d usingHW=%d)\n",
               caseName, fcc, requireHW, (int)encErr, isHW);
    } else {
        printf("  %-26s | pix=%s reqHW=%d | OK usingHW=%-3s frames=%2d avg=%.2fms max=%.2fms (%.0f fps) bytes=%zu | macHWDec=%s(st=%d %.2fms)\n",
               caseName, fcc, requireHW, isHW ? "YES" : "NO",
               ctx.frameCount, avgMs, ctx.maxMs, (avgMs > 0.01 ? 1000.0/avgMs : 0.0),
               ctx.totalBytes,
               ctx.hwDecodeSupported ? "YES" : "NO", (int)ctx.decodeStatus, ctx.decodeMs);
    }
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        const char *outDir = (argc > 1) ? argv[1] : "./out";
        [[NSFileManager defaultManager] createDirectoryAtPath:[NSString stringWithUTF8String:outDir]
                                  withIntermediateDirectories:YES attributes:nil error:nil];

        inspectCGVirtualDisplay();
        listHardwareEncoders();

        printf("=== 3. VideoToolbox HEVC Encode & Local HW-Decode Matrix (2560x1600 @ 120fps, RealTime, No-B) ===\n");
        int W = 2560, H = 1600;
        // 8-bit 4:2:0 Full Range
        runCase("hevc_main_420f_hw",     "HEVC_Main_AutoLevel",     kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, W, H, 1, outDir);
        runCase("hevc_main_bgra_hw",     "HEVC_Main_AutoLevel",     kCVPixelFormatType_32BGRA,                        W, H, 1, outDir);
        // 10-bit 4:2:0 Full Range
        runCase("hevc_main10_xf20_hw",   "HEVC_Main10_AutoLevel",   kCVPixelFormatType_420YpCbCr10BiPlanarFullRange, W, H, 1, outDir);
        runCase("hevc_main10_bgra_hw",   "HEVC_Main10_AutoLevel",   kCVPixelFormatType_32BGRA,                        W, H, 1, outDir);
        // 10-bit 4:2:2
        runCase("hevc_42210_xf22_hw",    "HEVC_Main42210_AutoLevel",kCVPixelFormatType_422YpCbCr10BiPlanarFullRange, W, H, 1, outDir);
        runCase("hevc_42210_bgra_hw",    "HEVC_Main42210_AutoLevel",kCVPixelFormatType_32BGRA,                        W, H, 1, outDir);
        // 8-bit 4:4:4
        runCase("hevc_444_444f_hw",      "HEVC_Main444_AutoLevel",  kCVPixelFormatType_444YpCbCr8,                    W, H, 1, outDir);
        runCase("hevc_444_bgra_hw",      "HEVC_Main444_AutoLevel",  kCVPixelFormatType_32BGRA,                        W, H, 1, outDir);
        runCase("hevc_444_bgra_any",     "HEVC_Main444_AutoLevel",  kCVPixelFormatType_32BGRA,                        W, H, 0, outDir);
        // 10-bit 4:4:4
        runCase("hevc_44410_bgra_hw",    "HEVC_Main44410_AutoLevel",kCVPixelFormatType_32BGRA,                        W, H, 1, outDir);
        runCase("hevc_44410_bgra_any",   "HEVC_Main44410_AutoLevel",kCVPixelFormatType_32BGRA,                        W, H, 0, outDir);
        // 444 biplanar/packed 10-bit (x44p / r4fl / y410)
        runCase("hevc_44410_y410_hw",    "HEVC_Main44410_AutoLevel",kCVPixelFormatType_444YpCbCr10,                   W, H, 1, outDir);
    }
    return 0;
}

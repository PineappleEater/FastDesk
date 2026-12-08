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

typedef struct {
    FILE *fp;
    int frameCount;
    size_t totalBytes;
    dispatch_semaphore_t sem;
    double lastFrameMs;
    uint64_t lastSubmit;
    int decodeChecked;
    int hwDecodeOK;
    double hwDecodeMs;
    OSStatus decodeSt;
} Ctx;

static void writeStartCode(FILE *fp) {
    static const uint8_t sc[4] = {0, 0, 0, 1};
    fwrite(sc, 1, 4, fp);
}

static void checkHWDecode(CMFormatDescriptionRef fmt, CMSampleBufferRef sbuf, Ctx *ctx) {
    if (ctx->decodeChecked) return;
    ctx->decodeChecked = 1;
    NSDictionary *spec = @{
        (__bridge NSString *)kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder: @YES
    };
    VTDecompressionSessionRef dec = NULL;
    OSStatus st = VTDecompressionSessionCreate(NULL, fmt, (__bridge CFDictionaryRef)spec, NULL, NULL, &dec);
    if (st != noErr || !dec) { ctx->decodeSt = st; return; }
    CFBooleanRef usingHW = kCFBooleanFalse;
    VTSessionCopyProperty(dec, kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder, NULL, &usingHW);
    ctx->hwDecodeOK = (usingHW && CFBooleanGetValue(usingHW)) ? 1 : 0;
    if (usingHW) CFRelease(usingHW);

    uint64_t t0 = mach_absolute_time();
    __block OSStatus cbSt = -1;
    OSStatus dst = VTDecompressionSessionDecodeFrameWithOutputHandler(
        dec, sbuf, 0, NULL,
        ^(OSStatus status, VTDecodeInfoFlags flags, CVImageBufferRef img, CMTime pts, CMTime dur) {
            cbSt = status;
        });
    VTDecompressionSessionWaitForAsynchronousFrames(dec);
    ctx->hwDecodeMs = machTicksToMs(mach_absolute_time() - t0);
    ctx->decodeSt = (dst != noErr) ? dst : cbSt;
    VTDecompressionSessionInvalidate(dec);
    CFRelease(dec);
}

static void onFrame(void *refCon, void *srcRef, OSStatus status, VTEncodeInfoFlags flags, CMSampleBufferRef sbuf) {
    Ctx *ctx = (Ctx *)refCon;
    if (status == noErr && sbuf) {
        if (ctx->lastSubmit) ctx->lastFrameMs = machTicksToMs(mach_absolute_time() - ctx->lastSubmit);
        BOOL isKey = YES;
        CFArrayRef atts = CMSampleBufferGetSampleAttachmentsArray(sbuf, false);
        if (atts && CFArrayGetCount(atts) > 0) {
            CFDictionaryRef att = CFArrayGetValueAtIndex(atts, 0);
            CFBooleanRef notSync = CFDictionaryGetValue(att, kCMSampleAttachmentKey_NotSync);
            if (notSync && CFBooleanGetValue(notSync)) isKey = NO;
        }
        CMFormatDescriptionRef fmt = CMSampleBufferGetFormatDescription(sbuf);
        if (isKey) {
            checkHWDecode(fmt, sbuf, ctx);
            if (ctx->fp) {
                size_t psCount = 0;
                CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(fmt, 0, NULL, NULL, &psCount, NULL);
                for (size_t i = 0; i < psCount; i++) {
                    const uint8_t *ps = NULL; size_t psLen = 0;
                    if (CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(fmt, i, &ps, &psLen, NULL, NULL) == noErr) {
                        writeStartCode(ctx->fp);
                        fwrite(ps, 1, psLen, ctx->fp);
                        ctx->totalBytes += 4 + psLen;
                    }
                }
            }
        }
        CMBlockBufferRef bb = CMSampleBufferGetDataBuffer(sbuf);
        if (bb) {
            size_t len = 0, totalLen = 0; char *ptr = NULL;
            if (CMBlockBufferGetDataPointer(bb, 0, &len, &totalLen, &ptr) == kCMBlockBufferNoErr) {
                size_t off = 0;
                while (off + 4 <= totalLen) {
                    uint32_t nl = 0; memcpy(&nl, ptr + off, 4); nl = CFSwapInt32BigToHost(nl);
                    off += 4; if (off + nl > totalLen) break;
                    if (ctx->fp) { writeStartCode(ctx->fp); fwrite(ptr + off, 1, nl, ctx->fp); }
                    ctx->totalBytes += 4 + nl;
                    off += nl;
                }
            }
        }
        ctx->frameCount++;
    }
    if (ctx->sem) dispatch_semaphore_signal(ctx->sem);
}

static CVPixelBufferRef makeBGRA(int w, int h, int seed) {
    CVPixelBufferRef pb = NULL;
    NSDictionary *attrs = @{
        (__bridge NSString *)kCVPixelBufferIOSurfacePropertiesKey: @{},
        (__bridge NSString *)kCVPixelBufferMetalCompatibilityKey: @YES,
    };
    if (CVPixelBufferCreate(kCFAllocatorDefault, w, h, kCVPixelFormatType_32BGRA, (__bridge CFDictionaryRef)attrs, &pb) != kCVReturnSuccess) return NULL;
    // Tag sRGB / Rec.709 color space on BGRA surface
    CVBufferSetAttachment(pb, kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_ITU_R_709_2, kCVAttachmentMode_ShouldPropagate);
    CVBufferSetAttachment(pb, kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_ITU_R_709_2, kCVAttachmentMode_ShouldPropagate);
    CVBufferSetAttachment(pb, kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_709_2, kCVAttachmentMode_ShouldPropagate);

    CVPixelBufferLockBaseAddress(pb, 0);
    uint8_t *base = CVPixelBufferGetBaseAddress(pb);
    size_t bpr = CVPixelBufferGetBytesPerRow(pb);
    for (int y = 0; y < h; y++) {
        uint32_t *row = (uint32_t *)(base + y * bpr);
        for (int x = 0; x < w; x++) {
            // Sharp red/blue/green text-like checkerboard + smooth gradient (hard test for 4:4:4)
            uint8_t R = ((x % 16 < 2) && (y % 16 < 12)) ? 255 : (uint8_t)((x * 255) / w);
            uint8_t G = (uint8_t)((y * 255) / h);
            uint8_t B = (((x + seed * 3) % 32) < 4) ? 255 : 24;
            row[x] = (0xFFu << 24) | ((uint32_t)R << 16) | ((uint32_t)G << 8) | B;
        }
    }
    CVPixelBufferUnlockBaseAddress(pb, 0);
    return pb;
}

static void benchProfile(const char *name, const char *profile, int w, int h,
                         CVPixelBufferRef *pool, int poolN, const char *outDir, int wantFullRange) {
    NSDictionary *spec = @{
        (__bridge NSString *)kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder: @YES,
        (__bridge NSString *)kVTVideoEncoderSpecification_EnableLowLatencyRateControl: @YES,
    };

    Ctx ctx; memset(&ctx, 0, sizeof(ctx));
    ctx.sem = dispatch_semaphore_create(0);
    char outPath[512];
    snprintf(outPath, sizeof(outPath), "%s/%s.h265", outDir, name);
    ctx.fp = fopen(outPath, "wb");

    VTCompressionSessionRef sess = NULL;
    OSStatus st = VTCompressionSessionCreate(NULL, w, h, kCMVideoCodecType_HEVC,
        (__bridge CFDictionaryRef)spec, NULL, NULL, onFrame, &ctx, &sess);
    if (st != noErr || !sess) { printf("  %-24s CREATE_FAIL %d\n", name, (int)st); return; }

    CFStringRef prof = CFStringCreateWithCString(NULL, profile, kCFStringEncodingUTF8);
    OSStatus pst = VTSessionSetProperty(sess, kVTCompressionPropertyKey_ProfileLevel, prof);
    CFRelease(prof);
    VTSessionSetProperty(sess, kVTCompressionPropertyKey_RealTime, kCFBooleanTrue);
    VTSessionSetProperty(sess, kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse);
    VTSessionSetProperty(sess, kVTCompressionPropertyKey_ColorPrimaries, kCVImageBufferColorPrimaries_ITU_R_709_2);
    VTSessionSetProperty(sess, kVTCompressionPropertyKey_TransferFunction, kCVImageBufferTransferFunction_ITU_R_709_2);
    VTSessionSetProperty(sess, kVTCompressionPropertyKey_YCbCrMatrix, kCVImageBufferYCbCrMatrix_ITU_R_709_2);
    if (wantFullRange) {
        // Request full-range output via PixelTransferProperties if honored
        VTSessionSetProperty(sess, CFSTR("PreserveDynamicHDRMetadata"), kCFBooleanFalse);
    }
    int br = 80000000; CFNumberRef brN = CFNumberCreate(NULL, kCFNumberIntType, &br);
    VTSessionSetProperty(sess, kVTCompressionPropertyKey_AverageBitRate, brN); CFRelease(brN);
    int fps = 120; CFNumberRef fpsN = CFNumberCreate(NULL, kCFNumberIntType, &fps);
    VTSessionSetProperty(sess, kVTCompressionPropertyKey_ExpectedFrameRate, fpsN); CFRelease(fpsN);

    OSStatus prep = VTCompressionSessionPrepareToEncodeFrames(sess);
    CFBooleanRef hw = kCFBooleanFalse;
    VTSessionCopyProperty(sess, kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder, NULL, &hw);
    int isHW = (hw && CFBooleanGetValue(hw)) ? 1 : 0; if (hw) CFRelease(hw);
    if (pst != noErr || prep != noErr) {
        printf("  %-24s FAIL prof=%d prep=%d hw=%d\n", name, (int)pst, (int)prep, isHW);
        VTCompressionSessionInvalidate(sess); CFRelease(sess); fclose(ctx.fp); unlink(outPath); return;
    }

    // 1. Single-frame true encode latency (synchronous wait per frame, skip first 3 warmup)
    double sumLat = 0, maxLat = 0;
    const int LAT_N = 23;
    for (int i = 0; i < LAT_N; i++) {
        ctx.lastSubmit = mach_absolute_time();
        VTCompressionSessionEncodeFrame(sess, pool[i % poolN], CMTimeMake(i, 120), CMTimeMake(1, 120), NULL, NULL, NULL);
        dispatch_semaphore_wait(ctx.sem, DISPATCH_TIME_FOREVER);
        if (i >= 3) {
            sumLat += ctx.lastFrameMs;
            if (ctx.lastFrameMs > maxLat) maxLat = ctx.lastFrameMs;
        }
    }
    double avgLat = sumLat / (LAT_N - 3);

    // Stop writing file after 23 frames (keep file small ~2MB for cross-machine decode test)
    FILE *doneFp = ctx.fp;
    ctx.fp = NULL;
    if (doneFp) fclose(doneFp);

    // 2. Sustained throughput FPS (120 frames pipelined, no wait per frame)
    ctx.sem = NULL;
    ctx.lastSubmit = 0;
    uint64_t t0 = mach_absolute_time();
    const int BURST = 120;
    for (int i = 0; i < BURST; i++) {
        VTCompressionSessionEncodeFrame(sess, pool[i % poolN], CMTimeMake(LAT_N + i, 120), CMTimeMake(1, 120), NULL, NULL, NULL);
    }
    VTCompressionSessionCompleteFrames(sess, kCMTimeInvalid);
    double burstMs = machTicksToMs(mach_absolute_time() - t0);
    double maxFps = BURST * 1000.0 / burstMs;

    VTCompressionSessionInvalidate(sess);
    CFRelease(sess);

    printf("  %-24s | HW=%-3s | 1-frame lat: avg=%5.2fms max=%5.2fms | sustained=%6.1f fps | macHWDec=%s(%.2fms st=%d)\n",
           name, isHW ? "YES" : "NO", avgLat, maxLat, maxFps,
           ctx.hwDecodeOK ? "YES" : "NO", ctx.hwDecodeMs, (int)ctx.decodeSt);
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        const char *outDir = (argc > 1) ? argv[1] : "./out_bench";
        [[NSFileManager defaultManager] createDirectoryAtPath:[NSString stringWithUTF8String:outDir]
                                  withIntermediateDirectories:YES attributes:nil error:nil];

        int W = 2560, H = 1600;
        printf("=== Pre-allocating 4x %dx%d 32BGRA IOSurface test frames ===\n", W, H);
        CVPixelBufferRef pool[4];
        for (int i = 0; i < 4; i++) pool[i] = makeBGRA(W, H, i);

        printf("=== True Low-Latency Hardware Encode & Throughput Benchmark (Apple Silicon, 2560x1600 BGRA -> HEVC) ===\n");
        benchProfile("m4_hevc_main_420",   "HEVC_Main_AutoLevel",      W, H, pool, 4, outDir, 1);
        benchProfile("m4_hevc_main10_420", "HEVC_Main10_AutoLevel",    W, H, pool, 4, outDir, 1);
        benchProfile("m4_hevc_422_10bit",  "HEVC_Main42210_AutoLevel", W, H, pool, 4, outDir, 1);
        benchProfile("m4_hevc_444_8bit",   "HEVC_Main444_AutoLevel",   W, H, pool, 4, outDir, 1);
        benchProfile("m4_hevc_444_10bit",  "HEVC_Main44410_AutoLevel", W, H, pool, 4, outDir, 1);

        // Also test 3024x1964 native MacBook Pro Retina resolution!
        int W2 = 3024, H2 = 1964;
        CVPixelBufferRef pool2[4];
        for (int i = 0; i < 4; i++) pool2[i] = makeBGRA(W2, H2, i);
        printf("=== Native MacBook Pro 14\" Retina Benchmark (3024x1964 BGRA -> HEVC) ===\n");
        benchProfile("m4_3k_hevc_444_8bit",  "HEVC_Main444_AutoLevel",   W2, H2, pool2, 4, outDir, 1);
        benchProfile("m4_3k_hevc_444_10bit", "HEVC_Main44410_AutoLevel", W2, H2, pool2, 4, outDir, 1);

        for (int i = 0; i < 4; i++) { CVPixelBufferRelease(pool[i]); CVPixelBufferRelease(pool2[i]); }
    }
    return 0;
}

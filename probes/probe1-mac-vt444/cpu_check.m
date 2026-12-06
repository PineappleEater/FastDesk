
#import <Foundation/Foundation.h>
#import <CoreVideo/CoreVideo.h>
#import <CoreMedia/CoreMedia.h>
#import <VideoToolbox/VideoToolbox.h>
#import <mach/mach_time.h>
#import <sys/resource.h>

static double ticksMs(uint64_t t){ static mach_timebase_info_data_t i={0}; if(!i.denom) mach_timebase_info(&i); return (double)t*i.numer/i.denom/1e6; }
static double cpuMs(void){ struct rusage r; getrusage(RUSAGE_SELF, &r); return (r.ru_utime.tv_sec+r.ru_stime.tv_sec)*1000.0 + (r.ru_utime.tv_usec+r.ru_stime.tv_usec)/1000.0; }

static void cb(void *rc, void *sr, OSStatus st, VTEncodeInfoFlags f, CMSampleBufferRef sb){
    int *cnt = (int*)rc; if(st==noErr && sb) (*cnt)++;
}

static void test(const char *tag, const char *prof, int lowLat, CVPixelBufferRef *pool){
    NSMutableDictionary *spec = [@{(__bridge NSString*)kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder:@YES} mutableCopy];
    if(lowLat) spec[(__bridge NSString*)kVTVideoEncoderSpecification_EnableLowLatencyRateControl] = @YES;
    int cnt=0;
    VTCompressionSessionRef s=NULL;
    OSStatus st = VTCompressionSessionCreate(NULL, 2560, 1600, kCMVideoCodecType_HEVC, (__bridge CFDictionaryRef)spec, NULL, NULL, cb, &cnt, &s);
    if(st!=noErr||!s){ printf("%-28s CREATE_ERR %d\n", tag, (int)st); return; }
    CFStringRef p = CFStringCreateWithCString(NULL, prof, kCFStringEncodingUTF8);
    VTSessionSetProperty(s, kVTCompressionPropertyKey_ProfileLevel, p); CFRelease(p);
    VTSessionSetProperty(s, kVTCompressionPropertyKey_RealTime, kCFBooleanTrue);
    VTSessionSetProperty(s, kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse);
    int br=80000000; CFNumberRef b=CFNumberCreate(NULL,kCFNumberIntType,&br); VTSessionSetProperty(s, kVTCompressionPropertyKey_AverageBitRate, b); CFRelease(b);
    int fps=120; CFNumberRef fn=CFNumberCreate(NULL,kCFNumberIntType,&fps); VTSessionSetProperty(s, kVTCompressionPropertyKey_ExpectedFrameRate, fn); CFRelease(fn);
    VTCompressionSessionPrepareToEncodeFrames(s);
    CFBooleanRef hw=NULL;
    OSStatus hst = VTSessionCopyProperty(s, kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder, NULL, &hw);
    int isHW = (hst==noErr && hw && CFBooleanGetValue(hw)); if(hw) CFRelease(hw);
    // warmup
    for(int i=0;i<5;i++) VTCompressionSessionEncodeFrame(s, pool[i%4], CMTimeMake(i,120), CMTimeMake(1,120), NULL, NULL, NULL);
    VTCompressionSessionCompleteFrames(s, kCMTimeInvalid);
    cnt=0;
    double c0=cpuMs(); uint64_t t0=mach_absolute_time();
    for(int i=0;i<120;i++) VTCompressionSessionEncodeFrame(s, pool[i%4], CMTimeMake(10+i,120), CMTimeMake(1,120), NULL, NULL, NULL);
    VTCompressionSessionCompleteFrames(s, kCMTimeInvalid);
    double wall=ticksMs(mach_absolute_time()-t0), cpu=cpuMs()-c0;
    printf("%-28s | lowLat=%d | propHW=%d(st=%d) | frames=%3d | wall=%6.1fms (%5.1f fps) | procCPU=%5.1fms (%.1f%% of 1 core)\n",
           tag, lowLat, isHW, (int)hst, cnt, wall, cnt*1000.0/wall, cpu, cpu*100.0/wall);
    VTCompressionSessionInvalidate(s); CFRelease(s);
}

int main(){
    @autoreleasepool {
        CVPixelBufferRef pool[4];
        NSDictionary *a = @{(__bridge NSString*)kCVPixelBufferIOSurfacePropertiesKey:@{}, (__bridge NSString*)kCVPixelBufferMetalCompatibilityKey:@YES};
        for(int i=0;i<4;i++){
            CVPixelBufferCreate(NULL, 2560, 1600, kCVPixelFormatType_32BGRA, (__bridge CFDictionaryRef)a, &pool[i]);
            CVPixelBufferLockBaseAddress(pool[i], 0);
            memset(CVPixelBufferGetBaseAddress(pool[i]), 40+i*30, CVPixelBufferGetBytesPerRow(pool[i])*1600);
            CVPixelBufferUnlockBaseAddress(pool[i], 0);
        }
        test("Main420_noLL",    "HEVC_Main_AutoLevel",      0, pool);
        test("Main420_LL",      "HEVC_Main_AutoLevel",      1, pool);
        test("Main444_8_noLL",  "HEVC_Main444_AutoLevel",   0, pool);
        test("Main444_8_LL",    "HEVC_Main444_AutoLevel",   1, pool);
        test("Main444_10_noLL", "HEVC_Main44410_AutoLevel", 0, pool);
        test("Main444_10_LL",   "HEVC_Main44410_AutoLevel", 1, pool);
        for(int i=0;i<4;i++) CVPixelBufferRelease(pool[i]);
    }
}

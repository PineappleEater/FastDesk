// Exercise the actual AppKit styleMask transition and Metal shader path on
// the main thread. No host, live screen contents, or network session needed.
#import "metal_window.m"
#import <assert.h>
#import <unistd.h>

// The controller must not order the test window above the user's windows.
@interface ProbeWindow : NSWindow
@end
@implementation ProbeWindow
- (void)makeKeyAndOrderFront:(id)sender {}
- (void)orderWindow:(NSWindowOrderingMode)place relativeTo:(NSInteger)other {}
@end

@interface ProbeLayer : CAMetalLayer {
@public
    BOOL skipOnce;
    id<CAMetalDrawable> drawn;
}
@end
@implementation ProbeLayer
- (id<CAMetalDrawable>)nextDrawable {
    drawn = nil;
    if (skipOnce) {
        skipOnce = NO;
        return nil;
    }
    drawn = [super nextDrawable];
    return drawn;
}
@end

@interface ProbeView : FastDeskMetalView
@end
@implementation ProbeView
- (CALayer *)makeBackingLayer { return [ProbeLayer layer]; }
// Drive ticks explicitly so a real display link cannot consume the injected miss.
- (void)startOrSyncDisplayLink {}
@end

static CVPixelBufferRef testFrame(void) {
    CVPixelBufferRef frame = NULL;
    NSDictionary *opts = @{(id)kCVPixelBufferIOSurfacePropertiesKey: @{},
                           (id)kCVPixelBufferMetalCompatibilityKey: @YES};
    CVReturn result = CVPixelBufferCreate(NULL, 320, 200, kCVPixelFormatType_32BGRA,
                                          (__bridge CFDictionaryRef)opts, &frame);
    assert(result == kCVReturnSuccess && frame);
    CVPixelBufferLockBaseAddress(frame, 0);
    for (int y = 0; y < 200; ++y) {
        uint8_t *base = CVPixelBufferGetBaseAddress(frame);
        uint32_t *row = (uint32_t *)(base + y * CVPixelBufferGetBytesPerRow(frame));
        // An edge with non-neutral color exercises both sharpen and color filters.
        for (int x = 0; x < 320; ++x) row[x] = (x == 159 || x == 160) ? 0xffb9aac8 : 0xff64445e;
    }
    CVPixelBufferUnlockBaseAddress(frame, 0);
    return frame;
}

static uint32_t readPixel(ProbeView *view) {
    ProbeLayer *layer = (ProbeLayer *)view.layer;
    id<MTLTexture> texture = layer->drawn.texture;
    assert(texture);
    id<MTLBuffer> buffer = [view->_device newBufferWithLength:256 options:MTLResourceStorageModeShared];
    id<MTLCommandBuffer> cmd = [view->_queue commandBuffer];
    id<MTLBlitCommandEncoder> blit = [cmd blitCommandEncoder];
    [blit copyFromTexture:texture sourceSlice:0 sourceLevel:0
             sourceOrigin:MTLOriginMake(texture.width / 2, texture.height / 2, 0)
               sourceSize:MTLSizeMake(1, 1, 1) toBuffer:buffer destinationOffset:0
   destinationBytesPerRow:256 destinationBytesPerImage:256];
    [blit endEncoding];
    [cmd commit];
    [cmd waitUntilCompleted];
    assert(cmd.status == MTLCommandBufferStatusCompleted);
    layer->drawn = nil;
    return *(uint32_t *)buffer.contents;
}

static void checkFilters(FastDeskWindowController *controller, uint32_t original) {
    ProbeView *view = (ProbeView *)controller->_metalView;
    ProbeLayer *layer = (ProbeLayer *)view.layer;
    uint32_t pixels[6];
    for (int i = 0; i <= 6; ++i) @autoreleasepool {
        int mode = i % 6;
        fastdesk_mac_set_display_filter((__bridge void *)controller, mode, 1.0f);
        if (mode == 2) {
            layer->skipOnce = YES;
            [view onDisplayLinkTick:nil];
            assert(!layer->skipOnce && !layer->drawn);
        }
        [view onDisplayLinkTick:nil];
        uint32_t pixel = readPixel(view);
        if (mode == 0) assert(pixel == original);
        for (int j = 0; j < mode; ++j) assert(pixel != pixels[j]);
        pixels[mode] = pixel;
    }
    printf("%s pixels:", controller->_isFullScreen ? "fullscreen" : "windowed");
    for (int i = 0; i < 6; ++i) printf(" %08x", pixels[i]);
    printf("\n");
}

int main(void) {
    @autoreleasepool {
        alarm(45);
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        if (!MTLCreateSystemDefaultDevice() || !NSScreen.mainScreen) {
            fprintf(stderr, "Skipping fullscreen probe: no Metal device or display\n");
            return 0;
        }
        FastDeskWindowController *controller = [FastDeskWindowController new];
        controller->_statsLock = OS_UNFAIR_LOCK_INIT;
        NSWindowStyleMask mask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
            NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable | NSWindowStyleMaskFullSizeContentView;
        NSWindow *window = [[ProbeWindow alloc] initWithContentRect:NSMakeRect(50, 50, 720, 450)
                                                          styleMask:mask backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        window.ignoresMouseEvents = YES;
        window.titlebarAppearsTransparent = YES;
        window.delegate = controller;
        NSView *root = [[NSView alloc] initWithFrame:window.contentView.bounds];
        root.wantsLayer = YES;
        root.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        ProbeView *view = [[ProbeView alloc] initWithFrame:root.bounds];
        view.autoresizingMask = root.autoresizingMask;
        view->_controller = controller;
        [root addSubview:view];
        window.contentView = root;
        controller->_streamWindow = window;
        controller->_metalView = view;
        view->_metalLayer.framebufferOnly = NO;

        CVPixelBufferRef frame = testFrame();
        assert([view enqueueDecodedPixelBuffer:frame frameId:0 ptsUs:0]);
        [view setLiveVideoActive:YES width:320 height:200];
        [view onDisplayLinkTick:nil];
        uint32_t original = readPixel(view);
        assert(original == 0xffb9aac8);

        for (int i = 0; i < 4; ++i) @autoreleasepool {
            [controller toggleCustomFullScreen:nil];
            NSDate *limit = [NSDate dateWithTimeIntervalSinceNow:4];
            while (controller->_morphingFrame && limit.timeIntervalSinceNow > 0) {
                [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]];
            }
            assert(!controller->_morphingFrame && controller->_isFullScreen == (i % 2 == 0));
            // A static desktop won't supply another frame when a filter changes.
            checkFilters(controller, original);
            assert([view enqueueDecodedPixelBuffer:frame frameId:i + 1 ptsUs:0]);
            [view onDisplayLinkTick:nil];
            assert(readPixel(view) == original);
        }

        // Also exercise a temporary detach even on OS versions where changing
        // the window style leaves the view attached.
        [view removeFromSuperview];
        assert([view enqueueDecodedPixelBuffer:frame frameId:5 ptsUs:0]);
        [view onDisplayLinkTick:nil];
        assert(!((ProbeLayer *)view.layer)->drawn);
        [root addSubview:view];
        checkFilters(controller, original);
        [view stopDisplayLink];
        assert(![view enqueueDecodedPixelBuffer:frame frameId:6 ptsUs:0]);
        CVPixelBufferRelease(frame);
        [controller cancelAllTimers];
        window.delegate = nil;
        [window close];
    }
    return 0;
}

// Replace the network and host input functions referenced by metal_window.m.
void fd_ml_start_async(id<FastDeskVideoTarget> view, const FastDeskMoonlightParams *params) {}
void fd_ml_stop_async(void) {}
void fd_ml_stop_sync(void) {}
void fd_ml_set_audio_muted(bool muted) {}
void fd_ml_send_mouse_pos(short x, short y, short refW, short refH) {}
void fd_ml_send_mouse_rel(short dx, short dy) {}
void fd_ml_send_mouse_btn(bool pressed, int button) {}
void fd_ml_send_scroll(short v, short h) {}
void fd_ml_send_key(short vk, bool down, char mods) {}
void fd_ml_send_special_combo(int combo) {}
void fd_ml_get_stream_state(bool *connected, double *fps, double *ms, double *mbps,
                            uint32_t *w, uint32_t *h, uint32_t *rtt, uint32_t *rttVar,
                            double *host, double *rx, double *loss, char *status, size_t statusSize,
                            char *codec, size_t codecSize) {}
void fd_ml_get_smoothness_stats(double *p99, double *low) {}
void fd_core_start(id<FastDeskVideoTarget> view, int w, int h, int fps, bool hevc,
                   bool chroma444, bool tenBit, FastDeskCoreInputCallback callback) {}

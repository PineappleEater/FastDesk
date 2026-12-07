#import "fastdesk_mac_internal.h"
#import <QuartzCore/QuartzCore.h>
#import <mach/mach_time.h>
#import <os/lock.h>

static const CGFloat kTopBarHeight = 38.0;

@interface FastDeskStreamWindow : NSWindow
@end
@implementation FastDeskStreamWindow
- (BOOL)canBecomeKeyWindow { return YES; }
- (BOOL)canBecomeMainWindow { return YES; }
- (NSRect)constrainFrameRect:(NSRect)frameRect toScreen:(NSScreen *)screen {
    if ((self.styleMask & NSWindowStyleMaskBorderless) != 0) {
        return frameRect;
    }
    return [super constrainFrameRect:frameRect toScreen:screen];
}
@end

static double fd_ticks_to_ms(uint64_t ticks) {
    static mach_timebase_info_data_t info = {0};
    if (info.denom == 0) mach_timebase_info(&info);
    return (double)ticks * (double)info.numer / (double)info.denom / 1e6;
}

static void fd_run_on_main(dispatch_block_t block) {
    if ([NSThread isMainThread]) {
        block();
    } else {
        dispatch_async(dispatch_get_main_queue(), block);
    }
}

// Complete macOS CGKeyCode -> Windows Virtual-Key (VK_*) mapping table
static uint16_t mac_keycode_to_vk(unsigned short kc) {
    switch (kc) {
        case 0x00: return 0x41; // A
        case 0x0B: return 0x42; // B
        case 0x08: return 0x43; // C
        case 0x02: return 0x44; // D
        case 0x0E: return 0x45; // E
        case 0x03: return 0x46; // F
        case 0x05: return 0x47; // G
        case 0x04: return 0x48; // H
        case 0x22: return 0x49; // I
        case 0x26: return 0x4A; // J
        case 0x28: return 0x4B; // K
        case 0x25: return 0x4C; // L
        case 0x2E: return 0x4D; // M
        case 0x2D: return 0x4E; // N
        case 0x1F: return 0x4F; // O
        case 0x23: return 0x50; // P
        case 0x0C: return 0x51; // Q
        case 0x0F: return 0x52; // R
        case 0x01: return 0x53; // S
        case 0x11: return 0x54; // T
        case 0x20: return 0x55; // U
        case 0x09: return 0x56; // V
        case 0x0D: return 0x57; // W
        case 0x07: return 0x58; // X
        case 0x10: return 0x59; // Y
        case 0x06: return 0x5A; // Z
        case 0x1D: return 0x30; // 0
        case 0x12: return 0x31; // 1
        case 0x13: return 0x32; // 2
        case 0x14: return 0x33; // 3
        case 0x15: return 0x34; // 4
        case 0x17: return 0x35; // 5
        case 0x16: return 0x36; // 6
        case 0x1A: return 0x37; // 7
        case 0x1C: return 0x38; // 8
        case 0x19: return 0x39; // 9
        case 0x24: return 0x0D; // Return
        case 0x30: return 0x09; // Tab
        case 0x31: return 0x20; // Space
        case 0x33: return 0x08; // Backspace
        case 0x35: return 0x1B; // Escape
        case 0x75: return 0x2E; // Forward Delete
        case 0x7B: return 0x25; // Left
        case 0x7C: return 0x27; // Right
        case 0x7D: return 0x28; // Down
        case 0x7E: return 0x26; // Up
        case 0x73: return 0x24; // Home
        case 0x77: return 0x23; // End
        case 0x74: return 0x21; // Page Up
        case 0x79: return 0x22; // Page Down
        case 0x7A: return 0x70; // F1
        case 0x78: return 0x71; // F2
        case 0x63: return 0x72; // F3
        case 0x76: return 0x73; // F4
        case 0x60: return 0x74; // F5
        case 0x61: return 0x75; // F6
        case 0x62: return 0x76; // F7
        case 0x64: return 0x77; // F8
        case 0x65: return 0x78; // F9
        case 0x6D: return 0x79; // F10
        case 0x67: return 0x7A; // F11
        case 0x6F: return 0x7B; // F12
        case 0x1B: return 0xBD; // -
        case 0x18: return 0xBB; // =
        case 0x21: return 0xDB; // [
        case 0x1E: return 0xDD; // ]
        case 0x2A: return 0xDC; // backslash
        case 0x29: return 0xBA; // ;
        case 0x27: return 0xDE; // '
        case 0x2B: return 0xBC; // ,
        case 0x2F: return 0xBE; // .
        case 0x2C: return 0xBF; // /
        case 0x32: return 0xC0; // `
        case 0x39: return 0x14; // Caps Lock
        default:   return 0;
    }
}

static NSString *const kFastDeskMSL = @""
"#include <metal_stdlib>\n"
"using namespace metal;\n"
"struct Uniforms {\n"
"    float time;\n"
"    float mouseX;\n"
"    float mouseY;\n"
"    float mouseInside;\n"
"    float width;\n"
"    float height;\n"
"    float privacy;\n"
"    float chroma444;\n"
"};\n"
"struct VOut { float4 pos [[position]]; float2 uv; };\n"
"vertex VOut vs_main(uint vid [[vertex_id]]) {\n"
"    float2 verts[3] = { float2(-1.0, -1.0), float2(3.0, -1.0), float2(-1.0, 3.0) };\n"
"    VOut o;\n"
"    o.pos = float4(verts[vid], 0.0, 1.0);\n"
"    o.uv = float2((verts[vid].x + 1.0) * 0.5, (1.0 - verts[vid].y) * 0.5);\n"
"    return o;\n"
"}\n"
"fragment float4 fs_main(VOut in [[stage_in]], constant Uniforms &u [[buffer(0)]]) {\n"
"    float2 px = in.uv * float2(u.width, u.height);\n"
"    float3 bg = mix(float3(0.085, 0.090, 0.102), float3(0.062, 0.066, 0.076), in.uv.y);\n"
"    float gx = step(0.990, fract(px.x / 72.0));\n"
"    float gy = step(0.990, fract(px.y / 72.0));\n"
"    bg += float3(0.022, 0.024, 0.028) * max(gx, gy);\n"
"    float sweepX = fract(u.time * 0.24);\n"
"    float bar = exp(-abs(in.uv.x - sweepX) * 220.0);\n"
"    float3 accent = (u.chroma444 > 0.5) ? float3(0.76, 0.80, 0.86) : float3(0.86, 0.68, 0.42);\n"
"    bg += accent * bar * 0.16;\n"
"    if (u.mouseInside > 0.5) {\n"
"        float2 mpx = float2(u.mouseX * u.width, u.mouseY * u.height);\n"
"        float d = length(px - mpx);\n"
"        float ring = smoothstep(14.5, 13.5, d) * smoothstep(11.8, 12.8, d);\n"
"        bg += float3(0.85, 0.88, 0.94) * (ring * 0.65);\n"
"    }\n"
"    return float4(bg, 1.0);\n"
"}\n";

typedef struct {
    float time;
    float mouseX;
    float mouseY;
    float mouseInside;
    float width;
    float height;
    float privacy;
    float chroma444;
} MetalUniforms;

@interface FastDeskPassThroughView : NSView
@end
@implementation FastDeskPassThroughView
- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }
@end

@interface FastDeskHudBox : FastDeskPassThroughView
@end
@implementation FastDeskHudBox
- (BOOL)isFlipped { return YES; }
@end

static NSTextField *fd_make_hud_label(NSRect frame, NSFont *font, NSColor *color, NSTextAlignment align) {
    NSTextField *tf = [NSTextField labelWithString:@""];
    tf.frame = frame;
    tf.font = font;
    tf.textColor = color;
    tf.alignment = align;
    tf.backgroundColor = [NSColor clearColor];
    tf.bezeled = NO;
    tf.editable = NO;
    tf.selectable = NO;
    tf.usesSingleLineMode = YES;
    tf.lineBreakMode = NSLineBreakByTruncatingTail;
    return tf;
}

@class FastDeskWindowController;

@interface FastDeskMetalView : NSView <FastDeskVideoTarget> {
@public
    id<MTLDevice> _device;
    id<MTLCommandQueue> _queue;
    id<MTLRenderPipelineState> _pipeline;
    CAMetalLayer *_metalLayer;
    FastDeskPassThroughView *_videoView;
    AVSampleBufferDisplayLayer *_videoLayer;
    CVDisplayLinkRef _displayLink;
    _Atomic bool _dlAlive;
    uint64_t _startTick;
    uint64_t _lastFrameTick;
    uint64_t _fpsWindowTick;
    int _fpsWindowFrames;
    _Atomic double _measuredFps;
    _Atomic double _frameTimeMs;
    _Atomic double _mouseX;
    _Atomic double _mouseY;
    _Atomic bool _mouseInside;
    _Atomic bool _privacy;
    _Atomic bool _chroma444;
    _Atomic bool _showHud;
    _Atomic bool _liveVideo;
    _Atomic bool _readOnly;
    _Atomic int _scaleMode; // 0=fit, 1=actual, 2=fill
    _Atomic uint32_t _videoW;
    _Atomic uint32_t _videoH;
    _Atomic uint32_t _drawableW;
    _Atomic uint32_t _drawableH;
    NSEventModifierFlags _lastModFlags;
    FastDeskKeyCallback _keyCb;
    void *_cbCtx;
    __weak FastDeskWindowController *_controller;
    NSTrackingArea *_trackingArea;
    FastDeskHudBox *_hudBox;
    NSView *_hudDot;
    NSTextField *_hudProtoLbl;
    NSTextField *_hudClockLbl;
    NSTextField *_hudRttVal;
    NSTextField *_hudLossVal;
    NSTextField *_hudFpsVal;
    NSTextField *_hudFrmVal;
    NSTextField *_hudBwVal;
    NSTextField *_hudEncVal;
    NSTextField *_hudRxVal;
    NSTextField *_hudSpecLbl;
    NSTimer *_hudTimer;
}
- (void)renderFrame;
- (void)stopDisplayLink;
- (void)applyVideoScaleLayout;
@end

@interface FastDeskWindowController : NSObject <NSWindowDelegate> {
@public
    NSWindow *_streamWindow;
    FastDeskMetalView *_metalView;
    __weak NSWindow *_orbWindow;
    os_unfair_lock _statsLock;
    CGFloat _overlayHeight;
    BOOL _menuExpanded;
    _Atomic bool _isFullScreen;
    _Atomic bool _fsPinTopBar;
    BOOL _fsTopBarVisible;
    BOOL _topbarHovered;
    _Atomic bool _alwaysOnTop;
    _Atomic bool _miniMode;
    BOOL _pendingMiniAfterFsExit;
    BOOL _morphingFrame;
    BOOL _closingAnimated;
    _Atomic bool _closeRequested;
    NSRect _savedNormalFrame;
    NSRect _savedWindowedFrame;
    NSTimer *_fsHideTimer;
    int _themeMode; // 0=system, 1=light, 2=dark
    _Atomic bool _active;
    FastDeskClosedCallback _closedCb;
    void *_cbCtx;
    // HUD metadata stored on controller under _statsLock so updates before _metalView mounts are never dropped
    char _hudRouteLabel[96];
    uint32_t _hudTargetBitrateKbps;
    uint32_t _hudFallbackRttMs;
    bool _hudIsRelay;
}
- (void)layoutViews;
- (void)onPointerDistFromTop:(CGFloat)dist;
- (void)setTopbarHovered:(BOOL)hovered;
- (void)toggleCustomFullScreen:(id)sender;
- (void)beginAnimatedCloseWithRelease:(void (*)(void *))releaseCb ctx:(void *)releaseCtx;
@end

static CVReturn fd_display_link_cb(CVDisplayLinkRef dl,
                                   const CVTimeStamp *now,
                                   const CVTimeStamp *outputTime,
                                   CVOptionFlags flagsIn,
                                   CVOptionFlags *flagsOut,
                                   void *ctx) {
    (void)dl; (void)now; (void)outputTime; (void)flagsIn; (void)flagsOut;
    @autoreleasepool {
        FastDeskMetalView *view = (__bridge FastDeskMetalView *)ctx;
        if (!view || !atomic_load(&view->_dlAlive)) return kCVReturnSuccess;
        if (!atomic_load(&view->_liveVideo)) {
            [view renderFrame];
        }
    }
    return kCVReturnSuccess;
}

@implementation FastDeskMetalView

+ (Class)layerClass { return [CAMetalLayer class]; }
- (CALayer *)makeBackingLayer { return [CAMetalLayer layer]; }
- (BOOL)wantsUpdateLayer { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }

- (AVSampleBufferDisplayLayer *)videoDisplayLayer { return _videoLayer; }

- (AVSampleBufferDisplayLayer *)recreateVideoDisplayLayer {
    __block AVSampleBufferDisplayLayer *newLayer = nil;
    void (^work)(void) = ^{
        if (self->_videoLayer) {
            [self->_videoLayer flushAndRemoveImage];
            [self->_videoLayer removeFromSuperlayer];
        }
        AVSampleBufferDisplayLayer *layer = [[AVSampleBufferDisplayLayer alloc] init];
        layer.frame = self->_videoView.bounds;
        layer.videoGravity = AVLayerVideoGravityResizeAspect;
        layer.backgroundColor = [NSColor blackColor].CGColor;
        layer.zPosition = 10.0;
        self->_videoLayer = layer;
        if (!self->_videoView.layer) {
            self->_videoView.wantsLayer = YES;
        }
        self->_videoView.layer.masksToBounds = YES;
        self->_videoView.layer.backgroundColor = [NSColor blackColor].CGColor;
        [self->_videoView.layer addSublayer:layer];
        [self applyVideoScaleLayout];
        newLayer = layer;
    };
    if ([NSThread isMainThread]) {
        work();
    } else {
        dispatch_sync(dispatch_get_main_queue(), work);
    }
    return newLayer;
}

- (void)applyVideoScaleLayout {
    if (!_videoLayer || !_videoView) return;
    _videoView.frame = self.bounds;
    int mode = atomic_load(&_scaleMode);
    uint32_t vw = atomic_load(&_videoW);
    uint32_t vh = atomic_load(&_videoH);
    NSRect b = _videoView.bounds;
    CGFloat scale = self.window.backingScaleFactor ?: [NSScreen mainScreen].backingScaleFactor ?: 2.0;

    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    _videoView.layer.masksToBounds = YES;
    _videoLayer.contentsScale = scale;
    if (mode == 2) {
        _videoLayer.videoGravity = AVLayerVideoGravityResizeAspectFill;
        _videoLayer.frame = b;
    } else if (mode == 1 && vw > 0 && vh > 0) {
        CGFloat lw = (CGFloat)vw / scale;
        CGFloat lh = (CGFloat)vh / scale;
        _videoLayer.videoGravity = AVLayerVideoGravityResize;
        _videoLayer.frame = NSMakeRect(
            round((b.size.width - lw) * 0.5),
            round((b.size.height - lh) * 0.5),
            lw,
            lh
        );
    } else {
        _videoLayer.videoGravity = AVLayerVideoGravityResizeAspect;
        _videoLayer.frame = b;
    }
    [CATransaction commit];
}

- (void)setLiveVideoActive:(BOOL)active width:(uint32_t)w height:(uint32_t)h {
    fd_run_on_main(^{
        atomic_store(&self->_liveVideo, active ? true : false);
        atomic_store(&self->_videoW, w);
        atomic_store(&self->_videoH, h);
        BOOL wasHidden = self->_videoView.hidden;
        self->_videoView.hidden = !active;
        [self applyVideoScaleLayout];
        if (active && wasHidden && self->_videoView.layer) {
            CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
            fade.fromValue = @(0.0);
            fade.toValue = @(1.0);
            fade.duration = 0.11;
            fade.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            [self->_videoView.layer addAnimation:fade forKey:@"fdFirstFrameFade"];
        }
    });
}

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (self) {
        self.wantsLayer = YES;
        _device = MTLCreateSystemDefaultDevice();
        _queue = [_device newCommandQueue];
        _startTick = mach_absolute_time();
        _lastFrameTick = _startTick;
        _fpsWindowTick = _startTick;
        atomic_store(&_chroma444, true);
        atomic_store(&_showHud, true);

        CAMetalLayer *ml = (CAMetalLayer *)self.layer;
        _metalLayer = ml;
        ml.device = _device;
        ml.pixelFormat = MTLPixelFormatBGRA8Unorm;
        ml.framebufferOnly = YES;
        ml.displaySyncEnabled = YES;
        ml.maximumDrawableCount = 3;

        // Zero-copy Apple Silicon hardware video view (sublayer AVSampleBufferDisplayLayer inside clipped container)
        _videoView = [[FastDeskPassThroughView alloc] initWithFrame:self.bounds];
        _videoView.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        _videoView.wantsLayer = YES;
        _videoView.layer.masksToBounds = YES;
        _videoView.layer.backgroundColor = [NSColor blackColor].CGColor;
        _videoLayer = [[AVSampleBufferDisplayLayer alloc] init];
        _videoLayer.frame = _videoView.bounds;
        _videoLayer.videoGravity = AVLayerVideoGravityResizeAspect;
        _videoLayer.backgroundColor = [NSColor blackColor].CGColor;
        _videoLayer.zPosition = 10.0;
        [_videoView.layer addSublayer:_videoLayer];
        _videoView.hidden = YES;
        [self addSubview:_videoView];

        NSError *err = nil;
        id<MTLLibrary> lib = [_device newLibraryWithSource:kFastDeskMSL options:nil error:&err];
        if (lib) {
            MTLRenderPipelineDescriptor *desc = [[MTLRenderPipelineDescriptor alloc] init];
            desc.vertexFunction = [lib newFunctionWithName:@"vs_main"];
            desc.fragmentFunction = [lib newFunctionWithName:@"fs_main"];
            desc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
            _pipeline = [_device newRenderPipelineStateWithDescriptor:desc error:&err];
        }

        // Bottom-right UU-style structured click-through telemetry HUD (248x138, tabular digits, zero layout wobble)
        _hudBox = [[FastDeskHudBox alloc] initWithFrame:NSMakeRect(frame.size.width - 262, 14, 248, 138)];
        _hudBox.autoresizingMask = NSViewMinXMargin | NSViewMaxYMargin;
        _hudBox.wantsLayer = YES;
        _hudBox.layer.backgroundColor = [NSColor colorWithRed:0.045 green:0.052 blue:0.072 alpha:0.84].CGColor;
        _hudBox.layer.cornerRadius = 8.0;
        _hudBox.layer.borderWidth = 0.75;
        _hudBox.layer.borderColor = [NSColor colorWithWhite:1.0 alpha:0.12].CGColor;
        _hudBox.layer.zPosition = 100.0;

        NSFont *fHead = [NSFont systemFontOfSize:11.0 weight:NSFontWeightSemibold];
        NSFont *fKey  = [NSFont systemFontOfSize:10.0 weight:NSFontWeightRegular];
        NSFont *fVal  = [NSFont monospacedDigitSystemFontOfSize:10.5 weight:NSFontWeightMedium];
        NSFont *fFoot = [NSFont monospacedDigitSystemFontOfSize:9.8 weight:NSFontWeightRegular];
        NSColor *cHi   = [NSColor colorWithWhite:0.97 alpha:0.96];
        NSColor *cKey  = [NSColor colorWithWhite:0.70 alpha:0.68];
        NSColor *cSub  = [NSColor colorWithWhite:0.84 alpha:0.78];

        _hudDot = [[NSView alloc] initWithFrame:NSMakeRect(11, 13, 6, 6)];
        _hudDot.wantsLayer = YES;
        _hudDot.layer.cornerRadius = 3.0;
        _hudDot.layer.backgroundColor = [NSColor colorWithRed:0.204 green:0.827 blue:0.600 alpha:1.0].CGColor;
        [_hudBox addSubview:_hudDot];

        _hudProtoLbl = fd_make_hud_label(NSMakeRect(22, 8, 162, 16), fHead, cHi, NSTextAlignmentLeft);
        _hudProtoLbl.stringValue = @"UDP 连接中...";
        _hudClockLbl = fd_make_hud_label(NSMakeRect(184, 8, 53, 16), fVal, cKey, NSTextAlignmentRight);
        _hudClockLbl.stringValue = @"00:00:00";
        [_hudBox addSubview:_hudProtoLbl];
        [_hudBox addSubview:_hudClockLbl];

        NSView *div = [[NSView alloc] initWithFrame:NSMakeRect(11, 29, 226, 1)];
        div.wantsLayer = YES;
        div.layer.backgroundColor = [NSColor colorWithWhite:1.0 alpha:0.10].CGColor;
        [_hudBox addSubview:div];

        // Row 1: Network RTT + Jitter | Packet/Frame Loss
        [_hudBox addSubview:fd_make_hud_label(NSMakeRect(11, 36, 26, 15), fKey, cKey, NSTextAlignmentLeft)];
        ((NSTextField *)_hudBox.subviews.lastObject).stringValue = @"延迟";
        _hudRttVal = fd_make_hud_label(NSMakeRect(36, 36, 94, 15), fVal, cHi, NSTextAlignmentRight);
        _hudRttVal.stringValue = @"-- ms";
        [_hudBox addSubview:_hudRttVal];

        [_hudBox addSubview:fd_make_hud_label(NSMakeRect(142, 36, 26, 15), fKey, cKey, NSTextAlignmentLeft)];
        ((NSTextField *)_hudBox.subviews.lastObject).stringValue = @"丢包";
        _hudLossVal = fd_make_hud_label(NSMakeRect(168, 36, 69, 15), fVal, cHi, NSTextAlignmentRight);
        _hudLossVal.stringValue = @"0.0%";
        [_hudBox addSubview:_hudLossVal];

        // Row 2: FPS | Frame Interval
        [_hudBox addSubview:fd_make_hud_label(NSMakeRect(11, 55, 26, 15), fKey, cKey, NSTextAlignmentLeft)];
        ((NSTextField *)_hudBox.subviews.lastObject).stringValue = @"帧率";
        _hudFpsVal = fd_make_hud_label(NSMakeRect(36, 55, 94, 15), fVal, cHi, NSTextAlignmentRight);
        _hudFpsVal.stringValue = @"-- fps";
        [_hudBox addSubview:_hudFpsVal];

        [_hudBox addSubview:fd_make_hud_label(NSMakeRect(142, 55, 26, 15), fKey, cKey, NSTextAlignmentLeft)];
        ((NSTextField *)_hudBox.subviews.lastObject).stringValue = @"帧距";
        _hudFrmVal = fd_make_hud_label(NSMakeRect(168, 55, 69, 15), fVal, cHi, NSTextAlignmentRight);
        _hudFrmVal.stringValue = @"-- ms";
        [_hudBox addSubview:_hudFrmVal];

        // Row 3: Live Bitrate / Target Ceiling
        [_hudBox addSubview:fd_make_hud_label(NSMakeRect(11, 74, 26, 15), fKey, cKey, NSTextAlignmentLeft)];
        ((NSTextField *)_hudBox.subviews.lastObject).stringValue = @"码率";
        _hudBwVal = fd_make_hud_label(NSMakeRect(42, 74, 195, 15), fVal, cHi, NSTextAlignmentRight);
        _hudBwVal.stringValue = @"-- Mbps";
        [_hudBox addSubview:_hudBwVal];

        // Row 4: Host NVENC Encode | Network Frame Receive
        [_hudBox addSubview:fd_make_hud_label(NSMakeRect(11, 93, 26, 15), fKey, cKey, NSTextAlignmentLeft)];
        ((NSTextField *)_hudBox.subviews.lastObject).stringValue = @"编码";
        _hudEncVal = fd_make_hud_label(NSMakeRect(36, 93, 94, 15), fVal, cSub, NSTextAlignmentRight);
        _hudEncVal.stringValue = @"-- ms";
        [_hudBox addSubview:_hudEncVal];

        [_hudBox addSubview:fd_make_hud_label(NSMakeRect(142, 93, 26, 15), fKey, cKey, NSTextAlignmentLeft)];
        ((NSTextField *)_hudBox.subviews.lastObject).stringValue = @"收包";
        _hudRxVal = fd_make_hud_label(NSMakeRect(168, 93, 69, 15), fVal, cSub, NSTextAlignmentRight);
        _hudRxVal.stringValue = @"-- ms";
        [_hudBox addSubview:_hudRxVal];

        // Row 5: Codec & Resolution Footer
        _hudSpecLbl = fd_make_hud_label(NSMakeRect(11, 114, 226, 15), fFoot, cSub, NSTextAlignmentLeft);
        _hudSpecLbl.stringValue = @"HEVC 10-bit 4:4:4";
        [_hudBox addSubview:_hudSpecLbl];
        [self addSubview:_hudBox];

        __weak FastDeskMetalView *weakSelf = self;
        _hudTimer = [NSTimer scheduledTimerWithTimeInterval:0.25 repeats:YES block:^(NSTimer *t) {
            (void)t;
            FastDeskMetalView *s = weakSelf;
            if (!s) return;
            FastDeskWindowController *ctrl = s->_controller;
            bool isMini = (ctrl && ctrl->_miniMode) || (s.bounds.size.width < 580.0);
            bool visible = atomic_load(&s->_showHud) && !isMini;
            s->_hudBox.hidden = !visible;
            if (!visible) return;

            uint64_t secs = (uint64_t)(fd_ticks_to_ms(mach_absolute_time() - s->_startTick) / 1000.0);
            uint64_t hh = secs / 3600, mm = (secs % 3600) / 60, ss = secs % 60;
            s->_hudClockLbl.stringValue = [NSString stringWithFormat:@"%02llu:%02llu:%02llu", hh, mm, ss];

            bool mlConn = false;
            double mlFps = 0, mlFrm = 0, mlMbps = 0, hostMs = 0, rxMs = 0, lossPct = 0;
            uint32_t vw = 0, vh = 0, mlRtt = 0, mlRttVar = 0;
            char statusBuf[128] = {0}, codecBuf[64] = {0};
            fd_ml_get_stream_state(&mlConn, &mlFps, &mlFrm, &mlMbps, &vw, &vh,
                                   &mlRtt, &mlRttVar, &hostMs, &rxMs, &lossPct,
                                   statusBuf, sizeof(statusBuf), codecBuf, sizeof(codecBuf));

            char routeBuf[96] = {0};
            uint32_t capKbps = 0, fallbackRtt = 0;
            bool isRelay = false;
            if (ctrl) {
                os_unfair_lock_lock(&ctrl->_statsLock);
                snprintf(routeBuf, sizeof(routeBuf), "%s", ctrl->_hudRouteLabel);
                capKbps = ctrl->_hudTargetBitrateKbps;
                fallbackRtt = ctrl->_hudFallbackRttMs;
                isRelay = ctrl->_hudIsRelay;
                os_unfair_lock_unlock(&ctrl->_statsLock);
            }
            NSString *routeStr = (routeBuf[0] ? [NSString stringWithUTF8String:routeBuf] : nil) ?: @"UDP 直连";
            NSString *codecStr = (codecBuf[0] ? [NSString stringWithUTF8String:codecBuf] : nil) ?: @"HEVC";
            NSString *statusStr = (statusBuf[0] ? [NSString stringWithUTF8String:statusBuf] : nil) ?: @"连接中...";

            NSColor *colGreen = [NSColor colorWithRed:0.204 green:0.827 blue:0.600 alpha:1.0];
            NSColor *colAmber = [NSColor colorWithRed:0.961 green:0.620 blue:0.043 alpha:1.0];
            NSColor *colRed   = [NSColor colorWithRed:0.973 green:0.443 blue:0.443 alpha:1.0];
            NSColor *colWhite = [NSColor colorWithWhite:0.97 alpha:0.96];

            if (mlConn && vw > 0) {
                uint32_t dispRtt = (mlRtt > 0) ? mlRtt : fallbackRtt;
                s->_hudProtoLbl.stringValue = routeStr;

                if (dispRtt > 0 && mlRttVar > 0) {
                    s->_hudRttVal.stringValue = [NSString stringWithFormat:@"%u ms ±%u", dispRtt, mlRttVar];
                } else if (dispRtt > 0) {
                    s->_hudRttVal.stringValue = [NSString stringWithFormat:@"%u ms", dispRtt];
                } else {
                    s->_hudRttVal.stringValue = @"-- ms";
                }
                s->_hudRttVal.textColor = (dispRtt >= 60) ? colRed : ((dispRtt >= 25 || isRelay) ? colAmber : colWhite);

                s->_hudLossVal.stringValue = [NSString stringWithFormat:@"%.1f%%", lossPct];
                s->_hudLossVal.textColor = (lossPct >= 2.0) ? colRed : ((lossPct >= 0.5) ? colAmber : colGreen);

                s->_hudDot.layer.backgroundColor = (lossPct >= 2.0 || dispRtt >= 80)
                    ? colRed.CGColor
                    : ((isRelay || dispRtt >= 25 || lossPct >= 0.5) ? colAmber.CGColor : colGreen.CGColor);

                s->_hudFpsVal.stringValue = [NSString stringWithFormat:@"%.0f fps", mlFps];
                s->_hudFrmVal.stringValue = [NSString stringWithFormat:@"%.1f ms", mlFrm];
                s->_hudBwVal.stringValue = (capKbps > 0)
                    ? [NSString stringWithFormat:@"%.1f / %.0f Mbps", mlMbps, (double)capKbps / 1000.0]
                    : [NSString stringWithFormat:@"%.1f Mbps", mlMbps];
                s->_hudEncVal.stringValue = (hostMs > 0.01)
                    ? [NSString stringWithFormat:@"%.1f ms", hostMs]
                    : @"-- ms";
                s->_hudRxVal.stringValue = (rxMs > 0.01)
                    ? [NSString stringWithFormat:@"%.1f ms", rxMs]
                    : @"<0.1 ms";
                s->_hudSpecLbl.stringValue = [NSString stringWithFormat:@"%@ · %u×%u", codecStr, vw, vh];
            } else {
                double fps = atomic_load(&s->_measuredFps);
                double frm = atomic_load(&s->_frameTimeMs);
                uint32_t dw = atomic_load(&s->_drawableW);
                uint32_t dh = atomic_load(&s->_drawableH);
                s->_hudProtoLbl.stringValue = statusStr;
                s->_hudDot.layer.backgroundColor = colAmber.CGColor;
                s->_hudRttVal.stringValue = fallbackRtt > 0
                    ? [NSString stringWithFormat:@"%u ms", fallbackRtt]
                    : @"-- ms";
                s->_hudRttVal.textColor = colWhite;
                s->_hudLossVal.stringValue = @"--";
                s->_hudLossVal.textColor = colWhite;
                s->_hudFpsVal.stringValue = [NSString stringWithFormat:@"%.0f fps", fps > 0 ? fps : 120.0];
                s->_hudFrmVal.stringValue = [NSString stringWithFormat:@"%.1f ms", frm > 0 ? frm : 8.3];
                s->_hudBwVal.stringValue = @"-- Mbps";
                s->_hudEncVal.stringValue = @"-- ms";
                s->_hudRxVal.stringValue = @"-- ms";
                s->_hudSpecLbl.stringValue = [NSString stringWithFormat:@"%@ · %u×%u", routeStr, dw, dh];
            }
        }];

        [self updateDrawableSize];
        atomic_store(&_dlAlive, true);
        CVDisplayLinkCreateWithActiveCGDisplays(&_displayLink);
        CVDisplayLinkSetOutputCallback(_displayLink, fd_display_link_cb, (__bridge void *)self);
        CVDisplayLinkStart(_displayLink);
    }
    return self;
}

- (void)viewWillMoveToWindow:(NSWindow *)newWindow {
    [super viewWillMoveToWindow:newWindow];
    if (!newWindow) {
        [self stopDisplayLink];
    }
}

- (void)releaseHeldModifiers {
    if (_lastModFlags & NSEventModifierFlagShift)   fd_ml_send_key(0xA0, false, 0);
    if (_lastModFlags & NSEventModifierFlagControl) fd_ml_send_key(0xA2, false, 0);
    if (_lastModFlags & NSEventModifierFlagOption)  fd_ml_send_key(0xA4, false, 0);
    if (_lastModFlags & NSEventModifierFlagCommand) fd_ml_send_key(0x5B, false, 0);
    _lastModFlags = 0;
}

- (void)updateDrawableSize {
    CAMetalLayer *ml = (CAMetalLayer *)self.layer;
    CGFloat scale = self.window.backingScaleFactor ?: [NSScreen mainScreen].backingScaleFactor ?: 2.0;
    ml.contentsScale = scale;
    CGSize sz = CGSizeMake(MAX(1.0, self.bounds.size.width * scale),
                           MAX(1.0, self.bounds.size.height * scale));
    ml.drawableSize = sz;
    atomic_store(&_drawableW, (uint32_t)sz.width);
    atomic_store(&_drawableH, (uint32_t)sz.height);
    if (_videoView && _videoLayer) {
        [self applyVideoScaleLayout];
    }
}

- (void)setFrameSize:(NSSize)newSize {
    [super setFrameSize:newSize];
    [self updateDrawableSize];
}

- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    [self updateDrawableSize];
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (_trackingArea) [self removeTrackingArea:_trackingArea];
    NSTrackingAreaOptions opts = NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved |
                                 NSTrackingActiveAlways | NSTrackingInVisibleRect;
    _trackingArea = [[NSTrackingArea alloc] initWithRect:self.bounds options:opts owner:self userInfo:nil];
    [self addTrackingArea:_trackingArea];
}

// Compute exact video rect inside view bounds for Fit (0), Actual 1:1 (1), and Fill (2)
- (NSRect)videoContentRect {
    NSRect b = self.bounds;
    uint32_t vw = atomic_load(&_videoW);
    uint32_t vh = atomic_load(&_videoH);
    if (vw == 0 || vh == 0 || b.size.width <= 0 || b.size.height <= 0) return b;
    int mode = atomic_load(&_scaleMode);
    if (mode == 1) {
        CGFloat scale = self.window.backingScaleFactor ?: [NSScreen mainScreen].backingScaleFactor ?: 2.0;
        CGFloat lw = (CGFloat)vw / scale;
        CGFloat lh = (CGFloat)vh / scale;
        return NSMakeRect((b.size.width - lw) * 0.5, (b.size.height - lh) * 0.5, lw, lh);
    }
    double viewAspect = b.size.width / b.size.height;
    double vidAspect = (double)vw / (double)vh;
    if (mode == 2) {
        if (viewAspect > vidAspect) {
            CGFloat h = b.size.width / vidAspect;
            return NSMakeRect(0, (b.size.height - h) * 0.5, b.size.width, h);
        } else {
            CGFloat w = b.size.height * vidAspect;
            return NSMakeRect((b.size.width - w) * 0.5, 0, w, b.size.height);
        }
    }
    if (viewAspect > vidAspect) {
        CGFloat w = b.size.height * vidAspect;
        return NSMakeRect((b.size.width - w) * 0.5, 0, w, b.size.height);
    } else {
        CGFloat h = b.size.width / vidAspect;
        return NSMakeRect(0, (b.size.height - h) * 0.5, b.size.width, h);
    }
}

- (void)sendAbsolutePointer:(NSEvent *)event inside:(BOOL)inside {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    if (_controller) {
        CGFloat distFromTop = MAX(0.0, self.bounds.size.height - p.y);
        [_controller onPointerDistFromTop:distFromTop];
    }
    NSRect vr = [self videoContentRect];
    CGFloat w = MAX(1.0, vr.size.width);
    CGFloat h = MAX(1.0, vr.size.height);
    double nx = fmin(fmax((p.x - vr.origin.x) / w, 0.0), 1.0);
    double ny = fmin(fmax(1.0 - ((p.y - vr.origin.y) / h), 0.0), 1.0);
    atomic_store(&_mouseX, nx);
    atomic_store(&_mouseY, ny);
    atomic_store(&_mouseInside, inside);

    if (inside && !atomic_load(&_readOnly)) {
        uint32_t vw = atomic_load(&_videoW);
        uint32_t vh = atomic_load(&_videoH);
        short refW = (short)(vw > 0 ? vw : 1920);
        short refH = (short)(vh > 0 ? vh : 1080);
        short sx = (short)llround(nx * (double)refW);
        short sy = (short)llround(ny * (double)refH);
        fd_ml_send_mouse_pos(sx, sy, refW, refH);
    }
}

- (void)mouseEntered:(NSEvent *)event     { [self sendAbsolutePointer:event inside:YES]; }
- (void)mouseMoved:(NSEvent *)event       { [self sendAbsolutePointer:event inside:YES]; }
- (void)mouseDragged:(NSEvent *)event     { [self sendAbsolutePointer:event inside:YES]; }
- (void)rightMouseDragged:(NSEvent *)event{ [self sendAbsolutePointer:event inside:YES]; }
- (void)otherMouseDragged:(NSEvent *)event{ [self sendAbsolutePointer:event inside:YES]; }
- (void)mouseExited:(NSEvent *)event      { (void)event; atomic_store(&_mouseInside, false); }

- (void)mouseDown:(NSEvent *)event {
    [self.window makeKeyAndOrderFront:nil];
    [self.window makeFirstResponder:self];
    [self sendAbsolutePointer:event inside:YES];
    if (!atomic_load(&_readOnly)) fd_ml_send_mouse_btn(true, 1);
}
- (void)mouseUp:(NSEvent *)event {
    [self sendAbsolutePointer:event inside:YES];
    if (!atomic_load(&_readOnly)) fd_ml_send_mouse_btn(false, 1);
}
- (void)rightMouseDown:(NSEvent *)event {
    [self.window makeFirstResponder:self];
    [self sendAbsolutePointer:event inside:YES];
    if (!atomic_load(&_readOnly)) fd_ml_send_mouse_btn(true, 3);
}
- (void)rightMouseUp:(NSEvent *)event {
    [self sendAbsolutePointer:event inside:YES];
    if (!atomic_load(&_readOnly)) fd_ml_send_mouse_btn(false, 3);
}
- (void)otherMouseDown:(NSEvent *)event {
    [self sendAbsolutePointer:event inside:YES];
    if (!atomic_load(&_readOnly)) {
        int btn = (event.buttonNumber == 2) ? 2 : (event.buttonNumber == 3 ? 4 : 5);
        fd_ml_send_mouse_btn(true, btn);
    }
}
- (void)otherMouseUp:(NSEvent *)event {
    [self sendAbsolutePointer:event inside:YES];
    if (!atomic_load(&_readOnly)) {
        int btn = (event.buttonNumber == 2) ? 2 : (event.buttonNumber == 3 ? 4 : 5);
        fd_ml_send_mouse_btn(false, btn);
    }
}

- (void)scrollWheel:(NSEvent *)event {
    if (atomic_load(&_readOnly)) return;
    double mult = event.hasPreciseScrollingDeltas ? 3.5 : 40.0;
    short dy = (short)fmax(-1200.0, fmin(1200.0, event.scrollingDeltaY * mult));
    short dx = (short)fmax(-1200.0, fmin(1200.0, -event.scrollingDeltaX * mult));
    fd_ml_send_scroll(dy, dx);
}

- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if (self.window.isKeyWindow && event.type == NSEventTypeKeyDown) {
        NSEventModifierFlags f = event.modifierFlags;
        bool ctrl = (f & NSEventModifierFlagControl) != 0;
        bool cmd  = (f & NSEventModifierFlagCommand) != 0;
        bool opt  = (f & NSEventModifierFlagOption) != 0;
        bool shift = (f & NSEventModifierFlagShift) != 0;
        if (event.keyCode == 3 && ctrl && cmd && !opt && !shift) { // Ctrl+Cmd+F
            if (_controller) {
                [_controller toggleCustomFullScreen:nil];
            }
            return YES;
        }
        return [self handleKeyEvent:event isDown:YES];
    }
    return [super performKeyEquivalent:event];
}

- (void)keyDown:(NSEvent *)event { [self handleKeyEvent:event isDown:YES]; }
- (void)keyUp:(NSEvent *)event   { [self handleKeyEvent:event isDown:NO]; }

- (void)flagsChanged:(NSEvent *)event {
    if (atomic_load(&_readOnly)) return;
    NSEventModifierFlags cur = event.modifierFlags;
    NSEventModifierFlags diff = cur ^ _lastModFlags;
    _lastModFlags = cur;

    if (diff & NSEventModifierFlagShift) {
        fd_ml_send_key(0xA0, (cur & NSEventModifierFlagShift) != 0, 0);
    }
    if (diff & NSEventModifierFlagControl) {
        fd_ml_send_key(0xA2, (cur & NSEventModifierFlagControl) != 0, 0);
    }
    if (diff & NSEventModifierFlagOption) {
        fd_ml_send_key(0xA4, (cur & NSEventModifierFlagOption) != 0, 0);
    }
}

- (BOOL)handleKeyEvent:(NSEvent *)event isDown:(BOOL)isDown {
    if (atomic_load(&_readOnly)) {
        if (event.keyCode == 53 && isDown && _controller && _controller->_isFullScreen) {
            return NO;
        }
        return YES;
    }
    if (!_keyCb) return NO;
    NSEventModifierFlags f = event.modifierFlags;
    bool shift = (f & NSEventModifierFlagShift) != 0;
    bool ctrl  = (f & NSEventModifierFlagControl) != 0;
    bool opt   = (f & NSEventModifierFlagOption) != 0;
    bool cmd   = (f & NSEventModifierFlagCommand) != 0;

    uint16_t vk = mac_keycode_to_vk(event.keyCode);
    NSString *chars = event.charactersIgnoringModifiers;
    if (event.keyCode == 48) chars = @"TAB";
    else if (event.keyCode == 53) chars = @"ESC";
    else if (event.keyCode == 36) chars = @"ENTER";
    else if (event.keyCode == 49) chars = @"SPACE";
    else if (event.keyCode == 51) chars = @"BACKSPACE";
    if (!chars || chars.length == 0) chars = @"KEY";

    FastDeskMappedKey mapped = _keyCb(_cbCtx, chars.UTF8String, vk, isDown, shift, ctrl, opt, cmd);
    if (!mapped.forward) {
        // Return NO on Cmd+Tab so macOS handles it natively, YES on guarded Cmd+Q/H to swallow accidental quit
        return (event.keyCode == 48) ? NO : YES;
    }
    if (mapped.vk_code != 0) {
        bool synthCtrl = isDown && ((mapped.modifiers & 0x02) != 0) && !ctrl;
        bool synthMeta = isDown && ((mapped.modifiers & 0x08) != 0) && cmd;
        if (synthCtrl) {
            fd_ml_send_key(0xA2, true, 0x02);
        } else if (synthMeta) {
            fd_ml_send_key(0x5B, true, 0x08);
        }
        fd_ml_send_key((short)mapped.vk_code, isDown, (char)mapped.modifiers);
        // AppKit does not deliver keyUp: while Cmd is held, so complete keyUp + synthesized modifier release cleanly
        if (isDown && cmd) {
            fd_ml_send_key((short)mapped.vk_code, false, (char)mapped.modifiers);
            if (synthCtrl) {
                fd_ml_send_key(0xA2, false, 0);
            } else if (synthMeta) {
                fd_ml_send_key(0x5B, false, 0);
            }
        }
    }
    return YES;
}

- (void)renderFrame {
    if (!_pipeline || !_queue || !atomic_load(&_dlAlive)) return;
    CAMetalLayer *ml = _metalLayer;
    if (!ml) return;
    id<CAMetalDrawable> drawable = [ml nextDrawable];
    if (!drawable) return;

    uint64_t now = mach_absolute_time();
    double dtMs = fd_ticks_to_ms(now - _lastFrameTick);
    _lastFrameTick = now;
    if (dtMs > 0.1 && dtMs < 200.0) {
        double prev = atomic_load(&_frameTimeMs);
        atomic_store(&_frameTimeMs, prev > 0.0 ? (prev * 0.85 + dtMs * 0.15) : dtMs);
    }
    _fpsWindowFrames++;
    double winMs = fd_ticks_to_ms(now - _fpsWindowTick);
    if (winMs >= 250.0) {
        atomic_store(&_measuredFps, _fpsWindowFrames * 1000.0 / winMs);
        _fpsWindowFrames = 0;
        _fpsWindowTick = now;
    }

    MetalUniforms u;
    u.time = (float)(fd_ticks_to_ms(now - _startTick) / 1000.0);
    u.mouseX = (float)atomic_load(&_mouseX);
    u.mouseY = (float)atomic_load(&_mouseY);
    u.mouseInside = atomic_load(&_mouseInside) ? 1.0f : 0.0f;
    u.width = (float)atomic_load(&_drawableW);
    u.height = (float)atomic_load(&_drawableH);
    u.privacy = atomic_load(&_privacy) ? 1.0f : 0.0f;
    u.chroma444 = atomic_load(&_chroma444) ? 1.0f : 0.0f;

    MTLRenderPassDescriptor *rpd = [MTLRenderPassDescriptor renderPassDescriptor];
    rpd.colorAttachments[0].texture = drawable.texture;
    rpd.colorAttachments[0].loadAction = MTLLoadActionDontCare;
    rpd.colorAttachments[0].storeAction = MTLStoreActionStore;

    id<MTLCommandBuffer> cb = [_queue commandBuffer];
    id<MTLRenderCommandEncoder> enc = [cb renderCommandEncoderWithDescriptor:rpd];
    [enc setRenderPipelineState:_pipeline];
    [enc setFragmentBytes:&u length:sizeof(u) atIndex:0];
    [enc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    [enc endEncoding];
    [cb presentDrawable:drawable];
    [cb commit];
}

- (void)stopDisplayLink {
    atomic_store(&_dlAlive, false);
    if (_hudTimer) { [_hudTimer invalidate]; _hudTimer = nil; }
    if (_displayLink) {
        CVDisplayLinkStop(_displayLink);
        CVDisplayLinkRelease(_displayLink);
        _displayLink = NULL;
    }
}

- (void)dealloc { [self stopDisplayLink]; }
@end

static BOOL fd_is_dark_resolved(NSWindow *win, int mode) {
    if (mode == 2) return YES;
    if (mode == 1) return NO;
    NSAppearance *eff = win ? win.effectiveAppearance : [NSApp effectiveAppearance];
    NSAppearanceName best = [eff bestMatchFromAppearancesWithNames:@[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]];
    return [best isEqualToString:NSAppearanceNameDarkAqua];
}

static void fd_apply_window_appearance(NSWindow *win, int mode, BOOL isStreamWindow) {
    if (!win) return;
    if (mode == 1) {
        win.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
    } else if (mode == 2) {
        win.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    } else {
        win.appearance = nil;
    }
    BOOL isDark = fd_is_dark_resolved(win, mode);
    NSColor *bg = isStreamWindow
        ? (isDark
            ? [NSColor colorWithRed:0.102 green:0.110 blue:0.125 alpha:1.0]
            : [NSColor colorWithRed:0.906 green:0.914 blue:0.929 alpha:1.0])
        : (isDark
            ? [NSColor colorWithRed:0.110 green:0.114 blue:0.129 alpha:1.0]
            : [NSColor whiteColor]);
    win.backgroundColor = bg;
    if (isStreamWindow && win.contentView.layer) {
        win.contentView.layer.backgroundColor = bg.CGColor;
    }
}

@implementation FastDeskWindowController

- (void)cancelFsHideTimer {
    if (_fsHideTimer) {
        [_fsHideTimer invalidate];
        _fsHideTimer = nil;
    }
}

- (void)scheduleFsHideTimer {
    [self cancelFsHideTimer];
    if (!_isFullScreen || _fsPinTopBar || _menuExpanded || _topbarHovered) return;
    __weak FastDeskWindowController *weakSelf = self;
    _fsHideTimer = [NSTimer scheduledTimerWithTimeInterval:0.35 repeats:NO block:^(NSTimer *t) {
        (void)t;
        FastDeskWindowController *s = weakSelf;
        if (!s) return;
        if (s->_isFullScreen && !s->_fsPinTopBar && !s->_menuExpanded && !s->_topbarHovered) {
            s->_fsTopBarVisible = NO;
            [s layoutViews];
        }
    }];
}

- (void)onPointerDistFromTop:(CGFloat)dist {
    if (!_isFullScreen || _fsPinTopBar) return;
    if (dist <= 8.0) {
        [self cancelFsHideTimer];
        if (!_fsTopBarVisible) {
            _fsTopBarVisible = YES;
            [self layoutViews];
        }
    } else if (dist > kTopBarHeight + 16.0 && _fsTopBarVisible && !_menuExpanded && !_topbarHovered) {
        if (!_fsHideTimer) {
            [self scheduleFsHideTimer];
        }
    }
}

- (void)setTopbarHovered:(BOOL)hovered {
    _topbarHovered = hovered;
    if (hovered) {
        [self cancelFsHideTimer];
        if (_isFullScreen && !_fsTopBarVisible) {
            _fsTopBarVisible = YES;
            [self layoutViews];
        }
    } else {
        [self scheduleFsHideTimer];
    }
}

- (void)toggleCustomFullScreen:(id)sender {
    (void)sender;
    if (!_streamWindow || _morphingFrame || _closingAnimated || atomic_load(&_closeRequested)) return;
    [self cancelFsHideTimer];
    NSWindow *win = _streamWindow;

    if (!_isFullScreen) {
        _savedWindowedFrame = win.frame;
        NSScreen *scr = win.screen ?: [NSScreen mainScreen];
        NSRect fsRect = scr ? scr.frame : win.frame;
        _isFullScreen = YES;
        _morphingFrame = YES;
        _fsTopBarVisible = NO;
        _topbarHovered = NO;
        _menuExpanded = NO;
        _overlayHeight = kTopBarHeight;

        if (_orbWindow) {
            _orbWindow.alphaValue = 0.0;
            _orbWindow.ignoresMouseEvents = YES;
        }

        win.styleMask = NSWindowStyleMaskBorderless;
        win.backgroundColor = [NSColor blackColor];
        if (win.contentView.layer) {
            win.contentView.layer.backgroundColor = [NSColor blackColor].CGColor;
        }
        [win setFrame:_savedWindowedFrame display:YES animate:NO];
        [NSApp setPresentationOptions:NSApplicationPresentationAutoHideDock | NSApplicationPresentationAutoHideMenuBar];
        [win makeKeyAndOrderFront:nil];

        __weak FastDeskWindowController *weakSelf = self;
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = 0.16;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            [win.animator setFrame:fsRect display:YES];
        } completionHandler:^{
            FastDeskWindowController *s = weakSelf;
            if (!s || !s->_streamWindow || s->_closingAnimated) return;
            s->_morphingFrame = NO;
            [s->_streamWindow setFrame:fsRect display:YES animate:NO];
            [s layoutViews];
            if (s->_metalView) [s->_streamWindow makeFirstResponder:s->_metalView];
        }];
    } else {
        _isFullScreen = NO;
        _morphingFrame = YES;
        _fsTopBarVisible = NO;
        _topbarHovered = NO;
        _menuExpanded = NO;
        _overlayHeight = kTopBarHeight;

        if (_orbWindow) {
            _orbWindow.alphaValue = 0.0;
            _orbWindow.ignoresMouseEvents = YES;
        }
        [NSApp setPresentationOptions:NSApplicationPresentationDefault];

        NSRect targetRect = (_savedWindowedFrame.size.width > 100.0)
            ? _savedWindowedFrame
            : NSMakeRect(120, 100, 1280, 820);

        __weak FastDeskWindowController *weakSelf = self;
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = 0.15;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            [win.animator setFrame:targetRect display:YES];
        } completionHandler:^{
            FastDeskWindowController *s = weakSelf;
            if (!s || !s->_streamWindow || s->_closingAnimated) return;
            NSWindow *w = s->_streamWindow;
            w.styleMask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                          NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable |
                          NSWindowStyleMaskFullSizeContentView;
            w.titleVisibility = NSWindowTitleHidden;
            w.titlebarAppearsTransparent = YES;
            w.acceptsMouseMovedEvents = YES;
            NSButton *zoomBtn = [w standardWindowButton:NSWindowZoomButton];
            if (zoomBtn) {
                zoomBtn.target = s;
                zoomBtn.action = @selector(toggleCustomFullScreen:);
            }
            w.level = (s->_alwaysOnTop || s->_miniMode)
                ? NSFloatingWindowLevel
                : NSNormalWindowLevel;
            fd_apply_window_appearance(w, s->_themeMode, YES);
            if (s->_pendingMiniAfterFsExit && s->_miniMode) {
                s->_pendingMiniAfterFsExit = NO;
                s->_savedNormalFrame = targetRect;
                NSRect miniRect = NSMakeRect(targetRect.origin.x, NSMaxY(targetRect) - 340.0, 520.0, 340.0);
                [w setFrame:miniRect display:YES animate:NO];
            } else {
                s->_pendingMiniAfterFsExit = NO;
                [w setFrame:targetRect display:YES animate:NO];
            }
            s->_morphingFrame = NO;
            [w makeKeyAndOrderFront:nil];
            if (s->_metalView) [w makeFirstResponder:s->_metalView];
            [s layoutViews];
        }];
    }
}

- (void)layoutViews {
    if (!_streamWindow) return;
    NSRect contentBounds = _streamWindow.contentView.bounds;
    CGFloat notchTop = 0.0;
    if (_isFullScreen) {
        NSScreen *scr = _streamWindow.screen ?: [NSScreen mainScreen];
        if (scr) {
            if (@available(macOS 12.0, *)) {
                notchTop = scr.safeAreaInsets.top;
            }
        }
    }
    CGFloat metalH = _isFullScreen
        ? MAX(100.0, contentBounds.size.height - notchTop)
        : MAX(100.0, contentBounds.size.height - kTopBarHeight);
    if (_metalView) {
        _metalView.frame = NSMakeRect(0, 0, contentBounds.size.width, metalH);
    }
    NSWindow *orb = _orbWindow;
    if (!orb) return;

    NSRect screenFrame = _streamWindow.frame;
    if (_isFullScreen) {
        CGFloat fsTop = screenFrame.origin.y + screenFrame.size.height - notchTop;
        if (_menuExpanded) {
            CGFloat availH = MAX(120.0, screenFrame.size.height - notchTop);
            CGFloat h = MIN(MAX(kTopBarHeight, _overlayHeight), availH);
            // Compact banner mode (e.g. better-route offer <= 140px): keep orb centered like the capsule
            // wide enough for the 748px capsule + frosted shadow without spanning full screen width.
            CGFloat w = (h <= 140.0) ? MIN(760.0, screenFrame.size.width - 24.0) : screenFrame.size.width;
            CGFloat x = screenFrame.origin.x + (screenFrame.size.width - w) * 0.5;
            [orb setFrame:NSMakeRect(round(x),
                                     round(fsTop - h),
                                     round(w),
                                     round(h))
                  display:YES animate:NO];
        } else {
            CGFloat capW = MIN(760.0, screenFrame.size.width - 24.0);
            CGFloat h = 54.0;
            CGFloat x = screenFrame.origin.x + (screenFrame.size.width - capW) * 0.5;
            CGFloat y = fsTop - h;
            [orb setFrame:NSMakeRect(round(x), round(y), round(capW), round(h)) display:YES animate:NO];
        }
    } else {
        NSScreen *scr = _streamWindow.screen ?: [NSScreen mainScreen];
        CGFloat maxScrH = scr ? MAX(480.0, scr.visibleFrame.size.height - 24.0) : 720.0;
        CGFloat h = _menuExpanded ? MIN(MAX(kTopBarHeight, _overlayHeight), maxScrH) : kTopBarHeight;
        CGFloat x = screenFrame.origin.x + 74.0;
        CGFloat w = MAX(320.0, screenFrame.size.width - 74.0);
        CGFloat y = screenFrame.origin.y + screenFrame.size.height - h;
        [orb setFrame:NSMakeRect(round(x), round(y), round(w), round(h)) display:YES animate:NO];
    }

    BOOL showBar = !_morphingFrame && (!_isFullScreen || _fsPinTopBar || _menuExpanded || _fsTopBarVisible || _topbarHovered);
    orb.ignoresMouseEvents = !showBar;
    CGFloat targetAlpha = showBar ? 1.0 : 0.0;
    if (fabs(orb.alphaValue - targetAlpha) > 0.01) {
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = showBar ? 0.12 : 0.15;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            orb.animator.alphaValue = targetAlpha;
        }];
    }
}

- (void)windowDidResize:(NSNotification *)n { (void)n; [self layoutViews]; }
- (void)windowDidEndLiveResize:(NSNotification *)n { (void)n; [self layoutViews]; }

- (void)windowDidBecomeKey:(NSNotification *)n {
    (void)n;
    if (_isFullScreen) {
        [NSApp setPresentationOptions:NSApplicationPresentationAutoHideDock | NSApplicationPresentationAutoHideMenuBar];
    }
}

- (void)windowDidResignKey:(NSNotification *)n {
    (void)n;
    if (_metalView) {
        [_metalView releaseHeldModifiers];
    }
    if (_isFullScreen) {
        BOOL orbKey = (_orbWindow && _orbWindow.isKeyWindow);
        if (!orbKey) {
            [NSApp setPresentationOptions:NSApplicationPresentationDefault];
        }
    }
}

- (BOOL)windowShouldClose:(NSWindow *)sender {
    (void)sender;
    if (_closingAnimated) return YES;
    [self beginAnimatedCloseWithRelease:NULL ctx:NULL];
    return NO;
}

- (void)beginAnimatedCloseWithRelease:(void (*)(void *))releaseCb ctx:(void *)releaseCtx {
    if (_closingAnimated) {
        if (releaseCb) releaseCb(releaseCtx);
        return;
    }
    _closingAnimated = YES;
    atomic_store(&_active, false);

    if (_isFullScreen) {
        [NSApp setPresentationOptions:NSApplicationPresentationDefault];
    }
    [self cancelFsHideTimer];
    if (_metalView) {
        _metalView->_keyCb = NULL;
        [_metalView stopDisplayLink];
    }
    fd_ml_stop_async();

    // Immediately detach shared orb window at 0ms so rapid reconnects never conflict
    NSWindow *orb = _orbWindow;
    _orbWindow = nil;
    if (orb && _streamWindow) {
        orb.alphaValue = 1.0;
        orb.ignoresMouseEvents = NO;
        [_streamWindow removeChildWindow:orb];
        [orb orderOut:nil];
    }

    FastDeskClosedCallback closedCb = _closedCb;
    _closedCb = NULL;
    if (closedCb) {
        closedCb(_cbCtx);
    }

    NSWindow *win = _streamWindow;
    if (!win) {
        os_unfair_lock_lock(&_statsLock);
        _metalView = nil;
        os_unfair_lock_unlock(&_statsLock);
        if (releaseCb) releaseCb(releaseCtx);
        return;
    }

    win.ignoresMouseEvents = YES;
    NSRect cur = win.frame;
    CGFloat dx = round(cur.size.width * 0.012);
    CGFloat dy = round(cur.size.height * 0.012);
    NSRect endRect = NSInsetRect(cur, dx, dy);

    [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
        ctx.duration = 0.12;
        ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.32 :0.0 :0.67 :0.0];
        win.animator.alphaValue = 0.0;
        [win.animator setFrame:endRect display:YES];
    } completionHandler:^{
        win.delegate = nil;
        [win orderOut:nil];
        [win close];
        os_unfair_lock_lock(&self->_statsLock);
        self->_streamWindow = nil;
        self->_metalView = nil;
        os_unfair_lock_unlock(&self->_statsLock);
        if (releaseCb) releaseCb(releaseCtx);
    }];
}

- (void)windowWillClose:(NSNotification *)n {
    (void)n;
    if (_closingAnimated) return;
    _closingAnimated = YES;
    atomic_store(&_active, false);
    if (_isFullScreen) {
        [NSApp setPresentationOptions:NSApplicationPresentationDefault];
    }
    [self cancelFsHideTimer];
    if (_metalView) {
        _metalView->_keyCb = NULL;
        [_metalView stopDisplayLink];
    }
    fd_ml_stop_async();
    NSWindow *orb = _orbWindow;
    _orbWindow = nil;
    if (orb) {
        orb.alphaValue = 1.0;
        orb.ignoresMouseEvents = NO;
        [_streamWindow removeChildWindow:orb];
        [orb orderOut:nil];
    }
    FastDeskClosedCallback closedCb = _closedCb;
    _closedCb = NULL;
    if (closedCb) closedCb(_cbCtx);
    os_unfair_lock_lock(&_statsLock);
    _streamWindow = nil;
    _metalView = nil;
    os_unfair_lock_unlock(&_statsLock);
}
@end

void *fastdesk_mac_open_stream(const char *title,
                               double width,
                               double height,
                               void *orb_ns_window,
                               const FastDeskMoonlightParams *ml_params,
                               FastDeskKeyCallback key_cb,
                               FastDeskClosedCallback closed_cb,
                               void *cb_ctx) {
    FastDeskWindowController *ctrl = [[FastDeskWindowController alloc] init];
    ctrl->_statsLock = OS_UNFAIR_LOCK_INIT;
    ctrl->_overlayHeight = kTopBarHeight;
    ctrl->_menuExpanded = NO;
    ctrl->_closedCb = closed_cb;
    ctrl->_cbCtx = cb_ctx;
    atomic_store(&ctrl->_active, true);
    atomic_store(&ctrl->_closeRequested, false);

    NSString *nsTitle = (title ? [NSString stringWithUTF8String:title] : nil) ?: @"FastDesk";
    NSWindow *orbWin = (__bridge NSWindow *)orb_ns_window;

    BOOL hasML = (ml_params != NULL);
    FastDeskMoonlightParams mlCopy = {0};
    NSString *sAddr = nil, *sAppVer = nil, *sGfeVer = nil, *sRtsp = nil;
    if (hasML) {
        mlCopy = *ml_params;
        sAddr = [NSString stringWithUTF8String:ml_params->address ?: ""] ?: @"";
        sAppVer = [NSString stringWithUTF8String:ml_params->app_version ?: ""] ?: @"";
        sGfeVer = [NSString stringWithUTF8String:ml_params->gfe_version ?: ""] ?: @"";
        sRtsp = [NSString stringWithUTF8String:ml_params->rtsp_session_url ?: ""] ?: @"";
    }

    fd_run_on_main(^{
        if (atomic_load(&ctrl->_closeRequested) || ctrl->_closingAnimated) {
            return;
        }
        NSRect rect = NSMakeRect(0, 0, MAX(860.0, width), MAX(540.0, height));
        NSWindowStyleMask mask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                 NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable |
                                 NSWindowStyleMaskFullSizeContentView;
        FastDeskStreamWindow *win = [[FastDeskStreamWindow alloc] initWithContentRect:rect
                                                                        styleMask:mask
                                                                          backing:NSBackingStoreBuffered
                                                                            defer:NO];
        win.title = nsTitle;
        win.minSize = NSMakeSize(520.0, 340.0);
        win.titleVisibility = NSWindowTitleHidden;
        win.titlebarAppearsTransparent = YES;
        win.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
        win.backgroundColor = [NSColor colorWithRed:0.906 green:0.914 blue:0.929 alpha:1.0];
        win.releasedWhenClosed = NO;
        win.acceptsMouseMovedEvents = YES;
        win.collectionBehavior = NSWindowCollectionBehaviorFullScreenNone;
        win.delegate = ctrl;
        [win center];

        NSButton *zoomBtn = [win standardWindowButton:NSWindowZoomButton];
        if (zoomBtn) {
            zoomBtn.target = ctrl;
            zoomBtn.action = @selector(toggleCustomFullScreen:);
        }

        NSView *root = [[NSView alloc] initWithFrame:win.contentView.bounds];
        root.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        root.wantsLayer = YES;
        root.layer.backgroundColor = [NSColor colorWithRed:0.906 green:0.914 blue:0.929 alpha:1.0].CGColor;

        NSRect metalRect = NSMakeRect(0, 0, root.bounds.size.width, MAX(100.0, root.bounds.size.height - kTopBarHeight));
        FastDeskMetalView *mv = [[FastDeskMetalView alloc] initWithFrame:metalRect];
        mv.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        mv->_keyCb = key_cb;
        mv->_cbCtx = cb_ctx;
        mv->_controller = ctrl;
        [root addSubview:mv];
        win.contentView = root;

        os_unfair_lock_lock(&ctrl->_statsLock);
        ctrl->_streamWindow = win;
        ctrl->_metalView = mv;
        os_unfair_lock_unlock(&ctrl->_statsLock);
        NSRect finalFrame = win.frame;
        ctrl->_savedNormalFrame = finalFrame;
        ctrl->_morphingFrame = YES;

        NSRect startFrame = NSInsetRect(
            finalFrame,
            round(finalFrame.size.width * 0.014),
            round(finalFrame.size.height * 0.014)
        );
        [win setFrame:startFrame display:NO animate:NO];
        win.alphaValue = 0.0;

        if (orbWin) {
            if (orbWin.parentWindow) {
                [orbWin.parentWindow removeChildWindow:orbWin];
            }
            ctrl->_orbWindow = orbWin;
            orbWin.opaque = NO;
            orbWin.backgroundColor = [NSColor clearColor];
            orbWin.hasShadow = NO;
            orbWin.ignoresMouseEvents = YES;
            orbWin.alphaValue = 0.0;
            [win addChildWindow:orbWin ordered:NSWindowAbove];
        }

        [win makeKeyAndOrderFront:nil];
        [win makeFirstResponder:mv];

        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = 0.14;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            win.animator.alphaValue = 1.0;
            [win.animator setFrame:finalFrame display:YES];
        } completionHandler:^{
            if (!ctrl->_closingAnimated && ctrl->_streamWindow) {
                ctrl->_morphingFrame = NO;
                [ctrl->_streamWindow setFrame:finalFrame display:YES animate:NO];
                [ctrl layoutViews];
                if (orbWin) [orbWin orderFront:nil];
            }
        }];

        if (hasML) {
            FastDeskMoonlightParams p = mlCopy;
            p.address = sAddr.UTF8String;
            p.app_version = sAppVer.UTF8String;
            p.gfe_version = sGfeVer.UTF8String;
            p.rtsp_session_url = sRtsp.UTF8String;
            fd_ml_start_async(mv, &p);
        }
    });
    return (__bridge_retained void *)ctrl;
}

void fastdesk_mac_resize_orb(void *handle, bool expanded, double width, double height) {
    (void)width;
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        ctrl->_menuExpanded = expanded ? YES : NO;
        ctrl->_overlayHeight = expanded ? (height > kTopBarHeight ? height : 620.0) : kTopBarHeight;
        if (expanded) {
            [ctrl cancelFsHideTimer];
            ctrl->_fsTopBarVisible = YES;
        }
        [ctrl layoutViews];
        if (!expanded && ctrl->_streamWindow && ctrl->_metalView) {
            [ctrl->_streamWindow makeKeyWindow];
            [ctrl->_streamWindow makeFirstResponder:ctrl->_metalView];
            if (ctrl->_isFullScreen) {
                [NSApp setPresentationOptions:NSApplicationPresentationAutoHideDock | NSApplicationPresentationAutoHideMenuBar];
            }
            [ctrl scheduleFsHideTimer];
        }
    });
}

void fastdesk_mac_toggle_fullscreen(void *handle) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        [ctrl toggleCustomFullScreen:nil];
    });
}

void fastdesk_mac_move_stream_by(void *handle, double dx, double dy) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        if (ctrl->_streamWindow && !ctrl->_isFullScreen) {
            NSRect f = ctrl->_streamWindow.frame;
            f.origin.x += dx;
            f.origin.y -= dy;
            [ctrl->_streamWindow setFrameOrigin:f.origin];
        }
    });
}

void fastdesk_mac_set_visual_flags(void *handle, bool privacy, bool chroma444, bool show_hud, bool audio_muted) {
    fd_ml_set_audio_muted(audio_muted);
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        if (ctrl->_metalView) {
            atomic_store(&ctrl->_metalView->_privacy, privacy);
            atomic_store(&ctrl->_metalView->_chroma444, chroma444);
            atomic_store(&ctrl->_metalView->_showHud, show_hud);
        }
    });
}

void fastdesk_mac_set_appearance(void *handle, int theme_mode) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (atomic_load(&ctrl->_closeRequested)) return;
        ctrl->_themeMode = theme_mode;
        fd_apply_window_appearance(ctrl->_streamWindow, theme_mode, YES);
        if (ctrl->_isFullScreen && ctrl->_streamWindow) {
            ctrl->_streamWindow.backgroundColor = [NSColor blackColor];
            if (ctrl->_streamWindow.contentView.layer) {
                ctrl->_streamWindow.contentView.layer.backgroundColor = [NSColor blackColor].CGColor;
            }
        }
    });
}

void fastdesk_mac_set_nswindow_appearance(void *ns_window, int theme_mode) {
    if (!ns_window) return;
    NSWindow *win = (__bridge NSWindow *)ns_window;
    fd_run_on_main(^{
        fd_apply_window_appearance(win, theme_mode, NO);
    });
}

void fastdesk_mac_set_window_options(void *handle,
                                     int scale_mode,
                                     bool always_on_top,
                                     bool mini_mode,
                                     bool read_only,
                                     bool fs_pin_topbar) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        BOOL wasFullScreen = ctrl->_isFullScreen;
        BOOL oldMini = ctrl->_miniMode;
        ctrl->_alwaysOnTop = always_on_top ? YES : NO;
        ctrl->_miniMode = mini_mode ? YES : NO;
        ctrl->_fsPinTopBar = fs_pin_topbar ? YES : NO;
        if (mini_mode && wasFullScreen) {
            // Apply mini-mode frame deterministically inside toggleCustomFullScreen completion handler
            ctrl->_pendingMiniAfterFsExit = YES;
            [ctrl toggleCustomFullScreen:nil];
            if (ctrl->_metalView) {
                atomic_store(&ctrl->_metalView->_scaleMode, scale_mode);
                atomic_store(&ctrl->_metalView->_readOnly, read_only);
                [ctrl->_metalView applyVideoScaleLayout];
            }
            return;
        }
        if (ctrl->_metalView) {
            atomic_store(&ctrl->_metalView->_scaleMode, scale_mode);
            atomic_store(&ctrl->_metalView->_readOnly, read_only);
            [ctrl->_metalView applyVideoScaleLayout];
        }
        if (ctrl->_streamWindow && !ctrl->_isFullScreen && !ctrl->_closingAnimated) {
            ctrl->_streamWindow.level = (ctrl->_alwaysOnTop || ctrl->_miniMode)
                ? NSFloatingWindowLevel
                : NSNormalWindowLevel;
            NSRect targetFrame = NSZeroRect;
            BOOL animateResize = NO;
            if (ctrl->_miniMode && !oldMini) {
                ctrl->_savedNormalFrame = ctrl->_streamWindow.frame;
                NSRect cur = ctrl->_streamWindow.frame;
                CGFloat topY = NSMaxY(cur);
                targetFrame = NSMakeRect(cur.origin.x, topY - 340.0, 520.0, 340.0);
                animateResize = YES;
            } else if (!ctrl->_miniMode && oldMini && ctrl->_savedNormalFrame.size.width > 100.0) {
                targetFrame = ctrl->_savedNormalFrame;
                animateResize = YES;
            }
            if (animateResize) {
                ctrl->_morphingFrame = YES;
                if (ctrl->_orbWindow) {
                    ctrl->_orbWindow.alphaValue = 0.0;
                    ctrl->_orbWindow.ignoresMouseEvents = YES;
                }
                NSWindow *w = ctrl->_streamWindow;
                [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
                    ctx.duration = 0.15;
                    ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
                    [w.animator setFrame:targetFrame display:YES];
                } completionHandler:^{
                    if (!ctrl->_closingAnimated && ctrl->_streamWindow) {
                        ctrl->_morphingFrame = NO;
                        [ctrl->_streamWindow setFrame:targetFrame display:YES animate:NO];
                        [ctrl layoutViews];
                    }
                }];
                return;
            }
        }
        if (ctrl->_fsPinTopBar && ctrl->_isFullScreen) {
            [ctrl cancelFsHideTimer];
        }
        [ctrl layoutViews];
    });
}

void fastdesk_mac_set_topbar_hover(void *handle, bool hovered) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        [ctrl setTopbarHovered:hovered ? YES : NO];
    });
}

void fastdesk_mac_send_special_combo(int combo_id) {
    fd_ml_send_special_combo(combo_id);
}

void fastdesk_mac_restart_stream(void *handle, const FastDeskMoonlightParams *ml_params) {
    if (!handle || !ml_params) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    FastDeskMoonlightParams mlCopy = *ml_params;
    NSString *sAddr = [NSString stringWithUTF8String:ml_params->address ?: ""] ?: @"";
    NSString *sAppVer = [NSString stringWithUTF8String:ml_params->app_version ?: ""] ?: @"";
    NSString *sGfeVer = [NSString stringWithUTF8String:ml_params->gfe_version ?: ""] ?: @"";
    NSString *sRtsp = [NSString stringWithUTF8String:ml_params->rtsp_session_url ?: ""] ?: @"";
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        if (ctrl->_metalView) {
            atomic_store(&ctrl->_metalView->_chroma444, mlCopy.chroma444);
            FastDeskMoonlightParams p = mlCopy;
            p.address = sAddr.UTF8String;
            p.app_version = sAppVer.UTF8String;
            p.gfe_version = sGfeVer.UTF8String;
            p.rtsp_session_url = sRtsp.UTF8String;
            fd_ml_start_async(ctrl->_metalView, &p);
        }
    });
}

void fastdesk_mac_get_main_screen_pixels(int *out_w, int *out_h) {
    __block int pw = 2560;
    __block int ph = 1600;
    void (^work)(void) = ^{
        NSScreen *scr = [NSScreen mainScreen];
        if (scr) {
            CGFloat s = scr.backingScaleFactor ?: 2.0;
            CGFloat notchTop = 0.0;
            if (@available(macOS 12.0, *)) {
                notchTop = scr.safeAreaInsets.top;
            }
            pw = (((int)llround(scr.frame.size.width * s)) / 2) * 2;
            ph = (((int)llround((scr.frame.size.height - notchTop) * s)) / 2) * 2;
        }
    };
    if ([NSThread isMainThread]) {
        work();
    } else {
        dispatch_sync(dispatch_get_main_queue(), work);
    }
    if (out_w) *out_w = pw;
    if (out_h) *out_h = ph;
}

void fastdesk_mac_set_hud_meta(void *handle, const char *route_label, uint32_t target_bitrate_kbps, uint32_t fallback_rtt_ms, bool is_relay) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    os_unfair_lock_lock(&ctrl->_statsLock);
    if (route_label && route_label[0]) {
        snprintf(ctrl->_hudRouteLabel, sizeof(ctrl->_hudRouteLabel), "%s", route_label);
    }
    if (target_bitrate_kbps > 0) {
        ctrl->_hudTargetBitrateKbps = target_bitrate_kbps;
    }
    if (fallback_rtt_ms > 0) {
        ctrl->_hudFallbackRttMs = fallback_rtt_ms;
    }
    ctrl->_hudIsRelay = is_relay;
    os_unfair_lock_unlock(&ctrl->_statsLock);
}

void fastdesk_mac_get_stats(void *handle, FastDeskMacStats *out) {
    if (!out) return;
    memset(out, 0, sizeof(*out));
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    out->active = atomic_load(&ctrl->_active);
    out->is_fullscreen = atomic_load(&ctrl->_isFullScreen);
    out->always_on_top = atomic_load(&ctrl->_alwaysOnTop);
    out->mini_mode = atomic_load(&ctrl->_miniMode);
    out->fs_pin_topbar = atomic_load(&ctrl->_fsPinTopBar);
    os_unfair_lock_lock(&ctrl->_statsLock);
    FastDeskMetalView *mv = ctrl->_metalView;
    os_unfair_lock_unlock(&ctrl->_statsLock);
    if (mv) {
        out->read_only = atomic_load(&mv->_readOnly);
        out->scale_mode = atomic_load(&mv->_scaleMode);
        bool mlConn = false;
        double mlFps = 0, mlFrm = 0, mlMbps = 0, hostMs = 0, rxMs = 0, lossPct = 0;
        uint32_t vw = 0, vh = 0, mlRtt = 0, mlRttVar = 0;
        fd_ml_get_stream_state(&mlConn, &mlFps, &mlFrm, &mlMbps, &vw, &vh,
                               &mlRtt, &mlRttVar, &hostMs, &rxMs, &lossPct,
                               out->status_text, sizeof(out->status_text),
                               out->codec_label, sizeof(out->codec_label));
        out->stream_connected = mlConn;
        out->measured_fps = mlConn ? mlFps : atomic_load(&mv->_measuredFps);
        out->frame_time_ms = mlConn ? mlFrm : atomic_load(&mv->_frameTimeMs);
        out->bitrate_mbps = mlMbps;
        out->width = (mlConn && vw > 0) ? vw : atomic_load(&mv->_drawableW);
        out->height = (mlConn && vh > 0) ? vh : atomic_load(&mv->_drawableH);
        out->net_rtt_ms = mlRtt;
        out->net_rtt_var_ms = mlRttVar;
        out->host_proc_ms = hostMs;
        out->rx_assemble_ms = rxMs;
        out->loss_pct = lossPct;
        out->mouse_inside = atomic_load(&mv->_mouseInside);
        out->mouse_norm_x = atomic_load(&mv->_mouseX);
        out->mouse_norm_y = atomic_load(&mv->_mouseY);
        out->elapsed_secs = (uint64_t)(fd_ticks_to_ms(mach_absolute_time() - mv->_startTick) / 1000.0);
    }
}

void fastdesk_mac_stop_moonlight_sync(void) {
    fd_ml_stop_sync();
}

void fastdesk_mac_close_stream(void *handle, void (*release_cb)(void *), void *cb_ctx) {
    if (!handle) {
        if (release_cb) release_cb(cb_ctx);
        return;
    }
    FastDeskWindowController *ctrl = (__bridge_transfer FastDeskWindowController *)handle;
    atomic_store(&ctrl->_closeRequested, true);
    atomic_store(&ctrl->_active, false);
    fd_ml_stop_async();
    // Always dispatch_async(main) so close preserves strict FIFO ordering after an off-main open_stream
    dispatch_async(dispatch_get_main_queue(), ^{
        [ctrl beginAnimatedCloseWithRelease:release_cb ctx:cb_ctx];
    });
}

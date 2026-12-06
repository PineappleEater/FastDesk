#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <Metal/Metal.h>
#import <CoreVideo/CoreVideo.h>
#import <mach/mach_time.h>
#import <stdatomic.h>

typedef void (*FastDeskKeyCallback)(void *ctx, const char *key, bool shift, bool ctrl, bool opt, bool cmd);
typedef void (*FastDeskClosedCallback)(void *ctx);

typedef struct {
    bool active;
    double measured_fps;
    double frame_time_ms;
    uint32_t width;
    uint32_t height;
    bool mouse_inside;
    double mouse_norm_x;
    double mouse_norm_y;
    uint64_t elapsed_secs;
} FastDeskMacStats;

static const CGFloat kTopBarHeight = 40.0;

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
"    // Restrained matte graphite backdrop\n"
"    float3 bg = mix(float3(0.085, 0.090, 0.102), float3(0.062, 0.066, 0.076), in.uv.y);\n"
"    float gx = step(0.990, fract(px.x / 72.0));\n"
"    float gy = step(0.990, fract(px.y / 72.0));\n"
"    bg += float3(0.022, 0.024, 0.028) * max(gx, gy);\n"
"    // Clean 120Hz ProMotion reference line\n"
"    float sweepX = fract(u.time * 0.24);\n"
"    float bar = exp(-abs(in.uv.x - sweepX) * 220.0);\n"
"    float3 accent = (u.chroma444 > 0.5) ? float3(0.76, 0.80, 0.86) : float3(0.86, 0.68, 0.42);\n"
"    bg += accent * bar * 0.16;\n"
"    // Minimal 1px red/blue 4:4:4 sharpness reference swatch at bottom-left\n"
"    if (px.x > 28.0 && px.x < 188.0 && px.y > u.height - 64.0 && px.y < u.height - 28.0) {\n"
"        float stripe = fmod(floor(px.x), 2.0);\n"
"        float row = fmod(floor(px.y), 4.0);\n"
"        bg = (row < 2.0) ? ((stripe < 1.0) ? float3(0.82, 0.22, 0.24) : float3(0.07, 0.075, 0.085))\n"
"                         : ((stripe < 1.0) ? float3(0.24, 0.50, 0.88) : float3(0.07, 0.075, 0.085));\n"
"    }\n"
"    // Subtle precision cursor reticle (free absolute mouse)\n"
"    if (u.mouseInside > 0.5) {\n"
"        float2 mpx = float2(u.mouseX * u.width, u.mouseY * u.height);\n"
"        float d = length(px - mpx);\n"
"        float ring = smoothstep(14.5, 13.5, d) * smoothstep(11.8, 12.8, d);\n"
"        float chx = (abs(px.x - mpx.x) < 0.8 && abs(px.y - mpx.y) < 18.0) ? 0.35 : 0.0;\n"
"        float chy = (abs(px.y - mpx.y) < 0.8 && abs(px.x - mpx.x) < 18.0) ? 0.35 : 0.0;\n"
"        bg += float3(0.85, 0.88, 0.94) * (ring * 0.7 + max(chx, chy));\n"
"    }\n"
"    if (u.privacy > 0.5 && px.y < 2.0) {\n"
"        bg = float3(0.45, 0.48, 0.56);\n"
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

// Click-through native HUD container so it never intercepts mouse clicks on remote taskbar
@interface FastDeskPassThroughView : NSView
@end
@implementation FastDeskPassThroughView
- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }
@end

@interface FastDeskMetalView : NSView {
@public
    id<MTLDevice> _device;
    id<MTLCommandQueue> _queue;
    id<MTLRenderPipelineState> _pipeline;
    CVDisplayLinkRef _displayLink;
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
    _Atomic uint32_t _drawableW;
    _Atomic uint32_t _drawableH;
    FastDeskKeyCallback _keyCb;
    void *_cbCtx;
    NSTrackingArea *_trackingArea;
    FastDeskPassThroughView *_hudBox;
    NSTextField *_hudLabel;
    NSTimer *_hudTimer;
}
- (void)renderFrame;
- (void)stopDisplayLink;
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
        [view renderFrame];
    }
    return kCVReturnSuccess;
}

@implementation FastDeskMetalView

+ (Class)layerClass { return [CAMetalLayer class]; }
- (CALayer *)makeBackingLayer { return [CAMetalLayer layer]; }
- (BOOL)wantsUpdateLayer { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }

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
        ml.device = _device;
        ml.pixelFormat = MTLPixelFormatBGRA8Unorm;
        ml.framebufferOnly = YES;
        ml.displaySyncEnabled = YES;
        ml.maximumDrawableCount = 3;

        NSError *err = nil;
        id<MTLLibrary> lib = [_device newLibraryWithSource:kFastDeskMSL options:nil error:&err];
        if (lib) {
            MTLRenderPipelineDescriptor *desc = [[MTLRenderPipelineDescriptor alloc] init];
            desc.vertexFunction = [lib newFunctionWithName:@"vs_main"];
            desc.fragmentFunction = [lib newFunctionWithName:@"fs_main"];
            desc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
            _pipeline = [_device newRenderPipelineStateWithDescriptor:desc error:&err];
        }

        // Bottom-right UU-style click-through monospace HUD (tight 4px radius)
        _hudBox = [[FastDeskPassThroughView alloc] initWithFrame:NSMakeRect(frame.size.width - 134, 12, 122, 122)];
        _hudBox.autoresizingMask = NSViewMinXMargin | NSViewMaxYMargin;
        _hudBox.wantsLayer = YES;
        _hudBox.layer.backgroundColor = [NSColor colorWithRed:0.05 green:0.06 blue:0.08 alpha:0.74].CGColor;
        _hudBox.layer.cornerRadius = 4.0;

        _hudLabel = [NSTextField labelWithString:@"00:00:00\nUDP P2P\n120 fps\n80.0 Mbps\n8.3 ms frm.\n0.0% loss\n4:4:4 10bit"];
        _hudLabel.frame = NSMakeRect(9, 5, 108, 112);
        _hudLabel.font = [NSFont monospacedSystemFontOfSize:10.5 weight:NSFontWeightRegular];
        _hudLabel.textColor = [NSColor colorWithWhite:0.96 alpha:0.95];
        _hudLabel.backgroundColor = [NSColor clearColor];
        _hudLabel.bezeled = NO;
        _hudLabel.editable = NO;
        _hudLabel.selectable = NO;
        [_hudBox addSubview:_hudLabel];
        [self addSubview:_hudBox];

        __weak FastDeskMetalView *weakSelf = self;
        _hudTimer = [NSTimer scheduledTimerWithTimeInterval:0.25 repeats:YES block:^(NSTimer *t) {
            (void)t;
            FastDeskMetalView *s = weakSelf;
            if (!s) return;
            bool visible = atomic_load(&s->_showHud);
            s->_hudBox.hidden = !visible;
            if (!visible) return;
            uint64_t secs = (uint64_t)(fd_ticks_to_ms(mach_absolute_time() - s->_startTick) / 1000.0);
            uint64_t hh = secs / 3600, mm = (secs % 3600) / 60, ss = secs % 60;
            double fps = atomic_load(&s->_measuredFps);
            double frm = atomic_load(&s->_frameTimeMs);
            uint32_t dw = atomic_load(&s->_drawableW);
            uint32_t dh = atomic_load(&s->_drawableH);
            bool c444 = atomic_load(&s->_chroma444);
            s->_hudLabel.stringValue = [NSString stringWithFormat:
                @"%02llu:%02llu:%02llu\nUDP P2P\n%.0f fps\n%s\n%.1f ms frm.\n0.0%% loss\n%ux%u",
                hh, mm, ss, fps > 0 ? fps : 120.0,
                c444 ? "4:4:4 10bit" : "4:2:0 8bit",
                frm > 0 ? frm : 8.3, dw, dh];
        }];

        [self updateDrawableSize];
        CVDisplayLinkCreateWithActiveCGDisplays(&_displayLink);
        CVDisplayLinkSetOutputCallback(_displayLink, fd_display_link_cb, (__bridge void *)self);
        CVDisplayLinkStart(_displayLink);
    }
    return self;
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

- (void)updateMouseFromEvent:(NSEvent *)event inside:(BOOL)inside {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    CGFloat w = MAX(1.0, self.bounds.size.width);
    CGFloat h = MAX(1.0, self.bounds.size.height);
    atomic_store(&_mouseX, fmin(fmax(p.x / w, 0.0), 1.0));
    atomic_store(&_mouseY, fmin(fmax(1.0 - (p.y / h), 0.0), 1.0));
    atomic_store(&_mouseInside, inside);
}

- (void)mouseEntered:(NSEvent *)event { [self updateMouseFromEvent:event inside:YES]; }
- (void)mouseMoved:(NSEvent *)event   { [self updateMouseFromEvent:event inside:YES]; }
- (void)mouseExited:(NSEvent *)event  { atomic_store(&_mouseInside, false); }
- (void)mouseDown:(NSEvent *)event    {
    [self.window makeFirstResponder:self];
    [self updateMouseFromEvent:event inside:YES];
}

- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if (self.window.isKeyWindow && event.type == NSEventTypeKeyDown) {
        [self dispatchKeyEvent:event];
        return YES;
    }
    return [super performKeyEquivalent:event];
}

- (void)keyDown:(NSEvent *)event { [self dispatchKeyEvent:event]; }

- (void)dispatchKeyEvent:(NSEvent *)event {
    if (!_keyCb) return;
    NSEventModifierFlags f = event.modifierFlags;
    bool shift = (f & NSEventModifierFlagShift) != 0;
    bool ctrl  = (f & NSEventModifierFlagControl) != 0;
    bool opt   = (f & NSEventModifierFlagOption) != 0;
    bool cmd   = (f & NSEventModifierFlagCommand) != 0;
    NSString *chars = event.charactersIgnoringModifiers;
    if (event.keyCode == 48) chars = @"TAB";
    else if (event.keyCode == 53) chars = @"ESC";
    else if (event.keyCode == 36) chars = @"ENTER";
    else if (event.keyCode == 49) chars = @"SPACE";
    if (chars.length == 0) return;
    _keyCb(_cbCtx, chars.UTF8String, shift, ctrl, opt, cmd);
}

- (void)renderFrame {
    if (!_pipeline || !_queue) return;
    CAMetalLayer *ml = (CAMetalLayer *)self.layer;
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
    if (_hudTimer) {
        [_hudTimer invalidate];
        _hudTimer = nil;
    }
    if (_displayLink) {
        CVDisplayLinkStop(_displayLink);
        CVDisplayLinkRelease(_displayLink);
        _displayLink = NULL;
    }
}

- (void)dealloc { [self stopDisplayLink]; }
@end

@interface FastDeskWindowController : NSObject <NSWindowDelegate> {
@public
    NSWindow *_streamWindow;
    FastDeskMetalView *_metalView;
    __weak NSWindow *_orbWindow;
    CGFloat _overlayHeight;
    BOOL _menuExpanded;
    _Atomic bool _active;
    FastDeskClosedCallback _closedCb;
    void *_cbCtx;
}
- (void)layoutViews;
@end

@implementation FastDeskWindowController

- (void)layoutViews {
    if (!_streamWindow) return;
    NSRect contentBounds = _streamWindow.contentView.bounds;
    CGFloat metalH = MAX(100.0, contentBounds.size.height - kTopBarHeight);
    if (_metalView) {
        _metalView.frame = NSMakeRect(0, 0, contentBounds.size.width, metalH);
    }
    NSWindow *orb = _orbWindow;
    if (!orb) return;
    // Leave left 74pt uncovered in the titlebar so native macOS traffic lights stay 100% interactive!
    CGFloat trafficLeft = 74.0;
    NSRect screenFrame = _streamWindow.frame;
    CGFloat h = _menuExpanded ? MIN(_overlayHeight, screenFrame.size.height) : kTopBarHeight;
    CGFloat x = screenFrame.origin.x + trafficLeft;
    CGFloat w = MAX(320.0, screenFrame.size.width - trafficLeft);
    CGFloat y = screenFrame.origin.y + screenFrame.size.height - h;
    [orb setFrame:NSMakeRect(round(x), round(y), round(w), round(h)) display:YES animate:NO];
}

- (void)windowDidResize:(NSNotification *)notification {
    (void)notification;
    [self layoutViews];
}

- (void)windowDidEndLiveResize:(NSNotification *)notification {
    (void)notification;
    [self layoutViews];
}

- (void)windowWillClose:(NSNotification *)notification {
    (void)notification;
    atomic_store(&_active, false);
    [_metalView stopDisplayLink];
    NSWindow *orb = _orbWindow;
    if (orb) {
        [_streamWindow removeChildWindow:orb];
        [orb orderOut:nil];
    }
    if (_closedCb) _closedCb(_cbCtx);
}

@end

void *fastdesk_mac_open_stream(const char *title,
                               double width,
                               double height,
                               void *orb_ns_window,
                               FastDeskKeyCallback key_cb,
                               FastDeskClosedCallback closed_cb,
                               void *cb_ctx) {
    FastDeskWindowController *ctrl = [[FastDeskWindowController alloc] init];
    ctrl->_overlayHeight = kTopBarHeight;
    ctrl->_menuExpanded = NO;
    ctrl->_closedCb = closed_cb;
    ctrl->_cbCtx = cb_ctx;
    atomic_store(&ctrl->_active, true);

    NSString *nsTitle = title ? [NSString stringWithUTF8String:title] : @"FastDesk";
    NSWindow *orbWin = (__bridge NSWindow *)orb_ns_window;

    fd_run_on_main(^{
        NSRect rect = NSMakeRect(0, 0, MAX(860.0, width), MAX(540.0, height));
        NSWindowStyleMask mask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                 NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable |
                                 NSWindowStyleMaskFullSizeContentView;
        NSWindow *win = [[NSWindow alloc] initWithContentRect:rect
                                                    styleMask:mask
                                                      backing:NSBackingStoreBuffered
                                                        defer:NO];
        win.title = nsTitle;
        win.titleVisibility = NSWindowTitleHidden;
        win.titlebarAppearsTransparent = YES;
        win.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
        win.backgroundColor = [NSColor colorWithRed:0.906 green:0.914 blue:0.929 alpha:1.0];
        win.releasedWhenClosed = NO;
        win.acceptsMouseMovedEvents = YES;
        win.collectionBehavior |= NSWindowCollectionBehaviorFullScreenPrimary;
        win.delegate = ctrl;
        [win center];

        NSView *root = [[NSView alloc] initWithFrame:win.contentView.bounds];
        root.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        root.wantsLayer = YES;
        root.layer.backgroundColor = [NSColor colorWithRed:0.906 green:0.914 blue:0.929 alpha:1.0].CGColor;

        NSRect metalRect = NSMakeRect(0, 0, root.bounds.size.width, MAX(100.0, root.bounds.size.height - kTopBarHeight));
        FastDeskMetalView *mv = [[FastDeskMetalView alloc] initWithFrame:metalRect];
        mv.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        mv->_keyCb = key_cb;
        mv->_cbCtx = cb_ctx;
        [root addSubview:mv];
        win.contentView = root;

        ctrl->_streamWindow = win;
        ctrl->_metalView = mv;

        [win makeKeyAndOrderFront:nil];
        [win makeFirstResponder:mv];

        if (orbWin) {
            ctrl->_orbWindow = orbWin;
            orbWin.opaque = NO;
            orbWin.backgroundColor = [NSColor clearColor];
            orbWin.hasShadow = NO;
            orbWin.ignoresMouseEvents = NO;
            [ctrl layoutViews];
            [win addChildWindow:orbWin ordered:NSWindowAbove];
            [orbWin orderFront:nil];
        }
    });
    return (__bridge_retained void *)ctrl;
}

void fastdesk_mac_resize_orb(void *handle, bool expanded, double width, double height) {
    (void)width;
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        ctrl->_menuExpanded = expanded ? YES : NO;
        ctrl->_overlayHeight = expanded ? MAX(460.0, height) : kTopBarHeight;
        [ctrl layoutViews];
        if (!expanded && ctrl->_streamWindow && ctrl->_metalView) {
            [ctrl->_streamWindow makeKeyWindow];
            [ctrl->_streamWindow makeFirstResponder:ctrl->_metalView];
        }
    });
}

void fastdesk_mac_toggle_fullscreen(void *handle) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_streamWindow) {
            [ctrl->_streamWindow toggleFullScreen:nil];
        }
    });
}

void fastdesk_mac_move_stream_by(void *handle, double dx, double dy) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_streamWindow) {
            NSRect f = ctrl->_streamWindow.frame;
            f.origin.x += dx;
            f.origin.y -= dy; // macOS screen Y is bottom-up
            [ctrl->_streamWindow setFrameOrigin:f.origin];
        }
    });
}

void fastdesk_mac_set_visual_flags(void *handle, bool privacy, bool chroma444, bool show_hud) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    if (ctrl->_metalView) {
        atomic_store(&ctrl->_metalView->_privacy, privacy);
        atomic_store(&ctrl->_metalView->_chroma444, chroma444);
        atomic_store(&ctrl->_metalView->_showHud, show_hud);
    }
}

void fastdesk_mac_get_stats(void *handle, FastDeskMacStats *out) {
    if (!out) return;
    memset(out, 0, sizeof(*out));
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    out->active = atomic_load(&ctrl->_active);
    if (ctrl->_metalView) {
        out->measured_fps = atomic_load(&ctrl->_metalView->_measuredFps);
        out->frame_time_ms = atomic_load(&ctrl->_metalView->_frameTimeMs);
        out->width = atomic_load(&ctrl->_metalView->_drawableW);
        out->height = atomic_load(&ctrl->_metalView->_drawableH);
        out->mouse_inside = atomic_load(&ctrl->_metalView->_mouseInside);
        out->mouse_norm_x = atomic_load(&ctrl->_metalView->_mouseX);
        out->mouse_norm_y = atomic_load(&ctrl->_metalView->_mouseY);
        out->elapsed_secs = (uint64_t)(fd_ticks_to_ms(mach_absolute_time() - ctrl->_metalView->_startTick) / 1000.0);
    }
}

void fastdesk_mac_close_stream(void *handle, void (*release_cb)(void *), void *cb_ctx) {
    if (!handle) {
        if (release_cb) release_cb(cb_ctx);
        return;
    }
    FastDeskWindowController *ctrl = (__bridge_transfer FastDeskWindowController *)handle;
    fd_run_on_main(^{
        atomic_store(&ctrl->_active, false);
        if (ctrl->_metalView) {
            ctrl->_metalView->_keyCb = NULL;
            [ctrl->_metalView stopDisplayLink];
        }
        ctrl->_closedCb = NULL;
        NSWindow *orb = ctrl->_orbWindow;
        if (orb && ctrl->_streamWindow) {
            [ctrl->_streamWindow removeChildWindow:orb];
            [orb orderOut:nil];
        }
        ctrl->_streamWindow.delegate = nil;
        [ctrl->_streamWindow close];
        ctrl->_streamWindow = nil;
        ctrl->_metalView = nil;
        if (release_cb) release_cb(cb_ctx);
    });
}

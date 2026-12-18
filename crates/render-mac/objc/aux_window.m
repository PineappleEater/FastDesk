#import "fastdesk_mac_internal.h"
#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <QuartzCore/QuartzCore.h>
#import <VideoToolbox/VideoToolbox.h>
#import <mach/mach_time.h>
#import <os/lock.h>
#import <stdatomic.h>
#import <stdbool.h>
#import <stdint.h>
#import <stdlib.h>
#import <string.h>
#import <unistd.h>

static NSString *const kFastDeskAuxHideCursorNotification = @"FastDeskHideLocalCursorDidChange";

static NSCursor *fd_aux_clear_cursor(void) {
    static NSCursor *clearCursor = nil;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        NSImage *img = [[NSImage alloc] initWithSize:NSMakeSize(1.0, 1.0)];
        [img lockFocus];
        [[NSColor clearColor] set];
        NSRectFill(NSMakeRect(0.0, 0.0, 1.0, 1.0));
        [img unlockFocus];
        clearCursor = [[NSCursor alloc] initWithImage:img hotSpot:NSZeroPoint];
    });
    return clearCursor;
}

@interface FastDeskAuxHudGlassView : NSVisualEffectView
@end
@implementation FastDeskAuxHudGlassView
- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }
@end

typedef void (*FastDeskAuxInputCb)(void *ctx, uint8_t kind, int32_t a, int32_t b, int32_t c, int32_t d);
typedef void (*FastDeskAuxClosedCb)(void *ctx);

static uint16_t fd_aux_keycode_to_vk(unsigned short kc) {
    switch (kc) {
        case 0x00: return 0x41; case 0x0B: return 0x42; case 0x08: return 0x43; case 0x02: return 0x44;
        case 0x0E: return 0x45; case 0x03: return 0x46; case 0x05: return 0x47; case 0x04: return 0x48;
        case 0x22: return 0x49; case 0x26: return 0x4A; case 0x28: return 0x4B; case 0x25: return 0x4C;
        case 0x2E: return 0x4D; case 0x2D: return 0x4E; case 0x1F: return 0x4F; case 0x23: return 0x50;
        case 0x0C: return 0x51; case 0x0F: return 0x52; case 0x01: return 0x53; case 0x11: return 0x54;
        case 0x20: return 0x55; case 0x09: return 0x56; case 0x0D: return 0x57; case 0x07: return 0x58;
        case 0x10: return 0x59; case 0x06: return 0x5A;
        case 0x1D: return 0x30; case 0x12: return 0x31; case 0x13: return 0x32; case 0x14: return 0x33;
        case 0x15: return 0x34; case 0x17: return 0x35; case 0x16: return 0x36; case 0x1A: return 0x37;
        case 0x1C: return 0x38; case 0x19: return 0x39;
        case 0x24: return 0x0D; case 0x30: return 0x09; case 0x31: return 0x20; case 0x33: return 0x08;
        case 0x35: return 0x1B; case 0x75: return 0x2E; case 0x7B: return 0x25; case 0x7C: return 0x27;
        case 0x7D: return 0x28; case 0x7E: return 0x26; case 0x73: return 0x24; case 0x77: return 0x23;
        case 0x74: return 0x21; case 0x79: return 0x22;
        case 0x7A: return 0x70; case 0x78: return 0x71; case 0x63: return 0x72; case 0x76: return 0x73;
        case 0x60: return 0x74; case 0x61: return 0x75; case 0x62: return 0x76; case 0x64: return 0x77;
        case 0x65: return 0x78; case 0x6D: return 0x79; case 0x67: return 0x7A; case 0x6F: return 0x7B;
        case 0x1B: return 0xBD; case 0x18: return 0xBB; case 0x21: return 0xDB; case 0x1E: return 0xDD;
        case 0x2A: return 0xDC; case 0x29: return 0xBA; case 0x27: return 0xDE; case 0x2B: return 0xBC;
        case 0x2F: return 0xBE; case 0x2C: return 0xBF; case 0x32: return 0xC0; case 0x39: return 0x14;
        default: return 0;
    }
}

static void fd_aux_extract_nals(const uint8_t *buf, size_t len, void (^handler)(const uint8_t *, size_t)) {
    size_t i = 0;
    size_t nalStart = 0;
    bool inNal = false;
    while (i + 3 <= len) {
        size_t scLen = 0;
        if (i + 4 <= len && buf[i] == 0 && buf[i + 1] == 0 && buf[i + 2] == 0 && buf[i + 3] == 1) {
            scLen = 4;
        } else if (buf[i] == 0 && buf[i + 1] == 0 && buf[i + 2] == 1) {
            scLen = 3;
        }
        if (scLen > 0) {
            if (inNal && i > nalStart) {
                handler(buf + nalStart, i - nalStart);
            }
            i += scLen;
            nalStart = i;
            inNal = true;
        } else {
            i++;
        }
    }
    if (inNal && len > nalStart) {
        handler(buf + nalStart, len - nalStart);
    } else if (!inNal && len > 0) {
        handler(buf, len);
    }
}

@class FastDeskAuxController;

@interface FastDeskAuxView : NSView {
@public
    _Atomic bool _hideLocalCursor;
    _Atomic bool _mouseInside;
    BOOL _localCursorHiddenActive;
    BOOL _hudTargetVisible;
    uint64_t _hudFadeGen;
}
@property (nonatomic, weak) FastDeskAuxController *controller;
@property (nonatomic, strong) AVSampleBufferDisplayLayer *displayLayer;
@property (nonatomic, strong) FastDeskAuxHudGlassView *hudGlass;
@property (nonatomic, strong) NSTextField *hudLabel;
@property (nonatomic) uint32_t videoW;
@property (nonatomic) uint32_t videoH;
- (void)setHudVisible:(BOOL)visible animated:(BOOL)animated;
- (void)updateLocalCursorVisibility;
- (void)restoreLocalCursorNow;
- (void)resetCoreInput;
@end

@interface FastDeskAuxController : NSObject <NSWindowDelegate> {
@public
    NSWindow *_window;
    FastDeskAuxView *_view;
    os_unfair_lock _lock;
    _Atomic bool _alive;
    _Atomic bool _closedFired;
    bool _isHevc;
    uint32_t _vidW;
    uint32_t _vidH;
    CMVideoFormatDescriptionRef _fmtDesc;
    NSMutableArray<NSData *> *_vpsList;
    NSMutableArray<NSData *> *_spsList;
    NSMutableArray<NSData *> *_ppsList;
    FastDeskAuxInputCb _inputCb;
    FastDeskAuxClosedCb _closedCb;
    void *_cbCtx;
    uint64_t _fpsWinStartNs;
    uint32_t _fpsWinFrames;
    NSString *_titleBase;
}
- (void)fireInputKind:(uint8_t)kind a:(int32_t)a b:(int32_t)b c:(int32_t)c d:(int32_t)d;
- (int)submitAnnexB:(const uint8_t *)data len:(size_t)len isIdr:(bool)isIdr ptsUs:(uint64_t)ptsUs;
- (void)closeNow;
@end

@implementation FastDeskAuxView {
    NSTrackingArea *_tracking;
    NSEventModifierFlags _prevMods;
}

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (self) {
        self.wantsLayer = YES;
        self.layer.backgroundColor = [NSColor colorWithSRGBRed:0.06 green:0.07 blue:0.09 alpha:1.0].CGColor;
        _videoW = 1920;
        _videoH = 1080;
        atomic_store(&_hideLocalCursor, fd_mac_get_hide_local_cursor_global());
        atomic_store(&_mouseInside, false);
        _localCursorHiddenActive = NO;
        _hudTargetVisible = YES;
        _hudFadeGen = 0;

        _displayLayer = [[AVSampleBufferDisplayLayer alloc] init];
        _displayLayer.videoGravity = AVLayerVideoGravityResizeAspect;
        _displayLayer.frame = self.bounds;
        _displayLayer.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
        [self.layer addSublayer:_displayLayer];

        _hudGlass = [[FastDeskAuxHudGlassView alloc] initWithFrame:NSZeroRect];
        _hudGlass.blendingMode = NSVisualEffectBlendingModeWithinWindow;
        _hudGlass.material = NSVisualEffectMaterialHUDWindow;
        _hudGlass.state = NSVisualEffectStateActive;
        _hudGlass.appearance = [NSAppearance appearanceNamed:NSAppearanceNameVibrantDark];
        _hudGlass.wantsLayer = YES;
        _hudGlass.layer.cornerRadius = 10.0;
        _hudGlass.layer.masksToBounds = YES;
        _hudGlass.layer.borderWidth = 0.5;
        _hudGlass.layer.borderColor = [NSColor colorWithWhite:1.0 alpha:0.18].CGColor;
        _hudGlass.layer.zPosition = 100.0;
        _hudGlass.alphaValue = 0.0;
        _hudGlass.translatesAutoresizingMaskIntoConstraints = NO;

        _hudLabel = [NSTextField labelWithString:@"连接辅助屏幕..."];
        _hudLabel.font = [NSFont monospacedSystemFontOfSize:11.0 weight:NSFontWeightMedium];
        _hudLabel.textColor = [NSColor colorWithWhite:0.95 alpha:0.94];
        _hudLabel.backgroundColor = [NSColor clearColor];
        _hudLabel.drawsBackground = NO;
        _hudLabel.alignment = NSTextAlignmentCenter;
        _hudLabel.translatesAutoresizingMaskIntoConstraints = NO;
        [_hudGlass addSubview:_hudLabel];
        [self addSubview:_hudGlass];
        [NSLayoutConstraint activateConstraints:@[
            [_hudGlass.topAnchor constraintEqualToAnchor:self.topAnchor constant:10.0],
            [_hudGlass.trailingAnchor constraintEqualToAnchor:self.trailingAnchor constant:-12.0],
            [_hudGlass.heightAnchor constraintEqualToConstant:26.0],
            [_hudLabel.leadingAnchor constraintEqualToAnchor:_hudGlass.leadingAnchor constant:10.0],
            [_hudLabel.trailingAnchor constraintEqualToAnchor:_hudGlass.trailingAnchor constant:-10.0],
            [_hudLabel.centerYAnchor constraintEqualToAnchor:_hudGlass.centerYAnchor],
        ]];

        [[NSNotificationCenter defaultCenter] addObserver:self
                                                 selector:@selector(onHideCursorPrefChanged:)
                                                     name:kFastDeskAuxHideCursorNotification
                                                   object:nil];
    }
    return self;
}

- (void)dealloc {
    [[NSNotificationCenter defaultCenter] removeObserver:self];
    [self restoreLocalCursorNow];
}

- (void)onHideCursorPrefChanged:(NSNotification *)n {
    NSNumber *val = n.userInfo[@"hide"];
    bool hide = val ? val.boolValue : fd_mac_get_hide_local_cursor_global();
    atomic_store(&_hideLocalCursor, hide);
    [self updateLocalCursorVisibility];
}

- (void)setHudVisible:(BOOL)visible animated:(BOOL)animated {
    if (!_hudGlass) return;
    if (!animated) {
        _hudTargetVisible = visible;
        _hudFadeGen++;
        _hudGlass.hidden = !visible;
        _hudGlass.alphaValue = visible ? 0.92 : 0.0;
        return;
    }
    _hudTargetVisible = visible;
    uint64_t gen = ++_hudFadeGen;
    if (visible) {
        if (_hudGlass.hidden) {
            _hudGlass.alphaValue = 0.0;
            _hudGlass.hidden = NO;
        }
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = 0.18;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            self->_hudGlass.animator.alphaValue = 0.92;
        }];
    } else {
        __weak FastDeskAuxView *weakSelf = self;
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = 0.18;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            self->_hudGlass.animator.alphaValue = 0.0;
        } completionHandler:^{
            FastDeskAuxView *s = weakSelf;
            if (!s) return;
            if (s->_hudFadeGen == gen && !s->_hudTargetVisible) {
                s->_hudGlass.hidden = YES;
            }
        }];
    }
}

- (NSRect)videoContentRect {
    NSRect b = self.bounds;
    if (b.size.width < 2.0 || b.size.height < 2.0) return NSZeroRect;
    double vw = _videoW > 0 ? (double)_videoW : 1920.0;
    double vh = _videoH > 0 ? (double)_videoH : 1080.0;
    double viewAspect = b.size.width / b.size.height;
    double vidAspect = vw / vh;
    if (viewAspect > vidAspect) {
        CGFloat drawW = (CGFloat)(b.size.height * vidAspect);
        return NSMakeRect((b.size.width - drawW) * 0.5, 0.0, drawW, b.size.height);
    } else {
        CGFloat drawH = (CGFloat)(b.size.width / vidAspect);
        return NSMakeRect(0.0, (b.size.height - drawH) * 0.5, b.size.width, drawH);
    }
}

- (NSRect)activeCursorHideRect {
    NSRect safeBounds = NSInsetRect(self.bounds, 3.0, 3.0);
    return NSIntersectionRect(safeBounds, [self videoContentRect]);
}

- (BOOL)canUseClearCursorNow {
    if (!atomic_load(&_hideLocalCursor)) return NO;
    if (!self.window || !self.window.isVisible || ![NSApp isActive]) return NO;
    return YES;
}

- (void)restoreLocalCursorNow {
    if (_localCursorHiddenActive) {
        _localCursorHiddenActive = NO;
        [[NSCursor arrowCursor] set];
    }
}

- (void)applyCursorForPoint:(NSPoint)p inside:(BOOL)inside {
    if (inside && [self canUseClearCursorNow]) {
        NSRect vr = [self activeCursorHideRect];
        if (!NSIsEmptyRect(vr) && NSPointInRect(p, vr)) {
            _localCursorHiddenActive = YES;
            [fd_aux_clear_cursor() set];
            return;
        }
    }
    [self restoreLocalCursorNow];
}

- (void)updateLocalCursorVisibility {
    if (![NSThread isMainThread]) {
        dispatch_async(dispatch_get_main_queue(), ^{ [self updateLocalCursorVisibility]; });
        return;
    }
    if (self.window) {
        [self.window invalidateCursorRectsForView:self];
    }
    if (![self canUseClearCursorNow] || !atomic_load(&_mouseInside)) {
        [self restoreLocalCursorNow];
        return;
    }
    if (self.window) {
        NSPoint wp = [self.window mouseLocationOutsideOfEventStream];
        NSPoint p = [self convertPoint:wp fromView:nil];
        [self applyCursorForPoint:p inside:NSPointInRect(p, self.bounds)];
    }
}

- (void)resetCursorRects {
    [super resetCursorRects];
    if ([self canUseClearCursorNow]) {
        NSRect vr = [self activeCursorHideRect];
        if (!NSIsEmptyRect(vr)) {
            [self addCursorRect:vr cursor:fd_aux_clear_cursor()];
        }
    }
}

- (void)cursorUpdate:(NSEvent *)event {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    BOOL inside = NSPointInRect(p, self.bounds);
    if (inside && [self canUseClearCursorNow]) {
        NSRect vr = [self activeCursorHideRect];
        if (!NSIsEmptyRect(vr) && NSPointInRect(p, vr)) {
            _localCursorHiddenActive = YES;
            [fd_aux_clear_cursor() set];
            return;
        }
    }
    _localCursorHiddenActive = NO;
    [[NSCursor arrowCursor] set];
}

- (BOOL)acceptsFirstResponder { return YES; }

- (void)layout {
    [super layout];
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    _displayLayer.frame = self.bounds;
    [CATransaction commit];
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (_tracking) [self removeTrackingArea:_tracking];
    _tracking = [[NSTrackingArea alloc]
        initWithRect:self.bounds
             options:(NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved |
                      NSTrackingCursorUpdate | NSTrackingActiveAlways | NSTrackingInVisibleRect)
               owner:self
            userInfo:nil];
    [self addTrackingArea:_tracking];
}

- (void)forwardMouseEvent:(NSEvent *)ev {
    FastDeskAuxController *ctrl = self.controller;
    if (!ctrl) return;
    NSPoint pt = [self convertPoint:ev.locationInWindow fromView:nil];
    NSRect b = self.bounds;
    if (b.size.width < 2.0 || b.size.height < 2.0) return;

    atomic_store(&_mouseInside, NSPointInRect(pt, b));
    [self applyCursorForPoint:pt inside:NSPointInRect(pt, b)];

    double vw = _videoW > 0 ? (double)_videoW : 1920.0;
    double vh = _videoH > 0 ? (double)_videoH : 1080.0;
    double viewAspect = b.size.width / b.size.height;
    double vidAspect = vw / vh;
    double drawW = b.size.width, drawH = b.size.height, ox = 0.0, oy = 0.0;
    if (viewAspect > vidAspect) {
        drawW = b.size.height * vidAspect;
        ox = (b.size.width - drawW) * 0.5;
    } else {
        drawH = b.size.width / vidAspect;
        oy = (b.size.height - drawH) * 0.5;
    }
    double nx = (pt.x - ox) / (drawW > 1.0 ? drawW : 1.0);
    double ny = 1.0 - ((pt.y - oy) / (drawH > 1.0 ? drawH : 1.0));
    if (nx < 0.0) nx = 0.0;
    if (nx > 1.0) nx = 1.0;
    if (ny < 0.0) ny = 0.0;
    if (ny > 1.0) ny = 1.0;

    int32_t ax = (int32_t)(nx * vw + 0.5);
    int32_t ay = (int32_t)(ny * vh + 0.5);
    [ctrl fireInputKind:1 a:ax b:ay c:(int32_t)vw d:(int32_t)vh];
}

- (void)mouseEntered:(NSEvent *)ev {
    atomic_store(&_mouseInside, true);
    [self forwardMouseEvent:ev];
}
- (void)mouseExited:(NSEvent *)ev {
    (void)ev;
    atomic_store(&_mouseInside, false);
    [self restoreLocalCursorNow];
}
- (void)mouseMoved:(NSEvent *)ev { [self forwardMouseEvent:ev]; }
- (void)mouseDragged:(NSEvent *)ev { [self forwardMouseEvent:ev]; }
- (void)rightMouseDragged:(NSEvent *)ev { [self forwardMouseEvent:ev]; }
- (void)otherMouseDragged:(NSEvent *)ev { [self forwardMouseEvent:ev]; }

- (void)mouseDown:(NSEvent *)ev {
    [self.window makeFirstResponder:self];
    [self forwardMouseEvent:ev];
    [self.controller fireInputKind:3 a:1 b:1 c:0 d:0];
}
- (void)mouseUp:(NSEvent *)ev {
    [self forwardMouseEvent:ev];
    [self.controller fireInputKind:3 a:1 b:0 c:0 d:0];
}
- (void)rightMouseDown:(NSEvent *)ev {
    [self.window makeFirstResponder:self];
    [self forwardMouseEvent:ev];
    [self.controller fireInputKind:3 a:3 b:1 c:0 d:0];
}
- (void)rightMouseUp:(NSEvent *)ev {
    [self forwardMouseEvent:ev];
    [self.controller fireInputKind:3 a:3 b:0 c:0 d:0];
}
- (void)otherMouseDown:(NSEvent *)ev {
    [self.window makeFirstResponder:self];
    [self forwardMouseEvent:ev];
    [self.controller fireInputKind:3 a:2 b:1 c:0 d:0];
}
- (void)otherMouseUp:(NSEvent *)ev {
    [self forwardMouseEvent:ev];
    [self.controller fireInputKind:3 a:2 b:0 c:0 d:0];
}
- (void)scrollWheel:(NSEvent *)ev {
    if (ev.phase == NSEventPhaseCancelled) {
        [self resetCoreInput];
        return;
    }
    int32_t dy = (int32_t)(ev.scrollingDeltaY * (ev.hasPreciseScrollingDeltas ? 2.5 : 40.0));
    int32_t dx = (int32_t)(ev.scrollingDeltaX * (ev.hasPreciseScrollingDeltas ? 2.5 : 40.0));
    if (dy != 0 || dx != 0) {
        [self.controller fireInputKind:4 a:dy b:dx c:0 d:0];
    }
}

- (void)resetCoreInput {
    _prevMods = 0;
    [self.controller fireInputKind:FASTDESK_CORE_INPUT_RESET a:0 b:0 c:0 d:0];
}

- (void)cancelOperation:(id)sender {
    [self resetCoreInput];
    [super cancelOperation:sender];
}

- (uint8_t)modsMaskFrom:(NSEventModifierFlags)flags {
    uint8_t m = 0;
    if (flags & NSEventModifierFlagShift) m |= 0x01;
    if (flags & NSEventModifierFlagControl) m |= 0x02;
    if (flags & NSEventModifierFlagOption) m |= 0x04;
    if (flags & NSEventModifierFlagCommand) m |= 0x02; // Mac Cmd -> Win Ctrl convenience in aux window
    return m;
}

- (void)keyDown:(NSEvent *)ev {
    uint16_t vk = fd_aux_keycode_to_vk(ev.keyCode);
    if (vk == 0) return;
    [self.controller fireInputKind:5 a:(int32_t)vk b:1 c:[self modsMaskFrom:ev.modifierFlags] d:0];
}

- (void)keyUp:(NSEvent *)ev {
    uint16_t vk = fd_aux_keycode_to_vk(ev.keyCode);
    if (vk == 0) return;
    [self.controller fireInputKind:5 a:(int32_t)vk b:0 c:[self modsMaskFrom:ev.modifierFlags] d:0];
}

- (void)flagsChanged:(NSEvent *)ev {
    NSEventModifierFlags cur = ev.modifierFlags;
    NSEventModifierFlags diff = cur ^ _prevMods;
    _prevMods = cur;
    uint8_t m = [self modsMaskFrom:cur];
    if (diff & NSEventModifierFlagShift) {
        [self.controller fireInputKind:5 a:0x10 b:((cur & NSEventModifierFlagShift) ? 1 : 0) c:m d:0];
    }
    if (diff & NSEventModifierFlagControl) {
        [self.controller fireInputKind:5 a:0x11 b:((cur & NSEventModifierFlagControl) ? 1 : 0) c:m d:0];
    }
    if (diff & NSEventModifierFlagOption) {
        [self.controller fireInputKind:5 a:0x12 b:((cur & NSEventModifierFlagOption) ? 1 : 0) c:m d:0];
    }
    if (diff & NSEventModifierFlagCommand) {
        [self.controller fireInputKind:5 a:0x11 b:((cur & NSEventModifierFlagCommand) ? 1 : 0) c:m d:0];
    }
}

@end

@implementation FastDeskAuxController

- (void)fireInputKind:(uint8_t)kind a:(int32_t)a b:(int32_t)b c:(int32_t)c d:(int32_t)d {
    if (!atomic_load(&_alive) || !_inputCb) return;
    _inputCb(_cbCtx, kind, a, b, c, d);
}

- (void)windowDidBecomeKey:(NSNotification *)notification {
    (void)notification;
    if (_view) [_view updateLocalCursorVisibility];
}

- (void)windowDidResignKey:(NSNotification *)notification {
    (void)notification;
    [_view resetCoreInput];
    if (_view) [_view restoreLocalCursorNow];
}

- (void)windowWillClose:(NSNotification *)notification {
    (void)notification;
    [_view resetCoreInput];
    atomic_store(&_alive, false);
    if (_view) [_view restoreLocalCursorNow];
    bool expected = false;
    if (atomic_compare_exchange_strong(&_closedFired, &expected, true)) {
        if (_closedCb) _closedCb(_cbCtx);
    }
}

- (BOOL)rebuildFormatDescLocked {
    if (_fmtDesc) {
        CFRelease(_fmtDesc);
        _fmtDesc = NULL;
    }
    NSMutableArray<NSData *> *all = [NSMutableArray array];
    if (_isHevc) {
        if (_vpsList.count == 0 || _spsList.count == 0 || _ppsList.count == 0) return NO;
        [all addObjectsFromArray:_vpsList];
        [all addObjectsFromArray:_spsList];
        [all addObjectsFromArray:_ppsList];
    } else {
        if (_spsList.count == 0 || _ppsList.count == 0) return NO;
        [all addObjectsFromArray:_spsList];
        [all addObjectsFromArray:_ppsList];
    }
    const uint8_t **ptrs = (const uint8_t **)malloc(sizeof(uint8_t *) * all.count);
    size_t *sizes = (size_t *)malloc(sizeof(size_t) * all.count);
    for (NSUInteger i = 0; i < all.count; i++) {
        ptrs[i] = (const uint8_t *)all[i].bytes;
        sizes[i] = all[i].length;
    }
    OSStatus st = _isHevc
        ? CMVideoFormatDescriptionCreateFromHEVCParameterSets(kCFAllocatorDefault, all.count, ptrs, sizes, 4, NULL, &_fmtDesc)
        : CMVideoFormatDescriptionCreateFromH264ParameterSets(kCFAllocatorDefault, all.count, ptrs, sizes, 4, &_fmtDesc);
    free(ptrs);
    free(sizes);
    if (st != noErr || !_fmtDesc) return NO;

    CMVideoDimensions dims = CMVideoFormatDescriptionGetDimensions(_fmtDesc);
    if (dims.width > 0 && dims.height > 0) {
        _vidW = (uint32_t)dims.width;
        _vidH = (uint32_t)dims.height;
        uint32_t w = _vidW, h = _vidH;
        FastDeskAuxView *v = _view;
        dispatch_async(dispatch_get_main_queue(), ^{
            v.videoW = w;
            v.videoH = h;
            [v updateLocalCursorVisibility];
        });
    }
    return YES;
}

- (int)submitAnnexB:(const uint8_t *)data len:(size_t)len isIdr:(bool)isIdr ptsUs:(uint64_t)ptsUs {
    if (!atomic_load(&_alive) || !data || len == 0) return 0;
    @autoreleasepool {
        NSMutableArray<NSData *> *sVps = isIdr ? [NSMutableArray array] : nil;
        NSMutableArray<NSData *> *sSps = isIdr ? [NSMutableArray array] : nil;
        NSMutableArray<NSData *> *sPps = isIdr ? [NSMutableArray array] : nil;

        __block size_t cap = len + 128;
        __block uint8_t *mem = (uint8_t *)malloc(cap);
        if (!mem) return 0;
        __block size_t outLen = 0;
        __block bool oom = false;

        bool hevc = _isHevc;
        fd_aux_extract_nals(data, len, ^(const uint8_t *nal, size_t nlen) {
            if (nlen == 0 || oom) return;
            if (hevc && nlen > 1) {
                uint8_t nt = (nal[0] >> 1) & 0x3F;
                if (nt == 32) { if (sVps) [sVps addObject:[NSData dataWithBytes:nal length:nlen]]; return; }
                if (nt == 33) { if (sSps) [sSps addObject:[NSData dataWithBytes:nal length:nlen]]; return; }
                if (nt == 34) { if (sPps) [sPps addObject:[NSData dataWithBytes:nal length:nlen]]; return; }
                if (nt == 35) return;
            } else if (!hevc && nlen > 1) {
                uint8_t nt = nal[0] & 0x1F;
                if (nt == 7) { if (sSps) [sSps addObject:[NSData dataWithBytes:nal length:nlen]]; return; }
                if (nt == 8) { if (sPps) [sPps addObject:[NSData dataWithBytes:nal length:nlen]]; return; }
                if (nt == 9) return;
            }
            if (outLen + 4 + nlen > cap) {
                size_t nc = outLen + 4 + nlen + 4096;
                uint8_t *g = (uint8_t *)realloc(mem, nc);
                if (!g) { oom = true; return; }
                mem = g;
                cap = nc;
            }
            uint32_t be = CFSwapInt32HostToBig((uint32_t)nlen);
            memcpy(mem + outLen, &be, 4);
            memcpy(mem + outLen + 4, nal, nlen);
            outLen += 4 + nlen;
        });

        if (oom || outLen == 0) {
            free(mem);
            return isIdr ? 1 : 0;
        }

        os_unfair_lock_lock(&_lock);
        if (isIdr) {
            BOOL gotPs = (sSps.count > 0 && sPps.count > 0) && (!hevc || sVps.count > 0);
            if (gotPs) {
                BOOL same = (_fmtDesc != NULL) &&
                    (!hevc || [sVps isEqualToArray:_vpsList]) &&
                    [sSps isEqualToArray:_spsList] &&
                    [sPps isEqualToArray:_ppsList];
                if (!same) {
                    _vpsList = sVps;
                    _spsList = sSps;
                    _ppsList = sPps;
                    if (![self rebuildFormatDescLocked]) {
                        os_unfair_lock_unlock(&_lock);
                        free(mem);
                        return 1;
                    }
                }
            }
        }
        CMVideoFormatDescriptionRef fmt = _fmtDesc ? (CMVideoFormatDescriptionRef)CFRetain(_fmtDesc) : NULL;
        AVSampleBufferDisplayLayer *layer = _view.displayLayer;
        os_unfair_lock_unlock(&_lock);

        if (!fmt || !layer) {
            if (fmt) CFRelease(fmt);
            free(mem);
            return 1;
        }

        CMBlockBufferRef bb = NULL;
        OSStatus st = CMBlockBufferCreateWithMemoryBlock(
            kCFAllocatorDefault, mem, outLen, kCFAllocatorMalloc, NULL, 0, outLen, 0, &bb);
        if (st != kCMBlockBufferNoErr || !bb) {
            CFRelease(fmt);
            free(mem);
            return 0;
        }

        CMSampleTimingInfo timing = {
            .duration = kCMTimeInvalid,
            .presentationTimeStamp = CMTimeMake((int64_t)ptsUs, 1000000),
            .decodeTimeStamp = kCMTimeInvalid,
        };
        size_t sampleSz = outLen;
        CMSampleBufferRef sb = NULL;
        st = CMSampleBufferCreateReady(kCFAllocatorDefault, bb, fmt, 1, 1, &timing, 1, &sampleSz, &sb);
        CFRelease(bb);
        CFRelease(fmt);
        if (st != noErr || !sb) return 0;

        CFArrayRef atts = CMSampleBufferGetSampleAttachmentsArray(sb, true);
        if (atts && CFArrayGetCount(atts) > 0) {
            CFMutableDictionaryRef dict = (CFMutableDictionaryRef)CFArrayGetValueAtIndex(atts, 0);
            CFDictionarySetValue(dict, kCMSampleAttachmentKey_DisplayImmediately, kCFBooleanTrue);
            if (!isIdr) {
                CFDictionarySetValue(dict, kCMSampleAttachmentKey_NotSync, kCFBooleanTrue);
            }
        }

        if (layer.status == AVQueuedSampleBufferRenderingStatusFailed) {
            [layer flush];
            CFRelease(sb);
            return 1;
        }
        if (![layer isReadyForMoreMediaData]) {
            for (int r = 0; r < 4 && ![layer isReadyForMoreMediaData]; r++) {
                usleep(500);
            }
        }
        if (![layer isReadyForMoreMediaData]) {
            [layer flush];
            CFRelease(sb);
            return 1;
        }
        [layer enqueueSampleBuffer:sb];
        CFRelease(sb);

        // Update compact HUD badge every 600ms
        uint64_t nowNs = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
        _fpsWinFrames++;
        if (_fpsWinStartNs == 0) _fpsWinStartNs = nowNs;
        if (nowNs - _fpsWinStartNs >= 600000000ULL) {
            double fps = (double)_fpsWinFrames * 1e9 / (double)(nowNs - _fpsWinStartNs);
            _fpsWinStartNs = nowNs;
            _fpsWinFrames = 0;
            uint32_t w = _vidW, h = _vidH;
            NSString *badge = [NSString stringWithFormat:@"%@ · %ux%u · %.0f fps", _titleBase ?: @"副屏", w, h, fps];
            FastDeskAuxView *v = _view;
            dispatch_async(dispatch_get_main_queue(), ^{
                v.hudLabel.stringValue = badge;
            });
        }
        return 0;
    }
}

- (void)closeNow {
    atomic_store(&_alive, false);
    atomic_store(&_closedFired, true);
    NSWindow *w = _window;
    dispatch_async(dispatch_get_main_queue(), ^{
        w.delegate = nil;
        [w orderOut:nil];
        [w close];
    });
    os_unfair_lock_lock(&_lock);
    if (_fmtDesc) {
        CFRelease(_fmtDesc);
        _fmtDesc = NULL;
    }
    os_unfair_lock_unlock(&_lock);
}

- (void)dealloc {
    if (_fmtDesc) {
        CFRelease(_fmtDesc);
        _fmtDesc = NULL;
    }
}

@end

void *fd_mac_aux_open(
    const char *title,
    double win_w,
    double win_h,
    int vid_w,
    int vid_h,
    bool is_hevc,
    FastDeskAuxInputCb input_cb,
    FastDeskAuxClosedCb closed_cb,
    void *ctx
) {
    @autoreleasepool {
        NSString *nsTitle = title ? [NSString stringWithUTF8String:title] : @"FastDesk 辅助屏幕";
        __block FastDeskAuxController *ctrl = nil;
        void (^createBlock)(void) = ^{
            ctrl = [[FastDeskAuxController alloc] init];
            ctrl->_lock = OS_UNFAIR_LOCK_INIT;
            atomic_store(&ctrl->_alive, true);
            atomic_store(&ctrl->_closedFired, false);
            ctrl->_isHevc = is_hevc;
            ctrl->_vidW = (uint32_t)(vid_w > 64 ? vid_w : 1920);
            ctrl->_vidH = (uint32_t)(vid_h > 64 ? vid_h : 1080);
            ctrl->_inputCb = input_cb;
            ctrl->_closedCb = closed_cb;
            ctrl->_cbCtx = ctx;
            ctrl->_titleBase = nsTitle;
            ctrl->_vpsList = [NSMutableArray array];
            ctrl->_spsList = [NSMutableArray array];
            ctrl->_ppsList = [NSMutableArray array];

            // Place on secondary macOS screen if one is connected, otherwise offset neatly on main screen!
            NSArray<NSScreen *> *screens = [NSScreen screens];
            NSScreen *targetScr = (screens.count > 1) ? screens[1] : [NSScreen mainScreen];
            NSRect vis = targetScr ? targetScr.visibleFrame : NSMakeRect(120, 120, 1280, 820);
            double w = win_w > 400 ? win_w : 1120.0;
            double h = win_h > 300 ? win_h : 700.0;
            if (w > vis.size.width * 0.92) w = vis.size.width * 0.92;
            if (h > vis.size.height * 0.92) h = vis.size.height * 0.92;
            double x = vis.origin.x + (vis.size.width - w) * 0.5 + (screens.count > 1 ? 0.0 : 48.0);
            double y = vis.origin.y + (vis.size.height - h) * 0.5 - (screens.count > 1 ? 0.0 : 36.0);

            NSUInteger mask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                              NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable;
            NSWindow *win = [[NSWindow alloc] initWithContentRect:NSMakeRect(x, y, w, h)
                                                        styleMask:mask
                                                          backing:NSBackingStoreBuffered
                                                            defer:NO];
            win.title = nsTitle;
            win.releasedWhenClosed = NO;
            win.backgroundColor = [NSColor colorWithSRGBRed:0.06 green:0.07 blue:0.09 alpha:1.0];
            win.collectionBehavior = NSWindowCollectionBehaviorFullScreenPrimary;
            win.delegate = ctrl;

            FastDeskAuxView *view = [[FastDeskAuxView alloc] initWithFrame:win.contentView.bounds];
            view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
            view.videoW = ctrl->_vidW;
            view.videoH = ctrl->_vidH;
            view.controller = ctrl;
            win.contentView = view;

            ctrl->_window = win;
            ctrl->_view = view;
            win.alphaValue = 0.0;
            [win makeKeyAndOrderFront:nil];
            [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
                ctx.duration = 0.14;
                ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
                win.animator.alphaValue = 1.0;
            }];
            [view setHudVisible:YES animated:YES];
        };

        if ([NSThread isMainThread]) {
            createBlock();
        } else {
            dispatch_sync(dispatch_get_main_queue(), createBlock);
        }
        return (__bridge_retained void *)ctrl;
    }
}

int fd_mac_aux_submit_video(
    void *handle,
    const uint8_t *annexb,
    size_t len,
    bool is_idr,
    uint32_t frame_id,
    uint64_t pts_us
) {
    (void)frame_id;
    if (!handle) return 0;
    FastDeskAuxController *ctrl = (__bridge FastDeskAuxController *)handle;
    return [ctrl submitAnnexB:annexb len:len isIdr:is_idr ptsUs:pts_us];
}

void fd_mac_aux_close(void *handle) {
    if (!handle) return;
    @autoreleasepool {
        FastDeskAuxController *ctrl = (__bridge_transfer FastDeskAuxController *)handle;
        [ctrl closeNow];
    }
}

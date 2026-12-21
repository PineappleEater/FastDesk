#import "stream_glass.h"
#import <QuartzCore/QuartzCore.h>
#import <math.h>

static BOOL fd_glass_available(void) {
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 260000
    if (@available(macOS 26, *)) return YES;
#endif
    return NO;
}

@implementation FDStreamBackdrop {
    NSView *_effect;
    BOOL _hud;
    NSView *_hudShade;
}

- (instancetype)initWithFrame:(NSRect)frame radius:(CGFloat)radius material:(NSVisualEffectMaterial)material {
    if (!(self = [super initWithFrame:frame])) return nil;
    _hud = material == NSVisualEffectMaterialHUDWindow;
    self.wantsLayer = YES;
    if (_hud) self.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 260000
    if (@available(macOS 26, *)) {
        NSGlassEffectView *glass = [[NSGlassEffectView alloc] initWithFrame:self.bounds];
        glass.style = NSGlassEffectViewStyleRegular;
        // HUD lettering is always white, including over a white remote desktop.
        if (_hud) glass.tintColor = [NSColor colorWithWhite:0.05 alpha:0.50];
        _effect = glass;
    }
#endif
    if (!_effect) {
        NSVisualEffectView *legacy = [[NSVisualEffectView alloc] initWithFrame:self.bounds];
        legacy.material = material;
        legacy.blendingMode = _hud ? NSVisualEffectBlendingModeWithinWindow : NSVisualEffectBlendingModeBehindWindow;
        legacy.state = NSVisualEffectStateActive;
        legacy.wantsLayer = YES;
        legacy.layer.masksToBounds = YES;
        _effect = legacy;
    }
    _effect.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [self addSubview:_effect];
    // Keep white HUD text legible even over a bright video frame. Do not
    // darken the controls that use the application's adaptive text colors.
    if (_hud && fd_glass_available()) {
        _hudShade = [[NSView alloc] initWithFrame:self.bounds];
        _hudShade.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        _hudShade.wantsLayer = YES;
        _hudShade.layer.backgroundColor = [NSColor colorWithWhite:0 alpha:0.40].CGColor;
        [self addSubview:_hudShade];
    }
    self.radius = radius;
    [NSWorkspace.sharedWorkspace.notificationCenter addObserver:self
        selector:@selector(updateContrast:) name:NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification object:nil];
    [self updateContrast:nil];
    return self;
}

- (void)dealloc {
    [NSWorkspace.sharedWorkspace.notificationCenter removeObserver:self];
}

- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }

- (void)setRadius:(CGFloat)radius {
    _radius = radius;
    self.layer.cornerRadius = radius;
    _hudShade.layer.cornerRadius = radius;
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 260000
    if (@available(macOS 26, *)) {
        if ([_effect isKindOfClass:NSGlassEffectView.class]) {
            ((NSGlassEffectView *)_effect).cornerRadius = radius;
            return;
        }
    }
#endif
    _effect.layer.cornerRadius = radius;
}

- (void)viewDidChangeEffectiveAppearance {
    [super viewDidChangeEffectiveAppearance];
    [self updateContrast:nil];
}

- (void)updateContrast:(NSNotification *)note {
    (void)note;
    if (!_effect) return;
    NSWorkspace *workspace = NSWorkspace.sharedWorkspace;
    BOOL solid = workspace.accessibilityDisplayShouldReduceTransparency || workspace.accessibilityDisplayShouldIncreaseContrast;
    _effect.hidden = solid;
    _hudShade.hidden = solid;
    BOOL dark = _hud || [[self.effectiveAppearance bestMatchFromAppearancesWithNames:
        @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]] isEqualToString:NSAppearanceNameDarkAqua];
    self.layer.backgroundColor = solid ? [NSColor colorWithWhite:dark ? 0.10 : 1.0 alpha:1].CGColor : nil;
    self.layer.borderWidth = solid ? 1 : 0;
    self.layer.borderColor = [NSColor colorWithWhite:dark ? 1 : 0 alpha:0.55].CGColor;
}
@end

@implementation FDOrbSurfaces {
    FDStreamBackdrop *_plates[FDOrbSurfaceCount];
}

- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }

// A stale layout from before the child window contracted must never leave
// an empty plate on top of the video. Allow for rounding to backing pixels.
- (NSRect)orbViewport:(NSWindow *)orb {
    return [self convertRect:[self.window convertRectFromScreen:orb.frame] fromView:nil];
}

- (void)clipToOrbWindow:(NSWindow *)orb {
    NSRect viewport = NSInsetRect([self orbViewport:orb], -0.5, -0.5);
    for (NSUInteger i = 0; i < FDOrbSurfaceCount; i++) {
        FDStreamBackdrop *plate = _plates[i];
        if (plate && !NSContainsRect(viewport, plate.frame)) plate.hidden = YES;
    }
}

- (uint32_t)updateRects:(const FDOrbRect *)rects
          viewportWidth:(CGFloat)viewportWidth
              orbWindow:(NSWindow *)orb {
    if (!fd_glass_available()) return 0;
    // CSS pixels are not backing pixels. Convert once from the child's
    // top-left origin to AppKit points, including the notch and title inset.
    NSRect target = [self orbViewport:orb];
    NSRect viewport = NSInsetRect(target, -0.5, -0.5);
    CGFloat scale = target.size.width / viewportWidth;
    uint32_t mask = 0;
    for (NSUInteger i = 0; i < FDOrbSurfaceCount; i++) {
        FDOrbRect r = rects[i];
        NSRect box = NSMakeRect(NSMinX(target) + r.left * scale,
                                NSMaxY(target) - (r.top + r.height) * scale,
                                r.width * scale, r.height * scale);
        // A menu may extend beyond a short stream window. Leave the web
        // background intact for that entire menu instead of clipping it.
        if (r.width <= 0 || r.height <= 0 || !NSContainsRect(viewport, box) ||
            !NSContainsRect(self.bounds, box)) {
            _plates[i].hidden = YES;
            continue;
        }
        CGFloat radius = MIN(MAX(0, r.radius * scale), MIN(NSWidth(box), NSHeight(box)) * 0.5);
        FDStreamBackdrop *plate = _plates[i];
        if (!plate) {
            plate = [[FDStreamBackdrop alloc] initWithFrame:box radius:radius material:NSVisualEffectMaterialMenu];
            plate.autoresizingMask = NSViewMinYMargin | NSViewMinXMargin;
            _plates[i] = plate;
            [self addSubview:plate];
        }
        plate.frame = box;
        plate.radius = radius;
        plate.hidden = NO;
        mask |= 1u << i;
    }
    self.hidden = mask == 0;
    return mask;
}
@end

// One continuous material avoids refracting the desktop at the internal
// sidebar and header edges. WebKit owns every drag and button hit target.
@interface FDConsoleSurfaces : NSView
@property(nonatomic, copy) NSArray<FDStreamBackdrop *> *controls;
@end

@implementation FDConsoleSurfaces
- (BOOL)isFlipped { return YES; }
- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }

- (instancetype)initWithFrame:(NSRect)frame {
    if (!(self = [super initWithFrame:frame])) return nil;
    self.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    FDStreamBackdrop *canvas = [[FDStreamBackdrop alloc] initWithFrame:self.bounds radius:0 material:NSVisualEffectMaterialUnderWindowBackground];
    canvas.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [self addSubview:canvas];
    NSMutableArray *controls = [NSMutableArray array];
    for (int i = 2; i < FDConsoleSurfaceCount; i++) {
        FDStreamBackdrop *control = [[FDStreamBackdrop alloc] initWithFrame:NSZeroRect radius:0 material:NSVisualEffectMaterialMenu];
        if (i > 2) control.autoresizingMask = NSViewMinXMargin;
        [self addSubview:control];
        [controls addObject:control];
    }
    _controls = [controls copy];
    return self;
}
@end

uint32_t fastdesk_mac_set_console_glass(void *webview, const FDOrbRect *rects, double width) {
    if (!fd_glass_available() || ![NSThread isMainThread] || !webview || !rects || width <= 0) return 0;
    NSView *web = (__bridge NSView *)webview;
    NSView *parent = web.superview;
    if (!parent || !web.window || NSWidth(web.bounds) <= 0) return 0;
    FDConsoleSurfaces *surfaces = nil;
    for (NSView *view in parent.subviews) {
        if ([view isKindOfClass:FDConsoleSurfaces.class]) {
            surfaces = (FDConsoleSurfaces *)view;
            break;
        }
    }
    if (rects[0].width <= 0 || rects[1].height <= 0) {
        [surfaces removeFromSuperview];
        return 0;
    }
    if (!surfaces) {
        surfaces = [[FDConsoleSurfaces alloc] initWithFrame:web.frame];
        [parent addSubview:surfaces positioned:NSWindowBelow relativeTo:web];
        web.window.opaque = NO;
        web.window.backgroundColor = NSColor.clearColor;
        [web.window invalidateShadow];
    }
    surfaces.frame = web.frame;
    CGFloat scale = NSWidth(web.bounds) / width;
    // The first two reported regions share the same full-window backdrop.
    uint32_t mask = 3;
    for (int i = 2; i < FDConsoleSurfaceCount; i++) {
        FDStreamBackdrop *group = surfaces.controls[i - 2];
        FDOrbRect r = rects[i];
        group.hidden = r.width <= 0 || r.height <= 0;
        if (group.hidden) continue;
        NSRect frame = NSMakeRect(r.left * scale, r.top * scale, r.width * scale, r.height * scale);
        group.frame = frame;
        group.radius = MIN(r.radius * scale, NSHeight(frame) * 0.5);
        mask |= 1u << i;
    }
    return mask;
}

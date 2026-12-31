#import "fastdesk_mac_internal.h"
#import "stream_glass.h"
#import <QuartzCore/QuartzCore.h>
#import <mach/mach_time.h>
#import <objc/runtime.h>
#import <os/lock.h>

static const CGFloat kTopBarHeight = 38.0;
static const CGFloat kBarReveal = 28.0;
static const CGFloat kBarHold = 92.0;
static NSString *const kBarPinKey = @"FastDeskFullscreenBarPinned";
static _Atomic bool g_fd_hide_local_cursor = true;
static _Atomic int32_t g_fd_display_filter_mode = 0;
static _Atomic float g_fd_display_filter_strength = 0.65f;
static const void *kFastDeskOrbWindowKey = &kFastDeskOrbWindowKey;
static NSString *const kFastDeskHideLocalCursorNotification = @"FastDeskHideLocalCursorDidChange";

bool fd_mac_get_hide_local_cursor_global(void) {
    return atomic_load(&g_fd_hide_local_cursor);
}

static NSCursor *fd_clear_cursor(void) {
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

static void fd_patch_accepts_first_mouse_for_class(Class cls) {
    if (!cls) return;
    static NSMutableSet<NSString *> *patchedClasses = nil;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        patchedClasses = [NSMutableSet set];
    });
    NSString *clsName = NSStringFromClass(cls);
    if (!clsName || [patchedClasses containsObject:clsName]) return;
    [patchedClasses addObject:clsName];

    SEL sel = @selector(acceptsFirstMouse:);
    Method m = class_getInstanceMethod(cls, sel);
    if (!m) return;
    BOOL (*origImp)(id, SEL, NSEvent *) = (BOOL (*)(id, SEL, NSEvent *))method_getImplementation(m);
    const char *types = method_getTypeEncoding(m);
    IMP newImp = imp_implementationWithBlock(^BOOL(NSView *selfView, NSEvent *ev) {
        NSWindow *w = selfView.window;
        if (w && objc_getAssociatedObject(w, kFastDeskOrbWindowKey) != nil) {
            return YES;
        }
        return origImp ? origImp(selfView, sel, ev) : NO;
    });
    if (!class_addMethod(cls, sel, newImp, types)) {
        method_setImplementation(m, newImp);
    }
}

static void fd_patch_view_hierarchy_first_mouse(NSView *view) {
    if (!view) return;
    fd_patch_accepts_first_mouse_for_class([view class]);
    for (NSView *sub in view.subviews) {
        fd_patch_view_hierarchy_first_mouse(sub);
    }
}

static void fd_ensure_orb_accepts_first_mouse(NSWindow *orb) {
    if (!orb) return;
    objc_setAssociatedObject(orb, kFastDeskOrbWindowKey, @YES, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    fd_patch_view_hierarchy_first_mouse(orb.contentView);
}

@interface FastDeskTopBarBgView : NSView {
    NSView *_bottomBorder;
}
- (void)applyDarkMode:(BOOL)isDark;
@end

@implementation FastDeskTopBarBgView
- (instancetype)initWithFrame:(NSRect)frameRect {
    self = [super initWithFrame:frameRect];
    if (self) {
        FDStreamBackdrop *glass = [[FDStreamBackdrop alloc] initWithFrame:self.bounds
            radius:0 material:NSVisualEffectMaterialHeaderView];
        glass.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        [self addSubview:glass];
        self.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin;
        _bottomBorder = [[NSView alloc] initWithFrame:NSMakeRect(0.0, 0.0, frameRect.size.width, 1.0)];
        _bottomBorder.wantsLayer = YES;
        _bottomBorder.autoresizingMask = NSViewWidthSizable | NSViewMaxYMargin;
        [self addSubview:_bottomBorder];
        [self applyDarkMode:NO];
    }
    return self;
}
- (BOOL)mouseDownCanMoveWindow { return YES; }
- (void)applyDarkMode:(BOOL)isDark {
    if (!_bottomBorder.layer) {
        _bottomBorder.wantsLayer = YES;
    }
    _bottomBorder.layer.backgroundColor = isDark
        ? [NSColor colorWithRed:1.0 green:1.0 blue:1.0 alpha:0.09].CGColor
        : [NSColor colorWithRed:0.059 green:0.090 blue:0.165 alpha:0.08].CGColor;
}
@end

@interface FastDeskStreamWindow : NSWindow
@property (nonatomic) BOOL backgroundProbeMode;
@end
@implementation FastDeskStreamWindow
- (BOOL)canBecomeKeyWindow { return !self.backgroundProbeMode; }
- (BOOL)canBecomeMainWindow { return !self.backgroundProbeMode; }
- (NSRect)constrainFrameRect:(NSRect)frameRect toScreen:(NSScreen *)screen {
    if ((self.styleMask & NSWindowStyleMaskBorderless) != 0) {
        return frameRect;
    }
    return [super constrainFrameRect:frameRect toScreen:screen];
}
@end

static BOOL fd_is_background_accessory_mode(void) {
    const char *env = getenv("FASTDESK_PROBE_ACCESSORY");
    if (env && env[0] == '1') return YES;
    return ([NSApp activationPolicy] == NSApplicationActivationPolicyAccessory);
}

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
        case 0x72: return 0x2D; // Insert / Help
        case 0x41: return 0x6E; // Numpad .
        case 0x43: return 0x6A; // Numpad *
        case 0x45: return 0x6B; // Numpad +
        case 0x47: return 0x90; // Num Lock / Clear
        case 0x4B: return 0x6F; // Numpad /
        case 0x4C: return 0x0D; // Numpad Enter
        case 0x4E: return 0x6D; // Numpad -
        case 0x52: return 0x60; // Numpad 0
        case 0x53: return 0x61; // Numpad 1
        case 0x54: return 0x62; // Numpad 2
        case 0x55: return 0x63; // Numpad 3
        case 0x56: return 0x64; // Numpad 4
        case 0x57: return 0x65; // Numpad 5
        case 0x58: return 0x66; // Numpad 6
        case 0x59: return 0x67; // Numpad 7
        case 0x5B: return 0x68; // Numpad 8
        case 0x5C: return 0x69; // Numpad 9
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
"}\n"
"struct VideoUniforms {\n"
"    float4 dstRect;\n"
"    int colorMatrix;\n"
"    int fullRange;\n"
"    int is10Bit;\n"
"    int filterMode;\n"
"    float filterStrength;\n"
"    float texelW;\n"
"    float texelH;\n"
"    float pad1;\n"
"};\n"
"constant constexpr sampler kVidSampler(filter::linear, mag_filter::linear, min_filter::linear, address::clamp_to_edge);\n"
"static inline float3 fd_rgb_to_hsl(float3 c) {\n"
"    float mx = max(c.r, max(c.g, c.b));\n"
"    float mn = min(c.r, min(c.g, c.b));\n"
"    float l = (mx + mn) * 0.5;\n"
"    float d = mx - mn;\n"
"    if (d < 1e-5) return float3(0.0, 0.0, l);\n"
"    float s = (l > 0.5) ? (d / max(1e-5, 2.0 - mx - mn)) : (d / max(1e-5, mx + mn));\n"
"    float h;\n"
"    if (mx == c.r) {\n"
"        h = (c.g - c.b) / d + ((c.g < c.b) ? 6.0 : 0.0);\n"
"    } else if (mx == c.g) {\n"
"        h = (c.b - c.r) / d + 2.0;\n"
"    } else {\n"
"        h = (c.r - c.g) / d + 4.0;\n"
"    }\n"
"    return float3(h / 6.0, s, l);\n"
"}\n"
"static inline float fd_hue2rgb(float p, float q, float t) {\n"
"    if (t < 0.0) t += 1.0;\n"
"    if (t > 1.0) t -= 1.0;\n"
"    if (t < (1.0 / 6.0)) return p + (q - p) * 6.0 * t;\n"
"    if (t < 0.5) return q;\n"
"    if (t < (2.0 / 3.0)) return p + (q - p) * ((2.0 / 3.0) - t) * 6.0;\n"
"    return p;\n"
"}\n"
"static inline float3 fd_hsl_to_rgb(float3 hsl) {\n"
"    float h = hsl.x, s = hsl.y, l = hsl.z;\n"
"    if (s < 1e-5) return float3(l);\n"
"    float q = (l < 0.5) ? (l * (1.0 + s)) : (l + s - l * s);\n"
"    float p = 2.0 * l - q;\n"
"    return float3(\n"
"        fd_hue2rgb(p, q, h + 1.0 / 3.0),\n"
"        fd_hue2rgb(p, q, h),\n"
"        fd_hue2rgb(p, q, h - 1.0 / 3.0)\n"
"    );\n"
"}\n"
"static inline float3 fd_apply_color_filter(float3 rgb, int mode, float strength) {\n"
"    float s = clamp(strength, 0.0, 1.0);\n"
"    if (mode == 2) {\n"
"        // Night Warm: Planckian warm shift + gentle glaring-white soft-knee compression\n"
"        float3 warmGain = mix(float3(1.0), float3(1.0, 0.895, 0.72), s);\n"
"        rgb *= warmGain;\n"
"        float glare = mix(1.0, 0.87, s);\n"
"        rgb = rgb * glare / (1.0 - (1.0 - glare) * 0.25 * (1.0 - rgb));\n"
"    } else if (mode == 3) {\n"
"        // Smart Dark: hue-preserving luminance inversion for bright docs/PDF/MATLAB\n"
"        float3 hsl = fd_rgb_to_hsl(rgb);\n"
"        float invL = 1.0 - hsl.z;\n"
"        float blackFloor = mix(0.145, 0.065, s);\n"
"        float whiteCeil = mix(0.86, 0.94, s);\n"
"        float mappedL = mix(blackFloor, whiteCeil, pow(clamp(invL, 0.0, 1.0), mix(1.06, 0.94, s)));\n"
"        float mappedS = hsl.y * mix(0.96, 0.88, s);\n"
"        rgb = fd_hsl_to_rgb(float3(hsl.x, mappedS, mappedL));\n"
"    } else if (mode == 4) {\n"
"        // Vivid & Shadow Boost: Black Stabilizer shadow lift + smart vibrance for sRGB->P3\n"
"        float luma = dot(rgb, float3(0.2126, 0.7152, 0.0722));\n"
"        float inv = 1.0 - luma;\n"
"        float lift = inv * inv * (0.28 * s);\n"
"        rgb = saturate(rgb + lift * (0.35 + 0.65 * rgb));\n"
"        float mx = max(rgb.r, max(rgb.g, rgb.b));\n"
"        float mn = min(rgb.r, min(rgb.g, rgb.b));\n"
"        float sat = (mx > 1e-4) ? ((mx - mn) / mx) : 0.0;\n"
"        float vib = (1.0 - sat) * (0.42 * s);\n"
"        float l2 = dot(rgb, float3(0.2126, 0.7152, 0.0722));\n"
"        rgb = saturate(mix(float3(l2), rgb, 1.0 + vib));\n"
"    } else if (mode == 5) {\n"
"        // E-Ink Paper Reading: soothing warm monochrome + gentle text S-curve contrast\n"
"        float luma = dot(rgb, float3(0.2126, 0.7152, 0.0722));\n"
"        float contrastL = mix(luma, smoothstep(0.03, 0.97, luma), 0.35 * s);\n"
"        float3 base = mix(rgb, float3(contrastL), clamp(0.45 + 0.55 * s, 0.0, 1.0));\n"
"        float3 paper = mix(float3(1.0), float3(0.96, 0.935, 0.885), s);\n"
"        rgb = base * paper;\n"
"    }\n"
"    return saturate(rgb);\n"
"}\n"
"fragment float4 fs_video_biplanar(VOut in [[stage_in]],\n"
"                                  constant VideoUniforms &vu [[buffer(0)]],\n"
"                                  texture2d<float> texY [[texture(0)]],\n"
"                                  texture2d<float> texUV [[texture(1)]]) {\n"
"    if (in.uv.x < vu.dstRect.x || in.uv.x > vu.dstRect.z || in.uv.y < vu.dstRect.y || in.uv.y > vu.dstRect.w) {\n"
"        return float4(0.043, 0.051, 0.067, 1.0);\n"
"    }\n"
"    float2 vidUv = float2(\n"
"        (in.uv.x - vu.dstRect.x) / max(1e-5, vu.dstRect.z - vu.dstRect.x),\n"
"        (in.uv.y - vu.dstRect.y) / max(1e-5, vu.dstRect.w - vu.dstRect.y)\n"
"    );\n"
"    float y = texY.sample(kVidSampler, vidUv).r;\n"
"    if (vu.filterMode == 1 && vu.filterStrength > 0.01 && vu.texelW > 0.0 && vu.texelH > 0.0) {\n"
"        // 5-tap AMD FidelityFX CAS on luma plane (zero chroma fringing on ClearType/CJK text)\n"
"        float yT = texY.sample(kVidSampler, vidUv + float2(0.0, -vu.texelH)).r;\n"
"        float yB = texY.sample(kVidSampler, vidUv + float2(0.0,  vu.texelH)).r;\n"
"        float yL = texY.sample(kVidSampler, vidUv + float2(-vu.texelW, 0.0)).r;\n"
"        float yR = texY.sample(kVidSampler, vidUv + float2( vu.texelW, 0.0)).r;\n"
"        float mn = min(min(min(yT, yB), min(yL, yR)), y);\n"
"        float mx = max(max(max(yT, yB), max(yL, yR)), y);\n"
"        float amp = sqrt(clamp(min(mn, 1.0 - mx) / max(mx, 1e-4), 0.0, 1.0));\n"
"        float w = amp * mix(-0.11, -0.20, clamp(vu.filterStrength, 0.0, 1.0));\n"
"        y = saturate((y + (yT + yB + yL + yR) * w) / (1.0 + 4.0 * w));\n"
"    }\n"
"    float2 uv = texUV.sample(kVidSampler, vidUv).rg;\n"
"    float mid = (vu.is10Bit != 0) ? (512.0 / 1023.0) : (128.0 / 255.0);\n"
"    float cb = uv.x - mid;\n"
"    float cr = uv.y - mid;\n"
"    if (vu.fullRange == 0) {\n"
"        y = (y - (16.0 / 255.0)) * (255.0 / 219.0);\n"
"        cb *= (255.0 / 224.0);\n"
"        cr *= (255.0 / 224.0);\n"
"    }\n"
"    float r, g, b;\n"
"    if (vu.colorMatrix == 1) {\n"
"        r = y + 1.402000 * cr;\n"
"        g = y - 0.344136 * cb - 0.714136 * cr;\n"
"        b = y + 1.772000 * cb;\n"
"    } else {\n"
"        r = y + 1.574800 * cr;\n"
"        g = y - 0.187324 * cb - 0.468124 * cr;\n"
"        b = y + 1.855600 * cb;\n"
"    }\n"
"    float3 rgb = saturate(float3(r, g, b));\n"
"    if (vu.filterMode >= 2) {\n"
"        rgb = fd_apply_color_filter(rgb, vu.filterMode, vu.filterStrength);\n"
"    }\n"
"    return float4(rgb, 1.0);\n"
"}\n"
"fragment float4 fs_video_bgra(VOut in [[stage_in]],\n"
"                              constant VideoUniforms &vu [[buffer(0)]],\n"
"                              texture2d<float> texRgb [[texture(0)]]) {\n"
"    if (in.uv.x < vu.dstRect.x || in.uv.x > vu.dstRect.z || in.uv.y < vu.dstRect.y || in.uv.y > vu.dstRect.w) {\n"
"        return float4(0.043, 0.051, 0.067, 1.0);\n"
"    }\n"
"    float2 vidUv = float2(\n"
"        (in.uv.x - vu.dstRect.x) / max(1e-5, vu.dstRect.z - vu.dstRect.x),\n"
"        (in.uv.y - vu.dstRect.y) / max(1e-5, vu.dstRect.w - vu.dstRect.y)\n"
"    );\n"
"    float3 rgb = texRgb.sample(kVidSampler, vidUv).rgb;\n"
"    if (vu.filterMode == 1 && vu.filterStrength > 0.01 && vu.texelW > 0.0 && vu.texelH > 0.0) {\n"
"        float3 cT = texRgb.sample(kVidSampler, vidUv + float2(0.0, -vu.texelH)).rgb;\n"
"        float3 cB = texRgb.sample(kVidSampler, vidUv + float2(0.0,  vu.texelH)).rgb;\n"
"        float3 cL = texRgb.sample(kVidSampler, vidUv + float2(-vu.texelW, 0.0)).rgb;\n"
"        float3 cR = texRgb.sample(kVidSampler, vidUv + float2( vu.texelW, 0.0)).rgb;\n"
"        float3 mn = min(min(min(cT, cB), min(cL, cR)), rgb);\n"
"        float3 mx = max(max(max(cT, cB), max(cL, cR)), rgb);\n"
"        float3 amp = sqrt(clamp(min(mn, 1.0 - mx) / max(mx, float3(1e-4)), 0.0, 1.0));\n"
"        float3 w = amp * mix(-0.11, -0.20, clamp(vu.filterStrength, 0.0, 1.0));\n"
"        rgb = saturate((rgb + (cT + cB + cL + cR) * w) / (1.0 + 4.0 * w));\n"
"    } else if (vu.filterMode >= 2) {\n"
"        rgb = fd_apply_color_filter(rgb, vu.filterMode, vu.filterStrength);\n"
"    }\n"
"    return float4(rgb, 1.0);\n"
"}\n";

typedef struct {
    float dstRect[4];
    int32_t colorMatrix;
    int32_t fullRange;
    int32_t is10Bit;
    int32_t filterMode;
    float filterStrength;
    float texelW;
    float texelH;
    float pad1;
} VideoUniforms;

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

@interface FastDeskHudBox : FDStreamBackdrop
@end
@implementation FastDeskHudBox
- (BOOL)isFlipped { return YES; }
- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }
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
@class FastDeskMetalView;

@interface FDDisplayLinkProxy : NSObject
@property (nonatomic, weak) FastDeskMetalView *view;
- (void)onTick:(id)sender;
@end

@interface FastDeskMetalView : NSView <FastDeskVideoTarget> {
@public
    id<MTLDevice> _device;
    id<MTLCommandQueue> _queue;
    id<MTLRenderPipelineState> _pipeline;
    id<MTLRenderPipelineState> _vidBiplanarPipeline;
    id<MTLRenderPipelineState> _vidBgraPipeline;
    CVMetalTextureCacheRef _texCache;
    CAMetalLayer *_metalLayer;
    FastDeskPassThroughView *_videoView;
    AVSampleBufferDisplayLayer *_videoLayer;
    CVDisplayLinkRef _displayLink;
    id _caDisplayLink;
    FDDisplayLinkProxy *_caProxy;
    NSThread *_dlThread;
    CFRunLoopRef _dlRunLoop;
    CGDirectDisplayID _dlDisplayId;
    _Atomic uint64_t _dlGen;
    _Atomic bool _dlAlive;
    _Atomic bool _windowAttached;
    os_unfair_lock _geomLock;
    NSRect _cachedBounds;
    NSRect _cachedVideoRect;
    os_unfair_lock _vidLock;
    CVPixelBufferRef _vidRing[4];
    int _vidHead;
    int _vidCount;
    CVPixelBufferRef _currentPB;
    int _consecQ2;
    _Atomic bool _metalVideoActive;
    _Atomic bool _forceRedraw;
    _Atomic uint64_t _lastPresentNs;
    double _presentDts[120];
    int _presentDtCount;
    int _presentDtWrite;
    uint64_t _metalWinTick;
    int _metalWinFrames;
    _Atomic double _metalFps;
    _Atomic double _metalFrameMs;
    _Atomic double _frameTimeP99Ms;
    _Atomic double _fps1PctLow;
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
    _Atomic bool _lockedRelative;
    _Atomic bool _hideLocalCursor;
    BOOL _localCursorHiddenActive;
    BOOL _cursorCaptured;
    BOOL _hudTargetVisible;
    uint64_t _hudFadeGen;
    double _scrollAccumY;
    double _scrollAccumX;
    _Atomic int _scaleMode; // 0=fit, 1=actual, 2=fill
    _Atomic int32_t _filterMode; // 0=off, 1=CAS, 2=night_warm, 3=smart_dark, 4=vivid_shadow, 5=eink
    _Atomic float _filterStrength;
    _Atomic uint32_t _videoW;
    _Atomic uint32_t _videoH;
    _Atomic uint32_t _drawableW;
    _Atomic uint32_t _drawableH;
    NSEventModifierFlags _lastModFlags;
    NSEventModifierFlags _remoteModFlags;
    FastDeskKeyCallback _keyCb;
    void *_cbCtx;
    __weak FastDeskWindowController *_controller;
    NSTrackingArea *_trackingArea;
    FastDeskHudBox *_hudBox;
    NSView *_hudDot;
    NSTextField *_hudClockLbl;
    NSTextField *_hudLineProto;
    NSTextField *_hudLineFps;
    NSTextField *_hudLineBw;
    NSTextField *_hudLineLat;
    NSTextField *_hudLineCodec;
    NSTextField *_hudLineRes;
    NSTimer *_hudTimer;
}
- (void)renderFrame;
- (void)renderVideoVSync;
- (void)onDisplayLinkTick:(id)sender;
- (void)startOrSyncDisplayLink;
- (void)stopDisplayLink;
- (void)refreshCachedGeometry;
- (void)applyVideoScaleLayout;
- (void)setHudVisible:(BOOL)visible targetAlpha:(CGFloat)alpha animated:(BOOL)animated;
- (void)updateLocalCursorVisibility;
- (void)restoreLocalCursorNow;
- (void)releaseRemoteModifiers;
@end

@interface FastDeskWindowController : NSObject <NSWindowDelegate> {
@public
    NSWindow *_streamWindow;
    FastDeskTopBarBgView *_topBarBgView;
    FastDeskMetalView *_metalView;
    __weak NSWindow *_orbWindow;
    FDOrbSurfaces *_orbSurfaces;
    os_unfair_lock _statsLock;
    CGFloat _overlayHeight;
    BOOL _menuExpanded;
    BOOL _tooltipExpanded;
    _Atomic bool _isFullScreen;
    _Atomic bool _fsPinTopBar;
    BOOL _fsTopBarVisible;
    BOOL _topbarHovered;
    _Atomic bool _alwaysOnTop;
    _Atomic bool _miniMode;
    BOOL _pendingMiniAfterFsExit;
    BOOL _pendingMiniSync;
    BOOL _morphingFrame;
    BOOL _closingAnimated;
    BOOL _orbAttached;
    BOOL _isDragging;
    BOOL _topbarDragging;
    BOOL _nativeDragging;
    BOOL _isLiveResizing;
    BOOL _spaceTransitioning;
    BOOL _backgroundProbeMode;
    BOOL _observersRegistered;
    uint64_t _morphGeneration;
    _Atomic bool _closeRequested;
    NSRect _savedNormalFrame;
    NSRect _savedWindowedFrame;
    NSTimer *_fsHideTimer;
    NSTimer *_orbHideOrderTimer;
    NSTimer *_dragSettleTimer;
    NSTimer *_spaceSettleTimer;
    NSTimer *_presentationTimer;
    BOOL _orbShownState;
    uint64_t _orbFadeGen;
    BOOL _hasNotifiedOrbState;
    BOOL _lastNotifiedFs;
    BOOL _lastNotifiedVis;
    FastDeskOrbStateCallback _orbStateCb;
    void *_orbStateCtx;
    int _themeMode; // 0=system, 1=light, 2=dark
    _Atomic bool _active;
    FastDeskClosedCallback _closedCb;
    void *_cbCtx;
    // HUD metadata & prefs stored on controller under _statsLock so updates before _metalView mounts are never dropped
    char _hudRouteLabel[96];
    uint32_t _hudTargetBitrateKbps;
    uint32_t _hudFallbackRttMs;
    bool _hudIsRelay;
    bool _hudVisible;
    float _hudOpacity;
}
- (void)registerSystemObservers;
- (void)unregisterSystemObservers;
- (void)cancelAllTimers;
- (void)cancelOrbHideOrderTimer;
- (void)notifyOrbStateFullscreen:(BOOL)isFs visible:(BOOL)visible force:(BOOL)force;
- (void)schedulePresentationOptionsSync:(NSTimeInterval)delay;
- (void)applyPresentationOptionsNow;
- (NSRect)computeOrbFrame;
- (void)attachOrbWindowIfNeeded;
- (void)detachOrbWindowForTransition:(BOOL)orderOut;
- (void)releaseOrbWindow;
- (void)setTopbarDragging:(BOOL)dragging;
- (void)armDragSettleWatchdog:(NSTimeInterval)delay;
- (void)finishDragTransition;
- (void)applyDeferredMiniResizeIfNeeded;
- (void)layoutViews;
- (void)onPointerPosInBounds:(NSPoint)pt bounds:(NSRect)b;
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
        [view onDisplayLinkTick:nil];
    }
    return kCVReturnSuccess;
}

typedef struct {
    bool supported;
    bool biplanar;
    MTLPixelFormat plane0Fmt;
    MTLPixelFormat plane1Fmt;
    int32_t fullRange;
    int32_t is10Bit;
} FdPixelFmtDesc;

static FdPixelFmtDesc fd_describe_pixel_format(OSType pfmt) {
    FdPixelFmtDesc d = { false, false, MTLPixelFormatInvalid, MTLPixelFormatInvalid, 1, 0 };
    switch (pfmt) {
        case kCVPixelFormatType_420YpCbCr8BiPlanarFullRange:
        case kCVPixelFormatType_444YpCbCr8BiPlanarFullRange:
            d.supported = true; d.biplanar = true;
            d.plane0Fmt = MTLPixelFormatR8Unorm; d.plane1Fmt = MTLPixelFormatRG8Unorm;
            d.fullRange = 1; d.is10Bit = 0; break;
        case kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange:
        case kCVPixelFormatType_444YpCbCr8BiPlanarVideoRange:
            d.supported = true; d.biplanar = true;
            d.plane0Fmt = MTLPixelFormatR8Unorm; d.plane1Fmt = MTLPixelFormatRG8Unorm;
            d.fullRange = 0; d.is10Bit = 0; break;
        case kCVPixelFormatType_420YpCbCr10BiPlanarFullRange:
        case kCVPixelFormatType_444YpCbCr10BiPlanarFullRange:
            d.supported = true; d.biplanar = true;
            d.plane0Fmt = MTLPixelFormatR16Unorm; d.plane1Fmt = MTLPixelFormatRG16Unorm;
            d.fullRange = 1; d.is10Bit = 1; break;
        case kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange:
        case kCVPixelFormatType_444YpCbCr10BiPlanarVideoRange:
            d.supported = true; d.biplanar = true;
            d.plane0Fmt = MTLPixelFormatR16Unorm; d.plane1Fmt = MTLPixelFormatRG16Unorm;
            d.fullRange = 0; d.is10Bit = 1; break;
        case kCVPixelFormatType_32BGRA:
            d.supported = true; d.biplanar = false;
            d.plane0Fmt = MTLPixelFormatBGRA8Unorm; d.is10Bit = 0; break;
        case kCVPixelFormatType_ARGB2101010LEPacked:
            d.supported = true; d.biplanar = false;
            d.plane0Fmt = MTLPixelFormatBGR10A2Unorm; d.is10Bit = 1; break;
        default: break;
    }
    return d;
}

static bool fd_encode_pixel_buffer_to_texture(id<MTLCommandQueue> queue,
                                              CVMetalTextureCacheRef texCache,
                                              id<MTLRenderPipelineState> biplanarPso,
                                              id<MTLRenderPipelineState> bgraPso,
                                              CVPixelBufferRef pb,
                                              id<MTLTexture> targetTex,
                                              VideoUniforms uniforms,
                                              id<CAMetalDrawable> optionalDrawable) {
    if (!queue || !texCache || !pb || !targetTex) return false;
    FdPixelFmtDesc fdesc = fd_describe_pixel_format(CVPixelBufferGetPixelFormatType(pb));
    if (!fdesc.supported) return false;
    uniforms.fullRange = fdesc.fullRange;
    uniforms.is10Bit = fdesc.is10Bit;
    CFTypeRef matAttr = CVBufferCopyAttachment(pb, kCVImageBufferYCbCrMatrixKey, NULL);
    uniforms.colorMatrix = (matAttr && CFEqual(matAttr, kCVImageBufferYCbCrMatrix_ITU_R_601_4)) ? 1 : 0;
    if (matAttr) CFRelease(matAttr);

    CVMetalTextureRef cvTex0 = NULL;
    CVMetalTextureRef cvTex1 = NULL;
    size_t w0 = CVPixelBufferGetWidthOfPlane(pb, 0);
    size_t h0 = CVPixelBufferGetHeightOfPlane(pb, 0);
    if (w0 == 0 || h0 == 0) {
        w0 = CVPixelBufferGetWidth(pb);
        h0 = CVPixelBufferGetHeight(pb);
    }
    uniforms.texelW = (w0 > 0) ? (1.0f / (float)w0) : 0.0f;
    uniforms.texelH = (h0 > 0) ? (1.0f / (float)h0) : 0.0f;
    if (CVMetalTextureCacheCreateTextureFromImage(kCFAllocatorDefault, texCache, pb, NULL,
                                                  fdesc.plane0Fmt, w0, h0, 0, &cvTex0) != kCVReturnSuccess || !cvTex0) {
        return false;
    }
    id<MTLTexture> tex0 = CVMetalTextureGetTexture(cvTex0);
    id<MTLTexture> tex1 = nil;
    if (fdesc.biplanar) {
        size_t w1 = CVPixelBufferGetWidthOfPlane(pb, 1);
        size_t h1 = CVPixelBufferGetHeightOfPlane(pb, 1);
        if (CVMetalTextureCacheCreateTextureFromImage(kCFAllocatorDefault, texCache, pb, NULL,
                                                      fdesc.plane1Fmt, w1, h1, 1, &cvTex1) != kCVReturnSuccess || !cvTex1) {
            CFRelease(cvTex0);
            return false;
        }
        tex1 = CVMetalTextureGetTexture(cvTex1);
        if (!biplanarPso || !tex0 || !tex1) {
            CFRelease(cvTex0);
            CFRelease(cvTex1);
            return false;
        }
    } else if (!bgraPso || !tex0) {
        CFRelease(cvTex0);
        return false;
    }

    MTLRenderPassDescriptor *rpd = [MTLRenderPassDescriptor renderPassDescriptor];
    rpd.colorAttachments[0].texture = targetTex;
    rpd.colorAttachments[0].loadAction = MTLLoadActionDontCare;
    rpd.colorAttachments[0].storeAction = MTLStoreActionStore;

    id<MTLCommandBuffer> cb = [queue commandBuffer];
    id<MTLRenderCommandEncoder> enc = [cb renderCommandEncoderWithDescriptor:rpd];
    if (fdesc.biplanar) {
        [enc setRenderPipelineState:biplanarPso];
        [enc setFragmentTexture:tex0 atIndex:0];
        [enc setFragmentTexture:tex1 atIndex:1];
    } else {
        [enc setRenderPipelineState:bgraPso];
        [enc setFragmentTexture:tex0 atIndex:0];
    }
    [enc setFragmentBytes:&uniforms length:sizeof(uniforms) atIndex:0];
    [enc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    [enc endEncoding];

    CVPixelBufferRetain(pb);
    [cb addCompletedHandler:^(__unused id<MTLCommandBuffer> buf) {
        if (cvTex0) CFRelease(cvTex0);
        if (cvTex1) CFRelease(cvTex1);
        CVPixelBufferRelease(pb);
    }];
    if (optionalDrawable) {
        [cb presentDrawable:optionalDrawable];
    }
    [cb commit];
    if (!optionalDrawable) {
        [cb waitUntilCompleted];
    }
    return true;
}

@implementation FDDisplayLinkProxy
- (void)onTick:(id)sender {
    FastDeskMetalView *v = self.view;
    if (v) {
        [v onDisplayLinkTick:sender];
    }
}
@end

@implementation FastDeskMetalView

+ (Class)layerClass { return [CAMetalLayer class]; }
- (CALayer *)makeBackingLayer { return [CAMetalLayer layer]; }
- (BOOL)wantsUpdateLayer { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)mouseDownCanMoveWindow { return NO; }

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
    atomic_store(&_forceRedraw, true);
    [self refreshCachedGeometry];
    [self updateLocalCursorVisibility];
}

- (void)setLiveVideoActive:(BOOL)active width:(uint32_t)w height:(uint32_t)h {
    fd_run_on_main(^{
        atomic_store(&self->_liveVideo, active ? true : false);
        atomic_store(&self->_videoW, w);
        atomic_store(&self->_videoH, h);
        BOOL metalActive = atomic_load(&self->_metalVideoActive);
        BOOL wasHidden = self->_videoView.hidden;
        self->_videoView.hidden = (!active || metalActive);
        [self applyVideoScaleLayout];
        if (!metalActive && active && wasHidden && self->_videoView.layer) {
            CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
            fade.fromValue = @(0.0);
            fade.toValue = @(1.0);
            fade.duration = 0.11;
            fade.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            [self->_videoView.layer addAnimation:fade forKey:@"fdFirstFrameFade"];
        }
        [self refreshCachedGeometry];
    });
}

- (void)resetMetalVideoQueue {
    os_unfair_lock_lock(&_vidLock);
    while (_vidCount > 0) {
        CVPixelBufferRef pb = _vidRing[_vidHead];
        _vidRing[_vidHead] = NULL;
        _vidHead = (_vidHead + 1) % 4;
        _vidCount--;
        if (pb) CVPixelBufferRelease(pb);
    }
    if (_currentPB) {
        CVPixelBufferRelease(_currentPB);
        _currentPB = NULL;
    }
    _consecQ2 = 0;
    atomic_store(&_lastPresentNs, 0);
    _presentDtCount = 0;
    _presentDtWrite = 0;
    _metalWinFrames = 0;
    _metalWinTick = mach_absolute_time();
    os_unfair_lock_unlock(&_vidLock);
    atomic_store(&_metalVideoActive, false);
    atomic_store(&_forceRedraw, false);
    atomic_store(&_metalFps, 0.0);
    atomic_store(&_metalFrameMs, 0.0);
    atomic_store(&_frameTimeP99Ms, 0.0);
    atomic_store(&_fps1PctLow, 0.0);
}

- (BOOL)enqueueDecodedPixelBuffer:(CVPixelBufferRef)pb frameId:(uint32_t)frameId ptsUs:(uint64_t)ptsUs {
    (void)frameId; (void)ptsUs;
    if (!pb || !_texCache || !_vidBiplanarPipeline || !_vidBgraPipeline) return NO;
    FdPixelFmtDesc fd = fd_describe_pixel_format(CVPixelBufferGetPixelFormatType(pb));
    if (!fd.supported) return NO;

    os_unfair_lock_lock(&_vidLock);
    if (!atomic_load(&_dlAlive)) {
        os_unfair_lock_unlock(&_vidLock);
        return NO;
    }
    CVPixelBufferRetain(pb);
    if (_vidCount >= 3) {
        CVPixelBufferRef oldest = _vidRing[_vidHead];
        _vidRing[_vidHead] = NULL;
        _vidHead = (_vidHead + 1) % 4;
        _vidCount--;
        if (oldest) CVPixelBufferRelease(oldest);
    }
    int tail = (_vidHead + _vidCount) % 4;
    _vidRing[tail] = pb;
    _vidCount++;
    os_unfair_lock_unlock(&_vidLock);

    bool prevMetal = atomic_exchange(&_metalVideoActive, true);
    if (!prevMetal) {
        fd_run_on_main(^{
            if (self->_videoView) self->_videoView.hidden = YES;
        });
    }
    return YES;
}

- (void)getMetalPacingStats:(double *)outFps frameMs:(double *)outFrameMs p99Ms:(double *)outP99Ms low1Fps:(double *)outLow1Fps {
    uint64_t lastNs = atomic_load(&_lastPresentNs);
    uint64_t nowNs = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    bool stale = (lastNs > 0 && nowNs > lastNs && (nowNs - lastNs) > 1200000000ULL);
    if (outFps) *outFps = stale ? 0.0 : atomic_load(&_metalFps);
    if (outFrameMs) *outFrameMs = atomic_load(&_metalFrameMs);
    if (outP99Ms) *outP99Ms = atomic_load(&_frameTimeP99Ms);
    if (outLow1Fps) *outLow1Fps = stale ? 0.0 : atomic_load(&_fps1PctLow);
}

- (void)refreshCachedGeometry {
    NSRect b = self.bounds;
    NSRect vr = [self videoContentRect];
    os_unfair_lock_lock(&_geomLock);
    _cachedBounds = b;
    _cachedVideoRect = vr;
    os_unfair_lock_unlock(&_geomLock);
}

- (void)onDisplayLinkTick:(id)sender {
    (void)sender;
    if (!atomic_load(&_dlAlive) || !atomic_load(&_windowAttached)) return;
    if (atomic_load(&_liveVideo) && atomic_load(&_metalVideoActive)) {
        [self renderVideoVSync];
    } else if (!atomic_load(&_liveVideo)) {
        [self renderFrame];
    }
}

- (void)stopDisplayLinkHandlesOnly {
    atomic_fetch_add(&_dlGen, 1);
    _caDisplayLink = nil;
    _dlThread = nil;
    os_unfair_lock_lock(&_geomLock);
    CFRunLoopRef rl = _dlRunLoop;
    _dlRunLoop = NULL;
    os_unfair_lock_unlock(&_geomLock);
    if (rl) {
        CFRunLoopStop(rl);
        CFRelease(rl);
    }
    if (_displayLink) {
        CVDisplayLinkStop(_displayLink);
        CVDisplayLinkRelease(_displayLink);
        _displayLink = NULL;
    }
}

- (void)startOrSyncDisplayLink {
    if (!atomic_load(&_dlAlive)) return;
    NSScreen *scr = self.window.screen ?: [NSScreen mainScreen];
    NSNumber *scrNum = scr ? [scr.deviceDescription objectForKey:@"NSScreenNumber"] : nil;
    CGDirectDisplayID dispId = scrNum ? (CGDirectDisplayID)[scrNum unsignedIntValue] : CGMainDisplayID();
    if (@available(macOS 14.0, *)) {
        if (scr && [scr respondsToSelector:@selector(displayLinkWithTarget:selector:)]) {
            NSInteger maxHz = scr.maximumFramesPerSecond;
            if (maxHz < 60) maxHz = 120;
            float lo = (float)(maxHz > 80 ? 80 : maxHz);
            float hi = (float)maxHz;
            CAFrameRateRange rateRange = CAFrameRateRangeMake(lo, hi, hi);
            if (_caDisplayLink && _dlDisplayId == dispId && _dlThread && !_dlThread.isFinished) {
                ((CADisplayLink *)_caDisplayLink).preferredFrameRateRange = rateRange;
                return;
            }
            [self stopDisplayLinkHandlesOnly];
            if (!_caProxy) {
                _caProxy = [[FDDisplayLinkProxy alloc] init];
                _caProxy.view = self;
            }
            CADisplayLink *dl = [scr displayLinkWithTarget:_caProxy selector:@selector(onTick:)];
            if (dl) {
                dl.preferredFrameRateRange = rateRange;
                _caDisplayLink = dl;
                _dlDisplayId = dispId;
                uint64_t myGen = atomic_load(&_dlGen);
                __weak FastDeskMetalView *weakSelf = self;
                NSThread *thr = [[NSThread alloc] initWithBlock:^{
                    CFRunLoopRef cfRl = (CFRunLoopRef)CFRetain(CFRunLoopGetCurrent());
                    FastDeskMetalView *sInit = weakSelf;
                    if (!sInit || !atomic_load(&sInit->_dlAlive) || atomic_load(&sInit->_dlGen) != myGen) {
                        [dl invalidate];
                        CFRelease(cfRl);
                        return;
                    }
                    os_unfair_lock_lock(&sInit->_geomLock);
                    if (sInit->_dlRunLoop) CFRelease(sInit->_dlRunLoop);
                    sInit->_dlRunLoop = cfRl;
                    os_unfair_lock_unlock(&sInit->_geomLock);
                    [dl addToRunLoop:[NSRunLoop currentRunLoop] forMode:NSRunLoopCommonModes];
                    sInit = nil;
                    while (true) {
                        FastDeskMetalView *s = weakSelf;
                        if (!s || !atomic_load(&s->_dlAlive) || atomic_load(&s->_dlGen) != myGen) break;
                        s = nil;
                        @autoreleasepool {
                            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, false);
                        }
                    }
                    [dl invalidate];
                    FastDeskMetalView *sEnd = weakSelf;
                    if (sEnd) {
                        os_unfair_lock_lock(&sEnd->_geomLock);
                        if (sEnd->_dlRunLoop == cfRl) {
                            CFRelease(sEnd->_dlRunLoop);
                            sEnd->_dlRunLoop = NULL;
                        }
                        os_unfair_lock_unlock(&sEnd->_geomLock);
                    }
                }];
                thr.name = @"FastDesk.VSync";
                thr.qualityOfService = NSQualityOfServiceUserInteractive;
                thr.threadPriority = 1.0;
                _dlThread = thr;
                [thr start];
                return;
            }
        }
    }
    if (_displayLink) {
        if (_dlDisplayId != dispId && dispId != 0) {
            CVDisplayLinkSetCurrentCGDisplay(_displayLink, dispId);
            _dlDisplayId = dispId;
        }
        return;
    }
    _dlDisplayId = dispId;
    CVDisplayLinkCreateWithCGDisplay(dispId ? dispId : CGMainDisplayID(), &_displayLink);
    if (!_displayLink) {
        CVDisplayLinkCreateWithActiveCGDisplays(&_displayLink);
    }
    if (_displayLink) {
        CVDisplayLinkSetOutputCallback(_displayLink, fd_display_link_cb, (__bridge void *)self);
        CVDisplayLinkStart(_displayLink);
    }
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
        _metalWinTick = _startTick;
        _geomLock = OS_UNFAIR_LOCK_INIT;
        _cachedBounds = frame;
        _cachedVideoRect = frame;
        _vidLock = OS_UNFAIR_LOCK_INIT;
        atomic_store(&_chroma444, true);
        atomic_store(&_showHud, true);
        atomic_store(&_hideLocalCursor, fd_mac_get_hide_local_cursor_global());
        atomic_store(&_filterMode, atomic_load(&g_fd_display_filter_mode));
        atomic_store(&_filterStrength, atomic_load(&g_fd_display_filter_strength));
        _localCursorHiddenActive = NO;
        _hudTargetVisible = YES;
        _hudFadeGen = 0;

        CAMetalLayer *ml = (CAMetalLayer *)self.layer;
        _metalLayer = ml;
        ml.device = _device;
        ml.pixelFormat = MTLPixelFormatBGRA8Unorm;
        ml.framebufferOnly = YES;
        ml.displaySyncEnabled = YES;
        ml.maximumDrawableCount = 2;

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

            MTLRenderPipelineDescriptor *bDesc = [[MTLRenderPipelineDescriptor alloc] init];
            bDesc.vertexFunction = [lib newFunctionWithName:@"vs_main"];
            bDesc.fragmentFunction = [lib newFunctionWithName:@"fs_video_biplanar"];
            bDesc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
            _vidBiplanarPipeline = [_device newRenderPipelineStateWithDescriptor:bDesc error:&err];

            MTLRenderPipelineDescriptor *rDesc = [[MTLRenderPipelineDescriptor alloc] init];
            rDesc.vertexFunction = [lib newFunctionWithName:@"vs_main"];
            rDesc.fragmentFunction = [lib newFunctionWithName:@"fs_video_bgra"];
            rDesc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
            _vidBgraPipeline = [_device newRenderPipelineStateWithDescriptor:rDesc error:&err];
        }
        CVMetalTextureCacheCreate(kCFAllocatorDefault, NULL, _device, NULL, &_texCache);

        _hudBox = [[FastDeskHudBox alloc] initWithFrame:NSMakeRect(frame.size.width - 212, 64, 200, 120)
            radius:10 material:NSVisualEffectMaterialHUDWindow];
        _hudBox.autoresizingMask = NSViewMinXMargin | NSViewMaxYMargin;
        _hudBox.layer.zPosition = 100.0;
        _hudBox.alphaValue = 0.88;

        NSFont *fClock = [NSFont monospacedSystemFontOfSize:10.5 weight:NSFontWeightMedium];
        NSFont *fMono  = [NSFont monospacedSystemFontOfSize:10.2 weight:NSFontWeightRegular];
        NSColor *cClock = [NSColor colorWithWhite:0.96 alpha:0.95];
        NSColor *cText  = [NSColor colorWithWhite:0.90 alpha:0.88];
        NSColor *cDim   = [NSColor colorWithWhite:0.82 alpha:0.78];

        _hudDot = [[NSView alloc] initWithFrame:NSMakeRect(9, 11, 6, 6)];
        _hudDot.wantsLayer = YES;
        _hudDot.layer.cornerRadius = 3.0;
        _hudDot.layer.backgroundColor = [NSColor colorWithRed:0.204 green:0.827 blue:0.600 alpha:1.0].CGColor;
        [_hudBox addSubview:_hudDot];

        _hudClockLbl  = fd_make_hud_label(NSMakeRect(20,  7, 168, 14), fClock, cClock, NSTextAlignmentLeft);
        _hudLineProto = fd_make_hud_label(NSMakeRect( 9, 22, 180, 14), fMono,  cText,  NSTextAlignmentLeft);
        _hudLineFps   = fd_make_hud_label(NSMakeRect( 9, 37, 180, 14), fMono,  cText,  NSTextAlignmentLeft);
        _hudLineBw    = fd_make_hud_label(NSMakeRect( 9, 52, 180, 14), fMono,  cText,  NSTextAlignmentLeft);
        _hudLineLat   = fd_make_hud_label(NSMakeRect( 9, 67, 180, 14), fMono,  cText,  NSTextAlignmentLeft);
        _hudLineCodec = fd_make_hud_label(NSMakeRect( 9, 82, 180, 14), fMono,  cDim,   NSTextAlignmentLeft);
        _hudLineRes   = fd_make_hud_label(NSMakeRect( 9, 97, 180, 14), fMono,  cDim,   NSTextAlignmentLeft);

        _hudClockLbl.stringValue  = @"00:00:00";
        _hudLineProto.stringValue = @"UDP Connecting...";
        _hudLineFps.stringValue   = @"-- fps · -- ms frm.";
        _hudLineBw.stringValue    = @"-- Mbps · 0.0%";
        _hudLineLat.stringValue   = @"-- ms RTT";
        _hudLineCodec.stringValue = @"HEVC 10-bit 4:4:4";
        _hudLineRes.stringValue   = @"--";

        [_hudBox addSubview:_hudClockLbl];
        [_hudBox addSubview:_hudLineProto];
        [_hudBox addSubview:_hudLineFps];
        [_hudBox addSubview:_hudLineBw];
        [_hudBox addSubview:_hudLineLat];
        [_hudBox addSubview:_hudLineCodec];
        [_hudBox addSubview:_hudLineRes];
        [self addSubview:_hudBox];

        __weak FastDeskMetalView *weakSelf = self;
        _hudTimer = [NSTimer scheduledTimerWithTimeInterval:0.25 repeats:YES block:^(NSTimer *t) {
            (void)t;
            FastDeskMetalView *s = weakSelf;
            if (!s) return;
            FastDeskWindowController *ctrl = s->_controller;
            char routeBuf[96] = {0};
            uint32_t capKbps = 0, fallbackRtt = 0;
            bool isRelay = false;
            bool ctrlHudVis = true;
            float hudOp = 0.88f;
            if (ctrl) {
                os_unfair_lock_lock(&ctrl->_statsLock);
                snprintf(routeBuf, sizeof(routeBuf), "%s", ctrl->_hudRouteLabel);
                capKbps = ctrl->_hudTargetBitrateKbps;
                fallbackRtt = ctrl->_hudFallbackRttMs;
                isRelay = ctrl->_hudIsRelay;
                ctrlHudVis = ctrl->_hudVisible;
                hudOp = ctrl->_hudOpacity;
                os_unfair_lock_unlock(&ctrl->_statsLock);
            }
            bool isMini = (ctrl && ctrl->_miniMode) || (s.bounds.size.width < 580.0);
            bool visible = atomic_load(&s->_showHud) && ctrlHudVis && !isMini;
            [s setHudVisible:visible ? YES : NO targetAlpha:(CGFloat)hudOp animated:YES];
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

            NSString *routeStr = (routeBuf[0] ? [NSString stringWithUTF8String:routeBuf] : nil) ?: @"UDP P2P · Direct";
            NSString *codecStr = (codecBuf[0] ? [NSString stringWithUTF8String:codecBuf] : nil) ?: @"HEVC";
            NSString *statusStr = (statusBuf[0] ? [NSString stringWithUTF8String:statusBuf] : nil) ?: @"Connecting...";

            NSColor *colGreen = [NSColor colorWithRed:0.204 green:0.827 blue:0.600 alpha:1.0];
            NSColor *colAmber = [NSColor colorWithRed:0.961 green:0.620 blue:0.043 alpha:1.0];
            NSColor *colRed   = [NSColor colorWithRed:0.973 green:0.443 blue:0.443 alpha:1.0];
            NSColor *colText  = [NSColor colorWithWhite:0.90 alpha:0.88];

            if (mlConn && vw > 0) {
                double p99Ms = 0, low1Fps = 0;
                if (atomic_load(&s->_metalVideoActive)) {
                    double mFps = 0, mFrm = 0;
                    [s getMetalPacingStats:&mFps frameMs:&mFrm p99Ms:&p99Ms low1Fps:&low1Fps];
                    mlFps = mFps;
                    if (mFrm > 0.2) mlFrm = mFrm;
                } else {
                    fd_ml_get_smoothness_stats(&p99Ms, &low1Fps);
                }
                uint32_t dispRtt = (mlRtt > 0) ? mlRtt : fallbackRtt;
                s->_hudDot.layer.backgroundColor = (lossPct >= 2.0 || dispRtt >= 80)
                    ? colRed.CGColor
                    : ((isRelay || dispRtt >= 25 || lossPct >= 0.5) ? colAmber.CGColor : colGreen.CGColor);

                s->_hudLineProto.stringValue = routeStr;
                if (p99Ms > 0.5 && low1Fps > 0.5) {
                    s->_hudLineFps.stringValue = [NSString stringWithFormat:@"%.0f fps · 1%%L %.0f · P99 %.1fms", mlFps, low1Fps, p99Ms];
                } else {
                    s->_hudLineFps.stringValue = [NSString stringWithFormat:@"%.0f fps · %.1f ms frm.", mlFps, mlFrm];
                }
                s->_hudLineBw.stringValue = (capKbps > 0)
                    ? [NSString stringWithFormat:@"%.1f/%.0f Mbps · %.1f%%", mlMbps, (double)capKbps / 1000.0, lossPct]
                    : [NSString stringWithFormat:@"%.1f Mbps · %.1f%%", mlMbps, lossPct];
                s->_hudLineBw.textColor = (lossPct >= 2.0) ? colRed : ((lossPct >= 0.5) ? colAmber : colText);

                NSString *rttPart;
                if (dispRtt > 0 && mlRttVar > 0) {
                    rttPart = [NSString stringWithFormat:@"%u±%u ms RTT", dispRtt, mlRttVar];
                } else if (dispRtt > 0) {
                    rttPart = [NSString stringWithFormat:@"%u ms RTT", dispRtt];
                } else {
                    rttPart = @"-- ms RTT";
                }
                if (hostMs > 0.01) {
                    s->_hudLineLat.stringValue = [NSString stringWithFormat:@"%@ · %.1f ms enc.", rttPart, hostMs];
                } else if (rxMs > 0.01) {
                    s->_hudLineLat.stringValue = [NSString stringWithFormat:@"%@ · %.1f ms rx", rttPart, rxMs];
                } else {
                    s->_hudLineLat.stringValue = rttPart;
                }
                s->_hudLineLat.textColor = (dispRtt >= 60) ? colRed : ((dispRtt >= 25 || isRelay) ? colAmber : colText);

                s->_hudLineCodec.stringValue = codecStr;
                if (hostMs > 0.01 && rxMs > 0.01) {
                    s->_hudLineRes.stringValue = [NSString stringWithFormat:@"%u×%u · %.1f ms rx", vw, vh, rxMs];
                } else {
                    s->_hudLineRes.stringValue = [NSString stringWithFormat:@"%u×%u", vw, vh];
                }
            } else {
                double fps = atomic_load(&s->_measuredFps);
                double frm = atomic_load(&s->_frameTimeMs);
                uint32_t dw = atomic_load(&s->_drawableW);
                uint32_t dh = atomic_load(&s->_drawableH);
                s->_hudDot.layer.backgroundColor = colAmber.CGColor;
                s->_hudLineProto.stringValue = routeStr;
                s->_hudLineFps.stringValue = [NSString stringWithFormat:@"%.0f fps · %.1f ms frm.", fps > 0 ? fps : 120.0, frm > 0 ? frm : 8.3];
                s->_hudLineBw.stringValue = @"-- Mbps · --%";
                s->_hudLineBw.textColor = colText;
                s->_hudLineLat.stringValue = fallbackRtt > 0
                    ? [NSString stringWithFormat:@"%u ms RTT", fallbackRtt]
                    : @"-- ms RTT";
                s->_hudLineLat.textColor = colText;
                s->_hudLineCodec.stringValue = statusStr;
                s->_hudLineRes.stringValue = [NSString stringWithFormat:@"%u×%u", dw, dh];
            }
        }];

        [self updateDrawableSize];
        // viewDidMoveToWindow starts the link on the actual destination screen.
        atomic_store(&_dlAlive, true);
    }
    return self;
}

- (void)setHudVisible:(BOOL)visible targetAlpha:(CGFloat)alpha animated:(BOOL)animated {
    if (!_hudBox) return;
    CGFloat clamped = (alpha < 0.15) ? 0.15 : ((alpha > 1.0) ? 1.0 : alpha);
    if (!animated) {
        _hudTargetVisible = visible;
        _hudFadeGen++;
        _hudBox.hidden = !visible;
        _hudBox.alphaValue = visible ? clamped : 0.0;
        return;
    }
    if (_hudTargetVisible == visible) {
        if (visible && fabs(_hudBox.alphaValue - clamped) > 0.01) {
            _hudBox.alphaValue = clamped;
        }
        return;
    }
    _hudTargetVisible = visible;
    uint64_t gen = ++_hudFadeGen;
    if (visible) {
        if (_hudBox.hidden) {
            _hudBox.alphaValue = 0.0;
            _hudBox.hidden = NO;
        }
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = 0.18;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            self->_hudBox.animator.alphaValue = clamped;
        }];
    } else {
        __weak FastDeskMetalView *weakSelf = self;
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = 0.18;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            self->_hudBox.animator.alphaValue = 0.0;
        } completionHandler:^{
            FastDeskMetalView *s = weakSelf;
            if (!s) return;
            if (s->_hudFadeGen == gen && !s->_hudTargetVisible) {
                s->_hudBox.hidden = YES;
            }
        }];
    }
}

- (BOOL)canUseClearCursorNow {
    if (!atomic_load(&_hideLocalCursor)) return NO;
    if (atomic_load(&_readOnly)) return NO;
    if (atomic_load(&_lockedRelative)) return NO;
    if (_controller && (_controller->_topbarHovered ||
                        _controller->_menuExpanded ||
                        _controller->_isDragging ||
                        _controller->_isLiveResizing ||
                        _controller->_morphingFrame ||
                        _controller->_closingAnimated ||
                        _controller->_backgroundProbeMode)) {
        return NO;
    }
    if (!self.window || !self.window.isVisible || ![NSApp isActive]) return NO;
    return YES;
}

- (NSRect)activeCursorHideRect {
    CGFloat edgeInset = (_controller && _controller->_isFullScreen) ? 0.0 : 3.0;
    NSRect safeBounds = NSInsetRect(self.bounds, edgeInset, edgeInset);
    return NSIntersectionRect(safeBounds, [self videoContentRect]);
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
            [fd_clear_cursor() set];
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
            [self addCursorRect:vr cursor:fd_clear_cursor()];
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
            [fd_clear_cursor() set];
            return;
        }
    }
    _localCursorHiddenActive = NO;
    [[NSCursor arrowCursor] set];
}

- (void)viewDidMoveToWindow {
    [super viewDidMoveToWindow];
    if (self.window && atomic_load(&_dlAlive)) {
        [self updateDrawableSize];
        [self startOrSyncDisplayLink];
        atomic_store(&_windowAttached, true);
    }
}

- (void)viewWillMoveToWindow:(NSWindow *)newWindow {
    // A styleMask change temporarily detaches this view. Keep the decoder,
    // frame mailbox and Metal cache alive until the stream actually closes.
    if (!newWindow) {
        atomic_store(&_windowAttached, false);
        [self restoreLocalCursorNow];
    }
    [super viewWillMoveToWindow:newWindow];
}

- (void)releaseCursorLock {
    if (_cursorCaptured) {
        _cursorCaptured = NO;
        CGAssociateMouseAndMouseCursorPosition(true);
        [NSCursor unhide];
    }
}

- (void)engageCursorLock {
    if (_cursorCaptured || !atomic_load(&_lockedRelative) || atomic_load(&_readOnly)) return;
    if (_controller && _controller->_backgroundProbeMode) return;
    _cursorCaptured = YES;
    CGAssociateMouseAndMouseCursorPosition(false);
    [NSCursor hide];
}

- (void)releaseRemoteModifiers {
    // Release Option/Alt before Control so Windows hosts never treat Alt-up as a standalone menu tap.
    if (_remoteModFlags & NSEventModifierFlagOption)  fd_ml_send_key(0xA4, false, 0);
    if (_remoteModFlags & NSEventModifierFlagShift)   fd_ml_send_key(0xA0, false, 0);
    if (_remoteModFlags & NSEventModifierFlagControl) fd_ml_send_key(0xA2, false, 0);
    if (_remoteModFlags & NSEventModifierFlagCommand) fd_ml_send_key(0x5B, false, 0);
    _remoteModFlags = 0;
}

- (void)releaseHeldModifiers {
    [self releaseCursorLock];
    NSEventModifierFlags held = atomic_load(&_readOnly) ? _remoteModFlags : (_lastModFlags | _remoteModFlags);
    if (held & NSEventModifierFlagOption)  fd_ml_send_key(0xA4, false, 0);
    if (held & NSEventModifierFlagShift)   fd_ml_send_key(0xA0, false, 0);
    if (held & NSEventModifierFlagControl) fd_ml_send_key(0xA2, false, 0);
    if (held & NSEventModifierFlagCommand) fd_ml_send_key(0x5B, false, 0);
    _lastModFlags = 0;
    _remoteModFlags = 0;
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
    atomic_store(&_forceRedraw, true);
    if (_videoView && _videoLayer) {
        [self applyVideoScaleLayout];
    }
    [self refreshCachedGeometry];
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
                                 NSTrackingCursorUpdate |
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
        [_controller onPointerPosInBounds:p bounds:self.bounds];
    }
    NSRect vr = [self videoContentRect];
    CGFloat w = MAX(1.0, vr.size.width);
    CGFloat h = MAX(1.0, vr.size.height);
    double nx = fmin(fmax((p.x - vr.origin.x) / w, 0.0), 1.0);
    double ny = fmin(fmax(1.0 - ((p.y - vr.origin.y) / h), 0.0), 1.0);
    atomic_store(&_mouseX, nx);
    atomic_store(&_mouseY, ny);
    atomic_store(&_mouseInside, inside);
    [self applyCursorForPoint:p inside:inside];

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

- (void)sendPointerEvent:(NSEvent *)event inside:(BOOL)inside {
    if (_cursorCaptured && atomic_load(&_lockedRelative)) {
        if (!atomic_load(&_readOnly)) {
            short dx = (short)llround(fmax(-32767.0, fmin(32767.0, event.deltaX)));
            short dy = (short)llround(fmax(-32767.0, fmin(32767.0, event.deltaY)));
            if (dx != 0 || dy != 0) {
                fd_ml_send_mouse_rel(dx, dy);
            }
        }
        return;
    }
    [self sendAbsolutePointer:event inside:inside];
}

- (void)mouseEntered:(NSEvent *)event     { [self sendPointerEvent:event inside:YES]; }
- (void)mouseMoved:(NSEvent *)event       { [self sendPointerEvent:event inside:YES]; }
- (void)mouseDragged:(NSEvent *)event     { [self sendPointerEvent:event inside:YES]; }
- (void)rightMouseDragged:(NSEvent *)event{ [self sendPointerEvent:event inside:YES]; }
- (void)otherMouseDragged:(NSEvent *)event{ [self sendPointerEvent:event inside:YES]; }
- (void)mouseExited:(NSEvent *)event      { (void)event; atomic_store(&_mouseInside, false); [self restoreLocalCursorNow]; }

- (void)mouseDown:(NSEvent *)event {
    if (!(_controller && _controller->_backgroundProbeMode)) {
        [self.window makeKeyAndOrderFront:nil];
        [self.window makeFirstResponder:self];
    }
    if (atomic_load(&_lockedRelative) && !_cursorCaptured) {
        [self engageCursorLock];
    }
    [self sendPointerEvent:event inside:YES];
    if (!atomic_load(&_readOnly)) fd_ml_send_mouse_btn(true, 1);
}
- (void)mouseUp:(NSEvent *)event {
    [self sendPointerEvent:event inside:YES];
    if (!atomic_load(&_readOnly)) fd_ml_send_mouse_btn(false, 1);
}
- (void)rightMouseDown:(NSEvent *)event {
    if (!(_controller && _controller->_backgroundProbeMode)) {
        [self.window makeFirstResponder:self];
    }
    [self sendPointerEvent:event inside:YES];
    if (!atomic_load(&_readOnly)) fd_ml_send_mouse_btn(true, 3);
}
- (void)rightMouseUp:(NSEvent *)event {
    [self sendPointerEvent:event inside:YES];
    if (!atomic_load(&_readOnly)) fd_ml_send_mouse_btn(false, 3);
}
- (void)otherMouseDown:(NSEvent *)event {
    [self sendPointerEvent:event inside:YES];
    if (!atomic_load(&_readOnly)) {
        int btn = (event.buttonNumber == 2) ? 2 : (event.buttonNumber == 3 ? 4 : 5);
        fd_ml_send_mouse_btn(true, btn);
    }
}
- (void)otherMouseUp:(NSEvent *)event {
    [self sendPointerEvent:event inside:YES];
    if (!atomic_load(&_readOnly)) {
        int btn = (event.buttonNumber == 2) ? 2 : (event.buttonNumber == 3 ? 4 : 5);
        fd_ml_send_mouse_btn(false, btn);
    }
}

- (void)scrollWheel:(NSEvent *)event {
    if (atomic_load(&_readOnly)) return;
    double mult = event.hasPreciseScrollingDeltas ? 3.5 : 40.0;
    _scrollAccumY += event.scrollingDeltaY * mult;
    _scrollAccumX += -event.scrollingDeltaX * mult;
    double clampedY = fmax(-1200.0, fmin(1200.0, _scrollAccumY));
    double clampedX = fmax(-1200.0, fmin(1200.0, _scrollAccumX));
    short dy = (short)trunc(clampedY);
    short dx = (short)trunc(clampedX);
    if (dy != 0 || dx != 0) {
        _scrollAccumY -= (double)dy;
        _scrollAccumX -= (double)dx;
        fd_ml_send_scroll(dy, dx);
    }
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
    NSEventModifierFlags prevRemote = _remoteModFlags;
    _lastModFlags = cur;

    // Ctrl+Opt releases LockedRelative cursor capture cleanly
    if (_cursorCaptured && (cur & NSEventModifierFlagControl) && (cur & NSEventModifierFlagOption)) {
        [self releaseCursorLock];
    }

    if (diff & NSEventModifierFlagShift) {
        if (cur & NSEventModifierFlagShift) _remoteModFlags |= NSEventModifierFlagShift;
        else _remoteModFlags &= ~NSEventModifierFlagShift;
    }
    if (diff & NSEventModifierFlagControl) {
        if (cur & NSEventModifierFlagControl) _remoteModFlags |= NSEventModifierFlagControl;
        else _remoteModFlags &= ~NSEventModifierFlagControl;
    }
    if (diff & NSEventModifierFlagOption) {
        if (cur & NSEventModifierFlagOption) _remoteModFlags |= NSEventModifierFlagOption;
        else _remoteModFlags &= ~NSEventModifierFlagOption;
    }

    char mlMods = 0;
    if (_remoteModFlags & NSEventModifierFlagShift)   mlMods |= 0x01;
    if (_remoteModFlags & NSEventModifierFlagControl) mlMods |= 0x02;
    if (_remoteModFlags & NSEventModifierFlagOption)  mlMods |= 0x04;

    if (diff & NSEventModifierFlagShift) {
        bool down = (cur & NSEventModifierFlagShift) != 0;
        if (down || (prevRemote & NSEventModifierFlagShift)) {
            fd_ml_send_key(0xA0, down, mlMods);
        }
    }
    if (diff & NSEventModifierFlagControl) {
        bool down = (cur & NSEventModifierFlagControl) != 0;
        if (down || (prevRemote & NSEventModifierFlagControl)) {
            fd_ml_send_key(0xA2, down, mlMods);
        }
    }
    if (diff & NSEventModifierFlagOption) {
        bool down = (cur & NSEventModifierFlagOption) != 0;
        if (down || (prevRemote & NSEventModifierFlagOption)) {
            fd_ml_send_key(0xA4, down, mlMods);
        }
    }
    if (diff & NSEventModifierFlagCapsLock) {
        fd_ml_send_key(0x14, true, mlMods);
        fd_ml_send_key(0x14, false, mlMods);
    }
}

- (BOOL)handleKeyEvent:(NSEvent *)event isDown:(BOOL)isDown {
    const bool readOnly = atomic_load(&_readOnly);
    uint16_t vk = mac_keycode_to_vk(event.keyCode);
    // Switching the viewed monitor is local. A read-only session may use
    // the number row for this, but must never send those keys to the host.
    if (readOnly && (!_keyCb || vk < 0x31 || vk > 0x39)) {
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

    NSString *chars = event.charactersIgnoringModifiers;
    if (event.keyCode == 48) chars = @"TAB";
    else if (event.keyCode == 53) chars = @"ESC";
    else if (event.keyCode == 36) chars = @"ENTER";
    else if (event.keyCode == 49) chars = @"SPACE";
    else if (event.keyCode == 51) chars = @"BACKSPACE";
    if (!chars || chars.length == 0) chars = @"KEY";

    FastDeskMappedKey mapped = _keyCb(_cbCtx, chars.UTF8String, vk, isDown,
                                      isDown && event.isARepeat, readOnly, shift, ctrl, opt, cmd);
    if (mapped.release_modifiers && !readOnly && !atomic_load(&_readOnly)) {
        [self releaseRemoteModifiers];
    }
    if (readOnly || atomic_load(&_readOnly)) return YES;
    if (!mapped.forward) {
        // Return NO on Cmd+Tab so macOS handles it natively, YES on guarded Cmd+Q/H to swallow accidental quit
        return (event.keyCode == 48) ? NO : YES;
    }
    if (mapped.vk_code != 0) {
        bool synthCtrl = isDown && ((mapped.modifiers & 0x02) != 0) && !ctrl;
        bool synthMeta = isDown && ((mapped.modifiers & 0x08) != 0) && cmd;
        char liveBase = (shift ? 0x01 : 0) | (ctrl ? 0x02 : 0) | (opt ? 0x04 : 0);
        if (synthCtrl) {
            fd_ml_send_key(0xA2, true, (char)(liveBase | 0x02));
        } else if (synthMeta) {
            fd_ml_send_key(0x5B, true, (char)(liveBase | 0x08));
        }
        fd_ml_send_key((short)mapped.vk_code, isDown, (char)mapped.modifiers);
        // AppKit does not deliver keyUp: while Cmd is held, so complete keyUp + synthesized modifier release cleanly
        if (isDown && cmd) {
            fd_ml_send_key((short)mapped.vk_code, false, (char)mapped.modifiers);
            if (synthCtrl) {
                fd_ml_send_key(0xA2, false, liveBase);
            } else if (synthMeta) {
                fd_ml_send_key(0x5B, false, liveBase);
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

static int fd_cmp_dbl_asc(const void *a, const void *b) {
    double da = *(const double *)a;
    double db = *(const double *)b;
    return (da > db) - (da < db);
}

- (void)renderVideoVSync {
    if (!_texCache || !atomic_load(&_dlAlive)) return;

    CVPixelBufferRef pbToRender = NULL;
    bool newPresentedFrame = false;
    bool wantRedraw = atomic_exchange(&_forceRedraw, false);

    os_unfair_lock_lock(&_vidLock);
    if (_vidCount == 0) {
        if (wantRedraw && _currentPB) {
            pbToRender = CVPixelBufferRetain(_currentPB);
        }
    } else {
        // Ultra-low-latency latest-frame mailbox: always present the newest decoded frame
        // immediately on VSync and release any older queued frames (eliminates 8-17ms FIFO lag
        // whenever host FPS exceeds display Hz or Wi-Fi delivers a back-to-back burst).
        while (_vidCount > 1) {
            CVPixelBufferRef drop = _vidRing[_vidHead];
            _vidRing[_vidHead] = NULL;
            _vidHead = (_vidHead + 1) % 4;
            _vidCount--;
            if (drop) CVPixelBufferRelease(drop);
        }
        pbToRender = _vidRing[_vidHead];
        _vidRing[_vidHead] = NULL;
        _vidHead = (_vidHead + 1) % 4;
        _vidCount = 0;
        _consecQ2 = 0;
        if (_currentPB) CVPixelBufferRelease(_currentPB);
        _currentPB = CVPixelBufferRetain(pbToRender);
        newPresentedFrame = true;
    }
    os_unfair_lock_unlock(&_vidLock);

    if (!pbToRender) return;

    CAMetalLayer *ml = _metalLayer;
    id<CAMetalDrawable> drawable = ml ? [ml nextDrawable] : nil;
    if (!drawable) {
        // Resizing can temporarily exhaust the drawable pool. A static desktop
        // may not send another frame, so retry with the retained pixel buffer.
        atomic_store(&_forceRedraw, true);
        CVPixelBufferRelease(pbToRender);
        return;
    }

    os_unfair_lock_lock(&_geomLock);
    NSRect b = _cachedBounds;
    NSRect vr = _cachedVideoRect;
    os_unfair_lock_unlock(&_geomLock);
    CGFloat bw = MAX(1.0, b.size.width);
    CGFloat bh = MAX(1.0, b.size.height);
    float lNorm = (float)(vr.origin.x / bw);
    float rNorm = (float)((vr.origin.x + vr.size.width) / bw);
    float tNorm = (float)((bh - (vr.origin.y + vr.size.height)) / bh);
    float bNorm = (float)((bh - vr.origin.y) / bh);

    VideoUniforms vu = {
        .dstRect = { lNorm, tNorm, rNorm, bNorm },
        .colorMatrix = 0,
        .fullRange = 1,
        .is10Bit = 0,
        .filterMode = atomic_load(&_filterMode),
        .filterStrength = atomic_load(&_filterStrength),
        .texelW = 0.0f,
        .texelH = 0.0f,
        .pad1 = 0.0f,
    };

    CVMetalTextureCacheFlush(_texCache, 0);
    bool encoded = fd_encode_pixel_buffer_to_texture(
        _queue, _texCache, _vidBiplanarPipeline, _vidBgraPipeline,
        pbToRender, drawable.texture, vu, drawable);
    CVPixelBufferRelease(pbToRender);

    if (encoded && newPresentedFrame) {
        uint64_t nowTick = mach_absolute_time();
        uint64_t nowNs = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
        uint64_t prevNs = atomic_load(&_lastPresentNs);
        if (prevNs > 0 && nowNs > prevNs) {
            double dtMs = (double)(nowNs - prevNs) / 1e6;
            if (dtMs >= 0.5 && dtMs <= 120.0) {
                double prevFrm = atomic_load(&_metalFrameMs);
                atomic_store(&_metalFrameMs, prevFrm > 0.1 ? (prevFrm * 0.85 + dtMs * 0.15) : dtMs);
                _presentDts[_presentDtWrite] = dtMs;
                _presentDtWrite = (_presentDtWrite + 1) % 120;
                if (_presentDtCount < 120) _presentDtCount++;
            }
        }
        atomic_store(&_lastPresentNs, nowNs);
        _metalWinFrames++;
        double winMs = fd_ticks_to_ms(nowTick - _metalWinTick);
        if (winMs >= 250.0) {
            double instFps = _metalWinFrames * 1000.0 / winMs;
            double prevFps = atomic_load(&_metalFps);
            atomic_store(&_metalFps, prevFps > 0.5 ? (prevFps * 0.45 + instFps * 0.55) : instFps);
            _metalWinFrames = 0;
            _metalWinTick = nowTick;

            if (_presentDtCount >= 5) {
                double sorted[120];
                memcpy(sorted, _presentDts, (size_t)_presentDtCount * sizeof(double));
                qsort(sorted, (size_t)_presentDtCount, sizeof(double), fd_cmp_dbl_asc);
                int idx99 = (int)((_presentDtCount - 1) * 0.99);
                if (idx99 < 0) idx99 = 0;
                if (idx99 >= _presentDtCount) idx99 = _presentDtCount - 1;
                double p99 = sorted[idx99];
                atomic_store(&_frameTimeP99Ms, p99);
                if (p99 > 0.2) {
                    atomic_store(&_fps1PctLow, 1000.0 / p99);
                }
            }
        }
    }
}

- (void)stopDisplayLink {
    atomic_store(&_dlAlive, false);
    if (_hudTimer) { [_hudTimer invalidate]; _hudTimer = nil; }
    [self stopDisplayLinkHandlesOnly];
    [self resetMetalVideoQueue];
}

- (void)dealloc {
    [self stopDisplayLink];
    // A VSync callback can still hold the view while shutdown is in progress.
    // Its cache must remain valid until that last reference is gone.
    if (_texCache) {
        CVMetalTextureCacheFlush(_texCache, 0);
        CFRelease(_texCache);
        _texCache = NULL;
    }
}

@end

bool fd_metal_render_pixel_buffer_offscreen(CVPixelBufferRef pb, int outW, int outH,
                                            double *outR, double *outG, double *outB) {
    if (!pb || outW <= 0 || outH <= 0) return false;
    id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
    if (!dev) return false;
    id<MTLCommandQueue> queue = [dev newCommandQueue];
    NSError *err = nil;
    id<MTLLibrary> lib = [dev newLibraryWithSource:kFastDeskMSL options:nil error:&err];
    if (!lib) return false;

    MTLRenderPipelineDescriptor *bDesc = [[MTLRenderPipelineDescriptor alloc] init];
    bDesc.vertexFunction = [lib newFunctionWithName:@"vs_main"];
    bDesc.fragmentFunction = [lib newFunctionWithName:@"fs_video_biplanar"];
    bDesc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
    id<MTLRenderPipelineState> biPso = [dev newRenderPipelineStateWithDescriptor:bDesc error:&err];

    MTLRenderPipelineDescriptor *rDesc = [[MTLRenderPipelineDescriptor alloc] init];
    rDesc.vertexFunction = [lib newFunctionWithName:@"vs_main"];
    rDesc.fragmentFunction = [lib newFunctionWithName:@"fs_video_bgra"];
    rDesc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
    id<MTLRenderPipelineState> bgraPso = [dev newRenderPipelineStateWithDescriptor:rDesc error:&err];

    CVMetalTextureCacheRef cache = NULL;
    if (CVMetalTextureCacheCreate(kCFAllocatorDefault, NULL, dev, NULL, &cache) != kCVReturnSuccess || !cache) {
        return false;
    }

    MTLTextureDescriptor *tDesc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm
                                                                                     width:(NSUInteger)outW
                                                                                    height:(NSUInteger)outH
                                                                                 mipmapped:NO];
    tDesc.usage = MTLTextureUsageRenderTarget | MTLTextureUsageShaderRead;
    tDesc.storageMode = MTLStorageModeShared;
    id<MTLTexture> targetTex = [dev newTextureWithDescriptor:tDesc];
    if (!targetTex) {
        CFRelease(cache);
        return false;
    }

    VideoUniforms vu = {
        .dstRect = { 0.0f, 0.0f, 1.0f, 1.0f },
        .colorMatrix = 0,
        .fullRange = 1,
        .is10Bit = 0,
        .filterMode = 0,
        .filterStrength = 0.0f,
        .texelW = 0.0f,
        .texelH = 0.0f,
        .pad1 = 0.0f,
    };
    bool ok = fd_encode_pixel_buffer_to_texture(queue, cache, biPso, bgraPso, pb, targetTex, vu, nil);
    if (ok) {
        int cx = outW / 2;
        int cy = outH / 2;
        uint8_t px[4] = {0};
        [targetTex getBytes:px bytesPerRow:(NSUInteger)(outW * 4) fromRegion:MTLRegionMake2D((NSUInteger)cx, (NSUInteger)cy, 1, 1) mipmapLevel:0];
        if (outB) *outB = (double)px[0];
        if (outG) *outG = (double)px[1];
        if (outR) *outR = (double)px[2];
    }
    CVMetalTextureCacheFlush(cache, 0);
    CFRelease(cache);
    return ok;
}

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
    // The console's native navigation surfaces need the window to remain
    // transparent when switching appearance.
    if (isStreamWindow || win.opaque) win.backgroundColor = bg;
    if (isStreamWindow && win.contentView) {
        if (win.contentView.layer) {
            win.contentView.layer.backgroundColor = bg.CGColor;
        }
        for (NSView *sub in win.contentView.subviews) {
            if ([sub isKindOfClass:[FastDeskTopBarBgView class]]) {
                [(FastDeskTopBarBgView *)sub applyDarkMode:isDark];
            }
        }
    }
}

@implementation FastDeskWindowController

- (void)dealloc {
    [self cancelAllTimers];
    [self unregisterSystemObservers];
}

- (void)registerSystemObservers {
    if (_observersRegistered || _backgroundProbeMode) return;
    _observersRegistered = YES;
    NSNotificationCenter *wsCenter = [[NSWorkspace sharedWorkspace] notificationCenter];
    [wsCenter addObserver:self
                 selector:@selector(onActiveSpaceDidChange:)
                     name:NSWorkspaceActiveSpaceDidChangeNotification
                   object:nil];
    NSNotificationCenter *appCenter = [NSNotificationCenter defaultCenter];
    [appCenter addObserver:self
                  selector:@selector(onAppActiveStateChanged:)
                      name:NSApplicationDidBecomeActiveNotification
                    object:nil];
    [appCenter addObserver:self
                  selector:@selector(onAppActiveStateChanged:)
                      name:NSApplicationWillResignActiveNotification
                    object:nil];
}

- (void)unregisterSystemObservers {
    if (!_observersRegistered) return;
    _observersRegistered = NO;
    [[[NSWorkspace sharedWorkspace] notificationCenter] removeObserver:self];
    [[NSNotificationCenter defaultCenter] removeObserver:self];
}

- (void)cancelFsHideTimer {
    if (_fsHideTimer) {
        [_fsHideTimer invalidate];
        _fsHideTimer = nil;
    }
}

- (void)cancelOrbHideOrderTimer {
    if (_orbHideOrderTimer) {
        [_orbHideOrderTimer invalidate];
        _orbHideOrderTimer = nil;
    }
}

- (void)notifyOrbStateFullscreen:(BOOL)isFs visible:(BOOL)visible force:(BOOL)force {
    if (_closingAnimated || atomic_load(&_closeRequested)) return;
    if (!force && _hasNotifiedOrbState && _lastNotifiedFs == isFs && _lastNotifiedVis == visible) {
        return;
    }
    _hasNotifiedOrbState = YES;
    _lastNotifiedFs = isFs;
    _lastNotifiedVis = visible;
    os_unfair_lock_lock(&_statsLock);
    FastDeskOrbStateCallback cb = _orbStateCb;
    void *ctx = _orbStateCtx;
    os_unfair_lock_unlock(&_statsLock);
    if (cb) {
        cb(ctx, isFs ? true : false, visible ? true : false);
    }
}

- (void)cancelAllTimers {
    [self cancelFsHideTimer];
    [self cancelOrbHideOrderTimer];
    if (_dragSettleTimer) {
        [_dragSettleTimer invalidate];
        _dragSettleTimer = nil;
    }
    if (_spaceSettleTimer) {
        [_spaceSettleTimer invalidate];
        _spaceSettleTimer = nil;
    }
    if (_presentationTimer) {
        [_presentationTimer invalidate];
        _presentationTimer = nil;
    }
}

- (void)onActiveSpaceDidChange:(NSNotification *)n {
    (void)n;
    if (_backgroundProbeMode || _closingAnimated || atomic_load(&_closeRequested)) return;
    // Never mutate NSApp.presentationOptions or styleMask mid-Space-transition;
    // wait until the macOS Space / Stage Manager swipe settles.
    _spaceTransitioning = YES;
    [self cancelFsHideTimer];
    if (_presentationTimer) {
        [_presentationTimer invalidate];
        _presentationTimer = nil;
    }
    if (_spaceSettleTimer) {
        [_spaceSettleTimer invalidate];
        _spaceSettleTimer = nil;
    }
    __weak FastDeskWindowController *weakSelf = self;
    _spaceSettleTimer = [NSTimer scheduledTimerWithTimeInterval:0.38 repeats:NO block:^(NSTimer *t) {
        (void)t;
        FastDeskWindowController *s = weakSelf;
        if (!s) return;
        s->_spaceSettleTimer = nil;
        s->_spaceTransitioning = NO;
        if (s->_closingAnimated || atomic_load(&s->_closeRequested)) return;
        if (!s->_isDragging && !s->_morphingFrame && s->_streamWindow && s->_streamWindow.isOnActiveSpace) {
            [s layoutViews];
        }
        [s applyPresentationOptionsNow];
    }];
}

- (void)onAppActiveStateChanged:(NSNotification *)n {
    (void)n;
    if (_backgroundProbeMode || _closingAnimated || atomic_load(&_closeRequested)) return;
    if (_metalView) {
        [_metalView updateLocalCursorVisibility];
    }
    [self schedulePresentationOptionsSync:_spaceTransitioning ? 0.38 : 0.08];
}

- (void)schedulePresentationOptionsSync:(NSTimeInterval)delay {
    if (_backgroundProbeMode) return;
    if (_presentationTimer) {
        [_presentationTimer invalidate];
        _presentationTimer = nil;
    }
    NSTimeInterval effectiveDelay = _spaceTransitioning ? MAX(delay, 0.38) : MAX(delay, 0.04);
    __weak FastDeskWindowController *weakSelf = self;
    _presentationTimer = [NSTimer scheduledTimerWithTimeInterval:effectiveDelay repeats:NO block:^(NSTimer *t) {
        (void)t;
        FastDeskWindowController *s = weakSelf;
        if (!s) return;
        s->_presentationTimer = nil;
        [s applyPresentationOptionsNow];
    }];
}

- (void)applyPresentationOptionsNow {
    if (_backgroundProbeMode) return;
    if (_closingAnimated || atomic_load(&_closeRequested) || !atomic_load(&_active)) {
        if ([NSApp presentationOptions] != NSApplicationPresentationDefault) {
            [NSApp setPresentationOptions:NSApplicationPresentationDefault];
        }
        return;
    }
    if (_spaceTransitioning || _isDragging || _isLiveResizing || _morphingFrame) {
        [self schedulePresentationOptionsSync:_spaceTransitioning ? 0.30 : 0.14];
        return;
    }
    BOOL orbKey = (_orbWindow && _orbWindow.isKeyWindow);
    BOOL wantHiddenChrome =
        _isFullScreen &&
        [NSApp isActive] &&
        _streamWindow &&
        _streamWindow.isVisible &&
        _streamWindow.isOnActiveSpace &&
        (_streamWindow.isKeyWindow || orbKey);
    NSApplicationPresentationOptions desired = wantHiddenChrome
        ? (NSApplicationPresentationAutoHideDock | NSApplicationPresentationAutoHideMenuBar)
        : NSApplicationPresentationDefault;
    if ([NSApp presentationOptions] != desired) {
        [NSApp setPresentationOptions:desired];
    }
}

- (void)restorePresentationOptionsAsync {
    if (_backgroundProbeMode) return;
    dispatch_async(dispatch_get_main_queue(), ^{
        if ([NSApp presentationOptions] != NSApplicationPresentationDefault) {
            [NSApp setPresentationOptions:NSApplicationPresentationDefault];
        }
    });
}

static NSRect fd_clamp_window_frame(NSRect desired, NSScreen *scr, CGFloat minW, CGFloat minH) {
    NSScreen *target = scr ?: [NSScreen mainScreen];
    if (!target) return desired;
    NSRect vis = target.visibleFrame;
    if (vis.size.width < 100.0 || vis.size.height < 100.0) return desired;
    CGFloat maxW = MIN(vis.size.width, MAX(MIN(minW, vis.size.width), floor(vis.size.width * 0.92)));
    CGFloat maxH = MIN(vis.size.height, MAX(MIN(minH, vis.size.height), floor(vis.size.height * 0.92)));
    CGFloat w = MIN(MAX(desired.size.width, MIN(minW, vis.size.width)), maxW);
    CGFloat h = MIN(MAX(desired.size.height, MIN(minH, vis.size.height)), maxH);
    CGFloat x = desired.origin.x;
    CGFloat y = desired.origin.y;
    if (x < vis.origin.x || x + w > NSMaxX(vis)) {
        x = round(vis.origin.x + (vis.size.width - w) * 0.5);
    }
    if (y < vis.origin.y || y + h > NSMaxY(vis)) {
        y = round(vis.origin.y + (vis.size.height - h) * 0.5);
    }
    x = MAX(vis.origin.x, MIN(x, NSMaxX(vis) - w));
    y = MAX(vis.origin.y, MIN(y, NSMaxY(vis) - h));
    return NSMakeRect(round(x), round(y), round(w), round(h));
}

- (NSRect)computeOrbFrame {
    if (!_streamWindow) return NSZeroRect;
    NSRect screenFrame = _streamWindow.frame;
    CGFloat notchTop = 0.0;
    if (_isFullScreen) {
        NSScreen *scr = _streamWindow.screen ?: [NSScreen mainScreen];
        if (scr) {
            if (@available(macOS 12.0, *)) {
                notchTop = scr.safeAreaInsets.top;
            }
        }
        CGFloat fsTop = round(screenFrame.origin.y + screenFrame.size.height - notchTop);
        CGFloat availH = MAX(120.0, screenFrame.size.height - notchTop);
        BOOL expandH = _menuExpanded || _tooltipExpanded;
        CGFloat h = expandH ? MIN(MAX(kTopBarHeight, _overlayHeight), availH) : 74.0;
        CGFloat roundedH = round(h);
        // Keep fullscreen orb width fixed at screenFrame.size.width (x = screenFrame.origin.x)
        // in both collapsed and expanded states so opening/closing Control Center produces
        // 0px horizontal resize/origin jump and leaves ample room for right-expanding submenus.
        return NSMakeRect(round(screenFrame.origin.x), fsTop - roundedH, round(screenFrame.size.width), roundedH);
    } else {
        NSScreen *scr = _streamWindow.screen ?: [NSScreen mainScreen];
        BOOL expandH = _menuExpanded || _tooltipExpanded;
        CGFloat topY = NSMaxY(screenFrame);
        CGFloat visMinY = scr ? NSMinY(scr.visibleFrame) : 0.0;
        CGFloat visMaxY = scr ? NSMaxY(scr.visibleFrame) : topY;
        CGFloat visMaxH = scr ? MAX(260.0, scr.visibleFrame.size.height - 16.0) : 720.0;
        CGFloat availBelow = topY - visMinY - 8.0;
        CGFloat h = kTopBarHeight;
        CGFloat y = topY - h;
        if (expandH) {
            CGFloat targetH = MIN(MAX(kTopBarHeight, _overlayHeight), visMaxH);
            if (_overlayHeight < 200.0) {
                // Keep hover tooltips and slim banners strictly anchored at topY (zero flicker).
                h = MIN(targetH, MAX(kTopBarHeight, availBelow));
                y = topY - h;
            } else {
                // Ensure explicit Control Center menus always get >= 240pt scrollable height even near Dock.
                h = MIN(targetH, MAX(240.0, availBelow));
                y = MAX(visMinY + 8.0, topY - h);
                if (scr && y + h > visMaxY) {
                    y = MAX(visMinY, visMaxY - h);
                }
            }
        }
        CGFloat x = screenFrame.origin.x + 74.0;
        CGFloat w = MAX(320.0, screenFrame.size.width - 74.0);
        return NSMakeRect(round(x), round(y), round(w), round(h));
    }
}

- (void)attachOrbWindowIfNeeded {
    if (_backgroundProbeMode || !_streamWindow || !_orbWindow || _morphingFrame || _closingAnimated || atomic_load(&_closeRequested)) {
        return;
    }
    NSWindow *orb = _orbWindow;
    orb.opaque = NO;
    orb.backgroundColor = [NSColor clearColor];
    orb.hasShadow = NO;
    orb.collectionBehavior = NSWindowCollectionBehaviorFullScreenNone;
    NSView *orbContent = orb.contentView;
    if (orbContent) {
        orbContent.layerContentsPlacement = NSViewLayerContentsPlacementTop;
        if (orbContent.wantsLayer) {
            orbContent.layerContentsRedrawPolicy = NSViewLayerContentsRedrawOnSetNeedsDisplay;
        }
        for (NSView *sub in orbContent.subviews) {
            sub.layerContentsPlacement = NSViewLayerContentsPlacementTop;
        }
    }
    fd_ensure_orb_accepts_first_mouse(orb);

    if (orb.parentWindow != _streamWindow) {
        if (orb.parentWindow) {
            [orb.parentWindow removeChildWindow:orb];
        }
        NSRect orbRect = [self computeOrbFrame];
        if (orbRect.size.width > 0 && orbRect.size.height > 0) {
            [orb setFrame:orbRect display:NO animate:NO];
        }
        [_streamWindow addChildWindow:orb ordered:NSWindowAbove];
    }
    _orbAttached = YES;
}

- (void)detachOrbWindowForTransition:(BOOL)orderOut {
    NSWindow *orb = _orbWindow;
    _orbAttached = NO;
    _orbSurfaces.hidden = YES;
    _orbShownState = NO;
    _orbFadeGen++;
    [self cancelOrbHideOrderTimer];
    if (!orb) return;
    orb.ignoresMouseEvents = YES;
    orb.alphaValue = 0.0;
    if (_streamWindow && orb.parentWindow == _streamWindow) {
        [_streamWindow removeChildWindow:orb];
    } else if (orb.parentWindow) {
        [orb.parentWindow removeChildWindow:orb];
    }
    if (orderOut) {
        [orb orderOut:nil];
    }
}

- (void)releaseOrbWindow {
    NSWindow *orb = _orbWindow;
    [self detachOrbWindowForTransition:YES];
    _orbWindow = nil;
    if (orb) {
        objc_setAssociatedObject(orb, kFastDeskOrbWindowKey, nil, OBJC_ASSOCIATION_ASSIGN);
        orb.alphaValue = 1.0;
        orb.ignoresMouseEvents = NO;
    }
}

- (void)armDragSettleWatchdog:(NSTimeInterval)delay {
    if (_dragSettleTimer) {
        [_dragSettleTimer invalidate];
        _dragSettleTimer = nil;
    }
    __weak FastDeskWindowController *weakSelf = self;
    _dragSettleTimer = [NSTimer scheduledTimerWithTimeInterval:delay repeats:NO block:^(NSTimer *t) {
        (void)t;
        FastDeskWindowController *s = weakSelf;
        if (!s) return;
        s->_dragSettleTimer = nil;
        if (s->_closingAnimated || atomic_load(&s->_closeRequested)) return;
        // Keep drag lock engaged while primary mouse button is still physically held down
        if (([NSEvent pressedMouseButtons] & 1) != 0) {
            [s armDragSettleWatchdog:0.15];
            return;
        }
        if (s->_isDragging || s->_topbarDragging || s->_nativeDragging) {
            s->_topbarDragging = NO;
            s->_nativeDragging = NO;
            s->_isDragging = NO;
            [s finishDragTransition];
        }
    }];
}

- (void)setTopbarDragging:(BOOL)dragging {
    if (_closingAnimated || atomic_load(&_closeRequested)) return;
    if (dragging) {
        if (_isFullScreen || _morphingFrame || _spaceTransitioning) return;
        _topbarDragging = YES;
        _isDragging = YES;
        [self cancelFsHideTimer];
        [self attachOrbWindowIfNeeded];
        [self armDragSettleWatchdog:0.35];
    } else {
        BOOL wasDragging = _isDragging || _topbarDragging;
        _topbarDragging = NO;
        _isDragging = _nativeDragging;
        if (!_isDragging) {
            if (_dragSettleTimer) {
                [_dragSettleTimer invalidate];
                _dragSettleTimer = nil;
            }
            if (wasDragging) {
                [self finishDragTransition];
            }
        }
    }
}

- (void)finishDragTransition {
    if (_closingAnimated || atomic_load(&_closeRequested)) return;
    [self applyDeferredMiniResizeIfNeeded];
    if (!_morphingFrame) {
        [self layoutViews];
    }
    if (_metalView) {
        [_metalView updateLocalCursorVisibility];
    }
    [self schedulePresentationOptionsSync:0.08];
}

- (void)applyDeferredMiniResizeIfNeeded {
    if (!_pendingMiniSync || _isDragging || _isLiveResizing || _morphingFrame || _spaceTransitioning || _closingAnimated) {
        return;
    }
    _pendingMiniSync = NO;
    if (!_streamWindow || _isFullScreen) return;
    _streamWindow.level = (_alwaysOnTop || _miniMode) ? NSFloatingWindowLevel : NSNormalWindowLevel;
    NSRect targetFrame = NSZeroRect;
    BOOL animateResize = NO;
    if (_miniMode && _streamWindow.frame.size.width > 560.0) {
        _savedNormalFrame = _streamWindow.frame;
        NSRect cur = _streamWindow.frame;
        targetFrame = fd_clamp_window_frame(NSMakeRect(cur.origin.x, NSMaxY(cur) - 340.0, 520.0, 340.0),
                                            _streamWindow.screen ?: [NSScreen mainScreen], 520.0, 340.0);
        animateResize = YES;
    } else if (!_miniMode && _savedNormalFrame.size.width > 100.0 && _streamWindow.frame.size.width <= 560.0) {
        targetFrame = fd_clamp_window_frame(_savedNormalFrame,
                                            _streamWindow.screen ?: [NSScreen mainScreen], 520.0, 340.0);
        animateResize = YES;
    }
    if (animateResize) {
        uint64_t gen = ++_morphGeneration;
        _morphingFrame = YES;
        [self detachOrbWindowForTransition:YES];
        NSWindow *w = _streamWindow;
        __weak FastDeskWindowController *weakSelf = self;
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = 0.15;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            [w.animator setFrame:targetFrame display:YES];
        } completionHandler:^{
            FastDeskWindowController *s = weakSelf;
            if (!s || s->_closingAnimated || !s->_streamWindow || s->_morphGeneration != gen) return;
            s->_morphingFrame = NO;
            [s->_streamWindow setFrame:targetFrame display:YES animate:NO];
            [s attachOrbWindowIfNeeded];
            [s layoutViews];
        }];
    }
}

- (void)scheduleFsHideTimer {
    [self cancelFsHideTimer];
    if (!_isFullScreen || _fsPinTopBar || _menuExpanded || _topbarHovered || _isDragging) return;
    __weak FastDeskWindowController *weakSelf = self;
    _fsHideTimer = [NSTimer scheduledTimerWithTimeInterval:1.4 repeats:NO block:^(NSTimer *t) {
        (void)t;
        FastDeskWindowController *s = weakSelf;
        if (!s) return;
        s->_fsHideTimer = nil;
        if (s->_isFullScreen && !s->_fsPinTopBar && !s->_menuExpanded && !s->_topbarHovered && !s->_isDragging) {
            // The child WKWebView intercepts mouseMoved above the stream.
            // A late mouseleave or an old timer cannot hide the bar under the cursor.
            NSRect screen = s->_streamWindow.frame;
            NSPoint mouse = NSEvent.mouseLocation;
            CGFloat top = NSMaxY([s computeOrbFrame]);
            if (NSPointInRect(mouse, screen) && mouse.y >= top - kBarHold) {
                [s scheduleFsHideTimer];
                return;
            }
            s->_fsTopBarVisible = NO;
            [s layoutViews];
        }
    }];
}

- (void)onPointerPosInBounds:(NSPoint)pt bounds:(NSRect)b {
    if (!_isFullScreen || _fsPinTopBar || _isDragging || _morphingFrame) return;
    CGFloat dist = MAX(0.0, b.size.height - pt.y);
    if (pt.x < NSMinX(b) || pt.x > NSMaxX(b)) return;
    if (dist <= (_fsTopBarVisible ? kBarHold : kBarReveal)) {
        [self cancelFsHideTimer];
        if (!_fsTopBarVisible) {
            _fsTopBarVisible = YES;
            [self layoutViews];
        }
    } else if (dist > kBarHold && _fsTopBarVisible && !_menuExpanded && !_topbarHovered) {
        if (!_fsHideTimer) {
            [self scheduleFsHideTimer];
        }
    }
}

- (void)setTopbarHovered:(BOOL)hovered {
    _topbarHovered = hovered;
    if (_metalView) {
        [_metalView updateLocalCursorVisibility];
    }
    if (hovered) {
        [self cancelFsHideTimer];
        if (_isFullScreen && !_fsTopBarVisible && !_morphingFrame) {
            _fsTopBarVisible = YES;
            [self layoutViews];
        }
        if (!_backgroundProbeMode && !_closingAnimated && !_morphingFrame &&
            _streamWindow && _streamWindow.isKeyWindow &&
            _orbWindow && _orbWindow.isVisible && !_orbWindow.ignoresMouseEvents && _orbWindow.alphaValue > 0.5) {
            fd_ensure_orb_accepts_first_mouse(_orbWindow);
            [_orbWindow makeKeyWindow];
        }
    } else {
        if (!_backgroundProbeMode && !_closingAnimated && !_morphingFrame &&
            !_menuExpanded && _orbWindow && _orbWindow.isKeyWindow &&
            _streamWindow && _streamWindow.isVisible) {
            [_streamWindow makeKeyWindow];
            if (_metalView) {
                [_streamWindow makeFirstResponder:_metalView];
            }
        }
        [self scheduleFsHideTimer];
    }
}

- (void)toggleCustomFullScreen:(id)sender {
    (void)sender;
    // Strictly lock styleMask / fullscreen animations while dragging, live-resizing,
    // mid-Space-transition, or already morphing/closing.
    if (!_streamWindow || _backgroundProbeMode || _isDragging || _isLiveResizing || _spaceTransitioning || _morphingFrame || _closingAnimated || atomic_load(&_closeRequested)) {
        return;
    }
    [self cancelFsHideTimer];
    NSWindow *win = _streamWindow;
    uint64_t gen = ++_morphGeneration;

    if (!_isFullScreen) {
        _savedWindowedFrame = win.frame;
        NSScreen *scr = win.screen ?: [NSScreen mainScreen];
        NSRect fsRect = scr ? scr.frame : win.frame;
        _isFullScreen = YES;
        _morphingFrame = YES;
        _fsTopBarVisible = YES;
        _topbarHovered = NO;
        _menuExpanded = NO;
        _overlayHeight = kTopBarHeight;

        // Detach child orbWindow BEFORE mutating parent styleMask or animating frame
        [self detachOrbWindowForTransition:YES];
        // Immediately notify React so .stream-topbar swaps to .fs-capsule in <16ms (zero chrome flash)
        [self notifyOrbStateFullscreen:YES visible:YES force:YES];

        win.styleMask = NSWindowStyleMaskBorderless;
        win.movableByWindowBackground = NO;
        if (_topBarBgView) _topBarBgView.hidden = YES;
        win.backgroundColor = [NSColor blackColor];
        if (win.contentView.layer) {
            win.contentView.layer.backgroundColor = [NSColor blackColor].CGColor;
        }
        [win setFrame:_savedWindowedFrame display:YES animate:NO];
        [win makeKeyAndOrderFront:nil];

        __weak FastDeskWindowController *weakSelf = self;
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = 0.16;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            [win.animator setFrame:fsRect display:YES];
        } completionHandler:^{
            FastDeskWindowController *s = weakSelf;
            if (!s || !s->_streamWindow || s->_closingAnimated || s->_morphGeneration != gen) return;
            s->_morphingFrame = NO;
            [s->_streamWindow setFrame:fsRect display:YES animate:NO];
            [s attachOrbWindowIfNeeded];
            [s layoutViews];
            [s scheduleFsHideTimer];
            [s notifyOrbStateFullscreen:YES visible:(s->_fsPinTopBar || s->_fsTopBarVisible || s->_menuExpanded || s->_topbarHovered) force:YES];
            if (s->_metalView) {
                [s->_streamWindow makeFirstResponder:s->_metalView];
                [s->_metalView updateLocalCursorVisibility];
            }
            [s schedulePresentationOptionsSync:0.05];
        }];
    } else {
        _isFullScreen = NO;
        _morphingFrame = YES;
        _fsTopBarVisible = NO;
        _topbarHovered = NO;
        _menuExpanded = NO;
        _overlayHeight = kTopBarHeight;

        // Detach child orbWindow BEFORE frame morph and styleMask restoration
        [self detachOrbWindowForTransition:YES];
        [self notifyOrbStateFullscreen:NO visible:YES force:YES];
        [self restorePresentationOptionsAsync];

        NSScreen *exitScr = win.screen ?: [NSScreen mainScreen];
        NSRect rawTargetRect = (_savedWindowedFrame.size.width > 100.0)
            ? _savedWindowedFrame
            : NSMakeRect(120, 100, 1280, 820);
        NSRect targetRect = fd_clamp_window_frame(rawTargetRect, exitScr, 520.0, 340.0);

        __weak FastDeskWindowController *weakSelf = self;
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
            ctx.duration = 0.15;
            ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
            [win.animator setFrame:targetRect display:YES];
        } completionHandler:^{
            FastDeskWindowController *s = weakSelf;
            if (!s || !s->_streamWindow || s->_closingAnimated || s->_morphGeneration != gen) return;
            NSWindow *w = s->_streamWindow;
            w.styleMask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                          NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable |
                          NSWindowStyleMaskFullSizeContentView;
            w.titleVisibility = NSWindowTitleHidden;
            w.titlebarAppearsTransparent = YES;
            w.movableByWindowBackground = YES;
            if (s->_topBarBgView) s->_topBarBgView.hidden = NO;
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
                NSRect rawMiniRect = NSMakeRect(targetRect.origin.x, NSMaxY(targetRect) - 340.0, 520.0, 340.0);
                NSRect miniRect = fd_clamp_window_frame(rawMiniRect, w.screen ?: [NSScreen mainScreen], 520.0, 340.0);
                [w setFrame:miniRect display:YES animate:NO];
            } else {
                s->_pendingMiniAfterFsExit = NO;
                [w setFrame:targetRect display:YES animate:NO];
            }
            s->_morphingFrame = NO;
            [w makeKeyAndOrderFront:nil];
            if (s->_metalView) {
                [w makeFirstResponder:s->_metalView];
                [s->_metalView updateLocalCursorVisibility];
            }
            [s attachOrbWindowIfNeeded];
            [s layoutViews];
            [s notifyOrbStateFullscreen:NO visible:YES force:YES];
            [s schedulePresentationOptionsSync:0.06];
        }];
    }
}

- (void)layoutViews {
    if (!_streamWindow || _closingAnimated) return;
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
    if (_topBarBgView) {
        _topBarBgView.hidden = _isFullScreen ? YES : NO;
        if (!_isFullScreen) {
            _topBarBgView.frame = NSMakeRect(0.0, contentBounds.size.height - kTopBarHeight, contentBounds.size.width, kTopBarHeight);
        }
    }
    if (_metalView) {
        _metalView.frame = NSMakeRect(0, 0, contentBounds.size.width, metalH);
    }
    if (_backgroundProbeMode || !_orbWindow || _morphingFrame) return;

    [self attachOrbWindowIfNeeded];
    NSWindow *orb = _orbWindow;
    if (!orb || !_orbAttached) return;

    NSRect targetOrbFrame = [self computeOrbFrame];
    if (!NSEqualRects(orb.frame, targetOrbFrame)) {
        [orb setFrame:targetOrbFrame display:YES animate:NO];
        [_orbSurfaces clipToOrbWindow:orb];
    }

    BOOL showBar = !_morphingFrame && (!_isFullScreen || _fsPinTopBar || _menuExpanded || _fsTopBarVisible || _topbarHovered);
    if (!showBar) _orbSurfaces.hidden = YES;
    if (_isFullScreen) {
        if (showBar) {
            if (!_orbShownState || orb.alphaValue < 0.99 || orb.ignoresMouseEvents) {
                _orbShownState = YES;
                _orbFadeGen++;
                [self cancelOrbHideOrderTimer];
                orb.ignoresMouseEvents = NO;
                orb.alphaValue = 1.0;
                [self notifyOrbStateFullscreen:YES visible:YES force:NO];
            }
        } else {
            if (_orbShownState) {
                _orbShownState = NO;
                uint64_t fadeGen = ++_orbFadeGen;
                [self cancelOrbHideOrderTimer];
                orb.ignoresMouseEvents = YES;
                [self notifyOrbStateFullscreen:YES visible:NO force:NO];
                __weak FastDeskWindowController *weakSelf = self;
                _orbHideOrderTimer = [NSTimer scheduledTimerWithTimeInterval:0.22 repeats:NO block:^(NSTimer *t) {
                    (void)t;
                    FastDeskWindowController *s = weakSelf;
                    if (!s) return;
                    s->_orbHideOrderTimer = nil;
                    if (s->_closingAnimated || atomic_load(&s->_closeRequested)) return;
                    if (s->_orbFadeGen == fadeGen && !s->_orbShownState && s->_orbWindow) {
                        s->_orbWindow.alphaValue = 0.0;
                    }
                }];
            } else {
                orb.ignoresMouseEvents = YES;
                if (!_orbHideOrderTimer && orb.alphaValue > 0.01) {
                    orb.alphaValue = 0.0;
                }
                [self notifyOrbStateFullscreen:YES visible:NO force:NO];
            }
        }
    } else {
        _orbShownState = showBar;
        _orbFadeGen++;
        [self cancelOrbHideOrderTimer];
        orb.ignoresMouseEvents = !showBar;
        orb.alphaValue = showBar ? 1.0 : 0.0;
        [self notifyOrbStateFullscreen:NO visible:showBar force:NO];
    }
}

- (void)windowWillMove:(NSNotification *)n {
    (void)n;
    if (_backgroundProbeMode || _closingAnimated || _morphingFrame) return;
    if (!_topbarDragging) {
        _nativeDragging = YES;
    }
    _isDragging = YES;
    if (_metalView) [_metalView updateLocalCursorVisibility];
    [self cancelFsHideTimer];
    [self armDragSettleWatchdog:0.22];
}

- (void)windowDidMove:(NSNotification *)n {
    (void)n;
    if (_backgroundProbeMode || _closingAnimated || _morphingFrame) return;
    if (_isDragging) {
        [self armDragSettleWatchdog:0.22];
    }
}

- (void)windowWillStartLiveResize:(NSNotification *)n {
    (void)n;
    if (_closingAnimated) return;
    _isLiveResizing = YES;
    if (_metalView) [_metalView updateLocalCursorVisibility];
    [self cancelFsHideTimer];
}

- (void)windowDidResize:(NSNotification *)n {
    (void)n;
    [self layoutViews];
    // A height-only resize can change coverage without resizing the orb.
    if (_orbShownState && (_menuExpanded || _tooltipExpanded)) {
        [self notifyOrbStateFullscreen:_isFullScreen visible:YES force:YES];
    }
}

- (void)windowDidEndLiveResize:(NSNotification *)n {
    (void)n;
    _isLiveResizing = NO;
    [self applyDeferredMiniResizeIfNeeded];
    if (!_morphingFrame) {
        [self layoutViews];
    }
    if (_metalView) [_metalView updateLocalCursorVisibility];
    [self schedulePresentationOptionsSync:0.08];
}

- (void)windowDidChangeScreen:(NSNotification *)n {
    (void)n;
    if (_backgroundProbeMode || _closingAnimated || _morphingFrame || _isDragging) return;
    [self layoutViews];
    if (_metalView) {
        [_metalView updateDrawableSize];
        [_metalView startOrSyncDisplayLink];
    }
    [self schedulePresentationOptionsSync:0.08];
}

- (void)windowDidBecomeKey:(NSNotification *)n {
    (void)n;
    if (_backgroundProbeMode || _closingAnimated) return;
    if (_metalView) [_metalView updateLocalCursorVisibility];
    if (_isFullScreen) {
        // Coalesce asynchronously so Space swipes / Stage Manager transitions never stall on sync SkyLight IPC
        [self schedulePresentationOptionsSync:_spaceTransitioning ? 0.38 : 0.08];
    }
}

- (void)windowDidResignKey:(NSNotification *)n {
    (void)n;
    if (_metalView) {
        [_metalView releaseHeldModifiers];
        [_metalView updateLocalCursorVisibility];
    }
    if (_backgroundProbeMode || _closingAnimated) return;
    if (_isFullScreen) {
        [self schedulePresentationOptionsSync:_spaceTransitioning ? 0.38 : 0.08];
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
    _morphGeneration++;
    _isDragging = NO;
    _topbarDragging = NO;
    _nativeDragging = NO;
    _isLiveResizing = NO;
    _spaceTransitioning = NO;
    atomic_store(&_active, false);

    [self cancelAllTimers];
    [self unregisterSystemObservers];
    if (_isFullScreen) {
        [self restorePresentationOptionsAsync];
    }
    if (_metalView) {
        [_metalView releaseCursorLock];
        [_metalView restoreLocalCursorNow];
        _metalView->_keyCb = NULL;
        [_metalView stopDisplayLink];
    }
    os_unfair_lock_lock(&_statsLock);
    _orbStateCb = NULL;
    _orbStateCtx = NULL;
    os_unfair_lock_unlock(&_statsLock);
    fd_ml_stop_async();

    // Immediately detach shared orb window at 0ms via unified lifecycle helper
    [self releaseOrbWindow];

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
    if (_backgroundProbeMode) {
        win.delegate = nil;
        [win orderOut:nil];
        [win close];
        os_unfair_lock_lock(&_statsLock);
        _streamWindow = nil;
        _metalView = nil;
        os_unfair_lock_unlock(&_statsLock);
        if (releaseCb) releaseCb(releaseCtx);
        return;
    }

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
    _morphGeneration++;
    _isDragging = NO;
    _topbarDragging = NO;
    _nativeDragging = NO;
    _isLiveResizing = NO;
    _spaceTransitioning = NO;
    atomic_store(&_active, false);
    [self cancelAllTimers];
    [self unregisterSystemObservers];
    if (_isFullScreen) {
        [self restorePresentationOptionsAsync];
    }
    if (_metalView) {
        [_metalView releaseCursorLock];
        [_metalView restoreLocalCursorNow];
        _metalView->_keyCb = NULL;
        [_metalView stopDisplayLink];
    }
    os_unfair_lock_lock(&_statsLock);
    _orbStateCb = NULL;
    _orbStateCtx = NULL;
    os_unfair_lock_unlock(&_statsLock);
    fd_ml_stop_async();
    [self releaseOrbWindow];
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
                               FastDeskKeyCallback key_cb,
                               FastDeskClosedCallback closed_cb,
                               void *cb_ctx) {
    FastDeskWindowController *ctrl = [[FastDeskWindowController alloc] init];
    ctrl->_statsLock = OS_UNFAIR_LOCK_INIT;
    ctrl->_fsPinTopBar = [NSUserDefaults.standardUserDefaults boolForKey:kBarPinKey];
    ctrl->_overlayHeight = kTopBarHeight;
    ctrl->_menuExpanded = NO;
    ctrl->_closedCb = closed_cb;
    ctrl->_cbCtx = cb_ctx;
    ctrl->_hudVisible = true;
    ctrl->_hudOpacity = 0.88f;
    atomic_store(&ctrl->_active, true);
    atomic_store(&ctrl->_closeRequested, false);

    NSString *nsTitle = (title ? [NSString stringWithUTF8String:title] : nil) ?: @"FastDesk";
    NSWindow *orbWin = (__bridge NSWindow *)orb_ns_window;

    fd_run_on_main(^{
        if (atomic_load(&ctrl->_closeRequested) || ctrl->_closingAnimated) {
            return;
        }
        BOOL bgProbe = fd_is_background_accessory_mode();
        ctrl->_backgroundProbeMode = bgProbe;

        NSScreen *openScr = [NSScreen mainScreen];
        NSRect desiredRect = NSMakeRect(0, 0, MAX(860.0, width), MAX(540.0, height));
        NSRect clampedFrame = fd_clamp_window_frame(desiredRect, openScr, 520.0, 340.0);
        if (openScr) {
            NSRect vis = openScr.visibleFrame;
            clampedFrame.origin.x = round(vis.origin.x + (vis.size.width - clampedFrame.size.width) * 0.5);
            clampedFrame.origin.y = round(vis.origin.y + (vis.size.height - clampedFrame.size.height) * 0.5);
        }
        NSWindowStyleMask mask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                 NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable |
                                 NSWindowStyleMaskFullSizeContentView;
        FastDeskStreamWindow *win = [[FastDeskStreamWindow alloc] initWithContentRect:clampedFrame
                                                                        styleMask:mask
                                                                          backing:NSBackingStoreBuffered
                                                                            defer:NO];
        win.backgroundProbeMode = bgProbe;
        win.title = nsTitle;
        win.minSize = NSMakeSize(520.0, 340.0);
        win.titleVisibility = NSWindowTitleHidden;
        win.titlebarAppearsTransparent = YES;
        win.movableByWindowBackground = YES;
        win.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
        win.backgroundColor = [NSColor colorWithRed:0.906 green:0.914 blue:0.929 alpha:1.0];
        win.releasedWhenClosed = NO;
        win.acceptsMouseMovedEvents = !bgProbe;
        win.collectionBehavior = bgProbe
            ? (NSWindowCollectionBehaviorFullScreenNone | NSWindowCollectionBehaviorStationary | NSWindowCollectionBehaviorIgnoresCycle)
            : NSWindowCollectionBehaviorFullScreenNone;
        win.delegate = ctrl;
        [win setFrame:fd_clamp_window_frame(win.frame, openScr, 520.0, 340.0) display:NO animate:NO];

        NSButton *zoomBtn = [win standardWindowButton:NSWindowZoomButton];
        if (zoomBtn) {
            zoomBtn.target = ctrl;
            zoomBtn.action = @selector(toggleCustomFullScreen:);
        }

        NSView *root = [[NSView alloc] initWithFrame:win.contentView.bounds];
        root.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        root.wantsLayer = YES;
        root.layer.backgroundColor = [NSColor colorWithRed:0.906 green:0.914 blue:0.929 alpha:1.0].CGColor;

        FastDeskTopBarBgView *topBarBg = [[FastDeskTopBarBgView alloc]
            initWithFrame:NSMakeRect(0.0, root.bounds.size.height - kTopBarHeight, root.bounds.size.width, kTopBarHeight)];
        [root addSubview:topBarBg];

        NSRect metalRect = NSMakeRect(0, 0, root.bounds.size.width, MAX(100.0, root.bounds.size.height - kTopBarHeight));
        FastDeskMetalView *mv = [[FastDeskMetalView alloc] initWithFrame:metalRect];
        mv.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        mv->_keyCb = key_cb;
        mv->_cbCtx = cb_ctx;
        mv->_controller = ctrl;
        [root addSubview:mv];
        if (orbWin && !bgProbe) {
            ctrl->_orbSurfaces = [[FDOrbSurfaces alloc] initWithFrame:root.bounds];
            ctrl->_orbSurfaces.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
            ctrl->_orbSurfaces.hidden = YES;
            [root addSubview:ctrl->_orbSurfaces];
        }
        win.contentView = root;

        os_unfair_lock_lock(&ctrl->_statsLock);
        ctrl->_streamWindow = win;
        ctrl->_topBarBgView = topBarBg;
        ctrl->_metalView = mv;
        bool initHudVis = ctrl->_hudVisible;
        float initHudOp = ctrl->_hudOpacity;
        os_unfair_lock_unlock(&ctrl->_statsLock);
        atomic_store(&mv->_showHud, initHudVis);
        [mv setHudVisible:initHudVis ? YES : NO targetAlpha:(CGFloat)initHudOp animated:NO];
        NSRect finalFrame = win.frame;
        ctrl->_savedNormalFrame = finalFrame;

        if (!bgProbe) {
            [ctrl registerSystemObservers];
        }

        if (bgProbe) {
            // Accessory background probe mode: order behind user windows, never steal focus or trigger Stage Manager exit.
            ctrl->_morphingFrame = NO;
            win.alphaValue = 1.0;
            [win setFrame:finalFrame display:YES animate:NO];
            [win orderBack:nil];
        } else {
            uint64_t gen = ++ctrl->_morphGeneration;
            ctrl->_morphingFrame = YES;

            NSRect startFrame = NSInsetRect(
                finalFrame,
                round(finalFrame.size.width * 0.014),
                round(finalFrame.size.height * 0.014)
            );
            [win setFrame:startFrame display:NO animate:NO];
            win.alphaValue = 0.0;

            if (orbWin) {
                ctrl->_orbWindow = orbWin;
                // Keep orb detached and hidden until open morph finishes cleanly
                [ctrl detachOrbWindowForTransition:YES];
            }

            [win makeKeyAndOrderFront:nil];
            [win makeFirstResponder:mv];

            [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
                ctx.duration = 0.14;
                ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
                win.animator.alphaValue = 1.0;
                [win.animator setFrame:finalFrame display:YES];
            } completionHandler:^{
                if (!ctrl->_closingAnimated && ctrl->_streamWindow && ctrl->_morphGeneration == gen) {
                    ctrl->_morphingFrame = NO;
                    [ctrl->_streamWindow setFrame:finalFrame display:YES animate:NO];
                    [ctrl attachOrbWindowIfNeeded];
                    [ctrl layoutViews];
                    [ctrl schedulePresentationOptionsSync:0.08];
                }
            }];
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
        if (expanded && height <= 120.0) {
            ctrl->_tooltipExpanded = YES;
            ctrl->_overlayHeight = (height > kTopBarHeight ? height : 108.0);
            [ctrl cancelFsHideTimer];
            ctrl->_fsTopBarVisible = YES;
            [ctrl layoutViews];
            return;
        }
        BOOL wasMenuExpanded = ctrl->_menuExpanded;
        ctrl->_tooltipExpanded = NO;
        ctrl->_menuExpanded = expanded ? YES : NO;
        ctrl->_overlayHeight = expanded ? (height > kTopBarHeight ? height : 620.0) : kTopBarHeight;
        if (expanded) {
            [ctrl cancelFsHideTimer];
            ctrl->_fsTopBarVisible = YES;
        }
        [ctrl layoutViews];
        if (ctrl->_metalView) {
            [ctrl->_metalView updateLocalCursorVisibility];
        }
        if (expanded && !ctrl->_backgroundProbeMode && ctrl->_orbWindow && ctrl->_orbWindow.isVisible) {
            fd_ensure_orb_accepts_first_mouse(ctrl->_orbWindow);
            [ctrl->_orbWindow makeKeyWindow];
        } else if (!expanded && wasMenuExpanded && ctrl->_streamWindow && ctrl->_metalView && !ctrl->_backgroundProbeMode) {
            [ctrl->_streamWindow makeKeyWindow];
            [ctrl->_streamWindow makeFirstResponder:ctrl->_metalView];
            if (ctrl->_isFullScreen) {
                [ctrl schedulePresentationOptionsSync:0.06];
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

void fastdesk_mac_set_topbar_dragging(void *handle, bool dragging) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        [ctrl setTopbarDragging:dragging ? YES : NO];
    });
}

void fastdesk_mac_move_stream_by(void *handle, double dx, double dy) {
    if (!handle || !isfinite(dx) || !isfinite(dy)) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested) || ctrl->_morphingFrame || ctrl->_spaceTransitioning) {
            return;
        }
        if (ctrl->_streamWindow && !ctrl->_isFullScreen) {
            ctrl->_topbarDragging = YES;
            ctrl->_isDragging = YES;
            [ctrl cancelFsHideTimer];
            [ctrl attachOrbWindowIfNeeded];
            [ctrl armDragSettleWatchdog:0.30];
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
    os_unfair_lock_lock(&ctrl->_statsLock);
    ctrl->_hudVisible = show_hud;
    float hudOp = ctrl->_hudOpacity;
    os_unfair_lock_unlock(&ctrl->_statsLock);
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        if (ctrl->_metalView) {
            atomic_store(&ctrl->_metalView->_privacy, privacy);
            atomic_store(&ctrl->_metalView->_chroma444, chroma444);
            atomic_store(&ctrl->_metalView->_showHud, show_hud);
            bool isMini = ctrl->_miniMode || (ctrl->_metalView.bounds.size.width < 580.0);
            [ctrl->_metalView setHudVisible:(show_hud && !isMini) ? YES : NO targetAlpha:(CGFloat)hudOp animated:YES];
        }
    });
}

void fastdesk_mac_set_hud_opacity(void *handle, float opacity) {
    if (!handle) return;
    float clamped = opacity < 0.15f ? 0.15f : (opacity > 1.0f ? 1.0f : opacity);
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    os_unfair_lock_lock(&ctrl->_statsLock);
    ctrl->_hudOpacity = clamped;
    os_unfair_lock_unlock(&ctrl->_statsLock);
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        if (ctrl->_metalView && ctrl->_metalView->_hudBox && ctrl->_metalView->_hudTargetVisible) {
            ctrl->_metalView->_hudBox.alphaValue = (CGFloat)clamped;
        }
    });
}

void fastdesk_mac_set_display_filter(void *handle, int32_t mode, float strength) {
    int32_t cleanMode = (mode >= 0 && mode <= 5) ? mode : 0;
    float cleanStrength = strength < 0.0f ? 0.0f : (strength > 1.0f ? 1.0f : strength);
    atomic_store(&g_fd_display_filter_mode, cleanMode);
    atomic_store(&g_fd_display_filter_strength, cleanStrength);
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    FastDeskMetalView *mv = ctrl->_metalView;
    if (mv) {
        atomic_store(&mv->_filterMode, cleanMode);
        atomic_store(&mv->_filterStrength, cleanStrength);
        atomic_store(&mv->_forceRedraw, true);
    }
}

void fastdesk_mac_set_orb_state_callback(void *handle, FastDeskOrbStateCallback cb, void *ctx) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    os_unfair_lock_lock(&ctrl->_statsLock);
    ctrl->_orbStateCb = cb;
    ctrl->_orbStateCtx = ctx;
    os_unfair_lock_unlock(&ctrl->_statsLock);
}

void fastdesk_mac_set_hide_local_cursor(void *handle, bool hide) {
    atomic_store(&g_fd_hide_local_cursor, hide);
    fd_run_on_main(^{
        [[NSNotificationCenter defaultCenter] postNotificationName:kFastDeskHideLocalCursorNotification
                                                            object:nil
                                                          userInfo:@{@"hide": @(hide)}];
    });
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        if (ctrl->_metalView) {
            atomic_store(&ctrl->_metalView->_hideLocalCursor, hide);
            [ctrl->_metalView updateLocalCursorVisibility];
        }
    });
}

void fastdesk_mac_update_video_size(void *handle, uint32_t width, uint32_t height) {
    if (!handle || width == 0 || height == 0) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        if (ctrl->_metalView) {
            atomic_store(&ctrl->_metalView->_videoW, width);
            atomic_store(&ctrl->_metalView->_videoH, height);
            [ctrl->_metalView applyVideoScaleLayout];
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
        if (ctrl->_fsPinTopBar != fs_pin_topbar) {
            ctrl->_fsPinTopBar = fs_pin_topbar;
            [NSUserDefaults.standardUserDefaults setBool:fs_pin_topbar forKey:kBarPinKey];
            if (wasFullScreen) {
                ctrl->_fsTopBarVisible = YES;
                [ctrl scheduleFsHideTimer];
            }
        }
        if (mini_mode && wasFullScreen) {
            // Lock styleMask / fullscreen exit during active drag, live resize, or Space transition
            if (ctrl->_isDragging || ctrl->_isLiveResizing || ctrl->_spaceTransitioning || ctrl->_morphingFrame) {
                ctrl->_pendingMiniSync = YES;
            } else {
                // Apply mini-mode frame deterministically inside toggleCustomFullScreen completion handler
                ctrl->_pendingMiniAfterFsExit = YES;
                [ctrl toggleCustomFullScreen:nil];
            }
            if (ctrl->_metalView) {
                if (read_only) {
                    [ctrl->_metalView releaseRemoteModifiers];
                }
                atomic_store(&ctrl->_metalView->_scaleMode, scale_mode);
                atomic_store(&ctrl->_metalView->_readOnly, read_only);
                [ctrl->_metalView applyVideoScaleLayout];
            }
            return;
        }
        if (ctrl->_metalView) {
            if (read_only) {
                [ctrl->_metalView releaseRemoteModifiers];
            }
            atomic_store(&ctrl->_metalView->_scaleMode, scale_mode);
            atomic_store(&ctrl->_metalView->_readOnly, read_only);
            [ctrl->_metalView applyVideoScaleLayout];
        }
        if (ctrl->_streamWindow && !ctrl->_isFullScreen && !ctrl->_closingAnimated) {
            ctrl->_streamWindow.level = (ctrl->_alwaysOnTop || ctrl->_miniMode)
                ? NSFloatingWindowLevel
                : NSNormalWindowLevel;
            if (ctrl->_isDragging || ctrl->_isLiveResizing || ctrl->_spaceTransitioning || ctrl->_morphingFrame) {
                if (ctrl->_miniMode != oldMini) {
                    ctrl->_pendingMiniSync = YES;
                }
                return;
            }
            NSRect targetFrame = NSZeroRect;
            BOOL animateResize = NO;
            if (ctrl->_miniMode && !oldMini) {
                ctrl->_savedNormalFrame = ctrl->_streamWindow.frame;
                NSRect cur = ctrl->_streamWindow.frame;
                CGFloat topY = NSMaxY(cur);
                targetFrame = fd_clamp_window_frame(NSMakeRect(cur.origin.x, topY - 340.0, 520.0, 340.0),
                                                    ctrl->_streamWindow.screen ?: [NSScreen mainScreen], 520.0, 340.0);
                animateResize = YES;
            } else if (!ctrl->_miniMode && oldMini && ctrl->_savedNormalFrame.size.width > 100.0) {
                targetFrame = fd_clamp_window_frame(ctrl->_savedNormalFrame,
                                                    ctrl->_streamWindow.screen ?: [NSScreen mainScreen], 520.0, 340.0);
                animateResize = YES;
            }
            if (animateResize) {
                uint64_t gen = ++ctrl->_morphGeneration;
                ctrl->_morphingFrame = YES;
                [ctrl detachOrbWindowForTransition:YES];
                NSWindow *w = ctrl->_streamWindow;
                [NSAnimationContext runAnimationGroup:^(NSAnimationContext *ctx) {
                    ctx.duration = 0.15;
                    ctx.timingFunction = [CAMediaTimingFunction functionWithControlPoints:0.22 :1.0 :0.36 :1.0];
                    [w.animator setFrame:targetFrame display:YES];
                } completionHandler:^{
                    if (!ctrl->_closingAnimated && ctrl->_streamWindow && ctrl->_morphGeneration == gen) {
                        ctrl->_morphingFrame = NO;
                        [ctrl->_streamWindow setFrame:targetFrame display:YES animate:NO];
                        [ctrl attachOrbWindowIfNeeded];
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

void fastdesk_mac_set_mouse_mode(void *handle, bool locked_relative) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested)) return;
        if (ctrl->_metalView) {
            atomic_store(&ctrl->_metalView->_lockedRelative, locked_relative);
            if (!locked_relative) {
                [ctrl->_metalView releaseCursorLock];
            }
            [ctrl->_metalView updateLocalCursorVisibility];
        }
    });
}

// Called on the main thread. Only acknowledge surfaces installed for this
// window mode, so an old WebView layout cannot leak into a new fullscreen mode.
uint32_t fastdesk_mac_set_orb_glass(void *handle, const FDOrbRect *rects, double width, bool fullscreen) {
    if (!handle || !rects || ![NSThread isMainThread] || !isfinite(width) || width <= 0) return 0;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    NSWindow *orb = ctrl->_orbWindow;
    if (!orb || !ctrl->_orbAttached || !ctrl->_orbShownState || ctrl->_morphingFrame ||
        ctrl->_closingAnimated || atomic_load(&ctrl->_closeRequested) || fullscreen != ctrl->_isFullScreen) return 0;
    return [ctrl->_orbSurfaces updateRects:rects viewportWidth:width orbWindow:orb];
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

void fastdesk_mac_get_window_screen_pixels(void *handle, int *out_w, int *out_h) {
    __block int pw = 0;
    __block int ph = 0;
    if (handle) {
        FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
        void (^work)(void) = ^{
            NSScreen *scr = (ctrl->_streamWindow ? ctrl->_streamWindow.screen : nil) ?: [NSScreen mainScreen];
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
    }
    if (pw < 640 || ph < 480) {
        fastdesk_mac_get_main_screen_pixels(out_w, out_h);
        return;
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

// Only the decoded remote surface, never the user's local desktop or toolbar.
// The caller takes ownership of a single frame and performs recognition off-thread.
void *fastdesk_mac_copy_voice_frame(void *handle) {
    if (!handle) return NULL;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    os_unfair_lock_lock(&ctrl->_statsLock);
    FastDeskMetalView *view = ctrl->_metalView;
    os_unfair_lock_unlock(&ctrl->_statsLock);
    if (!view || atomic_load(&view->_readOnly)) return NULL;
    if (!view->_videoView.hidden) {
        if (@available(macOS 14.4, *)) {
            return [view->_videoLayer.sampleBufferRenderer copyDisplayedPixelBuffer];
        }
        return NULL;
    }
    os_unfair_lock_lock(&view->_vidLock);
    CVPixelBufferRef frame = view->_currentPB ? CVPixelBufferRetain(view->_currentPB) : NULL;
    os_unfair_lock_unlock(&view->_vidLock);
    return frame;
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
        double mFps = 0, mFrm = 0, p99Ms = 0, low1Fps = 0;
        if (atomic_load(&mv->_metalVideoActive)) {
            [mv getMetalPacingStats:&mFps frameMs:&mFrm p99Ms:&p99Ms low1Fps:&low1Fps];
        } else {
            fd_ml_get_smoothness_stats(&p99Ms, &low1Fps);
        }
        out->stream_connected = mlConn;
        out->measured_fps = mlConn ? (mFps > 0.5 ? mFps : mlFps) : atomic_load(&mv->_measuredFps);
        out->frame_time_ms = mlConn ? (mFrm > 0.2 ? mFrm : mlFrm) : atomic_load(&mv->_frameTimeMs);
        out->frame_time_p99_ms = p99Ms;
        out->fps_1pct_low = low1Fps;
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

void fastdesk_mac_attach_core_session(void *handle,
                                      int width,
                                      int height,
                                      int fps,
                                      bool is_hevc,
                                      bool chroma444,
                                      bool ten_bit,
                                      FastDeskCoreInputCallback input_cb) {
    if (!handle) return;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    fd_run_on_main(^{
        if (atomic_load(&ctrl->_closeRequested) || ctrl->_closingAnimated) return;
        if (ctrl->_metalView) {
            fd_core_start(ctrl->_metalView, width, height, fps, is_hevc, chroma444, ten_bit, input_cb);
        }
    });
}

uint32_t fastdesk_mac_get_window_id(void *handle) {
    if (!handle) return 0;
    FastDeskWindowController *ctrl = (__bridge FastDeskWindowController *)handle;
    __block uint32_t wid = 0;
    void (^work)(void) = ^{
        if (ctrl->_streamWindow) {
            wid = (uint32_t)[ctrl->_streamWindow windowNumber];
        }
    };
    if ([NSThread isMainThread]) work();
    else dispatch_sync(dispatch_get_main_queue(), work);
    return wid;
}

void fastdesk_mac_pump_app(double seconds) {
    NSApplication *app = [NSApplication sharedApplication];
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        // Accessory policy: no Dock icon, never steals focus, never triggers Stage Manager exit.
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [app finishLaunching];
    });
    NSDate *until = [NSDate dateWithTimeIntervalSinceNow:seconds];
    while ([until timeIntervalSinceNow] > 0) {
        NSEvent *ev = [app nextEventMatchingMask:NSEventMaskAny
                                       untilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]
                                          inMode:NSDefaultRunLoopMode
                                         dequeue:YES];
        if (ev) [app sendEvent:ev];
        [app updateWindows];
    }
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

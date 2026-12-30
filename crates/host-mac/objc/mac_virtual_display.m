#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#import <dispatch/dispatch.h>
#import <objc/runtime.h>

#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct FdMacDisplayInfo {
    uint32_t display_id;
    char name[128];
    int width;
    int height;
    int fps;
    int left;
    int top;
    int is_primary;
    int bounds_width;
    int bounds_height;
};

@protocol FdVDispDescriptor
- (void)setQueue:(dispatch_queue_t)queue;
- (void)setName:(NSString *)name;
- (void)setVendorID:(unsigned int)value;
- (void)setProductID:(unsigned int)value;
- (void)setSerialNum:(unsigned int)value;
- (void)setSerialNumber:(unsigned int)value;
- (void)setMaxPixelsWide:(unsigned int)value;
- (void)setMaxPixelsHigh:(unsigned int)value;
- (void)setSizeInMillimeters:(CGSize)value;
- (void)setRedPrimary:(CGPoint)value;
- (void)setGreenPrimary:(CGPoint)value;
- (void)setBluePrimary:(CGPoint)value;
- (void)setWhitePoint:(CGPoint)value;
@end

@protocol FdVDispSettings
- (void)setModes:(NSArray *)modes;
- (void)setHiDPI:(unsigned int)value;
@end

@protocol FdVDispMode
- (instancetype)initWithWidth:(unsigned int)width
                       height:(unsigned int)height
                  refreshRate:(double)refreshRate;
@end

@protocol FdVDispDisplay
- (instancetype)initWithDescriptor:(id<FdVDispDescriptor>)descriptor;
- (BOOL)applySettings:(id<FdVDispSettings>)settings;
- (CGDirectDisplayID)displayID;
@end

typedef struct {
    Class descriptor;
    Class settings;
    Class mode;
    Class display;
} FdVDispClasses;

typedef struct {
    CGDirectDisplayID id;
    int32_t left;
    int32_t top;
    int width;
    int height;
    int logical_w;
    int logical_h;
    int fps;
    double refresh_rate;
    CGDirectDisplayID mirrors;
    int is_primary;
} FdBaselineDisplay;

static pthread_mutex_t g_vdisp_mutex = PTHREAD_MUTEX_INITIALIZER;
static id<FdVDispDisplay> g_vdisplay = nil;
static CGDirectDisplayID g_vdisplay_id = kCGNullDirectDisplay;
static bool g_mirroring = false;
static FdBaselineDisplay g_baseline[16];
static int g_baseline_count = 0;
static _Atomic uint64_t g_teardown_gen = 0;

static bool fd_has_methods(Class cls, const SEL methods[], size_t count) {
    if (!cls) return false;
    for (size_t i = 0; i < count; i++) {
        if (!class_getInstanceMethod(cls, methods[i])) return false;
    }
    return true;
}

static bool fd_resolve_vdisp_classes(FdVDispClasses *out) {
    out->descriptor = NSClassFromString(@"CGVirtualDisplayDescriptor");
    out->settings = NSClassFromString(@"CGVirtualDisplaySettings");
    out->mode = NSClassFromString(@"CGVirtualDisplayMode");
    out->display = NSClassFromString(@"CGVirtualDisplay");
    const SEL descMethods[] = {
        @selector(setQueue:), @selector(setName:), @selector(setVendorID:),
        @selector(setProductID:), @selector(setSerialNum:), @selector(setMaxPixelsWide:),
        @selector(setMaxPixelsHigh:), @selector(setSizeInMillimeters:),
        @selector(setRedPrimary:), @selector(setGreenPrimary:), @selector(setBluePrimary:),
        @selector(setWhitePoint:),
    };
    const SEL settingsMethods[] = { @selector(setModes:), @selector(setHiDPI:) };
    const SEL modeMethods[] = { @selector(initWithWidth:height:refreshRate:) };
    const SEL displayMethods[] = {
        @selector(initWithDescriptor:), @selector(applySettings:), @selector(displayID),
    };
    return fd_has_methods(out->descriptor, descMethods, sizeof(descMethods) / sizeof(descMethods[0])) &&
           fd_has_methods(out->settings, settingsMethods, sizeof(settingsMethods) / sizeof(settingsMethods[0])) &&
           fd_has_methods(out->mode, modeMethods, sizeof(modeMethods) / sizeof(modeMethods[0])) &&
           fd_has_methods(out->display, displayMethods, sizeof(displayMethods) / sizeof(displayMethods[0]));
}

static bool fd_is_display_online(CGDirectDisplayID target) {
    if (target == kCGNullDirectDisplay) return false;
    CGDirectDisplayID ids[32];
    uint32_t count = 0;
    if (CGGetOnlineDisplayList(32, ids, &count) != kCGErrorSuccess) return false;
    for (uint32_t i = 0; i < count; i++) {
        if (ids[i] == target) return true;
    }
    return false;
}

static void fd_snapshot_baseline_locked(CGDirectDisplayID ignore_id) {
    g_baseline_count = 0;
    CGDirectDisplayID ids[16];
    uint32_t count = 0;
    if (CGGetOnlineDisplayList(16, ids, &count) != kCGErrorSuccess) return;
    CGDirectDisplayID main_id = CGMainDisplayID();
    for (uint32_t i = 0; i < count && g_baseline_count < 16; i++) {
        CGDirectDisplayID did = ids[i];
        if (did == ignore_id) continue;
        // Never snapshot our own virtual display as a physical baseline.
        if (CGDisplayVendorNumber(did) == 0x4644 && CGDisplayModelNumber(did) == 0x5644) continue;
        if (!CGDisplayIsActive(did) && CGDisplayMirrorsDisplay(did) == kCGNullDirectDisplay) continue;
        CGRect b = CGDisplayBounds(did);
        CGDisplayModeRef mode = CGDisplayCopyDisplayMode(did);
        int pw = mode ? (int)CGDisplayModeGetPixelWidth(mode) : (int)CGDisplayPixelsWide(did);
        int ph = mode ? (int)CGDisplayModeGetPixelHeight(mode) : (int)CGDisplayPixelsHigh(did);
        int lw = mode ? (int)CGDisplayModeGetWidth(mode) : (int)b.size.width;
        int lh = mode ? (int)CGDisplayModeGetHeight(mode) : (int)b.size.height;
        double rr = mode ? CGDisplayModeGetRefreshRate(mode) : 60.0;
        if (mode) CGDisplayModeRelease(mode);
        if (pw < 320 || ph < 240) continue;
        FdBaselineDisplay *dst = &g_baseline[g_baseline_count++];
        dst->id = did;
        dst->left = (int32_t)b.origin.x;
        dst->top = (int32_t)b.origin.y;
        dst->width = pw;
        dst->height = ph;
        dst->logical_w = lw;
        dst->logical_h = lh;
        dst->fps = (rr >= 24.0 && rr <= 240.0) ? (int)(rr + 0.5) : 60;
        dst->refresh_rate = rr;
        dst->mirrors = CGDisplayMirrorsDisplay(did);
        dst->is_primary = (did == main_id) ? 1 : 0;
    }
}

static void fd_restore_display_mode_locked(
    CGDirectDisplayID did,
    int lw,
    int lh,
    int pw,
    int ph,
    double wanted_rr
) {
    if (pw < 320 || ph < 240 || lw < 320 || lh < 240) return;
    CGDisplayModeRef cur = CGDisplayCopyDisplayMode(did);
    if (cur) {
        int cur_pw = (int)CGDisplayModeGetPixelWidth(cur);
        int cur_ph = (int)CGDisplayModeGetPixelHeight(cur);
        int cur_lw = (int)CGDisplayModeGetWidth(cur);
        int cur_lh = (int)CGDisplayModeGetHeight(cur);
        double cur_rr = CGDisplayModeGetRefreshRate(cur);
        CGDisplayModeRelease(cur);
        bool rr_ok = (wanted_rr <= 0.0) || (fabs(cur_rr - wanted_rr) < 2.0);
        if (cur_pw == pw && cur_ph == ph && cur_lw == lw && cur_lh == lh && rr_ok) return;
    }
    NSDictionary *opts = @{ (id)kCGDisplayShowDuplicateLowResolutionModes: @YES };
    CFArrayRef modes = CGDisplayCopyAllDisplayModes(did, (__bridge CFDictionaryRef)opts);
    if (!modes) return;
    CGDisplayModeRef best = NULL;
    double best_rr_diff = 1e9;
    CFIndex n = CFArrayGetCount(modes);
    for (CFIndex i = 0; i < n; i++) {
        CGDisplayModeRef m = (CGDisplayModeRef)CFArrayGetValueAtIndex(modes, i);
        if (!CGDisplayModeIsUsableForDesktopGUI(m)) continue;
        if ((int)CGDisplayModeGetPixelWidth(m) == pw &&
            (int)CGDisplayModeGetPixelHeight(m) == ph &&
            (int)CGDisplayModeGetWidth(m) == lw &&
            (int)CGDisplayModeGetHeight(m) == lh) {
            double rr = CGDisplayModeGetRefreshRate(m);
            double diff = wanted_rr > 0.0 ? fabs(rr - wanted_rr) : -rr;
            if (!best || diff < best_rr_diff) {
                best = m;
                best_rr_diff = diff;
            }
        }
    }
    if (!best) {
        for (CFIndex i = 0; i < n; i++) {
            CGDisplayModeRef m = (CGDisplayModeRef)CFArrayGetValueAtIndex(modes, i);
            if ((int)CGDisplayModeGetWidth(m) == lw && (int)CGDisplayModeGetHeight(m) == lh) {
                best = m;
                break;
            }
        }
    }
    if (best) {
        CGDisplayConfigRef mcfg = NULL;
        if (CGBeginDisplayConfiguration(&mcfg) == kCGErrorSuccess && mcfg) {
            CGConfigureDisplayWithDisplayMode(mcfg, did, best, NULL);
            CGCompleteDisplayConfiguration(mcfg, kCGConfigureForSession);
        }
    }
    CFRelease(modes);
}

static void fd_unmirror_physical_locked(void) {
    if (g_baseline_count <= 0) return;
    CGDisplayConfigRef cfg = NULL;
    if (CGBeginDisplayConfiguration(&cfg) != kCGErrorSuccess || !cfg) return;
    for (int i = 0; i < g_baseline_count; i++) {
        FdBaselineDisplay *b = &g_baseline[i];
        if (!fd_is_display_online(b->id)) continue;
        CGDirectDisplayID mirror_target = (b->mirrors != g_vdisplay_id) ? b->mirrors : kCGNullDirectDisplay;
        CGConfigureDisplayMirrorOfDisplay(cfg, b->id, mirror_target);
        if (mirror_target == kCGNullDirectDisplay) {
            CGConfigureDisplayOrigin(cfg, b->id, b->left, b->top);
        }
    }
    CGCompleteDisplayConfiguration(cfg, kCGConfigureForSession);
    g_mirroring = false;
}

static void fd_restore_physical_locked(void) {
    if (g_baseline_count <= 0) return;
    fd_unmirror_physical_locked();
    for (int i = 0; i < g_baseline_count; i++) {
        FdBaselineDisplay *b = &g_baseline[i];
        if (!fd_is_display_online(b->id)) continue;
        if (b->mirrors == kCGNullDirectDisplay || b->mirrors == g_vdisplay_id) {
            fd_restore_display_mode_locked(b->id, b->logical_w, b->logical_h, b->width, b->height, b->refresh_rate);
        }
    }
}

static bool fd_display_has_mode(CGDirectDisplayID target) {
    if (!fd_is_display_online(target)) return false;
    CGRect b = CGDisplayBounds(target);
    return b.size.width >= 320.0 && b.size.height >= 240.0;
}

static bool fd_select_hidpi_mode(CGDirectDisplayID vid, int eff_w, int eff_h) {
    NSDictionary *opts = @{ (id)kCGDisplayShowDuplicateLowResolutionModes: @YES };
    CFArrayRef modes = CGDisplayCopyAllDisplayModes(vid, (__bridge CFDictionaryRef)opts);
    if (!modes) return false;
    CFIndex n = CFArrayGetCount(modes);
    int want_lw = eff_w / 2;
    int want_lh = eff_h / 2;
    // Try usable 2x HiDPI modes first (macOS can list duplicate unusable modes with the same dims).
    for (int pass = 0; pass < 2; pass++) {
        for (CFIndex i = 0; i < n; i++) {
            CGDisplayModeRef m = (CGDisplayModeRef)CFArrayGetValueAtIndex(modes, i);
            bool usable = CGDisplayModeIsUsableForDesktopGUI(m);
            if ((pass == 0 && !usable) || (pass == 1 && usable)) continue;
            size_t pw = CGDisplayModeGetPixelWidth(m);
            size_t ph = CGDisplayModeGetPixelHeight(m);
            size_t lw = CGDisplayModeGetWidth(m);
            size_t lh = CGDisplayModeGetHeight(m);
            if ((int)pw == eff_w && (int)ph == eff_h && (int)lw == want_lw && (int)lh == want_lh) {
                CGDisplayConfigRef cfg = NULL;
                if (CGBeginDisplayConfiguration(&cfg) == kCGErrorSuccess && cfg) {
                    if (CGConfigureDisplayWithDisplayMode(cfg, vid, m, NULL) == kCGErrorSuccess &&
                        CGCompleteDisplayConfiguration(cfg, kCGConfigureForSession) == kCGErrorSuccess) {
                        CGDisplayModeRef cur = CGDisplayCopyDisplayMode(vid);
                        bool landed = cur && (int)CGDisplayModeGetWidth(cur) == want_lw &&
                                      (int)CGDisplayModeGetPixelWidth(cur) == eff_w;
                        if (cur) CGDisplayModeRelease(cur);
                        if (landed) {
                            CFRelease(modes);
                            return true;
                        }
                    } else {
                        CGCancelDisplayConfiguration(cfg);
                    }
                }
            }
        }
    }
    CFRelease(modes);
    return false;
}

static void fd_release_vdisplay_only_locked(void) {
    CGDirectDisplayID old_id = g_vdisplay_id;
    if (g_mirroring) {
        fd_unmirror_physical_locked();
    }
    // Drain an inner autorelease pool so CGVirtualDisplay deallocates immediately rather than
    // lingering online until the caller's pool drains.
    @autoreleasepool {
        g_vdisplay = nil;
    }
    g_vdisplay_id = kCGNullDirectDisplay;
    g_mirroring = false;
    if (old_id != kCGNullDirectDisplay) {
        // Trigger a session display configuration flush so WindowServer removes old_id promptly.
        CGDisplayConfigRef flush_cfg = NULL;
        if (CGBeginDisplayConfiguration(&flush_cfg) == kCGErrorSuccess && flush_cfg) {
            CGCompleteDisplayConfiguration(flush_cfg, kCGConfigureForSession);
        }
        NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 0.6;
        while (fd_is_display_online(old_id) && NSProcessInfo.processInfo.systemUptime < deadline) {
            [NSThread sleepForTimeInterval:0.03];
        }
    }
}

static void fd_teardown_locked(void) {
    bool had_baseline = (g_baseline_count > 0);
    fd_release_vdisplay_only_locked();
    // Restore physical display modes AFTER CGVirtualDisplay is gone so WindowServer's
    // display-removal reconfiguration cannot overwrite our native resolution back to letterbox.
    if (had_baseline) {
        fd_restore_physical_locked();
        [NSThread sleepForTimeInterval:0.12];
        fd_restore_physical_locked();
    } else {
        // Recovery path when tearing down after a stale virtual display left a built-in display mirrored.
        CGDirectDisplayID ids[16];
        uint32_t count = 0;
        if (CGGetOnlineDisplayList(16, ids, &count) == kCGErrorSuccess) {
            CGDisplayConfigRef cfg = NULL;
            bool need_commit = false;
            for (uint32_t i = 0; i < count; i++) {
                CGDirectDisplayID did = ids[i];
                if (CGDisplayIsBuiltin(did) && CGDisplayMirrorsDisplay(did) != kCGNullDirectDisplay) {
                    if (!cfg && CGBeginDisplayConfiguration(&cfg) != kCGErrorSuccess) break;
                    CGConfigureDisplayMirrorOfDisplay(cfg, did, kCGNullDirectDisplay);
                    need_commit = true;
                }
            }
            if (cfg) {
                if (need_commit) CGCompleteDisplayConfiguration(cfg, kCGConfigureForSession);
                else CGCancelDisplayConfiguration(cfg);
            }
        }
    }
    g_baseline_count = 0;
}

bool fd_host_mac_vdisplay_supported(void) {
    @autoreleasepool {
        FdVDispClasses cls;
        return fd_resolve_vdisp_classes(&cls);
    }
}

uint32_t fd_host_mac_vdisplay_id(void) {
    pthread_mutex_lock(&g_vdisp_mutex);
    uint32_t id = (uint32_t)g_vdisplay_id;
    pthread_mutex_unlock(&g_vdisp_mutex);
    return id;
}

bool fd_host_mac_vdisplay_is_mirroring(void) {
    pthread_mutex_lock(&g_vdisp_mutex);
    bool m = g_mirroring;
    pthread_mutex_unlock(&g_vdisp_mutex);
    return m;
}

int fd_host_mac_vdisplay_saved_physical(struct FdMacDisplayInfo *out_arr, int max_count) {
    if (!out_arr || max_count <= 0) return 0;
    pthread_mutex_lock(&g_vdisp_mutex);
    int written = 0;
    for (int i = 0; i < g_baseline_count && written < max_count; i++) {
        FdBaselineDisplay *b = &g_baseline[i];
        struct FdMacDisplayInfo *dst = &out_arr[written];
        memset(dst, 0, sizeof(*dst));
        dst->display_id = (uint32_t)b->id;
        dst->width = b->width;
        dst->height = b->height;
        dst->fps = b->fps;
        dst->left = b->left;
        dst->top = b->top;
        dst->bounds_width = b->logical_w > 0 ? b->logical_w : b->width;
        dst->bounds_height = b->logical_h > 0 ? b->logical_h : b->height;
        dst->is_primary = b->is_primary;
        if (b->is_primary) {
            snprintf(dst->name, sizeof(dst->name), "主显示器");
        } else {
            snprintf(dst->name, sizeof(dst->name), "外接显示器 %d", written + 1);
        }
        written++;
    }
    pthread_mutex_unlock(&g_vdisp_mutex);
    return written;
}

uint32_t fd_host_mac_vdisplay_ensure(int width, int height, int fps, bool mirror_physical) {
    atomic_fetch_add(&g_teardown_gen, 1);
    pthread_mutex_lock(&g_vdisp_mutex);
    uint32_t result = 0;
    @autoreleasepool {
        FdVDispClasses cls;
        if (!fd_resolve_vdisp_classes(&cls)) {
            pthread_mutex_unlock(&g_vdisp_mutex);
            return 0;
        }
        int eff_fps = (fps < 24) ? 60 : (fps > 120 ? 120 : fps);
        int eff_w = width < 640 ? 640 : (width > 3840 ? 3840 : width);
        int eff_h = height < 480 ? 480 : (height > 3840 ? 3840 : height);
        // Enable 2x HiDPI when the half-size logical mode stays safely above macOS's minimum
        // virtual display height (>=480 logical px, i.e. >=960 px tall in landscape, or >=1800 px
        // tall in portrait). Smaller requested sizes use clean 1x logical scaling for large text.
        bool use_hidpi = (eff_w >= 1800 && eff_h >= 960) || (eff_h >= 1800 && eff_w >= 1000);
        if (use_hidpi) {
            eff_w = (eff_w + 2) & ~3;
            eff_h = (eff_h + 2) & ~3;
            if (eff_w > 3840) eff_w = 3840;
            if (eff_h > 3840) eff_h = 3840;
        } else {
            eff_w &= ~1;
            eff_h &= ~1;
        }

        if (g_vdisplay != nil && !fd_is_display_online(g_vdisplay_id)) {
            fd_release_vdisplay_only_locked();
        }
        if (g_vdisplay == nil && g_baseline_count == 0) {
            fd_snapshot_baseline_locked(kCGNullDirectDisplay);
        }

        @try {
            if (g_vdisplay == nil) {
                id<FdVDispDescriptor> desc = [[cls.descriptor alloc] init];
                if (!desc) {
                    fd_teardown_locked();
                    pthread_mutex_unlock(&g_vdisp_mutex);
                    return 0;
                }
                [desc setQueue:dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0)];
                [desc setName:@"FastDesk Virtual Display"];
                [desc setVendorID:0x4644];
                [desc setProductID:0x5644];
                const unsigned int serial = arc4random_uniform(UINT32_MAX - 1) + 1;
                [desc setSerialNum:serial];
                if (class_getInstanceMethod(cls.descriptor, @selector(setSerialNumber:))) {
                    [desc setSerialNumber:serial];
                }
                [desc setMaxPixelsWide:3840];
                [desc setMaxPixelsHigh:3840];
                double mm_w = (double)eff_w * 25.4 / 220.0;
                double mm_h = (double)eff_h * 25.4 / 220.0;
                if (mm_w < 80.0) mm_w = 80.0;
                if (mm_h < 80.0) mm_h = 80.0;
                [desc setSizeInMillimeters:CGSizeMake(mm_w, mm_h)];
                [desc setRedPrimary:CGPointMake(0.64, 0.33)];
                [desc setGreenPrimary:CGPointMake(0.30, 0.60)];
                [desc setBluePrimary:CGPointMake(0.15, 0.06)];
                [desc setWhitePoint:CGPointMake(0.3127, 0.3290)];
                g_vdisplay = [[cls.display alloc] initWithDescriptor:desc];
                g_vdisplay_id = g_vdisplay ? [g_vdisplay displayID] : kCGNullDirectDisplay;
            }

            if (!g_vdisplay || g_vdisplay_id == kCGNullDirectDisplay) {
                fd_teardown_locked();
                pthread_mutex_unlock(&g_vdisp_mutex);
                return 0;
            }

            id<FdVDispSettings> settings = [[cls.settings alloc] init];
            if (!settings) {
                fd_teardown_locked();
                pthread_mutex_unlock(&g_vdisp_mutex);
                return 0;
            }
            NSArray *modes = nil;
            if (use_hidpi) {
                id<FdVDispMode> hi = [[cls.mode alloc] initWithWidth:(unsigned int)(eff_w / 2)
                                                              height:(unsigned int)(eff_h / 2)
                                                         refreshRate:(double)eff_fps];
                if (!hi) {
                    fd_teardown_locked();
                    pthread_mutex_unlock(&g_vdisp_mutex);
                    return 0;
                }
                [settings setHiDPI:1];
                // Pass only the 2x logical mode so macOS cannot auto-promote to a 2x-denser
                // logical mode (e.g. 1080x1920 or 1920x1016 logical with microscopic text).
                modes = @[hi];
            } else {
                id<FdVDispMode> full = [[cls.mode alloc] initWithWidth:(unsigned int)eff_w
                                                                height:(unsigned int)eff_h
                                                           refreshRate:(double)eff_fps];
                if (!full) {
                    fd_teardown_locked();
                    pthread_mutex_unlock(&g_vdisp_mutex);
                    return 0;
                }
                [settings setHiDPI:0];
                modes = @[full];
            }
            [settings setModes:modes];
            if (![g_vdisplay applySettings:settings]) {
                NSLog(@"[FastDesk Host-Mac] CGVirtualDisplay applySettings failed for %dx%d@%d (hidpi=%d)", eff_w, eff_h, eff_fps, use_hidpi ? 1 : 0);
                fd_teardown_locked();
                pthread_mutex_unlock(&g_vdisp_mutex);
                return 0;
            }

            NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 3.0;
            while (!fd_display_has_mode(g_vdisplay_id) && NSProcessInfo.processInfo.systemUptime < deadline) {
                [NSThread sleepForTimeInterval:0.04];
            }
            if (!fd_is_display_online(g_vdisplay_id)) {
                NSLog(@"[FastDesk Host-Mac] CGVirtualDisplay %u did not come online within 3s (%dx%d@%d)", (unsigned)g_vdisplay_id, eff_w, eff_h, eff_fps);
                fd_teardown_locked();
                pthread_mutex_unlock(&g_vdisp_mutex);
                return 0;
            }

            if (mirror_physical) {
                if (g_baseline_count > 0) {
                    CGDisplayConfigRef cfg = NULL;
                    if (CGBeginDisplayConfiguration(&cfg) == kCGErrorSuccess && cfg) {
                        for (int i = 0; i < g_baseline_count; i++) {
                            CGDirectDisplayID pid = g_baseline[i].id;
                            if (pid != g_vdisplay_id && fd_is_display_online(pid)) {
                                CGConfigureDisplayMirrorOfDisplay(cfg, pid, g_vdisplay_id);
                            }
                        }
                        if (CGCompleteDisplayConfiguration(cfg, kCGConfigureForSession) == kCGErrorSuccess) {
                            g_mirroring = true;
                        }
                    }
                }
            } else if (g_mirroring) {
                fd_restore_physical_locked();
            }

            // Select the 2x HiDPI mode AFTER mirroring so mirror negotiation cannot override it
            // back to a 1x full-pixel (tiny-text) mode; retry briefly while modes publish.
            if (use_hidpi) {
                NSTimeInterval modeDeadline = NSProcessInfo.processInfo.systemUptime + 0.6;
                while (!fd_select_hidpi_mode(g_vdisplay_id, eff_w, eff_h) &&
                       NSProcessInfo.processInfo.systemUptime < modeDeadline) {
                    [NSThread sleepForTimeInterval:0.05];
                }
            }

            result = (uint32_t)g_vdisplay_id;
        } @catch (NSException *ex) {
            NSLog(@"[FastDesk Host-Mac] CGVirtualDisplay exception: %@", ex.name);
            fd_teardown_locked();
            result = 0;
        }
    }
    pthread_mutex_unlock(&g_vdisp_mutex);
    return result;
}

void fd_host_mac_vdisplay_teardown(void) {
    atomic_fetch_add(&g_teardown_gen, 1);
    pthread_mutex_lock(&g_vdisp_mutex);
    @autoreleasepool {
        fd_teardown_locked();
    }
    pthread_mutex_unlock(&g_vdisp_mutex);
}

void fd_host_mac_vdisplay_schedule_teardown(uint32_t delay_ms) {
    uint64_t gen = atomic_fetch_add(&g_teardown_gen, 1) + 1;
    if (delay_ms == 0) {
        fd_host_mac_vdisplay_teardown();
        return;
    }
    dispatch_after(
        dispatch_time(DISPATCH_TIME_NOW, (int64_t)delay_ms * (int64_t)NSEC_PER_MSEC),
        dispatch_get_global_queue(QOS_CLASS_UTILITY, 0),
        ^{
            if (atomic_load(&g_teardown_gen) != gen) return;
            pthread_mutex_lock(&g_vdisp_mutex);
            if (atomic_load(&g_teardown_gen) == gen) {
                @autoreleasepool {
                    fd_teardown_locked();
                }
            }
            pthread_mutex_unlock(&g_vdisp_mutex);
        }
    );
}

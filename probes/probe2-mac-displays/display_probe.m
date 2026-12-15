#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#import <dispatch/dispatch.h>
#import <objc/runtime.h>

#include <signal.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// Resolve the same private Core Graphics classes that probe1-mac-vt444 inspects.
// These local protocols specify argument types without linking private class symbols.
@protocol ProbeDescriptor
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

@protocol ProbeSettings
- (void)setModes:(NSArray *)modes;
- (void)setHiDPI:(unsigned int)value;
@end

@protocol ProbeMode
- (instancetype)initWithWidth:(unsigned int)width
                       height:(unsigned int)height
                  refreshRate:(double)refreshRate;
@end

@protocol ProbeDisplay
- (instancetype)initWithDescriptor:(id<ProbeDescriptor>)descriptor;
- (BOOL)applySettings:(id<ProbeSettings>)settings;
- (CGDirectDisplayID)displayID;
@end

enum { probeWidth = 1280, probeHeight = 720, maxDisplays = 64 };
static volatile sig_atomic_t stopSignal;

typedef struct {
    CGDirectDisplayID id;
    CGRect bounds;
    size_t width;
    size_t height;
    double rotation;
    double refreshRate;
    CGDirectDisplayID mirrors;
    bool inMirrorSet;
    bool active;
} Display;

typedef struct {
    CGDirectDisplayID main;
    uint32_t count;
    Display displays[maxDisplays];
} Snapshot;

typedef struct {
    Class descriptor;
    Class settings;
    Class mode;
    Class display;
} VirtualClasses;

static bool readSnapshot(Snapshot *snapshot) {
    CGDirectDisplayID ids[maxDisplays];
    if (CGGetOnlineDisplayList(maxDisplays, ids, &snapshot->count) != kCGErrorSuccess ||
        snapshot->count >= maxDisplays) {
        return false;
    }
    snapshot->main = CGMainDisplayID();
    for (uint32_t i = 0; i < snapshot->count; i++) {
        CGDirectDisplayID id = ids[i];
        CGDisplayModeRef mode = CGDisplayCopyDisplayMode(id);
        snapshot->displays[i] = (Display){
            .id = id,
            .bounds = CGDisplayBounds(id),
            .width = mode ? CGDisplayModeGetPixelWidth(mode) : CGDisplayPixelsWide(id),
            .height = mode ? CGDisplayModeGetPixelHeight(mode) : CGDisplayPixelsHigh(id),
            .rotation = CGDisplayRotation(id),
            .refreshRate = mode ? CGDisplayModeGetRefreshRate(mode) : 0,
            .mirrors = CGDisplayMirrorsDisplay(id),
            .inMirrorSet = CGDisplayIsInMirrorSet(id),
            .active = CGDisplayIsActive(id),
        };
        if (mode) CFRelease(mode);
    }
    return true;
}

static const Display *findDisplay(const Snapshot *snapshot, CGDirectDisplayID id) {
    for (uint32_t i = 0; i < snapshot->count; i++) {
        if (snapshot->displays[i].id == id) return &snapshot->displays[i];
    }
    return NULL;
}

static bool isReady(const Display *display) {
    return display && display->active && !display->inMirrorSet &&
        display->width == probeWidth && display->height == probeHeight;
}

// Ignore only the virtual display owned by this process. Compare every preexisting output.
static bool layoutMatches(const Snapshot *baseline, const Snapshot *now, CGDirectDisplayID ignore) {
    if (baseline->main != now->main ||
        now->count != baseline->count + (findDisplay(now, ignore) != NULL)) {
        return false;
    }
    for (uint32_t i = 0; i < baseline->count; i++) {
        const Display *before = &baseline->displays[i];
        const Display *after = findDisplay(now, before->id);
        if (!after || !CGRectEqualToRect(before->bounds, after->bounds) ||
            before->width != after->width || before->height != after->height ||
            before->rotation != after->rotation || before->refreshRate != after->refreshRate ||
            before->mirrors != after->mirrors || before->inMirrorSet != after->inMirrorSet ||
            before->active != after->active) {
            return false;
        }
    }
    return true;
}

static void printSnapshot(const char *phase, const Snapshot *snapshot) {
    printf("layout=%s displays=%u main=cg:%u\n", phase, snapshot->count, snapshot->main);
    for (uint32_t i = 0; i < snapshot->count; i++) {
        const Display *d = &snapshot->displays[i];
        printf("  id=cg:%u origin=%.0f,%.0f bounds=%.0fx%.0f pixels=%zux%zu hz=%.2f"
               " rotation=%.0f active=%d mirrored=%d mirrors=cg:%u\n",
               d->id, d->bounds.origin.x, d->bounds.origin.y, d->bounds.size.width,
               d->bounds.size.height, d->width, d->height, d->refreshRate, d->rotation,
               d->active, d->inMirrorSet, d->mirrors);
    }
}

static bool hasMethods(Class cls, const SEL methods[], size_t count) {
    if (!cls) return false;
    for (size_t i = 0; i < count; i++) {
        if (!class_getInstanceMethod(cls, methods[i])) {
            printf("virtual_api_missing=%s.%s\n", class_getName(cls), sel_getName(methods[i]));
            return false;
        }
    }
    return true;
}

static bool inspectVirtualAPI(VirtualClasses *classes) {
    classes->descriptor = NSClassFromString(@"CGVirtualDisplayDescriptor");
    classes->settings = NSClassFromString(@"CGVirtualDisplaySettings");
    classes->mode = NSClassFromString(@"CGVirtualDisplayMode");
    classes->display = NSClassFromString(@"CGVirtualDisplay");
    const SEL descriptorMethods[] = {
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
#define HAS_METHODS(cls, methods) hasMethods((cls), (methods), sizeof(methods) / sizeof((methods)[0]))
    const bool descriptorReady = HAS_METHODS(classes->descriptor, descriptorMethods);
    const bool settingsReady = HAS_METHODS(classes->settings, settingsMethods);
    const bool modeReady = HAS_METHODS(classes->mode, modeMethods);
    const bool displayReady = HAS_METHODS(classes->display, displayMethods);
#undef HAS_METHODS
    const bool ready = descriptorReady && settingsReady && modeReady && displayReady;
    printf("virtual_api=%s\n", ready ? "methods_present" : "unavailable");
    return ready;
}

static void handleStop(int signum) {
    if (!stopSignal) stopSignal = signum;
}

static bool observeAttachment(
    const Snapshot *baseline, CGDirectDisplayID target, Snapshot *attached
) {
    const NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 8;
    while (!stopSignal && NSProcessInfo.processInfo.systemUptime < deadline) {
        if (readSnapshot(attached)) {
            if (!layoutMatches(baseline, attached, target)) {
                printSnapshot("unexpected_during_attach", attached);
                return false;
            }
            if (isReady(findDisplay(attached, target))) {
                return true;
            }
        }
        [NSThread sleepForTimeInterval:0.1];
    }
    return false;
}

static bool observeRestoration(const Snapshot *baseline, CGDirectDisplayID target) {
    const NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 8;
    Snapshot restored = {0};
    bool sampled = false;
    unsigned stableSamples = 0;
    while (NSProcessInfo.processInfo.systemUptime < deadline) {
        Snapshot now;
        if (readSnapshot(&now)) {
            restored = now;
            sampled = true;
            // Give WindowServer time to finish publishing the topology after release.
            const bool matches = !findDisplay(&now, target) && layoutMatches(baseline, &now, 0);
            stableSamples = matches ? stableSamples + 1 : 0;
            if (stableSamples == 4) {
                printSnapshot("restored", &now);
                return true;
            }
        } else {
            stableSamples = 0;
        }
        [NSThread sleepForTimeInterval:0.1];
    }
    if (sampled) printSnapshot("not_restored", &restored);
    return false;
}

static int exerciseVirtualDisplay(
    const VirtualClasses *classes, const Snapshot *baseline, int holdSeconds
) {
    const Display *main = findDisplay(baseline, baseline->main);
    if (!main || !main->active) {
        fputs("virtual_result=blocked_no_active_main\n", stderr);
        return 3;
    }
    if (signal(SIGINT, handleStop) == SIG_ERR || signal(SIGTERM, handleStop) == SIG_ERR ||
        signal(SIGHUP, handleStop) == SIG_ERR) {
        fputs("virtual_result=blocked_signal_handlers\n", stderr);
        return 3;
    }

    __attribute__((objc_precise_lifetime)) id<ProbeDisplay> display = nil;
    CGDirectDisplayID target = kCGNullDirectDisplay;
    bool passed = false;
    @try {
        @autoreleasepool {
            id<ProbeDescriptor> descriptor = [[classes->descriptor alloc] init];
            id<ProbeMode> mode = [[classes->mode alloc] initWithWidth:probeWidth
                                                               height:probeHeight
                                                          refreshRate:60];
            id<ProbeSettings> settings = [[classes->settings alloc] init];
            if (!descriptor || !mode || !settings) {
                fputs("virtual_result=descriptor_or_mode_rejected\n", stderr);
                return 1;
            }
            [descriptor setQueue:dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0)];
            [descriptor setName:@"FastDesk Display Probe"];
            [descriptor setVendorID:0x4654];
            [descriptor setProductID:0x5052];
            // Give each run a new identity to avoid a saved display arrangement.
            const unsigned int serial = arc4random_uniform(UINT32_MAX - 1) + 1;
            [descriptor setSerialNum:serial];
            if (class_getInstanceMethod(classes->descriptor, @selector(setSerialNumber:))) {
                [descriptor setSerialNumber:serial];
            }
            [descriptor setMaxPixelsWide:probeWidth];
            [descriptor setMaxPixelsHigh:probeHeight];
            [descriptor setSizeInMillimeters:CGSizeMake(320, 180)];
            [descriptor setRedPrimary:CGPointMake(0.64, 0.33)];
            [descriptor setGreenPrimary:CGPointMake(0.30, 0.60)];
            [descriptor setBluePrimary:CGPointMake(0.15, 0.06)];
            [descriptor setWhitePoint:CGPointMake(0.3127, 0.3290)];
            [settings setHiDPI:0];
            [settings setModes:@[mode]];
            if (!stopSignal) {
                display = [[classes->display alloc] initWithDescriptor:descriptor];
            }
            target = [display displayID];
            Snapshot attached;
            if (!display || target == kCGNullDirectDisplay || findDisplay(baseline, target) ||
                stopSignal || ![display applySettings:settings]) {
                fputs("virtual_result=creation_or_settings_rejected\n", stderr);
            } else if (!observeAttachment(baseline, target, &attached)) {
                fputs("virtual_result=attachment_not_verified\n", stderr);
            } else {
                printSnapshot("attached", &attached);
                printf("virtual_ready id=cg:%u hold_seconds=%d\n", target, holdSeconds);
                const NSTimeInterval deadline =
                    NSProcessInfo.processInfo.systemUptime + holdSeconds;
                passed = true;
                while (!stopSignal && NSProcessInfo.processInfo.systemUptime < deadline) {
                    Snapshot now;
                    if (!readSnapshot(&now)) {
                        fputs("virtual_result=snapshot_unavailable_during_hold\n", stderr);
                        passed = false;
                        break;
                    }
                    if (!layoutMatches(baseline, &now, target)) {
                        printSnapshot("unexpected_during_hold", &now);
                        fputs("virtual_result=layout_changed_during_hold\n", stderr);
                        passed = false;
                        break;
                    }
                    if (!isReady(findDisplay(&now, target))) {
                        printSnapshot("target_changed_during_hold", &now);
                        fputs("virtual_result=target_changed_during_hold\n", stderr);
                        passed = false;
                        break;
                    }
                    [NSThread sleepForTimeInterval:0.25];
                }
            }
        }
    } @catch (NSException *exception) {
        fprintf(stderr, "virtual_result=exception name=%s\n", exception.name.UTF8String);
        passed = false;
    }

    // Dropping the owner detaches only the test display. Never reconfigure other displays.
    display = nil;
    printf("virtual_release id=cg:%u signal=%d\n", target, (int)stopSignal);
    CGDirectDisplayID ownedID = findDisplay(baseline, target) ? kCGNullDirectDisplay : target;
    const bool restored = observeRestoration(baseline, ownedID);
    printf("virtual_result=%s\n", !restored ? "recovery_failed" : passed ? "passed" : "failed");
    return passed && restored ? 0 : 1;
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        setvbuf(stdout, NULL, _IOLBF, 0);
        int holdSeconds = 0;
        if (argc == 3 && strcmp(argv[1], "--virtual") == 0) {
            char *end = NULL;
            long seconds = strtol(argv[2], &end, 10);
            if (end == argv[2] || *end || seconds < 1 || seconds > 600) return 2;
            holdSeconds = (int)seconds;
        } else if (argc != 1 && !(argc == 2 && strcmp(argv[1], "--inspect") == 0)) {
            return 2;
        }

        printf("macos=%s\n", NSProcessInfo.processInfo.operatingSystemVersionString.UTF8String);
        puts("physical_privacy=not_exercised");
        if (@available(macOS 10.15, *)) {
            printf("screen_capture_preflight=%s\n",
                   CGPreflightScreenCaptureAccess() ? "granted" : "not_granted");
        } else {
            puts("screen_capture_preflight=unavailable");
        }
        Snapshot baseline;
        if (!readSnapshot(&baseline)) {
            fputs("layout=unavailable\n", stderr);
            return 1;
        }
        printSnapshot("baseline", &baseline);
        VirtualClasses classes;
        bool apiReady = inspectVirtualAPI(&classes);
        if (holdSeconds == 0) {
            puts("creation=not_tested");
            return 0;
        }
        if (!apiReady) {
            fputs("virtual_result=blocked_api_unavailable\n", stderr);
            return 3;
        }
        return exerciseVirtualDisplay(&classes, &baseline, holdSeconds);
    }
}

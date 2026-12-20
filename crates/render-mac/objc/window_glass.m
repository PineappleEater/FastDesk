// Native glass behind the console sidebar.
//
// macOS 26 and later get Liquid Glass (NSGlassEffectView). Earlier versions get the
// sidebar material (NSVisualEffectView). The glass view sits below the web view, and the
// web view leaves the sidebar panel transparent so the glass shows through. The class is
// looked up at run time, so this file builds with any macOS SDK.

#import <AppKit/AppKit.h>

static NSString *const kFDSidebarGlassId = @"fastdesk.sidebar-glass";

static void fd_glass_on_main(dispatch_block_t block) {
    if ([NSThread isMainThread]) {
        block();
    } else {
        dispatch_async(dispatch_get_main_queue(), block);
    }
}

static NSView *fd_find_sidebar_glass(NSView *container) {
    for (NSView *sub in container.subviews) {
        if ([sub.identifier isEqualToString:kFDSidebarGlassId]) return sub;
    }
    return nil;
}

static void fd_set_glass_radius(NSView *glass, CGFloat radius) {
    if ([glass isKindOfClass:[NSVisualEffectView class]]) {
        glass.wantsLayer = YES;
        glass.layer.cornerRadius = radius;
        glass.layer.cornerCurve = kCACornerCurveContinuous;
        glass.layer.masksToBounds = YES;
    } else {
        [glass setValue:@(radius) forKey:@"cornerRadius"];
    }
}

static NSView *fd_find_webview(NSView *view) {
    if (!view) return nil;
    Class wkClass = NSClassFromString(@"WKWebView");
    if (!wkClass) return nil;
    for (NSView *sub in view.subviews) {
        if ([sub isKindOfClass:wkClass]) return sub;
        NSView *nested = fd_find_webview(sub);
        if (nested) return nested;
    }
    return nil;
}

// CSS pixels to points: the web view's page zoom (the app's UI zoom setting).
static CGFloat fd_page_zoom(NSView *container) {
    NSView *wk = fd_find_webview(container);
    if (wk && [wk respondsToSelector:NSSelectorFromString(@"pageZoom")]) {
        CGFloat zoom = [[wk valueForKey:@"pageZoom"] doubleValue];
        if (zoom > 0.0) return zoom;
    }
    return 1.0;
}

// The CSS panel supplies the tint, including custom surface colors. Leave the
// surrounding web page opaque until the native material is in place.
static int fd_install_glass(NSWindow *win) {
    NSView *container = win.contentView;
    NSView *wk = fd_find_webview(container);
    if (!container || !wk) return 0;

    Class glassClass = NSClassFromString(@"NSGlassEffectView");
    if (!fd_find_sidebar_glass(container)) {
        // Wry normally sets this already. Older versions may still paint white.
        @try {
            [wk setValue:@NO forKey:@"drawsBackground"];
            if ([wk respondsToSelector:NSSelectorFromString(@"setUnderPageBackgroundColor:")]) {
                [wk setValue:NSColor.clearColor forKey:@"underPageBackgroundColor"];
            }
        } @catch (NSException *exception) {
            return 0;
        }

        NSView *glass = nil;
        if (glassClass) {
            glass = [[glassClass alloc] initWithFrame:NSZeroRect];
        } else {
            NSVisualEffectView *material = [[NSVisualEffectView alloc] initWithFrame:NSZeroRect];
            material.material = NSVisualEffectMaterialSidebar;
            material.blendingMode = NSVisualEffectBlendingModeBehindWindow;
            material.state = NSVisualEffectStateFollowsWindowActiveState;
            glass = material;
        }
        if (!glass) return 0;
        glass.identifier = kFDSidebarGlassId;
        glass.autoresizingMask = NSViewHeightSizable | NSViewMaxXMargin;
        [container addSubview:glass positioned:NSWindowBelow relativeTo:nil];
    }
    win.opaque = NO;
    win.backgroundColor = NSColor.clearColor;
    [win invalidateShadow];
    return glassClass ? 2 : 1;
}

// Return the actual result to the page before it makes the sidebar transparent.
int fastdesk_mac_install_sidebar_glass(void *ns_window) {
    if (!ns_window) return 0;
    NSWindow *win = (__bridge NSWindow *)ns_window;
    if ([NSThread isMainThread]) return fd_install_glass(win);
    __block int kind = 0;
    dispatch_sync(dispatch_get_main_queue(), ^{
        kind = fd_install_glass(win);
    });
    return kind;
}

// Places the glass under the sidebar panel. x, y, width, height and radius are CSS pixels
// measured from the top left of the web view.
void fastdesk_mac_set_sidebar_glass_frame(void *ns_window,
                                          double x,
                                          double y,
                                          double width,
                                          double height,
                                          double radius) {
    if (!ns_window) return;
    NSWindow *win = (__bridge NSWindow *)ns_window;
    fd_glass_on_main(^{
        NSView *container = win.contentView;
        NSView *glass = container ? fd_find_sidebar_glass(container) : nil;
        if (!glass) return;
        CGFloat s = fd_page_zoom(container);
        CGFloat px = x * s, py = y * s, pw = width * s, ph = height * s;
        CGFloat top = container.isFlipped ? py : container.bounds.size.height - py - ph;
        glass.frame = NSMakeRect(px, top, MAX(0.0, pw), MAX(0.0, ph));
        glass.hidden = (pw <= 0.0 || ph <= 0.0);
        fd_set_glass_radius(glass, MAX(0.0, radius * s));
    });
}

// Removes the glass and makes the window opaque again.
void fastdesk_mac_remove_sidebar_glass(void *ns_window) {
    if (!ns_window) return;
    NSWindow *win = (__bridge NSWindow *)ns_window;
    fd_glass_on_main(^{
        NSView *container = win.contentView;
        NSView *glass = container ? fd_find_sidebar_glass(container) : nil;
        if (!glass) return;
        [glass removeFromSuperview];
        win.opaque = YES;
        win.backgroundColor = [NSColor windowBackgroundColor];
        [win invalidateShadow];
    });
}

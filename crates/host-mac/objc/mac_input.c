#include <ApplicationServices/ApplicationServices.h>
#include <CoreFoundation/CoreFoundation.h>
#include <CoreGraphics/CoreGraphics.h>
#include <dispatch/dispatch.h>
#include <dlfcn.h>
#include <mach/mach_time.h>
#include <math.h>
#include <os/lock.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>

static os_unfair_lock g_input_lock = OS_UNFAIR_LOCK_INIT;
static double g_mouse_x = 0.0;
static double g_mouse_y = 0.0;
static bool g_mouse_init = false;
static uint64_t g_last_rel_ms = 0;
static uint32_t g_btn_mask = 0; // bit 0=left, bit 1=right, bit 2=middle
static uint64_t g_last_click_ms = 0;
static double g_last_click_x = 0.0;
static double g_last_click_y = 0.0;
static uint8_t g_last_click_btn = 0;
static int64_t g_click_count = 1;
static double g_scroll_rem_y = 0.0;
static double g_scroll_rem_x = 0.0;
static uint64_t g_last_scroll_ms = 0;
static CGEventFlags g_mod_flags = 0;

static CGEventSourceRef get_private_event_source(void) {
    static CGEventSourceRef s_src = NULL;
    static dispatch_once_t s_once;
    dispatch_once(&s_once, ^{
        // Use CombinedSessionState so synthetic cursor/button updates stay synchronized with
        // macOS WindowServer's active session cursor instead of desyncing into a ghost cursor.
        s_src = CGEventSourceCreate(kCGEventSourceStateCombinedSessionState);
        if (s_src) {
            CGEventSourceSetLocalEventsSuppressionInterval(s_src, 0.0);
        }
    });
    return s_src;
}

static uint64_t now_ms(void) {
    static mach_timebase_info_data_t tb = {0};
    if (tb.denom == 0) mach_timebase_info(&tb);
    return (mach_absolute_time() * tb.numer / tb.denom) / 1000000ULL;
}

typedef int32_t (*fd_sls_main_conn_fn)(void);
typedef bool (*fd_sls_cursor_visible_fn)(void);
typedef int32_t (*fd_sls_force_show_fn)(int32_t cid);
typedef int32_t (*fd_sls_set_conn_prop_fn)(int32_t cid, int32_t target, CFStringRef key, CFTypeRef value);

typedef struct {
    fd_sls_cursor_visible_fn is_visible;
    fd_sls_force_show_fn force_show;
    int32_t cid;
    bool ready;
} FdSkyLightCursor;

static const FdSkyLightCursor *get_skylight_cursor(void) {
    static FdSkyLightCursor s_sl = {0};
    static dispatch_once_t s_once;
    dispatch_once(&s_once, ^{
        void *h = dlopen(
            "/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight",
            RTLD_NOLOAD | RTLD_LAZY
        );
        if (!h) {
            h = dlopen("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", RTLD_LAZY);
        }
        if (!h) return;

        fd_sls_main_conn_fn main_conn = (fd_sls_main_conn_fn)dlsym(h, "SLSMainConnectionID");
        fd_sls_cursor_visible_fn is_vis = (fd_sls_cursor_visible_fn)dlsym(h, "SLSCursorIsVisible");
        fd_sls_force_show_fn force_show = (fd_sls_force_show_fn)dlsym(h, "SLSForceShowCursor");
        fd_sls_set_conn_prop_fn set_prop =
            (fd_sls_set_conn_prop_fn)dlsym(h, "SLSSetConnectionProperty");
        if (!main_conn || !is_vis || !force_show || !set_prop) return;

        int32_t cid = main_conn();
        if (cid == 0) return;

        // Authorize this background host connection to reveal the system cursor when a
        // foreground app has obscured (typing) or hidden it; synthetic CGEventPost mouse
        // moves alone do not restore WindowServer's cursor visibility state.
        set_prop(cid, cid, CFSTR("SetsCursorInBackground"), kCFBooleanTrue);
        s_sl.is_visible = is_vis;
        s_sl.force_show = force_show;
        s_sl.cid = cid;
        s_sl.ready = true;
    });
    return &s_sl;
}

static _Atomic uint64_t g_last_force_show_ms = 0;

static void ensure_cursor_visible_for_remote_motion(void) {
    const FdSkyLightCursor *sl = get_skylight_cursor();
    if (!sl->ready) return;
    if (sl->is_visible()) return;
    uint64_t t = now_ms();
    uint64_t prev = atomic_load_explicit(&g_last_force_show_ms, memory_order_relaxed);
    if (prev != 0 && t >= prev && (t - prev) < 4) return;
    atomic_store_explicit(&g_last_force_show_ms, t, memory_order_relaxed);
    sl->force_show(sl->cid);
}

void fd_host_mac_input_prewarm(void) {
    (void)get_private_event_source();
    (void)get_skylight_cursor();
}

static void get_main_display_bounds(double *out_x, double *out_y, double *out_w, double *out_h) {
    CGRect r = CGDisplayBounds(CGMainDisplayID());
    *out_x = r.origin.x;
    *out_y = r.origin.y;
    *out_w = r.size.width > 1.0 ? r.size.width : 1440.0;
    *out_h = r.size.height > 1.0 ? r.size.height : 900.0;
}

static void get_all_displays_union_bounds(
    double *out_min_x,
    double *out_min_y,
    double *out_max_x,
    double *out_max_y
) {
    CGDirectDisplayID ids[16];
    uint32_t count = 0;
    if (CGGetActiveDisplayList(16, ids, &count) == kCGErrorSuccess && count > 0) {
        CGRect u = CGRectNull;
        for (uint32_t i = 0; i < count; i++) {
            CGRect r = CGDisplayBounds(ids[i]);
            if (r.size.width > 1.0 && r.size.height > 1.0) {
                u = CGRectIsNull(u) ? r : CGRectUnion(u, r);
            }
        }
        if (!CGRectIsNull(u) && u.size.width > 1.0 && u.size.height > 1.0) {
            *out_min_x = u.origin.x;
            *out_min_y = u.origin.y;
            *out_max_x = u.origin.x + u.size.width - 1.0;
            *out_max_y = u.origin.y + u.size.height - 1.0;
            return;
        }
    }
    double bx, by, bw, bh;
    get_main_display_bounds(&bx, &by, &bw, &bh);
    *out_min_x = bx;
    *out_min_y = by;
    *out_max_x = bx + bw - 1.0;
    *out_max_y = by + bh - 1.0;
}

static double clamp_d(double v, double lo, double hi) {
    return v < lo ? lo : (v > hi ? hi : v);
}

static void ensure_mouse_pos_locked(void) {
    if (!g_mouse_init) {
        CGEventRef ev = CGEventCreate(NULL);
        if (ev) {
            CGPoint pt = CGEventGetLocation(ev);
            g_mouse_x = pt.x;
            g_mouse_y = pt.y;
            CFRelease(ev);
        }
        g_mouse_init = true;
    }
}

static void sync_mouse_pos_for_rel_locked(uint64_t t) {
    if (!g_mouse_init || (t - g_last_rel_ms) > 120) {
        CGEventRef ev = CGEventCreate(NULL);
        if (ev) {
            CGPoint pt = CGEventGetLocation(ev);
            g_mouse_x = pt.x;
            g_mouse_y = pt.y;
            CFRelease(ev);
        }
        g_mouse_init = true;
    }
    g_last_rel_ms = t;
}

static void post_mouse_motion(double x, double y) {
    os_unfair_lock_lock(&g_input_lock);
    double prev_x = g_mouse_init ? g_mouse_x : x;
    double prev_y = g_mouse_init ? g_mouse_y : y;
    g_mouse_x = x;
    g_mouse_y = y;
    g_mouse_init = true;
    g_last_rel_ms = now_ms();
    CGPoint pt = CGPointMake(x, y);

    CGEventType ty = kCGEventMouseMoved;
    CGMouseButton btn = kCGMouseButtonLeft;
    if (g_btn_mask & 1u) {
        ty = kCGEventLeftMouseDragged;
        btn = kCGMouseButtonLeft;
    } else if (g_btn_mask & 2u) {
        ty = kCGEventRightMouseDragged;
        btn = kCGMouseButtonRight;
    } else if (g_btn_mask & 4u) {
        ty = kCGEventOtherMouseDragged;
        btn = kCGMouseButtonCenter;
    }
    CGEventFlags mods = g_mod_flags;
    os_unfair_lock_unlock(&g_input_lock);

    int64_t delta_x = (int64_t)llround(x) - (int64_t)llround(prev_x);
    int64_t delta_y = (int64_t)llround(y) - (int64_t)llround(prev_y);

    CGEventRef ev = CGEventCreateMouseEvent(get_private_event_source(), ty, pt, btn);
    if (ev) {
        CGEventSetIntegerValueField(ev, kCGMouseEventDeltaX, delta_x);
        CGEventSetIntegerValueField(ev, kCGMouseEventDeltaY, delta_y);
        CGEventSetTimestamp(ev, mach_absolute_time());
        CGEventSetFlags(ev, mods);
        ensure_cursor_visible_for_remote_motion();
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
    ensure_cursor_visible_for_remote_motion();
}

void fd_host_mac_mouse_move_abs_for_display(
    uint32_t display_id,
    int16_t x,
    int16_t y,
    int16_t ref_w,
    int16_t ref_h
) {
    CGDirectDisplayID target = display_id != 0 ? (CGDirectDisplayID)display_id : CGMainDisplayID();
    CGRect r = CGDisplayBounds(target);
    double bx = r.origin.x;
    double by = r.origin.y;
    double bw = r.size.width > 1.0 ? r.size.width : 1440.0;
    double bh = r.size.height > 1.0 ? r.size.height : 900.0;
    double rw = ref_w > 0 ? (double)ref_w : bw;
    double rh = ref_h > 0 ? (double)ref_h : bh;

    // SCStream preserves aspect ratio by centering (bw, bh) inside (rw, rh) with letter/pillarboxing.
    // Un-map through the active fitted content rect so 16:9 <-> 16:10 clicks are pixel-exact.
    double src_aspect = (bh > 1.0) ? (bw / bh) : 1.6;
    double dst_aspect = (rh > 1.0) ? (rw / rh) : src_aspect;
    double content_w = rw, content_h = rh, off_x = 0.0, off_y = 0.0;
    if (dst_aspect > src_aspect + 0.001) {
        content_w = rh * src_aspect;
        off_x = (rw - content_w) * 0.5;
    } else if (dst_aspect + 0.001 < src_aspect) {
        content_h = rw / src_aspect;
        off_y = (rh - content_h) * 0.5;
    }
    double nx = clamp_d(((double)x - off_x) / (content_w > 1.0 ? content_w : 1.0), 0.0, 1.0);
    double ny = clamp_d(((double)y - off_y) / (content_h > 1.0 ? content_h : 1.0), 0.0, 1.0);
    double tx = bx + nx * (bw - 1.0);
    double ty = by + ny * (bh - 1.0);

    post_mouse_motion(tx, ty);
}

void fd_host_mac_mouse_move_abs(int16_t x, int16_t y, int16_t ref_w, int16_t ref_h) {
    fd_host_mac_mouse_move_abs_for_display(0, x, y, ref_w, ref_h);
}

void fd_host_mac_mouse_move_rel_for_display(
    uint32_t display_id,
    int16_t dx,
    int16_t dy,
    int32_t ref_w,
    int32_t ref_h
) {
    double min_x, min_y, max_x, max_y;
    get_all_displays_union_bounds(&min_x, &min_y, &max_x, &max_y);

    os_unfair_lock_lock(&g_input_lock);
    sync_mouse_pos_for_rel_locked(now_ms());
    CGPoint cur = CGPointMake(g_mouse_x, g_mouse_y);
    CGDirectDisplayID target = display_id != 0 ? (CGDirectDisplayID)display_id : kCGNullDirectDisplay;
    if (target == kCGNullDirectDisplay) {
        CGDirectDisplayID hit = kCGNullDirectDisplay;
        uint32_t cnt = 0;
        if (CGGetDisplaysWithPoint(cur, 1, &hit, &cnt) == kCGErrorSuccess && cnt > 0) {
            target = hit;
        } else {
            target = CGMainDisplayID();
        }
    }
    CGRect b = CGDisplayBounds(target);
    double step_x = (double)dx;
    double step_y = (double)dy;
    if (ref_w > 0 && ref_h > 0 && b.size.width > 1.0 && b.size.height > 1.0) {
        double rw = (double)ref_w;
        double rh = (double)ref_h;
        double src_aspect = b.size.width / b.size.height;
        double dst_aspect = rw / rh;
        double content_w = rw, content_h = rh;
        if (dst_aspect > src_aspect + 0.001) {
            content_w = rh * src_aspect;
        } else if (dst_aspect + 0.001 < src_aspect) {
            content_h = rw / src_aspect;
        }
        step_x = (double)dx * (b.size.width / (content_w > 1.0 ? content_w : 1.0));
        step_y = (double)dy * (b.size.height / (content_h > 1.0 ? content_h : 1.0));
    } else if (b.size.width > 1.0) {
        CGDisplayModeRef mode = CGDisplayCopyDisplayMode(target);
        double px_scale = 1.0;
        if (mode) {
            size_t pw = CGDisplayModeGetPixelWidth(mode);
            if ((double)pw > b.size.width * 1.2) {
                px_scale = (double)pw / b.size.width;
            }
            CFRelease(mode);
        }
        step_x = (double)dx / px_scale;
        step_y = (double)dy / px_scale;
    }

    double prev_x = g_mouse_x;
    double prev_y = g_mouse_y;
    double tx, ty;
    if (display_id != 0 && b.size.width > 1.0 && b.size.height > 1.0 && CGRectContainsPoint(b, cur)) {
        tx = clamp_d(g_mouse_x + step_x, b.origin.x, b.origin.x + b.size.width - 1.0);
        ty = clamp_d(g_mouse_y + step_y, b.origin.y, b.origin.y + b.size.height - 1.0);
    } else {
        tx = clamp_d(g_mouse_x + step_x, min_x, max_x);
        ty = clamp_d(g_mouse_y + step_y, min_y, max_y);
    }
    g_mouse_x = tx;
    g_mouse_y = ty;
    g_mouse_init = true;
    CGEventType ty_ev = kCGEventMouseMoved;
    CGMouseButton btn = kCGMouseButtonLeft;
    if (g_btn_mask & 1u) { ty_ev = kCGEventLeftMouseDragged; btn = kCGMouseButtonLeft; }
    else if (g_btn_mask & 2u) { ty_ev = kCGEventRightMouseDragged; btn = kCGMouseButtonRight; }
    else if (g_btn_mask & 4u) { ty_ev = kCGEventOtherMouseDragged; btn = kCGMouseButtonCenter; }
    CGEventFlags mods = g_mod_flags;
    os_unfair_lock_unlock(&g_input_lock);

    int64_t delta_x = (int64_t)llround(step_x);
    int64_t delta_y = (int64_t)llround(step_y);
    if (delta_x == 0) {
        delta_x = (int64_t)llround(tx) - (int64_t)llround(prev_x);
    }
    if (delta_y == 0) {
        delta_y = (int64_t)llround(ty) - (int64_t)llround(prev_y);
    }

    CGEventRef ev = CGEventCreateMouseEvent(get_private_event_source(), ty_ev, CGPointMake(tx, ty), btn);
    if (ev) {
        CGEventSetIntegerValueField(ev, kCGMouseEventDeltaX, delta_x);
        CGEventSetIntegerValueField(ev, kCGMouseEventDeltaY, delta_y);
        CGEventSetTimestamp(ev, mach_absolute_time());
        CGEventSetFlags(ev, mods);
        ensure_cursor_visible_for_remote_motion();
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
    ensure_cursor_visible_for_remote_motion();
}

void fd_host_mac_mouse_move_rel(int16_t dx, int16_t dy) {
    fd_host_mac_mouse_move_rel_for_display(0, dx, dy, 0, 0);
}

void fd_host_mac_mouse_button(uint8_t ml_button, bool down) {
    os_unfair_lock_lock(&g_input_lock);
    uint64_t t = now_ms();
    if (g_btn_mask == 0) {
        sync_mouse_pos_for_rel_locked(t);
    } else {
        ensure_mouse_pos_locked();
    }
    CGPoint pt = CGPointMake(g_mouse_x, g_mouse_y);

    CGEventType ty;
    CGMouseButton btn;
    uint32_t bit = 0;
    int64_t other_num = 2;

    // Moonlight button codes: 1=Left, 2=Middle, 3=Right, 4=X1, 5=X2
    switch (ml_button) {
        case 1:
            ty = down ? kCGEventLeftMouseDown : kCGEventLeftMouseUp;
            btn = kCGMouseButtonLeft;
            bit = 1u;
            break;
        case 3:
            ty = down ? kCGEventRightMouseDown : kCGEventRightMouseUp;
            btn = kCGMouseButtonRight;
            bit = 2u;
            break;
        case 2:
            ty = down ? kCGEventOtherMouseDown : kCGEventOtherMouseUp;
            btn = kCGMouseButtonCenter;
            bit = 4u;
            other_num = 2;
            break;
        case 4:
            ty = down ? kCGEventOtherMouseDown : kCGEventOtherMouseUp;
            btn = (CGMouseButton)3;
            bit = 8u;
            other_num = 3;
            break;
        case 5:
            ty = down ? kCGEventOtherMouseDown : kCGEventOtherMouseUp;
            btn = (CGMouseButton)4;
            bit = 16u;
            other_num = 4;
            break;
        default:
            os_unfair_lock_unlock(&g_input_lock);
            return;
    }

    if (down) {
        g_btn_mask |= bit;
        double dist = hypot(pt.x - g_last_click_x, pt.y - g_last_click_y);
        if (ml_button == g_last_click_btn && (t - g_last_click_ms) <= 550 && dist <= 10.0) {
            g_click_count = (g_click_count < 3) ? (g_click_count + 1) : 1;
        } else {
            g_click_count = 1;
        }
        g_last_click_ms = t;
        g_last_click_x = pt.x;
        g_last_click_y = pt.y;
        g_last_click_btn = ml_button;
    } else {
        g_btn_mask &= ~bit;
    }

    int64_t clicks = g_click_count;
    CGEventFlags mods = g_mod_flags;
    os_unfair_lock_unlock(&g_input_lock);

    CGEventRef ev = CGEventCreateMouseEvent(get_private_event_source(), ty, pt, btn);
    if (ev) {
        CGEventSetIntegerValueField(ev, kCGMouseEventClickState, clicks);
        if (ml_button >= 2 && ml_button != 3) {
            CGEventSetIntegerValueField(ev, kCGMouseEventButtonNumber, other_num);
        }
        CGEventSetTimestamp(ev, mach_absolute_time());
        CGEventSetFlags(ev, mods);
        if (down) {
            ensure_cursor_visible_for_remote_motion();
        }
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
    if (down) {
        ensure_cursor_visible_for_remote_motion();
    }
}

void fd_host_mac_scroll(int16_t vertical, int16_t horizontal) {
    // Moonlight sends 120 units per standard notch; accumulate fractional macOS pixel units
    // so the inertia tail glides smoothly down to rest without 1-pixel staircase jumps.
    os_unfair_lock_lock(&g_input_lock);
    uint64_t t = now_ms();
    if (g_last_scroll_ms != 0 && t >= g_last_scroll_ms && (t - g_last_scroll_ms) > 250) {
        g_scroll_rem_y = 0.0;
        g_scroll_rem_x = 0.0;
    }
    g_last_scroll_ms = t;

    double exact_y = (double)vertical * 0.35;
    double exact_x = (double)horizontal * 0.35;
    if (g_scroll_rem_y * exact_y < 0.0) g_scroll_rem_y = 0.0;
    if (g_scroll_rem_x * exact_x < 0.0) g_scroll_rem_x = 0.0;
    g_scroll_rem_y += exact_y;
    g_scroll_rem_x += exact_x;

    int32_t vy = (int32_t)trunc(g_scroll_rem_y);
    int32_t hx = (int32_t)trunc(g_scroll_rem_x);
    g_scroll_rem_y -= (double)vy;
    g_scroll_rem_x -= (double)hx;
    CGEventFlags mods = g_mod_flags;
    os_unfair_lock_unlock(&g_input_lock);

    if (vy == 0 && hx == 0) return;

    CGEventRef ev = CGEventCreateScrollWheelEvent(get_private_event_source(), kCGScrollEventUnitPixel, 2, vy, -hx);
    if (ev) {
        CGEventSetTimestamp(ev, mach_absolute_time());
        CGEventSetFlags(ev, mods);
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
}

static int vk_to_mac_keycode(uint16_t vk) {
    // Moonlight prefixes virtual keys with 0x8000 on some clients
    vk &= 0x00FF;
    switch (vk) {
        case 0x41: return 0x00; // A
        case 0x42: return 0x0B; // B
        case 0x43: return 0x08; // C
        case 0x44: return 0x02; // D
        case 0x45: return 0x0E; // E
        case 0x46: return 0x03; // F
        case 0x47: return 0x05; // G
        case 0x48: return 0x04; // H
        case 0x49: return 0x22; // I
        case 0x4A: return 0x26; // J
        case 0x4B: return 0x28; // K
        case 0x4C: return 0x25; // L
        case 0x4D: return 0x2E; // M
        case 0x4E: return 0x2D; // N
        case 0x4F: return 0x1F; // O
        case 0x50: return 0x23; // P
        case 0x51: return 0x0C; // Q
        case 0x52: return 0x0F; // R
        case 0x53: return 0x01; // S
        case 0x54: return 0x11; // T
        case 0x55: return 0x20; // U
        case 0x56: return 0x09; // V
        case 0x57: return 0x0D; // W
        case 0x58: return 0x07; // X
        case 0x59: return 0x10; // Y
        case 0x5A: return 0x06; // Z
        case 0x30: return 0x1D; // 0
        case 0x31: return 0x12; // 1
        case 0x32: return 0x13; // 2
        case 0x33: return 0x14; // 3
        case 0x34: return 0x15; // 4
        case 0x35: return 0x17; // 5
        case 0x36: return 0x16; // 6
        case 0x37: return 0x1A; // 7
        case 0x38: return 0x1C; // 8
        case 0x39: return 0x19; // 9
        case 0x60: return 0x52; // Numpad 0
        case 0x61: return 0x53; // Numpad 1
        case 0x62: return 0x54; // Numpad 2
        case 0x63: return 0x55; // Numpad 3
        case 0x64: return 0x56; // Numpad 4
        case 0x65: return 0x57; // Numpad 5
        case 0x66: return 0x58; // Numpad 6
        case 0x67: return 0x59; // Numpad 7
        case 0x68: return 0x5B; // Numpad 8
        case 0x69: return 0x5C; // Numpad 9
        case 0x6A: return 0x43; // Numpad *
        case 0x6B: return 0x45; // Numpad +
        case 0x6D: return 0x4E; // Numpad -
        case 0x6E: return 0x41; // Numpad .
        case 0x6F: return 0x4B; // Numpad /
        case 0x0D: return 0x24; // Return
        case 0x09: return 0x30; // Tab
        case 0x20: return 0x31; // Space
        case 0x08: return 0x33; // Backspace
        case 0x1B: return 0x35; // Escape
        case 0x2E: return 0x75; // Forward Delete
        case 0x25: return 0x7B; // Left
        case 0x27: return 0x7C; // Right
        case 0x28: return 0x7D; // Down
        case 0x26: return 0x7E; // Up
        case 0x24: return 0x73; // Home
        case 0x23: return 0x77; // End
        case 0x21: return 0x74; // Page Up
        case 0x22: return 0x79; // Page Down
        case 0x70: return 0x7A; // F1
        case 0x71: return 0x78; // F2
        case 0x72: return 0x63; // F3
        case 0x73: return 0x76; // F4
        case 0x74: return 0x60; // F5
        case 0x75: return 0x61; // F6
        case 0x76: return 0x62; // F7
        case 0x77: return 0x64; // F8
        case 0x78: return 0x65; // F9
        case 0x79: return 0x6D; // F10
        case 0x7A: return 0x67; // F11
        case 0x7B: return 0x6F; // F12
        case 0xBD: return 0x1B; // -
        case 0xBB: return 0x18; // =
        case 0xDB: return 0x21; // [
        case 0xDD: return 0x1E; // ]
        case 0xDC: return 0x2A; // backslash
        case 0xBA: return 0x29; // ;
        case 0xDE: return 0x27; // '
        case 0xBC: return 0x2B; // ,
        case 0xBE: return 0x2F; // .
        case 0xBF: return 0x2C; // /
        case 0xC0: return 0x32; // `
        case 0x14: return 0x39; // Caps Lock
        case 0x10:
        case 0xA0: return 0x38; // Left Shift
        case 0xA1: return 0x3C; // Right Shift
        case 0x11:
        case 0xA2: return 0x3B; // Left Control
        case 0xA3: return 0x3E; // Right Control
        case 0x12:
        case 0xA4: return 0x3A; // Left Option/Alt
        case 0xA5: return 0x3D; // Right Option/Alt
        case 0x5B: return 0x37; // Left Command
        case 0x5C: return 0x36; // Right Command
        default:   return -1;
    }
}

// A keyboard marks the arrows and the function keys. Without the mark the system does not take
// Ctrl+Up for Mission Control, Ctrl+Left for the next space or F11 for the desktop.
static CGEventFlags key_marks(uint16_t vk) {
    if (vk >= 0x25 && vk <= 0x28) return kCGEventFlagMaskSecondaryFn | kCGEventFlagMaskNumericPad;
    const bool page = (vk >= 0x21 && vk <= 0x24) || vk == 0x2E;
    const bool function = vk >= 0x70 && vk <= 0x7B;
    return page || function ? kCGEventFlagMaskSecondaryFn : 0;
}

void fd_host_mac_key(uint16_t vk, bool down, uint8_t ml_mods) {
    uint16_t k = vk & 0x00FF;
    int kc = vk_to_mac_keycode(k);
    if (kc < 0) return;

    CGEventFlags flags = 0;
    if (ml_mods & 0x01) flags |= kCGEventFlagMaskShift;
    if (ml_mods & 0x02) flags |= kCGEventFlagMaskControl;
    if (ml_mods & 0x04) flags |= kCGEventFlagMaskAlternate;
    if (ml_mods & 0x08) flags |= kCGEventFlagMaskCommand;

    os_unfair_lock_lock(&g_input_lock);
    bool is_mod_key = false;
    if (k == 0x10 || k == 0xA0 || k == 0xA1) {
        is_mod_key = true;
        if (down) g_mod_flags |= kCGEventFlagMaskShift; else g_mod_flags &= ~kCGEventFlagMaskShift;
    } else if (k == 0x11 || k == 0xA2 || k == 0xA3) {
        is_mod_key = true;
        if (down) g_mod_flags |= kCGEventFlagMaskControl; else g_mod_flags &= ~kCGEventFlagMaskControl;
    } else if (k == 0x12 || k == 0xA4 || k == 0xA5) {
        is_mod_key = true;
        if (down) g_mod_flags |= kCGEventFlagMaskAlternate; else g_mod_flags &= ~kCGEventFlagMaskAlternate;
    } else if (k == 0x5B || k == 0x5C) {
        is_mod_key = true;
        if (down) g_mod_flags |= kCGEventFlagMaskCommand; else g_mod_flags &= ~kCGEventFlagMaskCommand;
    }
    // For modifier keys themselves, keep flags aligned with g_mod_flags when ml_mods == 0.
    // For non-modifier keys, always trust the client's explicit ml_mods (even when 0) so
    // stale modifier state can never bleed into normal keystrokes.
    if (is_mod_key && flags == 0) {
        flags = g_mod_flags;
    }
    os_unfair_lock_unlock(&g_input_lock);
    flags |= key_marks(k);

    CGEventRef ev = CGEventCreateKeyboardEvent(get_private_event_source(), (CGKeyCode)kc, down);
    if (ev) {
        CGEventSetTimestamp(ev, mach_absolute_time());
        CGEventSetFlags(ev, flags);
        CGEventPost(kCGHIDEventTap, ev);
        CFRelease(ev);
    }
}

// Where the pointer is, and the middle of the text caret when the focused app tells.
// Both are global points, like the rectangle of the display, which 0 means the main one.
// Returns 0 without a pointer, 1 with it, 2 with both.
int fd_host_mac_pointer(uint32_t display, double *left, double *top, double *width, double *height,
                        double *x, double *y, double *cx, double *cy) {
    const CGRect area = CGDisplayBounds(display ? display : CGMainDisplayID());
    *left = area.origin.x;
    *top = area.origin.y;
    *width = area.size.width;
    *height = area.size.height;
    CGEventRef ev = CGEventCreate(NULL);
    if (!ev) return 0;
    const CGPoint pt = CGEventGetLocation(ev);
    CFRelease(ev);
    *x = pt.x;
    *y = pt.y;
    int found = 1;
    AXUIElementRef system = AXUIElementCreateSystemWide();
    if (!system) return found;
    AXUIElementSetMessagingTimeout(system, 0.15f);
    CFTypeRef focused = NULL, range = NULL, bounds = NULL;
    if (AXUIElementCopyAttributeValue(system, kAXFocusedUIElementAttribute, &focused) == kAXErrorSuccess && focused) {
        AXUIElementSetMessagingTimeout((AXUIElementRef)focused, 0.15f);
        CGRect rect;
        if (AXUIElementCopyAttributeValue((AXUIElementRef)focused, kAXSelectedTextRangeAttribute, &range) == kAXErrorSuccess && range &&
            AXUIElementCopyParameterizedAttributeValue((AXUIElementRef)focused, kAXBoundsForRangeParameterizedAttribute, range, &bounds) == kAXErrorSuccess &&
            bounds && AXValueGetValue((AXValueRef)bounds, kAXValueTypeCGRect, &rect) && rect.size.height > 0) {
            *cx = CGRectGetMidX(rect);
            *cy = CGRectGetMidY(rect);
            found = 2;
        }
    }
    if (bounds) CFRelease(bounds);
    if (range) CFRelease(range);
    if (focused) CFRelease(focused);
    CFRelease(system);
    return found;
}

void fd_host_mac_reset_input(void) {
    os_unfair_lock_lock(&g_input_lock);
    uint32_t btns = g_btn_mask;
    CGEventFlags mods = g_mod_flags;
    ensure_mouse_pos_locked();
    CGPoint pt = CGPointMake(g_mouse_x, g_mouse_y);
    g_btn_mask = 0;
    g_mod_flags = 0;
    os_unfair_lock_unlock(&g_input_lock);

    CGEventSourceRef src = get_private_event_source();

    if (btns & 1u) {
        CGEventRef ev = CGEventCreateMouseEvent(src, kCGEventLeftMouseUp, pt, kCGMouseButtonLeft);
        if (ev) {
            CGEventSetFlags(ev, 0);
            CGEventPost(kCGHIDEventTap, ev);
            CFRelease(ev);
        }
    }
    if (btns & 2u) {
        CGEventRef ev = CGEventCreateMouseEvent(src, kCGEventRightMouseUp, pt, kCGMouseButtonRight);
        if (ev) {
            CGEventSetFlags(ev, 0);
            CGEventPost(kCGHIDEventTap, ev);
            CFRelease(ev);
        }
    }
    if (btns & 4u) {
        CGEventRef ev = CGEventCreateMouseEvent(src, kCGEventOtherMouseUp, pt, kCGMouseButtonCenter);
        if (ev) {
            CGEventSetIntegerValueField(ev, kCGMouseEventButtonNumber, 2);
            CGEventSetFlags(ev, 0);
            CGEventPost(kCGHIDEventTap, ev);
            CFRelease(ev);
        }
    }
    if (btns & 8u) {
        CGEventRef ev = CGEventCreateMouseEvent(src, kCGEventOtherMouseUp, pt, (CGMouseButton)3);
        if (ev) {
            CGEventSetIntegerValueField(ev, kCGMouseEventButtonNumber, 3);
            CGEventSetFlags(ev, 0);
            CGEventPost(kCGHIDEventTap, ev);
            CFRelease(ev);
        }
    }
    if (btns & 16u) {
        CGEventRef ev = CGEventCreateMouseEvent(src, kCGEventOtherMouseUp, pt, (CGMouseButton)4);
        if (ev) {
            CGEventSetIntegerValueField(ev, kCGMouseEventButtonNumber, 4);
            CGEventSetFlags(ev, 0);
            CGEventPost(kCGHIDEventTap, ev);
            CFRelease(ev);
        }
    }

    if (mods & kCGEventFlagMaskShift) {
        static const CGKeyCode kcs[2] = { 0x38, 0x3C };
        for (int i = 0; i < 2; i++) {
            CGEventRef ev = CGEventCreateKeyboardEvent(src, kcs[i], false);
            if (ev) {
                CGEventSetFlags(ev, 0);
                CGEventPost(kCGHIDEventTap, ev);
                CFRelease(ev);
            }
        }
    }
    if (mods & kCGEventFlagMaskControl) {
        static const CGKeyCode kcs[2] = { 0x3B, 0x3E };
        for (int i = 0; i < 2; i++) {
            CGEventRef ev = CGEventCreateKeyboardEvent(src, kcs[i], false);
            if (ev) {
                CGEventSetFlags(ev, 0);
                CGEventPost(kCGHIDEventTap, ev);
                CFRelease(ev);
            }
        }
    }
    if (mods & kCGEventFlagMaskAlternate) {
        static const CGKeyCode kcs[2] = { 0x3A, 0x3D };
        for (int i = 0; i < 2; i++) {
            CGEventRef ev = CGEventCreateKeyboardEvent(src, kcs[i], false);
            if (ev) {
                CGEventSetFlags(ev, 0);
                CGEventPost(kCGHIDEventTap, ev);
                CFRelease(ev);
            }
        }
    }
    if (mods & kCGEventFlagMaskCommand) {
        static const CGKeyCode kcs[2] = { 0x37, 0x36 };
        for (int i = 0; i < 2; i++) {
            CGEventRef ev = CGEventCreateKeyboardEvent(src, kcs[i], false);
            if (ev) {
                CGEventSetFlags(ev, 0);
                CGEventPost(kCGHIDEventTap, ev);
                CFRelease(ev);
            }
        }
    }
}

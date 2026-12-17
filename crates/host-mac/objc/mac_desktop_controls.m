#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <limits.h>
#include <math.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>

typedef struct { double x, y, w, h; } FdDesktopRect;
typedef struct { FdDesktopRect rect; char id[64]; char title[1024]; } FdDesktopWindow;
enum Result { Unavailable = -1, Permission = -2, Unsupported = -3, NoTarget = -4, ActivationFailed = -5, Ok = 0 };
enum Action { Word, Start, End, Copy, Cut, All, Clear };

static CGRect cg_rect(FdDesktopRect rect) {
    return CGRectMake(rect.x, rect.y, rect.w, rect.h);
}

static FdDesktopRect stream_rect(CGRect rect) {
    return (FdDesktopRect){rect.origin.x, rect.origin.y, rect.size.width, rect.size.height};
}

static bool desktop_available(void) {
    NSDictionary *session = CFBridgingRelease(CGSessionCopyCurrentDictionary());
    if (![session[(__bridge NSString *)kCGSessionOnConsoleKey] boolValue]
        || [session[@"CGSSessionScreenIsLocked"] boolValue]) return false;
    NSString *front = NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier;
    return front.length > 0 && ![front isEqualToString:@"com.apple.loginwindow"]
        && ![front isEqualToString:@"com.apple.SecurityAgent"];
}

static bool write_utf8(NSString *string, char *out, int capacity, bool complete) {
    if (!string || capacity <= 0) return false;
    out[0] = 0;
    if ([string getCString:out maxLength:capacity encoding:NSUTF8StringEncoding]) return true;
    if (complete) return false;
    NSUInteger length = MIN(string.length, (NSUInteger)(capacity - 1) / 3);
    if (length > 0) {
        NSRange last = [string rangeOfComposedCharacterSequenceAtIndex:length - 1];
        if (NSMaxRange(last) > length) length = last.location;
    }
    return [[string substringToIndex:length] getCString:out maxLength:capacity encoding:NSUTF8StringEncoding];
}

static id attr(AXUIElementRef element, CFStringRef name) {
    CFTypeRef value = NULL;
    if (!element || AXUIElementCopyAttributeValue(element, name, &value) != kAXErrorSuccess) return nil;
    return CFBridgingRelease(value);
}

static id parameter(AXUIElementRef element, CFStringRef name, AXValueType type, const void *data) {
    AXValueRef argument = AXValueCreate(type, data);
    if (!argument) return nil;
    CFTypeRef value = NULL;
    AXError status = AXUIElementCopyParameterizedAttributeValue(element, name, argument, &value);
    CFRelease(argument);
    return status == kAXErrorSuccess ? CFBridgingRelease(value) : nil;
}

static bool ax_value(id value, AXValueType type, void *data) {
    CFTypeRef ref = (__bridge CFTypeRef)value;
    return ref && CFGetTypeID(ref) == AXValueGetTypeID() && AXValueGetValue(ref, type, data);
}

static AXUIElementRef ax_element(id value) {
    CFTypeRef ref = (__bridge CFTypeRef)value;
    return ref && CFGetTypeID(ref) == AXUIElementGetTypeID() ? (AXUIElementRef)ref : NULL;
}

static CGRect element_bounds(AXUIElementRef element) {
    CGPoint pos;
    CGSize size;
    if (!ax_value(attr(element, kAXPositionAttribute), kAXValueCGPointType, &pos)
        || !ax_value(attr(element, kAXSizeAttribute), kAXValueCGSizeType, &size)) return CGRectNull;
    return CGRectMake(pos.x, pos.y, size.width, size.height);
}

static bool ax_safe_tree(AXUIElementRef element) {
    id node = (__bridge id)element;
    for (int depth = 0; node && depth < 64; ++depth) {
        AXUIElementRef entry = ax_element(node);
        if (!entry) return false;
        NSString *role = attr(entry, kAXRoleAttribute);
        NSString *subrole = attr(entry, kAXSubroleAttribute);
        if (!role || [role isEqual:@"AXSecureTextField"] || [subrole isEqual:@"AXSecureTextField"]
            || [role isEqual:@"AXProtectedContent"]) return false;
        node = attr(entry, kAXParentAttribute);
    }
    return node == nil;
}

static NSString *role_name(NSString *role) {
    if ([role isEqual:@"AXTextField"] || [role isEqual:@"AXTextArea"] || [role isEqual:@"AXComboBox"])
        return @"edit";
    if ([role isEqual:@"AXWebArea"] || [role isEqual:@"AXDocument"]) return @"document";
    if ([role isEqual:@"AXStaticText"]) return @"text";
    if ([role isEqual:@"AXButton"]) return @"button";
    if ([role isEqual:@"AXLink"]) return @"link";
    if ([role isEqual:@"AXCheckBox"]) return @"checkbox";
    if ([role isEqual:@"AXMenuItem"]) return @"menu_item";
    if ([role isEqual:@"AXRow"]) return @"list_item";
    if ([role isEqual:@"AXWindow"]) return @"window";
    return @"other";
}

static id element_at(AXUIElementRef system, double x, double y) {
    AXUIElementRef element = NULL;
    return AXUIElementCopyElementAtPosition(system, x, y, &element) == kAXErrorSuccess
        ? CFBridgingRelease(element) : nil;
}

static bool is_settable(AXUIElementRef element, CFStringRef name) {
    Boolean settable = false;
    return AXUIElementIsAttributeSettable(element, name, &settable) == kAXErrorSuccess && settable;
}

static id text_provider(id node) {
    if (!ax_safe_tree(ax_element(node))) return nil;
    for (int depth = 0; node && depth < 12; ++depth) {
        AXUIElementRef entry = ax_element(node);
        if (!entry) return nil;
        if (is_settable(entry, kAXSelectedTextRangeAttribute)) return node;
        node = attr(entry, kAXParentAttribute);
    }
    return nil;
}

static NSString *string_for_range(AXUIElementRef element, CFRange range) {
    id value = parameter(element, kAXStringForRangeParameterizedAttribute, kAXValueCFRangeType, &range);
    return [value isKindOfClass:NSString.class] ? value : nil;
}

static bool range_at(AXUIElementRef element, CGPoint point, CFRange *range) {
    return ax_value(parameter(element, kAXRangeForPositionParameterizedAttribute, kAXValueCGPointType, &point),
        kAXValueCFRangeType, range) && range->location >= 0 && range->length >= 0;
}

static bool select_range(AXUIElementRef element, CFRange range) {
    AXValueRef value = AXValueCreate(kAXValueCFRangeType, &range);
    if (!value) return false;
    AXError result = AXUIElementSetAttributeValue(element, kAXSelectedTextRangeAttribute, value);
    CFRelease(value);
    return result == kAXErrorSuccess;
}

static bool containing_word(AXUIElementRef element, CFIndex index, CFIndex length, CFRange *range) {
    if (index < 0 || index >= length) return false;
    CFIndex first = MAX(0, index - 256);
    CFRange snippet = CFRangeMake(first, MIN(length - first, 513));
    NSString *text = string_for_range(element, snippet);
    NSUInteger position = (NSUInteger)(index - first);
    if (text.length <= position) return false;
    __block NSRange word = [text rangeOfComposedCharacterSequenceAtIndex:position];
    [text enumerateSubstringsInRange:NSMakeRange(0, text.length)
        options:NSStringEnumerationByWords | NSStringEnumerationSubstringNotRequired
        usingBlock:^(__unused NSString *substring, NSRange part, __unused NSRange enclosing, BOOL *stop) {
            if (NSLocationInRange(position, part)) {
                word = part;
                *stop = YES;
            }
        }];
    *range = CFRangeMake(first + (CFIndex)word.location, (CFIndex)word.length);
    return true;
}

static bool window_bounds_equal(CGRect candidate, CGRect bounds) {
    return !CGRectIsEmpty(candidate) && fabs(candidate.origin.x - bounds.origin.x) <= 2
        && fabs(candidate.origin.y - bounds.origin.y) <= 2
        && fabs(candidate.size.width - bounds.size.width) <= 2
        && fabs(candidate.size.height - bounds.size.height) <= 2;
}

static bool eligible_window(NSDictionary *item, const FdDesktopRect *display, CGRect *bounds) {
    CFDictionaryRef geometry = (__bridge CFDictionaryRef)item[(__bridge NSString *)kCGWindowBounds];
    return geometry
        && [item[(__bridge NSString *)kCGWindowLayer] intValue] == 0
        && [item[(__bridge NSString *)kCGWindowAlpha] doubleValue] > 0
        && [item[(__bridge NSString *)kCGWindowSharingState] intValue] != kCGWindowSharingNone
        && CGRectMakeWithDictionaryRepresentation(geometry, bounds)
        && !CGRectIsEmpty(CGRectIntersection(*bounds, cg_rect(*display)));
}

int fd_desktop_active(const char *identifier, FdDesktopRect *rect) {
    @autoreleasepool {
        if (!desktop_available()) return Unavailable;
        CGDirectDisplayID display = CGMainDisplayID();
        if (*identifier) {
            unsigned int value = 0;
            char rest = 0;
            if (sscanf(identifier, "cg:%u%c", &value, &rest) != 1 || value == 0) return NoTarget;
            display = value;
        }
        if (!CGDisplayIsActive(display)) return NoTarget;
        *rect = stream_rect(CGDisplayBounds(display));
        return Ok;
    }
}

int fd_desktop_windows(const FdDesktopRect *display, FdDesktopWindow *windows, int capacity) {
    @autoreleasepool {
        if (!desktop_available()) return Unavailable;
        if (!CGPreflightScreenCaptureAccess()) return Permission;
        NSArray<NSDictionary *> *items = CFBridgingRelease(CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
        if (!items) return Unavailable;
        int count = 0;
        for (NSDictionary *item in items) {
            if (count >= capacity) break;
            CGRect bounds;
            if (!eligible_window(item, display, &bounds)) continue;
            NSString *title = item[(__bridge NSString *)kCGWindowName];
            if (title.length == 0) title = item[(__bridge NSString *)kCGWindowOwnerName];
            if (title.length == 0 || !write_utf8(title, windows[count].title, sizeof(windows[count].title), false)) continue;
            snprintf(windows[count].id, sizeof(windows[count].id), "mac:%u:%u",
                [item[(__bridge NSString *)kCGWindowOwnerPID] unsignedIntValue],
                [item[(__bridge NSString *)kCGWindowNumber] unsignedIntValue]);
            windows[count++].rect = stream_rect(bounds);
        }
        return desktop_available() ? count : Unavailable;
    }
}

int fd_desktop_raise(const FdDesktopRect *display, const char *identifier) {
    @autoreleasepool {
        if (!desktop_available()) return Unavailable;
        if (!AXIsProcessTrusted() || !CGPreflightScreenCaptureAccess()) return Permission;
        unsigned int pid = 0, window_id = 0;
        char rest = 0;
        if (sscanf(identifier, "mac:%u:%u%c", &pid, &window_id, &rest) != 2
            || pid == 0 || pid > INT_MAX || !window_id) return NoTarget;
        NSArray<NSDictionary *> *items = CFBridgingRelease(CGWindowListCopyWindowInfo(
            kCGWindowListOptionIncludingWindow, window_id));
        NSDictionary *item = items.firstObject;
        CGRect bounds;
        if (!item || ![item[(__bridge NSString *)kCGWindowIsOnscreen] boolValue]
            || [item[(__bridge NSString *)kCGWindowOwnerPID] unsignedIntValue] != pid
            || [item[(__bridge NSString *)kCGWindowNumber] unsignedIntValue] != window_id
            || !eligible_window(item, display, &bounds)) return NoTarget;

        id app = CFBridgingRelease(AXUIElementCreateApplication((pid_t)pid));
        AXUIElementRef application = ax_element(app);
        if (!application) return ActivationFailed;
        AXUIElementSetMessagingTimeout(application, 0.5f);
        NSArray *windows = attr(application, kAXWindowsAttribute);
        if (![windows isKindOfClass:NSArray.class] || windows.count > 128) return ActivationFailed;
        NSString *title = item[(__bridge NSString *)kCGWindowName];
        id match = nil;
        for (id node in windows) {
            AXUIElementRef window = ax_element(node);
            if (!window || !window_bounds_equal(element_bounds(window), bounds)) continue;
            if (title.length > 0 && ![title isEqual:attr(window, kAXTitleAttribute)]) continue;
            if (match) return ActivationFailed; // Two matching windows cannot be distinguished safely.
            match = node;
        }
        if (!match || !ax_safe_tree(ax_element(match))) return ActivationFailed;
        if (!desktop_available()) return Unavailable;
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != (pid_t)pid
            && AXUIElementSetAttributeValue(application, kAXFrontmostAttribute, kCFBooleanTrue) != kAXErrorSuccess)
            return ActivationFailed;
        if (AXUIElementPerformAction(ax_element(match), kAXRaiseAction) != kAXErrorSuccess)
            return ActivationFailed;
        id focused = attr(application, kAXFocusedWindowAttribute);
        if (!desktop_available()) return Unavailable;
        return NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == (pid_t)pid
            && focused && CFEqual((__bridge CFTypeRef)focused, (__bridge CFTypeRef)match) ? Ok : ActivationFailed;
    }
}

int fd_desktop_hit(double x, double y, FdDesktopRect *rect, char *role, int capacity) {
    @autoreleasepool {
        if (!desktop_available()) return Unavailable;
        if (!AXIsProcessTrusted()) return Permission;
        id system = CFBridgingRelease(AXUIElementCreateSystemWide());
        AXUIElementRef sys = ax_element(system);
        AXUIElementSetMessagingTimeout(sys, 0.5f);
        id node = element_at(sys, x, y);
        AXUIElementRef element = ax_element(node);
        if (!element) return NoTarget;
        if (!ax_safe_tree(element)) return Permission;
        CGRect bounds = element_bounds(element);
        if (CGRectIsEmpty(bounds)) return NoTarget;
        *rect = stream_rect(bounds);
        write_utf8(role_name(attr(element, kAXRoleAttribute)), role, capacity, false);
        return desktop_available() ? Ok : Unavailable;
    }
}

int fd_desktop_selection(int action, int has_point, double x, double y, const FdDesktopRect *display,
    FdDesktopRect *rect, char *out, int capacity) {
    @autoreleasepool {
        if (!desktop_available()) return Unavailable;
        if (!AXIsProcessTrusted()) return Permission;
        id system = CFBridgingRelease(AXUIElementCreateSystemWide());
        AXUIElementRef sys = ax_element(system);
        AXUIElementSetMessagingTimeout(sys, 0.5f);
        id node = action == Word || (action == All && has_point)
            ? element_at(sys, x, y) : attr(sys, kAXFocusedUIElementAttribute);
        id provider = text_provider(node);
        AXUIElementRef element = ax_element(provider);
        if (!element) return action == Clear ? Ok : Unsupported;

        CGRect bounds = element_bounds(element);
        if (CGRectIsEmpty(CGRectIntersection(bounds, cg_rect(*display)))) return NoTarget;
        NSNumber *characters = attr(element, kAXNumberOfCharactersAttribute);
        CFIndex count = characters.longValue;
        CFRange range;
        if (action == Word) {
            CFRange hit;
            if (!has_point || !range_at(element, CGPointMake(x, y), &hit)
                || !containing_word(element, hit.location, count, &range)) return NoTarget;
        } else if (action == All) {
            range = CFRangeMake(0, count);
        } else if (!ax_value(attr(element, kAXSelectedTextRangeAttribute), kAXValueCFRangeType, &range)) {
            return action == Clear ? Ok : NoTarget;
        }
        if (range.location < 0 || range.location > count || range.length < 0 || range.length > count - range.location)
            return NoTarget;
        if (action == Clear) {
            if (!desktop_available()) return Unavailable;
            return select_range(element, CFRangeMake(range.location + range.length, 0)) ? Ok : Unsupported;
        }

        if (action == Start || action == End) {
            CGPoint point = CGPointMake(x, y);
            CFRange hit;
            if (!has_point || !CGRectContainsPoint(bounds, point) || !range_at(element, point, &hit)
                || hit.location > count) return NoTarget;
            CFIndex end = range.location + range.length;
            if (action == Start && hit.location < end) range = CFRangeMake(hit.location, end - hit.location);
            CFIndex hit_end = hit.location + MIN(hit.length, count - hit.location);
            if (action == End && hit_end > range.location) range.length = hit_end - range.location;
        }
        if (!range.length) return NoTarget;

        CGRect selection;
        if (!ax_value(parameter(element, kAXBoundsForRangeParameterizedAttribute, kAXValueCFRangeType, &range),
            kAXValueCGRectType, &selection)) return Unsupported;
        selection = CGRectIntersection(selection, cg_rect(*display));
        if (CGRectIsEmpty(selection)) return NoTarget;
        *rect = stream_rect(selection);

        bool entire_text = action == Copy || action == Cut;
        if (entire_text && range.length >= capacity) return Unsupported;
        CFRange prefix = CFRangeMake(range.location, MIN(range.length, (CFIndex)capacity - 1));
        NSString *text = string_for_range(element, prefix);
        if (!text.length || !write_utf8(text, out, capacity, entire_text)) return Unsupported;
        if (!desktop_available()) return Unavailable;

        if (action == Cut) {
            id focused = text_provider(attr(sys, kAXFocusedUIElementAttribute));
            CFRange current;
            if (!focused || !CFEqual((__bridge CFTypeRef)focused, element)
                || !ax_value(attr(element, kAXSelectedTextRangeAttribute), kAXValueCFRangeType, &current)
                || current.location != range.location || current.length != range.length
                || !is_settable(element, kAXSelectedTextAttribute)) return Unsupported;
        }
        if (entire_text) {
            NSPasteboard *board = NSPasteboard.generalPasteboard;
            [board clearContents];
            if (![board setString:text forType:NSPasteboardTypeString]) return Unavailable;
            if (action == Cut && AXUIElementSetAttributeValue(element, kAXSelectedTextAttribute, CFSTR("")) != kAXErrorSuccess)
                return Unsupported;
        } else {
            if ((action == Word || (action == All && has_point)) && is_settable(element, kAXFocusedAttribute))
                AXUIElementSetAttributeValue(element, kAXFocusedAttribute, kCFBooleanTrue);
            if (!select_range(element, range)) return Unsupported;
        }
        return desktop_available() ? Ok : Unavailable;
    }
}

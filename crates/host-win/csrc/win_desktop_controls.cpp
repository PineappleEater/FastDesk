#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <ole2.h>
#include <Dwmapi.h>
#include <UIAutomation.h>
#include <Wtsapi32.h>
#include <wrl/client.h>

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <initializer_list>
#include <memory>
#include <utility>

using Microsoft::WRL::ComPtr;

namespace {
struct Rect {
    double x, y, w, h;
};

struct Window {
    Rect rect;
    char id[64];
    char title[1024];
};

enum Result { Unavailable = -1, Permission = -2, Unsupported = -3, NoTarget = -4, ActivationFailed = -5, Ok = 0 };
enum Action { Word, Start, End, Copy, Cut, All, Clear };

bool is_default_desktop(HDESK desktop) {
    wchar_t name[32] = {};
    DWORD needed = 0;
    return desktop && GetUserObjectInformationW(desktop, UOI_NAME, name, sizeof(name), &needed)
        && _wcsicmp(name, L"Default") == 0;
}

bool desktop_available() {
    DWORD sid = 0;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &sid) || sid == 0
        || sid != WTSGetActiveConsoleSessionId()
        || !is_default_desktop(GetThreadDesktop(GetCurrentThreadId()))) return false;
    HDESK input = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS);
    bool default_input = is_default_desktop(input);
    if (input) CloseDesktop(input);
    if (!default_input) return false;

    WTSINFOEXW *info = nullptr;
    DWORD bytes = 0;
    bool unlocked = WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, sid, WTSSessionInfoEx,
        reinterpret_cast<LPWSTR *>(&info), &bytes)
        && info && bytes >= sizeof(*info) && info->Level == 1
        && info->Data.WTSInfoExLevel1.SessionState == WTSActive
        && info->Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_UNLOCK;
    if (info) WTSFreeMemory(info);
    return unlocked;
}

class DpiContext {
    DPI_AWARENESS_CONTEXT previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
public:
    ~DpiContext() { if (previous) SetThreadDpiAwarenessContext(previous); }
};

class Automation {
    HRESULT initialized = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
public:
    ComPtr<IUIAutomation> ui;
    Automation() {
        if (SUCCEEDED(initialized)) {
            CoCreateInstance(__uuidof(CUIAutomation8), nullptr, CLSCTX_INPROC_SERVER,
                IID_PPV_ARGS(ui.GetAddressOf()));
            ComPtr<IUIAutomation2> timeouts;
            if (ui && SUCCEEDED(ui.As(&timeouts))) {
                timeouts->put_ConnectionTimeout(250);
                timeouts->put_TransactionTimeout(500);
            }
        }
    }
    ~Automation() {
        ui.Reset();
        if (SUCCEEDED(initialized)) CoUninitialize();
    }
};

Rect rect_for(RECT r) {
    return {double(r.left), double(r.top), double(r.right - r.left), double(r.bottom - r.top)};
}

Rect intersect(Rect a, Rect b) {
    double x = (std::max)(a.x, b.x), y = (std::max)(a.y, b.y);
    return {x, y, (std::min)(a.x + a.w, b.x + b.w) - x, (std::min)(a.y + a.h, b.y + b.h) - y};
}

bool usable(Rect rect) { return rect.w > 0 && rect.h > 0; }

Rect unite(Rect a, Rect b) {
    if (!usable(a)) return b;
    if (!usable(b)) return a;
    double x = (std::min)(a.x, b.x), y = (std::min)(a.y, b.y);
    return {x, y, (std::max)(a.x + a.w, b.x + b.w) - x, (std::max)(a.y + a.h, b.y + b.h) - y};
}

bool point_inside(Rect rect, POINT point) {
    return point.x >= rect.x && point.x < rect.x + rect.w
        && point.y >= rect.y && point.y < rect.y + rect.h;
}

bool to_utf8(const wchar_t *value, int len, char *out, int capacity, bool complete = false) {
    if (!value || !out || capacity <= 0) return false;
    out[0] = '\0';
    if (len == 0) return true;
    int required = WideCharToMultiByte(CP_UTF8, 0, value, len, nullptr, 0, nullptr, nullptr);
    if (required <= 0) return false;
    if (required >= capacity) {
        if (complete) return false;
        len = (std::min)(len, (capacity - 1) / 3);
        if (len > 0 && IS_HIGH_SURROGATE(value[len - 1])) --len;
    }
    int n = WideCharToMultiByte(CP_UTF8, 0, value, len, out, capacity - 1, nullptr, nullptr);
    if (n < 0 || n >= capacity) return false;
    out[n] = '\0';
    return n > 0;
}

const char *role_name(CONTROLTYPEID role) {
    switch (role) {
        case UIA_EditControlTypeId: return "edit";
        case UIA_DocumentControlTypeId: return "document";
        case UIA_TextControlTypeId: return "text";
        case UIA_ButtonControlTypeId: return "button";
        case UIA_HyperlinkControlTypeId: return "link";
        case UIA_CheckBoxControlTypeId: return "checkbox";
        case UIA_ComboBoxControlTypeId: return "combobox";
        case UIA_MenuItemControlTypeId: return "menu_item";
        case UIA_ListItemControlTypeId: return "list_item";
        case UIA_WindowControlTypeId: return "window";
        default: return "other";
    }
}

bool element_at(IUIAutomation *ui, POINT point, ComPtr<IUIAutomationElement> &element) {
    return SUCCEEDED(ui->ElementFromPoint(point, &element)) && element;
}

bool safe_element(IUIAutomationElement *element) {
    BOOL password = TRUE;
    return SUCCEEDED(element->get_CurrentIsPassword(&password)) && !password;
}

bool capturable(HWND window) {
    DWORD affinity = WDA_NONE;
    return !window || !GetWindowDisplayAffinity(window, &affinity) || affinity == WDA_NONE;
}

bool in_unprotected_tree(IUIAutomation *ui, IUIAutomationElement *element) {
    ComPtr<IUIAutomationTreeWalker> walker;
    if (FAILED(ui->get_RawViewWalker(&walker)) || !walker) return false;
    ComPtr<IUIAutomationElement> node = element;
    for (int depth = 0; node && depth < 64; ++depth) {
        if (!safe_element(node.Get())) return false;
        UIA_HWND native_window = nullptr;
        if (SUCCEEDED(node->get_CurrentNativeWindowHandle(&native_window)) && native_window
            && !capturable(GetAncestor(static_cast<HWND>(native_window), GA_ROOT))) return false;
        ComPtr<IUIAutomationElement> parent;
        if (FAILED(walker->GetParentElement(node.Get(), &parent))) return false;
        node = std::move(parent);
    }
    return !node;
}

bool text_provider(IUIAutomation *ui, ComPtr<IUIAutomationElement> &element,
    ComPtr<IUIAutomationTextPattern> &pattern, bool walk_parents) {
    if (!in_unprotected_tree(ui, element.Get())) return false;
    ComPtr<IUIAutomationTreeWalker> walker;
    if (walk_parents && (FAILED(ui->get_RawViewWalker(&walker)) || !walker)) return false;
    for (int depth = 0; element && depth < 12; ++depth) {
        if (SUCCEEDED(element->GetCurrentPatternAs(UIA_TextPatternId, IID_PPV_ARGS(pattern.GetAddressOf())))
            && pattern) return true;
        if (!walk_parents) return false;
        ComPtr<IUIAutomationElement> parent;
        if (FAILED(walker->GetParentElement(element.Get(), &parent))) return false;
        element = std::move(parent);
    }
    return false;
}

bool element_has_root(IUIAutomation *ui, IUIAutomationElement *element, HWND root) {
    ComPtr<IUIAutomationTreeWalker> walker;
    if (FAILED(ui->get_RawViewWalker(&walker)) || !walker) return false;
    ComPtr<IUIAutomationElement> node = element;
    for (int depth = 0; node && depth < 24; ++depth) {
        UIA_HWND window = nullptr;
        if (SUCCEEDED(node->get_CurrentNativeWindowHandle(&window)) && window)
            return GetAncestor(static_cast<HWND>(window), GA_ROOT) == root;
        ComPtr<IUIAutomationElement> parent;
        if (FAILED(walker->GetParentElement(node.Get(), &parent))) return false;
        node = std::move(parent);
    }
    return false;
}

bool window_has_focus_at(HWND root, POINT point, DWORD &pid) {
    if (!root || GetForegroundWindow() != root || GetAncestor(WindowFromPoint(point), GA_ROOT) != root)
        return false;
    const DWORD thread = GetWindowThreadProcessId(root, &pid);
    GUITHREADINFO focus = {sizeof(focus)};
    return thread && GetGUIThreadInfo(thread, &focus) && focus.hwndFocus
        && GetAncestor(focus.hwndFocus, GA_ROOT) == root;
}

bool focused_editor_at(IUIAutomation *ui, IUIAutomationElement *hit, POINT point, HWND root,
    ComPtr<IUIAutomationElement> &editor, ComPtr<IUIAutomationTextPattern> &pattern) {
    CONTROLTYPEID role = 0;
    DWORD pid = 0;
    int hit_pid = 0;
    if (!window_has_focus_at(root, point, pid) || !capturable(root)
        || FAILED(hit->get_CurrentProcessId(&hit_pid)) || DWORD(hit_pid) != pid
        || FAILED(hit->get_CurrentControlType(&role)) || role != UIA_TextControlTypeId
        || !element_has_root(ui, hit, root) || !in_unprotected_tree(ui, hit)) return false;

    ComPtr<IUIAutomationElement> window;
    ComPtr<IUIAutomationCondition> focused_condition, edit_condition, condition;
    VARIANT has_focus = {};
    has_focus.vt = VT_BOOL;
    has_focus.boolVal = VARIANT_TRUE;
    VARIANT edit = {};
    edit.vt = VT_I4;
    edit.lVal = UIA_EditControlTypeId;
    if (FAILED(ui->ElementFromHandle(root, &window)) || !window
        || FAILED(ui->CreatePropertyCondition(UIA_HasKeyboardFocusPropertyId, has_focus, &focused_condition))
        || !focused_condition
        || FAILED(ui->CreatePropertyCondition(UIA_ControlTypePropertyId, edit, &edit_condition))
        || !edit_condition
        || FAILED(ui->CreateAndCondition(focused_condition.Get(), edit_condition.Get(), &condition))
        || !condition || FAILED(window->FindFirst(TreeScope_Descendants, condition.Get(), &editor)) || !editor)
        return false;

    int editor_pid = 0;
    BOOL control = FALSE;
    RECT bounds = {};
    if (FAILED(editor->get_CurrentProcessId(&editor_pid)) || DWORD(editor_pid) != pid
        || FAILED(editor->get_CurrentIsControlElement(&control)) || !control
        || FAILED(editor->get_CurrentBoundingRectangle(&bounds)) || !point_inside(rect_for(bounds), point))
        return false;
    pattern.Reset();
    return text_provider(ui, editor, pattern, false);
}

bool single_selection(IUIAutomationTextPattern *pattern, ComPtr<IUIAutomationTextRange> &range) {
    ComPtr<IUIAutomationTextRangeArray> ranges;
    int count = 0;
    return SUCCEEDED(pattern->GetSelection(&ranges)) && ranges
        && SUCCEEDED(ranges->get_Length(&count)) && count == 1
        && SUCCEEDED(ranges->GetElement(0, &range)) && range;
}

bool word_space(wchar_t ch) {
    WORD type = 0;
    return GetStringTypeW(CT_CTYPE1, &ch, 1, &type) && (type & C1_SPACE);
}

bool trim_word(ComPtr<IUIAutomationTextRange> &range, int limit) {
    using Text = std::unique_ptr<wchar_t, decltype(&SysFreeString)>;
    BSTR raw_text = nullptr;
    const HRESULT read = range->GetText(limit, &raw_text);
    Text text(raw_text, SysFreeString);
    if (FAILED(read) || !text) return false;

    const int length = SysStringLen(text.get());
    int first = 0, last = length;
    while (first < last && word_space(text.get()[first])) ++first;
    // An accessibility placeholder can have bounds without representing selectable text.
    if (std::all_of(text.get() + first, text.get() + last, [](wchar_t ch) {
        return word_space(ch) || ch == L'\ufffc' || ch == L'\u200b' || ch == L'\ufeff' || ch == L'\u2060';
    })) return false;
    // A capped provider read does not reveal the end of the word.
    if (length >= limit) return true;
    while (last > first && word_space(text.get()[last - 1])) --last;
    if (first == 0 && last == length) return true;

    const auto has_word = [&](IUIAutomationTextRange *candidate) {
        BSTR value = nullptr;
        const HRESULT read_word = candidate->GetText(limit, &value);
        Text selection(value, SysFreeString);
        return SUCCEEDED(read_word) && selection && SysStringLen(selection.get()) == UINT(last - first)
            && wmemcmp(selection.get(), text.get() + first, last - first) == 0;
    };
    ComPtr<IUIAutomationTextRange> trimmed;
    int moved = 0;
    if (SUCCEEDED(range->Clone(&trimmed)) && trimmed
        && (!first || SUCCEEDED(trimmed->MoveEndpointByUnit(TextPatternRangeEndpoint_Start,
            TextUnit_Character, first, &moved)))
        && (last == length || SUCCEEDED(trimmed->MoveEndpointByUnit(TextPatternRangeEndpoint_End,
            TextUnit_Character, last - length, &moved)))
        && has_word(trimmed.Get())) {
        range = std::move(trimmed);
        return true;
    }

    // A provider can count CRLF as one character while returning two UTF-16 units.
    Text word(SysAllocStringLen(text.get() + first, last - first), SysFreeString);
    trimmed.Reset();
    if (!word || FAILED(range->FindText(word.get(), FALSE, FALSE, &trimmed)) || !trimmed
        || !has_word(trimmed.Get())) return false;
    range = std::move(trimmed);
    return true;
}

Rect range_bounds(IUIAutomationTextRange *range, Rect display, const POINT *point = nullptr) {
    SAFEARRAY *rects = nullptr;
    if (FAILED(range->GetBoundingRectangles(&rects)) || !rects) return {};
    Rect result = {};
    bool covers_point = !point;
    double *data = nullptr;
    LONG first = 0, last = -1;
    if (SafeArrayGetDim(rects) == 1 && rects->cbElements == sizeof(double)
        && SUCCEEDED(SafeArrayGetLBound(rects, 1, &first)) && SUCCEEDED(SafeArrayGetUBound(rects, 1, &last))
        && SUCCEEDED(SafeArrayAccessData(rects, reinterpret_cast<void **>(&data)))) {
        const long count = (std::min)(last - first + 1, 4096L);
        for (long i = 0; i + 3 < count; i += 4) {
            const Rect visible = intersect({data[i], data[i+1], data[i+2], data[i+3]}, display);
            if (point && point_inside(visible, *point)) covers_point = true;
            result = unite(result, visible);
        }
        SafeArrayUnaccessData(rects);
    }
    SafeArrayDestroy(rects);
    return covers_point ? result : Rect{};
}

Rect word_bounds(ComPtr<IUIAutomationTextRange> &range, Rect display, POINT point, int capacity) {
    if (FAILED(range->ExpandToEnclosingUnit(TextUnit_Word)) || !trim_word(range, capacity)) return {};
    return range_bounds(range.Get(), display, &point);
}

bool same_visible_selection(IUIAutomationTextRange *selected, BSTR text, int capacity,
    Rect bounds, Rect display, POINT point) {
    const UINT length = SysStringLen(text);
    if (length >= UINT(capacity)) return false;
    BSTR actual = nullptr;
    const HRESULT read = selected->GetText(capacity, &actual);
    const bool same_text = SUCCEEDED(read) && actual && SysStringLen(actual) == length
        && wmemcmp(actual, text, length) == 0;
    SysFreeString(actual);
    if (!same_text) return false;
    const Rect actual_bounds = range_bounds(selected, display, &point);
    return usable(actual_bounds) && std::abs(bounds.x - actual_bounds.x) <= 1
        && std::abs(bounds.y - actual_bounds.y) <= 1 && std::abs(bounds.w - actual_bounds.w) <= 1
        && std::abs(bounds.h - actual_bounds.h) <= 1;
}

bool visible_prefix(IUIAutomationTextRange *visible, int length, ComPtr<IUIAutomationTextRange> &prefix) {
    prefix.Reset();
    if (FAILED(visible->Clone(&prefix)) || !prefix
        || FAILED(prefix->MoveEndpointByRange(TextPatternRangeEndpoint_End, visible,
            TextPatternRangeEndpoint_Start))) return false;
    if (!length) return true;
    int moved = 0, order = 0;
    if (FAILED(prefix->MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, length, &moved))
        || moved <= 0 || FAILED(prefix->CompareEndpoints(TextPatternRangeEndpoint_End, visible,
            TextPatternRangeEndpoint_End, &order))) return false;
    return order <= 0 || SUCCEEDED(prefix->MoveEndpointByRange(TextPatternRangeEndpoint_End, visible,
        TextPatternRangeEndpoint_End));
}

bool visible_character_at(IUIAutomationTextPattern *pattern, Rect display, POINT point,
    ComPtr<IUIAutomationTextRange> &character) {
    ComPtr<IUIAutomationTextRangeArray> ranges;
    int count = 0;
    if (FAILED(pattern->GetVisibleRanges(&ranges)) || !ranges || FAILED(ranges->get_Length(&count))) return false;

    constexpr int max_ranges = 16;
    constexpr int max_characters = 512;
    for (int i = 0; i < (std::min)(count, max_ranges); ++i) {
        ComPtr<IUIAutomationTextRange> visible, prefix;
        if (FAILED(ranges->GetElement(i, &visible)) || !visible
            || !usable(range_bounds(visible.Get(), display, &point))
            || !visible_prefix(visible.Get(), max_characters, prefix)
            || !usable(range_bounds(prefix.Get(), display, &point))) continue;

        // Some providers expose accurate range geometry even when RangeFromPoint misses.
        int first = 1, last = max_characters;
        while (first < last) {
            const int middle = first + (last - first) / 2;
            if (!visible_prefix(visible.Get(), middle, prefix)) return false;
            if (usable(range_bounds(prefix.Get(), display, &point))) last = middle;
            else first = middle + 1;
        }
        ComPtr<IUIAutomationTextRange> before;
        if (!visible_prefix(visible.Get(), first, prefix) || !visible_prefix(visible.Get(), first - 1, before)
            || FAILED(prefix->MoveEndpointByRange(TextPatternRangeEndpoint_Start, before.Get(),
                TextPatternRangeEndpoint_End))
            || !usable(range_bounds(prefix.Get(), display, &point))) return false;
        character = std::move(prefix);
        return true;
    }
    return false;
}

bool same_element(IUIAutomation *ui, IUIAutomationElement *a, IUIAutomationElement *b) {
    BOOL same = FALSE;
    return b && SUCCEEDED(ui->CompareElements(a, b, &same)) && same;
}

HWND clipboard_window() {
    // A real owner is required by EmptyClipboard before SetClipboardData.
    return CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, nullptr, nullptr);
}

bool put_clipboard_text(const wchar_t *text, UINT len) {
    const size_t bytes = (size_t(len) + 1) * sizeof(wchar_t);
    HGLOBAL data = GlobalAlloc(GMEM_MOVEABLE, bytes);
    if (!data) return false;
    auto dest = static_cast<wchar_t *>(GlobalLock(data));
    if (!dest) { GlobalFree(data); return false; }
    memcpy(dest, text, size_t(len) * sizeof(wchar_t));
    dest[len] = L'\0';
    GlobalUnlock(data);

    HWND owner = clipboard_window();
    bool copied = false;
    if (owner && OpenClipboard(owner)) {
        copied = EmptyClipboard() && SetClipboardData(CF_UNICODETEXT, data);
        CloseClipboard();
    }
    if (owner) DestroyWindow(owner);
    if (!copied) GlobalFree(data);
    return copied;
}

bool can_cut(IUIAutomation *ui, IUIAutomationElement *element, IUIAutomationTextRange *range) {
    ComPtr<IUIAutomationElement> focused;
    ComPtr<IUIAutomationTextPattern> pattern;
    ComPtr<IUIAutomationTextRange> selected;
    BOOL same_range = FALSE;
    if (FAILED(ui->GetFocusedElement(&focused)) || !focused || !text_provider(ui, focused, pattern, true)
        || !same_element(ui, element, focused.Get()) || !single_selection(pattern.Get(), selected)
        || FAILED(range->Compare(selected.Get(), &same_range)) || !same_range) return false;
    VARIANT value = {};
    bool editable = SUCCEEDED(range->GetAttributeValue(UIA_IsReadOnlyAttributeId, &value))
        && value.vt == VT_BOOL && value.boolVal == VARIANT_FALSE;
    VariantClear(&value);
    if (!editable) return false;
    for (int vk : {VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, int('X')}) {
        if (GetAsyncKeyState(vk) & 0x8000) return false;
    }
    return desktop_available();
}

bool send_cut() {
    INPUT input[4] = {};
    for (auto &key : input) key.type = INPUT_KEYBOARD;
    input[0].ki.wVk = input[3].ki.wVk = VK_CONTROL;
    input[1].ki.wVk = input[2].ki.wVk = 'X';
    input[2].ki.dwFlags = input[3].ki.dwFlags = KEYEVENTF_KEYUP;
    UINT sent = SendInput(4, input, sizeof(INPUT));
    if (sent > 0 && sent < 4) SendInput(2, input + 2, sizeof(INPUT));
    return sent == 4;
}

struct WindowEnumeration {
    Rect display;
    Window *windows;
    int capacity, count;
    const char *find_id;
    HWND found;
};

BOOL CALLBACK enumerate_window(HWND hwnd, LPARAM userdata) {
    auto &ctx = *reinterpret_cast<WindowEnumeration *>(userdata);
    if (ctx.count >= ctx.capacity) return FALSE;
    if (!IsWindowVisible(hwnd) || IsIconic(hwnd) || GetWindow(hwnd, GW_OWNER)
        || (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW)) return TRUE;

    DWORD cloaked = 0;
    if (SUCCEEDED(DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) && cloaked) return TRUE;
    if (!capturable(hwnd)) return TRUE;
    RECT bounds = {};
    if (FAILED(DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &bounds, sizeof(bounds)))
        && !GetWindowRect(hwnd, &bounds)) return TRUE;
    Rect rect = rect_for(bounds);
    if (!usable(intersect(rect, ctx.display))) return TRUE;
    DWORD pid = 0;
    if (!GetWindowThreadProcessId(hwnd, &pid)) return TRUE;
    // Avoid synchronous WM_GETTEXT calls to windows owned by our own process.
    if (pid == GetCurrentProcessId()) return TRUE;

    wchar_t title[512] = {};
    int len = GetWindowTextW(hwnd, title, ARRAYSIZE(title));
    if (len <= 0) return TRUE;
    Window &out = ctx.windows[ctx.count];
    if (!to_utf8(title, len, out.title, sizeof(out.title))) return TRUE;
    out.rect = rect;
    snprintf(out.id, sizeof(out.id), "win:%lu:%llx", pid,
        static_cast<unsigned long long>(reinterpret_cast<uintptr_t>(hwnd)));
    if (ctx.find_id) {
        if (strcmp(ctx.find_id, out.id) != 0) return TRUE;
        ctx.found = hwnd;
        return FALSE;
    }
    ++ctx.count;
    return TRUE;
}
} // namespace

extern "C" int fd_host_win_desktop_controls_ready() {
    return desktop_available() ? 1 : 0;
}

extern "C" int fd_desktop_active(const char *id, Rect *display) {
    if (!desktop_available()) return Unavailable;
    DpiContext dpi;
    if (!*id) {
        MONITORINFO info = {sizeof(info)};
        if (!GetMonitorInfoW(MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY), &info)) return NoTarget;
        *display = rect_for(info.rcMonitor);
        return Ok;
    }
    wchar_t name[64] = {};
    if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, id, -1, name, ARRAYSIZE(name))) return NoTarget;
    DISPLAY_DEVICEW device = {};
    for (DWORD index = 0;; ++index) {
        device.cb = sizeof(device);
        if (!EnumDisplayDevicesW(nullptr, index, &device, 0)) return NoTarget;
        if ((device.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) && _wcsicmp(device.DeviceName, name) == 0)
            break;
    }
    DEVMODEW mode = {};
    mode.dmSize = sizeof(mode);
    if (!EnumDisplaySettingsW(name, ENUM_CURRENT_SETTINGS, &mode)) return NoTarget;
    *display = {double(mode.dmPosition.x), double(mode.dmPosition.y), double(mode.dmPelsWidth), double(mode.dmPelsHeight)};
    return Ok;
}

extern "C" int fd_desktop_windows(const Rect *display, Window *windows, int capacity) {
    if (!desktop_available()) return Unavailable;
    DpiContext dpi;
    WindowEnumeration ctx = {*display, windows, capacity, 0, nullptr, nullptr};
    EnumWindows(enumerate_window, reinterpret_cast<LPARAM>(&ctx));
    return desktop_available() ? ctx.count : Unavailable;
}

extern "C" int fd_desktop_raise(const Rect *display, const char *id) {
    if (!desktop_available()) return Unavailable;
    DpiContext dpi;
    Window candidate = {};
    WindowEnumeration ctx = {*display, &candidate, 1, 0, id, nullptr};
    EnumWindows(enumerate_window, reinterpret_cast<LPARAM>(&ctx));
    if (!ctx.found) return NoTarget;
    if (GetForegroundWindow() == ctx.found) return Ok;
    if (!desktop_available()) return Unavailable;
    if (!SetForegroundWindow(ctx.found)) {
        Automation automation;
        ComPtr<IUIAutomationElement> window;
        if (!automation.ui || FAILED(automation.ui->ElementFromHandle(ctx.found, &window)) || !window
            || !safe_element(window.Get()) || FAILED(window->SetFocus())) return ActivationFailed;
    }
    for (int i = 0; i < 10 && GetForegroundWindow() != ctx.found; ++i) Sleep(10);
    if (!desktop_available()) return Unavailable;
    return GetForegroundWindow() == ctx.found ? Ok : ActivationFailed;
}

extern "C" int fd_desktop_hit(double x, double y, Rect *rect, char *role, int cap) {
    if (!desktop_available()) return Unavailable;
    DpiContext dpi;
    Automation automation;
    if (!automation.ui) return Unsupported;
    POINT point = {LONG(std::floor(x)), LONG(std::floor(y))};
    ComPtr<IUIAutomationElement> element;
    CONTROLTYPEID control = 0;
    RECT bounds = {};
    if (!element_at(automation.ui.Get(), point, element)
        || FAILED(element->get_CurrentBoundingRectangle(&bounds))
        || FAILED(element->get_CurrentControlType(&control))) return NoTarget;
    if (!in_unprotected_tree(automation.ui.Get(), element.Get())) return Permission;
    *rect = rect_for(bounds);
    snprintf(role, cap, "%s", role_name(control));
    return desktop_available() ? Ok : Unavailable;
}

extern "C" int fd_desktop_selection(int action, int has_point, double x, double y,
    const Rect *display, Rect *rect, char *out, int capacity) {
    if (!desktop_available()) return Unavailable;
    DpiContext dpi;
    Automation automation;
    if (!automation.ui) return Unsupported;
    auto ui = automation.ui.Get();
    POINT point = {LONG(std::floor(x)), LONG(std::floor(y))};
    ComPtr<IUIAutomationElement> element;
    if (action == Word || (action == All && has_point)) {
        if (!has_point || !element_at(ui, point, element)) return NoTarget;
    } else if (FAILED(ui->GetFocusedElement(&element)) || !element) {
        return action == Clear ? Ok : NoTarget;
    }

    ComPtr<IUIAutomationTextPattern> pattern;
    const ComPtr<IUIAutomationElement> hit = action == Word ? element : nullptr;
    HWND editor_root = nullptr;
    if (!text_provider(ui, element, pattern, true)) {
        if (action != Word) return action == Clear ? Ok : Unsupported;
        editor_root = GetForegroundWindow();
        if (!focused_editor_at(ui, hit.Get(), point, editor_root, element, pattern)) return Unsupported;
    }
    RECT bounds = {};
    if (FAILED(element->get_CurrentBoundingRectangle(&bounds))
        || !usable(intersect(rect_for(bounds), *display))) return NoTarget;

    ComPtr<IUIAutomationTextRange> range;
    bool used_visible_character = false;
    if (action == Word) {
        *rect = {};
        if (!editor_root && SUCCEEDED(pattern->RangeFromPoint(point, &range)) && range) {
            // The nearest insertion point can be after the glyph under the pointer.
            ComPtr<IUIAutomationTextRange> previous;
            const HRESULT cloned = range->Clone(&previous);
            *rect = word_bounds(range, *display, point, capacity);
            int moved = 0;
            if (!usable(*rect) && SUCCEEDED(cloned) && previous
                && SUCCEEDED(previous->Move(TextUnit_Character, -1, &moved)) && moved == -1) {
                *rect = word_bounds(previous, *display, point, capacity);
                range = std::move(previous);
            }
        }
        if (!usable(*rect)) {
            if (!visible_character_at(pattern.Get(), *display, point, range)) return NoTarget;
            *rect = word_bounds(range, *display, point, capacity);
            if (!usable(*rect)) return NoTarget;
            used_visible_character = true;
        }
    } else if (action == All) {
        if (FAILED(pattern->get_DocumentRange(&range)) || !range) return Unsupported;
    } else if (!single_selection(pattern.Get(), range)) {
        return action == Clear ? Ok : NoTarget;
    }

    if (action == Start || action == End) {
        if (!has_point || !point_inside(rect_for(bounds), point)) return NoTarget;
        ComPtr<IUIAutomationTextRange> caret;
        if (FAILED(pattern->RangeFromPoint(point, &caret)) || !caret) return NoTarget;
        auto endpoint = action == Start ? TextPatternRangeEndpoint_Start : TextPatternRangeEndpoint_End;
        auto fixed = action == Start ? TextPatternRangeEndpoint_End : TextPatternRangeEndpoint_Start;
        int order = 0;
        if (FAILED(caret->CompareEndpoints(TextPatternRangeEndpoint_Start, range.Get(), fixed, &order)))
            return Unsupported;
        if ((action == Start && order < 0) || (action == End && order > 0)) {
            if (FAILED(range->MoveEndpointByRange(endpoint, caret.Get(), TextPatternRangeEndpoint_Start)))
                return Unsupported;
        }
    } else if (action == Clear) {
        if (!desktop_available()) return Unavailable;
        return SUCCEEDED(range->MoveEndpointByRange(TextPatternRangeEndpoint_Start, range.Get(),
            TextPatternRangeEndpoint_End)) && SUCCEEDED(range->Select()) ? Ok : Unsupported;
    }

    if (action != Word) *rect = range_bounds(range.Get(), *display);
    if (!usable(*rect)) return NoTarget;
    const bool entire_text = action == Copy || action == Cut;
    BSTR text = nullptr;
    const HRESULT read = range->GetText(capacity, &text);
    bool nonempty = SUCCEEDED(read) && text && SysStringLen(text) > 0;
    bool converted = nonempty && to_utf8(text, SysStringLen(text), out, capacity, entire_text);
    int result = Unsupported;
    if (converted && desktop_available()) {
        if (action == Copy) {
            result = put_clipboard_text(text, SysStringLen(text)) ? Ok : Unavailable;
        } else if (action == Cut) {
            result = can_cut(ui, element.Get(), range.Get()) && send_cut() ? Ok : Unsupported;
        } else {
            BOOL focusable = FALSE;
            if (editor_root) {
                DWORD pid = 0;
                int editor_pid = 0;
                BOOL has_focus = FALSE;
                if (!window_has_focus_at(editor_root, point, pid)
                    || FAILED(element->get_CurrentProcessId(&editor_pid)) || DWORD(editor_pid) != pid
                    || FAILED(element->get_CurrentHasKeyboardFocus(&has_focus)) || !has_focus) {
                    SysFreeString(text);
                    return NoTarget;
                }
            } else if ((action == Word || (action == All && has_point))
                && SUCCEEDED(element->get_CurrentIsKeyboardFocusable(&focusable)) && focusable) {
                element->SetFocus();
            }
            result = SUCCEEDED(range->Select()) ? Ok : Unsupported;
            if (result == Ok && used_visible_character) {
                result = Unsupported;
                for (int attempt = 0; attempt < 4; ++attempt) {
                    DWORD pid = 0;
                    if (editor_root && !window_has_focus_at(editor_root, point, pid)) break;
                    ComPtr<IUIAutomationTextRange> selected;
                    BOOL same = FALSE;
                    if (single_selection(pattern.Get(), selected)
                        && ((SUCCEEDED(range->Compare(selected.Get(), &same)) && same)
                            || same_visible_selection(selected.Get(), text, capacity, *rect, *display, point))) {
                        result = Ok;
                        break;
                    }
                    if (attempt < 3) Sleep(20);
                }
            }
        }
    }
    SysFreeString(text);
    return desktop_available() ? result : Unavailable;
}

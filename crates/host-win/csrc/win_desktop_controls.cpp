#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <ole2.h>
#include <Dwmapi.h>
#include <UIAutomation.h>
#include <Wtsapi32.h>
#include <wrl/client.h>

#include "win_ocr.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cwctype>
#include <initializer_list>
#include <memory>
#include <mutex>
#include <string>
#include <utility>
#include <vector>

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

std::atomic<int> g_clipboard_probe_active{0};
std::atomic<unsigned long long> g_clipboard_seq_delta{0};

struct FallbackSelection {
    bool active = false;
    bool copyable = false;
    HWND root = nullptr;
    POINT start_pt = {};
    POINT end_pt = {};
    Rect rect = {};
    std::wstring text;
};

std::mutex g_fallback_mu;
FallbackSelection g_fallback_sel;

void clear_fallback_selection() {
    std::lock_guard<std::mutex> lk(g_fallback_mu);
    g_fallback_sel = FallbackSelection{};
}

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

Rect rect_from_ocr(FdOcrRect r) {
    return {r.x, r.y, r.w, r.h};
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
    element.Reset();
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
    for (int depth = 0; node && depth < 80; ++depth) {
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

bool is_chromium_hwnd(HWND hwnd) {
    if (!hwnd) return false;
    wchar_t cls[64] = {};
    if (!GetClassNameW(hwnd, cls, ARRAYSIZE(cls))) return false;
    return wcsncmp(cls, L"Chrome_WidgetWin_", 17) == 0
        || wcscmp(cls, L"Chrome_RenderWidgetHostHWND") == 0;
}

BOOL CALLBACK find_render_widget_cb(HWND hwnd, LPARAM lparam) {
    wchar_t cls[64] = {};
    if (GetClassNameW(hwnd, cls, ARRAYSIZE(cls)) && wcscmp(cls, L"Chrome_RenderWidgetHostHWND") == 0) {
        *reinterpret_cast<HWND *>(lparam) = hwnd;
        return FALSE;
    }
    return TRUE;
}

void wake_chromium_accessibility(IUIAutomation *ui, HWND target, HWND root) {
    DWORD_PTR res = 0;
    constexpr LONG kUiaRootObjectId = -25L;
    HWND render_hwnd = nullptr;
    if (is_chromium_hwnd(target) && target != root) {
        render_hwnd = target;
    } else if (root) {
        EnumChildWindows(root, find_render_widget_cb, reinterpret_cast<LPARAM>(&render_hwnd));
    }
    for (HWND h : {render_hwnd, target, root}) {
        if (!h) continue;
        SendMessageTimeoutW(h, WM_GETOBJECT, 0, OBJID_CLIENT, SMTO_ABORTIFHUNG, 45, &res);
        SendMessageTimeoutW(h, WM_GETOBJECT, 0, kUiaRootObjectId, SMTO_ABORTIFHUNG, 45, &res);
    }
    // Touch DocumentRange + GetBoundingRectangles to trigger Blink AXMode::kInlineTextBoxes.
    HWND doc_hwnd = render_hwnd ? render_hwnd : root;
    if (ui && doc_hwnd) {
        ComPtr<IUIAutomationElement> el;
        if (SUCCEEDED(ui->ElementFromHandle(doc_hwnd, &el)) && el) {
            ComPtr<IUIAutomationTextPattern> pat;
            if (FAILED(el->GetCurrentPatternAs(UIA_TextPatternId, IID_PPV_ARGS(pat.GetAddressOf()))) || !pat) {
                VARIANT doc_var = {};
                doc_var.vt = VT_I4;
                doc_var.lVal = UIA_DocumentControlTypeId;
                ComPtr<IUIAutomationCondition> cond;
                ComPtr<IUIAutomationElement> doc_el;
                if (SUCCEEDED(ui->CreatePropertyCondition(UIA_ControlTypePropertyId, doc_var, &cond)) && cond
                    && SUCCEEDED(el->FindFirst(TreeScope_Descendants, cond.Get(), &doc_el)) && doc_el) {
                    doc_el->GetCurrentPatternAs(UIA_TextPatternId, IID_PPV_ARGS(pat.GetAddressOf()));
                }
            }
            if (pat) {
                ComPtr<IUIAutomationTextRange> dr;
                if (SUCCEEDED(pat->get_DocumentRange(&dr)) && dr) {
                    SAFEARRAY *rects = nullptr;
                    if (SUCCEEDED(dr->GetBoundingRectangles(&rects)) && rects) {
                        SafeArrayDestroy(rects);
                    }
                }
            }
        }
    }
}

bool text_provider(IUIAutomation *ui, ComPtr<IUIAutomationElement> &element,
    ComPtr<IUIAutomationTextPattern> &pattern, bool walk_parents) {
    if (!in_unprotected_tree(ui, element.Get())) return false;
    ComPtr<IUIAutomationTreeWalker> walker;
    if (walk_parents && (FAILED(ui->get_RawViewWalker(&walker)) || !walker)) return false;
    // Deep Electron/Monaco workbenches nest text spans 18-32 DOM nodes below Document.
    for (int depth = 0; element && depth < 48; ++depth) {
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
    for (int depth = 0; node && depth < 64; ++depth) {
        UIA_HWND window = nullptr;
        if (SUCCEEDED(node->get_CurrentNativeWindowHandle(&window)) && window)
            return GetAncestor(static_cast<HWND>(window), GA_ROOT) == root;
        ComPtr<IUIAutomationElement> parent;
        if (FAILED(walker->GetParentElement(node.Get(), &parent))) return false;
        node = std::move(parent);
    }
    return false;
}

bool is_interactive_non_text_control(IUIAutomation *ui, IUIAutomationElement *hit) {
    if (!hit) return false;
    ComPtr<IUIAutomationTreeWalker> walker;
    if (FAILED(ui->get_RawViewWalker(&walker)) || !walker) return false;
    ComPtr<IUIAutomationElement> node = hit;
    for (int depth = 0; node && depth < 10; ++depth) {
        CONTROLTYPEID role = 0;
        if (SUCCEEDED(node->get_CurrentControlType(&role))) {
            switch (role) {
                case UIA_ButtonControlTypeId:
                case UIA_SplitButtonControlTypeId:
                case UIA_MenuItemControlTypeId:
                case UIA_MenuBarControlTypeId:
                case UIA_MenuControlTypeId:
                case UIA_ToolBarControlTypeId:
                case UIA_TitleBarControlTypeId:
                case UIA_TabItemControlTypeId:
                case UIA_CheckBoxControlTypeId:
                case UIA_RadioButtonControlTypeId:
                case UIA_ComboBoxControlTypeId:
                case UIA_HyperlinkControlTypeId:
                case UIA_ScrollBarControlTypeId:
                case UIA_ThumbControlTypeId:
                case UIA_SliderControlTypeId:
                case UIA_HeaderItemControlTypeId:
                    return true;
                case UIA_DocumentControlTypeId:
                case UIA_EditControlTypeId:
                case UIA_WindowControlTypeId:
                    return false;
                default:
                    break;
            }
        }
        ComPtr<IUIAutomationElement> parent;
        if (FAILED(walker->GetParentElement(node.Get(), &parent))) break;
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

bool allowed_editor_hit_role(CONTROLTYPEID role) {
    return role == UIA_TextControlTypeId || role == UIA_EditControlTypeId
        || role == UIA_DocumentControlTypeId || role == UIA_GroupControlTypeId
        || role == UIA_PaneControlTypeId || role == UIA_CustomControlTypeId;
}

bool focused_editor_at(IUIAutomation *ui, IUIAutomationElement *hit, POINT point, HWND root,
    ComPtr<IUIAutomationElement> &editor, ComPtr<IUIAutomationTextPattern> &pattern) {
    CONTROLTYPEID role = 0;
    DWORD pid = 0;
    int hit_pid = 0;
    if (!hit || !window_has_focus_at(root, point, pid) || !capturable(root)
        || FAILED(hit->get_CurrentProcessId(&hit_pid)) || DWORD(hit_pid) != pid
        || FAILED(hit->get_CurrentControlType(&role)) || !allowed_editor_hit_role(role)
        || is_interactive_non_text_control(ui, hit)
        || !element_has_root(ui, hit, root) || !in_unprotected_tree(ui, hit)) return false;

    ComPtr<IUIAutomationElement> window;
    ComPtr<IUIAutomationCondition> focused_condition, edit_condition, doc_condition, role_condition, condition;
    VARIANT has_focus = {};
    has_focus.vt = VT_BOOL;
    has_focus.boolVal = VARIANT_TRUE;
    VARIANT edit = {};
    edit.vt = VT_I4;
    edit.lVal = UIA_EditControlTypeId;
    VARIANT doc = {};
    doc.vt = VT_I4;
    doc.lVal = UIA_DocumentControlTypeId;
    if (FAILED(ui->ElementFromHandle(root, &window)) || !window
        || FAILED(ui->CreatePropertyCondition(UIA_HasKeyboardFocusPropertyId, has_focus, &focused_condition))
        || !focused_condition
        || FAILED(ui->CreatePropertyCondition(UIA_ControlTypePropertyId, edit, &edit_condition))
        || !edit_condition
        || FAILED(ui->CreatePropertyCondition(UIA_ControlTypePropertyId, doc, &doc_condition))
        || !doc_condition
        || FAILED(ui->CreateOrCondition(edit_condition.Get(), doc_condition.Get(), &role_condition))
        || !role_condition
        || FAILED(ui->CreateAndCondition(focused_condition.Get(), role_condition.Get(), &condition))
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

bool has_nonempty_uia_selection(IUIAutomationTextPattern *pattern) {
    ComPtr<IUIAutomationTextRange> selected;
    if (!single_selection(pattern, selected)) return false;
    BSTR raw = nullptr;
    const bool ok = SUCCEEDED(selected->GetText(64, &raw)) && raw && SysStringLen(raw) > 0;
    if (raw) SysFreeString(raw);
    return ok;
}

bool word_space(wchar_t ch) {
    WORD type = 0;
    return GetStringTypeW(CT_CTYPE1, &ch, 1, &type) && (type & C1_SPACE);
}

bool placeholder_or_space(wchar_t ch) {
    return word_space(ch) || ch == L'\ufffc' || ch == L'\u200b' || ch == L'\ufeff' || ch == L'\u2060';
}

bool has_meaningful_text(const wchar_t *data, size_t len) {
    if (!data || len == 0) return false;
    return !std::all_of(data, data + len, placeholder_or_space);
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
    if (std::all_of(text.get() + first, text.get() + last, placeholder_or_space)) return false;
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

// Windows 10 1809+ / Windows 11 isolates Win32 clipboards per Logon Session LUID.
// When `--session-host` runs as `LocalSystem` (0x3e7) inside the interactive desktop,
// impersonate the active console user's primary token around clipboard calls so Copy
// and transactional Ctrl+C readback operate on the interactive user's real clipboard.
class ConsoleClipboardScope {
public:
    ConsoleClipboardScope() {
        const DWORD sid = WTSGetActiveConsoleSessionId();
        if (sid == 0xFFFFFFFF) return;
        HANDLE tok = nullptr;
        if (WTSQueryUserToken(sid, &tok) && tok) {
            user_token_ = tok;
            impersonating_ = (ImpersonateLoggedOnUser(user_token_) != FALSE);
        }
    }

    ~ConsoleClipboardScope() {
        if (impersonating_) RevertToSelf();
        if (user_token_) CloseHandle(user_token_);
    }

    ConsoleClipboardScope(const ConsoleClipboardScope &) = delete;
    ConsoleClipboardScope &operator=(const ConsoleClipboardScope &) = delete;

    template <typename Fn>
    auto with_self(Fn &&fn) -> decltype(fn()) {
        if (impersonating_) {
            RevertToSelf();
            impersonating_ = false;
        }
        struct Reimpersonate {
            ConsoleClipboardScope *self;
            ~Reimpersonate() {
                if (self->user_token_) {
                    self->impersonating_ = (ImpersonateLoggedOnUser(self->user_token_) != FALSE);
                }
            }
        } guard{this};
        return fn();
    }

private:
    HANDLE user_token_ = nullptr;
    bool impersonating_ = false;
};

HWND clipboard_window() {
    // A real owner is required by EmptyClipboard before SetClipboardData.
    return CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, nullptr, nullptr);
}

void mark_clipboard_exclude_history() {
    static const UINT fmt_exclude = RegisterClipboardFormatW(L"ExcludeClipboardContentFromMonitorProcessing");
    static const UINT fmt_history = RegisterClipboardFormatW(L"CanIncludeInClipboardHistory");
    static const UINT fmt_cloud = RegisterClipboardFormatW(L"CanUploadToCloudClipboard");
    if (fmt_exclude) {
        HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, sizeof(DWORD));
        if (h) {
            if (auto *p = static_cast<DWORD *>(GlobalLock(h))) { *p = 1; GlobalUnlock(h); }
            if (!SetClipboardData(fmt_exclude, h)) GlobalFree(h);
        }
    }
    for (UINT fmt : {fmt_history, fmt_cloud}) {
        if (!fmt) continue;
        HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, sizeof(DWORD));
        if (h) {
            if (auto *p = static_cast<DWORD *>(GlobalLock(h))) { *p = 0; GlobalUnlock(h); }
            if (!SetClipboardData(fmt, h)) GlobalFree(h);
        }
    }
}

bool open_clipboard_retry(HWND owner) {
    for (int i = 0; i < 25; ++i) {
        if (OpenClipboard(owner)) return true;
        Sleep(5);
    }
    return false;
}

bool put_clipboard_text(const wchar_t *text, UINT len) {
    ConsoleClipboardScope clip_scope;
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
    if (owner && open_clipboard_retry(owner)) {
        copied = EmptyClipboard() && SetClipboardData(CF_UNICODETEXT, data);
        CloseClipboard();
    }
    if (owner) DestroyWindow(owner);
    if (!copied) GlobalFree(data);
    return copied;
}

bool is_hglobal_clipboard_format(UINT fmt) {
    // Exclude GDI/metafile/owner-display handles (non-HGLOBAL) and internal history markers.
    switch (fmt) {
        case 0:
        case CF_BITMAP:
        case CF_METAFILEPICT:
        case CF_PALETTE:
        case CF_ENHMETAFILE:
        case CF_OWNERDISPLAY:
        case CF_DSPTEXT:
        case CF_DSPBITMAP:
        case CF_DSPMETAFILEPICT:
        case CF_DSPENHMETAFILE:
        case CF_OEMTEXT:
        case CF_LOCALE:
            return false;
        default:
            break;
    }
    if (fmt >= CF_GDIOBJFIRST && fmt <= CF_GDIOBJLAST) return false;
    if (fmt >= CF_PRIVATEFIRST && fmt <= CF_PRIVATELAST) return false;
    if (fmt >= 0xC000) {
        wchar_t name[128] = {};
        if (GetClipboardFormatNameW(fmt, name, ARRAYSIZE(name)) > 0) {
            if (_wcsicmp(name, L"ExcludeClipboardContentFromMonitorProcessing") == 0
                || _wcsicmp(name, L"CanIncludeInClipboardHistory") == 0
                || _wcsicmp(name, L"CanUploadToCloudClipboard") == 0
                || _wcsicmp(name, L"DataObject") == 0
                || _wcsicmp(name, L"Ole Private Data") == 0) {
                return false;
            }
        }
    }
    return true;
}

struct SavedClipFormat {
    UINT format;
    std::vector<uint8_t> bytes;
};

std::vector<SavedClipFormat> snapshot_clipboard(HWND owner) {
    std::vector<SavedClipFormat> saved;
    if (!open_clipboard_retry(owner)) return saved;
    const bool has_unicode = IsClipboardFormatAvailable(CF_UNICODETEXT) != FALSE;
    constexpr size_t kMaxTotalBytes = 16 * 1024 * 1024;
    size_t total = 0;
    for (UINT fmt = EnumClipboardFormats(0); fmt != 0; fmt = EnumClipboardFormats(fmt)) {
        if (fmt == CF_TEXT && has_unicode) continue;
        if (!is_hglobal_clipboard_format(fmt)) continue;
        HANDLE h = GetClipboardData(fmt);
        if (!h) continue;
        SIZE_T sz = GlobalSize(h);
        if (sz == 0 || sz > kMaxTotalBytes || total + sz > kMaxTotalBytes) continue;
        const void *ptr = GlobalLock(h);
        if (!ptr) continue;
        SavedClipFormat item;
        item.format = fmt;
        item.bytes.resize(sz);
        std::memcpy(item.bytes.data(), ptr, sz);
        GlobalUnlock(h);
        total += sz;
        saved.push_back(std::move(item));
    }
    CloseClipboard();
    return saved;
}

void restore_clipboard(HWND owner, const std::vector<SavedClipFormat> &saved) {
    if (!open_clipboard_retry(owner)) return;
    EmptyClipboard();
    mark_clipboard_exclude_history();
    for (const auto &item : saved) {
        HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, item.bytes.size());
        if (!h) continue;
        void *dst = GlobalLock(h);
        if (!dst) {
            GlobalFree(h);
            continue;
        }
        std::memcpy(dst, item.bytes.data(), item.bytes.size());
        GlobalUnlock(h);
        if (!SetClipboardData(item.format, h)) {
            GlobalFree(h);
        }
    }
    CloseClipboard();
}

bool no_modifiers_pressed() {
    for (int vk : {VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON,
                   int('C'), int('X'), int('A')}) {
        if (GetAsyncKeyState(vk) & 0x8000) return false;
    }
    return desktop_available();
}

bool send_ctrl_chord(WORD letter) {
    INPUT input[4] = {};
    for (auto &key : input) key.type = INPUT_KEYBOARD;
    input[0].ki.wVk = input[3].ki.wVk = VK_CONTROL;
    input[1].ki.wVk = input[2].ki.wVk = letter;
    input[2].ki.dwFlags = input[3].ki.dwFlags = KEYEVENTF_KEYUP;
    UINT sent = SendInput(4, input, sizeof(INPUT));
    if (sent > 0 && sent < 4) SendInput(2, input + 2, sizeof(INPUT));
    return sent == 4;
}

INPUT make_mouse_input(POINT pt, DWORD flags) {
    const int vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
    const int vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
    const int vw = (std::max)(GetSystemMetrics(SM_CXVIRTUALSCREEN) - 1, 1);
    const int vh = (std::max)(GetSystemMetrics(SM_CYVIRTUALSCREEN) - 1, 1);
    INPUT in = {};
    in.type = INPUT_MOUSE;
    in.mi.dx = LONG(std::llround(((double(pt.x - vx) + 0.5) * 65535.0) / double(vw)));
    in.mi.dy = LONG(std::llround(((double(pt.y - vy) + 0.5) * 65535.0) / double(vh)));
    in.mi.dwFlags = flags | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    return in;
}

void send_single_click(POINT pt) {
    INPUT ev[3] = {
        make_mouse_input(pt, MOUSEEVENTF_MOVE),
        make_mouse_input(pt, MOUSEEVENTF_LEFTDOWN),
        make_mouse_input(pt, MOUSEEVENTF_LEFTUP),
    };
    SendInput(3, ev, sizeof(INPUT));
}

void send_double_click(POINT pt) {
    INPUT first[3] = {
        make_mouse_input(pt, MOUSEEVENTF_MOVE),
        make_mouse_input(pt, MOUSEEVENTF_LEFTDOWN),
        make_mouse_input(pt, MOUSEEVENTF_LEFTUP),
    };
    SendInput(3, first, sizeof(INPUT));
    Sleep(18);
    INPUT second[2] = {
        make_mouse_input(pt, MOUSEEVENTF_LEFTDOWN),
        make_mouse_input(pt, MOUSEEVENTF_LEFTUP),
    };
    SendInput(2, second, sizeof(INPUT));
}

void send_mouse_drag(POINT from, POINT to) {
    INPUT down[2] = {
        make_mouse_input(from, MOUSEEVENTF_MOVE),
        make_mouse_input(from, MOUSEEVENTF_LEFTDOWN),
    };
    SendInput(2, down, sizeof(INPUT));
    Sleep(15);
    POINT mid = {(from.x + to.x) / 2, (from.y + to.y) / 2};
    INPUT move1 = make_mouse_input(mid, MOUSEEVENTF_MOVE);
    SendInput(1, &move1, sizeof(INPUT));
    Sleep(10);
    INPUT up[2] = {
        make_mouse_input(to, MOUSEEVENTF_MOVE),
        make_mouse_input(to, MOUSEEVENTF_LEFTUP),
    };
    SendInput(2, up, sizeof(INPUT));
}

// Transactional Ctrl+C readback: snapshots user clipboard, clears, sends Ctrl+C, reads UTF-16,
// and restores original clipboard while shielding FastDesk's clipboard sync loop.
bool probe_copy_selection(HWND sync_hwnd, std::wstring &out_text) {
    out_text.clear();
    if (!no_modifiers_pressed()) return false;

    ConsoleClipboardScope clip_scope;

    struct ProbeGuard {
        DWORD seq_before = GetClipboardSequenceNumber();
        ProbeGuard() { g_clipboard_probe_active.fetch_add(1, std::memory_order_acq_rel); }
        ~ProbeGuard() {
            const DWORD seq_after = GetClipboardSequenceNumber();
            if (seq_after >= seq_before) {
                g_clipboard_seq_delta.fetch_add(seq_after - seq_before, std::memory_order_acq_rel);
            }
            g_clipboard_probe_active.fetch_sub(1, std::memory_order_acq_rel);
        }
    } guard;

    HWND owner = clipboard_window();
    if (!owner) return false;
    const auto saved = snapshot_clipboard(owner);

    if (open_clipboard_retry(owner)) {
        EmptyClipboard();
        mark_clipboard_exclude_history();
        CloseClipboard();
    }

    const DWORD baseline_seq = GetClipboardSequenceNumber();
    bool got = false;
    const bool sent = clip_scope.with_self([&]() {
        if (!send_ctrl_chord('C')) return false;
        Sleep(12);
        if (sync_hwnd && IsWindow(sync_hwnd)) {
            DWORD_PTR ack = 0;
            SendMessageTimeoutW(sync_hwnd, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 180, &ack);
        }
        return true;
    });
    if (sent) {
        bool seq_changed = (GetClipboardSequenceNumber() != baseline_seq);
        for (int i = 0; !seq_changed && i < 20; ++i) {
            Sleep(8);
            if (GetClipboardSequenceNumber() != baseline_seq) {
                seq_changed = true;
                break;
            }
        }
        if (seq_changed) {
            // Allow OLE/WinForms `OleSetClipboard` + `OleFlushClipboard` two-phase commit
            // to finish before locking the clipboard so we do not trigger its 100ms retry loop.
            Sleep(18);
            if (open_clipboard_retry(owner)) {
                HANDLE h = GetClipboardData(CF_UNICODETEXT);
                if (h) {
                    const auto *wstr = static_cast<const wchar_t *>(GlobalLock(h));
                    if (wstr) {
                        const size_t max_units = GlobalSize(h) / sizeof(wchar_t);
                        const size_t len = wcsnlen(wstr, max_units);
                        if (has_meaningful_text(wstr, len)) {
                            out_text.assign(wstr, len);
                            got = true;
                        }
                        GlobalUnlock(h);
                    }
                }
                CloseClipboard();
            }
        }
    }

    restore_clipboard(owner, saved);
    DestroyWindow(owner);
    return got;
}

std::wstring trim_selection_text(const std::wstring &raw) {
    size_t first = 0;
    size_t last = raw.size();
    while (first < last && placeholder_or_space(raw[first])) ++first;
    while (last > first && placeholder_or_space(raw[last - 1])) --last;
    return raw.substr(first, last - first);
}

bool looks_like_overselected_line(const std::wstring &copied, const wchar_t *ocr_token) {
    if (copied.find(L'\n') != std::wstring::npos || copied.find(L'\r') != std::wstring::npos) {
        return true;
    }
    bool token_has_space = false;
    for (const wchar_t *p = ocr_token; p && *p; ++p) {
        if (word_space(*p)) { token_has_space = true; break; }
    }
    if (!token_has_space) {
        int spaces = 0;
        for (wchar_t ch : copied) {
            if (word_space(ch)) ++spaces;
        }
        if (spaces >= 1) return true;
    }
    return false;
}

std::wstring normalize_for_span(const wchar_t *s, size_t n) {
    std::wstring out;
    out.reserve(n);
    for (size_t i = 0; i < n; ++i) {
        if (!placeholder_or_space(s[i])) {
            out.push_back(static_cast<wchar_t>(std::towlower(s[i])));
        }
    }
    return out;
}

Rect match_ocr_span_rect(const FdOcrHitResult &ocr, const std::wstring &selected, Rect display) {
    if (ocr.hit_index < 0 || ocr.hit_index >= ocr.word_count) return {};
    const Rect hit_rect = intersect(rect_from_ocr(ocr.words[ocr.hit_index].rect), display);
    const std::wstring target = normalize_for_span(selected.data(), selected.size());
    if (target.empty()) return hit_rect;

    const int hit = ocr.hit_index;
    int best_score = 1000000;
    Rect best_rect = hit_rect;
    for (int start = (std::max)(0, hit - 12); start <= hit; ++start) {
        std::wstring acc;
        Rect span_rect = {};
        for (int end = start; end < (std::min)(ocr.word_count, hit + 13); ++end) {
            acc += normalize_for_span(ocr.words[end].text, size_t(ocr.words[end].text_len));
            span_rect = unite(span_rect, rect_from_ocr(ocr.words[end].rect));
            if (end < hit) continue;
            if (acc == target) {
                const Rect clipped = intersect(span_rect, display);
                if (usable(clipped)) return clipped;
            }
            if (acc.size() >= target.size() && acc.find(target) != std::wstring::npos) {
                const int diff = int(acc.size() - target.size());
                if (diff < best_score) {
                    const Rect clipped = intersect(span_rect, display);
                    if (usable(clipped)) {
                        best_score = diff;
                        best_rect = clipped;
                    }
                }
            }
            if (acc.size() > target.size() + 16) break;
        }
    }
    return best_rect;
}

bool ensure_window_foreground_at(HWND root, POINT point) {
    if (!root || GetAncestor(WindowFromPoint(point), GA_ROOT) != root) return false;
    if (GetForegroundWindow() == root) return true;
    SetForegroundWindow(root);
    for (int i = 0; i < 6 && GetForegroundWindow() != root; ++i) Sleep(10);
    return GetForegroundWindow() == root;
}

int tier2_ocr_word_selection(IUIAutomation *ui, IUIAutomationElement *hit, POINT point,
    const Rect *display, Rect *rect, char *out, int capacity) {
    if (!desktop_available()) return Unavailable;
    if (hit) {
        if (!in_unprotected_tree(ui, hit)) return Permission;
        if (is_interactive_non_text_control(ui, hit)) return NoTarget;
    }

    HWND target = WindowFromPoint(point);
    HWND root = target ? GetAncestor(target, GA_ROOT) : nullptr;
    if (!root) return NoTarget;
    if (!capturable(root)) return Permission;
    const DWORD win_thread = GetWindowThreadProcessId(root, nullptr);
    const bool same_thread = win_thread == GetCurrentThreadId();

    RECT win_bounds = {};
    if (FAILED(DwmGetWindowAttribute(root, DWMWA_EXTENDED_FRAME_BOUNDS, &win_bounds, sizeof(win_bounds)))
        && !GetWindowRect(root, &win_bounds)) return NoTarget;
    const Rect clipped_win = intersect(rect_for(win_bounds), *display);
    if (!usable(clipped_win) || !point_inside(clipped_win, point)) return NoTarget;

    RECT ocr_clip = {
        LONG(std::floor(clipped_win.x)),
        LONG(std::floor(clipped_win.y)),
        LONG(std::ceil(clipped_win.x + clipped_win.w)),
        LONG(std::ceil(clipped_win.y + clipped_win.h)),
    };

    FdOcrHitResult ocr = {};
    if (!fd_win_ocr_hit_line(point, ocr_clip, &ocr) || ocr.hit_index < 0 || ocr.hit_index >= ocr.word_count) {
        return NoTarget;
    }

    const FdOcrWord &hit_word = ocr.words[ocr.hit_index];
    if (!has_meaningful_text(hit_word.text, size_t(hit_word.text_len))) return NoTarget;
    Rect final_rect = intersect(rect_from_ocr(hit_word.rect), *display);
    if (!usable(final_rect)) return NoTarget;

    std::wstring final_text(hit_word.text, size_t(hit_word.text_len));
    bool copyable = false;

    if (!same_thread && no_modifiers_pressed() && ensure_window_foreground_at(root, point)) {
        std::wstring copied;
        send_double_click(point);
        Sleep(22);
        if (probe_copy_selection(target, copied)) {
            std::wstring trimmed = trim_selection_text(copied);
            if (!trimmed.empty() && !looks_like_overselected_line(trimmed, hit_word.text)) {
                final_text = std::move(trimmed);
                final_rect = match_ocr_span_rect(ocr, final_text, *display);
                copyable = true;
            }
        }
        if (!copyable && no_modifiers_pressed() && GetForegroundWindow() == root) {
            const LONG cy = LONG(std::llround(final_rect.y + final_rect.h * 0.5));
            const POINT drag_from = {LONG(std::floor(final_rect.x)), cy};
            const POINT drag_to = {LONG(std::ceil(final_rect.x + final_rect.w)), cy};
            if (drag_to.x > drag_from.x + 1) {
                send_mouse_drag(drag_from, drag_to);
                Sleep(22);
                copied.clear();
                if (probe_copy_selection(target, copied)) {
                    std::wstring trimmed = trim_selection_text(copied);
                    if (!trimmed.empty()) {
                        final_text = std::move(trimmed);
                        final_rect = match_ocr_span_rect(ocr, final_text, *display);
                        copyable = true;
                    }
                }
            }
        }
    }

    if (!usable(final_rect) || !to_utf8(final_text.data(), int(final_text.size()), out, capacity, false)) {
        return NoTarget;
    }

    *rect = final_rect;
    {
        std::lock_guard<std::mutex> lk(g_fallback_mu);
        g_fallback_sel.active = true;
        g_fallback_sel.copyable = copyable;
        g_fallback_sel.root = root;
        const LONG cy = LONG(std::llround(final_rect.y + final_rect.h * 0.5));
        g_fallback_sel.start_pt = {LONG(std::floor(final_rect.x)), cy};
        g_fallback_sel.end_pt = {LONG(std::ceil(final_rect.x + final_rect.w)), cy};
        g_fallback_sel.rect = final_rect;
        g_fallback_sel.text = std::move(final_text);
    }
    return desktop_available() ? Ok : Unavailable;
}

int handle_fallback_followup(int action, int has_point, POINT point, const Rect *display,
    Rect *rect, char *out, int capacity) {
    FallbackSelection snap;
    {
        std::lock_guard<std::mutex> lk(g_fallback_mu);
        if (!g_fallback_sel.active) return Unsupported;
        snap = g_fallback_sel;
    }
    if (!snap.root || !IsWindow(snap.root)) {
        clear_fallback_selection();
        return action == Clear ? Ok : NoTarget;
    }
    if (!capturable(snap.root)) {
        clear_fallback_selection();
        return Permission;
    }

    if (action == Clear) {
        if (snap.copyable && GetForegroundWindow() == snap.root && no_modifiers_pressed()
            && GetAncestor(WindowFromPoint(snap.end_pt), GA_ROOT) == snap.root) {
            send_single_click(snap.end_pt);
        }
        clear_fallback_selection();
        return desktop_available() ? Ok : Unavailable;
    }

    if (action == Copy) {
        if (!to_utf8(snap.text.data(), int(snap.text.size()), out, capacity, true)) return Unsupported;
        *rect = intersect(snap.rect, *display);
        if (!usable(*rect)) return NoTarget;
        return put_clipboard_text(snap.text.data(), UINT(snap.text.size())) ? Ok : Unavailable;
    }

    if (action == Cut) {
        if (!snap.copyable || GetForegroundWindow() != snap.root || !no_modifiers_pressed()) return Unsupported;
        if (!to_utf8(snap.text.data(), int(snap.text.size()), out, capacity, true)) return Unsupported;
        *rect = intersect(snap.rect, *display);
        if (!usable(*rect)) return NoTarget;
        if (!send_ctrl_chord('X')) return Unsupported;
        clear_fallback_selection();
        return desktop_available() ? Ok : Unavailable;
    }

    RECT win_bounds = {};
    if (FAILED(DwmGetWindowAttribute(snap.root, DWMWA_EXTENDED_FRAME_BOUNDS, &win_bounds, sizeof(win_bounds)))
        && !GetWindowRect(snap.root, &win_bounds)) return NoTarget;
    const Rect clipped_win = intersect(rect_for(win_bounds), *display);
    if (!usable(clipped_win)) return NoTarget;

    if (action == All) {
        if (GetForegroundWindow() != snap.root || !no_modifiers_pressed()) return Unsupported;
        if (!send_ctrl_chord('A')) return Unsupported;
        Sleep(25);
        std::wstring copied;
        if (!probe_copy_selection(snap.root, copied) || copied.empty()) return Unsupported;
        if (!to_utf8(copied.data(), int(copied.size()), out, capacity, false)) return Unsupported;
        *rect = clipped_win;
        {
            std::lock_guard<std::mutex> lk(g_fallback_mu);
            g_fallback_sel.active = true;
            g_fallback_sel.copyable = true;
            g_fallback_sel.root = snap.root;
            g_fallback_sel.rect = clipped_win;
            g_fallback_sel.text = std::move(copied);
        }
        return desktop_available() ? Ok : Unavailable;
    }

    if (action == Start || action == End) {
        if (!has_point || !snap.copyable || GetForegroundWindow() != snap.root
            || !point_inside(clipped_win, point) || !no_modifiers_pressed()) return NoTarget;
        const POINT fixed = (action == Start) ? snap.end_pt : snap.start_pt;
        send_mouse_drag(fixed, point);
        Sleep(22);
        std::wstring copied;
        if (!probe_copy_selection(snap.root, copied) || copied.empty()) return NoTarget;
        POINT new_start = (action == Start) ? point : snap.start_pt;
        POINT new_end = (action == Start) ? snap.end_pt : point;
        if (new_start.y > new_end.y + 6 || (std::abs(new_start.y - new_end.y) <= 6 && new_start.x > new_end.x)) {
            std::swap(new_start, new_end);
        }
        const double min_x = double((std::min)(new_start.x, new_end.x));
        const double max_x = double((std::max)(new_start.x, new_end.x));
        const double min_y = (std::min)({double(new_start.y) - 10.0, double(new_end.y) - 10.0, snap.rect.y});
        const double max_y = (std::max)({double(new_start.y) + 10.0, double(new_end.y) + 10.0, snap.rect.y + snap.rect.h});
        Rect new_rect = intersect({min_x, min_y, (std::max)(max_x - min_x, 8.0), (std::max)(max_y - min_y, 12.0)}, *display);
        if (!usable(new_rect) || !to_utf8(copied.data(), int(copied.size()), out, capacity, false)) return NoTarget;
        *rect = new_rect;
        {
            std::lock_guard<std::mutex> lk(g_fallback_mu);
            g_fallback_sel.active = true;
            g_fallback_sel.copyable = true;
            g_fallback_sel.root = snap.root;
            g_fallback_sel.start_pt = new_start;
            g_fallback_sel.end_pt = new_end;
            g_fallback_sel.rect = new_rect;
            g_fallback_sel.text = std::move(copied);
        }
        return desktop_available() ? Ok : Unavailable;
    }

    return Unsupported;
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
    return send_ctrl_chord('X');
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

extern "C" int fd_host_win_clipboard_probe_active() {
    return g_clipboard_probe_active.load(std::memory_order_acquire) > 0 ? 1 : 0;
}

extern "C" unsigned long long fd_host_win_clipboard_seq_delta() {
    return g_clipboard_seq_delta.load(std::memory_order_acquire);
}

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

    if (action != Word) {
        bool has_fallback = false;
        {
            std::lock_guard<std::mutex> lk(g_fallback_mu);
            has_fallback = g_fallback_sel.active;
        }
        if (has_fallback) {
            return handle_fallback_followup(action, has_point, point, display, rect, out, capacity);
        }
    }

    HWND hit_wnd = has_point ? WindowFromPoint(point) : nullptr;
    HWND hit_root = hit_wnd ? GetAncestor(hit_wnd, GA_ROOT) : nullptr;
    const bool chromium_target = (action == Word) && (is_chromium_hwnd(hit_wnd) || is_chromium_hwnd(hit_root));

    ComPtr<IUIAutomationElement> element;
    if (action == Word || (action == All && has_point)) {
        if (!has_point) return NoTarget;
        if (!element_at(ui, point, element)) {
            if (action == Word) return tier2_ocr_word_selection(ui, nullptr, point, display, rect, out, capacity);
            return NoTarget;
        }
    } else if (FAILED(ui->GetFocusedElement(&element)) || !element) {
        return action == Clear ? Ok : NoTarget;
    }

    if (!in_unprotected_tree(ui, element.Get())) return Permission;

    ComPtr<IUIAutomationTextPattern> pattern;
    ComPtr<IUIAutomationElement> hit = action == Word ? element : nullptr;
    HWND editor_root = nullptr;
    bool woke_chromium = false;

    const auto resolve_uia_word = [&](ComPtr<IUIAutomationTextRange> &out_range, bool &used_vis) -> bool {
        *rect = {};
        out_range.Reset();
        used_vis = false;
        if (!editor_root && SUCCEEDED(pattern->RangeFromPoint(point, &out_range)) && out_range) {
            ComPtr<IUIAutomationTextRange> previous;
            const HRESULT cloned = out_range->Clone(&previous);
            *rect = word_bounds(out_range, *display, point, capacity);
            int moved = 0;
            if (!usable(*rect) && SUCCEEDED(cloned) && previous
                && SUCCEEDED(previous->Move(TextUnit_Character, -1, &moved)) && moved == -1) {
                *rect = word_bounds(previous, *display, point, capacity);
                out_range = std::move(previous);
            }
        }
        if (!usable(*rect)) {
            if (!visible_character_at(pattern.Get(), *display, point, out_range)) return false;
            *rect = word_bounds(out_range, *display, point, capacity);
            if (!usable(*rect)) return false;
            used_vis = true;
        }
        return usable(*rect);
    };

    if (!text_provider(ui, element, pattern, true)) {
        if (action == Word) {
            if (chromium_target) {
                woke_chromium = true;
                wake_chromium_accessibility(ui, hit_wnd, hit_root);
                for (int attempt = 0; attempt < 5 && !pattern; ++attempt) {
                    Sleep(30);
                    if (element_at(ui, point, element)) {
                        hit = element;
                        text_provider(ui, element, pattern, true);
                    }
                }
            }
            if (!pattern) {
                editor_root = GetForegroundWindow();
                if (!focused_editor_at(ui, hit.Get(), point, editor_root, element, pattern)) {
                    return tier2_ocr_word_selection(ui, hit.Get(), point, display, rect, out, capacity);
                }
            }
        } else {
            return action == Clear ? Ok : Unsupported;
        }
    }

    RECT bounds = {};
    if (FAILED(element->get_CurrentBoundingRectangle(&bounds))
        || !usable(intersect(rect_for(bounds), *display))) {
        if (action == Word) return tier2_ocr_word_selection(ui, hit.Get(), point, display, rect, out, capacity);
        return NoTarget;
    }

    ComPtr<IUIAutomationTextRange> range;
    bool used_visible_character = false;
    if (action == Word) {
        if (!resolve_uia_word(range, used_visible_character) && chromium_target) {
            if (!woke_chromium) {
                woke_chromium = true;
                wake_chromium_accessibility(ui, hit_wnd, hit_root);
            }
            for (int attempt = 0; attempt < 4; ++attempt) {
                Sleep(30);
                ComPtr<IUIAutomationElement> refreshed;
                ComPtr<IUIAutomationTextPattern> refreshed_pat;
                if (element_at(ui, point, refreshed)) {
                    hit = refreshed;
                    if (text_provider(ui, refreshed, refreshed_pat, true)) {
                        element = std::move(refreshed);
                        pattern = std::move(refreshed_pat);
                        editor_root = nullptr;
                    }
                }
                if (pattern && resolve_uia_word(range, used_visible_character)) break;
            }
        }
        if (!usable(*rect)) {
            return tier2_ocr_word_selection(ui, hit.Get(), point, display, rect, out, capacity);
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
        clear_fallback_selection();
        return SUCCEEDED(range->MoveEndpointByRange(TextPatternRangeEndpoint_Start, range.Get(),
            TextPatternRangeEndpoint_End)) && SUCCEEDED(range->Select()) ? Ok : Unsupported;
    }

    if (action != Word) *rect = range_bounds(range.Get(), *display);
    if (!usable(*rect)) {
        if (action == Word) return tier2_ocr_word_selection(ui, hit.Get(), point, display, rect, out, capacity);
        return NoTarget;
    }
    const bool entire_text = action == Copy || action == Cut;
    BSTR text = nullptr;
    const HRESULT read = range->GetText(capacity, &text);
    bool nonempty = SUCCEEDED(read) && text && SysStringLen(text) > 0
        && has_meaningful_text(text, SysStringLen(text));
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
                    return tier2_ocr_word_selection(ui, hit.Get(), point, display, rect, out, capacity);
                }
            } else if ((action == Word || (action == All && has_point))
                && SUCCEEDED(element->get_CurrentIsKeyboardFocusable(&focusable)) && focusable) {
                element->SetFocus();
            }
            const bool uia_selected = SUCCEEDED(range->Select());
            result = uia_selected ? Ok : Unsupported;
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

            // Default VS Code / Monaco sets `user-select: none` on `.view-lines`, so Document's
            // UIA TextRange resolves exact AST text & bounds even when DOM `range->Select()` leaves
            // UIA selection empty. Bridge native editor selection and cache fallback state seamlessly.
            if (action == Word && (!uia_selected || !has_nonempty_uia_selection(pattern.Get()))) {
                HWND target_root = hit_root ? hit_root : GetForegroundWindow();
                bool copyable = false;
                if (target_root && !is_interactive_non_text_control(ui, hit.Get())
                    && no_modifiers_pressed() && ensure_window_foreground_at(target_root, point)) {
                    const LONG cy = LONG(std::llround(rect->y + rect->h * 0.5));
                    const POINT drag_from = {LONG(std::floor(rect->x)), cy};
                    const POINT drag_to = {LONG(std::ceil(rect->x + rect->w)), cy};
                    if (drag_to.x > drag_from.x + 1) {
                        send_mouse_drag(drag_from, drag_to);
                    } else {
                        send_double_click(point);
                    }
                    copyable = true;
                }
                std::lock_guard<std::mutex> lk(g_fallback_mu);
                g_fallback_sel.active = true;
                g_fallback_sel.copyable = copyable;
                g_fallback_sel.root = target_root;
                const LONG cy = LONG(std::llround(rect->y + rect->h * 0.5));
                g_fallback_sel.start_pt = {LONG(std::floor(rect->x)), cy};
                g_fallback_sel.end_pt = {LONG(std::ceil(rect->x + rect->w)), cy};
                g_fallback_sel.rect = *rect;
                g_fallback_sel.text.assign(text, SysStringLen(text));
                result = Ok;
            } else if (result == Ok) {
                clear_fallback_selection();
            }
        }
    } else if (action == Word) {
        SysFreeString(text);
        return tier2_ocr_word_selection(ui, hit.Get(), point, display, rect, out, capacity);
    }
    SysFreeString(text);
    return desktop_available() ? result : Unavailable;
}

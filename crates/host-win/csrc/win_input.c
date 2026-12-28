#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <wtsapi32.h>
#include <tlhelp32.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdarg.h>
#include <string.h>
#include <wchar.h>

static volatile LONG g_unlock_busy = 0;

static void unlock_diag_log(const char *fmt, ...) {
    char msg[512];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(msg, sizeof(msg), fmt, ap);
    va_end(ap);
    CreateDirectoryA("C:\\ProgramData\\FastDesk", NULL);
    FILE *f = fopen("C:\\ProgramData\\FastDesk\\unlock_diag.log", "a");
    if (f) {
        SYSTEMTIME st;
        GetLocalTime(&st);
        fprintf(f, "[%02u:%02u:%02u.%03u] %s\n",
                st.wHour, st.wMinute, st.wSecond, st.wMilliseconds, msg);
        fclose(f);
    }
}

static uint32_t g_held_mouse_mask = 0;
static bool g_held_vks[256] = {0};
static volatile LONG g_mon_left = 0;
static volatile LONG g_mon_top = 0;
static volatile LONG g_mon_w = 0;
static volatile LONG g_mon_h = 0;

void fd_host_win_set_input_monitor_rect(int left, int top, int width, int height) {
    InterlockedExchange(&g_mon_left, (LONG)left);
    InterlockedExchange(&g_mon_top, (LONG)top);
    InterlockedExchange(&g_mon_w, (LONG)width);
    InterlockedExchange(&g_mon_h, (LONG)height);
}

// Keep input thread attached to whichever Windows desktop is currently receiving input
// (Default user desktop, Winlogon lock/PIN screen, or UAC secure desktop).
// Caches desktop checks for 40ms per thread unless `force` is true (e.g. after a 0-return SendInput).
static void sync_input_desktop_impl(bool force) {
    static __declspec(thread) HDESK tls_held_desk = NULL;
    static __declspec(thread) ULONGLONG tls_last_sync_ms = 0;
    ULONGLONG now_ms = GetTickCount64();
    if (!force && tls_held_desk != NULL && (now_ms - tls_last_sync_ms) < 40) {
        return;
    }
    tls_last_sync_ms = now_ms;

    HDESK cur = GetThreadDesktop(GetCurrentThreadId());
    HDESK inp = OpenInputDesktop(
        0, FALSE,
        DESKTOP_READOBJECTS | DESKTOP_CREATEWINDOW | DESKTOP_CREATEMENU |
        DESKTOP_HOOKCONTROL | DESKTOP_JOURNALRECORD | DESKTOP_JOURNALPLAYBACK |
        DESKTOP_ENUMERATE | DESKTOP_WRITEOBJECTS | DESKTOP_SWITCHDESKTOP | GENERIC_ALL
    );
    if (!inp) {
        inp = OpenInputDesktop(0, FALSE, MAXIMUM_ALLOWED);
    }
    if (!inp) return;

    WCHAR cur_name[128] = {0};
    WCHAR inp_name[128] = {0};
    DWORD n1 = 0, n2 = 0;
    bool have_cur = cur && GetUserObjectInformationW(cur, UOI_NAME, cur_name, sizeof(cur_name), &n1);
    bool have_inp = GetUserObjectInformationW(inp, UOI_NAME, inp_name, sizeof(inp_name), &n2);
    if (!have_cur || !have_inp || wcscmp(cur_name, inp_name) != 0) {
        if (SetThreadDesktop(inp)) {
            if (tls_held_desk && tls_held_desk != inp) {
                CloseDesktop(tls_held_desk);
            }
            tls_held_desk = inp;
            return;
        }
    }
    CloseDesktop(inp);
}

static void sync_input_desktop(void) {
    sync_input_desktop_impl(false);
}

static bool is_extended_vk(uint16_t vk) {
    switch (vk) {
        case VK_INSERT:
        case VK_DELETE:
        case VK_HOME:
        case VK_END:
        case VK_PRIOR:
        case VK_NEXT:
        case VK_LEFT:
        case VK_RIGHT:
        case VK_UP:
        case VK_DOWN:
        case VK_RCONTROL:
        case VK_RMENU:
        case VK_LWIN:
        case VK_RWIN:
        case VK_APPS:
        case VK_DIVIDE:
        case VK_NUMLOCK:
        case VK_SNAPSHOT:
            return true;
        default:
            return false;
    }
}

typedef HANDLE (WINAPI *PFN_SetThreadDpiAwarenessContext)(HANDLE);

static PFN_SetThreadDpiAwarenessContext get_set_thread_dpi_awareness_fn(void) {
    static volatile LONG state = 0;
    static PFN_SetThreadDpiAwarenessContext fn = NULL;
    if (InterlockedCompareExchange(&state, 1, 0) == 0) {
        HMODULE u32 = GetModuleHandleW(L"user32.dll");
        if (!u32) {
            u32 = LoadLibraryW(L"user32.dll");
        }
        if (u32) {
            fn = (PFN_SetThreadDpiAwarenessContext)GetProcAddress(
                u32,
                "SetThreadDpiAwarenessContext"
            );
        }
        InterlockedExchange(&state, 2);
    } else {
        while (InterlockedCompareExchange(&state, 2, 2) != 2) {
            Sleep(0);
        }
    }
    return fn;
}

static inline bool unlock_suppresses_remote_input(void) {
    return InterlockedCompareExchange(&g_unlock_busy, 0, 0) != 0;
}

static void send_mouse_rel_raw(int16_t dx, int16_t dy) {
    if (dx == 0 && dy == 0) return;
    sync_input_desktop();

    CURSORINFO ci;
    memset(&ci, 0, sizeof(ci));
    ci.cbSize = sizeof(ci);
    if (GetCursorInfo(&ci) && (ci.flags & CURSOR_SHOWING) != 0) {
        PFN_SetThreadDpiAwarenessContext set_dpi_fn = get_set_thread_dpi_awareness_fn();
        HANDLE prev_dpi_ctx = NULL;
        if (set_dpi_fn) {
            prev_dpi_ctx = set_dpi_fn((HANDLE)(intptr_t)-4); // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
        }
        POINT pt;
        BOOL ok_pt = GetCursorPos(&pt);
        int v_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        int v_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        int v_w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        int v_h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if (set_dpi_fn && prev_dpi_ctx) {
            set_dpi_fn(prev_dpi_ctx);
        }
        if (ok_pt && v_w > 0 && v_h > 0) {
            static volatile LONG s_rel_x = 0;
            static volatile LONG s_rel_y = 0;
            static ULONGLONG s_rel_tick = 0;
            ULONGLONG now = GetTickCount64();
            LONG cur_x = InterlockedCompareExchange(&s_rel_x, 0, 0);
            LONG cur_y = InterlockedCompareExchange(&s_rel_y, 0, 0);
            if ((now - s_rel_tick) > 60 || abs((int)pt.x - (int)cur_x) > 4 || abs((int)pt.y - (int)cur_y) > 4) {
                cur_x = pt.x;
                cur_y = pt.y;
            }
            int tx = (int)cur_x + (int)dx;
            int ty = (int)cur_y + (int)dy;
            int ml = (int)InterlockedCompareExchange(&g_mon_left, 0, 0);
            int mt = (int)InterlockedCompareExchange(&g_mon_top, 0, 0);
            int mw = (int)InterlockedCompareExchange(&g_mon_w, 0, 0);
            int mh = (int)InterlockedCompareExchange(&g_mon_h, 0, 0);
            if (mw > 0 && mh > 0 && cur_x >= ml && cur_x < ml + mw && cur_y >= mt && cur_y < mt + mh) {
                if (tx < ml) tx = ml;
                if (tx > ml + mw - 1) tx = ml + mw - 1;
                if (ty < mt) ty = mt;
                if (ty > mt + mh - 1) ty = mt + mh - 1;
            } else {
                if (tx < v_x) tx = v_x;
                if (tx > v_x + v_w - 1) tx = v_x + v_w - 1;
                if (ty < v_y) ty = v_y;
                if (ty > v_y + v_h - 1) ty = v_y + v_h - 1;
            }
            InterlockedExchange(&s_rel_x, (LONG)tx);
            InterlockedExchange(&s_rel_y, (LONG)ty);
            s_rel_tick = now;

            LONG abs_x = (LONG)(((double)(tx - v_x) + 0.5) * 65536.0 / (double)v_w);
            LONG abs_y = (LONG)(((double)(ty - v_y) + 0.5) * 65536.0 / (double)v_h);
            if (abs_x < 0) abs_x = 0;
            if (abs_x > 65535) abs_x = 65535;
            if (abs_y < 0) abs_y = 0;
            if (abs_y > 65535) abs_y = 65535;

            INPUT inp;
            memset(&inp, 0, sizeof(inp));
            inp.type = INPUT_MOUSE;
            inp.mi.dx = abs_x;
            inp.mi.dy = abs_y;
            inp.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
            if (SendInput(1, &inp, sizeof(INPUT)) == 0) {
                sync_input_desktop_impl(true);
                SendInput(1, &inp, sizeof(INPUT));
            }
            return;
        }
    }

    INPUT inp;
    memset(&inp, 0, sizeof(inp));
    inp.type = INPUT_MOUSE;
    inp.mi.dx = (LONG)dx;
    inp.mi.dy = (LONG)dy;
    inp.mi.dwFlags = MOUSEEVENTF_MOVE;
    if (SendInput(1, &inp, sizeof(INPUT)) == 0) {
        sync_input_desktop_impl(true);
        SendInput(1, &inp, sizeof(INPUT));
    }
}

static void send_key_raw(uint16_t vk, bool down) {
    sync_input_desktop();
    uint16_t clean_vk = vk & 0x00FF;
    if (clean_vk == 0) return;
    UINT scan = MapVirtualKeyW(clean_vk, MAPVK_VK_TO_VSC);
    INPUT inp;
    memset(&inp, 0, sizeof(inp));
    inp.type = INPUT_KEYBOARD;
    inp.ki.wVk = clean_vk;
    inp.ki.wScan = (WORD)scan;
    DWORD flags = 0;
    if (is_extended_vk(clean_vk)) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if (!down) {
        flags |= KEYEVENTF_KEYUP;
    }
    inp.ki.dwFlags = flags;
    g_held_vks[clean_vk] = down;
    if (SendInput(1, &inp, sizeof(INPUT)) == 0) {
        sync_input_desktop_impl(true);
        SendInput(1, &inp, sizeof(INPUT));
    }
}

void fd_host_win_mouse_move_abs_in_rect(
    int16_t x,
    int16_t y,
    int16_t ref_w,
    int16_t ref_h,
    int ml,
    int mt,
    int mw,
    int mh
) {
    if (ref_w <= 0 || ref_h <= 0 || unlock_suppresses_remote_input()) return;
    sync_input_desktop();

    // Query virtual desktop bounds in true physical pixels (matching QueryDisplayConfig ml/mt/mw/mh)
    // across mixed-DPI multi-monitor setups (e.g. 150% laptop + 125% external display).
    PFN_SetThreadDpiAwarenessContext set_dpi_fn = get_set_thread_dpi_awareness_fn();
    HANDLE prev_dpi_ctx = NULL;
    if (set_dpi_fn) {
        prev_dpi_ctx = set_dpi_fn((HANDLE)(intptr_t)-4); // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
    }
    int scr_w = GetSystemMetrics(SM_CXSCREEN);
    int scr_h = GetSystemMetrics(SM_CYSCREEN);
    int v_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
    int v_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    int v_w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    int v_h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    if (set_dpi_fn && prev_dpi_ctx) {
        set_dpi_fn(prev_dpi_ctx);
    }
    if (scr_w <= 0 || scr_h <= 0 || v_w <= 0 || v_h <= 0) return;

    double nx = (double)x / (double)ref_w;
    double ny = (double)y / (double)ref_h;
    if (nx < 0.0) nx = 0.0;
    if (nx > 1.0) nx = 1.0;
    if (ny < 0.0) ny = 0.0;
    if (ny > 1.0) ny = 1.0;

    if (mw <= 0 || mh <= 0) {
        ml = (int)InterlockedCompareExchange(&g_mon_left, 0, 0);
        mt = (int)InterlockedCompareExchange(&g_mon_top, 0, 0);
        mw = (int)InterlockedCompareExchange(&g_mon_w, 0, 0);
        mh = (int)InterlockedCompareExchange(&g_mon_h, 0, 0);
    }
    if (mw <= 0 || mh <= 0) {
        ml = 0;
        mt = 0;
        mw = scr_w;
        mh = scr_h;
    }
    // The middle of the pixel: the system cuts off the rest, and at its edge ends up one pixel before.
    int px = (int)(nx * (double)mw + 0.5);
    int py = (int)(ny * (double)mh + 0.5);
    if (px > mw - 1) px = mw - 1;
    if (py > mh - 1) py = mh - 1;
    LONG abs_x = (LONG)(((double)(ml + px - v_x) + 0.5) * 65536.0 / (double)v_w);
    LONG abs_y = (LONG)(((double)(mt + py - v_y) + 0.5) * 65536.0 / (double)v_h);
    if (abs_x < 0) abs_x = 0;
    if (abs_x > 65535) abs_x = 65535;
    if (abs_y < 0) abs_y = 0;
    if (abs_y > 65535) abs_y = 65535;

    INPUT inp;
    memset(&inp, 0, sizeof(inp));
    inp.type = INPUT_MOUSE;
    inp.mi.dx = abs_x;
    inp.mi.dy = abs_y;
    inp.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    SendInput(1, &inp, sizeof(INPUT));
}

void fd_host_win_mouse_move_abs(int16_t x, int16_t y, int16_t ref_w, int16_t ref_h) {
    fd_host_win_mouse_move_abs_in_rect(x, y, ref_w, ref_h, 0, 0, 0, 0);
}

void fd_host_win_mouse_move_rel(int16_t dx, int16_t dy) {
    if (unlock_suppresses_remote_input()) return;
    send_mouse_rel_raw(dx, dy);
}

void fd_host_win_mouse_button(uint8_t ml_button, bool down) {
    if (unlock_suppresses_remote_input()) return;
    sync_input_desktop();
    INPUT inp;
    memset(&inp, 0, sizeof(inp));
    inp.type = INPUT_MOUSE;

    switch (ml_button) {
        case 1:
            inp.mi.dwFlags = down ? MOUSEEVENTF_LEFTDOWN : MOUSEEVENTF_LEFTUP;
            break;
        case 2:
            inp.mi.dwFlags = down ? MOUSEEVENTF_MIDDLEDOWN : MOUSEEVENTF_MIDDLEUP;
            break;
        case 3:
            inp.mi.dwFlags = down ? MOUSEEVENTF_RIGHTDOWN : MOUSEEVENTF_RIGHTUP;
            break;
        case 4:
            inp.mi.dwFlags = down ? MOUSEEVENTF_XDOWN : MOUSEEVENTF_XUP;
            inp.mi.mouseData = XBUTTON1;
            break;
        case 5:
            inp.mi.dwFlags = down ? MOUSEEVENTF_XDOWN : MOUSEEVENTF_XUP;
            inp.mi.mouseData = XBUTTON2;
            break;
        default:
            return;
    }

    if (ml_button >= 1 && ml_button <= 5) {
        uint32_t bit = 1u << (ml_button - 1);
        if (down) g_held_mouse_mask |= bit;
        else g_held_mouse_mask &= ~bit;
    }
    if (SendInput(1, &inp, sizeof(INPUT)) == 0) {
        sync_input_desktop_impl(true);
        SendInput(1, &inp, sizeof(INPUT));
    }
}

void fd_host_win_scroll(int16_t vertical, int16_t horizontal) {
    if (unlock_suppresses_remote_input()) return;
    sync_input_desktop();
    if (vertical != 0) {
        INPUT inp;
        memset(&inp, 0, sizeof(inp));
        inp.type = INPUT_MOUSE;
        inp.mi.dwFlags = MOUSEEVENTF_WHEEL;
        inp.mi.mouseData = (DWORD)(int32_t)vertical;
        SendInput(1, &inp, sizeof(INPUT));
    }
    if (horizontal != 0) {
        INPUT inp;
        memset(&inp, 0, sizeof(inp));
        inp.type = INPUT_MOUSE;
        inp.mi.dwFlags = MOUSEEVENTF_HWHEEL;
        inp.mi.mouseData = (DWORD)(int32_t)horizontal;
        SendInput(1, &inp, sizeof(INPUT));
    }
}

void fd_host_win_key(uint16_t vk, bool down, uint8_t ml_mods) {
    (void)ml_mods;
    if (unlock_suppresses_remote_input()) return;
    send_key_raw(vk, down);
}

static void reset_input_raw(void) {
    for (uint8_t btn = 1; btn <= 5; btn++) {
        if (g_held_mouse_mask & (1u << (btn - 1))) {
            INPUT inp;
            memset(&inp, 0, sizeof(inp));
            inp.type = INPUT_MOUSE;
            if (btn == 1) inp.mi.dwFlags = MOUSEEVENTF_LEFTUP;
            else if (btn == 2) inp.mi.dwFlags = MOUSEEVENTF_MIDDLEUP;
            else if (btn == 3) inp.mi.dwFlags = MOUSEEVENTF_RIGHTUP;
            else if (btn == 4) { inp.mi.dwFlags = MOUSEEVENTF_XUP; inp.mi.mouseData = XBUTTON1; }
            else if (btn == 5) { inp.mi.dwFlags = MOUSEEVENTF_XUP; inp.mi.mouseData = XBUTTON2; }
            SendInput(1, &inp, sizeof(INPUT));
        }
    }
    g_held_mouse_mask = 0;
    for (int vk = 1; vk < 256; vk++) {
        if (g_held_vks[vk]) {
            send_key_raw((uint16_t)vk, false);
        }
    }
}

void fd_host_win_reset_input(void) {
    reset_input_raw();
}

void fd_host_win_lock_workstation(void) {
    LockWorkStation();
}

static bool logonui_running_in_active_session(void) {
    DWORD active_sid = WTSGetActiveConsoleSessionId();
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snap == INVALID_HANDLE_VALUE) return false;
    PROCESSENTRY32W pe;
    pe.dwSize = sizeof(pe);
    bool found = false;
    if (Process32FirstW(snap, &pe)) {
        do {
            if (_wcsicmp(pe.szExeFile, L"LogonUI.exe") == 0) {
                DWORD sid = 0xFFFFFFFFu;
                if (active_sid == 0xFFFFFFFFu ||
                    (ProcessIdToSessionId(pe.th32ProcessID, &sid) && sid == active_sid)) {
                    found = true;
                    break;
                }
            }
        } while (Process32NextW(snap, &pe));
    }
    CloseHandle(snap);
    return found;
}

// Fast lock check (<0.05ms, NO CreateToolhelp32Snapshot process scan) for hot typing & polling loops.
static bool is_session_locked_fast(void) {
    HDESK inp = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS);
    if (!inp) inp = OpenInputDesktop(0, FALSE, MAXIMUM_ALLOWED);
    if (inp) {
        WCHAR name[128] = {0};
        DWORD needed = 0;
        bool ok = GetUserObjectInformationW(inp, UOI_NAME, name, sizeof(name), &needed) != 0;
        CloseDesktop(inp);
        if (ok && _wcsicmp(name, L"Default") != 0) {
            return true;
        }
    }
    WTSINFOEXW *info = NULL;
    DWORD bytes = 0;
    DWORD sid = WTSGetActiveConsoleSessionId();
    if (sid != 0xFFFFFFFFu &&
        WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, sid, WTSSessionInfoEx, (LPWSTR *)&info, &bytes) &&
        info) {
        bool locked = (info->Level == 1 && info->Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK);
        WTSFreeMemory(info);
        if (locked) return true;
    }
    return false;
}

// When unlock_worker_thread last saw the desktop come back, in GetTickCount64 time.
static volatile LONG64 g_unlocked_at = 0;

static bool is_windows_session_locked(void) {
    if (is_session_locked_fast()) {
        return true;
    }
    // LogonUI.exe takes most of a second to exit after an unlock. The desktop is already usable.
    LONG64 unlocked_at = InterlockedCompareExchange64(&g_unlocked_at, 0, 0);
    if (unlocked_at != 0 && GetTickCount64() - (ULONGLONG)unlocked_at < 3000) {
        return false;
    }
    // Fallback: LogonUI.exe only exists while Windows is locked / awaiting credentials
    return logonui_running_in_active_session();
}

static void send_unicode_char(uint16_t ch) {
    INPUT inps[2];
    memset(inps, 0, sizeof(inps));
    inps[0].type = INPUT_KEYBOARD;
    inps[0].ki.wScan = ch;
    inps[0].ki.dwFlags = KEYEVENTF_UNICODE;
    inps[1].type = INPUT_KEYBOARD;
    inps[1].ki.wScan = ch;
    inps[1].ki.dwFlags = KEYEVENTF_UNICODE | KEYEVENTF_KEYUP;
    SendInput(2, inps, sizeof(INPUT));
}

// Type a single UTF-16 code unit reliably into Windows 11 LogonUI / Windows Hello PIN box.
// Uses hardware virtual-key + scan code for printable ASCII (always accepted by Winlogon/XAML
// PasswordBox even under strict credential providers), compensating for remote Caps Lock state,
// and falls back cleanly to KEYEVENTF_UNICODE for non-ASCII characters.
static void send_unlock_char(uint16_t ch, HKL us_layout) {
    if (ch >= 0x20 && ch <= 0x7E) {
        SHORT vk_res = us_layout ? VkKeyScanExW((WCHAR)ch, us_layout) : VkKeyScanW((WCHAR)ch);
        if (vk_res != -1) {
            BYTE vk = (BYTE)(vk_res & 0xFF);
            BYTE shift_bits = (BYTE)((vk_res >> 8) & 0xFF);
            // Only use VK path when no Ctrl/AltGr combo is needed; otherwise Unicode is cleaner
            if ((shift_bits & 0x06) == 0 && vk != 0) {
                bool need_shift = (shift_bits & 0x01) != 0;
                bool is_alpha = (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z');
                if (is_alpha && ((GetKeyState(VK_CAPITAL) & 1) != 0)) {
                    need_shift = !need_shift;
                }
                UINT scan = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC);
                UINT shift_scan = MapVirtualKeyW(VK_LSHIFT, MAPVK_VK_TO_VSC);
                INPUT inps[4];
                memset(inps, 0, sizeof(inps));
                int n = 0;
                if (need_shift) {
                    inps[n].type = INPUT_KEYBOARD;
                    inps[n].ki.wVk = VK_LSHIFT;
                    inps[n].ki.wScan = (WORD)shift_scan;
                    n++;
                }
                inps[n].type = INPUT_KEYBOARD;
                inps[n].ki.wVk = vk;
                inps[n].ki.wScan = (WORD)scan;
                n++;
                inps[n].type = INPUT_KEYBOARD;
                inps[n].ki.wVk = vk;
                inps[n].ki.wScan = (WORD)scan;
                inps[n].ki.dwFlags = KEYEVENTF_KEYUP;
                n++;
                if (need_shift) {
                    inps[n].type = INPUT_KEYBOARD;
                    inps[n].ki.wVk = VK_LSHIFT;
                    inps[n].ki.wScan = (WORD)shift_scan;
                    inps[n].ki.dwFlags = KEYEVENTF_KEYUP;
                    n++;
                }
                SendInput((UINT)n, inps, sizeof(INPUT));
                return;
            }
        }
    }
    send_unicode_char(ch);
}

int fd_host_win_is_session_locked(void) {
    return is_windows_session_locked() ? 1 : 0;
}

void fd_host_win_wake_display(void) {
    SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
    INPUT inps[2];
    memset(inps, 0, sizeof(inps));
    inps[0].type = INPUT_MOUSE;
    inps[0].mi.dx = 1;
    inps[0].mi.dy = 0;
    inps[0].mi.dwFlags = MOUSEEVENTF_MOVE;
    inps[1].type = INPUT_MOUSE;
    inps[1].mi.dx = -1;
    inps[1].mi.dy = 0;
    inps[1].mi.dwFlags = MOUSEEVENTF_MOVE;
    SendInput(2, inps, sizeof(INPUT));
}

typedef struct {
    const uint16_t *utf16_pass;
    size_t len;
    bool result;
} UnlockWorkerArgs;

static void query_foreground_info(char *out_buf, size_t out_cap) {
    if (!out_buf || out_cap == 0) return;
    out_buf[0] = '\0';
    HWND fg = GetForegroundWindow();
    if (!fg) {
        snprintf(out_buf, out_cap, "none");
        return;
    }
    wchar_t cls[64];
    cls[0] = 0;
    GetClassNameW(fg, cls, 64);
    DWORD pid = 0;
    GetWindowThreadProcessId(fg, &pid);
    char cls_a[64];
    int n = WideCharToMultiByte(CP_UTF8, 0, cls, -1, cls_a, (int)sizeof(cls_a), NULL, NULL);
    if (n <= 0) cls_a[0] = '\0';
    snprintf(out_buf, out_cap, "%s(pid=%lu)", cls_a[0] ? cls_a : "?", (unsigned long)pid);
}

static bool fg_looks_like_credential_ui(void) {
    HWND fg = GetForegroundWindow();
    if (!fg) return false;
    wchar_t cls[64];
    cls[0] = 0;
    int len = GetClassNameW(fg, cls, 64);
    if (len <= 0) return false;
    // Windows 10/11 LogonUI credential host uses "Credential Dialog Xaml Host" or "LogonUI"
    if (wcsstr(cls, L"Credential") != NULL || wcsstr(cls, L"LogonUI") != NULL) {
        return true;
    }
    return false;
}

static void clear_credential_box(void) {
    UINT sc_ctrl = MapVirtualKeyW(VK_LCONTROL, MAPVK_VK_TO_VSC);
    UINT sc_a = MapVirtualKeyW('A', MAPVK_VK_TO_VSC);
    INPUT clr[4];
    memset(clr, 0, sizeof(clr));
    clr[0].type = INPUT_KEYBOARD; clr[0].ki.wVk = VK_LCONTROL; clr[0].ki.wScan = (WORD)sc_ctrl;
    clr[1].type = INPUT_KEYBOARD; clr[1].ki.wVk = 'A';         clr[1].ki.wScan = (WORD)sc_a;
    clr[2].type = INPUT_KEYBOARD; clr[2].ki.wVk = 'A';         clr[2].ki.wScan = (WORD)sc_a;    clr[2].ki.dwFlags = KEYEVENTF_KEYUP;
    clr[3].type = INPUT_KEYBOARD; clr[3].ki.wVk = VK_LCONTROL; clr[3].ki.wScan = (WORD)sc_ctrl; clr[3].ki.dwFlags = KEYEVENTF_KEYUP;
    SendInput(4, clr, sizeof(INPUT));
    Sleep(15);
    UINT sc_bs = MapVirtualKeyW(VK_BACK, MAPVK_VK_TO_VSC);
    INPUT bs[2];
    memset(bs, 0, sizeof(bs));
    bs[0].type = INPUT_KEYBOARD; bs[0].ki.wVk = VK_BACK; bs[0].ki.wScan = (WORD)sc_bs;
    bs[1].type = INPUT_KEYBOARD; bs[1].ki.wVk = VK_BACK; bs[1].ki.wScan = (WORD)sc_bs; bs[1].ki.dwFlags = KEYEVENTF_KEYUP;
    SendInput(2, bs, sizeof(INPUT));
    Sleep(30);
}

static DWORD WINAPI unlock_worker_thread(LPVOID param) {
    UnlockWorkerArgs *args = (UnlockWorkerArgs *)param;
    args->result = false;
    ULONGLONG t0 = GetTickCount64();

    if (!is_windows_session_locked()) {
        unlock_diag_log("already unlocked before worker start");
        args->result = true;
        return 0;
    }

    // 1. Wake monitor & Modern Standby cleanly so LogonUI / LockApp is active before any key input.
    bool logon_up = logonui_running_in_active_session();
    SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
    SendNotifyMessageW(HWND_BROADCAST, WM_SYSCOMMAND, SC_MONITORPOWER, (LPARAM)-1);
    sync_input_desktop();
    reset_input_raw();
    send_mouse_rel_raw(2, 0);
    Sleep(15);
    send_mouse_rel_raw(-2, 0);
    send_key_raw(VK_SHIFT, true);
    Sleep(15);
    send_key_raw(VK_SHIFT, false);
    if (logon_up) {
        Sleep(110);
    } else {
        for (int w = 0; w < 14; w++) {
            Sleep(50);
            if (logonui_running_in_active_session() || !is_session_locked_fast()) break;
        }
        Sleep(120);
    }

    sync_input_desktop();
    if (!is_session_locked_fast() && !is_windows_session_locked()) {
        unlock_diag_log("unlocked during display wake (%llums)", GetTickCount64() - t0);
        args->result = true;
        return 0;
    }

    bool all_digits = true;
    for (size_t i = 0; i < args->len; i++) {
        if (args->utf16_pass[i] < '0' || args->utf16_pass[i] > '9') {
            all_digits = false;
            break;
        }
    }
    HKL us_hkl = LoadKeyboardLayoutW(L"00000409", 0);

    // 2. Two-attempt self-healing unlock loop:
    //    - Attempt 1: dismiss LockApp curtain (only if credential UI isn't already foreground),
    //      wait until Credential Dialog Xaml Host settles, clear box, type at 8ms/char, submit.
    //    - Attempt 2 (automatic recovery if Attempt 1 missed cold-wake focus or hit a stale
    //      "PIN incorrect [OK]" banner): press Return to dismiss any [OK] dialog, raise curtain
    //      if needed, re-focus, clear, and re-type cleanly at 10ms/char.
    for (int attempt = 1; attempt <= 2; attempt++) {
        sync_input_desktop();
        if (!is_session_locked_fast() && !is_windows_session_locked()) {
            args->result = true;
            return 0;
        }

        char fg_before[96];
        query_foreground_info(fg_before, sizeof(fg_before));

        if (attempt == 1) {
            // After waking a sleeping display from Modern Standby / DPMS off, LockApp often
            // takes 400-600ms before taking foreground ("none" -> CoreWindow). Wait briefly
            // for a real lock-screen window to appear so our first Space key is not lost into
            // a null foreground (which previously forced a 3.4s attempt-1 timeout + retry).
            if (strcmp(fg_before, "none") == 0) {
                ULONGLONG fg_wait0 = GetTickCount64();
                for (int w = 0; w < 28; w++) {
                    Sleep(25);
                    if (!is_session_locked_fast()) {
                        unlock_diag_log("unlocked while waiting for foreground (%llums)", GetTickCount64() - t0);
                        args->result = true;
                        return 0;
                    }
                    sync_input_desktop();
                    query_foreground_info(fg_before, sizeof(fg_before));
                    if (strcmp(fg_before, "none") != 0) {
                        unlock_diag_log("foreground %s ready %llums after display wake", fg_before, GetTickCount64() - fg_wait0);
                        break;
                    }
                }
            }

            bool was_cred = fg_looks_like_credential_ui();
            bool started_without_fg = (strcmp(fg_before, "none") == 0);
            bool resent_curtain_key = false;
            // Always send Space once:
            //  - If LockApp curtain is down: raises curtain and opens the PIN box.
            //  - If a stale "提供 PIN / PIN 不正确 [确定]" dialog is focused: clicks [确定] to return to the PIN box.
            //  - If the PIN box is already focused: clear_credential_box() wipes any space cleanly.
            send_key_raw(VK_SPACE, true);
            Sleep(18);
            send_key_raw(VK_SPACE, false);
            if (!was_cred) {
                ULONGLONG wait0 = GetTickCount64();
                char fg_seen[96] = "";
                int max_wait_ticks = 28;
                for (int w = 0; w < max_wait_ticks; w++) {
                    Sleep(25);
                    char fg_now[96];
                    query_foreground_info(fg_now, sizeof(fg_now));
                    if (strcmp(fg_now, fg_seen) != 0) {
                        unlock_diag_log("foreground %s %llums after the curtain key", fg_now, GetTickCount64() - wait0);
                        strcpy(fg_seen, fg_now);
                    }
                    if (!is_session_locked_fast()) {
                        unlock_diag_log("unlocked right after curtain dismissal (%llums)", GetTickCount64() - t0);
                        args->result = true;
                        return 0;
                    }
                    sync_input_desktop();
                    if (fg_looks_like_credential_ui()) {
                        break;
                    }
                    // If LockApp only became foreground AFTER our initial Space key, re-send Space once
                    // so the curtain actually lifts into the credential box on attempt 1.
                    if (started_without_fg && !resent_curtain_key && strcmp(fg_now, "none") != 0) {
                        resent_curtain_key = true;
                        send_key_raw(VK_SPACE, true);
                        Sleep(18);
                        send_key_raw(VK_SPACE, false);
                        if (max_wait_ticks < w + 20) {
                            max_wait_ticks = w + 20;
                        }
                    }
                }
                // Give Windows 11 XAML PasswordBox enough time to complete its slide-in focus handoff
                Sleep(320);
            } else {
                // Enough time for [确定] dialog dismissal (if any) to refocus the PIN PasswordBox
                Sleep(240);
            }
        } else {
            // Recovery attempt: dismiss any "Incorrect PIN [OK]" prompt with Return, wait, then
            // raise LockApp curtain if it dropped back down.
            unlock_diag_log("attempt 1 still locked (fg=%s, %llums); starting recovery attempt 2",
                            fg_before, GetTickCount64() - t0);
            send_key_raw(VK_RETURN, true);
            Sleep(20);
            send_key_raw(VK_RETURN, false);
            Sleep(280);
            sync_input_desktop();
            if (!is_session_locked_fast() && !is_windows_session_locked()) {
                args->result = true;
                return 0;
            }
            if (!fg_looks_like_credential_ui()) {
                send_key_raw(VK_SPACE, true);
                Sleep(18);
                send_key_raw(VK_SPACE, false);
                for (int w = 0; w < 18; w++) {
                    Sleep(25);
                    sync_input_desktop();
                    if (fg_looks_like_credential_ui()) break;
                }
                Sleep(180);
            } else {
                Sleep(140);
            }
        }

        sync_input_desktop();
        if (!is_session_locked_fast() && !is_windows_session_locked()) {
            args->result = true;
            return 0;
        }

        clear_credential_box();

        DWORD char_delay_ms = (attempt == 1) ? 8 : 10;
        for (size_t i = 0; i < args->len; i++) {
            if (!is_session_locked_fast()) {
                unlock_diag_log("session unlocked mid-entry (attempt=%d %llums)", attempt, GetTickCount64() - t0);
                args->result = true;
                return 0;
            }
            send_unlock_char(args->utf16_pass[i], us_hkl);
            Sleep(char_delay_ms);
        }
        ULONGLONG t_typed = GetTickCount64() - t0;

        // Submit: all-digit PIN gets a brief 210ms window for Windows Hello auto-submit before Return.
        if (all_digits) {
            for (int w = 0; w < 7; w++) {
                Sleep(30);
                if (!is_session_locked_fast()) {
                    InterlockedExchange64(&g_unlocked_at, (LONG64)GetTickCount64());
                    unlock_diag_log("unlocked via PIN auto-submit attempt=%d fg=%s typed=%llums total=%llums",
                                    attempt, fg_before, t_typed, GetTickCount64() - t0);
                    args->result = true;
                    return 0;
                }
            }
        } else {
            Sleep(30);
        }

        if (is_session_locked_fast()) {
            sync_input_desktop();
            send_key_raw(VK_RETURN, true);
            Sleep(18);
            send_key_raw(VK_RETURN, false);
        }

        // Poll up to 1.05s on attempt 1 (fail fast into recovery!) and 2.1s on attempt 2.
        int poll_iters = (attempt == 1) ? 42 : 84;
        for (int i = 0; i < poll_iters; i++) {
            Sleep(25);
            if (!is_session_locked_fast()) {
                InterlockedExchange64(&g_unlocked_at, (LONG64)GetTickCount64());
                unlock_diag_log("unlocked after Return attempt=%d fg=%s typed=%llums total=%llums",
                                attempt, fg_before, t_typed, GetTickCount64() - t0);
                args->result = true;
                return 0;
            }
        }
    }

    char fg_end[96];
    query_foreground_info(fg_end, sizeof(fg_end));
    args->result = !is_windows_session_locked();
    unlock_diag_log("unlock finished locked=%d fg_end=%s total=%llums",
                    args->result ? 0 : 1, fg_end, GetTickCount64() - t0);
    return 0;
}

// UU-style passwordless Windows Lock Screen (Winlogon / Windows 11 LockApp) unlock.
// Runs on a dedicated short-lived OS thread (so SetThreadDesktop(Winlogon) ALWAYS succeeds and
// never contaminates Tokio's blocking thread pool), serialized by g_unlock_busy; NEVER logs any
// character or length of the password.
bool fd_host_win_unlock_desktop(const uint16_t *utf16_pass, size_t len) {
    if (!is_windows_session_locked()) {
        return true;
    }
    if (!utf16_pass || len == 0 || len > 256) {
        return false;
    }
    if (InterlockedCompareExchange(&g_unlock_busy, 1, 0) != 0) {
        unlock_diag_log("skipped overlapping unlock request");
        // Wait briefly for in-flight attempt to settle, then report current lock status
        for (int i = 0; i < 40; i++) {
            Sleep(100);
            if (InterlockedCompareExchange(&g_unlock_busy, 0, 0) == 0 || !is_windows_session_locked()) {
                break;
            }
        }
        return !is_windows_session_locked();
    }

    unlock_diag_log("starting dedicated unlock worker thread");
    UnlockWorkerArgs args;
    args.utf16_pass = utf16_pass;
    args.len = len;
    args.result = false;

    HANDLE th = CreateThread(NULL, 0, unlock_worker_thread, &args, 0, NULL);
    if (th) {
        DWORD wr = WaitForSingleObject(th, 12000);
        if (wr != WAIT_OBJECT_0) {
            unlock_diag_log("unlock worker wait timeout wr=%lu", wr);
        }
        CloseHandle(th);
    } else {
        unlock_diag_log("CreateThread failed err=%lu, running inline fallback", GetLastError());
        unlock_worker_thread(&args);
    }

    InterlockedExchange(&g_unlock_busy, 0);
    return args.result;
}

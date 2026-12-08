#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <wtsapi32.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static SERVICE_STATUS_HANDLE g_svc_status_handle = NULL;
static SERVICE_STATUS g_svc_status;
static HANDLE g_stop_event = NULL;
static HANDLE g_session_change_event = NULL;

static void report_svc_status(DWORD state, DWORD win32_exit, DWORD wait_hint) {
    static DWORD check_point = 1;
    g_svc_status.dwCurrentState = state;
    g_svc_status.dwWin32ExitCode = win32_exit;
    g_svc_status.dwWaitHint = wait_hint;
    if (state == SERVICE_START_PENDING) {
        g_svc_status.dwControlsAccepted = 0;
    } else {
        g_svc_status.dwControlsAccepted = SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN | SERVICE_ACCEPT_SESSIONCHANGE;
    }
    if (state == SERVICE_RUNNING || state == SERVICE_STOPPED) {
        g_svc_status.dwCheckPoint = 0;
    } else {
        g_svc_status.dwCheckPoint = check_point++;
    }
    if (g_svc_status_handle) {
        SetServiceStatus(g_svc_status_handle, &g_svc_status);
    }
}

static DWORD WINAPI svc_ctrl_handler(DWORD ctrl, DWORD event_type, LPVOID event_data, LPVOID context) {
    (void)event_data;
    (void)context;
    switch (ctrl) {
        case SERVICE_CONTROL_STOP:
        case SERVICE_CONTROL_SHUTDOWN:
            report_svc_status(SERVICE_STOP_PENDING, NO_ERROR, 5000);
            if (g_stop_event) SetEvent(g_stop_event);
            return NO_ERROR;
        case SERVICE_CONTROL_SESSIONCHANGE:
            if (event_type == WTS_CONSOLE_CONNECT ||
                event_type == WTS_CONSOLE_DISCONNECT ||
                event_type == WTS_REMOTE_CONNECT ||
                event_type == WTS_SESSION_LOGON ||
                event_type == WTS_SESSION_LOGOFF ||
                event_type == WTS_SESSION_UNLOCK) {
                if (g_session_change_event) SetEvent(g_session_change_event);
            }
            return NO_ERROR;
        case SERVICE_CONTROL_INTERROGATE:
            return NO_ERROR;
        default:
            return ERROR_CALL_NOT_IMPLEMENTED;
    }
}

static bool fd_win_assign_kill_on_close_impl(HANDLE process_handle) {
    static PVOID volatile g_job = NULL;
    if (!process_handle) return false;
    HANDLE job = (HANDLE)InterlockedCompareExchangePointer(&g_job, NULL, NULL);
    if (!job) {
        HANDLE created = CreateJobObjectW(NULL, NULL);
        if (!created) return false;
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION jeli;
        memset(&jeli, 0, sizeof(jeli));
        jeli.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if (!SetInformationJobObject(created, JobObjectExtendedLimitInformation, &jeli, sizeof(jeli))) {
            CloseHandle(created);
            return false;
        }
        HANDLE prev = (HANDLE)InterlockedCompareExchangePointer(&g_job, created, NULL);
        if (prev) {
            CloseHandle(created);
            job = prev;
        } else {
            job = created;
        }
    }
    return AssignProcessToJobObject(job, process_handle) != FALSE;
}

static bool spawn_system_in_session(DWORD session_id, PROCESS_INFORMATION *out_pi) {
    memset(out_pi, 0, sizeof(*out_pi));
    HANDLE h_self = NULL;
    HANDLE h_dup = NULL;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &h_self)) {
        return false;
    }
    if (!DuplicateTokenEx(h_self, MAXIMUM_ALLOWED, NULL, SecurityIdentification, TokenPrimary, &h_dup)) {
        CloseHandle(h_self);
        return false;
    }
    CloseHandle(h_self);

    if (!SetTokenInformation(h_dup, TokenSessionId, &session_id, sizeof(session_id))) {
        CloseHandle(h_dup);
        return false;
    }

    WCHAR exe_path[MAX_PATH] = {0};
    DWORD n = GetModuleFileNameW(NULL, exe_path, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) {
        CloseHandle(h_dup);
        return false;
    }

    WCHAR work_dir[MAX_PATH] = {0};
    wcsncpy_s(work_dir, MAX_PATH, exe_path, _TRUNCATE);
    WCHAR *last_slash = wcsrchr(work_dir, L'\\');
    if (last_slash) *last_slash = L'\0';

    WCHAR cmdline[MAX_PATH + 64] = {0};
    _snwprintf_s(cmdline, sizeof(cmdline) / sizeof(cmdline[0]), _TRUNCATE, L"\"%ls\" --session-host", exe_path);

    STARTUPINFOW si;
    memset(&si, 0, sizeof(si));
    si.cb = sizeof(si);
    si.lpDesktop = L"winsta0\\default";

    BOOL ok = CreateProcessAsUserW(
        h_dup,
        exe_path,
        cmdline,
        NULL,
        NULL,
        FALSE,
        CREATE_NO_WINDOW | HIGH_PRIORITY_CLASS | CREATE_SUSPENDED,
        NULL,
        work_dir[0] ? work_dir : NULL,
        &si,
        out_pi
    );
    CloseHandle(h_dup);
    if (!ok) {
        return false;
    }
    // Bind session-host child to Kill-On-Close Job Object before resuming so crashing/stopping
    // FastDeskService never leaves an orphan --session-host or embedded engine behind.
    fd_win_assign_kill_on_close_impl(out_pi->hProcess);
    ResumeThread(out_pi->hThread);
    return true;
}

static void WINAPI svc_main(DWORD argc, LPWSTR *argv) {
    (void)argc;
    (void)argv;
    g_svc_status.dwServiceType = SERVICE_WIN32_OWN_PROCESS;
    g_svc_status.dwServiceSpecificExitCode = 0;

    g_svc_status_handle = RegisterServiceCtrlHandlerExW(L"FastDeskService", svc_ctrl_handler, NULL);
    if (!g_svc_status_handle) return;

    report_svc_status(SERVICE_START_PENDING, NO_ERROR, 5000);
    g_stop_event = CreateEventW(NULL, TRUE, FALSE, NULL);
    g_session_change_event = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (!g_stop_event || !g_session_change_event) {
        DWORD err = GetLastError();
        if (g_session_change_event) { CloseHandle(g_session_change_event); g_session_change_event = NULL; }
        if (g_stop_event) { CloseHandle(g_stop_event); g_stop_event = NULL; }
        report_svc_status(SERVICE_STOPPED, err, 0);
        return;
    }

    report_svc_status(SERVICE_RUNNING, NO_ERROR, 0);

    DWORD cur_session = 0xFFFFFFFFu;
    PROCESS_INFORMATION child;
    memset(&child, 0, sizeof(child));
    ULONGLONG last_spawn_ms = 0;
    DWORD crash_backoff_ms = 1500;

    while (WaitForSingleObject(g_stop_event, 0) != WAIT_OBJECT_0) {
        DWORD active_sid = WTSGetActiveConsoleSessionId();
        if (active_sid == 0xFFFFFFFFu) {
            WaitForSingleObject(g_stop_event, 1000);
            continue;
        }

        if (child.hProcess && cur_session != active_sid) {
            TerminateProcess(child.hProcess, 0);
            WaitForSingleObject(child.hProcess, 3000);
            CloseHandle(child.hProcess);
            CloseHandle(child.hThread);
            memset(&child, 0, sizeof(child));
            crash_backoff_ms = 1500;
        }

        if (!child.hProcess) {
            if (spawn_system_in_session(active_sid, &child)) {
                cur_session = active_sid;
                last_spawn_ms = GetTickCount64();
            } else {
                WaitForSingleObject(g_stop_event, crash_backoff_ms);
                crash_backoff_ms = (crash_backoff_ms < 15000) ? (crash_backoff_ms * 2) : 30000;
                continue;
            }
        }

        HANDLE waits[3] = { g_stop_event, child.hProcess, g_session_change_event };
        DWORD wr = WaitForMultipleObjects(3, waits, FALSE, 5000);
        if (wr == WAIT_OBJECT_0) {
            break;
        } else if (wr == WAIT_OBJECT_0 + 1) {
            CloseHandle(child.hProcess);
            CloseHandle(child.hThread);
            memset(&child, 0, sizeof(child));
            ULONGLONG uptime = GetTickCount64() - last_spawn_ms;
            if (uptime >= 30000) {
                crash_backoff_ms = 1500;
            }
            WaitForSingleObject(g_stop_event, crash_backoff_ms);
            if (uptime < 30000) {
                crash_backoff_ms = (crash_backoff_ms < 15000) ? (crash_backoff_ms * 2) : 30000;
            }
        }
    }

    if (child.hProcess) {
        TerminateProcess(child.hProcess, 0);
        WaitForSingleObject(child.hProcess, 3000);
        CloseHandle(child.hProcess);
        CloseHandle(child.hThread);
    }
    if (g_session_change_event) { CloseHandle(g_session_change_event); g_session_change_event = NULL; }
    if (g_stop_event) { CloseHandle(g_stop_event); g_stop_event = NULL; }
    report_svc_status(SERVICE_STOPPED, NO_ERROR, 0);
}

bool fd_win_run_service(void) {
    SERVICE_TABLE_ENTRYW table[2];
    table[0].lpServiceName = L"FastDeskService";
    table[0].lpServiceProc = svc_main;
    table[1].lpServiceName = NULL;
    table[1].lpServiceProc = NULL;
    return StartServiceCtrlDispatcherW(table) != FALSE;
}

bool fd_win_active_console_username(char *out_buf, size_t out_cap) {
    if (!out_buf || out_cap == 0) return false;
    out_buf[0] = '\0';
    DWORD sid = WTSGetActiveConsoleSessionId();
    if (sid == 0xFFFFFFFFu) return false;
    LPWSTR wname = NULL;
    DWORD bytes = 0;
    if (!WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, sid, WTSUserName, &wname, &bytes) || !wname) {
        return false;
    }
    int n = WideCharToMultiByte(CP_UTF8, 0, wname, -1, out_buf, (int)out_cap, NULL, NULL);
    WTSFreeMemory(wname);
    return n > 1 && out_buf[0] != '\0';
}

bool fd_win_assign_kill_on_close(void *process_handle) {
    return fd_win_assign_kill_on_close_impl((HANDLE)process_handle);
}

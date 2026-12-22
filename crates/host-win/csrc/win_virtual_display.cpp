#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <winioctl.h>
#include <setupapi.h>
#include <dxgi1_6.h>
#include <d3d11.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cwchar>
#include <mutex>
#include <string>
#include <thread>
#include <utility>
#include <vector>

static const char *kVddLogPath = "C:\\ProgramData\\FastDesk\\vdd_diag.log";

static void vdd_log(const char *fmt, ...) {
    char msg[1024];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(msg, sizeof(msg), fmt, ap);
    va_end(ap);
    fprintf(stderr, "[FastDesk VDD] %s\n", msg);
    CreateDirectoryA("C:\\ProgramData\\FastDesk", nullptr);
    FILE *f = fopen(kVddLogPath, "a");
    if (f) {
        SYSTEMTIME st = {};
        GetLocalTime(&st);
        fprintf(f, "[%02u:%02u:%02u.%03u] %s\n",
                st.wHour, st.wMinute, st.wSecond, st.wMilliseconds, msg);
        fclose(f);
    }
}

// ================= SudoVDA (SudoMaker Virtual Display Adapter) Binary IOCTL Protocol =================
// Matches installed `sudovda.inf` driver (VDAProtocolVersion 0.2.x).

#define FD_IOCTL_ADD_VIRTUAL_DISPLAY        CTL_CODE(FILE_DEVICE_UNKNOWN, 0x800, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define FD_IOCTL_REMOVE_VIRTUAL_DISPLAY     CTL_CODE(FILE_DEVICE_UNKNOWN, 0x801, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define FD_IOCTL_SET_RENDER_ADAPTER         CTL_CODE(FILE_DEVICE_UNKNOWN, 0x802, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define FD_IOCTL_GET_WATCHDOG               CTL_CODE(FILE_DEVICE_UNKNOWN, 0x803, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define FD_IOCTL_DRIVER_PING                CTL_CODE(FILE_DEVICE_UNKNOWN, 0x888, METHOD_BUFFERED, FILE_ANY_ACCESS)
#define FD_IOCTL_GET_PROTOCOL_VERSION       CTL_CODE(FILE_DEVICE_UNKNOWN, 0x8FF, METHOD_BUFFERED, FILE_ANY_ACCESS)

// {e5bcc234-1e0c-418a-a0d4-ef8b7501414d}
static const GUID kSudoVdaInterfaceGuid = {
    0xe5bcc234, 0x1e0c, 0x418a, { 0xa0, 0xd4, 0xef, 0x8b, 0x75, 0x01, 0x41, 0x4d }
};

// Dedicated persistent GUID for FastDesk Core's virtual monitor (enables clean orphan removal across restarts)
// {8f4a3c11-7e2b-4d9a-b5c1-2026f5d30001}
static const GUID kFastDeskVddMonitorGuid = {
    0x8f4a3c11, 0x7e2b, 0x4d9a, { 0xb5, 0xc1, 0x20, 0x26, 0xf5, 0xd3, 0x00, 0x01 }
};

struct FdSuvdaProtocolVersion {
    uint8_t Major;
    uint8_t Minor;
    uint8_t Incremental;
    bool TestBuild;
};

struct FdVddAddParams {
    UINT Width;
    UINT Height;
    UINT RefreshRate;
    GUID MonitorGuid;
    CHAR DeviceName[14];
    CHAR SerialNumber[14];
};

struct FdVddRemoveParams {
    GUID MonitorGuid;
};

struct FdVddAddOut {
    LUID AdapterLuid;
    UINT TargetId;
};

struct FdVddSetRenderAdapterParams {
    LUID AdapterLuid;
};

struct FdVddGetProtocolVersionOut {
    FdSuvdaProtocolVersion Version;
};

// Windows DisplayConfig DPI scale structs (undocumented standard -3 / -4 info types)
struct FdDisplayConfigSourceDpiScaleGet {
    DISPLAYCONFIG_DEVICE_INFO_HEADER header;
    int32_t minScaleRel;
    int32_t curScaleRel;
    int32_t maxScaleRel;
};

struct FdDisplayConfigSourceDpiScaleSet {
    DISPLAYCONFIG_DEVICE_INFO_HEADER header;
    int32_t scaleRel;
};

static const int kDpiTable[12] = { 100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500 };

static const char *kBackupFilePath = "C:\\ProgramData\\FastDesk\\display_backup.bin";
static const char *kBackupTmpPath  = "C:\\ProgramData\\FastDesk\\display_backup.tmp";
static constexpr uint32_t kBackupMagic = 0x46444442u; // "FDDB"
static constexpr uint32_t kBackupVersion = 1u;

struct TopologyBackupHeader {
    uint32_t magic;
    uint32_t version;
    uint32_t path_count;
    uint32_t mode_count;
};

static bool ioctl_sync(HANDLE h, DWORD code, void *in_buf, DWORD in_sz, void *out_buf, DWORD out_sz) {
    if (!h || h == INVALID_HANDLE_VALUE) return false;
    OVERLAPPED ov = {};
    ov.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    if (!ov.hEvent) return false;
    DWORD returned = 0;
    BOOL ok = DeviceIoControl(h, code, in_buf, in_sz, out_buf, out_sz, &returned, &ov);
    if (!ok && GetLastError() == ERROR_IO_PENDING) {
        ok = GetOverlappedResult(h, &ov, &returned, TRUE);
    }
    CloseHandle(ov.hEvent);
    return ok != FALSE;
}

static HANDLE open_sudovda_device() {
    HDEVINFO info = SetupDiGetClassDevsW(
        &kSudoVdaInterfaceGuid,
        nullptr,
        nullptr,
        DIGCF_PRESENT | DIGCF_DEVICEINTERFACE
    );
    if (info == INVALID_HANDLE_VALUE) {
        return INVALID_HANDLE_VALUE;
    }

    HANDLE handle = INVALID_HANDLE_VALUE;
    SP_DEVICE_INTERFACE_DATA if_data = {};
    if_data.cbSize = sizeof(if_data);

    for (DWORD i = 0; SetupDiEnumDeviceInterfaces(info, nullptr, &kSudoVdaInterfaceGuid, i, &if_data); ++i) {
        DWORD req_sz = 0;
        SetupDiGetDeviceInterfaceDetailW(info, &if_data, nullptr, 0, &req_sz, nullptr);
        if (req_sz == 0) continue;
        std::vector<uint8_t> buf(req_sz, 0);
        auto *detail = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W *>(buf.data());
        detail->cbSize = sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W);
        if (SetupDiGetDeviceInterfaceDetailW(info, &if_data, detail, req_sz, &req_sz, nullptr)) {
            handle = CreateFileW(
                detail->DevicePath,
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                nullptr,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_NO_BUFFERING | FILE_FLAG_OVERLAPPED | FILE_FLAG_WRITE_THROUGH,
                nullptr
            );
            if (handle != nullptr && handle != INVALID_HANDLE_VALUE) {
                break;
            }
            handle = INVALID_HANDLE_VALUE;
        }
    }
    SetupDiDestroyDeviceInfoList(info);
    return handle;
}

static bool check_sudovda_protocol(HANDLE h) {
    FdVddGetProtocolVersionOut out = {};
    if (!ioctl_sync(h, FD_IOCTL_GET_PROTOCOL_VERSION, nullptr, 0, &out, sizeof(out))) {
        return false;
    }
    // Compatible with SudoVDA 0.2.x (and any newer minor >= 2 on major 0)
    return (out.Version.Major == 0 && out.Version.Minor >= 2);
}

static bool select_best_render_adapter_luid(LUID *out_luid) {
    if (!out_luid) return false;
    IDXGIFactory1 *factory = nullptr;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory))) || !factory) {
        return false;
    }
    bool found = false;
    int best_score = -1;
    SIZE_T best_vram = 0;
    LUID best_luid = {};

    for (UINT i = 0; i < 32; ++i) {
        IDXGIAdapter1 *ad = nullptr;
        if (FAILED(factory->EnumAdapters1(i, &ad)) || !ad) break;
        DXGI_ADAPTER_DESC1 desc = {};
        if (SUCCEEDED(ad->GetDesc1(&desc))) {
            if ((desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) == 0) {
                // Strongly prefer discrete NVIDIA RTX (for zero-copy same_gpu NVENC!), then AMD, then Intel
                int score = 1;
                if (desc.VendorId == 0x10DE) score = 100;
                else if (desc.VendorId == 0x1002) score = 60;
                else if (desc.VendorId == 0x8086) score = 30;
                if (!found || score > best_score || (score == best_score && desc.DedicatedVideoMemory > best_vram)) {
                    best_score = score;
                    best_vram = desc.DedicatedVideoMemory;
                    best_luid = desc.AdapterLuid;
                    found = true;
                }
            }
        }
        ad->Release();
    }
    factory->Release();
    if (found) {
        *out_luid = best_luid;
    }
    return found;
}

static bool luid_eq(const LUID &a, const LUID &b) {
    return a.LowPart == b.LowPart && a.HighPart == b.HighPart;
}

static int recommended_dpi_for_resolution(int width, int height) {
    int max_dim = (width > height) ? width : height;
    if (max_dim >= 3400) return 200;
    if (max_dim >= 2400) return 150;
    if (max_dim >= 1900) return 125;
    return 100;
}

static int apply_dpi_for_source(LUID adapter_id, UINT32 source_id, int desired_dpi) {
    FdDisplayConfigSourceDpiScaleGet get_req = {};
    get_req.header.type = (DISPLAYCONFIG_DEVICE_INFO_TYPE)(-3);
    get_req.header.size = sizeof(get_req);
    get_req.header.adapterId = adapter_id;
    get_req.header.id = source_id;
    if (DisplayConfigGetDeviceInfo(&get_req.header) != ERROR_SUCCESS) {
        return desired_dpi > 0 ? desired_dpi : 100;
    }
    int rec_idx = -get_req.minScaleRel;
    if (rec_idx < 0) rec_idx = 0;
    if (rec_idx > 11) rec_idx = 11;

    if (desired_dpi > 0) {
        int target_idx = rec_idx;
        int best_diff = 10000;
        for (int i = 0; i < 12; ++i) {
            int d = kDpiTable[i] - desired_dpi;
            if (d < 0) d = -d;
            if (d < best_diff) {
                best_diff = d;
                target_idx = i;
            }
        }
        int32_t new_rel = (int32_t)(target_idx - rec_idx);
        if (new_rel < get_req.minScaleRel) new_rel = get_req.minScaleRel;
        if (new_rel > get_req.maxScaleRel) new_rel = get_req.maxScaleRel;

        FdDisplayConfigSourceDpiScaleSet set_req = {};
        set_req.header.type = (DISPLAYCONFIG_DEVICE_INFO_TYPE)(-4);
        set_req.header.size = sizeof(set_req);
        set_req.header.adapterId = adapter_id;
        set_req.header.id = source_id;
        set_req.scaleRel = new_rel;
        if (DisplayConfigSetDeviceInfo(&set_req.header) == ERROR_SUCCESS) {
            int eff_idx = rec_idx + new_rel;
            if (eff_idx < 0) eff_idx = 0;
            if (eff_idx > 11) eff_idx = 11;
            return kDpiTable[eff_idx];
        }
    }

    int cur_idx = rec_idx + get_req.curScaleRel;
    if (cur_idx < 0) cur_idx = 0;
    if (cur_idx > 11) cur_idx = 11;
    return kDpiTable[cur_idx];
}

static bool backup_file_exists() {
    DWORD attr = GetFileAttributesA(kBackupFilePath);
    return (attr != INVALID_FILE_ATTRIBUTES) && ((attr & FILE_ATTRIBUTE_DIRECTORY) == 0);
}

static bool load_topology_backup(
    std::vector<DISPLAYCONFIG_PATH_INFO> &out_paths,
    std::vector<DISPLAYCONFIG_MODE_INFO> &out_modes
) {
    FILE *f = fopen(kBackupFilePath, "rb");
    if (!f) return false;
    TopologyBackupHeader hdr = {};
    if (fread(&hdr, sizeof(hdr), 1, f) != 1 ||
        hdr.magic != kBackupMagic ||
        hdr.version != kBackupVersion ||
        hdr.path_count == 0 || hdr.path_count > 64 ||
        hdr.mode_count > 256) {
        fclose(f);
        return false;
    }
    out_paths.resize(hdr.path_count);
    out_modes.resize(hdr.mode_count);
    bool ok = (fread(out_paths.data(), sizeof(DISPLAYCONFIG_PATH_INFO), hdr.path_count, f) == hdr.path_count);
    if (ok && hdr.mode_count > 0) {
        ok = (fread(out_modes.data(), sizeof(DISPLAYCONFIG_MODE_INFO), hdr.mode_count, f) == hdr.mode_count);
    }
    fclose(f);
    return ok;
}

static bool wstr_icontains(const wchar_t *haystack, const wchar_t *needle) {
    if (!haystack || !needle || !needle[0]) return false;
    size_t hlen = wcslen(haystack);
    size_t nlen = wcslen(needle);
    if (hlen < nlen) return false;
    auto low = [](wchar_t c) -> wchar_t {
        return (c >= L'A' && c <= L'Z') ? (wchar_t)(c - L'A' + L'a') : c;
    };
    for (size_t i = 0; i + nlen <= hlen; ++i) {
        bool ok = true;
        for (size_t j = 0; j < nlen; ++j) {
            if (low(haystack[i + j]) != low(needle[j])) {
                ok = false;
                break;
            }
        }
        if (ok) return true;
    }
    return false;
}

static bool query_target_names(
    const LUID &adapter_id,
    UINT32 target_id,
    std::wstring &out_friendly,
    std::wstring &out_dev_path,
    std::wstring &out_adapter_path
) {
    out_friendly.clear();
    out_dev_path.clear();
    out_adapter_path.clear();

    DISPLAYCONFIG_TARGET_DEVICE_NAME tname = {};
    tname.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
    tname.header.size = sizeof(tname);
    tname.header.adapterId = adapter_id;
    tname.header.id = target_id;
    bool got_t = (DisplayConfigGetDeviceInfo(&tname.header) == ERROR_SUCCESS);
    if (got_t) {
        if (tname.monitorFriendlyDeviceName[0] != 0) {
            out_friendly = tname.monitorFriendlyDeviceName;
        }
        if (tname.monitorDevicePath[0] != 0) {
            out_dev_path = tname.monitorDevicePath;
        }
    }

    DISPLAYCONFIG_ADAPTER_NAME aname = {};
    aname.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME;
    aname.header.size = sizeof(aname);
    aname.header.adapterId = adapter_id;
    if (DisplayConfigGetDeviceInfo(&aname.header) == ERROR_SUCCESS && aname.adapterDevicePath[0] != 0) {
        out_adapter_path = aname.adapterDevicePath;
    }
    return got_t || !out_adapter_path.empty();
}

static bool is_fastdesk_virtual_names(const std::wstring &friendly, const std::wstring &dev_path, const std::wstring &adapter_path) {
    return wstr_icontains(friendly.c_str(), L"FastDesk")
        || wstr_icontains(friendly.c_str(), L"Sudo")
        || wstr_icontains(dev_path.c_str(), L"sudovda")
        || wstr_icontains(adapter_path.c_str(), L"sudovda");
}

static bool is_any_virtual_names(const std::wstring &friendly, const std::wstring &dev_path, const std::wstring &adapter_path) {
    return is_fastdesk_virtual_names(friendly, dev_path, adapter_path)
        || wstr_icontains(friendly.c_str(), L"GameViewer")
        || wstr_icontains(friendly.c_str(), L"Virtual")
        || wstr_icontains(friendly.c_str(), L"Parsec")
        || wstr_icontains(dev_path.c_str(), L"gameviewer")
        || wstr_icontains(dev_path.c_str(), L"mttvdd")
        || wstr_icontains(dev_path.c_str(), L"virtualdisplay")
        || wstr_icontains(dev_path.c_str(), L"root#display#")
        || wstr_icontains(adapter_path.c_str(), L"gameviewer")
        || wstr_icontains(adapter_path.c_str(), L"mttvdd")
        || wstr_icontains(adapter_path.c_str(), L"virtualdisplay")
        || wstr_icontains(adapter_path.c_str(), L"root#display#")
        || wstr_icontains(adapter_path.c_str(), L"root\\display\\");
}

static bool is_virtual_display_path(const DISPLAYCONFIG_PATH_INFO &p, bool fastdesk_only = false) {
    std::wstring friendly, dev_path, adapter_path;
    query_target_names(p.targetInfo.adapterId, p.targetInfo.id, friendly, dev_path, adapter_path);
    return fastdesk_only
        ? is_fastdesk_virtual_names(friendly, dev_path, adapter_path)
        : is_any_virtual_names(friendly, dev_path, adapter_path);
}

static DISPLAYCONFIG_PATH_INFO make_clean_active_path(const DISPLAYCONFIG_PATH_INFO &src) {
    DISPLAYCONFIG_PATH_INFO p = {};
    p.sourceInfo.adapterId = src.sourceInfo.adapterId;
    p.sourceInfo.id = src.sourceInfo.id;
    p.sourceInfo.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
    p.targetInfo.adapterId = src.targetInfo.adapterId;
    p.targetInfo.id = src.targetInfo.id;
    p.targetInfo.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
    p.targetInfo.outputTechnology = src.targetInfo.outputTechnology;
    p.targetInfo.rotation = DISPLAYCONFIG_ROTATION_IDENTITY;
    p.targetInfo.scaling = DISPLAYCONFIG_SCALING_PREFERRED;
    p.targetInfo.refreshRate.Numerator = 0;
    p.targetInfo.refreshRate.Denominator = 0;
    p.targetInfo.scanLineOrdering = DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED;
    p.targetInfo.targetAvailable = TRUE;
    p.flags = DISPLAYCONFIG_PATH_ACTIVE;
    return p;
}

static void collect_available_physical_paths(std::vector<DISPLAYCONFIG_PATH_INFO> &out) {
    out.clear();
    UINT32 pc = 0, mc = 0;
    if (GetDisplayConfigBufferSizes(QDC_ALL_PATHS, &pc, &mc) != ERROR_SUCCESS || pc == 0) {
        return;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> all_p(pc);
    std::vector<DISPLAYCONFIG_MODE_INFO> all_m(mc);
    if (QueryDisplayConfig(QDC_ALL_PATHS, &pc, all_p.data(), &mc, all_m.data(), nullptr) != ERROR_SUCCESS) {
        return;
    }
    for (UINT32 i = 0; i < pc; ++i) {
        const auto &p = all_p[i];
        if (!p.targetInfo.targetAvailable) continue;
        if (is_virtual_display_path(p, false)) continue;
        bool dup_tgt = false, dup_src = false;
        for (const auto &ex : out) {
            if (luid_eq(ex.targetInfo.adapterId, p.targetInfo.adapterId) && ex.targetInfo.id == p.targetInfo.id) {
                dup_tgt = true;
                break;
            }
            if (luid_eq(ex.sourceInfo.adapterId, p.sourceInfo.adapterId) && ex.sourceInfo.id == p.sourceInfo.id) {
                dup_src = true;
                break;
            }
        }
        if (!dup_tgt && !dup_src) {
            out.push_back(make_clean_active_path(p));
        }
    }
}

static bool evict_third_party_virtual_displays_if_needed() {
    UINT32 pc = 0, mc = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &pc, &mc) != ERROR_SUCCESS || pc == 0) {
        return false;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> active(pc);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(mc);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &pc, active.data(), &mc, modes.data(), nullptr) != ERROR_SUCCESS || pc == 0) {
        return false;
    }
    bool has_third_party = false;
    for (UINT32 i = 0; i < pc; ++i) {
        if (is_virtual_display_path(active[i], false) && !is_virtual_display_path(active[i], true)) {
            has_third_party = true;
            break;
        }
    }
    if (!has_third_party) {
        return false;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> phys_avail;
    collect_available_physical_paths(phys_avail);
    if (phys_avail.empty()) {
        return false;
    }
    LONG rc = SetDisplayConfig(
        (UINT32)phys_avail.size(),
        phys_avail.data(),
        0,
        nullptr,
        SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES
    );
    vdd_log("Evicted third-party virtual display(s), switched to %zu physical path(s) rc=%ld",
            phys_avail.size(), rc);
    if (rc == ERROR_SUCCESS) {
        Sleep(300);
        return true;
    }
    return false;
}

static void wake_render_adapter_d3d11(const LUID &target_luid) {
    IDXGIFactory1 *factory = nullptr;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory))) || !factory) {
        return;
    }
    for (UINT i = 0; i < 32; ++i) {
        IDXGIAdapter1 *ad = nullptr;
        if (FAILED(factory->EnumAdapters1(i, &ad)) || !ad) break;
        DXGI_ADAPTER_DESC1 desc = {};
        if (SUCCEEDED(ad->GetDesc1(&desc)) && luid_eq(desc.AdapterLuid, target_luid)) {
            ID3D11Device *dev = nullptr;
            ID3D11DeviceContext *ctx = nullptr;
            D3D_FEATURE_LEVEL fl = D3D_FEATURE_LEVEL_11_0;
            HRESULT hr = D3D11CreateDevice(
                ad,
                D3D_DRIVER_TYPE_UNKNOWN,
                nullptr,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                nullptr,
                0,
                D3D11_SDK_VERSION,
                &dev,
                &fl,
                &ctx
            );
            if (SUCCEEDED(hr)) {
                if (ctx) ctx->Release();
                if (dev) dev->Release();
            }
            ad->Release();
            break;
        }
        ad->Release();
    }
    factory->Release();
}

static UINT32 count_active_display_paths() {
    UINT32 pc = 0, mc = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &pc, &mc) != ERROR_SUCCESS || pc == 0) {
        return 0;
    }
    return pc;
}

static bool save_topology_backup_if_needed(bool has_active_vdd) {
    if (has_active_vdd || backup_file_exists()) {
        return true;
    }
    UINT32 pc = 0, mc = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &pc, &mc) != ERROR_SUCCESS || pc == 0) {
        return false;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> paths(pc);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(mc);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &pc, paths.data(), &mc, modes.data(), nullptr) != ERROR_SUCCESS || pc == 0) {
        return false;
    }
    paths.resize(pc);
    modes.resize(mc);

    // Filter out FastDesk/SudoVDA and third-party virtual displays (e.g. UU GameViewer) so
    // restoring physical topology NEVER resurrects 3-screen layouts with ghost virtual monitors!
    std::vector<DISPLAYCONFIG_PATH_INFO> physical_only;
    for (const auto &p : paths) {
        if (!is_virtual_display_path(p, false)) {
            physical_only.push_back(p);
        }
    }
    bool filtered = false;
    if (!physical_only.empty() && physical_only.size() < paths.size()) {
        vdd_log("Backup filtered out %zu virtual path(s) (keeping %zu physical path(s))",
                paths.size() - physical_only.size(), physical_only.size());
        paths.clear();
        for (const auto &p : physical_only) {
            paths.push_back(make_clean_active_path(p));
        }
        modes.clear();
        filtered = true;
    } else if (physical_only.empty()) {
        // Recover real physical displays when an orphaned third-party virtual display
        // (e.g. GameViewer ROOT#DISPLAY#0000) is the only currently active monitor.
        std::vector<DISPLAYCONFIG_PATH_INFO> phys_avail;
        collect_available_physical_paths(phys_avail);
        if (!phys_avail.empty()) {
            vdd_log("Backup replaced orphaned virtual-only topology with %zu real physical path(s)",
                    phys_avail.size());
            paths = std::move(phys_avail);
            modes.clear();
            filtered = true;
        } else {
            // Truly headless host: strip FastDesk VDD only
            std::vector<DISPLAYCONFIG_PATH_INFO> non_fd;
            for (const auto &p : paths) {
                if (!is_virtual_display_path(p, true)) {
                    non_fd.push_back(make_clean_active_path(p));
                }
            }
            if (non_fd.empty()) {
                return false;
            }
            if (non_fd.size() < paths.size()) {
                paths = std::move(non_fd);
                modes.clear();
                filtered = true;
            }
        }
    }

    UINT32 save_pc = (UINT32)paths.size();
    UINT32 save_mc = filtered ? 0u : (UINT32)modes.size();

    CreateDirectoryA("C:\\ProgramData\\FastDesk", nullptr);
    FILE *f = fopen(kBackupTmpPath, "wb");
    if (!f) return false;
    TopologyBackupHeader hdr = { kBackupMagic, kBackupVersion, save_pc, save_mc };
    bool ok = (fwrite(&hdr, sizeof(hdr), 1, f) == 1)
        && (fwrite(paths.data(), sizeof(DISPLAYCONFIG_PATH_INFO), save_pc, f) == save_pc)
        && (save_mc == 0 || fwrite(modes.data(), sizeof(DISPLAYCONFIG_MODE_INFO), save_mc, f) == save_mc);
    fflush(f);
    fclose(f);
    if (!ok) {
        DeleteFileA(kBackupTmpPath);
        return false;
    }
    MoveFileExA(kBackupTmpPath, kBackupFilePath, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH);
    vdd_log("Saved physical display topology backup (%u paths, %u modes, filtered=%d)",
            save_pc, save_mc, (int)filtered);
    return true;
}

static bool query_gdi_name_and_source(
    const LUID &adapter_luid,
    UINT32 target_id,
    bool active_only,
    std::wstring &out_gdi_name,
    LUID &out_src_adapter,
    UINT32 &out_src_id,
    DISPLAYCONFIG_PATH_INFO *out_path = nullptr
) {
    UINT32 flags = active_only ? QDC_ONLY_ACTIVE_PATHS : QDC_ALL_PATHS;
    UINT32 pc = 0, mc = 0;
    if (GetDisplayConfigBufferSizes(flags, &pc, &mc) != ERROR_SUCCESS || pc == 0) {
        return false;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> paths(pc);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(mc);
    if (QueryDisplayConfig(flags, &pc, paths.data(), &mc, modes.data(), nullptr) != ERROR_SUCCESS) {
        return false;
    }
    // Pass 1: exact (AdapterLuid, TargetId) match; Pass 2: FastDesk/SudoVDA TargetId fallback only
    for (int pass = 0; pass < 2; ++pass) {
        for (UINT32 i = 0; i < pc; ++i) {
            const auto &p = paths[i];
            if (p.targetInfo.id != target_id) continue;
            if (pass == 0 && !luid_eq(p.targetInfo.adapterId, adapter_luid)) continue;
            if (pass == 1) {
                std::wstring friendly, dev_path, adapter_path;
                query_target_names(p.targetInfo.adapterId, p.targetInfo.id, friendly, dev_path, adapter_path);
                if (!is_fastdesk_virtual_names(friendly, dev_path, adapter_path)) {
                    continue;
                }
            }
            if (!active_only && !p.targetInfo.targetAvailable) continue;
            DISPLAYCONFIG_SOURCE_DEVICE_NAME sname = {};
            sname.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            sname.header.size = sizeof(sname);
            sname.header.adapterId = p.sourceInfo.adapterId;
            sname.header.id = p.sourceInfo.id;
            if (DisplayConfigGetDeviceInfo(&sname.header) == ERROR_SUCCESS && sname.viewGdiDeviceName[0] != 0) {
                out_gdi_name = sname.viewGdiDeviceName;
                out_src_adapter = p.sourceInfo.adapterId;
                out_src_id = p.sourceInfo.id;
                if (out_path) *out_path = p;
                return true;
            }
        }
    }
    return false;
}

static bool query_monitor_rect(const wchar_t *gdi_name, int *out_l, int *out_t, int *out_w, int *out_h, int *out_fps) {
    DEVMODEW dm = {};
    dm.dmSize = sizeof(dm);
    if (!EnumDisplaySettingsW(gdi_name && gdi_name[0] ? gdi_name : nullptr, ENUM_CURRENT_SETTINGS, &dm)) {
        return false;
    }
    if (out_l) *out_l = dm.dmPosition.x;
    if (out_t) *out_t = dm.dmPosition.y;
    if (out_w) *out_w = (int)dm.dmPelsWidth;
    if (out_h) *out_h = (int)dm.dmPelsHeight;
    if (out_fps) *out_fps = (int)dm.dmDisplayFrequency;
    return (dm.dmPelsWidth >= 640 && dm.dmPelsHeight >= 480);
}

static bool enforce_gdi_mode(const wchar_t *gdi_name, int w, int h, int fps, bool set_pos, int pos_x, int pos_y) {
    if (!gdi_name || !gdi_name[0]) return false;
    DEVMODEW cur = {};
    cur.dmSize = sizeof(cur);
    if (EnumDisplaySettingsW(gdi_name, ENUM_CURRENT_SETTINGS, &cur)) {
        bool size_ok = ((int)cur.dmPelsWidth == w && (int)cur.dmPelsHeight == h);
        bool fps_ok = (fps <= 0 || std::abs((int)cur.dmDisplayFrequency - fps) <= 1);
        bool pos_ok = (!set_pos || (cur.dmPosition.x == pos_x && cur.dmPosition.y == pos_y));
        if (size_ok && fps_ok && pos_ok) {
            return true;
        }
    }

    auto try_apply = [&](DWORD try_fps) -> LONG {
        DEVMODEW dm = {};
        dm.dmSize = sizeof(dm);
        dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL;
        dm.dmPelsWidth = (DWORD)w;
        dm.dmPelsHeight = (DWORD)h;
        dm.dmBitsPerPel = 32;
        if (try_fps > 0) {
            dm.dmFields |= DM_DISPLAYFREQUENCY;
            dm.dmDisplayFrequency = try_fps;
        }
        if (set_pos) {
            dm.dmFields |= DM_POSITION;
            dm.dmPosition.x = pos_x;
            dm.dmPosition.y = pos_y;
        }
        LONG r = ChangeDisplaySettingsExW(gdi_name, &dm, nullptr, CDS_UPDATEREGISTRY | CDS_GLOBAL | CDS_RESET, nullptr);
        if (r != DISP_CHANGE_SUCCESSFUL) {
            r = ChangeDisplaySettingsExW(gdi_name, &dm, nullptr, CDS_UPDATEREGISTRY | CDS_GLOBAL, nullptr);
        }
        return r;
    };

    LONG rc = try_apply(fps > 0 ? (DWORD)fps : 0u);
    if (rc != DISP_CHANGE_SUCCESSFUL && fps > 0) {
        // Find the closest high refresh rate exposed by the driver for this exact WxH (e.g. 119Hz vs 120Hz)
        // instead of blindly dropping DM_DISPLAYFREQUENCY and falling back to 60Hz!
        DWORD best_hz = 0;
        int best_diff = 10000;
        DEVMODEW cand = {};
        cand.dmSize = sizeof(cand);
        for (DWORD idx = 0; EnumDisplaySettingsW(gdi_name, idx, &cand); ++idx) {
            if ((int)cand.dmPelsWidth == w && (int)cand.dmPelsHeight == h && cand.dmBitsPerPel >= 32) {
                int diff = std::abs((int)cand.dmDisplayFrequency - fps);
                if (diff < best_diff || (diff == best_diff && cand.dmDisplayFrequency > best_hz)) {
                    best_diff = diff;
                    best_hz = cand.dmDisplayFrequency;
                }
            }
            cand.dmSize = sizeof(cand);
        }
        if (best_hz > 0 && (int)best_hz != fps) {
            rc = try_apply(best_hz);
        }
        if (rc != DISP_CHANGE_SUCCESSFUL) {
            rc = try_apply(0u);
        }
    }
    return (rc == DISP_CHANGE_SUCCESSFUL);
}

static void sync_vdd_thread_desktop();

struct VddManager {
    std::mutex mtx;
    HANDLE h_dev = INVALID_HANDLE_VALUE;
    std::atomic<bool> ping_running{false};
    std::thread ping_thread;

    // Non-zero while no session uses the virtual display but it is kept for a quick reconnect:
    // GetTickCount64() value at which the ping thread restores the physical displays. Guarded by mtx.
    ULONGLONG linger_deadline = 0;

    bool vdd_active = false;
    int active_mode = 0; // 0 = Physical, 1 = SuperScreen, 2 = VirtualExtended
    int vdd_w = 0;
    int vdd_h = 0;
    int vdd_fps = 0;
    // Set after a real display switch, until the capture that follows has taken it.
    bool switched = false;
    FdVddAddOut vdd_out = {};
    std::wstring vdd_gdi_name;

    bool ensure_device_locked() {
        if (h_dev != INVALID_HANDLE_VALUE) {
            if (ioctl_sync(h_dev, FD_IOCTL_DRIVER_PING, nullptr, 0, nullptr, 0)) {
                return true;
            }
            CloseHandle(h_dev);
            h_dev = INVALID_HANDLE_VALUE;
        }
        HANDLE h = open_sudovda_device();
        if (h == INVALID_HANDLE_VALUE) {
            return false;
        }
        if (!check_sudovda_protocol(h)) {
            fprintf(stderr, "[FastDesk VDD] SudoVDA protocol version incompatible\n");
            CloseHandle(h);
            return false;
        }
        h_dev = h;
        return true;
    }

    void start_ping_locked() {
        if (ping_running.load(std::memory_order_relaxed)) return;
        HANDLE h = h_dev;
        if (h == INVALID_HANDLE_VALUE) return;
        // The thread ends by itself after an expired linger. It never blocks on mtx, so joining is safe here.
        if (ping_thread.joinable()) ping_thread.join();
        ping_running.store(true, std::memory_order_release);
        ping_thread = std::thread([this]() {
            int ticks = 0;
            while (ping_running.load(std::memory_order_acquire)) {
                Sleep(100);
                ++ticks;
                if (!ping_running.load(std::memory_order_acquire)) break;
                HANDLE cur = INVALID_HANDLE_VALUE;
                {
                    std::unique_lock<std::mutex> lk(mtx, std::try_to_lock);
                    if (!lk.owns_lock()) continue;
                    if (linger_deadline != 0 && GetTickCount64() >= linger_deadline) {
                        vdd_log("No reconnect within the keep-alive window, restoring physical displays");
                        sync_vdd_thread_desktop();
                        restore_physical_locked();
                        CloseHandle(h_dev);
                        h_dev = INVALID_HANDLE_VALUE;
                        ping_running.store(false, std::memory_order_release);
                        return;
                    }
                    if (ticks < 15 || !vdd_active) continue;
                    ticks = 0;
                    cur = h_dev;
                }
                if (cur != INVALID_HANDLE_VALUE) {
                    (void)ioctl_sync(cur, FD_IOCTL_DRIVER_PING, nullptr, 0, nullptr, 0);
                }
            }
        });
    }

    ~VddManager() {
        // The ping thread stays joinable after an expired linger; std::thread must be joined before exit.
        stop_ping_unlocked();
    }

    void stop_ping_unlocked() {
        ping_running.store(false, std::memory_order_release);
        if (ping_thread.joinable()) {
            ping_thread.join();
        }
    }

    void remove_vdd_locked() {
        if (h_dev != INVALID_HANDLE_VALUE) {
            FdVddRemoveParams rp = { kFastDeskVddMonitorGuid };
            (void)ioctl_sync(h_dev, FD_IOCTL_REMOVE_VIRTUAL_DISPLAY, &rp, sizeof(rp), nullptr, 0);
        }
        vdd_active = false;
        vdd_w = vdd_h = vdd_fps = 0;
        vdd_gdi_name.clear();
        std::memset(&vdd_out, 0, sizeof(vdd_out));
    }

    void restore_physical_locked() {
        linger_deadline = 0;
        switched = false;
        FdVddAddOut removed_out = vdd_out;
        bool had_vdd = vdd_active;
        remove_vdd_locked();
        // Wait for SudoVDA IddCx target to fully detach before restoring physical topology so
        // Windows CCD never leaves a phantom virtual monitor active alongside physical screens!
        if (had_vdd) {
            for (int i = 0; i < 16; ++i) {
                Sleep(50);
                std::wstring tmp_gdi;
                LUID tmp_ad = {};
                UINT32 tmp_id = 0;
                if (!query_gdi_name_and_source(removed_out.AdapterLuid, removed_out.TargetId, false, tmp_gdi, tmp_ad, tmp_id)) {
                    break;
                }
            }
        }
        Sleep(250);

        bool restored = false;
        std::vector<DISPLAYCONFIG_PATH_INFO> paths;
        std::vector<DISPLAYCONFIG_MODE_INFO> modes;
        if (load_topology_backup(paths, modes) && !paths.empty()) {
            // Strip any stale FastDesk/virtual paths if an older backup file captured them
            std::vector<DISPLAYCONFIG_PATH_INFO> clean_paths;
            bool stripped = false;
            for (const auto &p : paths) {
                if (is_virtual_display_path(p, false)) {
                    stripped = true;
                } else {
                    clean_paths.push_back(p);
                }
            }
            if (!clean_paths.empty() && stripped) {
                paths.clear();
                for (const auto &p : clean_paths) {
                    paths.push_back(make_clean_active_path(p));
                }
                modes.clear();
            }

            if (!modes.empty()) {
                LONG rc = SetDisplayConfig(
                    (UINT32)paths.size(),
                    paths.data(),
                    (UINT32)modes.size(),
                    modes.data(),
                    SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE
                );
                if (rc == ERROR_SUCCESS) {
                    restored = true;
                    vdd_log("Restored exact physical display topology (%zu paths)", paths.size());
                }
            }
            if (!restored) {
                std::vector<DISPLAYCONFIG_PATH_INFO> auto_paths;
                auto_paths.reserve(paths.size());
                for (const auto &p : paths) {
                    auto_paths.push_back(make_clean_active_path(p));
                }
                LONG rc = SetDisplayConfig(
                    (UINT32)auto_paths.size(),
                    auto_paths.data(),
                    0,
                    nullptr,
                    SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE
                );
                if (rc == ERROR_SUCCESS) {
                    restored = true;
                    vdd_log("Restored physical display paths with auto-modes (%zu paths)", auto_paths.size());
                }
            }
        }

        // Safety net: verify at least 1 active display exists, preferring REAL physical monitors only
        // (NEVER blindly running SDC_TOPOLOGY_EXTEND first, which turns on leftover GameViewer virtual monitors!).
        UINT32 ap = count_active_display_paths();
        if (!restored || ap == 0) {
            std::vector<DISPLAYCONFIG_PATH_INFO> phys_avail;
            collect_available_physical_paths(phys_avail);
            if (!phys_avail.empty()) {
                LONG rc = SetDisplayConfig(
                    (UINT32)phys_avail.size(),
                    phys_avail.data(),
                    0,
                    nullptr,
                    SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE
                );
                if (rc == ERROR_SUCCESS) {
                    restored = true;
                    vdd_log("Restored %zu physical-only fallback display(s)", phys_avail.size());
                }
            }
            if (!restored || count_active_display_paths() == 0) {
                if (SetDisplayConfig(0, nullptr, 0, nullptr, SDC_TOPOLOGY_INTERNAL | SDC_APPLY) != ERROR_SUCCESS) {
                    SetDisplayConfig(0, nullptr, 0, nullptr, SDC_TOPOLOGY_EXTEND | SDC_APPLY);
                }
                vdd_log("Applied Windows fallback topology safety net");
            }
        }
        DeleteFileA(kBackupFilePath);
        active_mode = 0;
    }
};

static VddManager g_vdd;

static bool apply_super_screen_topology(const FdVddAddOut &add_out, int w, int h, int fps, bool reused, std::wstring &out_gdi) {
    // Activate ONLY the SudoVDA virtual display path -> turns OFF all physical & third-party virtual
    // monitors (built-in privacy + pure single Super Screen + RTX zero-copy same_gpu capture!).
    // Retry up to 8 times with 150ms settle spacing to eliminate IddCx hotplug rc=1610 races!
    bool applied_ok = false;
    DISPLAYCONFIG_PATH_INFO last_clean = {};
    LUID src_ad = {};
    UINT32 src_id = 0;
    // A display kept from the previous session is usually still the only active one: nothing to switch.
    const bool already_single = reused && count_active_display_paths() == 1
        && query_gdi_name_and_source(add_out.AdapterLuid, add_out.TargetId, true, out_gdi, src_ad, src_id);
    for (int attempt = 0; !already_single && attempt < 8; ++attempt) {
        if (attempt > 0) {
            Sleep(150);
        }
        DISPLAYCONFIG_PATH_INFO raw_path = {};
        if (!query_gdi_name_and_source(add_out.AdapterLuid, add_out.TargetId, false, out_gdi, src_ad, src_id, &raw_path)) {
            vdd_log("SuperScreen lookup miss attempt=%d target=%u", attempt, add_out.TargetId);
            continue;
        }
        DISPLAYCONFIG_PATH_INFO clean = make_clean_active_path(raw_path);
        if (fps > 0) {
            clean.targetInfo.refreshRate.Numerator = (UINT32)fps * 1000u;
            clean.targetInfo.refreshRate.Denominator = 1000u;
        }
        last_clean = clean;

        LONG rc = SetDisplayConfig(
            1,
            &clean,
            0,
            nullptr,
            SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES
        );
        if (rc != ERROR_SUCCESS) {
            // Immediate fallback with unspecified refreshRate & SDC_NO_OPTIMIZATION
            clean.targetInfo.refreshRate.Numerator = 0;
            clean.targetInfo.refreshRate.Denominator = 0;
            last_clean = clean;
            rc = SetDisplayConfig(
                1,
                &clean,
                0,
                nullptr,
                SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_NO_OPTIMIZATION
            );
        }
        if (rc == ERROR_SUCCESS) {
            if (attempt > 0) {
                vdd_log("SetDisplayConfig(SuperScreen) succeeded on retry attempt=%d", attempt);
            }
            applied_ok = true;
            break;
        }
        vdd_log("SetDisplayConfig(SuperScreen) attempt=%d failed rc=%ld", attempt, rc);
    }
    if (!applied_ok && !already_single) {
        return false;
    }

    if (already_single) {
        vdd_log("Reusing the virtual display kept from the previous session");
    } else {
        Sleep(200);
    }

    // Enforce pure single-screen invariant: verify QDC_ONLY_ACTIVE_PATHS has active_paths == 1!
    UINT32 active_cnt = count_active_display_paths();
    if (active_cnt != 1) {
        vdd_log("SuperScreen post-check saw active_paths=%u (expected 1) — re-enforcing single path", active_cnt);
        LONG rc2 = SetDisplayConfig(
            1,
            &last_clean,
            0,
            nullptr,
            SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_NO_OPTIMIZATION
        );
        Sleep(180);
        active_cnt = count_active_display_paths();
        vdd_log("SuperScreen single-path re-enforce rc=%ld active_paths=%u", rc2, active_cnt);
    }

    // Re-query active GDI name (source ID may shift after SetDisplayConfig)
    if (!query_gdi_name_and_source(add_out.AdapterLuid, add_out.TargetId, true, out_gdi, src_ad, src_id)) {
        vdd_log("SuperScreen active GDI lookup failed for target=%u", add_out.TargetId);
        return false;
    }
    bool mode_ok = enforce_gdi_mode(out_gdi.c_str(), w, h, fps, true, 0, 0);
    int act_l = 0, act_t = 0, act_w = 0, act_h = 0, act_fps = 0;
    query_monitor_rect(out_gdi.c_str(), &act_l, &act_t, &act_w, &act_h, &act_fps);
    vdd_log("SuperScreen active gdi=%ls mode_ok=%d req=%dx%d@%d actual=%dx%d@%dHz active_paths=%u",
            out_gdi.c_str(), (int)mode_ok, w, h, fps, act_w, act_h, act_fps, count_active_display_paths());
    return true;
}

static bool apply_extended_topology(const FdVddAddOut &add_out, int w, int h, int fps, std::wstring &out_gdi) {
    DISPLAYCONFIG_PATH_INFO vdd_path = {};
    LUID src_ad = {};
    UINT32 src_id = 0;
    if (!query_gdi_name_and_source(add_out.AdapterLuid, add_out.TargetId, false, out_gdi, src_ad, src_id, &vdd_path)) {
        return false;
    }

    // Gather physical paths to keep active: prefer saved physical backup (so switching SuperScreen ->
    // VirtualExtended seamlessly brings back the physical monitor alongside the virtual display!),
    // otherwise use currently active non-VDD paths.
    std::vector<DISPLAYCONFIG_PATH_INFO> combined;
    std::vector<DISPLAYCONFIG_PATH_INFO> bak_paths;
    std::vector<DISPLAYCONFIG_MODE_INFO> bak_modes;
    if (load_topology_backup(bak_paths, bak_modes) && !bak_paths.empty()) {
        for (auto p : bak_paths) {
            if (p.targetInfo.id == add_out.TargetId && luid_eq(p.targetInfo.adapterId, add_out.AdapterLuid)) {
                continue;
            }
            p.flags = DISPLAYCONFIG_PATH_ACTIVE;
            p.sourceInfo.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
            p.targetInfo.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
            combined.push_back(p);
        }
    } else {
        UINT32 pc = 0, mc = 0;
        if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &pc, &mc) == ERROR_SUCCESS && pc > 0) {
            std::vector<DISPLAYCONFIG_PATH_INFO> cur_p(pc);
            std::vector<DISPLAYCONFIG_MODE_INFO> cur_m(mc);
            if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &pc, cur_p.data(), &mc, cur_m.data(), nullptr) == ERROR_SUCCESS) {
                for (UINT32 i = 0; i < pc; ++i) {
                    auto p = cur_p[i];
                    if (p.targetInfo.id == add_out.TargetId && luid_eq(p.targetInfo.adapterId, add_out.AdapterLuid)) {
                        continue;
                    }
                    p.flags = DISPLAYCONFIG_PATH_ACTIVE;
                    p.sourceInfo.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
                    p.targetInfo.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
                    combined.push_back(p);
                }
            }
        }
    }

    vdd_path.flags = DISPLAYCONFIG_PATH_ACTIVE;
    vdd_path.sourceInfo.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
    vdd_path.targetInfo.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
    if (fps > 0) {
        vdd_path.targetInfo.refreshRate.Numerator = (UINT32)fps * 1000u;
        vdd_path.targetInfo.refreshRate.Denominator = 1000u;
    }
    vdd_path.targetInfo.scaling = DISPLAYCONFIG_SCALING_PREFERRED;
    combined.push_back(vdd_path);

    LONG rc = SetDisplayConfig(
        (UINT32)combined.size(),
        combined.data(),
        0,
        nullptr,
        SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES
    );
    if (rc != ERROR_SUCCESS) {
        vdd_log("SetDisplayConfig(VirtualExtended, combined=%zu) failed rc=%ld, falling back to SDC_TOPOLOGY_EXTEND", combined.size(), rc);
        // Fallback: ask Windows to extend onto the newly plugged virtual monitor
        rc = SetDisplayConfig(0, nullptr, 0, nullptr, SDC_TOPOLOGY_EXTEND | SDC_APPLY);
        if (rc != ERROR_SUCCESS) {
            vdd_log("SetDisplayConfig(SDC_TOPOLOGY_EXTEND) failed rc=%ld", rc);
            return false;
        }
    }
    Sleep(200);
    if (!query_gdi_name_and_source(add_out.AdapterLuid, add_out.TargetId, true, out_gdi, src_ad, src_id)) {
        vdd_log("VirtualExtended active GDI lookup failed for target=%u", add_out.TargetId);
        return false;
    }
    // Enforce exact requested resolution & refresh rate on the extended virtual monitor
    bool mode_ok = enforce_gdi_mode(out_gdi.c_str(), w, h, fps, false, 0, 0);
    vdd_log("VirtualExtended active gdi=%ls mode_ok=%d req=%dx%d@%d", out_gdi.c_str(), (int)mode_ok, w, h, fps);
    return true;
}

static void sync_vdd_thread_desktop() {
    HDESK inp = OpenInputDesktop(
        0, FALSE,
        DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS | DESKTOP_ENUMERATE | DESKTOP_SWITCHDESKTOP
    );
    if (!inp) inp = OpenInputDesktop(0, FALSE, MAXIMUM_ALLOWED);
    if (!inp) return;
    HDESK cur = GetThreadDesktop(GetCurrentThreadId());
    WCHAR cur_name[128] = {}, inp_name[128] = {};
    DWORD n1 = 0, n2 = 0;
    bool ok1 = cur && GetUserObjectInformationW(cur, UOI_NAME, cur_name, sizeof(cur_name), &n1);
    bool ok2 = GetUserObjectInformationW(inp, UOI_NAME, inp_name, sizeof(inp_name), &n2);
    if (!ok1 || !ok2 || wcscmp(cur_name, inp_name) != 0) {
        (void)SetThreadDesktop(inp);
    }
    CloseDesktop(inp);
}

// ================= Hardware Capture-Excluded Blackout Privacy Curtain =================
// Covers the entire virtual screen locally in pitch black (`WS_EX_TOPMOST | WS_EX_LAYERED |
// WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`) while excluding itself from DXGI Desktop Duplication
// via `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` so remote viewers see 100% crisp video.

#ifndef WDA_EXCLUDEFROMCAPTURE
#define WDA_EXCLUDEFROMCAPTURE 0x00000011
#endif

static std::mutex g_curtain_api_mtx;
static std::mutex g_curtain_mtx;
static std::condition_variable g_curtain_cv;
static std::thread g_curtain_thread;
static HWND g_curtain_hwnd = nullptr;
static bool g_curtain_active = false;
static bool g_curtain_ready = false;
static std::atomic<bool> g_curtain_want{false};
static int g_curtain_last_vx = 0, g_curtain_last_vy = 0, g_curtain_last_vw = 0, g_curtain_last_vh = 0;

static void query_virtual_screen_bounds(int &vx, int &vy, int &vw, int &vh) {
    vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
    vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
    vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    if (vw <= 0 || vh <= 0) {
        vx = 0;
        vy = 0;
        vw = GetSystemMetrics(SM_CXSCREEN);
        vh = GetSystemMetrics(SM_CYSCREEN);
    }
    if (vw < 640) vw = 1920;
    if (vh < 480) vh = 1080;
}

static LRESULT CALLBACK privacy_curtain_wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
        case WM_ERASEBKGND: {
            HDC hdc = (HDC)wp;
            RECT rc = {};
            GetClientRect(hwnd, &rc);
            FillRect(hdc, &rc, (HBRUSH)GetStockObject(BLACK_BRUSH));
            return 1;
        }
        case WM_PAINT: {
            PAINTSTRUCT ps = {};
            HDC hdc = BeginPaint(hwnd, &ps);
            if (hdc) {
                FillRect(hdc, &ps.rcPaint, (HBRUSH)GetStockObject(BLACK_BRUSH));
                EndPaint(hwnd, &ps);
            }
            return 0;
        }
        case WM_NCHITTEST:
            return HTTRANSPARENT;
        case WM_MOUSEACTIVATE:
            return MA_NOACTIVATE;
        case WM_TIMER: {
            if (!g_curtain_want.load(std::memory_order_acquire)) {
                DestroyWindow(hwnd);
                return 0;
            }
            int vx = 0, vy = 0, vw = 0, vh = 0;
            query_virtual_screen_bounds(vx, vy, vw, vh);
            if (vx != g_curtain_last_vx || vy != g_curtain_last_vy ||
                vw != g_curtain_last_vw || vh != g_curtain_last_vh) {
                g_curtain_last_vx = vx;
                g_curtain_last_vy = vy;
                g_curtain_last_vw = vw;
                g_curtain_last_vh = vh;
                SetWindowPos(hwnd, HWND_TOPMOST, vx, vy, vw, vh, SWP_NOACTIVATE);
            } else {
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            return 0;
        }
        case WM_CLOSE:
            KillTimer(hwnd, 1);
            DestroyWindow(hwnd);
            return 0;
        case WM_DESTROY:
            KillTimer(hwnd, 1);
            PostQuitMessage(0);
            return 0;
        default:
            return DefWindowProcW(hwnd, msg, wp, lp);
    }
}

static void run_privacy_curtain_thread() {
    sync_vdd_thread_desktop();
    typedef HANDLE (WINAPI *PFN_SetThreadDpiAwarenessContext)(HANDLE);
    HMODULE u32 = GetModuleHandleW(L"user32.dll");
    if (u32) {
        auto set_dpi = (PFN_SetThreadDpiAwarenessContext)GetProcAddress(u32, "SetThreadDpiAwarenessContext");
        if (set_dpi) {
            set_dpi((HANDLE)(intptr_t)-4); // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
        }
    }

    HINSTANCE hinst = GetModuleHandleW(nullptr);
    static const wchar_t *kCurtainClass = L"FastDeskPrivacyCurtainWnd";
    WNDCLASSW wc = {};
    wc.lpfnWndProc = privacy_curtain_wnd_proc;
    wc.hInstance = hinst;
    wc.lpszClassName = kCurtainClass;
    wc.hbrBackground = (HBRUSH)GetStockObject(BLACK_BRUSH);
    RegisterClassW(&wc);

    int vx = 0, vy = 0, vw = 0, vh = 0;
    query_virtual_screen_bounds(vx, vy, vw, vh);

    HWND hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE,
        kCurtainClass,
        L"FastDesk Privacy Curtain",
        WS_POPUP | WS_VISIBLE,
        vx, vy, vw, vh,
        nullptr,
        nullptr,
        hinst,
        nullptr
    );

    if (!hwnd) {
        vdd_log("Privacy curtain CreateWindowExW failed err=%lu", GetLastError());
        {
            std::lock_guard<std::mutex> lk(g_curtain_mtx);
            g_curtain_ready = true;
            g_curtain_active = false;
        }
        g_curtain_cv.notify_all();
        return;
    }

    SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
    if (!SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)) {
        vdd_log("SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE) failed err=%lu — aborting curtain", GetLastError());
        DestroyWindow(hwnd);
        {
            std::lock_guard<std::mutex> lk(g_curtain_mtx);
            g_curtain_ready = true;
            g_curtain_active = false;
        }
        g_curtain_cv.notify_all();
        return;
    }

    g_curtain_last_vx = vx;
    g_curtain_last_vy = vy;
    g_curtain_last_vw = vw;
    g_curtain_last_vh = vh;
    SetWindowPos(hwnd, HWND_TOPMOST, vx, vy, vw, vh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    SetTimer(hwnd, 1, 1000, nullptr);
    vdd_log("Privacy curtain ON rect=(%d,%d %dx%d) WDA_EXCLUDEFROMCAPTURE active", vx, vy, vw, vh);

    {
        std::lock_guard<std::mutex> lk(g_curtain_mtx);
        g_curtain_hwnd = hwnd;
        g_curtain_active = true;
        g_curtain_ready = true;
    }
    g_curtain_cv.notify_all();

    if (!g_curtain_want.load(std::memory_order_acquire)) {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }

    MSG msg = {};
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    {
        std::lock_guard<std::mutex> lk(g_curtain_mtx);
        if (g_curtain_hwnd == hwnd) {
            g_curtain_hwnd = nullptr;
        }
        g_curtain_active = false;
    }
    vdd_log("Privacy curtain OFF");
}

extern "C" {

void fd_host_win_set_privacy_curtain(int enabled) {
    // Serialize all curtain ON/OFF transitions so concurrent calls can never race or deadlock.
    std::lock_guard<std::mutex> api_lk(g_curtain_api_mtx);
    if (enabled != 0) {
        std::thread old_thread;
        HWND old_hwnd = nullptr;
        {
            std::unique_lock<std::mutex> lk(g_curtain_mtx);
            if (g_curtain_thread.joinable() && g_curtain_want.load(std::memory_order_acquire)) {
                // Curtain thread is already active OR still starting up (e.g. after SetDisplayConfig).
                // NEVER join() a thread whose g_curtain_want is true — wait for it to finish init!
                if (!g_curtain_ready) {
                    g_curtain_cv.wait_for(lk, std::chrono::milliseconds(1500), [] { return g_curtain_ready; });
                }
                if (g_curtain_active || !g_curtain_ready) {
                    return;
                }
                // Previous startup failed and the thread is already returning; safe to reap before retry.
                old_thread = std::move(g_curtain_thread);
            } else if (g_curtain_thread.joinable()) {
                // Previous thread was asked to stop (g_curtain_want == false); ensure WM_CLOSE is sent.
                old_hwnd = g_curtain_hwnd;
                old_thread = std::move(g_curtain_thread);
            }
        }
        if (old_hwnd && IsWindow(old_hwnd)) {
            PostMessageW(old_hwnd, WM_CLOSE, 0, 0);
        }
        if (old_thread.joinable()) {
            old_thread.join();
        }
        std::unique_lock<std::mutex> lk(g_curtain_mtx);
        g_curtain_want.store(true, std::memory_order_release);
        g_curtain_ready = false;
        g_curtain_thread = std::thread(run_privacy_curtain_thread);
        g_curtain_cv.wait_for(lk, std::chrono::milliseconds(1500), [] { return g_curtain_ready; });
    } else {
        std::thread to_join;
        HWND h = nullptr;
        {
            std::lock_guard<std::mutex> lk(g_curtain_mtx);
            g_curtain_want.store(false, std::memory_order_release);
            h = g_curtain_hwnd;
            if (g_curtain_thread.joinable()) {
                to_join = std::move(g_curtain_thread);
            }
        }
        if (h && IsWindow(h)) {
            PostMessageW(h, WM_CLOSE, 0, 0);
        }
        if (to_join.joinable()) {
            to_join.join();
        }
    }
}

// Returns 1 if the SudoVDA virtual display driver is installed & ready, 0 otherwise.
int fd_host_win_vdd_is_available(void) {
    std::lock_guard<std::mutex> lk(g_vdd.mtx);
    return g_vdd.ensure_device_locked() ? 1 : 0;
}

// Recover physical monitors if a previous host process exited uncleanly while Super Screen was active.
void fd_host_win_vdd_recover_if_needed(void) {
    if (!backup_file_exists()) return;
    sync_vdd_thread_desktop();
    fprintf(stderr, "[FastDesk VDD] Detected orphaned display backup on startup — restoring physical displays!\n");
    g_vdd.stop_ping_unlocked();
    std::lock_guard<std::mutex> lk(g_vdd.mtx);
    (void)g_vdd.ensure_device_locked();
    g_vdd.restore_physical_locked();
}

// Cleanly unplug virtual display & restore physical monitor topology (called on session end).
void fd_host_win_vdd_teardown(void) {
    fd_host_win_set_privacy_curtain(0);
    sync_vdd_thread_desktop();
    g_vdd.stop_ping_unlocked();
    std::lock_guard<std::mutex> lk(g_vdd.mtx);
    if (g_vdd.vdd_active || backup_file_exists()) {
        g_vdd.restore_physical_locked();
    }
    if (g_vdd.h_dev != INVALID_HANDLE_VALUE) {
        CloseHandle(g_vdd.h_dev);
        g_vdd.h_dev = INVALID_HANDLE_VALUE;
    }
}

// End of a session: keep the virtual display for `keep_ms` so a quick reconnect can reuse it, then
// restore the physical displays. Falls back to an immediate teardown when there is nothing to keep.
void fd_host_win_vdd_release(int keep_ms) {
    fd_host_win_set_privacy_curtain(0);
    {
        std::lock_guard<std::mutex> lk(g_vdd.mtx);
        if (keep_ms > 0 && g_vdd.vdd_active && g_vdd.ping_running.load(std::memory_order_acquire)) {
            g_vdd.linger_deadline = GetTickCount64() + (ULONGLONG)keep_ms;
            vdd_log("Session ended, keeping virtual display for %d ms", keep_ms);
            return;
        }
    }
    fd_host_win_vdd_teardown();
}

// Returns 1 once after a display switch: the desktop may still be black.
int fd_host_win_vdd_take_switched(void) {
    std::lock_guard<std::mutex> lk(g_vdd.mtx);
    const bool s = g_vdd.switched;
    g_vdd.switched = false;
    return s ? 1 : 0;
}

// Restore the physical displays now if the virtual display is only being kept for a reconnect.
// Leaves a live session's display alone.
void fd_host_win_vdd_end_keep(void) {
    // Checked and restored under one lock so a session starting right now cannot lose its display.
    std::lock_guard<std::mutex> lk(g_vdd.mtx);
    if (g_vdd.linger_deadline == 0) return;
    sync_vdd_thread_desktop();
    g_vdd.restore_physical_locked();
    CloseHandle(g_vdd.h_dev);
    g_vdd.h_dev = INVALID_HANDLE_VALUE;
    g_vdd.stop_ping_unlocked(); // The ping thread only try-locks mtx, so joining it here cannot deadlock.
}

// Apply display mode:
//   mode: 0 = Physical, 1 = SuperScreen (virtual only + physical off), 2 = VirtualExtended (physical + virtual)
//   dpi_percent: 0 = auto-recommended for SuperScreen/VirtualExtended, or explicit 100..300
// Writes the target GDI device name (UTF-8, e.g. "\\.\DISPLAY19" or "" for primary physical),
// active bounding rect in virtual-desktop coordinates (for exact mouse mapping in VirtualExtended!),
// and resulting width/height/fps/dpi.
// Returns 1 on success, 0 on failure (caller falls back to Physical).
int fd_host_win_vdd_apply_mode(
    int mode,
    int width,
    int height,
    int fps,
    int dpi_percent,
    char *out_device_utf8,
    int out_device_cap,
    int *out_rect_left,
    int *out_rect_top,
    int *out_width,
    int *out_height,
    int *out_fps,
    int *out_dpi
) {
    SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
    sync_vdd_thread_desktop();
    if (out_device_utf8 && out_device_cap > 0) out_device_utf8[0] = '\0';
    if (out_rect_left) *out_rect_left = 0;
    if (out_rect_top) *out_rect_top = 0;

    if (width < 640) width = 1920;
    if (height < 480) height = 1080;
    width &= ~1;
    height &= ~1;
    if (fps < 30 || fps > 240) fps = 120;

    // Mode 0: Physical monitor (teardown any active virtual display & restore physical topology)
    if (mode == 0) {
        g_vdd.stop_ping_unlocked();
        std::lock_guard<std::mutex> lk(g_vdd.mtx);
        if (g_vdd.vdd_active || backup_file_exists()) {
            g_vdd.restore_physical_locked();
            Sleep(200);
        }
        int rl = 0, rt = 0, rw = width, rh = height, rfps = fps;
        query_monitor_rect(nullptr, &rl, &rt, &rw, &rh, &rfps);
        // Apply explicit DPI to primary physical display only if user requested it
        int eff_dpi = 0;
        UINT32 pc = 0, mc = 0;
        if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &pc, &mc) == ERROR_SUCCESS && pc > 0) {
            std::vector<DISPLAYCONFIG_PATH_INFO> paths(pc);
            std::vector<DISPLAYCONFIG_MODE_INFO> modes(mc);
            if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &pc, paths.data(), &mc, modes.data(), nullptr) == ERROR_SUCCESS && pc > 0) {
                eff_dpi = apply_dpi_for_source(paths[0].sourceInfo.adapterId, paths[0].sourceInfo.id, dpi_percent);
            }
        }
        if (out_rect_left) *out_rect_left = rl;
        if (out_rect_top) *out_rect_top = rt;
        if (out_width) *out_width = rw;
        if (out_height) *out_height = rh;
        if (out_fps) *out_fps = fps;
        if (out_dpi) *out_dpi = eff_dpi;
        return 1;
    }

    // Mode 1 (SuperScreen) or Mode 2 (VirtualExtended)
    std::unique_lock<std::mutex> lk(g_vdd.mtx);
    g_vdd.linger_deadline = 0;
    if (!g_vdd.ensure_device_locked()) {
        vdd_log("fd_host_win_vdd_apply_mode(mode=%d): ensure_device_locked failed — SudoVDA unavailable", mode);
        fprintf(stderr, "[FastDesk VDD] SudoVDA driver not available on this host\n");
        return 0;
    }
    save_topology_backup_if_needed(g_vdd.vdd_active);
    evict_third_party_virtual_displays_if_needed();

    std::wstring gdi_name;
    bool final_ok = false;
    bool switched = false;
    for (int vdd_try = 0; vdd_try < 2; ++vdd_try) {
        bool need_create = !g_vdd.vdd_active
            || g_vdd.vdd_w != width
            || g_vdd.vdd_h != height
            || g_vdd.vdd_fps != fps;

        if (need_create) {
            if (g_vdd.vdd_active) {
                g_vdd.remove_vdd_locked();
                Sleep(180);
            } else {
                // Defensively remove any orphaned FastDesk monitor GUID from a prior run
                FdVddRemoveParams rp = { kFastDeskVddMonitorGuid };
                (void)ioctl_sync(g_vdd.h_dev, FD_IOCTL_REMOVE_VIRTUAL_DISPLAY, &rp, sizeof(rp), nullptr, 0);
            }

            // Wake & bind discrete NVIDIA RTX GPU so SudoVDA hits zero-copy same_gpu=1 NVENC!
            LUID best_luid = {};
            if (select_best_render_adapter_luid(&best_luid)) {
                wake_render_adapter_d3d11(best_luid);
                FdVddSetRenderAdapterParams ap = { best_luid };
                bool sra_ok = ioctl_sync(g_vdd.h_dev, FD_IOCTL_SET_RENDER_ADAPTER, &ap, sizeof(ap), nullptr, 0);
                vdd_log("SetRenderAdapter LUID={%ld,%lu} ok=%d err=%lu",
                        best_luid.HighPart, best_luid.LowPart, (int)sra_ok, sra_ok ? 0UL : GetLastError());
            }

            // Start ping thread BEFORE AddVirtualDisplay (matches SudoVDA watchdog expectations)
            g_vdd.start_ping_locked();
            (void)ioctl_sync(g_vdd.h_dev, FD_IOCTL_DRIVER_PING, nullptr, 0, nullptr, 0);

            // SudoVDA RefreshRate is in MILLIHERTZ (e.g. 120Hz -> 120000)!
            FdVddAddParams add_p = {};
            add_p.Width = (UINT)width;
            add_p.Height = (UINT)height;
            add_p.RefreshRate = (UINT)(fps * 1000);
            add_p.MonitorGuid = kFastDeskVddMonitorGuid;
            strncpy(add_p.DeviceName, mode == 1 ? "FastDeskSuper" : "FastDeskExt", 13);
            strncpy(add_p.SerialNumber, "FD-VDD-0001", 13);

            FdVddAddOut add_out = {};
            if (!ioctl_sync(g_vdd.h_dev, FD_IOCTL_ADD_VIRTUAL_DISPLAY, &add_p, sizeof(add_p), &add_out, sizeof(add_out))) {
                vdd_log("IOCTL_ADD_VIRTUAL_DISPLAY(%dx%d@%umHz) failed err=%lu",
                        width, height, add_p.RefreshRate, GetLastError());
                break;
            }
            vdd_log("IOCTL_ADD_VIRTUAL_DISPLAY(%dx%d@%umHz) OK! AdapterLuid={%ld,%lu} TargetId=%u",
                    width, height, add_p.RefreshRate,
                    add_out.AdapterLuid.HighPart, add_out.AdapterLuid.LowPart, add_out.TargetId);
            g_vdd.vdd_active = true;
            g_vdd.vdd_w = width;
            g_vdd.vdd_h = height;
            g_vdd.vdd_fps = fps;
            g_vdd.vdd_out = add_out;

            // Wait up to 2.5s for Windows PnP/DWM to publish the new virtual display path
            std::wstring probe_gdi;
            LUID dummy_ad = {};
            UINT32 dummy_id = 0;
            bool appeared = false;
            for (int i = 0; i < 50; ++i) {
                if (query_gdi_name_and_source(add_out.AdapterLuid, add_out.TargetId, false, probe_gdi, dummy_ad, dummy_id)) {
                    appeared = true;
                    vdd_log("DisplayConfig published virtual target=%u -> %ls (iter=%d)",
                            add_out.TargetId, probe_gdi.c_str(), i);
                    break;
                }
                Sleep(50);
            }
            if (!appeared) {
                vdd_log("Virtual display target %u did not appear in DisplayConfig within 2.5s", add_out.TargetId);
                if (mode == 1 && vdd_try == 0) {
                    g_vdd.remove_vdd_locked();
                    evict_third_party_virtual_displays_if_needed();
                    Sleep(250);
                    continue;
                }
                break;
            }
            // Allow SudoVDA UMDF/IddCx 80ms to finish publishing default mode lists before SetDisplayConfig
            Sleep(80);
        }

        gdi_name.clear();
        // A reused SuperScreen is already the only active display, so nothing goes black.
        switched = need_create || mode != 1 || count_active_display_paths() != 1;
        bool topo_ok = (mode == 1)
            ? apply_super_screen_topology(g_vdd.vdd_out, width, height, fps, !need_create, gdi_name)
            : apply_extended_topology(g_vdd.vdd_out, width, height, fps, gdi_name);

        if (topo_ok && !gdi_name.empty()) {
            final_ok = true;
            break;
        }
        vdd_log("fd_host_win_vdd_apply_mode(mode=%d try=%d): topology apply failed (topo_ok=%d)",
                mode, vdd_try, (int)topo_ok);
        if (mode == 1 && vdd_try == 0) {
            g_vdd.remove_vdd_locked();
            evict_third_party_virtual_displays_if_needed();
            Sleep(250);
            continue;
        }
        break;
    }

    if (!final_ok || gdi_name.empty()) {
        vdd_log("fd_host_win_vdd_apply_mode(mode=%d): topology apply failed, restoring physical displays", mode);
        fprintf(stderr, "[FastDesk VDD] Failed to apply topology for mode=%d, restoring physical displays\n", mode);
        g_vdd.restore_physical_locked();
        lk.unlock();
        g_vdd.stop_ping_unlocked();
        return 0;
    }

    g_vdd.vdd_gdi_name = gdi_name;
    g_vdd.active_mode = mode;
    g_vdd.switched = switched;

    // Apply requested DPI or auto-recommended crisp DPI for this resolution
    int target_dpi = (dpi_percent >= 100 && dpi_percent <= 500)
        ? dpi_percent
        : recommended_dpi_for_resolution(width, height);
    LUID src_ad = {};
    UINT32 src_id = 0;
    int applied_dpi = target_dpi;
    if (query_gdi_name_and_source(g_vdd.vdd_out.AdapterLuid, g_vdd.vdd_out.TargetId, true, gdi_name, src_ad, src_id)) {
        applied_dpi = apply_dpi_for_source(src_ad, src_id, target_dpi);
    }

    int rl = 0, rt = 0, rw = width, rh = height, rfps = fps;
    query_monitor_rect(gdi_name.c_str(), &rl, &rt, &rw, &rh, &rfps);

    if (out_device_utf8 && out_device_cap > 0) {
        int n = WideCharToMultiByte(CP_UTF8, 0, gdi_name.c_str(), -1, out_device_utf8, out_device_cap, nullptr, nullptr);
        if (n <= 0) out_device_utf8[0] = '\0';
    }
    if (out_rect_left) *out_rect_left = rl;
    if (out_rect_top) *out_rect_top = rt;
    if (out_width) *out_width = rw;
    if (out_height) *out_height = rh;
    if (out_fps) *out_fps = (rfps >= 30 && rfps <= 240) ? rfps : fps;
    if (out_dpi) *out_dpi = applied_dpi;

    fprintf(stderr, "[FastDesk VDD] Mode=%d active on %ls rect=(%d,%d %dx%d@%dHz) dpi=%d%%\n",
            mode, gdi_name.c_str(), rl, rt, rw, rh, rfps, applied_dpi);
    return 1;
}

struct FdWinDisplayInfo {
    char id[64];
    char name[128];
    int width;
    int height;
    int fps;
    int left;
    int top;
    int is_primary;
    int is_virtual;
    int is_enabled;
};

int fd_host_win_vdd_active_mode(void) {
    std::lock_guard<std::mutex> lk(g_vdd.mtx);
    return g_vdd.vdd_active ? g_vdd.active_mode : 0;
}

int fd_host_win_query_display_rect(
    const char *device_utf8,
    int *out_left,
    int *out_top,
    int *out_w,
    int *out_h,
    int *out_fps
) {
    sync_vdd_thread_desktop();
    std::wstring wdev;
    if (device_utf8 && device_utf8[0]) {
        int wn = MultiByteToWideChar(CP_UTF8, 0, device_utf8, -1, nullptr, 0);
        if (wn > 1) {
            wdev.resize((size_t)(wn - 1));
            MultiByteToWideChar(CP_UTF8, 0, device_utf8, -1, &wdev[0], wn);
        }
    }
    int rl = 0, rt = 0, rw = 0, rh = 0, rfps = 60;
    if (!query_monitor_rect(wdev.empty() ? nullptr : wdev.c_str(), &rl, &rt, &rw, &rh, &rfps)) {
        return 0;
    }
    if (out_left) *out_left = rl;
    if (out_top) *out_top = rt;
    if (out_w) *out_w = rw;
    if (out_h) *out_h = rh;
    if (out_fps) *out_fps = rfps;
    return 1;
}

int fd_host_win_list_displays(FdWinDisplayInfo *out_arr, int max_count) {
    if (!out_arr || max_count <= 0) return 0;
    sync_vdd_thread_desktop();

    std::wstring active_vdd_gdi;
    FdVddAddOut active_vdd_out = {};
    bool vdd_on = false;
    int vdd_mode = 0;
    {
        std::lock_guard<std::mutex> lk(g_vdd.mtx);
        vdd_on = g_vdd.vdd_active;
        vdd_mode = g_vdd.active_mode;
        active_vdd_gdi = g_vdd.vdd_gdi_name;
        active_vdd_out = g_vdd.vdd_out;
    }

    UINT32 pc = 0, mc = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &pc, &mc) != ERROR_SUCCESS || pc == 0) {
        return 0;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> paths(pc);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(mc);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &pc, paths.data(), &mc, modes.data(), nullptr) != ERROR_SUCCESS) {
        return 0;
    }

    struct TargetKey {
        LUID adapter;
        UINT32 id;
    };
    std::vector<std::wstring> seen_gdi;
    std::vector<TargetKey> active_targets;
    std::vector<FdWinDisplayInfo> found;

    for (UINT32 i = 0; i < pc; ++i) {
        const auto &p = paths[i];
        active_targets.push_back({ p.targetInfo.adapterId, p.targetInfo.id });

        DISPLAYCONFIG_SOURCE_DEVICE_NAME sname = {};
        sname.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        sname.header.size = sizeof(sname);
        sname.header.adapterId = p.sourceInfo.adapterId;
        sname.header.id = p.sourceInfo.id;
        if (DisplayConfigGetDeviceInfo(&sname.header) != ERROR_SUCCESS || sname.viewGdiDeviceName[0] == 0) {
            continue;
        }
        std::wstring gdi = sname.viewGdiDeviceName;
        bool dup = false;
        for (const auto &s : seen_gdi) {
            if (_wcsicmp(s.c_str(), gdi.c_str()) == 0) {
                dup = true;
                break;
            }
        }
        if (dup) continue;
        seen_gdi.push_back(gdi);

        int rl = 0, rt = 0, rw = 0, rh = 0, rfps = 60;
        if (!query_monitor_rect(gdi.c_str(), &rl, &rt, &rw, &rh, &rfps)) {
            continue;
        }

        std::wstring friendly, dev_path, adapter_path;
        query_target_names(p.targetInfo.adapterId, p.targetInfo.id, friendly, dev_path, adapter_path);

        bool is_fd_vdd = (vdd_on && (
            (!active_vdd_gdi.empty() && _wcsicmp(gdi.c_str(), active_vdd_gdi.c_str()) == 0) ||
            (luid_eq(p.targetInfo.adapterId, active_vdd_out.AdapterLuid) && p.targetInfo.id == active_vdd_out.TargetId)
        )) || is_fastdesk_virtual_names(friendly, dev_path, adapter_path);
        bool is_any_virt = is_fd_vdd || is_any_virtual_names(friendly, dev_path, adapter_path);

        FdWinDisplayInfo item = {};
        WideCharToMultiByte(CP_UTF8, 0, gdi.c_str(), -1, item.id, (int)sizeof(item.id), nullptr, nullptr);
        if (is_fd_vdd) {
            snprintf(item.name, sizeof(item.name), "%s",
                     (vdd_on && vdd_mode == 1) ? "虚拟屏" : "虚拟扩展屏");
        } else if (!friendly.empty()) {
            WideCharToMultiByte(CP_UTF8, 0, friendly.c_str(), -1, item.name, (int)sizeof(item.name), nullptr, nullptr);
        } else if (is_any_virt) {
            snprintf(item.name, sizeof(item.name), "外部虚拟屏");
        } else {
            snprintf(item.name, sizeof(item.name), "显示器 %zu", found.size() + 1);
        }
        item.width = rw;
        item.height = rh;
        item.fps = rfps;
        item.left = rl;
        item.top = rt;
        item.is_primary = (rl == 0 && rt == 0) ? 1 : 0;
        item.is_virtual = is_any_virt ? 1 : 0;
        item.is_enabled = 1;
        found.push_back(item);
    }

    // Sort active displays: primary first, then non-virtual before virtual, then left-to-right
    std::stable_sort(found.begin(), found.end(), [](const FdWinDisplayInfo &a, const FdWinDisplayInfo &b) {
        if (a.is_primary != b.is_primary) return a.is_primary > b.is_primary;
        if (a.is_virtual != b.is_virtual) return a.is_virtual < b.is_virtual;
        if (a.left != b.left) return a.left < b.left;
        return a.top < b.top;
    });

    // Append connected-but-inactive monitors (targetAvailable == TRUE, not currently active) so
    // users can re-enable any display they turned off without leaving FastDesk!
    UINT32 apc = 0, amc = 0;
    if (GetDisplayConfigBufferSizes(QDC_ALL_PATHS, &apc, &amc) == ERROR_SUCCESS && apc > 0) {
        std::vector<DISPLAYCONFIG_PATH_INFO> all_p(apc);
        std::vector<DISPLAYCONFIG_MODE_INFO> all_m(amc);
        if (QueryDisplayConfig(QDC_ALL_PATHS, &apc, all_p.data(), &amc, all_m.data(), nullptr) == ERROR_SUCCESS) {
            std::vector<TargetKey> seen_inactive;
            size_t inactive_idx = 0;
            for (UINT32 i = 0; i < apc; ++i) {
                const auto &p = all_p[i];
                if (!p.targetInfo.targetAvailable) continue;
                if ((p.flags & DISPLAYCONFIG_PATH_ACTIVE) != 0) continue;

                bool already_active = false;
                for (const auto &at : active_targets) {
                    if (luid_eq(at.adapter, p.targetInfo.adapterId) && at.id == p.targetInfo.id) {
                        already_active = true;
                        break;
                    }
                }
                if (already_active) continue;

                bool dup_inact = false;
                for (const auto &it : seen_inactive) {
                    if (luid_eq(it.adapter, p.targetInfo.adapterId) && it.id == p.targetInfo.id) {
                        dup_inact = true;
                        break;
                    }
                }
                if (dup_inact) continue;
                seen_inactive.push_back({ p.targetInfo.adapterId, p.targetInfo.id });

                std::wstring friendly, dev_path, adapter_path;
                query_target_names(p.targetInfo.adapterId, p.targetInfo.id, friendly, dev_path, adapter_path);
                // Skip inactive FastDesk SudoVDA targets (managed via DisplayMode)
                if (is_fastdesk_virtual_names(friendly, dev_path, adapter_path)) continue;
                bool is_any_virt = is_any_virtual_names(friendly, dev_path, adapter_path);

                FdWinDisplayInfo item = {};
                snprintf(item.id, sizeof(item.id), "target:%ld:%lu:%lu",
                         (long)p.targetInfo.adapterId.HighPart,
                         (unsigned long)p.targetInfo.adapterId.LowPart,
                         (unsigned long)p.targetInfo.id);
                if (!friendly.empty()) {
                    WideCharToMultiByte(CP_UTF8, 0, friendly.c_str(), -1, item.name, (int)sizeof(item.name), nullptr, nullptr);
                } else if (is_any_virt) {
                    snprintf(item.name, sizeof(item.name), "外部虚拟屏");
                } else {
                    snprintf(item.name, sizeof(item.name), "已关闭显示器 %zu", ++inactive_idx);
                }
                item.width = 0;
                item.height = 0;
                item.fps = 0;
                item.left = 0;
                item.top = 0;
                item.is_primary = 0;
                item.is_virtual = is_any_virt ? 1 : 0;
                item.is_enabled = 0;
                found.push_back(item);
            }
        }
    }

    int count = (int)found.size();
    if (count > max_count) count = max_count;
    for (int i = 0; i < count; ++i) {
        out_arr[i] = found[(size_t)i];
    }
    return count;
}

// Enable (enabled != 0) or disable (enabled == 0) an individual monitor by GDI name ("\\.\DISPLAY2")
// or stable target key ("target:<hi>:<lo>:<targetId>"). Never allows disabling the last active display.
// Returns 1 on success, 0 on failure / refused.
int fd_host_win_set_display_enabled(const char *id_utf8, int enabled) {
    if (!id_utf8 || !id_utf8[0]) return 0;
    SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
    sync_vdd_thread_desktop();

    long req_hi = 0;
    unsigned long req_lo = 0, req_tid = 0;
    bool is_target_key = (sscanf(id_utf8, "target:%ld:%lu:%lu", &req_hi, &req_lo, &req_tid) == 3);
    std::wstring req_gdi;
    if (!is_target_key) {
        int wn = MultiByteToWideChar(CP_UTF8, 0, id_utf8, -1, nullptr, 0);
        if (wn > 1) {
            req_gdi.resize((size_t)(wn - 1));
            MultiByteToWideChar(CP_UTF8, 0, id_utf8, -1, &req_gdi[0], wn);
        }
    }

    auto path_matches_req = [&](const DISPLAYCONFIG_PATH_INFO &p) -> bool {
        if (is_target_key) {
            return p.targetInfo.adapterId.HighPart == (LONG)req_hi
                && p.targetInfo.adapterId.LowPart == (DWORD)req_lo
                && p.targetInfo.id == (UINT32)req_tid;
        }
        if (req_gdi.empty()) return false;
        DISPLAYCONFIG_SOURCE_DEVICE_NAME sname = {};
        sname.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        sname.header.size = sizeof(sname);
        sname.header.adapterId = p.sourceInfo.adapterId;
        sname.header.id = p.sourceInfo.id;
        if (DisplayConfigGetDeviceInfo(&sname.header) == ERROR_SUCCESS && sname.viewGdiDeviceName[0] != 0) {
            return _wcsicmp(sname.viewGdiDeviceName, req_gdi.c_str()) == 0;
        }
        return false;
    };

    UINT32 apc = 0, amc = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &apc, &amc) != ERROR_SUCCESS || apc == 0) {
        return 0;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> active_paths(apc);
    std::vector<DISPLAYCONFIG_MODE_INFO> active_modes(amc);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &apc, active_paths.data(), &amc, active_modes.data(), nullptr) != ERROR_SUCCESS) {
        return 0;
    }
    active_paths.resize(apc);

    if (enabled == 0) {
        // Deduplicate active targets and locate the target to disable
        bool found_match = false;
        LUID match_ad = {};
        UINT32 match_tid = 0;
        std::vector<std::pair<LUID, UINT32>> unique_targets;
        for (const auto &p : active_paths) {
            bool seen = false;
            for (const auto &u : unique_targets) {
                if (luid_eq(u.first, p.targetInfo.adapterId) && u.second == p.targetInfo.id) {
                    seen = true;
                    break;
                }
            }
            if (!seen) {
                unique_targets.push_back({ p.targetInfo.adapterId, p.targetInfo.id });
            }
            if (!found_match && path_matches_req(p)) {
                found_match = true;
                match_ad = p.targetInfo.adapterId;
                match_tid = p.targetInfo.id;
            }
        }
        if (!found_match) {
            vdd_log("set_display_enabled(OFF, %s): target not active (already off)", id_utf8);
            return 1;
        }
        if (unique_targets.size() <= 1) {
            vdd_log("set_display_enabled(OFF, %s): refused — cannot disable the last active display", id_utf8);
            return 0;
        }

        // If target is FastDesk's own SudoVDA virtual display, unplug it cleanly!
        bool unplugged_vdd = false;
        {
            std::lock_guard<std::mutex> lk(g_vdd.mtx);
            if (g_vdd.vdd_active && (
                (luid_eq(match_ad, g_vdd.vdd_out.AdapterLuid) && match_tid == g_vdd.vdd_out.TargetId) ||
                (!req_gdi.empty() && !g_vdd.vdd_gdi_name.empty() && _wcsicmp(req_gdi.c_str(), g_vdd.vdd_gdi_name.c_str()) == 0)
            )) {
                g_vdd.remove_vdd_locked();
                g_vdd.active_mode = 0;
                DeleteFileA(kBackupFilePath);
                unplugged_vdd = true;
            }
        }
        if (unplugged_vdd) {
            g_vdd.stop_ping_unlocked();
            Sleep(250);
            vdd_log("set_display_enabled(OFF, %s): unplugged FastDesk VDD (active_paths=%u)",
                    id_utf8, count_active_display_paths());
            return 1;
        }

        std::vector<DISPLAYCONFIG_PATH_INFO> kept;
        for (const auto &p : active_paths) {
            if (luid_eq(p.targetInfo.adapterId, match_ad) && p.targetInfo.id == match_tid) {
                continue;
            }
            kept.push_back(make_clean_active_path(p));
        }
        if (kept.empty()) {
            return 0;
        }
        LONG rc = SetDisplayConfig(
            (UINT32)kept.size(),
            kept.data(),
            0,
            nullptr,
            SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE
        );
        if (rc != ERROR_SUCCESS) {
            rc = SetDisplayConfig(
                (UINT32)kept.size(),
                kept.data(),
                0,
                nullptr,
                SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_NO_OPTIMIZATION
            );
        }
        if (rc == ERROR_SUCCESS) {
            Sleep(200);
            vdd_log("set_display_enabled(OFF, %s) OK -> remaining active_paths=%u",
                    id_utf8, count_active_display_paths());
            return 1;
        }
        vdd_log("set_display_enabled(OFF, %s) failed rc=%ld", id_utf8, rc);
        return 0;
    }

    // enabled != 0: turn ON a connected-but-inactive monitor
    for (const auto &p : active_paths) {
        if (path_matches_req(p)) {
            return 1; // Already active
        }
    }

    UINT32 all_pc = 0, all_mc = 0;
    if (GetDisplayConfigBufferSizes(QDC_ALL_PATHS, &all_pc, &all_mc) != ERROR_SUCCESS || all_pc == 0) {
        return 0;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> all_paths(all_pc);
    std::vector<DISPLAYCONFIG_MODE_INFO> all_modes(all_mc);
    if (QueryDisplayConfig(QDC_ALL_PATHS, &all_pc, all_paths.data(), &all_mc, all_modes.data(), nullptr) != ERROR_SUCCESS) {
        return 0;
    }

    auto src_used_by_active = [&](const LUID &ad, UINT32 src_id) -> bool {
        for (const auto &p : active_paths) {
            if (luid_eq(p.sourceInfo.adapterId, ad) && p.sourceInfo.id == src_id) {
                return true;
            }
        }
        return false;
    };

    DISPLAYCONFIG_PATH_INFO chosen = {};
    bool have_chosen = false;
    for (UINT32 i = 0; i < all_pc; ++i) {
        const auto &p = all_paths[i];
        if (!p.targetInfo.targetAvailable) continue;
        if (!path_matches_req(p)) continue;
        if (!src_used_by_active(p.sourceInfo.adapterId, p.sourceInfo.id)) {
            chosen = make_clean_active_path(p);
            have_chosen = true;
            break;
        }
        if (!have_chosen) {
            chosen = make_clean_active_path(p);
            have_chosen = true;
        }
    }
    if (!have_chosen) {
        vdd_log("set_display_enabled(ON, %s): target not found in QDC_ALL_PATHS", id_utf8);
        return 0;
    }

    std::vector<DISPLAYCONFIG_PATH_INFO> combined;
    combined.reserve(active_paths.size() + 1);
    for (const auto &p : active_paths) {
        combined.push_back(make_clean_active_path(p));
    }
    combined.push_back(chosen);

    LONG rc = SetDisplayConfig(
        (UINT32)combined.size(),
        combined.data(),
        0,
        nullptr,
        SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE
    );
    if (rc != ERROR_SUCCESS) {
        rc = SetDisplayConfig(
            (UINT32)combined.size(),
            combined.data(),
            0,
            nullptr,
            SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_NO_OPTIMIZATION
        );
    }
    if (rc == ERROR_SUCCESS) {
        Sleep(200);
        {
            std::lock_guard<std::mutex> lk(g_vdd.mtx);
            if (g_vdd.vdd_active && g_vdd.active_mode == 1) {
                // Turning on a physical display while SuperScreen is active transitions cleanly to VirtualExtended
                g_vdd.active_mode = 2;
            }
        }
        vdd_log("set_display_enabled(ON, %s) OK -> active_paths=%u",
                id_utf8, count_active_display_paths());
        return 1;
    }
    vdd_log("set_display_enabled(ON, %s) failed rc=%ld", id_utf8, rc);
    return 0;
}

} // extern "C"

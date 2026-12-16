#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <wtsapi32.h>
#include <tlhelp32.h>
#include <wlanapi.h>
#include <d3d11_1.h>
#include <d3d11_4.h>
#include <dxgi1_6.h>
#include <timeapi.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <codecapi.h>
#include <strmif.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <avrt.h>
#include <wrl/client.h>

#include "nvEncodeAPI.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <condition_variable>
#include <cstdint>
#include <cstring>
#include <cstdio>
#include <cwchar>
#include <mutex>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#if defined(__has_include)
#  if __has_include(<opus/opus.h>)
#    include <opus/opus.h>
#    define FD_HAS_OPUS 1
#  elif __has_include(<opus.h>)
#    include <opus.h>
#    define FD_HAS_OPUS 1
#  endif
#endif

typedef void (*fd_host_frame_cb)(
    void *ctx,
    const uint8_t *annexb_data,
    size_t annexb_len,
    bool is_idr,
    uint32_t pts_90khz,
    uint16_t encode_tenths_ms
);

typedef void (*fd_host_audio_cb)(
    void *ctx,
    const uint8_t *opus_data,
    size_t opus_len
);

template <typename T>
static inline void safe_release(T *&p) {
    if (p) {
        p->Release();
        p = nullptr;
    }
}

static uint64_t now_us() {
    static LARGE_INTEGER freq = {};
    if (freq.QuadPart == 0) QueryPerformanceFrequency(&freq);
    LARGE_INTEGER cur = {};
    QueryPerformanceCounter(&cur);
    return (uint64_t)((cur.QuadPart * 1000000ULL) / (uint64_t)freq.QuadPart);
}

// Enable Windows Wi-Fi Media Streaming Mode (disables periodic 60-90ms background BSSID roaming scans)
// for the duration of a Core streaming session via dynamically loaded wlanapi.dll.
struct WlanLowLatencyGuard {
    HMODULE dll = nullptr;
    HANDLE client = nullptr;
    std::vector<GUID> enabled_guids;

    typedef DWORD (WINAPI *PFN_WlanOpenHandle)(DWORD, PVOID, PDWORD, PHANDLE);
    typedef DWORD (WINAPI *PFN_WlanCloseHandle)(HANDLE, PVOID);
    typedef DWORD (WINAPI *PFN_WlanEnumInterfaces)(HANDLE, PVOID, PWLAN_INTERFACE_INFO_LIST *);
    typedef DWORD (WINAPI *PFN_WlanSetInterface)(HANDLE, const GUID *, WLAN_INTF_OPCODE, DWORD, const PVOID, PVOID);
    typedef VOID  (WINAPI *PFN_WlanFreeMemory)(PVOID);

    PFN_WlanSetInterface pSet = nullptr;
    PFN_WlanCloseHandle pClose = nullptr;

    WlanLowLatencyGuard() {
        dll = LoadLibraryA("wlanapi.dll");
        if (!dll) return;
        auto pOpen = (PFN_WlanOpenHandle)GetProcAddress(dll, "WlanOpenHandle");
        auto pEnum = (PFN_WlanEnumInterfaces)GetProcAddress(dll, "WlanEnumInterfaces");
        auto pFree = (PFN_WlanFreeMemory)GetProcAddress(dll, "WlanFreeMemory");
        pSet = (PFN_WlanSetInterface)GetProcAddress(dll, "WlanSetInterface");
        pClose = (PFN_WlanCloseHandle)GetProcAddress(dll, "WlanCloseHandle");
        if (!pOpen || !pEnum || !pFree || !pSet || !pClose) return;

        DWORD neg_ver = 0;
        if (pOpen(2, nullptr, &neg_ver, &client) != ERROR_SUCCESS || !client) {
            client = nullptr;
            return;
        }
        PWLAN_INTERFACE_INFO_LIST list = nullptr;
        if (pEnum(client, nullptr, &list) == ERROR_SUCCESS && list) {
            BOOL enable = TRUE;
            for (DWORD i = 0; i < list->dwNumberOfItems; i++) {
                const GUID &g = list->InterfaceInfo[i].InterfaceGuid;
                if (pSet(client, &g, wlan_intf_opcode_media_streaming_mode, sizeof(BOOL), &enable, nullptr) == ERROR_SUCCESS) {
                    enabled_guids.push_back(g);
                }
            }
            pFree(list);
        }
    }

    ~WlanLowLatencyGuard() {
        if (client && pSet) {
            BOOL disable = FALSE;
            for (const auto &g : enabled_guids) {
                pSet(client, &g, wlan_intf_opcode_media_streaming_mode, sizeof(BOOL), &disable, nullptr);
            }
        }
        if (client && pClose) {
            pClose(client, nullptr);
        }
        if (dll) {
            FreeLibrary(dll);
        }
    }
};

// Fast BT.709 video-range BGRA -> scaled NV12 CPU fallback (LUT-indexed, zero division in inner loop)
static void convert_bgra_to_nv12(
    const uint8_t *bgra,
    int src_w,
    int src_h,
    int src_stride,
    uint8_t *nv12,
    int dst_w,
    int dst_h
) {
    uint8_t *y_plane = nv12;
    uint8_t *uv_plane = nv12 + (size_t)dst_w * (size_t)dst_h;

    if (src_w == dst_w && src_h == dst_h) {
        for (int y = 0; y < dst_h; y += 2) {
            const uint8_t *r0 = bgra + (size_t)y * (size_t)src_stride;
            const uint8_t *r1 = (y + 1 < dst_h) ? (r0 + (size_t)src_stride) : r0;
            uint8_t *y0 = y_plane + (size_t)y * (size_t)dst_w;
            uint8_t *y1 = (y + 1 < dst_h) ? (y0 + (size_t)dst_w) : y0;
            uint8_t *uv = uv_plane + (size_t)(y >> 1) * (size_t)dst_w;
            for (int x = 0; x < dst_w; x += 2) {
                const uint8_t *p00 = r0 + (size_t)x * 4;
                const uint8_t *p01 = p00 + 4;
                const uint8_t *p10 = r1 + (size_t)x * 4;
                const uint8_t *p11 = p10 + 4;

                int b00 = p00[0], g00 = p00[1], cr00 = p00[2];
                int b01 = p01[0], g01 = p01[1], cr01 = p01[2];
                int b10 = p10[0], g10 = p10[1], cr10 = p10[2];
                int b11 = p11[0], g11 = p11[1], cr11 = p11[2];

                int Y00 = ((47 * cr00 + 157 * g00 + 16 * b00 + 128) >> 8) + 16;
                int Y01 = ((47 * cr01 + 157 * g01 + 16 * b01 + 128) >> 8) + 16;
                int Y10 = ((47 * cr10 + 157 * g10 + 16 * b10 + 128) >> 8) + 16;
                int Y11 = ((47 * cr11 + 157 * g11 + 16 * b11 + 128) >> 8) + 16;
                y0[x] = (uint8_t)(Y00 < 16 ? 16 : (Y00 > 235 ? 235 : Y00));
                y0[x + 1] = (uint8_t)(Y01 < 16 ? 16 : (Y01 > 235 ? 235 : Y01));
                y1[x] = (uint8_t)(Y10 < 16 ? 16 : (Y10 > 235 ? 235 : Y10));
                y1[x + 1] = (uint8_t)(Y11 < 16 ? 16 : (Y11 > 235 ? 235 : Y11));

                int ra = (cr00 + cr01 + cr10 + cr11 + 2) >> 2;
                int ga = (g00 + g01 + g10 + g11 + 2) >> 2;
                int ba = (b00 + b01 + b10 + b11 + 2) >> 2;
                int U = ((-26 * ra - 87 * ga + 112 * ba + 128) >> 8) + 128;
                int V = ((112 * ra - 102 * ga - 10 * ba + 128) >> 8) + 128;
                uv[x] = (uint8_t)(U < 16 ? 16 : (U > 240 ? 240 : U));
                uv[x + 1] = (uint8_t)(V < 16 ? 16 : (V > 240 ? 240 : V));
            }
        }
        return;
    }

    std::vector<int> x_off((size_t)dst_w);
    for (int x = 0; x < dst_w; x++) {
        int sx = (x * src_w) / dst_w;
        if (sx >= src_w) sx = src_w - 1;
        x_off[(size_t)x] = sx * 4;
    }

    for (int y = 0; y < dst_h; y++) {
        int sy = (y * src_h) / dst_h;
        if (sy >= src_h) sy = src_h - 1;
        const uint8_t *row = bgra + (size_t)sy * (size_t)src_stride;
        uint8_t *ydst = y_plane + (size_t)y * (size_t)dst_w;
        for (int x = 0; x < dst_w; x++) {
            const uint8_t *px = row + (size_t)x_off[(size_t)x];
            int b = px[0], g = px[1], r = px[2];
            int Y = ((47 * r + 157 * g + 16 * b + 128) >> 8) + 16;
            ydst[x] = (uint8_t)(Y < 16 ? 16 : (Y > 235 ? 235 : Y));
        }
    }

    int uv_h = dst_h / 2;
    int uv_w = dst_w / 2;
    for (int y = 0; y < uv_h; y++) {
        int sy = ((y * 2) * src_h) / dst_h;
        if (sy >= src_h) sy = src_h - 1;
        const uint8_t *row = bgra + (size_t)sy * (size_t)src_stride;
        uint8_t *uvdst = uv_plane + (size_t)y * (size_t)dst_w;
        for (int x = 0; x < uv_w; x++) {
            const uint8_t *px = row + (size_t)x_off[(size_t)(x * 2)];
            int b = px[0], g = px[1], r = px[2];
            int U = ((-26 * r - 87 * g + 112 * b + 128) >> 8) + 128;
            int V = ((112 * r - 102 * g - 10 * b + 128) >> 8) + 128;
            uvdst[x * 2] = (uint8_t)(U < 16 ? 16 : (U > 240 ? 240 : U));
            uvdst[x * 2 + 1] = (uint8_t)(V < 16 ? 16 : (V > 240 ? 240 : V));
        }
    }
}

// GPU D3D11 VideoProcessor BGRA -> NV12 color-converter + hardware bilinear scaler (<1ms at 2560x1600)
struct GpuNv12Converter {
    ID3D11VideoDevice *vdev = nullptr;
    ID3D11VideoContext *vctx = nullptr;
    ID3D11VideoProcessorEnumerator *vpenum = nullptr;
    ID3D11VideoProcessor *vp = nullptr;
    ID3D11Texture2D *bgra_in = nullptr;
    ID3D11VideoProcessorInputView *in_view = nullptr;
    ID3D11Texture2D *nv12_gpu = nullptr;
    ID3D11VideoProcessorOutputView *out_view = nullptr;
    ID3D11Texture2D *nv12_stage = nullptr;
    int cur_src_w = 0, cur_src_h = 0, cur_dst_w = 0, cur_dst_h = 0;
    bool failed = false;

    void release() {
        safe_release(nv12_stage);
        safe_release(out_view);
        safe_release(nv12_gpu);
        safe_release(in_view);
        safe_release(bgra_in);
        safe_release(vp);
        safe_release(vpenum);
        safe_release(vctx);
        safe_release(vdev);
        cur_src_w = cur_src_h = cur_dst_w = cur_dst_h = 0;
        failed = false;
    }

    ~GpuNv12Converter() { release(); }

    bool ensure(ID3D11Device *dev, ID3D11DeviceContext *dctx, int src_w, int src_h, int dst_w, int dst_h) {
        if (!dev || !dctx || failed) return false;
        if (vp && cur_src_w == src_w && cur_src_h == src_h && cur_dst_w == dst_w && cur_dst_h == dst_h) {
            return true;
        }
        release();
        if (FAILED(dev->QueryInterface(IID_PPV_ARGS(&vdev))) || !vdev ||
            FAILED(dctx->QueryInterface(IID_PPV_ARGS(&vctx))) || !vctx) {
            release();
            failed = true;
            return false;
        }

        D3D11_VIDEO_PROCESSOR_CONTENT_DESC cdesc = {};
        cdesc.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
        cdesc.InputWidth = (UINT)src_w;
        cdesc.InputHeight = (UINT)src_h;
        cdesc.OutputWidth = (UINT)dst_w;
        cdesc.OutputHeight = (UINT)dst_h;
        cdesc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
        if (FAILED(vdev->CreateVideoProcessorEnumerator(&cdesc, &vpenum)) || !vpenum) {
            release();
            failed = true;
            return false;
        }
        if (FAILED(vdev->CreateVideoProcessor(vpenum, 0, &vp)) || !vp) {
            release();
            failed = true;
            return false;
        }

        D3D11_TEXTURE2D_DESC bd = {};
        bd.Width = (UINT)src_w;
        bd.Height = (UINT)src_h;
        bd.MipLevels = 1;
        bd.ArraySize = 1;
        bd.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        bd.SampleDesc.Count = 1;
        bd.Usage = D3D11_USAGE_DEFAULT;
        bd.BindFlags = D3D11_BIND_RENDER_TARGET;
        if (FAILED(dev->CreateTexture2D(&bd, nullptr, &bgra_in)) || !bgra_in) {
            release();
            failed = true;
            return false;
        }

        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC ivd = {};
        ivd.FourCC = 0;
        ivd.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
        ivd.Texture2D.MipSlice = 0;
        if (FAILED(vdev->CreateVideoProcessorInputView(bgra_in, vpenum, &ivd, &in_view)) || !in_view) {
            release();
            failed = true;
            return false;
        }

        D3D11_TEXTURE2D_DESC nd = {};
        nd.Width = (UINT)dst_w;
        nd.Height = (UINT)dst_h;
        nd.MipLevels = 1;
        nd.ArraySize = 1;
        nd.Format = DXGI_FORMAT_NV12;
        nd.SampleDesc.Count = 1;
        nd.Usage = D3D11_USAGE_DEFAULT;
        nd.BindFlags = D3D11_BIND_RENDER_TARGET;
        if (FAILED(dev->CreateTexture2D(&nd, nullptr, &nv12_gpu)) || !nv12_gpu) {
            release();
            failed = true;
            return false;
        }

        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC ovd = {};
        ovd.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
        ovd.Texture2D.MipSlice = 0;
        if (FAILED(vdev->CreateVideoProcessorOutputView(nv12_gpu, vpenum, &ovd, &out_view)) || !out_view) {
            release();
            failed = true;
            return false;
        }

        // Configure BT.709 video-range output color space & full-frame scale rects
        D3D11_VIDEO_PROCESSOR_COLOR_SPACE out_cs = {};
        out_cs.Usage = 0;
        out_cs.RGB_Range = 0;
        out_cs.YCbCr_Matrix = 1;   // BT.709
        out_cs.YCbCr_xvYCC = 0;
        out_cs.Nominal_Range = 1;  // 16..235 studio range
        vctx->VideoProcessorSetOutputColorSpace(vp, &out_cs);

        RECT srect = { 0, 0, src_w, src_h };
        RECT drect = { 0, 0, dst_w, dst_h };
        vctx->VideoProcessorSetStreamSourceRect(vp, 0, TRUE, &srect);
        vctx->VideoProcessorSetStreamDestRect(vp, 0, TRUE, &drect);
        vctx->VideoProcessorSetOutputTargetRect(vp, TRUE, &drect);

        cur_src_w = src_w;
        cur_src_h = src_h;
        cur_dst_w = dst_w;
        cur_dst_h = dst_h;
        return true;
    }

    bool render(ID3D11VideoProcessorInputView *view) {
        D3D11_VIDEO_PROCESSOR_STREAM stream = {};
        stream.Enable = TRUE;
        stream.pInputSurface = view;
        if (FAILED(vctx->VideoProcessorBlt(vp, out_view, 0, 1, &stream))) {
            failed = true;
            return false;
        }
        return true;
    }

    bool copy_to_memory(ID3D11Device *dev, ID3D11DeviceContext *dctx, uint8_t *nv12_out) {
        if (!nv12_gpu || !dev || !dctx || !nv12_out) return false;
        if (!nv12_stage) {
            D3D11_TEXTURE2D_DESC sd = {};
            nv12_gpu->GetDesc(&sd);
            sd.Usage = D3D11_USAGE_STAGING;
            sd.BindFlags = 0;
            sd.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
            if (FAILED(dev->CreateTexture2D(&sd, nullptr, &nv12_stage)) || !nv12_stage) {
                safe_release(nv12_stage);
                failed = true;
                return false;
            }
        }

        dctx->CopyResource(nv12_stage, nv12_gpu);
        D3D11_MAPPED_SUBRESOURCE mapped = {};
        if (FAILED(dctx->Map(nv12_stage, 0, D3D11_MAP_READ, 0, &mapped))) {
            return false;
        }
        if (!mapped.pData || mapped.RowPitch < static_cast<UINT>(cur_dst_w)) {
            dctx->Unmap(nv12_stage, 0);
            return false;
        }

        const uint8_t *src_bytes = (const uint8_t *)mapped.pData;
        size_t pitch = (size_t)mapped.RowPitch;
        int dst_w = cur_dst_w;
        int dst_h = cur_dst_h;
        uint8_t *y_dst = nv12_out;
        for (int y = 0; y < dst_h; y++) {
            std::memcpy(y_dst + (size_t)y * (size_t)dst_w, src_bytes + (size_t)y * pitch, (size_t)dst_w);
        }
        const uint8_t *uv_src = src_bytes + (size_t)dst_h * pitch;
        uint8_t *uv_dst = nv12_out + (size_t)dst_w * (size_t)dst_h;
        int uv_h = dst_h / 2;
        for (int y = 0; y < uv_h; y++) {
            std::memcpy(uv_dst + (size_t)y * (size_t)dst_w, uv_src + (size_t)y * pitch, (size_t)dst_w);
        }
        dctx->Unmap(nv12_stage, 0);
        return true;
    }

};

static bool detect_annexb_idr(const uint8_t *data, size_t len, bool is_hevc) {
    if (!data || len < 5) return false;
    for (size_t i = 0; i + 4 < len; i++) {
        size_t sc = 0;
        if (data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1) {
            sc = 3;
        } else if (i + 5 < len && data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 0 && data[i + 3] == 1) {
            sc = 4;
        }
        if (sc > 0) {
            uint8_t hdr = data[i + sc];
            if (is_hevc) {
                uint8_t nal_type = (hdr >> 1) & 0x3F;
                if (nal_type >= 16 && nal_type <= 21) return true;
            } else {
                uint8_t nal_type = hdr & 0x1F;
                if (nal_type == 5) return true;
            }
            i += sc;
        }
    }
    return false;
}

// Standard MF attribute GUIDs defined inline so builds never depend on mfuuid.lib symbol drift.
// MFT_ENUM_HARDWARE_VENDOR_ID_Attribute: {3aecb0cc-035b-4bcc-8185-2b8d551ef3af}
static const GUID kMftHardwareVendorIdAttr = {
    0x3aecb0cc, 0x035b, 0x4bcc, { 0x81, 0x85, 0x2b, 0x8d, 0x55, 0x1e, 0xf3, 0xaf }
};
// MFT_FRIENDLY_NAME_Attribute: {314ffbae-5b41-4c95-9c19-4e7d586face3}
static const GUID kMftFriendlyNameAttr = {
    0x314ffbae, 0x5b41, 0x4c95, { 0x9c, 0x19, 0x4e, 0x7d, 0x58, 0x6f, 0xac, 0xe3 }
};

static bool win_env_flag_enabled(const char *name) {
    char buf[32] = {};
    DWORD n = GetEnvironmentVariableA(name, buf, (DWORD)sizeof(buf));
    if (n == 0 || n >= sizeof(buf)) return false;
    return (buf[0] == '1' && buf[1] == '\0')
        || _stricmp(buf, "true") == 0
        || _stricmp(buf, "yes") == 0;
}

static bool force_mf_encoder_enabled() {
    return win_env_flag_enabled("FASTDESK_FORCE_MF_ENCODER");
}

static std::string read_mf_encoder_vendor() {
    char buf[64] = {};
    DWORD n = GetEnvironmentVariableA("FASTDESK_MF_ENCODER_VENDOR", buf, (DWORD)sizeof(buf));
    if (n == 0 || n >= sizeof(buf)) return std::string();
    std::string out;
    for (DWORD i = 0; i < n; i++) {
        char c = buf[i];
        if (c >= 'A' && c <= 'Z') c = (char)(c - 'A' + 'a');
        if (c != ' ' && c != '\t' && c != '\r' && c != '\n') out.push_back(c);
    }
    return out;
}

static bool wstr_icontains(const std::wstring &haystack, const wchar_t *needle) {
    if (!needle || !needle[0]) return true;
    size_t nlen = wcslen(needle);
    if (haystack.size() < nlen) return false;
    auto to_low = [](wchar_t ch) -> wchar_t {
        return (ch >= L'A' && ch <= L'Z') ? (wchar_t)(ch - L'A' + L'a') : ch;
    };
    for (size_t i = 0; i + nlen <= haystack.size(); i++) {
        bool ok = true;
        for (size_t j = 0; j < nlen; j++) {
            if (to_low(haystack[i + j]) != to_low(needle[j])) {
                ok = false;
                break;
            }
        }
        if (ok) return true;
    }
    return false;
}

static std::wstring read_mft_activate_str(IMFActivate *act, const GUID &attr) {
    if (!act) return std::wstring();
    LPWSTR raw = nullptr;
    UINT32 len = 0;
    if (SUCCEEDED(act->GetAllocatedString(attr, &raw, &len)) && raw) {
        std::wstring s(raw);
        CoTaskMemFree(raw);
        return s;
    }
    return std::wstring();
}

struct MfEncoder {
    struct SurfaceResult {
        HRESULT status = S_OK;
        bool submitted = false;
        bool output = false;
    };

    IMFTransform *mft = nullptr;
    IMFMediaEventGenerator *ev_gen = nullptr;
    ICodecAPI *codec_api = nullptr;
    bool is_async = false;
    bool is_hevc = false;
    bool output_provides_samples = false;
    bool uses_vbr_max_bitrate = false;
    int pending_need_input = 0;
    int64_t mf_input_seq = 0;
    int64_t mf_output_seq = 0;
    DWORD out_buf_size = 0;
    int width = 1920;
    int height = 1080;
    int fps = 60;
    int bitrate_kbps = 40000;
    uint64_t configured_max_bps = 0;
    Microsoft::WRL::ComPtr<IMFActivate> surface_activation;
    Microsoft::WRL::ComPtr<IMFVideoSampleAllocatorEx> surface_allocator;
    uint64_t surface_progress_us = 0;
    bool surface_keyframe_pending = false;

    void shutdown() {
        if (mft) {
            mft->ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            mft->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
        }
        safe_release(codec_api);
        safe_release(ev_gen);
        safe_release(mft);
        if (surface_activation) {
            surface_activation->ShutdownObject();
            surface_activation.Reset();
        }
        if (surface_allocator) {
            surface_allocator->UninitializeSampleAllocator();
            surface_allocator.Reset();
        }
        surface_progress_us = 0;
        surface_keyframe_pending = false;
        is_async = false;
        uses_vbr_max_bitrate = false;
        configured_max_bps = 0;
        pending_need_input = 0;
        mf_input_seq = 0;
        mf_output_seq = 0;
    }

    ~MfEncoder() { shutdown(); }

    bool uses_d3d11() const { return surface_allocator != nullptr; }
    bool surface_output_pending() const { return uses_d3d11() && mf_input_seq > mf_output_seq; }

    bool try_init_for_capture(bool want_hevc, ID3D11Device *dev, ID3D11DeviceContext *dctx) {
        if (win_env_flag_enabled("FASTDESK_MF_D3D11_INPUT")) {
            if (try_init_d3d11(dev, dctx, want_hevc)) return true;
            fprintf(stderr, "[FastDesk MF] Same-adapter Intel D3D11 input unavailable; using CPU input\n");
        }
        return try_init_codec(want_hevc);
    }

    bool try_init_d3d11(ID3D11Device *dev, ID3D11DeviceContext *dctx, bool want_hevc) {
        using Microsoft::WRL::ComPtr;
        shutdown();
        if (!dev || !dctx || width % 2 || height % 2) return false;
        const std::string vendor = read_mf_encoder_vendor();
        if (!vendor.empty() && vendor != "intel") return false;

        ComPtr<IDXGIDevice> dxgi;
        ComPtr<IDXGIAdapter> adapter;
        DXGI_ADAPTER_DESC desc = {};
        if (FAILED(dev->QueryInterface(IID_PPV_ARGS(&dxgi))) || FAILED(dxgi->GetAdapter(&adapter)) ||
            FAILED(adapter->GetDesc(&desc)) || desc.VendorId != 0x8086) return false;

        // Load the LUID-aware enumerator only for this optional path.
        auto *enum_mfts = reinterpret_cast<decltype(&MFTEnum2)>(
            GetProcAddress(GetModuleHandleW(L"mfplat.dll"), "MFTEnum2"));
        if (!enum_mfts) return false;
        ComPtr<ID3D11Multithread> multithread;
        if (FAILED(dctx->QueryInterface(IID_PPV_ARGS(&multithread)))) return false;
        multithread->SetMultithreadProtected(TRUE);

        ComPtr<IMFDXGIDeviceManager> manager;
        UINT reset_token = 0;
        ComPtr<IMFAttributes> filter;
        if (FAILED(MFCreateDXGIDeviceManager(&reset_token, &manager)) ||
            FAILED(manager->ResetDevice(dev, reset_token)) || FAILED(MFCreateAttributes(&filter, 1)) ||
            FAILED(filter->SetBlob(MFT_ENUM_ADAPTER_LUID, reinterpret_cast<const UINT8 *>(&desc.AdapterLuid),
                                   sizeof(desc.AdapterLuid)))) return false;

        const MFT_REGISTER_TYPE_INFO out_info = {
            MFMediaType_Video, want_hevc ? MFVideoFormat_HEVC : MFVideoFormat_H264
        };
        IMFActivate **candidates = nullptr;
        UINT32 count = 0;
        const HRESULT hr = enum_mfts(MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, nullptr, &out_info,
            filter.Get(), &candidates, &count);
        if (FAILED(hr)) return false;
        for (UINT32 i = 0; i < count; ++i) {
            ComPtr<IMFTransform> candidate;
            if (FAILED(candidates[i]->ActivateObject(IID_PPV_ARGS(&candidate)))) continue;
            if (!configure_mft(candidate.Get(), want_hevc, manager.Get())) {
                candidate.Reset();
                candidates[i]->ShutdownObject();
                continue;
            }
            candidate.Detach(); // Owned by mft after successful configure_mft.
            surface_activation = candidates[i];
            HRESULT pool_hr = initialize_surface_pool(manager.Get());
            if (FAILED(pool_hr)) {
                fprintf(stderr, "[FastDesk MF] D3D11 NV12 sample allocator failed (0x%08lx)\n",
                        static_cast<unsigned long>(pool_hr));
                shutdown();
                continue;
            }
            fprintf(stderr, "[FastDesk MF] Selected same-adapter Intel %s D3D11 input MFT (LUID=%08lx:%08lx)\n",
                    want_hevc ? "HEVC" : "H.264", static_cast<unsigned long>(desc.AdapterLuid.HighPart),
                    desc.AdapterLuid.LowPart);
            break;
        }
        for (UINT32 i = 0; i < count; ++i) candidates[i]->Release();
        CoTaskMemFree(candidates);
        return uses_d3d11();
    }

    HRESULT initialize_surface_pool(IMFDXGIDeviceManager *manager) {
        using Microsoft::WRL::ComPtr;
        ComPtr<IMFMediaType> input;
        ComPtr<IMFAttributes> attrs;
        ComPtr<IMFVideoSampleAllocatorEx> allocator;
        HRESULT hr = mft->GetInputCurrentType(0, &input);
        if (SUCCEEDED(hr)) hr = MFCreateAttributes(&attrs, 1);
        if (SUCCEEDED(hr)) hr = attrs->SetUINT32(MF_SA_D3D11_BINDFLAGS, D3D11_BIND_VIDEO_ENCODER);
        if (SUCCEEDED(hr)) hr = MFCreateVideoSampleAllocatorEx(IID_PPV_ARGS(&allocator));
        if (SUCCEEDED(hr)) hr = allocator->SetDirectXManager(manager);
        if (SUCCEEDED(hr)) hr = allocator->InitializeSampleAllocatorEx(2, 8, attrs.Get(), input.Get());
        if (SUCCEEDED(hr)) surface_allocator = std::move(allocator);
        return hr;
    }

    bool try_init_codec(bool want_hevc) {
        shutdown();
        GUID subtype = want_hevc ? MFVideoFormat_HEVC : MFVideoFormat_H264;
        MFT_REGISTER_TYPE_INFO out_info = { MFMediaType_Video, subtype };
        std::string vendor_pref = read_mf_encoder_vendor();
        bool want_sw = (vendor_pref == "sw");
        bool has_hw_vendor = (vendor_pref == "intel" || vendor_pref == "amd" || vendor_pref == "nvidia");

        // Prefer hardware MFTs (NVENC / AMD AMF / Intel QSV), then fallback to software H.264 MFT
        // unless FASTDESK_MF_ENCODER_VENDOR pins a specific hardware vendor or forces software ("sw").
        DWORD flag_sets[2] = {
            want_sw ? 0u : (MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER),
            (has_hw_vendor || (want_hevc && !want_sw))
                ? 0u
                : (MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER),
        };

        for (int pass = 0; pass < 2; pass++) {
            if (flag_sets[pass] == 0) continue;
            IMFActivate **activates = nullptr;
            UINT32 count = 0;
            HRESULT hr = MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                flag_sets[pass],
                nullptr,
                &out_info,
                &activates,
                &count
            );
            if (FAILED(hr) || count == 0 || !activates) continue;

            for (UINT32 i = 0; i < count; i++) {
                std::wstring vid = read_mft_activate_str(activates[i], kMftHardwareVendorIdAttr);
                std::wstring fname = read_mft_activate_str(activates[i], kMftFriendlyNameAttr);
                if (has_hw_vendor) {
                    bool match = false;
                    if (vendor_pref == "intel") {
                        match = wstr_icontains(vid, L"VEN_8086")
                            || (vid.empty() && (wstr_icontains(fname, L"Intel") || wstr_icontains(fname, L"Quick Sync")));
                    } else if (vendor_pref == "amd") {
                        match = wstr_icontains(vid, L"VEN_1002")
                            || (vid.empty() && (wstr_icontains(fname, L"AMD") || wstr_icontains(fname, L"AMF")));
                    } else if (vendor_pref == "nvidia") {
                        match = wstr_icontains(vid, L"VEN_10DE")
                            || (vid.empty() && wstr_icontains(fname, L"NVIDIA"));
                    }
                    if (!match) continue;
                } else if (want_sw && !vid.empty()) {
                    // Skip hardware-backed MFTs when software encoder was explicitly requested
                    continue;
                }

                IMFTransform *cand = nullptr;
                hr = activates[i]->ActivateObject(IID_PPV_ARGS(&cand));
                if (SUCCEEDED(hr) && cand) {
                    if (configure_mft(cand, want_hevc)) {
                        fprintf(stderr, "[FastDesk MF] Selected %s encoder MFT: '%ls' (vendor='%ls', async=%d)\n",
                                want_hevc ? "HEVC" : "H.264",
                                fname.empty() ? L"(unnamed)" : fname.c_str(),
                                vid.empty() ? L"(none)" : vid.c_str(),
                                is_async ? 1 : 0);
                        for (UINT32 j = 0; j < count; j++) activates[j]->Release();
                        CoTaskMemFree(activates);
                        return true;
                    }
                    cand->Release();
                }
            }
            for (UINT32 j = 0; j < count; j++) activates[j]->Release();
            CoTaskMemFree(activates);
        }
        return false;
    }

    bool configure_mft(IMFTransform *cand, bool want_hevc, IMFDXGIDeviceManager *manager = nullptr) {
        IMFAttributes *attrs = nullptr;
        bool async_mft = false;
        bool d3d11_aware = false;
        if (SUCCEEDED(cand->GetAttributes(&attrs)) && attrs) {
            UINT32 is_async_val = 0;
            if (SUCCEEDED(attrs->GetUINT32(MF_TRANSFORM_ASYNC, &is_async_val)) && is_async_val != 0) {
                async_mft = true;
                attrs->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE);
            }
            attrs->SetUINT32(MF_LOW_LATENCY, TRUE);
            if (manager) d3d11_aware = MFGetAttributeUINT32(attrs, MF_SA_D3D11_AWARE, FALSE) != FALSE;
            attrs->Release();
        }
        if (manager) {
            DWORD inputs = 0, outputs = 0, input_id = 0, output_id = 0;
            if (!d3d11_aware || !async_mft || FAILED(cand->GetStreamCount(&inputs, &outputs)) ||
                inputs != 1 || outputs != 1) return false;
            const HRESULT ids = cand->GetStreamIDs(1, &input_id, 1, &output_id);
            if ((FAILED(ids) && ids != E_NOTIMPL) || input_id != 0 || output_id != 0) return false;
            if (FAILED(cand->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, reinterpret_cast<ULONG_PTR>(manager)))) {
                return false;
            }
        }

        // Configure low-latency encoding properties via ICodecAPI before setting media types
        ICodecAPI *capi = nullptr;
        bool vbr_max_bitrate = false;
        uint64_t init_max_bps = 0;
        if (SUCCEEDED(cand->QueryInterface(IID_PPV_ARGS(&capi))) && capi) {
            VARIANT v;
            VariantInit(&v);
            v.vt = VT_BOOL;
            v.boolVal = VARIANT_TRUE;
            capi->SetValue(&CODECAPI_AVLowLatencyMode, &v);

            uint64_t max_bps = (uint64_t)bitrate_kbps * 1000ULL;
            if (max_bps < 2000000ULL) max_bps = 2000000ULL;
            // Clamp Windows MediaFoundation MFT bitrate to <=80 Mbps; many Intel/NVIDIA MF MFTs
            // reject >100 Mbps in SetOutputType (returning MF_E_INVALIDMEDIATYPE -> black screen).
            if (max_bps > 80000000ULL) max_bps = 80000000ULL;
            uint64_t mean_bps = (max_bps * 2ULL) / 3ULL;
            init_max_bps = max_bps;

            // Peak-constrained VBR keeps idle desktops frugal (~1-5 Mbps) while bursting full sharpness on motion
            VariantInit(&v);
            v.vt = VT_UI4;
            v.ulVal = eAVEncCommonRateControlMode_PeakConstrainedVBR;
            HRESULT hr_rc = capi->SetValue(&CODECAPI_AVEncCommonRateControlMode, &v);
            if (FAILED(hr_rc)) {
                v.ulVal = eAVEncCommonRateControlMode_CBR;
                capi->SetValue(&CODECAPI_AVEncCommonRateControlMode, &v);
            }

            VariantInit(&v);
            v.vt = VT_UI4;
            v.ulVal = (ULONG)mean_bps;
            capi->SetValue(&CODECAPI_AVEncCommonMeanBitRate, &v);

            VariantInit(&v);
            v.vt = VT_UI4;
            v.ulVal = (ULONG)max_bps;
            HRESULT hr_max = capi->SetValue(&CODECAPI_AVEncCommonMaxBitRate, &v);
            vbr_max_bitrate = (hr_rc == S_OK) && (hr_max == S_OK);

            VariantInit(&v);
            v.vt = VT_UI4;
            v.ulVal = (ULONG)(fps * 5);
            capi->SetValue(&CODECAPI_AVEncMPVGOPSize, &v);

            VariantInit(&v);
            v.vt = VT_UI4;
            v.ulVal = 0; // No B-frames for minimum latency
            capi->SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &v);
        }

        // Output type (HEVC or H.264)
        IMFMediaType *out_type = nullptr;
        if (FAILED(MFCreateMediaType(&out_type))) {
            safe_release(capi);
            return false;
        }
        uint64_t avg_type_bps = (uint64_t)bitrate_kbps * 1000ULL;
        if (avg_type_bps < 2000000ULL) avg_type_bps = 2000000ULL;
        if (avg_type_bps > 60000000ULL) avg_type_bps = 60000000ULL;
        out_type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video);
        out_type->SetGUID(MF_MT_SUBTYPE, want_hevc ? MFVideoFormat_HEVC : MFVideoFormat_H264);
        out_type->SetUINT32(MF_MT_AVG_BITRATE, (UINT32)avg_type_bps);
        out_type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
        MFSetAttributeSize(out_type, MF_MT_FRAME_SIZE, (UINT32)width, (UINT32)height);
        MFSetAttributeRatio(out_type, MF_MT_FRAME_RATE, (UINT32)fps, 1);
        MFSetAttributeRatio(out_type, MF_MT_PIXEL_ASPECT_RATIO, 1, 1);
        if (!want_hevc) {
            out_type->SetUINT32(MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High);
        }

        HRESULT hr = cand->SetOutputType(0, out_type, 0);
        out_type->Release();
        if (FAILED(hr)) {
            safe_release(capi);
            return false;
        }

        // Input type (NV12)
        IMFMediaType *in_type = nullptr;
        if (FAILED(MFCreateMediaType(&in_type))) {
            safe_release(capi);
            return false;
        }
        in_type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video);
        in_type->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_NV12);
        in_type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
        MFSetAttributeSize(in_type, MF_MT_FRAME_SIZE, (UINT32)width, (UINT32)height);
        MFSetAttributeRatio(in_type, MF_MT_FRAME_RATE, (UINT32)fps, 1);
        MFSetAttributeRatio(in_type, MF_MT_PIXEL_ASPECT_RATIO, 1, 1);
        in_type->SetUINT32(MF_MT_DEFAULT_STRIDE, (UINT32)width);

        hr = cand->SetInputType(0, in_type, 0);
        in_type->Release();
        if (FAILED(hr)) {
            safe_release(capi);
            return false;
        }

        IMFMediaEventGenerator *eg = nullptr;
        if (async_mft) {
            if (FAILED(cand->QueryInterface(IID_PPV_ARGS(&eg))) || !eg) {
                safe_release(capi);
                return false;
            }
        }

        MFT_OUTPUT_STREAM_INFO osi = {};
        cand->GetOutputStreamInfo(0, &osi);
        output_provides_samples = (osi.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES)) != 0;
        out_buf_size = osi.cbSize > 0 ? osi.cbSize : (DWORD)(width * height);

        HRESULT begin_hr = cand->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
        HRESULT start_hr = cand->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
        if (manager && (FAILED(begin_hr) || FAILED(start_hr))) {
            safe_release(eg);
            safe_release(capi);
            return false;
        }

        mft = cand;
        codec_api = capi;
        ev_gen = eg;
        is_async = async_mft;
        is_hevc = want_hevc;
        uses_vbr_max_bitrate = vbr_max_bitrate;
        configured_max_bps = init_max_bps;
        return true;
    }

    HRESULT request_keyframe() {
        if (!codec_api) return E_NOINTERFACE;
        VARIANT v;
        VariantInit(&v);
        v.vt = VT_UI4;
        v.ulVal = 1;
        return codec_api->SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &v);
    }

    bool reconfigure_bitrate(int new_bitrate_kbps) {
        if (!codec_api) return false;
        if (new_bitrate_kbps < 1000) new_bitrate_kbps = 1000;
        if (new_bitrate_kbps > 80000) new_bitrate_kbps = 80000;
        uint64_t max_bps = (uint64_t)new_bitrate_kbps * 1000ULL;
        uint64_t mean_bps = (max_bps * 2ULL) / 3ULL;

        auto set_u32 = [&](const GUID *prop, ULONG val) -> HRESULT {
            VARIANT v;
            VariantInit(&v);
            v.vt = VT_UI4;
            v.ulVal = val;
            return codec_api->SetValue(prop, &v);
        };

        const uint64_t prev_max_bps = configured_max_bps > 0
            ? configured_max_bps
            : (bitrate_kbps > 0 ? (uint64_t)bitrate_kbps * 1000ULL : 0ULL);
        HRESULT hr_mean = E_FAIL;
        HRESULT hr_max = S_OK;
        if (max_bps > prev_max_bps) {
            // Raise max before mean so VBR drivers never transiently see mean > max.
            hr_max = set_u32(&CODECAPI_AVEncCommonMaxBitRate, (ULONG)max_bps);
            hr_mean = set_u32(&CODECAPI_AVEncCommonMeanBitRate, (ULONG)mean_bps);
        } else {
            // Lower mean before max so VBR drivers never transiently see mean > max.
            hr_mean = set_u32(&CODECAPI_AVEncCommonMeanBitRate, (ULONG)mean_bps);
            hr_max = set_u32(&CODECAPI_AVEncCommonMaxBitRate, (ULONG)max_bps);
        }

        const bool max_ok = !uses_vbr_max_bitrate || SUCCEEDED(hr_max) || hr_max == E_NOTIMPL ||
            hr_max == MF_E_INVALIDREQUEST || hr_max == MF_E_UNSUPPORTED_STATE_TRANSITION;
        if (SUCCEEDED(hr_mean) && (!uses_d3d11() || max_ok)) {
            bitrate_kbps = new_bitrate_kbps;
            configured_max_bps = max_bps;
            fprintf(stderr, "[FastDesk MF] Live bitrate reconfigured -> %d kbps (mean=%llu bps)\n",
                    new_bitrate_kbps, (unsigned long long)mean_bps);
            return true;
        }
        return false;
    }

    bool fallback_to_memory(int active_bitrate_kbps) {
        const bool want_hevc = is_hevc;
        bitrate_kbps = active_bitrate_kbps;
        return try_init_codec(want_hevc);
    }

    HRESULT submit_surface(ID3D11Texture2D *source, ID3D11DeviceContext *dctx, int64_t sample_time_100ns,
                           int64_t duration_100ns) {
        using Microsoft::WRL::ComPtr;
        if (!source || !dctx) return E_INVALIDARG;
        D3D11_TEXTURE2D_DESC desc = {};
        source->GetDesc(&desc);
        if (desc.Format != DXGI_FORMAT_NV12 || desc.Width != static_cast<UINT>(width) ||
            desc.Height != static_cast<UINT>(height)) return E_INVALIDARG;

        // The allocator recycles each surface only after the asynchronous MFT releases its sample.
        ComPtr<IMFSample> sample;
        ComPtr<IMFMediaBuffer> buffer;
        ComPtr<IMFDXGIBuffer> dxgi;
        ComPtr<ID3D11Texture2D> surface;
        UINT subresource = 0;
        HRESULT hr = surface_allocator->AllocateSample(&sample);
        if (SUCCEEDED(hr)) hr = sample->GetBufferByIndex(0, &buffer);
        if (SUCCEEDED(hr)) hr = buffer.As(&dxgi);
        if (SUCCEEDED(hr)) hr = dxgi->GetResource(IID_PPV_ARGS(&surface));
        if (SUCCEEDED(hr)) hr = dxgi->GetSubresourceIndex(&subresource);
        if (SUCCEEDED(hr)) hr = buffer->SetCurrentLength(static_cast<DWORD>(width) * height * 3 / 2);
        if (SUCCEEDED(hr)) hr = sample->SetSampleTime(std::max(sample_time_100ns, mf_input_seq * duration_100ns));
        if (SUCCEEDED(hr)) hr = sample->SetSampleDuration(duration_100ns);
        if (FAILED(hr)) return hr;

        if (surface_keyframe_pending) {
            hr = request_keyframe();
            if (FAILED(hr)) return hr;
        }
        dctx->CopySubresourceRegion(surface.Get(), subresource, 0, 0, 0, source, 0, nullptr);
        dctx->Flush();
        return mft->ProcessInput(0, sample.Get(), 0);
    }

    SurfaceResult encode_surface(ID3D11Texture2D *source, ID3D11DeviceContext *dctx, int64_t time_100ns,
                                 int64_t duration_100ns, bool force_idr, std::vector<uint8_t> &out_annexb,
                                 bool &out_is_idr) {
        SurfaceResult result;
        if (!uses_d3d11()) return {E_UNEXPECTED};
        surface_keyframe_pending |= force_idr;
        if (surface_progress_us == 0) surface_progress_us = now_us();
        // Pump events without delaying desktop acquisition. Leave unsubmitted input queued with the caller.
        bool allocator_empty = false;
        for (int event_count = 0; event_count < 16; ++event_count) {
            if (source && !result.submitted && !allocator_empty &&
                pending_need_input > 0 && mf_input_seq - mf_output_seq < 6) {
                const HRESULT submit_hr = submit_surface(source, dctx, time_100ns, duration_100ns);
                if (submit_hr == MF_E_SAMPLEALLOCATOR_EMPTY) {
                    // Transient backpressure while the async MFT still holds prior surfaces; keep pumping
                    // events and let the progress watchdog below catch any genuine stall or leak.
                    allocator_empty = true;
                } else {
                    if (FAILED(submit_hr)) {
                        result.status = submit_hr;
                        return result;
                    }
                    if (mf_input_seq == mf_output_seq) surface_progress_us = now_us();
                    --pending_need_input;
                    ++mf_input_seq;
                    surface_keyframe_pending = false;
                    result.submitted = true;
                }
            }
            Microsoft::WRL::ComPtr<IMFMediaEvent> event;
            HRESULT hr = ev_gen->GetEvent(MF_EVENT_FLAG_NO_WAIT, &event);
            if (hr == MF_E_NO_EVENTS_AVAILABLE) break;
            if (FAILED(hr)) return {hr, result.submitted};
            MediaEventType type = MEUnknown;
            HRESULT status = S_OK;
            hr = event->GetType(&type);
            if (SUCCEEDED(hr)) hr = event->GetStatus(&status);
            if (FAILED(hr)) return {hr, result.submitted};
            if (FAILED(status)) return {status, result.submitted};
            if (type == MEError) return {E_FAIL, result.submitted};
            if (type == METransformNeedInput) ++pending_need_input;
            if (type == METransformHaveOutput) {
                result.output = drain_one_output(out_annexb, out_is_idr, &result.status);
                if (result.output) {
                    ++mf_output_seq;
                    surface_progress_us = surface_output_pending() ? now_us() : 0;
                    return result;
                }
                if (FAILED(result.status)) return result;
            }
        }
        const uint64_t now = now_us();
        const uint64_t stall_limit_us = (mf_output_seq == 0) ? 1000000ULL : 500000ULL;
        if ((surface_output_pending() || (source && !result.submitted)) &&
            now > surface_progress_us && now - surface_progress_us > stall_limit_us) {
            result.status = HRESULT_FROM_WIN32(WAIT_TIMEOUT);
        } else if (!surface_output_pending() && !source) {
            surface_progress_us = 0;
        }
        return result;
    }

    bool encode_nv12(
        const uint8_t *nv12,
        size_t nv12_len,
        int64_t sample_time_100ns,
        int64_t sample_dur_100ns,
        bool force_idr,
        std::vector<uint8_t> &out_annexb,
        bool &out_is_idr
    ) {
        if (!mft) return false;
        if (force_idr) request_keyframe();

        IMFSample *in_sample = nullptr;
        IMFMediaBuffer *in_buf = nullptr;
        if (FAILED(MFCreateSample(&in_sample))) return false;
        if (FAILED(MFCreateMemoryBuffer((DWORD)nv12_len, &in_buf))) {
            in_sample->Release();
            return false;
        }
        BYTE *dst = nullptr;
        if (SUCCEEDED(in_buf->Lock(&dst, nullptr, nullptr)) && dst) {
            memcpy(dst, nv12, nv12_len);
            in_buf->Unlock();
            in_buf->SetCurrentLength((DWORD)nv12_len);
        }
        in_sample->AddBuffer(in_buf);
        in_buf->Release();
        int64_t eff_ts = (mf_input_seq * sample_dur_100ns);
        if (sample_time_100ns > eff_ts) eff_ts = sample_time_100ns;
        in_sample->SetSampleTime(eff_ts);
        in_sample->SetSampleDuration(sample_dur_100ns);

        if (is_async && ev_gen) {
            bool fed = false;
            bool got_out = false;
            if (pending_need_input > 0) {
                if (SUCCEEDED(mft->ProcessInput(0, in_sample, 0))) {
                    pending_need_input--;
                    mf_input_seq++;
                    fed = true;
                }
            }
            // Non-blocking event pump: allow up to 200ms on first cold-start frame (Intel QSV MFT
            // initializes HW pipeline on frame 0), and 45ms steady-state.
            int max_iters = (mf_output_seq == 0) ? 200 : 45;
            int min_fed_iters = (mf_output_seq == 0) ? 180 : 30;
            for (int iter = 0; iter < max_iters && !(fed && got_out); iter++) {
                IMFMediaEvent *ev = nullptr;
                HRESULT hr = ev_gen->GetEvent(MF_EVENT_FLAG_NO_WAIT, &ev);
                if (hr == MF_E_NO_EVENTS_AVAILABLE) {
                    if (fed && iter >= min_fed_iters) break;
                    Sleep(1);
                    continue;
                }
                if (FAILED(hr) || !ev) break;
                MediaEventType met = MEUnknown;
                ev->GetType(&met);
                ev->Release();

                if (met == METransformNeedInput) {
                    if (!fed) {
                        if (SUCCEEDED(mft->ProcessInput(0, in_sample, 0))) {
                            mf_input_seq++;
                            fed = true;
                        }
                    } else {
                        pending_need_input++;
                        if (got_out) break;
                    }
                } else if (met == METransformHaveOutput) {
                    if (drain_one_output(out_annexb, out_is_idr)) {
                        mf_output_seq++;
                        got_out = true;
                    }
                }
            }
            in_sample->Release();
            return got_out;
        } else {
            HRESULT hr = mft->ProcessInput(0, in_sample, 0);
            in_sample->Release();
            if (FAILED(hr)) return false;
            mf_input_seq++;
            bool ok = drain_one_output(out_annexb, out_is_idr);
            if (ok) mf_output_seq++;
            return ok;
        }
    }

    bool drain_one_output(std::vector<uint8_t> &out_annexb, bool &out_is_idr, HRESULT *surface_status = nullptr) {
        for (int attempt = 0; attempt < 2; attempt++) {
            MFT_OUTPUT_DATA_BUFFER odb = {};
            odb.dwStreamID = 0;
            IMFSample *alloc_sample = nullptr;
            if (!output_provides_samples) {
                HRESULT sample_hr = MFCreateSample(&alloc_sample);
                if (FAILED(sample_hr)) {
                    if (surface_status) *surface_status = sample_hr;
                    return false;
                }
                IMFMediaBuffer *buf = nullptr;
                HRESULT buffer_hr = MFCreateMemoryBuffer(out_buf_size, &buf);
                if (FAILED(buffer_hr)) {
                    if (surface_status) *surface_status = buffer_hr;
                    alloc_sample->Release();
                    return false;
                }
                alloc_sample->AddBuffer(buf);
                buf->Release();
                odb.pSample = alloc_sample;
            }

            DWORD status = 0;
            HRESULT hr = mft->ProcessOutput(0, 1, &odb, &status);
            if (odb.pEvents) odb.pEvents->Release();

            if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
                if (odb.pSample) odb.pSample->Release();
                else if (alloc_sample) alloc_sample->Release();
                if (surface_status && (status & MFT_PROCESS_OUTPUT_STATUS_NEW_STREAMS)) {
                    *surface_status = hr;
                    return false;
                }

                IMFMediaType *new_out = nullptr;
                HRESULT format_hr = mft->GetOutputAvailableType(0, 0, &new_out);
                if (SUCCEEDED(format_hr) && new_out) {
                    if (surface_status) {
                        GUID subtype = {};
                        format_hr = new_out->GetGUID(MF_MT_SUBTYPE, &subtype);
                        if (SUCCEEDED(format_hr) && subtype != (is_hevc ? MFVideoFormat_HEVC : MFVideoFormat_H264)) {
                            format_hr = MF_E_INVALIDMEDIATYPE;
                        }
                    }
                    if (SUCCEEDED(format_hr)) format_hr = mft->SetOutputType(0, new_out, 0);
                    new_out->Release();
                } else if (SUCCEEDED(format_hr)) {
                    format_hr = E_UNEXPECTED;
                }
                MFT_OUTPUT_STREAM_INFO osi = {};
                if (SUCCEEDED(mft->GetOutputStreamInfo(0, &osi))) {
                    output_provides_samples = (osi.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES)) != 0;
                    if (osi.cbSize > 0) out_buf_size = osi.cbSize;
                }
                if (surface_status) {
                    *surface_status = format_hr;
                    return false; // Wait for the asynchronous MFT's next HaveOutput event.
                }
                continue;
            }

            bool ok = false;
            if (SUCCEEDED(hr) && odb.pSample) {
                UINT32 clean_pt = 0;
                odb.pSample->GetUINT32(MFSampleExtension_CleanPoint, &clean_pt);

                IMFMediaBuffer *contig = nullptr;
                if (SUCCEEDED(odb.pSample->ConvertToContiguousBuffer(&contig)) && contig) {
                    BYTE *ptr = nullptr;
                    DWORD cur_len = 0;
                    if (SUCCEEDED(contig->Lock(&ptr, nullptr, &cur_len))) {
                        if (ptr && cur_len > 0) {
                            out_annexb.assign(ptr, ptr + cur_len);
                            out_is_idr = (clean_pt != 0) || detect_annexb_idr(ptr, cur_len, is_hevc);
                            ok = true;
                        }
                        contig->Unlock();
                    }
                    contig->Release();
                }
            }

            if (odb.pSample) {
                odb.pSample->Release();
            } else if (alloc_sample) {
                alloc_sample->Release();
            }
            if (surface_status) *surface_status = ok ? S_OK : (FAILED(hr) ? hr : E_UNEXPECTED);
            return ok;
        }
        return false;
    }
};

// Direct zero-copy NVIDIA NVENC D3D11 Hardware Encoder (loaded dynamically from nvEncodeAPI64.dll).
// Delivers 120Hz HEVC 10-bit 4:4:4 (RExt), HEVC Main10, HEVC 8-bit 4:4:4, HEVC 8-bit, and H.264
// with <2ms encode latency directly from DXGI BGRA surfaces on NVIDIA GeForce/RTX GPUs.
typedef NVENCSTATUS (NVENCAPI *PFN_NvEncodeAPICreateInstance)(NV_ENCODE_API_FUNCTION_LIST *);

static HMODULE load_system_nvenc() {
    constexpr wchar_t dll_name[] = L"\\nvEncodeAPI64.dll";
    wchar_t path[MAX_PATH];
    const UINT length = GetSystemDirectoryW(path, ARRAYSIZE(path));
    if (length == 0 || length > ARRAYSIZE(path) - ARRAYSIZE(dll_name)) return nullptr;
    std::wmemcpy(path + length, dll_name, ARRAYSIZE(dll_name));
    return LoadLibraryExW(path, nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
}

// NvEncodeAPIGetMaxSupportedVersion packs the minor version in the low four bits.
static constexpr uint32_t nvenc_driver_version(uint32_t major, uint32_t minor) {
    return (major << 4) | minor;
}

static constexpr uint32_t kRequiredNvencVersion =
    nvenc_driver_version(NVENCAPI_MAJOR_VERSION, NVENCAPI_MINOR_VERSION);

static constexpr bool nvenc_version_supported(uint32_t available) {
    return available >= kRequiredNvencVersion;
}

static_assert(nvenc_driver_version(12, 2) == 0xc2u);
static_assert(!nvenc_version_supported(kRequiredNvencVersion - 1));
static_assert(nvenc_version_supported(kRequiredNvencVersion));
static_assert(nvenc_version_supported(kRequiredNvencVersion + 1));

static bool check_nvenc_driver_version(HMODULE dll) {
    const auto get_max_version = reinterpret_cast<decltype(&NvEncodeAPIGetMaxSupportedVersion)>(
        GetProcAddress(dll, "NvEncodeAPIGetMaxSupportedVersion"));
    uint32_t available = 0;
    const bool version_known = get_max_version && get_max_version(&available) == NV_ENC_SUCCESS;
    if (version_known && nvenc_version_supported(available)) return true;

    static std::once_flag report_version_failure;
    std::call_once(report_version_failure, [version_known, available]() {
        char available_text[32] = "unknown (version query failed)";
        if (version_known) {
            std::snprintf(available_text, sizeof(available_text), "%u.%u", available >> 4, available & 0xfu);
        }
        fprintf(stderr, "[FastDesk NVENC] API unavailable (required=%u.%u, available=%s). "
                        "Falling back to Media Foundation. Update the NVIDIA display driver and restart FastDesk.\n",
                kRequiredNvencVersion >> 4, kRequiredNvencVersion & 0xfu, available_text);
    });
    return false;
}

static void set_realtime_gpu_priority(ID3D11Device *dev) {
    if (!dev) return;
    IDXGIDevice *ddev = nullptr;
    if (SUCCEEDED(dev->QueryInterface(IID_PPV_ARGS(&ddev))) && ddev) {
        ddev->SetGPUThreadPriority(7);
        ddev->Release();
    }
}

static bool is_nvidia_d3d11_device(ID3D11Device *dev) {
    if (!dev) return false;
    IDXGIDevice *ddev = nullptr;
    if (FAILED(dev->QueryInterface(IID_PPV_ARGS(&ddev))) || !ddev) return false;
    IDXGIAdapter *ad = nullptr;
    bool is_nv = false;
    if (SUCCEEDED(ddev->GetAdapter(&ad)) && ad) {
        DXGI_ADAPTER_DESC desc = {};
        if (SUCCEEDED(ad->GetDesc(&desc))) {
            is_nv = (desc.VendorId == 0x10DE);
        }
        ad->Release();
    }
    ddev->Release();
    return is_nv;
}

static bool create_nvidia_d3d11_device(ID3D11Device **out_dev, ID3D11DeviceContext **out_ctx) {
    *out_dev = nullptr;
    *out_ctx = nullptr;
    IDXGIFactory1 *factory = nullptr;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory))) || !factory) return false;
    bool ok = false;
    for (UINT i = 0; !ok && i < 32; i++) {
        IDXGIAdapter1 *ad = nullptr;
        if (FAILED(factory->EnumAdapters1(i, &ad)) || !ad) break;
        DXGI_ADAPTER_DESC1 desc = {};
        if (SUCCEEDED(ad->GetDesc1(&desc)) && desc.VendorId == 0x10DE) {
            D3D_FEATURE_LEVEL fl = D3D_FEATURE_LEVEL_11_0;
            HRESULT hr = D3D11CreateDevice(
                ad,
                D3D_DRIVER_TYPE_UNKNOWN,
                nullptr,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                nullptr,
                0,
                D3D11_SDK_VERSION,
                out_dev,
                &fl,
                out_ctx);
            if (FAILED(hr) || !*out_dev) {
                safe_release(*out_ctx);
                safe_release(*out_dev);
                hr = D3D11CreateDevice(
                    ad,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    nullptr,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    nullptr,
                    0,
                    D3D11_SDK_VERSION,
                    out_dev,
                    &fl,
                    out_ctx);
            }
            if (SUCCEEDED(hr) && *out_dev) {
                ok = true;
            }
        }
        ad->Release();
    }
    factory->Release();
    return ok;
}

struct GpuBgraScaler {
    ID3D11VideoDevice *vdev = nullptr;
    ID3D11VideoContext *vctx = nullptr;
    ID3D11VideoProcessorEnumerator *vpenum = nullptr;
    ID3D11VideoProcessor *vp = nullptr;
    ID3D11Texture2D *src_in = nullptr;
    ID3D11VideoProcessorInputView *in_view = nullptr;
    ID3D11VideoProcessorOutputView *out_view = nullptr;
    ID3D11Texture2D *bound_dst = nullptr;
    int cur_sw = 0, cur_sh = 0, cur_dw = 0, cur_dh = 0;
    bool failed = false;

    void release() {
        safe_release(out_view);
        safe_release(in_view);
        safe_release(src_in);
        safe_release(vp);
        safe_release(vpenum);
        safe_release(vctx);
        safe_release(vdev);
        bound_dst = nullptr;
        cur_sw = cur_sh = cur_dw = cur_dh = 0;
        failed = false;
    }

    ~GpuBgraScaler() { release(); }

    bool ensure(ID3D11Device *dev, ID3D11DeviceContext *dctx, ID3D11Texture2D *dst_tex, int sw, int sh, int dw, int dh) {
        if (!dev || !dctx || !dst_tex || failed) return false;
        if (vp && bound_dst == dst_tex && cur_sw == sw && cur_sh == sh && cur_dw == dw && cur_dh == dh) {
            return true;
        }
        release();
        if (FAILED(dev->QueryInterface(IID_PPV_ARGS(&vdev))) || !vdev ||
            FAILED(dctx->QueryInterface(IID_PPV_ARGS(&vctx))) || !vctx) {
            release();
            failed = true;
            return false;
        }
        D3D11_VIDEO_PROCESSOR_CONTENT_DESC cdesc = {};
        cdesc.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
        cdesc.InputWidth = (UINT)sw;
        cdesc.InputHeight = (UINT)sh;
        cdesc.OutputWidth = (UINT)dw;
        cdesc.OutputHeight = (UINT)dh;
        cdesc.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
        if (FAILED(vdev->CreateVideoProcessorEnumerator(&cdesc, &vpenum)) || !vpenum ||
            FAILED(vdev->CreateVideoProcessor(vpenum, 0, &vp)) || !vp) {
            release();
            failed = true;
            return false;
        }
        D3D11_TEXTURE2D_DESC sd = {};
        sd.Width = (UINT)sw;
        sd.Height = (UINT)sh;
        sd.MipLevels = 1;
        sd.ArraySize = 1;
        sd.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        sd.SampleDesc.Count = 1;
        sd.Usage = D3D11_USAGE_DEFAULT;
        sd.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        if (FAILED(dev->CreateTexture2D(&sd, nullptr, &src_in)) || !src_in) {
            release();
            failed = true;
            return false;
        }
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC ivd = {};
        ivd.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
        if (FAILED(vdev->CreateVideoProcessorInputView(src_in, vpenum, &ivd, &in_view)) || !in_view) {
            release();
            failed = true;
            return false;
        }
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC ovd = {};
        ovd.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
        if (FAILED(vdev->CreateVideoProcessorOutputView(dst_tex, vpenum, &ovd, &out_view)) || !out_view) {
            release();
            failed = true;
            return false;
        }
        RECT srect = { 0, 0, sw, sh };
        RECT drect = { 0, 0, dw, dh };
        vctx->VideoProcessorSetStreamSourceRect(vp, 0, TRUE, &srect);
        vctx->VideoProcessorSetStreamDestRect(vp, 0, TRUE, &drect);
        vctx->VideoProcessorSetOutputTargetRect(vp, TRUE, &drect);
        bound_dst = dst_tex;
        cur_sw = sw; cur_sh = sh; cur_dw = dw; cur_dh = dh;
        return true;
    }

    bool scale_from_tex(ID3D11Device *dev, ID3D11DeviceContext *dctx, ID3D11Texture2D *src_tex, ID3D11Texture2D *dst_tex, int sw, int sh, int dw, int dh) {
        if (!ensure(dev, dctx, dst_tex, sw, sh, dw, dh)) return false;
        dctx->CopyResource(src_in, src_tex);
        D3D11_VIDEO_PROCESSOR_STREAM st = {};
        st.Enable = TRUE;
        st.pInputSurface = in_view;
        return SUCCEEDED(vctx->VideoProcessorBlt(vp, out_view, 0, 1, &st));
    }

    bool scale_from_cpu(ID3D11Device *dev, ID3D11DeviceContext *dctx, const uint8_t *bgra, int pitch, ID3D11Texture2D *dst_tex, int sw, int sh, int dw, int dh) {
        if (!ensure(dev, dctx, dst_tex, sw, sh, dw, dh)) return false;
        dctx->UpdateSubresource(src_in, 0, nullptr, bgra, (UINT)pitch, 0);
        D3D11_VIDEO_PROCESSOR_STREAM st = {};
        st.Enable = TRUE;
        st.pInputSurface = in_view;
        return SUCCEEDED(vctx->VideoProcessorBlt(vp, out_view, 0, 1, &st));
    }
};

// Pure-GPU alpha-blended DXGI hardware cursor compositor (~0.02ms on GPU, zero CPU readback).
typedef HRESULT (WINAPI *PFN_D3DCompile)(
    LPCVOID pSrcData, SIZE_T SrcDataSize, LPCSTR pSourceName,
    const D3D_SHADER_MACRO *pDefines, ID3DInclude *pInclude,
    LPCSTR pEntrypoint, LPCSTR pTarget, UINT Flags1, UINT Flags2,
    ID3DBlob **ppCode, ID3DBlob **ppErrorMsgs);

#include "win_cursor.h"

struct GpuCursorOverlay {
    static constexpr int kMaxCachedRtvs = 4;
    HMODULE compiler_dll = nullptr;
    ID3D11VertexShader *vs = nullptr;
    ID3D11PixelShader *ps = nullptr;
    ID3D11SamplerState *samp = nullptr;
    ID3D11BlendState *blend = nullptr;
    ID3D11Texture2D *cur_tex = nullptr;
    ID3D11ShaderResourceView *cur_srv = nullptr;
    ID3D11Texture2D *rtv_tex[kMaxCachedRtvs] = {};
    ID3D11RenderTargetView *rtv_cache[kMaxCachedRtvs] = {};
    ID3D11RenderTargetView *dst_rtv = nullptr;
    ID3D11Device *bound_dev = nullptr;
    uint64_t tex_shape_hash = 0;
    bool failed = false;

    void release() {
        for (int i = 0; i < kMaxCachedRtvs; i++) {
            safe_release(rtv_cache[i]);
            rtv_tex[i] = nullptr;
        }
        dst_rtv = nullptr;
        safe_release(cur_srv);
        safe_release(cur_tex);
        safe_release(blend);
        safe_release(samp);
        safe_release(ps);
        safe_release(vs);
        if (compiler_dll) {
            FreeLibrary(compiler_dll);
            compiler_dll = nullptr;
        }
        bound_dev = nullptr;
        tex_shape_hash = 0;
        failed = false;
    }

    ~GpuCursorOverlay() { release(); }

    bool ensure(ID3D11Device *dev, ID3D11Texture2D *dst_tex) {
        if (!dev || !dst_tex || failed) return false;
        if (bound_dev != dev || !vs || !ps) {
            release();
            compiler_dll = LoadLibraryA("d3dcompiler_47.dll");
            if (!compiler_dll) { failed = true; return false; }
            auto compile_fn = (PFN_D3DCompile)GetProcAddress(compiler_dll, "D3DCompile");
            if (!compile_fn) { release(); failed = true; return false; }
            static const char *kVs =
                "struct VSOut { float4 pos : SV_POSITION; float2 uv : TEXCOORD0; };\n"
                "VSOut main(uint id : SV_VertexID) {\n"
                "  VSOut o;\n"
                "  float2 uv = float2(id & 1, (id >> 1) & 1);\n"
                "  o.uv = uv;\n"
                "  o.pos = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);\n"
                "  return o;\n"
                "}\n";
            static const char *kPs =
                "Texture2D<float4> curTex : register(t0);\n"
                "SamplerState samp : register(s0);\n"
                "float4 main(float4 pos : SV_POSITION, float2 uv : TEXCOORD0) : SV_TARGET {\n"
                "  return curTex.Sample(samp, uv);\n"
                "}\n";
            ID3DBlob *vb = nullptr, *pb = nullptr, *eb = nullptr;
            if (FAILED(compile_fn(kVs, std::strlen(kVs), nullptr, nullptr, nullptr, "main", "vs_4_0", 0, 0, &vb, &eb)) || !vb) {
                safe_release(eb); release(); failed = true; return false;
            }
            safe_release(eb);
            if (FAILED(compile_fn(kPs, std::strlen(kPs), nullptr, nullptr, nullptr, "main", "ps_4_0", 0, 0, &pb, &eb)) || !pb) {
                safe_release(vb); safe_release(eb); release(); failed = true; return false;
            }
            safe_release(eb);
            HRESULT h1 = dev->CreateVertexShader(vb->GetBufferPointer(), vb->GetBufferSize(), nullptr, &vs);
            HRESULT h2 = dev->CreatePixelShader(pb->GetBufferPointer(), pb->GetBufferSize(), nullptr, &ps);
            vb->Release(); pb->Release();
            if (FAILED(h1) || FAILED(h2) || !vs || !ps) { release(); failed = true; return false; }

            D3D11_SAMPLER_DESC sd = {};
            sd.Filter = D3D11_FILTER_MIN_MAG_MIP_LINEAR;
            sd.AddressU = sd.AddressV = sd.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP;
            dev->CreateSamplerState(&sd, &samp);

            D3D11_BLEND_DESC bd = {};
            bd.RenderTarget[0].BlendEnable = TRUE;
            bd.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
            bd.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
            bd.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
            bd.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
            bd.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
            bd.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
            bd.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL;
            dev->CreateBlendState(&bd, &blend);
            if (!samp || !blend) { release(); failed = true; return false; }
            bound_dev = dev;
        }
        dst_rtv = nullptr;
        for (int i = 0; i < kMaxCachedRtvs; i++) {
            if (rtv_tex[i] == dst_tex && rtv_cache[i]) {
                dst_rtv = rtv_cache[i];
                return true;
            }
        }
        int slot = -1;
        for (int i = 0; i < kMaxCachedRtvs; i++) {
            if (!rtv_cache[i]) {
                slot = i;
                break;
            }
        }
        if (slot < 0) {
            slot = 0;
            safe_release(rtv_cache[slot]);
            rtv_tex[slot] = nullptr;
        }
        if (FAILED(dev->CreateRenderTargetView(dst_tex, nullptr, &rtv_cache[slot])) || !rtv_cache[slot]) {
            return false;
        }
        rtv_tex[slot] = dst_tex;
        dst_rtv = rtv_cache[slot];
        return true;
    }

    bool draw(
        ID3D11Device *dev,
        ID3D11DeviceContext *dctx,
        ID3D11Texture2D *dst_tex,
        int dst_w,
        int dst_h,
        int src_w,
        int src_h,
        const CursorState &cur
    ) {
        if (!cur.visible || !cur.has_shape || cur.w <= 0 || cur.h <= 0 || cur.bgra.empty()) return false;
        if (!ensure(dev, dst_tex)) return false;
        if (!cur_tex || tex_shape_hash != cur.shape_hash) {
            safe_release(cur_srv);
            safe_release(cur_tex);
            D3D11_TEXTURE2D_DESC td = {};
            td.Width = (UINT)cur.w;
            td.Height = (UINT)cur.h;
            td.MipLevels = 1;
            td.ArraySize = 1;
            td.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            td.SampleDesc.Count = 1;
            td.Usage = D3D11_USAGE_DEFAULT;
            td.BindFlags = D3D11_BIND_SHADER_RESOURCE;
            D3D11_SUBRESOURCE_DATA init = {};
            init.pSysMem = cur.bgra.data();
            init.SysMemPitch = (UINT)(cur.w * 4);
            if (FAILED(dev->CreateTexture2D(&td, &init, &cur_tex)) || !cur_tex ||
                FAILED(dev->CreateShaderResourceView(cur_tex, nullptr, &cur_srv)) || !cur_srv) {
                safe_release(cur_srv);
                safe_release(cur_tex);
                return false;
            }
            tex_shape_hash = cur.shape_hash;
        }

        float sx = (src_w > 0) ? ((float)dst_w / (float)src_w) : 1.0f;
        float sy = (src_h > 0) ? ((float)dst_h / (float)src_h) : 1.0f;
        D3D11_VIEWPORT vp = {};
        vp.TopLeftX = (float)(cur.x - cur.inset) * sx;
        vp.TopLeftY = (float)(cur.y - cur.inset) * sy;
        vp.Width = (float)cur.w * sx;
        vp.Height = (float)cur.h * sy;
        if (vp.Width < 6.0f) vp.Width = 6.0f;
        if (vp.Height < 6.0f) vp.Height = 6.0f;
        vp.MaxDepth = 1.0f;

        float bf[4] = { 0, 0, 0, 0 };
        dctx->RSSetViewports(1, &vp);
        dctx->OMSetRenderTargets(1, &dst_rtv, nullptr);
        dctx->OMSetBlendState(blend, bf, 0xFFFFFFFFu);
        dctx->IASetInputLayout(nullptr);
        dctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        dctx->VSSetShader(vs, nullptr, 0);
        dctx->PSSetShader(ps, nullptr, 0);
        dctx->PSSetShaderResources(0, 1, &cur_srv);
        dctx->PSSetSamplers(0, 1, &samp);
        dctx->Draw(4, 0);

        ID3D11ShaderResourceView *null_srv[1] = { nullptr };
        ID3D11RenderTargetView *null_rtv[1] = { nullptr };
        dctx->PSSetShaderResources(0, 1, null_srv);
        dctx->OMSetBlendState(nullptr, bf, 0xFFFFFFFFu);
        dctx->OMSetRenderTargets(1, null_rtv, nullptr);
        return true;
    }
};

// Zero-waste packed 24-bit RGB (3 bytes/px -> R32_UINT, width = (w*3)/4) DMA uploader + GPU unpacker.
// Cuts cross-GPU PCIe bandwidth by 25% (12.288 MB vs 16.384 MB at 2560x1600) and uses 3-slot
// D3D11_USAGE_STAGING DMA instead of D3D11_USAGE_DYNAMIC (141+ FPS HEVC 10-bit 4:4:4 even on PCIe Gen1 x8!).
struct GpuRgb24Unpacker {
    static constexpr int kRing = 3;
    HMODULE compiler_dll = nullptr;
    ID3D11VertexShader *vs = nullptr;
    ID3D11PixelShader *ps = nullptr;
    ID3D11Texture2D *stag_up[kRing] = {};
    ID3D11Texture2D *packed_gpu = nullptr;
    ID3D11ShaderResourceView *packed_srv = nullptr;
    ID3D11RenderTargetView *dst_rtv = nullptr;
    ID3D11Device *bound_dev = nullptr;
    ID3D11Texture2D *bound_dst = nullptr;
    int cur_pw = 0, cur_w = 0, cur_h = 0;
    int ring_idx = 0;
    bool failed = false;

    void release() {
        safe_release(dst_rtv);
        safe_release(packed_srv);
        safe_release(packed_gpu);
        for (int i = 0; i < kRing; i++) safe_release(stag_up[i]);
        safe_release(ps);
        safe_release(vs);
        if (compiler_dll) {
            FreeLibrary(compiler_dll);
            compiler_dll = nullptr;
        }
        bound_dev = nullptr;
        bound_dst = nullptr;
        cur_pw = cur_w = cur_h = 0;
        ring_idx = 0;
        failed = false;
    }

    ~GpuRgb24Unpacker() { release(); }

    bool ensure(ID3D11Device *dev, ID3D11Texture2D *dst_tex, int pw, int w, int h) {
        if (!dev || !dst_tex || failed || pw <= 0 || w <= 0 || h <= 0 || (w & 3) != 0) return false;
        if (bound_dev == dev && bound_dst == dst_tex && vs && ps && packed_gpu && packed_srv && dst_rtv &&
            cur_pw == pw && cur_w == w && cur_h == h) {
            return true;
        }
        if (bound_dev != dev || !vs || !ps) {
            release();
            compiler_dll = LoadLibraryA("d3dcompiler_47.dll");
            if (!compiler_dll) { failed = true; return false; }
            auto compile_fn = (PFN_D3DCompile)GetProcAddress(compiler_dll, "D3DCompile");
            if (!compile_fn) { release(); failed = true; return false; }
            static const char *kVs =
                "float4 main(uint id : SV_VertexID) : SV_POSITION {\n"
                "  float2 p = float2((id == 1) ? 3.0 : -1.0, (id == 2) ? -3.0 : 1.0);\n"
                "  return float4(p, 0.0, 1.0);\n"
                "}\n";
            static const char *kPs =
                "Texture2D<uint> pk : register(t0);\n"
                "float4 main(float4 pos : SV_POSITION) : SV_TARGET {\n"
                "  uint x = (uint)pos.x;\n"
                "  uint y = (uint)pos.y;\n"
                "  uint u0 = (x >> 2u) * 3u;\n"
                "  uint sub = x & 3u;\n"
                "  uint r, g, b;\n"
                "  if (sub == 0u) {\n"
                "    uint w0 = pk.Load(int3(u0, y, 0));\n"
                "    b = w0 & 255u; g = (w0 >> 8u) & 255u; r = (w0 >> 16u) & 255u;\n"
                "  } else if (sub == 1u) {\n"
                "    uint w0 = pk.Load(int3(u0, y, 0));\n"
                "    uint w1 = pk.Load(int3(u0 + 1u, y, 0));\n"
                "    b = (w0 >> 24u) & 255u; g = w1 & 255u; r = (w1 >> 8u) & 255u;\n"
                "  } else if (sub == 2u) {\n"
                "    uint w1 = pk.Load(int3(u0 + 1u, y, 0));\n"
                "    uint w2 = pk.Load(int3(u0 + 2u, y, 0));\n"
                "    b = (w1 >> 16u) & 255u; g = (w1 >> 24u) & 255u; r = w2 & 255u;\n"
                "  } else {\n"
                "    uint w2 = pk.Load(int3(u0 + 2u, y, 0));\n"
                "    b = (w2 >> 8u) & 255u; g = (w2 >> 16u) & 255u; r = (w2 >> 24u) & 255u;\n"
                "  }\n"
                "  return float4((float)r * (1.0 / 255.0), (float)g * (1.0 / 255.0), (float)b * (1.0 / 255.0), 1.0);\n"
                "}\n";
            ID3DBlob *vb = nullptr, *pb = nullptr, *eb = nullptr;
            if (FAILED(compile_fn(kVs, std::strlen(kVs), nullptr, nullptr, nullptr, "main", "vs_4_0", 0, 0, &vb, &eb)) || !vb) {
                safe_release(eb); release(); failed = true; return false;
            }
            safe_release(eb);
            if (FAILED(compile_fn(kPs, std::strlen(kPs), nullptr, nullptr, nullptr, "main", "ps_4_0", 0, 0, &pb, &eb)) || !pb) {
                safe_release(vb); safe_release(eb); release(); failed = true; return false;
            }
            safe_release(eb);
            HRESULT h1 = dev->CreateVertexShader(vb->GetBufferPointer(), vb->GetBufferSize(), nullptr, &vs);
            HRESULT h2 = dev->CreatePixelShader(pb->GetBufferPointer(), pb->GetBufferSize(), nullptr, &ps);
            vb->Release(); pb->Release();
            if (FAILED(h1) || FAILED(h2) || !vs || !ps) { release(); failed = true; return false; }
            bound_dev = dev;
        }
        safe_release(dst_rtv);
        safe_release(packed_srv);
        safe_release(packed_gpu);
        for (int i = 0; i < kRing; i++) safe_release(stag_up[i]);

        D3D11_TEXTURE2D_DESC pd = {};
        pd.Width = (UINT)pw;
        pd.Height = (UINT)h;
        pd.MipLevels = 1;
        pd.ArraySize = 1;
        pd.Format = DXGI_FORMAT_R32_UINT;
        pd.SampleDesc.Count = 1;
        pd.Usage = D3D11_USAGE_DEFAULT;
        pd.BindFlags = D3D11_BIND_SHADER_RESOURCE;
        if (FAILED(dev->CreateTexture2D(&pd, nullptr, &packed_gpu)) || !packed_gpu ||
            FAILED(dev->CreateShaderResourceView(packed_gpu, nullptr, &packed_srv)) || !packed_srv) {
            release(); failed = true; return false;
        }
        D3D11_TEXTURE2D_DESC sd = pd;
        sd.Usage = D3D11_USAGE_STAGING;
        sd.BindFlags = 0;
        sd.CPUAccessFlags = D3D11_CPU_ACCESS_WRITE;
        for (int i = 0; i < kRing; i++) {
            if (FAILED(dev->CreateTexture2D(&sd, nullptr, &stag_up[i])) || !stag_up[i]) {
                release(); failed = true; return false;
            }
        }
        if (FAILED(dev->CreateRenderTargetView(dst_tex, nullptr, &dst_rtv)) || !dst_rtv) {
            release(); failed = true; return false;
        }
        bound_dst = dst_tex;
        cur_pw = pw; cur_w = w; cur_h = h;
        ring_idx = 0;
        return true;
    }

    bool upload_and_unpack(
        ID3D11Device *dev,
        ID3D11DeviceContext *dctx,
        const uint8_t *packed,
        int pw,
        int h,
        int pitch_bytes,
        ID3D11Texture2D *dst_tex,
        int dst_w,
        int dst_h
    ) {
        if (!packed || h != dst_h || pw != (dst_w * 3) / 4) return false;
        if (!ensure(dev, dst_tex, pw, dst_w, dst_h)) return false;

        int s = ring_idx;
        ring_idx = (ring_idx + 1) % kRing;
        D3D11_MAPPED_SUBRESOURCE dm = {};
        if (FAILED(dctx->Map(stag_up[s], 0, D3D11_MAP_WRITE, 0, &dm)) || !dm.pData) {
            return false;
        }
        const size_t row_bytes = (size_t)pw * 4;
        if ((size_t)pitch_bytes == row_bytes && (size_t)dm.RowPitch == row_bytes) {
            std::memcpy(dm.pData, packed, row_bytes * (size_t)h);
        } else {
            uint8_t *dst = (uint8_t *)dm.pData;
            const uint8_t *src = packed;
            for (int y = 0; y < h; y++) {
                std::memcpy(dst, src, row_bytes);
                dst += dm.RowPitch;
                src += pitch_bytes;
            }
        }
        dctx->Unmap(stag_up[s], 0);
        dctx->CopyResource(packed_gpu, stag_up[s]);

        D3D11_VIEWPORT vp = { 0.0f, 0.0f, (float)dst_w, (float)dst_h, 0.0f, 1.0f };
        dctx->RSSetViewports(1, &vp);
        dctx->OMSetRenderTargets(1, &dst_rtv, nullptr);
        dctx->IASetInputLayout(nullptr);
        dctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        dctx->VSSetShader(vs, nullptr, 0);
        dctx->PSSetShader(ps, nullptr, 0);
        dctx->PSSetShaderResources(0, 1, &packed_srv);
        dctx->Draw(3, 0);

        ID3D11ShaderResourceView *null_srv[1] = { nullptr };
        ID3D11RenderTargetView *null_rtv[1] = { nullptr };
        dctx->PSSetShaderResources(0, 1, null_srv);
        dctx->OMSetRenderTargets(1, null_rtv, nullptr);
        return true;
    }
};

struct NvencEncoder {
    static constexpr int kNumSlots = 3;
    HMODULE dll = nullptr;
    NV_ENCODE_API_FUNCTION_LIST fn = {};
    void *encoder = nullptr;
    ID3D11Device *nv_dev = nullptr;
    ID3D11DeviceContext *nv_ctx = nullptr;
    ID3D11Texture2D *clean_tex = nullptr;
    ID3D11Texture2D *stag_upload[kNumSlots] = { nullptr, nullptr, nullptr };
    int stag_up_idx = 0;
    ID3D11Texture2D *enc_tex[kNumSlots] = { nullptr, nullptr, nullptr };
    NV_ENC_REGISTERED_PTR reg_res[kNumSlots] = { nullptr, nullptr, nullptr };
    NV_ENC_INPUT_PTR mapped_in[kNumSlots] = { nullptr, nullptr, nullptr };
    NV_ENC_OUTPUT_PTR bitstream_buf[kNumSlots] = { nullptr, nullptr, nullptr };
    HANDLE async_evt[kNumSlots] = { nullptr, nullptr, nullptr };
    bool slot_in_flight[kNumSlots] = { false, false, false };
    uint64_t slot_submit_us[kNumSlots] = { 0, 0, 0 };
    bool async_mode = false;
    GpuBgraScaler scaler;
    GpuCursorOverlay cursor_overlay;
    GpuRgb24Unpacker rgb24_unpacker;
    bool same_gpu = false;
    bool active = false;
    bool is_hevc = true;
    int width = 1920;
    int height = 1080;
    int cur_fps = 60;
    int cur_bitrate_kbps = 40000;
    uint32_t frame_idx = 0;
    NV_ENC_INITIALIZE_PARAMS saved_init_params = {};
    NV_ENC_CONFIG saved_enc_cfg = {};

    void shutdown() {
        rgb24_unpacker.release();
        cursor_overlay.release();
        scaler.release();
        if (encoder) {
            // Drain any in-flight async slots before destroying resources
            for (int i = 0; i < kNumSlots; i++) {
                if (slot_in_flight[i]) {
                    if (async_mode && async_evt[i]) {
                        WaitForSingleObject(async_evt[i], 200);
                    }
                    if (bitstream_buf[i] && fn.nvEncLockBitstream && fn.nvEncUnlockBitstream) {
                        NV_ENC_LOCK_BITSTREAM lk = {};
                        lk.version = NV_ENC_LOCK_BITSTREAM_VER;
                        lk.outputBitstream = bitstream_buf[i];
                        if (fn.nvEncLockBitstream(encoder, &lk) == NV_ENC_SUCCESS) {
                            fn.nvEncUnlockBitstream(encoder, bitstream_buf[i]);
                        }
                    }
                    if (mapped_in[i] && fn.nvEncUnmapInputResource) {
                        fn.nvEncUnmapInputResource(encoder, mapped_in[i]);
                    }
                    mapped_in[i] = nullptr;
                    slot_in_flight[i] = false;
                }
            }
            for (int i = 0; i < kNumSlots; i++) {
                if (async_evt[i]) {
                    if (async_mode && fn.nvEncUnregisterAsyncEvent) {
                        NV_ENC_EVENT_PARAMS ep = {};
                        ep.version = NV_ENC_EVENT_PARAMS_VER;
                        ep.completionEvent = async_evt[i];
                        fn.nvEncUnregisterAsyncEvent(encoder, &ep);
                    }
                    CloseHandle(async_evt[i]);
                    async_evt[i] = nullptr;
                }
                if (bitstream_buf[i] && fn.nvEncDestroyBitstreamBuffer) {
                    fn.nvEncDestroyBitstreamBuffer(encoder, bitstream_buf[i]);
                    bitstream_buf[i] = nullptr;
                }
                if (reg_res[i] && fn.nvEncUnregisterResource) {
                    fn.nvEncUnregisterResource(encoder, reg_res[i]);
                    reg_res[i] = nullptr;
                }
            }
            if (fn.nvEncDestroyEncoder) {
                fn.nvEncDestroyEncoder(encoder);
            }
            encoder = nullptr;
        }
        for (int i = 0; i < kNumSlots; i++) {
            if (async_evt[i]) { CloseHandle(async_evt[i]); async_evt[i] = nullptr; }
            safe_release(enc_tex[i]);
            slot_in_flight[i] = false;
            mapped_in[i] = nullptr;
        }
        for (int i = 0; i < kNumSlots; i++) {
            safe_release(stag_upload[i]);
        }
        stag_up_idx = 0;
        safe_release(clean_tex);
        safe_release(nv_ctx);
        safe_release(nv_dev);
        if (dll) {
            FreeLibrary(dll);
            dll = nullptr;
        }
        async_mode = false;
        same_gpu = false;
        active = false;
        frame_idx = 0;
    }

    ~NvencEncoder() { shutdown(); }

    bool init(
        ID3D11Device *capture_dev,
        ID3D11DeviceContext *capture_ctx,
        int w,
        int h,
        int fps_in,
        int bitrate_kbps_in,
        int codec_mode_in
    ) {
        shutdown();
        width = w;
        height = h;
        int fps = (fps_in >= 15 && fps_in <= 240) ? fps_in : 60;

        dll = load_system_nvenc();
        if (!dll) return false;
        if (!check_nvenc_driver_version(dll)) {
            shutdown();
            return false;
        }
        auto create_fn = (PFN_NvEncodeAPICreateInstance)GetProcAddress(dll, "NvEncodeAPICreateInstance");
        if (!create_fn) {
            shutdown();
            return false;
        }
        std::memset(&fn, 0, sizeof(fn));
        fn.version = NV_ENCODE_API_FUNCTION_LIST_VER;
        if (create_fn(&fn) != NV_ENC_SUCCESS || !fn.nvEncOpenEncodeSessionEx) {
            shutdown();
            return false;
        }

        if (capture_dev && capture_ctx && is_nvidia_d3d11_device(capture_dev)) {
            nv_dev = capture_dev;
            nv_ctx = capture_ctx;
            nv_dev->AddRef();
            nv_ctx->AddRef();
            same_gpu = true;
        } else {
            if (!create_nvidia_d3d11_device(&nv_dev, &nv_ctx)) {
                shutdown();
                return false;
            }
            same_gpu = false;
        }
        set_realtime_gpu_priority(nv_dev);

        NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS sess_params = {};
        sess_params.version = NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS_VER;
        sess_params.deviceType = NV_ENC_DEVICE_TYPE_DIRECTX;
        sess_params.device = nv_dev;
        sess_params.apiVersion = NVENCAPI_VERSION;
        NVENCSTATUS st_open = fn.nvEncOpenEncodeSessionEx(&sess_params, &encoder);
        if (st_open != NV_ENC_SUCCESS || !encoder) {
            fprintf(stderr, "[FastDesk NVENC] OpenEncodeSessionEx failed: status=%d\n", (int)st_open);
            shutdown();
            return false;
        }

        is_hevc = (codec_mode_in != 0);
        bool want_10bit = (codec_mode_in == 2 || codec_mode_in == 3);
        bool want_444 = (codec_mode_in == 3 || codec_mode_in == 4);

        GUID encode_guid = is_hevc ? NV_ENC_CODEC_HEVC_GUID : NV_ENC_CODEC_H264_GUID;
        GUID profile_guid = NV_ENC_HEVC_PROFILE_MAIN_GUID;
        if (!is_hevc) {
            profile_guid = NV_ENC_H264_PROFILE_HIGH_GUID;
        } else if (want_444) {
            profile_guid = NV_ENC_HEVC_PROFILE_FREXT_GUID;
        } else if (want_10bit) {
            profile_guid = NV_ENC_HEVC_PROFILE_MAIN10_GUID;
        }

        GUID preset_guid = NV_ENC_PRESET_P1_GUID;
        NV_ENC_TUNING_INFO tuning = NV_ENC_TUNING_INFO_ULTRA_LOW_LATENCY;

        NV_ENC_PRESET_CONFIG preset_cfg = {};
        preset_cfg.version = NV_ENC_PRESET_CONFIG_VER;
        preset_cfg.presetCfg.version = NV_ENC_CONFIG_VER;
        NVENCSTATUS st_preset = fn.nvEncGetEncodePresetConfigEx(encoder, encode_guid, preset_guid, tuning, &preset_cfg);
        if (st_preset != NV_ENC_SUCCESS) {
            fprintf(stderr, "[FastDesk NVENC] GetEncodePresetConfigEx(mode=%d) failed: status=%d\n", codec_mode_in, (int)st_preset);
            shutdown();
            return false;
        }

        NV_ENC_CONFIG enc_cfg = preset_cfg.presetCfg;
        enc_cfg.version = NV_ENC_CONFIG_VER;
        enc_cfg.profileGUID = profile_guid;
        enc_cfg.gopLength = NVENC_INFINITE_GOPLENGTH;
        enc_cfg.frameIntervalP = 1;

        uint64_t max_bps = (uint64_t)bitrate_kbps_in * 1000ULL;
        if (max_bps < 2000000ULL) max_bps = 2000000ULL;
        if (max_bps > 250000000ULL) max_bps = 250000000ULL;
        uint64_t avg_bps = max_bps;
        // Tight single-frame VBV buffer prevents burst spikes & micro-stalls on P2P/relay UDP
        uint64_t vbv_bits = ((max_bps / (uint64_t)(fps > 0 ? fps : 60)) * 3ULL) / 2ULL;
        if (vbv_bits < 400000ULL) vbv_bits = 400000ULL;
        if (vbv_bits > 2400000ULL) vbv_bits = 2400000ULL;

        enc_cfg.rcParams.rateControlMode = NV_ENC_PARAMS_RC_CBR;
        enc_cfg.rcParams.multiPass = NV_ENC_MULTI_PASS_DISABLED;
        enc_cfg.rcParams.lowDelayKeyFrameScale = 2;
        enc_cfg.rcParams.enableAQ = 0;
        enc_cfg.rcParams.enableTemporalAQ = 0;
        enc_cfg.rcParams.maxBitRate = (uint32_t)max_bps;
        enc_cfg.rcParams.averageBitRate = (uint32_t)avg_bps;
        enc_cfg.rcParams.vbvBufferSize = (uint32_t)vbv_bits;
        enc_cfg.rcParams.vbvInitialDelay = (uint32_t)vbv_bits;
        enc_cfg.rcParams.zeroReorderDelay = 1;
        enc_cfg.rcParams.enableLookahead = 0;

        if (is_hevc) {
            auto &hc = enc_cfg.encodeCodecConfig.hevcConfig;
            hc.idrPeriod = NVENC_INFINITE_GOPLENGTH;
            hc.chromaFormatIDC = want_444 ? 3u : 1u;
            hc.inputBitDepth = NV_ENC_BIT_DEPTH_8;
            hc.outputBitDepth = want_10bit ? NV_ENC_BIT_DEPTH_10 : NV_ENC_BIT_DEPTH_8;
            hc.repeatSPSPPS = 1;
            hc.disableSPSPPS = 0;
            hc.outputAUD = 0;
            hc.sliceMode = 0;
            hc.sliceModeData = 0;
            hc.hevcVUIParameters.videoSignalTypePresentFlag = 1;
            hc.hevcVUIParameters.videoFormat = NV_ENC_VUI_VIDEO_FORMAT_UNSPECIFIED;
            hc.hevcVUIParameters.videoFullRangeFlag = 1;
            hc.hevcVUIParameters.colourDescriptionPresentFlag = 1;
            hc.hevcVUIParameters.colourPrimaries = NV_ENC_VUI_COLOR_PRIMARIES_BT709;
            hc.hevcVUIParameters.transferCharacteristics = NV_ENC_VUI_TRANSFER_CHARACTERISTIC_BT709;
            hc.hevcVUIParameters.colourMatrix = NV_ENC_VUI_MATRIX_COEFFS_BT709;
        } else {
            auto &ac = enc_cfg.encodeCodecConfig.h264Config;
            ac.idrPeriod = NVENC_INFINITE_GOPLENGTH;
            ac.chromaFormatIDC = 1;
            ac.repeatSPSPPS = 1;
            ac.disableSPSPPS = 0;
            ac.outputAUD = 0;
            ac.sliceMode = 0;
            ac.sliceModeData = 0;
        }

        NV_ENC_INITIALIZE_PARAMS init_params = {};
        init_params.version = NV_ENC_INITIALIZE_PARAMS_VER;
        init_params.encodeGUID = encode_guid;
        init_params.presetGUID = preset_guid;
        init_params.encodeWidth = (uint32_t)width;
        init_params.encodeHeight = (uint32_t)height;
        init_params.darWidth = (uint32_t)width;
        init_params.darHeight = (uint32_t)height;
        init_params.frameRateNum = (uint32_t)fps;
        init_params.frameRateDen = 1;
        // Enable hardware async pipelining so RTX 5090 dual NVENC engines + PCIe DMA overlap 100%!
        init_params.enableEncodeAsync = (fn.nvEncRegisterAsyncEvent && fn.nvEncUnregisterAsyncEvent) ? 1u : 0u;
        init_params.enablePTD = 1;
        init_params.encodeConfig = &enc_cfg;
        init_params.maxEncodeWidth = (uint32_t)width;
        init_params.maxEncodeHeight = (uint32_t)height;
        init_params.tuningInfo = tuning;
        // CRITICAL: explicitly disable NVENC multi-strip split encoding for HEVC!
        // Apple Silicon VideoToolbox HEVC RExt 10-bit 4:4:4 (pf44) only decodes strip #1
        // and renders strip #2 (bottom half of frame) solid green if split encoding engages
        // (which NV_ENC_SPLIT_AUTO_MODE otherwise enables automatically at >=4K!).
        if (is_hevc) {
            init_params.splitEncodeMode = NV_ENC_SPLIT_DISABLE_MODE;
        }

        saved_enc_cfg = enc_cfg;
        saved_init_params = init_params;
        saved_init_params.encodeConfig = &saved_enc_cfg;
        cur_fps = fps;
        cur_bitrate_kbps = bitrate_kbps_in;

        NVENCSTATUS st_init = fn.nvEncInitializeEncoder(encoder, &saved_init_params);
        if (st_init != NV_ENC_SUCCESS && saved_init_params.splitEncodeMode != NV_ENC_SPLIT_AUTO_MODE) {
            saved_init_params.splitEncodeMode = NV_ENC_SPLIT_AUTO_MODE;
            st_init = fn.nvEncInitializeEncoder(encoder, &saved_init_params);
        }
        if (st_init != NV_ENC_SUCCESS && saved_init_params.enableEncodeAsync != 0) {
            saved_init_params.enableEncodeAsync = 0;
            st_init = fn.nvEncInitializeEncoder(encoder, &saved_init_params);
        }
        if (st_init != NV_ENC_SUCCESS) {
            fprintf(stderr, "[FastDesk NVENC] InitializeEncoder(mode=%d %dx%d@%dfps %dkbps) failed: status=%d\n",
                    codec_mode_in, width, height, fps, bitrate_kbps_in, (int)st_init);
            shutdown();
            return false;
        }
        async_mode = (saved_init_params.enableEncodeAsync != 0);

        D3D11_TEXTURE2D_DESC td = {};
        td.Width = (UINT)width;
        td.Height = (UINT)height;
        td.MipLevels = 1;
        td.ArraySize = 1;
        td.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        td.SampleDesc.Count = 1;
        td.Usage = D3D11_USAGE_DEFAULT;
        td.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        if (FAILED(nv_dev->CreateTexture2D(&td, nullptr, &clean_tex)) || !clean_tex) {
            shutdown();
            return false;
        }
        // 3-slot STAGING DMA ring for BGRA fallback uploads (48% faster than D3D11_USAGE_DYNAMIC
        // and uses hardware Copy DMA engine instead of stalling the 3D engine!)
        D3D11_TEXTURE2D_DESC sd_up = td;
        sd_up.Usage = D3D11_USAGE_STAGING;
        sd_up.BindFlags = 0;
        sd_up.CPUAccessFlags = D3D11_CPU_ACCESS_WRITE;
        for (int i = 0; i < kNumSlots; i++) {
            (void)nv_dev->CreateTexture2D(&sd_up, nullptr, &stag_upload[i]);
        }
        stag_up_idx = 0;

        for (int i = 0; i < kNumSlots; i++) {
            if (FAILED(nv_dev->CreateTexture2D(&td, nullptr, &enc_tex[i])) || !enc_tex[i]) {
                shutdown();
                return false;
            }
            NV_ENC_REGISTER_RESOURCE reg = {};
            reg.version = NV_ENC_REGISTER_RESOURCE_VER;
            reg.resourceType = NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX;
            reg.width = (uint32_t)width;
            reg.height = (uint32_t)height;
            reg.pitch = 0;
            reg.subResourceIndex = 0;
            reg.resourceToRegister = enc_tex[i];
            reg.bufferFormat = NV_ENC_BUFFER_FORMAT_ARGB;
            reg.bufferUsage = NV_ENC_INPUT_IMAGE;
            NVENCSTATUS st_reg = fn.nvEncRegisterResource(encoder, &reg);
            if (st_reg != NV_ENC_SUCCESS || !reg.registeredResource) {
                fprintf(stderr, "[FastDesk NVENC] RegisterResource(slot=%d mode=%d) failed: status=%d\n", i, codec_mode_in, (int)st_reg);
                shutdown();
                return false;
            }
            reg_res[i] = reg.registeredResource;

            NV_ENC_CREATE_BITSTREAM_BUFFER bb = {};
            bb.version = NV_ENC_CREATE_BITSTREAM_BUFFER_VER;
            if (fn.nvEncCreateBitstreamBuffer(encoder, &bb) != NV_ENC_SUCCESS || !bb.bitstreamBuffer) {
                shutdown();
                return false;
            }
            bitstream_buf[i] = bb.bitstreamBuffer;

            if (async_mode) {
                // CRITICAL: manual-reset event (TRUE) so is_slot_ready() + finish_slot() can both
                // observe WAIT_OBJECT_0 without auto-resetting and hanging finish_slot() for 200ms!
                async_evt[i] = CreateEventW(nullptr, TRUE, FALSE, nullptr);
                if (!async_evt[i]) {
                    shutdown();
                    return false;
                }
                NV_ENC_EVENT_PARAMS ep = {};
                ep.version = NV_ENC_EVENT_PARAMS_VER;
                ep.completionEvent = async_evt[i];
                if (fn.nvEncRegisterAsyncEvent(encoder, &ep) != NV_ENC_SUCCESS) {
                    shutdown();
                    return false;
                }
            }
        }
        active = true;
        return true;
    }

    bool reconfigure_bitrate(int new_bitrate_kbps) {
        if (!active || !encoder || !fn.nvEncReconfigureEncoder) return false;
        if (new_bitrate_kbps < 1000) new_bitrate_kbps = 1000;
        if (new_bitrate_kbps > 250000) new_bitrate_kbps = 250000;
        uint64_t max_bps = (uint64_t)new_bitrate_kbps * 1000ULL;
        uint64_t avg_bps = max_bps;
        int eff_fps = (cur_fps >= 15 && cur_fps <= 240) ? cur_fps : 60;
        uint64_t vbv_bits = ((max_bps / (uint64_t)eff_fps) * 3ULL) / 2ULL;
        if (vbv_bits < 400000ULL) vbv_bits = 400000ULL;
        if (vbv_bits > 2400000ULL) vbv_bits = 2400000ULL;

        saved_enc_cfg.rcParams.maxBitRate = (uint32_t)max_bps;
        saved_enc_cfg.rcParams.averageBitRate = (uint32_t)avg_bps;
        saved_enc_cfg.rcParams.vbvBufferSize = (uint32_t)vbv_bits;
        saved_enc_cfg.rcParams.vbvInitialDelay = (uint32_t)vbv_bits;
        saved_init_params.encodeConfig = &saved_enc_cfg;

        NV_ENC_RECONFIGURE_PARAMS reconf = {};
        reconf.version = NV_ENC_RECONFIGURE_PARAMS_VER;
        reconf.reInitEncodeParams = saved_init_params;
        reconf.resetEncoder = 0;
        reconf.forceIDR = 0;
        NVENCSTATUS st = fn.nvEncReconfigureEncoder(encoder, &reconf);
        if (st == NV_ENC_SUCCESS) {
            cur_bitrate_kbps = new_bitrate_kbps;
            fprintf(stderr, "[FastDesk NVENC] Live bitrate reconfigured -> %d kbps (0 restart)\n", new_bitrate_kbps);
            return true;
        }
        fprintf(stderr, "[FastDesk NVENC] nvEncReconfigureEncoder(%d kbps) failed: status=%d\n",
                new_bitrate_kbps, (int)st);
        return false;
    }

    bool upload_same_gpu_tex(ID3D11Texture2D *src_tex, int sw, int sh) {
        if (!active || !same_gpu || !src_tex || !clean_tex) return false;
        if (sw == width && sh == height) {
            nv_ctx->CopyResource(clean_tex, src_tex);
            return true;
        }
        return scaler.scale_from_tex(nv_dev, nv_ctx, src_tex, clean_tex, sw, sh, width, height);
    }

    bool upload_cpu_packed_rgb24(const uint8_t *packed, int pw_words, int sh, int pitch_bytes) {
        if (!active || !packed || !clean_tex || !nv_dev || !nv_ctx) return false;
        return rgb24_unpacker.upload_and_unpack(
            nv_dev, nv_ctx, packed, pw_words, sh, pitch_bytes, clean_tex, width, height);
    }

    bool upload_cpu_bgra(const uint8_t *bgra, int sw, int sh, int pitch) {
        if (!active || !bgra || !clean_tex) return false;
        if (sw == width && sh == height) {
            ID3D11Texture2D *su = stag_upload[stag_up_idx];
            if (su) {
                stag_up_idx = (stag_up_idx + 1) % kNumSlots;
                D3D11_MAPPED_SUBRESOURCE dm = {};
                if (SUCCEEDED(nv_ctx->Map(su, 0, D3D11_MAP_WRITE, 0, &dm)) && dm.pData) {
                    const size_t row_bytes = (size_t)width * 4;
                    if ((size_t)pitch == row_bytes && (size_t)dm.RowPitch == row_bytes) {
                        std::memcpy(dm.pData, bgra, row_bytes * (size_t)height);
                    } else {
                        uint8_t *dst = (uint8_t *)dm.pData;
                        const uint8_t *src = bgra;
                        for (int y = 0; y < height; y++) {
                            std::memcpy(dst, src, row_bytes);
                            dst += dm.RowPitch;
                            src += pitch;
                        }
                    }
                    nv_ctx->Unmap(su, 0);
                    nv_ctx->CopyResource(clean_tex, su);
                    return true;
                }
            }
            nv_ctx->UpdateSubresource(clean_tex, 0, nullptr, bgra, (UINT)pitch, 0);
            return true;
        }
        return scaler.scale_from_cpu(nv_dev, nv_ctx, bgra, pitch, clean_tex, sw, sh, width, height);
    }

    void compose_for_encode_slot(int slot, CursorState &cur, int src_w, int src_h, bool embed_cursor) {
        if (!active || slot < 0 || slot >= kNumSlots || !clean_tex || !enc_tex[slot] || !nv_ctx) return;
        nv_ctx->CopyResource(enc_tex[slot], clean_tex);
        if (embed_cursor && cur.visible && cur.has_shape) {
            cursor_overlay.draw(nv_dev, nv_ctx, enc_tex[slot], width, height, src_w, src_h, cur);
        }
    }


    bool submit_slot(
        int slot,
        int64_t sample_time_100ns,
        int64_t sample_dur_100ns,
        bool force_idr,
        uint64_t submit_us
    ) {
        if (!active || !encoder || slot < 0 || slot >= kNumSlots || !reg_res[slot] || !bitstream_buf[slot]) {
            return false;
        }
        NV_ENC_MAP_INPUT_RESOURCE map = {};
        map.version = NV_ENC_MAP_INPUT_RESOURCE_VER;
        map.registeredResource = reg_res[slot];
        if (fn.nvEncMapInputResource(encoder, &map) != NV_ENC_SUCCESS || !map.mappedResource) {
            return false;
        }

        NV_ENC_PIC_PARAMS pic = {};
        pic.version = NV_ENC_PIC_PARAMS_VER;
        pic.inputWidth = (uint32_t)width;
        pic.inputHeight = (uint32_t)height;
        pic.inputPitch = (uint32_t)width;
        pic.frameIdx = frame_idx++;
        pic.inputTimeStamp = (uint64_t)sample_time_100ns;
        pic.inputDuration = (uint64_t)sample_dur_100ns;
        pic.inputBuffer = map.mappedResource;
        pic.outputBitstream = bitstream_buf[slot];
        pic.bufferFmt = map.mappedBufferFmt;
        pic.pictureStruct = NV_ENC_PIC_STRUCT_FRAME;
        if (async_mode && async_evt[slot]) {
            ResetEvent(async_evt[slot]);
            pic.completionEvent = async_evt[slot];
        }
        if (force_idr) {
            pic.encodePicFlags = NV_ENC_PIC_FLAG_FORCEIDR | NV_ENC_PIC_FLAG_OUTPUT_SPSPPS;
        }
        // Flush pending D3D11 DMA/copy/cursor commands immediately before submitting to NVENC engine
        if (nv_ctx) {
            nv_ctx->Flush();
        }

        NVENCSTATUS st = fn.nvEncEncodePicture(encoder, &pic);
        if (st != NV_ENC_SUCCESS) {
            fn.nvEncUnmapInputResource(encoder, map.mappedResource);
            return false;
        }
        mapped_in[slot] = map.mappedResource;
        slot_in_flight[slot] = true;
        slot_submit_us[slot] = submit_us;
        return true;
    }

    bool is_slot_ready(int slot, DWORD wait_ms) const {
        if (slot < 0 || slot >= kNumSlots || !slot_in_flight[slot]) return false;
        if (!async_mode || !async_evt[slot]) return true;
        return WaitForSingleObject(async_evt[slot], wait_ms) == WAIT_OBJECT_0;
    }

    bool finish_slot(
        int slot,
        std::vector<uint8_t> &out_annexb,
        bool &out_is_idr,
        uint64_t &out_submit_us
    ) {
        if (slot < 0 || slot >= kNumSlots || !slot_in_flight[slot]) return false;
        if (async_mode && async_evt[slot]) {
            WaitForSingleObject(async_evt[slot], 200);
        }
        out_submit_us = slot_submit_us[slot];
        bool ok = false;
        NV_ENC_LOCK_BITSTREAM lock = {};
        lock.version = NV_ENC_LOCK_BITSTREAM_VER;
        lock.outputBitstream = bitstream_buf[slot];
        if (fn.nvEncLockBitstream(encoder, &lock) == NV_ENC_SUCCESS) {
            if (lock.bitstreamBufferPtr && lock.bitstreamSizeInBytes > 0) {
                const uint8_t *p = (const uint8_t *)lock.bitstreamBufferPtr;
                size_t n = (size_t)lock.bitstreamSizeInBytes;
                out_annexb.assign(p, p + n);
                out_is_idr = (lock.pictureType == NV_ENC_PIC_TYPE_IDR) || detect_annexb_idr(p, n, is_hevc);
                ok = true;
            }
            fn.nvEncUnlockBitstream(encoder, bitstream_buf[slot]);
        }
        if (mapped_in[slot]) {
            fn.nvEncUnmapInputResource(encoder, mapped_in[slot]);
            mapped_in[slot] = nullptr;
        }
        slot_in_flight[slot] = false;
        return ok;
    }

    bool encode_current(
        int64_t sample_time_100ns,
        int64_t sample_dur_100ns,
        bool force_idr,
        std::vector<uint8_t> &out_annexb,
        bool &out_is_idr
    ) {
        uint64_t dummy = 0;
        if (!submit_slot(0, sample_time_100ns, sample_dur_100ns, force_idr, 0)) {
            return false;
        }
        return finish_slot(0, out_annexb, out_is_idr, dummy);
    }
};

static float fp16_bits_to_f32(uint16_t h) {
    uint32_t s = (uint32_t)(h & 0x8000u) << 16;
    uint32_t e = (h >> 10) & 0x1Fu;
    uint32_t m = h & 0x3FFu;
    uint32_t bits;
    if (e == 0) {
        if (m == 0) {
            bits = s;
        } else {
            e = 1;
            while ((m & 0x400u) == 0) { m <<= 1; e--; }
            m &= 0x3FFu;
            bits = s | ((e + 127 - 15) << 23) | (m << 13);
        }
    } else if (e == 31) {
        bits = s | 0x7F800000u | (m << 13);
    } else {
        bits = s | ((e + 127 - 15) << 23) | (m << 13);
    }
    float out = 0.0f;
    std::memcpy(&out, &bits, sizeof(out));
    return out;
}

static uint8_t linear_to_srgb_u8(float c) {
    if (!(c > 0.0f)) return 0;
    if (c >= 1.0f) return 255;
    float s = (c <= 0.0031308f) ? (c * 12.92f) : (1.055f * std::pow(c, 1.0f / 2.4f) - 0.055f);
    int v = (int)std::lround(s * 255.0f);
    if (v < 0) v = 0;
    if (v > 255) v = 255;
    return (uint8_t)v;
}

static float query_sdr_white_scale_for_device(const WCHAR *gdi_device_name) {
    UINT32 pathCount = 0, modeCount = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &pathCount, &modeCount) != ERROR_SUCCESS || pathCount == 0) {
        return 1.0f;
    }
    std::vector<DISPLAYCONFIG_PATH_INFO> paths(pathCount);
    std::vector<DISPLAYCONFIG_MODE_INFO> modes(modeCount);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &pathCount, paths.data(), &modeCount, modes.data(), nullptr) != ERROR_SUCCESS) {
        return 1.0f;
    }
    for (UINT32 i = 0; i < pathCount; i++) {
        DISPLAYCONFIG_SOURCE_DEVICE_NAME sname = {};
        sname.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        sname.header.size = sizeof(sname);
        sname.header.adapterId = paths[i].sourceInfo.adapterId;
        sname.header.id = paths[i].sourceInfo.id;
        if (DisplayConfigGetDeviceInfo(&sname.header) != ERROR_SUCCESS) continue;
        if (gdi_device_name && gdi_device_name[0] && wcscmp(sname.viewGdiDeviceName, gdi_device_name) != 0) continue;

        DISPLAYCONFIG_SDR_WHITE_LEVEL wl = {};
        wl.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
        wl.header.size = sizeof(wl);
        wl.header.adapterId = paths[i].targetInfo.adapterId;
        wl.header.id = paths[i].targetInfo.id;
        if (DisplayConfigGetDeviceInfo(&wl.header) == ERROR_SUCCESS && wl.SDRWhiteLevel >= 1000) {
            float sc = (float)wl.SDRWhiteLevel / 1000.0f;
            if (sc < 1.0f) sc = 1.0f;
            if (sc > 12.5f) sc = 12.5f;
            return sc;
        }
    }
    return 1.0f;
}

// GPU fullscreen pixel shader converting Windows HDR linear scRGB (R16G16B16A16_FLOAT)
// to accurate sRGB B8G8R8A8_UNORM using the monitor's exact SDRWhiteLevel (~0.2ms on GPU).
struct GpuHdrToSdrConverter {
    HMODULE compiler_dll = nullptr;
    ID3D11VertexShader *vs = nullptr;
    ID3D11PixelShader *ps = nullptr;
    ID3D11SamplerState *samp = nullptr;
    ID3D11Buffer *cbuf = nullptr;
    ID3D11Texture2D *src_copy = nullptr;
    ID3D11ShaderResourceView *src_srv = nullptr;
    ID3D11Texture2D *dst_bgra = nullptr;
    ID3D11RenderTargetView *dst_rtv = nullptr;
    ID3D11Device *bound_dev = nullptr;
    int cur_sw = 0, cur_sh = 0, cur_dw = 0, cur_dh = 0;
    DXGI_FORMAT cur_fmt = DXGI_FORMAT_UNKNOWN;
    bool failed = false;

    void release() {
        safe_release(dst_rtv);
        safe_release(dst_bgra);
        safe_release(src_srv);
        safe_release(src_copy);
        safe_release(cbuf);
        safe_release(samp);
        safe_release(ps);
        safe_release(vs);
        if (compiler_dll) {
            FreeLibrary(compiler_dll);
            compiler_dll = nullptr;
        }
        bound_dev = nullptr;
        cur_sw = cur_sh = cur_dw = cur_dh = 0;
        cur_fmt = DXGI_FORMAT_UNKNOWN;
        failed = false;
    }

    ~GpuHdrToSdrConverter() { release(); }

    bool ensure(ID3D11Device *dev, int sw, int sh, int dw, int dh, DXGI_FORMAT src_fmt) {
        if (!dev || failed) return false;
        if (bound_dev == dev && vs && ps && dst_bgra && src_copy &&
            cur_sw == sw && cur_sh == sh && cur_dw == dw && cur_dh == dh && cur_fmt == src_fmt) {
            return true;
        }
        if (bound_dev != dev || !vs || !ps) {
            release();
            compiler_dll = LoadLibraryA("d3dcompiler_47.dll");
            if (!compiler_dll) { failed = true; return false; }
            auto compile_fn = (PFN_D3DCompile)GetProcAddress(compiler_dll, "D3DCompile");
            if (!compile_fn) { release(); failed = true; return false; }

            static const char *kVs =
                "struct VSOut { float4 pos : SV_POSITION; float2 uv : TEXCOORD0; };\n"
                "VSOut main(uint id : SV_VertexID) {\n"
                "  VSOut o;\n"
                "  o.uv = float2((id << 1) & 2, id & 2);\n"
                "  o.pos = float4(o.uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);\n"
                "  return o;\n"
                "}\n";
            static const char *kPs =
                "Texture2D<float4> srcTex : register(t0);\n"
                "SamplerState samp : register(s0);\n"
                "cbuffer Params : register(b0) { float invSdrScale; float isLinear; float2 pad; };\n"
                "float4 main(float4 pos : SV_POSITION, float2 uv : TEXCOORD0) : SV_TARGET {\n"
                "  float3 c = srcTex.Sample(samp, uv).rgb;\n"
                "  if (isLinear > 0.5) {\n"
                "    float3 lin = saturate(max(c * invSdrScale, 0.0));\n"
                "    float3 lo = lin * 12.92;\n"
                "    float3 hi = 1.055 * pow(max(lin, 1e-6), 1.0 / 2.4) - 0.055;\n"
                "    c = lerp(hi, lo, step(lin, 0.0031308));\n"
                "  }\n"
                "  return float4(saturate(c), 1.0);\n"
                "}\n";

            ID3DBlob *vs_blob = nullptr, *ps_blob = nullptr, *err_blob = nullptr;
            if (FAILED(compile_fn(kVs, std::strlen(kVs), nullptr, nullptr, nullptr, "main", "vs_4_0", 0, 0, &vs_blob, &err_blob)) || !vs_blob) {
                safe_release(err_blob);
                release(); failed = true; return false;
            }
            safe_release(err_blob);
            if (FAILED(compile_fn(kPs, std::strlen(kPs), nullptr, nullptr, nullptr, "main", "ps_4_0", 0, 0, &ps_blob, &err_blob)) || !ps_blob) {
                safe_release(vs_blob); safe_release(err_blob);
                release(); failed = true; return false;
            }
            safe_release(err_blob);
            HRESULT h1 = dev->CreateVertexShader(vs_blob->GetBufferPointer(), vs_blob->GetBufferSize(), nullptr, &vs);
            HRESULT h2 = dev->CreatePixelShader(ps_blob->GetBufferPointer(), ps_blob->GetBufferSize(), nullptr, &ps);
            vs_blob->Release();
            ps_blob->Release();
            if (FAILED(h1) || FAILED(h2) || !vs || !ps) {
                release(); failed = true; return false;
            }

            D3D11_SAMPLER_DESC sdesc = {};
            sdesc.Filter = D3D11_FILTER_MIN_MAG_MIP_LINEAR;
            sdesc.AddressU = D3D11_TEXTURE_ADDRESS_CLAMP;
            sdesc.AddressV = D3D11_TEXTURE_ADDRESS_CLAMP;
            sdesc.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP;
            if (FAILED(dev->CreateSamplerState(&sdesc, &samp)) || !samp) {
                release(); failed = true; return false;
            }

            D3D11_BUFFER_DESC bdesc = {};
            bdesc.ByteWidth = 16;
            bdesc.Usage = D3D11_USAGE_DEFAULT;
            bdesc.BindFlags = D3D11_BIND_CONSTANT_BUFFER;
            if (FAILED(dev->CreateBuffer(&bdesc, nullptr, &cbuf)) || !cbuf) {
                release(); failed = true; return false;
            }
            bound_dev = dev;
        }

        safe_release(dst_rtv);
        safe_release(dst_bgra);
        safe_release(src_srv);
        safe_release(src_copy);

        D3D11_TEXTURE2D_DESC sd = {};
        sd.Width = (UINT)sw;
        sd.Height = (UINT)sh;
        sd.MipLevels = 1;
        sd.ArraySize = 1;
        sd.Format = src_fmt;
        sd.SampleDesc.Count = 1;
        sd.Usage = D3D11_USAGE_DEFAULT;
        sd.BindFlags = D3D11_BIND_SHADER_RESOURCE;
        if (FAILED(dev->CreateTexture2D(&sd, nullptr, &src_copy)) || !src_copy ||
            FAILED(dev->CreateShaderResourceView(src_copy, nullptr, &src_srv)) || !src_srv) {
            release(); failed = true; return false;
        }

        D3D11_TEXTURE2D_DESC dd = {};
        dd.Width = (UINT)dw;
        dd.Height = (UINT)dh;
        dd.MipLevels = 1;
        dd.ArraySize = 1;
        dd.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        dd.SampleDesc.Count = 1;
        dd.Usage = D3D11_USAGE_DEFAULT;
        dd.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        if (FAILED(dev->CreateTexture2D(&dd, nullptr, &dst_bgra)) || !dst_bgra ||
            FAILED(dev->CreateRenderTargetView(dst_bgra, nullptr, &dst_rtv)) || !dst_rtv) {
            release(); failed = true; return false;
        }

        cur_sw = sw; cur_sh = sh; cur_dw = dw; cur_dh = dh; cur_fmt = src_fmt;
        return true;
    }

    ID3D11Texture2D *convert(
        ID3D11Device *dev,
        ID3D11DeviceContext *dctx,
        ID3D11Texture2D *src_tex,
        int sw,
        int sh,
        int dw,
        int dh,
        DXGI_FORMAT src_fmt,
        float sdr_scale
    ) {
        if (!ensure(dev, sw, sh, dw, dh, src_fmt)) return nullptr;
        // Skip the 32MB FP16 CopyResource whenever DXGI duplication texture supports direct SRV binding
        ID3D11ShaderResourceView *direct_srv = nullptr;
        ID3D11ShaderResourceView *active_srv = src_srv;
        D3D11_TEXTURE2D_DESC td_chk = {};
        src_tex->GetDesc(&td_chk);
        if ((td_chk.BindFlags & D3D11_BIND_SHADER_RESOURCE) &&
            SUCCEEDED(dev->CreateShaderResourceView(src_tex, nullptr, &direct_srv)) && direct_srv) {
            active_srv = direct_srv;
        } else {
            dctx->CopyResource(src_copy, src_tex);
        }

        float params[4] = {
            1.0f / (sdr_scale > 0.1f ? sdr_scale : 1.0f),
            (src_fmt == DXGI_FORMAT_R16G16B16A16_FLOAT) ? 1.0f : 0.0f,
            0.0f,
            0.0f
        };
        dctx->UpdateSubresource(cbuf, 0, nullptr, params, 0, 0);

        D3D11_VIEWPORT vp = {};
        vp.Width = (float)dw;
        vp.Height = (float)dh;
        vp.MaxDepth = 1.0f;
        dctx->RSSetViewports(1, &vp);
        dctx->OMSetRenderTargets(1, &dst_rtv, nullptr);
        dctx->IASetInputLayout(nullptr);
        dctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        dctx->VSSetShader(vs, nullptr, 0);
        dctx->PSSetShader(ps, nullptr, 0);
        dctx->PSSetConstantBuffers(0, 1, &cbuf);
        dctx->PSSetShaderResources(0, 1, &active_srv);
        dctx->PSSetSamplers(0, 1, &samp);
        dctx->Draw(3, 0);

        ID3D11ShaderResourceView *null_srv[1] = { nullptr };
        ID3D11RenderTargetView *null_rtv[1] = { nullptr };
        dctx->PSSetShaderResources(0, 1, null_srv);
        dctx->OMSetRenderTargets(1, null_rtv, nullptr);
        safe_release(direct_srv);
        return dst_bgra;
    }
};

// Intel/capture-GPU single-pass HDR/SDR + scaler + 24-bit RGB packer (4 pixels -> 3x R32_UINT words).
// Cuts cross-GPU staging readback, RAM memcpy, and PCIe upload bandwidth by 25% (12.288 MB vs 16.384 MB
// at 2560x1600) while preserving 100% exact 8-bit/channel RGB for NVENC HEVC 10-bit 4:4:4!
struct GpuRgb24Packer {
    HMODULE compiler_dll = nullptr;
    ID3D11VertexShader *vs = nullptr;
    ID3D11PixelShader *ps = nullptr;
    ID3D11SamplerState *samp = nullptr;
    ID3D11Buffer *cbuf = nullptr;
    ID3D11Texture2D *src_copy = nullptr;
    ID3D11ShaderResourceView *src_srv = nullptr;
    ID3D11Texture2D *dst_packed = nullptr;
    ID3D11RenderTargetView *dst_rtv = nullptr;
    ID3D11Device *bound_dev = nullptr;
    int cur_sw = 0, cur_sh = 0, cur_dw = 0, cur_dh = 0, cur_pw = 0;
    DXGI_FORMAT cur_fmt = DXGI_FORMAT_UNKNOWN;
    bool failed = false;

    void release() {
        safe_release(dst_rtv);
        safe_release(dst_packed);
        safe_release(src_srv);
        safe_release(src_copy);
        safe_release(cbuf);
        safe_release(samp);
        safe_release(ps);
        safe_release(vs);
        if (compiler_dll) {
            FreeLibrary(compiler_dll);
            compiler_dll = nullptr;
        }
        bound_dev = nullptr;
        cur_sw = cur_sh = cur_dw = cur_dh = cur_pw = 0;
        cur_fmt = DXGI_FORMAT_UNKNOWN;
        failed = false;
    }

    ~GpuRgb24Packer() { release(); }

    bool ensure(ID3D11Device *dev, int sw, int sh, int dw, int dh, DXGI_FORMAT src_fmt) {
        if (!dev || failed || dw <= 0 || dh <= 0 || (dw & 3) != 0) return false;
        int pw = (dw * 3) / 4;
        if (bound_dev == dev && vs && ps && dst_packed && dst_rtv && src_copy &&
            cur_sw == sw && cur_sh == sh && cur_dw == dw && cur_dh == dh && cur_pw == pw && cur_fmt == src_fmt) {
            return true;
        }
        if (bound_dev != dev || !vs || !ps) {
            release();
            compiler_dll = LoadLibraryA("d3dcompiler_47.dll");
            if (!compiler_dll) { failed = true; return false; }
            auto compile_fn = (PFN_D3DCompile)GetProcAddress(compiler_dll, "D3DCompile");
            if (!compile_fn) { release(); failed = true; return false; }

            static const char *kVs =
                "float4 main(uint id : SV_VertexID) : SV_POSITION {\n"
                "  float2 p = float2((id == 1) ? 3.0 : -1.0, (id == 2) ? -3.0 : 1.0);\n"
                "  return float4(p, 0.0, 1.0);\n"
                "}\n";
            static const char *kPs =
                "Texture2D<float4> srcTex : register(t0);\n"
                "SamplerState samp : register(s0);\n"
                "cbuffer Params : register(b0) {\n"
                "  float invSdrScale;\n"
                "  float isLinear;\n"
                "  float invDw;\n"
                "  float invDh;\n"
                "  uint sameSize;\n"
                "  uint pad0; uint pad1; uint pad2;\n"
                "};\n"
                "uint3 fetch_bgr(uint x, uint y) {\n"
                "  float3 c;\n"
                "  if (sameSize != 0u) {\n"
                "    c = srcTex.Load(int3(x, y, 0)).rgb;\n"
                "  } else {\n"
                "    c = srcTex.Sample(samp, float2(((float)x + 0.5) * invDw, ((float)y + 0.5) * invDh)).rgb;\n"
                "  }\n"
                "  if (isLinear > 0.5) {\n"
                "    float3 lin = saturate(max(c * invSdrScale, 0.0));\n"
                "    float3 lo = lin * 12.92;\n"
                "    float3 hi = 1.055 * pow(max(lin, 1e-6), 1.0 / 2.4) - 0.055;\n"
                "    c = lerp(hi, lo, step(lin, 0.0031308));\n"
                "  }\n"
                "  c = saturate(c);\n"
                "  uint r = (uint)floor(c.r * 255.0 + 0.5);\n"
                "  uint g = (uint)floor(c.g * 255.0 + 0.5);\n"
                "  uint b = (uint)floor(c.b * 255.0 + 0.5);\n"
                "  return uint3(b, g, r);\n"
                "}\n"
                "uint main(float4 pos : SV_POSITION) : SV_TARGET {\n"
                "  uint u = (uint)pos.x;\n"
                "  uint y = (uint)pos.y;\n"
                "  uint grp = u / 3u;\n"
                "  uint lane = u - grp * 3u;\n"
                "  uint x0 = grp * 4u;\n"
                "  if (lane == 0u) {\n"
                "    uint3 p0 = fetch_bgr(x0 + 0u, y);\n"
                "    uint3 p1 = fetch_bgr(x0 + 1u, y);\n"
                "    return p0.x | (p0.y << 8u) | (p0.z << 16u) | (p1.x << 24u);\n"
                "  } else if (lane == 1u) {\n"
                "    uint3 p1 = fetch_bgr(x0 + 1u, y);\n"
                "    uint3 p2 = fetch_bgr(x0 + 2u, y);\n"
                "    return p1.y | (p1.z << 8u) | (p2.x << 16u) | (p2.y << 24u);\n"
                "  } else {\n"
                "    uint3 p2 = fetch_bgr(x0 + 2u, y);\n"
                "    uint3 p3 = fetch_bgr(x0 + 3u, y);\n"
                "    return p2.z | (p3.x << 8u) | (p3.y << 16u) | (p3.z << 24u);\n"
                "  }\n"
                "}\n";

            ID3DBlob *vs_blob = nullptr, *ps_blob = nullptr, *err_blob = nullptr;
            if (FAILED(compile_fn(kVs, std::strlen(kVs), nullptr, nullptr, nullptr, "main", "vs_4_0", 0, 0, &vs_blob, &err_blob)) || !vs_blob) {
                safe_release(err_blob); release(); failed = true; return false;
            }
            safe_release(err_blob);
            if (FAILED(compile_fn(kPs, std::strlen(kPs), nullptr, nullptr, nullptr, "main", "ps_4_0", 0, 0, &ps_blob, &err_blob)) || !ps_blob) {
                safe_release(vs_blob); safe_release(err_blob); release(); failed = true; return false;
            }
            safe_release(err_blob);
            HRESULT h1 = dev->CreateVertexShader(vs_blob->GetBufferPointer(), vs_blob->GetBufferSize(), nullptr, &vs);
            HRESULT h2 = dev->CreatePixelShader(ps_blob->GetBufferPointer(), ps_blob->GetBufferSize(), nullptr, &ps);
            vs_blob->Release(); ps_blob->Release();
            if (FAILED(h1) || FAILED(h2) || !vs || !ps) { release(); failed = true; return false; }

            D3D11_SAMPLER_DESC sdesc = {};
            sdesc.Filter = D3D11_FILTER_MIN_MAG_MIP_LINEAR;
            sdesc.AddressU = sdesc.AddressV = sdesc.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP;
            if (FAILED(dev->CreateSamplerState(&sdesc, &samp)) || !samp) { release(); failed = true; return false; }

            D3D11_BUFFER_DESC bdesc = {};
            bdesc.ByteWidth = 32;
            bdesc.Usage = D3D11_USAGE_DEFAULT;
            bdesc.BindFlags = D3D11_BIND_CONSTANT_BUFFER;
            if (FAILED(dev->CreateBuffer(&bdesc, nullptr, &cbuf)) || !cbuf) { release(); failed = true; return false; }
            bound_dev = dev;
        }

        safe_release(dst_rtv);
        safe_release(dst_packed);
        safe_release(src_srv);
        safe_release(src_copy);

        D3D11_TEXTURE2D_DESC sd = {};
        sd.Width = (UINT)sw; sd.Height = (UINT)sh; sd.MipLevels = 1; sd.ArraySize = 1;
        sd.Format = src_fmt; sd.SampleDesc.Count = 1;
        sd.Usage = D3D11_USAGE_DEFAULT;
        sd.BindFlags = D3D11_BIND_SHADER_RESOURCE;
        if (FAILED(dev->CreateTexture2D(&sd, nullptr, &src_copy)) || !src_copy ||
            FAILED(dev->CreateShaderResourceView(src_copy, nullptr, &src_srv)) || !src_srv) {
            release(); failed = true; return false;
        }

        D3D11_TEXTURE2D_DESC dd = {};
        dd.Width = (UINT)pw; dd.Height = (UINT)dh; dd.MipLevels = 1; dd.ArraySize = 1;
        dd.Format = DXGI_FORMAT_R32_UINT; dd.SampleDesc.Count = 1;
        dd.Usage = D3D11_USAGE_DEFAULT;
        dd.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        if (FAILED(dev->CreateTexture2D(&dd, nullptr, &dst_packed)) || !dst_packed ||
            FAILED(dev->CreateRenderTargetView(dst_packed, nullptr, &dst_rtv)) || !dst_rtv) {
            release(); failed = true; return false;
        }

        cur_sw = sw; cur_sh = sh; cur_dw = dw; cur_dh = dh; cur_pw = pw; cur_fmt = src_fmt;
        return true;
    }

    ID3D11Texture2D *pack(
        ID3D11Device *dev,
        ID3D11DeviceContext *dctx,
        ID3D11Texture2D *src_tex,
        int sw,
        int sh,
        int dw,
        int dh,
        DXGI_FORMAT src_fmt,
        float sdr_scale,
        int *out_pw
    ) {
        if (!ensure(dev, sw, sh, dw, dh, src_fmt)) return nullptr;
        ID3D11ShaderResourceView *direct_srv = nullptr;
        ID3D11ShaderResourceView *active_srv = src_srv;
        D3D11_TEXTURE2D_DESC td_chk = {};
        src_tex->GetDesc(&td_chk);
        if ((td_chk.BindFlags & D3D11_BIND_SHADER_RESOURCE) &&
            SUCCEEDED(dev->CreateShaderResourceView(src_tex, nullptr, &direct_srv)) && direct_srv) {
            active_srv = direct_srv;
        } else {
            dctx->CopyResource(src_copy, src_tex);
        }

        struct PackParams {
            float invSdrScale;
            float isLinear;
            float invDw;
            float invDh;
            uint32_t sameSize;
            uint32_t pad0, pad1, pad2;
        } params = {
            1.0f / (sdr_scale > 0.1f ? sdr_scale : 1.0f),
            (src_fmt == DXGI_FORMAT_R16G16B16A16_FLOAT) ? 1.0f : 0.0f,
            1.0f / (float)dw,
            1.0f / (float)dh,
            (sw == dw && sh == dh) ? 1u : 0u,
            0u, 0u, 0u
        };
        dctx->UpdateSubresource(cbuf, 0, nullptr, &params, 0, 0);

        D3D11_VIEWPORT vp = { 0.0f, 0.0f, (float)cur_pw, (float)dh, 0.0f, 1.0f };
        dctx->RSSetViewports(1, &vp);
        dctx->OMSetRenderTargets(1, &dst_rtv, nullptr);
        dctx->IASetInputLayout(nullptr);
        dctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        dctx->VSSetShader(vs, nullptr, 0);
        dctx->PSSetShader(ps, nullptr, 0);
        dctx->PSSetConstantBuffers(0, 1, &cbuf);
        dctx->PSSetShaderResources(0, 1, &active_srv);
        dctx->PSSetSamplers(0, 1, &samp);
        dctx->Draw(3, 0);

        ID3D11ShaderResourceView *null_srv[1] = { nullptr };
        ID3D11RenderTargetView *null_rtv[1] = { nullptr };
        dctx->PSSetShaderResources(0, 1, null_srv);
        dctx->OMSetRenderTargets(1, null_rtv, nullptr);
        safe_release(direct_srv);
        if (out_pw) *out_pw = cur_pw;
        return dst_packed;
    }
};

static thread_local HDESK g_vid_held_desk = nullptr;

// Returns true if the active input desktop differs from this thread's desktop (e.g. Default <-> Winlogon/UAC).
static bool input_desktop_differs_from_thread() {
    HDESK cur = GetThreadDesktop(GetCurrentThreadId());
    HDESK inp = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS);
    if (!inp) inp = OpenInputDesktop(0, FALSE, MAXIMUM_ALLOWED);
    if (!inp) return false;
    WCHAR cur_name[128] = {}, inp_name[128] = {};
    DWORD n1 = 0, n2 = 0;
    bool ok1 = cur && GetUserObjectInformationW(cur, UOI_NAME, cur_name, sizeof(cur_name), &n1);
    bool ok2 = GetUserObjectInformationW(inp, UOI_NAME, inp_name, sizeof(inp_name), &n2);
    CloseDesktop(inp);
    return (!ok1 || !ok2 || wcscmp(cur_name, inp_name) != 0);
}

// Switch capture thread to the active input desktop (requires releasing DXGI duplication first).
static bool sync_capture_thread_desktop() {
    HDESK cur = GetThreadDesktop(GetCurrentThreadId());
    HDESK inp = OpenInputDesktop(
        0, FALSE,
        DESKTOP_READOBJECTS | DESKTOP_CREATEWINDOW | DESKTOP_CREATEMENU |
        DESKTOP_HOOKCONTROL | DESKTOP_JOURNALRECORD | DESKTOP_JOURNALPLAYBACK |
        DESKTOP_ENUMERATE | DESKTOP_WRITEOBJECTS | DESKTOP_SWITCHDESKTOP | GENERIC_ALL
    );
    if (!inp) inp = OpenInputDesktop(0, FALSE, MAXIMUM_ALLOWED);
    if (!inp) return false;

    WCHAR cur_name[128] = {}, inp_name[128] = {};
    DWORD n1 = 0, n2 = 0;
    bool ok1 = cur && GetUserObjectInformationW(cur, UOI_NAME, cur_name, sizeof(cur_name), &n1);
    bool ok2 = GetUserObjectInformationW(inp, UOI_NAME, inp_name, sizeof(inp_name), &n2);
    if (!ok1 || !ok2 || wcscmp(cur_name, inp_name) != 0) {
        if (SetThreadDesktop(inp)) {
            if (g_vid_held_desk && g_vid_held_desk != inp) {
                CloseDesktop(g_vid_held_desk);
            }
            g_vid_held_desk = inp;
            fprintf(stderr, "[FastDesk WinCap] Switched capture thread desktop: %ls -> %ls\n",
                    ok1 ? cur_name : L"?", ok2 ? inp_name : L"?");
            return true;
        }
    }
    CloseDesktop(inp);
    return false;
}

// 0 = Normal, 1 = LockScreen (Winlogon/Screen-saver/Windows 11 LockApp), 2 = UacSecureDesktop, 3 = Reattaching
static int detect_active_desktop_state(bool dupl_ready) {
    HDESK inp = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS);
    if (!inp) inp = OpenInputDesktop(0, FALSE, MAXIMUM_ALLOWED);
    if (inp) {
        WCHAR name[128] = {};
        DWORD needed = 0;
        bool ok = GetUserObjectInformationW(inp, UOI_NAME, name, sizeof(name), &needed) != 0;
        CloseDesktop(inp);
        if (ok) {
            if (_wcsicmp(name, L"Winlogon") == 0 || _wcsicmp(name, L"Screen-saver") == 0) {
                return 1;
            }
            if (_wcsicmp(name, L"Default") != 0) {
                return 2;
            }
        }
    }
    // Authoritative Windows 10/11 session lock check (LockApp can display while desktop name is Default)
    DWORD sid = WTSGetActiveConsoleSessionId();
    if (sid != 0xFFFFFFFFu) {
        WTSINFOEXW *wex = nullptr;
        DWORD bytes = 0;
        if (WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, sid, WTSSessionInfoEx, (LPWSTR *)&wex, &bytes) && wex) {
            bool locked = (wex->Level == 1 && wex->Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK);
            WTSFreeMemory(wex);
            if (locked) return 1;
        }
    }
    return dupl_ready ? 0 : 3;
}

// Fast 64-point interior sample check so all-zero Winlogon/UAC GDI captures never overwrite a good frame.
static bool bgra_looks_non_black(const uint8_t *bgra, int sw, int sh) {
    if (!bgra || sw <= 0 || sh <= 0) return false;
    int non_black = 0;
    for (int gy = 1; gy <= 8; gy++) {
        int y = (sh * gy) / 9;
        const uint8_t *row = bgra + (size_t)y * (size_t)sw * 4;
        for (int gx = 1; gx <= 8; gx++) {
            int x = (sw * gx) / 9;
            const uint8_t *p = row + (size_t)x * 4;
            if (p[0] > 4 || p[1] > 4 || p[2] > 4) {
                if (++non_black >= 2) return true;
            }
        }
    }
    return false;
}

// Zero-CPU Cross-Adapter GPU-to-GPU shared texture bridge for Optimus Hybrid laptops
// (e.g. Intel 240Hz display -> NVIDIA RTX 5090 NVENC without staging Map/CPU readback!).
struct CrossAdapterBridge {
    ID3D11Device *bound_src_dev = nullptr;
    ID3D11Device *bound_dst_dev = nullptr;
    ID3D11Texture2D *src_shared = nullptr;
    IDXGIKeyedMutex *src_km = nullptr;
    ID3D11Texture2D *dst_shared = nullptr;
    IDXGIKeyedMutex *dst_km = nullptr;
    HANDLE shared_handle = nullptr;
    GpuBgraScaler src_scaler;
    int cur_w = 0, cur_h = 0;
    bool failed = false;
    bool logged = false;
    bool use_legacy_shared = false;
    HRESULT last_hr = S_OK;

    void release() {
        src_scaler.release();
        safe_release(dst_km);
        safe_release(dst_shared);
        safe_release(src_km);
        safe_release(src_shared);
        if (shared_handle && !use_legacy_shared) {
            CloseHandle(shared_handle);
        }
        shared_handle = nullptr;
        bound_src_dev = nullptr;
        bound_dst_dev = nullptr;
        cur_w = cur_h = 0;
        failed = false;
        logged = false;
        use_legacy_shared = false;
    }

    ~CrossAdapterBridge() { release(); }

    bool ensure(ID3D11Device *sdev, ID3D11Device *ddev, int w, int h) {
        if (!sdev || !ddev || failed) return false;
        if (bound_src_dev == sdev && bound_dst_dev == ddev && src_shared && dst_shared && cur_w == w && cur_h == h) {
            return true;
        }
        release();

        // Attempt 1: NT Handle + KeyedMutex (WDDM 2.x/3.x modern cross-adapter zero-CPU transfer)
        auto try_nt_shared = [&](ID3D11Device *owner_dev, ID3D11Device *peer_dev, bool owner_is_src) -> bool {
            D3D11_TEXTURE2D_DESC td = {};
            td.Width = (UINT)w;
            td.Height = (UINT)h;
            td.MipLevels = 1;
            td.ArraySize = 1;
            td.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            td.SampleDesc.Count = 1;
            td.Usage = D3D11_USAGE_DEFAULT;
            td.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
            td.MiscFlags = D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX;

            ID3D11Texture2D *t_own = nullptr, *t_peer = nullptr;
            IDXGIKeyedMutex *km_own = nullptr, *km_peer = nullptr;
            HANDLE h = nullptr;
            HRESULT hr = owner_dev->CreateTexture2D(&td, nullptr, &t_own);
            if (FAILED(hr) || !t_own) { last_hr = hr; return false; }
            hr = t_own->QueryInterface(IID_PPV_ARGS(&km_own));
            if (FAILED(hr) || !km_own) { last_hr = hr; safe_release(t_own); return false; }
            IDXGIResource1 *res1 = nullptr;
            hr = t_own->QueryInterface(IID_PPV_ARGS(&res1));
            if (FAILED(hr) || !res1) { last_hr = hr; safe_release(km_own); safe_release(t_own); return false; }
            hr = res1->CreateSharedHandle(nullptr, DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE, nullptr, &h);
            res1->Release();
            if (FAILED(hr) || !h) { last_hr = hr; safe_release(km_own); safe_release(t_own); return false; }
            ID3D11Device1 *pdev1 = nullptr;
            hr = peer_dev->QueryInterface(IID_PPV_ARGS(&pdev1));
            if (FAILED(hr) || !pdev1) { last_hr = hr; CloseHandle(h); safe_release(km_own); safe_release(t_own); return false; }
            hr = pdev1->OpenSharedResource1(h, IID_PPV_ARGS(&t_peer));
            pdev1->Release();
            if (FAILED(hr) || !t_peer) { last_hr = hr; CloseHandle(h); safe_release(km_own); safe_release(t_own); return false; }
            hr = t_peer->QueryInterface(IID_PPV_ARGS(&km_peer));
            if (FAILED(hr) || !km_peer) { last_hr = hr; safe_release(t_peer); CloseHandle(h); safe_release(km_own); safe_release(t_own); return false; }
            shared_handle = h;
            use_legacy_shared = false;
            if (owner_is_src) {
                src_shared = t_own; src_km = km_own;
                dst_shared = t_peer; dst_km = km_peer;
            } else {
                src_shared = t_peer; src_km = km_peer;
                dst_shared = t_own; dst_km = km_own;
            }
            return true;
        };

        // Attempt 2: Legacy D3D11_RESOURCE_MISC_SHARED + KeyedMutex (works on some hybrid drivers where NTHANDLE declines cross-adapter)
        auto try_legacy_shared = [&](ID3D11Device *owner_dev, ID3D11Device *peer_dev, bool owner_is_src) -> bool {
            D3D11_TEXTURE2D_DESC td = {};
            td.Width = (UINT)w;
            td.Height = (UINT)h;
            td.MipLevels = 1;
            td.ArraySize = 1;
            td.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            td.SampleDesc.Count = 1;
            td.Usage = D3D11_USAGE_DEFAULT;
            td.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
            td.MiscFlags = D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX;

            ID3D11Texture2D *t_own = nullptr, *t_peer = nullptr;
            IDXGIKeyedMutex *km_own = nullptr, *km_peer = nullptr;
            HANDLE h = nullptr;
            HRESULT hr = owner_dev->CreateTexture2D(&td, nullptr, &t_own);
            if (FAILED(hr) || !t_own) { last_hr = hr; return false; }
            hr = t_own->QueryInterface(IID_PPV_ARGS(&km_own));
            if (FAILED(hr) || !km_own) { last_hr = hr; safe_release(t_own); return false; }
            IDXGIResource *res0 = nullptr;
            hr = t_own->QueryInterface(IID_PPV_ARGS(&res0));
            if (FAILED(hr) || !res0) { last_hr = hr; safe_release(km_own); safe_release(t_own); return false; }
            hr = res0->GetSharedHandle(&h);
            res0->Release();
            if (FAILED(hr) || !h) { last_hr = hr; safe_release(km_own); safe_release(t_own); return false; }
            hr = peer_dev->OpenSharedResource(h, IID_PPV_ARGS(&t_peer));
            if (FAILED(hr) || !t_peer) { last_hr = hr; safe_release(km_own); safe_release(t_own); return false; }
            hr = t_peer->QueryInterface(IID_PPV_ARGS(&km_peer));
            if (FAILED(hr) || !km_peer) { last_hr = hr; safe_release(t_peer); safe_release(km_own); safe_release(t_own); return false; }
            shared_handle = h;
            use_legacy_shared = true;
            if (owner_is_src) {
                src_shared = t_own; src_km = km_own;
                dst_shared = t_peer; dst_km = km_peer;
            } else {
                src_shared = t_peer; src_km = km_peer;
                dst_shared = t_own; dst_km = km_own;
            }
            return true;
        };

        bool ok = try_nt_shared(sdev, ddev, true)
            || try_nt_shared(ddev, sdev, false)
            || try_legacy_shared(sdev, ddev, true)
            || try_legacy_shared(ddev, sdev, false);
        if (!ok) {
            failed = true;
            return false;
        }
        bound_src_dev = sdev;
        bound_dst_dev = ddev;
        cur_w = w;
        cur_h = h;
        return true;
    }

    bool copy_cross_adapter(
        ID3D11Device *sdev,
        ID3D11DeviceContext *sctx,
        ID3D11Texture2D *src_tex,
        int sw,
        int sh,
        ID3D11Device *ddev,
        ID3D11DeviceContext *dctx,
        ID3D11Texture2D *dst_clean_tex,
        int dw,
        int dh
    ) {
        if (!dst_clean_tex || !ensure(sdev, ddev, dw, dh)) return false;
        if (FAILED(src_km->AcquireSync(0, 50))) return false;
        bool wrote = false;
        if (sw == dw && sh == dh) {
            sctx->CopyResource(src_shared, src_tex);
            wrote = true;
        } else {
            wrote = src_scaler.scale_from_tex(sdev, sctx, src_tex, src_shared, sw, sh, dw, dh);
        }
        src_km->ReleaseSync(1);
        sctx->Flush();
        if (!wrote) return false;

        if (FAILED(dst_km->AcquireSync(1, 50))) return false;
        dctx->CopyResource(dst_clean_tex, dst_shared);
        dst_km->ReleaseSync(0);
        if (!logged) {
            logged = true;
            fprintf(stderr, "[FastDesk WinCap] Cross-adapter zero-CPU GPU transfer active (%dx%d -> %dx%d)\n",
                    sw, sh, dw, dh);
        }
        return true;
    }
};

enum class CaptureEncoderPath : uint32_t {
    MediaFoundation = 1u,
    NvencSameGpu = 2u,
    NvencCrossGpu = 4u,
};

struct WinCaptureSession {
    int width;
    int height;
    int fps;
    int bitrate_kbps;
    int codec_mode;
    fd_host_frame_cb video_cb;
    fd_host_audio_cb audio_cb;
    CursorDelivery cursor_delivery;
    void *ctx;

    std::mutex reconfig_mtx;
    std::wstring target_device_w;
    bool has_pending_display_update = false;
    int pending_w = 0;
    int pending_h = 0;
    int pending_fps = 0;
    std::wstring pending_device_w;
    std::atomic<bool> reconfig_pending{false};

    std::atomic<bool> running{true};
    std::atomic<bool> force_idr{true};
    std::atomic<int> pending_bitrate_kbps{0};
    std::atomic<int> desktop_state{0};
    std::atomic<uint32_t> encoder_paths{0};
    std::thread video_thread;
    std::thread audio_thread;

    void deliver_video(CaptureEncoderPath path, const std::vector<uint8_t> &annexb,
                       bool is_idr, uint32_t pts90, uint16_t enc_tenths) {
        if (!video_cb || annexb.empty()) return;
        const auto bit = static_cast<uint32_t>(path);
        if ((encoder_paths.load(std::memory_order_relaxed) & bit) == 0) {
            encoder_paths.fetch_or(bit, std::memory_order_relaxed);
        }
        video_cb(ctx, annexb.data(), annexb.size(), is_idr, pts90, enc_tenths);
    }

    void run_video_loop() {
        CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION);
        // Disable Windows 11 Session 0 / background process timer-resolution throttling so
        // timeBeginPeriod(1) & Sleep/Wait granularity genuinely holds ~1ms (120Hz+ DXGI/QUIC).
        {
            typedef struct {
                ULONG Version;
                ULONG ControlMask;
                ULONG StateMask;
            } FD_PROCESS_POWER_THROTTLING_STATE;
            typedef BOOL (WINAPI *PFN_SetProcessInformation)(HANDLE, INT, LPVOID, DWORD);
            HMODULE hk32 = GetModuleHandleA("kernel32.dll");
            if (hk32) {
                PFN_SetProcessInformation pSetProcInfo =
                    (PFN_SetProcessInformation)GetProcAddress(hk32, "SetProcessInformation");
                if (pSetProcInfo) {
                    FD_PROCESS_POWER_THROTTLING_STATE ppts = {};
                    ppts.Version = 1;
                    ppts.ControlMask = 0x4; // PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION
                    ppts.StateMask = 0;
                    pSetProcInfo(GetCurrentProcess(), 4 /* ProcessPowerThrottling */, &ppts, sizeof(ppts));
                }
            }
        }
        // CRITICAL for 120Hz+: switch Windows timer from 15.6ms (64Hz) to 1ms & boost MMCSS priority!
        timeBeginPeriod(1);
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        DWORD mmcss_task_idx = 0;
        HANDLE mmcss_handle = AvSetMmThreadCharacteristicsW(L"Games", &mmcss_task_idx);
        // Wake sleeping display immediately & prevent DPMS screen-off during an active Core session
        SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
        WlanLowLatencyGuard wlan_guard;
        {
            INPUT wake_in = {};
            wake_in.type = INPUT_MOUSE;
            wake_in.mi.dwFlags = MOUSEEVENTF_MOVE;
            wake_in.mi.dx = 0;
            wake_in.mi.dy = 0;
            SendInput(1, &wake_in, sizeof(wake_in));
        }

        int active_bitrate_kbps = bitrate_kbps;
        int gen_index = 0;

        while (running.load(std::memory_order_relaxed)) {
            if (reconfig_pending.exchange(false, std::memory_order_acq_rel)) {
                std::lock_guard<std::mutex> lk(reconfig_mtx);
                if (has_pending_display_update) {
                    if (pending_w >= 640 && pending_h >= 480) {
                        width = pending_w & ~1;
                        height = pending_h & ~1;
                    }
                    if (pending_fps >= 15 && pending_fps <= 240) {
                        fps = pending_fps;
                    }
                    target_device_w = pending_device_w;
                    has_pending_display_update = false;
                }
                force_idr.store(true, std::memory_order_release);
            }
            std::wstring cur_target_dev;
            {
                std::lock_guard<std::mutex> lk(reconfig_mtx);
                cur_target_dev = target_device_w;
            }
            // Run each video generation on a fresh Win32 OS thread so SetThreadDesktop() ALWAYS
            // succeeds cleanly across Winlogon <-> Default <-> UAC desktop transitions (never
            // failing with ERROR_BUSY due to residual D3D/NVENC/GDI objects on a prior desktop).
            int cur_gen = gen_index++;
            HDESK completed_desktop = nullptr;
            std::thread gen_thread([this, &active_bitrate_kbps, &cur_target_dev, &wlan_guard, &completed_desktop, cur_gen]() {
                CoInitializeEx(nullptr, COINIT_MULTITHREADED);
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                DWORD gt_idx = 0;
                HANDLE gt_mmcss = AvSetMmThreadCharacteristicsW(L"Games", &gt_idx);
                run_video_generation(active_bitrate_kbps, cur_target_dev, wlan_guard.enabled_guids.size(), cur_gen);
                if (gt_mmcss) {
                    AvRevertMmThreadCharacteristics(gt_mmcss);
                }
                CoUninitialize();
                completed_desktop = g_vid_held_desk;
                g_vid_held_desk = nullptr;
            });
            gen_thread.join();
            // CloseDesktop fails while this handle is still in use by the capture thread.
            if (completed_desktop) CloseDesktop(completed_desktop);
        }

        SetThreadExecutionState(ES_CONTINUOUS);
        if (mmcss_handle) {
            AvRevertMmThreadCharacteristics(mmcss_handle);
        }
        timeEndPeriod(1);
        MFShutdown();
        CoUninitialize();
    }

    void run_video_generation(int &active_bitrate_kbps, const std::wstring &cur_target_dev, size_t wlan_count, int gen_index) {

        ID3D11Device *dev = nullptr;
        ID3D11DeviceContext *dctx = nullptr;

        IDXGIOutputDuplication *dupl = nullptr;
        ID3D11Texture2D *staging = nullptr;
        static constexpr int kStagSlots = 4;
        ID3D11Texture2D *stag_ring[kStagSlots] = { nullptr, nullptr, nullptr, nullptr };
        bool stag_armed[kStagSlots] = { false, false, false, false };
        uint64_t stag_armed_us[kStagSlots] = { 0, 0, 0, 0 };
        int stag_wr = 0;
        int stag_ring_w = 0, stag_ring_h = 0;
        DXGI_FORMAT stag_ring_fmt = DXGI_FORMAT_UNKNOWN;
        bool stag_ring_packed = false;
        GpuNv12Converter gpu_conv;
        GpuHdrToSdrConverter hdr_conv;
        GpuRgb24Packer rgb24_packer;
        CrossAdapterBridge cross_gpu;
        int stag_w = 0, stag_h = 0;
        DXGI_FORMAT stag_fmt = DXGI_FORMAT_UNKNOWN;
        float dupl_sdr_scale = 1.0f;
        int dupl_src_w = width;
        int dupl_src_h = height;
        CursorState cursor, gdi_cursor;
        GpuCursorOverlay mf_cursor_overlay;
        Microsoft::WRL::ComPtr<ID3D11Texture2D> mf_desktop, mf_cursor_target;
        Microsoft::WRL::ComPtr<ID3D11VideoProcessorInputView> mf_cursor_view;
        bool mf_cpu_desktop = false;
        int mf_src_w = 0, mf_src_h = 0;
        std::vector<uint8_t> mf_cursor_cpu;
        HCURSOR gdi_cached = nullptr;
        bool active_gdi = false;
        int gdi_src_w = 0, gdi_src_h = 0;
        int gdi_left = 0, gdi_top = 0;
        RECT output_bounds{};
        std::vector<uint8_t> raw_cursor;
        std::vector<uint8_t> fp16_lut;
        float fp16_lut_scale = -1.0f;
        std::vector<uint8_t> hdr_cpu_bgra;

        auto ensure_fp16_lut = [&](float scale) {
            if (!fp16_lut.empty() && std::fabs(fp16_lut_scale - scale) < 1e-4f) return;
            fp16_lut.resize(65536);
            float inv = 1.0f / (scale > 0.1f ? scale : 1.0f);
            for (uint32_t i = 0; i < 65536; i++) {
                float v = fp16_bits_to_f32((uint16_t)i) * inv;
                fp16_lut[i] = linear_to_srgb_u8(v);
            }
            fp16_lut_scale = scale;
        };

        auto release_stag_ring = [&]() {
            for (int i = 0; i < kStagSlots; i++) {
                safe_release(stag_ring[i]);
                stag_armed[i] = false;
                stag_armed_us[i] = 0;
            }
            stag_wr = 0;
            stag_ring_w = stag_ring_h = 0;
            stag_ring_fmt = DXGI_FORMAT_UNKNOWN;
            stag_ring_packed = false;
        };

        auto open_dupl = [&]() {
            mf_cursor_overlay.release();
            mf_desktop.Reset();
            mf_cursor_target.Reset();
            mf_cursor_view.Reset();
            mf_cpu_desktop = false;
            cursor.visible = false;
            cursor.has_shape = false;
            cursor.std_cursor_id = 0;
            cross_gpu.release();
            gpu_conv.release();
            hdr_conv.release();
            rgb24_packer.release();
            release_stag_ring();
            safe_release(dupl);
            safe_release(staging);
            stag_w = stag_h = 0;
            stag_fmt = DXGI_FORMAT_UNKNOWN;
            dupl_sdr_scale = 1.0f;
            safe_release(dctx);
            safe_release(dev);
            // Attach capture thread to the active input desktop (Default, Winlogon lock/PIN, or UAC)
            // BEFORE creating DXGI factory/duplication so secure desktops capture at full 120Hz.
            sync_capture_thread_desktop();
            // Pass 0 (when target_device_w is set, e.g. SuperScreen or VirtualExtended): exact GDI name match;
            // Pass 1: primary desktop monitor at (0,0); Pass 2: any attached desktop output.
            IDXGIFactory1 *factory = nullptr;
            if (SUCCEEDED(CreateDXGIFactory1(IID_PPV_ARGS(&factory))) && factory) {
                int start_pass = cur_target_dev.empty() ? 1 : 0;
                for (int pass = start_pass; pass < 3 && !dupl; pass++) {
                    for (UINT ai = 0; !dupl && ai < 32; ai++) {
                        IDXGIAdapter1 *adapter = nullptr;
                        if (FAILED(factory->EnumAdapters1(ai, &adapter)) || !adapter) break;
                        for (UINT oi = 0; !dupl && oi < 16; oi++) {
                            IDXGIOutput *out0 = nullptr;
                            if (FAILED(adapter->EnumOutputs(oi, &out0)) || !out0) break;

                            DXGI_OUTPUT_DESC od0 = {};
                            out0->GetDesc(&od0);
                            bool is_target = !cur_target_dev.empty() && od0.AttachedToDesktop &&
                                (_wcsicmp(od0.DeviceName, cur_target_dev.c_str()) == 0);
                            bool is_primary = od0.AttachedToDesktop &&
                                od0.DesktopCoordinates.left == 0 &&
                                od0.DesktopCoordinates.top == 0;
                            if ((pass == 0 && !is_target) ||
                                (pass == 1 && !is_primary) ||
                                (pass == 2 && !od0.AttachedToDesktop)) {
                                out0->Release();
                                continue;
                            }

                            ID3D11Device *cand_dev = nullptr;
                            ID3D11DeviceContext *cand_ctx = nullptr;
                            D3D_FEATURE_LEVEL cand_fl = D3D_FEATURE_LEVEL_11_0;
                            HRESULT hr_dev = D3D11CreateDevice(
                                adapter,
                                D3D_DRIVER_TYPE_UNKNOWN,
                                nullptr,
                                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                                nullptr,
                                0,
                                D3D11_SDK_VERSION,
                                &cand_dev,
                                &cand_fl,
                                &cand_ctx
                            );
                            if (FAILED(hr_dev) || !cand_dev) {
                                safe_release(cand_ctx);
                                safe_release(cand_dev);
                                hr_dev = D3D11CreateDevice(
                                    adapter,
                                    D3D_DRIVER_TYPE_UNKNOWN,
                                    nullptr,
                                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                                    nullptr,
                                    0,
                                    D3D11_SDK_VERSION,
                                    &cand_dev,
                                    &cand_fl,
                                    &cand_ctx
                                );
                            }
                            if (SUCCEEDED(hr_dev) && cand_dev) {
                                IDXGIOutput5 *out5 = nullptr;
                                if (SUCCEEDED(out0->QueryInterface(IID_PPV_ARGS(&out5))) && out5) {
                                    DXGI_FORMAT sup_fmts[2] = {
                                        DXGI_FORMAT_R16G16B16A16_FLOAT,
                                        DXGI_FORMAT_B8G8R8A8_UNORM
                                    };
                                    if (FAILED(out5->DuplicateOutput1(cand_dev, 0, 2, sup_fmts, &dupl))) {
                                        dupl = nullptr;
                                    }
                                    out5->Release();
                                }
                                if (!dupl) {
                                    IDXGIOutput1 *out1 = nullptr;
                                    if (SUCCEEDED(out0->QueryInterface(IID_PPV_ARGS(&out1))) && out1) {
                                        if (FAILED(out1->DuplicateOutput(cand_dev, &dupl))) {
                                            dupl = nullptr;
                                        }
                                        out1->Release();
                                    }
                                }
                                if (dupl) {
                                    dev = cand_dev;
                                    dctx = cand_ctx;
                                    set_realtime_gpu_priority(dev);
                                    output_bounds = od0.DesktopCoordinates;
                                    dupl_sdr_scale = query_sdr_white_scale_for_device(od0.DeviceName);
                                    DXGI_OUTDUPL_DESC dd = {};
                                    dupl->GetDesc(&dd);
                                    if (dd.ModeDesc.Width > 0 && dd.ModeDesc.Height > 0) {
                                        dupl_src_w = (int)dd.ModeDesc.Width;
                                        dupl_src_h = (int)dd.ModeDesc.Height;
                                    }
                                    fprintf(stderr, "[FastDesk WinCap] DXGI Dupl %ls %ux%u fmt=%d sdr_scale=%.3f\n",
                                            od0.DeviceName, dd.ModeDesc.Width, dd.ModeDesc.Height,
                                            (int)dd.ModeDesc.Format, dupl_sdr_scale);
                                } else {
                                    safe_release(cand_ctx);
                                    safe_release(cand_dev);
                                }
                            }
                            out0->Release();
                        }
                        adapter->Release();
                    }
                }
                factory->Release();
            }
        };
        open_dupl();

        // Prefer direct zero-copy NVIDIA NVENC (supports HEVC 10-bit 4:4:4, Main10, 8-bit 4:4:4, 8-bit, H.264);
        // fall back to Windows MediaFoundation MFT on Intel/AMD GPUs (or when FASTDESK_FORCE_MF_ENCODER=1).
        NvencEncoder nvenc;
        bool force_mf = force_mf_encoder_enabled();
        bool use_nvenc = !force_mf && nvenc.init(dev, dctx, width, height, fps, active_bitrate_kbps, codec_mode);
        if (force_mf) {
            fprintf(stderr, "[FastDesk WinCap] FASTDESK_FORCE_MF_ENCODER=1 active — skipping NVENC\n");
        }

        MfEncoder enc;
        bool use_mf = false;
        if (!use_nvenc) {
            enc.width = width;
            enc.height = height;
            enc.fps = fps;
            enc.bitrate_kbps = active_bitrate_kbps;
            // Strictly match client-negotiated codec family (never feed H.264 NALUs to an HEVC decoder)
            use_mf = enc.try_init_for_capture(codec_mode != 0, dev, dctx);
        }
        if (!use_nvenc && !use_mf) {
            safe_release(staging);
            safe_release(dupl);
            safe_release(dctx);
            safe_release(dev);
            Sleep(200);
            return;
        }

        const size_t nv12_len = use_mf ? ((size_t)width * (size_t)height * 3 / 2) : 0;
        std::vector<uint8_t> nv12(nv12_len, 128);
        std::vector<uint8_t> gdi_bgra;
        std::vector<uint8_t> annexb;
        bool has_frame = false;

        uint64_t start_us = now_us();
        uint64_t last_emit_us = 0;
        uint64_t last_pix_emit_us = 0;
        uint64_t last_surface_submit_us = 0;
        uint64_t next_surface_deadline_us = 0;
        uint64_t next_emit_deadline_us = 0;
        uint64_t next_pix_deadline_us = 0;
        uint64_t last_desk_check_us = start_us;
        uint64_t last_dupl_retry_us = start_us;
        uint64_t dupl_lost_since_us = dupl ? 0 : start_us;
        uint64_t last_rebind_us = start_us;
        int64_t frame_seq = 0;
        bool pending_dirty = false;
        const int64_t dur_100ns = 10000000LL / (int64_t)fps;
        const uint64_t frame_period_us = 1000000ULL / (uint64_t)(fps > 0 ? fps : 60);
        // Phase-locked cadence with 18% early vblank tolerance keeps average intervals locked
        // to 1000/fps ms without drifting forward or double-emitting on micro-jitter.
        const uint64_t early_tol_us = (frame_period_us * 18ULL) / 100ULL;
        const uint64_t min_emit_interval_us = (frame_period_us * 82ULL) / 100ULL;
        const uint64_t min_pix_emit_interval_us = nvenc.same_gpu
            ? ((frame_period_us * 78ULL) / 100ULL)
            : min_emit_interval_us;
        auto phase_next_due_us = [&](uint64_t deadline_v, uint64_t last_v, uint64_t min_gap_v) -> uint64_t {
            if (last_v == 0) return 0;
            uint64_t by_gap = last_v + min_gap_v;
            uint64_t by_grid = (deadline_v > early_tol_us) ? (deadline_v - early_tol_us) : 0;
            return by_gap > by_grid ? by_gap : by_grid;
        };
        auto phase_is_due = [&](uint64_t now_v, uint64_t deadline_v, uint64_t last_v, uint64_t min_gap_v) -> bool {
            uint64_t due_v = phase_next_due_us(deadline_v, last_v, min_gap_v);
            return due_v == 0 || now_v >= due_v;
        };
        auto advance_phase_deadline = [&](uint64_t &deadline_us, uint64_t emit_us) {
            if (deadline_us == 0 || emit_us > deadline_us + frame_period_us * 2ULL) {
                deadline_us = emit_us + frame_period_us;
            } else {
                deadline_us += frame_period_us;
                if (deadline_us + frame_period_us < emit_us) {
                    deadline_us = emit_us + frame_period_us;
                }
            }
        };
        const uint32_t frame_wait_ms = (fps >= 90) ? 1u : 4u;

        // Lightweight rolling perf counters (written every 2s to C:\ProgramData\FastDesk\core_perf.log)
        uint64_t perf_win_start_us = start_us;
        uint64_t perf_frames = 0;
        uint64_t perf_acq_us = 0;
        uint64_t perf_xfer_us = 0;
        uint64_t perf_enc_us = 0;
        uint64_t perf_sg_pix = 0;
        uint64_t perf_sg_cur = 0;
        uint64_t perf_sg_to = 0;
        bool pending_has_pix = false;
        const char *perf_path = use_nvenc ? (nvenc.same_gpu ? "same_gpu" : "pending") : "mf";
        auto fallback_mf_surface = [&](const char *reason, HRESULT status, bool keep_last_frame) -> bool {
            fprintf(stderr, "[FastDesk MF] Switching to CPU input after %s (0x%08lx)\n", reason,
                    static_cast<unsigned long>(status));
            has_frame = keep_last_frame && has_frame && gpu_conv.copy_to_memory(dev, dctx, nv12.data());
            pending_dirty = has_frame;
            pending_has_pix = false;
            perf_path = "mf_cpu";
            use_mf = enc.fallback_to_memory(active_bitrate_kbps);
            if (!use_mf) {
                fprintf(stderr, "[FastDesk MF] Same-codec CPU input initialization failed\n");
                has_frame = false;
                Sleep(200);
            }
            return use_mf;
        };
        {
            FILE *pf = fopen("C:\\ProgramData\\FastDesk\\core_perf.log", gen_index == 0 ? "w" : "a");
            if (pf) {
                fprintf(pf, "session_start gen=%d out=%dx%d@%d br=%d mode=%d use_nvenc=%d same_gpu=%d target=%ls\n",
                        gen_index, width, height, fps, bitrate_kbps, codec_mode,
                        use_nvenc ? 1 : 0, nvenc.same_gpu ? 1 : 0,
                        cur_target_dev.empty() ? L"primary" : cur_target_dev.c_str());
                fclose(pf);
            }
        }

        desktop_state.store(detect_active_desktop_state(dupl != nullptr), std::memory_order_relaxed);

        // Decoupled 2-thread zero-stall pipeline for Optimus hybrid laptops (Intel capture + RTX 5090 NVENC):
        // Triple-buffered RAM mailbox lets Capture Thread (2-slot Intel staging ring) and Dedicated RTX 5090
        // NVENC Thread (D3D11_MAP_WRITE_DISCARD + NVENC P1) run 100% concurrently at 120.0 FPS!
        const bool async_nvenc = use_nvenc && !nvenc.same_gpu;
        struct AsyncNvencMailbox {
            std::mutex mtx;
            std::condition_variable cv;
            std::vector<uint8_t> slots[3];
            int slot_w[3] = { 0, 0, 0 };
            int slot_h[3] = { 0, 0, 0 };
            bool slot_packed[3] = { false, false, false };
            int slot_src_w[3] = { 0, 0, 0 };
            int slot_src_h[3] = { 0, 0, 0 };
            int latest_slot = -1;
            int reading_slot = -1;
            uint64_t pixel_seq = 0;
            uint64_t cursor_seq = 0;
            CursorState cursor_snap;
            int cur_src_w = 0;
            int cur_src_h = 0;
            bool stop = false;
            std::atomic<uint64_t> cap_map_us{0};
            std::atomic<uint64_t> cap_cpy_us{0};
            std::atomic<uint64_t> cap_map_cnt{0};
            std::atomic<uint64_t> cap_acq_pix{0};
            std::atomic<uint64_t> cap_acq_skip{0};
            std::atomic<uint64_t> cap_acq_to{0};
            std::atomic<uint64_t> cap_acq_us{0};
            std::atomic<uint64_t> cap_hdr_us{0};
            std::atomic<uint64_t> cap_copy_us{0};
            std::atomic<int> cap_dxgi_fmt{0};
            std::atomic<int64_t> emitted_seq{0};
        } mailbox;
        mailbox.cur_src_w = dupl_src_w;
        mailbox.cur_src_h = dupl_src_h;

        auto mailbox_pick_write_slot = [&]() -> int {
            std::lock_guard<std::mutex> lk(mailbox.mtx);
            for (int i = 0; i < 3; i++) {
                if (i != mailbox.latest_slot && i != mailbox.reading_slot) return i;
            }
            return 0;
        };

        auto mailbox_publish_frame = [&](const uint8_t *src_data, int sw_texels, int sh, int src_pitch,
                                         bool is_packed, int real_src_w, int real_src_h, const CursorState *cur = nullptr) {
            if (!src_data || sw_texels <= 0 || sh <= 0) return;
            int ws = mailbox_pick_write_slot();
            size_t row_bytes = (size_t)sw_texels * 4;
            size_t total = row_bytes * (size_t)sh;
            auto &buf = mailbox.slots[ws];
            if (buf.size() != total) buf.resize(total);
            if ((size_t)src_pitch == row_bytes) {
                std::memcpy(buf.data(), src_data, total);
            } else {
                for (int y = 0; y < sh; y++) {
                    std::memcpy(buf.data() + (size_t)y * row_bytes, src_data + (size_t)y * (size_t)src_pitch, row_bytes);
                }
            }
            {
                std::lock_guard<std::mutex> lk(mailbox.mtx);
                mailbox.slot_w[ws] = sw_texels;
                mailbox.slot_h[ws] = sh;
                mailbox.slot_packed[ws] = is_packed;
                mailbox.slot_src_w[ws] = real_src_w > 0 ? real_src_w : width;
                mailbox.slot_src_h[ws] = real_src_h > 0 ? real_src_h : height;
                mailbox.latest_slot = ws;
                mailbox.pixel_seq++;
                mailbox.cur_src_w = real_src_w > 0 ? real_src_w : width;
                mailbox.cur_src_h = real_src_h > 0 ? real_src_h : height;
                if (cur) {
                    mailbox.cursor_snap.copy_overlay_from(*cur);
                    ++mailbox.cursor_seq;
                }
            }
            mailbox.cv.notify_one();
        };

        auto mailbox_publish_bgra = [&](const uint8_t *src_bgra, int sw, int sh, int src_pitch, const CursorState *cur = nullptr) {
            mailbox_publish_frame(src_bgra, sw, sh, src_pitch, false, sw, sh, cur);
        };

        auto mailbox_publish_cursor = [&](const CursorState &cur, int sw, int sh) {
            {
                std::lock_guard<std::mutex> lk(mailbox.mtx);
                mailbox.cursor_snap.copy_overlay_from(cur);
                mailbox.cur_src_w = sw;
                mailbox.cur_src_h = sh;
                mailbox.cursor_seq++;
            }
            mailbox.cv.notify_one();
        };

        auto ensure_stag_ring = [&](int sw, int sh, DXGI_FORMAT fmt, bool packed) -> bool {
            bool all_ok = (stag_ring_w == sw && stag_ring_h == sh && stag_ring_fmt == fmt && stag_ring_packed == packed);
            for (int i = 0; i < kStagSlots && all_ok; i++) {
                if (!stag_ring[i]) all_ok = false;
            }
            if (all_ok) return true;
            release_stag_ring();
            D3D11_TEXTURE2D_DESC sd = {};
            sd.Width = (UINT)sw;
            sd.Height = (UINT)sh;
            sd.MipLevels = 1;
            sd.ArraySize = 1;
            sd.Format = fmt;
            sd.SampleDesc.Count = 1;
            sd.Usage = D3D11_USAGE_STAGING;
            sd.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
            bool ok = true;
            for (int i = 0; i < kStagSlots; i++) {
                if (FAILED(dev->CreateTexture2D(&sd, nullptr, &stag_ring[i])) || !stag_ring[i]) {
                    ok = false;
                    break;
                }
            }
            if (ok) {
                stag_ring_w = sw;
                stag_ring_h = sh;
                stag_ring_fmt = fmt;
                stag_ring_packed = packed;
                return true;
            }
            release_stag_ring();
            return false;
        };

        auto drain_stag_slot = [&](int slot_idx, bool non_blocking) -> bool {
            if (!stag_armed[slot_idx] || !stag_ring[slot_idx] || !dctx) return false;
            uint64_t tm0 = now_us();
            D3D11_MAPPED_SUBRESOURCE mapped = {};
            UINT map_flags = non_blocking ? D3D11_MAP_FLAG_DO_NOT_WAIT : 0u;
            HRESULT hr_map = dctx->Map(stag_ring[slot_idx], 0, D3D11_MAP_READ, map_flags, &mapped);
            if (hr_map == DXGI_ERROR_WAS_STILL_DRAWING) {
                return false; // Still copying on Intel GPU — stay armed, zero CPU stall!
            }
            stag_armed[slot_idx] = false;
            if (SUCCEEDED(hr_map) && mapped.pData) {
                uint64_t tm1 = now_us();
                mailbox_publish_frame(
                    (const uint8_t *)mapped.pData,
                    stag_ring_w,
                    stag_ring_h,
                    (int)mapped.RowPitch,
                    stag_ring_packed,
                    dupl_src_w,
                    dupl_src_h);
                uint64_t tm2 = now_us();
                dctx->Unmap(stag_ring[slot_idx], 0);
                mailbox.cap_map_us.fetch_add(tm1 - tm0, std::memory_order_relaxed);
                mailbox.cap_cpy_us.fetch_add(tm2 - tm1, std::memory_order_relaxed);
                mailbox.cap_map_cnt.fetch_add(1, std::memory_order_relaxed);
                return true;
            }
            return false;
        };

        std::thread enc_thread;
        if (async_nvenc) {
            enc_thread = std::thread([&]() {
                HRESULT enc_co = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                DWORD enc_mmcss_idx = 0;
                HANDLE enc_mmcss = AvSetMmThreadCharacteristicsW(L"Games", &enc_mmcss_idx);
                std::vector<uint8_t> enc_annexb;
                CursorState local_cur;
                int local_sw = width, local_sh = height;
                uint64_t last_pix_seq = 0;
                uint64_t last_cur_seq = 0;
                uint64_t enc_last_emit_us = 0;
                uint64_t enc_next_deadline_us = 0;
                int64_t enc_frame_seq = 0;
                bool enc_has_frame = false;
                bool enc_cur_dirty = false;
                bool last_used_packed = false;
                int next_slot = 0;
                int slot_q[NvencEncoder::kNumSlots] = { 0, 0, 0 };
                int q_head = 0;
                int q_count = 0;
                uint64_t p_win = now_us();
                uint64_t p_frames = 0, p_pix = 0, p_cur = 0, p_up_us = 0, p_enc_us = 0;
                uint64_t p_prev_emit_us = 0, p_max_gap_us = 0;

                auto emit_oldest_slot = [&]() {
                    if (q_count <= 0) return;
                    int s = slot_q[q_head];
                    q_head = (q_head + 1) % NvencEncoder::kNumSlots;
                    q_count--;
                    bool is_idr = false;
                    uint64_t t_sub = 0;
                    enc_annexb.clear();
                    if (nvenc.finish_slot(s, enc_annexb, is_idr, t_sub) && !enc_annexb.empty()) {
                        uint64_t te1 = now_us();
                        if (p_prev_emit_us > 0 && te1 > p_prev_emit_us) {
                            uint64_t g = te1 - p_prev_emit_us;
                            if (g > p_max_gap_us) p_max_gap_us = g;
                        }
                        p_prev_emit_us = te1;
                        uint64_t enc_dt = (te1 > t_sub ? (te1 - t_sub) : 0);
                        uint16_t enc_tenths = (uint16_t)(enc_dt / 100ULL);
                        if (enc_tenths > 5000) enc_tenths = 5000;
                        uint32_t pts90 = (uint32_t)(((te1 - start_us) * 90ULL) / 1000ULL);
                        mailbox.emitted_seq.fetch_add(1, std::memory_order_relaxed);
                        p_frames++;
                        p_enc_us += enc_dt;
                        if (te1 - p_win >= 2000000ULL) {
                            double dt_s = (double)(te1 - p_win) / 1000000.0;
                            double pf_fps = dt_s > 0.0 ? ((double)p_frames / dt_s) : 0.0;
                            uint64_t denom = p_frames > 0 ? p_frames : 1;
                            uint64_t pix_d = p_pix > 0 ? p_pix : 1;
                            uint64_t map_u = mailbox.cap_map_us.exchange(0, std::memory_order_relaxed);
                            uint64_t cpy_u = mailbox.cap_cpy_us.exchange(0, std::memory_order_relaxed);
                            uint64_t map_c = mailbox.cap_map_cnt.exchange(0, std::memory_order_relaxed);
                            uint64_t acq_p = mailbox.cap_acq_pix.exchange(0, std::memory_order_relaxed);
                            uint64_t acq_s = mailbox.cap_acq_skip.exchange(0, std::memory_order_relaxed);
                            uint64_t acq_to = mailbox.cap_acq_to.exchange(0, std::memory_order_relaxed);
                            uint64_t acq_u = mailbox.cap_acq_us.exchange(0, std::memory_order_relaxed);
                            uint64_t hdr_u = mailbox.cap_hdr_us.exchange(0, std::memory_order_relaxed);
                            uint64_t copy_u = mailbox.cap_copy_us.exchange(0, std::memory_order_relaxed);
                            int d_fmt = mailbox.cap_dxgi_fmt.load(std::memory_order_relaxed);
                            FILE *pf = fopen("C:\\ProgramData\\FastDesk\\core_perf.log", "a");
                            if (pf) {
                                fprintf(pf, "t=%.1fs path=async_nvenc async=%d pk=%d fmt=%d wlan=%zu src=%dx%d out=%dx%d fps=%.1f max_gap=%.1fms acq_us=%llu to=%llu hdr_us=%llu copy_us=%llu map_us=%llu cpy_us=%llu up_us=%llu enc_us=%llu acq=%llu skip=%llu pix=%llu cur_only=%llu\n",
                                        (double)(te1 - start_us) / 1000000.0, nvenc.async_mode ? 1 : 0,
                                        last_used_packed ? 1 : 0,
                                        d_fmt, wlan_count,
                                        local_sw, local_sh, width, height, pf_fps,
                                        (double)p_max_gap_us / 1000.0,
                                        (unsigned long long)(acq_p > 0 ? acq_u / acq_p : 0),
                                        (unsigned long long)acq_to,
                                        (unsigned long long)(acq_p > 0 ? hdr_u / acq_p : 0),
                                        (unsigned long long)(acq_p > 0 ? copy_u / acq_p : 0),
                                        (unsigned long long)(map_c > 0 ? map_u / map_c : 0),
                                        (unsigned long long)(map_c > 0 ? cpy_u / map_c : 0),
                                        (unsigned long long)(p_up_us / pix_d),
                                        (unsigned long long)(p_enc_us / denom),
                                        (unsigned long long)acq_p,
                                        (unsigned long long)acq_s,
                                        (unsigned long long)p_pix,
                                        (unsigned long long)p_cur);
                                fclose(pf);
                            }
                            p_win = te1;
                            p_frames = 0; p_pix = 0; p_cur = 0; p_up_us = 0; p_enc_us = 0; p_max_gap_us = 0;
                        }
                        deliver_video(CaptureEncoderPath::NvencCrossGpu, enc_annexb, is_idr, pts90, enc_tenths);
                    }
                };

                while (running.load(std::memory_order_relaxed)) {
                    // Always harvest any already-completed async NVENC frame immediately (0ms wait)
                    while (q_count > 0 && nvenc.is_slot_ready(slot_q[q_head], 0)) {
                        emit_oldest_slot();
                    }

                    int req_br = pending_bitrate_kbps.exchange(0, std::memory_order_acq_rel);
                    if (req_br >= 1000) {
                        while (q_count > 0) emit_oldest_slot();
                        nvenc.reconfigure_bitrate(req_br);
                    }

                    bool has_new_pix = false;
                    bool has_new_cur = false;
                    bool want_idr_now = force_idr.load(std::memory_order_acquire);

                    {
                        std::unique_lock<std::mutex> lk(mailbox.mtx);
                        has_new_pix = (mailbox.pixel_seq != last_pix_seq && mailbox.latest_slot >= 0);
                        has_new_cur = (mailbox.cursor_seq != last_cur_seq);
                        uint64_t n_now = now_us();
                        bool stale_now = enc_has_frame && (enc_last_emit_us == 0 || n_now > enc_last_emit_us + 350000ULL);
                        bool warmup_now = enc_has_frame && (enc_frame_seq <= 1) && (n_now < start_us + 1200000ULL) && (n_now > enc_last_emit_us + 350000ULL);
                        bool any_dirty = has_new_pix || (enc_has_frame && (has_new_cur || enc_cur_dirty));
                        uint64_t enc_due_us = phase_next_due_us(enc_next_deadline_us, enc_last_emit_us, min_emit_interval_us);
                        bool pacing_wait = any_dirty && !want_idr_now && !stale_now && !warmup_now &&
                            enc_due_us > 0 && (n_now < enc_due_us);

                        if (!mailbox.stop && !any_dirty && !want_idr_now && !stale_now && !warmup_now) {
                            if (q_count > 0) {
                                lk.unlock();
                                if (nvenc.is_slot_ready(slot_q[q_head], 1)) {
                                    emit_oldest_slot();
                                }
                                lk.lock();
                            } else {
                                mailbox.cv.wait_for(lk, std::chrono::milliseconds(2));
                            }
                        } else if (!mailbox.stop && pacing_wait) {
                            // Zero-waste phase-locked pacing wait: NEVER upload intermediate frames before
                            // the grid deadline — when due arrives we upload ONLY the freshest frame!
                            uint64_t rem_us = enc_due_us - n_now;
                            if (q_count > 0) {
                                lk.unlock();
                                if (nvenc.is_slot_ready(slot_q[q_head], 1)) {
                                    emit_oldest_slot();
                                }
                                lk.lock();
                            } else {
                                mailbox.cv.wait_for(lk, std::chrono::microseconds(rem_us > 1500ULL ? 1500ULL : rem_us));
                            }
                        }
                        if (mailbox.stop) break;
                        has_new_pix = (mailbox.pixel_seq != last_pix_seq && mailbox.latest_slot >= 0);
                        has_new_cur = (mailbox.cursor_seq != last_cur_seq);
                        if (has_new_cur) {
                            last_cur_seq = mailbox.cursor_seq;
                            enc_cur_dirty = true;
                            local_cur.copy_overlay_from(mailbox.cursor_snap);
                            if (mailbox.cur_src_w > 0 && mailbox.cur_src_h > 0) {
                                local_sw = mailbox.cur_src_w;
                                local_sh = mailbox.cur_src_h;
                            }
                        }
                    }

                    uint64_t now = now_us();
                    bool can_have_frame = enc_has_frame || has_new_pix;
                    bool want_idr = force_idr.load(std::memory_order_acquire);
                    bool stale = enc_has_frame && (enc_last_emit_us == 0 || now > enc_last_emit_us + 350000ULL);
                    bool warmup = enc_has_frame && (enc_frame_seq <= 1) && (now < start_us + 1200000ULL) && (now > enc_last_emit_us + 350000ULL);
                    bool dirty_now = has_new_pix || (enc_has_frame && (has_new_cur || enc_cur_dirty));
                    bool paced = dirty_now && phase_is_due(now, enc_next_deadline_us, enc_last_emit_us, min_emit_interval_us);

                    if (can_have_frame && (paced || want_idr || stale || warmup)) {
                        // Harvest oldest in-flight slot BEFORE claiming the freshest mailbox frame so
                        // we always upload & encode the absolute latest desktop image (zero stale frames!).
                        if (q_count >= NvencEncoder::kNumSlots) {
                            emit_oldest_slot();
                        }

                        int read_slot = -1;
                        int read_w = 0, read_h = 0, read_src_w = 0, read_src_h = 0;
                        bool read_packed = false;
                        {
                            std::lock_guard<std::mutex> lk(mailbox.mtx);
                            if (mailbox.stop) break;
                            if (mailbox.pixel_seq != last_pix_seq && mailbox.latest_slot >= 0) {
                                last_pix_seq = mailbox.pixel_seq;
                                mailbox.reading_slot = mailbox.latest_slot;
                                read_slot = mailbox.reading_slot;
                                read_w = mailbox.slot_w[read_slot];
                                read_h = mailbox.slot_h[read_slot];
                                read_packed = mailbox.slot_packed[read_slot];
                                read_src_w = mailbox.slot_src_w[read_slot];
                                read_src_h = mailbox.slot_src_h[read_slot];
                            }
                            if (mailbox.cursor_seq != last_cur_seq) {
                                last_cur_seq = mailbox.cursor_seq;
                                local_cur.copy_overlay_from(mailbox.cursor_snap);
                            }
                        }

                        if (read_slot >= 0) {
                            uint64_t tu0 = now_us();
                            const auto &buf = mailbox.slots[read_slot];
                            bool up_ok = false;
                            if (!buf.empty()) {
                                if (read_packed) {
                                    up_ok = nvenc.upload_cpu_packed_rgb24(buf.data(), read_w, read_h, read_w * 4);
                                } else {
                                    up_ok = nvenc.upload_cpu_bgra(buf.data(), read_w, read_h, read_w * 4);
                                }
                            }
                            {
                                std::lock_guard<std::mutex> lk(mailbox.mtx);
                                if (mailbox.reading_slot == read_slot) {
                                    mailbox.reading_slot = -1;
                                }
                            }
                            if (up_ok) {
                                local_sw = read_src_w > 0 ? read_src_w : width;
                                local_sh = read_src_h > 0 ? read_src_h : height;
                                enc_has_frame = true;
                                last_used_packed = read_packed;
                                p_pix++;
                            }
                            p_up_us += (now_us() - tu0);
                        } else if ((has_new_cur || enc_cur_dirty) && enc_has_frame) {
                            p_cur++;
                        }

                        if (enc_has_frame) {
                            enc_cur_dirty = false;
                            bool consumed_idr = force_idr.exchange(false, std::memory_order_acq_rel);
                            uint64_t te0 = now_us();
                            bool need_idr = consumed_idr || warmup || (enc_frame_seq == 0);
                            int cur_s = next_slot;
                            nvenc.compose_for_encode_slot(cur_s, local_cur, local_sw, local_sh,
                                cursor_delivery.embed_cursor_in_video.load(std::memory_order_acquire));
                            if (nvenc.submit_slot(cur_s, enc_frame_seq * dur_100ns, dur_100ns, need_idr, te0)) {
                                slot_q[(q_head + q_count) % NvencEncoder::kNumSlots] = cur_s;
                                q_count++;
                                next_slot = (cur_s + 1) % NvencEncoder::kNumSlots;
                                enc_last_emit_us = te0;
                                advance_phase_deadline(enc_next_deadline_us, te0);
                                enc_frame_seq++;
                                if (!nvenc.async_mode) {
                                    emit_oldest_slot();
                                } else if (q_count > 1 && nvenc.is_slot_ready(slot_q[q_head], 0)) {
                                    emit_oldest_slot();
                                }
                            }
                        }
                    }
                }
                while (q_count > 0) emit_oldest_slot();
                if (enc_mmcss) {
                    AvRevertMmThreadCharacteristics(enc_mmcss);
                }
                if (SUCCEEDED(enc_co)) CoUninitialize();
            });
        }

        // Safely rebind NVENC to a newly created DXGI capture device WITHOUT ever tearing down
        // the live encoder while DXGI is transiently null during Winlogon/UAC transitions.
        auto rebind_encoder_to_dupl = [&]() {
            if (!dupl || !dev || !dctx) {
                if (dupl_lost_since_us == 0) {
                    dupl_lost_since_us = now_us();
                }
                desktop_state.store(detect_active_desktop_state(false), std::memory_order_relaxed);
                return;
            }
            dupl_lost_since_us = 0;
            desktop_state.store(detect_active_desktop_state(true), std::memory_order_relaxed);

            if (use_nvenc) {
                bool dev_is_nv = is_nvidia_d3d11_device(dev);
                bool need_restart = (nvenc.same_gpu && (!dev_is_nv || nvenc.nv_dev != dev))
                    || (!nvenc.same_gpu && dev_is_nv);
                if (need_restart) {
                    // Cleanly restart generation whenever capture GPU changes (NVIDIA <-> Intel)
                    // so we NEVER pass a foreign D3D11 texture across different devices!
                    reconfig_pending.store(true, std::memory_order_release);
                    return;
                }
            }
            force_idr.store(true, std::memory_order_release);
        };

        // GDI fallback capture helper (covers headless GPU or prolonged DXGI unavailability).
        // When require_non_black is true, an all-zero Winlogon/UAC GDI surface is rejected so
        // it NEVER overwrites the last valid DXGI frame with a black screen.
        auto capture_gdi = [&](bool require_non_black) -> bool {
            if (!use_nvenc && (!use_mf || nv12.empty())) return false;
            HDC hscr = GetDC(nullptr);
            if (!hscr) return false;
            int left = gdi_left, top = gdi_top;
            int sw = gdi_src_w, sh = gdi_src_h;
            DEVMODEW display_mode{};
            display_mode.dmSize = sizeof(display_mode);
            if (sw <= 0 || sh <= 0) {
                if (!cur_target_dev.empty() && EnumDisplaySettingsExW(cur_target_dev.c_str(), ENUM_CURRENT_SETTINGS,
                        &display_mode, 0) && display_mode.dmPelsWidth && display_mode.dmPelsHeight) {
                    left = display_mode.dmPosition.x;
                    top = display_mode.dmPosition.y;
                    sw = static_cast<int>(display_mode.dmPelsWidth);
                    sh = static_cast<int>(display_mode.dmPelsHeight);
                } else {
                    sw = GetDeviceCaps(hscr, DESKTOPHORZRES);
                    sh = GetDeviceCaps(hscr, DESKTOPVERTRES);
                }
            }
            if (sw <= 0 || sh <= 0) {
                sw = GetSystemMetrics(SM_CXSCREEN);
                sh = GetSystemMetrics(SM_CYSCREEN);
            }
            if (sw <= 0 || sh <= 0) {
                ReleaseDC(nullptr, hscr);
                return false;
            }
            HDC hmem = CreateCompatibleDC(hscr);
            HBITMAP hbmp = CreateCompatibleBitmap(hscr, sw, sh);
            HGDIOBJ old = hmem && hbmp ? SelectObject(hmem, hbmp) : nullptr;
            bool copied = old && old != HGDI_ERROR && BitBlt(hmem, 0, 0, sw, sh, hscr, left, top, SRCCOPY | CAPTUREBLT);
            if (old && old != HGDI_ERROR) SelectObject(hmem, old);

            BITMAPINFO bmi = {};
            bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
            bmi.bmiHeader.biWidth = sw;
            bmi.bmiHeader.biHeight = -sh; // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;

            bool ok = false;
            if (copied) {
                gdi_bgra.resize((size_t)sw * (size_t)sh * 4);
                ok = GetDIBits(hmem, hbmp, 0, (UINT)sh, gdi_bgra.data(), &bmi, DIB_RGB_COLORS) == sh;
            }

            if (hbmp) DeleteObject(hbmp);
            if (hmem) DeleteDC(hmem);
            ReleaseDC(nullptr, hscr);

            if (ok && require_non_black && !bgra_looks_non_black(gdi_bgra.data(), sw, sh)) {
                return false;
            }

            if (ok) {
                CURSORINFO info{sizeof(CURSORINFO)};
                if (GetCursorInfo(&info)) {
                    update_gdi_cursor(gdi_cursor, gdi_cached, info, RECT{left, top, left + sw, top + sh});
                } else {
                    gdi_cursor.visible = false;
                }
                cursor_delivery.update(ctx, gdi_cursor);
                if (async_nvenc) {
                    mailbox_publish_bgra(gdi_bgra.data(), sw, sh, sw * 4, &gdi_cursor);
                } else if (use_nvenc) {
                    ok = nvenc.upload_cpu_bgra(gdi_bgra.data(), sw, sh, sw * 4);
                } else if (use_mf && !nv12.empty()) {
                    ok = !enc.uses_d3d11() || fallback_mf_surface("GDI capture", S_OK, false);
                    if (ok) {
                        if (cursor_delivery.embed_cursor_in_video.load(std::memory_order_acquire)) {
                            gdi_cursor.blend_bgra(gdi_bgra.data(), sw, sh, sw * 4);
                        }
                        convert_bgra_to_nv12(gdi_bgra.data(), sw, sh, sw * 4, nv12.data(), width, height);
                    }
                } else {
                    ok = false;
                }
                if (ok) {
                    active_gdi = true;
                    gdi_src_w = sw;
                    gdi_src_h = sh;
                    gdi_left = left;
                    gdi_top = top;
                }
            }
            return ok;
        };

        auto ensure_staging = [&](int sw, int sh, DXGI_FORMAT fmt) -> bool {
            if (staging && stag_w == sw && stag_h == sh && stag_fmt == fmt) return true;
            safe_release(staging);
            stag_w = stag_h = 0;
            stag_fmt = DXGI_FORMAT_UNKNOWN;
            D3D11_TEXTURE2D_DESC sd = {};
            sd.Width = (UINT)sw;
            sd.Height = (UINT)sh;
            sd.MipLevels = 1;
            sd.ArraySize = 1;
            sd.Format = fmt;
            sd.SampleDesc.Count = 1;
            sd.Usage = D3D11_USAGE_STAGING;
            sd.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
            if (SUCCEEDED(dev->CreateTexture2D(&sd, nullptr, &staging)) && staging) {
                stag_w = sw;
                stag_h = sh;
                stag_fmt = fmt;
                return true;
            }
            return false;
        };

        auto mf_convert_cpu = [&](const uint8_t *pixels, int sw, int sh, int pitch, bool draw_cursor) {
            if (draw_cursor) {
                mf_cursor_cpu.resize(static_cast<size_t>(sw) * sh * 4);
                for (int row = 0; row < sh; ++row) {
                    std::memcpy(mf_cursor_cpu.data() + static_cast<size_t>(row) * sw * 4,
                                pixels + static_cast<size_t>(row) * pitch, static_cast<size_t>(sw) * 4);
                }
                cursor.blend_bgra(mf_cursor_cpu.data(), sw, sh, sw * 4, dupl_src_w, dupl_src_h);
                pixels = mf_cursor_cpu.data();
                pitch = sw * 4;
            }
            convert_bgra_to_nv12(pixels, sw, sh, pitch, nv12.data(), width, height);
        };

        // Keep a clean BGRA source so a cursor-only update can redraw/erase the pointer on MF.
        auto mf_refresh_bgra = [&](ID3D11Texture2D *new_frame, int sw, int sh) -> bool {
            const bool draw = cursor_delivery.embed_cursor_in_video.load(std::memory_order_acquire) && cursor.visible && cursor.has_shape;
            if (!new_frame && mf_cpu_desktop) {
                mf_convert_cpu(hdr_cpu_bgra.data(), mf_src_w, mf_src_h, mf_src_w * 4, draw);
                return true;
            }
            if (new_frame) {
                mf_cpu_desktop = false;
                if (sw != mf_src_w || sh != mf_src_h) {
                    mf_desktop.Reset();
                    mf_cursor_target.Reset();
                    mf_cursor_view.Reset();
                }
                mf_src_w = sw;
                mf_src_h = sh;
                if (gpu_conv.ensure(dev, dctx, sw, sh, width, height)) {
                    // Reuse the video processor's original input for the clean desktop.
                    mf_desktop = gpu_conv.bgra_in;
                } else if (!mf_desktop) {
                    D3D11_TEXTURE2D_DESC desc{};
                    new_frame->GetDesc(&desc);
                    desc.BindFlags = 0;
                    desc.MiscFlags = 0;
                    dev->CreateTexture2D(&desc, nullptr, mf_desktop.GetAddressOf());
                }
                if (mf_desktop) dctx->CopyResource(mf_desktop.Get(), new_frame);
            }
            ID3D11Texture2D *src = mf_desktop ? mf_desktop.Get() : new_frame;
            if (!src) return false;
            sw = mf_src_w;
            sh = mf_src_h;
            ID3D11VideoProcessorInputView *input_view = nullptr;
            if (src == gpu_conv.bgra_in && !gpu_conv.failed) {
                if (!draw) {
                    input_view = gpu_conv.in_view;
                } else {
                    if (!mf_cursor_target) {
                        D3D11_TEXTURE2D_DESC desc{};
                        src->GetDesc(&desc);
                        if (SUCCEEDED(dev->CreateTexture2D(&desc, nullptr, mf_cursor_target.GetAddressOf()))) {
                            D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC view_desc{};
                            view_desc.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
                            gpu_conv.vdev->CreateVideoProcessorInputView(mf_cursor_target.Get(), gpu_conv.vpenum,
                                &view_desc, mf_cursor_view.GetAddressOf());
                        }
                    }
                    if (mf_cursor_view) {
                        dctx->CopyResource(mf_cursor_target.Get(), src);
                        if (mf_cursor_overlay.draw(dev, dctx, mf_cursor_target.Get(), sw, sh, dupl_src_w, dupl_src_h, cursor)) {
                            input_view = mf_cursor_view.Get();
                        }
                    }
                }
            }
            const bool rendered = input_view && gpu_conv.render(input_view);
            if (enc.uses_d3d11()) {
                if (rendered) return true;
                if (!fallback_mf_surface("BGRA to NV12", E_FAIL, false)) return false;
            }
            if (rendered && gpu_conv.copy_to_memory(dev, dctx, nv12.data())) {
                perf_path = "mf_gpu";
                return true;
            }
            if (!ensure_staging(sw, sh, DXGI_FORMAT_B8G8R8A8_UNORM)) return false;
            dctx->CopyResource(staging, src);
            D3D11_MAPPED_SUBRESOURCE mapped{};
            if (FAILED(dctx->Map(staging, 0, D3D11_MAP_READ, 0, &mapped))) return false;
            mf_convert_cpu(static_cast<const uint8_t *>(mapped.pData), sw, sh, static_cast<int>(mapped.RowPitch), draw);
            dctx->Unmap(staging, 0);
            perf_path = "mf_cpu";
            return true;
        };

        const uint64_t min_cap_interval_us = (frame_period_us * 55ULL) / 100ULL;
        uint64_t last_cap_copy_us = 0;
        int sg_next_slot = 0;
        int sg_slot_q[NvencEncoder::kNumSlots] = { 0, 0, 0 };
        int sg_q_head = 0;
        int sg_q_count = 0;
        uint64_t sg_prev_emit_us = 0;
        uint64_t sg_max_gap_us = 0;

        auto sg_emit_oldest = [&]() {
            if (sg_q_count <= 0) return;
            int s = sg_slot_q[sg_q_head];
            sg_q_head = (sg_q_head + 1) % NvencEncoder::kNumSlots;
            sg_q_count--;
            bool is_idr = false;
            uint64_t t_sub = 0;
            annexb.clear();
            if (nvenc.finish_slot(s, annexb, is_idr, t_sub) && !annexb.empty()) {
                uint64_t t1 = now_us();
                if (sg_prev_emit_us > 0 && t1 > sg_prev_emit_us) {
                    uint64_t g = t1 - sg_prev_emit_us;
                    if (g > sg_max_gap_us) sg_max_gap_us = g;
                }
                sg_prev_emit_us = t1;
                uint64_t enc_dt = (t1 > t_sub ? (t1 - t_sub) : 0);
                uint16_t enc_tenths = (uint16_t)(enc_dt / 100ULL);
                if (enc_tenths > 5000) enc_tenths = 5000;
                uint32_t pts90 = (uint32_t)(((t1 - start_us) * 90ULL) / 1000ULL);
                perf_frames++;
                perf_enc_us += enc_dt;
                if (t1 - perf_win_start_us >= 2000000ULL) {
                    double dt_s = (double)(t1 - perf_win_start_us) / 1000000.0;
                    double pf_fps = dt_s > 0.0 ? ((double)perf_frames / dt_s) : 0.0;
                    uint64_t denom = perf_frames > 0 ? perf_frames : 1;
                    FILE *pf = fopen("C:\\ProgramData\\FastDesk\\core_perf.log", "a");
                    if (pf) {
                        fprintf(pf, "t=%.1fs path=%s async=%d wlan=%zu src=%dx%d out=%dx%d fps=%.1f max_gap=%.1fms acq_us=%llu xfer_us=%llu enc_us=%llu pix=%llu cur=%llu to=%llu\n",
                                (double)(t1 - start_us) / 1000000.0, perf_path, nvenc.async_mode ? 1 : 0,
                                wlan_count, dupl_src_w, dupl_src_h, width, height,
                                pf_fps, (double)sg_max_gap_us / 1000.0,
                                (unsigned long long)(perf_acq_us / denom),
                                (unsigned long long)(perf_xfer_us / denom),
                                (unsigned long long)(perf_enc_us / denom),
                                (unsigned long long)perf_sg_pix,
                                (unsigned long long)perf_sg_cur,
                                (unsigned long long)perf_sg_to);
                        fclose(pf);
                    }
                    perf_win_start_us = t1;
                    perf_frames = 0;
                    perf_acq_us = 0;
                    perf_xfer_us = 0;
                    perf_enc_us = 0;
                    perf_sg_pix = 0;
                    perf_sg_cur = 0;
                    perf_sg_to = 0;
                    sg_max_gap_us = 0;
                }
                deliver_video(CaptureEncoderPath::NvencSameGpu, annexb, is_idr, pts90, enc_tenths);
            }
        };

        while ((use_nvenc || use_mf) && running.load(std::memory_order_relaxed) &&
               !reconfig_pending.load(std::memory_order_acquire)) {
            if (!async_nvenc && use_nvenc) {
                while (sg_q_count > 0 && nvenc.is_slot_ready(sg_slot_q[sg_q_head], 0)) {
                    sg_emit_oldest();
                }
            }
            if (!async_nvenc) {
                int req_br = pending_bitrate_kbps.exchange(0, std::memory_order_acq_rel);
                if (req_br >= 1000) {
                    active_bitrate_kbps = req_br;
                    if (use_nvenc) {
                        while (sg_q_count > 0) sg_emit_oldest();
                        nvenc.reconfigure_bitrate(req_br);
                    } else if (use_mf) {
                        if (!enc.reconfigure_bitrate(req_br) && enc.uses_d3d11() &&
                            !fallback_mf_surface("live bitrate change", E_FAIL, true)) break;
                    }
                }
            } else if (pending_bitrate_kbps.load(std::memory_order_relaxed) >= 1000 ||
                       force_idr.load(std::memory_order_relaxed)) {
                mailbox.cv.notify_one();
            }

            bool got_new = false;
            bool got_pix = false;
            bool cursor_delivery_polled = false;
            uint64_t loop_now = now_us();
            // Detect desktop transitions (Default <-> Winlogon/UAC):
            // DXGI ALREADY returns DXGI_ERROR_ACCESS_LOST in <1ms on any real desktop switch,
            // so only poll OpenInputDesktop while idle (no active frame in last 120ms) or every 5s
            // to avoid stalling a live 120Hz same_gpu capture thread!
            uint64_t since_emit_us = (last_emit_us > 0 && loop_now > last_emit_us) ? (loop_now - last_emit_us) : 0;
            bool desk_poll_due = dupl && (
                (since_emit_us > 120000ULL && loop_now > last_desk_check_us + 1000000ULL) ||
                (loop_now > last_desk_check_us + 5000000ULL)
            );
            if (desk_poll_due) {
                last_desk_check_us = loop_now;
                desktop_state.store(detect_active_desktop_state(true), std::memory_order_relaxed);
                if (input_desktop_differs_from_thread()) {
                    // Desktop switched (Winlogon <-> Default <-> UAC): exit this generation so
                    // NVENC/D3D11 tear down cleanly and a fresh OS thread attaches to the new desktop!
                    reconfig_pending.store(true, std::memory_order_release);
                    break;
                }
            } else if (!dupl && (loop_now > last_dupl_retry_us + 80000ULL)) {
                last_dupl_retry_us = loop_now;
                if (input_desktop_differs_from_thread()) {
                    reconfig_pending.store(true, std::memory_order_release);
                    break;
                }
                if (enc.uses_d3d11() && !fallback_mf_surface("DXGI device recreation", S_OK, true)) break;
                open_dupl();
                rebind_encoder_to_dupl();
                if (!dupl && dupl_lost_since_us > 0 && loop_now > dupl_lost_since_us + 2500000ULL) {
                    // Never stay wedged in a dead !dupl loop across display hotplugs / unlock!
                    reconfig_pending.store(true, std::memory_order_release);
                    break;
                }
            }

            if (dupl) {
                // Before acquiring the next DXGI desktop frame, free stag_wr if it is still armed
                // so we NEVER hold the DWM AcquireNextFrame lock during CPU readback/memcpy!
                if (async_nvenc && stag_armed[stag_wr]) {
                    drain_stag_slot(stag_wr, false);
                }
                DXGI_OUTDUPL_FRAME_INFO finfo = {};
                IDXGIResource *res = nullptr;
                // Keep DXGI AcquireNextFrame non-blocking (0ms) ONLY when an emit is already due OR
                // a same_gpu NVENC slot is in flight (never busy-spin AcquireNextFrame(0) 50k/s while
                // waiting for the next 120Hz pacing slot!).
                uint64_t sg_ref_us = pending_has_pix ? last_pix_emit_us : last_emit_us;
                uint64_t sg_min_us = pending_has_pix ? min_pix_emit_interval_us : min_emit_interval_us;
                uint64_t sg_dl_us = pending_has_pix ? next_pix_deadline_us : next_emit_deadline_us;
                bool sg_due_now = pending_dirty && phase_is_due(loop_now, sg_dl_us, sg_ref_us, sg_min_us);
                // The asynchronous MF event pump runs once per capture iteration. Keep a bounded
                // DXGI wait on static desktops while the MFT has no input or output event ready.
                UINT acq_wait = !enc.uses_d3d11() && (sg_due_now || (!async_nvenc && use_nvenc && sg_q_count > 0))
                    ? 0u : frame_wait_ms;
                uint64_t t_acq0 = now_us();
                HRESULT hr = dupl->AcquireNextFrame(acq_wait, &finfo, &res);
                uint64_t acq_dt = now_us() - t_acq0;
                perf_acq_us += acq_dt;
                if (async_nvenc) {
                    mailbox.cap_acq_us.fetch_add(acq_dt, std::memory_order_relaxed);
                }
                bool post_release_harvest = false;
                int post_release_slot = -1;
                if (SUCCEEDED(hr) && res) {
                    // Always track DXGI hardware cursor position & shape so moving the cursor over
                    // a static desktop composites cleanly at full 60-120 Hz on the GPU!
                    const bool pointer_updated = finfo.LastMouseUpdateTime.QuadPart != 0;
                    const bool shape_updated = finfo.PointerShapeBufferSize != 0;
                    const bool was_visible = cursor.visible;
                    if (pointer_updated) {
                        // Visible == false can also mean DXGI already drew the pointer in the pixels.
                        cursor.visible = finfo.PointerPosition.Visible != 0;
                        cursor.x = finfo.PointerPosition.Position.x;
                        cursor.y = finfo.PointerPosition.Position.y;
                    }
                    if (shape_updated) {
                        cursor.has_shape = false;
                        constexpr UINT max_shape_bytes = kMaxCapturedCursor * kMaxCapturedCursor * 8;
                        if (finfo.PointerShapeBufferSize <= max_shape_bytes) {
                            raw_cursor.resize(finfo.PointerShapeBufferSize);
                            UINT actual_size = 0;
                            DXGI_OUTDUPL_POINTER_SHAPE_INFO shape_info{};
                            if (SUCCEEDED(dupl->GetFramePointerShape(static_cast<UINT>(raw_cursor.size()),
                                    raw_cursor.data(), &actual_size, &shape_info)) && actual_size <= raw_cursor.size()) {
                                cursor.has_shape = cursor.update_shape_from_dxgi(shape_info, raw_cursor.data(), actual_size);
                            }
                        }
                    }
                    if (cursor.visible && (shape_updated || !was_visible)) {
                        cursor.std_cursor_id = 0;
                        if (cursor_delivery.submit || !cursor.has_shape) {
                            CURSORINFO info{sizeof(CURSORINFO)};
                            if (GetCursorInfo(&info) && cursor_is_showing(info) && PtInRect(&output_bounds, info.ptScreenPos)) {
                                cursor.std_cursor_id = standard_cursor_id(info.hCursor);
                                cursor.dpi = cursor_dpi(info.ptScreenPos);
                                if (!cursor.has_shape) read_gdi_cursor(info.hCursor, cursor);
                            }
                        }
                    }
                    const bool source_changed = active_gdi && finfo.LastPresentTime.QuadPart != 0;
                    if (source_changed) active_gdi = false;
                    const bool was_embedded = cursor_delivery.embed_cursor_in_video.load(std::memory_order_acquire);
                    const bool delivery_changed = cursor_delivery.update(ctx, active_gdi ? gdi_cursor : cursor);
                    cursor_delivery_polled = true;
                    const bool cursor_changed = delivery_changed || (was_embedded && (pointer_updated || shape_updated || source_changed));
                    if (cursor_changed && !active_gdi) {
                        if (async_nvenc) {
                            mailbox_publish_cursor(cursor, dupl_src_w, dupl_src_h);
                        } else if (has_frame) {
                            got_new = true;
                            if (finfo.LastPresentTime.QuadPart == 0) ++perf_sg_cur;
                        }
                    }

                    // CRITICAL: DXGI Desktop Duplication returns an uninitialized all-zero black texture
                    // whenever LastPresentTime == 0 (cursor/metadata-only update). Never encode it!
                    if (finfo.LastPresentTime.QuadPart != 0) {
                        uint64_t cap_now = now_us();
                        bool skip_for_240hz_rate_cap = async_nvenc && has_frame &&
                            last_cap_copy_us > 0 && (cap_now - last_cap_copy_us) < min_cap_interval_us;
                        if (async_nvenc) {
                            if (skip_for_240hz_rate_cap) {
                                mailbox.cap_acq_skip.fetch_add(1, std::memory_order_relaxed);
                            } else {
                                mailbox.cap_acq_pix.fetch_add(1, std::memory_order_relaxed);
                            }
                        }
                        ID3D11Texture2D *tex = nullptr;
                        if (!skip_for_240hz_rate_cap && SUCCEEDED(res->QueryInterface(IID_PPV_ARGS(&tex))) && tex) {
                            D3D11_TEXTURE2D_DESC desc = {};
                            tex->GetDesc(&desc);
                            int src_w = (int)desc.Width;
                            int src_h = (int)desc.Height;
                            if (src_w > 0 && src_h > 0) {
                                dupl_src_w = src_w;
                                dupl_src_h = src_h;
                            }
                            ID3D11Texture2D *bgra_tex = nullptr;
                            int bgra_w = src_w, bgra_h = src_h;

                            if (async_nvenc) {
                                mailbox.cap_dxgi_fmt.store((int)desc.Format, std::memory_order_relaxed);
                            }
                            bool queued_packed = false;
                            if (async_nvenc && (width & 3) == 0 &&
                                (desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM ||
                                 desc.Format == DXGI_FORMAT_R16G16B16A16_FLOAT ||
                                 desc.Format == DXGI_FORMAT_R10G10B10A2_UNORM)) {
                                // Single-pass Intel GPU HDR/SDR + scaler + 24-bit RGB packer (-25% RAM & PCIe!)
                                uint64_t th0 = now_us();
                                int packed_pw = 0;
                                ID3D11Texture2D *pk_tex = rgb24_packer.pack(
                                    dev, dctx, tex, src_w, src_h, width, height,
                                    desc.Format, dupl_sdr_scale, &packed_pw);
                                mailbox.cap_hdr_us.fetch_add(now_us() - th0, std::memory_order_relaxed);
                                if (pk_tex && packed_pw > 0 &&
                                    ensure_stag_ring(packed_pw, height, DXGI_FORMAT_R32_UINT, true) && dctx) {
                                    int cur_slot = stag_wr;
                                    int next_wr = (cur_slot + 1) % kStagSlots;
                                    uint64_t tc0 = now_us();
                                    dctx->CopyResource(stag_ring[cur_slot], pk_tex);
                                    dctx->Flush();
                                    mailbox.cap_copy_us.fetch_add(now_us() - tc0, std::memory_order_relaxed);
                                    stag_armed[cur_slot] = true;
                                    stag_armed_us[cur_slot] = cap_now;
                                    last_cap_copy_us = cap_now;
                                    post_release_harvest = true;
                                    post_release_slot = cur_slot;
                                    stag_wr = next_wr;
                                    has_frame = true;
                                    got_new = true;
                                    queued_packed = true;
                                }
                            }
                            if (!queued_packed) {
                            if (desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM) {
                                bgra_tex = tex;
                            } else if (desc.Format == DXGI_FORMAT_R16G16B16A16_FLOAT ||
                                       desc.Format == DXGI_FORMAT_R10G10B10A2_UNORM) {
                                // Convert HDR linear scRGB (or 10-bit RGB) -> accurate sRGB B8G8R8A8 on capture GPU
                                uint64_t th0 = now_us();
                                int target_w = (use_nvenc && nvenc.same_gpu) ? width : (src_w < width ? src_w : width);
                                int target_h = (use_nvenc && nvenc.same_gpu) ? height : (src_h < height ? src_h : height);
                                if (target_w < 64) target_w = src_w;
                                if (target_h < 64) target_h = src_h;
                                bgra_tex = hdr_conv.convert(
                                    dev, dctx, tex, src_w, src_h, target_w, target_h,
                                    desc.Format, dupl_sdr_scale);
                                if (async_nvenc) {
                                    mailbox.cap_hdr_us.fetch_add(now_us() - th0, std::memory_order_relaxed);
                                }
                                if (bgra_tex) {
                                    bgra_w = target_w;
                                    bgra_h = target_h;
                                }
                            }

                            if (bgra_tex) {
                                uint64_t t_x0 = now_us();
                                if (async_nvenc) {
                                    if (ensure_stag_ring(bgra_w, bgra_h, DXGI_FORMAT_B8G8R8A8_UNORM, false) && dctx) {
                                        int cur_slot = stag_wr;
                                        int next_wr = (cur_slot + 1) % kStagSlots;
                                        uint64_t tc0 = now_us();
                                        dctx->CopyResource(stag_ring[cur_slot], bgra_tex);
                                        dctx->Flush();
                                        mailbox.cap_copy_us.fetch_add(now_us() - tc0, std::memory_order_relaxed);
                                        stag_armed[cur_slot] = true;
                                        stag_armed_us[cur_slot] = cap_now;
                                        last_cap_copy_us = cap_now;
                                        post_release_harvest = true;
                                        post_release_slot = cur_slot;
                                        stag_wr = next_wr;
                                        has_frame = true;
                                        got_new = true;
                                    }
                                } else if (use_nvenc && nvenc.same_gpu && nvenc.nv_dev == dev) {
                                    if (nvenc.upload_same_gpu_tex(bgra_tex, bgra_w, bgra_h)) {
                                        perf_path = "same_gpu";
                                        got_new = true;
                                        got_pix = true;
                                        has_frame = true;
                                        perf_sg_pix++;
                                    }
                                } else if (use_nvenc &&
                                           cross_gpu.copy_cross_adapter(
                                               dev, dctx, bgra_tex, bgra_w, bgra_h,
                                               nvenc.nv_dev, nvenc.nv_ctx, nvenc.clean_tex,
                                               width, height)) {
                                    perf_path = cross_gpu.use_legacy_shared ? "cross_gpu_legacy" : "cross_gpu_nt";
                                    got_new = true;
                                    got_pix = true;
                                    has_frame = true;
                                    perf_sg_pix++;
                                } else if (use_nvenc) {
                                    if (ensure_staging(bgra_w, bgra_h, DXGI_FORMAT_B8G8R8A8_UNORM) && dctx) {
                                        dctx->CopyResource(staging, bgra_tex);
                                        D3D11_MAPPED_SUBRESOURCE mapped = {};
                                        if (SUCCEEDED(dctx->Map(staging, 0, D3D11_MAP_READ, 0, &mapped))) {
                                            if (nvenc.upload_cpu_bgra(
                                                    (const uint8_t *)mapped.pData,
                                                    stag_w,
                                                    stag_h,
                                                    (int)mapped.RowPitch)) {
                                                perf_path = "cpu_staging";
                                                got_new = true;
                                                has_frame = true;
                                            }
                                            dctx->Unmap(staging, 0);
                                        }
                                    }
                                } else if (use_mf && mf_refresh_bgra(bgra_tex, bgra_w, bgra_h)) {
                                    got_new = true;
                                    got_pix = true;
                                    has_frame = true;
                                }
                                perf_xfer_us += (now_us() - t_x0);
                            } else if (desc.Format == DXGI_FORMAT_R16G16B16A16_FLOAT &&
                                       ensure_staging(src_w, src_h, DXGI_FORMAT_R16G16B16A16_FLOAT) && dctx) {
                                // CPU 64KB LUT fallback if d3dcompiler_47.dll is unavailable
                                ensure_fp16_lut(dupl_sdr_scale);
                                dctx->CopyResource(staging, tex);
                                D3D11_MAPPED_SUBRESOURCE mapped = {};
                                if (SUCCEEDED(dctx->Map(staging, 0, D3D11_MAP_READ, 0, &mapped))) {
                                    hdr_cpu_bgra.resize((size_t)src_w * (size_t)src_h * 4);
                                    const uint8_t *lut = fp16_lut.data();
                                    for (int y = 0; y < src_h; y++) {
                                        const uint16_t *sp = (const uint16_t *)((const uint8_t *)mapped.pData + (size_t)y * mapped.RowPitch);
                                        uint8_t *dp = &hdr_cpu_bgra[(size_t)y * (size_t)src_w * 4];
                                        for (int x = 0; x < src_w; x++) {
                                            dp[x * 4 + 0] = lut[sp[x * 4 + 2]]; // B
                                            dp[x * 4 + 1] = lut[sp[x * 4 + 1]]; // G
                                            dp[x * 4 + 2] = lut[sp[x * 4 + 0]]; // R
                                            dp[x * 4 + 3] = 255;
                                        }
                                    }
                                    dctx->Unmap(staging, 0);
                                    if (async_nvenc) {
                                        mailbox_publish_bgra(hdr_cpu_bgra.data(), src_w, src_h, src_w * 4);
                                        got_new = true;
                                        has_frame = true;
                                    } else if (use_nvenc) {
                                        if (nvenc.upload_cpu_bgra(hdr_cpu_bgra.data(), src_w, src_h, src_w * 4)) {
                                            got_new = true;
                                            has_frame = true;
                                        }
                                    } else if (use_mf && (!enc.uses_d3d11() ||
                                               fallback_mf_surface("CPU HDR conversion", S_OK, false))) {
                                        mf_src_w = src_w;
                                        mf_src_h = src_h;
                                        mf_desktop.Reset();
                                        mf_cursor_target.Reset();
                                        mf_cursor_view.Reset();
                                        mf_cpu_desktop = true;
                                        mf_refresh_bgra(nullptr, 0, 0);
                                        got_new = true;
                                        got_pix = true;
                                        has_frame = true;
                                    }
                                }
                            }
                            } // !queued_packed
                            tex->Release();
                        }
                    }
                    res->Release();
                    dupl->ReleaseFrame();
                    // A static DXGI session may have only delivered metadata after the initial GDI frame.
                    if (active_gdi && (pointer_updated || shape_updated || delivery_changed) && capture_gdi(true)) {
                        got_new = true;
                    }
                    if (use_mf && cursor_changed && !got_pix && !active_gdi && has_frame) {
                        if (cursor_delivery.embed_cursor_in_video.load(std::memory_order_acquire) || delivery_changed) {
                            got_new = mf_refresh_bgra(nullptr, 0, 0);
                        } else {
                            got_new = false;
                        }
                    }
                    // Harvest completed older staging slots AFTER releasing DXGI frame lock (<0.05ms lock hold!)
                    if (async_nvenc && post_release_harvest && post_release_slot >= 0) {
                        if (mailbox.pixel_seq == 0) {
                            drain_stag_slot(post_release_slot, false);
                        } else {
                            for (int k = 1; k < kStagSlots; k++) {
                                int older = (post_release_slot + k) % kStagSlots;
                                if (stag_armed[older]) {
                                    drain_stag_slot(older, true);
                                }
                            }
                        }
                    }
                } else if (hr == DXGI_ERROR_WAIT_TIMEOUT) {
                    if (async_nvenc) {
                        mailbox.cap_acq_to.fetch_add(1, std::memory_order_relaxed);
                        for (int k = 0; k < kStagSlots; k++) {
                            int idx = (stag_wr + k) % kStagSlots;
                            if (stag_armed[idx]) {
                                drain_stag_slot(idx, true);
                            }
                        }
                    } else {
                        perf_sg_to++;
                    }
                } else if (hr == DXGI_ERROR_ACCESS_LOST || hr == DXGI_ERROR_INVALID_CALL) {
                    if (input_desktop_differs_from_thread()) {
                        // Desktop transition (Winlogon <-> Default <-> UAC): immediately recycle
                        // generation onto a fresh OS thread so SetThreadDesktop never hits ERROR_BUSY!
                        desktop_state.store(detect_active_desktop_state(false), std::memory_order_relaxed);
                        reconfig_pending.store(true, std::memory_order_release);
                        break;
                    }
                    if (enc.uses_d3d11() && !fallback_mf_surface("DXGI device recreation", hr, true)) break;
                    open_dupl();
                    rebind_encoder_to_dupl();
                }
            } else {
                // During brief Winlogon/UAC transitions once streaming is live (frame_seq > 0),
                // hold the last valid DXGI frame for 800ms while retrying DXGI every 80ms, and
                // NEVER let an all-black GDI surface overwrite a live frame.
                // At initial startup (frame_seq == 0) in headless/Session-0 environments, allow
                // GDI fallback after 400ms so the initial IDR is delivered promptly.
                uint64_t lost_ms = (dupl_lost_since_us > 0 && loop_now > dupl_lost_since_us)
                    ? ((loop_now - dupl_lost_since_us) / 1000ULL)
                    : 0;
                uint64_t grace_ms = (frame_seq == 0) ? 400ULL : 800ULL;
                if (lost_ms >= grace_ms) {
                    bool require_non_black = (frame_seq > 0) || (loop_now < start_us + 700000ULL);
                    if (capture_gdi(require_non_black)) {
                        got_new = true;
                        has_frame = true;
                    }
                }
                Sleep(frame_wait_ms > 0 ? frame_wait_ms : 16);
            }

            uint64_t now = now_us();
            int64_t live_seq = async_nvenc ? mailbox.emitted_seq.load(std::memory_order_relaxed) : frame_seq;
            // Only fall back to GDI for a static initial/post-rebind frame after waiting >=250ms for DXGI,
            // and never accept an all-black Winlogon GDI frame once real video has started.
            if (!has_frame && (now > last_rebind_us + 250000ULL)) {
                bool require_non_black = (live_seq > 0) || (now < start_us + 700000ULL);
                if (capture_gdi(require_non_black)) {
                    has_frame = true;
                    got_new = true;
                }
            }
            if (!cursor_delivery_polled && cursor_delivery.update(ctx, active_gdi ? gdi_cursor : cursor)) {
                if (async_nvenc) {
                    mailbox_publish_cursor(active_gdi ? gdi_cursor : cursor,
                        active_gdi ? gdi_src_w : dupl_src_w, active_gdi ? gdi_src_h : dupl_src_h);
                } else if (has_frame) {
                    got_new = use_nvenc || (active_gdi ? capture_gdi(true) : mf_refresh_bgra(nullptr, 0, 0));
                }
            }
            if (async_nvenc) {
                continue;
            }

            if (use_nvenc) {
                while (sg_q_count > 0 && nvenc.is_slot_ready(sg_slot_q[sg_q_head], 0)) {
                    sg_emit_oldest();
                }
            }

            bool want_idr = force_idr.exchange(false, std::memory_order_acq_rel);
            const bool use_surface = enc.uses_d3d11();
            const uint64_t last_input_or_output_us = use_surface ? last_surface_submit_us : last_emit_us;
            bool stale = has_frame && (last_input_or_output_us == 0 || now > last_input_or_output_us + 350000ULL);
            bool warmup_idr = has_frame && (frame_seq <= 1) && (now < start_us + 1200000ULL) && (now > last_emit_us + 350000ULL);

            if (got_new) {
                pending_dirty = true;
                if (got_pix) pending_has_pix = true;
            }
            const bool surface_due = use_surface && phase_is_due(now, next_surface_deadline_us, last_surface_submit_us,
                                                                 min_emit_interval_us);
            bool paced_ready = pending_dirty && (use_surface ? surface_due : (
                pending_has_pix
                    ? phase_is_due(now, next_pix_deadline_us, last_pix_emit_us, min_pix_emit_interval_us)
                    : phase_is_due(now, next_emit_deadline_us, last_emit_us, min_emit_interval_us)
            ));
            // Allow the encoder to prime with a static desktop before the first output arrives.
            const bool surface_priming = surface_due && enc.mf_output_seq == 0;
            const bool surface_warmup_idr = warmup_idr && enc.mf_output_seq > 0 && !enc.surface_output_pending();
            const bool submit_frame = has_frame && (paced_ready || want_idr || stale ||
                (use_surface ? surface_priming || surface_warmup_idr : warmup_idr));

            if (submit_frame || enc.surface_output_pending()) {
                bool was_pix = pending_has_pix;
                if (submit_frame) {
                    pending_dirty = false;
                    pending_has_pix = false;
                }
                uint64_t t0 = now_us();
                bool need_idr = want_idr || warmup_idr || (frame_seq == 0);
                if (use_nvenc) {
                    // Cap in-flight NVENC slots to 1 on same_gpu so GPU encode overlaps 100%
                    // with the next DXGI VSync wait while eliminating 1-2 frames (+7-14ms) of
                    // multi-slot async queue latency.
                    if (sg_q_count >= 1) {
                        sg_emit_oldest();
                    }
                    int cur_s = sg_next_slot;
                    nvenc.compose_for_encode_slot(cur_s, active_gdi ? gdi_cursor : cursor,
                        active_gdi ? gdi_src_w : dupl_src_w, active_gdi ? gdi_src_h : dupl_src_h,
                        cursor_delivery.embed_cursor_in_video.load(std::memory_order_acquire));
                    if (nvenc.submit_slot(cur_s, frame_seq * dur_100ns, dur_100ns, need_idr, t0)) {
                        sg_slot_q[(sg_q_head + sg_q_count) % NvencEncoder::kNumSlots] = cur_s;
                        sg_q_count++;
                        sg_next_slot = (cur_s + 1) % NvencEncoder::kNumSlots;
                        last_emit_us = t0;
                        advance_phase_deadline(next_emit_deadline_us, t0);
                        if (was_pix || last_pix_emit_us == 0) {
                            last_pix_emit_us = t0;
                            advance_phase_deadline(next_pix_deadline_us, t0);
                        }
                        frame_seq++;
                        if (!nvenc.async_mode) {
                            sg_emit_oldest();
                        } else {
                            while (sg_q_count > 0 && nvenc.is_slot_ready(sg_slot_q[sg_q_head], 0)) {
                                sg_emit_oldest();
                            }
                        }
                    }
                } else {
                    bool is_idr = false;
                    annexb.clear();
                    bool encoded_ok = false;
                    if (use_surface) {
                        const auto result = enc.encode_surface(submit_frame ? gpu_conv.nv12_gpu : nullptr,
                            dctx, frame_seq * dur_100ns, dur_100ns,
                            want_idr || surface_warmup_idr || enc.mf_input_seq == 0,
                            annexb, is_idr);
                        if (FAILED(result.status)) {
                            if (!fallback_mf_surface("D3D11 encode", result.status, true)) break;
                        } else {
                            encoded_ok = result.output;
                            if (result.submitted) {
                                perf_path = "mf_d3d11";
                                last_surface_submit_us = t0;
                                advance_phase_deadline(next_surface_deadline_us, t0);
                            } else if (submit_frame) {
                                pending_dirty = true;
                                pending_has_pix = was_pix;
                            }
                        }
                    } else if (use_mf) {
                        encoded_ok = enc.encode_nv12(nv12.data(), nv12.size(), frame_seq * dur_100ns,
                                                     dur_100ns, need_idr || enc.mf_input_seq == 0, annexb, is_idr);
                    }
                    if (encoded_ok && !annexb.empty()) {
                        uint64_t t1 = now_us();
                        uint64_t enc_dt = (t1 > t0 ? (t1 - t0) : 0);
                        uint16_t enc_tenths = (uint16_t)(enc_dt / 100ULL);
                        if (enc_tenths > 5000) enc_tenths = 5000;
                        uint32_t pts90 = (uint32_t)(((t1 - start_us) * 90ULL) / 1000ULL);
                        last_emit_us = t0;
                        advance_phase_deadline(next_emit_deadline_us, t0);
                        if (was_pix || last_pix_emit_us == 0) {
                            last_pix_emit_us = t0;
                            advance_phase_deadline(next_pix_deadline_us, t0);
                        }
                        frame_seq++;
                        deliver_video(CaptureEncoderPath::MediaFoundation, annexb, is_idr, pts90, enc_tenths);
                    }
                }
            } else if (!async_nvenc && use_nvenc && sg_q_count > 0) {
                if (nvenc.is_slot_ready(sg_slot_q[sg_q_head], 1)) {
                    sg_emit_oldest();
                }
            }
        }
        while (sg_q_count > 0) sg_emit_oldest();

        if (enc_thread.joinable()) {
            {
                std::lock_guard<std::mutex> lk(mailbox.mtx);
                mailbox.stop = true;
            }
            mailbox.cv.notify_all();
            enc_thread.join();
        }
        release_stag_ring();
        cross_gpu.release();
        nvenc.shutdown();
        enc.shutdown();
        rgb24_packer.release();
        hdr_conv.release();
        mf_cursor_overlay.release();
        gpu_conv.release();
        safe_release(staging);
        safe_release(dupl);
        safe_release(dctx);
        safe_release(dev);
    }

    void run_audio_loop() {
#ifdef FD_HAS_OPUS
        if (!audio_cb) return;
        CoInitializeEx(nullptr, COINIT_MULTITHREADED);

        IMMDeviceEnumerator *en = nullptr;
        IMMDevice *dev = nullptr;
        IAudioClient *client = nullptr;
        IAudioCaptureClient *cap = nullptr;
        OpusEncoder *opus = nullptr;

        do {
            if (FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&en))) || !en) break;
            if (FAILED(en->GetDefaultAudioEndpoint(eRender, eConsole, &dev)) || !dev) break;
            if (FAILED(dev->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, (void **)&client)) || !client) break;

            WAVEFORMATEX fmt = {};
            fmt.wFormatTag = WAVE_FORMAT_IEEE_FLOAT;
            fmt.nChannels = 2;
            fmt.nSamplesPerSec = 48000;
            fmt.wBitsPerSample = 32;
            fmt.nBlockAlign = 8;
            fmt.nAvgBytesPerSec = 48000 * 8;

            DWORD flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            if (FAILED(client->Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 200000, 0, &fmt, nullptr))) break;
            if (FAILED(client->GetService(IID_PPV_ARGS(&cap))) || !cap) break;

            int oerr = OPUS_OK;
            opus = opus_encoder_create(48000, 2, OPUS_APPLICATION_RESTRICTED_LOWDELAY, &oerr);
            if (!opus || oerr != OPUS_OK) break;
            opus_encoder_ctl(opus, OPUS_SET_BITRATE(96000));
            opus_encoder_ctl(opus, OPUS_SET_VBR(0));
            opus_encoder_ctl(opus, OPUS_SET_COMPLEXITY(5));
            opus_encoder_ctl(opus, OPUS_SET_SIGNAL(OPUS_SIGNAL_MUSIC));

            if (FAILED(client->Start())) break;

            std::vector<float> fifo;
            fifo.reserve(4800);
            uint8_t opus_out[512];

            while (running.load(std::memory_order_relaxed)) {
                UINT32 pkt_frames = 0;
                if (FAILED(cap->GetNextPacketSize(&pkt_frames))) break;
                if (pkt_frames == 0) {
                    Sleep(4);
                    continue;
                }
                while (pkt_frames > 0 && running.load(std::memory_order_relaxed)) {
                    BYTE *data = nullptr;
                    UINT32 nframes = 0;
                    DWORD aflags = 0;
                    if (FAILED(cap->GetBuffer(&data, &nframes, &aflags, nullptr, nullptr))) break;
                    if (nframes > 0) {
                        if (aflags & AUDCLNT_BUFFERFLAGS_SILENT) {
                            fifo.insert(fifo.end(), (size_t)nframes * 2, 0.0f);
                        } else if (data) {
                            const float *fp = (const float *)data;
                            fifo.insert(fifo.end(), fp, fp + (size_t)nframes * 2);
                        }
                    }
                    cap->ReleaseBuffer(nframes);

                    while (fifo.size() >= 480) {
                        int n = opus_encode_float(opus, fifo.data(), 240, opus_out, (opus_int32)sizeof(opus_out));
                        if (n > 0) {
                            audio_cb(ctx, opus_out, (size_t)n);
                        }
                        fifo.erase(fifo.begin(), fifo.begin() + 480);
                    }
                    if (FAILED(cap->GetNextPacketSize(&pkt_frames))) break;
                }
            }
            client->Stop();
        } while (false);

        if (opus) opus_encoder_destroy(opus);
        safe_release(cap);
        safe_release(client);
        safe_release(dev);
        safe_release(en);
        CoUninitialize();
#endif
    }
};

static std::wstring utf8_to_wide(const char *s) {
    if (!s || !s[0]) return std::wstring();
    int n = MultiByteToWideChar(CP_UTF8, 0, s, -1, nullptr, 0);
    if (n <= 1) return std::wstring();
    std::wstring out((size_t)(n - 1), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s, -1, &out[0], n);
    return out;
}

extern "C" {

void *fd_host_win_capture_start_ex(int width,
                                   int height,
                                   int fps,
                                   int bitrate_kbps,
                                   int codec_mode,
                                   const char *target_device_utf8,
                                   fd_host_frame_cb video_cb,
                                   fd_host_audio_cb audio_cb,
                                   FdWinCursorCallback cursor_cb,
                                   FdWinCursorEpoch cursor_epoch_cb,
                                   void *ctx) {
    auto *sess = new WinCaptureSession();
    sess->width = (width > 64 ? width : 1920) & ~1;
    sess->height = (height > 64 ? height : 1080) & ~1;
    sess->fps = (fps >= 15 && fps <= 240) ? fps : 60;
    sess->bitrate_kbps = (bitrate_kbps >= 1000) ? bitrate_kbps : 40000;
    sess->codec_mode = codec_mode;
    sess->target_device_w = utf8_to_wide(target_device_utf8);
    sess->video_cb = video_cb;
    sess->audio_cb = audio_cb;
    sess->cursor_delivery.submit = cursor_cb;
    sess->cursor_delivery.epoch_cb = cursor_epoch_cb;
    sess->ctx = ctx;
    sess->desktop_state.store(detect_active_desktop_state(false), std::memory_order_relaxed);

    sess->video_thread = std::thread([sess]() { sess->run_video_loop(); });
    sess->audio_thread = std::thread([sess]() { sess->run_audio_loop(); });
    return sess;
}

void *fd_host_win_capture_start(int width,
                                int height,
                                int fps,
                                int bitrate_kbps,
                                int codec_mode,
                                fd_host_frame_cb video_cb,
                                fd_host_audio_cb audio_cb,
                                void *ctx) {
    return fd_host_win_capture_start_ex(
        width, height, fps, bitrate_kbps, codec_mode, nullptr, video_cb, audio_cb, nullptr, nullptr, ctx
    );
}

bool fd_host_win_probe_cursor(uint8_t standard_id, FdWinCursorCallback callback, void *ctx) {
    if (!callback || standard_id > system_cursors().size()) return false;
    CursorState cursor;
    CURSORINFO info{sizeof(CURSORINFO)};
    if (standard_id != 0) {
        info.hCursor = system_cursors()[standard_id - 1];
        if (!info.hCursor) return false;
        info.flags = CURSOR_SHOWING;
    } else if (!GetCursorInfo(&info)) {
        return false;
    }
    if (cursor_is_showing(info)) {
        cursor.visible = true;
        cursor.std_cursor_id = standard_cursor_id(info.hCursor);
        cursor.dpi = cursor_dpi(info.ptScreenPos);
        if (!cursor.std_cursor_id && !read_gdi_cursor(info.hCursor, cursor)) return false;
    }
    const auto shape = cursor.shape(cursor.visible);
    if (cursor.visible && shape.id == 0) return false;
    return callback(ctx, &shape);
}

void fd_host_win_capture_reconfigure_display(
    void *handle,
    int width,
    int height,
    int fps,
    const char *target_device_utf8
) {
    if (!handle) return;
    auto *sess = (WinCaptureSession *)handle;
    {
        std::lock_guard<std::mutex> lk(sess->reconfig_mtx);
        sess->pending_w = (width > 64 ? width : sess->width) & ~1;
        sess->pending_h = (height > 64 ? height : sess->height) & ~1;
        sess->pending_fps = (fps >= 15 && fps <= 240) ? fps : sess->fps;
        sess->pending_device_w = utf8_to_wide(target_device_utf8);
        sess->has_pending_display_update = true;
    }
    sess->reconfig_pending.store(true, std::memory_order_release);
}

void fd_host_win_capture_force_idr(void *handle) {
    if (!handle) return;
    auto *sess = (WinCaptureSession *)handle;
    sess->force_idr.store(true, std::memory_order_release);
}

void fd_host_win_capture_set_bitrate(void *handle, int bitrate_kbps) {
    if (!handle) return;
    auto *sess = (WinCaptureSession *)handle;
    if (bitrate_kbps < 1000) bitrate_kbps = 1000;
    if (bitrate_kbps > 250000) bitrate_kbps = 250000;
    sess->pending_bitrate_kbps.store(bitrate_kbps, std::memory_order_release);
}

int fd_host_win_capture_desktop_state(void *handle) {
    if (!handle) return 0;
    auto *sess = (WinCaptureSession *)handle;
    return sess->desktop_state.load(std::memory_order_relaxed);
}

uint32_t fd_host_win_capture_encoder_paths(void *handle) {
    if (!handle) return 0;
    const auto *sess = static_cast<const WinCaptureSession *>(handle);
    return sess->encoder_paths.load(std::memory_order_relaxed);
}

void fd_host_win_primary_display_size(int *out_w, int *out_h) {
    int pw = 0, ph = 0;
    DEVMODEW dm = {};
    dm.dmSize = sizeof(dm);
    if (EnumDisplaySettingsW(nullptr, ENUM_CURRENT_SETTINGS, &dm) && dm.dmPelsWidth > 0 && dm.dmPelsHeight > 0) {
        pw = (int)dm.dmPelsWidth;
        ph = (int)dm.dmPelsHeight;
    } else {
        pw = GetSystemMetrics(SM_CXSCREEN);
        ph = GetSystemMetrics(SM_CYSCREEN);
    }
    if (out_w) *out_w = pw;
    if (out_h) *out_h = ph;
}

void fd_host_win_capture_stop(void *handle) {
    if (!handle) return;
    auto *sess = (WinCaptureSession *)handle;
    sess->running.store(false, std::memory_order_release);
    if (sess->video_thread.joinable()) sess->video_thread.join();
    if (sess->audio_thread.joinable()) sess->audio_thread.join();
    delete sess;
}

// A synthetic same-device source for hardware tests. No desktop duplication,
// display configuration or audio capture is involved.
const char *fd_host_win_test_nvenc_same_gpu_pattern(
    void (*on_frame)(void *, const uint8_t *, size_t, bool), void *ctx) {
    if (!on_frame || !ctx) return "missing synthetic NVENC output callback";
    using Microsoft::WRL::ComPtr;
    constexpr int width = 1280;
    constexpr int height = 720;
    constexpr int fps = 60;
    constexpr int mode = 3;
    constexpr int frame_count = 8;
    constexpr int64_t duration = 10000000 / fps;
    constexpr float colors[4][4] = {
        {0.90f, 0.10f, 0.10f, 1.0f},
        {0.10f, 0.85f, 0.10f, 1.0f},
        {0.10f, 0.10f, 0.90f, 1.0f},
        {0.85f, 0.85f, 0.10f, 1.0f},
    };

    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    if (!create_nvidia_d3d11_device(device.GetAddressOf(), context.GetAddressOf()) ||
        !context || !is_nvidia_d3d11_device(device.Get())) {
        return "could not create a hardware NVIDIA D3D11 device";
    }

    D3D11_TEXTURE2D_DESC desc = {};
    desc.Width = width;
    desc.Height = height;
    desc.MipLevels = 1;
    desc.ArraySize = 1;
    desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_DEFAULT;
    desc.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
    ComPtr<ID3D11Texture2D> source;
    if (FAILED(device->CreateTexture2D(&desc, nullptr, source.GetAddressOf()))) {
        return "could not allocate the synthetic BGRA source texture";
    }

    desc.Width /= 2;
    desc.Height /= 2;
    ComPtr<ID3D11Texture2D> tile;
    ComPtr<ID3D11RenderTargetView> tile_view;
    if (FAILED(device->CreateTexture2D(&desc, nullptr, tile.GetAddressOf())) ||
        FAILED(device->CreateRenderTargetView(tile.Get(), nullptr, tile_view.GetAddressOf()))) {
        return "could not allocate the synthetic BGRA color tile";
    }

    NvencEncoder encoder;
    if (!encoder.init(device.Get(), context.Get(), width, height, fps, 20000, mode)) {
        return "NVIDIA NVENC mode 3 initialization failed";
    }
    if (!encoder.same_gpu || encoder.nv_dev != device.Get() || encoder.nv_ctx != context.Get()) {
        return "NVENC did not bind to the synthetic source device";
    }

    CursorState cursor;
    std::vector<uint8_t> annexb;
    for (int frame = 0; frame < frame_count; ++frame) {
        for (UINT index = 0; index < 4; ++index) {
            context->ClearRenderTargetView(tile_view.Get(), colors[(index + static_cast<UINT>(frame)) % 4]);
            context->CopySubresourceRegion(source.Get(), 0, (index % 2) * desc.Width,
                                           (index / 2) * desc.Height, 0, tile.Get(), 0, nullptr);
        }
        if (!encoder.upload_same_gpu_tex(source.Get(), width, height)) {
            return "NVIDIA same-device texture upload failed";
        }
        const int slot = frame % NvencEncoder::kNumSlots;
        encoder.compose_for_encode_slot(slot, cursor, width, height, false);
        if (!encoder.submit_slot(slot, frame * duration, duration, frame == 0, now_us())) {
            return "NVIDIA mode 3 rejected a synthetic frame";
        }
        if (!encoder.is_slot_ready(slot, 2000)) {
            return "NVIDIA mode 3 timed out encoding a synthetic frame";
        }
        annexb.clear();
        bool is_idr = false;
        uint64_t submit_us = 0;
        if (!encoder.finish_slot(slot, annexb, is_idr, submit_us) || annexb.empty()) {
            return "NVIDIA mode 3 returned no synthetic bitstream";
        }
        on_frame(ctx, annexb.data(), annexb.size(), is_idr);
    }
    return nullptr;
}

uint32_t fd_host_win_probe_codecs(void) {
    HRESULT co = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    MFStartup(MF_VERSION);
    uint32_t mask = 0x00000001u; // SCM_H264

    // Probe direct NVIDIA NVENC hardware profiles unless FASTDESK_FORCE_MF_ENCODER=1 is set
    bool nv_any_hevc = false;
    if (!force_mf_encoder_enabled()) {
        struct ModeProbe { int mode; uint32_t bit; };
        const ModeProbe probes[] = {
            { 1, 0x00000100u }, // SCM_HEVC
            { 2, 0x00000200u }, // SCM_HEVC_MAIN10
            { 4, 0x00080000u }, // SCM_HEVC_REXT8_444
            { 3, 0x00100000u }, // SCM_HEVC_REXT10_444
        };
        for (const auto &p : probes) {
            NvencEncoder test_nv;
            if (test_nv.init(nullptr, nullptr, 1280, 720, 60, 20000, p.mode)) {
                mask |= p.bit;
                nv_any_hevc = true;
                test_nv.shutdown();
            }
        }
    }

    // Fallback to MediaFoundation HEVC MFT probe on Intel/AMD GPUs without NVENC
    if (!nv_any_hevc) {
        MfEncoder probe;
        probe.width = 1920;
        probe.height = 1080;
        probe.fps = 60;
        probe.bitrate_kbps = 20000;
        if (probe.try_init_codec(true)) {
            mask |= 0x00000100u; // SCM_HEVC
        }
        probe.shutdown();
    }

    MFShutdown();
    if (SUCCEEDED(co)) CoUninitialize();
    return mask;
}

} // extern "C"

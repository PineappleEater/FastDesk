#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <functiondiscoverykeys_devpkey.h>
#include <propvarutil.h>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <deque>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

// Standard Windows Vista+ COM interface used to switch default audio endpoints.
struct __declspec(uuid("f8679f50-850a-41cf-9c72-430f290290c8")) IPolicyConfig : public IUnknown {
    virtual HRESULT STDMETHODCALLTYPE GetMixFormat(PCWSTR, WAVEFORMATEX **) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetDeviceFormat(PCWSTR, INT, WAVEFORMATEX **) = 0;
    virtual HRESULT STDMETHODCALLTYPE ResetDeviceFormat(PCWSTR) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetDeviceFormat(PCWSTR, WAVEFORMATEX *, WAVEFORMATEX *) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetProcessingPeriod(PCWSTR, INT, PINT64, PINT64) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetProcessingPeriod(PCWSTR, PINT64) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetShareMode(PCWSTR, struct DeviceShareMode *) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetShareMode(PCWSTR, struct DeviceShareMode *) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetPropertyValue(PCWSTR, const PROPERTYKEY &, PROPVARIANT *) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetPropertyValue(PCWSTR, const PROPERTYKEY &, PROPVARIANT *) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetDefaultEndpoint(PCWSTR wszDeviceId, ERole role) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetEndpointVisibility(PCWSTR, INT) = 0;
};

static const GUID kClsidPolicyConfig = {
    0x870af99c, 0x171d, 0x4f9e, {0xaf, 0x0d, 0xe6, 0x3d, 0xf4, 0x0c, 0x2b, 0xc9}
};
static const GUID kIidPolicyConfig = {
    0xf8679f50, 0x850a, 0x41cf, {0x9c, 0x72, 0x43, 0x0f, 0x29, 0x02, 0x90, 0xc8}
};

static constexpr uint32_t kMicRenderRate = 24000;
static constexpr size_t kMaxQueuedSamples = kMicRenderRate / 8;     // 125 ms
static constexpr size_t kTrimTargetSamples = kMicRenderRate / 25;   // 40 ms

namespace {

struct VirtualMicPair {
    std::wstring render_id;
    std::wstring capture_id;
    std::string display_name;
};

std::mutex g_ctrl_mu;
std::mutex g_ring_mu;
std::deque<int16_t> g_ring;
std::atomic<bool> g_running{false};
std::thread g_render_thread;
std::wstring g_prev_console_cap;
std::wstring g_prev_comm_cap;
std::wstring g_active_cap_id;
std::string g_active_name;
bool g_switched_default = false;

std::string wide_to_utf8(const std::wstring &ws) {
    if (ws.empty()) return {};
    int len = WideCharToMultiByte(CP_UTF8, 0, ws.data(), (int)ws.size(), nullptr, 0, nullptr, nullptr);
    if (len <= 0) return {};
    std::string out((size_t)len, '\0');
    WideCharToMultiByte(CP_UTF8, 0, ws.data(), (int)ws.size(), out.data(), len, nullptr, nullptr);
    return out;
}

bool contains_ci(const std::wstring &haystack, const wchar_t *needle) {
    std::wstring h = haystack;
    std::wstring n(needle);
    for (auto &c : h) c = towlower(c);
    for (auto &c : n) c = towlower(c);
    return h.find(n) != std::wstring::npos;
}

struct AudioEndpointInfo {
    std::wstring id;
    std::wstring name;
};

std::vector<AudioEndpointInfo> enum_endpoints(IMMDeviceEnumerator *en, EDataFlow flow) {
    std::vector<AudioEndpointInfo> out;
    IMMDeviceCollection *coll = nullptr;
    if (FAILED(en->EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE, &coll)) || !coll) return out;
    UINT count = 0;
    coll->GetCount(&count);
    for (UINT i = 0; i < count; i++) {
        IMMDevice *dev = nullptr;
        if (FAILED(coll->Item(i, &dev)) || !dev) continue;
        LPWSTR id = nullptr;
        IPropertyStore *store = nullptr;
        if (SUCCEEDED(dev->GetId(&id)) && id) {
            std::wstring name;
            if (SUCCEEDED(dev->OpenPropertyStore(STGM_READ, &store)) && store) {
                PROPVARIANT pv;
                PropVariantInit(&pv);
                if (SUCCEEDED(store->GetValue(PKEY_Device_FriendlyName, &pv)) && pv.vt == VT_LPWSTR && pv.pwszVal) {
                    name = pv.pwszVal;
                }
                PropVariantClear(&pv);
                store->Release();
            }
            out.push_back(AudioEndpointInfo{std::wstring(id), name});
            CoTaskMemFree(id);
        }
        dev->Release();
    }
    coll->Release();
    return out;
}

bool find_virtual_mic_pair(IMMDeviceEnumerator *en, VirtualMicPair &out) {
    auto renders = enum_endpoints(en, eRender);
    auto captures = enum_endpoints(en, eCapture);

    struct Pattern {
        const wchar_t *render_pat;
        const wchar_t *capture_pat;
    };
    const Pattern patterns[] = {
        {L"FastDesk Microphone", L"FastDesk Microphone"},
        {L"CABLE Input", L"CABLE Output"},
        {L"Steam Streaming Microphone", L"Steam Streaming Microphone"},
        {L"VoiceMeeter Input", L"VoiceMeeter Output"},
    };
    for (const auto &pat : patterns) {
        const AudioEndpointInfo *r_match = nullptr;
        const AudioEndpointInfo *c_match = nullptr;
        for (const auto &r : renders) {
            if (contains_ci(r.name, pat.render_pat)) {
                r_match = &r;
                break;
            }
        }
        for (const auto &c : captures) {
            if (contains_ci(c.name, pat.capture_pat)) {
                c_match = &c;
                break;
            }
        }
        if (r_match && c_match) {
            out.render_id = r_match->id;
            out.capture_id = c_match->id;
            out.display_name = wide_to_utf8(c_match->name);
            return true;
        }
    }
    return false;
}

std::wstring get_default_capture_id(IMMDeviceEnumerator *en, ERole role) {
    IMMDevice *dev = nullptr;
    if (FAILED(en->GetDefaultAudioEndpoint(eCapture, role, &dev)) || !dev) return {};
    LPWSTR id = nullptr;
    std::wstring res;
    if (SUCCEEDED(dev->GetId(&id)) && id) {
        res = id;
        CoTaskMemFree(id);
    }
    dev->Release();
    return res;
}

bool set_default_capture_id(const std::wstring &id, ERole role) {
    if (id.empty()) return false;
    IPolicyConfig *cfg = nullptr;
    HRESULT hr = CoCreateInstance(kClsidPolicyConfig, nullptr, CLSCTX_ALL, kIidPolicyConfig, (void **)&cfg);
    if (FAILED(hr) || !cfg) return false;
    hr = cfg->SetDefaultEndpoint(id.c_str(), role);
    cfg->Release();
    return SUCCEEDED(hr);
}

void render_loop(std::wstring render_id) {
    HRESULT com_hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    bool com_init = SUCCEEDED(com_hr);

    IMMDeviceEnumerator *en = nullptr;
    IMMDevice *dev = nullptr;
    IAudioClient *client = nullptr;
    IAudioRenderClient *render = nullptr;

    do {
        if (FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&en))) || !en) break;
        if (FAILED(en->GetDevice(render_id.c_str(), &dev)) || !dev) break;
        if (FAILED(dev->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, (void **)&client)) || !client) break;

        WAVEFORMATEX fmt{};
        fmt.wFormatTag = WAVE_FORMAT_PCM;
        fmt.nChannels = 1;
        fmt.nSamplesPerSec = kMicRenderRate;
        fmt.wBitsPerSample = 16;
        fmt.nBlockAlign = 2;
        fmt.nAvgBytesPerSec = kMicRenderRate * 2;

        DWORD flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if (FAILED(client->Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 600000, 0, &fmt, nullptr))) break;
        UINT32 buf_frames = 0;
        if (FAILED(client->GetBufferSize(&buf_frames)) || buf_frames == 0) break;
        if (FAILED(client->GetService(IID_PPV_ARGS(&render))) || !render) break;
        if (FAILED(client->Start())) break;

        while (g_running.load(std::memory_order_acquire)) {
            UINT32 padding = 0;
            if (FAILED(client->GetCurrentPadding(&padding))) break;
            UINT32 avail = (buf_frames > padding) ? (buf_frames - padding) : 0;
            if (avail > 0) {
                BYTE *data = nullptr;
                if (SUCCEEDED(render->GetBuffer(avail, &data)) && data) {
                    int16_t *dst = reinterpret_cast<int16_t *>(data);
                    std::lock_guard<std::mutex> lk(g_ring_mu);
                    if (g_ring.size() > kMaxQueuedSamples) {
                        size_t drop = g_ring.size() - kTrimTargetSamples;
                        g_ring.erase(g_ring.begin(), g_ring.begin() + (std::ptrdiff_t)drop);
                    }
                    UINT32 n = (UINT32)std::min<size_t>(avail, g_ring.size());
                    for (UINT32 i = 0; i < n; i++) {
                        dst[i] = g_ring.front();
                        g_ring.pop_front();
                    }
                    if (n < avail) {
                        std::memset(dst + n, 0, (avail - n) * sizeof(int16_t));
                    }
                    render->ReleaseBuffer(avail, 0);
                }
            }
            Sleep(8);
        }
        client->Stop();
    } while (false);

    if (render) render->Release();
    if (client) client->Release();
    if (dev) dev->Release();
    if (en) en->Release();
    if (com_init) CoUninitialize();
}

void copy_str(char *dst, size_t cap, const char *src) {
    if (!dst || cap == 0) return;
    if (!src) {
        dst[0] = '\0';
        return;
    }
    std::strncpy(dst, src, cap - 1);
    dst[cap - 1] = '\0';
}

} // namespace

extern "C" {

int fd_host_win_mic_start(char *out_name, size_t out_name_cap, char *out_err, size_t out_err_cap) {
    std::lock_guard<std::mutex> lk(g_ctrl_mu);
    if (g_running.load(std::memory_order_acquire)) {
        copy_str(out_name, out_name_cap, g_active_name.c_str());
        return 1;
    }

    HRESULT com_hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    bool com_init = SUCCEEDED(com_hr);

    IMMDeviceEnumerator *en = nullptr;
    VirtualMicPair pair;
    bool found = false;
    if (SUCCEEDED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&en))) && en) {
        found = find_virtual_mic_pair(en, pair);
        if (found) {
            g_prev_console_cap = get_default_capture_id(en, eConsole);
            g_prev_comm_cap = get_default_capture_id(en, eCommunications);
        }
        en->Release();
    }

    if (!found) {
        if (com_init) CoUninitialize();
        copy_str(
            out_err,
            out_err_cap,
            "未检测到虚拟麦克风设备，请先在 Windows 安装 VB-Cable（免费虚拟声卡）后重试"
        );
        return 0;
    }

    {
        std::lock_guard<std::mutex> rlk(g_ring_mu);
        g_ring.clear();
    }
    g_active_name = pair.display_name;
    g_active_cap_id = pair.capture_id;
    g_running.store(true, std::memory_order_release);
    g_render_thread = std::thread(render_loop, pair.render_id);

    g_switched_default = false;
    if (g_prev_console_cap != pair.capture_id) {
        if (set_default_capture_id(pair.capture_id, eConsole)) {
            g_switched_default = true;
        }
    }
    if (g_prev_comm_cap != pair.capture_id) {
        if (set_default_capture_id(pair.capture_id, eCommunications)) {
            g_switched_default = true;
        }
    }

    if (com_init) CoUninitialize();
    copy_str(out_name, out_name_cap, g_active_name.c_str());
    return 1;
}

void fd_host_win_mic_push(uint32_t sample_rate, uint8_t channels, const int16_t *pcm, size_t sample_count) {
    if (!pcm || sample_count == 0 || sample_rate < 8000 || sample_rate > 48000) return;
    if (!g_running.load(std::memory_order_acquire)) return;

    size_t ch = channels >= 2 ? 2 : 1;
    size_t frames = sample_count / ch;
    if (frames == 0) return;

    std::lock_guard<std::mutex> lk(g_ring_mu);
    if (sample_rate == kMicRenderRate && ch == 1) {
        g_ring.insert(g_ring.end(), pcm, pcm + frames);
    } else {
        double ratio = (double)sample_rate / (double)kMicRenderRate;
        for (double pos = 0.0; pos < (double)frames; pos += ratio) {
            size_t idx = (size_t)pos;
            size_t next = (idx + 1 < frames) ? (idx + 1) : idx;
            double frac = pos - (double)idx;
            auto sample_at = [&](size_t i) -> double {
                size_t b = i * ch;
                return (ch == 2) ? 0.5 * ((double)pcm[b] + (double)pcm[b + 1]) : (double)pcm[b];
            };
            double v = sample_at(idx) * (1.0 - frac) + sample_at(next) * frac;
            if (v > 32767.0) v = 32767.0;
            if (v < -32768.0) v = -32768.0;
            g_ring.push_back((int16_t)std::llround(v));
        }
    }
    if (g_ring.size() > kMaxQueuedSamples * 2) {
        size_t drop = g_ring.size() - kTrimTargetSamples;
        g_ring.erase(g_ring.begin(), g_ring.begin() + (std::ptrdiff_t)drop);
    }
}

void fd_host_win_mic_stop(void) {
    std::lock_guard<std::mutex> lk(g_ctrl_mu);
    if (!g_running.exchange(false, std::memory_order_acq_rel)) {
        return;
    }
    if (g_render_thread.joinable()) {
        g_render_thread.join();
    }
    HRESULT com_hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    bool com_init = SUCCEEDED(com_hr);
    if (g_switched_default) {
        IMMDeviceEnumerator *en = nullptr;
        if (SUCCEEDED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&en))) && en) {
            if (!g_prev_console_cap.empty() && get_default_capture_id(en, eConsole) == g_active_cap_id) {
                set_default_capture_id(g_prev_console_cap, eConsole);
            }
            if (!g_prev_comm_cap.empty() && get_default_capture_id(en, eCommunications) == g_active_cap_id) {
                set_default_capture_id(g_prev_comm_cap, eCommunications);
            }
            en->Release();
        }
    }
    if (com_init) CoUninitialize();
    g_switched_default = false;
    g_prev_console_cap.clear();
    g_prev_comm_cap.clear();
    g_active_cap_id.clear();
    g_active_name.clear();
    std::lock_guard<std::mutex> rlk(g_ring_mu);
    g_ring.clear();
}

} // extern "C"

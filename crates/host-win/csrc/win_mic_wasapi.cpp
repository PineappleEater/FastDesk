#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <ole2.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <endpointvolume.h>
#include <functiondiscoverykeys_devpkey.h>
#include <avrt.h>
#include <mmsystem.h>
#include <wrl/client.h>

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cwctype>
#include <string>
#include <vector>

using Microsoft::WRL::ComPtr;

namespace {

std::string wide_to_utf8(const wchar_t *w) {
    if (!w || !*w) return {};
    int needed = WideCharToMultiByte(CP_UTF8, 0, w, -1, nullptr, 0, nullptr, nullptr);
    if (needed <= 1) return {};
    std::string out(size_t(needed - 1), '\0');
    WideCharToMultiByte(CP_UTF8, 0, w, -1, out.data(), needed, nullptr, nullptr);
    return out;
}

std::string to_lower_ascii(std::string s) {
    for (char &c : s) {
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
    return s;
}

std::wstring device_friendly_name(IMMDevice *dev) {
    if (!dev) return {};
    ComPtr<IPropertyStore> props;
    if (FAILED(dev->OpenPropertyStore(STGM_READ, &props)) || !props) return {};
    PROPVARIANT var;
    PropVariantInit(&var);
    std::wstring result;
    if (SUCCEEDED(props->GetValue(PKEY_Device_FriendlyName, &var)) && var.vt == VT_LPWSTR && var.pwszVal) {
        result = var.pwszVal;
    }
    PropVariantClear(&var);
    return result;
}

std::wstring device_id_str(IMMDevice *dev) {
    if (!dev) return {};
    LPWSTR raw = nullptr;
    std::wstring out;
    if (SUCCEEDED(dev->GetId(&raw)) && raw) {
        out = raw;
        CoTaskMemFree(raw);
    }
    return out;
}

int virtual_cable_priority(const std::string &lower_name) {
    if (lower_name.find("fastdesk") != std::string::npos) return 100;
    if (lower_name.find("cable input") != std::string::npos) return 90;
    if (lower_name.find("vb-audio virtual") != std::string::npos) return 85;
    if (lower_name.find("virtual audio cable") != std::string::npos) return 80;
    if (lower_name.find("voicemeeter input") != std::string::npos) return 75;
    if (lower_name.find("virtual cable") != std::string::npos) return 70;
    return 0;
}

struct WinMicRenderContext {
    HRESULT com_hr = E_FAIL;
    HANDLE mmcss = nullptr;
    bool timer_1ms = false;
    bool started = false;
    bool null_tap = false;
    bool is_virtual = false;
    uint32_t channels = 2;
    uint32_t buffer_frames = 960;
    uint32_t period_frames = 480;
    std::string device_name;
    ComPtr<IAudioClient> client;
    ComPtr<IAudioRenderClient> render;
    ComPtr<IAudioMeterInformation> speaker_meter;
};

bool select_render_endpoint(
    IMMDeviceEnumerator *enumerator,
    const std::string &preferred_lower,
    bool allow_speaker_fallback,
    ComPtr<IMMDevice> &out_dev,
    std::string &out_name,
    bool &out_is_virtual
) {
    out_dev.Reset();
    out_name.clear();
    out_is_virtual = false;

    ComPtr<IMMDeviceCollection> collection;
    if (FAILED(enumerator->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &collection)) || !collection) {
        return false;
    }
    UINT count = 0;
    if (FAILED(collection->GetCount(&count))) return false;

    int best_prio = 0;
    ComPtr<IMMDevice> best_dev;
    std::string best_name;

    for (UINT i = 0; i < count; ++i) {
        ComPtr<IMMDevice> dev;
        if (FAILED(collection->Item(i, &dev)) || !dev) continue;
        std::string name = wide_to_utf8(device_friendly_name(dev.Get()).c_str());
        if (name.empty()) continue;
        std::string lower = to_lower_ascii(name);

        if (!preferred_lower.empty() && preferred_lower != "*") {
            if (lower.find(preferred_lower) != std::string::npos) {
                out_dev = dev;
                out_name = name;
                out_is_virtual = virtual_cable_priority(lower) > 0;
                return true;
            }
        }

        int prio = virtual_cable_priority(lower);
        if (prio > best_prio) {
            best_prio = prio;
            best_dev = dev;
            best_name = name;
        }
    }

    if (best_dev) {
        out_dev = best_dev;
        out_name = best_name;
        out_is_virtual = true;
        return true;
    }

    if (allow_speaker_fallback || preferred_lower == "*") {
        ComPtr<IMMDevice> def_dev;
        if (SUCCEEDED(enumerator->GetDefaultAudioEndpoint(eRender, eCommunications, &def_dev)) && def_dev) {
            out_dev = def_dev;
            out_name = wide_to_utf8(device_friendly_name(def_dev.Get()).c_str());
            out_is_virtual = virtual_cable_priority(to_lower_ascii(out_name)) > 0;
            return true;
        }
        if (SUCCEEDED(enumerator->GetDefaultAudioEndpoint(eRender, eConsole, &def_dev)) && def_dev) {
            out_dev = def_dev;
            out_name = wide_to_utf8(device_friendly_name(def_dev.Get()).c_str());
            out_is_virtual = virtual_cable_priority(to_lower_ascii(out_name)) > 0;
            return true;
        }
    }

    return false;
}

} // namespace

extern "C" int fd_win_mic_probe_virtual_cable(char *name_utf8, int cap) {
    if (name_utf8 && cap > 0) name_utf8[0] = '\0';
    HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    const bool need_uninit = SUCCEEDED(hr);

    ComPtr<IMMDeviceEnumerator> enumerator;
    int found = 0;
    if (SUCCEEDED(CoCreateInstance(
            __uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&enumerator))) && enumerator) {
        ComPtr<IMMDevice> dev;
        std::string name;
        bool is_virtual = false;
        if (select_render_endpoint(enumerator.Get(), "", false, dev, name, is_virtual) && is_virtual) {
            found = 1;
            if (name_utf8 && cap > 0) {
                std::snprintf(name_utf8, size_t(cap), "%s", name.c_str());
            }
        }
    }
    if (need_uninit) CoUninitialize();
    return found;
}

extern "C" void *fd_win_mic_render_open(
    const char *preferred_utf8,
    int allow_speaker_fallback,
    char *selected_name_utf8,
    int name_cap,
    int *out_is_virtual,
    int *out_period_frames,
    int *out_buffer_frames
) {
    if (selected_name_utf8 && name_cap > 0) selected_name_utf8[0] = '\0';
    if (out_is_virtual) *out_is_virtual = 0;
    if (out_period_frames) *out_period_frames = 480;
    if (out_buffer_frames) *out_buffer_frames = 960;

    auto *ctx = new WinMicRenderContext();
    ctx->com_hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    ctx->timer_1ms = (timeBeginPeriod(1) == TIMERR_NOERROR);
    DWORD task_idx = 0;
    ctx->mmcss = AvSetMmThreadCharacteristicsW(L"Pro Audio", &task_idx);

    ComPtr<IMMDeviceEnumerator> enumerator;
    if (FAILED(CoCreateInstance(
            __uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&enumerator))) || !enumerator) {
        ctx->null_tap = true;
        ctx->device_name = "virtual-tap (audio enumerator unavailable)";
        if (selected_name_utf8 && name_cap > 0) {
            std::snprintf(selected_name_utf8, size_t(name_cap), "%s", ctx->device_name.c_str());
        }
        return ctx;
    }

    std::string pref = preferred_utf8 ? to_lower_ascii(preferred_utf8) : "";
    ComPtr<IMMDevice> target_dev;
    if (!select_render_endpoint(
            enumerator.Get(), pref, allow_speaker_fallback != 0,
            target_dev, ctx->device_name, ctx->is_virtual) || !target_dev) {
        ctx->null_tap = true;
        ctx->device_name = "virtual-tap (no virtual cable installed)";
        if (selected_name_utf8 && name_cap > 0) {
            std::snprintf(selected_name_utf8, size_t(name_cap), "%s", ctx->device_name.c_str());
        }
        return ctx;
    }

    // Attach reference speaker peak meter if rendering to a distinct device or speaker.
    ComPtr<IMMDevice> console_spk;
    if (SUCCEEDED(enumerator->GetDefaultAudioEndpoint(eRender, eConsole, &console_spk)) && console_spk) {
        if (!ctx->is_virtual || device_id_str(console_spk.Get()) != device_id_str(target_dev.Get())) {
            console_spk->Activate(
                __uuidof(IAudioMeterInformation), CLSCTX_ALL, nullptr,
                reinterpret_cast<void **>(ctx->speaker_meter.GetAddressOf()));
        }
    }

    bool initialized = false;
    // Try IAudioClient3 minimum-period 48 kHz shared stream first for <10 ms WASAPI output latency.
    ComPtr<IAudioClient3> client3;
    if (SUCCEEDED(target_dev->Activate(
            __uuidof(IAudioClient3), CLSCTX_ALL, nullptr,
            reinterpret_cast<void **>(client3.GetAddressOf()))) && client3) {
        WAVEFORMATEX *mix = nullptr;
        if (SUCCEEDED(client3->GetMixFormat(&mix)) && mix) {
            UINT32 def_p = 0, fund_p = 0, min_p = 0, max_p = 0;
            if (mix->nSamplesPerSec == 48000
                && (mix->wFormatTag == WAVE_FORMAT_IEEE_FLOAT
                    || (mix->wFormatTag == WAVE_FORMAT_EXTENSIBLE && mix->wBitsPerSample == 32))
                && mix->nChannels >= 1 && mix->nChannels <= 8
                && SUCCEEDED(client3->GetSharedModeEnginePeriod(mix, &def_p, &fund_p, &min_p, &max_p))
                && min_p > 0) {
                if (SUCCEEDED(client3->InitializeSharedAudioStream(
                        AUDCLNT_SHAREMODE_SHARED, 0, mix, nullptr))) {
                    ctx->channels = mix->nChannels;
                    ctx->period_frames = min_p;
                    ctx->client = client3;
                    initialized = true;
                }
            }
            CoTaskMemFree(mix);
        }
    }

    if (!initialized) {
        if (SUCCEEDED(target_dev->Activate(
                __uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                reinterpret_cast<void **>(ctx->client.GetAddressOf()))) && ctx->client) {
            WAVEFORMATEX wfx = {};
            wfx.wFormatTag = WAVE_FORMAT_IEEE_FLOAT;
            wfx.nChannels = 2;
            wfx.nSamplesPerSec = 48000;
            wfx.wBitsPerSample = 32;
            wfx.nBlockAlign = 8;
            wfx.nAvgBytesPerSec = 48000 * 8;
            // Request 16 ms buffer with autoconvert SRC if mix format differs from 48 kHz.
            constexpr REFERENCE_TIME kBufferDuration = 160000; // 16 ms in 100-ns units
            const DWORD flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            if (SUCCEEDED(ctx->client->Initialize(
                    AUDCLNT_SHAREMODE_SHARED, flags, kBufferDuration, 0, &wfx, nullptr))) {
                ctx->channels = 2;
                ctx->period_frames = 480;
                initialized = true;
            }
        }
    }

    if (!initialized || !ctx->client
        || FAILED(ctx->client->GetBufferSize(&ctx->buffer_frames))
        || FAILED(ctx->client->GetService(IID_PPV_ARGS(&ctx->render))) || !ctx->render) {
        ctx->client.Reset();
        ctx->render.Reset();
        ctx->null_tap = true;
        ctx->device_name += " (fallback-tap)";
    }

    if (selected_name_utf8 && name_cap > 0) {
        std::snprintf(selected_name_utf8, size_t(name_cap), "%s", ctx->device_name.c_str());
    }
    if (out_is_virtual) *out_is_virtual = ctx->is_virtual ? 1 : 0;
    if (out_period_frames) *out_period_frames = int(ctx->period_frames);
    if (out_buffer_frames) *out_buffer_frames = int(ctx->buffer_frames);
    return ctx;
}

extern "C" int fd_win_mic_render_write(
    void *raw_ctx,
    const int16_t *mono_pcm,
    int samples,
    int *out_buffered_frames
) {
    if (out_buffered_frames) *out_buffered_frames = 0;
    auto *ctx = static_cast<WinMicRenderContext *>(raw_ctx);
    if (!ctx || !mono_pcm || samples <= 0) return -1;
    if (ctx->null_tap || !ctx->client || !ctx->render) {
        return samples;
    }

    UINT32 padding = 0;
    if (FAILED(ctx->client->GetCurrentPadding(&padding))) return -2;

    // Keep WASAPI shared buffer occupancy strictly bounded (<= 20 ms = 960 frames) so
    // scheduling hiccups never leave stale latency queued inside AudioDG.
    const UINT32 latency_cap = (std::min)(ctx->buffer_frames, 960u);
    UINT32 avail = (padding < latency_cap) ? (latency_cap - padding) : 0;
    int to_write = (std::min)(samples, int(avail));
    const int16_t *src = mono_pcm + (samples - to_write);

    if (to_write > 0) {
        BYTE *dst_bytes = nullptr;
        if (SUCCEEDED(ctx->render->GetBuffer(UINT32(to_write), &dst_bytes)) && dst_bytes) {
            auto *dst = reinterpret_cast<float *>(dst_bytes);
            const uint32_t ch = ctx->channels;
            for (int i = 0; i < to_write; ++i) {
                const float v = float(src[i]) * (1.0f / 32768.0f);
                for (uint32_t c = 0; c < ch; ++c) {
                    dst[size_t(i) * ch + c] = v;
                }
            }
            ctx->render->ReleaseBuffer(UINT32(to_write), 0);
        } else {
            to_write = 0;
        }
    }

    const UINT32 total_buffered = padding + UINT32(to_write);
    if (!ctx->started && total_buffered >= (std::min)(ctx->period_frames, 480u)) {
        if (SUCCEEDED(ctx->client->Start())) {
            ctx->started = true;
        }
    }
    if (out_buffered_frames) *out_buffered_frames = int(total_buffered);
    return to_write;
}

extern "C" float fd_win_mic_speaker_peak(void *raw_ctx) {
    auto *ctx = static_cast<WinMicRenderContext *>(raw_ctx);
    if (!ctx || !ctx->speaker_meter) return 0.0f;
    float peak = 0.0f;
    if (SUCCEEDED(ctx->speaker_meter->GetPeakValue(&peak)) && std::isfinite(peak)) {
        return (std::clamp)(peak, 0.0f, 1.0f);
    }
    return 0.0f;
}

extern "C" void fd_win_mic_render_close(void *raw_ctx) {
    auto *ctx = static_cast<WinMicRenderContext *>(raw_ctx);
    if (!ctx) return;
    if (ctx->client && ctx->started) {
        ctx->client->Stop();
    }
    ctx->speaker_meter.Reset();
    ctx->render.Reset();
    ctx->client.Reset();
    if (ctx->mmcss) {
        AvRevertMmThreadCharacteristics(ctx->mmcss);
    }
    if (ctx->timer_1ms) {
        timeEndPeriod(1);
    }
    if (SUCCEEDED(ctx->com_hr)) {
        CoUninitialize();
    }
    delete ctx;
}

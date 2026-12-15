#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <codecapi.h>
#include <d3d10_1.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>
#include <wrl/client.h>
#include <wrl/implements.h>

#include <array>
#include <charconv>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string_view>
#include <vector>

using Microsoft::WRL::ComPtr;
using Clock = std::chrono::steady_clock;

constexpr UINT32 width = 1280;
constexpr UINT32 height = 720;
constexpr UINT32 fps = 60;
constexpr UINT32 bitrate = 8'000'000;
constexpr DWORD frame_bytes = width * height * 3 / 2;
constexpr size_t pattern_count = 8;
constexpr DWORD event_timeout_ms = 5'000;

struct Error {
    const char* operation;
    HRESULT result;
};

static void check(HRESULT hr, const char* operation) {
    if (FAILED(hr)) throw Error{operation, hr};
}

static void print_error(const Error& error) {
    std::fprintf(stderr, "%s failed (HRESULT 0x%08lx)\n", error.operation,
                 static_cast<unsigned long>(error.result));
}

struct Settings {
    std::string_view codec = "both";
    unsigned frames = 120;
    unsigned runs = 3;
    unsigned adapter = UINT_MAX;
};

static bool parse_options(int argc, char** argv, Settings& settings) {
    if (argc % 2 == 0) return false;
    for (int i = 1; i < argc; i += 2) {
        const std::string_view option = argv[i];
        const std::string_view value = argv[i + 1];
        if (option == "--codec") {
            if (value != "h264" && value != "hevc" && value != "both") return false;
            settings.codec = value;
            continue;
        }

        unsigned number = 0;
        const auto parsed = std::from_chars(value.data(), value.data() + value.size(), number);
        if (parsed.ec != std::errc{} || parsed.ptr != value.data() + value.size()) return false;
        if (option == "--frames" && number >= 1 && number <= 3600) {
            settings.frames = number;
        } else if (option == "--runs" && number >= 1 && number <= 20) {
            settings.runs = number;
        } else if (option == "--adapter" && number < UINT_MAX) {
            settings.adapter = number;
        } else {
            return false;
        }
    }
    return true;
}

struct Adapter {
    ComPtr<IDXGIAdapter1> dxgi;
    DXGI_ADAPTER_DESC1 desc = {};
};

static Adapter select_adapter(unsigned requested) {
    ComPtr<IDXGIFactory1> factory;
    check(CreateDXGIFactory1(IID_PPV_ARGS(&factory)), "CreateDXGIFactory1");
    Adapter selected;
    for (UINT i = 0;; ++i) {
        Adapter candidate;
        HRESULT hr = factory->EnumAdapters1(i, &candidate.dxgi);
        if (hr == DXGI_ERROR_NOT_FOUND) break;
        check(hr, "EnumAdapters1");
        check(candidate.dxgi->GetDesc1(&candidate.desc), "GetDesc1");
        const auto& desc = candidate.desc;
        const bool software = (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0;
        std::printf("adapter=%u name=\"%ls\" vendor=%04x device=%04x luid=%08lx:%08lx software=%d\n",
                    i, desc.Description, desc.VendorId, desc.DeviceId,
                    static_cast<unsigned long>(desc.AdapterLuid.HighPart), desc.AdapterLuid.LowPart,
                    software);
        if (software) continue;
        if (requested == i || (requested == UINT_MAX &&
            (!selected.dxgi || (desc.VendorId == 0x8086 && selected.desc.VendorId != 0x8086)))) {
            selected = candidate;
        }
    }
    if (!selected.dxgi) throw Error{"select hardware DXGI adapter", DXGI_ERROR_NOT_FOUND};
    return selected;
}

struct Pattern {
    std::vector<BYTE> nv12;
    ComPtr<ID3D11Texture2D> surface;
};

static std::array<Pattern, pattern_count> make_patterns() {
    std::array<Pattern, pattern_count> patterns;
    for (UINT32 index = 0; index < pattern_count; ++index) {
        auto& bytes = patterns[index].nv12;
        bytes.resize(frame_bytes);
        for (UINT32 y = 0; y < height; ++y) {
            for (UINT32 x = 0; x < width; ++x) {
                bytes[y * width + x] = static_cast<BYTE>(16 + (x + y + index * 11) % 220);
            }
        }
        for (UINT32 y = 0; y < height / 2; ++y) {
            for (UINT32 x = 0; x < width; x += 2) {
                const size_t offset = (height + y) * width + x;
                bytes[offset] = static_cast<BYTE>(48 + (x / 2 + index * 13) % 160);
                bytes[offset + 1] = static_cast<BYTE>(48 + (y + index * 7) % 160);
            }
        }
    }
    return patterns;
}

static ComPtr<IMFDXGIDeviceManager> prepare_gpu(const Adapter& adapter,
                                              std::array<Pattern, pattern_count>& patterns) {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    check(D3D11CreateDevice(adapter.dxgi.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr,
                            D3D11_CREATE_DEVICE_VIDEO_SUPPORT, nullptr, 0, D3D11_SDK_VERSION,
                            &device, nullptr, &context), "D3D11CreateDevice(video)");
    ComPtr<ID3D10Multithread> multithread;
    check(context.As(&multithread), "ID3D10Multithread");
    multithread->SetMultithreadProtected(TRUE);

    UINT reset_token = 0;
    ComPtr<IMFDXGIDeviceManager> manager;
    check(MFCreateDXGIDeviceManager(&reset_token, &manager), "MFCreateDXGIDeviceManager");
    check(manager->ResetDevice(device.Get(), reset_token), "IMFDXGIDeviceManager::ResetDevice");

    D3D11_TEXTURE2D_DESC desc = {};
    desc.Width = width;
    desc.Height = height;
    desc.MipLevels = 1;
    desc.ArraySize = 1;
    desc.Format = DXGI_FORMAT_NV12;
    desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_DEFAULT;
    desc.BindFlags = D3D11_BIND_VIDEO_ENCODER;
    for (auto& pattern : patterns) {
        const D3D11_SUBRESOURCE_DATA data = {pattern.nv12.data(), width, frame_bytes};
        check(device->CreateTexture2D(&desc, &data, &pattern.surface), "CreateTexture2D(NV12)");
    }
    return manager;
}

static ComPtr<IMFActivate> find_encoder(const LUID& luid, const GUID& subtype) {
    ComPtr<IMFAttributes> filter;
    check(MFCreateAttributes(&filter, 1), "MFCreateAttributes(adapter filter)");
    check(filter->SetBlob(MFT_ENUM_ADAPTER_LUID, reinterpret_cast<const UINT8*>(&luid), sizeof(luid)),
          "SetBlob(MFT_ENUM_ADAPTER_LUID)");
    const MFT_REGISTER_TYPE_INFO output = {MFMediaType_Video, subtype};
    IMFActivate** activations = nullptr;
    UINT32 count = 0;
    check(MFTEnum2(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                   nullptr, &output, filter.Get(), &activations, &count), "MFTEnum2(hardware LUID)");
    ComPtr<IMFActivate> chosen;
    for (UINT32 i = 0; i < count; ++i) {
        WCHAR name[256] = {};
        activations[i]->GetString(MFT_FRIENDLY_NAME_Attribute, name, ARRAYSIZE(name), nullptr);
        std::printf("mft_candidate=%u name=\"%ls\" selected=%d\n", i, name, i == 0);
        if (i == 0) chosen = activations[i];
        activations[i]->Release();
    }
    CoTaskMemFree(activations);
    if (!chosen) throw Error{"find encoder on selected adapter LUID", MF_E_TOPO_CODEC_NOT_FOUND};
    return chosen;
}

static ComPtr<IMFMediaType> video_type(const GUID& subtype) {
    ComPtr<IMFMediaType> type;
    check(MFCreateMediaType(&type), "MFCreateMediaType");
    check(type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video), "SetGUID(MF_MT_MAJOR_TYPE)");
    check(type->SetGUID(MF_MT_SUBTYPE, subtype), "SetGUID(MF_MT_SUBTYPE)");
    check(type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive), "Set interlace mode");
    check(MFSetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, width, height), "Set frame size");
    check(MFSetAttributeRatio(type.Get(), MF_MT_FRAME_RATE, fps, 1), "Set frame rate");
    check(MFSetAttributeRatio(type.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1), "Set pixel aspect ratio");
    return type;
}

class EventWaiter final : public Microsoft::WRL::RuntimeClass<
    Microsoft::WRL::RuntimeClassFlags<Microsoft::WRL::ClassicCom>, IMFAsyncCallback> {
public:
    EventWaiter() : signal_(CreateEventW(nullptr, FALSE, FALSE, nullptr)) {}
    ~EventWaiter() override { if (signal_) CloseHandle(signal_); }

    STDMETHODIMP GetParameters(DWORD*, DWORD*) override { return E_NOTIMPL; }

    STDMETHODIMP Invoke(IMFAsyncResult* result) override {
        {
            std::lock_guard lock(result_mutex_);
            result_ = result;
        }
        return SetEvent(signal_) ? S_OK : HRESULT_FROM_WIN32(GetLastError());
    }

    ComPtr<IMFMediaEvent> next(IMFMediaEventGenerator* generator) {
        if (!signal_) throw Error{"CreateEventW", E_FAIL};
        check(generator->BeginGetEvent(this, nullptr), "BeginGetEvent");
        DWORD wait = WaitForSingleObject(signal_, event_timeout_ms);
        if (wait == WAIT_FAILED) throw Error{"WaitForSingleObject", HRESULT_FROM_WIN32(GetLastError())};
        if (wait != WAIT_OBJECT_0) throw Error{"wait for asynchronous MFT event", HRESULT_FROM_WIN32(WAIT_TIMEOUT)};

        ComPtr<IMFAsyncResult> result;
        {
            std::lock_guard lock(result_mutex_);
            result.Swap(result_);
        }
        ComPtr<IMFMediaEvent> event;
        check(generator->EndGetEvent(result.Get(), &event), "EndGetEvent");
        HRESULT status = S_OK;
        check(event->GetStatus(&status), "IMFMediaEvent::GetStatus");
        check(status, "asynchronous MFT event status");
        return event;
    }

private:
    const HANDLE signal_;
    std::mutex result_mutex_;
    ComPtr<IMFAsyncResult> result_;
};

static ComPtr<IMFSample> input_sample(const Pattern& pattern, unsigned index, bool gpu) {
    ComPtr<IMFMediaBuffer> buffer;
    if (gpu) {
        check(MFCreateDXGISurfaceBuffer(__uuidof(ID3D11Texture2D), pattern.surface.Get(), 0, FALSE, &buffer),
              "MFCreateDXGISurfaceBuffer(NV12)");
    } else {
        check(MFCreateMemoryBuffer(frame_bytes, &buffer), "MFCreateMemoryBuffer(input)");
        BYTE* data = nullptr;
        check(buffer->Lock(&data, nullptr, nullptr), "Lock CPU input buffer");
        std::memcpy(data, pattern.nv12.data(), frame_bytes);
        check(buffer->Unlock(), "Unlock CPU input buffer");
    }
    check(buffer->SetCurrentLength(frame_bytes), "Set input buffer length");
    ComPtr<IMFSample> sample;
    check(MFCreateSample(&sample), "MFCreateSample(input)");
    check(sample->AddBuffer(buffer.Get()), "Add input buffer");
    constexpr LONGLONG ticks_per_second = 10'000'000;
    const LONGLONG time = index * ticks_per_second / fps;
    check(sample->SetSampleTime(time), "Set input sample time");
    check(sample->SetSampleDuration((index + 1) * ticks_per_second / fps - time), "Set input sample duration");
    return sample;
}

struct Stats {
    unsigned received = 0;
    unsigned outputs = 0;
    unsigned clean_points = 0;
    unsigned stream_changes = 0;
    unsigned long long bytes = 0;
    double first_ms = 0;
};

static double elapsed_ms(Clock::time_point start) {
    return std::chrono::duration<double, std::milli>(Clock::now() - start).count();
}

static unsigned long long process_ticks() {
    FILETIME created, exited, kernel, user;
    if (!GetProcessTimes(GetCurrentProcess(), &created, &exited, &kernel, &user)) {
        throw Error{"GetProcessTimes", HRESULT_FROM_WIN32(GetLastError())};
    }
    const auto ticks = [](FILETIME time) {
        return (static_cast<unsigned long long>(time.dwHighDateTime) << 32) | time.dwLowDateTime;
    };
    return ticks(kernel) + ticks(user);
}

static void pull_output(IMFTransform* encoder, DWORD stream, const GUID& subtype, Stats& stats,
                        Clock::time_point start) {
    MFT_OUTPUT_STREAM_INFO info = {};
    check(encoder->GetOutputStreamInfo(stream, &info), "GetOutputStreamInfo");
    MFT_OUTPUT_DATA_BUFFER output = {};
    output.dwStreamID = stream;
    ComPtr<IMFSample> supplied;
    if (!(info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES))) {
        check(MFCreateSample(&supplied), "MFCreateSample(output)");
        ComPtr<IMFMediaBuffer> buffer;
        check(MFCreateAlignedMemoryBuffer(info.cbSize, info.cbAlignment ? info.cbAlignment - 1 : 0,
                                         &buffer), "MFCreateAlignedMemoryBuffer(output)");
        check(supplied->AddBuffer(buffer.Get()), "Add output buffer");
        output.pSample = supplied.Get();
    }
    DWORD status = 0;
    const HRESULT hr = encoder->ProcessOutput(0, 1, &output, &status);
    ComPtr<IMFCollection> events;
    events.Attach(output.pEvents);
    ComPtr<IMFSample> sample;
    if (output.pSample != supplied.Get()) sample.Attach(output.pSample);
    else sample = supplied;
    if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
        if (status & MFT_PROCESS_OUTPUT_STATUS_NEW_STREAMS) {
            throw Error{"MFT added unsupported output streams", hr};
        }
        ComPtr<IMFMediaType> updated;
        check(encoder->GetOutputAvailableType(stream, 0, &updated), "Get updated output type");
        GUID updated_subtype;
        check(updated->GetGUID(MF_MT_SUBTYPE, &updated_subtype), "Get updated output subtype");
        if (updated_subtype != subtype) throw Error{"MFT changed codec subtype", MF_E_INVALIDMEDIATYPE};
        check(encoder->SetOutputType(stream, updated.Get(), 0), "Set updated output type");
        ++stats.stream_changes;
        return;
    }
    check(hr, "ProcessOutput");
    if (!sample) throw Error{"ProcessOutput returned no sample", E_UNEXPECTED};
    DWORD size = 0;
    check(sample->GetTotalLength(&size), "Get encoded sample length");
    if (size == 0) throw Error{"ProcessOutput returned an empty sample", E_UNEXPECTED};
    if (stats.outputs++ == 0) stats.first_ms = elapsed_ms(start);
    stats.bytes += size;
    stats.clean_points += MFGetAttributeUINT32(sample.Get(), MFSampleExtension_CleanPoint, FALSE) != 0;
}

struct Encoder {
    explicit Encoder(IMFActivate* activation) : activation(activation) {}
    ~Encoder() {
        const bool activated = transform != nullptr;
        events.Reset();
        transform.Reset();
        if (activated && activation) activation->ShutdownObject();
    }

    IMFActivate* activation;
    ComPtr<IMFTransform> transform;
    ComPtr<IMFMediaEventGenerator> events;
    DWORD input_stream = 0;
    DWORD output_stream = 0;

    void configure(const GUID& subtype, IMFDXGIDeviceManager* manager) {
        check(activation->ActivateObject(IID_PPV_ARGS(&transform)), "ActivateObject(hardware encoder)");
        ComPtr<IMFAttributes> attributes;
        check(transform->GetAttributes(&attributes), "Get MFT attributes");
        if (!MFGetAttributeUINT32(attributes.Get(), MF_TRANSFORM_ASYNC, FALSE)) {
            throw Error{"expected an asynchronous hardware MFT", E_NOINTERFACE};
        }
        check(attributes->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE), "Unlock asynchronous MFT");
        const HRESULT latency = attributes->SetUINT32(MF_LOW_LATENCY, TRUE);
        if (FAILED(latency)) print_error({"Set MF_LOW_LATENCY (optional)", latency});
        if (manager) {
            if (!MFGetAttributeUINT32(attributes.Get(), MF_SA_D3D11_AWARE, FALSE)) {
                throw Error{"MFT did not advertise MF_SA_D3D11_AWARE", E_NOINTERFACE};
            }
            check(transform->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, reinterpret_cast<ULONG_PTR>(manager)),
                  "ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER)");
        }

        DWORD inputs = 0;
        DWORD outputs = 0;
        check(transform->GetStreamCount(&inputs, &outputs), "GetStreamCount");
        if (inputs != 1 || outputs != 1) throw Error{"expected one MFT input and output", E_UNEXPECTED};
        HRESULT hr = transform->GetStreamIDs(1, &input_stream, 1, &output_stream);
        if (hr != E_NOTIMPL) check(hr, "GetStreamIDs");
        auto output = video_type(subtype);
        check(output->SetUINT32(MF_MT_AVG_BITRATE, bitrate), "Set output bitrate");
        if (subtype == MFVideoFormat_H264) {
            check(output->SetUINT32(MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High), "Set H.264 profile");
        }
        check(transform->SetOutputType(output_stream, output.Get(), 0), "SetOutputType");
        auto input = video_type(MFVideoFormat_NV12);
        check(input->SetUINT32(MF_MT_DEFAULT_STRIDE, width), "Set NV12 stride");
        check(transform->SetInputType(input_stream, input.Get(), 0), "SetInputType(NV12)");
        check(transform.As(&events), "IMFMediaEventGenerator");
    }
};

static void encode_frames(Encoder& encoder, const GUID& subtype,
                          const std::array<Pattern, pattern_count>& patterns,
                          unsigned count, bool gpu, Stats& stats, Clock::time_point start) {
    auto waiter = Microsoft::WRL::Make<EventWaiter>();
    if (!waiter) throw Error{"allocate MFT event callback", E_OUTOFMEMORY};
    auto* mft = encoder.transform.Get();
    check(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0), "Begin streaming");
    check(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0), "Start of stream");

    for (;;) {
        auto event = waiter->next(encoder.events.Get());
        MediaEventType type = MEUnknown;
        check(event->GetType(&type), "IMFMediaEvent::GetType");
        if (type == METransformNeedInput && stats.received < count) {
            auto sample = input_sample(patterns[stats.received % pattern_count], stats.received, gpu);
            check(mft->ProcessInput(encoder.input_stream, sample.Get(), 0), "ProcessInput");
            if (++stats.received == count) {
                check(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, encoder.input_stream), "End of stream");
                check(mft->ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0), "Drain MFT");
            }
        } else if (type == METransformHaveOutput) {
            pull_output(mft, encoder.output_stream, subtype, stats, start);
        } else if (type == METransformDrainComplete) {
            break;
        } else if (type == MEError) {
            throw Error{"MFT emitted MEError", E_FAIL};
        }
    }
    check(mft->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0), "End streaming");
    if (stats.received != count || stats.outputs != count) {
        throw Error{"drained MFT input/output frame counts differ from requested count", E_UNEXPECTED};
    }
}

static bool run_once(IMFActivate* activation, const GUID& subtype, IMFDXGIDeviceManager* manager,
                     const std::array<Pattern, pattern_count>& patterns, unsigned count, unsigned run) {
    const char* mode = manager ? "gpu_surface" : "cpu_buffer";
    const char* codec = subtype == MFVideoFormat_H264 ? "h264" : "hevc";
    std::printf("starting codec=%s mode=%s run=%u\n", codec, mode, run);
    std::fflush(stdout);
    Encoder encoder(activation);
    Stats stats;
    bool success = false;
    double wall_ms = 0;
    double cpu_ms = 0;
    try {
        encoder.configure(subtype, manager);
        const auto cpu_start = process_ticks();
        const auto start = Clock::now();
        try {
            encode_frames(encoder, subtype, patterns, count, manager != nullptr, stats, start);
            success = true;
        } catch (const Error& error) {
            print_error(error);
        }
        wall_ms = elapsed_ms(start);
        cpu_ms = static_cast<double>(process_ticks() - cpu_start) / 10'000;
    } catch (const Error& error) {
        print_error(error);
        success = false;
    }
    std::printf("codec=%s mode=%s run=%u status=%s requested=%u in=%u out=%u bytes=%llu clean=%u stream_changes=%u "
                "wall_ms=%.2f first_ms=%.2f cpu_ms=%.2f cpu_pct=%.2f outputs_per_sec=%.2f\n",
                codec, mode, run, success ? "ok" : "failed", count, stats.received, stats.outputs,
                stats.bytes, stats.clean_points, stats.stream_changes, wall_ms, stats.first_ms, cpu_ms,
                wall_ms > 0 ? cpu_ms * 100 / wall_ms : 0,
                wall_ms > 0 ? stats.outputs * 1000 / wall_ms : 0);
    return success;
}

static bool run_probe(const Settings& settings) {
    const auto adapter = select_adapter(settings.adapter);
    auto patterns = make_patterns();
    ComPtr<IMFDXGIDeviceManager> manager;
    try {
        manager = prepare_gpu(adapter, patterns);
    } catch (const Error& error) {
        print_error(error);
    }
    std::printf("selected=\"%ls\" luid=%08lx:%08lx size=%ux%u fps=%u bitrate=%u runs=%u\n",
                adapter.desc.Description, static_cast<unsigned long>(adapter.desc.AdapterLuid.HighPart),
                adapter.desc.AdapterLuid.LowPart, width, height, fps, bitrate, settings.runs);
    bool success = manager != nullptr;
    for (const GUID& subtype : {MFVideoFormat_H264, MFVideoFormat_HEVC}) {
        const char* codec = subtype == MFVideoFormat_H264 ? "h264" : "hevc";
        if (settings.codec != "both" && settings.codec != codec) continue;
        std::printf("enumerating codec=%s\n", codec);
        try {
            const auto activation = find_encoder(adapter.desc.AdapterLuid, subtype);
            for (unsigned run = 1; run <= settings.runs; ++run) {
                // Alternate mode order to reduce bias from hardware warmup and system load.
                for (bool gpu : {run % 2 == 0, run % 2 != 0}) {
                    if (gpu && !manager) {
                        std::printf("codec=%s mode=gpu_surface run=%u status=unavailable\n", codec, run);
                        continue;
                    }
                    success = run_once(activation.Get(), subtype, gpu ? manager.Get() : nullptr,
                                       patterns, settings.frames, run) && success;
                }
            }
        } catch (const Error& error) {
            std::fprintf(stderr, "codec=%s ", codec);
            print_error(error);
            success = false;
        }
    }
    return success;
}

int main(int argc, char** argv) {
    Settings settings;
    if (argc == 2 && std::string_view(argv[1]) == "--help") {
        std::puts("Usage: probe [--codec h264|hevc|both] [--frames 1..3600] [--runs 1..20] [--adapter IDXGI index]");
        return 0;
    }
    if (!parse_options(argc, argv, settings)) {
        std::fputs("Invalid options. See --help.\n", stderr);
        return 2;
    }
    HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(hr)) {
        print_error({"CoInitializeEx", hr});
        return 1;
    }
    bool success = false;
    hr = MFStartup(MF_VERSION);
    if (SUCCEEDED(hr)) {
        try {
            success = run_probe(settings);
        } catch (const Error& error) {
            print_error(error);
        }
        MFShutdown();
    } else {
        print_error({"MFStartup", hr});
    }
    CoUninitialize();
    return success ? 0 : 1;
}

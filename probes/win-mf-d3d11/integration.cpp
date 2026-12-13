// Exercise the production converter and encoder without initializing desktop duplication.
#include "../../crates/host-win/csrc/win_capture_encode.cpp"

using Microsoft::WRL::ComPtr;

static bool expect(bool condition, const char *message) {
    if (!condition) fprintf(stderr, "FAIL: %s\n", message);
    return condition;
}

static ComPtr<IDXGIAdapter1> intel_adapter() {
    ComPtr<IDXGIFactory1> factory;
    if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&factory)))) return nullptr;
    for (UINT i = 0;; ++i) {
        ComPtr<IDXGIAdapter1> adapter;
        if (FAILED(factory->EnumAdapters1(i, &adapter))) return nullptr;
        DXGI_ADAPTER_DESC1 info = {};
        if (SUCCEEDED(adapter->GetDesc1(&info)) && info.VendorId == 0x8086 &&
            !(info.Flags & DXGI_ADAPTER_FLAG_SOFTWARE)) return adapter;
    }
}

static bool verify_codec(ID3D11Device *device, ID3D11DeviceContext *context, bool hevc) {
    constexpr int width = 640;
    constexpr int height = 360;
    constexpr int frame_count = 48;
    constexpr int keyframe_at = 16;
    constexpr int bitrate_at = 28;
    constexpr int new_bitrate = 3000;
    constexpr int64_t duration = 10000000 / 60;
    MfEncoder encoder;
    encoder.width = width;
    encoder.height = height;
    encoder.bitrate_kbps = 5000;
    if (!expect(encoder.try_init_for_capture(hevc, device, context) && encoder.uses_d3d11(),
                "initialize opted-in same-adapter Intel MFT")) return false;

    D3D11_TEXTURE2D_DESC desc = {};
    desc.Width = width;
    desc.Height = height;
    desc.ArraySize = 1;
    desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_DEFAULT;
    ComPtr<ID3D11Texture2D> bgra;
    if (!expect(SUCCEEDED(device->CreateTexture2D(&desc, nullptr, &bgra)), "create synthetic BGRA texture")) {
        return false;
    }
    GpuNv12Converter convert;
    std::vector<uint32_t> pixels(width * height);
    std::vector<uint8_t> encoded;
    int prepared = -1;
    int requested_keyframe_out = -1;
    int64_t last_input = -1;
    int64_t last_output = -1;
    bool requested_bitrate = false;
    int64_t result_bytes = 0;
    const uint64_t timeout_us = now_us() + 5000000;
    while ((encoder.mf_input_seq < frame_count || encoder.surface_output_pending()) && now_us() < timeout_us) {
        const int input = static_cast<int>(encoder.mf_input_seq);
        if (input < frame_count && prepared != input) {
            for (int y = 0; y < height; ++y) {
                for (int x = 0; x < width; ++x) {
                    const uint32_t b = (x * 3 + input * 11) & 255;
                    const uint32_t g = (y * 7 + input * 19) & 255;
                    const uint32_t r = (x + y + input * 23) & 255;
                    pixels[y * width + x] = 0xff000000 | (r << 16) | (g << 8) | b;
                }
            }
            context->UpdateSubresource(bgra.Get(), 0, nullptr, pixels.data(), width * sizeof(uint32_t), 0);
            if (!expect(convert.convert_to_surface(device, context, bgra.Get(), width, height, width, height),
                        "convert BGRA to GPU NV12")) return false;
            prepared = input;
        }
        if (input >= bitrate_at && !requested_bitrate) {
            if (!expect(encoder.reconfigure_bitrate(new_bitrate), "change live bitrate")) return false;
            requested_bitrate = true;
        }
        bool keyframe = false;
        encoded.clear();
        const auto result = encoder.encode_surface(input < frame_count ? convert.nv12_gpu : nullptr, context,
            input * duration, duration, input == 0 || input == keyframe_at, encoded, keyframe);
        if (FAILED(result.status)) {
            fprintf(stderr, "FAIL: pump D3D11 MFT (0x%08lx), accepted=%lld outputs=%lld\n",
                    static_cast<unsigned long>(result.status), encoder.mf_input_seq, encoder.mf_output_seq);
            return false;
        }
        if (result.output) {
            int output = static_cast<int>(encoder.mf_output_seq - 1);
            result_bytes += encoded.size();
            if (output >= keyframe_at && output < bitrate_at && detect_annexb_idr(encoded.data(), encoded.size(), hevc)) {
                requested_keyframe_out = output;
            }
        }
        if (last_input == encoder.mf_input_seq && last_output == encoder.mf_output_seq) Sleep(1);
        last_input = encoder.mf_input_seq;
        last_output = encoder.mf_output_seq;
    }
    const char *codec = hevc ? "HEVC" : "H.264";
    printf("%s D3D11 input=%lld output=%lld bytes=%lld forced_keyframe=%d active_kbps=%d\n", codec,
           encoder.mf_input_seq, encoder.mf_output_seq, result_bytes, requested_keyframe_out, encoder.bitrate_kbps);
    if (!expect(encoder.mf_input_seq == frame_count && encoder.mf_output_seq == frame_count && result_bytes > 0,
                "receive every synthetic frame") ||
        !expect(requested_keyframe_out >= 0, "forced random-access NAL after initial frame") ||
        !expect(requested_bitrate && encoder.bitrate_kbps == new_bitrate, "bitrate switch persisted")) return false;

    // Supply an obviously invalid surface to exercise the production failure path without device reset or display changes.
    HRESULT invalid_status = S_OK;
    const uint64_t invalid_deadline = now_us() + 1000000;
    while (SUCCEEDED(invalid_status) && now_us() < invalid_deadline) {
        bool keyframe = false;
        invalid_status = encoder.encode_surface(bgra.Get(), context, frame_count * duration, duration,
                                                false, encoded, keyframe).status;
        if (SUCCEEDED(invalid_status)) Sleep(1);
    }
    if (!expect(invalid_status == E_INVALIDARG, "reject non-NV12 surface") ||
        !expect(encoder.fallback_to_memory(new_bitrate), "initialize same-codec CPU samples") ||
        !expect(!encoder.uses_d3d11() && encoder.is_hevc == hevc, "preserve codec on CPU fallback")) return false;

    std::vector<uint8_t> nv12(width * height * 3 / 2);
    if (!expect(convert.copy_to_memory(device, context, nv12.data()), "read back last NV12 frame for fallback")) return false;
    for (int i = 0; i < 10; ++i) {
        bool keyframe = false;
        if (encoder.encode_nv12(nv12.data(), nv12.size(), (frame_count + i) * duration, duration,
                               i == 0, encoded, keyframe)) {
            printf("%s CPU fallback bytes=%zu keyframe=%d\n", codec, encoded.size(), keyframe);
            return expect(keyframe && detect_annexb_idr(encoded.data(), encoded.size(), hevc),
                          "first CPU fallback packet is random access in negotiated codec");
        }
    }
    return expect(false, "receive output from CPU fallback");
}

static bool verify_selection(ID3D11Device *device, ID3D11DeviceContext *context) {
    MfEncoder encoder;
    encoder.width = 640;
    encoder.height = 360;
    encoder.bitrate_kbps = 5000;
    SetEnvironmentVariableA("FASTDESK_MF_ENCODER_VENDOR", "intel");
    SetEnvironmentVariableA("FASTDESK_MF_D3D11_INPUT", nullptr);
    if (!expect(encoder.try_init_for_capture(false, device, context) && !encoder.uses_d3d11(),
                "use CPU buffer by default on Intel")) return false;
    SetEnvironmentVariableA("FASTDESK_MF_D3D11_INPUT", "1");
    return expect(encoder.try_init_for_capture(false, nullptr, nullptr) && !encoder.uses_d3d11(),
                  "use CPU buffer when capture D3D11 device is absent");
}

int main() {
    if (FAILED(CoInitializeEx(nullptr, COINIT_MULTITHREADED))) return 1;
    if (FAILED(MFStartup(MF_VERSION))) {
        CoUninitialize();
        return 1;
    }
    bool ok = false;
    {
        auto adapter = intel_adapter();
        ComPtr<ID3D11Device> device;
        ComPtr<ID3D11DeviceContext> context;
        if (expect(adapter != nullptr, "find physical Intel DXGI adapter") &&
            expect(SUCCEEDED(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                nullptr, 0, D3D11_SDK_VERSION, &device, nullptr, &context)), "create Intel D3D11 video device")) {
            const bool selection = verify_selection(device.Get(), context.Get());
            const bool h264 = selection && verify_codec(device.Get(), context.Get(), false);
            const bool hevc = selection && verify_codec(device.Get(), context.Get(), true);
            ok = selection && h264 && hevc;
        }
    }
    MFShutdown();
    CoUninitialize();
    return ok ? 0 : 1;
}

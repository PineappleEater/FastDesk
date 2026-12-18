use crate::state::compute_video_rect;
use windows::core::{s, Interface, GUID, HRESULT};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT};
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
    ID3D11PixelShader, ID3D11RenderTargetView, ID3D11Resource, ID3D11SamplerState,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader, ID3D11VideoContext,
    ID3D11VideoContext1, ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
    ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView, D3D11_BIND_CONSTANT_BUFFER,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC,
    D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_WRITE, D3D11_MAP_WRITE_DISCARD, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION,
    D3D11_TEX2D_VPIV, D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_DYNAMIC, D3D11_USAGE_STAGING, D3D11_VIDEO_COLOR, D3D11_VIDEO_COLOR_0,
    D3D11_VIDEO_COLOR_RGBA, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VIEWPORT,
    D3D11_VPIV_DIMENSION_TEXTURE2D, D3D11_VPOV_DIMENSION_TEXTURE2D,
};
#[cfg(test)]
use windows::Win32::Graphics::Direct3D11::{D3D11_CPU_ACCESS_READ, D3D11_MAP_READ};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709,
    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_FORMAT, DXGI_FORMAT_AYUV,
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_FORMAT_Y410,
    DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIFactory2,
    IDXGISwapChain1, IDXGISwapChain2, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::Threading::WaitForSingleObjectEx;
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFActivate, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFMediaBuffer, IMFSample,
    IMFTransform, MFCreateDXGIDeviceManager, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFMediaType_Video, MFNominalRange_0_255, MFNominalRange_16_235, MFShutdown,
    MFStartup, MFTEnumEx, MFVideoArea, MFVideoFormat_AYUV, MFVideoFormat_H264, MFVideoFormat_HEVC,
    MFVideoFormat_NV12, MFVideoFormat_P010, MFVideoFormat_Y410, MFT_CATEGORY_VIDEO_DECODER,
    MFT_ENUM_FLAG_LOCALMFT, MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT,
    MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER,
    MFT_REGISTER_TYPE_INFO, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_MT_VIDEO_NOMINAL_RANGE,
    MF_TRANSFORM_ASYNC, MF_VERSION,
};
#[cfg(test)]
use windows::Win32::Media::MediaFoundation::MFT_MESSAGE_COMMAND_DRAIN;
use windows::Win32::System::Com::{
    CoDecrementMTAUsage, CoIncrementMTAUsage, CoTaskMemFree, CO_MTA_USAGE_COOKIE,
};

const MF_LOW_LATENCY_GUID: GUID = GUID::from_u128(0x9c27891a_ed7a_40e1_88e8_b22727a024ee);
const HR_MF_E_TRANSFORM_STREAM_CHANGE: i32 = 0xC00D6D61u32 as i32;
const HR_MF_E_NOTACCEPTING: i32 = 0xC00D36B5u32 as i32;
const FLAG_MFT_PROVIDES_SAMPLES: u32 = 0x100 | 0x200;

/// DXVA2 / D3D11 HEVC Range Extensions 10-bit 4:4:4 (`Y410`) hardware decode profile GUID.
const DXVA_MODE_HEVC_VLD_MAIN444_10: GUID = GUID::from_values(
    0x0dabeffa,
    0x4458,
    0x4602,
    [0xbc, 0x03, 0x07, 0x95, 0x65, 0x9d, 0x61, 0x7c],
);
/// DXVA2 / D3D11 HEVC Range Extensions 8-bit 4:4:4 (`AYUV`) hardware decode profile GUID.
const DXVA_MODE_HEVC_VLD_MAIN444: GUID = GUID::from_values(
    0x4008018f,
    0xf537,
    0x4b36,
    [0x98, 0xcf, 0x61, 0xaf, 0x8a, 0x2c, 0x1a, 0x33],
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MftPixelFmt {
    Nv12,
    P010,
    Ayuv,
    Y410,
}

impl MftPixelFmt {
    fn dxgi_format(self) -> DXGI_FORMAT {
        match self {
            MftPixelFmt::Nv12 => DXGI_FORMAT_NV12,
            MftPixelFmt::P010 => DXGI_FORMAT_P010,
            MftPixelFmt::Ayuv => DXGI_FORMAT_AYUV,
            MftPixelFmt::Y410 => DXGI_FORMAT_Y410,
        }
    }

    fn row_bytes(self, width: u32) -> usize {
        let bpp = match self {
            MftPixelFmt::Nv12 => 1usize,
            MftPixelFmt::P010 => 2usize,
            MftPixelFmt::Ayuv | MftPixelFmt::Y410 => 4usize,
        };
        (width as usize) * bpp
    }

    /// Packed 4:4:4 formats (`Y410` & `AYUV`) occupy a single plane of `height` rows (4 bytes/pixel);
    /// semi-planar 4:2:0 formats (`NV12` & `P010`) occupy `height + height / 2` rows.
    fn plane_rows(self, height: u32) -> usize {
        let h = height as usize;
        match self {
            MftPixelFmt::Nv12 | MftPixelFmt::P010 => h + h / 2,
            MftPixelFmt::Ayuv | MftPixelFmt::Y410 => h,
        }
    }

    fn min_buffer_bytes(self, stride: usize, height: u32) -> u32 {
        (stride as u32).saturating_mul(self.plane_rows(height) as u32)
    }
}

struct MfSessionGuard {
    active: bool,
    mta_cookie: Option<CO_MTA_USAGE_COOKIE>,
}
impl MfSessionGuard {
    unsafe fn start() -> Self {
        let mta_cookie = CoIncrementMTAUsage().ok();
        let ok = MFStartup(MF_VERSION, 0).is_ok();
        Self { active: ok, mta_cookie }
    }
}
impl Drop for MfSessionGuard {
    fn drop(&mut self) {
        if self.active {
            unsafe {
                let _ = MFShutdown();
            }
        }
        if let Some(cookie) = self.mta_cookie.take() {
            unsafe {
                let _ = CoDecrementMTAUsage(cookie);
            }
        }
    }
}

struct MftActivateList {
    ptr: *mut Option<IMFActivate>,
    count: u32,
}
impl Drop for MftActivateList {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                let slice = std::slice::from_raw_parts_mut(self.ptr, self.count as usize);
                for slot in slice.iter_mut() {
                    let _ = slot.take();
                }
                CoTaskMemFree(Some(self.ptr as *const _));
            }
        }
    }
}

fn adapter_desc_name(desc: &DXGI_ADAPTER_DESC1) -> String {
    let end = desc
        .Description
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(desc.Description.len());
    String::from_utf16_lossy(&desc.Description[..end])
        .trim()
        .to_string()
}

unsafe fn device_supports_hevc_444(device: &ID3D11Device) -> (bool, bool) {
    let Ok(video_dev) = device.cast::<ID3D11VideoDevice>() else {
        return (false, false);
    };
    let count = video_dev.GetVideoDecoderProfileCount();
    let mut has_444_10 = false;
    let mut has_444_8 = false;
    for i in 0..count {
        if let Ok(guid) = video_dev.GetVideoDecoderProfile(i) {
            if guid == DXVA_MODE_HEVC_VLD_MAIN444_10 {
                has_444_10 = true;
            } else if guid == DXVA_MODE_HEVC_VLD_MAIN444 {
                has_444_8 = true;
            }
        }
    }
    if !has_444_10 && !has_444_8 {
        return (false, false);
    }

    let vp_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
        InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        InputFrameRate: DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        },
        InputWidth: 1920,
        InputHeight: 1080,
        OutputFrameRate: DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        },
        OutputWidth: 1920,
        OutputHeight: 1080,
        Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    };
    let vp_enum = video_dev.CreateVideoProcessorEnumerator(&vp_desc).ok();
    let input_bit = D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT.0 as u32;

    let y410_ok = has_444_10
        && video_dev
            .CheckVideoDecoderFormat(&DXVA_MODE_HEVC_VLD_MAIN444_10, DXGI_FORMAT_Y410)
            .map(|b| b.as_bool())
            .unwrap_or(false)
        && vp_enum
            .as_ref()
            .and_then(|e| e.CheckVideoProcessorFormat(DXGI_FORMAT_Y410).ok())
            .map(|flags| (flags & input_bit) != 0)
            .unwrap_or(false);

    let ayuv_ok = has_444_8
        && video_dev
            .CheckVideoDecoderFormat(&DXVA_MODE_HEVC_VLD_MAIN444, DXGI_FORMAT_AYUV)
            .map(|b| b.as_bool())
            .unwrap_or(false)
        && vp_enum
            .as_ref()
            .and_then(|e| e.CheckVideoProcessorFormat(DXGI_FORMAT_AYUV).ok())
            .map(|flags| (flags & input_bit) != 0)
            .unwrap_or(false);

    (y410_ok, ayuv_ok)
}

unsafe fn adapter_supports_hevc_444(adapter: &IDXGIAdapter1) -> (bool, bool) {
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let mut dev = None;
    let base: &IDXGIAdapter = adapter;
    if D3D11CreateDevice(
        Some(base),
        D3D_DRIVER_TYPE_UNKNOWN,
        Default::default(),
        D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        Some(&levels),
        D3D11_SDK_VERSION,
        Some(&mut dev),
        None,
        None,
    )
    .is_err()
    {
        return (false, false);
    }
    let Some(device) = dev else {
        return (false, false);
    };
    device_supports_hevc_444(&device)
}

/// Select the best DXGI hardware adapter for MediaFoundation D3D11 decoding.
///
/// Honors `FASTDESK_WIN_DECODER_ADAPTER`:
/// - `""` / `"auto"`: highest-VRAM hardware adapter supporting `DXVA_ModeHEVC_VLD_Main444_10` + `Y410`
///   (so on Optimus laptops RTX 5090 beats Intel iGPU, while Intel-only laptops pick Intel iGPU),
///   falling back to `DXVA_ModeHEVC_VLD_Main444` + `AYUV`, then highest-VRAM hardware GPU.
/// - `"intel"` / `"nvidia"` / `"amd"`: pick highest-VRAM hardware adapter for that vendor.
/// - `"index:<N>"`: pick exact DXGI adapter index `N`.
unsafe fn select_dxgi_adapter(pref_override: Option<&str>) -> Option<(IDXGIAdapter1, String)> {
    let pref_owned = match pref_override {
        Some(s) => s.trim().to_ascii_lowercase(),
        None => std::env::var("FASTDESK_WIN_DECODER_ADAPTER")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase(),
    };
    let pref = pref_owned.as_str();

    let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
    let sw_flag = DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32;

    if let Some(idx_str) = pref.strip_prefix("index:") {
        if let Ok(n) = idx_str.trim().parse::<u32>() {
            if let Ok(ad) = factory.EnumAdapters1(n) {
                let name = ad
                    .GetDesc1()
                    .map(|d| adapter_desc_name(&d))
                    .unwrap_or_else(|_| format!("DXGI#{n}"));
                return Some((ad, name));
            }
        }
        return None;
    }

    let wanted_vendor: Option<u32> = match pref {
        "intel" => Some(0x8086),
        "nvidia" => Some(0x10DE),
        "amd" => Some(0x1002),
        _ => None,
    };

    let mut best: Option<(u8, usize, IDXGIAdapter1, String)> = None;
    for idx in 0..32u32 {
        let Ok(ad) = factory.EnumAdapters1(idx) else {
            break;
        };
        let Ok(desc) = ad.GetDesc1() else {
            continue;
        };
        if (desc.Flags & sw_flag) != 0 {
            continue;
        }
        if let Some(vid) = wanted_vendor {
            if desc.VendorId != vid {
                continue;
            }
            let vram = desc.DedicatedVideoMemory;
            let name = adapter_desc_name(&desc);
            if best.as_ref().map(|b| vram > b.1).unwrap_or(true) {
                best = Some((3, vram, ad, name));
            }
            continue;
        }

        let (sup_y410, sup_ayuv) = adapter_supports_hevc_444(&ad);
        let tier: u8 = if sup_y410 {
            3
        } else if sup_ayuv {
            2
        } else {
            1
        };
        let vram = desc.DedicatedVideoMemory;
        let name = adapter_desc_name(&desc);
        let better = match &best {
            None => true,
            Some((bt, bv, _, _)) => tier > *bt || (tier == *bt && vram > *bv),
        };
        if better {
            best = Some((tier, vram, ad, name));
        }
    }

    best.map(|(_, _, ad, name)| (ad, name))
}

/// Probe whether this Windows host has an installed MediaFoundation HEVC decoder
/// (e.g. Microsoft HEVC Video Extensions). If absent, clients negotiate H.264 cleanly.
pub fn probe_hevc_decoder_available() -> bool {
    unsafe {
        let _mf = MfSessionGuard::start();
        let in_info = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_HEVC,
        };
        let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        if MFTEnumEx(
            MFT_CATEGORY_VIDEO_DECODER,
            MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&in_info),
            None,
            &mut activates,
            &mut count,
        )
        .is_err()
        {
            return false;
        }
        let list = MftActivateList { ptr: activates, count };
        if list.count == 0 || list.ptr.is_null() {
            return false;
        }
        let slice = std::slice::from_raw_parts(list.ptr, list.count as usize);
        for cand in slice {
            let Some(act) = cand.as_ref() else { continue };
            let Ok(mft) = act.ActivateObject::<IMFTransform>() else {
                continue;
            };
            if let Ok(attrs) = mft.GetAttributes() {
                if attrs.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0 {
                    continue;
                }
            }
            return true;
        }
        false
    }
}

/// Probe whether this Windows host supports hardware HEVC 4:4:4 decoding (`Y410` 10-bit or
/// `AYUV` 8-bit) on the selected DXGI adapter, including D3D11 VideoProcessor input support.
pub fn probe_hevc_444_decoder_available() -> bool {
    if !probe_hevc_decoder_available() {
        return false;
    }
    unsafe {
        let _mf = MfSessionGuard::start();
        if let Some((adapter, _name)) = select_dxgi_adapter(None) {
            let (y410, ayuv) = adapter_supports_hevc_444(&adapter);
            return y410 || ayuv;
        }
        let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut dev = None;
        if D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            None,
        )
        .is_ok()
        {
            if let Some(device) = dev {
                let (y410, ayuv) = device_supports_hevc_444(&device);
                return y410 || ayuv;
            }
        }
        false
    }
}

#[cfg(test)]
pub(crate) fn probe_hevc_444_test_adapter(vendor: &str) -> bool {
    let Some((adapter, name)) = (unsafe { select_dxgi_adapter(Some(vendor)) }) else {
        println!("[WIN_444_ADAPTER] vendor={vendor} found=0 y410=0 ayuv=0");
        return false;
    };
    let (y410, ayuv) = unsafe { adapter_supports_hevc_444(&adapter) };
    println!(
        "[WIN_444_ADAPTER] vendor={vendor} found=1 y410={} ayuv={} name=\"{}\"",
        u8::from(y410),
        u8::from(ayuv),
        name.escape_default(),
    );
    y410
}

struct WaitableHandle(HANDLE);

impl Drop for WaitableHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

unsafe impl Send for WaitableHandle {}
unsafe impl Sync for WaitableHandle {}

#[repr(C)]
#[derive(Clone, Copy)]
struct FilterCbuf {
    filter_mode: i32,
    filter_strength: f32,
    texel_w: f32,
    texel_h: f32,
    clip_l: f32,
    clip_t: f32,
    clip_r: f32,
    clip_b: f32,
}

const DISPLAY_FILTER_HLSL: &str = r#"
cbuffer FilterParams : register(b0) {
    int   filterMode;
    float filterStrength;
    float texelW;
    float texelH;
    float clipL;
    float clipT;
    float clipR;
    float clipB;
};

Texture2D srcTex : register(t0);
SamplerState srcSamp : register(s0);

struct VSOut {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

VSOut vs_main(uint id : SV_VertexID) {
    VSOut o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.uv = uv;
    o.pos = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    return o;
}

float3 fd_rgb_to_hsl(float3 c) {
    float maxc = max(c.r, max(c.g, c.b));
    float minc = min(c.r, min(c.g, c.b));
    float l = 0.5 * (maxc + minc);
    float d = maxc - minc;
    if (d < 1e-5) return float3(0.0, 0.0, l);
    float s = l > 0.5 ? d / max(2.0 - maxc - minc, 1e-5)
                      : d / max(maxc + minc, 1e-5);
    float h;
    if (maxc == c.r)      h = (c.g - c.b) / d + (c.g < c.b ? 6.0 : 0.0);
    else if (maxc == c.g) h = (c.b - c.r) / d + 2.0;
    else                  h = (c.r - c.g) / d + 4.0;
    return float3(h / 6.0, s, l);
}

float fd_hue2rgb(float p, float q, float t) {
    if (t < 0.0) t += 1.0;
    if (t > 1.0) t -= 1.0;
    if (t < 1.0 / 6.0) return p + (q - p) * 6.0 * t;
    if (t < 0.5)       return q;
    if (t < 2.0 / 3.0) return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    return p;
}

float3 fd_hsl_to_rgb(float3 hsl) {
    if (hsl.y < 1e-5) return float3(hsl.z, hsl.z, hsl.z);
    float q = hsl.z < 0.5 ? hsl.z * (1.0 + hsl.y) : hsl.z + hsl.y - hsl.z * hsl.y;
    float p = 2.0 * hsl.z - q;
    return float3(
        fd_hue2rgb(p, q, hsl.x + 1.0 / 3.0),
        fd_hue2rgb(p, q, hsl.x),
        fd_hue2rgb(p, q, hsl.x - 1.0 / 3.0)
    );
}

float3 fd_apply_color_filter(float3 rgb, int mode, float strength) {
    float s = saturate(strength);
    if (mode == 2) {
        // Night Comfort: Planckian warm shift + gentle peak-white soft-knee glare relief
        float3 warmGain = lerp(float3(1.0, 1.0, 1.0), float3(1.0, 0.895, 0.72), s);
        rgb *= warmGain;
        float glare = lerp(1.0, 0.87, s);
        rgb = rgb * glare / (1.0 - (1.0 - glare) * 0.25 * (1.0 - rgb));
        return saturate(rgb);
    }
    if (mode == 3) {
        // Smart Dark: hue-preserving HSL luminance inversion for bright docs/PDF/MATLAB
        float3 hsl = fd_rgb_to_hsl(rgb);
        float invL = 1.0 - hsl.z;
        float blackFloor = lerp(0.145, 0.065, s);
        float whiteCeil  = lerp(0.86, 0.94, s);
        float mappedL = lerp(blackFloor, whiteCeil, pow(saturate(invL), lerp(1.06, 0.94, s)));
        float mappedS = hsl.y * lerp(0.96, 0.88, s);
        return saturate(fd_hsl_to_rgb(float3(hsl.x, mappedS, mappedL)));
    }
    if (mode == 4) {
        // Vivid & Shadow: Black Stabilizer shadow lift + smart vibrance
        float luma = dot(rgb, float3(0.2126, 0.7152, 0.0722));
        float inv = 1.0 - luma;
        float lift = inv * inv * (0.28 * s);
        rgb = saturate(rgb + lift * (0.35 + 0.65 * rgb));
        float mx = max(rgb.r, max(rgb.g, rgb.b));
        float mn = min(rgb.r, min(rgb.g, rgb.b));
        float sat = (mx > 1e-4) ? ((mx - mn) / mx) : 0.0;
        float vib = (1.0 - sat) * (0.42 * s);
        float l2 = dot(rgb, float3(0.2126, 0.7152, 0.0722));
        return saturate(lerp(float3(l2, l2, l2), rgb, 1.0 + vib));
    }
    if (mode == 5) {
        // E-Ink Paper: soothing warm monochrome + gentle text S-curve contrast
        float luma = dot(rgb, float3(0.2126, 0.7152, 0.0722));
        float contrastL = lerp(luma, smoothstep(0.03, 0.97, luma), 0.35 * s);
        float3 base = lerp(rgb, float3(contrastL, contrastL, contrastL), saturate(0.45 + 0.55 * s));
        float3 paper = lerp(float3(1.0, 1.0, 1.0), float3(0.96, 0.935, 0.885), s);
        return saturate(base * paper);
    }
    return saturate(rgb);
}

float4 ps_main(VSOut input) : SV_Target {
    float2 uv = input.uv;
    if (uv.x < clipL || uv.x > clipR || uv.y < clipT || uv.y > clipB) {
        return float4(0.043, 0.051, 0.067, 1.0);
    }
    float4 center = srcTex.Sample(srcSamp, uv);
    float3 rgb = center.rgb;
    if (filterMode == 1 && filterStrength > 0.01) {
        // 5-tap AMD FidelityFX CAS clamped inside active video rect
        float2 uvMin = float2(clipL + 0.5 * texelW, clipT + 0.5 * texelH);
        float2 uvMax = float2(clipR - 0.5 * texelW, clipB - 0.5 * texelH);
        float3 b = srcTex.Sample(srcSamp, clamp(uv + float2(0.0, -texelH), uvMin, uvMax)).rgb;
        float3 d = srcTex.Sample(srcSamp, clamp(uv + float2(-texelW, 0.0), uvMin, uvMax)).rgb;
        float3 f = srcTex.Sample(srcSamp, clamp(uv + float2(texelW, 0.0), uvMin, uvMax)).rgb;
        float3 h = srcTex.Sample(srcSamp, clamp(uv + float2(0.0, texelH), uvMin, uvMax)).rgb;
        float3 mn = min(rgb, min(min(b, h), min(d, f)));
        float3 mx = max(rgb, max(max(b, h), max(d, f)));
        float3 amp = sqrt(saturate(min(mn, 1.0 - mx) / max(mx, 1e-4)));
        float3 w = amp * lerp(-0.11, -0.20, saturate(filterStrength));
        rgb = saturate((rgb + (b + d + f + h) * w) / (1.0 + 4.0 * w));
    } else if (filterMode >= 2) {
        rgb = fd_apply_color_filter(rgb, filterMode, filterStrength);
    }
    return float4(rgb, 1.0);
}
"#;

struct WinFilterPipeline {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    cbuf: ID3D11Buffer,
}

impl WinFilterPipeline {
    unsafe fn new(device: &ID3D11Device) -> Result<Self, String> {
        type D3DCompileFn = unsafe extern "system" fn(
            *const std::ffi::c_void,
            usize,
            *const u8,
            *const std::ffi::c_void,
            *const std::ffi::c_void,
            *const u8,
            *const u8,
            u32,
            u32,
            *mut Option<ID3DBlob>,
            *mut Option<ID3DBlob>,
        ) -> HRESULT;

        let hmod = LoadLibraryA(s!("d3dcompiler_47.dll"))
            .map_err(|e| format!("LoadLibraryA(d3dcompiler_47.dll): {e}"))?;
        let proc = GetProcAddress(hmod, s!("D3DCompile"))
            .ok_or_else(|| "GetProcAddress(D3DCompile) failed".to_string())?;
        let compile: D3DCompileFn = std::mem::transmute(proc);

        let compile_stage = |entry: &[u8], target: &[u8]| -> Result<ID3DBlob, String> {
            let mut code: Option<ID3DBlob> = None;
            let mut errs: Option<ID3DBlob> = None;
            let hr = compile(
                DISPLAY_FILTER_HLSL.as_ptr() as *const std::ffi::c_void,
                DISPLAY_FILTER_HLSL.len(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                entry.as_ptr(),
                target.as_ptr(),
                1 << 15, // D3DCOMPILE_OPTIMIZATION_LEVEL3
                0,
                &mut code,
                &mut errs,
            );
            if hr.is_err() {
                let err_msg = errs
                    .as_ref()
                    .map(|b| {
                        let slice = std::slice::from_raw_parts(
                            b.GetBufferPointer() as *const u8,
                            b.GetBufferSize(),
                        );
                        String::from_utf8_lossy(slice).into_owned()
                    })
                    .unwrap_or_else(|| format!("hr=0x{:08x}", hr.0 as u32));
                return Err(format!("D3DCompile failed: {err_msg}"));
            }
            code.ok_or_else(|| "D3DCompile returned null blob".to_string())
        };

        let vs_blob = compile_stage(b"vs_main\0", b"vs_5_0\0")?;
        let ps_blob = compile_stage(b"ps_main\0", b"ps_5_0\0")?;

        let vs_bytes = std::slice::from_raw_parts(
            vs_blob.GetBufferPointer() as *const u8,
            vs_blob.GetBufferSize(),
        );
        let ps_bytes = std::slice::from_raw_parts(
            ps_blob.GetBufferPointer() as *const u8,
            ps_blob.GetBufferSize(),
        );

        let mut vs: Option<ID3D11VertexShader> = None;
        device
            .CreateVertexShader(vs_bytes, None, Some(&mut vs))
            .map_err(|e| format!("CreateVertexShader: {e}"))?;
        let vs = vs.ok_or("no vertex shader")?;

        let mut ps: Option<ID3D11PixelShader> = None;
        device
            .CreatePixelShader(ps_bytes, None, Some(&mut ps))
            .map_err(|e| format!("CreatePixelShader: {e}"))?;
        let ps = ps.ok_or("no pixel shader")?;

        let samp_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MipLODBias: 0.0,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            BorderColor: [0.0; 4],
            MinLOD: 0.0,
            MaxLOD: f32::MAX,
        };
        let mut sampler: Option<ID3D11SamplerState> = None;
        device
            .CreateSamplerState(&samp_desc, Some(&mut sampler))
            .map_err(|e| format!("CreateSamplerState: {e}"))?;
        let sampler = sampler.ok_or("no sampler state")?;

        let cbuf_desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of::<FilterCbuf>() as u32,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let mut cbuf: Option<ID3D11Buffer> = None;
        device
            .CreateBuffer(&cbuf_desc, None, Some(&mut cbuf))
            .map_err(|e| format!("CreateBuffer(FilterCbuf): {e}"))?;
        let cbuf = cbuf.ok_or("no filter cbuf")?;

        Ok(Self {
            vs,
            ps,
            sampler,
            cbuf,
        })
    }
}

pub struct D3d11MfDecoder {
    hwnd: HWND,
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    video_dev: ID3D11VideoDevice,
    video_ctx: ID3D11VideoContext,
    swapchain: Option<IDXGISwapChain1>,
    frame_latency_waitable: Option<WaitableHandle>,
    waitable_flag: bool,
    offscreen_rt: Option<ID3D11Texture2D>,
    #[cfg_attr(not(test), allow(dead_code))]
    offscreen_readback: Option<ID3D11Texture2D>,
    mft: Option<IMFTransform>,
    dxgi_mgr: IMFDXGIDeviceManager,
    vp_enum: Option<ID3D11VideoProcessorEnumerator>,
    vp: Option<ID3D11VideoProcessor>,
    staging_cpu: Option<ID3D11Texture2D>,
    upload_default: Option<ID3D11Texture2D>,
    mft_pixel_fmt: MftPixelFmt,
    want_444: bool,
    want_10bit: bool,
    stream_full_range: bool,
    mft_default_stride: usize,
    mft_surface_w: u32,
    mft_surface_h: u32,
    mft_provides_samples: bool,
    mft_out_buf_size: u32,
    video_w: u32,
    video_h: u32,
    size_changed: bool,
    fps: u32,
    scale_mode: i32,
    top_inset: i32,
    backbuf_w: u32,
    backbuf_h: u32,
    filter_mode: i32,
    filter_strength: f32,
    filter_pipe: Option<WinFilterPipeline>,
    filter_init_tried: bool,
    filter_inter_tex: Option<ID3D11Texture2D>,
    filter_inter_srv: Option<ID3D11ShaderResourceView>,
    filter_inter_w: u32,
    filter_inter_h: u32,
    filter_inter_has_frame: bool,
    filter_last_dst: [f32; 4],
    adapter_name: String,
    // MUST remain the LAST field so all MF COM objects (mft, dxgi_mgr) drop BEFORE MFShutdown()!
    _mf_guard: MfSessionGuard,
}

unsafe impl Send for D3d11MfDecoder {}
unsafe impl Sync for D3d11MfDecoder {}

impl D3d11MfDecoder {
    pub fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self, String> {
        unsafe {
            let mf_guard = MfSessionGuard::start();
            let selected = select_dxgi_adapter(None);
            let adapter_name = selected
                .as_ref()
                .map(|(_, n)| n.clone())
                .unwrap_or_else(|| "Default Hardware Adapter".into());

            let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut dev = None;
            let mut ctx = None;
            let adapter_ref: Option<&IDXGIAdapter> =
                selected.as_ref().map(|(a, _)| std::ops::Deref::deref(a));
            let driver_type = if adapter_ref.is_some() {
                D3D_DRIVER_TYPE_UNKNOWN
            } else {
                D3D_DRIVER_TYPE_HARDWARE
            };
            D3D11CreateDevice(
                adapter_ref,
                driver_type,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
            .map_err(|e| format!("D3D11CreateDevice({adapter_name}): {e}"))?;
            let device = dev.ok_or("no D3D11 device")?;
            let _ctx = ctx.ok_or("no D3D11 context")?;
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }
            eprintln!("[FastDesk WinDec] Selected D3D11 decode adapter: {adapter_name}");

            let dxgi_dev: IDXGIDevice = device.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;
            let adapter = dxgi_dev.GetAdapter().map_err(|e| format!("GetAdapter: {e}"))?;
            let factory: IDXGIFactory2 =
                adapter.GetParent().map_err(|e| format!("IDXGIFactory2: {e}"))?;

            let bw = width.max(64);
            let bh = height.max(64);
            let waitable_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: bw,
                Height: bh,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 3,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
                ..Default::default()
            };
            let (swapchain, waitable_flag) = match factory
                .CreateSwapChainForHwnd(&device, hwnd, &waitable_desc, None, None)
            {
                Ok(sc) => (sc, true),
                Err(_) => {
                    let fallback_desc = DXGI_SWAP_CHAIN_DESC1 {
                        Width: bw,
                        Height: bh,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                        BufferCount: 2,
                        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                        ..Default::default()
                    };
                    let sc = factory
                        .CreateSwapChainForHwnd(&device, hwnd, &fallback_desc, None, None)
                        .map_err(|e| format!("CreateSwapChainForHwnd: {e}"))?;
                    (sc, false)
                }
            };
            let frame_latency_waitable = if waitable_flag {
                if let Ok(sc2) = swapchain.cast::<IDXGISwapChain2>() {
                    let _ = sc2.SetMaximumFrameLatency(1);
                    let h = sc2.GetFrameLatencyWaitableObject();
                    if !h.is_invalid() {
                        Some(WaitableHandle(h))
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };

            let mut reset_token = 0u32;
            let mut dxgi_mgr = None;
            MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_mgr)
                .map_err(|e| format!("MFCreateDXGIDeviceManager: {e}"))?;
            let dxgi_mgr = dxgi_mgr.ok_or("no IMFDXGIDeviceManager")?;
            dxgi_mgr
                .ResetDevice(&device, reset_token)
                .map_err(|e| format!("ResetDevice: {e}"))?;

            let video_dev: ID3D11VideoDevice =
                device.cast().map_err(|e| format!("VideoDevice: {e}"))?;
            let video_ctx: ID3D11VideoContext =
                _ctx.cast().map_err(|e| format!("VideoContext: {e}"))?;

            // Immediately clear backbuffer to dark charcoal so the window never flashes white
            Self::clear_swapchain_dark(&device, &_ctx, &swapchain);

            Ok(Self {
                hwnd,
                device,
                ctx: _ctx,
                video_dev,
                video_ctx,
                swapchain: Some(swapchain),
                frame_latency_waitable,
                waitable_flag,
                offscreen_rt: None,
                offscreen_readback: None,
                mft: None,
                dxgi_mgr,
                vp_enum: None,
                vp: None,
                staging_cpu: None,
                upload_default: None,
                mft_pixel_fmt: MftPixelFmt::Nv12,
                want_444: false,
                want_10bit: false,
                stream_full_range: true,
                mft_default_stride: bw as usize,
                mft_surface_w: bw,
                mft_surface_h: bh,
                mft_provides_samples: true,
                mft_out_buf_size: 0,
                video_w: bw,
                video_h: bh,
                size_changed: false,
                fps: 60,
                scale_mode: 0,
                top_inset: 38,
                backbuf_w: bw,
                backbuf_h: bh,
                filter_mode: 0,
                filter_strength: 0.65,
                filter_pipe: None,
                filter_init_tried: false,
                filter_inter_tex: None,
                filter_inter_srv: None,
                filter_inter_w: 0,
                filter_inter_h: 0,
                filter_inter_has_frame: false,
                filter_last_dst: [0.0, 0.0, 1.0, 1.0],
                adapter_name,
                _mf_guard: mf_guard,
            })
        }
    }

    /// Headless offscreen test constructor: creates a `DXGI_FORMAT_B8G8R8A8_UNORM` render target
    /// plus a CPU-readable staging texture on the requested DXGI adapter (`"intel"`, `"nvidia"`,
    /// `"amd"`, `"auto"`, `"index:<N>"`) with no `HWND` or `IDXGISwapChain1` required.
    #[cfg(test)]
    pub fn new_offscreen(adapter_pref: &str, width: u32, height: u32) -> Result<Self, String> {
        unsafe {
            let mf_guard = MfSessionGuard::start();
            let pref_trim = adapter_pref.trim();
            let selected = select_dxgi_adapter(Some(pref_trim));
            if selected.is_none()
                && !pref_trim.is_empty()
                && !pref_trim.eq_ignore_ascii_case("auto")
            {
                return Err(format!("requested DXGI adapter '{pref_trim}' not found"));
            }
            let adapter_name = selected
                .as_ref()
                .map(|(_, n)| n.clone())
                .unwrap_or_else(|| "Default Hardware Adapter".into());

            let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut dev = None;
            let mut ctx = None;
            let adapter_ref: Option<&IDXGIAdapter> =
                selected.as_ref().map(|(a, _)| std::ops::Deref::deref(a));
            let driver_type = if adapter_ref.is_some() {
                D3D_DRIVER_TYPE_UNKNOWN
            } else {
                D3D_DRIVER_TYPE_HARDWARE
            };
            D3D11CreateDevice(
                adapter_ref,
                driver_type,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
            .map_err(|e| format!("D3D11CreateDevice({adapter_name}): {e}"))?;
            let device = dev.ok_or("no D3D11 device")?;
            let _ctx = ctx.ok_or("no D3D11 context")?;
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }

            let bw = width.max(64);
            let bh = height.max(64);
            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: bw,
                Height: bh,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut off_rt: Option<ID3D11Texture2D> = None;
            device
                .CreateTexture2D(&rt_desc, None, Some(&mut off_rt))
                .map_err(|e| format!("CreateTexture2D(offscreen_rt): {e}"))?;
            let off_rt = off_rt.ok_or("no offscreen_rt")?;

            let rb_desc = D3D11_TEXTURE2D_DESC {
                Width: bw,
                Height: bh,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut off_rb: Option<ID3D11Texture2D> = None;
            device
                .CreateTexture2D(&rb_desc, None, Some(&mut off_rb))
                .map_err(|e| format!("CreateTexture2D(offscreen_readback): {e}"))?;
            let off_rb = off_rb.ok_or("no offscreen_readback")?;

            let mut reset_token = 0u32;
            let mut dxgi_mgr = None;
            MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_mgr)
                .map_err(|e| format!("MFCreateDXGIDeviceManager: {e}"))?;
            let dxgi_mgr = dxgi_mgr.ok_or("no IMFDXGIDeviceManager")?;
            dxgi_mgr
                .ResetDevice(&device, reset_token)
                .map_err(|e| format!("ResetDevice: {e}"))?;

            let video_dev: ID3D11VideoDevice =
                device.cast().map_err(|e| format!("VideoDevice: {e}"))?;
            let video_ctx: ID3D11VideoContext =
                _ctx.cast().map_err(|e| format!("VideoContext: {e}"))?;

            Ok(Self {
                hwnd: HWND(std::ptr::null_mut()),
                device,
                ctx: _ctx,
                video_dev,
                video_ctx,
                swapchain: None,
                frame_latency_waitable: None,
                waitable_flag: false,
                offscreen_rt: Some(off_rt),
                offscreen_readback: Some(off_rb),
                mft: None,
                dxgi_mgr,
                vp_enum: None,
                vp: None,
                staging_cpu: None,
                upload_default: None,
                mft_pixel_fmt: MftPixelFmt::Nv12,
                want_444: false,
                want_10bit: false,
                stream_full_range: true,
                mft_default_stride: bw as usize,
                mft_surface_w: bw,
                mft_surface_h: bh,
                mft_provides_samples: true,
                mft_out_buf_size: 0,
                video_w: bw,
                video_h: bh,
                size_changed: false,
                fps: 60,
                scale_mode: 0,
                top_inset: 0,
                backbuf_w: bw,
                backbuf_h: bh,
                filter_mode: 0,
                filter_strength: 0.65,
                filter_pipe: None,
                filter_init_tried: false,
                filter_inter_tex: None,
                filter_inter_srv: None,
                filter_inter_w: 0,
                filter_inter_h: 0,
                filter_inter_has_frame: false,
                filter_last_dst: [0.0, 0.0, 1.0, 1.0],
                adapter_name,
                _mf_guard: mf_guard,
            })
        }
    }

    #[cfg(test)]
    pub fn pixel_fmt(&self) -> MftPixelFmt {
        self.mft_pixel_fmt
    }

    #[cfg(test)]
    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    #[cfg(test)]
    pub fn stream_full_range(&self) -> bool {
        self.stream_full_range
    }

    #[cfg(test)]
    pub fn drain_remaining(&mut self) -> bool {
        let Some(mft) = self.mft.clone() else {
            return false;
        };
        unsafe {
            let _ = mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
            self.drain_mft_outputs(&mft)
        }
    }

    #[cfg(test)]
    pub fn readback_bgra(&self) -> Result<Vec<u8>, String> {
        let (Some(ref rt), Some(ref rb)) = (&self.offscreen_rt, &self.offscreen_readback) else {
            return Err("readback_bgra requires offscreen mode".into());
        };
        unsafe {
            let dst_res: ID3D11Resource = rb.cast().map_err(|e| format!("cast rb: {e}"))?;
            let src_res: ID3D11Resource = rt.cast().map_err(|e| format!("cast rt: {e}"))?;
            self.ctx.CopyResource(&dst_res, &src_res);
            self.ctx.Flush();
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx
                .Map(rb, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("Map offscreen_readback: {e}"))?;
            let row_bytes = (self.backbuf_w as usize) * 4;
            let pitch = mapped.RowPitch as usize;
            let mut out = vec![0u8; row_bytes * (self.backbuf_h as usize)];
            if !mapped.pData.is_null() && pitch >= row_bytes {
                let base = mapped.pData as *const u8;
                for y in 0..(self.backbuf_h as usize) {
                    std::ptr::copy_nonoverlapping(
                        base.add(y * pitch),
                        out.as_mut_ptr().add(y * row_bytes),
                        row_bytes,
                    );
                }
            }
            self.ctx.Unmap(rb, 0);
            Ok(out)
        }
    }

    pub fn take_size_changed(&mut self) -> Option<(u32, u32)> {
        if self.size_changed {
            self.size_changed = false;
            Some((self.video_w, self.video_h))
        } else {
            None
        }
    }

    pub fn set_video_size(&mut self, w: u32, h: u32) {
        let nw = w.max(64);
        let nh = h.max(64);
        if nw != self.video_w || nh != self.video_h {
            self.video_w = nw;
            self.video_h = nh;
            unsafe {
                let _ = self.rebuild_video_processor();
            }
        }
    }

    pub fn set_color_full_range(&mut self, full_range: bool) {
        if self.stream_full_range != full_range {
            self.stream_full_range = full_range;
            unsafe {
                let _ = self.rebuild_video_processor();
            }
        }
    }

    pub fn set_display_filter(&mut self, mode: i32, strength: f32) {
        let clean_mode = if (0..=5).contains(&mode) { mode } else { 0 };
        let clean_strength = if strength.is_finite() {
            strength.clamp(0.0, 1.0)
        } else {
            0.65
        };
        let changed = self.filter_mode != clean_mode
            || (self.filter_strength - clean_strength).abs() > 1e-4;
        self.filter_mode = clean_mode;
        self.filter_strength = clean_strength;
        if changed && self.filter_inter_has_frame {
            unsafe {
                if let Some(ref sc) = self.swapchain {
                    if let Ok(bb) = sc.GetBuffer::<ID3D11Texture2D>(0) {
                        if self.run_filter_pass(&bb) {
                            let _ = sc.Present(0, Default::default());
                        }
                    }
                }
            }
        }
    }

    unsafe fn ensure_filter_resources(&mut self) -> bool {
        if self.filter_pipe.is_none() {
            if self.filter_init_tried {
                return false;
            }
            self.filter_init_tried = true;
            match WinFilterPipeline::new(&self.device) {
                Ok(p) => self.filter_pipe = Some(p),
                Err(e) => {
                    eprintln!("[fastdesk-render-win] display filter pipeline unavailable: {e}");
                    return false;
                }
            }
        }
        let bw = self.backbuf_w.max(64);
        let bh = self.backbuf_h.max(64);
        if self.filter_inter_tex.is_none()
            || self.filter_inter_srv.is_none()
            || self.filter_inter_w != bw
            || self.filter_inter_h != bh
        {
            self.filter_inter_tex = None;
            self.filter_inter_srv = None;
            self.filter_inter_has_frame = false;
            let desc = D3D11_TEXTURE2D_DESC {
                Width: bw,
                Height: bh,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut tex: Option<ID3D11Texture2D> = None;
            if self.device.CreateTexture2D(&desc, None, Some(&mut tex)).is_err() {
                return false;
            }
            let Some(tex) = tex else {
                return false;
            };
            let mut srv: Option<ID3D11ShaderResourceView> = None;
            if self
                .device
                .CreateShaderResourceView(&tex, None, Some(&mut srv))
                .is_err()
            {
                return false;
            }
            let Some(srv) = srv else {
                return false;
            };
            self.filter_inter_tex = Some(tex);
            self.filter_inter_srv = Some(srv);
            self.filter_inter_w = bw;
            self.filter_inter_h = bh;
        }
        true
    }

    unsafe fn run_filter_pass(&self, target_tex: &ID3D11Texture2D) -> bool {
        let (Some(ref pipe), Some(ref srv)) = (&self.filter_pipe, &self.filter_inter_srv) else {
            return false;
        };
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        if self
            .device
            .CreateRenderTargetView(target_tex, None, Some(&mut rtv))
            .is_err()
        {
            return false;
        }
        let Some(rtv) = rtv else {
            return false;
        };

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        if self
            .ctx
            .Map(&pipe.cbuf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
            .is_ok()
            && !mapped.pData.is_null()
        {
            let params = FilterCbuf {
                filter_mode: self.filter_mode,
                filter_strength: self.filter_strength,
                texel_w: 1.0 / (self.filter_inter_w.max(1) as f32),
                texel_h: 1.0 / (self.filter_inter_h.max(1) as f32),
                clip_l: self.filter_last_dst[0],
                clip_t: self.filter_last_dst[1],
                clip_r: self.filter_last_dst[2],
                clip_b: self.filter_last_dst[3],
            };
            std::ptr::write(mapped.pData as *mut FilterCbuf, params);
            self.ctx.Unmap(&pipe.cbuf, 0);
        }

        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: self.backbuf_w as f32,
            Height: self.backbuf_h as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        self.ctx.RSSetViewports(Some(&[vp]));
        self.ctx.OMSetRenderTargets(Some(&[Some(rtv)]), None);
        self.ctx
            .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        self.ctx.IASetInputLayout(None);
        self.ctx.VSSetShader(&pipe.vs, None);
        self.ctx.PSSetShader(&pipe.ps, None);
        self.ctx
            .PSSetConstantBuffers(0, Some(&[Some(pipe.cbuf.clone())]));
        self.ctx
            .PSSetShaderResources(0, Some(&[Some(srv.clone())]));
        self.ctx
            .PSSetSamplers(0, Some(&[Some(pipe.sampler.clone())]));
        self.ctx.Draw(3, 0);
        // Unbind SRV & RTV immediately so subsequent VideoProcessorBlt / ResizeBuffers see clean state.
        self.ctx.PSSetShaderResources(0, Some(&[None]));
        self.ctx.OMSetRenderTargets(Some(&[None]), None);
        true
    }

    unsafe fn clear_swapchain_dark(
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        swapchain: &IDXGISwapChain1,
    ) {
        if let Ok(bb) = swapchain.GetBuffer::<ID3D11Texture2D>(0) {
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            if device.CreateRenderTargetView(&bb, None, Some(&mut rtv)).is_ok() {
                if let Some(view) = rtv {
                    ctx.ClearRenderTargetView(&view, &[0.043, 0.051, 0.067, 1.0]);
                    let _ = swapchain.Present(0, Default::default());
                }
            }
        }
    }

    unsafe fn select_best_output_type(mft: &IMFTransform, want_444: bool, want_10bit: bool) -> bool {
        let mut mt_y410 = None;
        let mut mt_ayuv = None;
        let mut mt_p010 = None;
        let mut mt_nv12 = None;
        let mut first_any = None;

        for idx in 0..16u32 {
            let Ok(mt) = mft.GetOutputAvailableType(0, idx) else {
                break;
            };
            if let Ok(sub) = mt.GetGUID(&MF_MT_SUBTYPE) {
                if sub == MFVideoFormat_Y410 && mt_y410.is_none() {
                    mt_y410 = Some(mt.clone());
                } else if sub == MFVideoFormat_AYUV && mt_ayuv.is_none() {
                    mt_ayuv = Some(mt.clone());
                } else if sub == MFVideoFormat_P010 && mt_p010.is_none() {
                    mt_p010 = Some(mt.clone());
                } else if sub == MFVideoFormat_NV12 && mt_nv12.is_none() {
                    mt_nv12 = Some(mt.clone());
                }
            }
            if first_any.is_none() {
                first_any = Some(mt);
            }
        }

        let candidates = match (want_444, want_10bit) {
            (true, true) => [&mt_y410, &mt_ayuv, &mt_p010, &mt_nv12, &first_any],
            (true, false) => [&mt_ayuv, &mt_y410, &mt_nv12, &mt_p010, &first_any],
            (false, true) => [&mt_p010, &mt_nv12, &mt_y410, &mt_ayuv, &first_any],
            (false, false) => [&mt_nv12, &mt_p010, &mt_ayuv, &mt_y410, &first_any],
        };

        for cand in candidates {
            if let Some(mt) = cand.as_ref() {
                if mft.SetOutputType(0, mt, 0).is_ok() {
                    return true;
                }
            }
        }
        false
    }

    unsafe fn refresh_mft_output_info(&mut self, mft: &IMFTransform) {
        let prev_w = self.video_w;
        let prev_h = self.video_h;
        self.mft_pixel_fmt = MftPixelFmt::Nv12;
        self.mft_surface_w = self.video_w.max(64);
        self.mft_surface_h = self.video_h.max(64);

        if let Ok(cur_mt) = mft.GetOutputCurrentType(0) {
            if let Ok(sub) = cur_mt.GetGUID(&MF_MT_SUBTYPE) {
                self.mft_pixel_fmt = if sub == MFVideoFormat_Y410 {
                    MftPixelFmt::Y410
                } else if sub == MFVideoFormat_AYUV {
                    MftPixelFmt::Ayuv
                } else if sub == MFVideoFormat_P010 {
                    MftPixelFmt::P010
                } else {
                    MftPixelFmt::Nv12
                };
            }
            if let Ok(nr) = cur_mt.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE) {
                // Note MFNominalRange enum values: 1 = 0..255 (Full), 2 = 16..235 (Studio), 0 = Unknown.
                if nr == (MFNominalRange_0_255.0 as u32) {
                    self.stream_full_range = true;
                } else if nr == (MFNominalRange_16_235.0 as u32) {
                    self.stream_full_range = false;
                }
            }
            if let Ok(packed) = cur_mt.GetUINT64(&MF_MT_FRAME_SIZE) {
                let mw = (packed >> 32) as u32;
                let mh = (packed & 0xFFFF_FFFF) as u32;
                if mw >= 64 && mh >= 64 {
                    self.mft_surface_w = mw;
                    self.mft_surface_h = mh;
                    self.video_w = mw;
                    self.video_h = mh;
                }
            }
            // Prefer MF_MT_MINIMUM_DISPLAY_APERTURE when present (e.g. 1920x1080 inside 1920x1088)
            let mut area_buf = [0u8; std::mem::size_of::<MFVideoArea>()];
            if cur_mt
                .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area_buf, None)
                .is_ok()
            {
                let area: MFVideoArea =
                    std::ptr::read_unaligned(area_buf.as_ptr() as *const MFVideoArea);
                if area.Area.cx >= 64 && area.Area.cy >= 64 {
                    self.video_w = (area.Area.cx as u32).min(self.mft_surface_w);
                    self.video_h = (area.Area.cy as u32).min(self.mft_surface_h);
                }
            }
            let tight = self.mft_pixel_fmt.row_bytes(self.mft_surface_w);
            self.mft_default_stride = cur_mt
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .ok()
                .map(|raw| (raw as i32).unsigned_abs() as usize)
                .filter(|&s| s >= tight)
                .unwrap_or(tight);
        } else {
            self.mft_default_stride = self.mft_pixel_fmt.row_bytes(self.mft_surface_w);
        }

        if self.video_w != prev_w || self.video_h != prev_h {
            self.size_changed = true;
        }

        let min_bytes = self
            .mft_pixel_fmt
            .min_buffer_bytes(self.mft_default_stride, self.mft_surface_h);
        if let Ok(info) = mft.GetOutputStreamInfo(0) {
            self.mft_provides_samples = (info.dwFlags & FLAG_MFT_PROVIDES_SAMPLES) != 0;
            self.mft_out_buf_size = info.cbSize.max(min_bytes);
        } else {
            self.mft_provides_samples = true;
            self.mft_out_buf_size = min_bytes;
        }
        self.staging_cpu = None;
        self.upload_default = None;
    }

    unsafe fn rebuild_video_processor(&mut self) -> Result<(), String> {
        let vp_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL {
                Numerator: self.fps.max(1),
                Denominator: 1,
            },
            InputWidth: self.mft_surface_w.max(self.video_w).max(64),
            InputHeight: self.mft_surface_h.max(self.video_h).max(64),
            OutputFrameRate: DXGI_RATIONAL {
                Numerator: self.fps.max(1),
                Denominator: 1,
            },
            OutputWidth: self.backbuf_w.max(64),
            OutputHeight: self.backbuf_h.max(64),
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let vp_enum = self
            .video_dev
            .CreateVideoProcessorEnumerator(&vp_desc)
            .map_err(|e| format!("CreateVideoProcessorEnumerator: {e}"))?;
        let vp = self
            .video_dev
            .CreateVideoProcessor(&vp_enum, 0)
            .map_err(|e| format!("CreateVideoProcessor: {e}"))?;

        // Configure BOTH input YCbCr color space (BT.709 Full or Studio) AND output RGB Full (0..255)
        // so studio/limited range streams never look washed-out and full-range streams never clip!
        let nominal_bits: u32 = if self.stream_full_range { 2 } else { 1 };
        let in_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: (1 << 2) | (nominal_bits << 4),
        };
        let out_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: 2 << 4, // RGB_Range = 0 (Full 0..255), Nominal_Range = 2 (0..255)
        };
        self.video_ctx
            .VideoProcessorSetStreamColorSpace(&vp, 0, &in_cs);
        self.video_ctx
            .VideoProcessorSetOutputColorSpace(&vp, &out_cs);

        if let Ok(vc1) = self.video_ctx.cast::<ID3D11VideoContext1>() {
            let in_cs1 = if self.stream_full_range {
                DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709
            } else {
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
            };
            vc1.VideoProcessorSetStreamColorSpace1(&vp, 0, in_cs1);
            vc1.VideoProcessorSetOutputColorSpace1(&vp, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
        }

        self.vp_enum = Some(vp_enum);
        self.vp = Some(vp);
        Ok(())
    }

    pub fn configure(
        &mut self,
        video_format: i32,
        w: u32,
        h: u32,
        fps: u32,
        full_range: bool,
    ) -> Result<(), String> {
        self.mft = None;
        self.video_w = w.max(64);
        self.video_h = h.max(64);
        self.fps = fps.max(1);
        self.stream_full_range = full_range;

        let is_hevc = (video_format & 0x0F00) != 0;
        let want_444 = is_hevc && (video_format & 0x0C00) != 0;
        let want_10bit = is_hevc && (video_format & 0x0A00) != 0;
        self.want_444 = want_444;
        self.want_10bit = want_10bit;
        let subtype: GUID = if is_hevc {
            MFVideoFormat_HEVC
        } else {
            MFVideoFormat_H264
        };

        unsafe {
            let in_info = MFT_REGISTER_TYPE_INFO {
                guidMajorType: MFMediaType_Video,
                guidSubtype: subtype,
            };
            // Strictly enumerate synchronous MFTs (Microsoft built-in H.264/HEVC decoders are Sync MFTs
            // that still perform zero-copy D3D11 DXVA hardware decode once MFT_MESSAGE_SET_D3D_MANAGER is set).
            // Avoid MFT_ENUM_FLAG_HARDWARE which ranks async OEM MFTs first and fails sync ProcessInput/ProcessOutput.
            let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count = 0u32;
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_DECODER,
                MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER,
                Some(&in_info),
                None,
                &mut activates,
                &mut count,
            )
            .map_err(|e| format!("MFTEnumEx: {e}"))?;
            let list = MftActivateList { ptr: activates, count };

            if list.count == 0 || list.ptr.is_null() {
                return Err("no MediaFoundation sync video decoder found".into());
            }
            let slice = std::slice::from_raw_parts(list.ptr, list.count as usize);
            let mut chosen_mft: Option<IMFTransform> = None;
            let mut last_err = String::from("no usable MFT candidate");

            for cand in slice {
                let Some(act) = cand.as_ref() else { continue };
                let Ok(mft) = act.ActivateObject::<IMFTransform>() else {
                    last_err = "ActivateObject failed".into();
                    continue;
                };
                if let Ok(attrs) = mft.GetAttributes() {
                    if attrs.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0 {
                        // Skip any async MFT — synchronous ProcessInput/ProcessOutput loop cannot drive it.
                        continue;
                    }
                    let _ = attrs.SetUINT32(&MF_LOW_LATENCY_GUID, 1);
                }
                // Bind D3D11 DXGI Device Manager so decoder emits zero-copy IMFDXGIBuffer textures when supported
                let _ =
                    mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, self.dxgi_mgr.as_raw() as usize);

                let Ok(in_type) = MFCreateMediaType() else {
                    continue;
                };
                let _ = in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
                let _ = in_type.SetGUID(&MF_MT_SUBTYPE, &subtype);
                let _ = in_type.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | (h as u64));
                let _ = in_type.SetUINT64(&MF_MT_FRAME_RATE, ((fps.max(1) as u64) << 32) | 1);
                if let Err(e) = mft.SetInputType(0, &in_type, 0) {
                    last_err = format!("SetInputType: {e}");
                    continue;
                }

                let mut out_ok = Self::select_best_output_type(&mft, want_444, want_10bit);
                if !out_ok {
                    let fallbacks: &[GUID] = match (want_444, want_10bit) {
                        (true, true) => &[
                            MFVideoFormat_Y410,
                            MFVideoFormat_AYUV,
                            MFVideoFormat_P010,
                            MFVideoFormat_NV12,
                        ],
                        (true, false) => &[
                            MFVideoFormat_AYUV,
                            MFVideoFormat_Y410,
                            MFVideoFormat_NV12,
                            MFVideoFormat_P010,
                        ],
                        (false, true) => &[MFVideoFormat_P010, MFVideoFormat_NV12],
                        (false, false) => &[MFVideoFormat_NV12, MFVideoFormat_P010],
                    };
                    for sub_fb in fallbacks {
                        if let Ok(out_type) = MFCreateMediaType() {
                            let _ = out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
                            let _ = out_type.SetGUID(&MF_MT_SUBTYPE, sub_fb);
                            let _ = out_type
                                .SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | (h as u64));
                            if mft.SetOutputType(0, &out_type, 0).is_ok() {
                                out_ok = true;
                                break;
                            }
                        }
                    }
                }
                if !out_ok {
                    last_err = "SetOutputType failed".into();
                    continue;
                }
                chosen_mft = Some(mft);
                break;
            }

            let mft = chosen_mft.ok_or(last_err)?;

            let _ = mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
            let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);

            self.refresh_mft_output_info(&mft);
            self.rebuild_video_processor()?;
            self.mft = Some(mft);
        }
        Ok(())
    }

    pub fn resize(&mut self, w: u32, h: u32, scale_mode: i32, top_inset: i32) {
        self.scale_mode = scale_mode;
        self.top_inset = top_inset.max(0);
        let tw = w.max(64);
        let th = h.max(64);
        if tw != self.backbuf_w || th != self.backbuf_h {
            if let Some(sc) = self.swapchain.clone() {
                unsafe {
                    self.filter_inter_tex = None;
                    self.filter_inter_srv = None;
                    self.filter_inter_has_frame = false;
                    self.ctx.ClearState();
                    self.ctx.Flush();
                    let buf_cnt = if self.waitable_flag { 3 } else { 2 };
                    let sc_flags = if self.waitable_flag {
                        DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT
                    } else {
                        DXGI_SWAP_CHAIN_FLAG(0)
                    };
                    if sc
                        .ResizeBuffers(buf_cnt, tw, th, DXGI_FORMAT_B8G8R8A8_UNORM, sc_flags)
                        .is_ok()
                    {
                        self.backbuf_w = tw;
                        self.backbuf_h = th;
                        let _ = self.rebuild_video_processor();
                        Self::clear_swapchain_dark(&self.device, &self.ctx, &sc);
                    }
                }
            }
        }
    }

    pub fn submit_annexb(&mut self, data: &[u8], pts_us: u64) -> Result<bool, String> {
        let Some(mft) = self.mft.clone() else {
            return Ok(false);
        };
        unsafe {
            let buf: IMFMediaBuffer = MFCreateMemoryBuffer(data.len() as u32)
                .map_err(|e| format!("MFCreateMemoryBuffer: {e}"))?;
            let mut ptr = std::ptr::null_mut();
            buf.Lock(&mut ptr, None, None)
                .map_err(|e| format!("Lock buf: {e}"))?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            let _ = buf.Unlock();
            let _ = buf.SetCurrentLength(data.len() as u32);

            let sample: IMFSample = MFCreateSample().map_err(|e| format!("MFCreateSample: {e}"))?;
            let _ = sample.AddBuffer(&buf);
            let _ = sample.SetSampleTime((pts_us * 10) as i64);

            let mut presented = false;
            if let Err(e) = mft.ProcessInput(0, &sample, 0) {
                if e.code().0 == HR_MF_E_NOTACCEPTING {
                    presented |= self.drain_mft_outputs(&mft);
                    if mft.ProcessInput(0, &sample, 0).is_err() {
                        return Ok(presented);
                    }
                } else {
                    return Err(format!("ProcessInput failed: {e}"));
                }
            }

            presented |= self.drain_mft_outputs(&mft);
            let _ = (&self.hwnd, &self.adapter_name);
            Ok(presented)
        }
    }

    unsafe fn ensure_staging_textures(&mut self, sw: u32, sh: u32, dxgi_fmt: DXGI_FORMAT) {
        if self.staging_cpu.is_some() && self.upload_default.is_some() {
            return;
        }
        let st_desc = D3D11_TEXTURE2D_DESC {
            Width: sw,
            Height: sh,
            MipLevels: 1,
            ArraySize: 1,
            Format: dxgi_fmt,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            MiscFlags: 0,
        };
        let mut def_desc = D3D11_TEXTURE2D_DESC {
            Width: sw,
            Height: sh,
            MipLevels: 1,
            ArraySize: 1,
            Format: dxgi_fmt,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut st_tex: Option<ID3D11Texture2D> = None;
        let mut def_tex: Option<ID3D11Texture2D> = None;
        if self
            .device
            .CreateTexture2D(&st_desc, None, Some(&mut st_tex))
            .is_err()
        {
            return;
        }
        if self
            .device
            .CreateTexture2D(&def_desc, None, Some(&mut def_tex))
            .is_err()
        {
            // Some D3D11 drivers reject SHADER_RESOURCE on Y410/AYUV DEFAULT textures even though
            // VideoProcessorInputView works cleanly with BindFlags == 0.
            def_desc.BindFlags = 0;
            if self
                .device
                .CreateTexture2D(&def_desc, None, Some(&mut def_tex))
                .is_err()
            {
                return;
            }
        }
        self.staging_cpu = st_tex;
        self.upload_default = def_tex;
    }

    unsafe fn upload_cpu_frame_and_present(&mut self, mb: &IMFMediaBuffer) -> bool {
        let sw = self.mft_surface_w.max(64);
        let sh = self.mft_surface_h.max(64);
        let dxgi_fmt = self.mft_pixel_fmt.dxgi_format();
        let row_bytes = self.mft_pixel_fmt.row_bytes(sw);
        let need_rows = self.mft_pixel_fmt.plane_rows(sh);

        // D3D11 VideoProcessorInputView REQUIRES D3D11_USAGE_DEFAULT (rejects USAGE_DYNAMIC).
        // Stage CPU bytes into a USAGE_STAGING texture, CopyResource to USAGE_DEFAULT, then blit.
        self.ensure_staging_textures(sw, sh, dxgi_fmt);
        let (Some(ref staging), Some(ref default_tex)) = (&self.staging_cpu, &self.upload_default)
        else {
            return false;
        };

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        if self
            .ctx
            .Map(staging, 0, D3D11_MAP_WRITE, 0, Some(&mut mapped))
            .is_err()
        {
            return false;
        }
        let dst_pitch = mapped.RowPitch as usize;
        let dst_base = mapped.pData as *mut u8;
        let mut copied = false;

        if !dst_base.is_null() && dst_pitch >= row_bytes {
            if let Ok(buf2d) = mb.cast::<IMF2DBuffer>() {
                let mut scan0 = std::ptr::null_mut();
                let mut pitch: i32 = 0;
                if buf2d.Lock2D(&mut scan0, &mut pitch).is_ok() && !scan0.is_null() {
                    let src_stride = pitch.unsigned_abs() as usize;
                    if src_stride >= row_bytes {
                        for row in 0..need_rows {
                            let src_row = if pitch >= 0 {
                                scan0.add(row * src_stride)
                            } else {
                                scan0.sub(row * src_stride)
                            };
                            std::ptr::copy_nonoverlapping(
                                src_row,
                                dst_base.add(row * dst_pitch),
                                row_bytes,
                            );
                        }
                        copied = true;
                    }
                    let _ = buf2d.Unlock2D();
                }
            }
            if !copied {
                let mut src_ptr = std::ptr::null_mut();
                let mut cur_len = 0u32;
                if mb.Lock(&mut src_ptr, None, Some(&mut cur_len)).is_ok() && !src_ptr.is_null() {
                    let src_stride = self.mft_default_stride.max(row_bytes);
                    let required = src_stride
                        .saturating_mul(need_rows.saturating_sub(1))
                        .saturating_add(row_bytes);
                    if (cur_len as usize) >= required {
                        for row in 0..need_rows {
                            std::ptr::copy_nonoverlapping(
                                src_ptr.add(row * src_stride),
                                dst_base.add(row * dst_pitch),
                                row_bytes,
                            );
                        }
                        copied = true;
                    }
                    let _ = mb.Unlock();
                }
            }
        }
        self.ctx.Unmap(staging, 0);

        if copied {
            let default_tex = default_tex.clone();
            if let (Ok(dst_res), Ok(src_res)) = (
                default_tex.cast::<ID3D11Resource>(),
                staging.cast::<ID3D11Resource>(),
            ) {
                self.ctx.CopyResource(&dst_res, &src_res);
                return self.blit_and_present(&default_tex, 0);
            }
        }
        false
    }

    unsafe fn drain_mft_outputs(&mut self, mft: &IMFTransform) -> bool {
        let mut presented = false;
        for _ in 0..8 {
            let alloc_sample = if !self.mft_provides_samples {
                let fallback_sz = self
                    .mft_pixel_fmt
                    .min_buffer_bytes(self.mft_pixel_fmt.row_bytes(self.video_w), self.video_h);
                let sz = self.mft_out_buf_size.max(fallback_sz);
                if let (Ok(s), Ok(b)) = (MFCreateSample(), MFCreateMemoryBuffer(sz)) {
                    let _ = s.AddBuffer(&b);
                    Some(s)
                } else {
                    None
                }
            } else {
                None
            };
            let mut out_buf = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: std::mem::ManuallyDrop::new(alloc_sample),
                dwStatus: 0,
                pEvents: std::mem::ManuallyDrop::new(None),
            }];
            let mut status = 0u32;
            let res = mft.ProcessOutput(0, &mut out_buf, &mut status);
            match res {
                Ok(()) => {
                    if let Some(decoded) = out_buf[0].pSample.as_ref() {
                        if let Ok(mb) = decoded.GetBufferByIndex(0) {
                            if let Ok(dxgi_buf) = mb.cast::<IMFDXGIBuffer>() {
                                let subresource_idx = dxgi_buf.GetSubresourceIndex().unwrap_or(0);
                                let mut tex: Option<ID3D11Texture2D> = None;
                                if dxgi_buf
                                    .GetResource(&ID3D11Texture2D::IID, &mut tex as *mut _ as *mut _)
                                    .is_ok()
                                {
                                    if let Some(in_tex) = tex {
                                        if self.blit_and_present(&in_tex, subresource_idx) {
                                            presented = true;
                                        }
                                    }
                                }
                            } else if self.upload_cpu_frame_and_present(&mb) {
                                presented = true;
                            }
                        }
                    }
                    std::mem::ManuallyDrop::drop(&mut out_buf[0].pSample);
                    std::mem::ManuallyDrop::drop(&mut out_buf[0].pEvents);
                }
                Err(e) => {
                    std::mem::ManuallyDrop::drop(&mut out_buf[0].pSample);
                    std::mem::ManuallyDrop::drop(&mut out_buf[0].pEvents);
                    if e.code().0 == HR_MF_E_TRANSFORM_STREAM_CHANGE {
                        let _ =
                            Self::select_best_output_type(mft, self.want_444, self.want_10bit);
                        self.refresh_mft_output_info(mft);
                        let _ = self.rebuild_video_processor();
                        continue;
                    }
                    break;
                }
            }
        }
        presented
    }

    unsafe fn blit_and_present(&mut self, in_tex: &ID3D11Texture2D, subresource_idx: u32) -> bool {
        let use_filter = self.filter_mode > 0 && self.ensure_filter_resources();
        let (Some(ref vp_enum), Some(ref vp)) = (&self.vp_enum, &self.vp) else {
            return false;
        };
        let target_tex: ID3D11Texture2D = if let Some(ref sc) = self.swapchain {
            let Ok(bb) = sc.GetBuffer::<ID3D11Texture2D>(0) else {
                return false;
            };
            bb
        } else if let Some(ref rt) = self.offscreen_rt {
            rt.clone()
        } else {
            return false;
        };

        let blt_dst_tex: ID3D11Texture2D = if use_filter {
            match self.filter_inter_tex.as_ref() {
                Some(t) => t.clone(),
                None => target_tex.clone(),
            }
        } else {
            target_tex.clone()
        };

        let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: subresource_idx,
                },
            },
        };
        let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let mut iv: Option<ID3D11VideoProcessorInputView> = None;
        let mut ov: Option<ID3D11VideoProcessorOutputView> = None;
        let Ok(in_res) = in_tex.cast::<ID3D11Resource>() else {
            return false;
        };
        let Ok(out_res) = blt_dst_tex.cast::<ID3D11Resource>() else {
            return false;
        };
        let _ = self
            .video_dev
            .CreateVideoProcessorInputView(&in_res, vp_enum, &in_desc, Some(&mut iv));
        let _ = self
            .video_dev
            .CreateVideoProcessorOutputView(&out_res, vp_enum, &out_desc, Some(&mut ov));
        if let (Some(iv), Some(ov)) = (iv, ov) {
            let bw = self.backbuf_w as i32;
            let bh = self.backbuf_h as i32;
            let top = self.top_inset.clamp(0, (bh - 64).max(0));
            let avail_h = (bh - top).max(64);
            let rect = compute_video_rect(bw, avail_h, self.video_w, self.video_h, self.scale_mode);

            // Clip destination rect cleanly within [0..bw, top..bh] and proportionally crop source
            let raw_l = rect.x;
            let raw_t = rect.y + top;
            let raw_r = raw_l + rect.width.max(1);
            let raw_b = raw_t + rect.height.max(1);

            let clip_l = raw_l.clamp(0, bw);
            let clip_t = raw_t.clamp(top, bh);
            let clip_r = raw_r.clamp(clip_l + 1, bw.max(clip_l + 1));
            let clip_b = raw_b.clamp(clip_t + 1, bh.max(clip_t + 1));

            let scale_x = (self.video_w as f64) / (rect.width.max(1) as f64);
            let scale_y = (self.video_h as f64) / (rect.height.max(1) as f64);
            let src = RECT {
                left: (((clip_l - raw_l) as f64) * scale_x)
                    .round()
                    .clamp(0.0, self.video_w as f64) as i32,
                top: (((clip_t - raw_t) as f64) * scale_y)
                    .round()
                    .clamp(0.0, self.video_h as f64) as i32,
                right: (((clip_r - raw_l) as f64) * scale_x)
                    .round()
                    .clamp(1.0, self.video_w as f64) as i32,
                bottom: (((clip_b - raw_t) as f64) * scale_y)
                    .round()
                    .clamp(1.0, self.video_h as f64) as i32,
            };
            let dst = RECT {
                left: clip_l,
                top: clip_t,
                right: clip_r,
                bottom: clip_b,
            };

            let bg = D3D11_VIDEO_COLOR {
                Anonymous: D3D11_VIDEO_COLOR_0 {
                    RGBA: D3D11_VIDEO_COLOR_RGBA {
                        R: 0.043,
                        G: 0.051,
                        B: 0.067,
                        A: 1.0,
                    },
                },
            };
            self.video_ctx
                .VideoProcessorSetOutputBackgroundColor(vp, false, &bg);
            self.video_ctx
                .VideoProcessorSetStreamSourceRect(vp, 0, true, Some(&src));
            self.video_ctx
                .VideoProcessorSetStreamDestRect(vp, 0, true, Some(&dst));
            let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(Some(iv)),
                ..Default::default()
            }];
            let blt_ok = self.video_ctx.VideoProcessorBlt(vp, &ov, 0, &streams).is_ok();
            std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
            if blt_ok {
                if use_filter {
                    let bwf = (bw.max(1)) as f32;
                    let bhf = (bh.max(1)) as f32;
                    self.filter_last_dst = [
                        (clip_l as f32) / bwf,
                        (clip_t as f32) / bhf,
                        (clip_r as f32) / bwf,
                        (clip_b as f32) / bhf,
                    ];
                    self.filter_inter_has_frame = true;
                    if !self.run_filter_pass(&target_tex) {
                        if let (Ok(dst_r), Ok(src_r)) = (
                            target_tex.cast::<ID3D11Resource>(),
                            blt_dst_tex.cast::<ID3D11Resource>(),
                        ) {
                            self.ctx.CopyResource(&dst_r, &src_r);
                        }
                    }
                } else {
                    self.filter_inter_has_frame = false;
                }
                if let Some(ref sc) = self.swapchain {
                    if let Some(ref wait_h) = self.frame_latency_waitable {
                        let _ = WaitForSingleObjectEx(wait_h.0, 16, false);
                        return sc.Present(1, Default::default()).is_ok();
                    }
                    return sc.Present(0, Default::default()).is_ok();
                }
                return true;
            }
        }
        false
    }
}

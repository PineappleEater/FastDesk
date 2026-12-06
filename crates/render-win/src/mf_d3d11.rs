use crate::state::compute_video_rect;
use windows::core::{Interface, GUID};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
    ID3D11RenderTargetView, ID3D11Resource, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDevice,
    ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorInputView,
    ID3D11VideoProcessorOutputView, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_WRITE,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_WRITE, D3D11_SDK_VERSION, D3D11_TEX2D_VPIV,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11_VIDEO_COLOR,
    D3D11_VIDEO_COLOR_0, D3D11_VIDEO_COLOR_RGBA, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_RATIONAL,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGISwapChain1, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFActivate, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFMediaBuffer, IMFSample,
    IMFTransform, MFCreateDXGIDeviceManager, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFMediaType_Video, MFShutdown, MFStartup, MFTEnumEx, MFVideoArea,
    MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12, MFVideoFormat_P010,
    MFT_CATEGORY_VIDEO_DECODER, MFT_ENUM_FLAG_LOCALMFT, MFT_ENUM_FLAG_SORTANDFILTER,
    MFT_ENUM_FLAG_SYNCMFT, MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER,
    MFT_REGISTER_TYPE_INFO, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_TRANSFORM_ASYNC,
    MF_VERSION,
};
use windows::Win32::System::Com::{
    CoDecrementMTAUsage, CoIncrementMTAUsage, CoTaskMemFree, CO_MTA_USAGE_COOKIE,
};

const MF_LOW_LATENCY_GUID: GUID = GUID::from_u128(0x9c27891a_ed7a_40e1_88e8_b22727a024ee);
const HR_MF_E_TRANSFORM_STREAM_CHANGE: i32 = 0xC00D6D61u32 as i32;
const HR_MF_E_NOTACCEPTING: i32 = 0xC00D36B5u32 as i32;
const FLAG_MFT_PROVIDES_SAMPLES: u32 = 0x100 | 0x200;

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

/// Probe whether this Windows host has an installed MediaFoundation HEVC decoder
/// (e.g. Microsoft HEVC Video Extensions). If absent, Moonlight negotiates H.264 cleanly.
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

pub struct D3d11MfDecoder {
    hwnd: HWND,
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    video_dev: ID3D11VideoDevice,
    video_ctx: ID3D11VideoContext,
    swapchain: IDXGISwapChain1,
    mft: Option<IMFTransform>,
    dxgi_mgr: IMFDXGIDeviceManager,
    vp_enum: Option<ID3D11VideoProcessorEnumerator>,
    vp: Option<ID3D11VideoProcessor>,
    staging_cpu: Option<ID3D11Texture2D>,
    upload_default: Option<ID3D11Texture2D>,
    mft_out_is_p010: bool,
    mft_default_stride: usize,
    mft_surface_w: u32,
    mft_surface_h: u32,
    mft_provides_samples: bool,
    mft_out_buf_size: u32,
    video_w: u32,
    video_h: u32,
    fps: u32,
    scale_mode: i32,
    top_inset: i32,
    backbuf_w: u32,
    backbuf_h: u32,
    // MUST remain the LAST field so all MF COM objects (mft, dxgi_mgr) drop BEFORE MFShutdown()!
    _mf_guard: MfSessionGuard,
}

unsafe impl Send for D3d11MfDecoder {}
unsafe impl Sync for D3d11MfDecoder {}

impl D3d11MfDecoder {
    pub fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self, String> {
        unsafe {
            let mf_guard = MfSessionGuard::start();

            let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut dev = None;
            let mut ctx = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
            .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
            let device = dev.ok_or("no D3D11 device")?;
            let _ctx = ctx.ok_or("no D3D11 context")?;
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }

            let dxgi_dev: IDXGIDevice = device.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;
            let adapter = dxgi_dev.GetAdapter().map_err(|e| format!("GetAdapter: {e}"))?;
            let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory2 =
                adapter.GetParent().map_err(|e| format!("IDXGIFactory2: {e}"))?;

            let bw = width.max(64);
            let bh = height.max(64);
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: bw,
                Height: bh,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let swapchain = factory
                .CreateSwapChainForHwnd(&device, hwnd, &desc, None, None)
                .map_err(|e| format!("CreateSwapChainForHwnd: {e}"))?;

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
                swapchain,
                mft: None,
                dxgi_mgr,
                vp_enum: None,
                vp: None,
                staging_cpu: None,
                upload_default: None,
                mft_out_is_p010: false,
                mft_default_stride: bw as usize,
                mft_surface_w: bw,
                mft_surface_h: bh,
                mft_provides_samples: true,
                mft_out_buf_size: 0,
                video_w: bw,
                video_h: bh,
                fps: 60,
                scale_mode: 0,
                top_inset: 38,
                backbuf_w: bw,
                backbuf_h: bh,
                _mf_guard: mf_guard,
            })
        }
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

    unsafe fn select_best_output_type(mft: &IMFTransform) -> bool {
        let mut preferred = None;
        let mut fallback = None;
        for idx in 0..16u32 {
            let Ok(mt) = mft.GetOutputAvailableType(0, idx) else {
                break;
            };
            if let Ok(sub) = mt.GetGUID(&MF_MT_SUBTYPE) {
                if sub == MFVideoFormat_NV12 || sub == MFVideoFormat_P010 {
                    preferred = Some(mt);
                    break;
                }
            }
            if fallback.is_none() {
                fallback = Some(mt);
            }
        }
        if let Some(mt) = preferred.or(fallback) {
            return mft.SetOutputType(0, &mt, 0).is_ok();
        }
        false
    }

    unsafe fn refresh_mft_output_info(&mut self, mft: &IMFTransform) {
        self.mft_out_is_p010 = false;
        self.mft_surface_w = self.video_w.max(64);
        self.mft_surface_h = self.video_h.max(64);
        if let Ok(cur_mt) = mft.GetOutputCurrentType(0) {
            if let Ok(sub) = cur_mt.GetGUID(&MF_MT_SUBTYPE) {
                self.mft_out_is_p010 = sub == MFVideoFormat_P010;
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
            let bpp = if self.mft_out_is_p010 { 2usize } else { 1usize };
            let tight = (self.mft_surface_w as usize) * bpp;
            self.mft_default_stride = cur_mt
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .ok()
                .map(|raw| (raw as i32).unsigned_abs() as usize)
                .filter(|&s| s >= tight)
                .unwrap_or(tight);
        } else {
            let bpp = if self.mft_out_is_p010 { 2usize } else { 1usize };
            self.mft_default_stride = (self.mft_surface_w as usize) * bpp;
        }
        let min_bytes = (self.mft_default_stride as u32)
            .saturating_mul(self.mft_surface_h.saturating_mul(3) / 2);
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
            InputWidth: self.video_w.max(64),
            InputHeight: self.video_h.max(64),
            OutputFrameRate: DXGI_RATIONAL {
                Numerator: self.fps.max(1),
                Denominator: 1,
            },
            OutputWidth: self.backbuf_w.max(64),
            OutputHeight: self.backbuf_h.max(64),
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            ..Default::default()
        };
        let vp_enum = self
            .video_dev
            .CreateVideoProcessorEnumerator(&vp_desc)
            .map_err(|e| format!("CreateVideoProcessorEnumerator: {e}"))?;
        let vp = self
            .video_dev
            .CreateVideoProcessor(&vp_enum, 0)
            .map_err(|e| format!("CreateVideoProcessor: {e}"))?;
        // Set BT.709 Full Range (matches COLORSPACE_REC_709 + COLOR_RANGE_FULL in win_ml_bridge.c)
        let cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: (1 << 2) | (2 << 4),
        };
        self.video_ctx.VideoProcessorSetStreamColorSpace(&vp, 0, &cs);
        self.vp_enum = Some(vp_enum);
        self.vp = Some(vp);
        Ok(())
    }

    pub fn configure(&mut self, video_format: i32, w: u32, h: u32, fps: u32) -> Result<(), String> {
        self.mft = None;
        self.video_w = w.max(64);
        self.video_h = h.max(64);
        self.fps = fps.max(1);

        let is_hevc = (video_format & 0x0F00) != 0;
        let subtype: GUID = if is_hevc { MFVideoFormat_HEVC } else { MFVideoFormat_H264 };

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

                let mut out_ok = Self::select_best_output_type(&mft);
                if !out_ok {
                    if let Ok(out_type) = MFCreateMediaType() {
                        let _ = out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
                        let _ = out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12);
                        let _ =
                            out_type.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | (h as u64));
                        out_ok = mft.SetOutputType(0, &out_type, 0).is_ok();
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
            unsafe {
                self.ctx.ClearState();
                self.ctx.Flush();
                if self
                    .swapchain
                    .ResizeBuffers(2, tw, th, DXGI_FORMAT_B8G8R8A8_UNORM, Default::default())
                    .is_ok()
                {
                    self.backbuf_w = tw;
                    self.backbuf_h = th;
                    let _ = self.rebuild_video_processor();
                    Self::clear_swapchain_dark(&self.device, &self.ctx, &self.swapchain);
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
            let _ = self.hwnd;
            Ok(presented)
        }
    }

    unsafe fn upload_cpu_nv12_and_present(&mut self, mb: &IMFMediaBuffer) -> bool {
        let sw = self.mft_surface_w.max(64);
        let sh = self.mft_surface_h.max(64);
        let dxgi_fmt = if self.mft_out_is_p010 {
            DXGI_FORMAT_P010
        } else {
            DXGI_FORMAT_NV12
        };
        let bpp = if self.mft_out_is_p010 { 2usize } else { 1usize };
        let row_bytes = (sw as usize) * bpp;
        let need_rows = (sh as usize) + (sh as usize) / 2;

        // D3D11 VideoProcessorInputView REQUIRES D3D11_USAGE_DEFAULT (rejects USAGE_DYNAMIC).
        // Stage CPU bytes into a USAGE_STAGING texture, CopyResource to USAGE_DEFAULT, then blit.
        if self.staging_cpu.is_none() || self.upload_default.is_none() {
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
            let def_desc = D3D11_TEXTURE2D_DESC {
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
            if self.device.CreateTexture2D(&st_desc, None, Some(&mut st_tex)).is_ok()
                && self.device.CreateTexture2D(&def_desc, None, Some(&mut def_tex)).is_ok()
            {
                self.staging_cpu = st_tex;
                self.upload_default = def_tex;
            }
        }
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
            if let (Ok(dst_res), Ok(src_res)) = (
                default_tex.cast::<ID3D11Resource>(),
                staging.cast::<ID3D11Resource>(),
            ) {
                self.ctx.CopyResource(&dst_res, &src_res);
                return self.blit_and_present(default_tex, 0);
            }
        }
        false
    }

    unsafe fn drain_mft_outputs(&mut self, mft: &IMFTransform) -> bool {
        let mut presented = false;
        for _ in 0..4 {
            let alloc_sample = if !self.mft_provides_samples {
                let sz = self.mft_out_buf_size.max(self.video_w * self.video_h * 3 / 2);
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
                            } else if self.upload_cpu_nv12_and_present(&mb) {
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
                        let _ = Self::select_best_output_type(mft);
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

    unsafe fn blit_and_present(&self, in_tex: &ID3D11Texture2D, subresource_idx: u32) -> bool {
        let (Some(ref vp_enum), Some(ref vp)) = (&self.vp_enum, &self.vp) else {
            return false;
        };
        let Ok(backbuf) = self.swapchain.GetBuffer::<ID3D11Texture2D>(0) else {
            return false;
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
        let Ok(in_res) = in_tex.cast::<ID3D11Resource>() else { return false };
        let Ok(out_res) = backbuf.cast::<ID3D11Resource>() else { return false };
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
                left: (((clip_l - raw_l) as f64) * scale_x).round().clamp(0.0, self.video_w as f64) as i32,
                top: (((clip_t - raw_t) as f64) * scale_y).round().clamp(0.0, self.video_h as f64) as i32,
                right: (((clip_r - raw_l) as f64) * scale_x).round().clamp(1.0, self.video_w as f64) as i32,
                bottom: (((clip_b - raw_t) as f64) * scale_y).round().clamp(1.0, self.video_h as f64) as i32,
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
                return self.swapchain.Present(0, Default::default()).is_ok();
            }
        }
        false
    }
}

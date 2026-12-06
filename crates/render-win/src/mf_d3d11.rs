use crate::state::compute_video_rect;
use std::sync::Mutex;
use windows::core::{Interface, GUID};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Resource, ID3D11Texture2D,
    ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
    ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGISwapChain1, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFMediaBuffer, IMFSample, IMFTransform,
    MFCreateDXGIDeviceManager, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFShutdown, MFStartup, MFTEnumEx, MFT_CATEGORY_VIDEO_DECODER, MFT_ENUM_FLAG_ASYNCMFT,
    MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT,
    MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
    MFT_OUTPUT_DATA_BUFFER, MFT_REGISTER_TYPE_INFO, MFVideoFormat_H264, MFVideoFormat_HEVC,
    MFVideoFormat_NV12, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_VERSION, MFMediaType_Video,
};

pub struct D3d11MfDecoder {
    hwnd: HWND,
    _device: ID3D11Device,
    _ctx: ID3D11DeviceContext,
    video_dev: ID3D11VideoDevice,
    video_ctx: ID3D11VideoContext,
    swapchain: IDXGISwapChain1,
    _dxgi_mgr: IMFDXGIDeviceManager,
    mft: Option<IMFTransform>,
    vp_enum: Option<ID3D11VideoProcessorEnumerator>,
    vp: Option<ID3D11VideoProcessor>,
    video_w: u32,
    video_h: u32,
    scale_mode: i32,
    backbuf_w: u32,
    backbuf_h: u32,
    lock: Mutex<()>,
}

unsafe impl Send for D3d11MfDecoder {}
unsafe impl Sync for D3d11MfDecoder {}

impl D3d11MfDecoder {
    pub fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self, String> {
        unsafe {
            let _ = MFStartup(MF_VERSION, 0);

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

            let dxgi_dev: IDXGIDevice = device.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;
            let adapter = dxgi_dev.GetAdapter().map_err(|e| format!("GetAdapter: {e}"))?;
            let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory2 =
                adapter.GetParent().map_err(|e| format!("IDXGIFactory2: {e}"))?;

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width.max(64),
                Height: height.max(64),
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

            let video_dev: ID3D11VideoDevice = device.cast().map_err(|e| format!("VideoDevice: {e}"))?;
            let video_ctx: ID3D11VideoContext = _ctx.cast().map_err(|e| format!("VideoContext: {e}"))?;

            Ok(Self {
                hwnd,
                _device: device,
                _ctx,
                video_dev,
                video_ctx,
                swapchain,
                _dxgi_mgr: dxgi_mgr,
                mft: None,
                vp_enum: None,
                vp: None,
                video_w: width.max(64),
                video_h: height.max(64),
                scale_mode: 0,
                backbuf_w: width.max(64),
                backbuf_h: height.max(64),
                lock: Mutex::new(()),
            })
        }
    }

    pub fn configure(&mut self, video_format: i32, w: u32, h: u32, fps: u32) -> Result<(), String> {
        let _guard = self.lock.lock().unwrap();
        self.video_w = w.max(64);
        self.video_h = h.max(64);

        let is_hevc = (video_format & 0x0F00) != 0;
        let subtype: GUID = if is_hevc { MFVideoFormat_HEVC } else { MFVideoFormat_H264 };

        unsafe {
            let in_info = MFT_REGISTER_TYPE_INFO {
                guidMajorType: MFMediaType_Video,
                guidSubtype: subtype,
            };
            let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count = 0u32;
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_DECODER,
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
                Some(&in_info),
                None,
                &mut activates,
                &mut count,
            )
            .map_err(|e| format!("MFTEnumEx: {e}"))?;

            if count == 0 || activates.is_null() {
                return Err("no MediaFoundation video decoder found".into());
            }
            let slice = std::slice::from_raw_parts(activates, count as usize);
            let mft: IMFTransform = slice[0]
                .as_ref()
                .ok_or("null MFT activate")?
                .ActivateObject()
                .map_err(|e| format!("ActivateObject: {e}"))?;

            let in_type = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType: {e}"))?;
            let _ = in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
            let _ = in_type.SetGUID(&MF_MT_SUBTYPE, &subtype);
            let _ = in_type.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | (h as u64));
            let _ = in_type.SetUINT64(&MF_MT_FRAME_RATE, ((fps.max(1) as u64) << 32) | 1);
            mft.SetInputType(0, &in_type, 0)
                .map_err(|e| format!("SetInputType: {e}"))?;

            let out_type = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType out: {e}"))?;
            let _ = out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
            let _ = out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12);
            let _ = out_type.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | (h as u64));
            let _ = mft.SetOutputType(0, &out_type, 0);

            let _ = mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
            let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);

            let vp_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: DXGI_RATIONAL { Numerator: fps.max(1), Denominator: 1 },
                InputWidth: self.video_w,
                InputHeight: self.video_h,
                OutputFrameRate: DXGI_RATIONAL { Numerator: fps.max(1), Denominator: 1 },
                OutputWidth: self.backbuf_w,
                OutputHeight: self.backbuf_h,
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

            self.mft = Some(mft);
            self.vp_enum = Some(vp_enum);
            self.vp = Some(vp);
        }
        Ok(())
    }

    pub fn resize(&mut self, w: u32, h: u32, scale_mode: i32) {
        let _guard = self.lock.lock().unwrap();
        self.scale_mode = scale_mode;
        let tw = w.max(64);
        let th = h.max(64);
        if tw != self.backbuf_w || th != self.backbuf_h {
            self.backbuf_w = tw;
            self.backbuf_h = th;
            unsafe {
                let _ = self
                    .swapchain
                    .ResizeBuffers(2, tw, th, DXGI_FORMAT_B8G8R8A8_UNORM, Default::default());
            }
        }
    }

    pub fn submit_annexb(&mut self, data: &[u8], pts_us: u64) -> Result<bool, String> {
        let _guard = self.lock.lock().unwrap();
        let Some(ref mft) = self.mft else {
            return Ok(false);
        };
        unsafe {
            let buf: IMFMediaBuffer =
                MFCreateMemoryBuffer(data.len() as u32).map_err(|e| format!("MFCreateMemoryBuffer: {e}"))?;
            let mut ptr = std::ptr::null_mut();
            buf.Lock(&mut ptr, None, None)
                .map_err(|e| format!("Lock buf: {e}"))?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            let _ = buf.Unlock();
            let _ = buf.SetCurrentLength(data.len() as u32);

            let sample: IMFSample = MFCreateSample().map_err(|e| format!("MFCreateSample: {e}"))?;
            let _ = sample.AddBuffer(&buf);
            let _ = sample.SetSampleTime((pts_us * 10) as i64);

            if mft.ProcessInput(0, &sample, 0).is_err() {
                return Ok(false);
            }

            let out_sample = MFCreateSample().ok();
            let mut out_buf = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: std::mem::ManuallyDrop::new(out_sample),
                dwStatus: 0,
                pEvents: std::mem::ManuallyDrop::new(None),
            }];
            let mut status = 0u32;
            if mft.ProcessOutput(0, &mut out_buf, &mut status).is_ok() {
                if let Some(decoded) = out_buf[0].pSample.as_ref() {
                    if let Ok(mb) = decoded.GetBufferByIndex(0) {
                        if let Ok(dxgi_buf) = mb.cast::<IMFDXGIBuffer>() {
                            let mut tex: Option<ID3D11Texture2D> = None;
                            if dxgi_buf.GetResource(&ID3D11Texture2D::IID, &mut tex as *mut _ as *mut _).is_ok() {
                                if let Some(in_tex) = tex {
                                    self.blit_and_present(&in_tex);
                                    return Ok(true);
                                }
                            }
                        }
                    }
                }
            }
            let _ = DXGI_FORMAT_NV12;
            let _ = self.hwnd;
        }
        Ok(false)
    }

    unsafe fn blit_and_present(&self, in_tex: &ID3D11Texture2D) {
        let (Some(ref vp_enum), Some(ref vp)) = (&self.vp_enum, &self.vp) else {
            return;
        };
        let Ok(backbuf) = self.swapchain.GetBuffer::<ID3D11Texture2D>(0) else {
            return;
        };
        let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let mut iv: Option<ID3D11VideoProcessorInputView> = None;
        let mut ov: Option<ID3D11VideoProcessorOutputView> = None;
        let _ = self.video_dev.CreateVideoProcessorInputView(
            &in_tex.cast::<ID3D11Resource>().unwrap(),
            vp_enum,
            &in_desc,
            Some(&mut iv),
        );
        let _ = self.video_dev.CreateVideoProcessorOutputView(
            &backbuf.cast::<ID3D11Resource>().unwrap(),
            vp_enum,
            &out_desc,
            Some(&mut ov),
        );
        if let (Some(iv), Some(ov)) = (iv, ov) {
            let rect = compute_video_rect(
                self.backbuf_w as i32,
                self.backbuf_h as i32,
                self.video_w,
                self.video_h,
                self.scale_mode,
            );
            let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(Some(iv)),
                ..Default::default()
            }];
            let _ = rect;
            let _ = self.video_ctx.VideoProcessorBlt(vp, &ov, 0, &streams);
            std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
            let _ = self.swapchain.Present(0, Default::default());
        }
    }
}

impl Drop for D3d11MfDecoder {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

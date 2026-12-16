//! These handles are confined to the winit event-loop thread. A frame retains
//! its decoder surface, descriptors and AVFrame until drawing has completed.
use super::{Format, Unit};
use std::ffi::c_void;
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::Window;
type Ptr = *mut c_void;

#[repr(C)]
#[derive(Default)]
pub(crate) struct Frame {
    owner: Ptr,
    width: i32,
    height: i32,
    pts: i64,
    full_range: i32,
    planes: i32,
    fourcc: u32,
    fd: [i32; 4],
    offset: [u32; 4],
    pitch: [u32; 4],
    modifier: [u64; 4],
}
impl Drop for Frame {
    fn drop(&mut self) {
        unsafe { fd_frame_release(self) }
    }
}
extern "C" {
    fn fd_decoder_open(hevc: i32, cuda: i32) -> Ptr;
    fn fd_decoder_close(decoder: Ptr);
    fn fd_decoder_send(decoder: Ptr, data: *const u8, size: i32, pts: i64) -> i32;
    fn fd_decoder_receive(decoder: Ptr, out: *mut Frame) -> i32;
    fn fd_frame_release(frame: *mut Frame);
    fn fd_decoder_caps_with_import(
        cuda: i32,
        accept: unsafe extern "C" fn(Ptr, *const Frame) -> i32,
        opaque: Ptr,
    ) -> u32;
    fn fd_present_open(display: Ptr, window: usize, wayland: i32, width: i32, height: i32) -> Ptr;
    fn fd_present_accept(p: Ptr, frame: *const Frame) -> i32;
    fn fd_present_draw(
        p: Ptr,
        frame: *const Frame,
        width: i32,
        height: i32,
        bar: i32,
        read_only: i32,
        full: i32,
    ) -> i32;
    fn fd_present_close(p: Ptr);
}

pub struct Presenter(Ptr);
impl Presenter {
    // The owning View drops Presenter before Window.
    pub fn open(w: &Window) -> Result<Self, String> {
        let (display, window, wayland) = match (
            w.display_handle().map_err(|e| e.to_string())?.as_raw(),
            w.window_handle().map_err(|e| e.to_string())?.as_raw(),
        ) {
            (RawDisplayHandle::Xlib(d), RawWindowHandle::Xlib(h)) => (
                d.display.ok_or("Missing X11 display")?.as_ptr(),
                h.window as usize,
                0,
            ),
            (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(h)) => {
                (d.display.as_ptr(), h.surface.as_ptr() as usize, 1)
            }
            _ => return Err("Expected Xlib or Wayland native window".into()),
        };
        let size = w.inner_size();
        let p = unsafe {
            fd_present_open(
                display,
                window,
                wayland,
                size.width.max(1) as i32,
                size.height.max(1) as i32,
            )
        };
        if p.is_null() {
            Err("Could not create native EGL surface".into())
        } else {
            Ok(Self(p))
        }
    }
    pub fn caps(&self, cuda: bool) -> u32 {
        unsafe { fd_decoder_caps_with_import(cuda.into(), fd_present_accept, self.0) }
    }
    pub fn draw(
        &mut self,
        frame: Option<&Frame>,
        size: (u32, u32),
        bar: i32,
        read_only: bool,
        full: bool,
    ) -> Result<(), String> {
        let ptr = frame.map_or(std::ptr::null(), std::ptr::from_ref);
        let rc = unsafe {
            fd_present_draw(
                self.0,
                ptr,
                size.0 as i32,
                size.1 as i32,
                bar,
                read_only.into(),
                full.into(),
            )
        };
        if rc != 0 {
            Err(format!("EGL import or presentation failed ({rc})"))
        } else {
            Ok(())
        }
    }
}
impl Drop for Presenter {
    fn drop(&mut self) {
        unsafe { fd_present_close(self.0) }
    }
}
pub struct Decoder(Ptr);
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { fd_decoder_close(self.0) }
    }
}
impl Decoder {
    pub fn open(fmt: Format, prefer_cuda: bool) -> Result<Self, String> {
        if fmt.width == 0
            || fmt.height == 0
            || (!fmt.hevc && (fmt.chroma444 || fmt.ten_bit))
            || (fmt.chroma444 && !fmt.ten_bit)
        {
            return Err("Unsupported Linux stream format".into());
        }
        let d = unsafe { fd_decoder_open(fmt.hevc.into(), prefer_cuda.into()) };
        if d.is_null() {
            Err("No suitable zero-copy hardware decoder".into())
        } else {
            Ok(Self(d))
        }
    }
    // Drain *all* available outputs before retrying EAGAIN. Only the newest
    // is displayed, but reference frames are never skipped at the decoder.
    fn drain(&mut self, latest: &mut Option<Frame>) -> Result<bool, String> {
        let mut output = false;
        loop {
            let mut frame = Frame::default();
            match unsafe { fd_decoder_receive(self.0, &mut frame) } {
                0 => return Ok(output),
                1 => {
                    *latest = Some(frame);
                    output = true;
                }
                code => return Err(format!("No usable DRM PRIME output ({code})")),
            }
        }
    }
    pub fn decode(&mut self, unit: Unit, latest: &mut Option<Frame>) -> Result<(), String> {
        let send = || unsafe {
            fd_decoder_send(self.0, unit.data.as_ptr(), unit.data.len() as i32, unit.pts)
        };
        let mut result = send();
        if result == 1 && self.drain(latest)? {
            result = unsafe {
                fd_decoder_send(self.0, unit.data.as_ptr(), unit.data.len() as i32, unit.pts)
            };
        }
        if result != 0 {
            return Err(format!("Decoder rejected access unit ({result})"));
        }
        self.drain(latest)?;
        Ok(())
    }
}

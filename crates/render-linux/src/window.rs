use super::*;
use native::{Decoder, Frame, Presenter};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    platform::scancode::PhysicalKeyExtScancode,
    window::{CursorGrabMode, Fullscreen, Window, WindowId, WindowLevel},
};

enum Message {
    Open(u64, String, Arc<Shared>),
    Wake(u64),
}

/// Construct once on the Linux main thread. Controls and compressed media
/// can come from any worker thread, including Core receive callbacks.
pub struct LinuxRuntime(EventLoop<Message>);
#[derive(Clone)]
pub struct LinuxWindows(EventLoopProxy<Message>);
impl LinuxRuntime {
    pub fn new() -> Result<(Self, LinuxWindows), String> {
        let event_loop = EventLoop::<Message>::with_user_event()
            .build()
            .map_err(|e| e.to_string())?;
        let windows = LinuxWindows(event_loop.create_proxy());
        Ok((Self(event_loop), windows))
    }
    pub fn run(self) -> Result<(), String> {
        let mut app = App::default();
        self.0.run_app(&mut app).map_err(|e| e.to_string())?;
        app.error.map_or(Ok(()), Err)
    }
}
impl LinuxWindows {
    pub fn open(&self, title: &str, host: OsKind) -> Result<LinuxStreamHandle, String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let proxy = self.0.clone();
        let shared = Arc::new(Shared {
            state: Mutex::new(State::new(host)),
            wake: Arc::new(move || {
                let _ = proxy.send_event(Message::Wake(id));
            }),
        });
        self.0
            .send_event(Message::Open(id, title.into(), shared.clone()))
            .map_err(|_| "Linux window loop closed")?;
        Ok(LinuxStreamHandle(shared))
    }
    pub fn open_aux(
        &self,
        title: &str,
        host: OsKind,
        spec: &fastdesk_core_proto::control::StreamSpec,
        input: InputCallback,
        on_closed: Callback,
    ) -> Result<LinuxAuxStreamHandle, String> {
        use fastdesk_core_proto::wire::VideoCodec;
        let hevc = match spec.codec {
            VideoCodec::H264 => false,
            VideoCodec::Hevc => true,
            _ => return Err("Unsupported Linux codec".into()),
        };
        let h = self.open(title, host)?;
        h.set_on_closed_hook(on_closed);
        h.attach_core_session(
            spec.width,
            spec.height,
            spec.fps,
            hevc,
            spec.chroma444,
            spec.ten_bit,
            input,
        );
        h.set_core_color_full_range(spec.color_full_range);
        Ok(LinuxAuxStreamHandle(h))
    }
}

#[derive(Default)]
struct App {
    views: HashMap<WindowId, View>,
    error: Option<String>,
}
impl App {
    fn finish(&mut self, event_loop: &ActiveEventLoop, id: WindowId, user: bool) {
        if let Some(v) = self.views.remove(&id) {
            v.shared.end(user);
        }
        if self.views.is_empty() {
            event_loop.exit();
        }
    }
    fn fail(&mut self, shared: &Shared, error: String) {
        shared.lock().error = Some(error.clone());
        self.error.get_or_insert(error);
    }
}
impl ApplicationHandler<Message> for App {
    fn resumed(&mut self, _: &ActiveEventLoop) {}
    fn suspended(&mut self, _: &ActiveEventLoop) {
        for view in self.views.values_mut() {
            view.focus(false);
        }
    }
    fn exiting(&mut self, _: &ActiveEventLoop) {
        for (_, v) in self.views.drain() {
            v.shared.end(true);
        }
    }
    fn user_event(&mut self, el: &ActiveEventLoop, event: Message) {
        match event {
            Message::Open(id, title, shared) => {
                if shared.lock().closed {
                    if self.views.is_empty() {
                        el.exit();
                    }
                    return;
                }
                match View::open(el, id, title, shared.clone()) {
                    Ok(view) => {
                        view.window.request_redraw();
                        self.views.insert(view.window.id(), view);
                    }
                    Err(e) => {
                        self.fail(&shared, e);
                        shared.end(true);
                        if self.views.is_empty() {
                            el.exit();
                        }
                    }
                }
            }
            Message::Wake(id) => {
                if let Some(v) = self.views.values_mut().find(|v| v.id == id) {
                    let wid = v.window.id();
                    let closed = v.shared.lock().closed;
                    if closed {
                        self.finish(el, wid, false);
                    } else {
                        v.window.request_redraw();
                    }
                }
            }
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(v) = self.views.get_mut(&id) else {
            return;
        };
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => self.finish(el, id, true),
            WindowEvent::Focused(f) => v.focus(f),
            WindowEvent::Occluded(true) => v.focus(false),
            WindowEvent::Occluded(false) => v.focus(v.window.has_focus()),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                v.reset();
                v.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = v.redraw() {
                    let shared = v.shared.clone();
                    self.fail(&shared, error);
                    self.finish(el, id, true);
                }
            }
            WindowEvent::CursorEntered { .. } => v.shared.lock().telemetry.mouse_inside = true,
            WindowEvent::CursorLeft { .. } => {
                v.shared.lock().telemetry.mouse_inside = false;
                if !v.grabbed {
                    v.reset();
                }
            }
            WindowEvent::CursorMoved { position, .. } => v.motion(position),
            WindowEvent::MouseInput { button, state, .. } => {
                v.button(button, state == ElementState::Pressed)
            }
            WindowEvent::MouseWheel { delta, .. } if !v.over_bar() => {
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * 120., y * 120.),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32, p.y as f32),
                };
                v.send(|_| {
                    vec![CoreInputEvent::MouseScroll {
                        vertical: y as i16,
                        horizontal: x as i16,
                    }]
                });
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                if let Some(scan) = event.physical_key.to_scancode() {
                    v.send(|s| {
                        if event.repeat {
                            s.input.repeat(scan)
                        } else {
                            s.input.key(
                                scan,
                                event.state == ElementState::Pressed,
                                s.telemetry.host_os.unwrap_or(OsKind::Unknown),
                                s.mode,
                            )
                        }
                    });
                }
            }
            _ => {}
        }
    }
    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event {
            if let Some(v) = self.views.values().find(|v| v.focused && v.grabbed) {
                v.send(|_| {
                    vec![CoreInputEvent::MouseMoveRel {
                        dx: x.round() as i16,
                        dy: y.round() as i16,
                    }]
                });
            }
        }
    }
}

// Drop order matters. The frame and GL resources must go before the native window.
struct View {
    latest: Option<Frame>,
    decoder: Option<Decoder>,
    cuda: bool,
    presenter: Presenter,
    window: Window,
    id: u64,
    shared: Arc<Shared>,
    generation: u64,
    focused: bool,
    grabbed: bool,
    cursor: PhysicalPosition<f64>,
    bar: i32,
    top: bool,
}
impl View {
    fn open(
        el: &ActiveEventLoop,
        id: u64,
        title: String,
        shared: Arc<Shared>,
    ) -> Result<Self, String> {
        let window = el
            .create_window(
                Window::default_attributes()
                    .with_title(title)
                    .with_inner_size(LogicalSize::new(1280., 820.))
                    .with_min_inner_size(LogicalSize::new(320., 200.)),
            )
            .map_err(|e| e.to_string())?;
        let presenter = Presenter::open(&window)?;
        // Never merge profiles from two devices. Use the same backend for
        // direct-export probing and playback. NVDEC is opt-in until tested.
        let cuda = std::env::var_os("FASTDESK_LINUX_DECODER").as_deref()
            == Some(std::ffi::OsStr::new("nvdec"));
        let caps = presenter.caps(cuda);
        let focused = window.has_focus();
        let mut view = Self {
            latest: None,
            decoder: None,
            cuda,
            presenter,
            window,
            id,
            shared,
            generation: 0,
            focused,
            grabbed: false,
            cursor: PhysicalPosition::new(-1., -1.),
            bar: 0,
            top: false,
        };
        view.redraw()?;
        view.shared.lock().caps = Some(caps);
        Ok(view)
    }
    fn reset(&self) {
        self.shared.lock().reset();
        self.shared.dispatch();
    }
    fn focus(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            self.reset();
        }
        self.window.request_redraw();
    }
    fn send(&self, f: impl FnOnce(&mut State) -> Vec<CoreInputEvent>) {
        {
            let mut s = self.shared.lock();
            if !self.focused || s.closed || s.telemetry.read_only || s.send.is_none() {
                return;
            }
            let batch = f(&mut s);
            s.enqueue(batch);
        }
        self.shared.dispatch();
    }
    fn over_bar(&self) -> bool {
        !self.grabbed && self.cursor.y >= 0. && self.cursor.y < self.bar as f64
    }
    fn motion(&mut self, p: PhysicalPosition<f64>) {
        let was = self.over_bar();
        self.cursor = p;
        if self.over_bar() {
            if !was {
                self.reset();
            }
            return;
        }
        if self.grabbed {
            return;
        }
        self.send(|s| {
            let t = &s.telemetry;
            pointer(
                p.x,
                p.y,
                self.window.inner_size().into(),
                (t.width, t.height),
            )
            .into_iter()
            .collect()
        });
    }
    fn button(&self, button: MouseButton, down: bool) {
        if self.over_bar() {
            if down && button == MouseButton::Left {
                self.reset();
                let x = self.window.inner_size().width as f64 - self.cursor.x;
                match (x / self.bar as f64).floor() as i32 {
                    0 => self.shared.end(true),
                    1 => self
                        .shared
                        .change_mode(|s| s.telemetry.is_fullscreen = !s.telemetry.is_fullscreen),
                    2 => self
                        .shared
                        .change_mode(|s| s.telemetry.read_only = !s.telemetry.read_only),
                    _ => {
                        let _ = self.window.drag_window();
                    }
                }
            }
            return;
        }
        let n = match button {
            MouseButton::Left => 1,
            MouseButton::Middle => 2,
            MouseButton::Right => 3,
            MouseButton::Back => 4,
            MouseButton::Forward => 5,
            _ => return,
        };
        self.send(|s| s.input.button(n, down));
    }

    fn redraw(&mut self) -> Result<(), String> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let (gen, format, mouse, t) = {
            let s = self.shared.lock();
            if s.closed {
                return Ok(());
            }
            (s.generation, s.format, s.mouse, s.telemetry.clone())
        };
        if t.is_fullscreen != self.window.fullscreen().is_some() {
            self.window
                .set_fullscreen(t.is_fullscreen.then_some(Fullscreen::Borderless(None)));
        }
        if t.always_on_top != self.top {
            self.top = t.always_on_top;
            self.window.set_window_level(if self.top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
        }
        let grab = mouse == MouseMode::LockedRelative && self.focused && !t.read_only;
        if grab != self.grabbed {
            self.reset();
            let r = if grab {
                self.window
                    .set_cursor_grab(CursorGrabMode::Locked)
                    .or_else(|_| self.window.set_cursor_grab(CursorGrabMode::Confined))
            } else {
                self.window.set_cursor_grab(CursorGrabMode::None)
            };
            if r.is_ok() {
                self.grabbed = grab;
            } else if grab {
                self.shared.lock().error = Some("Compositor declined pointer lock".into());
            }
        }
        self.window
            .set_cursor_visible(!self.grabbed && !t.hide_local_cursor);
        self.bar = if t.show_hud {
            (38. * self.window.scale_factor()).round() as i32
        } else {
            0
        };
        if gen != self.generation {
            self.generation = gen;
            self.latest = None;
            self.decoder = None;
        }
        if let Some(fmt) = format {
            for _ in 0..Queue::MAX_FRAMES {
                let unit = {
                    let mut s = self.shared.lock();
                    if s.generation != gen || s.closed {
                        return Ok(());
                    }
                    s.queue.pop()
                };
                let Some(unit) = unit else {
                    break;
                };
                let decoder = match &mut self.decoder {
                    Some(d) => d,
                    None => self.decoder.insert(Decoder::open(fmt, self.cuda)?),
                };
                decoder.decode(unit, &mut self.latest)?;
            }
        }
        self.window.pre_present_notify();
        self.presenter.draw(
            self.latest.as_ref(),
            size.into(),
            self.bar,
            t.read_only,
            t.color_full_range,
        )?;
        let mut s = self.shared.lock();
        if s.generation == gen && !s.closed {
            s.telemetry.active = self.latest.is_some();
        }
        Ok(())
    }
}

use super::*;
use std::ffi::{c_char, CString};

const MAX_WINDOWS: usize = 128;
static DESKTOP_MUTATION: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Copy)]
#[repr(C)]
struct NativeWindow {
    rect: Rect,
    id: [u8; 64],
    title: [u8; 1024],
}

extern "C" {
    fn fd_desktop_active(display_id: *const c_char, display: *mut Rect) -> i32;
    fn fd_desktop_windows(display: *const Rect, windows: *mut NativeWindow, capacity: i32) -> i32;
    fn fd_desktop_raise(display: *const Rect, id: *const c_char) -> i32;
    fn fd_desktop_hit(x: f64, y: f64, rect: *mut Rect, role: *mut u8, role_cap: i32) -> i32;
    fn fd_desktop_selection(
        action: i32,
        has_point: i32,
        x: f64,
        y: f64,
        display: *const Rect,
        rect: *mut Rect,
        text: *mut u8,
        text_cap: i32,
    ) -> i32;
}

fn status(code: i32) -> DesktopResult<i32> {
    match code {
        0.. => Ok(code),
        -1 => Err(DesktopError::DesktopUnavailable),
        -2 => Err(DesktopError::PermissionDenied),
        -3 => Err(DesktopError::Unsupported),
        -4 => Err(DesktopError::NoTarget),
        -5 => Err(DesktopError::ActivationFailed),
        _ => Err(DesktopError::DesktopUnavailable),
    }
}

fn utf8(buffer: &[u8]) -> String {
    let end = buffer
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(buffer.len());
    String::from_utf8_lossy(&buffer[..end]).into_owned()
}

fn display(id: Option<&str>) -> DesktopResult<Rect> {
    let id = id.unwrap_or_default();
    if id.len() > 64 {
        return Err(DesktopError::InvalidRequest);
    }
    let id = CString::new(id).map_err(|_| DesktopError::InvalidRequest)?;
    let mut display = Rect::default();
    status(unsafe { fd_desktop_active(id.as_ptr(), &mut display) })?;
    if display.w <= 0.0 || display.h <= 0.0 {
        return Err(DesktopError::NoTarget);
    }
    Ok(display)
}

fn desktop_point(display: Rect, x: f64, y: f64) -> (f64, f64) {
    (
        display.x + (x * display.w).min(display.w - 1.0),
        display.y + (y * display.h).min(display.h - 1.0),
    )
}

pub(super) fn list_windows(id: Option<&str>) -> DesktopResult<Vec<Window>> {
    let display = display(id)?;
    let mut windows = vec![
        NativeWindow {
            rect: Rect::default(),
            id: [0; 64],
            title: [0; 1024]
        };
        MAX_WINDOWS
    ];
    let n =
        status(unsafe { fd_desktop_windows(&display, windows.as_mut_ptr(), MAX_WINDOWS as i32) })?;
    Ok(windows
        .into_iter()
        .take(n as usize)
        .filter_map(|window| {
            Some(Window {
                id: utf8(&window.id),
                title: utf8(&window.title),
                rect: window.rect.normalize(display)?,
            })
        })
        .collect())
}

pub(super) fn hit_test(id: Option<&str>, x: f64, y: f64) -> DesktopResult<UiHit> {
    let display = display(id)?;
    let (x, y) = desktop_point(display, x, y);
    let mut role = [0; 64];
    let mut rect = Rect::default();
    status(unsafe { fd_desktop_hit(x, y, &mut rect, role.as_mut_ptr(), role.len() as i32) })?;
    Ok(UiHit {
        role: utf8(&role),
        rect: rect.normalize(display).ok_or(DesktopError::NoTarget)?,
    })
}

pub(super) fn activate_window(display_id: Option<&str>, window_id: &str) -> DesktopResult<()> {
    let _guard = DESKTOP_MUTATION
        .try_lock()
        .map_err(|_| DesktopError::Busy)?;
    let display = display(display_id)?;
    let id = CString::new(window_id).map_err(|_| DesktopError::InvalidRequest)?;
    match status(unsafe { fd_desktop_raise(&display, id.as_ptr()) }) {
        Err(DesktopError::NoTarget) => Err(DesktopError::ActivationFailed),
        result => result.map(|_| ()),
    }
}

pub(super) fn selection(
    id: Option<&str>,
    action: SelectionAction,
    point: Option<(f64, f64)>,
) -> DesktopResult<TextSelection> {
    let _lock = DESKTOP_MUTATION
        .try_lock()
        .map_err(|_| DesktopError::Busy)?;
    let display = display(id)?;
    let (x, y) = point
        .map(|(x, y)| desktop_point(display, x, y))
        .unwrap_or_default();
    let mut rect = Rect::default();
    let mut text = vec![0; 16_385];
    status(unsafe {
        fd_desktop_selection(
            action as i32,
            i32::from(point.is_some()),
            x,
            y,
            &display,
            &mut rect,
            text.as_mut_ptr(),
            text.len() as i32,
        )
    })?;
    Ok(TextSelection {
        text: utf8(&text),
        rect: rect.normalize(display).unwrap_or_default(),
    })
}

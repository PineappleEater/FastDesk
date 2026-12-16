use crate::{check_auth, SharedState};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{fmt, sync::Arc};

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod native;

pub(crate) type DesktopResult<T> = Result<T, DesktopError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum DesktopError {
    InvalidRequest,
    NoTarget,
    DesktopUnavailable,
    PermissionDenied,
    Unsupported,
    Busy,
    ActivationFailed,
}

impl fmt::Display for DesktopError {
    fn fmt(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.write_str(match self {
            Self::InvalidRequest => "Invalid desktop coordinates or profile",
            Self::NoTarget => "The display, window, or text target is no longer available",
            Self::DesktopUnavailable => "The interactive desktop is unavailable",
            Self::PermissionDenied => "Desktop accessibility permission is required",
            Self::Unsupported => "This desktop or app does not support the requested operation",
            Self::Busy => "Another desktop operation is in progress",
            Self::ActivationFailed => "The selected window could not be activated",
        })
    }
}

impl IntoResponse for DesktopError {
    fn into_response(self) -> Response {
        let status = match self {
            Self::InvalidRequest => StatusCode::BAD_REQUEST,
            Self::NoTarget => StatusCode::NOT_FOUND,
            Self::DesktopUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::PermissionDenied => StatusCode::FORBIDDEN,
            Self::Unsupported => StatusCode::NOT_IMPLEMENTED,
            Self::Busy => StatusCode::TOO_MANY_REQUESTS,
            Self::ActivationFailed => StatusCode::CONFLICT,
        };
        (status, Json(json!({ "error": self.to_string() }))).into_response()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[repr(C)]
pub(crate) struct Rect {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
}

#[cfg(any(test, target_os = "windows", target_os = "macos"))]
impl Rect {
    fn normalize(self, display: Self) -> Option<Self> {
        let x = ((self.x - display.x) / display.w).clamp(0.0, 1.0);
        let y = ((self.y - display.y) / display.h).clamp(0.0, 1.0);
        let right = ((self.x + self.w - display.x) / display.w).clamp(0.0, 1.0);
        let bottom = ((self.y + self.h - display.y) / display.h).clamp(0.0, 1.0);
        (right > x && bottom > y).then_some(Self {
            x,
            y,
            w: right - x,
            h: bottom - y,
        })
    }
}

#[derive(Serialize)]
pub(crate) struct Window {
    pub(crate) id: String,
    pub(crate) title: String,
    #[serde(flatten)]
    pub(crate) rect: Rect,
}

#[derive(Serialize)]
pub(crate) struct UiHit {
    pub(crate) role: String,
    #[serde(flatten)]
    pub(crate) rect: Rect,
}

#[derive(Serialize)]
struct TextSelection {
    text: String,
    #[serde(flatten)]
    rect: Rect,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[repr(i32)]
#[serde(rename_all = "snake_case")]
enum SelectionAction {
    Word = 0,
    Start,
    End,
    Copy,
    Cut,
    All,
    Clear,
}

#[derive(Deserialize)]
struct DisplayTarget {
    display_id: Option<String>,
}

#[derive(Deserialize)]
struct HitRequest {
    #[serde(flatten)]
    target: DisplayTarget,
    x: f64,
    y: f64,
}

#[derive(Deserialize)]
struct TextRequest {
    #[serde(flatten)]
    target: DisplayTarget,
    action: SelectionAction,
    x: Option<f64>,
    y: Option<f64>,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
enum DisplayMode {
    Native,
    MobileSuper,
    SingleWindow,
}

#[derive(Deserialize)]
struct ProfileRequest {
    #[serde(flatten)]
    target: DisplayTarget,
    mode: DisplayMode,
    viewport_w: u32,
    viewport_h: u32,
    window_id: Option<String>,
    #[serde(default)]
    activate_window: bool,
}

#[derive(Serialize)]
struct ProfileResponse {
    ok: bool,
    mode: DisplayMode,
    width: u32,
    height: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    dpi_percent: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_display_id: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<Window>,
}

fn validate_point(x: f64, y: f64) -> DesktopResult<()> {
    if (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y) {
        Ok(())
    } else {
        Err(DesktopError::InvalidRequest)
    }
}

pub(crate) fn list_windows(display_id: Option<&str>) -> DesktopResult<Vec<Window>> {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    return native::list_windows(display_id);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = display_id;
        Err(DesktopError::Unsupported)
    }
}

pub(crate) fn hit_test(display_id: Option<&str>, x: f64, y: f64) -> DesktopResult<UiHit> {
    validate_point(x, y)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    return native::hit_test(display_id, x, y);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = display_id;
        Err(DesktopError::Unsupported)
    }
}

fn selection(req: TextRequest) -> DesktopResult<TextSelection> {
    let point = match (req.x, req.y) {
        (Some(x), Some(y)) => {
            validate_point(x, y)?;
            Some((x, y))
        }
        (None, None)
            if !matches!(
                req.action,
                SelectionAction::Word | SelectionAction::Start | SelectionAction::End
            ) =>
        {
            None
        }
        _ => return Err(DesktopError::InvalidRequest),
    };
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    return native::selection(req.target.display_id.as_deref(), req.action, point);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (req.target, point);
        Err(DesktopError::Unsupported)
    }
}

// Keep the text as large as possible while preserving 640 logical pixels of width.
fn mobile_super_size(w: u32, h: u32) -> DesktopResult<(u32, u32, u32)> {
    const MAX_DIM: u64 = 3840;
    const MAX_PIXELS: u64 = 3840 * 2160;
    let (w, h) = (u64::from(w), u64::from(h));
    if w == 0 || h == 0 {
        return Err(DesktopError::InvalidRequest);
    }
    for dpi in [225, 200] {
        let min_width = u64::from(640 * dpi / 100);
        let width = min_width.max((480 * w).div_ceil(h)).next_multiple_of(2);
        let height = ((width * h + w) / (2 * w)) * 2;
        if width <= MAX_DIM && height <= MAX_DIM && width * height <= MAX_PIXELS {
            return Ok((width as u32, height as u32, dpi));
        }
    }
    Err(DesktopError::InvalidRequest)
}

fn display_profile(req: ProfileRequest) -> DesktopResult<ProfileResponse> {
    if !(1..=16_384).contains(&req.viewport_w) || !(1..=16_384).contains(&req.viewport_h) {
        return Err(DesktopError::InvalidRequest);
    }
    let (width, height, dpi_percent) = match req.mode {
        DisplayMode::MobileSuper => {
            if !cfg!(target_os = "windows") {
                return Err(DesktopError::Unsupported);
            }
            let (w, h, dpi) = mobile_super_size(req.viewport_w, req.viewport_h)?;
            (w, h, Some(dpi))
        }
        _ => (req.viewport_w, req.viewport_h, None),
    };
    let window = if req.mode == DisplayMode::SingleWindow {
        let id = req
            .window_id
            .as_deref()
            .filter(|s| !s.is_empty() && s.len() <= 64)
            .ok_or(DesktopError::InvalidRequest)?;
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if req.activate_window {
            native::activate_window(req.target.display_id.as_deref(), id)?;
        }
        Some(
            list_windows(req.target.display_id.as_deref())?
                .into_iter()
                .find(|window| window.id == id)
                .ok_or(DesktopError::NoTarget)?,
        )
    } else {
        if req.window_id.is_some() || req.activate_window {
            return Err(DesktopError::InvalidRequest);
        }
        None
    };
    let target_display_id =
        (req.mode == DisplayMode::MobileSuper).then_some("fastdesk:mobile-super");
    Ok(ProfileResponse {
        ok: true,
        mode: req.mode,
        width,
        height,
        dpi_percent,
        target_display_id,
        window,
    })
}

#[derive(Serialize)]
struct WindowsResponse {
    windows: Vec<Window>,
}

async fn run<T: Serialize + Send + 'static>(
    st: &SharedState,
    headers: &HeaderMap,
    op: impl FnOnce() -> DesktopResult<T> + Send + 'static,
) -> Result<Response, Response> {
    check_auth(headers, &st.cfg.trust_token).map_err(IntoResponse::into_response)?;
    if st.host_paused.load(std::sync::atomic::Ordering::Acquire) {
        return Err(DesktopError::DesktopUnavailable.into_response());
    }
    static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let slot = WORKERS
        .try_acquire()
        .map_err(|_| DesktopError::Busy.into_response())?;
    let reply = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        op()
    })
    .await
    .map_err(|_| DesktopError::DesktopUnavailable.into_response())?
    .map_err(IntoResponse::into_response)?;
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(reply)).into_response())
}

pub(super) fn routes() -> Router<Arc<SharedState>> {
    Router::new()
        .route(
            "/v1/windows",
            post(
                |State(st): State<Arc<SharedState>>,
                 headers: HeaderMap,
                 Json(req): Json<DisplayTarget>| async move {
                    run(&st, &headers, move || {
                        list_windows(req.display_id.as_deref())
                            .map(|windows| WindowsResponse { windows })
                    })
                    .await
                },
            ),
        )
        .route(
            "/v1/ui-hit",
            post(
                |State(st): State<Arc<SharedState>>,
                 headers: HeaderMap,
                 Json(req): Json<HitRequest>| async move {
                    run(&st, &headers, move || {
                        hit_test(req.target.display_id.as_deref(), req.x, req.y)
                    })
                    .await
                },
            ),
        )
        .route(
            "/v1/text-selection",
            post(
                |State(st): State<Arc<SharedState>>,
                 headers: HeaderMap,
                 Json(req): Json<TextRequest>| async move {
                    run(&st, &headers, move || selection(req)).await
                },
            ),
        )
        .route(
            "/v1/display-profile",
            post(
                |State(st): State<Arc<SharedState>>,
                 headers: HeaderMap,
                 Json(req): Json<ProfileRequest>| async move {
                    run(&st, &headers, move || display_profile(req)).await
                },
            ),
        )
        .layer(DefaultBodyLimit::max(4096))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_profiles_fit_even_resolutions_and_preserve_a_usable_logical_width() {
        assert_eq!(mobile_super_size(390, 520), Ok((1440, 1920, 225)));
        assert_eq!(mobile_super_size(390, 1150), Ok((1280, 3774, 200)));
        for (vw, vh) in [
            (1200, 2670),
            (393, 960),
            (393, 520),
            (760, 480),
            (390, 1150),
        ] {
            let (w, h, dpi) = mobile_super_size(vw, vh).unwrap();
            assert!(w * 100 / dpi >= 640);
            assert!([200, 225].contains(&dpi));
            assert_eq!(w % 2 + h % 2, 0);
            assert!(w <= 3840 && h <= 3840 && w * h <= 3840 * 2160);
            assert!((f64::from(w) * f64::from(vh) / f64::from(vw) - f64::from(h)).abs() <= 1.0);
        }
        assert_eq!(
            mobile_super_size(10, 1000),
            Err(DesktopError::InvalidRequest)
        );
        assert_eq!(
            mobile_super_size(1000, 10),
            Err(DesktopError::InvalidRequest)
        );
    }

    #[test]
    fn geometry_clips_to_the_requested_monitor_with_negative_origins() {
        let display = Rect {
            x: -200.0,
            y: -100.0,
            w: 200.0,
            h: 100.0,
        };
        let rect = Rect {
            x: -250.0,
            y: -50.0,
            w: 150.0,
            h: 125.0,
        };
        assert_eq!(
            rect.normalize(display),
            Some(Rect {
                x: 0.0,
                y: 0.5,
                w: 0.5,
                h: 0.5
            })
        );
        assert_eq!(
            rect.normalize(Rect {
                x: 100.0,
                ..display
            }),
            None
        );
        assert_eq!(
            validate_point(-0.01, 0.5),
            Err(DesktopError::InvalidRequest)
        );
        assert_eq!(
            validate_point(f64::NAN, 0.5),
            Err(DesktopError::InvalidRequest)
        );
    }
}

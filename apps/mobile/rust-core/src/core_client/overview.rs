//! Read-only auxiliary video for the monitor overview. The existing primary
//! connection owns its lifetime, input, audio, display mode and clipboard.
use super::*;
use crate::stream_engine::{EncodedVideoFrame, VideoParserState};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use zeroize::Zeroizing;

struct Feed {
    display: String,
    frames: Arc<Mutex<Receiver<EncodedVideoFrame>>>,
    refresh: Arc<tokio::sync::Notify>,
    _stop: oneshot::Sender<()>,
}

pub(super) struct MonitorFeeds {
    auth: Zeroizing<[u8; 32]>,
    os: OsKind,
    target: Target,
    feeds: Mutex<HashMap<u64, Feed>>,
}

impl MonitorFeeds {
    pub(super) fn new(auth: [u8; 32], os: OsKind, target: Target) -> Self {
        Self {
            auth: Zeroizing::new(auth),
            os,
            target,
            feeds: Mutex::new(HashMap::new()),
        }
    }

    /// Whether other monitors are on show. They live on the connection of the session.
    pub(super) fn busy(&self) -> bool {
        !self.feeds.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    pub(super) fn stop_all(&self) {
        self.feeds.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

fn overview_dimensions(width: u32, height: u32) -> (u32, u32) {
    let w = width.max(320);
    let h = height.max(240);
    let (max_w, max_h) = if w >= h { (1600u32, 1000u32) } else { (1000u32, 1600u32) };
    if w <= max_w && h <= max_h {
        return ((w & !1).max(320), (h & !1).max(240));
    }
    let scale = (max_w as f64 / w as f64).min(max_h as f64 / h as f64);
    let out_w = ((w as f64 * scale).floor() as u32 & !1).max(320);
    let out_h = ((h as f64 * scale).floor() as u32 & !1).max(240);
    (out_w, out_h)
}

pub(crate) fn open(generation: u64, id: &str, wire: u8) -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let Ok(h) = active_handle() else { return 0 };
    if generation == 0 || h.session_gen != generation || id.is_empty() {
        return 0;
    }
    let ds = core_get_displays();
    let Some(target) = ds.displays.iter().find(|d| d.enabled && d.id == id) else {
        return 0;
    };
    if !ds.active || id == ds.active_display_id {
        return 0;
    }
    let is_lan = h.health.lock().map(|g| g.lan).unwrap_or(false)
        || classify_connection_path(h.session.connection()).0 == "lan";
    let overview_bitrate_kbps = if is_lan {
        8_000
    } else if h.road.direct {
        5_000
    } else {
        2_500
    };
    let (ov_w, ov_h) = overview_dimensions(target.width, target.height);
    let active_direct = if h.road.direct {
        lines::selected_direct_addr(h.session.connection())
    } else {
        None
    };
    let spec = StreamSpec {
        width: ov_w,
        height: ov_h,
        fps: 30,
        bitrate_kbps: overview_bitrate_kbps,
        codec: VideoCodec::H264,
        chroma444: false,
        ten_bit: false,
        display_mode: DisplayMode::Physical,
        virtual_display: false,
        privacy_screen: false,
        target_display_id: Some(id.to_owned()),
        secondary_display: true,
        ..StreamSpec::default()
    };
    let mut feeds = h.overview.feeds.lock().unwrap_or_else(|e| e.into_inner());
    if h.closed.load(Ordering::Acquire) || feeds.values().any(|f| f.display == id) {
        return 0;
    }
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    let (send, frames) = sync_channel(4);
    let (stop, mut stopped) = oneshot::channel();
    let refresh = Arc::new(tokio::sync::Notify::new());
    feeds.insert(
        token,
        Feed {
            display: id.to_owned(),
            frames: Arc::new(Mutex::new(frames)),
            refresh: refresh.clone(),
            _stop: stop,
        },
    );
    drop(feeds);
    let wanted = id.to_owned();
    let road = Arc::clone(&h.road);
    let target = h.overview.target.clone();
    let key = h.overview.auth.clone();
    let os = h.overview.os;
    crate::shared_runtime().spawn(async move {
        let connect = async {
            let route = if let Some(addr) = active_direct {
                let mut pinned = target.clone();
                pinned.direct = vec![addr];
                match lines::again(&road, &pinned, CORE_ALPN).await {
                    Ok(r) => r,
                    Err(_) => lines::again(&road, &target, CORE_ALPN).await.ok()?,
                }
            } else {
                lines::again(&road, &target, CORE_ALPN).await.ok()?
            };
            let conn = route.conn;
            let pair = CoreClientSession::attach(
                0,
                conn.clone(),
                *road.endpoint.id().as_bytes(),
                *key,
                "FastDesk Mobile".into(),
                os,
                spec,
                None,
                false,
                None,
                None,
            )
            .await;
            if pair.is_err() {
                conn.close(0u32.into(), b"monitor unavailable");
            }
            pair.ok()
        };
        let (session, mut streams) = tokio::select! {
            _ = &mut stopped => return,
            result = tokio::time::timeout(Duration::from_secs(12), connect) => {
                let Ok(Some(pair)) = result else { return };
                pair
            }
        };
        let hello = &session.server_hello;
        let negotiated = &hello.negotiated;
        if negotiated.secondary_display
            && negotiated.target_display_id.as_deref() == Some(wanted.as_str())
            && hello.active_display_id == wanted
            && active_handle().is_ok_and(|current| current.session_gen == generation)
        {
            tokio::select! {
                _ = &mut stopped => {},
                _ = pump(&session, &mut streams, &send, wire, refresh) => {},
            }
        }
        session.close(false).await;
    });
    token
}

async fn pump(
    session: &CoreClientSession,
    streams: &mut CoreClientStreams,
    send: &SyncSender<EncodedVideoFrame>,
    wire: u8,
    refresh: Arc<tokio::sync::Notify>,
) {
    let spec = &session.server_hello.negotiated;
    let mut parser =
        VideoParserState::for_monitor(spec.width, spec.height, spec.codec == VideoCodec::Hevc);
    let mut wait_idr = true;
    loop {
        let frame = tokio::select! {
            packet = streams.video_rx.recv() => match packet { Some(f) => f, None => break },
            message = streams.control_rx.recv() => match message {
                None | Some(ControlMessage::Disconnect { .. }) => break,
                _ => continue,
            },
            _ = refresh.notified() => {
                session.request_idr_throttled("overview_refresh");
                continue;
            }
        };
        let key = frame.meta.is_keyframe();
        if wait_idr && !key {
            continue;
        }
        let units = stream_engine::process_decode_unit_inner(
            &mut parser,
            &frame.payload,
            key,
            u64::from(frame.meta.capture_ts_us),
            wire,
        );
        let Ok((config, picture)) = units else {
            session.request_idr_throttled("overview_config");
            continue;
        };
        if key && picture.is_some() {
            wait_idr = false;
        }
        for unit in config.into_iter().chain(picture) {
            if send.try_send(unit).is_err() {
                wait_idr = true;
                parser = VideoParserState::for_monitor(
                    spec.width,
                    spec.height,
                    spec.codec == VideoCodec::Hevc,
                );
                session.request_idr_throttled("overview_backpressure");
                break;
            }
        }
    }
}

pub(crate) fn poll(token: u64) -> Option<EncodedVideoFrame> {
    let h = active_handle().ok()?;
    let frames = h.overview.feeds.lock().ok()?.get(&token)?.frames.clone();
    let rx = frames.lock().ok()?;
    rx.recv_timeout(Duration::from_millis(32)).ok()
}

pub(crate) fn refresh(token: u64) {
    if let Ok(h) = active_handle() {
        if let Some(feed) = h
            .overview
            .feeds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&token)
        {
            feed.refresh.notify_one();
        }
    }
}

pub(crate) fn close(token: u64) {
    if let Ok(h) = active_handle() {
        h.overview
            .feeds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&token);
    }
}

#[cfg(test)]
mod tests {
    use super::overview_dimensions;

    #[test]
    fn overview_dimensions_caps_large_displays_and_preserves_aspect() {
        assert_eq!(overview_dimensions(3840, 2160), (1600, 900));
        let (rw, rh) = overview_dimensions(3024, 1964);
        assert!(rw <= 1600 && rh <= 1000 && rw % 2 == 0 && rh % 2 == 0);
        let ratio_in = 3024.0 / 1964.0;
        let ratio_out = rw as f64 / rh as f64;
        assert!((ratio_in - ratio_out).abs() < 0.01);

        let (pw, ph) = overview_dimensions(1440, 2560);
        assert!(pw <= 1000 && ph <= 1600 && pw % 2 == 0 && ph % 2 == 0);
        assert!((1440.0 / 2560.0 - pw as f64 / ph as f64).abs() < 0.01);

        assert_eq!(overview_dimensions(1280, 720), (1280, 720));
    }
}

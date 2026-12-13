//! WebSocket relay transport with a separate iroh payload meter per admitted client.

use std::{
    future::Future,
    io,
    net::IpAddr,
    num::NonZeroU32,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    task::{ready, Context, Poll},
    time::Duration,
};

use axum::{
    extract::{
        connect_info::Connected,
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, FromRequestParts, Request, State,
    },
    http::{header, request::Parts, HeaderMap, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    serve::{IncomingStream, Listener},
    Json, Router,
};
use bytes::Bytes;
use iroh_base::RelayUrl;
use iroh_relay::{
    defaults::DEFAULT_KEY_CACHE_CAPACITY,
    http::{ProtocolVersion, CLIENT_AUTH_HEADER, RELAY_PROBE_RELATIVE_PATH, RELAY_RELATIVE_PATH},
    protos::{handshake, streams::StreamError},
    server::{
        client::Config,
        clients::Clients,
        streams::{Bucket, RelayedStream},
        ClientRequest, DynAccessControl, Metrics, RelayUrls,
    },
    ExportKeyingMaterial, KeyCache,
};
use n0_error::AnyError;
use n0_future::{Sink, Stream};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{futures::OwnedNotified, mpsc, oneshot, Notify, OwnedSemaphorePermit, Semaphore},
    task::{JoinHandle, JoinSet},
    time::{sleep, sleep_until, timeout_at, Instant, Sleep},
};

use crate::{
    usage::{ConnReservation, ConnectionGuard, ReserveError},
    InviteRelayAccess, ServerState,
};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const HTTP_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);
const RX_REFILL: Duration = Duration::from_millis(100);
// Match the relay protocol's frame limit, including batched datagrams.
const MAX_FRAME_SIZE: usize = 1024 * 1024;
const MAX_PENDING_HANDSHAKES: usize = 256;
const AUTH_TOKEN_QUERY_PARAM: &str = "token";

pub(super) struct MeteredPaths {
    advertised_relay: String,
    advertised_probe: String,
    advertised_204: String,
    urls: RelayUrls,
}

pub(super) fn validate_metered_config(
    bind_ip: IpAddr,
    url: &RelayUrl,
    has_public_url: bool,
    invites_empty: bool,
    max_conns_per_invite: usize,
) -> Result<MeteredPaths, String> {
    if invites_empty {
        return Err("metered relay requires configured invitation codes".into());
    }
    if max_conns_per_invite == 0 {
        return Err("metered relay requires max_conns_per_invite >= 1".into());
    }
    let host = url.host_str().unwrap_or_default();
    let wildcard_host = host.contains('*')
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|addr| addr.is_unspecified());
    if host.is_empty() || wildcard_host || (bind_ip.is_unspecified() && !has_public_url) {
        return Err("metered relay requires public_relay_url with a reachable host address for a wildcard bind or URL".into());
    }
    if url.path().contains(['{', '}']) {
        return Err("metered relay URL path must not contain route braces".into());
    }
    let advertised_path = |relative| {
        url.join(relative)
            .map(|joined| joined.path().to_owned())
            .map_err(|err| format!("metered relay URL: {err}"))
    };
    let advertised_relay = advertised_path(RELAY_RELATIVE_PATH)?;
    let advertised_probe = advertised_path(RELAY_PROBE_RELATIVE_PATH)?;
    // Match crates/p2p/src/tunnel.rs: `{base}/generate_204` where `base` trims trailing '/'.
    let prefix = url.path().trim_end_matches('/');
    let advertised_204 = format!("{prefix}/generate_204");
    let urls = RelayUrls::new([url.clone()]).map_err(|err| format!("metered relay URL: {err}"))?;
    Ok(MeteredPaths {
        advertised_relay,
        advertised_probe,
        advertised_204,
        urls,
    })
}

pub(super) struct MeteredRelay {
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

impl MeteredRelay {
    pub(super) fn start(
        listener: std::net::TcpListener,
        paths: MeteredPaths,
        state: ServerState,
    ) -> Result<Self, String> {
        listener
            .set_nonblocking(true)
            .map_err(|err| err.to_string())?;
        let force_closed = Arc::new(AtomicBool::new(false));
        let force_close_notify = Arc::new(Notify::new());
        let listener = RateLimitedListener {
            listener: TcpListener::from_std(listener).map_err(|err| err.to_string())?,
            bytes_per_second: NonZeroU32::new(
                (u64::from(state.settings.relay_client_max_mbps) * 125_000).min(u64::from(u32::MAX))
                    as u32,
            ),
            force_closed: force_closed.clone(),
            force_close_notify: force_close_notify.clone(),
        };
        let relay = Arc::new(RelayState {
            access: Arc::new(InviteRelayAccess {
                state: state.clone(),
            }),
            state: state.clone(),
            urls: paths.urls,
            key_cache: KeyCache::new(DEFAULT_KEY_CACHE_CAPACITY),
            clients: Clients::default(),
        });
        let (upgrades, incoming) = mpsc::channel(MAX_PENDING_HANDSHAKES);
        let upgrade_state = UpgradeState {
            upgrades,
            handshake_permits: Arc::new(Semaphore::new(MAX_PENDING_HANDSHAKES)),
            state,
        };
        let relay_path = format!("/{RELAY_RELATIVE_PATH}");
        let probe_path = format!("/{RELAY_PROBE_RELATIVE_PATH}");
        let captive_probe_path = "/generate_204";
        let mut routes = Router::new()
            .without_v07_checks()
            .route(&relay_path, get(upgrade))
            .route(&probe_path, get(relay_probe))
            .route("/healthz", get(|| async {
                Json(serde_json::json!({"status": "ok", "version": env!("CARGO_PKG_VERSION"), "git_hash": "unknown"}))
            }))
            .route("/", get(relay_index))
            .route("/index.html", get(relay_index))
            .route("/robots.txt", get(|| async { "User-agent: *\nDisallow: /\n" }))
            .route(captive_probe_path, get(captive_portal_probe));
        // Reverse proxies may forward the advertised prefix or strip it.
        if paths.advertised_relay != relay_path {
            routes = routes.route(&paths.advertised_relay, get(upgrade));
        }
        if paths.advertised_probe != probe_path {
            routes = routes.route(&paths.advertised_probe, get(relay_probe));
        }
        if paths.advertised_204 != captive_probe_path {
            routes = routes.route(&paths.advertised_204, get(captive_portal_probe));
        }
        let routes = routes.with_state(upgrade_state);
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(run(
            listener,
            routes,
            relay,
            incoming,
            stopped,
            force_closed,
            force_close_notify,
        ));
        Ok(Self {
            stop: Some(stop),
            task,
        })
    }

    pub(super) async fn shutdown(mut self) {
        drop(self.stop.take());
        let _ = (&mut self.task).await;
    }
}

impl Drop for MeteredRelay {
    fn drop(&mut self) {
        drop(self.stop.take());
    }
}

#[derive(Clone)]
struct UpgradeState {
    upgrades: mpsc::Sender<Upgrade>,
    handshake_permits: Arc<Semaphore>,
    state: ServerState,
}

struct RelayState {
    access: Arc<dyn DynAccessControl>,
    state: ServerState,
    urls: RelayUrls,
    key_cache: KeyCache,
    clients: Clients,
}

struct Upgrade {
    socket: WebSocket,
    request: Parts,
    version: ProtocolVersion,
    deadline: Instant,
    reservation: Option<ConnReservation>,
    _handshake_permit: OwnedSemaphorePermit,
}

async fn run(
    listener: RateLimitedListener,
    routes: Router,
    relay: Arc<RelayState>,
    mut incoming: mpsc::Receiver<Upgrade>,
    mut stopped: oneshot::Receiver<()>,
    force_closed: Arc<AtomicBool>,
    force_close_notify: Arc<Notify>,
) {
    let (stop_http, http_stopped) = oneshot::channel::<()>();
    let mut http = tokio::spawn(async move {
        axum::serve(
            listener,
            routes.into_make_service_with_connect_info::<HttpDeadline>(),
        )
        .with_graceful_shutdown(async {
            let _ = http_stopped.await;
        })
        .await
    });
    let mut handshakes = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = &mut stopped => break,
            Some(_) = handshakes.join_next() => {},
            Some(upgrade) = incoming.recv() => {
                let relay = relay.clone();
                handshakes.spawn(async move {
                    let result = timeout_at(upgrade.deadline, admit(upgrade, relay)).await;
                    if !matches!(result, Ok(Ok(()))) {
                        tracing::debug!("metered relay connection did not complete admission");
                    }
                });
            }
        }
    }
    drop(incoming);
    let _ = stop_http.send(());
    handshakes.shutdown().await;
    relay.clients.shutdown().await;
    if tokio::time::timeout(HTTP_SHUTDOWN_TIMEOUT, &mut http)
        .await
        .is_err()
    {
        tracing::warn!(
            timeout_secs = HTTP_SHUTDOWN_TIMEOUT.as_secs(),
            "timed out draining metered relay HTTP connections; aborting stragglers"
        );
        force_closed.store(true, Ordering::Release);
        force_close_notify.notify_waiters();
        http.abort();
    }
}

async fn relay_index() -> Html<&'static str> {
    Html("<!doctype html><title>FastDesk Relay</title><h1>FastDesk Relay</h1>")
}

async fn relay_probe() -> impl IntoResponse {
    [(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")]
}

async fn captive_portal_probe(headers: HeaderMap) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    let challenge = headers
        .get("x-iroh-challenge")
        .and_then(|value| value.to_str().ok());
    if let Some(challenge) = challenge.filter(|value| {
        !value.is_empty()
            && value.len() < 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
    }) {
        if let Ok(value) = HeaderValue::from_str(&format!("response {challenge}")) {
            response.headers_mut().insert("x-iroh-response", value);
        }
    }
    response
}

fn percent_decode_query_value(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn extract_auth_token(parts: &Parts) -> Option<String> {
    for value in parts.headers.get_all(header::AUTHORIZATION) {
        let value = value.to_str().ok()?;
        if let Some((scheme, token)) = value.split_once(' ') {
            if scheme.eq_ignore_ascii_case("Bearer") {
                return Some(token.trim().to_string()).filter(|s| !s.is_empty());
            }
        }
    }
    let query = parts.uri.query()?;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == AUTH_TOKEN_QUERY_PARAM {
            let decoded = percent_decode_query_value(value);
            let trimmed = decoded.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
            return None;
        }
    }
    None
}

async fn upgrade(
    State(upgrade_state): State<UpgradeState>,
    ConnectInfo(http_deadline): ConnectInfo<HttpDeadline>,
    request: Request,
) -> Response {
    let (mut request, _) = request.into_parts();
    let mut ws = match WebSocketUpgrade::from_request_parts(&mut request, &()).await {
        Ok(ws) => ws,
        Err(rejection) => return rejection.into_response(),
    };
    let version = ws
        .requested_protocols()
        .filter_map(|offered| ProtocolVersion::match_from_str(offered.to_str().ok()?))
        .max();
    let Some(version) = version else {
        let supported = ProtocolVersion::ALL
            .iter()
            .map(ProtocolVersion::to_str)
            .collect::<Vec<_>>()
            .join(", ");
        return (
            StatusCode::UPGRADE_REQUIRED,
            [
                (header::UPGRADE, "websocket".to_owned()),
                (header::SEC_WEBSOCKET_PROTOCOL, supported),
            ],
        )
            .into_response();
    };

    // Bound pending handshakes and queued upgrades globally before allocating a WebSocket.
    let Ok(handshake_permit) = upgrade_state.handshake_permits.clone().try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let permit = match upgrade_state.upgrades.clone().try_reserve_owned() {
        Ok(permit) => permit,
        Err(mpsc::error::TrySendError::Full(_)) => {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        Err(mpsc::error::TrySendError::Closed(_)) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };

    // Enforce per-invite concurrent connection limit before upgrading to WebSocket.
    let reservation = match extract_auth_token(&request) {
        Some(token) => match upgrade_state.state.try_reserve_connection(&token) {
            Ok(res) => Some(res),
            Err(ReserveError::LimitReached) => {
                return StatusCode::TOO_MANY_REQUESTS.into_response();
            }
            Err(ReserveError::UnknownInvite) => None,
        },
        None => None,
    };

    ws.set_selected_protocol(version.to_header_value());
    let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    ws.max_message_size(MAX_FRAME_SIZE)
        .max_frame_size(MAX_FRAME_SIZE)
        .on_upgrade(move |socket| async move {
            // Clear the pre-upgrade HTTP deadline only after 101 Switching Protocols
            // completes and control transfers to the upgraded WebSocket stream.
            http_deadline.0.store(true, Ordering::Release);
            permit.send(Upgrade {
                socket,
                request,
                version,
                deadline,
                reservation,
                _handshake_permit: handshake_permit,
            });
        })
}

async fn admit(
    Upgrade {
        socket,
        request,
        version,
        reservation,
        _handshake_permit,
        ..
    }: Upgrade,
    relay: Arc<RelayState>,
) -> Result<(), handshake::Error> {
    let client_auth = request.headers.get(CLIENT_AUTH_HEADER).cloned();
    let mut stream = RelaySocket {
        socket: Box::pin(socket),
        usage: None,
        flush_pong: false,
    };
    let auth = if version >= ProtocolVersion::V3 {
        handshake::serverside_url_bound(&mut stream, client_auth, &relay.urls).await?
    } else {
        // The stock FastDesk relay also accepts these legacy relay versions.
        #[allow(deprecated)]
        handshake::serverside(&mut stream, client_auth).await?
    };
    let request = ClientRequest::new(auth.client_key, version, request);
    let guard = auth
        .authorize_with(&request, &relay.access, &mut stream)
        .await?;
    // InviteRelayAccess requires a known token because start verified the invite list.
    let Some(code) = request.auth_token() else {
        return Ok(());
    };
    let trimmed = code.trim();
    let metrics = Arc::new(Metrics::default());
    let usage_guard = match reservation {
        Some(res) if res.code() == trimmed => res.into_guard(metrics.clone()),
        other => {
            drop(other);
            match relay.state.try_track_connection(trimmed, metrics.clone()) {
                Some(guard) => guard,
                None => return Ok(()),
            }
        }
    };
    stream.usage = Some(usage_guard);
    let stream = RelayedStream::new(stream, relay.key_cache.clone());
    relay
        .clients
        .register(Config::new(guard, stream, version), metrics);
    Ok(())
}

struct RelaySocket {
    socket: Pin<Box<WebSocket>>,
    usage: Option<ConnectionGuard>,
    flush_pong: bool,
}

impl Stream for RelaySocket {
    type Item = Result<Bytes, StreamError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if self.flush_pong {
                let result = ready!(self.socket.as_mut().poll_flush(cx));
                self.flush_pong = false;
                if let Err(error) = result {
                    return Poll::Ready(Some(Err(AnyError::from_std(error))));
                }
            }
            match ready!(self.socket.as_mut().poll_next(cx)) {
                Some(Ok(Message::Binary(data))) => {
                    if self.usage.as_ref().is_some_and(|guard| !guard.allowed()) {
                        return Poll::Ready(None);
                    }
                    if data.is_empty() {
                        return Poll::Ready(Some(Err(AnyError::from("empty relay frame"))));
                    }
                    return Poll::Ready(Some(Ok(data)));
                }
                Some(Ok(Message::Close(_))) | None => return Poll::Ready(None),
                Some(Ok(Message::Ping(_))) => self.flush_pong = true,
                Some(Ok(Message::Pong(_))) => {}
                Some(Ok(Message::Text(_))) => {
                    return Poll::Ready(Some(Err(AnyError::from("expected a binary relay frame"))))
                }
                Some(Err(error)) => return Poll::Ready(Some(Err(AnyError::from_std(error)))),
            }
        }
    }
}

impl Sink<Bytes> for RelaySocket {
    type Error = StreamError;

    fn poll_ready(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.socket
            .as_mut()
            .poll_ready(cx)
            .map_err(AnyError::from_std)
    }

    fn start_send(mut self: Pin<&mut Self>, item: Bytes) -> Result<(), Self::Error> {
        self.socket
            .as_mut()
            .start_send(Message::Binary(item))
            .map_err(AnyError::from_std)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.socket
            .as_mut()
            .poll_flush(cx)
            .map_err(AnyError::from_std)
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.socket
            .as_mut()
            .poll_close(cx)
            .map_err(AnyError::from_std)
    }
}

impl ExportKeyingMaterial for RelaySocket {
    fn export_keying_material<T: AsMut<[u8]>>(
        &self,
        _: T,
        _: &[u8],
        _: Option<&[u8]>,
    ) -> Option<T> {
        // The listener is plain HTTP like the stock FastDesk relay listener.
        None
    }
}

#[derive(Clone, Debug, Default)]
struct HttpDeadline(Arc<AtomicBool>);

impl Connected<IncomingStream<'_, RateLimitedListener>> for HttpDeadline {
    fn connect_info(stream: IncomingStream<'_, RateLimitedListener>) -> Self {
        stream.remote_addr().clone()
    }
}

struct RateLimitedListener {
    listener: TcpListener,
    bytes_per_second: Option<NonZeroU32>,
    force_closed: Arc<AtomicBool>,
    force_close_notify: Arc<Notify>,
}

impl Listener for RateLimitedListener {
    type Io = RateLimitedIo;
    type Addr = HttpDeadline;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        let (socket, _) = Listener::accept(&mut self.listener).await;
        let _ = socket.set_nodelay(true);
        let completed = HttpDeadline::default();
        let bucket = self.bytes_per_second.map(|rate| {
            let rate = i64::from(rate.get());
            Bucket::new(rate / 10, rate, RX_REFILL).expect("positive whole-Mbps relay limit")
        });
        let mut close_wait = Box::pin(self.force_close_notify.clone().notified_owned());
        close_wait.as_mut().enable();
        (
            RateLimitedIo {
                socket,
                bucket,
                refill: None,
                completed: completed.clone(),
                http_timeout: Some(Box::pin(sleep(HANDSHAKE_TIMEOUT))),
                force_closed: self.force_closed.clone(),
                close_wait: Some(close_wait),
            },
            completed,
        )
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.listener.local_addr().map(|_| HttpDeadline::default())
    }
}

/// Apply the stock token bucket before WebSocket parsing so all wire reads are limited.
struct RateLimitedIo {
    socket: TcpStream,
    bucket: Option<Bucket>,
    refill: Option<Pin<Box<Sleep>>>,
    completed: HttpDeadline,
    http_timeout: Option<Pin<Box<Sleep>>>,
    force_closed: Arc<AtomicBool>,
    close_wait: Option<Pin<Box<OwnedNotified>>>,
}

impl RateLimitedIo {
    fn poll_force_closed(&mut self, cx: &mut Context<'_>) -> bool {
        if self.force_closed.load(Ordering::Acquire) {
            self.close_wait = None;
            return true;
        }
        if let Some(wait) = self.close_wait.as_mut() {
            if wait.as_mut().poll(cx).is_ready() {
                self.close_wait = None;
                return true;
            }
        }
        self.force_closed.load(Ordering::Acquire)
    }

    fn check_http_state(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        if self.poll_force_closed(cx) {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        if self.completed.0.load(Ordering::Acquire) {
            self.http_timeout = None;
            return Ok(());
        }
        match self.http_timeout.as_mut() {
            Some(timeout) => {
                if timeout.as_mut().poll(cx).is_ready() {
                    self.http_timeout = None;
                    Err(io::ErrorKind::TimedOut.into())
                } else {
                    Ok(())
                }
            }
            None => Err(io::ErrorKind::TimedOut.into()),
        }
    }
}

impl AsyncRead for RateLimitedIo {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if let Err(err) = self.check_http_state(cx) {
            return Poll::Ready(Err(err));
        }
        if let Some(refill) = &mut self.refill {
            ready!(refill.as_mut().poll(cx));
            self.refill = None;
        }
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.socket).poll_read(cx, buf))?;
        let read = buf.filled().len() - before;
        if read != 0 {
            if let Some(bucket) = &mut self.bucket {
                if let Err(deadline) = bucket.consume(read) {
                    self.refill = Some(Box::pin(sleep_until(deadline)));
                }
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for RateLimitedIo {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if let Err(err) = self.check_http_state(cx) {
            return Poll::Ready(Err(err));
        }
        Pin::new(&mut self.socket).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Err(err) = self.check_http_state(cx) {
            return Poll::Ready(Err(err));
        }
        Pin::new(&mut self.socket).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.poll_force_closed(cx) {
            return Poll::Ready(Err(io::ErrorKind::ConnectionAborted.into()));
        }
        Pin::new(&mut self.socket).poll_shutdown(cx)
    }
}

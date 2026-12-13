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
    sync::{mpsc, oneshot},
    task::{JoinHandle, JoinSet},
    time::{sleep, sleep_until, timeout_at, Instant, Sleep},
};

use crate::{usage::ConnectionGuard, InviteRelayAccess, ServerState};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const RX_REFILL: Duration = Duration::from_millis(100);
// Match the relay protocol's frame limit, including batched datagrams.
const MAX_FRAME_SIZE: usize = 1024 * 1024;

pub(super) struct MeteredRelay {
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

impl MeteredRelay {
    pub(super) fn start(
        listener: std::net::TcpListener,
        url: RelayUrl,
        state: ServerState,
    ) -> Result<Self, String> {
        if state.invites.is_empty() {
            return Err("metered relay requires configured invitation codes".into());
        }
        let bind = listener.local_addr().map_err(|err| err.to_string())?;
        let host = url.host_str().unwrap_or_default();
        let wildcard_host = host.contains('*')
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|addr| addr.is_unspecified());
        if host.is_empty()
            || wildcard_host
            || (bind.ip().is_unspecified() && state.settings.public_relay_url.is_none())
        {
            return Err("metered relay requires public_relay_url with a reachable host address for a wildcard bind or URL".into());
        }
        let advertised_path = |relative| {
            url.join(relative)
                .map(|joined| joined.path().to_owned())
                .map_err(|err| format!("metered relay URL: {err}"))
        };
        let advertised_relay = advertised_path(RELAY_RELATIVE_PATH)?;
        let advertised_probe = advertised_path(RELAY_PROBE_RELATIVE_PATH)?;
        let urls = RelayUrls::new([url]).map_err(|err| format!("metered relay URL: {err}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|err| err.to_string())?;
        let listener = RateLimitedListener {
            listener: TcpListener::from_std(listener).map_err(|err| err.to_string())?,
            bytes_per_second: NonZeroU32::new(
                (u64::from(state.settings.relay_client_max_mbps) * 125_000).min(u64::from(u32::MAX))
                    as u32,
            ),
        };
        let relay = Arc::new(RelayState {
            access: Arc::new(InviteRelayAccess {
                state: state.clone(),
            }),
            state,
            urls,
            key_cache: KeyCache::new(DEFAULT_KEY_CACHE_CAPACITY),
            clients: Clients::default(),
        });
        let (upgrades, incoming) = mpsc::unbounded_channel();
        let relay_path = format!("/{RELAY_RELATIVE_PATH}");
        let probe_path = format!("/{RELAY_PROBE_RELATIVE_PATH}");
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
            .route("/generate_204", get(captive_portal_probe));
        // Reverse proxies may forward the advertised prefix or strip it.
        if advertised_relay != relay_path {
            routes = routes.route(&advertised_relay, get(upgrade));
        }
        if advertised_probe != probe_path {
            routes = routes.route(&advertised_probe, get(relay_probe));
        }
        let routes = routes.with_state(upgrades);
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(run(listener, routes, relay, incoming, stopped));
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
}

async fn run(
    listener: RateLimitedListener,
    routes: Router,
    relay: Arc<RelayState>,
    mut incoming: mpsc::UnboundedReceiver<Upgrade>,
    mut stopped: oneshot::Receiver<()>,
) {
    let (stop_http, http_stopped) = oneshot::channel::<()>();
    let http = tokio::spawn(async move {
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
    let _ = http.await;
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

async fn upgrade(
    State(upgrades): State<mpsc::UnboundedSender<Upgrade>>,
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

    ws.set_selected_protocol(version.to_header_value());
    let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    http_deadline.0.store(true, Ordering::Relaxed);
    ws.max_message_size(MAX_FRAME_SIZE)
        .max_frame_size(MAX_FRAME_SIZE)
        .on_upgrade(move |socket| async move {
            let _ = upgrades.send(Upgrade {
                socket,
                request,
                version,
                deadline,
            });
        })
}

async fn admit(
    Upgrade {
        socket,
        request,
        version,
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
    let metrics = Arc::new(Metrics::default());
    stream.usage = Some(relay.state.track_connection(code.trim(), metrics.clone()));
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
        (
            RateLimitedIo {
                socket,
                bucket,
                refill: None,
                completed: completed.clone(),
                http_timeout: Box::pin(sleep(HANDSHAKE_TIMEOUT)),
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
    http_timeout: Pin<Box<Sleep>>,
}

impl AsyncRead for RateLimitedIo {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if !self.completed.0.load(Ordering::Relaxed)
            && self.http_timeout.as_mut().poll(cx).is_ready()
        {
            return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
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
        Pin::new(&mut self.socket).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.socket).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.socket).poll_shutdown(cx)
    }
}

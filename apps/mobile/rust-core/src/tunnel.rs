use crate::crypto::{
    WorkspaceKeys, FRAME_AUTH_DENIED, FRAME_AUTH_OK, FRAME_MAGIC, FRAME_TCP_PROXY, FRAME_UDP_JUMBO,
};
use crate::lines::{self, Line, Road, Route, Target};
use crate::rendezvous::DiscoveredPeer;
use bytes::{BufMut, Bytes, BytesMut};
use iroh::endpoint::{presets, Connection};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayConfig, RelayMap, RelayMode, RelayUrl, SecretKey,
    TransportAddr,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::Notify;

pub const FASTDESK_TUNNEL_ALPN: &[u8] = b"fastdesk/tunnel/1";

pub const CHANNEL_VIDEO: u8 = 1;
pub const CHANNEL_CONTROL: u8 = 2;
pub const CHANNEL_AUDIO: u8 = 3;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TunnelConnectResult {
    pub session_id: u64,
    pub peer_endpoint_id: String,
    pub link_mode: String,
    pub rtt_ms: u32,
    pub local_sidecar_port: u16,
    pub local_media_http_port: u16,
    pub local_media_https_port: u16,
    pub local_rtsp_port: u16,
    pub local_video_udp_port: u16,
    pub local_control_udp_port: u16,
    pub local_audio_udp_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TunnelStatus {
    pub session_id: u64,
    pub connected: bool,
    pub peer_endpoint_id: String,
    pub link_mode: String,
    pub rtt_ms: u32,
    pub tx_bytes: u64,
    pub rx_bytes: u64,
    pub local_sidecar_port: u16,
    pub local_media_http_port: u16,
    pub local_media_https_port: u16,
    pub local_rtsp_port: u16,
    pub local_video_udp_port: u16,
    pub local_control_udp_port: u16,
    pub local_audio_udp_port: u16,
}

pub fn encode_tcp_proxy_header(remote_port: u16) -> [u8; 4] {
    let [hi, lo] = remote_port.to_be_bytes();
    [FRAME_MAGIC, FRAME_TCP_PROXY, hi, lo]
}

pub fn decode_tcp_proxy_header(header: &[u8; 4]) -> Result<u16, String> {
    if header[0] != FRAME_MAGIC || header[1] != FRAME_TCP_PROXY {
        return Err(format!(
            "invalid TCP proxy header [{:#04x}, {:#04x}]",
            header[0], header[1]
        ));
    }
    Ok(u16::from_be_bytes([header[2], header[3]]))
}

pub fn encode_udp_datagram_frame(channel_id: u8, remote_port: u16, payload: &[u8]) -> Bytes {
    let mut buf = BytesMut::with_capacity(3 + payload.len());
    let [hi, lo] = remote_port.to_be_bytes();
    buf.put_u8(channel_id);
    buf.put_u8(hi);
    buf.put_u8(lo);
    buf.extend_from_slice(payload);
    buf.freeze()
}

pub fn decode_udp_datagram_frame(frame: &[u8]) -> Result<(u8, u16, &[u8]), String> {
    if frame.len() < 3 {
        return Err("UDP datagram frame too short (< 3 bytes)".into());
    }
    let channel_id = frame[0];
    if !matches!(channel_id, CHANNEL_VIDEO | CHANNEL_CONTROL | CHANNEL_AUDIO) {
        return Err(format!("unknown UDP channel_id: {channel_id}"));
    }
    let port = u16::from_be_bytes([frame[1], frame[2]]);
    Ok((channel_id, port, &frame[3..]))
}

pub fn parse_relay_url(raw: &str) -> Result<Option<RelayUrl>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let url = RelayUrl::from_str(trimmed).map_err(|e| format!("invalid relay_url '{trimmed}': {e}"))?;
    Ok(Some(url))
}

pub async fn build_iroh_endpoint(
    relay_url: Option<&str>,
    listen_alpn: bool,
) -> Result<Endpoint, String> {
    build_iroh_endpoint_with_opts(relay_url, None, None, listen_alpn).await
}

pub async fn build_iroh_endpoint_with_opts(
    relay_url: Option<&str>,
    invite_code: Option<&str>,
    secret_key_bytes: Option<[u8; 32]>,
    listen_alpn: bool,
) -> Result<Endpoint, String> {
    let mut transport_cfg = iroh::endpoint::QuicTransportConfig::builder();
    transport_cfg = transport_cfg
        .datagram_receive_buffer_size(Some(2 * 1024 * 1024))
        .datagram_send_buffer_size(2 * 1024 * 1024);

    let mut builder = Endpoint::builder(presets::N0).transport_config(transport_cfg.build());
    if let Some(sk) = secret_key_bytes.or_else(crate::device_group::identity_bytes) {
        builder = builder.secret_key(SecretKey::from_bytes(&sk));
    }
    if listen_alpn {
        builder = builder.alpns(vec![FASTDESK_TUNNEL_ALPN.to_vec()]);
    }
    if let Some(raw_relay) = relay_url.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(url) = parse_relay_url(raw_relay)? {
            let mut rcfg = RelayConfig::new(url, None);
            if let Some(code) = invite_code.map(str::trim).filter(|s| !s.is_empty()) {
                rcfg = rcfg.with_auth_token(code);
            }
            let rmap: RelayMap = rcfg.into();
            builder = builder.relay_mode(RelayMode::Custom(rmap));
        }
    }
    let ep = builder
        .bind()
        .await
        .map_err(|e| format!("iroh endpoint bind failed: {e}"))?;
    let _ = tokio::time::timeout(Duration::from_secs(3), ep.online()).await;
    Ok(ep)
}

pub fn build_endpoint_addr(
    endpoint_id_str: &str,
    direct_addrs: &[String],
    relay_url: Option<&str>,
) -> Result<EndpointAddr, String> {
    let id = EndpointId::from_str(endpoint_id_str.trim())
        .map_err(|e| format!("invalid peer endpoint_id: {e}"))?;
    let mut addrs: Vec<TransportAddr> = Vec::new();
    for raw in direct_addrs {
        if let Ok(sa) = raw.trim().parse::<SocketAddr>() {
            if sa.port() != 0 {
                addrs.push(TransportAddr::Ip(sa));
            }
        }
    }
    if let Some(raw_relay) = relay_url.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(url) = parse_relay_url(raw_relay)? {
            addrs.push(TransportAddr::Relay(url));
        }
    }
    Ok(EndpointAddr::from_parts(id, addrs))
}

pub fn classify_connection_path(conn: &Connection) -> (String, u32) {
    let paths = conn.paths();
    let selected = paths.iter().find(|p| p.is_selected()).map(|p| {
        let ip = match p.remote_addr() {
            TransportAddr::Ip(sa) => Some(sa.ip()),
            _ => None,
        };
        let udp_relay = matches!(p.remote_addr(), TransportAddr::Custom(a) if fastdesk_udp_relay::iroh::relay_name(a).is_some());
        (p.is_relay() || udp_relay, ip, p.rtt())
    });
    classify_selected(selected)
}

pub(crate) fn is_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return true;
            }
            if crate::lines::is_tailscale(IpAddr::V6(v6)) {
                return false;
            }
            let s0 = v6.segments()[0];
            // fe80::/10 link-local or fc00::/7 ULA (excluding Tailscale fd7a:115c:a1e0::/48)
            (s0 & 0xffc0) == 0xfe80 || (s0 & 0xfe00) == 0xfc00
        }
    }
}

// Both mobile clients fall back to existing route information on an empty mode.
// Any unrecognized nonempty label would be rendered as P2P. Zero means no RTT.
fn classify_selected(path: Option<(bool, Option<IpAddr>, Duration)>) -> (String, u32) {
    let Some((relay, ip, rtt)) = path else {
        return (String::new(), 0);
    };
    let ms = if rtt.is_zero() {
        0
    } else {
        rtt.as_millis().clamp(1, u32::MAX as u128) as u32
    };
    let mode = match ip {
        _ if relay => "relay",
        // Same-room Wi-Fi can spike above 25 ms under keyframe bursts without leaving the LAN.
        Some(addr) if is_lan_ip(addr) && (1..=80).contains(&ms) => "lan",
        Some(_) => "direct",
        None => "",
    };
    (mode.into(), ms)
}

#[cfg(test)]
#[test]
fn selected_path_does_not_invent_a_measurement() {
    let lan = Some("192.168.1.2".parse().unwrap());
    assert_eq!(classify_selected(None), (String::new(), 0));
    let sample = |relay, ip, rtt| classify_selected(Some((relay, ip, rtt)));
    assert_eq!(sample(true, None, Duration::ZERO), ("relay".into(), 0));
    assert_eq!(sample(false, lan, Duration::ZERO), ("direct".into(), 0));
    assert_eq!(
        sample(false, lan, Duration::from_micros(4)),
        ("lan".into(), 1)
    );
    // Transient Wi-Fi jitter (e.g. 27 ms during a keyframe burst) must stay classified as LAN.
    assert_eq!(
        sample(false, Some("10.79.19.223".parse().unwrap()), Duration::from_millis(27)),
        ("lan".into(), 27)
    );
    assert_eq!(
        sample(false, Some("10.79.19.223".parse().unwrap()), Duration::from_millis(120)),
        ("direct".into(), 120)
    );
    for ip in ["100.64.1.1", "198.18.0.1", "192.0.2.10", "fd7a:115c:a1e0::1"] {
        assert_eq!(
            sample(false, Some(ip.parse().unwrap()), Duration::from_millis(5)).0,
            "direct"
        );
    }
}

fn unix_secs_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub async fn authenticate_client_connection(
    endpoint: &Endpoint,
    conn: &Connection,
    keys: &WorkspaceKeys,
    host_endpoint_id: EndpointId,
) -> Result<(), String> {
    let client_bytes: [u8; 32] = *endpoint.id().as_bytes();
    let host_bytes: [u8; 32] = *host_endpoint_id.as_bytes();
    let auth_frame = keys.build_tunnel_auth_frame(&client_bytes, &host_bytes, unix_secs_now());

    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .map_err(|e| format!("open auth stream #0: {e}"))?;
    send.write_all(&auth_frame)
        .await
        .map_err(|e| format!("write auth frame: {e}"))?;
    send.finish()
        .map_err(|e| format!("finish auth stream: {e}"))?;

    let mut reply = [0u8; 2];
    tokio::time::timeout(Duration::from_secs(8), recv.read_exact(&mut reply))
        .await
        .map_err(|_| "tunnel auth reply timeout".to_string())?
        .map_err(|e| format!("read auth reply: {e}"))?;

    if reply == [FRAME_MAGIC, FRAME_AUTH_OK] {
        Ok(())
    } else if reply == [FRAME_MAGIC, FRAME_AUTH_DENIED] {
        Err("tunnel auth denied: invalid workspace passphrase or expired clock".into())
    } else {
        Err(format!("unexpected auth reply: {reply:?}"))
    }
}

pub async fn verify_incoming_tunnel_auth(
    endpoint: &Endpoint,
    conn: &Connection,
    keys: &WorkspaceKeys,
) -> Result<(), String> {
    let (mut send, mut recv) = conn
        .accept_bi()
        .await
        .map_err(|e| format!("accept auth stream #0: {e}"))?;
    let mut frame = [0u8; 42];
    recv.read_exact(&mut frame)
        .await
        .map_err(|e| format!("read auth frame: {e}"))?;

    let client_bytes: [u8; 32] = *conn.remote_id().as_bytes();
    let host_bytes: [u8; 32] = *endpoint.id().as_bytes();
    let ok = keys.verify_tunnel_auth_frame(&client_bytes, &host_bytes, &frame, unix_secs_now());
    let reply = if ok {
        [FRAME_MAGIC, FRAME_AUTH_OK]
    } else {
        [FRAME_MAGIC, FRAME_AUTH_DENIED]
    };
    let _ = send.write_all(&reply).await;
    let _ = send.finish();
    if ok {
        Ok(())
    } else {
        conn.close(1u32.into(), b"auth denied");
        Err("incoming tunnel auth denied".into())
    }
}

/// As long as the picture waits before it gives up its own connection.
const SILENCE: Duration = Duration::from_secs(6);

/// The way to the computer behind every local port. A connection that ended, for example after
/// the phone slept or changed networks, is dialled again when something next needs it. The picture
/// does the same on its own connection.
struct Link {
    target: Target,
    keys: WorkspaceKeys,
    way: Mutex<(Arc<Road>, Connection)>,
    dialing: tokio::sync::Mutex<()>,
    #[cfg(target_os = "android")]
    route_watch: Mutex<crate::route_watch::RouteWatch>,
    closed: AtomicBool,
}

impl Link {
    async fn open(target: Target, keys: WorkspaceKeys) -> Result<Self, String> {
        let route = lines::reach(&target, &Line::Auto, FASTDESK_TUNNEL_ALPN, false).await;
        let way = Self::enter(route.map_err(|e| format!("iroh {e}"))?, &keys, &target).await?;
        Ok(Self {
            #[cfg(target_os = "android")]
            route_watch: Mutex::new(crate::route_watch::RouteWatch::subscribe(&way.0.endpoint, &way.1)),
            target,
            keys,
            way: Mutex::new(way),
            dialing: tokio::sync::Mutex::new(()),
            closed: AtomicBool::new(false),
        })
    }

    async fn enter(route: Route, keys: &WorkspaceKeys, target: &Target) -> Result<(Arc<Road>, Connection), String> {
        let Route { road, conn } = route;
        if let Err(e) = authenticate_client_connection(&road.endpoint, &conn, keys, target.id).await {
            conn.close(1u32.into(), b"auth failed");
            return Err(e);
        }
        Ok((road, conn))
    }

    fn way(&self) -> (Arc<Road>, Connection) {
        self.way.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn current(&self) -> Connection {
        self.way().1
    }

    /// The connection in use, while it is alive and still the best way.
    async fn usable(&self) -> Option<Connection> {
        let (road, conn) = self.way();
        let outdated = !road.direct
            && (crate::core_client::direct_route(&self.target.id).is_some() || lines::replaced(&road).await);
        (conn.close_reason().is_none() && !outdated).then_some(conn)
    }

    /// The connection in use, or a new one when that has ended. Callers that come together share
    /// one attempt.
    async fn live(&self) -> Result<Connection, String> {
        if let Some(conn) = self.usable().await {
            return Ok(conn);
        }
        let _one = self.dialing.lock().await;
        if let Some(conn) = self.usable().await {
            return Ok(conn);
        }
        if self.closed.load(Ordering::Relaxed) {
            return Err("tunnel closed".into());
        }
        // The direct path that carries the picture was tried out already.
        let beside = match crate::core_client::direct_route(&self.target.id) {
            Some((road, to)) => {
                let target = Target { direct: vec![to], ..self.target.clone() };
                lines::again(&road, &target, FASTDESK_TUNNEL_ALPN).await.ok()
            }
            None => None,
        };
        let route = match beside {
            Some(route) => route,
            None => lines::reach(&self.target, &Line::Auto, FASTDESK_TUNNEL_ALPN, false)
                .await
                .map_err(|e| format!("iroh {e}"))?,
        };
        let way = Self::enter(route, &self.keys, &self.target).await?;
        #[cfg(target_os = "android")]
        {
            *self.route_watch.lock().unwrap_or_else(|e| e.into_inner()) =
                crate::route_watch::RouteWatch::subscribe(&way.0.endpoint, &way.1);
        }
        let next = way.1.clone();
        // Requests under way finish on the old connection.
        *self.way.lock().unwrap_or_else(|e| e.into_inner()) = way;
        // The session may have been closed during the dial.
        if self.closed.load(Ordering::Relaxed) {
            next.close(0u32.into(), b"client disconnect");
            return Err("tunnel closed".into());
        }
        Ok(next)
    }
}

pub struct TunnelSession {
    pub session_id: u64,
    pub peer_endpoint_id: String,
    link: Arc<Link>,
    pub shutdown: Arc<Notify>,
    pub tx_bytes: Arc<AtomicU64>,
    pub rx_bytes: Arc<AtomicU64>,
    pub local_sidecar_port: u16,
    pub local_media_http_port: u16,
    pub local_media_https_port: u16,
    pub local_rtsp_port: u16,
    pub local_video_udp_port: u16,
    pub local_control_udp_port: u16,
    pub local_audio_udp_port: u16,
}

impl TunnelSession {
    pub fn status(&self) -> TunnelStatus {
        let conn = self.link.current();
        let connected = !self.link.closed.load(Ordering::Relaxed) && conn.close_reason().is_none();
        let (link_mode, rtt_ms) = if connected {
            classify_connection_path(&conn)
        } else {
            ("offline".into(), 0)
        };
        TunnelStatus {
            session_id: self.session_id,
            connected,
            peer_endpoint_id: self.peer_endpoint_id.clone(),
            link_mode,
            rtt_ms,
            tx_bytes: self.tx_bytes.load(Ordering::Relaxed),
            rx_bytes: self.rx_bytes.load(Ordering::Relaxed),
            local_sidecar_port: self.local_sidecar_port,
            local_media_http_port: self.local_media_http_port,
            local_media_https_port: self.local_media_https_port,
            local_rtsp_port: self.local_rtsp_port,
            local_video_udp_port: self.local_video_udp_port,
            local_control_udp_port: self.local_control_udp_port,
            local_audio_udp_port: self.local_audio_udp_port,
        }
    }

    pub async fn close(&self) {
        self.link.closed.store(true, Ordering::Relaxed);
        #[cfg(target_os = "android")]
        self.link.route_watch.lock().unwrap_or_else(|e| e.into_inner()).abort();
        self.shutdown.notify_waiters();
        self.link.current().close(0u32.into(), b"client disconnect");
    }
}

async fn spawn_tcp_forwarder(
    remote_port: u16,
    link: Arc<Link>,
    shutdown: Arc<Notify>,
    tx_bytes: Arc<AtomicU64>,
    rx_bytes: Arc<AtomicU64>,
) -> Result<u16, String> {
    let listener = match TcpListener::bind(("127.0.0.1", remote_port)).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind tcp loopback for port {remote_port}: {e}"))?,
    };
    let local_port = listener
        .local_addr()
        .map_err(|e| format!("tcp local_addr: {e}"))?
        .port();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown.notified() => break,
                res = listener.accept() => {
                    let Ok((stream, _)) = res else { break; };
                    if link.closed.load(Ordering::Relaxed) {
                        break;
                    }
                    let link = link.clone();
                    let tx = tx_bytes.clone();
                    let rx = rx_bytes.clone();
                    tokio::spawn(async move {
                        let _ = handle_tcp_stream(stream, remote_port, &link, tx, rx).await;
                    });
                }
            }
        }
    });

    Ok(local_port)
}

/// Called after sending something. A computer that can be reached acknowledges it at once, however
/// long its answer takes. Silence means that the link is dead, which QUIC itself would find out
/// much later. The next request then dials again.
fn end_if_silent(conn: Connection) {
    let before = crate::liveness::received(&conn);
    tokio::spawn(async move {
        tokio::time::sleep(SILENCE).await;
        if crate::liveness::received(&conn) == before {
            conn.close(0u32.into(), b"no answer");
        }
    });
}

async fn handle_tcp_stream(
    stream: TcpStream,
    remote_port: u16,
    link: &Link,
    tx_bytes: Arc<AtomicU64>,
    rx_bytes: Arc<AtomicU64>,
) -> Result<(), String> {
    let _ = stream.set_nodelay(true);
    let conn = link.live().await?;
    let (mut q_send, mut q_recv) = conn
        .open_bi()
        .await
        .map_err(|e| format!("open_bi for tcp port {remote_port}: {e}"))?;
    let hdr = encode_tcp_proxy_header(remote_port);
    q_send
        .write_all(&hdr)
        .await
        .map_err(|e| format!("write tcp proxy header: {e}"))?;

    let (mut tcp_r, mut tcp_w) = stream.into_split();

    let up = tokio::spawn(async move {
        let mut buf = vec![0u8; 16 * 1024];
        let mut first = true;
        loop {
            match tcp_r.read(&mut buf).await {
                Ok(0) => {
                    let _ = q_send.finish();
                    break;
                }
                Ok(n) => {
                    if q_send.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                    if std::mem::take(&mut first) {
                        end_if_silent(conn.clone());
                    }
                    tx_bytes.fetch_add(n as u64, Ordering::Relaxed);
                }
                Err(_) => break,
            }
        }
    });

    let down = tokio::spawn(async move {
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match q_recv.read(&mut buf).await {
                Ok(None) | Ok(Some(0)) => break,
                Ok(Some(n)) => {
                    if tcp_w.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                    rx_bytes.fetch_add(n as u64, Ordering::Relaxed);
                }
                Err(_) => break,
            }
        }
        let _ = tcp_w.shutdown().await;
    });

    let _ = tokio::join!(up, down);
    Ok(())
}

struct UdpChannelSlot {
    socket: Arc<UdpSocket>,
    remote_port: u16,
    peer_addr: Mutex<Option<SocketAddr>>,
}

async fn bind_udp_slot(remote_port: u16) -> Result<(u16, Arc<UdpChannelSlot>), String> {
    let sock = match UdpSocket::bind(("127.0.0.1", remote_port)).await {
        Ok(s) => s,
        Err(_) => UdpSocket::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind udp loopback for {remote_port}: {e}"))?,
    };
    let port = sock
        .local_addr()
        .map_err(|e| format!("udp local_addr: {e}"))?
        .port();
    Ok((
        port,
        Arc::new(UdpChannelSlot {
            socket: Arc::new(sock),
            remote_port,
            peer_addr: Mutex::new(None),
        }),
    ))
}

async fn send_udp_over_conn(
    conn: &Connection,
    channel_id: u8,
    port: u16,
    payload: &[u8],
) -> Result<(), String> {
    let max_dgram = conn.max_datagram_size().unwrap_or(1150);
    if 3 + payload.len() <= max_dgram {
        let frame = encode_udp_datagram_frame(channel_id, port, payload);
        conn.send_datagram(frame)
            .map_err(|e| format!("send_datagram: {e}"))?;
        return Ok(());
    }
    let mut uni = conn
        .open_uni()
        .await
        .map_err(|e| format!("open_uni jumbo udp: {e}"))?;
    let len16 = payload.len().min(u16::MAX as usize) as u16;
    let mut hdr = [0u8; 7];
    hdr[0] = FRAME_MAGIC;
    hdr[1] = FRAME_UDP_JUMBO;
    hdr[2] = channel_id;
    hdr[3..5].copy_from_slice(&port.to_be_bytes());
    hdr[5..7].copy_from_slice(&len16.to_be_bytes());
    uni.write_all(&hdr)
        .await
        .map_err(|e| format!("uni jumbo hdr: {e}"))?;
    uni.write_all(&payload[..len16 as usize])
        .await
        .map_err(|e| format!("uni jumbo body: {e}"))?;
    let _ = uni.finish();
    Ok(())
}

fn spawn_udp_uplink(
    channel_id: u8,
    slot: Arc<UdpChannelSlot>,
    conn: Connection,
    shutdown: Arc<Notify>,
    tx_bytes: Arc<AtomicU64>,
) {
    tokio::spawn(async move {
        let mut buf = vec![0u8; 65536];
        loop {
            tokio::select! {
                _ = shutdown.notified() => break,
                res = slot.socket.recv_from(&mut buf) => {
                    let Ok((n, src)) = res else { break; };
                    if let Ok(mut guard) = slot.peer_addr.lock() {
                        *guard = Some(src);
                    }
                    if send_udp_over_conn(&conn, channel_id, slot.remote_port, &buf[..n]).await.is_ok() {
                        tx_bytes.fetch_add(n as u64, Ordering::Relaxed);
                    }
                }
            }
        }
    });
}

fn spawn_udp_downlink(
    conn: Connection,
    video_slot: Arc<UdpChannelSlot>,
    control_slot: Arc<UdpChannelSlot>,
    audio_slot: Arc<UdpChannelSlot>,
    shutdown: Arc<Notify>,
    rx_bytes: Arc<AtomicU64>,
) {
    // 1. QUIC datagrams (fast path for packets <= MTU)
    let conn_dg = conn.clone();
    let vs1 = video_slot.clone();
    let cs1 = control_slot.clone();
    let as1 = audio_slot.clone();
    let sd1 = shutdown.clone();
    let rx1 = rx_bytes.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = sd1.notified() => break,
                res = conn_dg.read_datagram() => {
                    let Ok(bytes) = res else { break; };
                    let Ok((channel_id, _port, payload)) = decode_udp_datagram_frame(&bytes) else {
                        continue;
                    };
                    let target_slot = match channel_id {
                        CHANNEL_VIDEO => &vs1,
                        CHANNEL_CONTROL => &cs1,
                        CHANNEL_AUDIO => &as1,
                        _ => continue,
                    };
                    let peer_opt = target_slot.peer_addr.lock().ok().and_then(|g| *g);
                    if let Some(peer) = peer_opt {
                        if target_slot.socket.send_to(payload, peer).await.is_ok() {
                            rx1.fetch_add(payload.len() as u64, Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    });

    // 2. QUIC UniStream jumbo UDP receiver (packets exceeding QUIC datagram MTU, e.g., 1392B RTP video)
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown.notified() => break,
                res = conn.accept_uni() => {
                    let Ok(mut rx) = res else { break; };
                    let vs = video_slot.clone();
                    let cs = control_slot.clone();
                    let as_ = audio_slot.clone();
                    let rx_b = rx_bytes.clone();
                    tokio::spawn(async move {
                        let mut hdr = [0u8; 7];
                        if rx.read_exact(&mut hdr).await.is_err() {
                            return;
                        }
                        if hdr[0] != FRAME_MAGIC || hdr[1] != FRAME_UDP_JUMBO {
                            return;
                        }
                        let ch = hdr[2];
                        let len = u16::from_be_bytes([hdr[5], hdr[6]]) as usize;
                        let mut body = vec![0u8; len];
                        if rx.read_exact(&mut body).await.is_err() {
                            return;
                        }
                        let target_slot = match ch {
                            CHANNEL_VIDEO => &vs,
                            CHANNEL_CONTROL => &cs,
                            CHANNEL_AUDIO => &as_,
                            _ => return,
                        };
                        let peer_opt = target_slot.peer_addr.lock().ok().and_then(|g| *g);
                        if let Some(peer) = peer_opt {
                            if target_slot.socket.send_to(&body, peer).await.is_ok() {
                                rx_b.fetch_add(body.len() as u64, Ordering::Relaxed);
                            }
                        }
                    });
                }
            }
        }
    });
}

pub struct TunnelRegistry {
    next_id: AtomicU64,
    sessions: Mutex<HashMap<u64, Arc<TunnelSession>>>,
}

impl Default for TunnelRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl TunnelRegistry {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub async fn connect_peer(
        &self,
        keys: &WorkspaceKeys,
        peer: &DiscoveredPeer,
    ) -> Result<TunnelConnectResult, String> {
        self.connect_peer_with_options(keys, peer, None, None, None)
            .await
    }

    pub async fn connect_peer_with_options(
        &self,
        keys: &WorkspaceKeys,
        peer: &DiscoveredPeer,
        invite_code: Option<&str>,
        secret_key_bytes: Option<[u8; 32]>,
        relay_url_fallback: Option<&str>,
    ) -> Result<TunnelConnectResult, String> {
        let relay_opt = if !peer.relay_url.trim().is_empty() {
            Some(peer.relay_url.trim())
        } else {
            relay_url_fallback.map(str::trim).filter(|s| !s.is_empty())
        };
        let target = Target::new(&peer.endpoint_id, &peer.direct_addrs, relay_opt, invite_code, secret_key_bytes)?;
        let link = Arc::new(Link::open(target, keys.clone()).await?);
        let conn = link.current();

        let session_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let shutdown = Arc::new(Notify::new());
        let tx_bytes = Arc::new(AtomicU64::new(0));
        let rx_bytes = Arc::new(AtomicU64::new(0));

        let sidecar_port = if peer.sidecar_port == 0 { 27995 } else { peer.sidecar_port };
        let media_http_port = if peer.media_port == 0 { 27989 } else { peer.media_port };
        let media_https_port = media_http_port.saturating_sub(5);
        let rtsp_port = media_http_port.saturating_add(21);

        let local_sidecar_port = spawn_tcp_forwarder(
            sidecar_port,
            link.clone(),
            shutdown.clone(),
            tx_bytes.clone(),
            rx_bytes.clone(),
        )
        .await?;
        let local_media_http_port = spawn_tcp_forwarder(
            media_http_port,
            link.clone(),
            shutdown.clone(),
            tx_bytes.clone(),
            rx_bytes.clone(),
        )
        .await?;
        let local_media_https_port = spawn_tcp_forwarder(
            media_https_port,
            link.clone(),
            shutdown.clone(),
            tx_bytes.clone(),
            rx_bytes.clone(),
        )
        .await?;
        let local_rtsp_port = spawn_tcp_forwarder(
            rtsp_port,
            link.clone(),
            shutdown.clone(),
            tx_bytes.clone(),
            rx_bytes.clone(),
        )
        .await?;

        let (local_video_udp_port, video_slot) =
            bind_udp_slot(media_http_port.saturating_add(9)).await?;
        let (local_control_udp_port, control_slot) =
            bind_udp_slot(media_http_port.saturating_add(10)).await?;
        let (local_audio_udp_port, audio_slot) =
            bind_udp_slot(media_http_port.saturating_add(11)).await?;

        spawn_udp_uplink(
            CHANNEL_VIDEO,
            video_slot.clone(),
            conn.clone(),
            shutdown.clone(),
            tx_bytes.clone(),
        );
        spawn_udp_uplink(
            CHANNEL_CONTROL,
            control_slot.clone(),
            conn.clone(),
            shutdown.clone(),
            tx_bytes.clone(),
        );
        spawn_udp_uplink(
            CHANNEL_AUDIO,
            audio_slot.clone(),
            conn.clone(),
            shutdown.clone(),
            tx_bytes.clone(),
        );
        spawn_udp_downlink(
            conn.clone(),
            video_slot,
            control_slot,
            audio_slot,
            shutdown.clone(),
            rx_bytes.clone(),
        );

        let (link_mode, rtt_ms) = classify_connection_path(&conn);
        let session = Arc::new(TunnelSession {
            session_id,
            peer_endpoint_id: peer.endpoint_id.clone(),
            link,
            shutdown,
            tx_bytes,
            rx_bytes,
            local_sidecar_port,
            local_media_http_port,
            local_media_https_port,
            local_rtsp_port,
            local_video_udp_port,
            local_control_udp_port,
            local_audio_udp_port,
        });

        self.sessions
            .lock()
            .expect("tunnel registry lock")
            .insert(session_id, session);

        Ok(TunnelConnectResult {
            session_id,
            peer_endpoint_id: peer.endpoint_id.clone(),
            link_mode,
            rtt_ms,
            local_sidecar_port,
            local_media_http_port,
            local_media_https_port,
            local_rtsp_port,
            local_video_udp_port,
            local_control_udp_port,
            local_audio_udp_port,
        })
    }

    pub fn status(&self, session_id: u64) -> Option<TunnelStatus> {
        self.sessions
            .lock()
            .expect("tunnel registry lock")
            .get(&session_id)
            .map(|s| s.status())
    }

    pub async fn disconnect(&self, session_id: u64) -> bool {
        let removed = self
            .sessions
            .lock()
            .expect("tunnel registry lock")
            .remove(&session_id);
        if let Some(sess) = removed {
            sess.close().await;
            true
        } else {
            false
        }
    }
}

/// Host-side handler helper (used in integration tests and host verification)
/// that verifies Stream #0 HMAC auth, proxies TCP BiStreams (`[0xFD, 0x01, port_hi, port_lo]`),
/// and echoes or forwards UDP datagrams (`[channel_id, port_hi, port_lo, ...payload]`).
pub async fn serve_test_host_connection(
    endpoint: Endpoint,
    conn: Connection,
    keys: WorkspaceKeys,
    tcp_target_override: Option<SocketAddr>,
    udp_echo: bool,
) -> Result<(), String> {
    verify_incoming_tunnel_auth(&endpoint, &conn, &keys).await?;

    let conn_for_udp = conn.clone();
    let udp_task = tokio::spawn(async move {
        while let Ok(bytes) = conn_for_udp.read_datagram().await {
            if let Ok((channel_id, port, payload)) = decode_udp_datagram_frame(&bytes) {
                if udp_echo {
                    let _ = send_udp_over_conn(&conn_for_udp, channel_id, port, payload).await;
                }
            }
        }
    });

    let conn_for_uni = conn.clone();
    let uni_task = tokio::spawn(async move {
        while let Ok(mut rx) = conn_for_uni.accept_uni().await {
            let c = conn_for_uni.clone();
            tokio::spawn(async move {
                let mut hdr = [0u8; 7];
                if rx.read_exact(&mut hdr).await.is_err() {
                    return;
                }
                if hdr[0] != FRAME_MAGIC || hdr[1] != FRAME_UDP_JUMBO {
                    return;
                }
                let ch = hdr[2];
                let port = u16::from_be_bytes([hdr[3], hdr[4]]);
                let len = u16::from_be_bytes([hdr[5], hdr[6]]) as usize;
                let mut body = vec![0u8; len];
                if rx.read_exact(&mut body).await.is_err() {
                    return;
                }
                if udp_echo {
                    let _ = send_udp_over_conn(&c, ch, port, &body).await;
                }
            });
        }
    });

    while let Ok((mut q_send, mut q_recv)) = conn.accept_bi().await {
        let target_override = tcp_target_override;
        tokio::spawn(async move {
            let mut hdr = [0u8; 4];
            if q_recv.read_exact(&mut hdr).await.is_err() {
                return;
            }
            let Ok(port) = decode_tcp_proxy_header(&hdr) else {
                return;
            };
            let target = target_override
                .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], port)));
            let Ok(stream) = TcpStream::connect(target).await else {
                return;
            };
            let (mut tcp_r, mut tcp_w) = stream.into_split();
            let up = tokio::spawn(async move {
                let mut buf = vec![0u8; 16 * 1024];
                while let Ok(Some(n)) = q_recv.read(&mut buf).await {
                    if n == 0 || tcp_w.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
                let _ = tcp_w.shutdown().await;
            });
            let down = tokio::spawn(async move {
                let mut buf = vec![0u8; 16 * 1024];
                while let Ok(n) = tcp_r.read(&mut buf).await {
                    if n == 0 || q_send.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
                let _ = q_send.finish();
            });
            let _ = tokio::join!(up, down);
        });
    }

    udp_task.abort();
    uni_task.abort();
    Ok(())
}

use crate::crypto::{compute_tunnel_hmac, verify_tunnel_hmac};
use bytes::Bytes;
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey};
use iroh_base::{RelayUrl, TransportAddr};
use iroh_relay::{RelayConfig, RelayMap};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{watch, Mutex as AsyncMutex};

pub const TUNNEL_ALPN: &[u8] = b"fastdesk/tunnel/1";

const MAGIC_AUTH_REQ: u8 = 0xFD;
const KIND_AUTH: u8 = 0x00;
const KIND_TCP_PROXY: u8 = 0x01;
const KIND_UDP_JUMBO: u8 = 0x02;
const AUTH_OK: u8 = 0x01;
const AUTH_DENY: u8 = 0xFF;

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn load_or_create_secret_key(path: Option<&Path>) -> Result<SecretKey, String> {
    let target = path.map(PathBuf::from).unwrap_or_else(|| {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("FastDesk")
            .join("p2p_identity.key")
    });
    if target.exists() {
        let bytes = fs::read(&target).map_err(|e| format!("read p2p key: {e}"))?;
        if bytes.len() == 32 {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            return Ok(SecretKey::from_bytes(&arr));
        }
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create p2p dir: {e}"))?;
    }
    let key = SecretKey::from_bytes(&rand::random::<[u8; 32]>());
    fs::write(&target, key.to_bytes()).map_err(|e| format!("write p2p key: {e}"))?;
    Ok(key)
}

#[derive(Debug, Clone)]
pub struct NodeOptions {
    pub relay_url: Option<String>,
    pub invite_code: Option<String>,
    pub direct_only: bool,
    pub insecure_relay_tls: bool,
    pub key_path: Option<PathBuf>,
    pub ephemeral_key: bool,
}

impl Default for NodeOptions {
    fn default() -> Self {
        Self {
            relay_url: None,
            invite_code: None,
            direct_only: false,
            insecure_relay_tls: false,
            key_path: None,
            ephemeral_key: false,
        }
    }
}

pub struct P2pNode {
    pub endpoint: Endpoint,
    pub relay_url: Option<RelayUrl>,
    pub secret_key: SecretKey,
    pub invite_code: Option<String>,
    pub direct_only: bool,
}

impl P2pNode {
    pub async fn bind(opts: NodeOptions) -> Result<Self, String> {
        let secret_key = if opts.ephemeral_key {
            SecretKey::from_bytes(&rand::random::<[u8; 32]>())
        } else {
            load_or_create_secret_key(opts.key_path.as_deref())?
        };

        let mut transport_cfg = iroh::endpoint::QuicTransportConfig::builder();
        transport_cfg = transport_cfg
            .datagram_receive_buffer_size(Some(2 * 1024 * 1024))
            .datagram_send_buffer_size(2 * 1024 * 1024);

        let mut custom_relay_url = None;
        let clean_invite = opts
            .invite_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let relay_mode = if opts.direct_only {
            RelayMode::Disabled
        } else if let Some(raw_url) = opts
            .relay_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let parsed: RelayUrl = raw_url
                .parse()
                .map_err(|e| format!("invalid relay url {raw_url}: {e}"))?;
            custom_relay_url = Some(parsed.clone());
            let mut rcfg = RelayConfig::new(parsed, None);
            if let Some(ref code) = clean_invite {
                rcfg = rcfg.with_auth_token(code);
            }
            let rmap: RelayMap = rcfg.into();
            RelayMode::Custom(rmap)
        } else {
            RelayMode::Default
        };

        let builder = Endpoint::builder(presets::N0)
            .secret_key(secret_key.clone())
            .alpns(vec![TUNNEL_ALPN.to_vec()])
            .relay_mode(relay_mode)
            .transport_config(transport_cfg.build());

        let endpoint = builder
            .bind()
            .await
            .map_err(|e| format!("iroh endpoint bind: {e:#}"))?;

        let _ = tokio::time::timeout(Duration::from_secs(3), endpoint.online()).await;

        Ok(Self {
            endpoint,
            relay_url: custom_relay_url,
            secret_key,
            invite_code: clean_invite,
            direct_only: opts.direct_only,
        })
    }

    /// Spawn a temporary relay-only client Endpoint reusing this node's Ed25519 identity
    /// so it passes peer allowlists while strictly disabling direct IP UDP transports.
    pub async fn bind_relay_only_client(
        &self,
        relay_override: Option<&str>,
    ) -> Result<(Endpoint, Option<RelayUrl>), String> {
        if self.direct_only {
            return Err("工作区已开启「仅限纯直连」，关闭该开关后可使用加密中继".into());
        }
        let mut transport_cfg = iroh::endpoint::QuicTransportConfig::builder();
        transport_cfg = transport_cfg
            .datagram_receive_buffer_size(Some(2 * 1024 * 1024))
            .datagram_send_buffer_size(2 * 1024 * 1024);

        let mut target_relay = self.relay_url.clone();
        if let Some(raw) = relay_override.map(str::trim).filter(|s| !s.is_empty()) {
            let parsed: RelayUrl = raw
                .parse()
                .map_err(|e| format!("invalid relay url {raw}: {e}"))?;
            target_relay = Some(parsed);
        }

        let relay_mode = if let Some(ref url) = target_relay {
            let mut rcfg = RelayConfig::new(url.clone(), None);
            if let Some(ref code) = self.invite_code {
                rcfg = rcfg.with_auth_token(code);
            }
            let rmap: RelayMap = rcfg.into();
            RelayMode::Custom(rmap)
        } else {
            RelayMode::Default
        };

        let ep = Endpoint::builder(presets::N0)
            .secret_key(self.secret_key.clone())
            .clear_ip_transports()
            .relay_mode(relay_mode)
            .transport_config(transport_cfg.build())
            .bind()
            .await
            .map_err(|e| format!("bind relay-only iroh endpoint: {e:#}"))?;
        let _ = tokio::time::timeout(Duration::from_secs(3), ep.online()).await;
        Ok((ep, target_relay))
    }

    pub fn endpoint_id(&self) -> EndpointId {
        self.endpoint.id()
    }

    pub fn direct_addrs(&self) -> Vec<String> {
        self.endpoint
            .addr()
            .ip_addrs()
            .map(|a| a.to_string())
            .collect()
    }
}

/// Strip client-supplied auth/connection headers and inject Sidecar local trust token
/// (both `Authorization: Bearer` and `X-FastDesk-Token`) + `Connection: close`
/// strictly for an HTTP/1.x request received over an authenticated Workspace tunnel.
pub fn inject_sidecar_auth_headers(buf: &[u8], trust_token: &str) -> Vec<u8> {
    let header_end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|p| p + 4)
        .unwrap_or(buf.len());
    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.split("\r\n");
    let Some(req_line) = lines.next() else {
        return buf.to_vec();
    };
    let mut rebuilt = String::with_capacity(buf.len() + 160);
    rebuilt.push_str(req_line);
    rebuilt.push_str("\r\n");
    rebuilt.push_str("Authorization: Bearer ");
    rebuilt.push_str(trust_token);
    rebuilt.push_str("\r\n");
    rebuilt.push_str("X-FastDesk-Token: ");
    rebuilt.push_str(trust_token);
    rebuilt.push_str("\r\n");
    rebuilt.push_str("Connection: close\r\n");

    for line in lines {
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("authorization:")
            || lower.starts_with("x-fastdesk-token:")
            || lower.starts_with("connection:")
        {
            continue;
        }
        rebuilt.push_str(line);
        rebuilt.push_str("\r\n");
    }
    rebuilt.push_str("\r\n");

    let mut out = rebuilt.into_bytes();
    if header_end < buf.len() {
        out.extend_from_slice(&buf[header_end..]);
    }
    out
}

async fn send_udp_over_conn(
    conn: &iroh::endpoint::Connection,
    channel_id: u8,
    port: u16,
    payload: &[u8],
) -> Result<(), String> {
    let max_dgram = conn.max_datagram_size().unwrap_or(1150);
    if 3 + payload.len() <= max_dgram {
        let mut frame = Vec::with_capacity(3 + payload.len());
        frame.push(channel_id);
        frame.extend_from_slice(&port.to_be_bytes());
        frame.extend_from_slice(payload);
        conn.send_datagram(Bytes::from(frame))
            .map_err(|e| format!("send_datagram: {e}"))?;
        return Ok(());
    }

    let mut uni = conn
        .open_uni()
        .await
        .map_err(|e| format!("open_uni jumbo udp: {e}"))?;
    let mut hdr = [0u8; 7];
    hdr[0] = MAGIC_AUTH_REQ;
    hdr[1] = KIND_UDP_JUMBO;
    hdr[2] = channel_id;
    hdr[3..5].copy_from_slice(&port.to_be_bytes());
    let len16 = payload.len().min(u16::MAX as usize) as u16;
    hdr[5..7].copy_from_slice(&len16.to_be_bytes());
    uni.write_all(&hdr)
        .await
        .map_err(|e| format!("uni hdr write: {e}"))?;
    uni.write_all(&payload[..len16 as usize])
        .await
        .map_err(|e| format!("uni body write: {e}"))?;
    let _ = uni.finish();
    Ok(())
}

// ========================= HOST INCOMING ACCEPTOR =========================

#[derive(Debug, Clone)]
pub struct HostTunnelConfig {
    pub auth_key: [u8; 32],
    pub allowed_tcp_ports: HashSet<u16>,
    pub allowed_udp_ports: HashSet<u16>,
    pub sidecar_port: u16,
    pub sidecar_trust_token: Option<String>,
    pub allowed_endpoint_ids: Option<HashSet<String>>,
}

impl HostTunnelConfig {
    pub fn for_apollo_and_sidecar(
        auth_key: [u8; 32],
        media_port: u16,
        sidecar_port: u16,
        sidecar_trust_token: Option<String>,
    ) -> Self {
        let mut tcp = HashSet::new();
        tcp.insert(sidecar_port);
        for base in [media_port, 27989u16, 47989u16] {
            tcp.insert(base.saturating_sub(5)); // HTTPS
            tcp.insert(base); // HTTP
            tcp.insert(base.saturating_add(1)); // Apollo web UI
            tcp.insert(base.saturating_add(21)); // RTSP
        }
        let mut udp = HashSet::new();
        for base in [media_port, 27989u16, 47989u16] {
            udp.insert(base.saturating_add(9)); // Video RTP
            udp.insert(base.saturating_add(10)); // Control ENet
            udp.insert(base.saturating_add(11)); // Audio RTP
        }
        Self {
            auth_key,
            allowed_tcp_ports: tcp,
            allowed_udp_ports: udp,
            sidecar_port,
            sidecar_trust_token,
            allowed_endpoint_ids: None,
        }
    }
}

pub fn spawn_host_acceptor(
    endpoint: Endpoint,
    cfg: Arc<AsyncMutex<Option<HostTunnelConfig>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(incoming) = endpoint.accept().await {
            let Ok(conn) = incoming.await else {
                continue;
            };
            let local_ep = endpoint.id();
            let cfg_clone = Arc::clone(&cfg);
            tokio::spawn(async move {
                let maybe_cfg = cfg_clone.lock().await.clone();
                let Some(host_cfg) = maybe_cfg else {
                    conn.close(1u32.into(), b"host_mode_disabled");
                    return;
                };
                if let Err(e) = handle_host_connection(conn.clone(), local_ep, host_cfg).await {
                    tracing::debug!("host tunnel connection ended: {e}");
                    conn.close(0u32.into(), b"closed");
                }
            });
        }
    })
}

async fn handle_host_connection(
    conn: iroh::endpoint::Connection,
    local_ep: EndpointId,
    cfg: HostTunnelConfig,
) -> Result<(), String> {
    let remote_ep = conn.remote_id();

    // Stream #0 MUST authenticate with Workspace HMAC
    let (mut send0, mut recv0) = conn
        .accept_bi()
        .await
        .map_err(|e| format!("accept auth stream: {e}"))?;
    let mut auth_buf = [0u8; 42];
    recv0
        .read_exact(&mut auth_buf)
        .await
        .map_err(|e| format!("read auth frame: {e}"))?;
    if auth_buf[0] != MAGIC_AUTH_REQ || auth_buf[1] != KIND_AUTH {
        let _ = send0.write_all(&[MAGIC_AUTH_REQ, AUTH_DENY]).await;
        let _ = send0.finish();
        return Err("invalid auth frame magic".into());
    }
    let ts = u64::from_be_bytes(auth_buf[2..10].try_into().unwrap());
    let tag: [u8; 32] = auth_buf[10..42].try_into().unwrap();
    if let Some(ref allow) = cfg.allowed_endpoint_ids {
        if !allow.contains(&remote_ep.to_string()) {
            let _ = send0.write_all(&[MAGIC_AUTH_REQ, AUTH_DENY]).await;
            let _ = send0.finish();
            return Err("peer endpoint not in trusted allowlist".into());
        }
    }
    if !verify_tunnel_hmac(
        &cfg.auth_key,
        remote_ep.as_bytes(),
        local_ep.as_bytes(),
        ts,
        now_unix_secs(),
        &tag,
    ) {
        let _ = send0.write_all(&[MAGIC_AUTH_REQ, AUTH_DENY]).await;
        let _ = send0.finish();
        return Err("workspace HMAC auth denied".into());
    }
    send0
        .write_all(&[MAGIC_AUTH_REQ, AUTH_OK])
        .await
        .map_err(|e| format!("write auth ok: {e}"))?;
    let _ = send0.finish();

    let cfg = Arc::new(cfg);
    let udp_map: Arc<AsyncMutex<HashMap<(u8, u16), Arc<UdpSocket>>>> =
        Arc::new(AsyncMutex::new(HashMap::new()));

    // Task A: Accept BiStreams for TCP proxy
    let conn_tcp = conn.clone();
    let cfg_tcp = Arc::clone(&cfg);
    let tcp_task = tokio::spawn(async move {
        while let Ok((remote_tx, mut remote_rx)) = conn_tcp.accept_bi().await {
            let cfg_inner = Arc::clone(&cfg_tcp);
            tokio::spawn(async move {
                let mut hdr = [0u8; 4];
                if remote_rx.read_exact(&mut hdr).await.is_err() {
                    return;
                }
                if hdr[0] != MAGIC_AUTH_REQ || hdr[1] != KIND_TCP_PROXY {
                    return;
                }
                let port = u16::from_be_bytes([hdr[2], hdr[3]]);
                if !cfg_inner.allowed_tcp_ports.contains(&port) {
                    tracing::warn!("blocked tunnel TCP port {port}");
                    return;
                }
                let Ok(mut local_tcp) = TcpStream::connect(("127.0.0.1", port)).await else {
                    return;
                };
                if port == cfg_inner.sidecar_port {
                    if let Some(ref tok) = cfg_inner.sidecar_trust_token {
                        let mut first = vec![0u8; 16 * 1024];
                        if let Ok(n) = remote_rx.read(&mut first).await {
                            if let Some(n) = n {
                                let patched = inject_sidecar_auth_headers(&first[..n], tok);
                                if local_tcp.write_all(&patched).await.is_err() {
                                    return;
                                }
                            }
                        }
                    }
                }
                let mut joined = tokio::io::join(remote_rx, remote_tx);
                let _ = tokio::io::copy_bidirectional(&mut joined, &mut local_tcp).await;
            });
        }
    });

    // Helper closure for UDP forwarding from remote -> local 127.0.0.1:port + reply loop
    async fn forward_udp_to_local(
        conn: &iroh::endpoint::Connection,
        cfg: &HostTunnelConfig,
        udp_map: &AsyncMutex<HashMap<(u8, u16), Arc<UdpSocket>>>,
        ch: u8,
        port: u16,
        payload: &[u8],
    ) {
        if !cfg.allowed_udp_ports.contains(&port) {
            return;
        }
        let sock = {
            let mut guard = udp_map.lock().await;
            if let Some(existing) = guard.get(&(ch, port)) {
                Arc::clone(existing)
            } else {
                let Ok(s) = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await else {
                    return;
                };
                if s.connect((Ipv4Addr::LOCALHOST, port)).await.is_err() {
                    return;
                }
                let s = Arc::new(s);
                guard.insert((ch, port), Arc::clone(&s));

                let s_rx = Arc::clone(&s);
                let conn_rx = conn.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    while let Ok(n) = s_rx.recv(&mut buf).await {
                        if send_udp_over_conn(&conn_rx, ch, port, &buf[..n])
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                });
                s
            }
        };
        let _ = sock.send(payload).await;
    }

    // Task B: Datagram receiver
    let conn_dg = conn.clone();
    let cfg_dg = Arc::clone(&cfg);
    let map_dg = Arc::clone(&udp_map);
    let dg_task = tokio::spawn(async move {
        while let Ok(dgram) = conn_dg.read_datagram().await {
            if dgram.len() < 4 {
                continue;
            }
            let ch = dgram[0];
            let port = u16::from_be_bytes([dgram[1], dgram[2]]);
            forward_udp_to_local(&conn_dg, &cfg_dg, &map_dg, ch, port, &dgram[3..]).await;
        }
    });

    // Task C: Jumbo UDP UniStream fallback receiver
    let conn_uni = conn.clone();
    let cfg_uni = Arc::clone(&cfg);
    let map_uni = Arc::clone(&udp_map);
    let uni_task = tokio::spawn(async move {
        while let Ok(mut rx) = conn_uni.accept_uni().await {
            let conn_in = conn_uni.clone();
            let cfg_in = Arc::clone(&cfg_uni);
            let map_in = Arc::clone(&map_uni);
            tokio::spawn(async move {
                let mut hdr = [0u8; 7];
                if rx.read_exact(&mut hdr).await.is_err() {
                    return;
                }
                if hdr[0] != MAGIC_AUTH_REQ || hdr[1] != KIND_UDP_JUMBO {
                    return;
                }
                let ch = hdr[2];
                let port = u16::from_be_bytes([hdr[3], hdr[4]]);
                let len = u16::from_be_bytes([hdr[5], hdr[6]]) as usize;
                let mut buf = vec![0u8; len];
                if rx.read_exact(&mut buf).await.is_err() {
                    return;
                }
                forward_udp_to_local(&conn_in, &cfg_in, &map_in, ch, port, &buf).await;
            });
        }
    });

    conn.closed().await;
    tcp_task.abort();
    dg_task.abort();
    uni_task.abort();
    Ok(())
}

// ========================= CLIENT LOOPBACK TUNNEL BRIDGE =========================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelDialMode {
    /// Race direct hole-punching and relay; iroh automatically migrates to direct when ready.
    Auto,
    /// Prefer direct P2P hole-punching (waits briefly for CallMeMaybe direct upgrade before returning).
    DirectPreferred,
    /// Strictly force traffic over Relay (`clear_ip_transports`), disallowing direct UDP paths.
    RelayOnly,
}

#[derive(Debug, Clone)]
pub struct TunnelPathStatus {
    pub link_mode: String, // "lan" | "campus" | "direct" | "relay"
    pub rtt_ms: Option<u32>,
    pub remote_addr: Option<String>,
    pub is_relay: bool,
}

pub fn classify_ip_addr(addr: &SocketAddr) -> &'static str {
    classify_ip_addr_with_rtt(addr, None)
}

pub fn classify_ip_addr_with_rtt(addr: &SocketAddr, rtt_ms: Option<u32>) -> &'static str {
    match addr.ip() {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            if v4.is_loopback() || (oct[0] == 192 && oct[1] == 168) {
                "lan"
            } else if oct[0] == 10 || (oct[0] == 172 && (16..=31).contains(&oct[1])) {
                "campus"
            } else if rtt_ms.map(|ms| ms <= 12).unwrap_or(false) {
                "campus"
            } else {
                "direct"
            }
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unique_local() || (v6.segments()[0] & 0xffc0 == 0xfe80) {
                "lan"
            } else if rtt_ms.map(|ms| ms <= 12).unwrap_or(false) {
                "campus"
            } else {
                "direct"
            }
        }
    }
}

pub fn inspect_connection_path(conn: &iroh::endpoint::Connection) -> TunnelPathStatus {
    let paths = conn.paths();
    let mut best_fallback = None;
    for p in paths.iter() {
        let selected = p.is_selected();
        let rtt = Some((p.rtt().as_millis() as u32).max(1));
        if let TransportAddr::Ip(sa) = p.remote_addr() {
            let mode = classify_ip_addr_with_rtt(sa, rtt).to_string();
            let st = TunnelPathStatus {
                link_mode: mode,
                rtt_ms: rtt,
                remote_addr: Some(sa.to_string()),
                is_relay: false,
            };
            if selected {
                return st;
            }
            best_fallback = Some(st);
        } else if p.is_relay() && (selected || best_fallback.is_none()) {
            let st = TunnelPathStatus {
                link_mode: "relay".into(),
                rtt_ms: rtt,
                remote_addr: None,
                is_relay: true,
            };
            if selected {
                return st;
            }
            best_fallback = Some(st);
        }
    }
    best_fallback.unwrap_or(TunnelPathStatus {
        link_mode: "relay".into(),
        rtt_ms: None,
        remote_addr: None,
        is_relay: true,
    })
}

/// An authenticated iroh connection pre-warmed in the background without binding any local
/// loopback ports yet, preventing TCP/UDP port collisions during live mid-session route switches.
pub struct PrewarmedTunnel {
    pub host_endpoint_id: String,
    pub conn: iroh::endpoint::Connection,
    pub owned_endpoint: Option<Endpoint>,
    pub dial_mode: TunnelDialMode,
    pub status: TunnelPathStatus,
}

impl PrewarmedTunnel {
    pub fn close(mut self) {
        self.conn.close(0u32.into(), b"prewarm_cancelled");
        if let Some(ep) = self.owned_endpoint.take() {
            tokio::spawn(async move {
                ep.close().await;
            });
        }
    }
}

pub struct TunnelBridge {
    pub local_ip: String,
    pub host_endpoint_id: String,
    pub conn: iroh::endpoint::Connection,
    owned_endpoint: Option<Endpoint>,
    dial_mode: TunnelDialMode,
    shutdown_tx: watch::Sender<bool>,
    tcp_bound_ports: Mutex<HashMap<u16, u16>>,
    udp_bound_ports: HashMap<u16, u16>,
    bind_ip: Ipv4Addr,
}

impl TunnelBridge {
    /// Dial and HMAC-authenticate an iroh connection without binding local loopback ports.
    pub async fn prewarm_connect(
        node: &P2pNode,
        host_endpoint_id_str: &str,
        direct_addrs: &[String],
        relay_url: Option<&str>,
        auth_key: &[u8; 32],
        dial_mode: TunnelDialMode,
    ) -> Result<PrewarmedTunnel, String> {
        let host_ep: EndpointId = host_endpoint_id_str
            .trim()
            .parse()
            .map_err(|e| format!("invalid host endpoint_id: {e}"))?;

        let (conn, owned_endpoint) = match dial_mode {
            TunnelDialMode::RelayOnly => {
                let (relay_ep, resolved_relay) = node.bind_relay_only_client(relay_url).await?;
                let mut addrs: Vec<TransportAddr> = Vec::new();
                if let Some(r_url) = resolved_relay {
                    addrs.push(TransportAddr::Relay(r_url));
                }
                let target_addr = EndpointAddr::from_parts(host_ep, addrs);
                let conn = tokio::time::timeout(
                    Duration::from_secs(9),
                    relay_ep.connect(target_addr, TUNNEL_ALPN),
                )
                .await
                .map_err(|_| "中继连接超时".to_string())?
                .map_err(|e| format!("中继连接失败: {e:#}"))?;
                (conn, Some(relay_ep))
            }
            TunnelDialMode::Auto | TunnelDialMode::DirectPreferred => {
                let mut addrs: Vec<TransportAddr> = direct_addrs
                    .iter()
                    .filter_map(|s| s.parse::<SocketAddr>().ok())
                    .filter(|sa| sa.port() != 0)
                    .map(TransportAddr::Ip)
                    .collect();

                if !node.direct_only {
                    if let Some(r_str) = relay_url.map(str::trim).filter(|s| !s.is_empty()) {
                        if let Ok(r_url) = r_str.parse::<RelayUrl>() {
                            addrs.push(TransportAddr::Relay(r_url));
                        }
                    } else if let Some(ref own_relay) = node.relay_url {
                        addrs.push(TransportAddr::Relay(own_relay.clone()));
                    }
                }

                let target_addr = EndpointAddr::from_parts(host_ep, addrs);
                let conn = tokio::time::timeout(
                    Duration::from_secs(8),
                    node.endpoint.connect(target_addr, TUNNEL_ALPN),
                )
                .await
                .map_err(|_| "iroh connect timed out".to_string())?
                .map_err(|e| format!("iroh connect failed: {e:#}"))?;
                (conn, None)
            }
        };

        // Stream #0 Workspace HMAC authentication
        let (mut send0, mut recv0) = conn
            .open_bi()
            .await
            .map_err(|e| format!("open auth stream: {e}"))?;
        let now = now_unix_secs();
        let hmac_tag = compute_tunnel_hmac(
            auth_key,
            node.endpoint_id().as_bytes(),
            host_ep.as_bytes(),
            now,
        );
        let mut frame = [0u8; 42];
        frame[0] = MAGIC_AUTH_REQ;
        frame[1] = KIND_AUTH;
        frame[2..10].copy_from_slice(&now.to_be_bytes());
        frame[10..42].copy_from_slice(&hmac_tag);
        send0
            .write_all(&frame)
            .await
            .map_err(|e| format!("send auth frame: {e}"))?;
        let _ = send0.finish();

        let mut reply = [0u8; 2];
        recv0
            .read_exact(&mut reply)
            .await
            .map_err(|e| format!("read auth reply: {e}"))?;
        if reply != [MAGIC_AUTH_REQ, AUTH_OK] {
            conn.close(2u32.into(), b"auth_rejected");
            if let Some(ep) = owned_endpoint {
                tokio::spawn(async move {
                    ep.close().await;
                });
            }
            return Err("远端拒绝接入：工作区口令不匹配".into());
        }

        // For DirectPreferred, allow a short settle window for iroh CallMeMaybe hole-punching to promote to direct IP
        let mut status = inspect_connection_path(&conn);
        if dial_mode == TunnelDialMode::DirectPreferred && status.is_relay {
            for _ in 0..12 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let next = inspect_connection_path(&conn);
                status = next;
                if !status.is_relay {
                    break;
                }
            }
        }

        Ok(PrewarmedTunnel {
            host_endpoint_id: host_endpoint_id_str.trim().to_string(),
            conn,
            owned_endpoint,
            dial_mode,
            status,
        })
    }

    pub async fn connect(
        node: &P2pNode,
        host_endpoint_id_str: &str,
        direct_addrs: &[String],
        relay_url: Option<&str>,
        auth_key: &[u8; 32],
        media_port: u16,
        sidecar_port: u16,
    ) -> Result<Self, String> {
        Self::connect_with_mode(
            node,
            host_endpoint_id_str,
            direct_addrs,
            relay_url,
            auth_key,
            media_port,
            sidecar_port,
            TunnelDialMode::Auto,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn connect_with_mode(
        node: &P2pNode,
        host_endpoint_id_str: &str,
        direct_addrs: &[String],
        relay_url: Option<&str>,
        auth_key: &[u8; 32],
        media_port: u16,
        sidecar_port: u16,
        dial_mode: TunnelDialMode,
    ) -> Result<Self, String> {
        let prewarmed = Self::prewarm_connect(
            node,
            host_endpoint_id_str,
            direct_addrs,
            relay_url,
            auth_key,
            dial_mode,
        )
        .await?;
        Self::activate_prewarmed(prewarmed, media_port, sidecar_port).await
    }

    pub async fn activate_prewarmed(
        prewarmed: PrewarmedTunnel,
        media_port: u16,
        sidecar_port: u16,
    ) -> Result<Self, String> {
        let PrewarmedTunnel {
            host_endpoint_id,
            conn,
            owned_endpoint,
            dial_mode,
            ..
        } = prewarmed;

        // Choose loopback bind IP: on Windows 127.0.0.0/8 is natively routed so 127.0.0.2 avoids
        // local Apollo conflicts cleanly; on macOS/Linux 127.0.0.1 is always routed and per-port ephemeral fallback is used.
        #[cfg(target_os = "windows")]
        let bind_ip = {
            let mut chosen = None;
            for cand in [Ipv4Addr::LOCALHOST, Ipv4Addr::new(127, 0, 0, 2), Ipv4Addr::new(127, 0, 0, 3)] {
                if let Ok(t1) = TcpListener::bind((cand, sidecar_port)).await {
                    drop(t1);
                    if TcpListener::bind((cand, media_port)).await.is_ok() {
                        chosen = Some(cand);
                        break;
                    }
                }
            }
            chosen.unwrap_or(Ipv4Addr::LOCALHOST)
        };
        #[cfg(not(target_os = "windows"))]
        let bind_ip = Ipv4Addr::LOCALHOST;

        let (shutdown_tx, shutdown_rx) = watch::channel(false);

        let tcp_ports = vec![
            sidecar_port,
            media_port.saturating_sub(5),
            media_port,
            media_port.saturating_add(1),
            media_port.saturating_add(21),
        ];
        let mut bound_tcp = HashMap::new();
        for p in tcp_ports {
            if let Ok(local_p) = Self::spawn_tcp_listener(conn.clone(), bind_ip, p, shutdown_rx.clone()).await {
                bound_tcp.insert(p, local_p);
            }
        }

        // UDP Video (1), Control (2), Audio (3)
        let udp_channels = [
            (1u8, media_port.saturating_add(9)),
            (2u8, media_port.saturating_add(10)),
            (3u8, media_port.saturating_add(11)),
        ];
        let mut udp_client_targets: HashMap<(u8, u16), (Arc<UdpSocket>, Arc<Mutex<Option<SocketAddr>>>)> =
            HashMap::new();
        let mut bound_udp = HashMap::new();
        for (ch, port) in udp_channels {
            let sock_res = match UdpSocket::bind((bind_ip, port)).await {
                Ok(s) => Ok(s),
                Err(_) => UdpSocket::bind((bind_ip, 0)).await,
            };
            if let Ok(sock) = sock_res {
                let actual_local = sock.local_addr().map(|a| a.port()).unwrap_or(port);
                bound_udp.insert(port, actual_local);
                let sock = Arc::new(sock);
                let last_client = Arc::new(Mutex::new(None));
                udp_client_targets.insert((ch, port), (Arc::clone(&sock), Arc::clone(&last_client)));

                let sock_tx = Arc::clone(&sock);
                let conn_tx = conn.clone();
                let mut rx_stop = shutdown_rx.clone();
                let client_ref = Arc::clone(&last_client);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    loop {
                        tokio::select! {
                            res = sock_tx.recv_from(&mut buf) => {
                                let Ok((n, src)) = res else { break };
                                if let Ok(mut g) = client_ref.lock() {
                                    *g = Some(src);
                                }
                                if send_udp_over_conn(&conn_tx, ch, port, &buf[..n]).await.is_err() {
                                    break;
                                }
                            }
                            _ = rx_stop.changed() => break,
                        }
                    }
                });
            }
        }

        let targets = Arc::new(udp_client_targets);
        // Relay server UDP packets -> local client socket
        let conn_dg = conn.clone();
        let targets_dg = Arc::clone(&targets);
        let mut dg_stop = shutdown_rx.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    res = conn_dg.read_datagram() => {
                        let Ok(dgram) = res else { break };
                        if dgram.len() < 4 { continue; }
                        let ch = dgram[0];
                        let port = u16::from_be_bytes([dgram[1], dgram[2]]);
                        if let Some((sock, last_cli)) = targets_dg.get(&(ch, port)) {
                            let target = last_cli.lock().ok().and_then(|g| *g);
                            if let Some(addr) = target {
                                let _ = sock.send_to(&dgram[3..], addr).await;
                            }
                        }
                    }
                    _ = dg_stop.changed() => break,
                }
            }
        });

        let conn_uni = conn.clone();
        let targets_uni = Arc::clone(&targets);
        let mut uni_stop = shutdown_rx;
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    res = conn_uni.accept_uni() => {
                        let Ok(mut rx) = res else { break };
                        let targets_in = Arc::clone(&targets_uni);
                        tokio::spawn(async move {
                            let mut hdr = [0u8; 7];
                            if rx.read_exact(&mut hdr).await.is_err() { return; }
                            if hdr[0] != MAGIC_AUTH_REQ || hdr[1] != KIND_UDP_JUMBO { return; }
                            let ch = hdr[2];
                            let port = u16::from_be_bytes([hdr[3], hdr[4]]);
                            let len = u16::from_be_bytes([hdr[5], hdr[6]]) as usize;
                            let mut buf = vec![0u8; len];
                            if rx.read_exact(&mut buf).await.is_err() { return; }
                            if let Some((sock, last_cli)) = targets_in.get(&(ch, port)) {
                                let target = last_cli.lock().ok().and_then(|g| *g);
                                if let Some(addr) = target {
                                    let _ = sock.send_to(&buf, addr).await;
                                }
                            }
                        });
                    }
                    _ = uni_stop.changed() => break,
                }
            }
        });

        Ok(Self {
            local_ip: bind_ip.to_string(),
            host_endpoint_id,
            conn,
            owned_endpoint,
            dial_mode,
            shutdown_tx,
            tcp_bound_ports: Mutex::new(bound_tcp),
            udp_bound_ports: bound_udp,
            bind_ip,
        })
    }

    async fn spawn_tcp_listener(
        conn: iroh::endpoint::Connection,
        bind_ip: Ipv4Addr,
        remote_port: u16,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> Result<u16, String> {
        let listener = match TcpListener::bind((bind_ip, remote_port)).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind((bind_ip, 0))
                .await
                .map_err(|e| format!("bind {bind_ip}:0 (for {remote_port}): {e}"))?,
        };
        let local_port = listener
            .local_addr()
            .map(|a| a.port())
            .unwrap_or(remote_port);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    res = listener.accept() => {
                        let Ok((mut tcp_stream, _)) = res else { break };
                        let conn_c = conn.clone();
                        tokio::spawn(async move {
                            let Ok((mut tx, rx)) = conn_c.open_bi().await else {
                                return;
                            };
                            let mut hdr = [MAGIC_AUTH_REQ, KIND_TCP_PROXY, 0, 0];
                            hdr[2..4].copy_from_slice(&remote_port.to_be_bytes());
                            if tx.write_all(&hdr).await.is_err() {
                                return;
                            }
                            let mut joined = tokio::io::join(rx, tx);
                            let _ = tokio::io::copy_bidirectional(&mut tcp_stream, &mut joined).await;
                        });
                    }
                    _ = shutdown_rx.changed() => break,
                }
            }
        });
        Ok(local_port)
    }

    pub fn local_tcp_port(&self, remote_port: u16) -> u16 {
        self.tcp_bound_ports
            .lock()
            .ok()
            .and_then(|g| g.get(&remote_port).copied())
            .unwrap_or(remote_port)
    }

    pub fn local_udp_port(&self, remote_port: u16) -> u16 {
        self.udp_bound_ports
            .get(&remote_port)
            .copied()
            .unwrap_or(remote_port)
    }

    /// Ensure an extra TCP port (e.g., dynamically reported RTSP port) is forwarded locally.
    pub async fn ensure_tcp_port(&self, remote_port: u16) -> Result<u16, String> {
        if let Some(&existing) = self.tcp_bound_ports.lock().unwrap().get(&remote_port) {
            return Ok(existing);
        }
        let local_port = Self::spawn_tcp_listener(
            self.conn.clone(),
            self.bind_ip,
            remote_port,
            self.shutdown_tx.subscribe(),
        )
        .await?;
        self.tcp_bound_ports
            .lock()
            .unwrap()
            .insert(remote_port, local_port);
        Ok(local_port)
    }

    pub fn path_status(&self) -> TunnelPathStatus {
        inspect_connection_path(&self.conn)
    }

    pub fn dial_mode(&self) -> TunnelDialMode {
        self.dial_mode
    }

    pub fn is_closed(&self) -> bool {
        self.conn.close_reason().is_some()
    }
}

impl Drop for TunnelBridge {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
        self.conn.close(0u32.into(), b"bridge_dropped");
        if let Some(ep) = self.owned_endpoint.take() {
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                rt.spawn(async move {
                    ep.close().await;
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_header_injection_replaces_existing_token_and_preserves_body() {
        let raw = b"POST /v1/clipboard HTTP/1.1\r\nHost: 127.0.0.1:27995\r\nAuthorization: Bearer evil-spoof\r\nX-FastDesk-Token: spoof\r\nConnection: keep-alive\r\nContent-Length: 5\r\n\r\nhello";
        let out = inject_sidecar_auth_headers(raw, "REAL-LOCAL-SECRET");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("Authorization: Bearer REAL-LOCAL-SECRET\r\n"));
        assert!(text.contains("X-FastDesk-Token: REAL-LOCAL-SECRET\r\n"));
        assert!(!text.contains("spoof"));
        assert!(!text.contains("evil-spoof"));
        assert!(text.contains("Connection: close\r\n"));
        assert!(!text.contains("keep-alive"));
        assert!(text.ends_with("\r\n\r\nhello"));
    }
}

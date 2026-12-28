use crate::crypto::{compute_tunnel_hmac, verify_tunnel_hmac};
use crate::phys_transport::{decode_phys_addr, encode_phys_addr, FastDeskPhysTransport};
use crate::portmap::{map_udp_port, release_udp_port, PortMapLease};
use crate::punch::{
    handle_incoming_punch, initiate_birthday_punch, LocalNatSummary, PunchContext, PUNCH_ALPN,
};
use bytes::Bytes;
use iroh::address_lookup::memory::MemoryLookup;
use iroh::endpoint::presets;
use iroh::endpoint::transports::CustomTransport;
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey};
use fastdesk_udp_relay::{iroh::relay_name, UdpRelay};
use iroh_base::{CustomAddr, RelayUrl, TransportAddr};
use iroh_relay::tls::CaTlsConfig;
use iroh_relay::{RelayConfig, RelayMap, RelayQuicConfig};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{watch, Mutex as AsyncMutex, Semaphore};

pub const TUNNEL_ALPN: &[u8] = b"fastdesk/tunnel/1";
pub const CORE_ALPN: &[u8] = b"fastdesk-core/1";

/// Optional host-side handler for incoming `CORE_ALPN` (`fastdesk-core/1`) QUIC connections
/// multiplexed on the same `iroh::Endpoint` as legacy `TUNNEL_ALPN`.
pub type CoreConnDispatcher =
    Arc<dyn Fn(iroh::endpoint::Connection, [u8; 32]) + Send + Sync + 'static>;

const MAGIC_AUTH_REQ: u8 = 0xFD;
const KIND_AUTH: u8 = 0x00;
const KIND_TCP_PROXY: u8 = 0x01;
const KIND_UDP_JUMBO: u8 = 0x02;
const AUTH_OK: u8 = 0x01;
const AUTH_DENY: u8 = 0xFF;

fn insecure_qad_tls_config() -> CaTlsConfig {
    use rustls::{
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::CryptoProvider,
        pki_types::{CertificateDer, ServerName, UnixTime},
        DigitallySignedStruct, Error as RustlsError, SignatureScheme,
    };

    #[derive(Debug)]
    struct QadSkipVerify {
        provider: Arc<CryptoProvider>,
    }

    impl ServerCertVerifier for QadSkipVerify {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, RustlsError> {
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, RustlsError> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, RustlsError> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.provider
                .signature_verification_algorithms
                .supported_schemes()
        }
    }

    CaTlsConfig::custom_server_cert_verifier(Arc::new(|provider| {
        Ok(Arc::new(QadSkipVerify { provider }))
    }))
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// On Windows, return the canonical Host EndpointId owned by `FastDeskService` / `fastdesk-sidecar`
/// (`C:\ProgramData\FastDesk\p2p_identity.key`) without binding it, so the interactive user-session
/// desktop UI can use its own separate client identity key without kicking the SYSTEM host service
/// off the relay server.
pub fn read_windows_service_host_endpoint_id() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
        let shared = PathBuf::from(pd).join("FastDesk").join("p2p_identity.key");
        let bytes = fs::read(&shared).ok()?;
        if bytes.len() == 32 {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            return Some(SecretKey::from_bytes(&arr).public().to_string());
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Where this process keeps its local files: ProgramData for the Windows service.
pub(crate) fn diag_dir() -> Option<PathBuf> {
    if let Some(custom) = std::env::var("FASTDESK_DATA_DIR").ok().filter(|d| !d.trim().is_empty()) {
        return Some(PathBuf::from(custom.trim()));
    }
    #[cfg(target_os = "windows")]
    if std::env::var("USERNAME").is_ok_and(|u| u.ends_with('$') || u.eq_ignore_ascii_case("SYSTEM")) {
        return Some(PathBuf::from(std::env::var("ProgramData").ok()?).join("FastDesk"));
    }
    Some(dirs::data_local_dir()?.join("FastDesk"))
}

pub fn load_or_create_secret_key(path: Option<&Path>) -> Result<SecretKey, String> {
    let target = path.map(PathBuf::from).unwrap_or_else(|| {
        if let Ok(custom) = std::env::var("FASTDESK_DATA_DIR") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("p2p_identity.key");
            }
        }
        #[cfg(target_os = "windows")]
        {
            let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
            let shared = PathBuf::from(pd).join("FastDesk").join("p2p_identity.key");
            let is_system = std::env::var("USERNAME")
                .map(|u| u.ends_with('$') || u.eq_ignore_ascii_case("SYSTEM"))
                .unwrap_or(false);
            // Only the SYSTEM host service uses ProgramData\p2p_identity.key by default;
            // interactive desktop UI processes use a dedicated p2p_client_identity.key so
            // they never collide with the SYSTEM service even on upgrades where LocalAppData
            // previously held a copy of ProgramData\p2p_identity.key.
            if is_system {
                return shared;
            }
            if shared.exists() {
                return dirs::data_local_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("FastDesk")
                    .join("p2p_client_identity.key");
            }
        }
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
    let tmp = target.with_extension(format!("tmp.{}", std::process::id()));
    {
        use std::io::Write;
        let mut f = fs::File::create(&tmp).map_err(|e| format!("create p2p key tmp: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
        }
        f.write_all(&key.to_bytes())
            .map_err(|e| format!("write p2p key: {e}"))?;
        let _ = f.sync_all();
    }
    fs::rename(&tmp, &target).map_err(|e| format!("rename p2p key: {e}"))?;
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

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct NatRouteDiagnostics {
    pub nat_type: String,
    pub is_symmetric: bool,
    pub portmap_protocol: Option<String>,
    pub mapped_addr: Option<String>,
    pub stun_addr: Option<String>,
    pub predicted_addrs: Vec<String>,
    pub phys_udp_addr: Option<String>,
    pub ipv6_addrs: Vec<String>,
    pub relay_selected: Option<String>,
    pub last_refresh_unix: u64,
}

struct WatcherAbortGuard(tokio::task::JoinHandle<()>);
impl Drop for WatcherAbortGuard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn is_loopback_relay_url(url: &RelayUrl) -> bool {
    url.host_str()
        .map(|h| h.eq_ignore_ascii_case("localhost") || h == "127.0.0.1" || h == "::1")
        .unwrap_or(false)
}

fn is_insecure_relay_url(url: &RelayUrl, force_insecure: bool) -> bool {
    let host_is_ip = url
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).parse::<IpAddr>().is_ok())
        .unwrap_or(false);
    force_insecure || url.as_str().to_ascii_lowercase().starts_with("http://") || host_is_ip
}

async fn send_relay_probe_get(client: &reqwest::Client, url: &str) -> Option<u32> {
    let t0 = Instant::now();
    let resp = client.get(url).send().await.ok()?;
    let status = resp.status().as_u16();
    if status < 500 && status != 404 && status != 405 {
        Some((t0.elapsed().as_millis() as u32).max(1))
    } else {
        None
    }
}

pub async fn probe_relay_http_rtt(url: &RelayUrl, proxy_url: Option<&reqwest::Url>) -> Option<u32> {
    let mut b = reqwest::Client::builder()
        .timeout(Duration::from_millis(2000))
        .danger_accept_invalid_certs(true);
    if let Some(pu) = proxy_url {
        if let Ok(p) = reqwest::Proxy::all(pu.as_str()) {
            b = b.proxy(p);
        }
    } else {
        b = b.no_proxy();
    }
    let client = b.build().ok()?;
    let base = url.as_str().trim_end_matches('/');
    let probe_204 = format!("{base}/generate_204");
    if let Some(rtt) = send_relay_probe_get(&client, &probe_204).await {
        return Some(rtt);
    }
    let t0 = Instant::now();
    let resp = client.get(url.as_str()).send().await.ok()?;
    let status = resp.status().as_u16();
    if status < 500 {
        Some((t0.elapsed().as_millis() as u32).max(1))
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RelayTransportChoice {
    PhysicalBypass,
    DefaultRoute,
    SystemProxy,
}

/// The other subnets this computer is in: further physical adapters, and VPNs whose devices
/// can only be reached through them.
fn side_subnets(
    report: &fastdesk_transport::net_bypass::NetworkBypassReport,
    primary: Ipv4Addr,
) -> Vec<(Ipv4Addr, u8)> {
    let mut out: Vec<(Ipv4Addr, u8)> = Vec::new();
    let physical = report.all_nics.iter().map(|nic| (nic.ip, nic.prefix_len));
    for (ip, prefix_len) in physical.chain(report.tunnel_subnets.iter().copied()) {
        let usable = (1..=32).contains(&prefix_len) && !ip.is_loopback() && !ip.is_unspecified();
        if usable && ip != primary && out.iter().all(|(seen, _)| *seen != ip) {
            out.push((ip, prefix_len));
        }
    }
    out
}

const PHYSICAL_PREFERENCE_MARGIN_MS: u32 = 30;
/// HTTP CONNECT system proxies disable Relay QUIC and UDP relay and suffer severe
/// TCP head-of-line stalls under jitter. Only prefer `SystemProxy` over a working
/// `PhysicalBypass` when the physical NIC is genuinely congested or unreachable.
const PHYSICAL_OVER_PROXY_MARGIN_MS: u32 = 120;
const DEFAULT_OVER_PROXY_MARGIN_MS: u32 = 25;

fn choose_best_relay_route(
    phys_score: Option<u32>,
    default_score: Option<u32>,
    proxy_score: Option<u32>,
) -> RelayTransportChoice {
    let best_alt: Option<(RelayTransportChoice, u32)> = match (default_score, proxy_score) {
        (Some(d), Some(p)) => {
            if p.saturating_add(DEFAULT_OVER_PROXY_MARGIN_MS) < d {
                Some((RelayTransportChoice::SystemProxy, p))
            } else {
                Some((RelayTransportChoice::DefaultRoute, d))
            }
        }
        (Some(d), None) => Some((RelayTransportChoice::DefaultRoute, d)),
        (None, Some(p)) => Some((RelayTransportChoice::SystemProxy, p)),
        (None, None) => None,
    };

    match (phys_score, best_alt) {
        (Some(phys), Some((alt_choice, alt_score))) => {
            let margin = match alt_choice {
                RelayTransportChoice::SystemProxy => PHYSICAL_OVER_PROXY_MARGIN_MS,
                _ => PHYSICAL_PREFERENCE_MARGIN_MS,
            };
            if alt_score.saturating_add(margin) < phys {
                alt_choice
            } else {
                RelayTransportChoice::PhysicalBypass
            }
        }
        (Some(_), None) => RelayTransportChoice::PhysicalBypass,
        (None, Some((alt_choice, _))) => alt_choice,
        (None, None) => RelayTransportChoice::DefaultRoute,
    }
}

/// Perform a multi-shot keep-alive probe (`cold` TCP+TLS setup + median of up to 3 `warm`
/// keep-alive RTTs) so a single transient latency spike on the physical NIC does not
/// falsely flip relay traffic onto an HTTP CONNECT proxy.
async fn probe_relay_path_score(
    url: &RelayUrl,
    proxy_url: Option<&reqwest::Url>,
) -> Option<u32> {
    let mut b = reqwest::Client::builder()
        .timeout(Duration::from_millis(2200))
        .danger_accept_invalid_certs(true);
    if let Some(pu) = proxy_url {
        if let Ok(p) = reqwest::Proxy::all(pu.as_str()) {
            b = b.proxy(p);
        } else {
            return None;
        }
    } else {
        b = b.no_proxy();
    }
    let client = b.build().ok()?;
    let base = url.as_str().trim_end_matches('/');
    let probe_204 = format!("{base}/generate_204");
    let (target, cold_ms) = if let Some(ms) = send_relay_probe_get(&client, &probe_204).await {
        (probe_204, ms)
    } else {
        let t0 = Instant::now();
        let resp = client.get(url.as_str()).send().await.ok()?;
        if resp.status().as_u16() >= 500 {
            return None;
        }
        (url.as_str().to_string(), (t0.elapsed().as_millis() as u32).max(1))
    };

    let mut warm_samples: Vec<u32> = Vec::with_capacity(3);
    for _ in 0..3 {
        if let Some(ms) = send_relay_probe_get(&client, &target).await {
            warm_samples.push(ms);
        } else {
            break;
        }
    }
    let warm_ms = if warm_samples.is_empty() {
        cold_ms.saturating_mul(2)
    } else {
        warm_samples.sort_unstable();
        warm_samples[warm_samples.len() / 2]
    };
    Some(warm_ms.saturating_add(cold_ms / 4).max(1))
}

pub async fn probe_relay_urls_rtt(
    urls: &[String],
    proxy_url: Option<&reqwest::Url>,
) -> HashMap<String, Option<u32>> {
    let mut unique: Vec<String> = Vec::new();
    for raw in urls {
        let norm = fastdesk_proto::normalize_relay_url(raw);
        if !norm.is_empty() && !unique.contains(&norm) {
            unique.push(norm);
        }
    }
    let mut out = HashMap::new();
    let mut set = tokio::task::JoinSet::new();
    for norm in unique {
        let parsed = norm.parse::<RelayUrl>().ok();
        let pc = proxy_url.cloned();
        set.spawn(async move {
            let Some(u) = parsed else {
                return (norm, None);
            };
            if is_loopback_relay_url(&u) {
                return (norm, Some(1));
            }
            let rtt = probe_relay_http_rtt(&u, pc.as_ref()).await;
            (norm, rtt)
        });
    }
    while let Some(res) = set.join_next().await {
        if let Ok((norm, rtt)) = res {
            out.insert(norm, rtt);
        }
    }
    out
}

fn lookup_relay_invite<'a>(
    url: &RelayUrl,
    relay_invites: &'a HashMap<String, String>,
    fallback: Option<&'a str>,
) -> Option<&'a str> {
    let norm = fastdesk_proto::normalize_relay_url(url.as_str());
    relay_invites
        .get(&norm)
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(fallback)
}

/// The same relay over UDP, at the same port number. It is an extra: many relays do not have it,
/// and some networks block it.
fn start_udp_relay(
    url: &RelayUrl,
    key: &SecretKey,
    invite: Option<String>,
    listed: bool,
    physical: Option<&fastdesk_transport::net_bypass::PhysicalNic>,
) -> Option<Arc<UdpRelay>> {
    let nic = physical.cloned();
    Some(Arc::new(UdpRelay::start(fastdesk_udp_relay::Config {
        name: fastdesk_proto::normalize_relay_url(url.as_str()),
        host: url.host_str()?.trim_matches(['[', ']']).into(),
        port: url.port_or_known_default()?,
        key: key.clone(),
        invite,
        listed,
        bind: nic.map(|nic| -> fastdesk_udp_relay::client::Bind {
            Arc::new(move |to: SocketAddr| match to {
                SocketAddr::V4(_) => fastdesk_transport::net_bypass::bind_udp_with_physical_bypass(nic.ip, Some(&nic)),
                SocketAddr::V6(_) => std::net::UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)),
            })
        }),
    })))
}

/// The address of a device at a relay over UDP, if both are there.
async fn at_udp_relay_bounded(
    relay: Option<&Arc<UdpRelay>>,
    device: &EndpointId,
    max_wait: Duration,
    require_ready: bool,
) -> Option<TransportAddr> {
    let relay = relay?;
    if require_ready && relay.status() != fastdesk_udp_relay::Status::Ready {
        return None;
    }
    let link = tokio::time::timeout(max_wait, relay.find(device))
        .await
        .ok()?
        .ok()??;
    Some(TransportAddr::Custom(relay.address(link)))
}

async fn at_udp_relay(relay: Option<&Arc<UdpRelay>>, device: &EndpointId) -> Option<TransportAddr> {
    at_udp_relay_bounded(relay, device, Duration::from_millis(500), false).await
}

/// Only wrap physical/public/LAN IPv4 targets on `FastDeskPhysTransport` (`IP_BOUND_IF`).
/// Tailscale CGNAT (`100.64.0.0/10`) and proxy fake-IPs (`198.18.0.0/15`) can only be
/// reached via their tunnel interfaces (`TransportAddr::Ip`), never out the physical NIC.
fn should_encode_phys_ipv4(ip: Ipv4Addr) -> bool {
    fastdesk_transport::net_bypass::is_usable_physical_ipv4(ip)
}

/// How long to let `iroh` finish CallMeMaybe + DISCO + QUIC path validation before locking
/// in a relay path. Returns `Duration::ZERO` immediately if direct punching is already known
/// to be blocked or the caller requested `RelayOnly`.
pub(crate) fn direct_settle_budget(
    dial_mode: TunnelDialMode,
    relay_rtt_ms: Option<u32>,
    punch_blocked: bool,
) -> Duration {
    if dial_mode == TunnelDialMode::RelayOnly || punch_blocked {
        return Duration::ZERO;
    }
    let rtt = relay_rtt_ms.unwrap_or(150);
    let ms = match dial_mode {
        TunnelDialMode::Auto => rtt.saturating_mul(6).clamp(1500, 3000),
        TunnelDialMode::DirectPreferred => rtt.saturating_mul(7).clamp(2200, 3600),
        TunnelDialMode::RelayOnly => 0,
    };
    Duration::from_millis(ms as u64)
}

async fn select_custom_or_default_relay(
    candidates: &[RelayUrl],
    invite_code: Option<&str>,
    relay_selection_mode: &str,
    relay_invites: &HashMap<String, String>,
    force_insecure: bool,
    proxy_url: Option<&reqwest::Url>,
    allow_relay_quic: bool,
) -> (RelayMode, Option<RelayUrl>, Option<String>, bool) {
    if candidates.is_empty() {
        return (
            RelayMode::Default,
            None,
            Some("iroh-default".to_string()),
            false,
        );
    }
    if relay_selection_mode.eq_ignore_ascii_case("manual")
        || (candidates.len() == 1 && is_loopback_relay_url(&candidates[0]))
    {
        let u = candidates[0].clone();
        let mut rcfg = RelayConfig::new(u.clone(), allow_relay_quic.then(RelayQuicConfig::default));
        if let Some(code) = lookup_relay_invite(&u, relay_invites, invite_code) {
            rcfg = rcfg.with_auth_token(code);
        }
        let insecure = is_insecure_relay_url(&u, force_insecure);
        let label = Some(u.to_string());
        return (RelayMode::Custom(rcfg.into()), Some(u), label, insecure);
    }

    let mut set = tokio::task::JoinSet::new();
    for (idx, u) in candidates.iter().enumerate() {
        let uc = u.clone();
        let pc = proxy_url.cloned();
        set.spawn(async move {
            if is_loopback_relay_url(&uc) {
                return Some((idx, uc, 1u32));
            }
            let rtt = probe_relay_http_rtt(&uc, pc.as_ref()).await?;
            Some((idx, uc, rtt))
        });
    }
    let mut best: Option<(usize, RelayUrl, u32)> = None;
    while let Some(res) = set.join_next().await {
        if let Ok(Some((idx, u, rtt))) = res {
            let better = best
                .as_ref()
                .map(|(_, _, b_rtt)| rtt < *b_rtt)
                .unwrap_or(true);
            if better {
                best = Some((idx, u, rtt));
            }
        }
    }

    if let Some((_, u, rtt)) = best {
        let mut rcfg = RelayConfig::new(u.clone(), allow_relay_quic.then(RelayQuicConfig::default));
        if let Some(code) = lookup_relay_invite(&u, relay_invites, invite_code) {
            rcfg = rcfg.with_auth_token(code);
        }
        let insecure = is_insecure_relay_url(&u, force_insecure);
        let label = Some(format!("{u} ({rtt}ms)"));
        (RelayMode::Custom(rcfg.into()), Some(u), label, insecure)
    } else {
        tracing::warn!("custom relay candidate(s) unreachable within 2000ms; falling back to default iroh relays");
        (
            RelayMode::Default,
            None,
            Some("iroh-default (failover)".to_string()),
            false,
        )
    }
}

pub struct P2pNode {
    pub endpoint: Endpoint,
    pub relay_url: Option<RelayUrl>,
    pub secret_key: SecretKey,
    pub invite_code: Option<String>,
    pub relay_invites: Arc<Mutex<HashMap<String, String>>>,
    pub direct_only: bool,
    pub bound_physical_nic: Option<String>,
    pub bound_physical_ip: Option<Ipv4Addr>,
    /// The physical address to use while a VPN is on, as it was when this node started.
    address_off_vpn: Option<Ipv4Addr>,
    pub phys_transport: Option<Arc<FastDeskPhysTransport>>,
    udp_relay: Option<Arc<UdpRelay>>,
    memory_lookup: MemoryLookup,
    nat_state: Arc<Mutex<LocalNatSummary>>,
    diagnostics: Arc<Mutex<NatRouteDiagnostics>>,
    punch_cooldowns: Arc<AsyncMutex<HashMap<[u8; 32], Instant>>>,
    portmap_leases: Arc<AsyncMutex<Vec<PortMapLease>>>,
    _relay_proxy: Option<crate::relay_proxy::PhysicalBypassProxy>,
    relay_proxy_url: Option<reqwest::Url>,
    allow_relay_quic: bool,
    _watcher_task: Option<WatcherAbortGuard>,
}

impl Drop for P2pNode {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.portmap_leases.try_lock() {
            if guard.is_empty() {
                return;
            }
            let leases: Vec<PortMapLease> = guard.drain(..).collect();
            if let Some(nic) = fastdesk_transport::net_bypass::inspect_network_bypass().primary_nic {
                if let Ok(rt) = tokio::runtime::Handle::try_current() {
                    rt.spawn(async move {
                        for l in leases {
                            release_udp_port(&l, &nic).await;
                        }
                    });
                }
            }
        }
    }
}

impl P2pNode {
    pub async fn bind(opts: NodeOptions) -> Result<Self, String> {
        Self::bind_multi(opts, Vec::new(), "auto".into(), HashMap::new()).await
    }

    pub async fn bind_multi(
        opts: NodeOptions,
        relay_candidates: Vec<String>,
        relay_selection_mode: String,
        relay_invites: HashMap<String, String>,
    ) -> Result<Self, String> {
        let secret_key = if opts.ephemeral_key {
            SecretKey::from_bytes(&rand::random::<[u8; 32]>())
        } else {
            load_or_create_secret_key(opts.key_path.as_deref())?
        };

        let make_transport_cfg = || {
            iroh::endpoint::QuicTransportConfig::builder()
                // Bounded stream & connection flow-control windows: 1 MiB / 2 MiB still sustains
                // >800 Mbps on 10ms LAN and >160 Mbps on 50ms Direct WAN, while capping worst-case
                // in-flight GOP stream bufferbloat on congested Relay paths by 16x (16 MiB -> 1 MiB).
                .stream_receive_window((1024 * 1024u32).into())
                .receive_window((2 * 1024 * 1024u32).into())
                .send_window(1024 * 1024)
                .initial_rtt(Duration::from_millis(60))
                .congestion_controller_factory(Arc::<crate::congestion::Steady>::default())
                .datagram_receive_buffer_size(Some(4 * 1024 * 1024))
                .datagram_send_buffer_size(2 * 1024 * 1024)
                .max_concurrent_uni_streams(512u32.into())
                .default_path_keep_alive_interval(PATH_KEEPALIVE_INTERVAL)
                .allow_spin(true)
                .build()
        };

        let clean_invite = opts
            .invite_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let mut normalized_invites = HashMap::new();
        for (raw_u, inv) in relay_invites {
            let nu = fastdesk_proto::normalize_relay_url(&raw_u);
            let ci = inv.trim().to_string();
            if !nu.is_empty() && !ci.is_empty() {
                normalized_invites.insert(nu, ci);
            }
        }

        let mut parsed_candidates: Vec<RelayUrl> = Vec::new();
        let mut seen_urls: HashSet<String> = HashSet::new();
        if !opts.direct_only {
            let mut raw_entries: Vec<String> = Vec::new();
            if let Some(raw_list) = opts.relay_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                for item in raw_list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    raw_entries.push(item.to_string());
                }
            }
            for item in relay_candidates {
                let t = item.trim();
                if !t.is_empty() {
                    raw_entries.push(t.to_string());
                }
            }
            for item in &raw_entries {
                match item.parse::<RelayUrl>() {
                    Ok(u) => {
                        let norm = fastdesk_proto::normalize_relay_url(u.as_str());
                        if seen_urls.insert(norm) {
                            parsed_candidates.push(u);
                        }
                    }
                    Err(e) => {
                        if parsed_candidates.is_empty() && raw_entries.len() == 1 {
                            return Err(format!("invalid relay url {item}: {e}"));
                        }
                        tracing::warn!(url = item, error = %e, "ignoring invalid relay URL candidate");
                    }
                }
            }
        }

        let all_loopback_relays = !parsed_candidates.is_empty()
            && parsed_candidates.iter().all(is_loopback_relay_url);

        // Adaptively select the fastest healthy transport path to the relay when a VPN/TUN
        // (e.g. CorpLink / WireGuard) or system HTTP proxy (e.g. Clash) is active:
        // - In regions where physical NIC direct access is fast (e.g. HK LAN -> HK relay),
        //   `PhysicalBypassProxy` wins and bypasses VPN/proxy overhead.
        // - When physical ISP routing is congested/lossy (e.g. Mainland 163 -> HK relay) while
        //   the VPN default route or system HTTP proxy is cleanly faster, automatically route
        //   relay & rendezvous traffic over the faster path instead of pinning to the degraded NIC.
        let bypass = fastdesk_transport::net_bypass::inspect_network_bypass();
        let mut bound_physical_nic = None;
        let mut bound_physical_ip = None;

        let route_override = std::env::var("FASTDESK_RELAY_ROUTE")
            .ok()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let disable_vpn_bypass = std::env::var("FASTDESK_DISABLE_VPN_BYPASS")
            .ok()
            .map(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);

        let probe_target_url: Option<RelayUrl> = if !opts.direct_only && !all_loopback_relays {
            parsed_candidates
                .iter()
                .find(|u| !is_loopback_relay_url(u))
                .cloned()
                .or_else(|| fastdesk_proto::DEFAULT_PUBLIC_RELAY_URL.parse::<RelayUrl>().ok())
        } else {
            None
        };

        let mut relay_proxy: Option<crate::relay_proxy::PhysicalBypassProxy> = None;
        let mut relay_proxy_url: Option<reqwest::Url> = None;
        let mut use_physical_udp_bypass = bypass.vpn_active && !disable_vpn_bypass;
        let mut allow_relay_quic = true;
        // The relay may be faster through the VPN or a proxy. That says nothing about direct
        // connections, so those are measured on their own.
        let udp_paths = bypass
            .primary_nic
            .clone()
            .filter(|_| use_physical_udp_bypass && !all_loopback_relays && !opts.ephemeral_key)
            .filter(|_| route_override.is_none())
            .map(|nic| tokio::spawn(crate::stun::compare_udp_paths(nic)));

        if !opts.direct_only && !all_loopback_relays && !opts.ephemeral_key {
            let system_proxy = crate::relay_proxy::detect_system_http_proxy();
            let wants_physical_candidate =
                bypass.vpn_active && !disable_vpn_bypass && bypass.primary_nic.is_some();

            if wants_physical_candidate || system_proxy.is_some() || route_override.is_some() {
                let phys_candidate = if wants_physical_candidate
                    || route_override.as_deref() == Some("physical")
                {
                    if let Some(ref primary) = bypass.primary_nic {
                        crate::relay_proxy::start_physical_bypass_proxy(primary.clone()).await
                    } else {
                        None
                    }
                } else {
                    None
                };

                let chosen = match route_override.as_deref() {
                    Some("physical") if phys_candidate.is_some() => {
                        RelayTransportChoice::PhysicalBypass
                    }
                    Some("proxy") if system_proxy.is_some() => RelayTransportChoice::SystemProxy,
                    Some("default") => RelayTransportChoice::DefaultRoute,
                    _ => {
                        if let Some(ref probe_u) = probe_target_url {
                            let phys_u = phys_candidate.as_ref().map(|p| p.url.clone());
                            let phys_nic = bypass.primary_nic.clone();
                            let sys_u = system_proxy.clone();
                            let (phys_score, default_score, proxy_score) = tokio::join!(
                                async {
                                    if phys_u.is_some() {
                                        if probe_u.scheme().eq_ignore_ascii_case("http") {
                                            if let (Some(ref nic), Ok(req_u)) =
                                                (&phys_nic, reqwest::Url::parse(probe_u.as_str()))
                                            {
                                                if let Some(s) = crate::relay_proxy::probe_http_path_via_physical_nic(&req_u, nic).await {
                                                    return Some(s);
                                                }
                                            }
                                        }
                                        probe_relay_path_score(probe_u, phys_u.as_ref()).await
                                    } else {
                                        None
                                    }
                                },
                                async { probe_relay_path_score(probe_u, None).await },
                                async {
                                    if let Some(ref su) = sys_u {
                                        probe_relay_path_score(probe_u, Some(su)).await
                                    } else {
                                        None
                                    }
                                }
                            );
                            let picked =
                                choose_best_relay_route(phys_score, default_score, proxy_score);
                            tracing::info!(
                                relay = %probe_u,
                                phys_score = ?phys_score,
                                default_score = ?default_score,
                                proxy_score = ?proxy_score,
                                system_proxy = ?system_proxy.as_ref().map(|u| u.as_str()),
                                vpn_active = bypass.vpn_active,
                                chosen = ?picked,
                                "adaptive relay transport path selection complete"
                            );
                            picked
                        } else if phys_candidate.is_some() {
                            RelayTransportChoice::PhysicalBypass
                        } else {
                            RelayTransportChoice::DefaultRoute
                        }
                    }
                };

                match chosen {
                    RelayTransportChoice::PhysicalBypass => {
                        if let Some(p) = phys_candidate {
                            relay_proxy_url = Some(p.url.clone());
                            relay_proxy = Some(p);
                            use_physical_udp_bypass = bypass.vpn_active;
                            allow_relay_quic = true;
                        }
                    }
                    RelayTransportChoice::DefaultRoute => {
                        drop(phys_candidate);
                        relay_proxy = None;
                        relay_proxy_url = None;
                        use_physical_udp_bypass = false;
                        allow_relay_quic = true;
                    }
                    RelayTransportChoice::SystemProxy => {
                        drop(phys_candidate);
                        relay_proxy = None;
                        relay_proxy_url = system_proxy;
                        use_physical_udp_bypass = false;
                        allow_relay_quic = false;
                    }
                }
            }
        }

        if let Some((physical, system)) = match udp_paths {
            Some(task) => task.await.ok(),
            None => None,
        } {
            let relay_off_vpn = use_physical_udp_bypass;
            use_physical_udp_bypass =
                crate::stun::prefers_physical(&physical, &system, relay_off_vpn);
            let times = |replies: &crate::stun::Replies| {
                let mut ms: Vec<u32> = replies.values().copied().collect();
                ms.sort_unstable();
                ms
            };
            crate::diag::note(&format!(
                "network: VPN on, direct connections {} it. Replies in ms: outside {:?}, through it {:?}. Relay {}",
                if use_physical_udp_bypass { "avoid" } else { "go through" },
                times(&physical),
                times(&system),
                if relay_off_vpn { "outside" } else { "through the VPN or a proxy" },
            ));
        }

        let (relay_mode, custom_relay_url, relay_selected_label, use_insecure_relay_tls) =
            if opts.direct_only {
                (RelayMode::Disabled, None, None, false)
            } else {
                select_custom_or_default_relay(
                    &parsed_candidates,
                    clean_invite.as_deref(),
                    &relay_selection_mode,
                    &normalized_invites,
                    opts.insecure_relay_tls,
                    relay_proxy_url.as_ref(),
                    allow_relay_quic,
                )
                .await
            };

        let relay_is_loopback = custom_relay_url
            .as_ref()
            .map(is_loopback_relay_url)
            .unwrap_or(false);
        let stun_res = if !relay_is_loopback && !opts.ephemeral_key {
            let (stun_ip, stun_nic) = if use_physical_udp_bypass {
                if let Some(ref primary) = bypass.primary_nic {
                    (primary.ip, Some(primary))
                } else {
                    (Ipv4Addr::UNSPECIFIED, None)
                }
            } else {
                (Ipv4Addr::UNSPECIFIED, None)
            };
            let res = crate::stun::probe_stun_for_bind(stun_ip, stun_nic).await;
            if let Some(ref r) = res {
                tracing::info!(
                    local_port = r.local_port,
                    external_addr = ?r.external_addr,
                    public_ip = ?r.public_ip,
                    is_symmetric = r.is_symmetric,
                    predicted = ?r.predicted_addrs,
                    vpn_active = bypass.vpn_active,
                    physical_udp_bypass = use_physical_udp_bypass,
                    "STUN pre-bind probe complete"
                );
            }
            res
        } else {
            None
        };
        let prebind_port = stun_res.as_ref().map(|r| r.local_port).unwrap_or(0);
        let prebind_ext_addr = stun_res.as_ref().and_then(|r| r.external_addr);
        let prebind_predicted = stun_res
            .as_ref()
            .map(|r| r.predicted_addrs.clone())
            .unwrap_or_default();

        let phys_transport =
            if !opts.ephemeral_key && !relay_is_loopback && (use_physical_udp_bypass || !bypass.vpn_active) {
                bypass
                    .primary_nic
                    .as_ref()
                    .and_then(|nic| FastDeskPhysTransport::bind_on_nic(nic.clone()).ok())
                    .map(Arc::new)
            } else {
                None
            };
        let udp_relay = custom_relay_url.as_ref().and_then(|url| {
            let invite = lookup_relay_invite(url, &normalized_invites, clean_invite.as_deref()).map(Into::into);
            let physical = bypass.primary_nic.as_ref().filter(|_| use_physical_udp_bypass && !relay_is_loopback);
            start_udp_relay(url, &secret_key, invite, true, physical)
        });
        let memory_lookup = MemoryLookup::with_provenance("fastdesk-punch");

        let make_default_builder = || {
            let mut b = Endpoint::builder(presets::N0)
                .secret_key(secret_key.clone())
                .alpns(vec![
                    TUNNEL_ALPN.to_vec(),
                    CORE_ALPN.to_vec(),
                    PUNCH_ALPN.to_vec(),
                ])
                .relay_mode(relay_mode.clone())
                .transport_config(make_transport_cfg())
                .path_selector(Arc::new(crate::path_choice::PathChoice::default()))
                .address_lookup(memory_lookup.clone());
            if let Some(ref pt) = phys_transport {
                b = b.add_custom_transport(Arc::clone(pt) as Arc<dyn CustomTransport>);
            }
            if let Some(ref udp) = udp_relay {
                b = b.add_custom_transport(udp.transport());
            }
            if use_insecure_relay_tls {
                b = b.ca_tls_config(insecure_qad_tls_config());
            }
            if let Some(ref pu) = relay_proxy_url {
                b = b.proxy_url(pu.clone());
            }
            b
        };

        let inject_ext_and_predicted =
            |mut b: iroh::endpoint::Builder,
             ext_addr: Option<SocketAddrV4>,
             predicted: &[SocketAddrV4]| {
                if let Some(ext) = ext_addr {
                    b = b.external_addr(SocketAddr::V4(ext));
                }
                for &p in predicted.iter().take(4) {
                    b = b.external_addr(SocketAddr::V4(p));
                }
                b
            };

        let endpoint = if use_physical_udp_bypass {
            if let Some(ref primary) = bypass.primary_nic {
                // iroh only takes further addresses while it has no default one, so the
                // physical adapter comes last.
                let physical_builder = |v4_port: u16,
                                        ext_addr: Option<SocketAddrV4>,
                                        predicted: &[SocketAddrV4]|
                 -> Result<iroh::endpoint::Builder, iroh::endpoint::InvalidSocketAddr> {
                    let side = |prefix_len: u8| {
                        iroh::endpoint::BindOpts::default()
                            .set_prefix_len(prefix_len)
                            .set_is_default_route(false)
                            .set_is_required(false)
                    };
                    let mut builder = make_default_builder().clear_ip_transports();
                    for (ip, prefix_len) in side_subnets(&bypass, primary.ip) {
                        builder = builder.bind_addr_with_opts((ip, 0u16), side(prefix_len))?;
                    }
                    // Preserve global unicast IPv6 addresses on physical NICs while excluding VPN IPv6s
                    let mut seen_v6: HashSet<Ipv6Addr> = HashSet::new();
                    for &(v6, prefix_len) in primary
                        .ipv6_addrs
                        .iter()
                        .chain(bypass.all_nics.iter().flat_map(|n| n.ipv6_addrs.iter()))
                    {
                        if (1..=128).contains(&prefix_len) && seen_v6.len() < 4 && seen_v6.insert(v6) {
                            builder = builder.bind_addr_with_opts((v6, 0u16), side(prefix_len))?;
                        }
                    }
                    builder = builder.bind_addr_with_opts(
                        (primary.ip, v4_port),
                        iroh::endpoint::BindOpts::default()
                            .set_prefix_len(0)
                            .set_is_default_route(true)
                            .set_is_required(true),
                    )?;
                    Ok(inject_ext_and_predicted(builder, ext_addr, predicted))
                };
                let build_vpn_bypass =
                    |v4_port: u16, ext_addr: Option<SocketAddrV4>, predicted: &[SocketAddrV4]| {
                        match physical_builder(v4_port, ext_addr, predicted) {
                            Ok(builder) => (builder, true),
                            Err(e) => {
                                tracing::warn!(error = %e, "physical NIC addresses rejected");
                                (make_default_builder(), false)
                            }
                        }
                    };

                let (b1, ok1) =
                    build_vpn_bypass(prebind_port, prebind_ext_addr, &prebind_predicted);
                match b1.bind().await {
                    Ok(ep) => {
                        if ok1 {
                            bound_physical_nic = Some(primary.friendly_name.clone());
                            bound_physical_ip = Some(primary.ip);
                            tracing::info!(
                                nic = %primary.friendly_name,
                                ip = %primary.ip,
                                port = prebind_port,
                                ipv6 = ?primary.ipv6_addrs,
                                vpn = ?bypass.vpn_ifaces,
                                "iroh bound to physical NIC to bypass VPN hijack"
                            );
                        }
                        ep
                    }
                    Err(e) => {
                        tracing::warn!(
                            nic = %primary.friendly_name,
                            ip = %primary.ip,
                            port = prebind_port,
                            error = %e,
                            "physical NIC iroh bind failed; retrying ephemeral physical bind"
                        );
                        let (b2, ok2) = if prebind_port != 0 {
                            build_vpn_bypass(0, None, &[])
                        } else {
                            (make_default_builder(), false)
                        };
                        match b2.bind().await {
                            Ok(ep) => {
                                if ok2 {
                                    bound_physical_nic = Some(primary.friendly_name.clone());
                                    bound_physical_ip = Some(primary.ip);
                                }
                                ep
                            }
                            Err(_) => make_default_builder()
                                .bind()
                                .await
                                .map_err(|e2| format!("iroh endpoint bind: {e2:#}"))?,
                        }
                    }
                }
            } else {
                make_default_builder()
                    .bind()
                    .await
                    .map_err(|e| format!("iroh endpoint bind: {e:#}"))?
            }
        } else if prebind_port != 0 {
            let b = make_default_builder().clear_ip_transports();
            let b_res = b
                .bind_addr_with_opts(
                    (Ipv4Addr::UNSPECIFIED, prebind_port),
                    iroh::endpoint::BindOpts::default()
                        .set_prefix_len(0)
                        .set_is_default_route(true)
                        .set_is_required(true),
                )
                .and_then(|b2| {
                    b2.bind_addr_with_opts(
                        (std::net::Ipv6Addr::UNSPECIFIED, 0u16),
                        iroh::endpoint::BindOpts::default().set_is_required(false),
                    )
                });
            match b_res {
                Ok(configured) => {
                    let configured =
                        inject_ext_and_predicted(configured, prebind_ext_addr, &prebind_predicted);
                    match configured.bind().await {
                        Ok(ep) => ep,
                        Err(e) => {
                            tracing::warn!(
                                port = prebind_port,
                                error = %e,
                                "STUN pre-bind port reuse failed; falling back to ephemeral port"
                            );
                            make_default_builder()
                                .bind()
                                .await
                                .map_err(|e2| format!("iroh endpoint bind: {e2:#}"))?
                        }
                    }
                }
                Err(_) => make_default_builder()
                    .bind()
                    .await
                    .map_err(|e| format!("iroh endpoint bind: {e:#}"))?,
            }
        } else {
            make_default_builder()
                .bind()
                .await
                .map_err(|e| format!("iroh endpoint bind: {e:#}"))?
        };

        let _ = tokio::time::timeout(Duration::from_secs(3), endpoint.online()).await;

        let ep_v4_port = endpoint
            .bound_sockets()
            .into_iter()
            .find_map(|sa| match sa {
                SocketAddr::V4(v4) if !v4.ip().is_loopback() && v4.port() != 0 => Some(v4.port()),
                _ => None,
            })
            .or_else(|| {
                endpoint.bound_sockets().into_iter().find_map(|sa| match sa {
                    SocketAddr::V4(v4) if v4.port() != 0 => Some(v4.port()),
                    _ => None,
                })
            })
            .unwrap_or(prebind_port);

        let initial_nat_summary = LocalNatSummary {
            is_symmetric: stun_res.as_ref().map(|r| r.is_symmetric).unwrap_or(false),
            public_ip: stun_res.as_ref().and_then(|r| r.public_ip),
            phys_port: phys_transport
                .as_ref()
                .map(|p| p.local_port())
                .unwrap_or(ep_v4_port),
            predicted_ports: prebind_predicted.iter().map(|a| a.port()).collect(),
        };
        let initial_diag = NatRouteDiagnostics {
            nat_type: if stun_res.as_ref().map(|r| r.is_symmetric).unwrap_or(false) {
                "Symmetric NAT".to_string()
            } else if prebind_ext_addr.is_some() {
                "Cone NAT".to_string()
            } else {
                "Unknown".to_string()
            },
            is_symmetric: initial_nat_summary.is_symmetric,
            portmap_protocol: None,
            mapped_addr: None,
            stun_addr: prebind_ext_addr.map(|a| a.to_string()),
            predicted_addrs: prebind_predicted.iter().map(|a| a.to_string()).collect(),
            phys_udp_addr: phys_transport.as_ref().map(|p| p.local_addr().to_string()),
            ipv6_addrs: endpoint
                .bound_sockets()
                .into_iter()
                .filter_map(|sa| match sa {
                    SocketAddr::V6(v6)
                        if fastdesk_transport::net_bypass::is_global_unicast_ipv6(*v6.ip()) =>
                    {
                        Some(v6.to_string())
                    }
                    _ => None,
                })
                .collect(),
            relay_selected: relay_selected_label,
            last_refresh_unix: now_unix_secs(),
        };

        let nat_state = Arc::new(Mutex::new(initial_nat_summary));
        let diagnostics = Arc::new(Mutex::new(initial_diag));
        let portmap_leases = Arc::new(AsyncMutex::new(Vec::<PortMapLease>::new()));

        let mut injected_ep_ext: Vec<SocketAddr> = prebind_ext_addr
            .into_iter()
            .map(SocketAddr::V4)
            .chain(prebind_predicted.iter().copied().map(SocketAddr::V4))
            .collect();

        if !opts.ephemeral_key && !relay_is_loopback {
            if let Some(ref primary) = bypass.primary_nic {
                let pt_opt = phys_transport.clone();
                let prim_c = primary.clone();
                let lease_ep_fut = async {
                    if ep_v4_port != 0 {
                        tokio::time::timeout(
                            Duration::from_millis(350),
                            map_udp_port(ep_v4_port, &prim_c, 1800),
                        )
                        .await
                        .ok()
                        .flatten()
                    } else {
                        None
                    }
                };
                let lease_pt_fut = async {
                    if let Some(ref pt) = pt_opt {
                        tokio::time::timeout(
                            Duration::from_millis(350),
                            map_udp_port(pt.local_port(), &prim_c, 1800),
                        )
                        .await
                        .ok()
                        .flatten()
                    } else {
                        None
                    }
                };
                let pt_stun_fut = async {
                    if let Some(ref pt) = pt_opt {
                        tokio::time::timeout(Duration::from_millis(500), pt.probe_stun_inband())
                            .await
                            .ok()
                            .flatten()
                    } else {
                        None
                    }
                };
                let (lease_ep, lease_pt, phys_stun) =
                    tokio::join!(lease_ep_fut, lease_pt_fut, pt_stun_fut);

                let mut new_leases = Vec::new();
                if let Some(ref l) = lease_ep {
                    let sa = SocketAddr::V4(l.external_addr);
                    if !injected_ep_ext.contains(&sa) {
                        endpoint.add_external_addr(sa).await;
                        injected_ep_ext.push(sa);
                    }
                    new_leases.push(l.clone());
                }

                let mut pt_ext = Vec::new();
                if let Some(ref l) = lease_pt {
                    pt_ext.push(l.external_addr);
                    new_leases.push(l.clone());
                }
                if let Some(ref psr) = phys_stun {
                    if let Some(ext) = psr.external_addr {
                        if !pt_ext.contains(&ext) {
                            pt_ext.push(ext);
                        }
                    }
                    for p in &psr.predicted_addrs {
                        if !pt_ext.contains(p) {
                            pt_ext.push(*p);
                        }
                    }
                }
                if let Some(ref pt) = phys_transport {
                    if !pt_ext.is_empty() {
                        pt.set_external_addrs(pt_ext);
                    }
                }

                if let Ok(mut ns) = nat_state.lock() {
                    if let Some(ref l) = lease_pt {
                        ns.is_symmetric = false;
                        ns.public_ip = Some(*l.external_addr.ip());
                        ns.phys_port = l.external_addr.port();
                    } else if let Some(ref psr) = phys_stun {
                        ns.is_symmetric = psr.is_symmetric;
                        ns.public_ip = psr.public_ip.or(ns.public_ip);
                        ns.phys_port = psr
                            .external_addr
                            .map(|a| a.port())
                            .unwrap_or(ns.phys_port);
                        ns.predicted_ports = psr.predicted_addrs.iter().map(|a| a.port()).collect();
                    }
                }

                if let Ok(mut d) = diagnostics.lock() {
                    if let Some(ref l) = lease_pt.as_ref().or(lease_ep.as_ref()) {
                        d.nat_type = "PortMapped NAT".to_string();
                        d.is_symmetric = false;
                        d.portmap_protocol = Some(l.protocol.as_str().to_string());
                        d.mapped_addr = Some(l.external_addr.to_string());
                    }
                    if let Some(ref psr) = phys_stun {
                        if let Some(ext) = psr.external_addr {
                            d.phys_udp_addr = Some(ext.to_string());
                            if d.stun_addr.is_none() {
                                d.stun_addr = Some(ext.to_string());
                            }
                        }
                        if !psr.predicted_addrs.is_empty() {
                            d.predicted_addrs =
                                psr.predicted_addrs.iter().map(|a| a.to_string()).collect();
                        }
                    }
                    d.last_refresh_unix = now_unix_secs();
                }

                if !new_leases.is_empty() {
                    *portmap_leases.lock().await = new_leases;
                }
            }
        }

        let watcher_task = if !opts.ephemeral_key && !relay_is_loopback {
            let ep_w = endpoint.clone();
            let pt_w = phys_transport.clone();
            let nat_w = Arc::clone(&nat_state);
            let diag_w = Arc::clone(&diagnostics);
            let leases_w = Arc::clone(&portmap_leases);
            let mut last_primary_ip = bypass.primary_nic.as_ref().map(|n| n.ip);
            let mut last_gateway_ip = bypass.primary_nic.as_ref().and_then(|n| n.gateway_ip);
            let mut last_v6 = bypass
                .primary_nic
                .as_ref()
                .map(|n| n.ipv6_addrs.clone())
                .unwrap_or_default();
            let mut active_ep_exts = injected_ep_ext;
            let off_vpn = bound_physical_ip.is_some();

            Some(WatcherAbortGuard(tokio::spawn(async move {
                let mut last_refresh = Instant::now();
                let mut initial_catchup_done = !leases_w.lock().await.is_empty();
                loop {
                    let wait_dur = if !initial_catchup_done {
                        Duration::from_millis(450)
                    } else {
                        Duration::from_secs(15)
                    };
                    tokio::time::sleep(wait_dur).await;

                    let cur_bypass = fastdesk_transport::net_bypass::inspect_network_bypass();
                    let cur_ip = cur_bypass.primary_nic.as_ref().map(|n| n.ip);
                    let cur_gw = cur_bypass.primary_nic.as_ref().and_then(|n| n.gateway_ip);
                    let cur_v6 = cur_bypass
                        .primary_nic
                        .as_ref()
                        .map(|n| n.ipv6_addrs.clone())
                        .unwrap_or_default();

                    let net_changed =
                        cur_ip != last_primary_ip || cur_gw != last_gateway_ip || cur_v6 != last_v6;
                    let needs_catchup = !initial_catchup_done && cur_gw.is_some();
                    let needs_renew = last_refresh.elapsed() >= Duration::from_secs(900);

                    if !net_changed && !needs_catchup && !needs_renew {
                        continue;
                    }
                    initial_catchup_done = true;
                    last_primary_ip = cur_ip;
                    last_gateway_ip = cur_gw;
                    last_v6 = cur_v6.clone();
                    last_refresh = Instant::now();

                    let Some(ref nic) = cur_bypass.primary_nic else {
                        continue;
                    };

                    if net_changed {
                        let old_leases: Vec<PortMapLease> =
                            leases_w.lock().await.drain(..).collect();
                        for ol in old_leases {
                            release_udp_port(&ol, nic).await;
                        }
                    }

                    let (lease_ep, lease_pt, ep_stun, phys_stun) = tokio::join!(
                        async {
                            if ep_v4_port != 0 {
                                map_udp_port(ep_v4_port, nic, 1800).await
                            } else {
                                None
                            }
                        },
                        async {
                            if let Some(ref pt) = pt_w {
                                map_udp_port(pt.local_port(), nic, 1800).await
                            } else {
                                None
                            }
                        },
                        async {
                            let bind_ip = if off_vpn { nic.ip } else { Ipv4Addr::UNSPECIFIED };
                            let stun_nic = off_vpn.then_some(nic);
                            crate::stun::probe_stun_for_bind(bind_ip, stun_nic).await
                        },
                        async {
                            if let Some(ref pt) = pt_w {
                                pt.probe_stun_inband().await
                            } else {
                                None
                            }
                        }
                    );

                    let mut desired_ep_exts: Vec<SocketAddr> = Vec::new();
                    let mut new_leases = Vec::new();
                    if let Some(ref l) = lease_ep {
                        desired_ep_exts.push(SocketAddr::V4(l.external_addr));
                        new_leases.push(l.clone());
                    }
                    if let Some(ref es) = ep_stun {
                        if let Some(ext) = es.external_addr {
                            let sa = SocketAddr::V4(ext);
                            if !desired_ep_exts.contains(&sa) {
                                desired_ep_exts.push(sa);
                            }
                        }
                        for p in &es.predicted_addrs {
                            let sa = SocketAddr::V4(*p);
                            if !desired_ep_exts.contains(&sa) {
                                desired_ep_exts.push(sa);
                            }
                        }
                    }

                    for old_sa in active_ep_exts.drain(..) {
                        if !desired_ep_exts.contains(&old_sa) {
                            let _ = ep_w.remove_external_addr(&old_sa).await;
                        }
                    }
                    for &new_sa in &desired_ep_exts {
                        ep_w.add_external_addr(new_sa).await;
                    }
                    active_ep_exts = desired_ep_exts;

                    let mut pt_ext = Vec::new();
                    if let Some(ref l) = lease_pt {
                        pt_ext.push(l.external_addr);
                        new_leases.push(l.clone());
                    }
                    if let Some(ref ps) = phys_stun {
                        if let Some(ext) = ps.external_addr {
                            if !pt_ext.contains(&ext) {
                                pt_ext.push(ext);
                            }
                        }
                        for p in &ps.predicted_addrs {
                            if !pt_ext.contains(p) {
                                pt_ext.push(*p);
                            }
                        }
                    }
                    if let Some(ref pt) = pt_w {
                        pt.set_external_addrs(pt_ext);
                    }
                    *leases_w.lock().await = new_leases;

                    if let Ok(mut ns) = nat_w.lock() {
                        if let Some(ref l) = lease_pt {
                            ns.is_symmetric = false;
                            ns.public_ip = Some(*l.external_addr.ip());
                            ns.phys_port = l.external_addr.port();
                            ns.predicted_ports.clear();
                        } else if let Some(ref ps) = phys_stun {
                            ns.is_symmetric = ps.is_symmetric;
                            ns.public_ip = ps.public_ip;
                            ns.phys_port = ps
                                .external_addr
                                .map(|a| a.port())
                                .unwrap_or(pt_w.as_ref().map(|p| p.local_port()).unwrap_or(0));
                            ns.predicted_ports =
                                ps.predicted_addrs.iter().map(|a| a.port()).collect();
                        }
                    }

                    if let Ok(mut d) = diag_w.lock() {
                        let any_lease = lease_pt.as_ref().or(lease_ep.as_ref());
                        d.portmap_protocol = any_lease.map(|l| l.protocol.as_str().to_string());
                        d.mapped_addr = any_lease.map(|l| l.external_addr.to_string());
                        d.is_symmetric = any_lease.is_none()
                            && phys_stun
                                .as_ref()
                                .or(ep_stun.as_ref())
                                .map(|r| r.is_symmetric)
                                .unwrap_or(d.is_symmetric);
                        d.nat_type = if any_lease.is_some() {
                            "PortMapped NAT".to_string()
                        } else if d.is_symmetric {
                            "Symmetric NAT".to_string()
                        } else if phys_stun
                            .as_ref()
                            .or(ep_stun.as_ref())
                            .and_then(|r| r.external_addr)
                            .is_some()
                        {
                            "Cone NAT".to_string()
                        } else {
                            "Unknown".to_string()
                        };
                        if let Some(ext) = ep_stun.as_ref().and_then(|r| r.external_addr) {
                            d.stun_addr = Some(ext.to_string());
                        }
                        if let Some(ref ps) = phys_stun {
                            if let Some(ext) = ps.external_addr {
                                d.phys_udp_addr = Some(ext.to_string());
                            }
                            d.predicted_addrs =
                                ps.predicted_addrs.iter().map(|a| a.to_string()).collect();
                        }
                        d.ipv6_addrs = cur_v6
                            .iter()
                            .map(|(v6, _)| format!("[{v6}]:{ep_v4_port}"))
                            .collect();
                        d.last_refresh_unix = now_unix_secs();
                    }
                }
            })))
        } else {
            None
        };

        Ok(Self {
            endpoint,
            relay_url: custom_relay_url,
            secret_key,
            invite_code: clean_invite,
            relay_invites: Arc::new(Mutex::new(normalized_invites)),
            direct_only: opts.direct_only,
            bound_physical_nic,
            bound_physical_ip,
            address_off_vpn: bypass.address_off_vpn(),
            phys_transport,
            udp_relay,
            memory_lookup,
            nat_state,
            diagnostics,
            punch_cooldowns: Arc::new(AsyncMutex::new(HashMap::new())),
            portmap_leases,
            _relay_proxy: relay_proxy,
            relay_proxy_url,
            allow_relay_quic,
            _watcher_task: watcher_task,
        })
    }

    /// A VPN was turned on or off since this node started, or the computer joined another
    /// network while one is on. Which adapter to use has to be decided again.
    pub fn network_changed(&self) -> bool {
        fastdesk_transport::net_bypass::inspect_network_bypass().address_off_vpn()
            != self.address_off_vpn
    }

    /// The adapter to use beside a VPN, if this node avoids the VPN.
    fn physical_nic(&self) -> Option<fastdesk_transport::net_bypass::PhysicalNic> {
        let ip = self.bound_physical_ip?;
        fastdesk_transport::net_bypass::inspect_network_bypass().primary_nic.filter(|nic| nic.ip == ip)
    }

    pub fn route_diagnostics(&self) -> NatRouteDiagnostics {
        self.diagnostics
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn punch_context(
        &self,
        auth_key: [u8; 32],
        allowed_endpoint_ids: Option<HashSet<String>>,
    ) -> Option<PunchContext> {
        let pt = self.phys_transport.as_ref()?;
        Some(PunchContext {
            local_endpoint_id: *self.endpoint.id().as_bytes(),
            auth_key,
            allowed_endpoint_ids,
            phys_transport: Arc::clone(pt),
            nat_state: Arc::clone(&self.nat_state),
            cooldowns: Arc::clone(&self.punch_cooldowns),
        })
    }

    pub(crate) fn build_target_addrs(
        &self,
        direct_addrs: &[String],
        relay_url: Option<&str>,
    ) -> Vec<TransportAddr> {
        let use_phys = self.phys_transport.is_some();
        let mut addrs: Vec<TransportAddr> = Vec::new();
        for s in direct_addrs {
            if let Ok(sa) = s.parse::<SocketAddr>() {
                if sa.port() != 0 {
                    addrs.push(TransportAddr::Ip(sa));
                    if use_phys {
                        if let SocketAddr::V4(v4) = sa {
                            if should_encode_phys_ipv4(*v4.ip()) {
                                addrs.push(TransportAddr::Custom(encode_phys_addr(v4)));
                            }
                        }
                    }
                }
            }
        }
        if !self.direct_only {
            if let Some(r_str) = relay_url.map(str::trim).filter(|s| !s.is_empty()) {
                for item in r_str.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    if let Ok(r_url) = item.parse::<RelayUrl>() {
                        addrs.push(TransportAddr::Relay(r_url));
                    }
                }
            } else if let Some(ref own_relay) = self.relay_url {
                addrs.push(TransportAddr::Relay(own_relay.clone()));
            }
        }
        addrs
    }

    pub async fn attempt_birthday_punch(
        &self,
        host_endpoint_id_str: &str,
        direct_addrs: &[String],
        relay_url: Option<&str>,
        auth_key: &[u8; 32],
    ) -> Option<CustomAddr> {
        let ctx = self.punch_context(*auth_key, None)?;
        let host_ep: EndpointId = host_endpoint_id_str.trim().parse().ok()?;
        let addrs = self.build_target_addrs(direct_addrs, relay_url);
        let target_addr = EndpointAddr::from_parts(host_ep, addrs);
        let conn = tokio::time::timeout(
            Duration::from_secs(3),
            self.endpoint.connect(target_addr, PUNCH_ALPN),
        )
        .await
        .ok()?
        .ok()?;
        let won = initiate_birthday_punch(conn, ctx, *host_ep.as_bytes()).await?;
        self.memory_lookup.add_endpoint_info(EndpointAddr::from_parts(
            host_ep,
            [TransportAddr::Custom(won.clone())],
        ));
        let _ = tokio::time::timeout(
            Duration::from_millis(800),
            self.endpoint.connect(
                EndpointAddr::from_parts(host_ep, [TransportAddr::Custom(won.clone())]),
                PUNCH_ALPN,
            ),
        )
        .await;
        Some(won)
    }

    pub fn bypass_proxy_url(&self) -> Option<&reqwest::Url> {
        self.relay_proxy_url.as_ref()
    }

    pub fn update_relay_invites(&self, invites: HashMap<String, String>) {
        if let Ok(mut g) = self.relay_invites.lock() {
            g.clear();
            for (k, v) in invites {
                let nk = fastdesk_proto::normalize_relay_url(&k);
                let tv = v.trim().to_string();
                if !nk.is_empty() && !tv.is_empty() {
                    g.insert(nk, tv);
                }
            }
        }
    }

    fn effective_invite_for_relay(&self, url: &RelayUrl, explicit: Option<&str>) -> Option<String> {
        if let Some(c) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
            return Some(c.to_string());
        }
        let norm = fastdesk_proto::normalize_relay_url(url.as_str());
        if let Ok(g) = self.relay_invites.lock() {
            if let Some(found) = g.get(&norm).map(String::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                return Some(found.to_string());
            }
        }
        self.invite_code.clone()
    }

    /// Spawn a temporary relay-only client Endpoint reusing this node's Ed25519 identity
    /// so it passes peer allowlists while strictly disabling direct IP UDP transports.
    pub async fn bind_relay_only_client(
        &self,
        relay_override: Option<&str>,
    ) -> Result<(Endpoint, Option<RelayUrl>, Option<Arc<UdpRelay>>), String> {
        if self.direct_only {
            return Err("工作区已开启「仅限纯直连」，关闭该开关后可使用加密中继".into());
        }
        let mut transport_cfg = iroh::endpoint::QuicTransportConfig::builder();
        transport_cfg = transport_cfg
            // Tight Relay flow-control window: 512 KiB sustains >40 Mbps even at 100ms RTT
            // while triggering host-side GOP backpressure before multi-second bufferbloat builds.
            .stream_receive_window((512 * 1024u32).into())
            .receive_window((1024 * 1024u32).into())
            .send_window(512 * 1024)
            .initial_rtt(Duration::from_millis(60))
            .congestion_controller_factory(Arc::<crate::congestion::Steady>::default())
            .datagram_receive_buffer_size(Some(4 * 1024 * 1024))
            .datagram_send_buffer_size(2 * 1024 * 1024)
            .max_concurrent_uni_streams(512u32.into())
            .default_path_keep_alive_interval(PATH_KEEPALIVE_INTERVAL)
            .allow_spin(true);

        let mut target_relay = self.relay_url.clone();
        if let Some(raw) = relay_override.map(str::trim).filter(|s| !s.is_empty()) {
            let parsed: RelayUrl = raw
                .parse()
                .map_err(|e| format!("invalid relay url {raw}: {e}"))?;
            target_relay = Some(parsed);
        }

        let mut udp_relay = None;
        let relay_mode = if let Some(ref url) = target_relay {
            let mut rcfg = RelayConfig::new(url.clone(), None);
            let invite = self.effective_invite_for_relay(url, None);
            udp_relay = start_udp_relay(url, &self.secret_key, invite.clone(), false, self.physical_nic().as_ref());
            if let Some(code) = invite {
                rcfg = rcfg.with_auth_token(code);
            }
            let rmap: RelayMap = rcfg.into();
            RelayMode::Custom(rmap)
        } else {
            RelayMode::Default
        };

        let mut ep_builder = Endpoint::builder(presets::N0)
            .secret_key(self.secret_key.clone())
            .clear_ip_transports()
            .relay_mode(relay_mode)
            .path_selector(Arc::new(crate::path_choice::PathChoice::default()))
            .transport_config(transport_cfg.build());
        if let Some(udp) = &udp_relay {
            ep_builder = ep_builder.add_custom_transport(udp.transport());
        }
        if target_relay
            .as_ref()
            .map(|u| is_insecure_relay_url(u, false))
            .unwrap_or(false)
        {
            ep_builder = ep_builder.ca_tls_config(insecure_qad_tls_config());
        }
        let target_is_loopback = target_relay
            .as_ref()
            .and_then(|u| u.host_str())
            .map(|h| h.eq_ignore_ascii_case("localhost") || h == "127.0.0.1" || h == "::1")
            .unwrap_or(false);
        if !target_is_loopback {
            if let Some(ref pu) = self.relay_proxy_url {
                ep_builder = ep_builder.proxy_url(pu.clone());
            }
        }
        let ep = ep_builder
            .bind()
            .await
            .map_err(|e| format!("bind relay-only iroh endpoint: {e:#}"))?;
        let _ = tokio::time::timeout(Duration::from_secs(3), ep.online()).await;
        Ok((ep, target_relay, udp_relay))
    }

    /// Spawn a host-side standby relay endpoint sharing this node's Ed25519 identity so clients
    /// can reach the host via an additional enabled relay server without touching primary UDP.
    pub async fn bind_standby_relay_endpoint(
        &self,
        relay_url_str: &str,
        invite_code: Option<&str>,
    ) -> Result<Endpoint, String> {
        let url: RelayUrl = relay_url_str
            .trim()
            .parse()
            .map_err(|e| format!("invalid standby relay url {relay_url_str}: {e}"))?;
        let mut rcfg = RelayConfig::new(
            url.clone(),
            self.allow_relay_quic.then(RelayQuicConfig::default),
        );
        let invite = self.effective_invite_for_relay(&url, invite_code);
        let udp_relay = start_udp_relay(&url, &self.secret_key, invite.clone(), true, self.physical_nic().as_ref());
        if let Some(code) = invite {
            rcfg = rcfg.with_auth_token(code);
        }
        let rmap: RelayMap = rcfg.into();
        let transport_cfg = iroh::endpoint::QuicTransportConfig::builder()
            .stream_receive_window((512 * 1024u32).into())
            .receive_window((1024 * 1024u32).into())
            .send_window(512 * 1024)
            .initial_rtt(Duration::from_millis(60))
            .congestion_controller_factory(Arc::<crate::congestion::Steady>::default())
            .datagram_receive_buffer_size(Some(4 * 1024 * 1024))
            .datagram_send_buffer_size(2 * 1024 * 1024)
            .max_concurrent_uni_streams(512u32.into())
            .default_path_keep_alive_interval(PATH_KEEPALIVE_INTERVAL)
            .allow_spin(true)
            .build();
        let mut ep_builder = Endpoint::builder(presets::N0)
            .secret_key(self.secret_key.clone())
            .alpns(vec![
                TUNNEL_ALPN.to_vec(),
                CORE_ALPN.to_vec(),
                PUNCH_ALPN.to_vec(),
            ])
            .clear_ip_transports()
            .relay_mode(RelayMode::Custom(rmap))
            .path_selector(Arc::new(crate::path_choice::PathChoice::default()))
            .transport_config(transport_cfg);
        if let Some(udp) = &udp_relay {
            ep_builder = ep_builder.add_custom_transport(udp.transport());
        }
        if is_insecure_relay_url(&url, false) {
            ep_builder = ep_builder.ca_tls_config(insecure_qad_tls_config());
        }
        if !is_loopback_relay_url(&url) {
            if let Some(ref pu) = self.relay_proxy_url {
                ep_builder = ep_builder.proxy_url(pu.clone());
            }
        }
        let ep = ep_builder
            .bind()
            .await
            .map_err(|e| format!("bind standby relay endpoint: {e:#}"))?;
        let _ = tokio::time::timeout(Duration::from_secs(3), ep.online()).await;
        Ok(ep)
    }

    pub fn endpoint_id(&self) -> EndpointId {
        self.endpoint.id()
    }

    pub fn direct_addrs(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .endpoint
            .addr()
            .ip_addrs()
            .filter(|sa| match sa.ip() {
                IpAddr::V4(v4) => {
                    let o = v4.octets();
                    // Exclude Clash/Mihomo fake-IP (198.18.0.0/15) and unspecified addresses
                    !v4.is_unspecified() && !(o[0] == 198 && (o[1] == 18 || o[1] == 19))
                }
                IpAddr::V6(v6) => !v6.is_unspecified(),
            })
            .map(|a| a.to_string())
            .collect();
        if let Some(ref pt) = self.phys_transport {
            for v4 in pt.advertised_addrs() {
                let s = v4.to_string();
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        out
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
    let header_lines: Vec<&str> = lines.filter(|l| !l.is_empty()).collect();
    let is_ws_upgrade = header_lines.iter().any(|l| {
        let lower = l.to_ascii_lowercase();
        lower.starts_with("upgrade:") && lower.contains("websocket")
    });
    let mut rebuilt = String::with_capacity(buf.len() + 160);
    rebuilt.push_str(req_line);
    rebuilt.push_str("\r\n");
    rebuilt.push_str("Authorization: Bearer ");
    rebuilt.push_str(trust_token);
    rebuilt.push_str("\r\n");
    rebuilt.push_str("X-FastDesk-Token: ");
    rebuilt.push_str(trust_token);
    rebuilt.push_str("\r\n");
    rebuilt.push_str("X-FastDesk-Tunneled: 1\r\n");
    if is_ws_upgrade {
        rebuilt.push_str("Connection: Upgrade\r\n");
    } else {
        rebuilt.push_str("Connection: close\r\n");
    }

    for line in header_lines {
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("authorization:")
            || lower.starts_with("x-fastdesk-token:")
            || lower.starts_with("x-fastdesk-tunneled:")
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

/// Bind an IPv4 loopback UDP socket with large OS receive/send buffers (up to 4 MiB,
/// falling back gracefully if kernel caps are lower) to eliminate Windows' 64 KB default
/// UDP buffer drops during 160 Mbps 120Hz HEVC IDR bursts.
fn bind_high_throughput_udp(addr: SocketAddr) -> std::io::Result<UdpSocket> {
    let sock = socket2::Socket::new(
        socket2::Domain::IPV4,
        socket2::Type::DGRAM,
        Some(socket2::Protocol::UDP),
    )?;
    for &sz in &[4 * 1024 * 1024usize, 2 * 1024 * 1024, 1024 * 1024, 512 * 1024] {
        if sock.set_recv_buffer_size(sz).is_ok() {
            break;
        }
    }
    for &sz in &[4 * 1024 * 1024usize, 2 * 1024 * 1024, 1024 * 1024, 512 * 1024] {
        if sock.set_send_buffer_size(sz).is_ok() {
            break;
        }
    }
    sock.set_nonblocking(true)?;
    sock.bind(&socket2::SockAddr::from(addr))?;
    let std_udp: std::net::UdpSocket = sock.into();
    UdpSocket::from_std(std_udp)
}

fn send_udp_over_conn_nonblocking(
    conn: &iroh::endpoint::Connection,
    jumbo_sem: &Arc<Semaphore>,
    channel_id: u8,
    port: u16,
    payload: &[u8],
) -> Result<(), String> {
    if let Some(max_dgram) = conn.max_datagram_size() {
        if 3 + payload.len() <= max_dgram {
            let mut frame = Vec::with_capacity(3 + payload.len());
            frame.push(channel_id);
            frame.extend_from_slice(&port.to_be_bytes());
            frame.extend_from_slice(payload);
            match conn.send_datagram(Bytes::from(frame)) {
                Ok(()) => return Ok(()),
                Err(_) if conn.close_reason().is_none() => {
                    // Transient PMTU drop / TooLarge — fall through to non-blocking jumbo UniStream
                }
                Err(e) => return Err(format!("send_datagram: {e}")),
            }
        }
    }

    // Offload jumbo UniStream fallback onto a bounded background task so the UDP recv loop
    // NEVER stalls waiting for QUIC stream creation / flow control (eliminates cascading drops).
    let Ok(permit) = Arc::clone(jumbo_sem).try_acquire_owned() else {
        // Bounded concurrency saturated — drop stale media packet instead of HoL-blocking
        return Ok(());
    };
    let conn_bg = conn.clone();
    let len16 = payload.len().min(u16::MAX as usize);
    let data_owned = payload[..len16].to_vec();
    tokio::spawn(async move {
        let _permit = permit;
        let Ok(mut uni) = conn_bg.open_uni().await else {
            return;
        };
        let mut hdr = [0u8; 7];
        hdr[0] = MAGIC_AUTH_REQ;
        hdr[1] = KIND_UDP_JUMBO;
        hdr[2] = channel_id;
        hdr[3..5].copy_from_slice(&port.to_be_bytes());
        hdr[5..7].copy_from_slice(&(len16 as u16).to_be_bytes());
        if uni.write_all(&hdr).await.is_err() {
            return;
        }
        if uni.write_all(&data_owned).await.is_err() {
            return;
        }
        let _ = uni.finish();
    });
    Ok(())
}

fn is_transient_udp_error(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::WouldBlock
            | std::io::ErrorKind::Interrupted
    )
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
    pub membership: Option<Arc<fastdesk_workspace_sync::policy::Policy>>,
}

impl HostTunnelConfig {
    pub fn for_native_host_and_sidecar(
        auth_key: [u8; 32],
        media_port: u16,
        sidecar_port: u16,
        sidecar_trust_token: Option<String>,
    ) -> Self {
        let mut tcp = HashSet::new();
        tcp.insert(sidecar_port);
        for base in [media_port, 37989u16] {
            if base == 0 {
                continue;
            }
            tcp.insert(base.saturating_sub(5)); // HTTPS
            tcp.insert(base); // HTTP
            tcp.insert(base.saturating_add(21)); // RTSP
        }
        let mut udp = HashSet::new();
        for base in [media_port, 37989u16] {
            if base == 0 {
                continue;
            }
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
            membership: None,
        }
    }
}

async fn read_http_request_head(
    remote_rx: &mut iroh::endpoint::RecvStream,
) -> Result<Vec<u8>, String> {
    const MAX_HEADER_BYTES: usize = 32 * 1024;
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 2048];
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            return Ok(buf);
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err("sidecar HTTP header exceeds 32 KiB".into());
        }
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        if rem.is_zero() {
            return Err("sidecar HTTP header read timed out".into());
        }
        let n_opt = tokio::time::timeout(rem, remote_rx.read(&mut tmp))
            .await
            .map_err(|_| "sidecar HTTP header read timed out".to_string())?
            .map_err(|e| format!("sidecar HTTP header read error: {e}"))?;
        let Some(n) = n_opt else {
            return Err("sidecar HTTP header truncated before CRLFCRLF".into());
        };
        if n == 0 {
            continue;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
}

pub fn spawn_host_acceptor(
    endpoint: Endpoint,
    cfg: Arc<AsyncMutex<Option<HostTunnelConfig>>>,
) -> tokio::task::JoinHandle<()> {
    let conns = Arc::new(Mutex::new(Vec::new()));
    spawn_host_acceptor_tracked(endpoint, cfg, conns)
}

pub fn spawn_host_acceptor_tracked(
    endpoint: Endpoint,
    cfg: Arc<AsyncMutex<Option<HostTunnelConfig>>>,
    active_conns: Arc<Mutex<Vec<iroh::endpoint::Connection>>>,
) -> tokio::task::JoinHandle<()> {
    let empty_core: Arc<Mutex<Option<CoreConnDispatcher>>> = Arc::new(Mutex::new(None));
    spawn_host_acceptor_with_core(endpoint, cfg, active_conns, empty_core)
}

pub fn spawn_host_acceptor_with_core(
    endpoint: Endpoint,
    cfg: Arc<AsyncMutex<Option<HostTunnelConfig>>>,
    active_conns: Arc<Mutex<Vec<iroh::endpoint::Connection>>>,
    core_dispatcher: Arc<Mutex<Option<CoreConnDispatcher>>>,
) -> tokio::task::JoinHandle<()> {
    let empty_punch = Arc::new(Mutex::new(None));
    spawn_host_acceptor_full(endpoint, cfg, active_conns, core_dispatcher, empty_punch)
}

pub fn spawn_host_acceptor_full(
    endpoint: Endpoint,
    cfg: Arc<AsyncMutex<Option<HostTunnelConfig>>>,
    active_conns: Arc<Mutex<Vec<iroh::endpoint::Connection>>>,
    core_dispatcher: Arc<Mutex<Option<CoreConnDispatcher>>>,
    punch_ctx: Arc<Mutex<Option<PunchContext>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(incoming) = endpoint.accept().await {
            let local_ep = endpoint.id();
            let cfg_clone = Arc::clone(&cfg);
            let conns_clone = Arc::clone(&active_conns);
            let core_clone = Arc::clone(&core_dispatcher);
            let punch_clone = Arc::clone(&punch_ctx);
            tokio::spawn(async move {
                let Ok(Ok(conn)) = tokio::time::timeout(Duration::from_secs(8), incoming).await
                else {
                    return;
                };
                crate::stale::track(&conn);
                if conn.alpn() == PUNCH_ALPN {
                    let pctx = punch_clone.lock().ok().and_then(|g| g.clone());
                    if let Some(ctx) = pctx {
                        handle_incoming_punch(conn, ctx).await;
                    } else {
                        conn.close(1u32.into(), b"punch_unavailable");
                    }
                    return;
                }
                if conn.alpn() == CORE_ALPN {
                    let dispatcher = core_clone.lock().ok().and_then(|g| g.clone());
                    if let Some(dispatch) = dispatcher {
                        if let Ok(mut g) = conns_clone.lock() {
                            g.retain(|existing| existing.close_reason().is_none());
                            g.push(conn.clone());
                        }
                        dispatch(conn, *local_ep.as_bytes());
                    } else {
                        conn.close(1u32.into(), b"core_host_unavailable");
                    }
                    return;
                }
                let host_cfg = {
                    let cfg_guard = cfg_clone.lock().await;
                    let Some(c) = cfg_guard.clone() else {
                        conn.close(1u32.into(), b"host_mode_disabled");
                        return;
                    };
                    // Register connection while holding cfg_guard so apply_config cannot miss it
                    if let Ok(mut g) = conns_clone.lock() {
                        g.retain(|existing| existing.close_reason().is_none());
                        g.push(conn.clone());
                    }
                    c
                };
                if let Err(e) = handle_host_connection(conn.clone(), local_ep, host_cfg).await {
                    tracing::debug!("host tunnel connection ended: {e}");
                    conn.close(0u32.into(), b"closed");
                }
                if let Ok(mut g) = conns_clone.lock() {
                    g.retain(|c| c.close_reason().is_none());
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

    // Stream #0 MUST authenticate with Workspace HMAC within 6 seconds
    let (mut send0, mut recv0) = tokio::time::timeout(Duration::from_secs(6), conn.accept_bi())
        .await
        .map_err(|_| "auth stream accept timed out".to_string())?
        .map_err(|e| format!("accept auth stream: {e}"))?;
    let mut auth_buf = [0u8; 42];
    tokio::time::timeout(Duration::from_secs(6), recv0.read_exact(&mut auth_buf))
        .await
        .map_err(|_| "auth frame read timed out".to_string())?
        .map_err(|e| format!("read auth frame: {e}"))?;
    if auth_buf[0] != MAGIC_AUTH_REQ || auth_buf[1] != KIND_AUTH {
        let _ = send0.write_all(&[MAGIC_AUTH_REQ, AUTH_DENY]).await;
        let _ = send0.finish();
        return Err("invalid auth frame magic".into());
    }
    let ts = u64::from_be_bytes(auth_buf[2..10].try_into().unwrap());
    let tag: [u8; 32] = auth_buf[10..42].try_into().unwrap();
    if cfg.membership.as_ref().is_some_and(|p| !p.permits(&remote_ep.to_string())) {
        let _ = send0.write_all(&[MAGIC_AUTH_REQ, AUTH_DENY]).await;
        let _ = send0.finish();
        return Err("device membership unavailable".into());
    }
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
    let membership_watch = {
        let policy = cfg.membership.clone();
        let connection = conn.clone();
        let endpoint = remote_ep.to_string();
        tokio::spawn(async move {
            let Some(policy) = policy else { return; };
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            loop {
                tokio::select! {
                    _ = connection.closed() => break,
                    _ = tick.tick() => {
                        if !policy.permits(&endpoint) {
                            connection.close(3u32.into(), b"membership_no_longer_valid");
                            break;
                        }
                    }
                }
            }
        })
    };
    let udp_map: Arc<AsyncMutex<HashMap<(u8, u16), Arc<UdpSocket>>>> =
        Arc::new(AsyncMutex::new(HashMap::new()));
    let udp_reply_tasks: Arc<AsyncMutex<Vec<tokio::task::JoinHandle<()>>>> =
        Arc::new(AsyncMutex::new(Vec::new()));

    // Task A: Accept BiStreams for TCP proxy
    let conn_tcp = conn.clone();
    let cfg_tcp = Arc::clone(&cfg);
    let tcp_task = tokio::spawn(async move {
        while let Ok((remote_tx, mut remote_rx)) = conn_tcp.accept_bi().await {
            let cfg_inner = Arc::clone(&cfg_tcp);
            tokio::spawn(async move {
                let mut hdr = [0u8; 4];
                if tokio::time::timeout(Duration::from_secs(5), remote_rx.read_exact(&mut hdr))
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .is_none()
                {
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
                        let Ok(head_buf) = read_http_request_head(&mut remote_rx).await else {
                            return;
                        };
                        let patched = inject_sidecar_auth_headers(&head_buf, tok);
                        if local_tcp.write_all(&patched).await.is_err() {
                            return;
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
        udp_tasks: &AsyncMutex<Vec<tokio::task::JoinHandle<()>>>,
        ch: u8,
        port: u16,
        payload: &[u8],
    ) {
        if !(1..=3).contains(&ch) || !cfg.allowed_udp_ports.contains(&port) {
            return;
        }
        let sock = {
            let mut guard = udp_map.lock().await;
            if let Some(existing) = guard.get(&(ch, port)) {
                Arc::clone(existing)
            } else {
                let Ok(s) = bind_high_throughput_udp(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
                else {
                    return;
                };
                if s.connect((Ipv4Addr::LOCALHOST, port)).await.is_err() {
                    return;
                }
                let s = Arc::new(s);
                guard.insert((ch, port), Arc::clone(&s));

                let s_rx = Arc::clone(&s);
                let conn_rx = conn.clone();
                let jumbo_sem = Arc::new(Semaphore::new(512));
                let handle = tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    loop {
                        tokio::select! {
                            res = s_rx.recv(&mut buf) => {
                                match res {
                                    Ok(n) => {
                                        if send_udp_over_conn_nonblocking(&conn_rx, &jumbo_sem, ch, port, &buf[..n])
                                            .is_err()
                                            && conn_rx.close_reason().is_some()
                                        {
                                            break;
                                        }
                                    }
                                    Err(ref e) if is_transient_udp_error(e) => continue,
                                    Err(_) => break,
                                }
                            }
                            _ = conn_rx.closed() => break,
                        }
                    }
                });
                udp_tasks.lock().await.push(handle);
                s
            }
        };
        if let Err(e) = sock.try_send(payload) {
            if e.kind() == std::io::ErrorKind::WouldBlock {
                let _ = sock.send(payload).await;
            }
        }
    }

    // Task B: Datagram receiver
    let conn_dg = conn.clone();
    let cfg_dg = Arc::clone(&cfg);
    let map_dg = Arc::clone(&udp_map);
    let tasks_dg = Arc::clone(&udp_reply_tasks);
    let dg_task = tokio::spawn(async move {
        while let Ok(dgram) = conn_dg.read_datagram().await {
            if dgram.len() < 4 {
                continue;
            }
            let ch = dgram[0];
            let port = u16::from_be_bytes([dgram[1], dgram[2]]);
            forward_udp_to_local(&conn_dg, &cfg_dg, &map_dg, &tasks_dg, ch, port, &dgram[3..])
                .await;
        }
    });

    // Task C: Jumbo UDP UniStream fallback receiver
    let conn_uni = conn.clone();
    let cfg_uni = Arc::clone(&cfg);
    let map_uni = Arc::clone(&udp_map);
    let tasks_uni = Arc::clone(&udp_reply_tasks);
    let uni_task = tokio::spawn(async move {
        while let Ok(mut rx) = conn_uni.accept_uni().await {
            let conn_in = conn_uni.clone();
            let cfg_in = Arc::clone(&cfg_uni);
            let map_in = Arc::clone(&map_uni);
            let tasks_in = Arc::clone(&tasks_uni);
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
                forward_udp_to_local(&conn_in, &cfg_in, &map_in, &tasks_in, ch, port, &buf).await;
            });
        }
    });

    conn.closed().await;
    membership_watch.abort();
    tcp_task.abort();
    dg_task.abort();
    uni_task.abort();
    for h in udp_reply_tasks.lock().await.drain(..) {
        h.abort();
    }
    udp_map.lock().await.clear();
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
    pub link_mode: String, // "lan" | "direct" | "relay"
    pub rtt_ms: Option<u32>,
    pub remote_addr: Option<String>,
    pub is_relay: bool,
    /// The relay is reached over TCP. That loses nothing, but one lost packet holds up all others.
    pub over_tcp: bool,
}

pub fn classify_ip_addr(addr: &SocketAddr) -> &'static str {
    classify_ip_addr_with_rtt(addr, None)
}

pub fn classify_ip_addr_with_rtt(addr: &SocketAddr, rtt_ms: Option<u32>) -> &'static str {
    match addr.ip() {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            // Exclude Tailscale CGNAT (100.64/10) and proxy TUN (198.18/15) from LAN
            if (oct[0] == 100 && (64..=127).contains(&oct[1]))
                || (oct[0] == 198 && (oct[1] == 18 || oct[1] == 19))
            {
                return "direct";
            }
            if v4.is_loopback()
                || (oct[0] == 192 && oct[1] == 168)
                || oct[0] == 10
                || (oct[0] == 172 && (16..=31).contains(&oct[1]))
            {
                if rtt_ms.map(|ms| ms > 25).unwrap_or(false) {
                    "direct"
                } else {
                    "lan"
                }
            } else {
                "direct"
            }
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unique_local() || (v6.segments()[0] & 0xffc0 == 0xfe80) {
                "lan"
            } else {
                "direct"
            }
        }
    }
}

/// Per-path QUIC keep-alive. Every open path (direct or relay) sends a PING this often, so each
/// path's RTT estimate refreshes about once per second for the live route-latency display while
/// costing well under 1 KB/s per connection.
pub const PATH_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(1);

/// Classify the remote address of a direct (non-relay) path for display.
///
/// Returns `"tailscale"` for Tailscale addresses (100.64.0.0/10 and fd7a:115c:a1e0::/48), whose
/// packets travel inside Tailscale's own tunnel, and otherwise the same `"lan"` / `"direct"`
/// classification as [`classify_ip_addr_with_rtt`].
pub fn path_kind_for_ip(addr: &SocketAddr, rtt_ms: Option<u32>) -> &'static str {
    match addr.ip() {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            if oct[0] == 100 && (64..=127).contains(&oct[1]) {
                return "tailscale";
            }
        }
        IpAddr::V6(v6) => {
            let seg = v6.segments();
            if seg[0] == 0xfd7a && seg[1] == 0x115c && seg[2] == 0xa1e0 {
                return "tailscale";
            }
        }
    }
    classify_ip_addr_with_rtt(addr, rtt_ms)
}

/// One open network path of an iroh connection, as shown in the route list.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PathSample {
    /// `"lan"`, `"direct"`, `"tailscale"` or `"relay"`.
    pub kind: &'static str,
    /// Smoothed QUIC RTT of this path; `None` until a packet has come back over it.
    pub rtt_ms: Option<u32>,
    /// Remote socket address, or the normalized relay URL for relay paths.
    pub remote: Option<String>,
    /// Whether iroh currently sends application data over this path.
    pub selected: bool,
}

/// Snapshot every open path of `conn` (direct and relay) with its own RTT.
pub fn sample_connection_paths(conn: &iroh::endpoint::Connection) -> Vec<PathSample> {
    let paths = conn.paths();
    let mut out = Vec::with_capacity(paths.len());
    for p in paths.iter() {
        let stats = p.stats();
        // Before anything arrives on a path its RTT is only the configured initial guess.
        let rtt_ms = (stats.udp_rx.datagrams > 0).then(|| (stats.rtt.as_millis() as u32).max(1));
        let (kind, remote) = if let TransportAddr::Ip(sa) = p.remote_addr() {
            (path_kind_for_ip(sa, rtt_ms), Some(sa.to_string()))
        } else if let TransportAddr::Custom(ca) = p.remote_addr() {
            if let Some(v4) = decode_phys_addr(ca) {
                let sa = SocketAddr::V4(v4);
                (path_kind_for_ip(&sa, rtt_ms), Some(sa.to_string()))
            } else if let Some(name) = relay_name(ca) {
                ("relay", Some(name.into()))
            } else {
                continue;
            }
        } else if p.is_relay() {
            let url = match p.remote_addr() {
                TransportAddr::Relay(u) => Some(fastdesk_proto::normalize_relay_url(u.as_str())),
                _ => None,
            };
            ("relay", url)
        } else {
            continue;
        };
        out.push(PathSample {
            kind,
            rtt_ms,
            remote,
            selected: p.is_selected(),
        });
    }
    out
}

/// Wait up to `max_wait` for `conn` to send over a direct path (iroh switches from the relay
/// path once hole punching succeeds). Returns the final path status either way.
pub async fn wait_for_direct_path(
    conn: &iroh::endpoint::Connection,
    max_wait: Duration,
) -> TunnelPathStatus {
    let deadline = Instant::now() + max_wait;
    loop {
        let st = inspect_connection_path(conn);
        if !st.is_relay || conn.close_reason().is_some() || Instant::now() >= deadline {
            return st;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The best measured direct (non-relay) path: the selected one if iroh is using a direct path,
/// otherwise the lowest-RTT direct path that has carried packets.
pub fn best_direct_path(samples: &[PathSample]) -> Option<&PathSample> {
    samples
        .iter()
        .filter(|s| s.kind != "relay" && s.rtt_ms.is_some())
        .min_by_key(|s| (!s.selected, s.rtt_ms.unwrap_or(u32::MAX)))
}

/// The relay path of a connection, if one is open.
pub fn relay_path(samples: &[PathSample]) -> Option<&PathSample> {
    samples
        .iter()
        .filter(|s| s.kind == "relay")
        .min_by_key(|s| (!s.selected, s.rtt_ms.is_none()))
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
                over_tcp: false,
            };
            if selected {
                return st;
            }
            best_fallback = Some(st);
        } else if let TransportAddr::Custom(ca) = p.remote_addr() {
            if let Some(v4) = decode_phys_addr(ca) {
                let sa = SocketAddr::V4(v4);
                let mode = classify_ip_addr_with_rtt(&sa, rtt).to_string();
                let st = TunnelPathStatus {
                    link_mode: mode,
                    rtt_ms: rtt,
                    remote_addr: Some(format!("{sa} (phys)")),
                    is_relay: false,
                    over_tcp: false,
                };
                if selected {
                    return st;
                }
                best_fallback = Some(st);
            } else if let Some(name) = relay_name(ca).filter(|_| selected || best_fallback.is_none()) {
                let st = TunnelPathStatus {
                    link_mode: "relay".into(),
                    rtt_ms: rtt,
                    remote_addr: Some(name.into()),
                    is_relay: true,
                    over_tcp: false,
                };
                if selected {
                    return st;
                }
                best_fallback = Some(st);
            }
        } else if p.is_relay() && (selected || best_fallback.is_none()) {
            let relay_addr = match p.remote_addr() {
                TransportAddr::Relay(u) => Some(fastdesk_proto::normalize_relay_url(u.as_str())),
                _ => None,
            };
            let st = TunnelPathStatus {
                link_mode: "relay".into(),
                rtt_ms: rtt,
                remote_addr: relay_addr,
                is_relay: true,
                over_tcp: true,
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
        over_tcp: true,
    })
}

/// A direct or relay-only `iroh` QUIC connection dialed with `CORE_ALPN` (`fastdesk-core/1`),
/// retaining any temporary relay-only `Endpoint` for its full lifetime.
pub struct DialedCoreConnection {
    pub host_endpoint_id: String,
    pub conn: iroh::endpoint::Connection,
    pub owned_endpoint: Option<Endpoint>,
    pub dial_mode: TunnelDialMode,
    pub status: TunnelPathStatus,
}

impl DialedCoreConnection {
    pub fn into_parts(
        mut self,
    ) -> (
        iroh::endpoint::Connection,
        Option<Endpoint>,
        TunnelPathStatus,
        TunnelDialMode,
    ) {
        let ep = self.owned_endpoint.take();
        (self.conn.clone(), ep, self.status.clone(), self.dial_mode)
    }
}

impl Drop for DialedCoreConnection {
    fn drop(&mut self) {
        if let Some(ep) = self.owned_endpoint.take() {
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                rt.spawn(async move {
                    ep.close().await;
                });
            }
        }
    }
}

impl P2pNode {
    /// Dial a peer over `CORE_ALPN` (`fastdesk-core/1`) honoring `DirectPreferred` / `RelayOnly` / `Auto`.
    pub async fn connect_core(
        &self,
        host_endpoint_id_str: &str,
        direct_addrs: &[String],
        relay_url: Option<&str>,
        dial_mode: TunnelDialMode,
    ) -> Result<DialedCoreConnection, String> {
        self.connect_core_observed(
            host_endpoint_id_str,
            direct_addrs,
            relay_url,
            dial_mode,
            false,
            &|_| {},
        )
        .await
    }

    pub(crate) async fn connect_core_observed(
        &self,
        host_endpoint_id_str: &str,
        direct_addrs: &[String],
        relay_url: Option<&str>,
        dial_mode: TunnelDialMode,
        punch_blocked: bool,
        on_path: &(dyn Fn(&TunnelPathStatus) + Sync),
    ) -> Result<DialedCoreConnection, String> {
        let host_ep: EndpointId = host_endpoint_id_str
            .trim()
            .parse()
            .map_err(|e| format!("invalid host endpoint id: {e}"))?;

        let (conn, mut ep_guard) = match dial_mode {
            TunnelDialMode::RelayOnly => {
                let (relay_ep, resolved_relay, udp_relay) = self.bind_relay_only_client(relay_url).await?;
                let guard = EndpointDropGuard(Some(relay_ep));
                let mut addrs: Vec<TransportAddr> = Vec::new();
                if let Some(r_url) = resolved_relay {
                    addrs.push(TransportAddr::Relay(r_url));
                }
                addrs.extend(at_udp_relay(udp_relay.as_ref(), &host_ep).await);
                let target_addr = EndpointAddr::from_parts(host_ep, addrs);
                let conn = tokio::time::timeout(
                    Duration::from_secs(9),
                    guard.0.as_ref().unwrap().connect(target_addr, CORE_ALPN),
                )
                .await
                .map_err(|_| "Core 中继连接超时".to_string())?
                .map_err(|e| format!("Core 中继连接失败: {e:#}"))?;
                (conn, guard)
            }
            TunnelDialMode::Auto | TunnelDialMode::DirectPreferred => {
                let mut addrs = self.build_target_addrs(direct_addrs, relay_url);
                let udp_wait = if direct_addrs.is_empty() {
                    Duration::from_millis(500)
                } else {
                    Duration::from_millis(160)
                };
                addrs.extend(
                    at_udp_relay_bounded(
                        self.udp_relay.as_ref(),
                        &host_ep,
                        udp_wait,
                        !direct_addrs.is_empty(),
                    )
                    .await,
                );
                let target_addr = EndpointAddr::from_parts(host_ep, addrs);
                let conn = tokio::time::timeout(
                    Duration::from_secs(8),
                    crate::stale::connect(&self.endpoint, target_addr, CORE_ALPN),
                )
                .await
                .map_err(|_| "Core QUIC 连接超时".to_string())?
                .map_err(|e| format!("Core QUIC 连接失败: {e:#}"))?;
                (conn, EndpointDropGuard(None))
            }
        };

        let mut status = inspect_connection_path(&conn);
        on_path(&status);
        let settle_budget = direct_settle_budget(dial_mode, status.rtt_ms, punch_blocked);
        if !settle_budget.is_zero() && status.is_relay {
            let settle_started = Instant::now();
            while settle_started.elapsed() < settle_budget && conn.close_reason().is_none() {
                tokio::time::sleep(Duration::from_millis(50)).await;
                let next = inspect_connection_path(&conn);
                if next.link_mode != status.link_mode || next.rtt_ms != status.rtt_ms {
                    on_path(&next);
                }
                status = next;
                if !status.is_relay {
                    break;
                }
            }
        }

        Ok(DialedCoreConnection {
            host_endpoint_id: host_endpoint_id_str.trim().to_string(),
            conn,
            owned_endpoint: ep_guard.0.take(),
            dial_mode,
            status,
        })
    }
}

/// An authenticated iroh connection pre-warmed in the background without binding any local
/// loopback ports yet, preventing TCP/UDP port collisions during live mid-session route switches.
pub struct PrewarmedTunnel {
    pub host_endpoint_id: String,
    pub conn: iroh::endpoint::Connection,
    pub owned_endpoint: Option<Endpoint>,
    pub dial_mode: TunnelDialMode,
    pub status: TunnelPathStatus,
    activated: bool,
}

/// Verify over an existing authenticated tunnel connection that the remote peer and its
/// Sidecar `/v1/health` endpoint respond within `timeout` (1 RTT when alive).
pub async fn sidecar_health_over(
    conn: &iroh::endpoint::Connection,
    sidecar_port: u16,
    timeout: Duration,
) -> bool {
    if sidecar_port == 0 || conn.close_reason().is_some() {
        return false;
    }
    let res = tokio::time::timeout(timeout, async {
        let (mut tx, mut rx) = conn.open_bi().await.ok()?;
        let port_bytes = sidecar_port.to_be_bytes();
        let mut req = Vec::with_capacity(68);
        req.extend_from_slice(&[MAGIC_AUTH_REQ, KIND_TCP_PROXY, port_bytes[0], port_bytes[1]]);
        req.extend_from_slice(
            b"GET /v1/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        tx.write_all(&req).await.ok()?;
        let _ = tx.finish();

        let mut buf = [0u8; 64];
        let mut read_len = 0usize;
        while read_len < 12 {
            match rx.read(&mut buf[read_len..]).await {
                Ok(Some(n)) if n > 0 => read_len += n,
                _ => break,
            }
        }
        Some(is_http_200_health_response(&buf[..read_len]))
    })
    .await;
    matches!(res, Ok(Some(true)))
}

pub(crate) fn is_http_200_health_response(buf: &[u8]) -> bool {
    buf.starts_with(b"HTTP/1.1 200") || buf.starts_with(b"HTTP/1.0 200")
}

impl PrewarmedTunnel {
    /// Actively verify over the existing QUIC connection that the remote peer and its
    /// Sidecar `/v1/health` endpoint respond within `timeout` (1 RTT when alive).
    pub async fn probe_sidecar_health(&self, sidecar_port: u16, timeout: Duration) -> bool {
        sidecar_health_over(&self.conn, sidecar_port, timeout).await
    }

    pub fn close(mut self) {
        self.activated = true;
        self.conn.close(0u32.into(), b"prewarm_cancelled");
        if let Some(ep) = self.owned_endpoint.take() {
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                rt.spawn(async move {
                    ep.close().await;
                });
            }
        }
    }
}

impl Drop for PrewarmedTunnel {
    fn drop(&mut self) {
        if !self.activated {
            self.conn.close(0u32.into(), b"prewarm_dropped");
            if let Some(ep) = self.owned_endpoint.take() {
                if let Ok(rt) = tokio::runtime::Handle::try_current() {
                    rt.spawn(async move {
                        ep.close().await;
                    });
                }
            }
        }
    }
}

struct EndpointDropGuard(Option<Endpoint>);
impl Drop for EndpointDropGuard {
    fn drop(&mut self) {
        if let Some(ep) = self.0.take() {
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                rt.spawn(async move {
                    ep.close().await;
                });
            }
        }
    }
}

pub struct TunnelBridge {
    pub local_ip: String,
    pub host_endpoint_id: String,
    pub conn: iroh::endpoint::Connection,
    owned_endpoint: Mutex<Option<Endpoint>>,
    dial_mode: TunnelDialMode,
    shutdown_tx: watch::Sender<bool>,
    tcp_bound_ports: Mutex<HashMap<u16, u16>>,
    udp_bound_ports: Arc<HashMap<u16, u16>>,
    media_udp_triplet: (u16, u16, u16),
    listener_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    bind_ip: Ipv4Addr,
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

fn parse_rtsp_content_length(hdr: &[u8]) -> usize {
    let text = String::from_utf8_lossy(hdr);
    for line in text.split("\r\n") {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(n) = v.trim().parse::<usize>() {
                    return n;
                }
            }
        }
    }
    0
}

fn rewrite_transport_server_port(line: &str, udp_map: &HashMap<u16, u16>) -> String {
    let lower = line.to_ascii_lowercase();
    let Some(pos) = lower.find("server_port=") else {
        return line.to_string();
    };
    let val_start = pos + "server_port=".len();
    let rest = &line[val_start..];
    let first_digits = rest
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if first_digits == 0 {
        return line.to_string();
    }
    let Ok(orig_start) = rest[..first_digits].parse::<u16>() else {
        return line.to_string();
    };
    let Some(&mapped_start) = udp_map.get(&orig_start) else {
        return line.to_string();
    };

    let after_first = &rest[first_digits..];
    let mut out = String::with_capacity(line.len() + 8);
    out.push_str(&line[..val_start]);
    out.push_str(&mapped_start.to_string());
    if let Some(after_dash) = after_first.strip_prefix('-') {
        let second_digits = after_dash
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if second_digits > 0 {
            if let Ok(orig_end) = after_dash[..second_digits].parse::<u16>() {
                let mapped_end = udp_map
                    .get(&orig_end)
                    .copied()
                    .unwrap_or_else(|| mapped_start.saturating_add(orig_end.saturating_sub(orig_start)));
                out.push('-');
                out.push_str(&mapped_end.to_string());
                out.push_str(&after_dash[second_digits..]);
                return out;
            }
        }
    }
    out.push_str(after_first);
    out
}

fn rewrite_rtsp_header_block(hdr: &[u8], udp_map: &HashMap<u16, u16>) -> Vec<u8> {
    if udp_map.is_empty() || hdr.len() < 5 || !hdr[..5].eq_ignore_ascii_case(b"RTSP/") {
        return hdr.to_vec();
    }
    let text = String::from_utf8_lossy(hdr);
    let mut out = String::with_capacity(hdr.len() + 16);
    for (idx, line) in text.split("\r\n").enumerate() {
        if idx > 0 {
            out.push_str("\r\n");
        }
        if let Some((k, _)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("transport") {
                out.push_str(&rewrite_transport_server_port(line, udp_map));
                continue;
            }
        }
        out.push_str(line);
    }
    out.into_bytes()
}

async fn forward_rtsp_tcp_stream(
    tcp_stream: tokio::net::TcpStream,
    mut quic_tx: iroh::endpoint::SendStream,
    mut quic_rx: iroh::endpoint::RecvStream,
    udp_map: Arc<HashMap<u16, u16>>,
) {
    let (mut tcp_r, mut tcp_w) = tcp_stream.into_split();
    let c2s = async move {
        let _ = tokio::io::copy(&mut tcp_r, &mut quic_tx).await;
        let _ = quic_tx.finish();
    };
    let s2c = async move {
        let mut buf: Vec<u8> = Vec::with_capacity(2048);
        let mut tmp = [0u8; 4096];
        loop {
            let mut hdr_end = find_header_end(&buf);
            while hdr_end.is_none() {
                if buf.len() >= 5 && !buf[..5].eq_ignore_ascii_case(b"RTSP/") {
                    if tcp_w.write_all(&buf).await.is_ok() {
                        let _ = tokio::io::copy(&mut quic_rx, &mut tcp_w).await;
                    }
                    let _ = tcp_w.shutdown().await;
                    return;
                }
                if buf.len() > 64 * 1024 {
                    if tcp_w.write_all(&buf).await.is_ok() {
                        let _ = tokio::io::copy(&mut quic_rx, &mut tcp_w).await;
                    }
                    let _ = tcp_w.shutdown().await;
                    return;
                }
                match quic_rx.read(&mut tmp).await {
                    Ok(Some(n)) if n > 0 => {
                        buf.extend_from_slice(&tmp[..n]);
                        hdr_end = find_header_end(&buf);
                    }
                    _ => {
                        if !buf.is_empty() {
                            let _ = tcp_w.write_all(&buf).await;
                        }
                        let _ = tcp_w.shutdown().await;
                        return;
                    }
                }
            }
            let end = hdr_end.unwrap();
            let content_len = parse_rtsp_content_length(&buf[..end]);
            let rewritten = rewrite_rtsp_header_block(&buf[..end], &udp_map);
            if tcp_w.write_all(&rewritten).await.is_err() {
                return;
            }
            buf.drain(..end);

            let mut remaining = content_len;
            if remaining > 0 && !buf.is_empty() {
                let take = remaining.min(buf.len());
                if tcp_w.write_all(&buf[..take]).await.is_err() {
                    return;
                }
                buf.drain(..take);
                remaining -= take;
            }
            while remaining > 0 {
                let want = remaining.min(tmp.len());
                match quic_rx.read(&mut tmp[..want]).await {
                    Ok(Some(n)) if n > 0 => {
                        if tcp_w.write_all(&tmp[..n]).await.is_err() {
                            return;
                        }
                        remaining -= n;
                    }
                    _ => {
                        let _ = tcp_w.shutdown().await;
                        return;
                    }
                }
            }
        }
    };
    let _ = tokio::join!(c2s, s2c);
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

        let (conn, mut ep_guard) = match dial_mode {
            TunnelDialMode::RelayOnly => {
                let (relay_ep, resolved_relay, udp_relay) = node.bind_relay_only_client(relay_url).await?;
                let guard = EndpointDropGuard(Some(relay_ep));
                let mut addrs: Vec<TransportAddr> = Vec::new();
                if let Some(r_url) = resolved_relay {
                    addrs.push(TransportAddr::Relay(r_url));
                }
                addrs.extend(at_udp_relay(udp_relay.as_ref(), &host_ep).await);
                let target_addr = EndpointAddr::from_parts(host_ep, addrs);
                let conn = tokio::time::timeout(
                    Duration::from_secs(9),
                    guard.0.as_ref().unwrap().connect(target_addr, TUNNEL_ALPN),
                )
                .await
                .map_err(|_| "中继连接超时".to_string())?
                .map_err(|e| format!("中继连接失败: {e:#}"))?;
                (conn, guard)
            }
            TunnelDialMode::Auto | TunnelDialMode::DirectPreferred => {
                let mut addrs = node.build_target_addrs(direct_addrs, relay_url);
                addrs.extend(at_udp_relay(node.udp_relay.as_ref(), &host_ep).await);
                let target_addr = EndpointAddr::from_parts(host_ep, addrs);
                let conn = tokio::time::timeout(
                    Duration::from_secs(8),
                    crate::stale::connect(&node.endpoint, target_addr, TUNNEL_ALPN),
                )
                .await
                .map_err(|_| "iroh connect timed out".to_string())?
                .map_err(|e| format!("iroh connect failed: {e:#}"))?;
                (conn, EndpointDropGuard(None))
            }
        };

        // Stream #0 Workspace HMAC authentication (bounded by 6s timeout)
        let auth_res: Result<[u8; 2], String> = tokio::time::timeout(Duration::from_secs(6), async {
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
            Ok(reply)
        })
        .await
        .map_err(|_| {
            conn.close(2u32.into(), b"auth_timeout");
            "工作区握手鉴权超时".to_string()
        })?;
        let reply = match auth_res {
            Ok(r) => r,
            Err(e) => {
                conn.close(2u32.into(), b"auth_err");
                return Err(e);
            }
        };
        if reply != [MAGIC_AUTH_REQ, AUTH_OK] {
            conn.close(2u32.into(), b"auth_rejected");
            return Err("远端拒绝接入：工作区口令不匹配".into());
        }

        // For DirectPreferred and Auto, allow a brief settle window for iroh CallMeMaybe
        // hole-punching to promote from initial relay handshake to direct IP before reporting status.
        // Keep this short (<=360ms): iroh continues seamless Relay->Direct promotion in background.
        let mut status = inspect_connection_path(&conn);
        let settle_ticks = match dial_mode {
            TunnelDialMode::DirectPreferred => 16,
            TunnelDialMode::Auto => 12,
            TunnelDialMode::RelayOnly => 0,
        };
        if settle_ticks > 0 && status.is_relay {
            for _ in 0..settle_ticks {
                tokio::time::sleep(Duration::from_millis(60)).await;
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
            owned_endpoint: ep_guard.0.take(),
            dial_mode,
            status,
            activated: false,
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
        Self::activate_prewarmed_inner(prewarmed, media_port, sidecar_port, false).await
    }

    /// Strict activation for streaming sessions: requires exact loopback bindings on
    /// HTTPS/RTSP TCP ports and Video/Control/Audio UDP ports so Moonlight never
    /// silently falls back to ephemeral ports or misroutes onto another peer's sockets.
    pub async fn activate_prewarmed_strict(
        prewarmed: PrewarmedTunnel,
        media_port: u16,
        sidecar_port: u16,
    ) -> Result<Self, String> {
        Self::activate_prewarmed_inner(prewarmed, media_port, sidecar_port, true).await
    }

    async fn activate_prewarmed_inner(
        mut prewarmed: PrewarmedTunnel,
        media_port: u16,
        sidecar_port: u16,
        require_exact_media_ports: bool,
    ) -> Result<Self, String> {
        prewarmed.activated = true;
        let host_endpoint_id = prewarmed.host_endpoint_id.clone();
        let conn = prewarmed.conn.clone();
        let owned_endpoint = prewarmed.owned_endpoint.take();
        let dial_mode = prewarmed.dial_mode;

        // Choose loopback bind IP: on Windows 127.0.0.0/8 is natively routed; strictly use 127.0.0.2
        // (NEVER 127.0.0.1!) so local services are never shadowed. Both TCP (sidecar, HTTP, HTTPS,
        // RTSP) and UDP (Video, Control, Audio) bind ephemeral :0 ports, and the RTSP proxy rewrites
        // `server_port=` headers to the local ephemeral UDP ports so two FastDesk Native hosts on the
        // same port (37989) NEVER collide on loopback!
        #[cfg(target_os = "windows")]
        let bind_ip = Ipv4Addr::new(127, 0, 0, 2);
        #[cfg(not(target_os = "windows"))]
        let bind_ip = Ipv4Addr::LOCALHOST;

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut tasks: Vec<tokio::task::JoinHandle<()>> = Vec::new();

        // 1. Bind UDP Video (1), Control (2), Audio (3) FIRST on ephemeral :0 ports so we can pass
        //    the remote->local UDP port table to the RTSP TCP rewriter.
        let udp_channels = [
            (1u8, media_port.saturating_add(9)),
            (2u8, media_port.saturating_add(10)),
            (3u8, media_port.saturating_add(11)),
        ];
        let mut udp_client_targets: HashMap<(u8, u16), (Arc<UdpSocket>, Arc<Mutex<Option<SocketAddr>>>)> =
            HashMap::new();
        let mut bound_udp = HashMap::new();
        for (ch, port) in udp_channels {
            let sock_res = bind_high_throughput_udp(SocketAddr::from((bind_ip, 0)));
            match sock_res {
                Ok(sock) => {
                    let actual_local = sock.local_addr().map(|a| a.port()).unwrap_or(port);
                    bound_udp.insert(port, actual_local);
                    let sock = Arc::new(sock);
                    let last_client = Arc::new(Mutex::new(None));
                    udp_client_targets.insert((ch, port), (Arc::clone(&sock), Arc::clone(&last_client)));

                    let sock_tx = Arc::clone(&sock);
                    let conn_tx = conn.clone();
                    let jumbo_sem = Arc::new(Semaphore::new(512));
                    let mut rx_stop = shutdown_rx.clone();
                    let client_ref = Arc::clone(&last_client);
                    tasks.push(tokio::spawn(async move {
                        let mut buf = vec![0u8; 4096];
                        loop {
                            tokio::select! {
                                res = sock_tx.recv_from(&mut buf) => {
                                    match res {
                                        Ok((n, src)) => {
                                            if let Ok(mut g) = client_ref.lock() {
                                                *g = Some(src);
                                            }
                                            if send_udp_over_conn_nonblocking(&conn_tx, &jumbo_sem, ch, port, &buf[..n]).is_err()
                                                && conn_tx.close_reason().is_some()
                                            {
                                                break;
                                            }
                                        }
                                        Err(ref e) if is_transient_udp_error(e) => continue,
                                        Err(_) => break,
                                    }
                                }
                                _ = rx_stop.changed() => break,
                            }
                        }
                    }));
                }
                Err(e) if require_exact_media_ports => {
                    let _ = shutdown_tx.send(true);
                    conn.close(0u32.into(), b"udp_bind_failed");
                    for h in tasks {
                        h.abort();
                    }
                    if let Some(ep) = owned_endpoint {
                        ep.close().await;
                    }
                    return Err(format!(
                        "无法分配本地串流 UDP 端口（{bind_ip}:0 -> {port}: {e}）；请重试或切换线路"
                    ));
                }
                Err(_) => {}
            }
        }
        let media_udp_triplet = (
            bound_udp.get(&media_port.saturating_add(9)).copied().unwrap_or(0),
            bound_udp.get(&media_port.saturating_add(10)).copied().unwrap_or(0),
            bound_udp.get(&media_port.saturating_add(11)).copied().unwrap_or(0),
        );
        let udp_port_map = Arc::new(bound_udp);

        // 2. Bind TCP ports (sidecar, HTTPS, HTTP, RTSP) all on ephemeral :0 ports.
        //    RTSP attaches `udp_port_map` so `SETUP` `Transport: ...;server_port=` rewrites seamlessly
        //    to the ephemeral local UDP sockets bound above.
        let https_port = media_port.saturating_sub(5);
        let rtsp_port = media_port.saturating_add(21);
        let tcp_ports: Vec<(u16, bool, Option<Arc<HashMap<u16, u16>>>)> = vec![
            (sidecar_port, false, None),
            (https_port, false, None),
            (media_port, false, None),
            (rtsp_port, require_exact_media_ports, Some(Arc::clone(&udp_port_map))),
        ];
        let mut bound_tcp = HashMap::new();
        for (p, must_bind, rtsp_udp_map) in tcp_ports {
            match Self::spawn_tcp_listener(
                conn.clone(),
                bind_ip,
                p,
                shutdown_rx.clone(),
                rtsp_udp_map,
            )
            .await
            {
                Ok((local_p, h)) => {
                    bound_tcp.insert(p, local_p);
                    tasks.push(h);
                }
                Err(e) if must_bind => {
                    let _ = shutdown_tx.send(true);
                    conn.close(0u32.into(), b"bind_failed");
                    for h in tasks {
                        h.abort();
                    }
                    if let Some(ep) = owned_endpoint {
                        ep.close().await;
                    }
                    return Err(format!("本地媒体端口 {bind_ip}:0 (映射 {p}) 分配失败: {e}"));
                }
                Err(_) => {}
            }
        }

        let targets = Arc::new(udp_client_targets);
        // Relay server UDP packets -> local client socket
        let conn_dg = conn.clone();
        let targets_dg = Arc::clone(&targets);
        let mut dg_stop = shutdown_rx.clone();
        tasks.push(tokio::spawn(async move {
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
                                if let Err(e) = sock.try_send_to(&dgram[3..], addr) {
                                    // Never stall control (ch=2) or audio (ch=3) behind a congested local
                                    // video socket; drop stale video shards on WouldBlock instead.
                                    if ch != 1 && e.kind() == std::io::ErrorKind::WouldBlock {
                                        let _ = sock.send_to(&dgram[3..], addr).await;
                                    }
                                }
                            }
                        }
                    }
                    _ = dg_stop.changed() => break,
                }
            }
        }));

        let conn_uni = conn.clone();
        let targets_uni = Arc::downgrade(&targets);
        let mut uni_stop = shutdown_rx.clone();
        tasks.push(tokio::spawn(async move {
            loop {
                tokio::select! {
                    res = conn_uni.accept_uni() => {
                        let Ok(mut rx) = res else { break };
                        // Use Weak so detached jumbo-UDP tasks NEVER keep UdpSocket bindings alive past close()
                        let targets_weak = targets_uni.clone();
                        let mut stop_in = uni_stop.clone();
                        tokio::spawn(async move {
                            let mut hdr = [0u8; 7];
                            let read_hdr = tokio::select! {
                                r = rx.read_exact(&mut hdr) => r.is_ok(),
                                _ = stop_in.changed() => false,
                            };
                            if !read_hdr || hdr[0] != MAGIC_AUTH_REQ || hdr[1] != KIND_UDP_JUMBO {
                                return;
                            }
                            let ch = hdr[2];
                            let port = u16::from_be_bytes([hdr[3], hdr[4]]);
                            let len = u16::from_be_bytes([hdr[5], hdr[6]]) as usize;
                            let mut buf = vec![0u8; len];
                            let read_body = tokio::select! {
                                r = rx.read_exact(&mut buf) => r.is_ok(),
                                _ = stop_in.changed() => false,
                            };
                            if !read_body {
                                return;
                            }
                            if let Some(t_arc) = targets_weak.upgrade() {
                                if let Some((sock, last_cli)) = t_arc.get(&(ch, port)) {
                                    let target = last_cli.lock().ok().and_then(|g| *g);
                                    if let Some(addr) = target {
                                        let _ = sock.send_to(&buf, addr).await;
                                    }
                                }
                            }
                        });
                    }
                    _ = uni_stop.changed() => break,
                }
            }
        }));
        drop(targets);

        Ok(Self {
            local_ip: bind_ip.to_string(),
            host_endpoint_id,
            conn,
            owned_endpoint: Mutex::new(owned_endpoint),
            dial_mode,
            shutdown_tx,
            tcp_bound_ports: Mutex::new(bound_tcp),
            udp_bound_ports: udp_port_map,
            media_udp_triplet,
            listener_tasks: Mutex::new(tasks),
            bind_ip,
        })
    }

    async fn spawn_tcp_listener(
        conn: iroh::endpoint::Connection,
        bind_ip: Ipv4Addr,
        remote_port: u16,
        mut shutdown_rx: watch::Receiver<bool>,
        rtsp_udp_map: Option<Arc<HashMap<u16, u16>>>,
    ) -> Result<(u16, tokio::task::JoinHandle<()>), String> {
        let listener = TcpListener::bind((bind_ip, 0))
            .await
            .map_err(|e| format!("bind {bind_ip}:0 (for {remote_port}): {e}"))?;
        let local_port = listener
            .local_addr()
            .map(|a| a.port())
            .unwrap_or(remote_port);
        let handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    res = listener.accept() => {
                        let Ok((mut tcp_stream, _)) = res else { break };
                        let _ = tcp_stream.set_nodelay(true);
                        let conn_c = conn.clone();
                        let udp_map_c = rtsp_udp_map.clone();
                        tokio::spawn(async move {
                            let Ok((mut tx, rx)) = conn_c.open_bi().await else {
                                return;
                            };
                            let mut hdr = [MAGIC_AUTH_REQ, KIND_TCP_PROXY, 0, 0];
                            hdr[2..4].copy_from_slice(&remote_port.to_be_bytes());
                            if tx.write_all(&hdr).await.is_err() {
                                return;
                            }
                            if let Some(umap) = udp_map_c {
                                forward_rtsp_tcp_stream(tcp_stream, tx, rx, umap).await;
                            } else {
                                let mut joined = tokio::io::join(rx, tx);
                                let _ = tokio::io::copy_bidirectional(&mut tcp_stream, &mut joined).await;
                            }
                        });
                    }
                    _ = shutdown_rx.changed() => break,
                }
            }
        });
        Ok((local_port, handle))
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

    /// Returns the `(video, control, audio)` local ephemeral UDP ports bound for this tunnel.
    /// Passed to moonlight-common-c after RTSP handshake so encrypted `rtspenc://` streams
    /// still route through ephemeral loopback UDP sockets without colliding with a local host.
    pub fn local_media_udp_ports(&self) -> (u16, u16, u16) {
        self.media_udp_triplet
    }

    /// Ensure an extra TCP port (e.g., dynamically reported RTSP port) is forwarded locally.
    pub async fn ensure_tcp_port(&self, remote_port: u16) -> Result<u16, String> {
        if *self.shutdown_tx.borrow() {
            return Err("tunnel bridge already closed".into());
        }
        if let Some(&existing) = self
            .tcp_bound_ports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&remote_port)
        {
            return Ok(existing);
        }
        let (local_port, handle) = Self::spawn_tcp_listener(
            self.conn.clone(),
            self.bind_ip,
            remote_port,
            self.shutdown_tx.subscribe(),
            Some(Arc::clone(&self.udp_bound_ports)),
        )
        .await?;
        if *self.shutdown_tx.borrow() {
            handle.abort();
            return Err("tunnel bridge closed during port bind".into());
        }
        let mut map = self.tcp_bound_ports.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&existing) = map.get(&remote_port) {
            handle.abort();
            return Ok(existing);
        }
        map.insert(remote_port, local_port);
        drop(map);
        if let Ok(mut g) = self.listener_tasks.lock() {
            if *self.shutdown_tx.borrow() {
                handle.abort();
                return Err("tunnel bridge closed during port registration".into());
            }
            g.push(handle);
        }
        Ok(local_port)
    }

    /// Synchronously stop and await release of all local TCP/UDP loopback bindings before
    /// activating a replacement bridge (eliminates EADDRINUSE collisions on hot-switch).
    pub async fn close(&self) {
        let _ = self.shutdown_tx.send(true);
        // Close QUIC connection FIRST so any blocked accept_uni / read_exact / read_datagram wakes immediately
        self.conn.close(0u32.into(), b"bridge_closed");
        let handles: Vec<_> = self
            .listener_tasks
            .lock()
            .map(|mut g| g.drain(..).collect())
            .unwrap_or_default();
        for h in &handles {
            h.abort();
        }
        for h in handles {
            let _ = h.await;
        }
        let ep = self.owned_endpoint.lock().ok().and_then(|mut g| g.take());
        if let Some(ep) = ep {
            ep.close().await;
        }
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
        if let Ok(mut g) = self.listener_tasks.lock() {
            for h in g.drain(..) {
                h.abort();
            }
        }
        self.conn.close(0u32.into(), b"bridge_dropped");
        if let Ok(mut g) = self.owned_endpoint.lock() {
            if let Some(ep) = g.take() {
                if let Ok(rt) = tokio::runtime::Handle::try_current() {
                    rt.spawn(async move {
                        ep.close().await;
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_header_injection_replaces_existing_token_and_preserves_body() {
        let raw = b"POST /v1/clipboard HTTP/1.1\r\nHost: 127.0.0.1:27995\r\nAuthorization: Bearer evil-spoof\r\nX-FastDesk-Token: spoof\r\nX-FastDesk-Tunneled: 0\r\nConnection: keep-alive\r\nContent-Length: 5\r\n\r\nhello";
        let out = inject_sidecar_auth_headers(raw, "REAL-LOCAL-SECRET");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("Authorization: Bearer REAL-LOCAL-SECRET\r\n"));
        assert!(text.contains("X-FastDesk-Token: REAL-LOCAL-SECRET\r\n"));
        assert!(text.contains("X-FastDesk-Tunneled: 1\r\n"));
        assert!(!text.contains("X-FastDesk-Tunneled: 0"));
        assert!(!text.contains("spoof"));
        assert!(!text.contains("evil-spoof"));
        assert!(text.contains("Connection: close\r\n"));
        assert!(!text.contains("keep-alive"));
        assert!(text.ends_with("\r\n\r\nhello"));
    }

    #[test]
    fn http_header_injection_preserves_websocket_upgrade() {
        let raw = b"GET /v1/terminal/sessions/term-1/ws HTTP/1.1\r\nHost: 127.0.0.1:27995\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
        let out = inject_sidecar_auth_headers(raw, "REAL-LOCAL-SECRET");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("Authorization: Bearer REAL-LOCAL-SECRET\r\n"));
        assert!(text.contains("X-FastDesk-Token: REAL-LOCAL-SECRET\r\n"));
        assert!(text.contains("Connection: Upgrade\r\n"));
        assert!(text.contains("Upgrade: websocket\r\n"));
        assert!(!text.contains("Connection: close"));
    }

    #[test]
    fn rtsp_header_rewriter_maps_single_and_range_server_ports_and_ignores_non_rtsp() {
        let mut map = HashMap::new();
        map.insert(37998, 54101);
        map.insert(37999, 54102);
        map.insert(38000, 54103);

        let setup_video = b"RTSP/1.0 200 OK\r\nCSeq: 3\r\nSession: DEADBEEFCAFE;timeout=90\r\nTransport: unicast;server_port=37998\r\n\r\n";
        let out_video = String::from_utf8(rewrite_rtsp_header_block(setup_video, &map)).unwrap();
        assert!(out_video.contains("Transport: unicast;server_port=54101\r\n"));

        let setup_range = b"RTSP/1.0 200 OK\r\nCSeq: 4\r\nTransport: unicast;server_port=38000-38001;source=127.0.0.1\r\n\r\n";
        let out_range = String::from_utf8(rewrite_rtsp_header_block(setup_range, &map)).unwrap();
        assert!(out_range.contains("server_port=54103-54104;source=127.0.0.1"));

        let http_resp = b"HTTP/1.0 200 OK\r\nTransport: server_port=37998\r\n\r\n";
        assert_eq!(rewrite_rtsp_header_block(http_resp, &map), http_resp);
    }

    #[test]
    fn http_200_health_response_validation() {
        assert!(is_http_200_health_response(b"HTTP/1.1 200 OK\r\n"));
        assert!(is_http_200_health_response(b"HTTP/1.0 200 OK\r\n"));
        assert!(!is_http_200_health_response(b"HTTP/1.1 500 Error\r\n"));
        assert!(!is_http_200_health_response(b"HTTP/1.1 403"));
        assert!(!is_http_200_health_response(b""));
        assert!(!is_http_200_health_response(b"garbage"));
    }

    #[test]
    fn choose_best_relay_route_prefers_fast_physical_in_hk_and_switches_when_congested() {
        // HK case: physical en0 (8ms) beats or is within 30ms of VPN/proxy -> keep physical bypass
        assert_eq!(
            choose_best_relay_route(Some(8), Some(32), Some(80)),
            RelayTransportChoice::PhysicalBypass
        );
        assert_eq!(
            choose_best_relay_route(Some(40), Some(20), Some(90)),
            RelayTransportChoice::PhysicalBypass
        );

        // Mainland + CorpLink case: physical en0 congested (700ms) while default utun is 65ms
        assert_eq!(
            choose_best_relay_route(Some(700), Some(65), Some(150)),
            RelayTransportChoice::DefaultRoute
        );

        // Mainland + Clash proxy case: physical en0 & default blocked/slow, HTTP proxy is 120ms
        assert_eq!(
            choose_best_relay_route(None, Some(480), Some(120)),
            RelayTransportChoice::SystemProxy
        );
        assert_eq!(
            choose_best_relay_route(Some(900), None, Some(150)),
            RelayTransportChoice::SystemProxy
        );

        // Default route beats proxy on tie or within 25ms margin
        assert_eq!(
            choose_best_relay_route(None, Some(90), Some(75)),
            RelayTransportChoice::DefaultRoute
        );
        assert_eq!(
            choose_best_relay_route(None, None, None),
            RelayTransportChoice::DefaultRoute
        );
        // Healthy physical NIC keeps direct QUIC/UDP relay over a slightly faster HTTP proxy
        // that disables Relay QUIC and risks head-of-line stalls.
        assert_eq!(
            choose_best_relay_route(Some(210), None, Some(165)),
            RelayTransportChoice::PhysicalBypass
        );
    }

    #[test]
    fn phys_ipv4_filter_excludes_tailscale_and_proxy_fake_ips() {
        assert!(should_encode_phys_ipv4(Ipv4Addr::new(143, 89, 147, 100)));
        assert!(should_encode_phys_ipv4(Ipv4Addr::new(10, 79, 19, 223)));
        assert!(!should_encode_phys_ipv4(Ipv4Addr::new(100, 126, 239, 125)));
        assert!(!should_encode_phys_ipv4(Ipv4Addr::new(198, 18, 0, 1)));
        assert!(!should_encode_phys_ipv4(Ipv4Addr::LOCALHOST));
    }

    #[test]
    fn direct_settle_budget_scales_with_relay_rtt_and_skips_when_blocked() {
        assert_eq!(
            direct_settle_budget(TunnelDialMode::RelayOnly, Some(200), false),
            Duration::ZERO
        );
        assert_eq!(
            direct_settle_budget(TunnelDialMode::Auto, Some(200), true),
            Duration::ZERO
        );
        assert_eq!(
            direct_settle_budget(TunnelDialMode::Auto, Some(40), false),
            Duration::from_millis(1500)
        );
        assert_eq!(
            direct_settle_budget(TunnelDialMode::Auto, Some(300), false),
            Duration::from_millis(1800)
        );
        assert_eq!(
            direct_settle_budget(TunnelDialMode::Auto, Some(800), false),
            Duration::from_millis(3000)
        );
        assert_eq!(
            direct_settle_budget(TunnelDialMode::DirectPreferred, Some(300), false),
            Duration::from_millis(2200)
        );
    }
}

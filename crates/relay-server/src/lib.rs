use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use dashmap::DashMap;
use iroh_base::RelayUrl;
use iroh_relay::server::{
    Access, AccessControl, ClientRateLimit, ClientRequest, Limits, QuicConfig as IrohQuicConfig,
    RelayConfig as IrohRelayConfig, Server as IrohRelayServer, ServerConfig as IrohServerConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod device_groups;
mod metered_transport;
mod udp;
mod usage;
use metered_transport::MeteredRelay;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct RelayServerSettings {
    pub relay_bind: String,
    pub rendezvous_bind: String,
    #[serde(default = "default_quic_bind")]
    pub quic_bind: String,
    /// The relay over UDP. The default is the same port number as `relay_bind`, because devices look
    /// for it at the one of the relay's address. An empty string turns it off.
    pub udp_relay_bind: Option<String>,
    pub public_relay_url: Option<String>,
    pub region_label: String,
    pub require_invite: bool,
    pub invite_codes: Vec<String>,
    /// Per-client upstream cap on relay (Mbps), 0 = uncapped (direct P2P is always uncapped)
    pub relay_client_max_mbps: u32,
    /// Monthly quota budget per invite code in GB (tracked & exposed on /v1/quota)
    pub monthly_quota_gb: u64,
    /// Enable authenticated relay payload metering and UTC-month checkpoints.
    /// Omit to retain the stock relay and in-memory rendezvous estimates.
    pub usage_ledger_path: Option<std::path::PathBuf>,
    /// Durable v2 membership and encrypted-profile ledger. None disables v2 sync.
    pub device_group_ledger_path: Option<std::path::PathBuf>,
    /// Max concurrent metered relay connections per invite code
    #[serde(default = "default_max_conns_per_invite")]
    pub max_conns_per_invite: usize,
    /// Max stored peer records per room namespace
    pub max_peers_per_room: usize,
    /// Max number of rooms held in memory
    pub max_rooms: usize,
}

pub const DEFAULT_MAX_CONNS_PER_INVITE: usize = 64;

fn default_quic_bind() -> String {
    "0.0.0.0:7842".into()
}

fn default_max_conns_per_invite() -> usize {
    DEFAULT_MAX_CONNS_PER_INVITE
}

impl Default for RelayServerSettings {
    fn default() -> Self {
        Self {
            relay_bind: "0.0.0.0:3340".into(),
            rendezvous_bind: "0.0.0.0:3341".into(),
            quic_bind: default_quic_bind(),
            udp_relay_bind: None,
            public_relay_url: None,
            region_label: "custom".into(),
            require_invite: false,
            invite_codes: Vec::new(),
            relay_client_max_mbps: 25,
            monthly_quota_gb: 50,
            usage_ledger_path: None,
            device_group_ledger_path: None,
            max_conns_per_invite: DEFAULT_MAX_CONNS_PER_INVITE,
            max_peers_per_room: 32,
            max_rooms: 4096,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerCipherRecord {
    pub device_id: String,
    pub ciphertext_b64: String,
    pub updated_at: u64,
    #[serde(skip)]
    pub expires_at: u64,
}

#[derive(Debug, Deserialize)]
pub struct AnnounceBody {
    pub device_id: String,
    pub ciphertext_b64: String,
    #[serde(default = "default_ttl")]
    pub ttl_secs: u64,
}

fn default_ttl() -> u64 {
    90
}

#[derive(Debug, Clone)]
pub struct ServerState {
    pub settings: RelayServerSettings,
    pub invites: Arc<HashSet<String>>,
    /// Zero-knowledge room store: namespace_id (hex) -> (device_id -> encrypted blob)
    /// Server NEVER sees hostnames, IPs, OS, or screenshots.
    pub rooms: Arc<DashMap<String, DashMap<String, PeerCipherRecord>>>,
    device_groups: Option<Arc<device_groups::Store>>,
    pub quota_bytes: Arc<DashMap<String, AtomicU64>>,
    usage: Option<Arc<usage::Usage>>,
    pub total_relay_connections: Arc<AtomicU64>,
    pub quic_port: Arc<AtomicU64>,
    /// 0 without a relay over UDP.
    pub udp_relay_port: Arc<AtomicU64>,
}

impl ServerState {
    pub fn new(settings: RelayServerSettings) -> Self {
        let invites: HashSet<String> = settings
            .invite_codes
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        Self {
            settings,
            invites: Arc::new(invites),
            rooms: Arc::new(DashMap::new()),
            device_groups: None,
            quota_bytes: Arc::new(DashMap::new()),
            usage: None,
            total_relay_connections: Arc::new(AtomicU64::new(0)),
            quic_port: Arc::new(AtomicU64::new(0)),
            udp_relay_port: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn is_invite_allowed(&self, code: Option<&str>) -> bool {
        if !self.settings.require_invite && self.invites.is_empty() {
            return true;
        }
        let Some(raw) = code.map(str::trim).filter(|s| !s.is_empty()) else {
            return false;
        };
        if !self.invites.contains(raw) {
            return false;
        }
        if let Some(usage) = &self.usage {
            return usage.allowed(raw);
        }
        let limit = self.quota_limit_bytes();
        if limit > 0 && self.used_bytes_for(raw) >= limit {
            return false;
        }
        true
    }

    pub fn quota_limit_bytes(&self) -> u64 {
        self.settings
            .monthly_quota_gb
            .saturating_mul(1024 * 1024 * 1024)
    }

    pub fn used_bytes_for(&self, code: &str) -> u64 {
        if let Some(usage) = &self.usage {
            return usage.used(code.trim());
        }
        self.quota_bytes
            .get(code)
            .map(|v| v.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    fn try_reserve_connection(
        &self,
        code: &str,
    ) -> Result<usage::ConnReservation, usage::ReserveError> {
        self.usage
            .as_ref()
            .expect("metered relay requires a ledger")
            .try_reserve_conn(code.trim())
    }

    fn try_track_connection(
        &self,
        code: &str,
        metrics: Arc<iroh_relay::server::Metrics>,
    ) -> Option<usage::ConnectionGuard> {
        self.usage
            .as_ref()
            .expect("metered relay requires a ledger")
            .try_track(code.trim(), metrics)
    }

    pub fn record_bytes(&self, code: &str, bytes: u64) {
        if self.usage.is_some() || !self.invites.contains(code) {
            return;
        }
        let entry = self
            .quota_bytes
            .entry(code.to_string())
            .or_insert_with(|| AtomicU64::new(0));
        entry.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn prune_expired(&self, now_secs: u64) {
        let mut empty_rooms = Vec::new();
        for room in self.rooms.iter() {
            room.value().retain(|_, rec| rec.expires_at > now_secs);
            if room.value().is_empty() {
                empty_rooms.push(room.key().clone());
            }
        }
        for k in empty_rooms {
            self.rooms.remove_if(&k, |_, map| map.is_empty());
        }
    }
}

#[derive(Debug, Clone)]
pub struct InviteRelayAccess {
    pub state: ServerState,
}

impl AccessControl for InviteRelayAccess {
    async fn on_connect(&self, request: &ClientRequest) -> Access {
        let token = request.auth_token();
        if self.state.is_invite_allowed(token.as_deref()) {
            self.state
                .total_relay_connections
                .fetch_add(1, Ordering::Relaxed);
            Access::Allow
        } else {
            Access::Deny {
                reason: Some("invalid_or_exhausted_invite_code".to_string()),
            }
        }
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn extract_invite(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-invite-code")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn is_valid_hex_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

async fn health(State(st): State<ServerState>) -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "service": "fastdesk-server",
        "region": st.settings.region_label,
        "require_invite": st.settings.require_invite || !st.invites.is_empty(),
        "rooms_active": st.rooms.len(),
        "relay_conns": st.total_relay_connections.load(Ordering::Relaxed),
        "quic_port": st.quic_port.load(Ordering::Relaxed),
        "udp_relay_port": st.udp_relay_port.load(Ordering::Relaxed),
    }))
}

async fn verify_invite(
    State(st): State<ServerState>,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> impl IntoResponse {
    let code = extract_invite(&headers).or_else(|| {
        body.and_then(|b| {
            b.get("invite_code")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
        })
    });
    let valid = st.is_invite_allowed(code.as_deref());
    let limit = st.quota_limit_bytes();
    let used = code.as_deref().map(|c| st.used_bytes_for(c)).unwrap_or(0);
    let status = if valid {
        StatusCode::OK
    } else {
        StatusCode::FORBIDDEN
    };
    (
        status,
        Json(json!({
            "valid": valid,
            "quota_limit_gb": st.settings.monthly_quota_gb,
            "limit_bytes": limit,
            "used_bytes": used,
        })),
    )
}

async fn get_quota(State(st): State<ServerState>, headers: HeaderMap) -> impl IntoResponse {
    let code = extract_invite(&headers).unwrap_or_default();
    if !st.is_invite_allowed(Some(&code)) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "invalid_or_exhausted_invite_code" })),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "invite_code": code,
            "used_bytes": st.used_bytes_for(&code),
            "limit_bytes": st.quota_limit_bytes(),
            "quota_limit_gb": st.settings.monthly_quota_gb,
        })),
    )
}

async fn announce_peer(
    State(st): State<ServerState>,
    Path(namespace_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<AnnounceBody>,
) -> impl IntoResponse {
    let code = extract_invite(&headers);
    if !st.is_invite_allowed(code.as_deref()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "invalid_or_exhausted_invite_code" })),
        );
    }
    if !is_valid_hex_id(&namespace_id) || !is_valid_hex_id(&body.device_id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_namespace_or_device_id" })),
        );
    }
    if body.ciphertext_b64.is_empty() || body.ciphertext_b64.len() > 8 * 1024 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_ciphertext_size" })),
        );
    }

    let now = now_unix_secs();

    if !st.rooms.contains_key(&namespace_id) && st.rooms.len() >= st.settings.max_rooms {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "room_capacity_reached" })),
        );
    }

    let room = st.rooms.entry(namespace_id).or_insert_with(DashMap::new);

    if !room.contains_key(&body.device_id) && room.len() >= st.settings.max_peers_per_room {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "room_peer_limit_reached" })),
        );
    }

    let ttl = body.ttl_secs.clamp(15, 300);
    room.insert(
        body.device_id.clone(),
        PeerCipherRecord {
            device_id: body.device_id,
            ciphertext_b64: body.ciphertext_b64,
            updated_at: now,
            expires_at: now + ttl,
        },
    );

    if let Some(c) = code.as_deref() {
        st.record_bytes(c, 512);
    }

    (StatusCode::OK, Json(json!({ "ok": true, "ttl_secs": ttl })))
}

async fn list_peers(
    State(st): State<ServerState>,
    Path(namespace_id): Path<String>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let code = extract_invite(&headers);
    if !st.is_invite_allowed(code.as_deref()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "invalid_or_exhausted_invite_code" })),
        );
    }
    if !is_valid_hex_id(&namespace_id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_namespace" })),
        );
    }

    let now = now_unix_secs();
    let mut peers = Vec::new();
    if let Some(room) = st.rooms.get(&namespace_id) {
        room.retain(|_, rec| rec.expires_at > now);
        for item in room.iter() {
            peers.push(item.value().clone());
        }
    }

    if let Some(c) = code.as_deref() {
        st.record_bytes(c, (peers.len() as u64 + 1) * 256);
    }

    (StatusCode::OK, Json(json!({ "peers": peers })))
}

pub fn build_rendezvous_router(state: ServerState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/invite/verify", post(verify_invite))
        .route("/v1/quota", get(get_quota))
        .route("/v1/rooms/{namespace_id}/announce", post(announce_peer))
        .route("/v1/rooms/{namespace_id}/peers", get(list_peers))
        .merge(device_groups::router())
        .with_state(state)
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub struct RunningFastDeskServer {
    /// Stock relay and/or QUIC address discovery, when enabled.
    pub relay_server: Option<IrohRelayServer>,
    metered: Option<MeteredRelay>,
    udp: Option<udp::Running>,
    checkpoints: Option<usage::Checkpoints>,
    pub relay_addr: SocketAddr,
    pub quic_addr: Option<SocketAddr>,
    pub udp_relay_addr: Option<SocketAddr>,
    pub relay_url: RelayUrl,
    pub rendezvous_addr: SocketAddr,
    pub rendezvous_url: String,
    pub state: ServerState,
    _rv_task: AbortOnDrop,
    _reaper_task: AbortOnDrop,
}

fn build_self_signed_qad_tls_config(relay_url: &RelayUrl) -> Result<rustls::ServerConfig, String> {
    let mut sans = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    if let Some(host) = relay_url.host_str() {
        let clean = host.trim_matches(['[', ']']).to_string();
        if !clean.is_empty() && !sans.contains(&clean) {
            sans.push(clean);
        }
    }
    let cert = rcgen::generate_simple_self_signed(sans)
        .map_err(|e| format!("generate QAD self-signed cert: {e}"))?;
    let cert_der = cert.cert.der().clone();
    let key_der = rustls::pki_types::PrivateKeyDer::from(
        rustls::pki_types::PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der()),
    );
    rustls::ServerConfig::builder_with_provider(iroh_relay::tls::default_provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("rustls protocol versions: {e}"))?
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)
        .map_err(|e| format!("rustls single cert: {e}"))
}

impl RunningFastDeskServer {
    pub async fn shutdown(self) {
        if let Err(error) = self.try_shutdown().await {
            tracing::error!(%error, "failed to save final relay usage");
        }
    }

    /// Drain the relay and report any failure to persist the final sample.
    pub async fn try_shutdown(self) -> std::io::Result<()> {
        self._rv_task.0.abort();
        self._reaper_task.0.abort();
        if let Some(udp) = self.udp {
            udp.stop().await;
        }
        if let Some(metered) = self.metered {
            metered.shutdown().await;
        }
        if let Some(server) = self.relay_server {
            let _ = server.shutdown().await;
        }
        if let Some(checkpoints) = self.checkpoints {
            checkpoints.finish().await?;
        }
        Ok(())
    }
}

pub async fn start_fastdesk_server(
    settings: RelayServerSettings,
) -> Result<RunningFastDeskServer, String> {
    let relay_bind: SocketAddr = settings
        .relay_bind
        .parse()
        .map_err(|e| format!("invalid relay_bind: {e}"))?;
    let rv_bind: SocketAddr = settings
        .rendezvous_bind
        .parse()
        .map_err(|e| format!("invalid rendezvous_bind: {e}"))?;
    let qad_addr_opt: Option<SocketAddr> = if settings.quic_bind.trim().is_empty() {
        None
    } else if settings.relay_bind.trim().ends_with(":0")
        && settings.quic_bind.trim() == "0.0.0.0:7842"
    {
        Some(SocketAddr::from(([127, 0, 0, 1], 0)))
    } else {
        Some(
            settings
                .quic_bind
                .trim()
                .parse()
                .map_err(|e| format!("invalid quic_bind: {e}"))?,
        )
    };

    let mut state = ServerState::new(settings.clone());
    if let Some(path) = settings.device_group_ledger_path.as_deref() {
        state.device_groups = Some(Arc::new(device_groups::Store::open(path)?));
    }

    // Validate configuration and ledger path before binding or creating any `.lock` file.
    if let Some(path) = settings.usage_ledger_path.as_deref() {
        usage::validate_ledger_path(path).map_err(|e| format!("open relay usage ledger: {e}"))?;
        if let Some(raw_url) = settings.public_relay_url.as_deref() {
            let parsed: RelayUrl = raw_url
                .parse()
                .map_err(|e| format!("invalid relay URL {raw_url}: {e}"))?;
            metered_transport::validate_metered_config(
                relay_bind.ip(),
                &parsed,
                true,
                state.invites.is_empty(),
                settings.max_conns_per_invite,
            )?;
        } else {
            let probe_url: RelayUrl = format!("http://{relay_bind}")
                .parse()
                .map_err(|e| format!("invalid relay URL http://{relay_bind}: {e}"))?;
            metered_transport::validate_metered_config(
                relay_bind.ip(),
                &probe_url,
                false,
                state.invites.is_empty(),
                settings.max_conns_per_invite,
            )?;
        }
    } else if let Some(raw_url) = settings.public_relay_url.as_deref() {
        let _: RelayUrl = raw_url
            .parse()
            .map_err(|e| format!("invalid relay URL {raw_url}: {e}"))?;
    }

    let rv_listener = tokio::net::TcpListener::bind(rv_bind)
        .await
        .map_err(|e| format!("bind rendezvous {rv_bind}: {e}"))?;
    let rendezvous_addr = rv_listener.local_addr().map_err(|e| e.to_string())?;

    let std_relay_listener = std::net::TcpListener::bind(relay_bind)
        .map_err(|e| format!("bind relay {relay_bind}: {e}"))?;
    let relay_addr = std_relay_listener.local_addr().map_err(|e| e.to_string())?;
    let relay_url_str = settings
        .public_relay_url
        .clone()
        .unwrap_or_else(|| format!("http://{relay_addr}"));
    let relay_url: RelayUrl = relay_url_str
        .parse()
        .map_err(|e| format!("invalid relay URL {relay_url_str}: {e}"))?;

    let metered_paths = if settings.usage_ledger_path.is_some() {
        Some(metered_transport::validate_metered_config(
            relay_addr.ip(),
            &relay_url,
            settings.public_relay_url.is_some(),
            state.invites.is_empty(),
            settings.max_conns_per_invite,
        )?)
    } else {
        None
    };

    let writer = if let Some(path) = settings.usage_ledger_path.clone() {
        let invites = state.invites.clone();
        let limit = state.quota_limit_bytes();
        let max_conns = settings.max_conns_per_invite;
        let writer = tokio::task::spawn_blocking(move || {
            usage::Writer::open(&path, &invites, limit, max_conns)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("open relay usage ledger: {e}"))?;
        state.usage = Some(writer.usage());
        Some(writer)
    } else {
        None
    };

    let rv_router = build_rendezvous_router(state.clone());

    let mut server_cfg = IrohServerConfig::default();
    let metered = if let Some(paths) = metered_paths {
        Some(MeteredRelay::start(
            std_relay_listener,
            paths,
            state.clone(),
        )?)
    } else {
        let mut relay_cfg = IrohRelayConfig::from_http_listener(std_relay_listener)
            .map_err(|e| format!("relay config from listener: {e}"))?;
        relay_cfg.access = Arc::new(InviteRelayAccess {
            state: state.clone(),
        });

        if settings.relay_client_max_mbps > 0 {
            let bytes_per_sec = (settings.relay_client_max_mbps as u64) * 125_000;
            if let Some(rate) = NonZeroU32::new(bytes_per_sec.min(u32::MAX as u64) as u32) {
                let mut lim = Limits::default();
                let mut client_lim = ClientRateLimit::new(rate);
                // Default iroh-relay burst (rate / 10, e.g. 125 KiB at 10 Mbps) is smaller than a
                // single 2.5K/4K HEVC IDR keyframe and stalls control/video traffic on the shared WS.
                let burst = (bytes_per_sec / 4).clamp(512 * 1024, 4 * 1024 * 1024) as u32;
                client_lim.max_burst_bytes = NonZeroU32::new(burst);
                lim.client_rx = Some(client_lim);
                relay_cfg.limits = lim;
            }
        }

        server_cfg.relay = Some(relay_cfg);
        None
    };
    if let Some(qad_addr) = qad_addr_opt {
        let can_bind = if qad_addr.port() == 0 {
            true
        } else {
            match std::net::UdpSocket::bind(qad_addr) {
                Ok(probe_sock) => {
                    drop(probe_sock);
                    true
                }
                Err(e) => {
                    tracing::warn!(
                        addr = %qad_addr,
                        error = %e,
                        "failed to bind QAD UDP listener; starting relay without QAD"
                    );
                    false
                }
            }
        };
        if can_bind {
            if let Ok(tls_cfg) = build_self_signed_qad_tls_config(&relay_url) {
                let mut qc = IrohQuicConfig::new(qad_addr);
                qc.server_config = Some(tls_cfg);
                server_cfg.quic = Some(qc);
            }
        }
    }

    let relay_server = if server_cfg.relay.is_some() || server_cfg.quic.is_some() {
        Some(
            IrohRelayServer::spawn(server_cfg)
                .await
                .map_err(|e| format!("spawn iroh-relay failed: {e:#}"))?,
        )
    } else {
        None
    };
    let quic_addr = relay_server.as_ref().and_then(|s| s.quic_addr());
    state.quic_port.store(
        quic_addr.map(|a| a.port() as u64).unwrap_or(0),
        Ordering::Relaxed,
    );

    // Without it devices use the relay over TCP, so a taken port is no reason to stop.
    let udp = match settings.udp_relay_bind.as_deref().map(str::trim) {
        Some("") => None,
        Some(bind) => Some(bind.parse().map_err(|e| format!("invalid udp_relay_bind: {e}"))?),
        None => Some(relay_addr),
    }
    .and_then(|addr| {
        let started = udp::start(addr, state.clone());
        started.map_err(|error| tracing::warn!(%addr, %error, "no relay over UDP")).ok()
    });
    let udp_relay_addr = udp.as_ref().map(|udp| udp.addr);
    state.udp_relay_port.store(udp_relay_addr.map_or(0, |a| a.port().into()), Ordering::Relaxed);

    // Spawn rendezvous & reaper only after relay server is cleanly up (no leaked tasks on error)
    let rv_task = tokio::spawn(async move {
        let _ = axum::serve(rv_listener, rv_router).await;
    });

    // Background TTL reaper
    let prune_state = state.clone();
    let reaper_task = tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        loop {
            tick.tick().await;
            prune_state.prune_expired(now_unix_secs());
        }
    });

    Ok(RunningFastDeskServer {
        relay_server,
        metered,
        udp,
        checkpoints: writer.map(usage::Writer::start),
        relay_addr,
        quic_addr,
        udp_relay_addr,
        relay_url,
        rendezvous_addr,
        rendezvous_url: format!("http://{rendezvous_addr}"),
        state,
        _rv_task: AbortOnDrop(rv_task),
        _reaper_task: AbortOnDrop(reaper_task),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn invite_gating_and_room_isolation() {
        let cfg = RelayServerSettings {
            relay_bind: "127.0.0.1:0".into(),
            rendezvous_bind: "127.0.0.1:0".into(),
            require_invite: true,
            invite_codes: vec!["FRIEND-ALPHA".into()],
            monthly_quota_gb: 1,
            ..Default::default()
        };
        let srv = start_fastdesk_server(cfg).await.expect("start server");
        assert!(
            srv.quic_addr.is_some(),
            "QAD QUIC server must start alongside relay"
        );

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let health_val: Value = client
            .get(format!("{}/health", srv.rendezvous_url))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            health_val["quic_port"].as_u64(),
            Some(srv.quic_addr.unwrap().port() as u64)
        );
        let bad = client
            .post(format!("{}/v1/rooms/aaaa/announce", srv.rendezvous_url))
            .header("X-Invite-Code", "WRONG")
            .json(&json!({"device_id":"d1","ciphertext_b64":"Zm9v"}))
            .send()
            .await
            .unwrap();
        assert_eq!(bad.status(), reqwest::StatusCode::FORBIDDEN);

        let ok_a = client
            .post(format!("{}/v1/rooms/aaaa1111/announce", srv.rendezvous_url))
            .header("X-Invite-Code", "FRIEND-ALPHA")
            .json(&json!({"device_id":"1111","ciphertext_b64":"Y2lwaGVyX2E="}))
            .send()
            .await
            .unwrap();
        assert_eq!(ok_a.status(), reqwest::StatusCode::OK);

        let ok_b = client
            .post(format!("{}/v1/rooms/bbbb2222/announce", srv.rendezvous_url))
            .header("X-Invite-Code", "FRIEND-ALPHA")
            .json(&json!({"device_id":"2222","ciphertext_b64":"Y2lwaGVyX2I="}))
            .send()
            .await
            .unwrap();
        assert_eq!(ok_b.status(), reqwest::StatusCode::OK);

        // Room A must never return Room B's peers
        let peers_a: Value = client
            .get(format!("{}/v1/rooms/aaaa1111/peers", srv.rendezvous_url))
            .header("X-Invite-Code", "FRIEND-ALPHA")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let arr = peers_a["peers"].as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["device_id"], "1111");

        // Quota exhaustion rejects subsequent operations
        srv.state
            .record_bytes("FRIEND-ALPHA", 2 * 1024 * 1024 * 1024);
        assert!(!srv.state.is_invite_allowed(Some("FRIEND-ALPHA")));

        srv.shutdown().await;
    }
}

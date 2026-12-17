use crate::crypto::{workspace_keys, WorkspaceKeys};
use crate::lan::LanBeacon;
use crate::punch::PunchContext;
use crate::rendezvous::{announce_self_via, fetch_workspace_peers_via};
use crate::tunnel::{
    inspect_connection_path, probe_relay_urls_rtt, read_windows_service_host_endpoint_id,
    spawn_host_acceptor_full, CoreConnDispatcher, DialedCoreConnection, HostTunnelConfig,
    NodeOptions, P2pNode, PrewarmedTunnel, TunnelBridge, TunnelDialMode, TunnelPathStatus,
};
use fastdesk_proto::{
    normalize_relay_url, DeviceAnnouncement, OsKind, PeerDevice, RouteCandidate, RouteKind,
    WorkspaceConfig, DEFAULT_PUBLIC_RELAY_URL,
};
use std::collections::{HashMap, HashSet};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;

pub mod crypto;
pub mod lan;
pub mod phys_transport;
pub mod portmap;
pub mod punch;
pub mod relay_proxy;
pub mod rendezvous;
pub mod stun;
pub mod tunnel;
pub mod user_assistant;
pub mod wol;
pub use iroh;

/// Directory used by the opt-in Windows host running as the signed-in user.
pub fn windows_user_host_dir() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if std::env::var_os("FASTDESK_USER_HOST").as_deref() == Some(std::ffi::OsStr::new("1")) {
            return dirs::data_local_dir().map(|base| base.join("FastDesk-User"));
        }
    }
    None
}

/// Per-user local assistant enrollment directory shared between the non-elevated
/// desktop settings UI (`%LOCALAPPDATA%\FastDesk`) and `FastDeskService`'s session host.
pub fn windows_active_user_assistant_dir() -> Option<std::path::PathBuf> {
    if let Some(dir) = windows_user_host_dir() {
        return Some(dir);
    }
    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        type RawHandle = *mut std::ffi::c_void;
        const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;

        #[link(name = "kernel32")]
        extern "system" {
            fn WTSGetActiveConsoleSessionId() -> u32;
            fn CloseHandle(handle: RawHandle) -> i32;
        }
        #[link(name = "wtsapi32")]
        extern "system" {
            fn WTSQueryUserToken(session_id: u32, token: *mut RawHandle) -> i32;
        }
        #[link(name = "userenv")]
        extern "system" {
            fn GetUserProfileDirectoryW(
                token: RawHandle,
                profile_dir: *mut u16,
                size: *mut u32,
            ) -> i32;
        }

        let sid = unsafe { WTSGetActiveConsoleSessionId() };
        if sid == 0 || sid == 0xFFFF_FFFF {
            return None;
        }
        let mut token: RawHandle = std::ptr::null_mut();
        if unsafe { WTSQueryUserToken(sid, &mut token) } != 0 && !token.is_null() {
            let mut buf = vec![0u16; 512];
            let mut len = buf.len() as u32;
            let ok = unsafe { GetUserProfileDirectoryW(token, buf.as_mut_ptr(), &mut len) };
            unsafe {
                CloseHandle(token);
            }
            if ok != 0 && len > 1 {
                let end = buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or((len - 1) as usize);
                if end > 0 {
                    let profile = std::path::PathBuf::from(OsString::from_wide(&buf[..end]));
                    if profile.is_absolute() {
                        return Some(profile.join("AppData").join("Local").join("FastDesk"));
                    }
                }
            }
            return None;
        }
        // Standard non-elevated user processes lack SE_TCB_NAME (1314); use their own LocalAppData.
        // LocalSystem before user logon receives ERROR_NO_TOKEN (1008) and must NOT fall back to systemprofile.
        if std::io::Error::last_os_error().raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD) {
            return dirs::data_local_dir().map(|base| base.join("FastDesk"));
        }
    }
    None
}

/// Probe local loopback for FastDesk's built-in native host encoder (`37989`).
/// External third-party servers (Apollo/Sunshine) are intentionally ignored so all machines
/// run on a uniform, zero-dependency FastDesk Native stack.
/// Returns `(ready, engine_name, active_or_default_port)`.
pub fn detect_local_media_status() -> (bool, &'static str, u16) {
    let addr: SocketAddr = ([127, 0, 0, 1], 37989).into();
    if TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok() {
        return (true, "FastDesk Native", 37989);
    }
    (false, "none", 37989)
}

pub fn detect_local_media_port() -> u16 {
    detect_local_media_status().2
}

fn relay_region_from_cfg(cfg: &WorkspaceConfig) -> String {
    if cfg.direct_only {
        "p2p-direct".into()
    } else if let Some(primary) = cfg.primary_relay_url() {
        if let Some(entry) = cfg.find_relay_server(&primary) {
            if !entry.region.is_empty() {
                return entry.region;
            }
            return entry.label;
        }
        "custom-relay".into()
    } else if cfg.has_custom_relay() {
        "custom-relay".into()
    } else if cfg.effective_relay_url().is_some() {
        "cn-shenzhen".into()
    } else {
        "p2p-direct".into()
    }
}

fn build_relay_invites_map(cfg: &WorkspaceConfig) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for entry in cfg.all_relay_servers() {
        let norm = normalize_relay_url(&entry.url);
        let code = entry.invite_code.trim().to_string();
        if !norm.is_empty() && !code.is_empty() {
            map.insert(norm, code);
        }
    }
    map
}

struct StandbyRelayAcceptor {
    url: String,
    endpoint: iroh::endpoint::Endpoint,
    task: tokio::task::JoinHandle<()>,
}

impl StandbyRelayAcceptor {
    fn shutdown(self) {
        self.task.abort();
        let ep = self.endpoint;
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                ep.close().await;
            });
        }
    }
}

fn effective_known_peer_relay_url(
    cfg: &WorkspaceConfig,
    kp_relay_url: Option<&str>,
) -> Option<String> {
    if cfg.direct_only {
        None
    } else if !cfg.has_custom_relay() && cfg.invite_code.trim().is_empty() {
        cfg.primary_relay_url()
            .or_else(|| cfg.effective_relay_url().map(str::to_string))
    } else {
        kp_relay_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| cfg.primary_relay_url())
            .or_else(|| cfg.effective_relay_url().map(str::to_string))
    }
}

/// Shared desktop P2P coordinator managing the persistent `iroh` node, workspace keys,
/// cached peer tunnels (`TunnelBridge`), persistent LAN mDNS beacon, and optional local host acceptor.
pub struct P2pRuntime {
    pub node: P2pNode,
    /// When running on Windows alongside `FastDeskService`, holds the SYSTEM sidecar's canonical
    /// host EndpointId so this UI runtime operates strictly as a non-colliding client identity
    /// while still displaying the machine's true host EndpointId and filtering self from peers.
    pub host_endpoint_id_override: Option<String>,
    windows_user_host: bool,
    windows_user_host_endpoint: StdMutex<Option<String>>,
    pub cfg: AsyncMutex<WorkspaceConfig>,
    pub host_cfg_slot: Arc<AsyncMutex<Option<HostTunnelConfig>>>,
    pub core_dispatcher: Arc<StdMutex<Option<CoreConnDispatcher>>>,
    pub punch_ctx: Arc<StdMutex<Option<PunchContext>>>,
    pub active_host_conns: Arc<StdMutex<Vec<iroh::endpoint::Connection>>>,
    pub tunnels: AsyncMutex<HashMap<String, Arc<TunnelBridge>>>,
    pub prewarm_cache: AsyncMutex<HashMap<String, (PrewarmedTunnel, Instant)>>,
    pub install_lock: AsyncMutex<()>,
    pub cached_peers: AsyncMutex<Vec<(DeviceAnnouncement, Instant)>>,
    pub lan_beacon: AsyncMutex<Option<LanBeacon>>,
    pub local_sidecar_token: AsyncMutex<Option<String>>,
    pub local_media_port: AsyncMutex<u16>,
    last_announced_media: AsyncMutex<(bool, u16)>,
    standby_relays: AsyncMutex<Vec<StandbyRelayAcceptor>>,
    relay_rtt_cache: AsyncMutex<(HashMap<String, Option<u32>>, Instant)>,
    _accept_task: tokio::task::JoinHandle<()>,
}

impl Drop for P2pRuntime {
    fn drop(&mut self) {
        self._accept_task.abort();
        if let Ok(mut guard) = self.standby_relays.try_lock() {
            for st in guard.drain(..) {
                st.shutdown();
            }
        }
        if let Ok(mut g) = self.active_host_conns.lock() {
            for c in g.drain(..) {
                c.close(0u32.into(), b"runtime_shutdown");
            }
        }
        let ep = self.node.endpoint.clone();
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                ep.close().await;
            });
        }
    }
}

impl P2pRuntime {
    pub async fn start_with_sidecar(
        cfg: WorkspaceConfig,
        sidecar_token: Option<String>,
    ) -> Result<Arc<Self>, String> {
        let user_host_dir = windows_user_host_dir();
        let windows_user_host = user_host_dir.is_some();
        let enabled_relays = cfg.enabled_relay_servers();
        let relay_candidates: Vec<String> = enabled_relays.iter().map(|r| r.url.clone()).collect();
        let relay_invites = build_relay_invites_map(&cfg);
        let primary_relay = cfg
            .primary_relay_url()
            .or_else(|| cfg.effective_relay_url().map(str::to_string));
        let node = P2pNode::bind_multi(
            NodeOptions {
                relay_url: primary_relay,
                invite_code: if cfg.invite_code.trim().is_empty() {
                    None
                } else {
                    Some(cfg.invite_code.clone())
                },
                direct_only: cfg.direct_only,
                insecure_relay_tls: false,
                key_path: user_host_dir.map(|dir| dir.join("client-identity.key")),
                ephemeral_key: false,
            },
            relay_candidates,
            cfg.relay_selection_mode.clone(),
            relay_invites,
        )
        .await?;

        let host_slot = Arc::new(AsyncMutex::new(None));
        let core_dispatcher: Arc<StdMutex<Option<CoreConnDispatcher>>> =
            Arc::new(StdMutex::new(None));
        let punch_ctx: Arc<StdMutex<Option<PunchContext>>> = Arc::new(StdMutex::new(None));
        let active_conns = Arc::new(StdMutex::new(Vec::new()));
        let accept_task = spawn_host_acceptor_full(
            node.endpoint.clone(),
            Arc::clone(&host_slot),
            Arc::clone(&active_conns),
            Arc::clone(&core_dispatcher),
            Arc::clone(&punch_ctx),
        );

        let initial_port = if windows_user_host {
            0
        } else {
            tokio::task::spawn_blocking(detect_local_media_port)
                .await
                .unwrap_or(37989)
        };

        let my_ep_str = node.endpoint_id().to_string();
        let host_endpoint_id_override = if windows_user_host {
            None
        } else {
            read_windows_service_host_endpoint_id()
                .filter(|host_ep| !host_ep.eq_ignore_ascii_case(&my_ep_str))
        };

        let rt = Arc::new(Self {
            node,
            host_endpoint_id_override,
            windows_user_host,
            windows_user_host_endpoint: StdMutex::new(None),
            cfg: AsyncMutex::new(cfg.clone()),
            host_cfg_slot: host_slot,
            core_dispatcher,
            punch_ctx,
            active_host_conns: active_conns,
            tunnels: AsyncMutex::new(HashMap::new()),
            prewarm_cache: AsyncMutex::new(HashMap::new()),
            install_lock: AsyncMutex::new(()),
            cached_peers: AsyncMutex::new(Vec::new()),
            lan_beacon: AsyncMutex::new(None),
            local_sidecar_token: AsyncMutex::new(sidecar_token),
            local_media_port: AsyncMutex::new(initial_port),
            last_announced_media: AsyncMutex::new((false, initial_port)),
            standby_relays: AsyncMutex::new(Vec::new()),
            relay_rtt_cache: AsyncMutex::new((
                HashMap::new(),
                Instant::now() - Duration::from_secs(60),
            )),
            _accept_task: accept_task,
        });

        rt.apply_config(cfg).await?;
        Ok(rt)
    }

    pub async fn start(cfg: WorkspaceConfig) -> Result<Arc<Self>, String> {
        Self::start_with_sidecar(cfg, None).await
    }

    pub async fn set_local_sidecar_token(&self, token: Option<String>) {
        *self.local_sidecar_token.lock().await = token.clone();
        if let Some(ref mut hcfg) = *self.host_cfg_slot.lock().await {
            hcfg.sidecar_trust_token = token;
        }
    }

    pub fn canonical_host_endpoint_id(&self) -> String {
        if let Some(endpoint) = self
            .windows_user_host_endpoint
            .lock()
            .ok()
            .and_then(|id| id.clone())
        {
            return endpoint;
        }
        self.host_endpoint_id_override
            .clone()
            .unwrap_or_else(|| self.node.endpoint_id().to_string())
    }

    /// The Windows service and the desktop controller use different QUIC keys.
    /// A controller socket is never a valid route to the delegated host.
    pub fn canonical_direct_addrs(&self) -> Vec<String> {
        if self.windows_user_host || self.host_endpoint_id_override.is_some() {
            Vec::new()
        } else {
            self.node.direct_addrs()
        }
    }

    pub fn is_local_endpoint(&self, ep: &str) -> bool {
        let trimmed = ep.trim();
        if self
            .node
            .endpoint_id()
            .to_string()
            .eq_ignore_ascii_case(trimmed)
        {
            return true;
        }
        self.windows_user_host_endpoint.lock().is_ok_and(|id| {
            id.as_deref()
                .is_some_and(|host| host.eq_ignore_ascii_case(trimmed))
        }) || self
            .host_endpoint_id_override
            .as_deref()
            .map(|h| h.eq_ignore_ascii_case(trimmed))
            .unwrap_or(false)
    }

    pub fn set_windows_user_host_endpoint(&self, endpoint: Option<String>) {
        if self.windows_user_host {
            if let Ok(mut current) = self.windows_user_host_endpoint.lock() {
                *current = endpoint;
            }
        }
    }

    pub fn set_core_dispatcher(&self, dispatcher: Option<CoreConnDispatcher>) {
        if let Ok(mut g) = self.core_dispatcher.lock() {
            *g = dispatcher;
        }
    }

    pub async fn refresh_local_media_status(&self) -> (bool, &'static str, u16) {
        if self.windows_user_host {
            return (false, "none", 0);
        }
        let st = tokio::task::spawn_blocking(detect_local_media_status)
            .await
            .unwrap_or((false, "none", 37989));
        *self.local_media_port.lock().await = st.2;
        let changed = {
            let mut prev = self.last_announced_media.lock().await;
            if *prev != (st.0, st.2) {
                *prev = (st.0, st.2);
                true
            } else {
                false
            }
        };
        if changed {
            let cfg = self.cfg.lock().await.clone();
            if cfg.enable_lan_mdns && cfg.host_mode_enabled && !cfg.passphrase.trim().is_empty() {
                if let Ok(keys) = workspace_keys(&cfg.passphrase, cfg.kdf_version).await {
                    let mut beacon_guard = self.lan_beacon.lock().await;
                    if beacon_guard.is_some() {
                        // Drop old beacon first so mDNS goodbye precedes updated TXT record
                        *beacon_guard = None;
                        let self_ann = self.build_announcement(&cfg, st.0, st.1, st.2);
                        if let Ok(beacon) = LanBeacon::start(&keys, Some(&self_ann)) {
                            *beacon_guard = Some(beacon);
                        }
                    }
                }
            }
        }
        st
    }

    pub async fn refresh_local_media_port(&self) -> u16 {
        self.refresh_local_media_status().await.2
    }

    fn build_announcement(
        &self,
        cfg: &WorkspaceConfig,
        media_ready: bool,
        media_engine: &str,
        media_port: u16,
    ) -> DeviceAnnouncement {
        let ep = self.canonical_host_endpoint_id();
        let default_name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "FastDesk-Device".into());
        let codec_summary = if media_ready {
            format!("HEVC 10-bit 4:4:4 · {media_engine}")
        } else {
            "未检测到媒体服务（仅文件/剪贴板）".into()
        };
        let primary_relay = if cfg.direct_only {
            None
        } else {
            cfg.primary_relay_url().or_else(|| {
                self.node
                    .relay_url
                    .as_ref()
                    .map(|u| normalize_relay_url(u.as_str()))
            })
        };
        let mut relay_urls: Vec<String> = Vec::new();
        if !cfg.direct_only {
            if let Some(ref p) = primary_relay {
                if !p.is_empty() {
                    relay_urls.push(p.clone());
                }
            }
            for entry in cfg.enabled_relay_servers() {
                let norm = normalize_relay_url(&entry.url);
                if !norm.is_empty() && !relay_urls.contains(&norm) {
                    relay_urls.push(norm);
                    if relay_urls.len() >= 6 {
                        break;
                    }
                }
            }
        }
        DeviceAnnouncement {
            device_id: ep.clone(),
            hostname: if cfg.device_name.trim().is_empty() {
                default_name
            } else {
                cfg.device_name.clone()
            },
            os: Self::local_os(),
            endpoint_id: ep,
            direct_addrs: self.canonical_direct_addrs(),
            relay_url: primary_relay,
            relay_urls,
            media_port,
            sidecar_port: 27995,
            codec_summary,
            media_ready: Some(media_ready),
            media_engine: media_engine.to_string(),
            ssh_user: std::env::var("USER")
                .or_else(|_| std::env::var("USERNAME"))
                .ok(),
            mac_addrs: crate::wol::collect_local_mac_addrs(),
            updated_at: 0,
        }
    }

    pub async fn local_announcement(&self) -> DeviceAnnouncement {
        let cfg = self.cfg.lock().await.clone();
        let (media_ready, media_engine, media_port) = self.refresh_local_media_status().await;
        let fallback = self.build_announcement(&cfg, media_ready, media_engine, media_port);
        #[cfg(target_os = "windows")]
        if cfg.host_mode_enabled && !self.windows_user_host {
            // The service key may have been created *after* the UI started.
            if let Some(service_id) = read_windows_service_host_endpoint_id() {
                let token = self.local_sidecar_token.lock().await.clone();
                let live = match token.filter(|t| !t.is_empty()) {
                    Some(token) => fetch_windows_local_host_announcement(&token).await,
                    None => None,
                };
                return pair_service_announcement(fallback, &service_id, live);
            }
        }
        fallback
    }

    pub async fn close_all_tunnels(&self) {
        let cached: Vec<PrewarmedTunnel> = {
            let mut g = self.prewarm_cache.lock().await;
            g.drain().map(|(_, (pw, _))| pw).collect()
        };
        for pw in cached {
            pw.close();
        }
        let old: Vec<Arc<TunnelBridge>> = {
            let mut g = self.tunnels.lock().await;
            g.drain().map(|(_, b)| b).collect()
        };
        for b in old {
            b.close().await;
        }
    }

    pub fn close_incoming_host_conns(&self) {
        if let Ok(mut g) = self.active_host_conns.lock() {
            for c in g.drain(..) {
                c.close(1u32.into(), b"config_changed");
            }
        }
    }

    pub async fn apply_config(&self, cfg: WorkspaceConfig) -> Result<(), String> {
        // Reject unknown versions before replacing a live workspace or its auth slots.
        if !matches!(cfg.kdf_version, 1 | 2) {
            return Err("unsupported workspace KDF version".into());
        }
        let credentials = if cfg.passphrase.trim().is_empty() {
            None
        } else {
            Some(workspace_keys(&cfg.passphrase, cfg.kdf_version).await?)
        };
        *self.cfg.lock().await = cfg.clone();
        self.close_all_tunnels().await;

        let (media_ready, media_engine, media_port) = self.refresh_local_media_status().await;
        let sidecar_tok = self.local_sidecar_token.lock().await.clone();

        // Update host_cfg_slot FIRST, then close existing incoming connections so no peer
        // can authenticate against revoked credentials/allowlist during the reload window.
        // When Windows FastDeskService owns the canonical host identity, desktop UI stays client-only.
        let delegated_to_service =
            self.windows_user_host || self.host_endpoint_id_override.is_some();
        if let Some(keys) = credentials
            .as_ref()
            .filter(|_| !delegated_to_service && cfg.host_mode_enabled)
        {
            let allowed_ids: Option<HashSet<String>> = if cfg.strict_peer_allowlist {
                Some(cfg.trusted_endpoint_ids.iter().cloned().collect())
            } else {
                None
            };
            let mut hcfg = HostTunnelConfig::for_native_host_and_sidecar(
                keys.auth_key,
                media_port,
                27995,
                sidecar_tok,
            );
            hcfg.allowed_endpoint_ids = allowed_ids.clone();
            *self.host_cfg_slot.lock().await = Some(hcfg);
            if let Ok(mut g) = self.punch_ctx.lock() {
                *g = self.node.punch_context(keys.auth_key, allowed_ids);
            }
        } else {
            *self.host_cfg_slot.lock().await = None;
            if let Ok(mut g) = self.punch_ctx.lock() {
                *g = None;
            }
        }
        self.close_incoming_host_conns();
        self.sync_standby_relay_acceptors(&cfg).await;

        // Restart persistent encrypted LAN mDNS beacon & browser
        let mut beacon_guard = self.lan_beacon.lock().await;
        *beacon_guard = None;
        *self.last_announced_media.lock().await = (media_ready, media_port);
        if cfg.enable_lan_mdns {
            if let Some(keys) = credentials {
                let self_ann = if !delegated_to_service && cfg.host_mode_enabled {
                    Some(self.build_announcement(&cfg, media_ready, media_engine, media_port))
                } else {
                    None
                };
                if let Ok(beacon) = LanBeacon::start(&keys, self_ann.as_ref()) {
                    *beacon_guard = Some(beacon);
                }
            }
        }

        Ok(())
    }

    /// Lightweight config update when renaming the local device so active tunnels
    /// stay connected while LAN mDNS announcements refresh with the new hostname.
    pub async fn update_device_name_config(&self, cfg: WorkspaceConfig) {
        *self.cfg.lock().await = cfg.clone();
        let (media_ready, media_engine, media_port) = self.refresh_local_media_status().await;
        let delegated_to_service =
            self.windows_user_host || self.host_endpoint_id_override.is_some();
        let mut beacon_guard = self.lan_beacon.lock().await;
        if beacon_guard.is_some() && cfg.enable_lan_mdns && !cfg.passphrase.trim().is_empty() {
            *beacon_guard = None;
            if let Ok(keys) = workspace_keys(&cfg.passphrase, cfg.kdf_version).await {
                let self_ann = if !delegated_to_service && cfg.host_mode_enabled {
                    Some(self.build_announcement(&cfg, media_ready, media_engine, media_port))
                } else {
                    None
                };
                if let Ok(beacon) = LanBeacon::start(&keys, self_ann.as_ref()) {
                    *beacon_guard = Some(beacon);
                }
            }
        }
    }

    pub fn local_os() -> OsKind {
        #[cfg(target_os = "macos")]
        {
            OsKind::MacOS
        }
        #[cfg(target_os = "windows")]
        {
            OsKind::Windows
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            OsKind::Linux
        }
    }

    pub async fn workspace_keys(&self) -> Option<WorkspaceKeys> {
        let (passphrase, version) = {
            let cfg = self.cfg.lock().await;
            (cfg.passphrase.clone(), cfg.kdf_version)
        };
        workspace_keys(&passphrase, version).await.ok()
    }

    /// Keep host-mode standby relay acceptors synchronized with all enabled relays so incoming
    /// peers can reach this host over any enabled relay even while the primary endpoint uses another.
    pub async fn sync_standby_relay_acceptors(&self, cfg: &WorkspaceConfig) {
        self.node.update_relay_invites(build_relay_invites_map(cfg));
        let want_host = !self.windows_user_host
            && self.host_endpoint_id_override.is_none()
            && cfg.host_mode_enabled
            && !cfg.direct_only
            && !cfg.passphrase.trim().is_empty();

        let primary_norm = self
            .node
            .relay_url
            .as_ref()
            .map(|u| normalize_relay_url(u.as_str()));

        let mut desired: Vec<(String, Option<String>)> = Vec::new();
        if want_host {
            let mut seen = HashSet::new();
            for entry in cfg.enabled_relay_servers() {
                let norm = normalize_relay_url(&entry.url);
                if norm.is_empty() || primary_norm.as_deref() == Some(norm.as_str()) {
                    continue;
                }
                if seen.insert(norm.clone()) {
                    let inv = if entry.invite_code.trim().is_empty() {
                        None
                    } else {
                        Some(entry.invite_code.clone())
                    };
                    desired.push((norm, inv));
                    if desired.len() >= 4 {
                        break;
                    }
                }
            }
        }

        let desired_urls: HashSet<String> = desired.iter().map(|(u, _)| u.clone()).collect();
        let existing_urls: HashSet<String> = {
            let mut guard = self.standby_relays.lock().await;
            let mut keep = Vec::new();
            let mut drop_list = Vec::new();
            for item in guard.drain(..) {
                if desired_urls.contains(&item.url) && !item.endpoint.is_closed() {
                    keep.push(item);
                } else {
                    drop_list.push(item);
                }
            }
            *guard = keep;
            let cur: HashSet<String> = guard.iter().map(|s| s.url.clone()).collect();
            for d in drop_list {
                d.shutdown();
            }
            cur
        };

        let mut bound_new = Vec::new();
        for (url, inv) in desired {
            if existing_urls.contains(&url) {
                continue;
            }
            match self
                .node
                .bind_standby_relay_endpoint(&url, inv.as_deref())
                .await
            {
                Ok(ep) => {
                    let task = spawn_host_acceptor_full(
                        ep.clone(),
                        Arc::clone(&self.host_cfg_slot),
                        Arc::clone(&self.active_host_conns),
                        Arc::clone(&self.core_dispatcher),
                        Arc::clone(&self.punch_ctx),
                    );
                    bound_new.push(StandbyRelayAcceptor {
                        url,
                        endpoint: ep,
                        task,
                    });
                }
                Err(e) => {
                    tracing::warn!(relay = %url, error = %e, "standby relay bind failed");
                }
            }
        }

        if !bound_new.is_empty() {
            let mut guard = self.standby_relays.lock().await;
            for item in bound_new {
                if desired_urls.contains(&item.url) && !guard.iter().any(|g| g.url == item.url) {
                    guard.push(item);
                } else {
                    item.shutdown();
                }
            }
        }
    }

    pub async fn probe_enabled_relays_cached(&self, force: bool) -> HashMap<String, Option<u32>> {
        let cfg = self.cfg.lock().await.clone();
        if cfg.direct_only {
            return HashMap::new();
        }
        let urls: Vec<String> = cfg
            .enabled_relay_servers()
            .into_iter()
            .map(|r| normalize_relay_url(&r.url))
            .filter(|u| !u.is_empty())
            .collect();
        if urls.is_empty() {
            return HashMap::new();
        }
        {
            let guard = self.relay_rtt_cache.lock().await;
            let fresh = guard.1.elapsed() < Duration::from_secs(10);
            let all_present = urls.iter().all(|u| guard.0.contains_key(u));
            if !force && fresh && all_present {
                return guard.0.clone();
            }
        }
        let probed = probe_relay_urls_rtt(&urls, self.node.bypass_proxy_url()).await;
        let mut guard = self.relay_rtt_cache.lock().await;
        *guard = (probed.clone(), Instant::now());
        probed
    }

    pub async fn discover_workspace_peers(&self) -> Vec<PeerDevice> {
        let cfg = self.cfg.lock().await.clone();
        let Ok(keys) = workspace_keys(&cfg.passphrase, cfg.kdf_version).await else {
            return Vec::new();
        };

        let mut by_id: HashMap<String, (DeviceAnnouncement, String, bool)> = HashMap::new();

        // 1. Peers added directly via QR / pairing link (works across internet with ZERO server).
        // Start with has_live_signal=false until proven reachable by mDNS, rendezvous, tunnel, or probe.
        for kp in &cfg.known_peers {
            if kp.endpoint_id.trim().is_empty() || self.is_local_endpoint(&kp.endpoint_id) {
                continue;
            }
            let ann = DeviceAnnouncement {
                device_id: kp.endpoint_id.clone(),
                hostname: kp.name.clone(),
                os: kp.os,
                endpoint_id: kp.endpoint_id.clone(),
                direct_addrs: kp.direct_addrs.clone(),
                relay_url: effective_known_peer_relay_url(&cfg, kp.relay_url.as_deref()),
                relay_urls: effective_known_peer_relay_url(&cfg, kp.relay_url.as_deref())
                    .into_iter()
                    .collect(),
                media_port: if matches!(kp.media_port, 0 | 27989 | 47989) {
                    37989
                } else {
                    kp.media_port
                },
                sidecar_port: kp.sidecar_port,
                codec_summary: "已配对设备".into(),
                media_ready: None,
                media_engine: String::new(),
                ssh_user: kp.ssh_user.clone(),
                mac_addrs: kp.mac_addrs.clone(),
                updated_at: 0,
            };
            by_id.insert(ann.device_id.clone(), (ann, "P2P 直连".into(), false));
        }

        // 2. Blinded rendezvous peers (built-in HK server by default, or custom self-hosted URL)
        let rv_url = cfg.effective_rendezvous_url();
        let rv_label = if cfg.has_custom_rendezvous() {
            "私有信令"
        } else {
            "云端发现"
        };
        if let Ok(list) = fetch_workspace_peers_via(
            self.node.bypass_proxy_url(),
            rv_url,
            &cfg.invite_code,
            &keys,
        )
        .await
        {
            for ann in list {
                if !self.is_local_endpoint(&ann.endpoint_id) {
                    by_id.insert(ann.device_id.clone(), (ann, rv_label.into(), true));
                }
            }
        }

        // 3. LAN mDNS encrypted peers (works with zero internet & zero relay!)
        if cfg.enable_lan_mdns {
            let lan_snapshot = {
                let guard = self.lan_beacon.lock().await;
                guard.as_ref().map(|b| b.snapshot(Duration::from_secs(35)))
            };
            let lan_list = match lan_snapshot {
                Some(list) => list,
                None => {
                    let keys_bg = keys.clone();
                    tokio::task::spawn_blocking(move || {
                        lan::scan_lan_once(&keys_bg, Duration::from_millis(280))
                    })
                    .await
                    .unwrap_or_default()
                }
            };
            for mut ann in lan_list {
                if self.is_local_endpoint(&ann.endpoint_id) {
                    continue;
                }
                by_id
                    .entry(ann.device_id.clone())
                    .and_modify(|(existing, label, live)| {
                        if existing.endpoint_id != ann.endpoint_id {
                            return;
                        }
                        merge_lan_routes(&mut existing.direct_addrs, *live, &ann.direct_addrs);
                        if existing.hostname.is_empty() {
                            existing.hostname = ann.hostname.clone();
                        }
                        if ann.media_port > 0 {
                            existing.media_port = ann.media_port;
                        }
                        if ann.sidecar_port > 0 {
                            existing.sidecar_port = ann.sidecar_port;
                        }
                        if ann.ssh_user.is_some() {
                            existing.ssh_user = ann.ssh_user.clone();
                        }
                        if !ann.mac_addrs.is_empty() {
                            let mut mac_set: HashSet<String> =
                                existing.mac_addrs.iter().cloned().collect();
                            for m in ann.mac_addrs.drain(..) {
                                if mac_set.insert(m.clone()) {
                                    existing.mac_addrs.push(m);
                                    if existing.mac_addrs.len() >= 6 {
                                        break;
                                    }
                                }
                            }
                        }
                        if ann.media_ready.is_some() {
                            existing.media_ready = ann.media_ready;
                        }
                        if !ann.media_engine.is_empty() {
                            existing.media_engine = ann.media_engine.clone();
                        }
                        if !ann.codec_summary.is_empty() {
                            existing.codec_summary = ann.codec_summary.clone();
                        }
                        if ann.relay_url.is_some() {
                            existing.relay_url = ann.relay_url.clone();
                        }
                        if !ann.relay_urls.is_empty() {
                            existing.relay_urls = ann.relay_urls.clone();
                        }
                        *label = "局域网直连".into();
                        *live = true;
                    })
                    .or_insert((ann, "局域网直连".into(), true));
            }
        }

        let mut out = Vec::new();
        {
            let mut cache = self.cached_peers.lock().await;
            let now = Instant::now();
            cache.retain(|(_, ts)| now.duration_since(*ts) < Duration::from_secs(180));
            for (ann, _, has_live_signal) in by_id.values() {
                if !*has_live_signal {
                    continue;
                }
                cache.retain(|(old, _)| old.device_id != ann.device_id);
                cache.push((ann.clone(), now));
            }
        }

        let enabled_relays = cfg.enabled_relay_servers();
        let any_live_signal = by_id.values().any(|(_, _, live)| *live);
        let probed_relay_rtts = if any_live_signal && !cfg.direct_only && !enabled_relays.is_empty()
        {
            self.probe_enabled_relays_cached(false).await
        } else {
            HashMap::new()
        };

        let region = relay_region_from_cfg(&cfg);
        let tunnels_guard = self.tunnels.lock().await;
        for (_, (ann, transport_label, has_live_signal)) in by_id {
            let live_bridge = tunnels_guard
                .get(&ann.endpoint_id)
                .filter(|b| !b.is_closed());
            let is_online = has_live_signal || live_bridge.is_some();
            let tunnel_st = live_bridge.map(|b| b.path_status());
            let dial_mode = live_bridge.map(|b| b.dial_mode());

            let (link_mode, rtt_ms, direct_detail) = if !is_online {
                ("offline".into(), None, "设备当前离线或暂未上线".into())
            } else {
                match &tunnel_st {
                    Some(st) => {
                        let det = st
                            .remote_addr
                            .clone()
                            .unwrap_or_else(|| "已建立加密中继隧道".into());
                        (st.link_mode.clone(), st.rtt_ms, det)
                    }
                    None => {
                        let short_ep: String = ann.endpoint_id.chars().take(10).collect();
                        ("direct".into(), None, format!("QUIC 端到端 · {short_ep}…"))
                    }
                }
            };

            let eff_relay_url = if cfg.direct_only {
                None
            } else if !cfg.has_custom_relay() && cfg.invite_code.trim().is_empty() {
                cfg.primary_relay_url()
                    .or_else(|| cfg.effective_relay_url().map(str::to_string))
            } else {
                ann.relay_url
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| cfg.primary_relay_url())
                    .or_else(|| cfg.effective_relay_url().map(str::to_string))
            };

            let mut routes = Vec::new();
            let p2p_direct_rtt = tunnel_st
                .as_ref()
                .filter(|st| !st.is_relay)
                .and_then(|st| st.rtt_ms);
            let p2p_direct_mode = tunnel_st
                .as_ref()
                .filter(|st| !st.is_relay)
                .map(|st| st.link_mode.clone())
                .unwrap_or_else(|| "direct".into());
            let tunnel_on_relay = tunnel_st.as_ref().map(|s| s.is_relay).unwrap_or(false)
                || dial_mode == Some(TunnelDialMode::RelayOnly);
            routes.push(RouteCandidate {
                id: "p2p_direct".into(),
                kind: RouteKind::P2pDirect,
                label: "FastDesk P2P".into(),
                target: ann.endpoint_id.clone(),
                detail: if !is_online {
                    "设备当前离线".into()
                } else if tunnel_st.as_ref().map(|s| !s.is_relay).unwrap_or(false) {
                    direct_detail
                } else if tunnel_on_relay {
                    "可尝试 QUIC 直连打洞（当前会话走中继）".into()
                } else {
                    "QUIC 打洞直连（端到端加密）".into()
                },
                link_mode: p2p_direct_mode,
                available: is_online,
                rtt_ms: p2p_direct_rtt,
                media_port: ann.media_port,
                sidecar_port: ann.sidecar_port,
                relay_url: eff_relay_url.clone(),
                relay_region: "p2p-direct".into(),
                direct_addrs: ann.direct_addrs.clone(),
            });

            let active_relay_url_norm = tunnel_st
                .as_ref()
                .filter(|st| st.is_relay)
                .and_then(|st| st.remote_addr.as_deref())
                .map(normalize_relay_url)
                .filter(|s| !s.is_empty());

            let peer_announced_relays: Vec<String> = ann
                .relay_urls
                .iter()
                .map(|u| normalize_relay_url(u))
                .filter(|u| !u.is_empty())
                .collect();
            let peer_sole_relay_norm = ann
                .relay_url
                .as_deref()
                .map(normalize_relay_url)
                .filter(|u| !u.is_empty());

            if cfg.direct_only || enabled_relays.is_empty() {
                routes.push(RouteCandidate {
                    id: "p2p_relay".into(),
                    kind: RouteKind::P2pRelay,
                    label: "加密中继 (Relay)".into(),
                    target: ann.endpoint_id.clone(),
                    detail: if cfg.direct_only {
                        "已启用「仅使用点对点直连」".into()
                    } else {
                        "未启用任何中继服务器".into()
                    },
                    link_mode: "relay".into(),
                    available: false,
                    rtt_ms: None,
                    media_port: ann.media_port,
                    sidecar_port: ann.sidecar_port,
                    relay_url: None,
                    relay_region: "disabled".into(),
                    direct_addrs: Vec::new(),
                });
            } else {
                let mut relay_cands: Vec<RouteCandidate> = Vec::new();
                for entry in &enabled_relays {
                    let norm = normalize_relay_url(&entry.url);
                    let active_on_this = active_relay_url_norm.as_deref() == Some(norm.as_str());
                    let r_rtt = if active_on_this {
                        tunnel_st
                            .as_ref()
                            .and_then(|st| st.rtt_ms)
                            .or_else(|| probed_relay_rtts.get(&norm).copied().flatten())
                    } else {
                        probed_relay_rtts.get(&norm).copied().flatten()
                    };
                    let peer_supports = if !peer_announced_relays.is_empty() {
                        peer_announced_relays.iter().any(|u| u == &norm)
                            || peer_sole_relay_norm.as_deref() == Some(norm.as_str())
                    } else if let Some(ref sole) = peer_sole_relay_norm {
                        sole == &norm || norm == normalize_relay_url(DEFAULT_PUBLIC_RELAY_URL)
                    } else {
                        true
                    };
                    let detail = if !is_online {
                        "设备当前离线".into()
                    } else if !peer_supports {
                        format!("对端尚未接入此中继 ({norm})")
                    } else if entry.builtin && norm == normalize_relay_url(DEFAULT_PUBLIC_RELAY_URL)
                    {
                        "经 FastDesk 深圳默认中继（端到端加密）".into()
                    } else {
                        format!("经中继节点 {norm}")
                    };
                    relay_cands.push(RouteCandidate {
                        id: format!("p2p_relay:{norm}"),
                        kind: RouteKind::P2pRelay,
                        label: format!("中继 · {}", entry.label),
                        target: ann.endpoint_id.clone(),
                        detail,
                        link_mode: "relay".into(),
                        available: is_online && peer_supports,
                        rtt_ms: r_rtt,
                        media_port: ann.media_port,
                        sidecar_port: ann.sidecar_port,
                        relay_url: Some(norm),
                        relay_region: if !entry.region.is_empty() {
                            entry.region.clone()
                        } else {
                            entry.label.clone()
                        },
                        direct_addrs: Vec::new(),
                    });
                }
                relay_cands.sort_by(|a, b| {
                    b.available
                        .cmp(&a.available)
                        .then_with(|| {
                            a.rtt_ms
                                .unwrap_or(u32::MAX)
                                .cmp(&b.rtt_ms.unwrap_or(u32::MAX))
                        })
                        .then_with(|| a.label.cmp(&b.label))
                });
                routes.extend(relay_cands);
            }

            let pref = cfg
                .peer_route_prefs
                .get(&ann.hostname.to_lowercase())
                .copied()
                .unwrap_or(RouteKind::Auto);
            let preferred_relay_url = cfg
                .peer_relay_prefs
                .get(&ann.hostname.to_lowercase())
                .map(|u| normalize_relay_url(u))
                .filter(|u| !u.is_empty());
            let host_ready = is_online
                && ann
                    .media_ready
                    .unwrap_or(matches!(ann.os, OsKind::Windows | OsKind::MacOS));

            out.push(PeerDevice {
                id: ann.endpoint_id.clone(),
                name: ann.hostname.clone(),
                os: ann.os,
                ip: ann.endpoint_id.clone(),
                media_port: ann.media_port,
                sidecar_port: ann.sidecar_port,
                online: is_online,
                is_self: false,
                host_ready,
                codec_summary: if !is_online {
                    "已配对 · 当前离线".into()
                } else if ann.codec_summary.is_empty() {
                    if host_ready {
                        "HEVC 10-bit 4:4:4 · P2P".into()
                    } else {
                        "未检测到媒体服务（仅文件/剪贴板）".into()
                    }
                } else {
                    ann.codec_summary.clone()
                },
                transport_kind: transport_label,
                link_mode,
                relay_region: region.clone(),
                rtt_ms,
                endpoint_id: Some(ann.endpoint_id),
                direct_addrs: ann.direct_addrs,
                relay_url: eff_relay_url,
                ssh_user: ann.ssh_user,
                routes,
                preferred_route: pref,
                preferred_relay_url,
                mac_addrs: ann.mac_addrs,
            });
        }
        drop(tunnels_guard);

        out
    }

    pub async fn peer_dial_hints_full(
        &self,
        endpoint_id: &str,
    ) -> (Vec<String>, Option<String>, Vec<String>) {
        let cfg = self.cfg.lock().await.clone();
        let cached = {
            let cache = self.cached_peers.lock().await;
            cache
                .iter()
                .find(|(a, _)| a.endpoint_id == endpoint_id)
                .map(|(a, _)| a.clone())
        };
        let known = cfg
            .known_peers
            .iter()
            .find(|k| k.endpoint_id == endpoint_id)
            .cloned();

        let direct_addrs = cached
            .as_ref()
            .map(|a| a.direct_addrs.clone())
            .or_else(|| known.as_ref().map(|k| k.direct_addrs.clone()))
            .unwrap_or_default();
        if cfg.direct_only {
            return (direct_addrs, None, Vec::new());
        }

        let peer_name = cached
            .as_ref()
            .map(|a| a.hostname.to_lowercase())
            .or_else(|| known.as_ref().map(|k| k.name.to_lowercase()))
            .unwrap_or_default();
        let peer_relay_pref = if !peer_name.is_empty() {
            cfg.peer_relay_prefs
                .get(&peer_name)
                .map(|u| normalize_relay_url(u))
                .filter(|u| !u.is_empty())
        } else {
            None
        };

        let global_manual_relay = if cfg.relay_selection_mode.eq_ignore_ascii_case("manual") {
            cfg.primary_relay_url()
        } else {
            None
        };

        let announced_or_known = if let Some(ref ann) = cached {
            ann.relay_url
                .clone()
                .map(|u| normalize_relay_url(&u))
                .filter(|s| !s.is_empty())
        } else if let Some(ref kp) = known {
            effective_known_peer_relay_url(&cfg, kp.relay_url.as_deref())
                .map(|u| normalize_relay_url(&u))
        } else {
            None
        };

        let primary = peer_relay_pref
            .clone()
            .or(global_manual_relay)
            .or(announced_or_known.clone())
            .or_else(|| cfg.primary_relay_url())
            .or_else(|| cfg.effective_relay_url().map(normalize_relay_url));

        let mut candidates: Vec<String> = Vec::new();
        let mut push_cand = |u: &str| {
            let n = normalize_relay_url(u);
            if !n.is_empty() && !candidates.contains(&n) {
                candidates.push(n);
            }
        };
        if let Some(ref p) = primary {
            push_cand(p);
        }
        if let Some(ref ann) = cached {
            for u in &ann.relay_urls {
                push_cand(u);
            }
            if let Some(ref u) = ann.relay_url {
                push_cand(u);
            }
        }
        for entry in cfg.enabled_relay_servers() {
            push_cand(&entry.url);
        }

        (direct_addrs, primary, candidates)
    }

    async fn peer_dial_hints(&self, endpoint_id: &str) -> (Vec<String>, Option<String>) {
        let (addrs, primary, _) = self.peer_dial_hints_full(endpoint_id).await;
        (addrs, primary)
    }

    pub async fn store_prewarmed_tunnel(&self, pw: PrewarmedTunnel) {
        if pw.conn.close_reason().is_some() {
            pw.close();
            return;
        }
        let ep_key = pw.host_endpoint_id.clone();
        let mut evicted: Vec<PrewarmedTunnel> = Vec::new();
        {
            let mut cache = self.prewarm_cache.lock().await;
            let now = Instant::now();
            let mut drop_keys = Vec::new();
            for (k, (entry, ts)) in cache.iter() {
                if now.duration_since(*ts) >= Duration::from_secs(25)
                    || entry.conn.close_reason().is_some()
                {
                    drop_keys.push(k.clone());
                }
            }
            for k in drop_keys {
                if let Some((old, _)) = cache.remove(&k) {
                    evicted.push(old);
                }
            }
            if let Some((old, _)) = cache.remove(&ep_key) {
                evicted.push(old);
            }
            while cache.len() >= 4 {
                let oldest_key = cache
                    .iter()
                    .min_by_key(|(_, (_, ts))| *ts)
                    .map(|(k, _)| k.clone());
                if let Some(k) = oldest_key {
                    if let Some((old, _)) = cache.remove(&k) {
                        evicted.push(old);
                    }
                } else {
                    break;
                }
            }
            cache.insert(ep_key, (pw, now));
        }
        for old in evicted {
            old.close();
        }
    }

    pub async fn prewarm_tunnel_for_peer(
        &self,
        endpoint_id: &str,
        dial_mode: TunnelDialMode,
    ) -> Result<PrewarmedTunnel, String> {
        self.prewarm_tunnel_for_peer_via_relay(endpoint_id, dial_mode, None)
            .await
    }

    pub async fn prewarm_tunnel_for_peer_via_relay(
        &self,
        endpoint_id: &str,
        dial_mode: TunnelDialMode,
        relay_override: Option<&str>,
    ) -> Result<PrewarmedTunnel, String> {
        let ep_clean = endpoint_id.trim().to_string();
        let explicit_relay = relay_override
            .map(normalize_relay_url)
            .filter(|s| !s.is_empty());
        let cached_hit = {
            let mut cache = self.prewarm_cache.lock().await;
            let now = Instant::now();
            let mut expired = Vec::new();
            for (k, (entry, ts)) in cache.iter() {
                if now.duration_since(*ts) >= Duration::from_secs(25)
                    || entry.conn.close_reason().is_some()
                {
                    expired.push(k.clone());
                }
            }
            for k in expired {
                if let Some((old, _)) = cache.remove(&k) {
                    old.close();
                }
            }
            if let Some((entry, ts)) = cache.get(&ep_clean) {
                let relay_matches = match (&explicit_relay, dial_mode) {
                    (Some(exp), TunnelDialMode::RelayOnly) => {
                        entry.status.is_relay
                            && entry
                                .status
                                .remote_addr
                                .as_deref()
                                .map(normalize_relay_url)
                                .as_deref()
                                == Some(exp.as_str())
                    }
                    (Some(_), _) => false,
                    (None, _) => true,
                };
                let compatible = relay_matches
                    && match (entry.dial_mode, dial_mode) {
                        (a, b) if a == b => true,
                        (_, TunnelDialMode::Auto) => entry.dial_mode != TunnelDialMode::RelayOnly,
                        (TunnelDialMode::Auto, TunnelDialMode::DirectPreferred) => {
                            !entry.status.is_relay
                        }
                        _ => false,
                    };
                if compatible && now.duration_since(*ts) < Duration::from_secs(25) {
                    cache.remove(&ep_clean).map(|(pw, _)| pw)
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(mut pw) = cached_hit {
            if pw.conn.close_reason().is_none() {
                pw.status = inspect_connection_path(&pw.conn);
                let relay_ok = match (&explicit_relay, dial_mode) {
                    (Some(exp), TunnelDialMode::RelayOnly) => {
                        pw.status.is_relay
                            && pw
                                .status
                                .remote_addr
                                .as_deref()
                                .map(normalize_relay_url)
                                .as_deref()
                                == Some(exp.as_str())
                    }
                    _ => true,
                };
                if relay_ok && (dial_mode != TunnelDialMode::DirectPreferred || !pw.status.is_relay)
                {
                    return Ok(pw);
                }
            }
            pw.close();
        }

        let cfg = self.cfg.lock().await.clone();
        let keys = workspace_keys(&cfg.passphrase, cfg.kdf_version).await?;
        let (direct_addrs, hint_relay, candidate_relays) =
            self.peer_dial_hints_full(&ep_clean).await;
        if let Some(ref exp_relay) = explicit_relay {
            return TunnelBridge::prewarm_connect(
                &self.node,
                &ep_clean,
                &direct_addrs,
                Some(exp_relay.as_str()),
                &keys.auth_key,
                dial_mode,
            )
            .await;
        }
        let first = TunnelBridge::prewarm_connect(
            &self.node,
            &ep_clean,
            &direct_addrs,
            hint_relay.as_deref(),
            &keys.auth_key,
            dial_mode,
        )
        .await;
        if first.is_err() && dial_mode != TunnelDialMode::DirectPreferred {
            for alt in candidate_relays {
                if hint_relay.as_deref() == Some(alt.as_str()) {
                    continue;
                }
                if let Ok(pw) = TunnelBridge::prewarm_connect(
                    &self.node,
                    &ep_clean,
                    &direct_addrs,
                    Some(alt.as_str()),
                    &keys.auth_key,
                    dial_mode,
                )
                .await
                {
                    return Ok(pw);
                }
            }
        }
        first
    }

    /// Verify peer liveness via an active 1-RTT Sidecar health probe when reusing a cached
    /// prewarm connection, or fall back to a fresh dial. Never trusts cached QUIC liveness alone.
    pub async fn probe_peer_liveness(
        &self,
        endpoint_id: &str,
        sidecar_port: u16,
    ) -> Option<TunnelPathStatus> {
        let ep_clean = endpoint_id.trim().to_string();
        if ep_clean.is_empty() {
            return None;
        }
        let cached_hit = {
            let mut cache = self.prewarm_cache.lock().await;
            let now = Instant::now();
            let mut expired = Vec::new();
            for (k, (entry, ts)) in cache.iter() {
                if now.duration_since(*ts) >= Duration::from_secs(25)
                    || entry.conn.close_reason().is_some()
                {
                    expired.push(k.clone());
                }
            }
            for k in expired {
                if let Some((old, _)) = cache.remove(&k) {
                    old.close();
                }
            }
            cache.remove(&ep_clean).map(|(pw, _)| pw)
        };
        if let Some(mut pw) = cached_hit {
            if pw
                .probe_sidecar_health(sidecar_port, Duration::from_millis(1200))
                .await
            {
                pw.status = inspect_connection_path(&pw.conn);
                let st = pw.status.clone();
                if !st.is_relay {
                    self.store_prewarmed_tunnel(pw).await;
                } else {
                    pw.close();
                }
                return Some(st);
            }
            pw.close();
        }

        let cfg = self.cfg.lock().await.clone();
        let Ok(keys) = workspace_keys(&cfg.passphrase, cfg.kdf_version).await else {
            return None;
        };
        let (direct_addrs, relay_url) = self.peer_dial_hints(&ep_clean).await;
        match tokio::time::timeout(
            Duration::from_millis(3500),
            TunnelBridge::prewarm_connect(
                &self.node,
                &ep_clean,
                &direct_addrs,
                relay_url.as_deref(),
                &keys.auth_key,
                TunnelDialMode::Auto,
            ),
        )
        .await
        {
            Ok(Ok(pw)) => {
                let st = pw.status.clone();
                if !st.is_relay {
                    self.store_prewarmed_tunnel(pw).await;
                } else {
                    pw.close();
                }
                Some(st)
            }
            _ => None,
        }
    }

    /// Dial a peer directly over `CORE_ALPN` (`fastdesk-core/1`) reusing discovered LAN/WAN
    /// direct addresses and custom relay configuration.
    pub async fn connect_core_for_peer(
        &self,
        endpoint_id: &str,
        dial_mode: TunnelDialMode,
    ) -> Result<DialedCoreConnection, String> {
        self.connect_core_for_peer_via_relay(endpoint_id, dial_mode, None)
            .await
    }

    pub async fn connect_core_for_peer_via_relay(
        &self,
        endpoint_id: &str,
        dial_mode: TunnelDialMode,
        relay_override: Option<&str>,
    ) -> Result<DialedCoreConnection, String> {
        let (direct_addrs, relay_url, candidate_relays) =
            self.peer_dial_hints_full(endpoint_id).await;
        if let Some(exp) = relay_override
            .map(normalize_relay_url)
            .filter(|s| !s.is_empty())
        {
            return self
                .node
                .connect_core(endpoint_id, &direct_addrs, Some(exp.as_str()), dial_mode)
                .await;
        }
        let first = self
            .node
            .connect_core(endpoint_id, &direct_addrs, relay_url.as_deref(), dial_mode)
            .await;
        if first.is_err() && dial_mode != TunnelDialMode::DirectPreferred {
            for alt in candidate_relays {
                if relay_url.as_deref() == Some(alt.as_str()) {
                    continue;
                }
                if let Ok(conn) = self
                    .node
                    .connect_core(endpoint_id, &direct_addrs, Some(alt.as_str()), dial_mode)
                    .await
                {
                    return Ok(conn);
                }
            }
        }
        first
    }

    pub async fn install_prewarmed_tunnel(
        &self,
        prewarmed: PrewarmedTunnel,
        media_port: u16,
        sidecar_port: u16,
    ) -> Result<(String, String, Option<u32>, Arc<TunnelBridge>), String> {
        self.install_prewarmed_tunnel_inner(prewarmed, media_port, sidecar_port, false)
            .await
    }

    /// Install a prewarmed tunnel for an exclusive streaming session: closes all other idle
    /// peer bridges first so loopback media TCP/UDP ports (27984/28010/27998-28000) cannot
    /// collide with another peer, and enforces exact media port bindings.
    pub async fn install_prewarmed_tunnel_for_stream(
        &self,
        prewarmed: PrewarmedTunnel,
        media_port: u16,
        sidecar_port: u16,
    ) -> Result<(String, String, Option<u32>, Arc<TunnelBridge>), String> {
        self.install_prewarmed_tunnel_inner(prewarmed, media_port, sidecar_port, true)
            .await
    }

    async fn install_prewarmed_tunnel_inner(
        &self,
        prewarmed: PrewarmedTunnel,
        media_port: u16,
        sidecar_port: u16,
        exclusive_stream: bool,
    ) -> Result<(String, String, Option<u32>, Arc<TunnelBridge>), String> {
        let _install_guard = self.install_lock.lock().await;
        let ep_id = prewarmed.host_endpoint_id.clone();
        let req_mode = prewarmed.dial_mode;
        // For non-exclusive utility callers, re-check if a live compatible bridge was installed while
        // we were prewarming so we never evict an active streaming session's TunnelBridge!
        if !exclusive_stream {
            let reused = {
                let guard = self.tunnels.lock().await;
                guard.get(&ep_id).and_then(|existing| {
                    let mode_compatible = match (existing.dial_mode(), req_mode) {
                        (_, TunnelDialMode::Auto) => true,
                        (a, b) if a == b => true,
                        (TunnelDialMode::Auto, TunnelDialMode::DirectPreferred) => {
                            !existing.path_status().is_relay
                        }
                        _ => false,
                    };
                    if !existing.is_closed() && mode_compatible {
                        let st = existing.path_status();
                        Some((
                            existing.local_ip.clone(),
                            st.link_mode,
                            st.rtt_ms,
                            Arc::clone(existing),
                        ))
                    } else {
                        None
                    }
                })
            };
            if let Some(res) = reused {
                prewarmed.close();
                return Ok(res);
            }
        }
        // Close conflicting bridges BEFORE activating so 127.0.0.1 media TCP/UDP ports are released cleanly.
        let to_close: Vec<Arc<TunnelBridge>> = {
            let mut guard = self.tunnels.lock().await;
            if exclusive_stream {
                guard.drain().map(|(_, br)| br).collect()
            } else if let Some(old) = guard.remove(&ep_id) {
                vec![old]
            } else {
                Vec::new()
            }
        };
        for old_br in to_close {
            old_br.close().await;
        }
        let bridge = if exclusive_stream {
            TunnelBridge::activate_prewarmed_strict(prewarmed, media_port, sidecar_port).await?
        } else {
            TunnelBridge::activate_prewarmed(prewarmed, media_port, sidecar_port).await?
        };
        let st = bridge.path_status();
        let local_ip = bridge.local_ip.clone();
        let bridge_arc = Arc::new(bridge);
        self.tunnels
            .lock()
            .await
            .insert(ep_id, Arc::clone(&bridge_arc));
        Ok((local_ip, st.link_mode, st.rtt_ms, bridge_arc))
    }

    pub async fn drop_tunnel_for_peer(&self, endpoint_id: &str) {
        let ep_clean = endpoint_id.trim();
        let old = self.tunnels.lock().await.remove(ep_clean);
        if let Some(old_br) = old {
            old_br.close().await;
        }
        let cached = self
            .prewarm_cache
            .lock()
            .await
            .remove(ep_clean)
            .map(|(pw, _)| pw);
        if let Some(old_pw) = cached {
            old_pw.close();
        }
    }

    /// Atomically install an already-activated detached `TunnelBridge` for an exclusive stream,
    /// returning any evicted bridges so the caller can close them asynchronously after cutover.
    pub async fn replace_tunnel_for_stream(
        &self,
        bridge: Arc<TunnelBridge>,
    ) -> Vec<Arc<TunnelBridge>> {
        let _install_guard = self.install_lock.lock().await;
        let ep_id = bridge.host_endpoint_id.clone();
        let mut guard = self.tunnels.lock().await;
        let evicted: Vec<Arc<TunnelBridge>> = guard.drain().map(|(_, br)| br).collect();
        guard.insert(ep_id, bridge);
        evicted
    }

    /// Returns true if the local VPN/physical-NIC state changed since this `P2pNode` bound,
    /// meaning an idle runtime should rebind to stay off VPN routes or track a new Wi-Fi IP.
    pub fn physical_bypass_stale(&self) -> bool {
        let bypass = fastdesk_transport::net_bypass::inspect_network_bypass();
        let desired_ip = if bypass.vpn_active {
            bypass.primary_nic.map(|n| n.ip)
        } else {
            None
        };
        desired_ip != self.node.bound_physical_ip
    }

    pub async fn ensure_tunnel_for_peer(
        &self,
        endpoint_id: &str,
        media_port: u16,
        sidecar_port: u16,
    ) -> Result<(String, String, Option<u32>, Arc<TunnelBridge>), String> {
        self.ensure_tunnel_for_peer_with_mode(
            endpoint_id,
            media_port,
            sidecar_port,
            TunnelDialMode::Auto,
        )
        .await
    }

    pub async fn ensure_tunnel_for_peer_with_mode(
        &self,
        endpoint_id: &str,
        media_port: u16,
        sidecar_port: u16,
        dial_mode: TunnelDialMode,
    ) -> Result<(String, String, Option<u32>, Arc<TunnelBridge>), String> {
        let stale_old = {
            let mut guard = self.tunnels.lock().await;
            if let Some(existing) = guard.get(endpoint_id) {
                // Auto utility callers (sidecar/preview/files) reuse ANY live bridge so they never
                // evict an active streaming session's RelayOnly or DirectPreferred bridge!
                let mode_compatible = match (existing.dial_mode(), dial_mode) {
                    (_, TunnelDialMode::Auto) => true,
                    (a, b) if a == b => true,
                    (TunnelDialMode::Auto, TunnelDialMode::DirectPreferred) => {
                        !existing.path_status().is_relay
                    }
                    _ => false,
                };
                if !existing.is_closed() && mode_compatible {
                    let st = existing.path_status();
                    return Ok((
                        existing.local_ip.clone(),
                        st.link_mode,
                        st.rtt_ms,
                        Arc::clone(existing),
                    ));
                }
                guard.remove(endpoint_id)
            } else {
                None
            }
        };
        if let Some(old_br) = stale_old {
            old_br.close().await;
        }

        let prewarmed = self.prewarm_tunnel_for_peer(endpoint_id, dial_mode).await?;
        self.install_prewarmed_tunnel(prewarmed, media_port, sidecar_port)
            .await
    }

    pub async fn announce_controller_presence(&self, local_name: &str) -> Result<(), String> {
        if self.windows_user_host || self.host_endpoint_id_override.is_some() {
            // Windows FastDeskService sidecar already announces the canonical host endpoint.
            return Ok(());
        }
        let cfg = self.cfg.lock().await.clone();
        if !cfg.host_mode_enabled {
            return Ok(());
        }
        let Ok(keys) = workspace_keys(&cfg.passphrase, cfg.kdf_version).await else {
            return Ok(());
        };
        let (media_ready, media_engine, media_port) = self.refresh_local_media_status().await;
        let mut ann = self.build_announcement(&cfg, media_ready, media_engine, media_port);
        if cfg.device_name.trim().is_empty() && !local_name.trim().is_empty() {
            ann.hostname = local_name.to_string();
        }
        announce_self_via(
            self.node.bypass_proxy_url(),
            cfg.effective_rendezvous_url(),
            &cfg.invite_code,
            &keys,
            &ann,
            90,
        )
        .await
    }
}

fn merge_lan_routes(existing: &mut Vec<String>, live: bool, announced: &[String]) {
    // A stale pairing may name the controller socket of a delegated host.
    // Racing it with a valid route can make TLS fail before the host answers.
    if !live {
        let refreshed: HashSet<_> = announced
            .iter()
            .filter_map(|s| s.parse::<SocketAddr>().ok())
            .filter(|addr| addr.port() > 0)
            .map(|addr| addr.ip())
            .collect();
        existing.retain(|s| {
            !s.parse::<SocketAddr>()
                .is_ok_and(|addr| refreshed.contains(&addr.ip()))
        });
    }
    for addr in announced {
        if !existing.contains(addr) {
            existing.push(addr.clone());
        }
    }
}

#[cfg(target_os = "windows")]
pub async fn fetch_windows_local_host_announcement(token: &str) -> Option<DeviceAnnouncement> {
    // Never forward local credentials to a proxy or a redirect target.
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(800))
        .build()
        .ok()?;
    let response = client
        .get("http://127.0.0.1:27995/v1/local/host-announcement")
        .bearer_auth(token)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json().await.ok()
}

#[cfg(any(target_os = "windows", test))]
fn pair_service_announcement(
    mut pairing: DeviceAnnouncement,
    service_id: &str,
    live: Option<DeviceAnnouncement>,
) -> DeviceAnnouncement {
    pairing.device_id = service_id.to_owned();
    pairing.endpoint_id = service_id.to_owned();
    // An older service, a key rotation or a paused host leaves discovery
    // and relay available. Do not fall back to the desktop's live ports.
    pairing.direct_addrs.clear();
    if let Some(snapshot) = live.filter(|ann| {
        ann.endpoint_id == service_id && ann.device_id == service_id && ann.os == OsKind::Windows
    }) {
        pairing.direct_addrs = snapshot.direct_addrs;
        pairing.media_port = snapshot.media_port;
        pairing.sidecar_port = snapshot.sidecar_port;
    }
    pairing
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastdesk_proto::KnownPeer;

    #[test]
    fn live_lan_announcement_replaces_stale_pairing_but_keeps_other_live_routes() {
        let mut routes = vec!["127.0.0.1:40000".to_owned()];
        merge_lan_routes(&mut routes, false, &[]);
        assert_eq!(routes, ["127.0.0.1:40000"]);
        merge_lan_routes(&mut routes, false, &["127.0.0.1:40001".to_owned()]);
        assert_eq!(routes, ["127.0.0.1:40001"]);
        merge_lan_routes(&mut routes, true, &["127.0.0.1:40002".to_owned()]);
        assert_eq!(routes, ["127.0.0.1:40001", "127.0.0.1:40002"]);
    }

    #[test]
    fn windows_pairing_never_mixes_host_identity_with_controller_sockets() {
        let make = |id: &str, port: u16| DeviceAnnouncement {
            device_id: id.into(),
            endpoint_id: id.into(),
            hostname: "test".into(),
            os: OsKind::Windows,
            direct_addrs: vec![format!("127.0.0.1:{port}")],
            media_port: port,
            sidecar_port: 27995,
            relay_url: None,
            relay_urls: Vec::new(),
            codec_summary: String::new(),
            media_ready: Some(true),
            media_engine: String::new(),
            ssh_user: None,
            mac_addrs: Vec::new(),
            updated_at: 0,
        };
        let controller = make("controller", 40000);
        for live in [None, Some(make("stale", 40001))] {
            let pair = pair_service_announcement(controller.clone(), "service", live);
            assert_eq!(pair.endpoint_id, "service");
            assert!(pair.direct_addrs.is_empty());
        }
        let service = make("service", 40002);
        let pair = pair_service_announcement(controller, "service", Some(service.clone()));
        assert_eq!(pair.endpoint_id, service.endpoint_id);
        assert_eq!(pair.direct_addrs, service.direct_addrs);
        assert_eq!(pair.media_port, service.media_port);
    }

    #[test]
    fn effective_known_peer_relay_ignores_stale_url_on_default_hk() {
        let default_cfg = WorkspaceConfig::default();
        assert_eq!(
            effective_known_peer_relay_url(&default_cfg, Some("http://52.220.1.233:3340"))
                .as_deref(),
            Some(DEFAULT_PUBLIC_RELAY_URL)
        );

        let direct_cfg = WorkspaceConfig {
            direct_only: true,
            ..WorkspaceConfig::default()
        };
        assert_eq!(
            effective_known_peer_relay_url(&direct_cfg, Some("http://52.220.1.233:3340")),
            None
        );

        let custom_cfg = WorkspaceConfig {
            relay_url: "https://custom.example.com".into(),
            ..WorkspaceConfig::default()
        };
        assert_eq!(
            effective_known_peer_relay_url(&custom_cfg, Some("https://peer.example.com"))
                .as_deref(),
            Some("https://peer.example.com")
        );
        assert_eq!(
            effective_known_peer_relay_url(&custom_cfg, None).as_deref(),
            Some("https://custom.example.com")
        );

        let invited_cfg = WorkspaceConfig {
            invite_code: "TEAM-2026".into(),
            ..WorkspaceConfig::default()
        };
        assert_eq!(
            effective_known_peer_relay_url(&invited_cfg, Some("http://52.220.1.233:3340"))
                .as_deref(),
            Some("http://52.220.1.233:3340")
        );
    }

    #[tokio::test]
    async fn offline_known_peers_do_not_pollute_live_cache_and_dial_hints_use_hk_default() {
        let mut cfg = WorkspaceConfig::default();
        cfg.passphrase = "TEST-P2P-CACHE-ISOLATION-2026".into();
        cfg.rendezvous_url = "http://127.0.0.1:9".into();
        cfg.enable_lan_mdns = false;
        cfg.host_mode_enabled = false;
        let peer_ep = "75fa290a8dbb5dfb47c5a5c05dc49d3200a21d683d92176f9f876bd2e0d71086";
        cfg.known_peers.push(KnownPeer {
            endpoint_id: peer_ep.into(),
            name: "LAPTOP-0TDEH0M7".into(),
            os: OsKind::Windows,
            direct_addrs: vec!["10.0.0.2:37989".into()],
            relay_url: Some("http://52.220.1.233:3340".into()),
            media_port: 37989,
            sidecar_port: 27995,
            ssh_user: None,
            mac_addrs: Vec::new(),
        });

        let node = P2pNode::bind(NodeOptions {
            direct_only: true,
            ephemeral_key: true,
            ..Default::default()
        })
        .await
        .expect("bind ephemeral node");
        let host_slot = Arc::new(AsyncMutex::new(None));
        let core_disp = Arc::new(StdMutex::new(None));
        let punch_ctx = Arc::new(StdMutex::new(None));
        let active_conns = Arc::new(StdMutex::new(Vec::new()));
        let accept_task = spawn_host_acceptor_full(
            node.endpoint.clone(),
            Arc::clone(&host_slot),
            Arc::clone(&active_conns),
            Arc::clone(&core_disp),
            Arc::clone(&punch_ctx),
        );
        let rt = P2pRuntime {
            node,
            host_endpoint_id_override: None,
            windows_user_host: false,
            windows_user_host_endpoint: StdMutex::new(None),
            cfg: AsyncMutex::new(cfg),
            host_cfg_slot: host_slot,
            core_dispatcher: core_disp,
            punch_ctx,
            active_host_conns: active_conns,
            tunnels: AsyncMutex::new(HashMap::new()),
            prewarm_cache: AsyncMutex::new(HashMap::new()),
            install_lock: AsyncMutex::new(()),
            cached_peers: AsyncMutex::new(Vec::new()),
            lan_beacon: AsyncMutex::new(None),
            local_sidecar_token: AsyncMutex::new(None),
            local_media_port: AsyncMutex::new(37989),
            last_announced_media: AsyncMutex::new((false, 37989)),
            standby_relays: AsyncMutex::new(Vec::new()),
            relay_rtt_cache: AsyncMutex::new((
                HashMap::new(),
                Instant::now() - Duration::from_secs(60),
            )),
            _accept_task: accept_task,
        };

        let peers = rt.discover_workspace_peers().await;
        assert_eq!(peers.len(), 1);
        assert!(!peers[0].online);
        assert!(rt.cached_peers.lock().await.is_empty());

        let (addrs, relay) = rt.peer_dial_hints(peer_ep).await;
        assert_eq!(addrs, vec!["10.0.0.2:37989".to_string()]);
        assert_eq!(relay.as_deref(), Some(DEFAULT_PUBLIC_RELAY_URL));
    }
}

use crate::crypto::{derive_workspace_keys, WorkspaceKeys};
use crate::lan::LanBeacon;
use crate::rendezvous::{announce_self, fetch_workspace_peers};
use crate::tunnel::{spawn_host_acceptor, HostTunnelConfig, NodeOptions, P2pNode, TunnelBridge};
use fastdesk_proto::{DeviceAnnouncement, OsKind, PeerDevice, WorkspaceConfig};
use std::collections::{HashMap, HashSet};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;

pub mod crypto;
pub mod lan;
pub mod rendezvous;
pub mod tunnel;

/// Probe local loopback for active host encoder (`27989` Apollo/FastDesk or `47989` Sunshine).
pub fn detect_local_media_port() -> u16 {
    for port in [27989u16, 47989u16] {
        let addr: SocketAddr = ([127, 0, 0, 1], port).into();
        if TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok() {
            return port;
        }
    }
    #[cfg(target_os = "windows")]
    {
        27989
    }
    #[cfg(not(target_os = "windows"))]
    {
        47989
    }
}

fn relay_region_from_url(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        "p2p-direct".into()
    } else {
        "custom-relay".into()
    }
}

/// Shared desktop P2P coordinator managing the persistent `iroh` node, workspace keys,
/// cached peer tunnels (`TunnelBridge`), persistent LAN mDNS beacon, and optional local host acceptor.
pub struct P2pRuntime {
    pub node: P2pNode,
    pub cfg: AsyncMutex<WorkspaceConfig>,
    pub host_cfg_slot: Arc<AsyncMutex<Option<HostTunnelConfig>>>,
    pub tunnels: AsyncMutex<HashMap<String, Arc<TunnelBridge>>>,
    pub cached_peers: AsyncMutex<Vec<(DeviceAnnouncement, Instant)>>,
    pub lan_beacon: AsyncMutex<Option<LanBeacon>>,
    pub local_sidecar_token: AsyncMutex<Option<String>>,
    pub local_media_port: AsyncMutex<u16>,
    _accept_task: tokio::task::JoinHandle<()>,
}

impl P2pRuntime {
    pub async fn start_with_sidecar(
        cfg: WorkspaceConfig,
        sidecar_token: Option<String>,
    ) -> Result<Arc<Self>, String> {
        let relay = cfg.relay_url.trim();
        let node = P2pNode::bind(NodeOptions {
            relay_url: if cfg.direct_only || relay.is_empty() {
                None
            } else {
                Some(relay.to_string())
            },
            invite_code: if cfg.invite_code.trim().is_empty() {
                None
            } else {
                Some(cfg.invite_code.clone())
            },
            direct_only: cfg.direct_only,
            insecure_relay_tls: false,
            key_path: None,
            ephemeral_key: false,
        })
        .await?;

        let host_slot = Arc::new(AsyncMutex::new(None));
        let accept_task = spawn_host_acceptor(node.endpoint.clone(), Arc::clone(&host_slot));

        let rt = Arc::new(Self {
            node,
            cfg: AsyncMutex::new(cfg.clone()),
            host_cfg_slot: host_slot,
            tunnels: AsyncMutex::new(HashMap::new()),
            cached_peers: AsyncMutex::new(Vec::new()),
            lan_beacon: AsyncMutex::new(None),
            local_sidecar_token: AsyncMutex::new(sidecar_token),
            local_media_port: AsyncMutex::new(detect_local_media_port()),
            _accept_task: accept_task,
        });

        rt.apply_config(cfg).await?;
        Ok(rt)
    }

    pub async fn start(cfg: WorkspaceConfig) -> Result<Arc<Self>, String> {
        Self::start_with_sidecar(cfg, None).await
    }

    pub async fn set_local_sidecar_token(&self, token: Option<String>) {
        *self.local_sidecar_token.lock().await = token;
    }

    pub async fn refresh_local_media_port(&self) -> u16 {
        let port = detect_local_media_port();
        *self.local_media_port.lock().await = port;
        port
    }

    fn build_announcement(&self, cfg: &WorkspaceConfig, media_port: u16) -> DeviceAnnouncement {
        let ep = self.node.endpoint_id().to_string();
        let default_name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "FastDesk-Device".into());
        DeviceAnnouncement {
            device_id: ep.clone(),
            hostname: if cfg.device_name.trim().is_empty() {
                default_name
            } else {
                cfg.device_name.clone()
            },
            os: Self::local_os(),
            endpoint_id: ep,
            direct_addrs: self.node.direct_addrs(),
            relay_url: if cfg.direct_only {
                None
            } else {
                Some(cfg.relay_url.clone()).filter(|s| !s.trim().is_empty())
            },
            media_port,
            sidecar_port: 27995,
            codec_summary: "HEVC 10-bit 4:4:4 · 双向终端".into(),
            ssh_user: std::env::var("USER").or_else(|_| std::env::var("USERNAME")).ok(),
            updated_at: 0,
        }
    }

    pub async fn local_announcement(&self) -> DeviceAnnouncement {
        let cfg = self.cfg.lock().await.clone();
        let media_port = self.refresh_local_media_port().await;
        self.build_announcement(&cfg, media_port)
    }

    pub async fn apply_config(&self, cfg: WorkspaceConfig) -> Result<(), String> {
        *self.cfg.lock().await = cfg.clone();
        self.tunnels.lock().await.clear();

        let media_port = self.refresh_local_media_port().await;
        let sidecar_tok = self.local_sidecar_token.lock().await.clone();

        if cfg.host_mode_enabled && !cfg.passphrase.trim().is_empty() {
            let keys = derive_workspace_keys(&cfg.passphrase)?;
            let mut hcfg =
                HostTunnelConfig::for_apollo_and_sidecar(keys.auth_key, media_port, 27995, sidecar_tok);
            hcfg.allowed_endpoint_ids = if cfg.strict_peer_allowlist {
                Some(cfg.trusted_endpoint_ids.iter().cloned().collect())
            } else {
                None
            };
            *self.host_cfg_slot.lock().await = Some(hcfg);
        } else {
            *self.host_cfg_slot.lock().await = None;
        }

        // Restart persistent encrypted LAN mDNS beacon & browser
        let mut beacon_guard = self.lan_beacon.lock().await;
        *beacon_guard = None;
        if cfg.enable_lan_mdns && !cfg.passphrase.trim().is_empty() {
            if let Ok(keys) = derive_workspace_keys(&cfg.passphrase) {
                let self_ann = if cfg.host_mode_enabled {
                    Some(self.build_announcement(&cfg, media_port))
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
        let cfg = self.cfg.lock().await;
        derive_workspace_keys(&cfg.passphrase).ok()
    }

    pub async fn discover_workspace_peers(&self) -> Vec<PeerDevice> {
        let cfg = self.cfg.lock().await.clone();
        let Ok(keys) = derive_workspace_keys(&cfg.passphrase) else {
            return Vec::new();
        };

        let my_ep = self.node.endpoint_id().to_string();
        let mut by_id: HashMap<String, (DeviceAnnouncement, String)> = HashMap::new();

        // 1. Peers added directly via QR / pairing link (works across internet with ZERO server)
        for kp in &cfg.known_peers {
            if kp.endpoint_id.trim().is_empty() || kp.endpoint_id == my_ep {
                continue;
            }
            let ann = DeviceAnnouncement {
                device_id: kp.endpoint_id.clone(),
                hostname: kp.name.clone(),
                os: kp.os,
                endpoint_id: kp.endpoint_id.clone(),
                direct_addrs: kp.direct_addrs.clone(),
                relay_url: if cfg.direct_only {
                    None
                } else {
                    kp.relay_url.clone()
                },
                media_port: kp.media_port,
                sidecar_port: kp.sidecar_port,
                codec_summary: "HEVC 10-bit 4:4:4 · P2P 直连".into(),
                ssh_user: None,
                updated_at: 0,
            };
            by_id.insert(ann.device_id.clone(), (ann, "P2P 直连".into()));
        }

        // 2. Optional blinded rendezvous peers (if user configured a custom server)
        if !cfg.rendezvous_url.trim().is_empty() {
            if let Ok(list) =
                fetch_workspace_peers(&cfg.rendezvous_url, &cfg.invite_code, &keys).await
            {
                for ann in list {
                    if ann.endpoint_id != my_ep {
                        by_id.insert(ann.device_id.clone(), (ann, "私有信令".into()));
                    }
                }
            }
        }

        // 3. LAN mDNS encrypted peers (works with zero internet & zero relay!)
        if cfg.enable_lan_mdns {
            let lan_list = {
                let guard = self.lan_beacon.lock().await;
                if let Some(ref b) = *guard {
                    b.snapshot(Duration::from_secs(60))
                } else {
                    lan::scan_lan_once(&keys, Duration::from_millis(280))
                }
            };
            for mut ann in lan_list {
                if ann.endpoint_id == my_ep {
                    continue;
                }
                by_id
                    .entry(ann.device_id.clone())
                    .and_modify(|(existing, label)| {
                        let mut set: HashSet<String> =
                            existing.direct_addrs.iter().cloned().collect();
                        for a in ann.direct_addrs.drain(..) {
                            if set.insert(a.clone()) {
                                existing.direct_addrs.push(a);
                            }
                        }
                        if existing.hostname.is_empty() {
                            existing.hostname = ann.hostname.clone();
                        }
                        *label = "局域网直连".into();
                    })
                    .or_insert((ann, "局域网直连".into()));
            }
        }

        let mut out = Vec::new();
        {
            let mut cache = self.cached_peers.lock().await;
            let now = Instant::now();
            cache.retain(|(_, ts)| now.duration_since(*ts) < Duration::from_secs(180));
            for (ann, _) in by_id.values() {
                cache.retain(|(old, _)| old.device_id != ann.device_id);
                cache.push((ann.clone(), now));
            }
        }

        let region = relay_region_from_url(&cfg.relay_url);
        let tunnels_guard = self.tunnels.lock().await;
        for (_, (ann, transport_label)) in by_id {
            let tunnel_st = tunnels_guard.get(&ann.endpoint_id).map(|b| b.path_status());
            let (link_mode, rtt_ms) = match tunnel_st {
                Some(st) => (st.link_mode, st.rtt_ms),
                None => {
                    let has_lan = ann.direct_addrs.iter().any(|a| a.starts_with("192.168."));
                    let has_campus = ann
                        .direct_addrs
                        .iter()
                        .any(|a| a.starts_with("10.") || a.starts_with("172."));
                    if has_lan {
                        ("lan".into(), Some(2))
                    } else if has_campus {
                        ("campus".into(), Some(5))
                    } else {
                        ("direct".into(), None)
                    }
                }
            };

            out.push(PeerDevice {
                id: ann.endpoint_id.clone(),
                name: ann.hostname.clone(),
                os: ann.os,
                ip: ann.endpoint_id.clone(),
                media_port: ann.media_port,
                sidecar_port: ann.sidecar_port,
                online: true,
                is_self: false,
                apollo_ready: true,
                codec_summary: if ann.codec_summary.is_empty() {
                    "HEVC 10-bit 4:4:4 · P2P".into()
                } else {
                    ann.codec_summary.clone()
                },
                transport_kind: transport_label,
                link_mode,
                relay_region: region.clone(),
                rtt_ms,
                endpoint_id: Some(ann.endpoint_id),
                direct_addrs: ann.direct_addrs,
                relay_url: if cfg.direct_only { None } else { ann.relay_url },
                ssh_user: ann.ssh_user,
            });
        }
        drop(tunnels_guard);

        out
    }

    pub async fn ensure_tunnel_for_peer(
        &self,
        endpoint_id: &str,
        media_port: u16,
        sidecar_port: u16,
    ) -> Result<(String, String, Option<u32>, Arc<TunnelBridge>), String> {
        {
            let mut guard = self.tunnels.lock().await;
            if let Some(existing) = guard.get(endpoint_id) {
                let st = existing.path_status();
                return Ok((
                    existing.local_ip.clone(),
                    st.link_mode,
                    st.rtt_ms,
                    Arc::clone(existing),
                ));
            }
            let _ = &mut guard;
        }

        let cfg = self.cfg.lock().await.clone();
        let keys = derive_workspace_keys(&cfg.passphrase)?;

        let (direct_addrs, relay_url) = {
            let cache = self.cached_peers.lock().await;
            cache
                .iter()
                .find(|(a, _)| a.endpoint_id == endpoint_id)
                .map(|(a, _)| (a.direct_addrs.clone(), a.relay_url.clone()))
                .unwrap_or_default()
        };

        let bridge = TunnelBridge::connect(
            &self.node,
            endpoint_id,
            &direct_addrs,
            if cfg.direct_only {
                None
            } else {
                relay_url.as_deref()
            },
            &keys.auth_key,
            media_port,
            sidecar_port,
        )
        .await?;

        let st = bridge.path_status();
        let local_ip = bridge.local_ip.clone();
        let bridge_arc = Arc::new(bridge);
        self.tunnels
            .lock()
            .await
            .insert(endpoint_id.to_string(), Arc::clone(&bridge_arc));

        Ok((local_ip, st.link_mode, st.rtt_ms, bridge_arc))
    }

    pub async fn announce_controller_presence(&self, local_name: &str) -> Result<(), String> {
        let cfg = self.cfg.lock().await.clone();
        let Ok(keys) = derive_workspace_keys(&cfg.passphrase) else {
            return Ok(());
        };
        if cfg.rendezvous_url.trim().is_empty() {
            return Ok(());
        }
        let media_port = *self.local_media_port.lock().await;
        let mut ann = self.build_announcement(&cfg, media_port);
        if cfg.device_name.trim().is_empty() && !local_name.trim().is_empty() {
            ann.hostname = local_name.to_string();
        }
        announce_self(&cfg.rendezvous_url, &cfg.invite_code, &keys, &ann, 90).await
    }
}

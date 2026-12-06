use crate::crypto::{derive_workspace_keys, WorkspaceKeys};
use crate::rendezvous::{announce_self, fetch_workspace_peers};
use crate::tunnel::{spawn_host_acceptor, HostTunnelConfig, NodeOptions, P2pNode, TunnelBridge};
use fastdesk_proto::{DeviceAnnouncement, OsKind, PeerDevice, WorkspaceConfig};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;

pub mod crypto;
pub mod lan;
pub mod rendezvous;
pub mod tunnel;

/// Shared desktop P2P coordinator managing the persistent `iroh` node, workspace keys,
/// cached peer tunnels (`TunnelBridge`), and optional local host acceptor + announce loop.
pub struct P2pRuntime {
    pub node: P2pNode,
    pub cfg: AsyncMutex<WorkspaceConfig>,
    pub host_cfg_slot: Arc<AsyncMutex<Option<HostTunnelConfig>>>,
    pub tunnels: AsyncMutex<HashMap<String, Arc<TunnelBridge>>>,
    pub cached_peers: AsyncMutex<Vec<(DeviceAnnouncement, Instant)>>,
    _accept_task: tokio::task::JoinHandle<()>,
}

impl P2pRuntime {
    pub async fn start(cfg: WorkspaceConfig) -> Result<Arc<Self>, String> {
        let relay = cfg.relay_url.trim();
        let node = P2pNode::bind(NodeOptions {
            relay_url: if relay.is_empty() {
                None
            } else {
                Some(relay.to_string())
            },
            invite_code: if cfg.invite_code.trim().is_empty() {
                None
            } else {
                Some(cfg.invite_code.clone())
            },
            insecure_relay_tls: relay.starts_with("https://") && relay.contains("52.220.1.233"),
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
            _accept_task: accept_task,
        });

        rt.apply_config(cfg).await?;
        Ok(rt)
    }

    pub async fn apply_config(&self, cfg: WorkspaceConfig) -> Result<(), String> {
        *self.cfg.lock().await = cfg.clone();
        self.tunnels.lock().await.clear();

        if cfg.host_mode_enabled && !cfg.passphrase.trim().is_empty() {
            let keys = derive_workspace_keys(&cfg.passphrase)?;
            let hcfg = HostTunnelConfig::for_apollo_and_sidecar(keys.auth_key, 27989, 27995, None);
            *self.host_cfg_slot.lock().await = Some(hcfg);
        } else {
            *self.host_cfg_slot.lock().await = None;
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

        // 1. Blinded rendezvous peers
        if !cfg.rendezvous_url.trim().is_empty() {
            if let Ok(list) =
                fetch_workspace_peers(&cfg.rendezvous_url, &cfg.invite_code, &keys).await
            {
                for ann in list {
                    if ann.endpoint_id != my_ep {
                        by_id.insert(ann.device_id.clone(), (ann, "P2P 自动寻径".into()));
                    }
                }
            }
        }

        // 2. LAN mDNS encrypted peers (works even with no internet!)
        if cfg.enable_lan_mdns {
            let lan_list = lan::scan_lan_once(&keys, Duration::from_millis(320));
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
                        *label = "局域网 + P2P".into();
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
                    "HEVC 10-bit 4:4:4 (ZK-P2P)".into()
                } else {
                    ann.codec_summary.clone()
                },
                transport_kind: transport_label,
                link_mode,
                relay_region: "sg-own".into(),
                rtt_ms,
                endpoint_id: Some(ann.endpoint_id),
                direct_addrs: ann.direct_addrs,
                relay_url: ann.relay_url,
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
            // Release lock before connecting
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
            relay_url.as_deref(),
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
        let ep = self.node.endpoint_id().to_string();
        let ann = DeviceAnnouncement {
            device_id: ep.clone(),
            hostname: if cfg.device_name.trim().is_empty() {
                local_name.to_string()
            } else {
                cfg.device_name.clone()
            },
            os: Self::local_os(),
            endpoint_id: ep,
            direct_addrs: self.node.direct_addrs(),
            relay_url: Some(cfg.relay_url.clone()).filter(|s| !s.trim().is_empty()),
            media_port: 27989,
            sidecar_port: 27995,
            codec_summary: "FastDesk 终端".into(),
            ssh_user: std::env::var("USER").or_else(|_| std::env::var("USERNAME")).ok(),
            updated_at: 0,
        };
        announce_self(&cfg.rendezvous_url, &cfg.invite_code, &keys, &ann, 90).await
    }
}

use crate::crypto::{decrypt_meta, encrypt_meta, WorkspaceKeys};
use fastdesk_proto::DeviceAnnouncement;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SERVICE_TYPE: &str = "_fastdesk._udp.local.";

fn split_txt_chunks(b64: &str) -> Vec<(String, String)> {
    const CHUNK: usize = 180;
    b64.as_bytes()
        .chunks(CHUNK)
        .enumerate()
        .map(|(i, c)| (format!("c{i}"), String::from_utf8_lossy(c).into_owned()))
        .collect()
}

fn join_txt_chunks(props: &mdns_sd::TxtProperties) -> Option<(String, String)> {
    let ns = props.get_property_val_str("ns")?.to_string();
    let mut chunks: Vec<(usize, String)> = Vec::new();
    for p in props.iter() {
        if let Some(idx_str) = p.key().strip_prefix('c') {
            if let Ok(idx) = idx_str.parse::<usize>() {
                chunks.push((idx, p.val_str().to_string()));
            }
        }
    }
    if chunks.is_empty() {
        return None;
    }
    chunks.sort_by_key(|(idx, _)| *idx);
    let mut joined = String::new();
    for (_, part) in chunks {
        joined.push_str(&part);
    }
    Some((ns, joined))
}

/// Manages optional encrypted LAN mDNS announcement + browsing on `_fastdesk._udp.local.`.
/// Plaintext device info is NEVER put in mDNS TXT records — only a 16-char namespace prefix and ciphertext.
pub struct LanBeacon {
    daemon: ServiceDaemon,
    registered_fullname: Option<String>,
    seen: Arc<Mutex<HashMap<String, (DeviceAnnouncement, Instant)>>>,
    _browse_handle: std::thread::JoinHandle<()>,
}

impl LanBeacon {
    pub fn start(
        keys: &WorkspaceKeys,
        self_announcement: Option<&DeviceAnnouncement>,
    ) -> Result<Self, String> {
        let daemon = ServiceDaemon::new().map_err(|e| format!("mdns daemon start: {e}"))?;
        let ns_prefix: String = keys.namespace_id.chars().take(16).collect();
        let meta_key = keys.meta_key;

        let mut registered_fullname = None;
        if let Some(info) = self_announcement {
            let ct = encrypt_meta(&meta_key, info)?;
            let mut props: Vec<(String, String)> = vec![("ns".into(), ns_prefix.clone())];
            props.extend(split_txt_chunks(&ct));
            let instance_name = format!(
                "fd-{}",
                &info.device_id.chars().take(12).collect::<String>()
            );
            let host_label = format!(
                "fd-{}.local.",
                &info.device_id.chars().take(10).collect::<String>()
            );
            let prop_refs: Vec<(&str, &str)> = props
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let svc = ServiceInfo::new(
                SERVICE_TYPE,
                &instance_name,
                &host_label,
                "",
                info.sidecar_port,
                prop_refs.as_slice(),
            )
            .map_err(|e| format!("mdns service info: {e}"))?
            .enable_addr_auto();
            registered_fullname = Some(svc.get_fullname().to_string());
            daemon
                .register(svc)
                .map_err(|e| format!("mdns register: {e}"))?;
        }

        let rx = daemon
            .browse(SERVICE_TYPE)
            .map_err(|e| format!("mdns browse: {e}"))?;
        let seen = Arc::new(Mutex::new(HashMap::new()));
        let seen_bg = Arc::clone(&seen);

        let handle = std::thread::spawn(move || {
            let mut fullname_to_id: HashMap<String, String> = HashMap::new();
            while let Ok(evt) = rx.recv() {
                match evt {
                    ServiceEvent::ServiceResolved(resolved) => {
                        if let Some((ns, ct)) = join_txt_chunks(resolved.get_properties()) {
                            if ns == ns_prefix {
                                if let Ok(mut ann) = decrypt_meta::<DeviceAnnouncement>(&meta_key, &ct)
                                {
                                    // Also merge mDNS-discovered direct LAN IP addresses (using exact IpAddr match),
                                    // inheriting the peer's advertised iroh UDP port so prewarm_connect does not
                                    // discard them as `:0`.
                                    let inherited_port = ann
                                        .direct_addrs
                                        .iter()
                                        .filter_map(|a| a.parse::<std::net::SocketAddr>().ok())
                                        .map(|sa| sa.port())
                                        .find(|&p| p != 0)
                                        .unwrap_or(0);
                                    for addr in resolved.get_addresses() {
                                        let found_ip = addr.to_ip_addr();
                                        let already = ann.direct_addrs.iter().any(|a| {
                                            if let Ok(sa) = a.parse::<std::net::SocketAddr>() {
                                                sa.ip() == found_ip
                                            } else {
                                                a.trim_matches(['[', ']'])
                                                    .parse::<std::net::IpAddr>()
                                                    .map(|ip| ip == found_ip)
                                                    .unwrap_or(false)
                                            }
                                        });
                                        if !already {
                                            let ip_str = found_ip.to_string();
                                            let formatted = if found_ip.is_ipv6() {
                                                format!("[{ip_str}]:{inherited_port}")
                                            } else {
                                                format!("{ip_str}:{inherited_port}")
                                            };
                                            ann.direct_addrs.push(formatted);
                                        }
                                    }
                                    fullname_to_id.insert(
                                        resolved.get_fullname().to_string(),
                                        ann.device_id.clone(),
                                    );
                                    if let Ok(mut guard) = seen_bg.lock() {
                                        guard.insert(ann.device_id.clone(), (ann, Instant::now()));
                                    }
                                }
                            }
                        }
                    }
                    ServiceEvent::ServiceRemoved(_, fullname) => {
                        if let Some(dev_id) = fullname_to_id.remove(&fullname) {
                            if let Ok(mut guard) = seen_bg.lock() {
                                guard.remove(&dev_id);
                            }
                        }
                    }
                    _ => {}
                }
            }
        });

        Ok(Self {
            daemon,
            registered_fullname,
            seen,
            _browse_handle: handle,
        })
    }

    pub fn snapshot(&self, max_age: Duration) -> Vec<DeviceAnnouncement> {
        let now = Instant::now();
        let Ok(mut guard) = self.seen.lock() else {
            return Vec::new();
        };
        guard.retain(|_, (_, ts)| now.duration_since(*ts) <= max_age);
        guard.values().map(|(a, _)| a.clone()).collect()
    }
}

impl Drop for LanBeacon {
    fn drop(&mut self) {
        if let Some(ref name) = self.registered_fullname {
            let _ = self.daemon.unregister(name);
        }
        if let Ok(rx) = self.daemon.shutdown() {
            let _ = rx.recv_timeout(Duration::from_millis(150));
        }
    }
}

/// One-shot quick LAN mDNS scan (useful during initial device list fetch when no long-lived beacon is active).
pub fn scan_lan_once(keys: &WorkspaceKeys, wait: Duration) -> Vec<DeviceAnnouncement> {
    let Ok(beacon) = LanBeacon::start(keys, None) else {
        return Vec::new();
    };
    std::thread::sleep(wait);
    beacon.snapshot(Duration::from_secs(30))
}

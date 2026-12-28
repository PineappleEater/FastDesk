//! Background route-latency monitor.
//!
//! For each online peer the desktop keeps one long-lived tunnel connection that is authenticated
//! but otherwise idle (the "probe"). iroh keeps the relay path open on it and adds a direct path
//! as soon as hole punching succeeds; [`crate::tunnel::PATH_KEEPALIVE_INTERVAL`] refreshes every
//! path's own RTT once per second. Reading [`iroh::endpoint::Connection::paths`] on each tick
//! therefore gives live latency for both the direct and the relay route without new handshakes.
//!
//! The probe is also what makes a pinned direct route usable: the NAT mappings it holds open let
//! later connections to the same peer (Core sessions) select the direct path almost immediately,
//! and tunnel sessions can take the already-punched connection outright
//! ([`P2pRuntime::take_path_probe`]).

use crate::tunnel::{
    best_direct_path, inspect_connection_path, relay_path, sample_connection_paths,
    sidecar_health_over, PathSample, PrewarmedTunnel, TunnelDialMode, TunnelPathStatus,
};
use crate::P2pRuntime;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;

/// At most this many peers get a probe connection at a time.
pub const MAX_PROBED_PEERS: usize = 8;
/// Hole punching normally finishes within a few seconds. After this long with only the relay
/// path open, the direct route is reported as not punched instead of still trying.
pub const PUNCH_GRACE: Duration = Duration::from_secs(10);

const PROBE_DIAL_TIMEOUT: Duration = Duration::from_secs(12);
/// After a session takes the probe, wait before dialing a replacement.
const REDIAL_AFTER_TAKE: Duration = Duration::from_secs(3);
/// After the probe connection drops (peer restarted, network change), redial quickly.
const REDIAL_AFTER_DROP: Duration = Duration::from_secs(2);
/// Reports older than this are not used to override catalog routes.
const REPORT_MAX_AGE: Duration = Duration::from_secs(5);

/// Monitor state held by [`P2pRuntime`].
#[derive(Default)]
pub struct PathMonitorState {
    slots: AsyncMutex<HashMap<String, ProbeSlot>>,
    reports: StdMutex<HashMap<String, PeerPathReport>>,
    active: AtomicBool,
}

struct ProbeSlot {
    probe: Option<PrewarmedTunnel>,
    dialing: bool,
    punched: bool,
    next_dial_at: Instant,
    failures: u32,
    /// When the current probe (or the session connection standing in for it) came up.
    up_since: Option<Instant>,
    last_error: Option<String>,
}

impl ProbeSlot {
    fn new(now: Instant) -> Self {
        Self {
            probe: None,
            dialing: false,
            punched: false,
            next_dial_at: now,
            failures: 0,
            up_since: None,
            last_error: None,
        }
    }
}

/// Probe connection state of one peer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeState {
    /// No connection yet (first dial or redial in progress).
    #[default]
    Connecting,
    /// A connection is up; `paths` lists its open paths.
    Up,
    /// The last dial failed; retrying with backoff.
    Failed,
}

/// Live path view of one peer.
#[derive(Debug, Clone, Default, Serialize)]
pub struct PeerPathReport {
    pub state: ProbeState,
    /// Open paths with their own RTTs (empty unless `state` is `Up`).
    pub paths: Vec<PathSample>,
    /// How long the connection has been up. Hole punching gets [`PUNCH_GRACE`].
    pub up_secs: u64,
    /// The paths come from a live tunnel session connection rather than the probe.
    pub from_session: bool,
    pub last_error: Option<String>,
    #[serde(skip)]
    pub sampled_at: Option<Instant>,
}

impl PeerPathReport {
    /// Best measured direct (non-relay) path.
    pub fn direct(&self) -> Option<&PathSample> {
        best_direct_path(&self.paths)
    }

    /// The relay path, if open.
    pub fn relay(&self) -> Option<&PathSample> {
        relay_path(&self.paths)
    }

    /// Hole punching has had [`PUNCH_GRACE`] and there is still no working direct path.
    pub fn punch_blocked(&self) -> bool {
        self.state == ProbeState::Up
            && self.direct().is_none()
            && self.up_secs >= PUNCH_GRACE.as_secs()
    }
}

fn redial_backoff(failures: u32) -> Duration {
    // 3 s, 6 s, 12 s, 24 s, then every 30 s.
    let secs = 3u64.saturating_mul(1u64 << failures.saturating_sub(1).min(4));
    Duration::from_secs(secs.min(30))
}

/// Add the measured direct paths of live session connections that `paths` does not list yet.
fn merge_session_direct_paths(
    paths: &mut Vec<PathSample>,
    sessions: &[iroh::endpoint::Connection],
) {
    for conn in sessions {
        for p in sample_connection_paths(conn) {
            if p.kind != "relay"
                && p.rtt_ms.is_some()
                && !paths.iter().any(|q| q.remote == p.remote)
            {
                paths.push(p);
            }
        }
    }
}

impl P2pRuntime {
    /// Run one monitor tick for `endpoint_ids` (call about once per second). Keeps one probe
    /// connection per listed peer, closes probes of peers no longer listed, and returns the
    /// current path view of every listed peer.
    ///
    /// `session_conns` are live session connections owned by the caller (e.g. Core sessions,
    /// keyed by peer endpoint ID). Their measured direct paths are merged into the view, so a
    /// session that already runs direct is never shown as "not punched".
    pub async fn path_monitor_tick(
        self: &Arc<Self>,
        endpoint_ids: &[String],
        session_conns: &[(String, iroh::endpoint::Connection)],
    ) -> HashMap<String, PeerPathReport> {
        self.path_monitor.active.store(true, Ordering::Relaxed);
        let mut wanted: Vec<String> = Vec::new();
        for raw in endpoint_ids {
            let ep = raw.trim();
            if ep.is_empty() || self.is_local_endpoint(ep) || wanted.iter().any(|w| w == ep) {
                continue;
            }
            wanted.push(ep.to_string());
            if wanted.len() >= MAX_PROBED_PEERS {
                break;
            }
        }

        // Live sessions to the same peers: tunnel bridges dialed direct-capable plus the caller's.
        let mut sessions: HashMap<String, Vec<iroh::endpoint::Connection>> = HashMap::new();
        {
            let guard = self.tunnels.lock().await;
            for (ep, b) in guard.iter() {
                if !b.is_closed() && b.dial_mode() != TunnelDialMode::RelayOnly {
                    sessions.entry(ep.clone()).or_default().push(b.conn.clone());
                }
            }
        }
        for (ep, conn) in session_conns {
            if conn.close_reason().is_none() {
                sessions
                    .entry(ep.trim().to_string())
                    .or_default()
                    .push(conn.clone());
            }
        }

        let now = Instant::now();
        let mut out = HashMap::new();
        let mut to_dial = Vec::new();
        let mut to_punch = Vec::new();
        let mut closed_probes = Vec::new();
        {
            let mut slots = self.path_monitor.slots.lock().await;
            slots.retain(|ep, slot| {
                let keep = wanted.contains(ep);
                if !keep {
                    closed_probes.extend(slot.probe.take());
                }
                keep
            });
            for ep in &wanted {
                let slot = slots
                    .entry(ep.clone())
                    .or_insert_with(|| ProbeSlot::new(now));
                if slot
                    .probe
                    .as_ref()
                    .is_some_and(|p| p.conn.close_reason().is_some())
                {
                    closed_probes.extend(slot.probe.take());
                    slot.up_since = None;
                    slot.punched = false;
                    slot.next_dial_at = now + REDIAL_AFTER_DROP;
                }
                let live = sessions.get(ep).map(Vec::as_slice).unwrap_or(&[]);
                // When a live session is active to this peer, close our separate idle probe
                // connection so it cannot duplicate paths inside iroh's RemoteStateActor or
                // compete with the active session's PathChoice decisions.
                if !live.is_empty() && slot.probe.is_some() {
                    closed_probes.extend(slot.probe.take());
                    slot.punched = false;
                    slot.next_dial_at = now + REDIAL_AFTER_TAKE;
                }
                let report = if let Some((first, rest)) = live.split_first() {
                    let since = *slot.up_since.get_or_insert(now);
                    let mut paths = sample_connection_paths(first);
                    merge_session_direct_paths(&mut paths, rest);
                    PeerPathReport {
                        state: ProbeState::Up,
                        paths,
                        up_secs: now.duration_since(since).as_secs(),
                        from_session: true,
                        last_error: None,
                        sampled_at: Some(now),
                    }
                } else if let Some(probe) = slot.probe.as_ref() {
                    let paths = sample_connection_paths(&probe.conn);
                    let up_secs = slot
                        .up_since
                        .map(|t| now.duration_since(t).as_secs())
                        .unwrap_or(0);
                    let rep = PeerPathReport {
                        state: ProbeState::Up,
                        paths,
                        up_secs,
                        from_session: false,
                        last_error: None,
                        sampled_at: Some(now),
                    };
                    if rep.direct().is_none() && up_secs >= 2 && !slot.punched {
                        slot.punched = true;
                        to_punch.push(ep.clone());
                    }
                    rep
                } else {
                    slot.up_since = None;
                    slot.punched = false;
                    if !slot.dialing && now >= slot.next_dial_at {
                        slot.dialing = true;
                        to_dial.push(ep.clone());
                    }
                    PeerPathReport {
                        state: if slot.failures > 0 && !slot.dialing {
                            ProbeState::Failed
                        } else {
                            ProbeState::Connecting
                        },
                        paths: Vec::new(),
                        up_secs: 0,
                        from_session: false,
                        last_error: slot.last_error.clone(),
                        sampled_at: Some(now),
                    }
                };
                out.insert(ep.clone(), report);
            }
        }
        drop(closed_probes);

        for ep in to_dial {
            let rt = Arc::clone(self);
            tokio::spawn(async move {
                rt.dial_path_probe(ep).await;
            });
        }
        for ep in to_punch {
            let rt = Arc::clone(self);
            tokio::spawn(async move {
                rt.punch_path_probe(ep).await;
            });
        }

        if let Ok(mut reports) = self.path_monitor.reports.lock() {
            *reports = out.clone();
        }
        out
    }

    async fn punch_path_probe(self: Arc<Self>, ep: String) {
        let Some(keys) = self.workspace_keys().await else {
            return;
        };
        let (direct_addrs, relay_url, _) = self.peer_dial_hints_full(&ep).await;
        let _ = self
            .node
            .attempt_birthday_punch(&ep, &direct_addrs, relay_url.as_deref(), &keys.auth_key)
            .await;
    }

    async fn dial_path_probe(self: Arc<Self>, ep: String) {
        let res = tokio::time::timeout(
            PROBE_DIAL_TIMEOUT,
            self.prewarm_tunnel_for_peer_via_relay(&ep, TunnelDialMode::Auto, None),
        )
        .await;
        let mut slots = self.path_monitor.slots.lock().await;
        let Some(slot) = slots.get_mut(&ep) else {
            return; // peer went away meanwhile; dropping the connection closes it
        };
        slot.dialing = false;
        let err = match res {
            Ok(Ok(pw)) => {
                if slot.probe.is_none() {
                    slot.probe = Some(pw);
                    slot.up_since = Some(Instant::now());
                    slot.punched = false;
                    slot.failures = 0;
                    slot.last_error = None;
                }
                return;
            }
            Ok(Err(e)) => e,
            Err(_) => "探测连接超时".to_string(),
        };
        slot.failures = slot.failures.saturating_add(1);
        slot.last_error = Some(err);
        slot.next_dial_at = Instant::now() + redial_backoff(slot.failures);
    }

    /// Close any idle probe or cached prewarm connection for `endpoint_id` once a live Core
    /// session takes over, preventing duplicate paths on the same peer inside `iroh::RemoteStateActor`.
    pub async fn suspend_path_probe(&self, endpoint_id: &str) {
        let ep_clean = endpoint_id.trim();
        let closed_probe = {
            let mut slots = self.path_monitor.slots.lock().await;
            slots.get_mut(ep_clean).and_then(|slot| {
                slot.punched = false;
                slot.next_dial_at = Instant::now() + REDIAL_AFTER_TAKE;
                slot.probe.take()
            })
        };
        drop(closed_probe);
        let closed_prewarm = self
            .prewarm_cache
            .lock()
            .await
            .remove(ep_clean)
            .map(|(pw, _)| pw);
        if let Some(pw) = closed_prewarm {
            pw.close();
        }
    }

    /// Hand the probe connection to a starting tunnel session. With `require_direct`, only a probe
    /// that currently sends over a direct path is handed out.
    pub async fn take_path_probe(
        &self,
        endpoint_id: &str,
        require_direct: bool,
    ) -> Option<PrewarmedTunnel> {
        let mut slots = self.path_monitor.slots.lock().await;
        let slot = slots.get_mut(endpoint_id.trim())?;
        let probe = slot.probe.as_mut()?;
        if probe.conn.close_reason().is_some() {
            slot.probe = None;
            slot.up_since = None;
            return None;
        }
        probe.status = inspect_connection_path(&probe.conn);
        if require_direct && probe.status.is_relay {
            return None;
        }
        slot.up_since = None;
        slot.next_dial_at = Instant::now() + REDIAL_AFTER_TAKE;
        slot.probe.take()
    }

    /// Keep a freshly dialed connection that landed on the relay as the peer's probe instead of
    /// closing it, so hole punching continues in the background. Returns the connection back when
    /// the monitor is not running or already has a probe for this peer.
    pub async fn adopt_path_probe(&self, pw: PrewarmedTunnel) -> Option<PrewarmedTunnel> {
        if !self.path_monitor.active.load(Ordering::Relaxed)
            || pw.dial_mode == TunnelDialMode::RelayOnly
            || pw.conn.close_reason().is_some()
        {
            return Some(pw);
        }
        let mut slots = self.path_monitor.slots.lock().await;
        match slots.get_mut(pw.host_endpoint_id.trim()) {
            Some(slot) if slot.probe.is_none() => {
                slot.probe = Some(pw);
                slot.up_since = Some(Instant::now());
                slot.failures = 0;
                slot.last_error = None;
                None
            }
            _ => Some(pw),
        }
    }

    /// Path view of a peer from the latest monitor tick, if recent.
    pub fn path_report(&self, endpoint_id: &str) -> Option<PeerPathReport> {
        let reports = self.path_monitor.reports.lock().ok()?;
        let report = reports.get(endpoint_id.trim())?;
        let fresh = report
            .sampled_at
            .is_some_and(|t| t.elapsed() < REPORT_MAX_AGE);
        fresh.then(|| report.clone())
    }

    /// Liveness through the peer's probe connection: a 1-RTT sidecar health check over it.
    /// Returns `None` when there is no probe or the check fails.
    pub(crate) async fn probe_liveness_via_monitor(
        &self,
        endpoint_id: &str,
        sidecar_port: u16,
    ) -> Option<TunnelPathStatus> {
        let conn = {
            let slots = self.path_monitor.slots.lock().await;
            let probe = slots.get(endpoint_id.trim())?.probe.as_ref()?;
            if probe.conn.close_reason().is_some() {
                return None;
            }
            probe.conn.clone()
        };
        if sidecar_health_over(&conn, sidecar_port, Duration::from_millis(1200)).await {
            Some(inspect_connection_path(&conn))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tunnel::PathSample;

    fn sample(kind: &'static str, rtt: Option<u32>, selected: bool) -> PathSample {
        PathSample {
            kind,
            rtt_ms: rtt,
            remote: None,
            selected,
        }
    }

    #[test]
    fn redial_backoff_grows_and_caps() {
        assert_eq!(redial_backoff(1), Duration::from_secs(3));
        assert_eq!(redial_backoff(2), Duration::from_secs(6));
        assert_eq!(redial_backoff(3), Duration::from_secs(12));
        assert_eq!(redial_backoff(4), Duration::from_secs(24));
        assert_eq!(redial_backoff(5), Duration::from_secs(30));
        assert_eq!(redial_backoff(40), Duration::from_secs(30));
    }

    #[test]
    fn report_prefers_selected_measured_direct_path() {
        let report = PeerPathReport {
            state: ProbeState::Up,
            paths: vec![
                sample("relay", Some(40), false),
                sample("tailscale", Some(30), false),
                sample("direct", Some(35), true),
                sample("direct", None, false),
            ],
            up_secs: 3,
            ..Default::default()
        };
        let d = report.direct().expect("direct path");
        assert_eq!((d.kind, d.rtt_ms), ("direct", Some(35)));
        assert_eq!(report.relay().and_then(|r| r.rtt_ms), Some(40));
        assert!(!report.punch_blocked());
    }

    #[test]
    fn unmeasured_direct_path_does_not_count() {
        let mut report = PeerPathReport {
            state: ProbeState::Up,
            paths: vec![
                sample("relay", Some(48), true),
                sample("direct", None, false),
            ],
            up_secs: 2,
            ..Default::default()
        };
        assert!(report.direct().is_none());
        assert!(
            !report.punch_blocked(),
            "still within the punch grace period"
        );
        report.up_secs = PUNCH_GRACE.as_secs();
        assert!(report.punch_blocked());
    }
}

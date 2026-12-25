//! Which way a connection takes to the computer.
//!
//! iroh leaves the relay for a direct path as soon as one opens, however bad it is, and never goes
//! back. Between two countries such a path can lose half of all packets. So a relay connection and
//! a direct one live on separate endpoints here, and a direct path has to prove itself before it
//! carries the picture.

use crate::tunnel::parse_relay_url;
use iroh::{
    endpoint::{presets, Connection, QuicTransportConfig},
    Endpoint, EndpointAddr, EndpointId, RelayConfig, RelayMap, RelayMode, RelayUrl, SecretKey,
    TransportAddr,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    str::FromStr,
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, Instant},
};

/// What the user asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Line {
    /// The better one of the relay and a direct path.
    #[default]
    Auto,
    Direct,
    Tailscale,
    /// None is the relay of this device group.
    Relay(Option<String>),
}

impl Line {
    /// "auto", "direct", "tailscale", "relay" or "relay:<url>".
    pub fn parse(raw: &str) -> Self {
        let raw = raw.trim();
        match raw.split_once(':') {
            Some(("relay", url)) if !url.is_empty() => Self::Relay(Some(url.into())),
            _ => match raw {
                "direct" => Self::Direct,
                "tailscale" => Self::Tailscale,
                "relay" => Self::Relay(None),
                _ => Self::Auto,
            },
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::Auto => "auto".into(),
            Self::Direct => "direct".into(),
            Self::Tailscale => "tailscale".into(),
            Self::Relay(None) => "relay".into(),
            Self::Relay(Some(url)) => format!("relay:{url}"),
        }
    }
}

/// The state of the lines, for the app.
#[derive(Debug, Clone, Default, Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct LineStatus {
    pub chosen: String,
    /// A switch the user asked for is running.
    pub switching: bool,
    /// The line of the last switch that did not work. The connection stayed where it was.
    pub failed: String,
    pub relay_ms: Option<u32>,
    /// Empty, "trying", "good", "poor" or "none".
    pub direct: String,
    pub direct_ms: Option<u32>,
    pub direct_lost_percent: Option<u32>,
}

fn status_cell() -> &'static Mutex<LineStatus> {
    static STATUS: OnceLock<Mutex<LineStatus>> = OnceLock::new();
    STATUS.get_or_init(Default::default)
}

pub(crate) fn status() -> LineStatus {
    status_cell().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn update_status(change: impl FnOnce(&mut LineStatus)) {
    change(&mut status_cell().lock().unwrap_or_else(|e| e.into_inner()));
}

/// How to reach one computer.
#[derive(Clone)]
pub(crate) struct Target {
    pub id: EndpointId,
    pub direct: Vec<SocketAddr>,
    pub relay: Option<RelayUrl>,
    pub invite: Option<String>,
    pub identity: [u8; 32],
}

impl Target {
    pub fn new(
        id: &str,
        direct: &[String],
        relay: Option<&str>,
        invite: Option<&str>,
        identity: Option<[u8; 32]>,
    ) -> Result<Self, String> {
        let text = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let relay = match text(relay) {
            Some(url) => parse_relay_url(&url)?,
            None if crate::addrs_are_loopback_only(direct) => None,
            None => parse_relay_url(crate::DEFAULT_PUBLIC_RELAY_URL)?,
        };
        Ok(Self {
            id: EndpointId::from_str(id.trim()).map_err(|e| format!("invalid peer endpoint_id: {e}"))?,
            direct: direct.iter().filter_map(|a| a.trim().parse().ok()).filter(|a: &SocketAddr| a.port() != 0).collect(),
            relay,
            invite: text(invite),
            identity: identity.or_else(crate::device_group::identity_bytes).unwrap_or_else(rand::random),
        })
    }

    fn at(&self, direct: &[SocketAddr], relay: bool) -> EndpointAddr {
        let relay = self.relay.iter().filter(|_| relay).cloned().map(TransportAddr::Relay);
        EndpointAddr::from_parts(self.id, direct.iter().copied().map(TransportAddr::Ip).chain(relay))
    }

    fn tailscale(&self) -> Vec<SocketAddr> {
        self.direct.iter().copied().filter(|a| is_tailscale(a.ip())).collect()
    }
}

/// 100.64.0.0/10 and fd7a:115c:a1e0::/48.
pub(crate) fn is_tailscale(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64,
        IpAddr::V6(v6) => v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

/// An endpoint that can only use the relay, or only direct paths. It closes with its last user.
pub(crate) struct Road {
    pub endpoint: Endpoint,
    pub direct: bool,
    made: Instant,
}

impl Drop for Road {
    fn drop(&mut self) {
        let endpoint = self.endpoint.clone();
        crate::shared_runtime().spawn(async move { endpoint.close().await });
    }
}

pub(crate) struct Route {
    pub road: Arc<Road>,
    pub conn: Connection,
}

fn transport() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        // Whatever fits here can queue up on a slow relay before the host notices, and
        // adds to the delay. 192 KiB still carries 15 Mbps over a 100 ms round trip.
        .stream_receive_window((192 * 1024u32).into())
        .receive_window((1024 * 1024u32).into())
        .send_window(16 * 1024 * 1024)
        .datagram_receive_buffer_size(Some(4 * 1024 * 1024))
        .datagram_send_buffer_size(2 * 1024 * 1024)
        .max_concurrent_uni_streams(512u32.into())
        .default_path_keep_alive_interval(Duration::from_secs(4))
        .build()
}

fn through_relay(target: &Target) -> Result<RelayMode, String> {
    let url = target.relay.clone().ok_or("no relay is set")?;
    let mut config = RelayConfig::new(url, None);
    if let Some(code) = &target.invite {
        config = config.with_auth_token(code.clone());
    }
    Ok(RelayMode::Custom(RelayMap::from(config)))
}

type CurrentRelay = Option<(String, [u8; 32], Weak<Road>)>;

fn current_relay() -> &'static tokio::sync::Mutex<CurrentRelay> {
    static CURRENT: OnceLock<tokio::sync::Mutex<CurrentRelay>> = OnceLock::new();
    CURRENT.get_or_init(Default::default)
}

/// A relay only delivers to the newest connection of an identity. Everything this device does over
/// a relay therefore shares one endpoint, or the picture would stop while a file list loads.
///
/// `fresh` avoids an endpoint from before the app slept or changed networks.
async fn relay_road(target: &Target, fresh: bool) -> Result<Arc<Road>, String> {
    const YOUNG: Duration = Duration::from_secs(10);
    let url = target.relay.as_ref().map(ToString::to_string).unwrap_or_default();
    let mut current = current_relay().lock().await;
    if let Some((known, identity, road)) = current.as_ref() {
        let usable = road.upgrade().filter(|r| !r.endpoint.is_closed() && (!fresh || r.made.elapsed() < YOUNG));
        if let Some(road) = usable.filter(|_| *known == url && *identity == target.identity) {
            return Ok(road);
        }
    }
    let endpoint = Endpoint::builder(presets::Minimal)
        .transport_config(transport())
        .secret_key(SecretKey::from_bytes(&target.identity))
        .clear_ip_transports()
        .relay_mode(through_relay(target)?)
        .bind()
        .await
        .map_err(|e| format!("iroh core endpoint bind failed: {e}"))?;
    let road = Arc::new(Road { endpoint, direct: false, made: Instant::now() });
    *current = Some((url, target.identity, Arc::downgrade(&road)));
    drop(current);
    let _ = tokio::time::timeout(Duration::from_secs(3), road.endpoint.online()).await;
    Ok(road)
}

/// Whether other traffic should move to a newer relay endpoint of this device.
pub(crate) async fn replaced(road: &Arc<Road>) -> bool {
    let current = current_relay().lock().await;
    let newest = current.as_ref().and_then(|(_, _, road)| road.upgrade());
    !road.direct && newest.is_some_and(|newest| !Arc::ptr_eq(&newest, road))
}

/// Without a relay, so it never competes with the relay endpoint for the identity.
async fn direct_road(target: &Target, ports: (u16, u16)) -> Result<Arc<Road>, String> {
    let endpoint = bind_ip(
        Endpoint::builder(presets::Minimal)
            .transport_config(transport())
            .secret_key(SecretKey::from_bytes(&target.identity))
            .relay_mode(RelayMode::Disabled),
        ports,
    )
    .await?;
    Ok(Arc::new(Road { endpoint, direct: true, made: Instant::now() }))
}

async fn bind_ip(builder: iroh::endpoint::Builder, (v4, v6): (u16, u16)) -> Result<Endpoint, String> {
    let optional = iroh::endpoint::BindOpts::default().set_is_required(false);
    builder
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::UNSPECIFIED, v4))
        .and_then(|b| b.bind_addr_with_opts((Ipv6Addr::UNSPECIFIED, v6), optional))
        .map_err(|e| format!("iroh core endpoint bind failed: {e}"))?
        .bind()
        .await
        .map_err(|e| format!("iroh core endpoint bind failed: {e}"))
}

async fn dial(endpoint: &Endpoint, addr: EndpointAddr, alpn: &[u8], patience: Duration) -> Result<Connection, String> {
    match tokio::time::timeout(patience, endpoint.connect(addr, alpn)).await {
        Ok(Ok(conn)) => Ok(conn),
        Ok(Err(e)) => Err(format!("connect failed: {e}")),
        Err(_) => Err("connect timed out".into()),
    }
}

pub(crate) async fn via_relay(target: &Target, alpn: &[u8], fresh: bool) -> Result<Route, String> {
    let road = relay_road(target, fresh).await?;
    let conn = dial(&road.endpoint, target.at(&[], true), alpn, Duration::from_secs(10)).await?;
    Ok(Route { road, conn })
}

/// One more connection over the same road.
pub(crate) async fn again(road: &Arc<Road>, target: &Target, alpn: &[u8]) -> Result<Route, String> {
    let known: Vec<SocketAddr> = if road.direct { target.direct.clone() } else { Vec::new() };
    let conn = dial(&road.endpoint, target.at(&known, !road.direct), alpn, Duration::from_secs(4)).await?;
    Ok(Route { road: Arc::clone(road), conn })
}

async fn via_ip(target: &Target, to: &[SocketAddr], ports: (u16, u16), alpn: &[u8], patience: Duration) -> Result<Route, String> {
    if to.is_empty() {
        return Err("no address to connect to".into());
    }
    let road = direct_road(target, ports).await?;
    let conn = dial(&road.endpoint, target.at(to, false), alpn, patience).await?;
    Ok(Route { road, conn })
}

/// Opens the line. `fresh` is for a new session, as opposed to more traffic beside a running one.
pub(crate) async fn reach(target: &Target, line: &Line, alpn: &[u8], fresh: bool) -> Result<Route, String> {
    match line {
        Line::Relay(url) => {
            let mut target = target.clone();
            if let Some(url) = url {
                target.relay = parse_relay_url(url)?;
            }
            via_relay(&target, alpn, fresh).await
        }
        Line::Tailscale => via_ip(target, &target.tailscale(), (0, 0), alpn, Duration::from_secs(6)).await,
        Line::Direct => match via_ip(target, &target.direct, (0, 0), alpn, Duration::from_millis(1500)).await {
            Ok(route) => Ok(route),
            Err(_) => {
                let found = punch(target, alpn).await;
                report(found.as_ref().ok().map(|(_, trial)| (*trial, trial.beats(None))));
                Ok(found?.0)
            }
        },
        Line::Auto => first_of_both(target, alpn, fresh).await,
    }
}

/// The relay normally answers first. A computer nearby answers sooner still.
async fn first_of_both(target: &Target, alpn: &[u8], fresh: bool) -> Result<Route, String> {
    if target.relay.is_none() {
        return via_ip(target, &target.direct, (0, 0), alpn, Duration::from_secs(10)).await;
    }
    let relay = via_relay(target, alpn, fresh);
    let direct = via_ip(target, &target.direct, (0, 0), alpn, Duration::from_secs(4));
    tokio::pin!(relay, direct);
    let mut far = None;
    let mut direct_done = false;
    loop {
        tokio::select! {
            found = &mut direct, if !direct_done => {
                direct_done = true;
                match found {
                    Ok(route) if is_near(&route.conn) => return Ok(route),
                    Ok(route) => far = Some(route),
                    Err(_) => {}
                }
            }
            found = &mut relay => {
                let Err(error) = found else { return found };
                if !direct_done {
                    far = direct.await.ok();
                }
                return far.ok_or(error);
            }
        }
    }
}

const NEAR: Duration = Duration::from_millis(25);

/// The same room or building. Nothing beats that, so there is no need to try it out.
fn is_near(conn: &Connection) -> bool {
    conn.paths().iter().any(|p| p.is_ip() && p.is_selected() && (Duration::from_nanos(1)..=NEAR).contains(&p.rtt()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Trial {
    pub rtt_ms: u32,
    pub lost_percent: u32,
}

impl Trial {
    /// Whether the picture is better off here than on a relay with this round trip.
    pub fn beats(&self, relay_ms: Option<u32>) -> bool {
        self.lost_percent <= 3 && relay_ms.is_none_or(|relay| self.rtt_ms <= 25 || self.rtt_ms + 10 <= relay)
    }
}

/// Sends about half a megabit within a second and looks at what arrives.
async fn try_out(conn: &Connection) -> Option<Trial> {
    let read = |id| {
        conn.paths().iter().find(|p| p.is_ip() && id == Some(p.id())).map(|p| p.stats())
    };
    let id = conn.paths().iter().find(|p| p.is_ip() && p.is_selected()).map(|p| p.id());
    let before = read(id)?;
    let size = conn.max_datagram_size().unwrap_or(1000).min(1000);
    for _ in 0..60 {
        conn.send_datagram(vec![0u8; size].into()).ok()?;
        tokio::time::sleep(Duration::from_millis(16)).await;
    }
    tokio::time::sleep((read(id)?.rtt * 2).clamp(Duration::from_millis(150), Duration::from_millis(900))).await;
    let after = read(id)?;
    let sent = after.sent_packets.saturating_sub(before.sent_packets).max(1);
    let lost = after.lost_packets.saturating_sub(before.lost_packets);
    Some(Trial { rtt_ms: after.rtt.as_millis().max(1) as u32, lost_percent: (lost * 100 / sent) as u32 })
}

/// Opens a path through the routers on both sides and tries it out.
///
/// The relay has to introduce the two computers, but gives the identity of this device to its
/// newest connection only. So a stranger does the work, which leaves the running session alone.
/// The real connection then takes over its port, which the routers already let through.
async fn punch(target: &Target, alpn: &[u8]) -> Result<(Route, Trial), String> {
    let stranger = Endpoint::builder(presets::Minimal).transport_config(transport()).relay_mode(through_relay(target)?);
    let stranger = bind_ip(stranger, (0, 0)).await?;
    let opened = async {
        let _ = tokio::time::timeout(Duration::from_secs(3), stranger.online()).await;
        let addr = target.at(&target.direct, true);
        let conn = dial(&stranger, addr, crate::core_client::CORE_ALPN, Duration::from_secs(6)).await?;
        // The host waits six seconds for a hello.
        let direct = async {
            loop {
                let to = conn.paths().iter().find(|p| p.is_ip() && p.is_selected()).map(|p| p.remote_addr().clone());
                if let Some(TransportAddr::Ip(to)) = to {
                    return to;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        let to = tokio::time::timeout(Duration::from_millis(4500), direct).await.map_err(|_| "no direct path")?;
        let trial = try_out(&conn).await.ok_or("no direct path")?;
        conn.close(0u32.into(), b"done");
        Ok::<_, String>((to, trial))
    }
    .await;
    let port = |v6: bool| stranger.bound_sockets().iter().find(|a| a.is_ipv6() == v6).map_or(0, SocketAddr::port);
    let ports = (port(false), port(true));
    let _ = tokio::time::timeout(Duration::from_secs(1), stranger.close()).await;
    drop(stranger);
    let (to, trial) = opened?;
    let route = via_ip(target, &[to], ports, alpn, Duration::from_secs(3)).await?;
    Ok((route, trial))
}

/// Shows the app what a direct path is worth. None if there is no way through.
fn report(verdict: Option<(Trial, bool)>) {
    update_status(|s| {
        (s.direct, s.direct_ms, s.direct_lost_percent) = match verdict {
            Some((trial, good)) => (if good { "good" } else { "poor" }.into(), Some(trial.rtt_ms), Some(trial.lost_percent)),
            None => ("none".into(), None, None),
        };
    });
}

/// Says that a direct path is being tried, for as long as that is true.
struct Trying;

impl Trying {
    fn start() -> Self {
        update_status(|s| s.direct = "trying".into());
        Self
    }
}

impl Drop for Trying {
    fn drop(&mut self) {
        update_status(|s| {
            if s.direct == "trying" {
                s.direct.clear();
            }
        });
    }
}

/// Looks for a direct path that is better than the relay, beside a running session.
pub(crate) async fn scout(target: &Target, alpn: &[u8], relay_ms: Option<u32>) -> Result<Route, String> {
    let _trying = Trying::start();
    // Some computers can be reached without any introduction: at home, or on a public address.
    let open = async {
        let route = via_ip(target, &target.direct, (0, 0), alpn, Duration::from_secs(2)).await?;
        let trial = try_out(&route.conn).await.ok_or("no direct path")?;
        Ok::<_, String>((route, trial))
    };
    let found = match open.await {
        Ok(found) => Ok(found),
        Err(_) => punch(target, alpn).await,
    };
    report(found.as_ref().ok().map(|(_, trial)| (*trial, trial.beats(relay_ms))));
    let (route, trial) = found?;
    if trial.beats(relay_ms) {
        return Ok(route);
    }
    route.conn.close(0u32.into(), b"not_needed");
    Err(format!("direct path loses {} %, {} ms", trial.lost_percent, trial.rtt_ms))
}

/// How long to leave direct paths to a computer alone after one was no good.
#[derive(Default)]
pub(crate) struct Rests(HashMap<String, (Instant, Duration)>);

impl Rests {
    const FIRST: Duration = Duration::from_secs(60);
    const LONGEST: Duration = Duration::from_secs(30 * 60);

    pub fn add(&mut self, place: &str, now: Instant) {
        let next = self.0.get(place).map_or(Self::FIRST, |(_, last)| (*last * 3).min(Self::LONGEST));
        self.0.insert(place.into(), (now + next, next));
    }

    pub fn is_over(&self, place: &str, now: Instant) -> bool {
        self.0.get(place).is_none_or(|(until, _)| now >= *until)
    }

    pub fn forget(&mut self, place: &str) {
        self.0.remove(place);
    }
}

pub(crate) fn rests() -> &'static Mutex<Rests> {
    static RESTS: OnceLock<Mutex<Rests>> = OnceLock::new();
    RESTS.get_or_init(Default::default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_keeps_its_name() {
        for name in ["auto", "direct", "tailscale", "relay", "relay:http://192.0.2.1:3340"] {
            assert_eq!(Line::parse(name).name(), name);
        }
        for name in ["", "relay:", "something else"] {
            assert_ne!(Line::parse(name), Line::Direct);
        }
        assert_eq!(Line::parse(" "), Line::Auto);
    }

    #[test]
    fn a_direct_path_has_to_be_better_than_the_relay() {
        let trial = |rtt_ms, lost_percent| Trial { rtt_ms, lost_percent };
        // Measured between two cities: half the delay of the relay, and unusable.
        assert!(!trial(40, 70).beats(Some(90)));
        assert!(!trial(68, 41).beats(Some(90)));
        assert!(trial(40, 0).beats(Some(90)));
        assert!(trial(40, 3).beats(Some(90)));
        // Not worth the switch.
        assert!(!trial(85, 0).beats(Some(90)));
        assert!(!trial(180, 0).beats(Some(90)));
        // At home the relay may be near as well.
        assert!(trial(5, 0).beats(Some(12)));
        assert!(!trial(5, 20).beats(Some(12)));
        assert!(trial(180, 0).beats(None));
    }

    #[test]
    fn a_bad_direct_path_is_tried_less_and_less_often() {
        let (mut rests, now) = (Rests::default(), Instant::now());
        assert!(rests.is_over("a", now));
        let mut waits = Vec::new();
        for _ in 0..6 {
            rests.add("a", now);
            waits.push(rests.0["a"].1.as_secs());
        }
        assert_eq!(waits, [60, 180, 540, 1620, 1800, 1800]);
        assert!(!rests.is_over("a", now + Duration::from_secs(1799)));
        assert!(rests.is_over("a", now + Duration::from_secs(1800)));
        assert!(rests.is_over("b", now));
        rests.forget("a");
        assert!(rests.is_over("a", now));
    }

    #[test]
    fn a_look_that_is_cut_short_is_over() {
        drop(Trying::start());
        assert_eq!(status().direct, "");
        let trying = Trying::start();
        assert_eq!(status().direct, "trying");
        report(Some((Trial { rtt_ms: 68, lost_percent: 41 }, false)));
        drop(trying);
        assert_eq!((status().direct.as_str(), status().direct_ms, status().direct_lost_percent), ("poor", Some(68), Some(41)));
    }

    #[test]
    fn tailscale_addresses_are_told_apart() {
        let target = Target::new(
            &SecretKey::from_bytes(&[7; 32]).public().to_string(),
            &["192.168.1.4:1".into(), "100.80.1.2:2".into(), "100.128.0.1:3".into(), "[fd7a:115c:a1e0::5]:4".into(), "bad".into()],
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(target.tailscale().iter().map(SocketAddr::port).collect::<Vec<_>>(), [2, 4]);
        assert_eq!(target.direct.len(), 4);
        assert!(target.relay.is_some());
    }
}

//! The device's end: registers with the relay, stays registered, and carries packets.

use crate::{leg::Leg, wire};
use iroh_base::{PublicKey, SecretKey};
use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::{
    net::UdpSocket,
    sync::{mpsc, oneshot, watch, Notify},
};

/// How often to ask for a sign of life while packets flow, and otherwise. Routers forget a quiet
/// UDP port after 30 seconds at the earliest.
const PING_BUSY: Duration = Duration::from_millis(500);
const PING_IDLE: Duration = Duration::from_secs(15);
const PING_AGAIN: Duration = Duration::from_secs(1);
const BUSY: Duration = Duration::from_secs(3);
/// Pings without any answer after which the registration starts over, from a new port.
const LOST: u32 = 6;
/// So much of a round trip is spent in a queue, and for so long that counts.
const QUEUED: Duration = Duration::from_millis(40);
const CROWDED: Duration = Duration::from_millis(1500);
/// Waits between tries to register.
const TRIES: [u64; 6] = [200, 250, 350, 500, 800, 1200];
/// After that many tries failed: a rest that grows.
const REST: Duration = Duration::from_secs(30);
const LONGEST_REST: Duration = Duration::from_secs(600);

/// Opens a UDP socket that can reach this address.
pub type Bind = Arc<dyn Fn(SocketAddr) -> io::Result<std::net::UdpSocket> + Send + Sync>;

#[derive(Clone)]
pub struct Config {
    /// Tells this relay from others, normally by its URL.
    pub name: String,
    pub host: String,
    pub port: u16,
    pub key: SecretKey,
    pub invite: Option<String>,
    /// Others can find this device. Of several with the same key, they find the newest one.
    pub listed: bool,
    /// None leaves the choice to the system.
    pub bind: Option<Bind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Trying,
    Ready,
    /// No answer. The relay may be an older one, or something blocks UDP on the way.
    Unreachable,
    /// The relay does not accept the invite code.
    Refused,
}

/// For the log.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub rtt_ms: Option<u32>,
    /// Shares of packets lost on the way to the relay and from it, before repair.
    pub lost_out: f64,
    pub lost_in: f64,
    pub recovered: u64,
    pub given_up: u64,
}

struct Live {
    leg: Leg,
    socket: Arc<UdpSocket>,
    used: Instant,
    pinged: Instant,
    unanswered: u32,
    rtt: Option<Duration>,
    best_rtt: Duration,
    crowded_until: Option<Instant>,
}

impl Live {
    fn new(tag: u32, socket: Arc<UdpSocket>, rtt: Duration) -> Self {
        let now = Instant::now();
        Self {
            leg: Leg::new(tag),
            socket,
            used: now,
            pinged: now,
            unanswered: 0,
            rtt: Some(rtt),
            best_rtt: rtt,
            crowded_until: None,
        }
    }

    /// A round trip that takes much longer than it could means full queues.
    fn answered(&mut self, rtt: Duration, now: Instant) {
        self.rtt = Some(rtt);
        self.best_rtt = self.best_rtt.min(rtt);
        if rtt > self.best_rtt + (self.best_rtt / 2).max(QUEUED) {
            self.crowded_until = Some(now + CROWDED);
        }
        self.leg.set_crowded(self.is_crowded(now));
    }

    fn is_crowded(&self, now: Instant) -> bool {
        self.crowded_until.is_some_and(|until| now < until)
    }

    fn ping_at(&self, now: Instant) -> Instant {
        let busy = now.duration_since(self.used) < BUSY;
        self.pinged
            + match self.unanswered {
                _ if busy => PING_BUSY,
                0 => PING_IDLE,
                _ => PING_AGAIN,
            }
    }
}

type Incoming = mpsc::Sender<(u64, Vec<u8>)>;

struct Shared {
    config: Config,
    instance: [u8; 16],
    born: Instant,
    live: Mutex<Option<Live>>,
    incoming: Mutex<Option<Incoming>>,
    finds: Mutex<Vec<([u8; 32], oneshot::Sender<Option<u64>>)>>,
    status: watch::Sender<Status>,
    /// The first packet of a burst went out.
    wake: Notify,
    hurry: Notify,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "UdpRelay({}:{})", self.config.host, self.config.port)
    }
}

/// A place at a relay. Dropping it gives the place up.
#[derive(Debug)]
pub struct UdpRelay {
    shared: Arc<Shared>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for UdpRelay {
    fn drop(&mut self) {
        self.task.abort();
        if let Some(live) = self.shared.lock().take() {
            let _ = live.socket.try_send(&wire::tagged(wire::BYE, live.leg.tag(), &[]));
        }
    }
}

impl UdpRelay {
    /// Has to run inside a tokio runtime.
    pub fn start(config: Config) -> Self {
        let shared = Arc::new(Shared {
            config,
            instance: rand::random(),
            born: Instant::now(),
            live: Mutex::new(None),
            incoming: Mutex::new(None),
            finds: Mutex::new(Vec::new()),
            status: watch::channel(Status::Trying).0,
            wake: Notify::new(),
            hurry: Notify::new(),
        });
        let task = tokio::spawn(Arc::clone(&shared).run());
        Self { shared, task }
    }

    pub fn name(&self) -> &str {
        &self.shared.config.name
    }

    pub fn status(&self) -> Status {
        *self.shared.status.borrow()
    }

    /// Waits until it is known whether the relay can be used.
    pub async fn ready(&self) -> bool {
        let mut status = self.shared.status.subscribe();
        let known = status.wait_for(|s| *s != Status::Trying).await;
        known.is_ok_and(|s| *s == Status::Ready)
    }

    /// Registers again at once, for example after the network changed.
    pub fn hurry(&self) {
        if self.status() != Status::Trying {
            self.shared.status.send_replace(Status::Trying);
            self.shared.hurry.notify_one();
        }
    }

    /// The number of a device at the same relay. None if it is not there.
    pub async fn find(&self, id: &PublicKey) -> Result<Option<u64>, &'static str> {
        let (tell, mut told) = oneshot::channel();
        self.shared.finds.lock().unwrap_or_else(|e| e.into_inner()).push((*id.as_bytes(), tell));
        for _ in 0..8 {
            {
                let live = self.shared.lock();
                let live = live.as_ref().ok_or("not registered")?;
                let _ = live.socket.try_send(&wire::tagged(wire::FIND, live.leg.tag(), &[id.as_bytes()]));
            }
            if let Ok(found) = tokio::time::timeout(Duration::from_millis(200), &mut told).await {
                return found.map_err(|_| "cancelled");
            }
        }
        Err("no answer")
    }

    pub fn stats(&self) -> Stats {
        self.shared.lock().as_ref().map_or_else(Stats::default, |live| Stats {
            rtt_ms: live.rtt.map(|rtt| rtt.as_millis() as u32),
            lost_out: live.leg.lost_out,
            lost_in: live.leg.lost_in,
            recovered: live.leg.recovered(),
            given_up: live.leg.given_up(),
        })
    }

    pub fn send(&self, peer: u64, payload: &[u8]) {
        self.shared.send(peer, payload);
    }

    /// The packets that arrive from now on, with the number of their sender.
    pub fn incoming(&self) -> mpsc::Receiver<(u64, Vec<u8>)> {
        self.shared.incoming()
    }
}

enum End {
    /// Register again.
    Again,
    Refused,
    Silent,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Option<Live>> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn incoming(&self) -> mpsc::Receiver<(u64, Vec<u8>)> {
        let (send, receive) = mpsc::channel(4096);
        *self.incoming.lock().unwrap_or_else(|e| e.into_inner()) = Some(send);
        receive
    }

    /// Like any UDP packet it may get lost, also when there is no relay right now.
    fn send(&self, peer: u64, payload: &[u8]) {
        let now = Instant::now();
        let mut live = self.lock();
        let Some(Live { leg, socket, used, .. }) = live.as_mut() else { return };
        let quiet = leg.deadline().is_none();
        *used = now;
        leg.send(peer, payload, now, &mut |p| drop(socket.try_send(p)));
        if quiet {
            self.wake.notify_one();
        }
    }

    async fn run(self: Arc<Self>) {
        let mut rest = REST;
        loop {
            let end = match self.register().await {
                Ok(live) => {
                    rest = REST;
                    let socket = Arc::clone(&live.socket);
                    *self.lock() = Some(live);
                    self.status.send_replace(Status::Ready);
                    self.carry(&socket).await;
                    self.status.send_replace(Status::Trying);
                    *self.lock() = None;
                    End::Again
                }
                Err(end) => end,
            };
            match end {
                End::Again => continue,
                End::Refused => self.status.send_replace(Status::Refused),
                End::Silent => self.status.send_replace(Status::Unreachable),
            };
            tokio::select! {
                _ = tokio::time::sleep(rest) => rest = (rest * 2).min(LONGEST_REST),
                _ = self.hurry.notified() => {
                    rest = REST;
                }
            }
        }
    }

    async fn register(&self) -> Result<Live, End> {
        let mut to = tokio::net::lookup_host((self.config.host.as_str(), self.config.port))
            .await
            .map_err(|_| End::Silent)?;
        let to = to.next().ok_or(End::Silent)?;
        let socket = Arc::new(self.open(to).map_err(|_| End::Silent)?);
        let attempt: u32 = rand::random();
        let id = self.config.key.public();
        let mut cookie = None;
        let mut buf = [0; wire::MAX_PACKET];
        // Two questions, each repeated until it is answered.
        for wait in TRIES.iter().chain(&TRIES[1..]).map(|ms| Duration::from_millis(*ms)) {
            let question = match cookie {
                None => wire::hello(&id),
                Some(cookie) => {
                    let Config { key, invite, listed, .. } = &self.config;
                    wire::Auth::new(key, self.instance, attempt, cookie, invite.as_deref(), *listed).encode(key)
                }
            };
            let asked = Instant::now();
            let answered = async {
                socket.send(&question).await?;
                loop {
                    let n = socket.recv(&mut buf).await?;
                    if let Some(new) = wire::parse_challenge(&buf[..n]).filter(|c| cookie != Some(*c)) {
                        cookie = Some(new);
                        return Ok(None);
                    }
                    if let Some((_, tag)) = wire::parse_accept(&buf[..n]).filter(|(a, _)| *a == attempt) {
                        return Ok(Some(Ok(tag)));
                    }
                    if wire::parse_refuse(&buf[..n]) == Some(attempt) {
                        return Ok(Some(Err(End::Refused)));
                    }
                }
            };
            match tokio::time::timeout(wait, answered).await {
                Ok(Ok(Some(answer))) => {
                    return answer.map(|tag| Live::new(tag, socket, asked.elapsed()));
                }
                Ok(Ok(None)) => {}
                // Nothing listens there.
                Ok(Err(e)) if refused(&e) => return Err(End::Silent),
                Ok(Err(_)) => tokio::time::sleep(wait).await,
                Err(_) => {}
            }
            // The question itself may be out of date, for example after a restart of the relay.
            if cookie.is_some() && wait > Duration::from_secs(1) {
                cookie = None;
            }
        }
        Err(End::Silent)
    }

    fn open(&self, to: SocketAddr) -> io::Result<UdpSocket> {
        let socket = match &self.config.bind {
            Some(bind) => bind(to)?,
            None => std::net::UdpSocket::bind(match to.ip() {
                IpAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
                IpAddr::V6(_) => SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)),
            })?,
        };
        roomy(&socket);
        socket.set_nonblocking(true)?;
        socket.connect(to)?;
        UdpSocket::from_std(socket)
    }

    /// Returns when the relay is gone.
    async fn carry(&self, socket: &UdpSocket) {
        let mut buf = [0; wire::MAX_PACKET];
        let timer = tokio::time::sleep(Duration::ZERO);
        tokio::pin!(timer);
        loop {
            let Some(next) = self.work(socket) else { return };
            timer.as_mut().reset(next.into());
            tokio::select! {
                got = socket.recv(&mut buf) => match got {
                    Ok(n) => {
                        let mut going = self.take(&buf[..n]);
                        for _ in 0..64 {
                            let Ok(n) = socket.try_recv(&mut buf) else { break };
                            going &= self.take(&buf[..n]);
                        }
                        if !going {
                            return;
                        }
                    }
                    // Says that an earlier packet was not wanted. The pings find out more.
                    Err(e) if refused(&e) => tokio::time::sleep(Duration::from_millis(20)).await,
                    Err(_) => return,
                },
                () = &mut timer => {}
                () = self.wake.notified() => {}
                () = self.hurry.notified() => return,
            }
        }
    }

    /// Does what is due and says when to come back. None if the relay does not answer any more.
    fn work(&self, socket: &UdpSocket) -> Option<Instant> {
        let now = Instant::now();
        let mut live = self.lock();
        let live = live.as_mut()?;
        live.leg.work(now, &mut |p| drop(socket.try_send(p)), &mut |peer, payload| self.deliver(peer, payload));
        if now >= live.ping_at(now) {
            if live.unanswered >= LOST {
                return None;
            }
            live.unanswered += 1;
            live.pinged = now;
            let stamp = (self.born.elapsed().as_millis() as u32).to_be_bytes();
            let report = live.leg.report();
            let crowded = [live.is_crowded(now).into()];
            let _ = socket.try_send(&wire::tagged(wire::PING, live.leg.tag(), &[&stamp, &crowded, &report]));
        }
        Some(live.ping_at(now).min(live.leg.deadline().unwrap_or(now + PING_IDLE)))
    }

    /// False if the relay forgot this device.
    fn take(&self, packet: &[u8]) -> bool {
        let now = Instant::now();
        let mut live = self.lock();
        let Some(live) = live.as_mut() else { return false };
        let Some((kind, _, rest)) = wire::split_tag(packet).filter(|(_, tag, _)| *tag == live.leg.tag()) else {
            return true;
        };
        live.unanswered = 0;
        match kind {
            wire::PACKET | wire::REPAIR => {
                live.used = now;
                live.leg.receive(kind, rest, now, &mut |peer, payload| self.deliver(peer, payload));
            }
            wire::PONG => {
                if let [a, b, c, d, report @ ..] = rest {
                    let ago = (self.born.elapsed().as_millis() as u32).wrapping_sub(u32::from_be_bytes([*a, *b, *c, *d]));
                    live.answered(Duration::from_millis(u64::from(ago)), now);
                    report.try_into().map(|r| live.leg.reported(r)).unwrap_or_default();
                }
            }
            wire::FOUND => {
                if let Some((id, link)) = rest.split_first_chunk::<32>() {
                    let link = <[u8; 8]>::try_from(link).map(u64::from_be_bytes).ok().filter(|l| *l != 0);
                    let mut finds = self.finds.lock().unwrap_or_else(|e| e.into_inner());
                    let (found, rest) = std::mem::take(&mut *finds).into_iter().partition(|(wanted, _)| wanted == id);
                    *finds = rest;
                    let found: Vec<_> = found;
                    for (_, tell) in found {
                        let _ = tell.send(link);
                    }
                }
            }
            wire::UNKNOWN => return false,
            _ => {}
        }
        true
    }

    fn deliver(&self, peer: u64, payload: &[u8]) {
        if let Some(to) = self.incoming.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = to.try_send((peer, payload.to_vec()));
        }
    }
}

fn refused(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset)
}

/// Room for a whole key frame, as far as the system allows.
pub fn roomy(socket: &std::net::UdpSocket) {
    let socket = socket2::SockRef::from(socket);
    for size in [4 << 20, 1 << 20, 512 << 10] {
        if socket.set_recv_buffer_size(size).is_ok() {
            break;
        }
    }
    for size in [4 << 20, 1 << 20, 512 << 10] {
        if socket.set_send_buffer_size(size).is_ok() {
            break;
        }
    }
}

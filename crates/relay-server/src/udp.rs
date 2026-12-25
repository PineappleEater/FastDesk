//! The relay over UDP, beside the iroh relay and with the same invite codes. See `fastdesk-udp-relay`.

use crate::{usage, ServerState};
use fastdesk_udp_relay::{
    client::roomy,
    leg::Leg,
    wire::{self, Auth, Cookie},
};
use std::{
    collections::{BTreeSet, HashMap},
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::net::UdpSocket;

/// Devices give a sign of life every 15 seconds.
const GONE: Duration = Duration::from_secs(50);
/// How long a cookie is good for, once or twice.
const COOKIE_LIFE: Duration = Duration::from_secs(30);
const MAX_LINKS: usize = 4096;

struct Link {
    id: [u8; 32],
    at: SocketAddr,
    attempt: u32,
    leg: Leg,
    heard: Instant,
    /// When `work` looks at it next, as noted in `Relay::due`.
    due: Instant,
    allowance: Allowance,
    /// Counts for the invite code while the link lasts.
    account: Option<(usage::ConnectionGuard, Arc<iroh_relay::server::Metrics>)>,
}

/// Bytes a device may still send right now.
struct Allowance {
    left: f64,
    filled: Instant,
}

impl Allowance {
    fn take(&mut self, bytes: usize, per_second: f64, now: Instant) -> bool {
        if per_second <= 0.0 {
            return true;
        }
        // Room for a key frame, as in the iroh relay.
        let most = (per_second / 4.0).clamp(512.0 * 1024.0, 4096.0 * 1024.0);
        self.left = (self.left + now.duration_since(self.filled).as_secs_f64() * per_second).min(most);
        self.filled = now;
        let enough = self.left >= bytes as f64;
        if enough {
            self.left -= bytes as f64;
        }
        enough
    }
}

struct Relay {
    state: ServerState,
    socket: Arc<UdpSocket>,
    secret: [u8; 32],
    born: Instant,
    per_second: f64,
    links: HashMap<u64, Link>,
    places: HashMap<SocketAddr, u64>,
    newest: HashMap<[u8; 32], u64>,
    due: BTreeSet<(Instant, u64)>,
}

pub(crate) struct Running {
    pub addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Running {
    /// Ends all links, so that their use is on the books.
    pub async fn stop(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
    }
}

pub(crate) fn start(addr: SocketAddr, state: ServerState) -> std::io::Result<Running> {
    let socket = std::net::UdpSocket::bind(addr)?;
    roomy(&socket);
    socket.set_nonblocking(true)?;
    let socket = Arc::new(UdpSocket::from_std(socket)?);
    let addr = socket.local_addr()?;
    let relay = Relay {
        per_second: f64::from(state.settings.relay_client_max_mbps) * 125_000.0,
        state,
        socket,
        secret: iroh_base::SecretKey::generate().to_bytes(),
        born: Instant::now(),
        links: HashMap::new(),
        places: HashMap::new(),
        newest: HashMap::new(),
        due: BTreeSet::new(),
    };
    Ok(Running { addr, task: tokio::spawn(relay.run()) })
}

impl Relay {
    async fn run(mut self) {
        let socket = Arc::clone(&self.socket);
        let mut buf = [0; wire::MAX_PACKET];
        let timer = tokio::time::sleep(Duration::ZERO);
        tokio::pin!(timer);
        loop {
            let now = Instant::now();
            self.work(now);
            let next = self.due.first().map_or(now + GONE, |(at, _)| *at);
            timer.as_mut().reset(next.into());
            tokio::select! {
                // An error belongs to an earlier packet to someone who is gone.
                got = socket.recv_from(&mut buf) => if let Ok((n, from)) = got {
                    self.take(&buf[..n], from, Instant::now());
                    for _ in 0..64 {
                        let Ok((n, from)) = socket.try_recv_from(&mut buf) else { break };
                        self.take(&buf[..n], from, Instant::now());
                    }
                },
                () = &mut timer => {}
            }
        }
    }

    fn answer(&self, to: SocketAddr, packet: &[u8]) {
        let _ = self.socket.try_send_to(packet, to);
    }

    fn cookie(&self, from: SocketAddr, id: &[u8; 32], age: u64) -> Option<Cookie> {
        let period = (self.born.elapsed().as_secs() / COOKIE_LIFE.as_secs()).checked_sub(age)?;
        let mut h = blake3::Hasher::new_keyed(&self.secret);
        h.update(from.to_string().as_bytes()).update(b" ").update(id).update(&period.to_be_bytes());
        h.finalize().as_bytes()[..16].try_into().ok()
    }

    fn take(&mut self, packet: &[u8], from: SocketAddr, now: Instant) {
        match packet.first() {
            Some(&wire::HELLO) => {
                if let Some(cookie) = wire::parse_hello(packet).and_then(|id| self.cookie(from, &id, 0)) {
                    self.answer(from, &wire::challenge(&cookie));
                }
            }
            Some(&wire::AUTH) => {
                let good = |id: &[u8; 32], c: &Cookie| (0..2).any(|age| self.cookie(from, id, age).as_ref() == Some(c));
                if let Some(auth) = Auth::parse(packet, good) {
                    self.register(auth, from, now);
                }
            }
            _ => self.tagged(packet, from, now),
        }
    }

    fn register(&mut self, auth: Auth, from: SocketAddr, now: Instant) {
        let link = auth.link();
        if let Some(known) = self.links.get(&link).filter(|l| l.attempt == auth.attempt && l.at == from) {
            // The answer got lost.
            return self.answer(from, &wire::accept(auth.attempt, known.leg.tag()));
        }
        // An old registration of the same device makes room first, also in its allowance.
        self.remove(link);
        if let Some(other) = self.places.get(&from).copied() {
            self.remove(other);
        }
        let Some(account) = self.open_account(&auth).filter(|_| self.links.len() < MAX_LINKS) else {
            return self.answer(from, &wire::refuse(auth.attempt));
        };
        let tag = u32::from_be_bytes(iroh_base::SecretKey::generate().to_bytes()[..4].try_into().expect("4 bytes"));
        self.answer(from, &wire::accept(auth.attempt, tag));
        let id = *auth.id.as_bytes();
        let due = now + GONE;
        self.links.insert(
            link,
            Link {
                id,
                at: from,
                attempt: auth.attempt,
                leg: Leg::new(tag),
                heard: now,
                due,
                allowance: Allowance { left: 512.0 * 1024.0, filled: now },
                account,
            },
        );
        self.due.insert((due, link));
        self.places.insert(from, link);
        if auth.listed {
            self.newest.insert(id, link);
        }
    }

    /// None if the device may not use this relay. The account is empty if nobody counts.
    #[allow(clippy::type_complexity)]
    fn open_account(&self, auth: &Auth) -> Option<Option<(usage::ConnectionGuard, Arc<iroh_relay::server::Metrics>)>> {
        if self.state.is_invite_allowed(None) {
            return Some(None);
        }
        let code = self.state.invites.iter().find(|code| auth.knows(code))?;
        if !self.state.is_invite_allowed(Some(code)) {
            return None;
        }
        if self.state.usage.is_none() {
            return Some(None);
        }
        let metrics = Arc::<iroh_relay::server::Metrics>::default();
        let guard = self.state.try_reserve_connection(code).ok()?.into_guard(Arc::clone(&metrics));
        Some(Some((guard, metrics)))
    }

    fn remove(&mut self, link: u64) {
        let Some(old) = self.links.remove(&link) else { return };
        self.due.remove(&(old.due, link));
        self.places.retain(|at, l| *at != old.at || *l != link);
        if self.newest.get(&old.id) == Some(&link) {
            self.newest.remove(&old.id);
        }
    }

    fn tagged(&mut self, packet: &[u8], from: SocketAddr, now: Instant) {
        let Some((kind, tag, rest)) = wire::split_tag(packet) else { return };
        let Some(&number) = self.places.get(&from) else {
            if kind != wire::UNKNOWN {
                self.answer(from, &wire::tagged(wire::UNKNOWN, tag, &[]));
            }
            return;
        };
        let Some(link) = self.links.get_mut(&number).filter(|l| l.leg.tag() == tag) else { return };
        link.heard = now;
        match kind {
            wire::PACKET | wire::REPAIR => {
                let mut going = Vec::new();
                link.leg.receive(kind, rest, now, &mut |to, payload| going.push((to, payload.to_vec())));
                self.pass_on(number, going, now);
            }
            wire::PING => {
                if let Some((stamp, [crowded, report @ ..])) = rest.split_first_chunk::<4>() {
                    link.leg.set_crowded(*crowded != 0);
                    if let Ok(report) = report.try_into() {
                        link.leg.reported(report);
                    }
                    let report = link.leg.report();
                    let pong = wire::tagged(wire::PONG, tag, &[stamp, &report]);
                    // The code may be used up by now.
                    if link.account.as_ref().is_none_or(|(guard, _)| guard.allowed()) {
                        self.answer(from, &pong);
                    } else {
                        self.remove(number);
                    }
                }
            }
            wire::FIND => {
                if let Ok(id) = <[u8; 32]>::try_from(rest) {
                    let found = self.newest.get(&id).copied().unwrap_or(0);
                    self.answer(from, &wire::tagged(wire::FOUND, tag, &[&id, &found.to_be_bytes()]));
                }
            }
            wire::BYE => self.remove(number),
            _ => {}
        }
    }

    fn pass_on(&mut self, from: u64, packets: Vec<(u64, Vec<u8>)>, now: Instant) {
        for (to, payload) in packets {
            let Some(sender) = self.links.get_mut(&from) else { return };
            if !sender.allowance.take(payload.len(), self.per_second, now) {
                continue;
            }
            if let Some((guard, metrics)) = &sender.account {
                metrics.bytes_recv.inc_by(payload.len() as u64);
                if !guard.allowed() {
                    return self.remove(from);
                }
            }
            if let Some(receiver) = self.links.get_mut(&to) {
                let (socket, at) = (&self.socket, receiver.at);
                receiver.leg.send(from, &payload, now, &mut |p| drop(socket.try_send_to(p, at)));
                self.plan(to);
            }
        }
        self.plan(from);
    }

    /// Notes when the link needs attention next.
    fn plan(&mut self, number: u64) {
        let Some(link) = self.links.get_mut(&number) else { return };
        let due = link.leg.deadline().unwrap_or(link.heard + GONE);
        if due != link.due {
            self.due.remove(&(link.due, number));
            self.due.insert((due, number));
            link.due = due;
        }
    }

    fn work(&mut self, now: Instant) {
        while let Some(&(at, number)) = self.due.first().filter(|(at, _)| *at <= now) {
            let Some(link) = self.links.get_mut(&number) else {
                self.due.remove(&(at, number));
                continue;
            };
            if now >= link.heard + GONE {
                self.remove(number);
                continue;
            }
            let (socket, to) = (&self.socket, link.at);
            let mut going = Vec::new();
            link.leg.work(now, &mut |p| drop(socket.try_send_to(p, to)), &mut |to, payload| going.push((to, payload.to_vec())));
            self.plan(number);
            self.pass_on(number, going, now);
        }
    }
}

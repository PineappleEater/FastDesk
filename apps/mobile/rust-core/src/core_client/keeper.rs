//! Keeps a running session on the line the user chose, and in auto on the better one.
//!
//! The session moves to another connection without ending: the host keeps its encoder and sends a
//! key frame there.
use super::*;

const LOOK: Duration = Duration::from_millis(250);
/// The first moments belong to the picture.
const SETTLE: Duration = Duration::from_millis(1500);
/// Seconds of heavy loss or delay before a direct path is given up.
const PATIENCE: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// The user picked this line.
    Asked,
    /// Nothing arrives any more.
    Silent,
    /// The direct path got worse than the relay, or the relay over UDP worse than over TCP.
    Poor,
    /// A direct path may be better than the relay.
    Better,
    /// The relay may be there over UDP as well.
    Udp,
}

struct Search {
    why: Why,
    task: tokio::task::JoinHandle<Result<Route, String>>,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Keeper {
    req: CoreStreamStartRequest,
    keys: WorkspaceKeys,
    /// Its relay is the one in use, or the one to fall back to.
    target: Target,
    line: Line,
    /// The line before a switch that is still running.
    previous: Line,
    gen: u64,
    /// The computer and the kind of network, which decide whether a direct path works.
    place: String,
    since: Instant,
    search: Option<Search>,
    /// Beside a search, which can take ten seconds. A session that gets nothing any more does not last that long.
    rescue: Option<Search>,
}

/// `line` is the one the session runs on, `wanted` the one it should run on.
pub(super) fn start(req: CoreStreamStartRequest, keys: WorkspaceKeys, target: Target, line: Line, wanted: Line, gen: u64) {
    let (ask, asked) = mpsc::unbounded_channel();
    if wanted != line {
        let _ = ask.send(wanted);
    }
    *manager().lines.lock().unwrap_or_else(|e| e.into_inner()) = Some((gen, ask));
    let place = format!("{} {}", target.id, req.network.as_deref().unwrap_or_default());
    let mut keeper = Keeper { req, keys, target, previous: line.clone(), line, gen, place, since: Instant::now(), search: None, rescue: None };
    if let Line::Relay(Some(url)) = &keeper.line {
        keeper.target.relay = parse_relay_url(url).ok().flatten();
    }
    shared_runtime().spawn(keeper.run(asked));
}

async fn finished(search: &mut Option<Search>) -> (Why, Result<Route, String>) {
    let Some(running) = search.as_mut() else { return std::future::pending().await };
    let found = (&mut running.task).await.unwrap_or_else(|_| Err("cancelled".into()));
    let why = running.why;
    *search = None;
    (why, found)
}

/// If the host answers a new connection while the running one stays silent, the running one is
/// dead, however slow the network is.
async fn detour(road: Arc<Road>, target: Target, may_change: bool) -> Result<Route, String> {
    if road.direct && may_change && target.relay.is_some() {
        return lines::via_relay(&target, CORE_ALPN, true).await;
    }
    let same = lines::again(&road, &target, CORE_ALPN);
    let anew = async {
        if road.direct {
            std::future::pending::<()>().await;
        }
        // The relay endpoint itself may be left over from another network.
        tokio::time::sleep(Duration::from_secs(1)).await;
        lines::via_relay(&target, CORE_ALPN, true).await
    };
    tokio::pin!(same, anew);
    tokio::select! {
        found = &mut same => match found {
            Err(_) if !road.direct => anew.await,
            found => found,
        },
        found = &mut anew => match found {
            Err(_) => same.await,
            found => found,
        },
    }
}

impl Keeper {
    async fn run(mut self, mut asked: mpsc::UnboundedReceiver<Line>) {
        let mut look = tokio::time::interval(LOOK);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                line = asked.recv() => match line {
                    Some(line) => self.ask(line),
                    None => return,
                },
                (why, found) = finished(&mut self.search) => self.arrive(why, found).await,
                (why, found) = finished(&mut self.rescue) => self.arrive(why, found).await,
                _ = look.tick() => if !self.look() { return },
            }
        }
    }

    fn current(&self) -> Option<Arc<ActiveCoreHandle>> {
        let active = manager().active.lock().unwrap_or_else(|e| e.into_inner()).clone();
        active.filter(|h| h.session_gen == self.gen && h.live() && !h.ended.load(Ordering::SeqCst))
    }

    fn search(&mut self, why: Why, task: impl std::future::Future<Output = Result<Route, String>> + Send + 'static) {
        let search = Some(Search { why, task: shared_runtime().spawn(task) });
        if why == Why::Silent {
            self.rescue = search;
        } else {
            self.search = search;
        }
    }

    fn ask(&mut self, line: Line) {
        let Some(h) = self.current() else { return };
        let running = matches!(self.search.take(), Some(Search { why: Why::Asked, .. }));
        if !running {
            self.previous = self.line.clone();
        }
        self.line = line;
        let mut target = self.target.clone();
        let there = match &self.line {
            Line::Auto => {
                // Look at once, whatever was found before.
                lines::rests().lock().unwrap_or_else(|e| e.into_inner()).forget(&self.place);
                true
            }
            Line::Relay(url) => {
                let wanted = url.as_deref().or(self.req.relay_url.as_deref());
                target.relay = wanted.and_then(|url| parse_relay_url(url).ok().flatten()).or(target.relay);
                !h.road.direct && target.relay == self.target.relay
            }
            Line::Direct | Line::Tailscale => false,
        };
        lines::update_status(|s| {
            s.chosen = self.line.name();
            s.failed.clear();
            s.switching = !there;
        });
        if !there {
            let line = match &self.line {
                Line::Relay(_) => Line::Relay(None),
                line => line.clone(),
            };
            let look = target.clone();
            self.search(Why::Asked, async move { lines::reach(&look, &line, CORE_ALPN, true).await });
            self.target = target;
        }
    }

    async fn arrive(&mut self, why: Why, found: Result<Route, String>) {
        let Some(h) = self.current() else { return };
        let silent = h.health.lock().unwrap_or_else(|e| e.into_inner()).silent;
        let discovered_direct = found
            .as_ref()
            .ok()
            .filter(|r| r.road.direct)
            .and_then(|r| lines::selected_direct_addr(&r.conn));
        let moved = match found {
            Ok(route) if why == Why::Silent && !silent => {
                route.conn.close(0u32.into(), b"not_needed");
                return;
            }
            Ok(route) => self.move_to(&h, route, why).await,
            Err(_) => false,
        };
        if moved {
            if let Some(addr) = discovered_direct {
                self.target.direct.retain(|existing| *existing != addr);
                self.target.direct.insert(0, addr);
                self.target.direct.truncate(16);
            }
        }
        self.since = Instant::now();
        match why {
            Why::Asked => {
                let wanted = self.line.name();
                if !moved {
                    if self.line == Line::Direct {
                        self.rest();
                    }
                    self.line = self.previous.clone();
                }
                lines::update_status(|s| {
                    s.switching = false;
                    s.chosen = self.line.name();
                    s.failed = if moved { String::new() } else { wanted };
                });
            }
            Why::Better if !moved => self.rest(),
            Why::Udp if !moved => self.rest_udp(),
            _ => {}
        }
    }

    fn rest(&self) {
        lines::rests().lock().unwrap_or_else(|e| e.into_inner()).add(&self.place, Duration::from_secs(60), Instant::now());
    }

    /// Whether UDP reaches the relay depends on the network as well. Looking for it does not
    /// disturb the picture, and a long line is much better with it, so look again soon.
    fn rest_udp(&self) {
        lines::rests().lock().unwrap_or_else(|e| e.into_inner()).add(&self.udp_place(), Duration::from_secs(10), Instant::now());
    }

    fn udp_place(&self) -> String {
        format!("{} over udp", self.place)
    }

    /// False once the session is over.
    fn look(&mut self) -> bool {
        let Some(h) = self.current() else { return false };
        let health = *h.health.lock().unwrap_or_else(|e| e.into_inner());
        let auto = self.line == Line::Auto;
        let over_tcp = !h.road.direct && h.road.udp.is_none();
        let is_over = |place: &str| lines::rests().lock().unwrap_or_else(|e| e.into_inner()).is_over(place, Instant::now());
        if !h.road.direct && health.rtt_ms > 0 {
            lines::update_status(|s| s.relay_ms = Some(health.rtt_ms));
        }
        if self.rescue.is_some() {
            return true;
        }
        if health.silent {
            // Only the user's own wish goes on. A better path can wait.
            self.search.take_if(|search| search.why != Why::Asked);
            self.search(Why::Silent, detour(Arc::clone(&h.road), self.target.clone(), auto));
        } else if self.search.is_some() {
        } else if auto && h.road.direct && !health.lan && health.bad >= PATIENCE && self.target.relay.is_some() {
            // Inside a local network the relay has to take the same Wi-Fi, and then a detour.
            self.rest();
            lines::update_status(|s| s.direct = "poor".into());
            let target = self.target.clone();
            self.search(Why::Poor, async move { lines::via_relay(&target, CORE_ALPN, true).await });
        } else if h.road.udp.is_some() && health.bad >= PATIENCE * 2 {
            // Some networks slow down UDP on purpose.
            self.rest_udp();
            let target = self.target.clone();
            self.search(Why::Poor, async move { lines::via_tcp(&target, CORE_ALPN, true).await });
        } else if !h.road.direct && self.since.elapsed() >= SETTLE && health.rtt_ms > 0 && !h.overview.busy() {
            if over_tcp && is_over(&self.udp_place()) {
                let target = self.target.clone();
                self.search(Why::Udp, async move { lines::via_udp(&target, CORE_ALPN).await });
            } else if auto && is_over(&self.place) {
                let target = self.target.clone();
                self.search(Why::Better, async move { lines::scout(&target, CORE_ALPN, Some(health.rtt_ms)).await });
            }
        }
        true
    }

    async fn move_to(&self, h: &Arc<ActiveCoreHandle>, route: Route, why: Why) -> bool {
        // A quicker end of the old connection is part of the plan from here on.
        h.moving.store(true, Ordering::SeqCst);
        let (mode, ms) = classify_connection_path(h.session.connection());
        let network = self.req.network.as_deref().unwrap_or_default();
        let resume = Resume {
            session_id: h.session.server_hello.session_id,
            kbps: h.abr.lock().unwrap_or_else(|e| e.into_inner()).current_bitrate_kbps(),
            relayed: mode == "relay",
            clock: Arc::clone(&h.clock),
            reason: Some(format!("{network} {mode} {ms} ms, moves on: {why:?}").trim().into()),
        };
        let next = run_session(&self.req, &self.keys, &self.target, route, self.gen, Some(resume));
        let moved = tokio::time::timeout(Duration::from_secs(10), next).await.is_ok_and(|r| r.is_ok());
        if !moved {
            h.moving.store(false, Ordering::SeqCst);
            if h.session.connection().close_reason().is_some() {
                h.end();
            }
        }
        moved
    }
}

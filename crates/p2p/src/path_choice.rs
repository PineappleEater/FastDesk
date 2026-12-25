//! Which of the open paths to a device carries the traffic.
//!
//! iroh's own rule is to prefer any direct path to the relay. Between two countries a direct path
//! can lose half of all packets while the relay works. This rule looks at both.

use iroh::endpoint::transports::{PathSelection, PathSelectionContext, PathSelectionData, PathSelector};
use iroh::TransportAddr;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

/// Fewer packets than this say nothing about losses.
const ENOUGH: u64 = 30;
/// Losses on a path in use that are worth leaving it for, and losses at which it may come back.
const TOO_LOSSY: u64 = 10;
const CLEAN: u64 = 4;
/// A relay makes a detour, so it has to be this much faster than a direct path.
const RELAY_MARGIN: Duration = Duration::from_millis(50);
/// A relay over TCP stalls when a packet is lost, which its round trip only shows afterwards.
const TCP_HANDICAP: Duration = Duration::from_millis(30);
/// Changing between two direct paths has to be worth it.
const WORTH_IT: Duration = Duration::from_millis(5);
const IPV6_ADVANTAGE: Duration = Duration::from_millis(3);

#[derive(Debug, Clone, Copy)]
struct Seen {
    relay: bool,
    over_tcp: bool,
    ipv6: bool,
    current: bool,
    rtt: Duration,
    lost_percent: Option<u64>,
}

impl Seen {
    fn cost(&self) -> Duration {
        let too_lossy = self.lost_percent.is_some_and(|lost| lost > TOO_LOSSY);
        match self {
            Self { over_tcp: true, .. } => self.rtt + TCP_HANDICAP,
            // Some networks slow down UDP on purpose. The relay over TCP is still there.
            Self { relay: true, .. } if too_lossy => self.rtt * 4,
            Self { ipv6: true, .. } => self.rtt.saturating_sub(IPV6_ADVANTAGE),
            _ => self.rtt,
        }
    }
}

/// The index of the path to use.
fn choose(paths: &[Seen]) -> Option<usize> {
    let best = |relay: bool| {
        let same = paths.iter().enumerate().filter(|(_, p)| p.relay == relay);
        same.min_by_key(|(_, p)| if p.current { p.cost().saturating_sub(WORTH_IT) } else { p.cost() })
    };
    let (Some((direct, d)), Some((relay, r))) = (best(false), best(true)) else {
        return best(false).or(best(true)).map(|(i, _)| i);
    };
    let limit = if d.current { TOO_LOSSY } else { CLEAN };
    let lossy = d.lost_percent.is_some_and(|lost| lost > limit);
    let slow = d.rtt > r.rtt + RELAY_MARGIN;
    Some(if lossy || slow { relay } else { direct })
}

/// Remembers how many packets each path had sent and lost at the last decision.
#[derive(Debug, Default)]
pub struct PathChoice(Mutex<HashMap<String, (u64, u64)>>);

impl PathChoice {
    fn recent_loss(&self, path: &str, sent: u64, lost: u64) -> Option<u64> {
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (sent_before, lost_before) = seen.get(path).copied().filter(|(s, _)| *s <= sent).unwrap_or_default();
        let (sent, lost) = if sent - sent_before >= ENOUGH {
            seen.insert(path.into(), (sent, lost));
            (sent - sent_before, lost.saturating_sub(lost_before))
        } else {
            (sent, lost)
        };
        (sent >= ENOUGH).then(|| lost * 100 / sent)
    }
}

impl PathSelector for PathChoice {
    fn select(&self, ctx: &PathSelectionContext<'_>) -> PathSelection {
        let current = ctx.current();
        let open: Vec<(PathSelectionData<'_>, Seen)> = ctx
            .paths()
            .filter_map(|path| {
                let stats = path.stats()?;
                let way = path.network_path();
                let remote = TransportAddr::from(way.remote().clone());
                let at_relay =
                    matches!(&remote, TransportAddr::Custom(a) if fastdesk_udp_relay::iroh::relay_name(a).is_some());
                let seen = Seen {
                    relay: remote.is_relay() || at_relay,
                    over_tcp: remote.is_relay(),
                    ipv6: matches!(&remote, TransportAddr::Ip(a) if a.is_ipv6()),
                    current: Some(way) == current,
                    rtt: stats.rtt,
                    lost_percent: self.recent_loss(&way.to_string(), stats.sent_packets, stats.lost_packets),
                };
                Some((path, seen))
            })
            .collect();
        let mut selection = PathSelection::none();
        let seen: Vec<Seen> = open.iter().map(|(_, seen)| *seen).collect();
        if let Some(best) = choose(&seen) {
            selection.set(&open[best].0);
        }
        selection
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(relay: bool, ms: u64, lost_percent: Option<u64>, current: bool) -> Seen {
        Seen { relay, over_tcp: relay, ipv6: false, current, rtt: Duration::from_millis(ms), lost_percent }
    }

    #[test]
    fn a_relay_that_works_beats_a_direct_path_that_does_not() {
        let relay = |current| path(true, 90, Some(0), current);
        // New and unknown: direct, as before.
        assert_eq!(choose(&[relay(true), path(false, 40, None, false)]), Some(1));
        assert_eq!(choose(&[relay(true), path(false, 120, None, false)]), Some(1));
        // Measured in the wild: 2.2 s on the direct path, 156 ms over the relay.
        assert_eq!(choose(&[relay(true), path(false, 2200, None, false)]), Some(0));
        // It lost too much while in use, and may only come back clean.
        assert_eq!(choose(&[relay(false), path(false, 40, Some(41), true)]), Some(0));
        assert_eq!(choose(&[relay(false), path(false, 40, Some(8), true)]), Some(1));
        assert_eq!(choose(&[relay(true), path(false, 40, Some(8), false)]), Some(0));
        assert_eq!(choose(&[relay(true), path(false, 40, Some(1), false)]), Some(1));
        // Without a relay there is no choice.
        assert_eq!(choose(&[path(false, 900, Some(60), true)]), Some(0));
        assert_eq!(choose(&[relay(false)]), Some(0));
        assert_eq!(choose(&[]), None);
    }

    #[test]
    fn small_differences_do_not_move_the_traffic() {
        assert_eq!(choose(&[path(false, 12, None, true), path(false, 9, None, false)]), Some(0));
        assert_eq!(choose(&[path(false, 20, None, true), path(false, 9, None, false)]), Some(1));
        let v6 = Seen { ipv6: true, ..path(false, 10, None, false) };
        assert_eq!(choose(&[path(false, 9, None, false), v6]), Some(1));
    }

    #[test]
    fn a_relay_over_udp_comes_first_while_it_works() {
        let udp = |ms, lost, current| Seen { over_tcp: false, ..path(true, ms, lost, current) };
        assert_eq!(choose(&[path(true, 90, Some(0), true), udp(95, None, false)]), Some(1));
        assert_eq!(choose(&[path(true, 90, Some(0), false), udp(95, Some(2), true)]), Some(1));
        assert_eq!(choose(&[path(true, 90, Some(0), false), udp(95, Some(40), true)]), Some(0));
        // A direct path is measured against either.
        assert_eq!(choose(&[path(true, 90, None, false), udp(95, None, true), path(false, 40, Some(1), false)]), Some(2));
        assert_eq!(choose(&[path(true, 90, None, false), udp(95, None, true), path(false, 40, Some(9), false)]), Some(1));
    }

    #[test]
    fn only_recent_losses_count() {
        let choice = PathChoice::default();
        assert_eq!(choice.recent_loss("a", 20, 20), None);
        assert_eq!(choice.recent_loss("a", 1000, 0), Some(0));
        // The path was fine for a long time and is failing now.
        assert_eq!(choice.recent_loss("a", 1100, 50), Some(50));
        // Another connection starts to count from zero.
        assert_eq!(choice.recent_loss("a", 40, 0), Some(0));
    }
}

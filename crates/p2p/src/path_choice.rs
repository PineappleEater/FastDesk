//! Which of the open paths to a device carries the traffic.
//!
//! iroh's own rule is to prefer any direct path to the relay. Between two countries a direct path
//! can lose half of all packets while the relay works. This rule evaluates every candidate path
//! cleanly:
//! 1. Aggregates duplicate entries for the same network address across multiple connections
//!    (per iroh's `PathSelectionContext::paths()` contract).
//! 2. Tracks per-path loss with a true sliding window (never falling back to stale lifetime
//!    cumulative loss between windows).
//! 3. Evaluates each direct path independently so one lossy or high-RTT direct path (such as a
//!    corporate VPN tunnel or degraded WAN path) never poisons a healthy 5 ms direct path and
//!    falsely pushes traffic onto the relay.

use iroh::endpoint::transports::{
    PathSelection, PathSelectionContext, PathSelectionData, PathSelector,
};
use iroh::TransportAddr;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

/// Fewer packets than this in a window say nothing about losses.
const ENOUGH: u64 = 30;
/// On a demoted Backup path (`!current`), iroh sends 1 keep-alive/sec. Require 10 packets so a
/// transient Wi-Fi glitch clears in ~10 s (0/10 = 0% <= CLEAN) while even 1/10 lost (10% > CLEAN)
/// keeps traffic safely on relay.
const BACKUP_RECOVERY_ENOUGH: u64 = 10;
/// Losses on a path in use that are worth leaving it for, and losses at which it may come back.
const TOO_LOSSY: u64 = 10;
const CLEAN: u64 = 4;
/// A relay makes a detour, so it has to be this much faster than a direct path when switching
/// back from a relay.
const RELAY_MARGIN: Duration = Duration::from_millis(50);
/// Leaving a working direct path for a relay requires a wider margin so brief jitter does not
/// drop a healthy direct connection onto a relay.
const RELAY_MARGIN_LEAVE: Duration = Duration::from_millis(150);
/// During a quiet handshake/unlock wait (very few packets, no measured loss), only leave
/// an active direct path if it looks genuinely stalled.
const QUIET_LEAVE_MARGIN: Duration = Duration::from_millis(500);
/// Packets needed before treating an RTT spike on an active direct path as sustained.
const QUIET_PACKETS: u64 = 10;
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
    measured: bool,
    sent: u64,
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

    fn rank_key(&self) -> (bool, Duration) {
        let eff = if self.current {
            self.cost().saturating_sub(WORTH_IT)
        } else {
            self.cost()
        };
        // Prefer paths that have actually received packets over unmeasured initial-RTT guesses.
        (!self.measured, eff)
    }
}

fn is_direct_healthy(d: &Seen, best_relay: Option<&Seen>) -> bool {
    let limit = if d.current { TOO_LOSSY } else { CLEAN };
    if d.lost_percent.is_some_and(|lost| lost > limit) {
        return false;
    }
    let Some(r) = best_relay else {
        return true;
    };
    // Never demote a measured direct path onto a relay whose RTT is still an unmeasured guess.
    if !r.measured && d.measured {
        return true;
    }
    let margin = if d.current {
        if d.sent < QUIET_PACKETS {
            QUIET_LEAVE_MARGIN
        } else {
            RELAY_MARGIN_LEAVE
        }
    } else {
        RELAY_MARGIN
    };
    d.rtt <= r.rtt + margin
}

/// The index of the path to use.
fn choose(paths: &[Seen]) -> Option<usize> {
    let best_relay = paths
        .iter()
        .enumerate()
        .filter(|(_, p)| p.relay)
        .min_by_key(|(_, p)| p.rank_key());
    let relay_ref = best_relay.map(|(_, r)| r);

    // 1. Always prefer the lowest-cost HEALTHY direct path. A broken or slow direct path
    //    never disqualifies another healthy direct path.
    if let Some((idx, _)) = paths
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.relay && is_direct_healthy(p, relay_ref))
        .min_by_key(|(_, p)| p.rank_key())
    {
        return Some(idx);
    }

    // 2. No healthy direct path: use the best available relay.
    if let Some((idx, _)) = best_relay {
        return Some(idx);
    }

    // 3. No relay available either: fall back to the least-bad direct path.
    paths
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.relay)
        .min_by_key(|(_, p)| p.rank_key())
        .map(|(i, _)| i)
}

/// Exclude QUIC DPLPMTUD oversized MTU discovery probes from packet loss accounting.
/// Per `noq_proto::PathStats`, `sent_packets` and `lost_packets` include `sent_plpmtud_probes`
/// and `lost_plpmtud_probes`. On 1280-MTU tunnels (Tailscale, WireGuard, VPN, cellular, or
/// encapsulated UDP relays), DPLPMTUD deliberately drops ~9 oversized probes (>1280 B) in the
/// first ~700 ms with zero real packet loss; counting them creates ~16-18% fake loss and kicks
/// healthy 5 ms direct paths onto relay.
fn non_probe_counts(
    sent_packets: u64,
    sent_plpmtud_probes: u64,
    lost_packets: u64,
    lost_plpmtud_probes: u64,
) -> (u64, u64) {
    let sent = sent_packets.saturating_sub(sent_plpmtud_probes);
    let lost = lost_packets
        .saturating_sub(lost_plpmtud_probes)
        .min(sent);
    (sent, lost)
}

#[derive(Debug, Default, Clone, Copy)]
struct LossWindow {
    base_sent: u64,
    base_lost: u64,
    last_sent: u64,
    last_rate: Option<u64>,
}

/// Remembers each path's recent packet loss window without ever falling back to stale lifetime
/// cumulative counts between windows.
#[derive(Debug, Default)]
pub struct PathChoice(Mutex<HashMap<String, LossWindow>>);

impl PathChoice {
    fn recent_loss(&self, path: &str, sent: u64, lost: u64, is_current: bool) -> Option<u64> {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let win = map.entry(path.to_string()).or_default();
        if sent < win.last_sent || sent < win.base_sent || lost < win.base_lost {
            // A connection sharing this network path closed or restarted, so aggregated counters
            // stepped down. Anchor a clean window at the remaining connection's current totals
            // instead of resetting to 0 (which would immediately score lifetime history).
            *win = LossWindow {
                base_sent: sent,
                base_lost: lost,
                last_sent: sent,
                last_rate: None,
            };
            return None;
        }
        win.last_sent = sent;
        let window_size = if !is_current && win.last_rate.is_some_and(|r| r > CLEAN) {
            BACKUP_RECOVERY_ENOUGH
        } else {
            ENOUGH
        };
        let delta_sent = sent.saturating_sub(win.base_sent);
        if delta_sent >= window_size {
            let delta_lost = lost.saturating_sub(win.base_lost).min(delta_sent);
            let rate = delta_lost.saturating_mul(100) / delta_sent;
            win.base_sent = sent;
            win.base_lost = lost;
            win.last_rate = Some(rate);
            Some(rate)
        } else {
            win.last_rate
        }
    }
}

struct AggregatedPath<'a> {
    key: String,
    kind_tag: &'static str,
    data: PathSelectionData<'a>,
    relay: bool,
    over_tcp: bool,
    ipv6: bool,
    current: bool,
    measured: bool,
    sent: u64,
    lost: u64,
    plpmtud_lost: u64,
    rtt: Duration,
}

fn classify_path_tag(remote: &TransportAddr, rtt: Duration) -> &'static str {
    let rtt_ms = Some((rtt.as_millis() as u32).max(1));
    match remote {
        TransportAddr::Ip(sa) => crate::tunnel::path_kind_for_ip(sa, rtt_ms),
        TransportAddr::Custom(ca) => {
            if let Some(v4) = crate::phys_transport::decode_phys_addr(ca) {
                let _ = v4;
                "phys"
            } else if fastdesk_udp_relay::iroh::relay_name(ca).is_some() {
                "udp-relay"
            } else {
                "custom"
            }
        }
        TransportAddr::Relay(_) => "tcp-relay",
        _ => "other",
    }
}

impl PathSelector for PathChoice {
    fn select(&self, ctx: &PathSelectionContext<'_>) -> PathSelection {
        let current = ctx.current();
        let mut by_key: HashMap<String, usize> = HashMap::new();
        let mut aggregated: Vec<AggregatedPath<'_>> = Vec::new();

        for path in ctx.paths() {
            let Some(stats) = path.stats() else {
                continue;
            };
            let way = path.network_path();
            let key = way.to_string();
            let remote = TransportAddr::from(way.remote().clone());
            let at_relay = matches!(
                &remote,
                TransportAddr::Custom(a) if fastdesk_udp_relay::iroh::relay_name(a).is_some()
            );
            let measured = stats.udp_rx.datagrams > 0;
            let is_cur = Some(way) == current;
            let kind_tag = classify_path_tag(&remote, stats.rtt);
            let (real_sent, real_lost) = non_probe_counts(
                stats.sent_packets,
                stats.sent_plpmtud_probes,
                stats.lost_packets,
                stats.lost_plpmtud_probes,
            );

            if let Some(&idx) = by_key.get(&key) {
                let agg = &mut aggregated[idx];
                agg.sent = agg.sent.saturating_add(real_sent);
                agg.lost = agg.lost.saturating_add(real_lost);
                agg.plpmtud_lost = agg.plpmtud_lost.saturating_add(stats.lost_plpmtud_probes);
                agg.current |= is_cur;
                // Prefer the measured (and lower-RTT) entry's handle and RTT sample.
                if (measured && !agg.measured) || (measured == agg.measured && stats.rtt < agg.rtt)
                {
                    agg.rtt = stats.rtt;
                    agg.measured = measured;
                    agg.kind_tag = kind_tag;
                    agg.data = path;
                }
            } else {
                by_key.insert(key.clone(), aggregated.len());
                aggregated.push(AggregatedPath {
                    key,
                    kind_tag,
                    data: path,
                    relay: remote.is_relay() || at_relay,
                    over_tcp: remote.is_relay(),
                    ipv6: matches!(&remote, TransportAddr::Ip(a) if a.is_ipv6()),
                    current: is_cur,
                    measured,
                    sent: real_sent,
                    lost: real_lost,
                    plpmtud_lost: stats.lost_plpmtud_probes,
                    rtt: stats.rtt,
                });
            }
        }

        let seen: Vec<Seen> = aggregated
            .iter()
            .map(|a| Seen {
                relay: a.relay,
                over_tcp: a.over_tcp,
                ipv6: a.ipv6,
                current: a.current,
                measured: a.measured,
                sent: a.sent,
                rtt: a.rtt,
                lost_percent: self.recent_loss(&a.key, a.sent, a.lost, a.current),
            })
            .collect();

        let mut selection = PathSelection::none();
        if let Some(best) = choose(&seen) {
            if let Some(cur_idx) = seen.iter().position(|s| s.current) {
                let cur = &seen[cur_idx];
                let next = &seen[best];
                if cur.relay != next.relay {
                    let summary: Vec<String> = aggregated
                        .iter()
                        .zip(&seen)
                        .map(|(a, s)| {
                            format!(
                                "{}({}ms,s={},l={:?},p={},m={}{})",
                                a.kind_tag,
                                s.rtt.as_millis(),
                                s.sent,
                                s.lost_percent,
                                a.plpmtud_lost,
                                s.measured,
                                if s.current { ",cur" } else { "" }
                            )
                        })
                        .collect();
                    crate::diag::note(&format!(
                        "path choice: {} -> {} | [{}]",
                        aggregated[cur_idx].kind_tag,
                        aggregated[best].kind_tag,
                        summary.join("; "),
                    ));
                }
            }
            selection.set(&aggregated[best].data);
        }
        selection
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(relay: bool, ms: u64, lost_percent: Option<u64>, current: bool) -> Seen {
        Seen {
            relay,
            over_tcp: relay,
            ipv6: false,
            current,
            measured: true,
            sent: 100,
            rtt: Duration::from_millis(ms),
            lost_percent,
        }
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
    fn lossy_direct_path_never_poisons_another_healthy_direct_path() {
        // Exact production scenario: healthy 13ms direct (3% loss) + broken 6ms direct (25% loss)
        // + 106ms relay. Must stay on healthy 13ms direct instead of dropping to relay!
        let healthy_direct = path(false, 13, Some(3), true);
        let broken_direct = path(false, 6, Some(25), false);
        let relay = path(true, 106, Some(0), false);
        assert_eq!(choose(&[healthy_direct, broken_direct, relay]), Some(0));

        // Even when coming back from relay: broken 6ms direct must not mask healthy 13ms direct.
        let healthy_clean = path(false, 13, Some(2), false);
        let relay_cur = path(true, 106, Some(0), true);
        assert_eq!(choose(&[healthy_clean, broken_direct, relay_cur]), Some(0));
    }

    #[test]
    fn never_demotes_direct_onto_unmeasured_relay_or_brief_quiet_jitter() {
        let unmeasured_relay = Seen {
            measured: false,
            ..path(true, 60, None, false)
        };
        let active_direct = Seen {
            sent: 4,
            ..path(false, 120, None, true)
        };
        assert_eq!(choose(&[unmeasured_relay, active_direct]), Some(1));

        let measured_relay = path(true, 194, None, false);
        let quiet_direct_blip = Seen {
            sent: 5,
            ..path(false, 260, None, true)
        };
        assert_eq!(choose(&[measured_relay, quiet_direct_blip]), Some(1));

        let slow_direct = path(false, 420, None, true);
        assert_eq!(choose(&[measured_relay, slow_direct]), Some(0));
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
        assert_eq!(
            choose(&[path(true, 90, None, false), udp(95, None, true), path(false, 40, Some(1), false)]),
            Some(2)
        );
        assert_eq!(
            choose(&[path(true, 90, None, false), udp(95, None, true), path(false, 40, Some(9), false)]),
            Some(1)
        );
    }

    #[test]
    fn only_recent_losses_count_and_never_revert_to_lifetime_loss() {
        let choice = PathChoice::default();
        assert_eq!(choice.recent_loss("a", 20, 20, true), None);
        // Historical 25% loss in the first window.
        assert_eq!(choice.recent_loss("a", 32, 8, true), Some(25));
        // Subsequent packets before the next 30-packet window completes hold the last window rate.
        assert_eq!(choice.recent_loss("a", 40, 8, true), Some(25));
        // Next clean 30-packet window clears loss to 0% and MUST stay 0% on packet 63!
        assert_eq!(choice.recent_loss("a", 62, 8, true), Some(0));
        assert_eq!(choice.recent_loss("a", 63, 8, true), Some(0));
        assert_eq!(choice.recent_loss("a", 92, 8, true), Some(0));
        // A sudden burst of loss shows up in the next window (15/30 = 50%).
        assert_eq!(choice.recent_loss("a", 122, 23, true), Some(50));
        // A fresh connection starting from a smaller counter anchors cleanly at its current count.
        assert_eq!(choice.recent_loss("a", 10, 0, true), None);
        assert_eq!(choice.recent_loss("a", 39, 0, true), None);
        assert_eq!(choice.recent_loss("a", 40, 0, true), Some(0));
    }

    #[test]
    fn plpmtud_probes_are_excluded_from_packet_loss() {
        // Exact 1280-MTU Tailscale / WireGuard startup: 52 sent, 9 oversized PLPMTUD probes sent
        // and dropped, 0 real data packets lost. Must report 0% loss and stay on 5 ms direct!
        let (sent, lost) = non_probe_counts(52, 9, 9, 9);
        assert_eq!((sent, lost), (43, 0));
        let choice = PathChoice::default();
        let rate = choice.recent_loss("ts", sent, lost, true);
        assert_eq!(rate, Some(0));
        assert_eq!(
            choose(&[path(false, 5, rate, true), path(true, 175, Some(0), false)]),
            Some(0)
        );

        // Real data loss (15 real lost + 9 PLPMTUD lost = 24 total lost out of 52 total sent)
        // still switches cleanly to relay (15 / 43 = 34% > TOO_LOSSY).
        let (sent2, lost2) = non_probe_counts(52, 9, 24, 9);
        assert_eq!((sent2, lost2), (43, 15));
        let rate2 = choice.recent_loss("ts-real-loss", sent2, lost2, true);
        assert_eq!(rate2, Some(34));
        assert_eq!(
            choose(&[path(false, 5, rate2, true), path(true, 175, Some(0), false)]),
            Some(1)
        );
    }

    #[test]
    fn counter_drop_anchors_fresh_window_instead_of_scoring_lifetime_totals() {
        // Exact production scenario from 17:08:36: aggregated tailscale counter stepped down
        // 1943 -> 1390 -> 55 as draining probe connections closed. Must NOT score 0..55!
        let choice = PathChoice::default();
        assert_eq!(choice.recent_loss("ts", 1943, 10, true), Some(0));
        assert_eq!(choice.recent_loss("ts", 1390, 9, true), None);
        assert_eq!(choice.recent_loss("ts", 55, 9, true), None);
        // After 30 new clean packets on the remaining connection (55 -> 85), reports 0%.
        assert_eq!(choice.recent_loss("ts", 84, 9, true), None);
        assert_eq!(choice.recent_loss("ts", 85, 9, true), Some(0));
    }

    #[test]
    fn demoted_backup_path_recovers_after_ten_clean_keepalives() {
        let choice = PathChoice::default();
        assert_eq!(choice.recent_loss("ts", 30, 8, true), Some(26));
        // Demoted to backup (`is_current = false`): holds 26% until 10 keep-alives complete.
        assert_eq!(choice.recent_loss("ts", 39, 8, false), Some(26));
        // 10/10 clean keep-alives -> clears to 0% in ~10s instead of 30s.
        assert_eq!(choice.recent_loss("ts", 40, 8, false), Some(0));

        // Even 1 lost packet out of 10 keep-alives stays 10% (> CLEAN 4%), keeping relay.
        let choice2 = PathChoice::default();
        assert_eq!(choice2.recent_loss("ts", 30, 8, true), Some(26));
        assert_eq!(choice2.recent_loss("ts", 40, 9, false), Some(10));
    }
}

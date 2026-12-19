use fastdesk_p2p::path_monitor::{PeerPathReport, ProbeState};
use fastdesk_proto::{PeerDevice, RouteCandidate, RouteKind};
use std::collections::HashMap;

pub fn find_peer_in_catalog(
    catalog: &HashMap<String, PeerDevice>,
    peer_key: &str,
) -> Option<PeerDevice> {
    if let Some(d) = catalog.get(peer_key) {
        return Some(d.clone());
    }
    let needle = peer_key.trim().to_lowercase();
    if needle.is_empty() {
        return None;
    }
    catalog
        .values()
        .find(|d| {
            d.name.to_lowercase() == needle
                || d.id.to_lowercase() == needle
                || d.ip.to_lowercase() == needle
                || d.endpoint_id
                    .as_deref()
                    .map(|e| e.to_lowercase() == needle)
                    .unwrap_or(false)
                || d.routes.iter().any(|r| r.target.to_lowercase() == needle)
        })
        .cloned()
}

/// Internal relay-region tokens that must never be shown to users.
fn is_internal_relay_region(region: &str) -> bool {
    matches!(
        region.trim(),
        "" | "p2p-direct" | "p2p-relay" | "iroh-relay" | "custom-relay" | "disabled"
    )
}

/// User-facing route names. There are exactly four kinds of path, named the same everywhere:
/// 局域网直连 (same network), P2P 直连 (FastDesk's own UDP hole punching), Tailscale (through the
/// Tailscale network, which itself may be direct or use a DERP relay), and 中继 (forwarded by a
/// FastDesk relay server).
pub fn route_label_for_kind(kind: RouteKind, link_mode: &str, relay_region: &str) -> String {
    match kind {
        RouteKind::LanDirect => "局域网直连".into(),
        RouteKind::P2pDirect => match link_mode {
            "lan" => "P2P 直连 · 局域网".into(),
            "tailscale" => "P2P 直连 · 经 Tailscale".into(),
            "relay" => "P2P 未打通 · 经中继".into(),
            _ => "P2P 直连".into(),
        },
        RouteKind::Tailscale => match link_mode {
            "lan" => "Tailscale · 局域网".into(),
            "relay" => {
                if is_internal_relay_region(relay_region) {
                    "Tailscale · DERP 中继".into()
                } else {
                    format!("Tailscale · DERP 中继 ({relay_region})")
                }
            }
            _ => "Tailscale 直连".into(),
        },
        RouteKind::P2pRelay => {
            if is_internal_relay_region(relay_region) {
                "中继".into()
            } else {
                format!("中继 · {relay_region}")
            }
        }
        RouteKind::Auto => "自动优选".into(),
    }
}

/// Overlay the live path view from the background monitor onto a peer's route candidates.
///
/// The P2P direct route is only offered once a direct path has actually carried packets, with
/// that path's own RTT; until then it is shown as punching or not punched, with the reason. The
/// relay route that the monitor's connection uses gets its end-to-end relayed RTT.
pub fn apply_live_paths(dev: &mut PeerDevice, report: &PeerPathReport) {
    let online = dev.online;
    if let Some(cand) = dev
        .routes
        .iter_mut()
        .find(|r| r.kind == RouteKind::P2pDirect)
    {
        if let Some(d) = report.direct() {
            let mode = match d.kind {
                "lan" => "lan",
                "tailscale" => "tailscale",
                _ => "direct",
            };
            let addr = d.remote.clone().unwrap_or_default();
            cand.available = online;
            cand.rtt_ms = d.rtt_ms;
            cand.link_mode = mode.into();
            cand.label = route_label_for_kind(RouteKind::P2pDirect, mode, "");
            cand.detail = match mode {
                "lan" => format!("局域网内 UDP 直连 · {addr}"),
                "tailscale" => format!("UDP 直连，走 Tailscale 网卡 · {addr}"),
                _ => format!("UDP 打洞成功 · {addr}"),
            };
        } else {
            cand.available = false;
            cand.rtt_ms = None;
            cand.link_mode = "direct".into();
            cand.label = route_label_for_kind(RouteKind::P2pDirect, "direct", "");
            cand.detail = if !online {
                "设备当前离线".into()
            } else {
                match report.state {
                    ProbeState::Up if report.punch_blocked() => {
                        "未打通：两端网络不支持 UDP 打洞（常见于对称型或运营商级 NAT），可用中继或 Tailscale".into()
                    }
                    ProbeState::Up => format!("正在打洞（已 {} 秒）", report.up_secs),
                    ProbeState::Connecting => "正在建立探测连接".into(),
                    ProbeState::Failed => "探测连接失败，稍后自动重试".into(),
                }
            };
        }
    }
    if let Some(relay) = report.relay() {
        let (Some(url), Some(rtt)) = (relay.remote.as_deref(), relay.rtt_ms) else {
            return;
        };
        let norm = fastdesk_proto::normalize_relay_url(url);
        if let Some(cand) = dev.routes.iter_mut().find(|r| {
            r.kind == RouteKind::P2pRelay
                && r.relay_url
                    .as_deref()
                    .map(fastdesk_proto::normalize_relay_url)
                    .as_deref()
                    == Some(norm.as_str())
        }) {
            cand.rtt_ms = Some(rtt);
            if online {
                cand.available = true;
            }
        }
    }
}

pub fn ui_lane_for_route(kind: RouteKind, link_mode: &str) -> String {
    match kind {
        RouteKind::LanDirect => "lan".into(),
        RouteKind::P2pDirect => match link_mode {
            "lan" => "lan".into(),
            "relay" => "relay".into(),
            _ => "direct".into(),
        },
        RouteKind::Tailscale => {
            if link_mode == "relay" {
                "relay".into()
            } else {
                "tailscale".into()
            }
        }
        RouteKind::P2pRelay => "relay".into(),
        RouteKind::Auto => match link_mode {
            "lan" | "direct" | "tailscale" | "relay" => link_mode.to_string(),
            _ => "direct".into(),
        },
    }
}

/// Decide whether a probed alternate candidate route is strictly better than the active session route.
/// Anti-flap: requires relay -> direct recovery, or >=30% and >=10ms RTT improvement on slow links.
pub fn should_offer_upgrade(
    cur_kind: RouteKind,
    cur_link_mode: &str,
    cur_rtt: Option<u32>,
    cand: &RouteCandidate,
) -> bool {
    if !cand.available || cand.kind == cur_kind || cand.kind == RouteKind::Auto {
        return false;
    }
    // Never propose downgrading to a relay route
    if cand.kind == RouteKind::P2pRelay || cand.link_mode == "relay" {
        return false;
    }

    let cur_is_relay = cur_kind == RouteKind::P2pRelay || cur_link_mode == "relay";
    if cur_is_relay {
        // Any healthy direct route (LAN, Tailscale direct, P2P direct) is strictly better than relay
        return true;
    }

    // If already on a fast direct path, only suggest upgrading if current RTT is noticeably slow
    // and the new route cuts latency by >= 30% and at least 10ms (e.g., 45ms P2P -> 2ms LAN).
    let Some(cur_ms) = cur_rtt else {
        return false;
    };
    let Some(cand_ms) = cand.rtt_ms else {
        return false;
    };
    cur_ms >= 20 && cand_ms * 10 <= cur_ms * 7 && cur_ms.saturating_sub(cand_ms) >= 10
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastdesk_p2p::tunnel::PathSample;

    fn mk_cand(kind: RouteKind, mode: &str, rtt: Option<u32>, avail: bool) -> RouteCandidate {
        RouteCandidate {
            id: kind.as_str().into(),
            kind,
            label: kind.display_name().into(),
            target: "100.1.2.3".into(),
            detail: String::new(),
            link_mode: mode.into(),
            available: avail,
            rtt_ms: rtt,
            media_port: 37989,
            sidecar_port: 27995,
            relay_url: None,
            relay_region: String::new(),
            direct_addrs: Vec::new(),
        }
    }

    #[test]
    fn offers_upgrade_from_relay_to_any_direct_route() {
        let ts_direct = mk_cand(RouteKind::Tailscale, "direct", Some(4), true);
        let p2p_direct = mk_cand(RouteKind::P2pDirect, "direct", Some(8), true);
        let ts_relay = mk_cand(RouteKind::Tailscale, "relay", Some(40), true);
        assert!(should_offer_upgrade(
            RouteKind::P2pRelay,
            "relay",
            Some(50),
            &ts_direct
        ));
        assert!(should_offer_upgrade(
            RouteKind::P2pRelay,
            "relay",
            Some(50),
            &p2p_direct
        ));
        assert!(!should_offer_upgrade(
            RouteKind::P2pRelay,
            "relay",
            Some(50),
            &ts_relay
        ));
    }

    #[test]
    fn suppresses_minor_jitter_on_fast_direct_link() {
        let lan = mk_cand(RouteKind::LanDirect, "lan", Some(2), true);
        // Already at 4ms Tailscale direct -> do not annoy user for 2ms diff
        assert!(!should_offer_upgrade(
            RouteKind::Tailscale,
            "direct",
            Some(4),
            &lan
        ));
        // But from 38ms direct -> 2ms LAN IS a meaningful upgrade
        assert!(should_offer_upgrade(
            RouteKind::P2pDirect,
            "direct",
            Some(38),
            &lan
        ));
    }
    fn mk_dev(routes: Vec<RouteCandidate>) -> PeerDevice {
        PeerDevice {
            id: "ep".into(),
            name: "host".into(),
            os: fastdesk_proto::OsKind::Windows,
            ip: "ep".into(),
            media_port: 37989,
            sidecar_port: 27995,
            online: true,
            is_self: false,
            host_ready: true,
            codec_summary: String::new(),
            transport_kind: String::new(),
            link_mode: String::new(),
            relay_region: String::new(),
            rtt_ms: None,
            endpoint_id: Some("ep".into()),
            direct_addrs: Vec::new(),
            relay_url: None,
            ssh_user: None,
            routes,
            preferred_route: RouteKind::Auto,
            preferred_relay_url: None,
            mac_addrs: Vec::new(),
        }
    }

    fn path(kind: &'static str, rtt: Option<u32>, remote: &str, selected: bool) -> PathSample {
        PathSample {
            kind,
            rtt_ms: rtt,
            remote: Some(remote.into()),
            selected,
        }
    }

    fn relay_cand(url: &str, rtt: Option<u32>) -> RouteCandidate {
        let mut c = mk_cand(RouteKind::P2pRelay, "relay", rtt, true);
        c.relay_url = Some(url.into());
        c
    }

    #[test]
    fn unpunched_p2p_is_not_offered_and_never_shows_a_fake_rtt() {
        let mut dev = mk_dev(vec![
            mk_cand(RouteKind::P2pDirect, "direct", None, true),
            relay_cand("http://203.0.113.10:3340", Some(9)),
        ]);
        let report = PeerPathReport {
            state: ProbeState::Up,
            paths: vec![
                path("relay", Some(41), "http://203.0.113.10:3340", true),
                path("direct", None, "198.51.100.7:5000", false),
            ],
            up_secs: 2,
            ..Default::default()
        };
        apply_live_paths(&mut dev, &report);
        let p2p = dev
            .routes
            .iter()
            .find(|r| r.kind == RouteKind::P2pDirect)
            .unwrap();
        assert!(!p2p.available);
        assert_eq!(p2p.rtt_ms, None);
        assert!(p2p.detail.starts_with("正在打洞"));
        // The relay route shows the end-to-end relayed RTT, not just the ping to the server.
        let relay = dev
            .routes
            .iter()
            .find(|r| r.kind == RouteKind::P2pRelay)
            .unwrap();
        assert_eq!(relay.rtt_ms, Some(41));
        // Auto must therefore pick the relay route instead of an unmeasured P2P route.
        let best = fastdesk_transport::select_best_route(&dev.routes, RouteKind::Auto).unwrap();
        assert_eq!(best.kind, RouteKind::P2pRelay);
    }

    #[test]
    fn punched_p2p_gets_its_own_rtt_and_a_clear_name() {
        let mut dev = mk_dev(vec![
            mk_cand(RouteKind::P2pDirect, "direct", None, false),
            mk_cand(RouteKind::Tailscale, "direct", Some(52), true),
        ]);
        let report = PeerPathReport {
            state: ProbeState::Up,
            paths: vec![
                path("relay", Some(44), "http://203.0.113.10:3340", false),
                path("direct", Some(31), "198.51.100.7:5000", true),
            ],
            up_secs: 4,
            ..Default::default()
        };
        apply_live_paths(&mut dev, &report);
        let p2p = dev
            .routes
            .iter()
            .find(|r| r.kind == RouteKind::P2pDirect)
            .unwrap();
        assert!(p2p.available);
        assert_eq!(p2p.rtt_ms, Some(31));
        assert_eq!(p2p.label, "P2P 直连");
        let best = fastdesk_transport::select_best_route(&dev.routes, RouteKind::Auto).unwrap();
        assert_eq!(best.kind, RouteKind::P2pDirect);
    }

    #[test]
    fn p2p_over_tailscale_address_is_named_as_such() {
        let mut dev = mk_dev(vec![mk_cand(RouteKind::P2pDirect, "direct", None, false)]);
        let report = PeerPathReport {
            state: ProbeState::Up,
            paths: vec![path("tailscale", Some(48), "100.101.102.103:5000", true)],
            up_secs: 1,
            ..Default::default()
        };
        apply_live_paths(&mut dev, &report);
        let p2p = &dev.routes[0];
        assert_eq!(p2p.label, "P2P 直连 · 经 Tailscale");
        assert_eq!(p2p.link_mode, "tailscale");
        assert_eq!(p2p.rtt_ms, Some(48));
    }

    #[test]
    fn long_relay_only_probe_reports_not_punched() {
        let mut dev = mk_dev(vec![mk_cand(RouteKind::P2pDirect, "direct", None, true)]);
        let report = PeerPathReport {
            state: ProbeState::Up,
            paths: vec![path("relay", Some(60), "http://203.0.113.10:3340", true)],
            up_secs: fastdesk_p2p::path_monitor::PUNCH_GRACE.as_secs() + 1,
            ..Default::default()
        };
        apply_live_paths(&mut dev, &report);
        assert!(dev.routes[0].detail.starts_with("未打通"));
        assert!(!dev.routes[0].available);
    }

    #[test]
    fn labels_never_expose_internal_relay_tokens() {
        for token in ["iroh-relay", "custom-relay", "p2p-relay", "p2p-direct", ""] {
            assert_eq!(
                route_label_for_kind(RouteKind::P2pRelay, "relay", token),
                "中继"
            );
            assert_eq!(
                route_label_for_kind(RouteKind::Tailscale, "relay", token),
                "Tailscale · DERP 中继"
            );
        }
        assert_eq!(
            route_label_for_kind(RouteKind::P2pRelay, "relay", "深圳"),
            "中继 · 深圳"
        );
        assert_eq!(
            route_label_for_kind(RouteKind::Tailscale, "relay", "hkg"),
            "Tailscale · DERP 中继 (hkg)"
        );
    }
}

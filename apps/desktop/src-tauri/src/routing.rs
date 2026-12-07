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

pub fn route_label_for_kind(kind: RouteKind, link_mode: &str, relay_region: &str) -> String {
    match kind {
        RouteKind::LanDirect => {
            if link_mode == "campus" {
                "校园内网直连".into()
            } else {
                "局域网直连".into()
            }
        }
        RouteKind::P2pDirect => match link_mode {
            "lan" => "FastDesk P2P · 局域网".into(),
            "campus" => "FastDesk P2P · 校园直连".into(),
            "relay" => "FastDesk P2P (中继)".into(),
            _ => "FastDesk P2P 直连".into(),
        },
        RouteKind::Tailscale => match link_mode {
            "lan" => "Tailscale 局域网".into(),
            "campus" => "Tailscale 校园直连".into(),
            "relay" => {
                if relay_region.is_empty() || relay_region == "p2p-direct" {
                    "Tailscale 中继".into()
                } else {
                    format!("Tailscale 中继 ({relay_region})")
                }
            }
            _ => "Tailscale 直连".into(),
        },
        RouteKind::P2pRelay => {
            if !relay_region.is_empty()
                && relay_region != "p2p-direct"
                && relay_region != "custom-relay"
            {
                format!("加密中继 ({relay_region})")
            } else {
                "加密中继 (Relay)".into()
            }
        }
        RouteKind::Auto => "自动优选".into(),
    }
}

pub fn ui_lane_for_route(kind: RouteKind, link_mode: &str) -> String {
    match kind {
        RouteKind::LanDirect => {
            if link_mode == "campus" {
                "campus".into()
            } else {
                "lan".into()
            }
        }
        RouteKind::P2pDirect => match link_mode {
            "lan" => "lan".into(),
            "campus" => "campus".into(),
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
        RouteKind::Auto => link_mode.to_string(),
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
        // Any healthy direct route (LAN, Tailscale direct/campus, P2P direct) is strictly better than relay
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
            media_port: 27989,
            sidecar_port: 27995,
            relay_url: None,
            relay_region: String::new(),
            direct_addrs: Vec::new(),
        }
    }

    #[test]
    fn offers_upgrade_from_relay_to_any_direct_route() {
        let ts_direct = mk_cand(RouteKind::Tailscale, "campus", Some(4), true);
        let p2p_direct = mk_cand(RouteKind::P2pDirect, "direct", Some(8), true);
        let ts_relay = mk_cand(RouteKind::Tailscale, "relay", Some(40), true);
        assert!(should_offer_upgrade(RouteKind::P2pRelay, "relay", Some(50), &ts_direct));
        assert!(should_offer_upgrade(RouteKind::P2pRelay, "relay", Some(50), &p2p_direct));
        assert!(!should_offer_upgrade(RouteKind::P2pRelay, "relay", Some(50), &ts_relay));
    }

    #[test]
    fn suppresses_minor_jitter_on_fast_direct_link() {
        let lan = mk_cand(RouteKind::LanDirect, "lan", Some(2), true);
        // Already at 4ms Tailscale campus direct -> do not annoy user for 2ms diff
        assert!(!should_offer_upgrade(RouteKind::Tailscale, "campus", Some(4), &lan));
        // But from 38ms direct -> 2ms LAN IS a meaningful upgrade
        assert!(should_offer_upgrade(RouteKind::P2pDirect, "direct", Some(38), &lan));
    }
}

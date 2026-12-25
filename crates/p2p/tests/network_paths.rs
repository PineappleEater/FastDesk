//! Looks at the real network of this computer, so it only runs when asked to:
//! `cargo test -p fastdesk-p2p --test network_paths -- --ignored --nocapture`

use fastdesk_p2p::stun::{compare_udp_paths, prefers_physical};
use fastdesk_p2p::tunnel::{NodeOptions, P2pNode};
use fastdesk_transport::net_bypass::inspect_network_bypass;

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn shows_which_adapter_direct_connections_use() {
    let report = inspect_network_bypass();
    println!("vpn on: {}, adapters {:?}, other subnets {}", report.vpn_active, report.vpn_ifaces.len(), report.tunnel_subnets.len());
    let Some(nic) = report.primary_nic.clone() else { return };
    let (physical, system) = compare_udp_paths(nic.clone()).await;
    println!("outside the VPN {:?} ms, through it {:?} ms", physical.values(), system.values());
    println!("avoid the VPN: {}", prefers_physical(&physical, &system, false));

    let key = std::env::temp_dir().join(format!("fastdesk-network-paths-{}.key", std::process::id()));
    let started = std::time::Instant::now();
    let node = P2pNode::bind(NodeOptions { key_path: Some(key.clone()), ..NodeOptions::default() }).await.unwrap();
    println!("ready after {:?}, on the physical adapter: {}", started.elapsed(), node.bound_physical_ip == Some(nic.ip));
    let bound = node.endpoint.bound_sockets();
    println!("{} addresses bound, {} of them to one adapter", bound.len(), bound.iter().filter(|a| !a.ip().is_unspecified()).count());
    assert!(!node.network_changed());
    node.endpoint.close().await;
    let _ = std::fs::remove_file(key);
}

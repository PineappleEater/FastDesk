//! Dials past connections that died with the other computer.
//!
//! iroh sends every packet for a peer along the path its open connections chose, including the
//! first packets of a new connection. After the peer restarts or moves to another network, the
//! old connections take 15 seconds to expire, and until then a new dial goes nowhere.

use iroh::endpoint::{ConnectError, Connection, WeakConnectionHandle};
use iroh::{Endpoint, EndpointAddr, EndpointId};
use std::sync::Mutex;
use std::time::Duration;

/// An open connection receives a keep-alive reply every second.
const SILENCE: Duration = Duration::from_millis(2200);

static OPEN: Mutex<Vec<(EndpointId, WeakConnectionHandle)>> = Mutex::new(Vec::new());

fn auth_acks(c: &Connection) -> u64 {
    let s = c.stats();
    s.frame_rx.acks.saturating_add(s.frame_rx.path_acks)
}

fn open_to(peer: EndpointId) -> Vec<(Connection, u64)> {
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    open.retain(|(_, c)| c.upgrade().is_some_and(|c| c.close_reason().is_none()));
    open.iter()
        .filter(|(to, _)| *to == peer)
        .filter_map(|(_, c)| c.upgrade())
        .map(|c| {
            let acks = auth_acks(&c);
            (c, acks)
        })
        .collect()
}

pub(crate) fn track(conn: &Connection) {
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    open.retain(|(_, c)| c.upgrade().is_some_and(|c| c.close_reason().is_none()));
    open.push((conn.remote_id(), conn.weak_handle()));
}

/// Connects, and starts over once if the peer stays silent on this dial and on every connection
/// that was already open. Those are closed first. The caller sets the overall time limit.
pub(crate) async fn connect(endpoint: &Endpoint, to: EndpointAddr, alpn: &[u8]) -> Result<Connection, ConnectError> {
    let before = open_to(to.id);
    let conn = if before.is_empty() {
        endpoint.connect(to, alpn).await?
    } else {
        let mut first = Box::pin(endpoint.connect(to.clone(), alpn));
        match tokio::time::timeout(SILENCE, &mut first).await {
            Ok(result) => result?,
            Err(_) if before.iter().any(|(c, received)| auth_acks(c) > *received) => first.await?,
            Err(_) => {
                drop(first);
                crate::diag::note(&format!("closed {} silent connections and dialed again", before.len()));
                for (old, _) in &before {
                    old.close(0u32.into(), b"peer silent");
                }
                // iroh forgets the old path once it has seen the last of them close.
                for (old, _) in &before {
                    old.closed().await;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
                endpoint.connect(to, alpn).await?
            }
        }
    };
    track(&conn);
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::endpoint::presets;
    use iroh::SecretKey;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    const ALPN: &[u8] = b"fastdesk-test/stale";
    const HOST: &str = "FASTDESK_TEST_STALE_HOST";

    async fn endpoint(key: Option<SecretKey>) -> Endpoint {
        let mut transport = iroh::endpoint::QuicTransportConfig::builder();
        transport = transport.default_path_keep_alive_interval(crate::tunnel::PATH_KEEPALIVE_INTERVAL);
        let mut builder = Endpoint::builder(presets::Minimal).transport_config(transport.build()).alpns(vec![ALPN.to_vec()]);
        if let Some(key) = key {
            builder = builder.secret_key(key);
        }
        builder.bind().await.unwrap()
    }

    /// The host runs in its own process, so that killing it closes nothing.
    fn start_host() -> (Child, EndpointAddr) {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["stale::tests::reaches_a_host_that_was_killed_and_started_again", "--exact", "--nocapture"])
            .env(HOST, "1")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let port = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .find_map(|line| line.unwrap().split_once("stale-host-port ").map(|(_, port)| port.trim().parse::<u16>().unwrap()))
            .unwrap();
        let addr = EndpointAddr::new(key().public()).with_ip_addr(([127, 0, 0, 1], port).into());
        (child, addr)
    }

    fn key() -> SecretKey {
        SecretKey::from_bytes(&[7; 32])
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn reaches_a_host_that_was_killed_and_started_again() {
        if std::env::var_os(HOST).is_some() {
            let host = endpoint(Some(key())).await;
            let port = host.bound_sockets().into_iter().find(|a| a.is_ipv4()).unwrap().port();
            println!("stale-host-port {port}");
            let mut kept = Vec::new();
            while let Some(incoming) = host.accept().await {
                kept.push(incoming.await);
            }
            return;
        }
        let client = endpoint(None).await;
        let (mut host, addr) = start_host();
        let old = connect(&client, addr, ALPN).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        host.kill().unwrap();
        host.wait().unwrap();

        let (mut host, addr) = start_host();
        let started = Instant::now();
        let new = tokio::time::timeout(Duration::from_secs(8), connect(&client, addr, ALPN)).await;
        let took = started.elapsed();
        host.kill().unwrap();
        host.wait().unwrap();
        assert!(new.expect("the new dial still follows the dead connection").is_ok());
        assert!(old.close_reason().is_some());
        assert!(took < Duration::from_secs(5), "{took:?}");
    }
}

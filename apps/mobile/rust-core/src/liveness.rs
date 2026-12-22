//! Notices a dead link long before QUIC's own idle timeout (15 to 30 seconds).

use iroh::endpoint::{Connection, ConnectionError};
use std::time::Duration;

/// A host that answers is asked every `CALM`. One that does not is asked again
/// sooner, and given up on after `LIMIT` unanswered probes: 5 to 7 seconds.
const CALM: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(1);
const LIMIT: u32 = 4;

/// Counts probes, not wall time, so a phone that just woke up gives the host a
/// fair chance to answer. Any datagram counts. QUIC acknowledges a probe even
/// while the host is busy switching displays.
pub(crate) struct Liveness {
    received: u64,
    silent: u32,
}

impl Liveness {
    pub fn new(received: u64) -> Self {
        Self { received, silent: 0 }
    }

    pub fn wait(&self) -> Duration {
        if self.silent == 0 { CALM } else { RETRY }
    }

    /// Call once per `wait`, before the next probe. Returns true when the link is dead.
    pub fn lost(&mut self, received: u64) -> bool {
        self.silent = if received == self.received { self.silent + 1 } else { 0 };
        self.received = received;
        self.silent >= LIMIT
    }
}

pub(crate) fn received(connection: &Connection) -> u64 {
    connection.stats().udp_rx.datagrams
}

/// The host turned this device away: it is paused, or the device or password is
/// no longer accepted. Trying again would not help. See the close codes in core-proto.
pub(crate) fn refused(reason: &ConnectionError) -> bool {
    matches!(reason, ConnectionError::ApplicationClosed(close)
        if matches!(u64::from(close.error_code), 3 | 4))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::endpoint::presets;
    use iroh::{Endpoint, EndpointAddr, TransportAddr};
    use std::net::Ipv4Addr;
    use std::sync::mpsc;
    use std::time::Instant;

    const ALPN: &[u8] = b"fastdesk-liveness-test";

    async fn endpoint(alpns: Vec<Vec<u8>>) -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .alpns(alpns)
            .bind_addr((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .bind()
            .await
            .unwrap()
    }

    #[test]
    fn only_consecutive_silence_counts() {
        let mut l = Liveness::new(10);
        assert_eq!(l.wait(), CALM);
        for _ in 0..LIMIT - 1 {
            assert!(!l.lost(10));
            assert_eq!(l.wait(), RETRY);
        }
        assert!(!l.lost(11));
        assert_eq!(l.wait(), CALM);
        for _ in 0..LIMIT - 1 {
            assert!(!l.lost(11));
        }
        assert!(l.lost(11));
    }

    // The host lives on its own thread, so the test can freeze it without a goodbye.
    #[tokio::test]
    async fn a_frozen_host_is_noticed_and_a_quiet_one_is_not() {
        let (addr_tx, addr_rx) = mpsc::channel();
        let (freeze_tx, freeze_rx) = mpsc::channel::<()>();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let host = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async move {
                let server = endpoint(vec![ALPN.to_vec()]).await;
                let port = server.bound_sockets()[0].port();
                addr_tx.send((server.id(), port)).unwrap();
                let conn = server.accept().await.unwrap().await.unwrap();
                // Never reads or answers: QUIC alone keeps the link alive.
                while freeze_rx.try_recv().is_err() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                done_rx.recv().unwrap();
                drop(conn);
            });
        });
        let (id, port) = addr_rx.recv().unwrap();
        let client = endpoint(vec![]).await;
        let addr = EndpointAddr::from_parts(id, [TransportAddr::Ip((Ipv4Addr::LOCALHOST, port).into())]);
        let conn = client.connect(addr, ALPN).await.unwrap();
        let mut stream = conn.open_uni().await.unwrap();

        let mut l = Liveness::new(received(&conn));
        for _ in 0..3 {
            stream.write_all(b"ping").await.unwrap();
            tokio::time::sleep(l.wait()).await;
            assert!(!l.lost(received(&conn)));
            assert_eq!(l.wait(), CALM);
        }

        freeze_tx.send(()).unwrap();
        let frozen = Instant::now();
        loop {
            stream.write_all(b"ping").await.unwrap();
            tokio::time::sleep(l.wait()).await;
            if l.lost(received(&conn)) {
                break;
            }
        }
        let took = frozen.elapsed();
        assert!(took <= CALM * 2 + RETRY * LIMIT, "{took:?}");
        assert!(conn.close_reason().is_none(), "QUIC noticed first");
        done_tx.send(()).unwrap();
        host.join().unwrap();
    }

    #[tokio::test]
    async fn only_a_refusal_stops_retrying() {
        for (code, want) in [(0u32, false), (3, true), (4, true), (5, false)] {
            let server = endpoint(vec![ALPN.to_vec()]).await;
            let client = endpoint(vec![]).await;
            let addr = EndpointAddr::from_parts(
                server.id(),
                [TransportAddr::Ip((Ipv4Addr::LOCALHOST, server.bound_sockets()[0].port()).into())],
            );
            let (conn, peer) = tokio::join!(client.connect(addr, ALPN), async {
                server.accept().await.unwrap().await.unwrap()
            });
            let conn = conn.unwrap();
            peer.close(code.into(), b"test");
            let reason = tokio::time::timeout(Duration::from_secs(3), conn.closed()).await.unwrap();
            assert_eq!(refused(&reason), want, "code {code}");
        }
    }
}

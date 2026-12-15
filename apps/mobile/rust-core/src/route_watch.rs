use iroh::endpoint::Connection;
#[cfg(target_os = "android")]
use iroh::Endpoint;
#[cfg(target_os = "android")]
use std::sync::OnceLock;
use tokio::sync::watch;
#[cfg(target_os = "android")]
use tokio::task::JoinHandle;

// Android's netwatch monitor needs a Java-side signal. iOS has an AF_ROUTE monitor.
#[cfg(target_os = "android")]
fn network_changes() -> &'static watch::Sender<()> {
    static CHANGES: OnceLock<watch::Sender<()>> = OnceLock::new();
    CHANGES.get_or_init(|| watch::channel(()).0)
}

#[cfg(target_os = "android")]
pub(crate) fn notify_network_change() {
    let _ = network_changes().send(());
}

#[cfg(target_os = "android")]
pub(crate) struct RouteWatch(JoinHandle<()>);

#[cfg(target_os = "android")]
impl RouteWatch {
    pub(crate) fn subscribe(endpoint: &Endpoint, connection: &Connection) -> Self {
        let endpoint = endpoint.clone();
        let connection = connection.clone();
        let changes = network_changes().subscribe();
        Self(tokio::spawn(async move {
            forward_route_changes(&connection, changes, async || {
                endpoint.network_change().await
            })
            .await;
        }))
    }

    pub(crate) fn abort(&self) {
        self.0.abort();
    }
}

#[cfg(target_os = "android")]
impl Drop for RouteWatch {
    fn drop(&mut self) {
        self.abort();
    }
}

async fn forward_route_changes(
    connection: &Connection,
    mut changes: watch::Receiver<()>,
    mut refresh: impl AsyncFnMut(),
) {
    // The watch channel coalesces queued signals. iroh's network monitor debounces
    // delivered signals before it checks local interfaces and updates QUIC paths.
    tokio::select! {
        biased;
        _ = connection.closed() => {}
        _ = async {
            while changes.changed().await.is_ok() {
                refresh().await;
            }
        } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::endpoint::presets;
    use iroh::{Endpoint, EndpointAddr, TransportAddr};
    use std::net::Ipv4Addr;
    use std::time::Duration;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn refresh_keeps_existing_stream_and_stops_on_connection_close() {
        tokio::time::timeout(Duration::from_secs(10), async {
            const ALPN: &[u8] = b"fastdesk-route-watch-test";
            let server = Endpoint::builder(presets::Minimal)
                .alpns(vec![ALPN.to_vec()])
                .clear_ip_transports()
                .bind_addr((Ipv4Addr::LOCALHOST, 0))
                .unwrap()
                .bind()
                .await
                .unwrap();
            let addr = EndpointAddr::from_parts(
                server.id(),
                [TransportAddr::Ip(server.bound_sockets()[0])],
            );
            let client = Endpoint::bind(presets::Minimal).await.unwrap();
            let (server_conn, client_conn) = tokio::join!(
                async { server.accept().await.unwrap().await.unwrap() },
                async { client.connect(addr, ALPN).await.unwrap() },
            );
            let (mut outgoing, _) = client_conn.open_bi().await.unwrap();
            outgoing.write_all(b"before").await.unwrap();
            let (_, mut incoming) = server_conn.accept_bi().await.unwrap();
            let mut buf = [0; 6];
            incoming.read_exact(&mut buf).await.unwrap();
            assert_eq!(&buf, b"before");

            let (changes, subscription) = watch::channel(());
            let (refreshed, mut refreshes) = mpsc::unbounded_channel();
            let endpoint = client.clone();
            let connection = client_conn.clone();
            let watch_task = tokio::spawn(async move {
                forward_route_changes(&connection, subscription, async || {
                    endpoint.network_change().await;
                    refreshed.send(()).unwrap();
                })
                .await;
            });
            for _ in 0..5 {
                changes.send(()).unwrap();
            }
            assert_eq!(refreshes.recv().await, Some(()));

            // Exercise the same stream after iroh's network monitor debounce.
            tokio::time::sleep(Duration::from_millis(300)).await;
            outgoing.write_all(b"after!").await.unwrap();
            incoming.read_exact(&mut buf).await.unwrap();
            assert_eq!(&buf, b"after!");
            assert!(client_conn.close_reason().is_none());

            client_conn.close(0u32.into(), b"test completed");
            changes.send(()).unwrap();
            watch_task.await.unwrap();
            assert_eq!(refreshes.recv().await, None);
            assert_eq!(changes.receiver_count(), 0);
            client.close().await;
            server.close().await;
        })
        .await
        .expect("route refresh test exceeded timeout");
    }
}

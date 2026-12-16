//! Offline QUIC datagram replay. Each connection has its own pair of loopback UDP sockets.

use std::{
    io,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};

use bytes::{BufMut, Bytes, BytesMut};
use fastdesk_p2p::phys_transport::encode_phys_addr;
use iroh::endpoint::{
    presets,
    transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit},
    Connection, NetReportConfig, PortmapperConfig,
};
use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr};
use iroh_base::CustomAddr;
use n0_watcher::Watchable;
use tokio::{
    io::ReadBuf,
    net::UdpSocket,
    time::{sleep_until, timeout, timeout_at, Instant},
};

const ALPN: &[u8] = b"fastdesk-multipath-lab/1";
const IO_TIMEOUT: Duration = Duration::from_secs(10);
const REPLAY_WINDOW: usize = 16;
const SEQUENCE_LEN: usize = 4;

#[derive(Debug, Default)]
struct Impairment {
    delay: Duration,
    blackhole_until: Option<Instant>,
    delayed: usize,
    dropped: usize,
}

#[derive(Debug)]
struct LinkSender {
    udp: Arc<UdpSocket>,
    peer: SocketAddrV4,
    peer_addr: CustomAddr,
    impairment: Mutex<Impairment>,
}

impl CustomSender for LinkSender {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        addr == &self.peer_addr
    }

    fn poll_send(
        &self,
        cx: &mut Context<'_>,
        dst: &CustomAddr,
        _src: Option<&CustomAddr>,
        transmit: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        if !self.is_valid_send_addr(dst) || transmit.segment_size.is_some() {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected an unsegmented transmit to this loopback peer",
            )));
        }

        let now = Instant::now();
        let mut impairment = self.impairment.lock().unwrap();
        if impairment.blackhole_until.is_some_and(|until| now < until) {
            impairment.dropped += 1;
            return Poll::Ready(Ok(()));
        }
        if impairment.delay.is_zero() {
            drop(impairment);
            return self
                .udp
                .poll_send_to(cx, transmit.contents, self.peer.into())
                .map_ok(|_| ());
        }

        impairment.delayed += 1;
        let release_at = now + impairment.delay;
        let udp = Arc::downgrade(&self.udp);
        let peer = self.peer;
        let packet = Bytes::copy_from_slice(transmit.contents);
        tokio::spawn(async move {
            sleep_until(release_at).await;
            // A failed UDP write here is visible to the caller as a replay timeout.
            if let Some(udp) = udp.upgrade() {
                let _ = udp.send_to(&packet, peer).await;
            }
        });
        Poll::Ready(Ok(()))
    }
}

#[derive(Debug)]
struct LinkEndpoint {
    local: Watchable<Vec<CustomAddr>>,
    addr: CustomAddr,
    sender: Arc<LinkSender>,
}

impl CustomEndpoint for LinkEndpoint {
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.local.watch()
    }

    fn create_sender(&self) -> Arc<dyn CustomSender> {
        self.sender.clone()
    }

    fn poll_recv(
        &mut self,
        cx: &mut Context<'_>,
        bufs: &mut [io::IoSliceMut<'_>],
        metas: &mut [noq_udp::RecvMeta],
        infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        let mut count = 0;
        while count < bufs.len() {
            let mut buf = ReadBuf::new(&mut bufs[count]);
            match self.sender.udp.poll_recv_from(cx, &mut buf) {
                Poll::Ready(Ok(addr)) if addr == SocketAddr::V4(self.sender.peer) => {
                    let len = buf.filled().len();
                    let mut meta = noq_udp::RecvMeta::default();
                    meta.addr = addr;
                    meta.len = len;
                    meta.stride = len;
                    metas[count] = meta;
                    infos[count] =
                        RecvInfo::new(self.sender.peer_addr.clone(), Some(self.addr.clone()));
                    count += 1;
                }
                Poll::Ready(Ok(_)) => continue,
                Poll::Ready(Err(err)) => return Poll::Ready(Err(err)),
                Poll::Pending => break,
            }
        }
        if count == 0 && !bufs.is_empty() {
            Poll::Pending
        } else {
            Poll::Ready(Ok(count))
        }
    }
}

#[derive(Debug)]
struct LoopbackTransport {
    addr: CustomAddr,
    sender: Arc<LinkSender>,
}

impl CustomTransport for LoopbackTransport {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        Ok(Box::new(LinkEndpoint {
            local: Watchable::new(vec![self.addr.clone()]),
            addr: self.addr.clone(),
            sender: self.sender.clone(),
        }))
    }
}

struct Path {
    client: Connection,
    server: Connection,
    _endpoints: [Endpoint; 2],
    client_network: Arc<LinkSender>,
    exchange: tokio::sync::Mutex<()>,
}

impl Path {
    async fn open() -> Result<Self, String> {
        let (client_udp, client_addr) = bind_loopback().await?;
        let (server_udp, server_addr) = bind_loopback().await?;
        let (client_endpoint, client_network) =
            bind_endpoint(client_udp, client_addr, server_addr).await?;
        let (server_endpoint, _) = bind_endpoint(server_udp, server_addr, client_addr).await?;
        let destination = TransportAddr::Custom(encode_phys_addr(server_addr));
        let target = EndpointAddr::from_parts(server_endpoint.id(), [destination.clone()]);

        let (client, server) = tokio::try_join!(
            async {
                client_endpoint
                    .connect(target, ALPN)
                    .await
                    .map_err(|err| format!("loopback connect: {err}"))
            },
            async {
                server_endpoint
                    .accept()
                    .await
                    .ok_or("loopback endpoint closed before accept")?
                    .await
                    .map_err(|err| format!("loopback accept: {err}"))
            }
        )?;
        let path = Self {
            client,
            server,
            _endpoints: [client_endpoint, server_endpoint],
            client_network,
            exchange: tokio::sync::Mutex::new(()),
        };
        let ready = Bytes::from_static(b"ready");
        path.transfer(false, vec![ready.clone()]).await?;
        path.transfer(true, vec![ready]).await?;
        if !path
            .client
            .paths()
            .iter()
            .any(|candidate| candidate.is_selected() && candidate.remote_addr() == &destination)
        {
            return Err("iroh did not select this path's paired loopback socket".into());
        }
        Ok(path)
    }

    async fn transfer(&self, reverse: bool, payloads: Vec<Bytes>) -> Result<Vec<Bytes>, String> {
        let _exchange = self.exchange.lock().await;
        let (sender, receiver) = if reverse {
            (&self.server, &self.client)
        } else {
            (&self.client, &self.server)
        };
        timeout(IO_TIMEOUT, async {
            let mut delivered = Vec::with_capacity(payloads.len());
            // A bounded window keeps the OS and QUIC receive queues below saturation.
            for window in payloads.chunks(REPLAY_WINDOW) {
                let send = async {
                    for (index, payload) in window.iter().enumerate() {
                        let mut tagged = BytesMut::with_capacity(SEQUENCE_LEN + payload.len());
                        tagged.put_u32(index as u32);
                        tagged.extend_from_slice(payload);
                        sender
                            .send_datagram_wait(tagged.freeze())
                            .await
                            .map_err(|err| format!("iroh replay send: {err}"))?;
                    }
                    Ok(())
                };
                let receive = async {
                    let mut received = vec![None; window.len()];
                    for _ in window {
                        let datagram = receiver
                            .read_datagram()
                            .await
                            .map_err(|err| format!("iroh replay receive: {err}"))?;
                        let index = datagram
                            .get(..SEQUENCE_LEN)
                            .and_then(|prefix| prefix.try_into().ok())
                            .map(u32::from_be_bytes)
                            .ok_or("iroh replay datagram missing its sequence")?
                            as usize;
                        let payload = datagram.slice(SEQUENCE_LEN..);
                        if window.get(index) != Some(&payload) || received[index].is_some() {
                            return Err(format!("unexpected replay datagram at index {index}"));
                        }
                        received[index] = Some(payload);
                    }
                    Ok(received.into_iter().flatten())
                };
                let (_, received) = tokio::try_join!(send, receive)?;
                delivered.extend(received);
            }
            Ok(delivered)
        })
        .await
        .map_err(|_| "iroh replay timed out".to_owned())?
    }
}

async fn bind_loopback() -> Result<(Arc<UdpSocket>, SocketAddrV4), String> {
    let udp = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|err| format!("bind loopback UDP socket: {err}"))?;
    let addr = match udp.local_addr().map_err(|err| err.to_string())? {
        SocketAddr::V4(addr) => addr,
        SocketAddr::V6(_) => return Err("expected an IPv4 loopback socket".into()),
    };
    Ok((Arc::new(udp), addr))
}

async fn bind_endpoint(
    udp: Arc<UdpSocket>,
    addr: SocketAddrV4,
    peer: SocketAddrV4,
) -> Result<(Endpoint, Arc<LinkSender>), String> {
    let sender = Arc::new(LinkSender {
        udp,
        peer,
        peer_addr: encode_phys_addr(peer),
        impairment: Mutex::default(),
    });
    let transport = LoopbackTransport {
        addr: encode_phys_addr(addr),
        sender: sender.clone(),
    };
    let endpoint = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .clear_ip_transports()
        .relay_mode(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .net_report_config(NetReportConfig::minimal())
        .alpns(vec![ALPN.to_vec()])
        .add_custom_transport(Arc::new(transport))
        .bind()
        .await
        .map_err(|err| format!("bind loopback iroh endpoint: {err}"))?;
    Ok((endpoint, sender))
}

pub(super) struct PathPair([Path; 2]);

impl PathPair {
    pub(super) async fn open() -> Result<Self, String> {
        let (primary, secondary) = timeout(IO_TIMEOUT, async {
            tokio::try_join!(Path::open(), Path::open())
        })
        .await
        .map_err(|_| "dual iroh loopback setup timed out".to_owned())??;
        Ok(Self([primary, secondary]))
    }

    pub(super) async fn transfer(
        &self,
        path: usize,
        reverse: bool,
        payloads: Vec<Bytes>,
    ) -> Result<Vec<Bytes>, String> {
        self.0
            .get(path)
            .ok_or_else(|| format!("invalid loopback path {path}"))?
            .transfer(reverse, payloads)
            .await
            .map_err(|err| format!("loopback path {path}: {err}"))
    }
}

pub(super) async fn verify_paths() -> Result<(), String> {
    let paths = PathPair::open().await?;
    let [primary, secondary] = &paths.0;
    let delay = Duration::from_millis(50);
    secondary.client_network.impairment.lock().unwrap().delay = delay;
    let start = Instant::now();
    secondary
        .transfer(false, vec![Bytes::from_static(b"delayed")])
        .await?;
    let elapsed = start.elapsed();
    {
        let mut impairment = secondary.client_network.impairment.lock().unwrap();
        if impairment.delayed == 0 || elapsed < delay {
            return Err("secondary loopback path did not apply its 50 ms delay".into());
        }
        impairment.delay = Duration::ZERO;
    }

    let until = Instant::now() + Duration::from_millis(200);
    primary
        .client_network
        .impairment
        .lock()
        .unwrap()
        .blackhole_until = Some(until);
    timeout_at(
        until,
        primary
            .client
            .send_datagram_wait(Bytes::from_static(b"drop during blackout")),
    )
    .await
    .map_err(|_| "primary blackout probe could not enqueue its datagram")?
    .map_err(|err| format!("primary blackout probe send: {err}"))?;
    let (primary_receive, secondary_result) = tokio::join!(
        timeout_at(until, primary.server.read_datagram()),
        timeout_at(
            until,
            secondary.transfer(false, vec![Bytes::from_static(b"secondary stays up")])
        ),
    );
    secondary_result.map_err(|_| "secondary was unavailable in the primary blackout")??;
    if primary_receive.is_ok() || primary.client_network.impairment.lock().unwrap().dropped == 0 {
        return Err("primary loopback path did not drop traffic in its 200 ms blackout".into());
    }
    primary
        .transfer(false, vec![Bytes::from_static(b"primary recovers")])
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn dual_loopback_isolates_delay_and_blackout() {
        verify_paths().await.unwrap();
    }

    #[tokio::test]
    async fn both_paths_replay_multiple_windows_in_both_directions() {
        let pair = PathPair::open().await.unwrap();
        let payloads: Vec<_> = (0..(2 * REPLAY_WINDOW + 1))
            .map(|index| Bytes::from(vec![index as u8; 1102]))
            .collect();

        for path in 0..2 {
            for reverse in [false, true] {
                assert_eq!(
                    pair.transfer(path, reverse, payloads.clone())
                        .await
                        .unwrap(),
                    payloads
                );
            }
        }
    }
}

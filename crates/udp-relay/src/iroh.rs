//! The relay as a transport of an iroh endpoint.

use crate::client::UdpRelay;
use iroh::endpoint::transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit};
use iroh_base::CustomAddr;
use n0_watcher::Watchable;
use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    task::{Context, Poll},
};
use tokio::sync::mpsc;

const TRANSPORT_ID: u64 = 0x4644_5552;

/// The name of the relay that this address belongs to. None for other kinds of addresses.
pub fn relay_name(address: &CustomAddr) -> Option<&str> {
    parse(address).map(|(_, name)| name)
}

fn parse(address: &CustomAddr) -> Option<(u64, &str)> {
    let (link, name) = address.data().split_first_chunk().filter(|_| address.id() == TRANSPORT_ID)?;
    Some((u64::from_be_bytes(*link), std::str::from_utf8(name).ok()?))
}

#[derive(Debug)]
struct Way(Arc<UdpRelay>);

impl UdpRelay {
    /// For one endpoint at a time. A second one takes the packets over. The endpoint keeps the
    /// place at the relay.
    pub fn transport(self: &Arc<Self>) -> Arc<dyn CustomTransport> {
        Arc::new(Way(Arc::clone(self)))
    }

    /// The address of the device with this number, for iroh.
    pub fn address(&self, link: u64) -> CustomAddr {
        CustomAddr::from_parts(TRANSPORT_ID, &[&link.to_be_bytes(), self.name().as_bytes()].concat())
    }
}

impl CustomTransport for Way {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        Ok(Box::new(WayIn { relay: Arc::clone(&self.0), incoming: self.0.incoming(), nothing: Watchable::new(Vec::new()) }))
    }
}

#[derive(Debug)]
struct WayIn {
    relay: Arc<UdpRelay>,
    incoming: mpsc::Receiver<(u64, Vec<u8>)>,
    /// The address means nothing without the relay, so iroh does not need to publish it.
    nothing: Watchable<Vec<CustomAddr>>,
}

impl CustomEndpoint for WayIn {
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.nothing.watch()
    }

    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(WayOut(Arc::clone(&self.relay)))
    }

    fn poll_recv(
        &mut self,
        cx: &mut Context,
        bufs: &mut [io::IoSliceMut<'_>],
        metas: &mut [noq_udp::RecvMeta],
        recv_infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        let mut count = 0;
        while count < bufs.len() {
            match self.incoming.poll_recv(cx) {
                Poll::Ready(Some((from, packet))) if packet.len() <= bufs[count].len() => {
                    bufs[count][..packet.len()].copy_from_slice(&packet);
                    let mut meta = noq_udp::RecvMeta::default();
                    meta.addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0));
                    meta.len = packet.len();
                    meta.stride = packet.len();
                    metas[count] = meta;
                    recv_infos[count] = RecvInfo::new(self.relay.address(from), None);
                    count += 1;
                }
                Poll::Ready(Some(_)) => {}
                // Another endpoint took over.
                Poll::Ready(None) | Poll::Pending => break,
            }
        }
        if count > 0 || bufs.is_empty() {
            Poll::Ready(Ok(count))
        } else {
            Poll::Pending
        }
    }
}

#[derive(Debug)]
struct WayOut(Arc<UdpRelay>);

impl CustomSender for WayOut {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        parse(addr).is_some_and(|(_, name)| name == self.0.name())
    }

    fn poll_send(
        &self,
        _cx: &mut Context,
        dst: &CustomAddr,
        _src: Option<&CustomAddr>,
        transmit: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        let Some((to, _)) = parse(dst) else {
            return Poll::Ready(Err(io::Error::from(io::ErrorKind::InvalidInput)));
        };
        let size = transmit.segment_size.unwrap_or(transmit.contents.len()).max(1);
        for packet in transmit.contents.chunks(size) {
            self.0.send(to, packet);
        }
        Poll::Ready(Ok(()))
    }
}

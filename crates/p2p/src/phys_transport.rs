//! Physical-NIC custom QUIC UDP transport (`iroh` `CustomTransport`) bypassing Clash/VPN TUN
//! rules even for per-destination outbound packets on Windows (`IP_UNICAST_IF`) and macOS
//! (`IP_BOUND_IF`), and supporting dynamic promoted Birthday-Paradox punch sockets.

use fastdesk_transport::net_bypass::{bind_udp_with_physical_bypass, PhysicalNic};
use iroh::endpoint::transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit};
use iroh_base::CustomAddr;
use n0_watcher::Watchable;
use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex as StdMutex, RwLock as StdRwLock};
use std::task::{Context, Poll};
use tokio::sync::{broadcast, mpsc, Mutex as AsyncMutex};

pub const FASTDESK_PHYS_UDP_ID: u64 = 0x4644_5031;
pub const PUNCH_MAGIC_REQ: [u8; 8] = [0x00, 0xFD, b'P', b'U', b'N', b'C', b'H', b'1'];
pub const PUNCH_MAGIC_ACK: [u8; 8] = [0x00, 0xFD, b'P', b'U', b'N', b'C', b'H', b'2'];

#[derive(Debug, Clone)]
pub struct PunchPacket {
    pub from: SocketAddrV4,
    pub payload: Vec<u8>,
}

pub fn encode_phys_addr(sa: SocketAddrV4) -> CustomAddr {
    let oct = sa.ip().octets();
    let p = sa.port().to_be_bytes();
    CustomAddr::from_parts(
        FASTDESK_PHYS_UDP_ID,
        &[oct[0], oct[1], oct[2], oct[3], p[0], p[1]],
    )
}

pub fn decode_phys_addr(ca: &CustomAddr) -> Option<SocketAddrV4> {
    if ca.id() != FASTDESK_PHYS_UDP_ID {
        return None;
    }
    let data = ca.data();
    if data.len() != 6 {
        return None;
    }
    let ip = Ipv4Addr::new(data[0], data[1], data[2], data[3]);
    let port = u16::from_be_bytes([data[4], data[5]]);
    if port == 0 || ip.is_unspecified() {
        return None;
    }
    Some(SocketAddrV4::new(ip, port))
}

pub fn is_punch_packet(pkt: &[u8]) -> Option<bool> {
    if pkt.starts_with(&PUNCH_MAGIC_REQ) {
        Some(true)
    } else if pkt.starts_with(&PUNCH_MAGIC_ACK) {
        Some(false)
    } else {
        None
    }
}

fn is_stun_binding_response(pkt: &[u8]) -> bool {
    pkt.len() >= 20 && pkt[0] == 0x01 && pkt[1] == 0x01 && pkt[4..8] == [0x21, 0x12, 0xA4, 0x42]
}

struct PromotedSocketEntry {
    sock: Arc<tokio::net::UdpSocket>,
    forward_task: tokio::task::JoinHandle<()>,
}

impl Drop for PromotedSocketEntry {
    fn drop(&mut self) {
        self.forward_task.abort();
    }
}

struct Inner {
    nic: PhysicalNic,
    local_port: u16,
    primary_sock: Arc<tokio::net::UdpSocket>,
    punch_sockets: StdRwLock<HashMap<SocketAddrV4, PromotedSocketEntry>>,
    local_addrs_watch: Watchable<Vec<CustomAddr>>,
    external_addrs: StdRwLock<Vec<SocketAddrV4>>,
    punch_tx: broadcast::Sender<PunchPacket>,
    punched_tx: mpsc::Sender<(SocketAddrV4, Vec<u8>)>,
    punched_rx: StdMutex<Option<mpsc::Receiver<(SocketAddrV4, Vec<u8>)>>>,
    stun_sink: StdMutex<Option<mpsc::UnboundedSender<Vec<u8>>>>,
    stun_probe_lock: AsyncMutex<()>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FastDeskPhysTransportInner")
            .field("nic", &self.nic.name)
            .field("ip", &self.nic.ip)
            .field("local_port", &self.local_port)
            .finish()
    }
}

impl Inner {
    fn current_primary_custom_addr(&self) -> CustomAddr {
        if let Ok(ext) = self.external_addrs.read() {
            if let Some(&first) = ext.first() {
                return encode_phys_addr(first);
            }
        }
        encode_phys_addr(SocketAddrV4::new(self.nic.ip, self.local_port))
    }

    fn is_transient_udp_recv_err(err: &io::Error) -> bool {
        matches!(
            err.kind(),
            io::ErrorKind::WouldBlock
                | io::ErrorKind::Interrupted
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::ConnectionRefused
        )
    }
}

#[derive(Debug, Clone)]
pub struct FastDeskPhysTransport {
    inner: Arc<Inner>,
}

impl FastDeskPhysTransport {
    pub fn bind_on_nic(nic: PhysicalNic) -> io::Result<Self> {
        let std_sock = bind_udp_with_physical_bypass(nic.ip, Some(&nic))?;
        let sock_ref = socket2::SockRef::from(&std_sock);
        for &sz in &[4 * 1024 * 1024usize, 2 * 1024 * 1024, 1024 * 1024, 512 * 1024] {
            if sock_ref.set_recv_buffer_size(sz).is_ok() {
                break;
            }
        }
        for &sz in &[4 * 1024 * 1024usize, 2 * 1024 * 1024, 1024 * 1024, 512 * 1024] {
            if sock_ref.set_send_buffer_size(sz).is_ok() {
                break;
            }
        }
        let sock = Arc::new(tokio::net::UdpSocket::from_std(std_sock)?);
        let local_port = sock.local_addr()?.port();
        if local_port == 0 {
            return Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                "physical UDP socket bound to ephemeral port 0",
            ));
        }

        let init_addr = encode_phys_addr(SocketAddrV4::new(nic.ip, local_port));
        let (punch_tx, _) = broadcast::channel(256);
        let (punched_tx, punched_rx) = mpsc::channel(256);

        Ok(Self {
            inner: Arc::new(Inner {
                nic,
                local_port,
                primary_sock: sock,
                punch_sockets: StdRwLock::new(HashMap::new()),
                local_addrs_watch: Watchable::new(vec![init_addr]),
                external_addrs: StdRwLock::new(Vec::new()),
                punch_tx,
                punched_tx,
                punched_rx: StdMutex::new(Some(punched_rx)),
                stun_sink: StdMutex::new(None),
                stun_probe_lock: AsyncMutex::new(()),
            }),
        })
    }

    pub fn nic(&self) -> &PhysicalNic {
        &self.inner.nic
    }

    pub fn local_port(&self) -> u16 {
        self.inner.local_port
    }

    pub fn local_addr(&self) -> SocketAddrV4 {
        SocketAddrV4::new(self.inner.nic.ip, self.inner.local_port)
    }

    pub fn primary_socket(&self) -> Arc<tokio::net::UdpSocket> {
        Arc::clone(&self.inner.primary_sock)
    }

    pub fn external_addrs(&self) -> Vec<SocketAddrV4> {
        self.inner
            .external_addrs
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn advertised_addrs(&self) -> Vec<SocketAddrV4> {
        let mut out = self.external_addrs();
        let local = self.local_addr();
        if crate::stun::is_routable_public_ipv4(*local.ip()) || !local.ip().is_loopback() {
            if !out.contains(&local) {
                out.push(local);
            }
        }
        out
    }

    pub fn set_external_addrs(&self, addrs: Vec<SocketAddrV4>) {
        let mut clean_ext: Vec<SocketAddrV4> = Vec::new();
        for sa in addrs {
            let o = sa.ip().octets();
            let is_fake = o[0] == 198 && (o[1] == 18 || o[1] == 19);
            if sa.port() != 0 && !sa.ip().is_unspecified() && !is_fake && !clean_ext.contains(&sa)
            {
                clean_ext.push(sa);
            }
        }
        if let Ok(mut g) = self.inner.external_addrs.write() {
            *g = clean_ext.clone();
        }
        let mut custom_list: Vec<CustomAddr> = clean_ext.into_iter().map(encode_phys_addr).collect();
        let local_ca = encode_phys_addr(self.local_addr());
        if !custom_list.contains(&local_ca) {
            custom_list.push(local_ca);
        }
        let _ = self.inner.local_addrs_watch.set(custom_list);
    }

    pub fn subscribe_punch_inbox(&self) -> broadcast::Receiver<PunchPacket> {
        self.inner.punch_tx.subscribe()
    }

    pub async fn send_punch_raw(&self, dst: SocketAddrV4, payload: &[u8]) -> io::Result<usize> {
        self.inner
            .primary_sock
            .send_to(payload, SocketAddr::V4(dst))
            .await
    }

    /// Run a STUN probe directly on the live physical QUIC socket without racing `poll_recv`.
    pub async fn probe_stun_inband(&self) -> Option<crate::stun::StunPrebindResult> {
        let _guard = self.inner.stun_probe_lock.lock().await;
        let targets = crate::stun::resolve_stun_targets().await;
        if targets.is_empty() {
            return None;
        }

        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        struct SinkGuard<'a>(&'a Inner);
        impl Drop for SinkGuard<'_> {
            fn drop(&mut self) {
                if let Ok(mut g) = self.0.stun_sink.lock() {
                    *g = None;
                }
            }
        }
        if let Ok(mut g) = self.inner.stun_sink.lock() {
            *g = Some(tx);
        }
        let _sink_guard = SinkGuard(&self.inner);

        let mut tx_to_target: HashMap<[u8; 12], SocketAddrV4> = HashMap::new();
        let mut reqs: Vec<(SocketAddrV4, [u8; 12], [u8; 20])> = Vec::with_capacity(targets.len());
        for target in &targets {
            let tid: [u8; 12] = rand::random();
            let pkt = crate::stun::build_binding_request(tid);
            tx_to_target.insert(tid, *target);
            reqs.push((*target, tid, pkt));
            let _ = self
                .inner
                .primary_sock
                .send_to(&pkt, SocketAddr::V4(*target))
                .await;
        }

        let mut obs_by_target: HashMap<SocketAddrV4, SocketAddrV4> = HashMap::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(600);
        let retry_at = tokio::time::Instant::now() + std::time::Duration::from_millis(200);
        let mut retried = false;
        let mut first_reply: Option<std::time::Instant> = None;
        let mut second_reply: Option<std::time::Instant> = None;

        loop {
            if obs_by_target.len() >= targets.len() {
                break;
            }
            if let Some(t2) = second_reply {
                if t2.elapsed() >= std::time::Duration::from_millis(50) {
                    break;
                }
            } else if let Some(t1) = first_reply {
                if t1.elapsed() >= std::time::Duration::from_millis(250) {
                    break;
                }
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                break;
            }
            let grace = if let Some(t2) = second_reply {
                now + std::time::Duration::from_millis(50).saturating_sub(t2.elapsed())
            } else if let Some(t1) = first_reply {
                now + std::time::Duration::from_millis(250).saturating_sub(t1.elapsed())
            } else {
                deadline
            }
            .min(deadline);

            tokio::select! {
                Some(slice) = rx.recv() => {
                    if slice.len() >= 20 {
                        let mut rx_tx = [0u8; 12];
                        rx_tx.copy_from_slice(&slice[8..20]);
                        if let Some(&target) = tx_to_target.get(&rx_tx) {
                            if let Some(mapped) = crate::stun::parse_binding_response(&slice, &rx_tx) {
                                if first_reply.is_none() {
                                    first_reply = Some(std::time::Instant::now());
                                }
                                obs_by_target.insert(target, mapped);
                                if obs_by_target.len() >= 2 && second_reply.is_none() {
                                    second_reply = Some(std::time::Instant::now());
                                }
                            }
                        }
                    }
                }
                _ = tokio::time::sleep_until(retry_at), if !retried => {
                    retried = true;
                    for (target, _, pkt) in &reqs {
                        if !obs_by_target.contains_key(target) {
                            let _ = self.inner.primary_sock.send_to(pkt, SocketAddr::V4(*target)).await;
                        }
                    }
                }
                _ = tokio::time::sleep_until(grace) => {
                    if first_reply.is_some() || tokio::time::Instant::now() >= deadline {
                        break;
                    }
                }
            }
        }

        let ordered_obs: Vec<SocketAddrV4> = targets
            .iter()
            .filter_map(|t| obs_by_target.get(t).copied())
            .collect();
        let pred = crate::stun::classify_stun_with_prediction(&ordered_obs);
        Some(crate::stun::StunPrebindResult {
            local_port: self.inner.local_port,
            external_addr: pred.external_addr,
            public_ip: pred.public_ip,
            is_symmetric: pred.is_symmetric,
            predicted_addrs: pred.predicted_addrs,
            port_delta: pred.port_delta,
        })
    }

    pub fn register_punched_socket(&self, peer_v4: SocketAddrV4, sock: Arc<tokio::net::UdpSocket>) {
        let sock_rx = Arc::clone(&sock);
        let fwd_tx = self.inner.punched_tx.clone();
        let punch_tx = self.inner.punch_tx.clone();
        let forward_task = tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            loop {
                match sock_rx.recv_from(&mut buf).await {
                    Ok((n, SocketAddr::V4(from_v4))) => {
                        let slice = &buf[..n];
                        if is_punch_packet(slice).is_some() {
                            let _ = punch_tx.send(PunchPacket {
                                from: from_v4,
                                payload: slice.to_vec(),
                            });
                            continue;
                        }
                        if from_v4.ip() == peer_v4.ip() {
                            if fwd_tx.send((peer_v4, slice.to_vec())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(ref e) if Inner::is_transient_udp_recv_err(e) => continue,
                    Err(_) => break,
                }
            }
        });

        if let Ok(mut g) = self.inner.punch_sockets.write() {
            g.insert(peer_v4, PromotedSocketEntry { sock, forward_task });
        }
    }
}

impl CustomTransport for FastDeskPhysTransport {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        let punched_rx = self
            .inner
            .punched_rx
            .lock()
            .map_err(|_| io::Error::other("punched_rx lock poisoned"))?
            .take();
        Ok(Box::new(FastDeskPhysEndpoint {
            inner: Arc::clone(&self.inner),
            punched_rx,
        }))
    }
}

#[derive(Debug)]
struct FastDeskPhysEndpoint {
    inner: Arc<Inner>,
    punched_rx: Option<mpsc::Receiver<(SocketAddrV4, Vec<u8>)>>,
}

impl CustomEndpoint for FastDeskPhysEndpoint {
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.inner.local_addrs_watch.watch()
    }

    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(FastDeskPhysSender {
            inner: Arc::clone(&self.inner),
        })
    }

    fn max_transmit_segments(&self) -> NonZeroUsize {
        NonZeroUsize::MIN
    }

    fn poll_recv(
        &mut self,
        cx: &mut Context,
        bufs: &mut [io::IoSliceMut<'_>],
        metas: &mut [noq_udp::RecvMeta],
        recv_infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        assert_eq!(bufs.len(), metas.len(), "non matching bufs & metas");
        assert_eq!(bufs.len(), recv_infos.len(), "non matching bufs & recv_infos");
        let max_slots = bufs.len();
        if max_slots == 0 {
            return Poll::Ready(Ok(0));
        }

        let mut count = 0usize;
        let local_ca = self.inner.current_primary_custom_addr();

        if let Some(ref mut rx) = self.punched_rx {
            while count < max_slots {
                match rx.poll_recv(cx) {
                    Poll::Ready(Some((from_v4, payload))) => {
                        let copy_len = payload.len().min(bufs[count].len());
                        bufs[count][..copy_len].copy_from_slice(&payload[..copy_len]);
                        let mut meta = noq_udp::RecvMeta::default();
                        meta.addr = SocketAddr::V4(from_v4);
                        meta.len = copy_len;
                        meta.stride = copy_len;
                        metas[count] = meta;
                        recv_infos[count] = RecvInfo::new(encode_phys_addr(from_v4), Some(local_ca.clone()));
                        count += 1;
                    }
                    Poll::Ready(None) => {
                        self.punched_rx = None;
                        break;
                    }
                    Poll::Pending => break,
                }
            }
            if count > 0 {
                return Poll::Ready(Ok(count));
            }
        }

        while count < max_slots {
            let mut rb = tokio::io::ReadBuf::new(&mut bufs[count]);
            match self.inner.primary_sock.poll_recv_from(cx, &mut rb) {
                Poll::Ready(Ok(SocketAddr::V4(remote_v4))) => {
                    let data = rb.filled();
                    let n = data.len();
                    if is_punch_packet(data).is_some() {
                        let _ = self.inner.punch_tx.send(PunchPacket {
                            from: remote_v4,
                            payload: data.to_vec(),
                        });
                        continue;
                    }
                    if is_stun_binding_response(data) {
                        if let Ok(mut g) = self.inner.stun_sink.lock() {
                            if let Some(ref sink) = *g {
                                if sink.send(data.to_vec()).is_err() {
                                    *g = None;
                                } else {
                                    continue;
                                }
                            }
                        }
                    }
                    let mut meta = noq_udp::RecvMeta::default();
                    meta.addr = SocketAddr::V4(remote_v4);
                    meta.len = n;
                    meta.stride = n;
                    metas[count] = meta;
                    recv_infos[count] =
                        RecvInfo::new(encode_phys_addr(remote_v4), Some(local_ca.clone()));
                    count += 1;
                }
                Poll::Ready(Ok(_)) => continue,
                Poll::Ready(Err(ref e)) if Inner::is_transient_udp_recv_err(e) => {
                    continue;
                }
                Poll::Ready(Err(e)) => {
                    if count > 0 {
                        return Poll::Ready(Ok(count));
                    }
                    return Poll::Ready(Err(e));
                }
                Poll::Pending => break,
            }
        }

        if count > 0 {
            Poll::Ready(Ok(count))
        } else {
            Poll::Pending
        }
    }
}

#[derive(Debug)]
struct FastDeskPhysSender {
    inner: Arc<Inner>,
}

impl CustomSender for FastDeskPhysSender {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        decode_phys_addr(addr).is_some()
    }

    fn poll_send(
        &self,
        cx: &mut Context,
        dst: &CustomAddr,
        _src: Option<&CustomAddr>,
        transmit: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        let Some(dst_v4) = decode_phys_addr(dst) else {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid physical custom address",
            )));
        };

        let target_sock = self
            .inner
            .punch_sockets
            .read()
            .ok()
            .and_then(|g| g.get(&dst_v4).map(|entry| Arc::clone(&entry.sock)))
            .unwrap_or_else(|| Arc::clone(&self.inner.primary_sock));

        let step = transmit.segment_size.unwrap_or(transmit.contents.len()).max(1);
        for chunk in transmit.contents.chunks(step) {
            match target_sock.poll_send_to(cx, chunk, SocketAddr::V4(dst_v4)) {
                Poll::Ready(Ok(_)) => {}
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Pending => return Poll::Pending,
            }
        }
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::endpoint::presets;
    use iroh::{Endpoint, EndpointAddr, RelayMode, SecretKey, TransportAddr};
    use std::time::Duration;

    fn loopback_nic() -> PhysicalNic {
        PhysicalNic {
            name: "lo0".into(),
            friendly_name: "lo0".into(),
            index: 0,
            ip: Ipv4Addr::LOCALHOST,
            prefix_len: 8,
            has_gateway: false,
            gateway_ip: None,
            ipv6_addrs: Vec::new(),
            score: 1,
        }
    }

    #[test]
    fn custom_addr_encode_decode_roundtrip_and_magic_check() {
        let sa = SocketAddrV4::new(Ipv4Addr::new(143, 89, 147, 100), 52737);
        let ca = encode_phys_addr(sa);
        assert_eq!(ca.id(), FASTDESK_PHYS_UDP_ID);
        assert_eq!(decode_phys_addr(&ca), Some(sa));

        let other = CustomAddr::from_parts(0x1234, &[1, 2, 3, 4, 5, 6]);
        assert_eq!(decode_phys_addr(&other), None);

        assert_eq!(is_punch_packet(&PUNCH_MAGIC_REQ), Some(true));
        assert_eq!(is_punch_packet(&PUNCH_MAGIC_ACK), Some(false));
        assert_eq!(is_punch_packet(&[0xC0, 0x00, 0x00, 0x01]), None);
        assert!(!is_stun_binding_response(&PUNCH_MAGIC_REQ));
        assert!(is_stun_binding_response(&[
            0x01, 0x01, 0x00, 0x00, 0x21, 0x12, 0xA4, 0x42, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        ]));
    }

    #[tokio::test]
    async fn custom_transport_only_quic_ping_roundtrip() {
        let t1 = Arc::new(FastDeskPhysTransport::bind_on_nic(loopback_nic()).unwrap());
        let t2 = Arc::new(FastDeskPhysTransport::bind_on_nic(loopback_nic()).unwrap());

        let k1 = SecretKey::from_bytes(&rand::random::<[u8; 32]>());
        let k2 = SecretKey::from_bytes(&rand::random::<[u8; 32]>());
        let alpn = b"fastdesk-phys-test/1";

        let ep1 = Endpoint::builder(presets::N0)
            .secret_key(k1)
            .clear_ip_transports()
            .relay_mode(RelayMode::Disabled)
            .add_custom_transport(Arc::clone(&t1) as Arc<dyn CustomTransport>)
            .bind()
            .await
            .expect("bind ep1");

        let ep2 = Endpoint::builder(presets::N0)
            .secret_key(k2.clone())
            .alpns(vec![alpn.to_vec()])
            .clear_ip_transports()
            .relay_mode(RelayMode::Disabled)
            .add_custom_transport(Arc::clone(&t2) as Arc<dyn CustomTransport>)
            .bind()
            .await
            .expect("bind ep2");

        let accept_task = tokio::spawn(async move {
            let inc = ep2.accept().await.expect("incoming");
            let conn = inc.await.expect("accept conn");
            let (mut send, mut recv) = conn.accept_bi().await.expect("accept bi");
            let mut buf = [0u8; 32];
            let n = recv.read(&mut buf).await.expect("read").unwrap();
            send.write_all(&buf[..n]).await.expect("write");
            let _ = send.finish();
            tokio::time::sleep(Duration::from_millis(80)).await;
        });

        let target = EndpointAddr::from_parts(
            k2.public(),
            [TransportAddr::Custom(encode_phys_addr(t2.local_addr()))],
        );
        let conn = ep1.connect(target, alpn).await.expect("connect over custom transport");
        let (mut send, mut recv) = conn.open_bi().await.expect("open bi");
        send.write_all(b"phys-ok").await.unwrap();
        let _ = send.finish();
        let got = recv.read_to_end(64).await.unwrap();
        assert_eq!(got, b"phys-ok");
        assert!(conn
            .paths()
            .iter()
            .any(|p| p.is_selected() && matches!(p.remote_addr(), TransportAddr::Custom(_))));

        conn.close(0u32.into(), b"done");
        let _ = accept_task.await;
    }
}

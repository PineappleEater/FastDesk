//! BBR, kept from forgetting how fast the path is while the picture stands still.

use std::{any::Any, sync::Arc, time::{Duration, Instant}};

use noq_proto::{
    congestion::{Bbr3Config, Controller, ControllerFactory, ControllerMetrics},
    RttEstimator,
};

/// The default controller of QUIC halves its rate after a single lost packet, which leaves a
/// long path with a little loss almost unused. BBR measures what the path carries instead.
#[derive(Debug, Default)]
pub struct Steady(Arc<Bbr3Config>);

impl ControllerFactory for Steady {
    fn build(self: Arc<Self>, now: Instant, current_mtu: u16) -> Box<dyn Controller> {
        Box::new(SteadyBbr(self.0.clone().build(now, current_mtu)))
    }
}

/// A still screen sends a small packet now and then. What those carry says nothing about the
/// path, and BBR marks them for that. noq-proto 1.7 drops the mark with every acknowledgement
/// that arrives after the marked data and sets it again only with the one after, so every other
/// packet counted as a measurement. After some seconds BBR took the path for one of 100 kbps,
/// and the first movement after that took seconds to arrive.
#[derive(Debug)]
struct SteadyBbr(Box<dyn Controller>);

impl Controller for SteadyBbr {
    fn on_end_acks(&mut self, now: Instant, in_flight: u64, app_limited: bool, largest: Option<u64>) {
        self.0.on_end_acks(now, in_flight, app_limited, largest);
        if app_limited {
            // The mark is either set by now, and this changes nothing, or it was just dropped.
            self.0.on_end_acks(now, in_flight, true, largest);
        }
    }

    fn on_sent(&mut self, now: Instant, bytes: u64, largest_pn: u64) {
        self.0.on_sent(now, bytes, largest_pn);
    }
    fn on_packet_sent(&mut self, now: Instant, bytes: u16, pn: u64) {
        self.0.on_packet_sent(now, bytes, pn);
    }
    fn on_cwnd_limited(&mut self) {
        self.0.on_cwnd_limited();
    }
    fn on_ack(&mut self, now: Instant, sent: Instant, bytes: u64, pn: u64, app_limited: bool, rtt: &RttEstimator) {
        self.0.on_ack(now, sent, bytes, pn, app_limited, rtt);
    }
    fn on_congestion_event(&mut self, now: Instant, sent: Instant, persistent: bool, ecn: bool, lost_bytes: u64, largest_lost_pn: u64) {
        self.0.on_congestion_event(now, sent, persistent, ecn, lost_bytes, largest_lost_pn);
    }
    fn on_packet_lost(&mut self, lost_bytes: u16, pn: u64, now: Instant) {
        self.0.on_packet_lost(lost_bytes, pn, now);
    }
    fn on_spurious_congestion_event(&mut self) {
        self.0.on_spurious_congestion_event();
    }
    fn on_mtu_update(&mut self, new_mtu: u16) {
        self.0.on_mtu_update(new_mtu);
    }
    fn on_ack_frequency_update(&mut self, threshold: u64, max_ack_delay: Duration) {
        self.0.on_ack_frequency_update(threshold, max_ack_delay);
    }
    fn window(&self) -> u64 {
        self.0.window()
    }
    fn metrics(&self) -> ControllerMetrics {
        self.0.metrics()
    }
    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Self(self.0.clone_box()))
    }
    fn initial_window(&self) -> u64 {
        self.0.initial_window()
    }
    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self.0.into_any()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use fastdesk_relay_server::{start_fastdesk_server, RelayServerSettings};
    use fastdesk_udp_relay::{Config, UdpRelay};
    use iroh::{
        endpoint::{presets, QuicTransportConfig},
        Endpoint, EndpointAddr, RelayMode, SecretKey, TransportAddr,
    };
    use std::net::SocketAddr;
    use tokio::net::UdpSocket;

    /// Every packet takes 40 ms longer, each way.
    async fn long_line(to: SocketAddr) -> SocketAddr {
        const DELAY: Duration = Duration::from_millis(40);
        let near = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let far = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        far.connect(to).await.unwrap();
        let (at, (known, device)) = (near.local_addr().unwrap(), tokio::sync::watch::channel(at_first()));
        let (up, mut going_up) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
        let (down, mut going_down) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
        let (near_in, far_in) = (near.clone(), far.clone());
        tokio::spawn(async move {
            let (mut a, mut b) = ([0; 2000], [0; 2000]);
            loop {
                tokio::select! {
                    Ok((n, from)) = near_in.recv_from(&mut a) => {
                        known.send_replace(from);
                        let _ = up.send((Instant::now() + DELAY, a[..n].to_vec()));
                    }
                    Ok(n) = far_in.recv(&mut b) => { let _ = down.send((Instant::now() + DELAY, b[..n].to_vec())); }
                }
            }
        });
        tokio::spawn(async move {
            while let Some((due, packet)) = going_up.recv().await {
                tokio::time::sleep_until(due.into()).await;
                let _ = far.send(&packet).await;
            }
        });
        tokio::spawn(async move {
            while let Some((due, packet)) = going_down.recv().await {
                tokio::time::sleep_until(due.into()).await;
                let to = *device.borrow();
                let _ = near.send_to(&packet, to).await;
            }
        });
        at
    }

    fn at_first() -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], 1))
    }

    /// Moves for some seconds, stands still for more, and then sends 100 kB at once.
    /// Returns how long that takes to arrive.
    async fn first_movement_after_a_still_screen(congestion: Arc<dyn ControllerFactory + Send + Sync>) -> Duration {
        let settings = RelayServerSettings { relay_bind: "127.0.0.1:0".into(), rendezvous_bind: "127.0.0.1:0".into(), ..Default::default() };
        let server = start_fastdesk_server(settings).await.unwrap();
        let at = server.udp_relay_addr.unwrap();
        let device = |n: u8, at: SocketAddr, transport: QuicTransportConfig| async move {
            let key = SecretKey::from_bytes(&[n; 32]);
            let udp = Arc::new(UdpRelay::start(Config {
                name: "test".into(),
                host: at.ip().to_string(),
                port: at.port(),
                key: key.clone(),
                invite: None,
                listed: true,
                bind: None,
            }));
            let builder = Endpoint::builder(presets::Minimal).transport_config(transport).secret_key(key).alpns(vec![b"t".to_vec()]);
            let builder = builder.clear_ip_transports().relay_mode(RelayMode::Disabled).add_custom_transport(udp.transport());
            assert!(udp.ready().await);
            (builder.bind().await.unwrap(), udp)
        };
        let ours = QuicTransportConfig::builder().congestion_controller_factory(congestion).build();
        let (host, udp) = device(1, long_line(at).await, ours).await;
        let (phone, _phone_udp) = device(2, at, QuicTransportConfig::builder().build()).await;
        let to = udp.address(udp.find(&phone.id()).await.unwrap().unwrap());
        let to = EndpointAddr::from_parts(phone.id(), [TransportAddr::Custom(to)]);
        let (there, here) = tokio::join!(async { phone.accept().await.unwrap().await.unwrap() }, host.connect(to, b"t"));
        let here = here.unwrap();
        let picture = |i: u64, size: usize| Bytes::from([&i.to_be_bytes()[..], &vec![0; size][..]].concat());
        let (burst, last) = (100, u64::MAX);
        let arrival = tokio::spawn(async move {
            let mut late = 0;
            while late < burst {
                let packet = there.read_datagram().await.unwrap();
                late += usize::from(packet[..8] == last.to_be_bytes());
            }
            Instant::now()
        });
        let mut tick = tokio::time::interval(Duration::from_millis(5));
        for _ in 0..500 {
            tick.tick().await;
            for i in 0..5 {
                here.send_datagram(picture(i, 992)).unwrap();
            }
        }
        for i in 0..33 {
            tokio::time::sleep(Duration::from_millis(333)).await;
            here.send_datagram(picture(i, 400)).unwrap();
        }
        let from = Instant::now();
        for _ in 0..burst {
            here.send_datagram(picture(last, 992)).unwrap();
        }
        let took = tokio::time::timeout(Duration::from_secs(20), arrival).await.expect("in time").unwrap() - from;
        drop((host, phone, udp, server));
        took
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_still_screen_does_not_make_the_path_slow() {
        let (steady, plain) = tokio::join!(
            first_movement_after_a_still_screen(Arc::new(Steady::default())),
            first_movement_after_a_still_screen(Arc::new(Bbr3Config::default())),
        );
        println!("steady {steady:?}, plain {plain:?}");
        assert!(steady < Duration::from_millis(700), "{steady:?}");
        // Once this fails, noq-proto keeps the mark itself, and `Steady` can go.
        assert!(plain > steady * 2, "{plain:?} against {steady:?}");
    }
}

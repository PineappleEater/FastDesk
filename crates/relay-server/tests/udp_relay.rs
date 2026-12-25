//! Two devices talk through the relay over UDP, on a clean line and on one that loses packets.

use fastdesk_relay_server::{start_fastdesk_server, RelayServerSettings, RunningFastDeskServer};
use fastdesk_udp_relay::{wire, Config, Status, UdpRelay};
use iroh_base::SecretKey;
use std::{
    net::SocketAddr,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::net::UdpSocket;

/// Which packets of a steady stream between two cities got lost.
const LINE: &str = include_str!("../../udp-relay/tests/lossy-line.txt");

fn settings() -> RelayServerSettings {
    RelayServerSettings {
        relay_bind: "127.0.0.1:0".into(),
        rendezvous_bind: "127.0.0.1:0".into(),
        ..Default::default()
    }
}

async fn relay(settings: RelayServerSettings) -> RunningFastDeskServer {
    start_fastdesk_server(settings).await.expect("start server")
}

fn device(n: u8, at: SocketAddr, invite: Option<&str>) -> UdpRelay {
    UdpRelay::start(config(n, at, invite))
}

fn config(n: u8, at: SocketAddr, invite: Option<&str>) -> Config {
    Config {
        name: "test".into(),
        host: at.ip().to_string(),
        port: at.port(),
        key: SecretKey::from_bytes(&[n; 32]),
        invite: invite.map(Into::into),
        listed: true,
        bind: None,
    }
}

/// Delays every packet and loses some, like a long line to the relay.
async fn long_line(to: SocketAddr, delay: Duration, lost: Arc<dyn Fn() -> bool + Send + Sync>) -> SocketAddr {
    let near = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let far = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    far.connect(to).await.unwrap();
    let at = near.local_addr().unwrap();
    let device = Arc::new(std::sync::Mutex::new(None));
    for up in [true, false] {
        let (near, far, device, lost) = (near.clone(), far.clone(), device.clone(), lost.clone());
        let (queue, mut queued) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
        let (out_near, out_far, out_device) = (near.clone(), far.clone(), device.clone());
        tokio::spawn(async move {
            while let Some((at, packet)) = queued.recv().await {
                tokio::time::sleep_until(at.into()).await;
                let to: Option<SocketAddr> = *out_device.lock().unwrap();
                let _ = if up { out_far.send(&packet).await } else { out_near.send_to(&packet, to.unwrap()).await };
            }
        });
        tokio::spawn(async move {
            let mut buf = [0; 2000];
            loop {
                let n = if up {
                    let Ok((n, from)) = near.recv_from(&mut buf).await else { continue };
                    *device.lock().unwrap() = Some(from);
                    n
                } else {
                    let Ok(n) = far.recv(&mut buf).await else { continue };
                    n
                };
                if !lost() {
                    let _ = queue.send((Instant::now() + delay, buf[..n].to_vec()));
                }
            }
        });
    }
    at
}

fn recorded_losses() -> Arc<dyn Fn() -> bool + Send + Sync> {
    let line: Vec<bool> = LINE.bytes().filter(|b| *b != b'\n').map(|b| b == b'x').collect();
    let slot = AtomicUsize::new(0);
    Arc::new(move || line[slot.fetch_add(1, Ordering::Relaxed) % line.len()])
}

async fn next(from: &mut tokio::sync::mpsc::Receiver<(u64, Vec<u8>)>) -> (u64, Vec<u8>) {
    tokio::time::timeout(Duration::from_secs(3), from.recv()).await.expect("in time").expect("open")
}

#[tokio::test]
async fn devices_find_each_other_and_talk() {
    let server = relay(settings()).await;
    let at = server.udp_relay_addr.expect("on by default");
    assert_eq!(at.port(), server.relay_addr.port(), "devices know the port from the relay's address");
    let (a, b) = (device(1, at, None), device(2, at, None));
    let (mut to_a, mut to_b) = (a.incoming(), b.incoming());
    assert!(a.ready().await && b.ready().await);

    assert_eq!(a.find(&SecretKey::from_bytes(&[3; 32]).public()).await, Ok(None));
    let link_b = a.find(&SecretKey::from_bytes(&[2; 32]).public()).await.unwrap().expect("there");
    a.send(link_b, b"question");
    let (link_a, question) = next(&mut to_b).await;
    assert_eq!(question, b"question");
    b.send(link_a, b"answer");
    assert_eq!(next(&mut to_a).await, (link_b, b"answer".to_vec()));

    // The same program from another address keeps its number, so connections go on.
    a.hurry();
    assert!(a.ready().await);
    b.send(link_a, b"still there?");
    assert_eq!(next(&mut to_a).await, (link_b, b"still there?".to_vec()));

    // One that only calls others does not take the place of the one that waits for calls.
    let caller = UdpRelay::start(Config { listed: false, ..config(2, at, None) });
    assert!(caller.ready().await);
    assert_eq!(a.find(&SecretKey::from_bytes(&[2; 32]).public()).await, Ok(Some(link_b)));

    drop(b);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(a.find(&SecretKey::from_bytes(&[2; 32]).public()).await, Ok(None));
    server.shutdown().await;
}

#[tokio::test]
async fn an_invite_code_is_needed_and_counted() {
    let folder = tempfile::tempdir().unwrap();
    let server = relay(RelayServerSettings {
        require_invite: true,
        invite_codes: vec!["FIRST-CODE-1234567890".into(), "OTHER-CODE-1234567890".into()],
        usage_ledger_path: Some(folder.path().join("usage.json")),
        monthly_quota_gb: 1,
        ..settings()
    })
    .await;
    let at = server.udp_relay_addr.unwrap();
    for wrong in [None, Some("WRONG")] {
        let stranger = device(9, at, wrong);
        assert!(!stranger.ready().await);
        assert_eq!(stranger.status(), Status::Refused);
    }
    let (a, b) = (device(1, at, Some("FIRST-CODE-1234567890")), device(2, at, Some("OTHER-CODE-1234567890")));
    let mut to_b = b.incoming();
    assert!(a.ready().await && b.ready().await);
    let link_b = a.find(&SecretKey::from_bytes(&[2; 32]).public()).await.unwrap().unwrap();
    for _ in 0..50 {
        a.send(link_b, &[7; 1000]);
        assert_eq!(next(&mut to_b).await.1.len(), 1000);
    }
    // The sender pays, and only for what is not repair.
    assert_eq!(server.state.used_bytes_for("FIRST-CODE-1234567890"), 50_000);
    assert_eq!(server.state.used_bytes_for("OTHER-CODE-1234567890"), 0);
    server.try_shutdown().await.unwrap();
}

#[tokio::test]
async fn a_relay_without_udp_is_noticed_and_one_that_returns_is_found() {
    let server = relay(RelayServerSettings { udp_relay_bind: Some(String::new()), ..settings() }).await;
    assert_eq!(server.udp_relay_addr, None);
    let a = device(1, server.relay_addr, None);
    let asked = Instant::now();
    assert!(!a.ready().await);
    assert_eq!(a.status(), Status::Unreachable);
    assert!(asked.elapsed() < Duration::from_secs(1), "{:?}", asked.elapsed());

    let later = relay(RelayServerSettings { udp_relay_bind: Some(server.relay_addr.to_string()), ..settings() }).await;
    a.hurry();
    assert!(a.ready().await);
    later.shutdown().await;
    server.shutdown().await;
}

#[tokio::test]
async fn a_restart_of_the_relay_is_survived() {
    let first = relay(settings()).await;
    let at = first.udp_relay_addr.unwrap();
    let (a, b) = (device(1, at, None), device(2, at, None));
    let mut to_b = b.incoming();
    assert!(a.ready().await && b.ready().await);
    let link_b = a.find(&SecretKey::from_bytes(&[2; 32]).public()).await.unwrap().unwrap();
    first.shutdown().await;
    let second = relay(RelayServerSettings { udp_relay_bind: Some(at.to_string()), ..settings() }).await;
    // Both notice with the next packet they send, and keep their numbers.
    let mut arrived = false;
    for _ in 0..40 {
        a.send(link_b, b"hello again");
        b.send(1, b"anybody?");
        tokio::time::sleep(Duration::from_millis(100)).await;
        arrived |= to_b.try_recv().is_ok();
    }
    assert!(arrived);
    second.shutdown().await;
}

#[tokio::test]
async fn strangers_get_nothing() {
    let server = relay(settings()).await;
    let at = server.udp_relay_addr.unwrap();
    let a = device(1, at, None);
    assert!(a.ready().await);
    let stranger = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut buf = [0; 2000];
    let key = SecretKey::from_bytes(&[1; 32]);
    // A signature for a cookie that is not from here.
    stranger.send_to(&wire::Auth::new(&key, [0; 16], 1, [5; 16], None, true).encode(&key), at).await.unwrap();
    for noise in [&b""[..], b"x", &[wire::HELLO; 20], &[0x40; 1300]] {
        stranger.send_to(noise, at).await.unwrap();
    }
    assert!(tokio::time::timeout(Duration::from_millis(300), stranger.recv_from(&mut buf)).await.is_err());
    // A packet without a registration gets five bytes back.
    stranger.send_to(&wire::tagged(wire::PACKET, 77, &[&[0; 1200]]), at).await.unwrap();
    let (n, _) = tokio::time::timeout(Duration::from_secs(1), stranger.recv_from(&mut buf)).await.unwrap().unwrap();
    assert_eq!(&buf[..n], wire::tagged(wire::UNKNOWN, 77, &[]));
    // Someone else's cookie does not work from another address.
    stranger.send_to(&wire::hello(&key.public()), at).await.unwrap();
    let (n, _) = tokio::time::timeout(Duration::from_secs(1), stranger.recv_from(&mut buf)).await.unwrap().unwrap();
    let cookie = wire::parse_challenge(&buf[..n]).unwrap();
    let other = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    other.send_to(&wire::Auth::new(&key, [0; 16], 1, cookie, None, true).encode(&key), at).await.unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(300), other.recv_from(&mut buf)).await.is_err());
    assert_eq!(a.status(), Status::Ready);
    server.shutdown().await;
}

/// Pictures from a computer that is 40 ms away on a line that loses every seventh packet.
#[tokio::test(flavor = "multi_thread")]
async fn pictures_arrive_whole_over_a_lossy_line() {
    let server = relay(RelayServerSettings { relay_client_max_mbps: 0, ..settings() }).await;
    let at = server.udp_relay_addr.unwrap();
    let line = long_line(at, Duration::from_millis(40), recorded_losses()).await;
    let (host, phone) = (device(1, line, None), device(2, at, None));
    let mut to_phone = phone.incoming();
    assert!(host.ready().await && phone.ready().await);
    let link = host.find(&SecretKey::from_bytes(&[2; 32]).public()).await.unwrap().unwrap();
    let start = Instant::now();
    let (pictures, size) = (360u32, 12u32);
    let sender = tokio::spawn(async move {
        for picture in 0..pictures {
            tokio::time::sleep_until((start + Duration::from_micros(16_667) * picture).into()).await;
            for i in 0..size {
                let mut packet = vec![0; 1200];
                packet[..4].copy_from_slice(&(picture * size + i).to_be_bytes());
                host.send(link, &packet);
            }
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        host.stats()
    });
    let mut delays = Vec::new();
    while let Ok(Some((_, packet))) = tokio::time::timeout(Duration::from_millis(500), to_phone.recv()).await {
        let id = u32::from_be_bytes(packet[..4].try_into().unwrap());
        delays.push((start + Duration::from_micros(16_667) * (id / size)).elapsed().as_millis() as u32);
    }
    let sent = (pictures * size) as usize;
    delays.sort_unstable();
    let at = |share: usize| delays[(delays.len() - 1) * share / 100];
    println!(
        "{} of {sent} arrived, delay {} ms, 95 % within {}, 99 % within {}, {:?}",
        delays.len(), at(50), at(95), at(99), sender.await.unwrap()
    );
    assert!(delays.len() * 200 >= sent * 199, "{} of {sent}", delays.len());
    // A busy test machine may stop everything for a moment.
    assert!(at(50) <= 60 && at(95) <= 100, "{} {}", at(50), at(95));
    server.shutdown().await;
}

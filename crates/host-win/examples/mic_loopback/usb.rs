//! Carry already encrypted QUIC datagrams over a single ADB reverse pipe.
//! The destination is always the freshly-bound, local QA endpoint.
use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, UdpSocket},
    time::timeout,
};

const MAX: usize = 65507;
pub async fn listen(
    addr: SocketAddr,
    ticket: String,
) -> io::Result<tokio::task::JoinHandle<io::Result<()>>> {
    if addr.ip() != Ipv4Addr::LOCALHOST {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 27998)).await?;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    udp.connect(addr).await?;
    Ok(tokio::spawn(async move {
        let (mut stream, _) = timeout(Duration::from_secs(10), tcp.accept()).await??;
        drop(tcp);
        stream.set_nodelay(true)?;
        let mut proof = [0; 65];
        timeout(Duration::from_secs(2), stream.read_exact(&mut proof)).await??;
        if proof[64] != b'\n' || &proof[..64] != ticket.as_bytes() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        drop(ticket);
        let (mut rx, mut tx) = stream.split();
        let uplink = async {
            let mut buf = vec![0; MAX];
            loop {
                let n = rx.read_u16().await? as usize;
                if n == 0 || n > MAX {
                    return Err::<(), io::Error>(io::ErrorKind::InvalidData.into());
                }
                rx.read_exact(&mut buf[..n]).await?;
                udp.send(&buf[..n]).await?;
            }
        };
        let downlink = async {
            let mut buf = vec![0; MAX + 2];
            loop {
                let n = udp.recv(&mut buf[2..]).await?;
                buf[..2].copy_from_slice(&(n as u16).to_be_bytes());
                tx.write_all(&buf[..n + 2]).await?;
            }
            #[allow(unreachable_code)]
            Ok::<(), io::Error>(())
        };
        tokio::select! {r=uplink=>r,r=downlink=>r}
    }))
}

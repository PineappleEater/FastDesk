use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn bind_large_udp_socket(port: u16) -> Result<UdpSocket, String> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .map_err(|e| format!("create UDP socket :{port}: {e}"))?;
    for &sz in &[4 * 1024 * 1024usize, 2 * 1024 * 1024, 1024 * 1024, 512 * 1024] {
        if sock.set_send_buffer_size(sz).is_ok() {
            break;
        }
    }
    for &sz in &[1024 * 1024usize, 512 * 1024] {
        if sock.set_recv_buffer_size(sz).is_ok() {
            break;
        }
    }
    let addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port);
    sock.bind(&SockAddr::from(addr))
        .map_err(|e| format!("bind UDP :{port}: {e}"))?;
    Ok(UdpSocket::from(sock))
}

const FLAG_CONTAINS_PIC_DATA: u8 = 0x01;
const FLAG_EOF: u8 = 0x02;
const FLAG_SOF: u8 = 0x04;
const RTP_HEADER_WITH_EXT: u8 = 0x90; // V=2 (0x80) | FLAG_EXTENSION (0x10)
const RTP_HEADER_PLAIN: u8 = 0x80; // V=2, no extension
const RTP_PAYLOAD_TYPE_AUDIO: u8 = 97;
const AUDIO_SSRC: u32 = 0x4644_4155; // "FDAU"
const AUDIO_PACKET_DURATION_MS: u32 = 5;
const NV_VIDEO_PACKET_LEN: usize = 16;

/// Packetize one Annex-B video frame into Moonlight Gen7 RTP UDP datagrams
/// matching `RtpVideoQueue.c` and `VideoDepacketizer.c` byte-for-byte.
pub fn packetize_video_frame(
    annexb: &[u8],
    is_idr: bool,
    frame_index: u32,
    pts_90khz: u32,
    encode_tenths_ms: u16,
    packet_size: usize,
    rtp_seq: &mut u16,
    stream_pkt_idx: &mut u32,
) -> Vec<Vec<u8>> {
    // 8-byte Moonlight Gen7 frame header (APP_VERSION 7.1.431.-1, first byte 0x01 -> 8-byte header)
    let mut frame_buf = Vec::with_capacity(8 + annexb.len());
    frame_buf.push(0x01); // 8-byte header marker
    frame_buf.extend_from_slice(&encode_tenths_ms.to_le_bytes()); // host processing latency in 0.1ms
    frame_buf.push(if is_idr { 2u8 } else { 1u8 }); // 2 = IDR, 1 = P-frame
    frame_buf.extend_from_slice(&[0u8; 4]);
    frame_buf.extend_from_slice(annexb);

    let eff_pkt_size = packet_size.clamp(512, 1392);
    let max_payload = eff_pkt_size.saturating_sub(NV_VIDEO_PACKET_LEN);
    let total_chunks = frame_buf.len().div_ceil(max_payload).max(1);

    // Split into up to 4 multi-FEC blocks if a gigantic 4K IDR exceeds 255 packets per block
    let max_per_block = 250usize;
    let num_blocks = total_chunks.div_ceil(max_per_block).clamp(1, 4);
    let last_block_idx = (num_blocks - 1) as u8;

    let mut out = Vec::with_capacity(total_chunks);
    let mut chunk_cursor = 0usize;

    for block_idx in 0..num_blocks {
        let remaining_chunks = total_chunks.saturating_sub(chunk_cursor);
        let remaining_blocks = num_blocks - block_idx;
        let block_chunks = if remaining_blocks == 1 {
            remaining_chunks.min(1023)
        } else {
            remaining_chunks.min(max_per_block)
        };
        if block_chunks == 0 {
            break;
        }
        let multi_fec_blocks = ((block_idx as u8) << 4) | (last_block_idx << 6);

        for fec_idx in 0..block_chunks {
            let global_chunk = chunk_cursor + fec_idx;
            let start = global_chunk * max_payload;
            let end = (start + max_payload).min(frame_buf.len());
            let slice = &frame_buf[start..end];

            let mut flags = FLAG_CONTAINS_PIC_DATA;
            if global_chunk == 0 {
                flags |= FLAG_SOF;
            }
            let is_last_of_frame = global_chunk + 1 == total_chunks;
            if is_last_of_frame {
                flags |= FLAG_EOF;
            }

            // RtpVideoQueue.c:738 requires non-EOF packets to have exact length = packet_size
            let payload_len = if is_last_of_frame {
                slice.len()
            } else {
                max_payload
            };

            let mut pkt = Vec::with_capacity(16 + NV_VIDEO_PACKET_LEN + payload_len);
            // 12-byte RTP header (big-endian seq/ts/ssrc)
            pkt.push(RTP_HEADER_WITH_EXT);
            pkt.push(0x00);
            pkt.extend_from_slice(&(*rtp_seq).to_be_bytes());
            pkt.extend_from_slice(&pts_90khz.to_be_bytes());
            pkt.extend_from_slice(&0u32.to_be_bytes());
            // 4-byte RTP extension (skipped by RtpVideoQueue.c:555 when FLAG_EXTENSION is set)
            pkt.extend_from_slice(&[0u8; 4]);

            // 16-byte NV_VIDEO_PACKET (little-endian fields; streamPacketIndex is shifted << 8!)
            let spi_wire = (*stream_pkt_idx & 0x00FF_FFFF) << 8;
            let fec_info: u32 =
                ((block_chunks as u32 & 0x3FF) << 22) | ((fec_idx as u32 & 0x3FF) << 12);
            pkt.extend_from_slice(&spi_wire.to_le_bytes());
            pkt.extend_from_slice(&frame_index.to_le_bytes());
            pkt.push(flags);
            pkt.push(0u8); // extraFlags
            pkt.push(0x10); // multiFecFlags
            pkt.push(multi_fec_blocks);
            pkt.extend_from_slice(&fec_info.to_le_bytes());

            // Frame payload (zero-pad non-EOF packets if ever shorter than max_payload)
            pkt.extend_from_slice(slice);
            if payload_len > slice.len() {
                pkt.resize(16 + NV_VIDEO_PACKET_LEN + payload_len, 0u8);
            }

            *rtp_seq = rtp_seq.wrapping_add(1);
            *stream_pkt_idx = stream_pkt_idx.wrapping_add(1) & 0x00FF_FFFF;
            out.push(pkt);
        }
        chunk_cursor += block_chunks;
    }

    out
}

/// Build one Moonlight Gen7 audio RTP datagram (12-byte RTP header, PT=97, BE16 seq, BE32 ts)
/// matching `RtpAudioQueue.c` (`fecBlockBaseSeqNum` aligned to multiples of 4, `ts += 5` per 5ms Opus packet).
pub fn packetize_audio_opus_frame(
    opus_bytes: &[u8],
    audio_seq: &mut u16,
    audio_ts: &mut u32,
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(12 + opus_bytes.len());
    pkt.push(RTP_HEADER_PLAIN);
    pkt.push(RTP_PAYLOAD_TYPE_AUDIO);
    pkt.extend_from_slice(&(*audio_seq).to_be_bytes());
    pkt.extend_from_slice(&(*audio_ts).to_be_bytes());
    pkt.extend_from_slice(&AUDIO_SSRC.to_be_bytes());
    pkt.extend_from_slice(opus_bytes);

    *audio_seq = audio_seq.wrapping_add(1);
    *audio_ts = audio_ts.wrapping_add(AUDIO_PACKET_DURATION_MS);
    pkt
}

pub struct MediaRtpSender {
    sock: Arc<UdpSocket>,
    audio_sock: Option<Arc<UdpSocket>>,
    client_addr: Arc<Mutex<Option<SocketAddr>>>,
    audio_client_addr: Arc<Mutex<Option<SocketAddr>>>,
    packet_size: AtomicU32,
    state: Mutex<RtpCounterState>,
    audio_state: Mutex<AudioCounterState>,
    stop: Arc<AtomicBool>,
    ping_thread: Option<std::thread::JoinHandle<()>>,
    audio_ping_thread: Option<std::thread::JoinHandle<()>>,
}

struct RtpCounterState {
    frame_index: u32,
    rtp_seq: u16,
    stream_pkt_idx: u32,
}

struct AudioCounterState {
    seq: u16,
    ts: u32,
}

impl MediaRtpSender {
    pub fn bind(
        video_port: u16,
        audio_port: u16,
        current_game: Arc<AtomicU32>,
        on_client_ping: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let sock = bind_large_udp_socket(video_port)?;
        let _ = sock.set_read_timeout(Some(Duration::from_millis(80)));
        let sock = Arc::new(sock);

        let client_addr: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
        let audio_client_addr: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));

        let sock_rx = Arc::clone(&sock);
        let addr_rx = Arc::clone(&client_addr);
        let stop_rx = Arc::clone(&stop);
        let cg_vid = Arc::clone(&current_game);
        let ping_cb = Arc::clone(&on_client_ping);
        let ping_thread = std::thread::spawn(move || {
            let mut buf = [0u8; 256];
            while !stop_rx.load(Ordering::Relaxed) {
                if let Ok((n, src)) = sock_rx.recv_from(&mut buf) {
                    if n >= 4 && cg_vid.load(Ordering::Relaxed) != 0 {
                        let is_new = {
                            let mut g = addr_rx.lock().unwrap_or_else(|e| e.into_inner());
                            let changed = *g != Some(src);
                            *g = Some(src);
                            changed
                        };
                        if is_new {
                            ping_cb();
                        }
                    }
                }
            }
        });

        // Bind audio UDP port with enlarged buffers, capture client audio ping only while session active
        let (audio_sock, audio_ping_thread) = match bind_large_udp_socket(audio_port) {
            Ok(asock) => {
                let _ = asock.set_read_timeout(Some(Duration::from_millis(120)));
                let asock = Arc::new(asock);
                let asock_rx = Arc::clone(&asock);
                let aaddr_rx = Arc::clone(&audio_client_addr);
                let stop_a = Arc::clone(&stop);
                let cg_aud = Arc::clone(&current_game);
                let handle = std::thread::spawn(move || {
                    let mut buf = [0u8; 256];
                    while !stop_a.load(Ordering::Relaxed) {
                        if let Ok((n, src)) = asock_rx.recv_from(&mut buf) {
                            if n >= 4 && cg_aud.load(Ordering::Relaxed) != 0 {
                                if let Ok(mut g) = aaddr_rx.lock() {
                                    *g = Some(src);
                                }
                            }
                        }
                    }
                });
                (Some(asock), Some(handle))
            }
            Err(_) => (None, None),
        };

        Ok(Self {
            sock,
            audio_sock,
            client_addr,
            audio_client_addr,
            packet_size: AtomicU32::new(1024),
            state: Mutex::new(RtpCounterState {
                frame_index: 1,
                rtp_seq: 1,
                stream_pkt_idx: 0,
            }),
            audio_state: Mutex::new(AudioCounterState { seq: 0, ts: 0 }),
            stop,
            ping_thread: Some(ping_thread),
            audio_ping_thread,
        })
    }

    pub fn set_packet_size(&self, packet_size: u32) {
        self.packet_size
            .store(packet_size.clamp(512, 1392), Ordering::Relaxed);
    }

    pub fn reset_session(&self) {
        if let Ok(mut g) = self.client_addr.lock() {
            *g = None;
        }
        if let Ok(mut g) = self.audio_client_addr.lock() {
            *g = None;
        }
        if let Ok(mut st) = self.state.lock() {
            st.frame_index = 1;
            st.rtp_seq = 1;
            st.stream_pkt_idx = 0;
        }
        if let Ok(mut ast) = self.audio_state.lock() {
            ast.seq = 0;
            ast.ts = 0;
        }
    }

    pub fn send_video_frame(
        &self,
        annexb: &[u8],
        is_idr: bool,
        pts_90khz: u32,
        encode_tenths_ms: u16,
    ) {
        let Some(dst) = self.client_addr.lock().ok().and_then(|g| *g) else {
            return;
        };
        let pkt_size = self.packet_size.load(Ordering::Relaxed) as usize;
        let packets = {
            let Ok(mut st_guard) = self.state.lock() else {
                return;
            };
            let st = &mut *st_guard;
            let fi = st.frame_index;
            let pkts = packetize_video_frame(
                annexb,
                is_idr,
                fi,
                pts_90khz,
                encode_tenths_ms,
                pkt_size,
                &mut st.rtp_seq,
                &mut st.stream_pkt_idx,
            );
            st.frame_index = st.frame_index.wrapping_add(1).max(1);
            pkts
        };
        let n_pkts = packets.len();
        for (idx, pkt) in packets.into_iter().enumerate() {
            let _ = self.sock.send_to(&pkt, dst);
            // Micro-pace large bursts (~120us every 24 packets = ~0.8ms total for a 160KB IDR)
            // so OS/QUIC UDP buffers never drop tail packets on 160 Mbps direct/P2P bursts.
            if n_pkts > 64 && (idx + 1) % 24 == 0 && idx + 1 < n_pkts {
                let target = std::time::Instant::now() + Duration::from_micros(120);
                while std::time::Instant::now() < target {
                    std::thread::yield_now();
                }
            }
        }
    }

    /// Send one 5ms CBR Opus stereo packet to the client's audio RTP endpoint.
    pub fn send_audio_opus_frame(&self, opus_bytes: &[u8]) {
        if opus_bytes.is_empty() {
            return;
        }
        let Some(ref asock) = self.audio_sock else {
            return;
        };
        let Some(dst) = self.audio_client_addr.lock().ok().and_then(|g| *g) else {
            return;
        };
        let pkt = {
            let Ok(mut g) = self.audio_state.lock() else {
                return;
            };
            let st = &mut *g;
            packetize_audio_opus_frame(opus_bytes, &mut st.seq, &mut st.ts)
        };
        let _ = asock.send_to(&pkt, dst);
    }
}

impl Drop for MediaRtpSender {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.ping_thread.take() {
            let _ = h.join();
        }
        if let Some(h) = self.audio_ping_thread.take() {
            let _ = h.join();
        }
    }
}

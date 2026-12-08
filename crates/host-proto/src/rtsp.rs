use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

#[derive(Debug, Clone)]
pub struct NegotiatedStreamParams {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub packet_size: u32,
    /// 0 = H.264, 1 = HEVC 8-bit, 2 = HEVC 10-bit, 3 = HEVC 10-bit 4:4:4, 4 = HEVC 8-bit 4:4:4
    pub codec_mode: i32,
}

impl Default for NegotiatedStreamParams {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_kbps: 40_000,
            packet_size: 1024,
            codec_mode: 1,
        }
    }
}

pub struct RtspPorts {
    pub rtsp_port: u16,
    pub video_port: u16,
    pub control_port: u16,
    pub audio_port: u16,
}

pub fn parse_announce_sdp(sdp: &str, fallback: &NegotiatedStreamParams) -> NegotiatedStreamParams {
    let mut out = fallback.clone();
    let mut bitstream_fmt: Option<u32> = None;
    let mut dynamic_range: u32 = 0;
    let mut chroma_444: u32 = 0;
    let mut has_configured_bitrate = false;

    for raw_line in sdp.lines() {
        let line = raw_line.trim();
        let Some(attr) = line.strip_prefix("a=") else {
            continue;
        };
        let Some((k, v)) = attr.split_once(':') else {
            continue;
        };
        let val = v.trim();
        let parsed_u32 = val.parse::<u32>().ok();
        match k.trim() {
            "x-nv-video[0].clientViewportWd" => {
                if let Some(n) = parsed_u32.filter(|&n| n >= 320 && n <= 7680) {
                    out.width = n;
                }
            }
            "x-nv-video[0].clientViewportHt" => {
                if let Some(n) = parsed_u32.filter(|&n| n >= 240 && n <= 4320) {
                    out.height = n;
                }
            }
            "x-nv-video[0].maxFPS" => {
                if let Some(n) = parsed_u32.filter(|&n| n >= 15 && n <= 240) {
                    out.fps = n;
                }
            }
            "x-nv-video[0].packetSize" => {
                if let Some(n) = parsed_u32.filter(|&n| n >= 512 && n <= 1400) {
                    out.packet_size = n;
                }
            }
            "x-ml-video.configuredBitrateKbps" => {
                if let Some(n) = parsed_u32.filter(|&n| n >= 1000) {
                    out.bitrate_kbps = n;
                    has_configured_bitrate = true;
                }
            }
            "x-nv-vqos[0].bw.maximumBitrateKbps" => {
                if !has_configured_bitrate {
                    if let Some(n) = parsed_u32.filter(|&n| n >= 1000) {
                        out.bitrate_kbps = n;
                    }
                }
            }
            "x-nv-vqos[0].bitStreamFormat" | "x-nv-video[0].bitStreamFormat" => {
                if let Some(n) = parsed_u32 {
                    bitstream_fmt = Some(n);
                }
            }
            "x-nv-clientSupportHevc" => {
                if bitstream_fmt.is_none() {
                    if let Some(n) = parsed_u32 {
                        bitstream_fmt = Some(n);
                    }
                }
            }
            "x-nv-video[0].dynamicRangeMode" => {
                if let Some(n) = parsed_u32 {
                    dynamic_range = n;
                }
            }
            "x-ss-video[0].chromaSamplingType" => {
                if let Some(n) = parsed_u32 {
                    chroma_444 = n;
                }
            }
            _ => {}
        }
    }

    if let Some(fmt) = bitstream_fmt {
        out.codec_mode = match fmt {
            0 => 0, // H.264
            1 => {
                if chroma_444 == 1 && dynamic_range == 1 {
                    3 // HEVC 10-bit 4:4:4
                } else if chroma_444 == 1 {
                    4 // HEVC 8-bit 4:4:4
                } else if dynamic_range == 1 {
                    2 // HEVC 10-bit 4:2:0
                } else {
                    1 // HEVC 8-bit
                }
            }
            _ => 1,
        };
    }

    out
}

pub fn build_describe_sdp() -> String {
    // Includes sprop-parameter-sets=AAAAAU (HEVC marker required by VideoFormats.c:31)
    // and SS_ENC_CONTROL_V2 (12-byte AES-GCM IV for ENet control packets).
    [
        "v=0",
        "o=FastDesk 0 14 IN IPv4 0.0.0.0",
        "s=FastDesk Native Host",
        "t=0 0",
        "a=x-ss-general.featureFlags:1",
        "a=x-ss-general.encryptionSupported:1",
        "a=x-ss-general.encryptionRequested:1",
        "sprop-parameter-sets=AAAAAU",
        "a=fmtp:97 surround-params=21101",
        "",
    ]
    .join("\r\n")
}

async fn read_rtsp_request(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let mut header_end: Option<usize> = None;
    let mut content_len: usize = 0;

    loop {
        let n = tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut tmp))
            .await
            .ok()?
            .ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if header_end.is_none() {
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                let hdr_str = String::from_utf8_lossy(&buf[..pos]);
                for l in hdr_str.lines() {
                    if let Some((k, v)) = l.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }
        }
        if let Some(he) = header_end {
            if buf.len() >= he + content_len {
                break;
            }
        }
        if buf.len() > 65536 {
            break;
        }
    }

    if buf.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

pub fn spawn_rtsp_server(
    ports: RtspPorts,
    default_params: Arc<std::sync::Mutex<NegotiatedStreamParams>>,
    current_game: Arc<std::sync::atomic::AtomicU32>,
    on_play: Arc<dyn Fn(NegotiatedStreamParams) + Send + Sync>,
    mut stop_rx: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let Ok(listener) = TcpListener::bind(("0.0.0.0", ports.rtsp_port)).await else {
            return;
        };
        let ports = Arc::new(ports);
        loop {
            tokio::select! {
                res = listener.accept() => {
                    let Ok((mut stream, _)) = res else { break };
                    let p_ref = Arc::clone(&ports);
                    let def_ref = Arc::clone(&default_params);
                    let cg_ref = Arc::clone(&current_game);
                    let play_cb = Arc::clone(&on_play);
                    tokio::spawn(async move {
                        let Some(req) = read_rtsp_request(&mut stream).await else { return };
                        let first_line = req.lines().next().unwrap_or("");
                        let mut parts = first_line.split_whitespace();
                        let method = parts.next().unwrap_or("");
                        let target = parts.next().unwrap_or("");

                        let mut cseq = "1".to_string();
                        for l in req.lines() {
                            if let Some((k, v)) = l.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("cseq") {
                                    cseq = v.trim().to_string();
                                }
                            }
                        }

                        // Reject RTSP handshake if no authenticated mTLS /launch session is active
                        let session_active = cg_ref.load(std::sync::atomic::Ordering::Relaxed) != 0;
                        if !session_active && matches!(method, "DESCRIBE" | "SETUP" | "ANNOUNCE" | "PLAY") {
                            let resp = format!("RTSP/1.0 403 Forbidden\r\nCSeq: {cseq}\r\n\r\n");
                            let _ = stream.write_all(resp.as_bytes()).await;
                            let _ = stream.shutdown().await;
                            return;
                        }

                        let resp = match method {
                            "OPTIONS" => format!(
                                "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nPublic: OPTIONS, DESCRIBE, SETUP, ANNOUNCE, PLAY\r\n\r\n"
                            ),
                            "DESCRIBE" => {
                                let sdp = build_describe_sdp();
                                format!(
                                    "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\n\r\n{}",
                                    sdp.len(),
                                    sdp
                                )
                            }
                            "SETUP" => {
                                let lower = target.to_ascii_lowercase();
                                let server_port = if lower.contains("audio") {
                                    p_ref.audio_port
                                } else if lower.contains("video") {
                                    p_ref.video_port
                                } else {
                                    p_ref.control_port
                                };
                                format!(
                                    "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nSession: DEADBEEFCAFE;timeout=90\r\nTransport: unicast;server_port={server_port}\r\n\r\n"
                                )
                            }
                            "ANNOUNCE" => {
                                if let Some((_, body)) = req.split_once("\r\n\r\n") {
                                    if let Ok(mut g) = def_ref.lock() {
                                        *g = parse_announce_sdp(body, &g);
                                    }
                                }
                                format!("RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nSession: DEADBEEFCAFE\r\n\r\n")
                            }
                            "PLAY" => {
                                let params = def_ref
                                    .lock()
                                    .map(|g| g.clone())
                                    .unwrap_or_default();
                                play_cb(params);
                                format!("RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nSession: DEADBEEFCAFE\r\n\r\n")
                            }
                            _ => format!("RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\n\r\n"),
                        };
                        let _ = stream.write_all(resp.as_bytes()).await;
                        let _ = stream.shutdown().await;
                    });
                }
                _ = stop_rx.changed() => break,
            }
        }
    })
}

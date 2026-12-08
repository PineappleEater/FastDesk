pub mod control;
pub mod http_api;
pub mod identity;
pub mod rtsp;
pub mod video_rtp;

// Ensure bundled static `enet` from `fastdesk-moonlight-sys` is linked
#[allow(unused_imports)]
use fastdesk_moonlight_sys::MOONLIGHT_LINKED;

use control::{ControlServer, HostInputEvent};
use http_api::{spawn_http_https_servers, HttpApiDeps, LaunchRequest};
use identity::HostIdentity;
use rtsp::{spawn_rtsp_server, NegotiatedStreamParams, RtspPorts};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;
use video_rtp::MediaRtpSender;

pub const DEFAULT_NATIVE_HOST_PORT: u16 = 37989;

pub const SCM_H264: u32 = 0x0000_0001;
pub const SCM_HEVC: u32 = 0x0000_0100;
pub const SCM_HEVC_MAIN10: u32 = 0x0000_0200;
pub const SCM_HEVC_REXT8_444: u32 = 0x0008_0000;
pub const SCM_HEVC_REXT10_444: u32 = 0x0010_0000;

/// Platform-specific capture, hardware encode, and input backend plugged into `NativeHostHandle`.
pub trait HostMediaBackend: Send + Sync + 'static {
    /// Bitmask of supported Moonlight `ServerCodecModeSupport` flags.
    fn codec_mask(&self) -> u32;

    /// Preflight permission/readiness check invoked on `/launch` before accepting a stream.
    fn check_ready(&self) -> Result<(), String> {
        Ok(())
    }

    /// Start (or restart) screen capture + hardware video encoding + optional system audio capture.
    /// Encoded frames and Opus audio packets should be pushed into `media_tx`.
    fn start_stream(&self, params: NegotiatedStreamParams, media_tx: Arc<MediaRtpSender>);

    /// Request an immediate IDR keyframe (on fresh client ping, ENet connect, or packet loss).
    fn force_idr(&self);

    /// Stop active capture/encoding cleanly (called on `/cancel`, client disconnect, or Drop).
    fn stop_stream(&self);

    /// Inject decoded Moonlight mouse/keyboard input onto the local desktop.
    fn inject_input(&self, event: HostInputEvent);
}

pub struct NativeHostHandle {
    media_port: u16,
    codec_mask: u32,
    identity: Arc<HostIdentity>,
    backend: Arc<dyn HostMediaBackend>,
    stop: Arc<AtomicBool>,
    rtsp_stop_tx: watch::Sender<bool>,
    rtsp_task: tokio::task::JoinHandle<()>,
    http_thread: Option<std::thread::JoinHandle<()>>,
    https_thread: Option<std::thread::JoinHandle<()>>,
    _control: Arc<ControlServer>,
    _media: Arc<MediaRtpSender>,
}

impl NativeHostHandle {
    pub fn start(
        hostname: String,
        base_port: u16,
        backend: Arc<dyn HostMediaBackend>,
    ) -> Result<Self, String> {
        Self::start_with_pin_token(hostname, base_port, None, backend)
    }

    pub fn start_with_pin_token(
        hostname: String,
        base_port: u16,
        internal_pin_token: Option<String>,
        backend: Arc<dyn HostMediaBackend>,
    ) -> Result<Self, String> {
        let identity = Arc::new(HostIdentity::load_or_create()?);
        Self::start_with_identity(hostname, base_port, identity, internal_pin_token, backend)
    }

    pub fn start_in_dir(
        hostname: String,
        base_port: u16,
        data_dir: PathBuf,
        backend: Arc<dyn HostMediaBackend>,
    ) -> Result<Self, String> {
        let identity = Arc::new(HostIdentity::load_or_create_in(data_dir)?);
        Self::start_with_identity(hostname, base_port, identity, None, backend)
    }

    fn start_with_identity(
        hostname: String,
        base_port: u16,
        identity: Arc<HostIdentity>,
        internal_pin_token: Option<String>,
        backend: Arc<dyn HostMediaBackend>,
    ) -> Result<Self, String> {
        let http_port = base_port;
        let https_port = base_port.saturating_sub(5);
        let rtsp_port = base_port.saturating_add(21);
        let video_port = base_port.saturating_add(9);
        let control_port = base_port.saturating_add(10);
        let audio_port = base_port.saturating_add(11);

        let codec_mask = backend.codec_mask();
        let current_game = Arc::new(AtomicU32::new(0));
        let negotiated = Arc::new(Mutex::new(NegotiatedStreamParams::default()));

        let force_idr_fn: Arc<dyn Fn() + Send + Sync> = {
            let b = Arc::clone(&backend);
            Arc::new(move || b.force_idr())
        };

        let media = Arc::new(MediaRtpSender::bind(
            video_port,
            audio_port,
            Arc::clone(&current_game),
            Arc::clone(&force_idr_fn),
        )?);

        let control_slot: Arc<Mutex<Option<Arc<ControlServer>>>> = Arc::new(Mutex::new(None));
        let stop_stream_fn: Arc<dyn Fn() + Send + Sync> = {
            let cg = Arc::clone(&current_game);
            let b = Arc::clone(&backend);
            let m = Arc::clone(&media);
            let cs = Arc::clone(&control_slot);
            Arc::new(move || {
                cg.store(0, Ordering::Relaxed);
                m.reset_session();
                if let Ok(g) = cs.lock() {
                    if let Some(ref c) = *g {
                        c.clear_rikey();
                    }
                }
                b.stop_stream();
            })
        };

        let on_input_fn: Arc<dyn Fn(HostInputEvent) + Send + Sync> = {
            let b = Arc::clone(&backend);
            Arc::new(move |ev| b.inject_input(ev))
        };

        let control = Arc::new(ControlServer::start(
            control_port,
            Arc::clone(&force_idr_fn),
            Arc::clone(&stop_stream_fn),
            on_input_fn,
        )?);
        if let Ok(mut g) = control_slot.lock() {
            *g = Some(Arc::clone(&control));
        }

        let (rtsp_stop_tx, rtsp_stop_rx) = watch::channel(false);
        let on_play: Arc<dyn Fn(NegotiatedStreamParams) + Send + Sync> = {
            let m = Arc::clone(&media);
            let b = Arc::clone(&backend);
            Arc::new(move |params: NegotiatedStreamParams| {
                m.set_packet_size(params.packet_size);
                b.start_stream(params, Arc::clone(&m));
            })
        };

        let rtsp_task = spawn_rtsp_server(
            RtspPorts {
                rtsp_port,
                video_port,
                control_port,
                audio_port,
            },
            Arc::clone(&negotiated),
            Arc::clone(&current_game),
            on_play,
            rtsp_stop_rx,
        );

        let on_launch: Arc<dyn Fn(LaunchRequest) -> Result<(), String> + Send + Sync> = {
            let ctrl = Arc::clone(&control);
            let m = Arc::clone(&media);
            let neg = Arc::clone(&negotiated);
            let b = Arc::clone(&backend);
            Arc::new(move |req: LaunchRequest| {
                b.check_ready()?;
                ctrl.set_rikey(req.rikey);
                m.reset_session();
                if let Ok(mut g) = neg.lock() {
                    g.width = req.width;
                    g.height = req.height;
                    g.fps = req.fps;
                }
                Ok(())
            })
        };

        let stop = Arc::new(AtomicBool::new(false));
        let deps = Arc::new(HttpApiDeps {
            hostname,
            http_port,
            https_port,
            rtsp_port,
            codec_mask,
            identity: Arc::clone(&identity),
            internal_pin_token,
            current_game: Arc::clone(&current_game),
            on_launch,
            on_cancel: stop_stream_fn,
            stop: Arc::clone(&stop),
        });
        let (http_thread, https_thread) = spawn_http_https_servers(deps)?;

        Ok(Self {
            media_port: http_port,
            codec_mask,
            identity,
            backend,
            stop,
            rtsp_stop_tx,
            rtsp_task,
            http_thread: Some(http_thread),
            https_thread: Some(https_thread),
            _control: control,
            _media: media,
        })
    }

    pub fn approve_pin(&self, pin: &str) {
        self.identity.approve_pin(pin);
    }

    pub fn media_port(&self) -> u16 {
        self.media_port
    }

    pub fn codec_mask(&self) -> u32 {
        self.codec_mask
    }
}

impl Drop for NativeHostHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.rtsp_stop_tx.send(true);
        self.rtsp_task.abort();
        self.backend.stop_stream();
        if let Some(h) = self.http_thread.take() {
            let _ = h.join();
        }
        if let Some(h) = self.https_thread.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openssl::symm::{encrypt_aead, Cipher};

    struct DummyBackend;
    impl HostMediaBackend for DummyBackend {
        fn codec_mask(&self) -> u32 {
            SCM_H264 | SCM_HEVC | SCM_HEVC_MAIN10
        }
        fn start_stream(&self, _params: NegotiatedStreamParams, _media_tx: Arc<MediaRtpSender>) {}
        fn force_idr(&self) {}
        fn stop_stream(&self) {}
        fn inject_input(&self, _event: HostInputEvent) {}
    }

    #[test]
    fn packetizes_gen7_video_frame_matching_moonlight_invariants() {
        let annexb = vec![0xABu8; 3200];
        let mut rtp_seq = 10u16;
        let mut spi = 42u32;
        let pkts = video_rtp::packetize_video_frame(
            &annexb,
            true,
            1,
            9000,
            37,
            1024,
            &mut rtp_seq,
            &mut spi,
        );
        assert_eq!(pkts.len(), 4);
        assert_eq!(rtp_seq, 14);
        assert_eq!(spi, 46);
        for p in &pkts[..3] {
            assert_eq!(p.len(), 16 + 1024);
            assert_eq!(p[0], 0x90);
        }
        let first = &pkts[0];
        assert_eq!(u32::from_le_bytes(first[16..20].try_into().unwrap()) >> 8, 42);
        assert_eq!(u32::from_le_bytes(first[20..24].try_into().unwrap()), 1);
        assert_eq!(first[24], 0x05);
        assert_eq!(first[32], 0x01);
        assert_eq!(u16::from_le_bytes([first[33], first[34]]), 37);
        assert_eq!(first[35], 2);
        assert_eq!(pkts.last().unwrap()[24], 0x03);
    }

    #[test]
    fn packetizes_gen7_opus_audio_rtp_matching_moonlight_invariants() {
        let mut seq = 0u16;
        let mut ts = 0u32;
        let p0 = video_rtp::packetize_audio_opus_frame(&[0xF8u8; 60], &mut seq, &mut ts);
        let p1 = video_rtp::packetize_audio_opus_frame(&[0xF8u8; 60], &mut seq, &mut ts);
        assert_eq!(p0.len(), 72);
        assert_eq!(p0[0], 0x80);
        assert_eq!(p0[1], 97); // RTP_PAYLOAD_TYPE_AUDIO
        assert_eq!(u16::from_be_bytes([p0[2], p0[3]]), 0);
        assert_eq!(u32::from_be_bytes([p0[4], p0[5], p0[6], p0[7]]), 0);
        assert_eq!(u16::from_be_bytes([p1[2], p1[3]]), 1);
        assert_eq!(u32::from_be_bytes([p1[4], p1[5], p1[6], p1[7]]), 5);
    }

    #[test]
    fn parses_rtsp_announce_sdp_and_emits_hevc_describe() {
        let desc = rtsp::build_describe_sdp();
        assert!(desc.contains("sprop-parameter-sets=AAAAAU"));
        assert!(desc.contains("x-ss-general.encryptionSupported:1"));

        let sdp = "a=x-nv-video[0].clientViewportWd:2560\r\n\
                   a=x-nv-video[0].clientViewportHt:1600\r\n\
                   a=x-nv-video[0].maxFPS:120\r\n\
                   a=x-nv-video[0].packetSize:1024\r\n\
                   a=x-nv-vqos[0].bw.maximumBitrateKbps:80000\r\n\
                   a=x-nv-vqos[0].bitStreamFormat:1\r\n\
                   a=x-nv-video[0].dynamicRangeMode:1\r\n\
                   a=x-ss-video[0].chromaSamplingType:1\r\n";
        let parsed = rtsp::parse_announce_sdp(sdp, &NegotiatedStreamParams::default());
        assert_eq!(parsed.width, 2560);
        assert_eq!(parsed.height, 1600);
        assert_eq!(parsed.fps, 120);
        assert_eq!(parsed.bitrate_kbps, 80_000);
        assert_eq!(parsed.codec_mode, 3);

        // Verify H.264-only client (e.g. fresh Windows without HEVC extension) negotiates codec_mode = 0
        let h264_sdp = "a=x-nv-vqos[0].bitStreamFormat:0\r\n";
        let parsed_h264 = rtsp::parse_announce_sdp(h264_sdp, &NegotiatedStreamParams::default());
        assert_eq!(parsed_h264.codec_mode, 0);
    }

    #[test]
    fn decrypts_sunshine_v2_encrypted_control_packet() {
        let rikey = [0x42u8; 16];
        let seq = 7u32;
        let mut iv12 = [0u8; 12];
        iv12[0..4].copy_from_slice(&seq.to_le_bytes());
        iv12[10] = b'C';
        iv12[11] = b'C';

        let inner = [0x02u8, 0x03, 0x02, 0x00, 0x00, 0x00];
        let mut tag = [0u8; 16];
        let ct = encrypt_aead(Cipher::aes_128_gcm(), &rikey, Some(&iv12), &[], &inner, &mut tag)
            .unwrap();

        let enc_len = (4 + 16 + ct.len()) as u16;
        let mut wire = Vec::new();
        wire.extend_from_slice(&0x0001u16.to_le_bytes());
        wire.extend_from_slice(&enc_len.to_le_bytes());
        wire.extend_from_slice(&seq.to_le_bytes());
        wire.extend_from_slice(&tag);
        wire.extend_from_slice(&ct);

        let (ptype, payload) = control::decrypt_control_packet(&rikey, &wire).unwrap();
        assert_eq!(ptype, 0x0302);
        assert_eq!(payload, vec![0, 0]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn e2e_moonlight_client_pair_applist_launch_and_rtsp_handshake() {
        use std::io::{Read, Write};
        use std::net::TcpStream;

        let tmp_dir = std::env::temp_dir().join(format!(
            "fastdesk_host_proto_e2e_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);

        let base_port: u16 = 39889;
        let host = Arc::new(
            NativeHostHandle::start_in_dir(
                "TestHost".into(),
                base_port,
                tmp_dir.clone(),
                Arc::new(DummyBackend),
            )
            .expect("start NativeHostHandle"),
        );

        let info0 = fastdesk_moonlight_client::fetch_server_info("127.0.0.1", base_port)
            .expect("fetch_server_info initial");
        assert_eq!(info0.hostname, "TestHost");
        assert_eq!(info0.https_port, base_port - 5);
        assert!(!info0.paired);

        let host_for_pin = Arc::clone(&host);
        let pin_task = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(80));
            host_for_pin.approve_pin("5194");
        });
        let pair_res = tokio::task::spawn_blocking(move || {
            fastdesk_moonlight_client::pair_with_host("127.0.0.1", base_port, "5194")
        })
        .await
        .unwrap()
        .expect("pair_with_host should succeed");
        pin_task.join().unwrap();
        assert_eq!(pair_res, "paired");

        let info1 = fastdesk_moonlight_client::fetch_server_info("127.0.0.1", base_port)
            .expect("fetch_server_info paired");
        assert!(info1.paired);

        let apps = fastdesk_moonlight_client::fetch_app_list("127.0.0.1", base_port - 5)
            .expect("fetch_app_list");
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].title, "Desktop");

        let launched = fastdesk_moonlight_client::launch_desktop_session(
            "127.0.0.1",
            base_port,
            1920,
            1080,
            60,
            40_000,
            false,
        )
        .expect("launch_desktop_session");
        assert_eq!(
            launched.rtsp_session_url,
            format!("rtsp://127.0.0.1:{}", base_port + 21)
        );

        let rtsp_port = base_port + 21;
        let rtsp_tx = |req: &str| -> String {
            let mut s = TcpStream::connect(("127.0.0.1", rtsp_port)).expect("rtsp connect");
            s.write_all(req.as_bytes()).unwrap();
            let mut resp = String::new();
            s.read_to_string(&mut resp).unwrap();
            resp
        };
        assert!(rtsp_tx("OPTIONS rtsp://127.0.0.1:39910 RTSP/1.0\r\nCSeq: 1\r\n\r\n")
            .starts_with("RTSP/1.0 200 OK"));
        assert!(rtsp_tx("DESCRIBE rtsp://127.0.0.1:39910 RTSP/1.0\r\nCSeq: 2\r\n\r\n")
            .contains("sprop-parameter-sets=AAAAAU"));
        assert!(rtsp_tx("SETUP streamid=audio/0/0 RTSP/1.0\r\nCSeq: 3\r\n\r\n")
            .contains(&format!("server_port={}", base_port + 11)));
        assert!(rtsp_tx("SETUP streamid=video/0/0 RTSP/1.0\r\nCSeq: 4\r\n\r\n")
            .contains(&format!("server_port={}", base_port + 9)));
        assert!(rtsp_tx("SETUP streamid=control/13/0 RTSP/1.0\r\nCSeq: 5\r\n\r\n")
            .contains(&format!("server_port={}", base_port + 10)));

        fastdesk_moonlight_client::cancel_session("127.0.0.1", base_port - 5)
            .expect("cancel_session");
        let info2 = fastdesk_moonlight_client::fetch_server_info("127.0.0.1", base_port)
            .expect("fetch_server_info after cancel");
        assert_eq!(info2.current_game, 0);

        drop(host);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}

use crate::core_client::{
    CoreClientSession, CoreClientStreams, DisplayMode, OsKind, StreamSpec, CORE_ALPN,
};
use crate::mic::{MicPacket, DTX, FEC, FRAME_SAMPLES, FRAME_US, MIC_RATE};
use crate::{shared_runtime, tunnel::build_endpoint_addr};
use iroh::dns::DnsResolver;
use iroh::endpoint::{presets, BindOpts, NetReportConfig, PortmapperConfig};
use iroh::{Endpoint, RelayMode, SecretKey};
use jni::objects::{JClass, JShortArray, JString};
use jni::sys::{jint, jstring};
use jni::JNIEnv;
use serde::Deserialize;
use std::cell::RefCell;
use std::ffi::c_void;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::ptr::NonNull;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpStream, UdpSocket};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use zeroize::Zeroizing;

const SETUP_ADDRESS: &str = "127.0.0.1:27997";
const USB_PROXY_ADDRESS: &str = "127.0.0.1:27998";
const MAX_UDP_PAYLOAD: usize = 65_507;
const MAX_METADATA_BYTES: u64 = 512;
const MAX_FRAMES: u16 = 250;
const DTX_REFRESH_FRAMES: u16 = 20;

thread_local! {
    // The QA worker owns connect, encode and close. This keeps the encoder on one thread.
    static RUN: RefCell<Option<MicRun>> = const { RefCell::new(None) };
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pairing {
    endpoint_id: String,
    direct_addr: SocketAddrV4,
    auth_key_hex: String,
}

async fn pair(ticket: &str, client_id: &[u8; 32]) -> Result<Pairing, &'static str> {
    let mut stream = TcpStream::connect(SETUP_ADDRESS)
        .await
        .map_err(|_| "ADB setup connection failed")?;
    let request = Zeroizing::new(format!("{ticket} {}\n", hex::encode(client_id)));
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|_| "ADB setup request failed")?;

    let mut response = Zeroizing::new(Vec::new());
    BufReader::new(stream.take(MAX_METADATA_BYTES + 1))
        .read_until(b'\n', &mut response)
        .await
        .map_err(|_| "ADB setup response failed")?;
    if response.len() as u64 > MAX_METADATA_BYTES || response.last() != Some(&b'\n') {
        return Err("ADB setup response missing or too long");
    }
    serde_json::from_slice(&response).map_err(|_| "ADB setup response is invalid")
}

struct UsbProxy {
    address: SocketAddr,
    forward: JoinHandle<()>,
}

impl UsbProxy {
    async fn open(ticket: &str, endpoint: SocketAddr) -> Result<Self, &'static str> {
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| "Could not bind the USB UDP proxy")?;
        udp.connect(endpoint)
            .await
            .map_err(|_| "Could not connect the USB UDP proxy to Core")?;
        let address = udp.local_addr().map_err(|_| "No USB UDP proxy address")?;

        let mut tcp = TcpStream::connect(USB_PROXY_ADDRESS)
            .await
            .map_err(|_| "ADB USB proxy connection failed")?;
        tcp.set_nodelay(true)
            .map_err(|_| "ADB USB proxy setup failed")?;
        let request = Zeroizing::new(format!("{ticket}\n"));
        tcp.write_all(request.as_bytes())
            .await
            .map_err(|_| "ADB USB proxy request failed")?;

        let forward = tokio::spawn(async move {
            let (mut read, mut write) = tcp.into_split();
            let to_windows = async {
                let mut datagram = vec![0u8; 2 + MAX_UDP_PAYLOAD];
                loop {
                    let size = udp.recv(&mut datagram[2..]).await?;
                    if size == 0 {
                        return Err(std::io::ErrorKind::InvalidData.into());
                    }
                    datagram[..2].copy_from_slice(&(size as u16).to_be_bytes());
                    write.write_all(&datagram[..size + 2]).await?;
                }
            };
            let to_android = async {
                let mut datagram = vec![0u8; MAX_UDP_PAYLOAD];
                loop {
                    let size = usize::from(read.read_u16().await?);
                    if size == 0 || size > MAX_UDP_PAYLOAD {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "invalid UDP frame length",
                        ));
                    }
                    read.read_exact(&mut datagram[..size]).await?;
                    udp.send(&datagram[..size]).await?;
                }
            };
            let _: std::io::Result<((), ())> = tokio::try_join!(to_windows, to_android);
        });
        Ok(Self { address, forward })
    }
}

impl Drop for UsbProxy {
    fn drop(&mut self) {
        self.forward.abort();
    }
}

struct MicRun {
    session: CoreClientSession,
    _streams: CoreClientStreams,
    endpoint: Endpoint,
    encoder: OpusEncoder,
    sequence: u16,
    last_dtx: Option<u16>,
    usb_proxy: Option<UsbProxy>,
}

impl MicRun {
    async fn connect(ticket: &str) -> Result<Self, &'static str> {
        let encoder = OpusEncoder::new()?;
        let secret = SecretKey::generate();
        let client_id = *secret.public().as_bytes();
        let pairing = timeout(Duration::from_secs(3), pair(ticket, &client_id))
            .await
            .map_err(|_| "ADB setup timed out")??;
        let key_hex = Zeroizing::new(pairing.auth_key_hex);
        let ip = pairing.direct_addr.ip();
        let use_usb = *ip == Ipv4Addr::LOCALHOST;
        if pairing.direct_addr.port() == 0
            || !(use_usb || ip.is_private() || ip.is_link_local())
            || pairing.endpoint_id.len() != 64
        {
            return Err("Invalid QA Core address or endpoint ID");
        }
        let mut key = Zeroizing::new([0u8; 32]);
        hex::decode_to_slice(key_hex.as_bytes(), &mut *key).map_err(|_| "Invalid setup key")?;

        let mut builder = Endpoint::builder(presets::Minimal)
            .secret_key(secret)
            .clear_address_lookup()
            .relay_mode(RelayMode::Disabled)
            .dns_resolver(DnsResolver::builder().disable_fallback().build())
            .portmapper_config(PortmapperConfig::Disabled)
            .net_report_config(NetReportConfig::minimal());
        if use_usb {
            builder = builder
                .clear_ip_transports()
                .bind_addr_with_opts(
                    (Ipv4Addr::LOCALHOST, 0),
                    BindOpts::default()
                        .set_prefix_len(32)
                        .set_is_default_route(false)
                        .set_is_required(true),
                )
                .map_err(|_| "Could not configure Core loopback")?;
        }
        let endpoint = builder
            .bind()
            .await
            .map_err(|_| "Could not bind the Core endpoint")?;
        let usb_proxy = if use_usb {
            let address = endpoint
                .bound_sockets()
                .into_iter()
                .next()
                .ok_or("No Core loopback socket")?;
            Some(
                timeout(Duration::from_secs(3), UsbProxy::open(ticket, address))
                    .await
                    .map_err(|_| "ADB USB proxy timed out")??,
            )
        } else {
            None
        };
        let udp_peer = usb_proxy
            .as_ref()
            .map(|p| p.address)
            .unwrap_or(pairing.direct_addr.into());
        let addr = build_endpoint_addr(&pairing.endpoint_id, &[udp_peer.to_string()], None)
            .map_err(|_| "Invalid Core endpoint ID")?;
        let conn = timeout(Duration::from_secs(5), endpoint.connect(addr, CORE_ALPN))
            .await
            .map_err(|_| {
                if use_usb {
                    "Core USB connection timed out"
                } else {
                    "Core LAN connection timed out"
                }
            })?
            .map_err(|_| {
                if use_usb {
                    "Core USB connection failed"
                } else {
                    "Core LAN connection failed"
                }
            })?;
        let requested = StreamSpec {
            display_mode: DisplayMode::Physical,
            virtual_display: false,
            privacy_screen: false,
            ..StreamSpec::default()
        };
        let (session, streams) = CoreClientSession::attach_with_mic(
            conn,
            client_id,
            *key,
            "FastDesk Android Microphone QA".into(),
            OsKind::Unknown,
            requested,
            None,
        )
        .await
        .map_err(|_| "Core microphone handshake failed")?;
        if !session
            .server_hello
            .capabilities
            .extensions
            .supports_mic_passthrough
        {
            session.close(false).await;
            return Err("The Core host did not accept microphone uplink");
        }

        Ok(Self {
            session,
            _streams: streams,
            endpoint,
            encoder,
            sequence: 0,
            last_dtx: None,
            usb_proxy: usb_proxy,
        })
    }

    fn send(&mut self, pcm: &[i16; FRAME_SAMPLES]) -> Result<usize, &'static str> {
        if self.sequence >= MAX_FRAMES || self.session.connection().close_reason().is_some() {
            return Err("The Core microphone session ended");
        }
        let sequence = self.sequence;
        self.sequence += 1;
        let mut buf = Zeroizing::new([0u8; 512]);
        let length = self.encoder.encode(pcm, &mut buf)?;
        let dtx = length == 1;
        if dtx
            && self
                .last_dtx
                .is_some_and(|last| sequence - last < DTX_REFRESH_FRAMES)
        {
            return Ok(0);
        }
        self.last_dtx = dtx.then_some(sequence);
        self.session
            .send_mic(&MicPacket {
                seq: sequence,
                capture_ts_us: u32::from(sequence) * FRAME_US,
                flags: if dtx { DTX } else { FEC },
                opus_payload: bytes::Bytes::copy_from_slice(&buf[..length]),
            })
            .map_err(|_| "The Core microphone packet could not be sent")?;
        Ok(length)
    }

    async fn close(self) {
        self.session.stop_mic();
        let _ = timeout(Duration::from_secs(1), self.session.close(false)).await;
        let _ = timeout(Duration::from_secs(1), self.endpoint.close()).await;
    }
}

#[link(name = "opus", kind = "static")]
extern "C" {
    fn opus_encoder_create(
        rate: i32,
        channels: i32,
        application: i32,
        err: *mut i32,
    ) -> *mut c_void;
    fn opus_encoder_ctl(enc: *mut c_void, request: i32, ...) -> i32;
    fn opus_encode(enc: *mut c_void, pcm: *const i16, frames: i32, buf: *mut u8, bytes: i32)
        -> i32;
    fn opus_encoder_destroy(enc: *mut c_void);
}

struct OpusEncoder(NonNull<c_void>);

impl OpusEncoder {
    fn new() -> Result<Self, &'static str> {
        const OPUS_APPLICATION_VOIP: i32 = 2048;
        let mut status = 0;
        // All pointers come from libopus and are owned by this encoder.
        let ptr =
            unsafe { opus_encoder_create(MIC_RATE as i32, 1, OPUS_APPLICATION_VOIP, &mut status) };
        let encoder = Self(NonNull::new(ptr).ok_or("Could not initialize the Opus encoder")?);
        for (setting, value) in [
            (4002, 24_000_i32), // OPUS_SET_BITRATE
            (4006, 1),          // OPUS_SET_VBR
            (4012, 1),          // OPUS_SET_INBAND_FEC
            (4014, 5),          // OPUS_SET_PACKET_LOSS_PERC
            (4016, 1),          // OPUS_SET_DTX
        ] {
            if unsafe { opus_encoder_ctl(encoder.0.as_ptr(), setting, value) } != 0 {
                return Err("Could not configure the Opus encoder");
            }
        }
        Ok(encoder)
    }

    fn encode(
        &mut self,
        pcm: &[i16; FRAME_SAMPLES],
        buf: &mut [u8; 512],
    ) -> Result<usize, &'static str> {
        let length = unsafe {
            opus_encode(
                self.0.as_ptr(),
                pcm.as_ptr(),
                FRAME_SAMPLES as i32,
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        if length <= 0 {
            return Err("Could not encode the microphone frame");
        }
        Ok(length as usize)
    }
}

impl Drop for OpusEncoder {
    fn drop(&mut self) {
        unsafe { opus_encoder_destroy(self.0.as_ptr()) };
    }
}

fn start(env: &mut JNIEnv<'_>, ticket: &JString<'_>) -> Result<&'static str, &'static str> {
    let ticket = Zeroizing::new(String::from(
        env.get_string(ticket)
            .map_err(|_| "Missing ADB setup ticket")?,
    ));
    if ticket.len() != 64 || !ticket.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return Err("ADB setup ticket must be 32 bytes in hexadecimal");
    }
    RUN.with_borrow_mut(|run| {
        if run.is_some() {
            return Err("A Core microphone session is already running");
        }
        let connected = shared_runtime().block_on(MicRun::connect(&ticket))?;
        let route = if connected.usb_proxy.is_some() {
            "usb"
        } else {
            "lan"
        };
        *run = Some(connected);
        Ok(route)
    })
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_qa_micprobe_CoreMicProbeActivity_nativeConnect(
    mut env: JNIEnv,
    _class: JClass,
    ticket: JString,
) -> jstring {
    let message = match start(&mut env, &ticket) {
        Ok(route) => route,
        Err(message) => message,
    };
    env.new_string(message)
        .map(|value| value.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_qa_micprobe_CoreMicProbeActivity_nativeSend(
    mut env: JNIEnv,
    _class: JClass,
    frame: JShortArray,
) -> jint {
    let mut pcm = Zeroizing::new([0i16; FRAME_SAMPLES]);
    if env.get_array_length(&frame).ok() != Some(FRAME_SAMPLES as i32)
        || env.get_short_array_region(&frame, 0, &mut *pcm).is_err()
    {
        return -1;
    }
    let result = RUN.with_borrow_mut(|run| {
        run.as_mut()
            .ok_or("No active Core microphone session")?
            .send(&pcm)
    });
    match result {
        Ok(length) => length as jint,
        Err(message) => {
            let _ = env.throw_new("java/lang/IllegalStateException", message);
            -1
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_fastdesk_qa_micprobe_CoreMicProbeActivity_nativeClose(
    _env: JNIEnv,
    _class: JClass,
) {
    if let Some(run) = RUN.with_borrow_mut(Option::take) {
        shared_runtime().block_on(run.close());
    }
}

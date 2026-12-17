//! Minimal owned bindings to the libopus already linked by host-win.
use fastdesk_core_proto::mic::{MicPacket, Playout, DTX, FEC, FRAME_SAMPLES, MIC_RATE};
use std::ffi::c_void;
use std::ptr::NonNull;

#[link(name = "opus", kind = "static")]
extern "C" {
    fn opus_encoder_create(
        rate: i32,
        channels: i32,
        application: i32,
        error: *mut i32,
    ) -> *mut c_void;
    fn opus_encoder_destroy(state: *mut c_void);
    fn opus_encoder_ctl(state: *mut c_void, request: i32, ...) -> i32;
    fn opus_encode(state: *mut c_void, pcm: *const i16, n: i32, buf: *mut u8, size: i32) -> i32;
    fn opus_decoder_create(rate: i32, channels: i32, error: *mut i32) -> *mut c_void;
    fn opus_decoder_destroy(state: *mut c_void);
    fn opus_decode(
        state: *mut c_void,
        data: *const u8,
        len: i32,
        output: *mut i16,
        n: i32,
        fec: i32,
    ) -> i32;
}

pub struct Encoder(NonNull<c_void>);
pub struct Decoder(NonNull<c_void>);
impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { opus_encoder_destroy(self.0.as_ptr()) }
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { opus_decoder_destroy(self.0.as_ptr()) }
    }
}

impl Encoder {
    pub fn new() -> Result<Self, String> {
        let mut error = 0;
        // OPUS_APPLICATION_VOIP, one 48 kHz channel. CTLs below take an int.
        let ptr = unsafe { opus_encoder_create(MIC_RATE as i32, 1, 2048, &mut error) };
        let enc = Self(NonNull::new(ptr).ok_or_else(|| format!("opus encoder: {error}"))?);
        for (ctl, value) in [
            (4002, 24_000_i32), // SET_BITRATE
            (4006, 1),          // SET_VBR
            (4012, 1),          // SET_INBAND_FEC
            (4014, 5),          // SET_PACKET_LOSS_PERC
            (4016, 1),
        ]
        // SET_DTX
        {
            let status = unsafe { opus_encoder_ctl(ptr, ctl, value) };
            if status != 0 {
                return Err(format!("opus encoder ctl {ctl}: {status}"));
            }
        }
        Ok(enc)
    }
    pub fn lookahead(&self) -> Result<u32, String> {
        let mut samples = 0i32;
        let status = unsafe { opus_encoder_ctl(self.0.as_ptr(), 4027, &mut samples as *mut i32) };
        if status != 0 || samples < 0 {
            return Err("could not measure Opus lookahead".into());
        }
        Ok(samples as u32)
    }
    pub fn packet(
        &mut self,
        pcm: &[i16; FRAME_SAMPLES],
        seq: u16,
        ts: u32,
    ) -> Result<MicPacket, String> {
        let mut buf = [0u8; 512];
        let len = unsafe {
            opus_encode(
                self.0.as_ptr(),
                pcm.as_ptr(),
                FRAME_SAMPLES as i32,
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        if len <= 0 {
            return Err(format!("opus encode: {len}"));
        }
        Ok(MicPacket {
            seq,
            capture_ts_us: ts,
            flags: if len == 1 { DTX } else { FEC },
            opus_payload: bytes::Bytes::copy_from_slice(&buf[..len as usize]),
        })
    }
}
impl Decoder {
    pub fn new() -> Result<Self, String> {
        let mut error = 0;
        let ptr = unsafe { opus_decoder_create(MIC_RATE as i32, 1, &mut error) };
        Ok(Self(
            NonNull::new(ptr).ok_or_else(|| format!("opus decoder: {error}"))?,
        ))
    }
    pub fn decode(&mut self, slot: Playout) -> Result<[i16; FRAME_SAMPLES], String> {
        let (data, len, fec) = match &slot {
            Playout::Silence => return Ok([0; FRAME_SAMPLES]),
            Playout::Plc => (std::ptr::null(), 0, 0),
            Playout::Frame(b) | Playout::Fec(b) => (
                b.as_ptr(),
                i32::try_from(b.len()).map_err(|_| "payload too large")?,
                i32::from(matches!(&slot, Playout::Fec(_))),
            ),
        };
        let mut pcm = [0i16; FRAME_SAMPLES];
        let n = unsafe {
            opus_decode(
                self.0.as_ptr(),
                data,
                len,
                pcm.as_mut_ptr(),
                FRAME_SAMPLES as i32,
                fec,
            )
        };
        if n != FRAME_SAMPLES as i32 {
            return Err(format!("opus decode: expected 960, got {n}"));
        }
        Ok(pcm)
    }
}

#[test]
fn opus_voip_dtx_and_concealment() {
    let mut enc = Encoder::new().unwrap();
    let mut dec = Decoder::new().unwrap();
    let mut dtx_count = 0;
    for seq in 0..100 {
        let p = enc
            .packet(&[0; FRAME_SAMPLES], seq, u32::from(seq) * 20_000)
            .unwrap();
        dtx_count += usize::from(p.flags == DTX);
        assert!(p.encode().is_ok());
        dec.decode(Playout::Frame(p.opus_payload)).unwrap();
    }
    assert!(dtx_count > 70);
    dec.decode(Playout::Plc).unwrap();
}

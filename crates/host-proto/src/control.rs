use openssl::symm::{decrypt_aead, Cipher};
use std::ffi::c_void;
use std::sync::{Arc, Mutex};

const PT_ENC_CONTROL_V1: u16 = 0x0001;
const PT_REQUEST_IDR_ENC: u16 = 0x0302;
const PT_RFI_REQUEST: u16 = 0x0301;
const PT_INPUT_DATA: u16 = 0x0206;

const MAGIC_KEY_DOWN: u32 = 0x0000_0003;
const MAGIC_KEY_UP: u32 = 0x0000_0004;
const MAGIC_MOUSE_ABS: u32 = 0x0000_0005;
const MAGIC_MOUSE_REL: u32 = 0x0000_0006;
const MAGIC_MOUSE_REL_GEN5: u32 = 0x0000_0007;
const MAGIC_MOUSE_BTN_DOWN_GEN5: u32 = 0x0000_0008;
const MAGIC_MOUSE_BTN_UP_GEN5: u32 = 0x0000_0009;
const MAGIC_SCROLL_GEN5: u32 = 0x0000_000A;
const MAGIC_HSCROLL_SS: u32 = 0x5500_0001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostInputEvent {
    MouseMoveAbs { x: i16, y: i16, ref_w: i16, ref_h: i16 },
    MouseMoveRel { dx: i16, dy: i16 },
    MouseButton { ml_button: u8, down: bool },
    Scroll { vertical: i16, horizontal: i16 },
    Key { vk: u16, down: bool, ml_mods: u8 },
    Reset,
}

extern "C" {
    fn fd_host_proto_enet_start(
        port: u16,
        packet_cb: extern "C" fn(*mut c_void, u8, *const u8, usize),
        event_cb: extern "C" fn(*mut c_void, i32),
        ctx: *mut c_void,
    ) -> *mut c_void;
    fn fd_host_proto_enet_stop(handle: *mut c_void);
}

/// Decrypt a Moonlight Gen7 AES-128-GCM encrypted ENet control packet (`0x0001`) into
/// `(inner_type, inner_payload)`. Strictly requires an active non-zero session `rikey` and
/// rejects plaintext/unauthenticated control packets.
pub fn decrypt_control_packet(rikey: &[u8; 16], raw: &[u8]) -> Option<(u16, Vec<u8>)> {
    if raw.len() < 24 || *rikey == [0u8; 16] {
        return None;
    }
    let outer_type = u16::from_le_bytes([raw[0], raw[1]]);
    if outer_type != PT_ENC_CONTROL_V1 {
        return None;
    }

    // Encrypted header: type(2) + length(2) + seq(4) + tag(16) + ciphertext
    let enc_len = u16::from_le_bytes([raw[2], raw[3]]) as usize;
    if enc_len < 24 || raw.len() < 4 + enc_len {
        return None;
    }
    let seq = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
    let tag = &raw[8..24];
    let ct_len = enc_len - 20;
    let ciphertext = &raw[24..24 + ct_len];

    // Try SS_ENC_CONTROL_V2 12-byte IV first: [seq_le4, 0..0, 'C', 'C']
    let mut iv12 = [0u8; 12];
    iv12[0..4].copy_from_slice(&seq.to_le_bytes());
    iv12[10] = b'C';
    iv12[11] = b'C';

    let plain = decrypt_aead(Cipher::aes_128_gcm(), rikey, Some(&iv12), &[], ciphertext, tag)
        .or_else(|_| {
            let mut iv16 = [0u8; 16];
            iv16[0] = seq as u8;
            decrypt_aead(Cipher::aes_128_gcm(), rikey, Some(&iv16), &[], ciphertext, tag)
        })
        .ok()?;

    if plain.len() < 4 {
        return None;
    }
    let inner_type = u16::from_le_bytes([plain[0], plain[1]]);
    let inner_len = u16::from_le_bytes([plain[2], plain[3]]) as usize;
    let payload = if plain.len() >= 4 + inner_len {
        plain[4..4 + inner_len].to_vec()
    } else {
        plain[4..].to_vec()
    };
    Some((inner_type, payload))
}

pub fn parse_input_payload(payload: &[u8]) -> Option<HostInputEvent> {
    if payload.len() < 8 {
        return None;
    }
    let magic = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
    let body = &payload[8..];
    match magic {
        MAGIC_MOUSE_ABS if body.len() >= 10 => Some(HostInputEvent::MouseMoveAbs {
            x: i16::from_be_bytes([body[0], body[1]]),
            y: i16::from_be_bytes([body[2], body[3]]),
            ref_w: i16::from_be_bytes([body[6], body[7]]),
            ref_h: i16::from_be_bytes([body[8], body[9]]),
        }),
        MAGIC_MOUSE_REL | MAGIC_MOUSE_REL_GEN5 if body.len() >= 4 => {
            Some(HostInputEvent::MouseMoveRel {
                dx: i16::from_be_bytes([body[0], body[1]]),
                dy: i16::from_be_bytes([body[2], body[3]]),
            })
        }
        MAGIC_MOUSE_BTN_DOWN_GEN5 if !body.is_empty() => Some(HostInputEvent::MouseButton {
            ml_button: body[0],
            down: true,
        }),
        MAGIC_MOUSE_BTN_UP_GEN5 if !body.is_empty() => Some(HostInputEvent::MouseButton {
            ml_button: body[0],
            down: false,
        }),
        MAGIC_SCROLL_GEN5 if body.len() >= 2 => Some(HostInputEvent::Scroll {
            vertical: i16::from_be_bytes([body[0], body[1]]),
            horizontal: 0,
        }),
        MAGIC_HSCROLL_SS if body.len() >= 2 => Some(HostInputEvent::Scroll {
            vertical: 0,
            horizontal: i16::from_be_bytes([body[0], body[1]]),
        }),
        MAGIC_KEY_DOWN | MAGIC_KEY_UP if body.len() >= 4 => Some(HostInputEvent::Key {
            vk: u16::from_le_bytes([body[1], body[2]]),
            down: magic == MAGIC_KEY_DOWN,
            ml_mods: body[3],
        }),
        _ => None,
    }
}

struct ControlCtx {
    rikey: Mutex<[u8; 16]>,
    on_idr: Arc<dyn Fn() + Send + Sync>,
    on_disconnect: Arc<dyn Fn() + Send + Sync>,
    on_input: Arc<dyn Fn(HostInputEvent) + Send + Sync>,
}

extern "C" fn on_enet_packet(ctx: *mut c_void, _channel: u8, data: *const u8, len: usize) {
    if ctx.is_null() || data.is_null() || len == 0 {
        return;
    }
    let state = unsafe { &*(ctx as *const ControlCtx) };
    let slice = unsafe { std::slice::from_raw_parts(data, len) };
    let key = *state.rikey.lock().unwrap_or_else(|e| e.into_inner());
    let Some((ptype, payload)) = decrypt_control_packet(&key, slice) else {
        return;
    };
    match ptype {
        PT_REQUEST_IDR_ENC | PT_RFI_REQUEST => {
            (state.on_idr)();
        }
        PT_INPUT_DATA => {
            if let Some(ev) = parse_input_payload(&payload) {
                (state.on_input)(ev);
            }
        }
        _ => {}
    }
}

extern "C" fn on_enet_event(ctx: *mut c_void, ev_type: i32) {
    if ctx.is_null() {
        return;
    }
    let state = unsafe { &*(ctx as *const ControlCtx) };
    if ev_type == 1 {
        (state.on_idr)();
    } else if ev_type == 2 {
        (state.on_input)(HostInputEvent::Reset);
        (state.on_disconnect)();
    }
}

pub struct ControlServer {
    raw: *mut c_void,
    ctx_ptr: *mut ControlCtx,
}

unsafe impl Send for ControlServer {}
unsafe impl Sync for ControlServer {}

impl ControlServer {
    pub fn start(
        port: u16,
        on_idr: Arc<dyn Fn() + Send + Sync>,
        on_disconnect: Arc<dyn Fn() + Send + Sync>,
        on_input: Arc<dyn Fn(HostInputEvent) + Send + Sync>,
    ) -> Result<Self, String> {
        let boxed = Box::new(ControlCtx {
            rikey: Mutex::new([0u8; 16]),
            on_idr,
            on_disconnect,
            on_input,
        });
        let ctx_ptr = Box::into_raw(boxed);

        let raw = unsafe {
            fd_host_proto_enet_start(port, on_enet_packet, on_enet_event, ctx_ptr as *mut c_void)
        };
        if raw.is_null() {
            unsafe { drop(Box::from_raw(ctx_ptr)) };
            return Err(format!("bind ENet control UDP :{port} failed"));
        }
        Ok(Self { raw, ctx_ptr })
    }

    pub fn set_rikey(&self, key: [u8; 16]) {
        let ctx = unsafe { &*self.ctx_ptr };
        if let Ok(mut g) = ctx.rikey.lock() {
            *g = key;
        }
    }

    pub fn clear_rikey(&self) {
        self.set_rikey([0u8; 16]);
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                fd_host_proto_enet_stop(self.raw);
            }
            self.raw = std::ptr::null_mut();
        }
        if !self.ctx_ptr.is_null() {
            let ctx = unsafe { Box::from_raw(self.ctx_ptr) };
            (ctx.on_input)(HostInputEvent::Reset);
            self.ctx_ptr = std::ptr::null_mut();
        }
    }
}

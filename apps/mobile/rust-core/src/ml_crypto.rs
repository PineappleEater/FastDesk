//! Pure-Rust implementation of `moonlight-common-c`'s `PlatformCrypto.h` C ABI.
//!
//! Replaces `PlatformCrypto.c` (the only file in `moonlight-common-c` that depends on OpenSSL),
//! enabling zero-OpenSSL static cross-compilation to iOS, Android, macOS, and Linux.

use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes128;
use aes_gcm::aead::consts::{U12, U16};
use aes_gcm::aead::{AeadInPlace, Nonce, Tag};
use aes_gcm::AesGcm;
use rand::rngs::OsRng;
use rand::RngCore;
use std::ffi::{c_int, c_uint, c_void};

const ALGORITHM_AES_CBC: c_int = 1;
const ALGORITHM_AES_GCM: c_int = 2;

const CIPHER_FLAG_RESET_IV: c_int = 0x01;
const CIPHER_FLAG_FINISH: c_int = 0x02;
const CIPHER_FLAG_PAD_TO_BLOCK_SIZE: c_int = 0x04;
const CIPHER_FLAG_NO_REPLAY_CHECK: c_int = 0x08;

const REPLAY_WINDOW_SIZE: u32 = 512;
const REPLAY_WINDOW_WORDS: usize = (REPLAY_WINDOW_SIZE / 64) as usize;

type Aes128Gcm12 = AesGcm<Aes128, U12>;
type Aes128Gcm16 = AesGcm<Aes128, U16>;

#[derive(Clone, Default)]
struct ReplayWindow {
    decrypted_authed_message: bool,
    last_decrypted_authed_seq_num: u32,
    window: [u64; REPLAY_WINDOW_WORDS],
}

pub struct RustCryptoContext {
    replay_windows: Vec<ReplayWindow>,
    cbc_initialized: bool,
    cbc_iv: [u8; 16],
    cbc_partial: Vec<u8>,
}

impl RustCryptoContext {
    fn new(replay_window_count: u8) -> Self {
        Self {
            replay_windows: vec![ReplayWindow::default(); replay_window_count as usize],
            cbc_initialized: false,
            cbc_iv: [0u8; 16],
            cbc_partial: Vec::with_capacity(32),
        }
    }

    fn is_replayed(&self, algorithm: c_int, flags: c_int, idx: u8, seq: u32) -> bool {
        if algorithm == ALGORITHM_AES_CBC || (flags & CIPHER_FLAG_NO_REPLAY_CHECK) != 0 {
            return false;
        }
        let Some(win) = self.replay_windows.get(idx as usize) else {
            return true;
        };
        if !win.decrypted_authed_message {
            return false;
        }
        let diff = seq.wrapping_sub(win.last_decrypted_authed_seq_num);
        if diff > 0 && diff < 0x8000_0000 {
            return false;
        }
        if diff == 0 {
            return true;
        }
        let offset = win.last_decrypted_authed_seq_num.wrapping_sub(seq);
        if offset >= REPLAY_WINDOW_SIZE {
            return true;
        }
        let word_idx = (offset / 64) as usize;
        let bit_idx = offset % 64;
        (win.window[word_idx] & (1u64 << bit_idx)) != 0
    }

    fn record_auth_decryption(&mut self, flags: c_int, idx: u8, seq: u32) {
        if (flags & CIPHER_FLAG_NO_REPLAY_CHECK) != 0 {
            return;
        }
        let Some(win) = self.replay_windows.get_mut(idx as usize) else {
            return;
        };
        if !win.decrypted_authed_message {
            win.decrypted_authed_message = true;
            win.last_decrypted_authed_seq_num = seq;
            win.window = [0u64; REPLAY_WINDOW_WORDS];
            win.window[0] = 1;
            return;
        }
        let diff = seq.wrapping_sub(win.last_decrypted_authed_seq_num);
        if diff > 0 && diff < 0x8000_0000 {
            if diff >= REPLAY_WINDOW_SIZE {
                win.window = [0u64; REPLAY_WINDOW_WORDS];
                win.window[0] = 1;
            } else {
                let word_shift = (diff / 64) as usize;
                let bit_shift = diff % 64;
                for i in (0..REPLAY_WINDOW_WORDS).rev() {
                    let mut val = 0u64;
                    if i >= word_shift {
                        val = win.window[i - word_shift] << bit_shift;
                        if bit_shift > 0 && i > word_shift {
                            val |= win.window[i - word_shift - 1] >> (64 - bit_shift);
                        }
                    }
                    win.window[i] = val;
                }
                win.window[0] |= 1;
            }
            win.last_decrypted_authed_seq_num = seq;
        } else if diff >= 0x8000_0000 {
            let offset = win.last_decrypted_authed_seq_num.wrapping_sub(seq);
            if offset < REPLAY_WINDOW_SIZE {
                let word_idx = (offset / 64) as usize;
                let bit_idx = offset % 64;
                win.window[word_idx] |= 1u64 << bit_idx;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn PltCreateCryptoContext(replay_window_count: u8) -> *mut c_void {
    Box::into_raw(Box::new(RustCryptoContext::new(replay_window_count))) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn PltDestroyCryptoContext(ctx: *mut c_void) {
    if !ctx.is_null() {
        let _ = Box::from_raw(ctx as *mut RustCryptoContext);
    }
}

#[no_mangle]
pub unsafe extern "C" fn PltGenerateRandomData(data: *mut u8, length: c_int) {
    if data.is_null() || length <= 0 {
        return;
    }
    let slice = std::slice::from_raw_parts_mut(data, length as usize);
    OsRng.fill_bytes(slice);
}

#[no_mangle]
pub unsafe extern "C" fn PltEncryptMessage(
    ctx_ptr: *mut c_void,
    algorithm: c_int,
    flags: c_int,
    key: *mut u8,
    key_length: c_int,
    iv: *mut u8,
    iv_length: c_int,
    tag: *mut u8,
    tag_length: c_int,
    input_data: *mut u8,
    input_data_length: c_int,
    output_data: *mut u8,
    output_data_length: *mut c_int,
) -> bool {
    let Some(ctx) = (ctx_ptr as *mut RustCryptoContext).as_mut() else {
        return false;
    };
    if key.is_null()
        || key_length != 16
        || iv.is_null()
        || input_data_length < 0
        || output_data.is_null()
        || output_data_length.is_null()
    {
        return false;
    }
    let key_slice = std::slice::from_raw_parts(key, 16);
    let in_len = input_data_length as usize;
    let in_slice = if in_len == 0 {
        &[][..]
    } else if input_data.is_null() {
        return false;
    } else {
        std::slice::from_raw_parts(input_data, in_len)
    };

    if algorithm == ALGORITHM_AES_GCM {
        if tag.is_null() || tag_length != 16 {
            return false;
        }
        let mut buf = in_slice.to_vec();
        let computed_tag = match iv_length {
            12 => {
                let Ok(cipher) = Aes128Gcm12::new_from_slice(key_slice) else {
                    return false;
                };
                let iv_slice = std::slice::from_raw_parts(iv, 12);
                let nonce = Nonce::<Aes128Gcm12>::from_slice(iv_slice);
                match cipher.encrypt_in_place_detached(nonce, b"", &mut buf) {
                    Ok(t) => t,
                    Err(_) => return false,
                }
            }
            16 => {
                let Ok(cipher) = Aes128Gcm16::new_from_slice(key_slice) else {
                    return false;
                };
                let iv_slice = std::slice::from_raw_parts(iv, 16);
                let nonce = Nonce::<Aes128Gcm16>::from_slice(iv_slice);
                match cipher.encrypt_in_place_detached(nonce, b"", &mut buf) {
                    Ok(t) => t,
                    Err(_) => return false,
                }
            }
            _ => return false,
        };

        if !buf.is_empty() {
            std::ptr::copy_nonoverlapping(buf.as_ptr(), output_data, buf.len());
        }
        std::ptr::copy_nonoverlapping(computed_tag.as_ptr(), tag, 16);
        *output_data_length = buf.len() as c_int;
        return true;
    }

    if algorithm == ALGORITHM_AES_CBC {
        if iv_length != 16 {
            return false;
        }
        if !ctx.cbc_initialized || (flags & CIPHER_FLAG_RESET_IV) != 0 {
            ctx.cbc_iv
                .copy_from_slice(std::slice::from_raw_parts(iv, 16));
            ctx.cbc_partial.clear();
            ctx.cbc_initialized = true;
        }

        let Ok(cipher) = Aes128::new_from_slice(key_slice) else {
            return false;
        };

        ctx.cbc_partial.extend_from_slice(in_slice);
        if (flags & CIPHER_FLAG_PAD_TO_BLOCK_SIZE) != 0 || (flags & CIPHER_FLAG_FINISH) != 0 {
            let pad = 16 - (ctx.cbc_partial.len() % 16);
            ctx.cbc_partial.resize(ctx.cbc_partial.len() + pad, pad as u8);
        }

        let full_bytes = (ctx.cbc_partial.len() / 16) * 16;
        let mut out = Vec::with_capacity(full_bytes);
        for chunk in ctx.cbc_partial[..full_bytes].chunks_exact(16) {
            let mut block = [0u8; 16];
            for i in 0..16 {
                block[i] = chunk[i] ^ ctx.cbc_iv[i];
            }
            let mut ga = aes::Block::from(block);
            cipher.encrypt_block(&mut ga);
            ctx.cbc_iv.copy_from_slice(&ga);
            out.extend_from_slice(&ga);
        }
        ctx.cbc_partial.drain(..full_bytes);

        if (flags & CIPHER_FLAG_FINISH) != 0 {
            ctx.cbc_initialized = false;
            ctx.cbc_partial.clear();
        }

        if !out.is_empty() {
            std::ptr::copy_nonoverlapping(out.as_ptr(), output_data, out.len());
        }
        *output_data_length = out.len() as c_int;
        return true;
    }

    false
}

#[no_mangle]
pub unsafe extern "C" fn PltDecryptMessage(
    ctx_ptr: *mut c_void,
    algorithm: c_int,
    flags: c_int,
    replay_window_index: u8,
    sequence_number: c_uint,
    key: *mut u8,
    key_length: c_int,
    iv: *mut u8,
    iv_length: c_int,
    tag: *mut u8,
    tag_length: c_int,
    input_data: *mut u8,
    input_data_length: c_int,
    output_data: *mut u8,
    output_data_length: *mut c_int,
) -> bool {
    let Some(ctx) = (ctx_ptr as *mut RustCryptoContext).as_mut() else {
        return false;
    };
    if ctx.is_replayed(algorithm, flags, replay_window_index, sequence_number) {
        return false;
    }
    if key.is_null()
        || key_length != 16
        || iv.is_null()
        || input_data_length < 0
        || output_data.is_null()
        || output_data_length.is_null()
    {
        return false;
    }
    let key_slice = std::slice::from_raw_parts(key, 16);
    let in_len = input_data_length as usize;
    let in_slice = if in_len == 0 {
        &[][..]
    } else if input_data.is_null() {
        return false;
    } else {
        std::slice::from_raw_parts(input_data, in_len)
    };

    if algorithm == ALGORITHM_AES_GCM {
        if tag.is_null() || tag_length != 16 {
            return false;
        }
        let mut buf = in_slice.to_vec();
        let tag_slice = std::slice::from_raw_parts(tag, 16);
        let ok = match iv_length {
            12 => {
                let Ok(cipher) = Aes128Gcm12::new_from_slice(key_slice) else {
                    return false;
                };
                let iv_slice = std::slice::from_raw_parts(iv, 12);
                let nonce = Nonce::<Aes128Gcm12>::from_slice(iv_slice);
                let gcm_tag = Tag::<Aes128Gcm12>::from_slice(tag_slice);
                cipher
                    .decrypt_in_place_detached(nonce, b"", &mut buf, gcm_tag)
                    .is_ok()
            }
            16 => {
                let Ok(cipher) = Aes128Gcm16::new_from_slice(key_slice) else {
                    return false;
                };
                let iv_slice = std::slice::from_raw_parts(iv, 16);
                let nonce = Nonce::<Aes128Gcm16>::from_slice(iv_slice);
                let gcm_tag = Tag::<Aes128Gcm16>::from_slice(tag_slice);
                cipher
                    .decrypt_in_place_detached(nonce, b"", &mut buf, gcm_tag)
                    .is_ok()
            }
            _ => return false,
        };
        if !ok {
            return false;
        }

        ctx.record_auth_decryption(flags, replay_window_index, sequence_number);
        if !buf.is_empty() {
            std::ptr::copy_nonoverlapping(buf.as_ptr(), output_data, buf.len());
        }
        *output_data_length = buf.len() as c_int;
        return true;
    }

    if algorithm == ALGORITHM_AES_CBC {
        if iv_length != 16 {
            return false;
        }
        if !ctx.cbc_initialized || (flags & CIPHER_FLAG_RESET_IV) != 0 {
            ctx.cbc_iv
                .copy_from_slice(std::slice::from_raw_parts(iv, 16));
            ctx.cbc_partial.clear();
            ctx.cbc_initialized = true;
        }

        let Ok(cipher) = Aes128::new_from_slice(key_slice) else {
            return false;
        };

        ctx.cbc_partial.extend_from_slice(in_slice);
        let full_bytes = (ctx.cbc_partial.len() / 16) * 16;
        let mut out = Vec::with_capacity(full_bytes);
        for chunk in ctx.cbc_partial[..full_bytes].chunks_exact(16) {
            let mut next_iv = [0u8; 16];
            next_iv.copy_from_slice(chunk);
            let mut ga = aes::Block::from(next_iv);
            cipher.decrypt_block(&mut ga);
            for i in 0..16 {
                ga[i] ^= ctx.cbc_iv[i];
            }
            ctx.cbc_iv = next_iv;
            out.extend_from_slice(&ga);
        }
        ctx.cbc_partial.drain(..full_bytes);

        if (flags & CIPHER_FLAG_FINISH) != 0 {
            ctx.cbc_initialized = false;
            if !ctx.cbc_partial.is_empty() || out.is_empty() {
                ctx.cbc_partial.clear();
                return false;
            }
            let pad = *out.last().unwrap() as usize;
            if pad == 0 || pad > 16 || pad > out.len() {
                return false;
            }
            if !out[out.len() - pad..].iter().all(|&b| b as usize == pad) {
                return false;
            }
            out.truncate(out.len() - pad);
        }

        if !out.is_empty() {
            std::ptr::copy_nonoverlapping(out.as_ptr(), output_data, out.len());
        }
        *output_data_length = out.len() as c_int;
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gcm_12_and_16_byte_iv_and_replay_window() {
        unsafe {
            let enc = PltCreateCryptoContext(0);
            let dec = PltCreateCryptoContext(2);
            let mut key = [0x2Au8; 16];

            // 12-byte IV roundtrip + replay protection
            let mut iv12 = [0x11u8; 12];
            let mut pt = b"fastdesk-mobile-gcm-12b-iv".to_vec();
            let mut ct = vec![0u8; pt.len()];
            let mut tag = [0u8; 16];
            let mut out_len = 0;

            assert!(PltEncryptMessage(
                enc,
                ALGORITHM_AES_GCM,
                0,
                key.as_mut_ptr(),
                16,
                iv12.as_mut_ptr(),
                12,
                tag.as_mut_ptr(),
                16,
                pt.as_mut_ptr(),
                pt.len() as c_int,
                ct.as_mut_ptr(),
                &mut out_len,
            ));
            assert_eq!(out_len as usize, pt.len());

            let mut dec_buf = vec![0u8; pt.len()];
            let mut dec_len = 0;
            assert!(PltDecryptMessage(
                dec,
                ALGORITHM_AES_GCM,
                0,
                0,
                100,
                key.as_mut_ptr(),
                16,
                iv12.as_mut_ptr(),
                12,
                tag.as_mut_ptr(),
                16,
                ct.as_mut_ptr(),
                out_len,
                dec_buf.as_mut_ptr(),
                &mut dec_len,
            ));
            assert_eq!(&dec_buf[..dec_len as usize], pt.as_slice());

            // Exact duplicate seq=100 must be rejected
            assert!(!PltDecryptMessage(
                dec,
                ALGORITHM_AES_GCM,
                0,
                0,
                100,
                key.as_mut_ptr(),
                16,
                iv12.as_mut_ptr(),
                12,
                tag.as_mut_ptr(),
                16,
                ct.as_mut_ptr(),
                out_len,
                dec_buf.as_mut_ptr(),
                &mut dec_len,
            ));

            // Older in-window seq=95 accepted once, then rejected on replay
            assert!(PltDecryptMessage(
                dec,
                ALGORITHM_AES_GCM,
                0,
                0,
                95,
                key.as_mut_ptr(),
                16,
                iv12.as_mut_ptr(),
                12,
                tag.as_mut_ptr(),
                16,
                ct.as_mut_ptr(),
                out_len,
                dec_buf.as_mut_ptr(),
                &mut dec_len,
            ));
            assert!(!PltDecryptMessage(
                dec,
                ALGORITHM_AES_GCM,
                0,
                0,
                95,
                key.as_mut_ptr(),
                16,
                iv12.as_mut_ptr(),
                12,
                tag.as_mut_ptr(),
                16,
                ct.as_mut_ptr(),
                out_len,
                dec_buf.as_mut_ptr(),
                &mut dec_len,
            ));

            // 16-byte IV roundtrip (used by InputStream.c and ControlStream.c)
            let mut iv16 = [0x33u8; 16];
            let mut pt16 = b"input-event-gcm-16b".to_vec();
            let mut ct16 = vec![0u8; pt16.len()];
            let mut tag16 = [0u8; 16];
            let mut ct16_len = 0;
            assert!(PltEncryptMessage(
                enc,
                ALGORITHM_AES_GCM,
                0,
                key.as_mut_ptr(),
                16,
                iv16.as_mut_ptr(),
                16,
                tag16.as_mut_ptr(),
                16,
                pt16.as_mut_ptr(),
                pt16.len() as c_int,
                ct16.as_mut_ptr(),
                &mut ct16_len,
            ));

            let mut dec16 = vec![0u8; pt16.len()];
            let mut dec16_len = 0;
            assert!(PltDecryptMessage(
                dec,
                ALGORITHM_AES_GCM,
                CIPHER_FLAG_NO_REPLAY_CHECK,
                1,
                0,
                key.as_mut_ptr(),
                16,
                iv16.as_mut_ptr(),
                16,
                tag16.as_mut_ptr(),
                16,
                ct16.as_mut_ptr(),
                ct16_len,
                dec16.as_mut_ptr(),
                &mut dec16_len,
            ));
            assert_eq!(&dec16[..dec16_len as usize], pt16.as_slice());

            // Tampered tag must fail
            tag16[0] ^= 0xFF;
            assert!(!PltDecryptMessage(
                dec,
                ALGORITHM_AES_GCM,
                CIPHER_FLAG_NO_REPLAY_CHECK,
                1,
                0,
                key.as_mut_ptr(),
                16,
                iv16.as_mut_ptr(),
                16,
                tag16.as_mut_ptr(),
                16,
                ct16.as_mut_ptr(),
                ct16_len,
                dec16.as_mut_ptr(),
                &mut dec16_len,
            ));

            PltDestroyCryptoContext(enc);
            PltDestroyCryptoContext(dec);
        }
    }

    #[test]
    fn test_cbc_finish_and_pad_to_block_size() {
        unsafe {
            let enc = PltCreateCryptoContext(0);
            let dec = PltCreateCryptoContext(0);
            let mut key = [0x7Bu8; 16];
            let mut iv = [0x5Cu8; 16];

            // AudioStream-style CBC with RESET_IV | FINISH
            let mut pt = b"opus-audio-packet-payload".to_vec();
            let mut ct = vec![0u8; pt.len() + 16];
            let mut ct_len = 0;
            assert!(PltEncryptMessage(
                enc,
                ALGORITHM_AES_CBC,
                CIPHER_FLAG_RESET_IV | CIPHER_FLAG_FINISH,
                key.as_mut_ptr(),
                16,
                iv.as_mut_ptr(),
                16,
                std::ptr::null_mut(),
                0,
                pt.as_mut_ptr(),
                pt.len() as c_int,
                ct.as_mut_ptr(),
                &mut ct_len,
            ));
            assert_eq!(ct_len % 16, 0);

            let mut out = vec![0u8; ct_len as usize + 16];
            let mut out_len = 0;
            assert!(PltDecryptMessage(
                dec,
                ALGORITHM_AES_CBC,
                CIPHER_FLAG_RESET_IV | CIPHER_FLAG_FINISH,
                0,
                0,
                key.as_mut_ptr(),
                16,
                iv.as_mut_ptr(),
                16,
                std::ptr::null_mut(),
                0,
                ct.as_mut_ptr(),
                ct_len,
                out.as_mut_ptr(),
                &mut out_len,
            ));
            assert_eq!(&out[..out_len as usize], pt.as_slice());

            // Random data smoke check
            let mut rnd = [0u8; 32];
            PltGenerateRandomData(rnd.as_mut_ptr(), 32);
            assert!(rnd.iter().any(|&b| b != 0));

            PltDestroyCryptoContext(enc);
            PltDestroyCryptoContext(dec);
        }
    }
}

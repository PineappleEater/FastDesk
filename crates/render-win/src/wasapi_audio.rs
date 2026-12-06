use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX, WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoDecrementMTAUsage, CoIncrementMTAUsage, CLSCTX_ALL, CO_MTA_USAGE_COOKIE,
};

/// WASAPI low-latency shared-mode audio renderer using AUTOCONVERTPCM to accept
/// 48 kHz 16-bit stereo PCM safely on any Windows endpoint (mono/16-bit/float/5.1/44.1kHz).
pub struct WasapiOut {
    muted: Arc<AtomicBool>,
    render: Option<IAudioRenderClient>,
    client: Option<IAudioClient>,
    channels: u16,
    buffer_frames: u32,
    mta_cookie: Option<CO_MTA_USAGE_COOKIE>,
}

unsafe impl Send for WasapiOut {}
unsafe impl Sync for WasapiOut {}

impl WasapiOut {
    pub fn open(muted: Arc<AtomicBool>, sample_rate: u32, channels: u16) -> Result<Self, String> {
        let sr = if sample_rate >= 8000 && sample_rate <= 192000 {
            sample_rate
        } else {
            48_000
        };
        let ch = channels.clamp(1, 2);
        unsafe {
            // Thread-agnostic process-wide MTA lease so Drop on any worker thread is always balanced.
            let mta_cookie = CoIncrementMTAUsage().ok();
            let res = (|| -> Result<Self, String> {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                        .map_err(|e| format!("MMDeviceEnumerator: {e}"))?;
                let dev = enumerator
                    .GetDefaultAudioEndpoint(eRender, eConsole)
                    .map_err(|e| format!("GetDefaultAudioEndpoint: {e}"))?;
                let client: IAudioClient = dev
                    .Activate(CLSCTX_ALL, None)
                    .map_err(|e| format!("Activate IAudioClient: {e}"))?;

                let block_align = ch * 2;
                let fmt = WAVEFORMATEX {
                    wFormatTag: WAVE_FORMAT_PCM as u16,
                    nChannels: ch,
                    nSamplesPerSec: sr,
                    nAvgBytesPerSec: sr * (block_align as u32),
                    nBlockAlign: block_align,
                    wBitsPerSample: 16,
                    cbSize: 0,
                };
                let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
                client
                    .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 250_000, 0, &fmt, None)
                    .map_err(|e| format!("IAudioClient::Initialize: {e}"))?;

                let buffer_frames = client.GetBufferSize().unwrap_or(960);
                let render: IAudioRenderClient = client
                    .GetService()
                    .map_err(|e| format!("GetService IAudioRenderClient: {e}"))?;
                client
                    .Start()
                    .map_err(|e| format!("IAudioClient::Start: {e}"))?;

                Ok(Self {
                    muted,
                    render: Some(render),
                    client: Some(client),
                    channels: ch,
                    buffer_frames,
                    mta_cookie,
                })
            })();
            if res.is_err() {
                if let Some(cookie) = mta_cookie {
                    let _ = CoDecrementMTAUsage(cookie);
                }
            }
            res
        }
    }

    pub fn write_pcm_i16(&self, samples: &[i16]) {
        let (Some(ref client), Some(ref render)) = (&self.client, &self.render) else {
            return;
        };
        let ch = self.channels.max(1) as usize;
        let frames = (samples.len() / ch) as u32;
        if frames == 0 {
            return;
        }
        unsafe {
            let padding = client.GetCurrentPadding().unwrap_or(0);
            let avail = self.buffer_frames.saturating_sub(padding);
            let write_frames = frames.min(avail);
            if write_frames == 0 {
                return;
            }
            if let Ok(dst) = render.GetBuffer(write_frames) {
                let total_bytes = (write_frames as usize) * ch * std::mem::size_of::<i16>();
                if self.muted.load(Ordering::Relaxed) {
                    std::ptr::write_bytes(dst, 0, total_bytes);
                } else {
                    std::ptr::copy_nonoverlapping(samples.as_ptr() as *const u8, dst, total_bytes);
                }
                let _ = render.ReleaseBuffer(write_frames, 0);
            }
        }
    }
}

impl Drop for WasapiOut {
    fn drop(&mut self) {
        if let Some(ref c) = self.client {
            unsafe {
                let _ = c.Stop();
            }
        }
        self.render = None;
        self.client = None;
        if let Some(cookie) = self.mta_cookie.take() {
            unsafe {
                let _ = CoDecrementMTAUsage(cookie);
            }
        }
    }
}

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_SHAREMODE_SHARED, WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};

/// WASAPI low-latency shared-mode audio renderer for remote stereo PCM playback.
pub struct WasapiOut {
    muted: Arc<AtomicBool>,
    render: Option<IAudioRenderClient>,
    client: Option<IAudioClient>,
    channels: u16,
    buffer_frames: u32,
}

unsafe impl Send for WasapiOut {}
unsafe impl Sync for WasapiOut {}

impl WasapiOut {
    pub fn open(muted: Arc<AtomicBool>) -> Result<Self, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| format!("MMDeviceEnumerator: {e}"))?;
            let dev = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| format!("GetDefaultAudioEndpoint: {e}"))?;
            let client: IAudioClient = dev
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| format!("Activate IAudioClient: {e}"))?;

            let fmt_ptr = client
                .GetMixFormat()
                .map_err(|e| format!("GetMixFormat: {e}"))?;
            let fmt: WAVEFORMATEX = *fmt_ptr;
            let channels = fmt.nChannels.max(2);
            // 20ms shared buffer
            client
                .Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 200_000, 0, fmt_ptr, None)
                .map_err(|e| {
                    CoTaskMemFree(Some(fmt_ptr as *const _));
                    format!("IAudioClient::Initialize: {e}")
                })?;
            CoTaskMemFree(Some(fmt_ptr as *const _));

            let buffer_frames = client.GetBufferSize().unwrap_or(960);
            let render: IAudioRenderClient = client
                .GetService()
                .map_err(|e| format!("GetService IAudioRenderClient: {e}"))?;
            client.Start().map_err(|e| format!("IAudioClient::Start: {e}"))?;

            Ok(Self {
                muted,
                render: Some(render),
                client: Some(client),
                channels,
                buffer_frames,
            })
        }
    }

    pub fn write_pcm_i16(&self, samples: &[i16]) {
        let (Some(ref client), Some(ref render)) = (&self.client, &self.render) else {
            return;
        };
        let frames = (samples.len() / self.channels.max(1) as usize) as u32;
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
                if self.muted.load(Ordering::Relaxed) {
                    std::ptr::write_bytes(
                        dst,
                        0,
                        (write_frames as usize) * (self.channels as usize) * 4,
                    );
                } else {
                    let out = std::slice::from_raw_parts_mut(
                        dst as *mut f32,
                        (write_frames as usize) * (self.channels as usize),
                    );
                    for (i, &s) in samples.iter().take(out.len()).enumerate() {
                        out[i] = (s as f32) / 32768.0;
                    }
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
    }
}

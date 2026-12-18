use std::ptr::{copy_nonoverlapping, null_mut};
use std::time::{Duration, Instant};

use windows::core::{Error, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT,
    AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_RESOURCES_INVALIDATED, AUDCLNT_E_SERVICE_NOT_RUNNING,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
    WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const SAMPLE_RATE: u32 = 48_000;
const FRAME_SAMPLES: usize = 960;
const MAX_SECONDS: u32 = 30;
const PACKET_TIMEOUT: Duration = Duration::from_secs(2);

struct ComApartment;

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct CaptureEvent(HANDLE);

impl Drop for CaptureEvent {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct StartedCapture<'a>(&'a IAudioClient);

impl Drop for StartedCapture<'_> {
    fn drop(&mut self) {
        let _ = unsafe { self.0.Stop() };
    }
}

struct FrameAssembler {
    frame: [i16; FRAME_SAMPLES],
    used: usize,
}

impl FrameAssembler {
    fn new() -> Self {
        Self {
            frame: [0; FRAME_SAMPLES],
            used: 0,
        }
    }

    fn push(
        &mut self,
        mut samples: &[i16],
        discontinuity: bool,
        mut emit: impl FnMut(&[i16; FRAME_SAMPLES]) -> Result<(), String>,
    ) -> Result<(), String> {
        if discontinuity {
            self.used = 0;
        }
        while !samples.is_empty() {
            let count = samples.len().min(FRAME_SAMPLES - self.used);
            self.frame[self.used..self.used + count].copy_from_slice(&samples[..count]);
            self.used += count;
            samples = &samples[count..];
            if self.used == FRAME_SAMPLES {
                self.used = 0;
                emit(&self.frame)?;
            }
        }
        Ok(())
    }
}

fn mic_error(operation: &str, error: Error) -> String {
    let detail = match error.code() {
        E_ACCESSDENIED => {
            "Microphone access denied. Check Settings > Privacy & security > Microphone, including desktop app access."
        }
        AUDCLNT_E_DEVICE_INVALIDATED | AUDCLNT_E_RESOURCES_INVALIDATED => {
            "Microphone disconnected or became unavailable. Check the default input device and retry."
        }
        AUDCLNT_E_SERVICE_NOT_RUNNING => "Windows Audio service is unavailable.",
        _ => "WASAPI microphone capture failed.",
    };
    format!("{operation}: {detail} ({error})")
}

// Copy out of the WASAPI buffer before running the encoder callback.
fn read_packet(client: &IAudioCaptureClient, scratch: &mut [i16]) -> Result<(usize, bool), String> {
    let mut data = null_mut();
    let mut frames = 0;
    let mut flags = 0;
    unsafe { client.GetBuffer(&mut data, &mut frames, &mut flags, None, None) }
        .map_err(|error| mic_error("Read microphone packet", error))?;
    if frames == 0 {
        return Ok((0, false));
    }

    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
    let result = if let Some(samples) = scratch.get_mut(..frames as usize) {
        if silent {
            samples.fill(0);
            Ok(())
        } else if data.is_null() {
            Err("WASAPI returned a null buffer for a non-silent microphone packet".to_owned())
        } else {
            // WASAPI exposes bytes. The negotiated PCM format is native little-endian i16.
            unsafe {
                copy_nonoverlapping(data, samples.as_mut_ptr().cast(), size_of_val(samples));
            }
            Ok(())
        }
    } else {
        Err("Microphone packet exceeded the WASAPI endpoint buffer size".to_owned())
    };
    unsafe { client.ReleaseBuffer(frames) }
        .map_err(|error| mic_error("Release microphone packet", error))?;
    result?;
    let discontinuity = flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0;
    Ok((frames as usize, discontinuity))
}

/// Capture the default Windows input endpoint after the caller explicitly opts in.
/// Emits complete 20 ms mono PCM frames until the wall-clock deadline or frame limit.
pub fn capture(
    seconds: u32,
    mut emit: impl FnMut(&[i16; FRAME_SAMPLES]) -> Result<(), String>,
) -> Result<(), String> {
    if !(1..=MAX_SECONDS).contains(&seconds) {
        return Err(format!(
            "Microphone capture duration must be 1–{MAX_SECONDS} seconds"
        ));
    }

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(|error| mic_error("Initialize COM", error))?;
    let _apartment = ComApartment;
    let event = CaptureEvent(
        unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
            .map_err(|error| mic_error("Create microphone capture event", error))?,
    );
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|error| mic_error("Open audio device enumerator", error))?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }
        .map_err(|error| mic_error("Find the default Windows input device", error))?;
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|error| mic_error("Open the default microphone", error))?;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
        | AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
    unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &format, None) }
        .map_err(|error| mic_error("Initialize shared-mode microphone capture", error))?;
    unsafe { client.SetEventHandle(event.0) }
        .map_err(|error| mic_error("Register microphone capture event", error))?;
    let buffer_frames = unsafe { client.GetBufferSize() }
        .map_err(|error| mic_error("Read microphone buffer size", error))?;
    let stream: IAudioCaptureClient = unsafe { client.GetService() }
        .map_err(|error| mic_error("Get microphone capture service", error))?;
    let mut scratch = vec![0; buffer_frames as usize];
    let mut assembler = FrameAssembler::new();
    unsafe { client.Start() }.map_err(|error| mic_error("Start microphone capture", error))?;
    let _started = StartedCapture(&client);

    let start = Instant::now();
    let deadline = start + Duration::from_secs(u64::from(seconds));
    let mut packet_deadline = start + PACKET_TIMEOUT;
    let frame_limit = seconds as usize * SAMPLE_RATE as usize / FRAME_SAMPLES;
    let mut emitted = 0;

    while emitted < frame_limit {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        if now >= packet_deadline {
            return Err("Timed out waiting for microphone packets. Check the default input device and microphone privacy settings.".to_owned());
        }
        let wait = deadline.min(packet_deadline).duration_since(now);
        let wait_ms = wait.as_nanos().div_ceil(1_000_000) as u32;
        match unsafe { WaitForSingleObject(event.0, wait_ms) } {
            WAIT_OBJECT_0 | WAIT_TIMEOUT => {}
            WAIT_FAILED => {
                return Err(mic_error(
                    "Wait for microphone packets",
                    Error::from_thread(),
                ))
            }
            status => {
                return Err(format!(
                    "Unexpected microphone capture wait result: {}",
                    status.0
                ))
            }
        }

        while emitted < frame_limit && Instant::now() < deadline {
            let pending = unsafe { stream.GetNextPacketSize() }
                .map_err(|error| mic_error("Check microphone packets", error))?;
            if pending == 0 {
                break;
            }
            let (count, discontinuity) = read_packet(&stream, &mut scratch)?;
            if count == 0 {
                break;
            }
            packet_deadline = Instant::now() + PACKET_TIMEOUT;
            assembler.push(&scratch[..count], discontinuity, |frame| {
                if emitted < frame_limit && Instant::now() < deadline {
                    emit(frame)?;
                    emitted += 1;
                }
                Ok(())
            })?;
        }
    }

    if emitted == 0 {
        return Err("The default microphone produced no complete PCM frames. Check the input device and microphone privacy settings.".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{FrameAssembler, FRAME_SAMPLES};

    #[test]
    fn joins_short_packets_and_splits_large_packets() {
        let mut assembler = FrameAssembler::new();
        let mut frames = Vec::new();
        let mut emit = |frame: &[i16; FRAME_SAMPLES]| {
            frames.push(*frame);
            Ok(())
        };
        assembler.push(&[3; 240], false, &mut emit).unwrap();
        assembler.push(&[0; 720], false, &mut emit).unwrap();
        assembler
            .push(&[9; 2 * FRAME_SAMPLES], false, &mut emit)
            .unwrap();

        assert_eq!(frames.len(), 3);
        assert_eq!(&frames[0][..240], &[3; 240]);
        assert_eq!(&frames[0][240..], &[0; 720]);
        assert_eq!(frames[1], [9; FRAME_SAMPLES]);
        assert_eq!(frames[2], [9; FRAME_SAMPLES]);
    }

    #[test]
    fn discards_incomplete_frame_after_capture_discontinuity() {
        let mut assembler = FrameAssembler::new();
        assembler
            .push(&[3; 480], false, |_| panic!("partial frame"))
            .unwrap();
        let mut frames = Vec::new();
        assembler
            .push(&[7; FRAME_SAMPLES], true, |frame| {
                frames.push(*frame);
                Ok(())
            })
            .unwrap();

        assert_eq!(frames, [[7; FRAME_SAMPLES]]);
    }
}

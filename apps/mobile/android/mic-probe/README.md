# Android microphone QA probe

This standalone APK checks `AudioRecord` with `VOICE_COMMUNICATION` and Android `MediaCodec` Opus. It requests 48 kHz mono PCM16 and queues 960 samples per encoder input at a target bitrate of 24 kbps. It decodes the Opus packets in memory and counts decoded samples. Desktop libopus DTX, in-band FEC and latency are separate tests.

Build on Windows with a JDK, Android SDK Platform 35 and Build Tools 35.0.1. The script prints the path to the signed APK in a temporary directory.

```powershell
.\build.ps1 -JavaHome '<JDK directory>'
```

Install the APK and launch the probe on an authorized test phone.

```sh
adb install <apk-path>
adb shell am start -n com.fastdesk.qa.micprobe/.MicProbeActivity
adb logcat -d -s FastDeskMicProbe:I
```

Tap **Start 5-second microphone test** and grant microphone access. Tap Start again after the permission prompt. The probe records for at most five seconds and stops if you leave the activity. The APK has no network permission and writes no audio files. Logcat contains aggregate counts and result status only. A passing result reports complete capture frames, encoded packets and decoded samples. `nonzero_samples=0` can indicate muted input or silence.

## FastDesk Core uplink QA

The ARM64 Core probe sends 48 kHz mono, 20 ms Opus frames using the mobile Core client and its negotiated microphone datagrams. This probe uses libopus VoIP at 24 kbps VBR with in-band FEC, a 5% expected loss rate and DTX. The synthetic mode generates a 440 Hz tone and a silence interval without asking for microphone permission. Both inputs stop within five seconds or when the activity loses foreground focus. Audio stays in memory. The probe reports counts, and the Windows receiver reports its own decode counts. A microphone run that only captures zero samples reports `status=inconclusive reason=silent_input`. At normal completion the probe stops capture and gives the Core send queue 100 ms before closing the connection.

### Build the ARM64 probe

Use the Android SDK, JDK, `cargo-ndk`, and a static Android ARM64 `libopus.a` built with position-independent code. For example, build the [Xiph libopus 1.5.2 release](https://opus-codec.org/release/stable/2024/04/12/libopus-1_5_2.html) with Android NDK CMake, ABI `arm64-v8a`, platform `android-29`, `-DOPUS_BUILD_SHARED_LIBRARY=OFF`, and `-DCMAKE_POSITION_INDEPENDENT_CODE=ON`. Set the Android SDK/NDK locations required by the local `cargo-ndk` installation. Run from the repository root.

```powershell
$env:FASTDESK_ANDROID_OPUS_LIB_DIR = '<directory containing ARM64 libopus.a>'
$out = Join-Path $env:TEMP 'fastdesk-core-mic-jni'
$key = Join-Path $env:TEMP 'fastdesk-core-mic-qa-signing.p12'
cargo ndk -t arm64-v8a -p 29 -o $out build --manifest-path apps/mobile/rust-core/Cargo.toml --lib --release --features android-mic-qa
.\apps\mobile\android\mic-probe\build.ps1 -NativeCore "$out/arm64-v8a/libfastdesk_mobile_core.so" -SigningKey $key
```

For an APK that only prepares permissions, pass `-CorePrepare` in place of `-NativeCore`. Reuse the same `-SigningKey` to install the full APK over the preparation build.

### Run the QA probe

Start the Windows `mic_receiver` example with the Windows WLAN private IPv4 address and `FASTDESK_QA_TICKET` set to a fresh random 32-byte hexadecimal ticket. Use the same ticket for the phone. The ADB setup channel exchanges the two temporary endpoints. Windows initiates QUIC to the phone, and the phone sends the negotiated, encrypted Core microphone datagrams directly over the LAN. Keep the receiver and the probe APK on the same revision.

```powershell
adb install -r -t <apk-path>
adb reverse tcp:27997 tcp:27997
$component = 'com.fastdesk.qa.coremicprobe/com.fastdesk.qa.micprobe.CoreMicProbeActivity'
adb shell am start -S -n $component --es ticket $ticket
adb logcat -d -s FastDeskCoreMicQA:I
```

Select **Start microphone** for the voice communication source, **Start standard microphone** for `MIC`, or **Send synthetic signal**. The first microphone tap may prompt for permission. Tap again after granting it. The ticket supports one QA run.

For an automated foreground run on a test device, write the matching approval to the probe's private directory with `run-as` before launching the activity. Use `prepare` to request permission only, `synthetic` for the synthetic signal, `mic` for the voice communication source, `mic_raw` for standard Android `MIC`, or `mic_auto` to explicitly authorize the voice source and its standard-microphone fallback. The authorization line must name the selected mode. Use a fresh ticket with each receiver process.

```powershell
$package = 'com.fastdesk.qa.coremicprobe'
adb shell "run-as $package sh -c 'mkdir -p files && echo $mode $ticket > files/qa-approval'"
adb shell am start -S -n $component --es mode $mode --es ticket $ticket
```

Launch the capture on an unlocked device. The automatic action consumes the private approval before starting.

For the USB control, start the Windows receiver with `127.0.0.1` and also run `adb reverse tcp:27998 tcp:27998`. The probe uses the receiver's loopback address as the signal to forward complete encrypted QUIC datagrams over the USB connection. Each datagram has a two-byte big-endian length prefix. The probe reports `route=usb` for this run and `route=lan` for a direct LAN run.

Remove the active port forwards when QA ends with `adb reverse --remove tcp:27997` and, for USB tests, `adb reverse --remove tcp:27998`.

### One-command check on Windows

Run the following from the repository root with PowerShell 7, one unlocked authorized Android device and the signed probe APK. The receiver uses an ephemeral allowlist, has no desktop capture or input backend, and never writes microphone audio.

```powershell
cargo build -p fastdesk-host-win --example mic_receiver
$receiver = './target/debug/examples/mic_receiver.exe'
$windowsLanAddress = Read-Host 'Windows WLAN private IPv4 address'
./scripts/windows-validation/Test-MicDevice.ps1 -Receiver $receiver -Apk ./fastdesk-core-mic-qa.apk -Address $windowsLanAddress -LanPrefillMs 60 -Mode synthetic
./scripts/windows-validation/Test-MicDevice.ps1 -Receiver $receiver -Address $windowsLanAddress -LanPrefillMs 60 -Mode mic_raw
./scripts/windows-validation/Test-MicDevice.ps1 -Receiver $receiver -Mode synthetic
```

Run `-Mode mic`, `mic_raw`, or `mic_auto` only with the owner's explicit permission and Android microphone access. In `mic_auto`, the probe tests up to 20 voice frames locally and switches to `MIC` only after 20 complete all-zero frames and a known unsilenced recording state. Both sources share one five-second deadline. A reported microphone mute or silenced recorder stops the test. An unknown recording state prevents fallback. The probe reports the actual source and whether it switched. The defaults are USB and `synthetic`. Pass `-Apk` on the first invocation or install the matching signed APK beforehand. If `adb` is outside `PATH`, pass its executable path with `-Adb`. With multiple ADB devices, set `ANDROID_SERIAL` to the authorized test phone. The script uses that device for setup, results, and cleanup.

Direct LAN supports `-LanPrefillMs 10`, `20`, `40`, or `60` and defaults to `20`. USB uses a fixed 40 ms prefill. On LAN, `-LowLatencyWifi` requests an Android low-latency Wi-Fi lock for the foreground test. The lock is released when capture ends or the probe loses focus. `wifi_lock_held=true` confirms that Android granted the lock request. The script checks the receiver's prefill and both endpoints' route. A pass requires every queued datagram to arrive and decode directly on the receiver. A microphone run is inconclusive when fewer than one in a thousand source samples are nonzero. This threshold measures signal presence for QA and does not grade speech or trigger source switching.

The phone reports send timing relative to its first frame and the expected 20 ms cadence. The receiver reports arrival timing on its own clock relative to the first received frame and the sender's nominal frame timestamps. The receiver also reports PCM readiness relative to its local playout schedule. End-to-end latency requires a separate measurement.

For CPU contention tests on a dedicated Windows test machine, `-PrioritizeUsbForwarder` temporarily raises the selected SDK's single running ADB process from Normal to AboveNormal. This affects all devices using that process for the duration of the run. The script restores Normal in its cleanup block. This switch is off by default.

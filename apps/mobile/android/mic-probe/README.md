# Android microphone QA probe

This standalone APK checks `AudioRecord` with `VOICE_COMMUNICATION` and Android `MediaCodec` Opus. It requests 48 kHz mono PCM16 and queues 960 samples per encoder input at a target bitrate of 24 kbps. It decodes the Opus packets in memory and counts decoded samples. Desktop libopus DTX, in-band FEC and latency are separate tests.

Build on Windows with a JDK, Android SDK Platform 35 and Build Tools 35.0.1. The script prints the path to the signed APK in a temporary directory.

```powershell
.\build.ps1 -JavaHome 'D:/JetBrains/PyCharm 2023.3.7/jbr'
```

Install the APK and launch the probe on an authorized test phone.

```sh
adb install <apk-path>
adb shell am start -n com.fastdesk.qa.micprobe/.MicProbeActivity
adb logcat -d -s FastDeskMicProbe:I
```

Tap **Start 5-second microphone test** and grant microphone access. Tap Start again after the permission prompt. The probe records for at most five seconds and stops if you leave the activity. The APK has no network permission and writes no audio files. Logcat contains aggregate counts and result status only. A passing result reports complete capture frames, encoded packets and decoded samples. `nonzero_samples=0` can indicate muted input or silence.

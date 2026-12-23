<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/brand-lockup-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/brand-lockup-light.svg" />
    <img src="assets/github/brand-lockup-light.svg" alt="FastDesk" width="230" />
  </picture>
  <p><strong>English</strong> &nbsp;|&nbsp; <a href="README.zh-CN.md">简体中文</a></p>
  <p>
    Open-source remote desktop for Windows, macOS, iOS, iPadOS and Android.<br />
    120 Hz, 10-bit 4:4:4 color, direct end-to-end encrypted connections, no account.
  </p>
  <p>
    <a href="https://github.com/PineappleEater/FastDesk/releases/latest"><img src="https://img.shields.io/github/v/release/PineappleEater/FastDesk?style=flat&labelColor=1f2328&color=0071e3&label=release" alt="Latest release" /></a>
    <a href="https://github.com/PineappleEater/FastDesk/releases"><img src="https://img.shields.io/github/downloads/PineappleEater/FastDesk/total?style=flat&labelColor=1f2328&color=57606a&label=downloads" alt="Downloads" /></a>
    <a href="#download"><img src="https://img.shields.io/badge/platform-Windows%20%C2%B7%20macOS%20%C2%B7%20iOS%20%C2%B7%20Android-57606a?style=flat&labelColor=1f2328" alt="Platforms: Windows, macOS, iOS, Android" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-57606a?style=flat&labelColor=1f2328" alt="License: GPL-3.0" /></a>
    <a href="https://linux.do"><img src="https://img.shields.io/badge/LINUX%20DO-community-57606a?style=flat&labelColor=1f2328" alt="LINUX DO community" /></a>
  </p>
  <p>
    <a href="https://fastdesk.pages.dev/?lang=en">Website and live demo</a>
    &nbsp;&middot;&nbsp;
    <a href="#download">Download</a>
    &nbsp;&middot;&nbsp;
    <a href="#quick-start">Quick start</a>
    &nbsp;&middot;&nbsp;
    <a href="#self-hosted-relay">Self-hosted relay</a>
    &nbsp;&middot;&nbsp;
    <a href="CHANGELOG.md">Changelog</a>
  </p>
</div>

<p align="center">
  <a href="https://fastdesk.pages.dev">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/github/demo-dark.webp" />
      <source media="(prefers-color-scheme: light)" srcset="assets/github/demo-light.webp" />
      <img src="assets/github/demo-light.webp" alt="Connecting to a Windows host, opening Control Center and switching from the virtual display to the physical display" width="100%" />
    </picture>
  </a>
</p>
<p align="center">
  <sub>Recorded from the interactive demo on <a href="https://fastdesk.pages.dev">fastdesk.pages.dev</a>, which uses sample data.</sub>
</p>

## Features

- **Sharp text at 120 Hz.** The stream is HEVC 10-bit 4:4:4 at up to 120 fps, so code, small fonts and Chinese characters stay crisp. Devices that cannot decode 4:4:4 fall back to 4:2:0 or H.264 on their own.
- **Direct and encrypted.** Devices find each other on the local network or connect peer-to-peer over QUIC. Traffic is end-to-end encrypted with keys created on your devices, and there is no account. A relay is used only when a direct path fails, and you can run your own.
- **A display that fits the client.** On Windows hosts, FastDesk adds a virtual display at your client's resolution and refresh rate and turns the physical monitors off. You can switch back to the physical monitors at any time and black out the host's screen while you work.
- **Several monitors.** Switch between remote monitors from the toolbar or with `Ctrl+Alt+1..9` (`⌃⌘1..9` on a Mac), or open two monitors in separate windows.
- **Everyday tools.** Two-way clipboard for text and images, file transfer, port forwarding saved per device, Cmd↔Ctrl mapping, Windows 11 lock-screen unlock in about 0.7 s, Wake-on-LAN and five GPU display filters.
- **Phones and tablets.** The iOS, iPadOS and Android apps use the system keyboard, including Chinese input, with two rows of PC keys (Esc, Tab, Ctrl, Alt, Win, Copy, Paste and arrows). The controls stay beside the picture. They also work with hardware keyboards and mice and include a terminal for the host.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/mobile-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/mobile-light.webp" />
    <img src="assets/github/mobile-light.webp" alt="FastDesk on iPad with a Magic Keyboard and on iPhone with the system keyboard and PC key row" width="100%" />
  </picture>
</p>

To let Codex, Claude Code or another AI app on your Mac use your other computers, see [AI and MCP setup](docs/local-agent.md).

## Download

| Platform | Download | Notes |
| --- | --- | --- |
| macOS 13+ (Apple Silicon) | [DMG](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg) | The app is not notarized yet. On first launch, allow it in *System Settings → Privacy & Security*, or run `xattr -cr /Applications/FastDesk.app`. |
| Windows 10/11 (x64) | [Installer](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe) · [Portable ZIP](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Windows-x64.zip) | The installer sets up the host service, the SudoVDA virtual display driver and firewall rules. The portable build works as a controller. To host from it, run the included `bootstrap_host.ps1`. |
| iOS / iPadOS 16+ | [IPA](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa) | The `.ipa` is unsigned. Install it with AltStore, SideStore or Sideloadly and a free Apple ID, or build it with Xcode. |
| Android 8.0+ | [APK](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk) | Supports `arm64-v8a` and `x86_64`. If the signing certificate changes, follow [Android upgrades](apps/mobile/ANDROID_RELEASE.md) before reinstalling. |
| Linux (relay only) | [Server binary](https://github.com/PineappleEater/FastDesk/releases/latest/download/fastdesk-server-linux-x64) | Optional relay and discovery server for your own VPS. There is no Linux desktop app yet. |

Every release is built by GitHub Actions and ships with `SHA256SUMS.txt`. The desktop app checks for updates and verifies them before installing.

## Quick start

1. Install FastDesk on the computer you want to reach (the host) and on the device you will use to control it.
2. On the first computer, choose **Add Device** in the sidebar. Scan the QR code with the second device, or copy the invitation and paste it there. An invitation lasts five minutes.
3. The first computer asks about the new device. Check that both show the same eight-character code, then choose **Allow**.
4. The host shows up in the device list. Click it to open the remote window.

If you paired devices before v0.3.19, choose **Enable sync** under **Add Device → My devices** first. See [device sync](docs/DEVICE_SYNC.md).

## Questions

**Is it free?** Yes. FastDesk is GPL-3.0 and has no paid tier.

**Do I need an account?** No. A new device joins with a QR code or link, and you approve it on a device you already use. Keys stay on your devices.

**Which relay does it use?** Direct connections come first. When none works, traffic goes through a public relay in Shenzhen that the project runs. The relay forwards encrypted packets and cannot read them. You can turn relaying off or [run your own](#self-hosted-relay).

**macOS says the app cannot be opened.** It is not notarized yet. See the note under [Download](#download).

**Does it run on Linux?** Only the relay server for now.

## How it compares

| | FastDesk | Moonlight + Apollo | RustDesk / Parsec |
| --- | :---: | :---: | :---: |
| 120 Hz HEVC 10-bit 4:4:4 without a paid plan | Yes, with automatic fallback | Yes | Paid, or 4:2:0 by default |
| Host software for Windows and macOS included | Yes | Separate host install | Yes |
| Virtual display, privacy curtain, monitor tabs and second window | Built in | Host side only, single window | Partial or paid |
| Pairing without an account, self-hosted relay | Built in | Manual VPN or port forwarding | Cloud relay or self-hosted |
| Clipboard, file transfer and Cmd↔Ctrl | Built in | Host side or manual | Partial |

## 10-bit 4:4:4 vs. 4:2:0

Most remote desktop tools send 4:2:0 video, which keeps brightness at full resolution but halves color resolution in both directions. Colored code on a dark background and thin Chinese strokes turn soft. The crops below come from a real `libx265` encode of the same frame, enlarged 4×.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/chroma-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/chroma-light.webp" />
    <img src="assets/github/chroma-light.webp" alt="HEVC 10-bit 4:4:4 and 8-bit 4:2:0 compared on colored code and Chinese text" width="100%" />
  </picture>
</p>

## How it works

FastDesk keeps video and interface apart. On the desktop, the stream is drawn in a native window (`NSWindow` on macOS, `Win32` on Windows) straight from the hardware decoder, and Tauri provides only the device console and the toolbar. Video, audio, input and control share one authenticated QUIC connection with forward error correction and adaptive bitrate.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/architecture-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/architecture-light.svg" />
    <img src="assets/github/architecture-light.svg" alt="FastDesk architecture: host capture and encode, connection paths, end-to-end encryption, and client decode and display" width="100%" />
  </picture>
</p>

The wire protocol, Sidecar API and key handling are described in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [apps/mobile/README.md](apps/mobile/README.md).

<details>
<summary><strong>Hardware support</strong></summary>

FastDesk checks the encoders and decoders of both devices when a session starts. "Verified" means tested on real hardware.

| Role / platform | Status | Details |
| --- | :---: | --- |
| Windows 11 host, NVIDIA RTX (NVENC) | Verified | `DXGI → NVENC` zero-copy on the same GPU, and packed RGB transfer for hybrid-graphics laptops (111+ fps). Up to `2560×1600 @ 120 Hz` HEVC 10-bit 4:4:4 / 4:2:0 / H.264. Virtual display, privacy screen (`WDA_EXCLUDEFROMCAPTURE`), per-display switches, monitor tabs, second window, Session 0 service and lock-screen unlock. |
| Windows 10/11 host, Intel or AMD GPU | Intel verified, AMD not yet tested | Media Foundation hardware HEVC/H.264 with live bitrate control, verified on an Intel Core Ultra iGPU. AMD reports are welcome. |
| macOS 13+ host, Apple Silicon | Verified | In-process `ScreenCaptureKit → VideoToolbox`, full-range BT.709 HEVC 10-bit 4:4:4 / 4:2:0 / H.264 and multi-monitor capture. Needs Screen Recording and Accessibility permissions. |
| macOS client, Apple Silicon | Verified | `VideoToolbox → AVSampleBufferDisplayLayer`, 120 Hz HEVC 10-bit 4:4:4, second window. |
| macOS client, Intel | Automatic fallback | Drops to HEVC 4:2:0 or H.264 based on `VTIsHardwareDecodeSupported`. |
| Windows client, x64 | Verified on NVIDIA and Intel | `D3D11VA → DXGI SwapChain` zero-copy. 10-bit 4:4:4 (`DXGI_FORMAT_Y410`) where the GPU supports it: 1.0 ms per frame on an RTX 5090, 4.7 ms on an Intel Core Ultra iGPU. Falls back to `P010` 4:2:0 or H.264. |
| iOS, iPadOS and Android clients | Build and core verified | Shared Rust core. `AVSampleBufferDisplayLayer` on iOS, `MediaCodec` on Android. Apollo/Moonlight hosts are supported as a fallback. |
| Linux | Relay only | `fastdesk-server` relay and discovery binary for `x86_64`. |

</details>

<details>
<summary><strong>Keyboard mapping between macOS and Windows</strong></summary>

| Direction | Behavior |
| --- | --- |
| macOS → Windows | `Cmd` maps to `Ctrl` for 18 common shortcuts (`A B C F I K L N O P R S T V W X Y Z`). Physical `Ctrl + C / D / Z` reaches remote terminals unchanged. `Cmd + Q / H / Tab` stays local by default. |
| Windows → macOS | `Ctrl` maps to `Cmd` for the same 18 shortcuts, and `Alt` maps to `Option`. `Alt + Tab` stays local by default. |
| Same OS | Keys pass through as they are. Raw passthrough and app-switcher forwarding can be turned on in Control Center. |

</details>

<details>
<summary><strong>Encoder and decoder measurements</strong></summary>

Measured on Apple Silicon with `ScreenCaptureKit` `32BGRA` IOSurface input and no CPU color conversion. The same bitstreams were decoded without warnings by FFmpeg `D3D11VA` / `NVDEC` on a Windows 11 NVIDIA RTX machine. Probe code and `ffprobe` logs are in [docs/PROBE_RESULTS.md](docs/PROBE_RESULTS.md).

| Profile | Bitstream (`ffprobe`) | Encode | CPU | Decode (VideoToolbox)\*\* |
| --- | --- | ---: | ---: | --- |
| `Main44410 · 2560×1600 (LL)` | `yuv444p10le · Full · bt709` | 11.01 ms (110.4 fps) | 3.4% | 6.98 ms · D3D11VA&nbsp;✓ |
| `Main44410 · 2560×1600 (Std)` | `yuv444p10le · tv` | 157.5 fps | 5.5% | 4.50 ms · D3D11VA&nbsp;✓ |
| `Main44410 · 3024×1964 (LL)` | `yuv444p10le · Full · bt709` | 15.25 ms (76.9 fps) | — | 10.8 ms |
| `Main444 8-bit · 2560×1600 (LL)` | Drops to `4:2:0 tv` on Apple Silicon\* | 12.24 ms (83.5 fps) | 2.7% | — |

<sub>\* With low-latency rate control `(LL)`, VideoToolbox quietly switches 8-bit 4:4:4 and 10-bit 4:2:2 to `Main 4:2:0 Limited Range`. FastDesk requests `HEVC_Main44410_AutoLevel` to keep true 4:4:4 full-range output.<br />\*\* Decode times are from VideoToolbox on macOS. `D3D11VA ✓` means FFmpeg decoded the stream on Windows 11 with an NVIDIA RTX GPU and no warnings.</sub>

</details>

## Self-hosted relay

FastDesk tries direct connections first. By default, it finds your devices through `http://39.108.69.118:3341` and relays encrypted QUIC traffic through `http://39.108.69.118:3340`, both in Shenzhen.

On the desktop, **Direct P2P Only** turns relaying off. Discovery and STUN requests may still reach public servers. If you disable only the built-in public relay, `iroh`'s default relays are still used when no other relay is available or every automatic probe fails.

To run your own relay and discovery service on a Linux VPS, run this from your computer. It deploys over SSH and sets up systemd. Open TCP `3340` (relay) and `3341` (discovery) in the VPS firewall first.

```bash
bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10
```

Or run the release binary on the VPS without cloning the repository. It uses about 15–30 MB of memory. If the script runs on a small machine that cannot download from GitHub, add `--bin ./fastdesk-server-linux-x64`.

```bash
chmod +x fastdesk-server-linux-x64
./fastdesk-server-linux-x64 --print-example-config > /etc/fastdesk/server.toml
# Set public_relay_url and invite_codes in /etc/fastdesk/server.toml, then start it:
./fastdesk-server-linux-x64 --config /etc/fastdesk/server.toml
```

At startup, or with `--print-uri`, the server prints a `fastdesk://relay?data=...` link. Import it under **Workspace → Self-Hosted Relay**. Importing turns relaying on and keeps your existing nodes. To use only your own server, select it in manual mode on each desktop, disable the public nodes and check the **Rendezvous Discovery URL**. A blank URL uses the public discovery service.

## Build from source

<details>
<summary><strong>macOS, Windows, iOS and Android</strong></summary>

### Prerequisites

- Rust `1.91+` (`rustup`), Node.js `20+`, CMake `3.20+`, Git
- **macOS:** `brew install openssl@3 opus`
- **Windows:** Visual Studio Build Tools (MSVC x64), OpenSSL Win64 (`OPENSSL_ROOT_DIR`) and Opus from `vcpkg install opus:x64-windows-static-md` (`OPUS_ROOT_DIR`)

### Desktop

```bash
git clone https://github.com/PineappleEater/FastDesk.git
cd FastDesk
bash scripts/setup-deps.sh   # fetches the pinned third_party/moonlight-common-c revision

# Frontend
cd apps/desktop && npm ci && npm run build && cd ../..

# Desktop app and background Sidecar
cargo build --release -p fastdesk-desktop -p fastdesk-sidecar
```

On macOS, build a self-contained `.app` and `.dmg`:

```bash
bash installers/macos/build_dmg.sh
```

### Tests

```bash
# macOS
cargo test --workspace --exclude fastdesk-render-win

# Windows
cargo test --workspace --exclude fastdesk-render-mac

# Mobile Rust core (crypto, discovery, iroh loopback tunnel, C ABI)
(cd apps/mobile/rust-core && cargo test --all-targets)
```

For iOS (`xcodegen`) and Android (`cargo-ndk`), see [CONTRIBUTING.md](CONTRIBUTING.md) and [apps/mobile/README.md](apps/mobile/README.md).

</details>

## Contributing

Bug reports, hardware test results and pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first, and report security issues as described in [SECURITY.md](SECURITY.md).

## Acknowledgements

- [moonlight-common-c](https://github.com/moonlight-stream/moonlight-common-c): low-latency streaming stack used for the Apollo/Moonlight fallback
- [Apollo](https://github.com/ClassicOldSong/Apollo) (`SudoVDA` virtual display driver) and [Sunshine](https://github.com/LizardByte/Sunshine): virtual display driver and compatible hosts (GPL-3.0)
- [iroh](https://github.com/n0-computer/iroh): direct-first QUIC networking and NAT traversal
- [Tauri](https://tauri.app): cross-platform shell for the console and toolbar

## License

FastDesk is free software under the [GNU General Public License v3.0](LICENSE). [LICENSE-EXCEPTIONS.md](LICENSE-EXCEPTIONS.md) covers the App Store distribution exception for iOS and iPadOS builds.

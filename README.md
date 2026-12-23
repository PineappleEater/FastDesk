<p align="right"><strong>English</strong> &nbsp;·&nbsp; <a href="README.zh-CN.md">简体中文</a></p>

<p align="center">
  <a href="https://fastdesk.pages.dev/?lang=en">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/github/hero-en-dark.webp" />
      <img src="assets/github/hero-en-light.webp" alt="FastDesk. Leave your desk. Keep your computer. A computer and an iPhone show the same terminal." width="100%" />
    </picture>
  </a>
</p>

<p align="center">
  FastDesk is an open-source remote desktop.<br />
  Carry on with your Mac or Windows PC from a phone, an iPad or another computer.
</p>

<p align="center">
  <a href="#download"><strong>Download</strong></a> &nbsp;·&nbsp;
  <a href="https://fastdesk.pages.dev/?lang=en">Website</a> &nbsp;·&nbsp;
  <a href="https://fastdesk.pages.dev/docs?lang=en">Docs</a> &nbsp;·&nbsp;
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <a href="https://github.com/PineappleEater/FastDesk/releases/latest"><img src="https://img.shields.io/github/v/release/PineappleEater/FastDesk?style=flat&labelColor=16141b&color=c2264b&label=release" alt="Latest release" /></a>
  <a href="https://github.com/PineappleEater/FastDesk/releases"><img src="https://img.shields.io/github/downloads/PineappleEater/FastDesk/total?style=flat&labelColor=16141b&color=57606a&label=downloads" alt="Downloads" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-57606a?style=flat&labelColor=16141b" alt="License: GPL-3.0" /></a>
  <a href="https://linux.do"><img src="https://img.shields.io/badge/LINUX%20DO-community-57606a?style=flat&labelColor=16141b" alt="LINUX DO community" /></a>
</p>

## Click, and the picture is there

Your devices talk to each other directly, at up to 120 frames a second. On a poor network it keeps moving, and after a drop it comes back on its own.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/clicks-en-dark.webp" />
  <img src="assets/github/clicks-en-light.webp" alt="Delay of 24 clicks, with a median of 31 ms and 21 of them under 50 ms" width="100%" />
</picture>

<sub>All 24 clicks of one recorded session, 50 times slower. Each dot is how long one click waited for its new picture, in milliseconds.</sub>

| | Measured |
| --- | --- |
| **Click to new picture received** | Half within 31 ms, 21 of 24 under 50 ms |
| **Frame rate** | 119 frames a second, 99.9% of the pictures arrived |
| **Back within 10 seconds of a drop** | Your desktop is where you left it and shows up in about 0.5 s |
| **A poor relay link** | 57–59 fps, under 0.2 s behind. Before our changes: 3 fps, over 5 s behind |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/weak-en-dark.webp" />
  <img src="assets/github/weak-en-light.webp" alt="The same page scrolling on the computer, in FastDesk now, and before our changes" width="100%" />
</picture>

<sub>Measured in December 2026. Delay and frame rate: a laptop with an RTX 5090 to a Mac with M4 Pro, campus Wi-Fi, peer to peer, 2560 × 1600, 4:4:4 10-bit. The delay leaves out decoding and display on the Mac. Reconnecting is counted from the moment the route is up, median of 10. The poor network was simulated on one computer: 1.5 Mbps, 200 ms round trip, 0.5% loss. The animation replays the frame rates and delays we measured. See [weak-network testing](docs/WEAK_NETWORK_TESTING.md).</sub>

## Three ways to control it

Reading a page, editing a sheet and hitting a tiny icon each ask for something different. Switch under **Input** with one tap. FastDesk remembers your choice.

| Direct touch | Trackpad | Full trackpad |
| :---: | :---: | :---: |
| <img src="assets/github/mode-direct-en.webp" alt="Direct touch: slide to scroll, drag to select a sentence, tap the taskbar to open the terminal" width="100%" /> | <img src="assets/github/mode-pad-en.webp" alt="Trackpad: move the pointer, open a sheet with the left key, open a menu with the right key, scroll with the strip" width="100%" /> | <img src="assets/github/mode-full-en.webp" alt="Full trackpad: the finger slides low on the screen while the pointer reaches a small icon at the top, then two fingers open a menu" width="100%" /> |
| Fastest for reading and pressing buttons | For real mouse keys and longer work | For tiny targets your finger would cover |
| Slide to scroll, tap to click there, tap then hold to drag | Slide to move the pointer, with left and right keys and a scroll strip | Slide anywhere to move the pointer, tap to click, tap with two fingers to right-click |

## Finish it from your phone

Computer screens are made for a mouse. We rebuilt how fingers work on them, starting with five things you do every day.

<p align="center">
  <img src="assets/github/phone-tap-en.webp" alt="A tap beside a small button hits the button" width="32.6%" />
  <img src="assets/github/phone-copy-en.webp" alt="Selected text with a Copy button beside the finger" width="32.6%" />
  <img src="assets/github/phone-type-en.webp" alt="Typing with two rows of computer keys above the keyboard" width="32.6%" />
  <img src="assets/github/phone-page-en.webp" alt="Scrolling a long page with the scroll strip" width="49.2%" />
  <img src="assets/github/phone-agent-en.webp" alt="An AI asks to commit and gets its answer" width="49.2%" />
</p>

- **Hit small buttons.** A tap on the empty space beside a button goes to that button. Needs iOS 17.4 or later, and you can turn it off.
- **Select and copy.** Drag over some text and Copy appears beside your finger. What you copy on the computer is ready to paste on your phone.
- **Type in any language.** Use your phone's own keyboard, with dictation and Chinese input. Esc, Ctrl, arrows and the other keys a phone lacks sit in two rows above it.
- **Scroll long pages.** Slide on the picture, or switch to a trackpad with left and right keys and a scroll strip.
- **Answer your AI.** Let Codex or Claude Code keep working on the computer. When it stops to ask, look at the result and tap to confirm.

Also on your phone: an enlarged picture moves along when you drag to its edge, and you set the scroll speed. On iPhone and iPad it can grow around the pointer while you move or type.

## Turn your iPad sideways and it is a computer

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/ipad-en-dark.webp" />
  <img src="assets/github/ipad-en-light.webp" alt="FastDesk on an iPad showing a Windows desktop, with the controls on the left and the trackpad and scroll strip on the right" width="100%" />
</picture>

The picture, the trackpad and the left key each have their own side. A keyboard and mouse work too. On Windows, FastDesk adds a display in the size of your iPad, so nothing is stretched and there are no black bars.

## From another computer, text stays sharp

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/desk-en-dark.webp" />
  <img src="assets/github/desk-en-light.webp" alt="FastDesk on the desktop with the device list on the left and a live picture of the studio PC" width="100%" />
</picture>

- **Up to 120 Hz with full color.** Small text, code and thin strokes look the way they do in front of that computer.
- **Several displays.** Switch with a click, or open two displays in two windows.
- **Files and clipboard.** Text, images and files move directly between both computers.
- **Privacy.** The other computer's screen stays black while you work.
- **Mac and Windows together.** `⌘ C` becomes `Ctrl C` on its own.
- **The rest is there too.** Terminal, port forwarding, Wake-on-LAN and unlocking a locked Windows PC.

You see the color difference in colored text. Many remote desktops save data by dropping most of the color resolution. FastDesk keeps it by default, and falls back to a compatible format when a device needs it.

| FastDesk, 4:4:4 10-bit | Common, 4:2:0 8-bit |
| :---: | :---: |
| <img src="assets/github/chroma-444-en.png" alt="Red, green and blue terminal text with clean edges" width="100%" /> | <img src="assets/github/chroma-420-en.png" alt="The same text with soft, smeared colors" width="100%" /> |

<sub>One frame encoded both ways with x265, then enlarged. Not retouched.</sub>

## Or hand the computer to your AI

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/ai-en-dark.webp" />
  <img src="assets/github/ai-en-light.webp" alt="The AI page in FastDesk's settings, with one switch for each computer" width="100%" />
</picture>

Turn on one switch on your Mac, and Codex, Claude Code or another AI app can use that computer: see its screen, click, run commands and copy files. Allow each computer once and turn it off at any time. AI stops and waits as soon as you touch the mouse or keyboard.

```bash
codex mcp add fastdesk -- /Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp
```

Every program on that Mac can then use the computer, and what the AI sees may be sent to its provider. Read [AI and MCP setup](docs/local-agent.md) before you turn it on.

## The connection is yours

- **No account.** Scan a code, compare eight characters on both screens and choose **Allow**.
- **Direct first.** Your devices talk to each other directly. A relay is used only when that fails.
- **End-to-end encrypted.** Keys are created on your devices and stay there. A relay sees nothing but encrypted data.
- **Your own relay, or none.** [Run one](#self-hosted-relay) on a small server, or turn relaying off.
- **Free, with all code public.** GPL-3.0 and no paid version.

## Download

| | Download | Before you install |
| --- | --- | --- |
| **macOS** 13+<br />Apple Silicon | [FastDesk.dmg](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg) | Not notarized yet. Allow it once in *System Settings → Privacy & Security*, or run `xattr -cr /Applications/FastDesk.app`. |
| **Windows** 10/11<br />x64 | [Installer](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe) · [Portable ZIP](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Windows-x64.zip) | The installer adds the host service, the virtual display driver and firewall rules. Use the portable version to control other computers. To host from it, run `bootstrap_host.ps1`. |
| **iPhone, iPad**<br />iOS 16+ | [FastDesk.ipa](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa) | Not in the App Store yet. Install it with AltStore, SideStore or Sideloadly and your Apple ID, or build it with Xcode. |
| **Android** 8.0+ | [FastDesk.apk](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk) | `arm64-v8a` and `x86_64`. Upgrading from v0.3.18 or older? Read [Android upgrades](apps/mobile/ANDROID_RELEASE.md). |
| **Linux**<br />relay only | [fastdesk-server](https://github.com/PineappleEater/FastDesk/releases/latest/download/fastdesk-server-linux-x64) | Optional [relay and discovery server](#self-hosted-relay). There is no Linux desktop app yet. |

GitHub Actions builds every release and publishes `SHA256SUMS.txt`. The desktop app verifies updates before installing them.

## Quick start

1. Install FastDesk on the computer you want to reach, then on the device you carry.
2. On the computer, choose **Add Device**. Scan the code with your phone, or paste the invitation on another computer. It lasts five minutes.
3. Check that both screens show the same eight characters, then choose **Allow**.
4. Open the computer from the device list.

Paired before v0.3.19? Choose **Enable sync** under **Add Device → My devices** first. See [device sync](docs/DEVICE_SYNC.md). For gestures, display modes and common problems, see the [docs](https://fastdesk.pages.dev/docs?lang=en).

## How it works

The host captures and encodes the screen in hardware. The picture travels over one authenticated QUIC connection together with sound, input and control, with forward error correction and a bitrate that follows the network. The client decodes in hardware and draws straight into a native window.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/architecture-en-dark.svg" />
  <img src="assets/github/architecture-en-light.svg" alt="FastDesk architecture: host capture and encode, connection paths, end-to-end encryption, and client decode and display" width="100%" />
</picture>

More in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [apps/mobile/README.md](apps/mobile/README.md).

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
| iOS and iPadOS clients | Verified on iPhone | Shared Rust core, `AVSampleBufferDisplayLayer`. Apollo/Moonlight hosts are supported as a fallback. |
| Android client | Tested in emulators, not yet on a phone | Shared Rust core, `MediaCodec`. Apollo/Moonlight hosts are supported as a fallback. |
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

Useful options:

| Option | What it does |
| --- | --- |
| `--quota-gb 50` | Monthly relay traffic per token, 50 GB by default |
| `--max-mbps 25` | Bandwidth per client, 25 Mbps by default |
| `--domain relay.example.com` | Use an HTTPS domain in the generated addresses |
| `--require-token true` | Only relay for clients that have the token |
| `--uninstall` | Remove the service, its binary and its configuration |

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

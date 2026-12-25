<p align="right"><strong>English</strong> &nbsp;·&nbsp; <a href="README.zh-CN.md">简体中文</a></p>

<p align="center">
  <a href="https://fastdesk.pages.dev/?lang=en">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/github/hero-en-dark.webp" />
      <img src="assets/github/hero-en-light.webp" alt="FastDesk. High-quality remote desktop, open source. The desktop app and an iPhone show the same computer." width="100%" />
    </picture>
  </a>
</p>

<p align="center">
  FastDesk is an open-source remote desktop for Windows, macOS, iOS, iPadOS and Android.<br />
  It is optimized for high bitrates and high frame rates, for weak networks,<br />
  and for controlling your computer from phones and tablets.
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

## Full 4:4:4 color at up to 200 Mbps

FastDesk sends the complete color information of every frame. Photos, games and design work keep their detail and their true colors.

<img src="assets/github/game-en.webp" alt="A game scene with one part enlarged: FastDesk at 200 Mbps beside a standard 10 Mbps stream" width="100%" />

| Color format | Refresh rate | Bitrate | Direct latency |
| :---: | :---: | :---: | :---: |
| **4:4:4 10-bit** | **Up to 144 Hz** | **Up to 200 Mbps** | **About 30 ms** |

With 4:4:4, colored lines a single pixel wide keep their color. Ideal for drafting, design and text.

| FastDesk, 4:4:4 | Standard 4:2:0 |
| :---: | :---: |
| <img src="assets/github/drawing-444.webp" alt="Red, magenta and cyan labels of a drawing with clean edges" width="100%" /> | <img src="assets/github/drawing-420.webp" alt="The same labels with dull, smeared colors" width="100%" /> |

- **Hardware codecs.** The graphics processor encodes and decodes, for lower latency and less CPU load.
- **Virtual display.** Creates a display in the shape of your screen, so the picture fills it without black bars.
- **Game mouse mode.** Relative mouse movement for 3D games that turn the camera.

## Smooth on weak networks

FastDesk monitors the network continuously. Forward error correction, retransmission and adaptive bitrate keep control responsive when bandwidth is limited.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/weak-en-dark.webp" />
  <img src="assets/github/weak-en-light.webp" alt="The same page scrolling on the remote computer, in FastDesk and in an earlier version, over a 1.5 Mbps connection" width="100%" />
</picture>

- **Automatic reconnection.** Restores the connection after an interruption and keeps the last frame on screen.
- **Fast recovery.** The picture returns about half a second after the network does.
- **Backup connection.** When the signal is poor, a second connection is opened and the available route is used.

<details>
<summary><strong>How this was measured</strong></summary>

Measured in December 2026.

- **Latency and frame rate:** a laptop with an RTX 5090 to a Mac with M4 Pro, campus Wi-Fi, peer to peer, 2560 × 1600, 4:4:4 10-bit. Over 24 clicks, the median time from a click to the arrival of the new picture was 31 ms, not counting decoding and display on the Mac. The stream ran at 119 fps.
- **144 Hz:** the same laptop with its virtual display set to 144 Hz, 2560 × 1600, 4:4:4 10-bit, received by a client on the same laptop. With a full-screen animation running, the client received 143 fps on average over the last 12 seconds of a 26-second test. Macs stream at up to 120 Hz.
- **Bitrate:** up to 200 Mbps when set by hand. The automatic setting goes up to 80 Mbps with 4:4:4.
- **Reconnecting:** counted from the moment the route is available again, median of 10 runs.
- **Weak network:** simulated on one computer with 1.5 Mbps, 200 ms round trip and 0.5% loss. The animation replays the frame rates and delays from that test. See [weak-network testing](docs/WEAK_NETWORK_TESTING.md).
- **Picture comparisons:** each pair was encoded from the same source, then enlarged without retouching.

</details>

## Controls optimized for touch

Three touch modes for different tasks. Switch between them at any time.

| Direct touch | Trackpad | Full trackpad |
| :---: | :---: | :---: |
| <img src="assets/github/mode-direct-en.webp" alt="Direct touch: slide to scroll, tap and hold to select a sentence, tap the taskbar to open a game" width="100%" /> | <img src="assets/github/mode-pad-en.webp" alt="Trackpad: slide over the left button to move the pointer, rest on it to click, open a menu with the right button, scroll with the strip" width="100%" /> | <img src="assets/github/mode-full-en.webp" alt="Full trackpad: the finger slides low on the screen while the pointer reaches a small icon at the top, then two fingers open a menu" width="100%" /> |
| Browse pages and tap buttons just as in a phone app | Both buttons are part of the pad. Rest for a quarter of a second to press, and you feel it | Your finger never covers the target, for precise work |

### Three-finger gestures

Swipe as you would on a laptop's trackpad, with Windows and with Mac. It works anywhere on the screen, not only on the pad, and in all three touch modes.

<img src="assets/github/swipes-en.webp" alt="A phone connected to Windows and a tablet connected to a Mac: three fingers up show all windows, sideways switch windows and desktops, down shows the desktop or the windows of the app" width="100%" />

| Gesture | Windows | Mac |
| --- | --- | --- |
| Three fingers up | Task View shows all windows | Mission Control shows all windows |
| Three fingers left or right | Switch windows, keep sliding to pick another | Switch desktops and full-screen apps |
| Three fingers down | Show the desktop | Show all windows of the app |
| Four fingers left or right | Switch virtual desktops | Switch desktops and full-screen apps |

After a swipe up or down, swipe the other way to go back. An iPad keeps four fingers for itself unless you turn that off under Settings → Multitasking & Gestures.

### More for touch

- **Button snapping.** A tap slightly off target finds the nearest button. For iPhone and iPad with iOS 17.4 or later.
- **Shared clipboard.** Copy and paste directly between phone and computer.
- **Native keyboard.** Type with your phone's own keyboard in any language.
- **Complete keys.** Esc, Ctrl, Alt, Win, arrow keys and F1–F12 above the keyboard.
- **Zoom while working.** Enlarges the area around the pointer as you move or type. For iPhone and iPad.
- **Scroll speed.** Adjust the scroll speed separately for each touch mode.

### A layout made for iPad

The picture sits in the center with buttons and trackpad on either side, within reach of both hands. External keyboards and mice are supported.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/ipad-en-dark.webp" />
  <img src="assets/github/ipad-en-light.webp" alt="FastDesk on an iPad showing a Windows desktop, with controls and the left button on the left and the trackpad and scroll strip on the right" width="100%" />
</picture>

## Liquid Glass and a personal look

On macOS 26, iOS 26 and later, FastDesk uses the system's native Liquid Glass. Adjust the accent color, window background, transparency and corners to your taste.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/look-en-dark.webp" />
  <img src="assets/github/look-en-light.webp" alt="Appearance settings in the FastDesk desktop app, shown in four color combinations" width="100%" />
</picture>

- **Colors.** Seven accent colors and seven window backgrounds, or any custom color.
- **Transparency.** Set the main window and the sidebar separately.
- **Window material.** Windows 11 offers the Acrylic and Mica system materials.
- **Display filters.** Sharpen, Warm, Dark, Vivid and Mono, each with adjustable strength, on computers, phones and tablets.

The control center, display and input panels on the phone are made of Liquid Glass, so the remote picture stays visible while they are open.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/glass-en-dark.webp" />
  <img src="assets/github/glass-en-light.webp" alt="The control center, display and input panels of the phone app floating above the remote picture" width="100%" />
</picture>

## Everything you need for remote work

<table>
  <tr>
    <td width="33%" valign="top"><strong>Multiple displays</strong><br />Switch displays at any time, or view two in separate windows.</td>
    <td width="33%" valign="top"><strong>File transfer</strong><br />Send files directly between devices.</td>
    <td width="33%" valign="top"><strong>Clipboard sync</strong><br />Text and images are synced automatically.</td>
  </tr>
  <tr>
    <td width="33%" valign="top"><strong>Privacy mode</strong><br />The remote computer's screen stays black while you work.</td>
    <td width="33%" valign="top"><strong>Shortcut mapping</strong><br />Common shortcuts are converted between Mac and Windows.</td>
    <td width="33%" valign="top"><strong>Remote terminal</strong><br />Run commands without opening the desktop.</td>
  </tr>
  <tr>
    <td width="33%" valign="top"><strong>Port forwarding</strong><br />Reach network services on the remote computer from your own.</td>
    <td width="33%" valign="top"><strong>Wake-on-LAN</strong><br />Wake sleeping computers on the local network.</td>
    <td width="33%" valign="top"><strong>Automatic unlock</strong><br />Unlocks authorized Windows computers as you connect.</td>
  </tr>
</table>

## Ready for AI agents

The macOS app includes an MCP server. With your permission, tools such as Codex and Claude Code can view the remote screen, use the keyboard and mouse, run commands and transfer files. Each computer is authorized separately, and the AI pauses as soon as you use the local keyboard or mouse.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/ai-en-dark.webp" />
  <img src="assets/github/ai-en-light.webp" alt="The AI page in FastDesk's settings, with a separate switch for each computer" width="100%" />
</picture>

```bash
codex mcp add fastdesk -- /Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp
```

Once it is on, every program on that Mac can use the authorized computers, and what the AI sees may be sent to its provider. See [AI and MCP setup](docs/local-agent.md).

## End-to-end encrypted, fully open source

- **Direct first.** Devices communicate directly. A relay is used only when that is not possible, and it forwards encrypted data only.
- **Your own relay.** [Run your own relay server](#self-hosted-relay), or turn relaying off completely.
- **Pairing by QR code.** Scan the code and compare the pairing number. No account required.
- **GPL-3.0 license.** The code of the apps and the relay server is public. FastDesk is free to use and has no paid version.

## Download

| | Download | Before you install |
| --- | --- | --- |
| **macOS** 13+<br />Apple Silicon | [FastDesk.dmg](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg) | Not notarized by Apple yet. On first launch, allow it in *System Settings → Privacy & Security*, or run `xattr -cr /Applications/FastDesk.app`. |
| **Windows** 10/11<br />x64 | [Installer](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe) · [Portable ZIP](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Windows-x64.zip) | The installer adds the host service, the virtual display driver and firewall rules. Use the portable version to control other computers. To host from it, run `bootstrap_host.ps1`. |
| **iPhone, iPad**<br />iOS 16+ | [FastDesk.ipa](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa) | Not on the App Store yet. Install with AltStore, SideStore or Sideloadly and your Apple ID, or build it with Xcode. |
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
| Windows 11 host, NVIDIA RTX (NVENC) | Verified | `DXGI → NVENC` zero-copy on the same GPU, and packed RGB transfer for hybrid-graphics laptops (111+ fps). Up to `2560×1600 @ 144 Hz` HEVC 10-bit 4:4:4 / 4:2:0 / H.264. Virtual display, privacy screen (`WDA_EXCLUDEFROMCAPTURE`), per-display switches, monitor tabs, second window, Session 0 service and lock-screen unlock. |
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

On the desktop, **Direct Only** under **Settings → Network** turns relaying off. Discovery and STUN requests may still reach public servers. If you disable only the built-in public relay, `iroh`'s default relays are still used when no other relay is available or every automatic probe fails.

To run your own relay and discovery service on a Linux VPS, run this from your computer. It deploys over SSH and sets up systemd. Open TCP `3340` (relay) and `3341` (discovery) in the VPS firewall first, and UDP `3340` so that lost packets do not hold up the picture.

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

At startup, or with `--print-uri`, the server prints a `fastdesk://relay?data=...` link. Import it with **Add Relay** under **Settings → Network**. Importing turns relaying on and keeps your existing nodes. To use only your own server, select it in manual mode on each desktop, disable the public nodes and check the **Rendezvous Discovery URL** under **Advanced**. A blank URL uses the public discovery service.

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
- Pictures: [Rainbow Mountain in Zhangye National Geopark](https://commons.wikimedia.org/wiki/File:Rainbow_Mountain_in_Zhangye_National_Geopark_in_Gansu_Province_in_China.jpg) by Raul-David Serban, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/), cropped; [Veloren](https://veloren.net) game scene by the Veloren community, GPL-3.0

## License

FastDesk is free software under the [GNU General Public License v3.0](LICENSE). [LICENSE-EXCEPTIONS.md](LICENSE-EXCEPTIONS.md) covers the App Store distribution exception for iOS and iPadOS builds.

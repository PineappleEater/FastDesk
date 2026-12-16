<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/brand-lockup-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/brand-lockup-light.svg" />
    <img src="assets/github/brand-lockup-light.svg" alt="FastDesk" width="230" />
  </picture>
  <p>
    <strong>120Hz HEVC 10-bit 4:4:4 cross-platform remote desktop with zero-copy GPU rendering and encrypted P2P.</strong>
  </p>
  <p>
    <a href="https://github.com/PineappleEater/FastDesk/releases/latest"><img src="https://img.shields.io/github/v/release/PineappleEater/FastDesk?style=flat&labelColor=1f2328&color=0071e3&label=release" alt="Latest Release" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-57606a?style=flat&labelColor=1f2328" alt="License GPL-3.0" /></a>
    <a href="https://github.com/PineappleEater/FastDesk/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/PineappleEater/FastDesk/release.yml?style=flat&labelColor=1f2328&label=build" alt="Build Status" /></a>
  </p>
  <p>
    <a href="https://fastdesk.pages.dev">Interactive Demo</a>
    &nbsp;&middot;&nbsp;
    <a href="#downloads">Downloads</a>
    &nbsp;&middot;&nbsp;
    <a href="#architecture">Architecture</a>
    &nbsp;&middot;&nbsp;
    <a href="#hardware-benchmarks">Benchmarks</a>
    &nbsp;&middot;&nbsp;
    <a href="CHANGELOG.md">Changelog</a>
    &nbsp;&middot;&nbsp;
    <a href="README.zh-CN.md">简体中文</a>
  </p>
</div>

<p align="center">
  <a href="https://fastdesk.pages.dev">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/github/hero-dark.webp" />
      <source media="(prefers-color-scheme: light)" srcset="assets/github/hero-light.webp" />
      <img src="assets/github/hero-light.webp" alt="FastDesk 120Hz 10-bit 4:4:4 Remote Desktop Stream and Control Center" width="100%" />
    </picture>
  </a>
</p>
<p align="center">
  <sub>Native 120Hz GPU stream window with frosted Control Center, virtual display, and live HUD &middot; <a href="https://fastdesk.pages.dev">Try the interactive demo &rarr;</a></sub>
</p>

## Why FastDesk

Commercial remote desktop apps throttle free sessions to 30–60 fps with blurry 4:2:0 video over cloud relays. Game-streaming tools like Moonlight and Sunshine deliver 120Hz hardware video, but lack multi-device discovery, clipboard/file sync, Cmd↔Ctrl remapping, and mobile productivity controls.

FastDesk combines a **native single-QUIC 120Hz hardware media engine (`FastDesk Core`)** with a **local-first cross-platform desktop and mobile shell**:

- **FastDesk Core single-QUIC 120Hz engine (Default)** — Built-in native screen capture & hardware encoding on both **Windows** (`DXGI Desktop Duplication → NVENC / MediaFoundation`, with single-pass packed 24-bit RGB + 3-slot `STAGING` DMA for 110–120Hz hybrid-laptop physical streaming) and **macOS** (`ScreenCaptureKit → VideoToolbox`), with **zero-copy native GPU decoding** (`VideoToolbox → AVSampleBufferDisplayLayer` on macOS, `MediaFoundation D3D11VA Y410 → DXGI SwapChain` on Windows) over a single authenticated `iroh` QUIC connection with interleaved XOR-FEC and jitter-aware ABR. No external Sunshine or Apollo setup is required; Apollo/Moonlight remains built-in as an optional one-click fallback.
- **Super Screen, Physical Privacy Shield & Per-Display Toggles (Windows host)** — Native `SudoVDA` integration defaults to a single 120Hz **Super Screen** (matches client resolution/120Hz and blanks physical monitors automatically) with `<3 s` live switching to **Physical** (paired with a `<5 ms` toggleable `WDA_EXCLUDEFROMCAPTURE` privacy blackout curtain via the topbar shield), collapsible **Virtual Extended** mode, and individual **per-display ON/OFF switches** in Control Center. Automatically restores physical monitors on disconnect.
- **Multi-Monitor Topbar Tabs & Simultaneous Dual-Window Viewing** — Enumerates all active and connected-inactive physical/virtual monitors on Windows and macOS hosts. Switch monitors in `<10 ms` without disconnecting (`⌃⌘1..9` / `Ctrl+Alt+1..9` or Liquid Glass topbar tabs), or pop out **independent native windows** to view and control multiple remote monitors side-by-side simultaneously (auto-placed onto your secondary local display when connected).
- **Cross-platform true 10-bit 4:4:4 Full-Range + Pro Encoding Rules** — Probes real client hardware decode capabilities at connect time: both **Apple Silicon** (`VideoToolbox` + Metal) and **Windows x64** (`D3D11VA` `DXGI_FORMAT_Y410` verified on NVIDIA RTX & Intel Core Ultra) decode `HEVC 10-bit 4:4:4` Full Range (`yuv444p10le`, Rec.709) for razor-sharp code and CJK text, while older GPUs/Intel Macs smoothly clamp to `4:2:0` or `H.264`. Optional collapsible **Pro Encoding Rules** (`HEVC / H.264 / AV1`, bit depth, chroma, color range, FEC, VFR) apply live with zero restart.
- **Bundled background `Sidecar` (`:27995`) & `~0.7 s` Lock-Screen Unlock** — Includes bidirectional text/image clipboard sync, file transfer, live previews, remote DPI scaling, and optional locally encrypted Windows 11 passwordless lock-screen unlock (~0.7 s with remote input shielded during credential entry; keys never leave your device).
- **Direct-first, end-to-end encrypted P2P** — FastDesk tries LAN `mDNS`, routed LAN and `iroh` QUIC connections concurrently, with physical-NIC VPN bypass. Local 125-bit keys (`PBKDF2-100k` + `BLAKE3` + `ChaCha20Poly1305`) and `Ed25519` allowlists require no central account. Desktop users can disable forwarding or [configure a private relay](#optional-self-hosted-blind-relay).
- **Native iOS, iPadOS & Android clients** — Built on a shared Rust P2P core with SwiftUI + `AVSampleBufferDisplayLayer` on Apple devices and Jetpack Compose + `MediaCodec` on Android.

### How FastDesk Compares

| Capability | FastDesk | Moonlight + Apollo | RustDesk / Parsec |
| --- | :---: | :---: | :---: |
| 120Hz HEVC 10-bit 4:4:4 (no paywall) | Yes (macOS Apple Silicon + Windows `Y410`, auto-negotiates fallback) | Yes | Paid / 4:2:0 default |
| Built-in single-QUIC native host (Win + Mac) | Yes (`FastDesk Core` + Apollo fallback) | External host required | Built-in |
| Super Screen + Privacy Shield + Multi-Monitor Tabs & Dual Windows | Built-in (+ per-display ON/OFF toggles) | Host-only / single window | Partial / paid |
| Local-key P2P + self-hosted blind relay | Built-in | Manual VPN / port forward | Cloud relay / self-host |
| Clipboard, files, DPI & Cmd↔Ctrl | Built-in (`Sidecar`) | Host-only / manual | Partial |

## 10-bit 4:4:4 vs. Standard 4:2:0

Standard remote desktop codecs subsample chroma (`4:2:0`), halving horizontal and vertical color resolution while keeping luma (`Y`) sharp. On dark IDEs, saturated crimson, royal blue, cyan, and thin CJK strokes visibly bleed and soften. The comparison below is produced from a real `libx265` HEVC bitstream round-trip (`yuv444p10le` Full Range vs. `yuv420p` Limited Range) with identical 4× nearest-neighbor crops.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/chroma-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/chroma-light.webp" />
    <img src="assets/github/chroma-light.webp" alt="Real libx265 HEVC 10-bit 4:4:4 vs 8-bit 4:2:0 subpixel text and CJK comparison" width="100%" />
  </picture>
</p>

## Hardware Benchmarks

Encode and decode microbenchmarks on Apple Silicon (macOS, `ScreenCaptureKit` `32BGRA` IOSurface input, zero CPU colorspace conversion), with cross-platform bitstream hardware decode verified (`RC=0`, 0 warnings) via FFmpeg `D3D11VA` / `NVDEC` on a Windows 11 NVIDIA RTX workstation. Full probe code and `ffprobe` logs are in [docs/PROBE_RESULTS.md](docs/PROBE_RESULTS.md).

| Profile | Verified Bitstream (`ffprobe`) | Encode | CPU | Decode (VT)\*\* |
| --- | --- | ---: | ---: | --- |
| `Main44410 · 2560×1600 (LL)` | `yuv444p10le · Full · bt709` | **11.01 ms** (110.4 fps) | **3.4%** | **6.98 ms** · D3D11VA&nbsp;✓ |
| `Main44410 · 2560×1600 (Std)` | `yuv444p10le · tv` | **157.5 fps** | **5.5%** | **4.50 ms** · D3D11VA&nbsp;✓ |
| `Main44410 · 3024×1964 (LL)` | `yuv444p10le · Full · bt709` | **15.25 ms** (76.9 fps) | — | **10.8 ms** |
| `Main444 8-bit · 2560×1600 (LL)` | Downgrades to `4:2:0 tv` on Apple Silicon\* | 12.24 ms (83.5 fps) | 2.7% | — |

<sub>\* VideoToolbox silently falls back to `Main 4:2:0 Limited Range` when Low-Latency Rate Control `(LL)` is combined with 8-bit 4:4:4 or 10-bit 4:2:2. The Apple Silicon encoder probe locks `HEVC_Main44410_AutoLevel` to guarantee true 4:4:4 Full-Range output.<br />\*\* Decode latency measured locally on macOS VideoToolbox; `D3D11VA ✓` denotes verified zero-warning FFmpeg hardware decode on Windows 11 NVIDIA RTX.</sub>

## Architecture

FastDesk separates the **real-time GPU media plane** from the **control and workspace UI plane**. On desktop, the video stream renders inside a dedicated native `NSWindow` (macOS) or `Win32` window (Windows), while Tauri v2 provides the device console and a transparent child overlay bar that tracks window movement without disturbing GPU frame pacing.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/architecture-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/architecture-light.svg" />
    <img src="assets/github/architecture-light.svg" alt="FastDesk Dual-Plane Zero-Copy Architecture" width="100%" />
  </picture>
</p>

<details>
<summary><strong>Preview: Desktop Console &amp; iPadOS / iPhone Native Clients</strong></summary>
<br />
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/console-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/console-light.webp" />
    <img src="assets/github/console-light.webp" alt="FastDesk Desktop Console" width="100%" />
  </picture>
</p>
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/mobile-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/mobile-light.webp" />
    <img src="assets/github/mobile-light.webp" alt="FastDesk iPadOS and iPhone Native Clients" width="92%" />
  </picture>
</p>
</details>

For wire protocol details, Sidecar HTTP REST endpoints, and cryptographic domain separation, see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [apps/mobile/README.md](apps/mobile/README.md).

## Downloads

Pre-built binaries are published automatically via GitHub Actions with `SHA256SUMS.txt` and in-app self-update verification.

| Platform | Artifact | Requirements & Notes |
| --- | --- | --- |
| **macOS** (Apple Silicon) | [FastDesk-macOS-arm64.dmg](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg) | macOS 13+. Static OpenSSL/Opus (no Homebrew deps). Not yet Apple-notarized — allow once in *System Settings → Privacy & Security* (or `xattr -cr /Applications/FastDesk.app`). |
| **Windows** (x64) | [FastDesk-Setup-x64.exe](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe) / [Portable .zip](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Windows-x64.zip) | Windows 10/11. `Setup.exe` auto-bootstraps Apollo, SudoVDA virtual display, and the windowless `Sidecar` service; Portable `.zip` requires manual `bootstrap_host.ps1` or existing Apollo/Sunshine to host. |
| **iOS / iPadOS** | [FastDesk-iOS.ipa](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa) | iOS 16+. Unsigned `.ipa` — sideload with a free Apple ID via Sideloadly / AltStore / SideStore, or build via Xcode. |
| **Android** | [FastDesk-Android-universal.apk](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk) | Android 8.0+ (`minSdk 26`, `arm64-v8a` & `x86_64`). Built-in Rust P2P core & `MediaCodec`. When the signing certificate changes, save your workspace details before uninstalling and pairing again. See [Android upgrades](apps/mobile/ANDROID_RELEASE.md). |
| **Linux Relay** (Optional) | [fastdesk-server-linux-x64](https://github.com/PineappleEater/FastDesk/releases/latest/download/fastdesk-server-linux-x64) | Optional self-hosted blinded rendezvous (`:3341`) + `iroh` relay (`:3340`) for strict symmetric NAT networks. Linux desktop client/host is not yet supported. |

### Quick Start

1. **Install** FastDesk on your controller and host devices (see Host Support below).
2. **Pair privately** — Open the Workspace panel (top-right shield icon), keep or regenerate the local 125-bit key, and scan the QR code or paste the `fastdesk://join?data=...` link on your second device.
3. **Connect** — Your peer appears automatically over LAN `mDNS` or P2P. Click a host card to open a 120Hz native streaming window.

### Hardware & Host Compatibility Matrix

FastDesk Core automatically probes local GPU encode/decode capabilities at startup and session negotiation. Hardware configurations below distinguish **verified in real-hardware CI/lab tests** from **supported via standard APIs (community-tested)**.

| Role / Platform | Status | Codec & Display Details |
| --- | :---: | --- |
| **Windows 11 Host (NVIDIA RTX, NVENC)** | **Verified** | Native `DXGI → NVENC` zero-copy (`same_gpu` 120Hz) & single-pass packed 24-bit RGB + 3-slot `STAGING` DMA (`111+ fps` on Optimus hybrid laptops) up to `2560×1600 @ 120Hz` HEVC 10-bit 4:4:4 / 4:2:0 / H.264; single-path `SudoVDA` Super Screen, `<5 ms` Physical Privacy curtain (`WDA_EXCLUDEFROMCAPTURE`), per-display ON/OFF toggles, multi-monitor Tabs & dual-window capture; Session 0 service + `~0.7 s` lock-screen unlock. |
| **Windows 10/11 Host (Intel iGPU / AMD)** | **Intel Verified / AMD Fallback** | Automatic MediaFoundation hardware HEVC/H.264 encoder with live `ICodecAPI` bitrate control (verified on Intel Core Ultra Xe-LPG iGPU `VEN_8086`). AMD community feedback welcome. |
| **macOS Host (Apple Silicon, macOS 13+)** | **Verified** | Built-in in-process `ScreenCaptureKit → VideoToolbox` (`FastDesk Core`) with Full-Range BT.709 HEVC 10-bit 4:4:4 / 4:2:0 / H.264 & multi-monitor capture. Requires Screen Recording & Accessibility permissions; no external Sunshine install required. |
| **macOS Client (Apple Silicon)** | **Verified** | `VideoToolbox → AVSampleBufferDisplayLayer` zero-copy 120Hz HEVC 10-bit 4:4:4 + native independent auxiliary windows (`MacAuxStreamHandle`). |
| **macOS Client (Intel)** | **Auto-Negotiated** | Automatically clamps to `HEVC 10-bit/8-bit 4:2:0` or `H.264` based on `VTIsHardwareDecodeSupported`. |
| **Windows Client (x64)** | **Verified (NVIDIA + Intel)** | Zero-copy `MediaFoundation D3D11VA → DXGI SwapChain` (`WinStreamHandle` + `WinAuxStreamHandle`). Auto-negotiates **true 10-bit 4:4:4 Full-Range (`DXGI_FORMAT_Y410`)** on capable GPUs (verified `1.0 ms/f` on RTX 5090 & `4.7 ms/f` on Intel Core Ultra iGPU), gracefully clamping to `P010` 4:2:0 or `H.264` on older hardware. |
| **iOS / iPadOS / Android Clients** | **Verified (Build + Mobile Core)** | The shared Rust client tries FastDesk Core first and supports Apollo/Moonlight fallback. Video uses `AVSampleBufferDisplayLayer` on iOS and `MediaCodec` on Android. |
| **Linux** | **Relay Only** | Standalone `fastdesk-server` blind relay & rendezvous binary (`x86_64`). Linux desktop client/host is not yet implemented. |

## Cross-OS Input Matrix

| Direction | Behavior |
| --- | --- |
| **macOS → Windows** | `Cmd` maps to `Ctrl` across 18 common shortcuts (`A B C F I K L N O P R S T V W X Y Z`); physical `Ctrl + C / D / Z` passes straight through to remote terminals; `Cmd + Q / H / Tab` stays local by default. |
| **Windows → macOS** | `Ctrl` maps to `Cmd` across the same 18 shortcuts; physical `Alt` maps to `Option`; `Alt + Tab` stays local by default. |
| **Same OS** (`macOS ↔ macOS`, `Win ↔ Win`) | Native key passthrough. Toggle raw physical passthrough or app-switcher forwarding anytime from the Control Center. |

## Optional Self-Hosted Blind Relay

FastDesk prefers direct connections. The default workspace uses `http://39.108.69.118:3341` for blinded device discovery and enables the public Shenzhen (Mainland China) relay `http://39.108.69.118:3340` for end-to-end encrypted QUIC traffic.

On desktop, **Direct P2P Only** disables relay forwarding. Discovery and STUN probes can still contact public servers. Disabling only the built-in public relay leaves `iroh`’s default relays available when there are no candidates or all automatic probes fail.

To run a private relay and discovery service on a Linux VPS, use the setup script below.

```bash
# Run from your local machine (deploys via SSH and configures systemd on your Linux VPS;
# ensure TCP :3340 Relay & :3341 Rendezvous are open in your VPS firewall)
bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10
```

Or run the standalone release binary directly on your VPS (runtime uses ~15–30 MB RAM) without cloning the repository:

```bash
chmod +x fastdesk-server-linux-x64
./fastdesk-server-linux-x64 --print-example-config > /etc/fastdesk/server.toml
# Edit public_relay_url and invite_codes in /etc/fastdesk/server.toml, then start:
./fastdesk-server-linux-x64 --config /etc/fastdesk/server.toml
```

On startup (or anytime via `./fastdesk-server-linux-x64 --config /etc/fastdesk/server.toml --print-uri`), the server prints a `fastdesk://relay?data=...` import URI. Import it under **Workspace → Self-Hosted Relay**. Importing enables relaying and keeps existing nodes. To use your own infrastructure, select your private node in manual mode, disable public nodes and check the **Rendezvous Discovery URL** on each desktop. A blank URL uses the public discovery service.

## Build from Source

<details>
<summary><strong>macOS, Windows, iOS, and Android build instructions</strong></summary>

### Prerequisites

- Rust `1.91+` (`rustup`), Node.js `20+`, CMake `3.20+`, Git
- On **macOS**, run `brew install openssl@3 opus` for the desktop build.
- On **Windows**, install Visual Studio Build Tools (MSVC x64), OpenSSL Win64 (`OPENSSL_ROOT_DIR`) and Opus via `vcpkg install opus:x64-windows-static-md` (`OPUS_ROOT_DIR`) for the desktop build.

### Clone & Build Desktop

```bash
git clone https://github.com/PineappleEater/FastDesk.git
cd FastDesk
bash scripts/setup-deps.sh   # fetches the pinned third_party/moonlight-common-c revision recursively

# Frontend
cd apps/desktop && npm ci && npm run build && cd ../..

# Rust desktop app + background sidecar
cargo build --release -p fastdesk-desktop -p fastdesk-sidecar
```

On macOS, build a self-contained `.app` and `.dmg` (verified zero Homebrew dylibs via `otool -L`):

```bash
bash installers/macos/build_dmg.sh
```

### Run Tests

```bash
# macOS
cargo test --workspace --exclude fastdesk-render-win

# Windows
cargo test --workspace --exclude fastdesk-render-mac

# Mobile Rust core (crypto, blinded rendezvous, iroh loopback tunnel, C ABI)
(cd apps/mobile/rust-core && cargo test --all-targets)
```

See [CONTRIBUTING.md](CONTRIBUTING.md) and [apps/mobile/README.md](apps/mobile/README.md) for iOS (`xcodegen`) and Android (`cargo-ndk`) build steps.

</details>

## Acknowledgements

FastDesk builds on open-source work from the streaming and networking communities:

- [moonlight-common-c](https://github.com/moonlight-stream/moonlight-common-c) — Low-latency RTP/ENet/FEC streaming stack for Apollo/Moonlight fallback on desktop and mobile
- [Apollo](https://github.com/ClassicOldSong/Apollo) (`SudoVDA` virtual display driver protocol) & [Sunshine](https://github.com/LizardByte/Sunshine) — High-refresh virtual display driver and compatibility host ecosystem (GPL-3.0)
- [iroh](https://github.com/n0-computer/iroh) — Direct-first QUIC peer-to-peer networking and NAT traversal
- [Tauri](https://tauri.app) — Lightweight cross-platform shell for the console and overlay UI

## License

FastDesk is free and open-source software licensed under the **GNU General Public License v3.0**. See [LICENSE](LICENSE) for the full verbatim license text and [LICENSE-EXCEPTIONS.md](LICENSE-EXCEPTIONS.md) for the App Store distribution exception covering iOS/iPadOS builds.

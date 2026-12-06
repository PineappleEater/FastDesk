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

FastDesk combines a **game-streaming hardware media pipeline** with a **native, local-first desktop and mobile shell**:

- **Zero-copy 120Hz GPU pipeline** — Decoded video presents directly on native GPU surfaces (`VideoToolbox → AVSampleBufferDisplayLayer` on macOS, `D3D11VA → DXGI SwapChain` on Windows) without passing frames through WebView or CPU memory.
- **10-bit 4:4:4 Full-Range clarity** — Preserves full chroma resolution (`yuv444p10le`, `pc` / Rec.709) on Apple Silicon clients so syntax-highlighted code, thin CJK glyphs, and 1px UI lines stay sharp without color bleed (Windows client currently decodes hardware `NV12` via D3D11VA; 10-bit 4:4:4 Windows presentation is on the roadmap).
- **Bundled background `Sidecar` (`:27995`)** — Every macOS and Windows install includes both the client and a windowless background `Sidecar` for bidirectional text/image clipboard sync, file transfer, live previews, and remote controls — plus adaptive virtual displays (`SudoVDA`), privacy blanking, and remote DPI scaling via Apollo on Windows.
- **Direct-first, end-to-end encrypted P2P** — Races LAN `mDNS`, routed LAN / campus L3, and `iroh` QUIC P2P concurrently. Local 125-bit keys (`PBKDF2-100k` + `BLAKE3` + `ChaCha20Poly1305`) and `Ed25519` allowlists require no central account. By default `iroh` uses n0's public STUN/relay signaling for NAT traversal (payload remains E2E QUIC encrypted); enable **Direct-Only** or deploy a **Self-Hosted Blind Relay** to avoid third-party relays altogether.
- **Native iOS, iPadOS & Android clients** — Built on a shared Rust P2P core with SwiftUI + `AVSampleBufferDisplayLayer` on Apple devices and Jetpack Compose + `MediaCodec` on Android.

### How FastDesk Compares

| Capability | FastDesk | Moonlight + Apollo | RustDesk / Parsec |
| --- | :---: | :---: | :---: |
| 120Hz HEVC 10-bit 4:4:4 (no paywall) | Yes (macOS client) | Yes | Paid / 4:2:0 default |
| Zero-copy native GPU stream window | Yes | Yes | Partial |
| Local-key P2P + self-hosted blind relay | Built-in | Manual VPN / port forward | Cloud relay / self-host |
| Clipboard, files, virtual display & Cmd↔Ctrl | Built-in (`Sidecar`) | Host-only / manual | Partial |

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

Encode and decode microbenchmarks on Apple M4 Pro (macOS, `ScreenCaptureKit` `32BGRA` IOSurface input, zero CPU colorspace conversion), with cross-platform bitstream hardware decode verified (`RC=0`, 0 warnings) via FFmpeg `D3D11VA` / `NVDEC` on an NVIDIA RTX 5090 Laptop GPU (Windows 11). Full probe code and `ffprobe` logs are in [docs/PROBE_RESULTS.md](docs/PROBE_RESULTS.md).

| Profile | Verified Bitstream (`ffprobe`) | Encode | CPU | Decode (VT)\*\* |
| --- | --- | ---: | ---: | --- |
| `Main44410 · 2560×1600 (LL)` | `yuv444p10le · Full · bt709` | **11.01 ms** (110.4 fps) | **3.4%** | **6.98 ms** · D3D11VA&nbsp;✓ |
| `Main44410 · 2560×1600 (Std)` | `yuv444p10le · tv` | **157.5 fps** | **5.5%** | **4.50 ms** · D3D11VA&nbsp;✓ |
| `Main44410 · 3024×1964 (LL)` | `yuv444p10le · Full · bt709` | **15.25 ms** (76.9 fps) | — | **10.8 ms** |
| `Main444 8-bit · 2560×1600 (LL)` | Downgrades to `4:2:0 tv` on Apple Silicon\* | 12.24 ms (83.5 fps) | 2.7% | — |

<sub>\* VideoToolbox silently falls back to `Main 4:2:0 Limited Range` when Low-Latency Rate Control `(LL)` is combined with 8-bit 4:4:4 or 10-bit 4:2:2. The Apple Silicon encoder probe locks `HEVC_Main44410_AutoLevel` to guarantee true 4:4:4 Full-Range output.<br />\*\* Decode latency measured locally on macOS VideoToolbox; `D3D11VA ✓` denotes verified zero-warning FFmpeg hardware decode on RTX 5090 (Windows 11).</sub>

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
| **Android** | [FastDesk-Android-universal.apk](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk) | Android 8.0+ (`minSdk 26`, `arm64-v8a` & `x86_64`). Built-in Rust P2P core & `MediaCodec`. CI currently publishes a debug-signed APK (future release-signed builds will require reinstall). |
| **Linux Relay** (Optional) | [fastdesk-server-linux-x64](https://github.com/PineappleEater/FastDesk/releases/latest/download/fastdesk-server-linux-x64) | Optional self-hosted blinded rendezvous (`:3341`) + `iroh` relay (`:3340`) for strict symmetric NAT networks. Linux desktop client/host is not yet supported. |

### Quick Start

1. **Install** FastDesk on your controller and host devices (see Host Support below).
2. **Pair privately** — Open the Workspace panel (top-right shield icon), keep or regenerate the local 125-bit key, and scan the QR code or paste the `fastdesk://join?data=...` link on your second device.
3. **Connect** — Your peer appears automatically over LAN `mDNS` or P2P. Click a host card to open a 120Hz native streaming window.

### Host Support Matrix

| Host OS | Current Shipped Setup |
| --- | --- |
| **Windows Host** | `FastDesk-Setup-x64.exe` automatically installs [Apollo](https://github.com/ClassicOldSong/Apollo) (`winget`), configures the `SudoVDA` virtual display and privacy blanking, and registers the windowless `Sidecar` (`:27995`). Portable `.zip` users can run the bundled `bootstrap_host.ps1` or pair with an existing Apollo/Sunshine instance. |
| **macOS Host** | The `.dmg` bundles the native 120Hz zero-copy **client** + `Sidecar` (clipboard, files, preview, P2P tunnel). Hosting video *from* macOS currently requires [Sunshine](https://github.com/LizardByte/Sunshine) (`:47989`) with Screen Recording & Accessibility permissions; native `ScreenCaptureKit` / `CGVirtualDisplay` host encoding is verified in `probes/probe1-mac-vt444/` and planned for a future release. |

## Cross-OS Input Matrix

| Direction | Behavior |
| --- | --- |
| **macOS → Windows** | `Cmd` maps to `Ctrl` across 18 common shortcuts (`A B C F I K L N O P R S T V W X Y Z`); physical `Ctrl + C / D / Z` passes straight through to remote terminals; `Cmd + Q / H / Tab` stays local by default. |
| **Windows → macOS** | `Ctrl` maps to `Cmd` across the same 18 shortcuts; physical `Alt` maps to `Option`; `Alt + Tab` stays local by default. |
| **Same OS** (`macOS ↔ macOS`, `Win ↔ Win`) | Native key passthrough. Toggle raw physical passthrough or app-switcher forwarding anytime from the Control Center. |

## Optional Self-Hosted Blind Relay

Direct P2P works on most home, hotspot, and campus networks (`iroh` uses n0's public STUN/relay signaling by default for NAT hole-punching while keeping all traffic E2E QUIC encrypted). To remove third-party relays completely or connect across strict symmetric NATs, enable **Direct-Only** or deploy your own private blind relay on any Linux VPS (`128 MB` RAM cap, zero visibility into device names or video streams):

```bash
# Run from your local machine (deploys via SSH and configures systemd on your Linux VPS;
# ensure TCP :3340 Relay & :3341 Rendezvous are open in your VPS firewall)
bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10
```

Or run the standalone release binary directly on your VPS without cloning the repository:

```bash
chmod +x fastdesk-server-linux-x64
./fastdesk-server-linux-x64 --config /etc/fastdesk/server.toml
```

The setup script prints a one-click `fastdesk://relay?data=...` import URI that you can paste under **Workspace → Self-Hosted Relay** and share across workspaces.

## Build from Source

<details>
<summary><strong>macOS, Windows, iOS, and Android build instructions</strong></summary>

### Prerequisites

- Rust `1.91+` (`rustup`), Node.js `20+`, CMake `3.20+`, Git
- **macOS** (required for all builds): `brew install openssl@3 opus`
- **Windows** (required for all builds): Visual Studio Build Tools (MSVC x64), OpenSSL Win64 (`OPENSSL_ROOT_DIR`), and Opus via `vcpkg install opus:x64-windows-static-md` (`OPUS_ROOT_DIR`)

### Clone & Build Desktop

```bash
git clone https://github.com/PineappleEater/FastDesk.git
cd FastDesk
bash scripts/setup-deps.sh   # clones third_party/moonlight-common-c recursively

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
cd apps/mobile/rust-core && cargo test --all-targets
```

See [CONTRIBUTING.md](CONTRIBUTING.md) and [apps/mobile/README.md](apps/mobile/README.md) for iOS (`xcodegen`) and Android (`cargo-ndk`) build steps.

</details>

## Acknowledgements

FastDesk builds on open-source work from the streaming and networking communities:

- [moonlight-common-c](https://github.com/moonlight-stream/moonlight-common-c) — Low-latency RTP/ENet/FEC streaming core
- [Apollo](https://github.com/ClassicOldSong/Apollo) & [Sunshine](https://github.com/LizardByte/Sunshine) — High-refresh virtual display & GPU host encoders
- [iroh](https://github.com/n0-computer/iroh) — Direct-first QUIC peer-to-peer networking and NAT traversal
- [Tauri](https://tauri.app) — Lightweight cross-platform shell for the console and overlay UI

## License

FastDesk is free and open-source software licensed under the **GNU General Public License v3.0**. See [LICENSE](LICENSE) for the full verbatim license text and [LICENSE-EXCEPTIONS.md](LICENSE-EXCEPTIONS.md) for the App Store distribution exception covering iOS/iPadOS builds.

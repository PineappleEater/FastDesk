# Contributing to FastDesk

Thank you for your interest in FastDesk. This guide covers the workspace layout, build prerequisites, and pull request workflow.

## Repository Layout

```text
FastDesk/
├── apps/
│   ├── desktop/        # Tauri v2 + React console & transparent stream overlay bar
│   └── mobile/         # Independent Rust FFI core + SwiftUI (iOS) + Jetpack Compose (Android)
├── crates/
│   ├── proto/          # Shared wire types, presets, telemetry, and workspace schema
│   ├── p2p/            # 125-bit key derivation, LAN mDNS, iroh QUIC tunnel, blinded rendezvous
│   ├── transport/      # Peer discovery, link classification, and deduplication
│   ├── input-map/      # 2x2 cross-OS shortcut matrix and mouse mode state machine
│   ├── clipboard/      # Cross-device text & image clipboard synchronization
│   ├── sidecar/        # Background host REST daemon (:27995) for virtual display, privacy, DPI, files
│   ├── moonlight-sys/  # C/CMake FFI bindings to moonlight-common-c
│   ├── moonlight-client/ # HTTPS pairing, server capability negotiation, RTSP launch
│   ├── render-mac/     # Native macOS NSWindow + VideoToolbox -> AVSampleBufferDisplayLayer
│   ├── render-win/     # Native Windows Win32 + Media Foundation D3D11VA -> DXGI SwapChain
│   └── relay-server/   # Optional self-hosted blinded rendezvous + iroh relay binary
├── installers/         # macOS DMG packager, Windows Inno Setup + host bootstrap, server config templates
├── skills/fastdesk-relay-setup/  # One-command SSH deployment script for Linux blind relay
├── scripts/            # Local dependency bootstrap (`setup-deps.sh`) and incremental release helpers
├── probes/             # Standalone hardware encode/decode benchmarks (VideoToolbox, NVENC)
├── web/site/           # Website and documentation (fastdesk.pages.dev)
└── docs/               # Architecture specification and hardware benchmark reports
```

## Prerequisites

- **All desktop platforms**: Rust (`1.91+`, stable), Node.js (`20+`), CMake (`3.20+`), Git.
- **macOS**: Xcode Command Line Tools + Homebrew `openssl@3` and `opus` (required for all macOS builds via `crates/moonlight-sys/build.rs`):
  ```bash
  brew install openssl@3 opus cmake
  ```
- **Windows**: Visual Studio Build Tools (MSVC x64), OpenSSL Win64 (`OPENSSL_ROOT_DIR`), and `opus` via `vcpkg` (`vcpkg install opus:x64-windows-static-md`, exported as `OPUS_ROOT_DIR`).
- **Mobile (`apps/mobile/`)**:
  - **iOS**: Xcode 26+, XcodeGen, and `rustup target add aarch64-apple-ios`.
  - **Android**: Android SDK 35, NDK, JDK 17, Gradle 8.10.2 and `cargo-ndk`. See the [mobile guide](apps/mobile/README.md) for the Rust targets and packaging checks.

## Local Development

1. Clone the repository and fetch the pinned `third_party/moonlight-common-c` revision (`f007641bd148a0d2f3b611178f4f606facb9156b`):
   ```bash
   git clone https://github.com/PineappleEater/FastDesk.git
   cd FastDesk
   bash scripts/setup-deps.sh
   # Or manually pin the verified commit (upstream HEAD removed logMessage and added libexpat):
   # git init third_party/moonlight-common-c && \
   #   git -C third_party/moonlight-common-c remote add origin https://github.com/moonlight-stream/moonlight-common-c.git && \
   #   git -C third_party/moonlight-common-c fetch --depth 1 origin f007641bd148a0d2f3b611178f4f606facb9156b && \
   #   git -C third_party/moonlight-common-c checkout FETCH_HEAD && \
   #   git -C third_party/moonlight-common-c submodule update --init --recursive --depth 1
   ```
   When reusing a shared `third_party/` checkout, replace the setup command with `bash scripts/setup-deps.sh --check`. It checks the revision and submodules without modifying the shared checkout.
2. Build the desktop frontend (or run `npm run dev` during UI work):
   ```bash
   (cd apps/desktop && npm ci && npm run build)
   ```
3. Run workspace and mobile core tests from the repository root:
   ```bash
   cargo test --workspace --exclude fastdesk-render-win  # on macOS
   cargo test --workspace --exclude fastdesk-render-mac  # on Windows
   (cd apps/mobile/rust-core && RUSTFLAGS="-D warnings" cargo test --all-targets)
   ```
4. Check formatting and build release binaries (still from the repository root):
   ```bash
   cargo fmt --check
   cargo build --release -p fastdesk-desktop -p fastdesk-sidecar
   ```

> **Live hardware tests**: Tests marked `#[ignore]` connect to a live remote host and read `FASTDESK_TEST_HOST_IP` from the environment. Never commit personal IP addresses, hostnames, or tokens.

## Pull Request Guidelines

- Keep PRs focused on a single bug fix, feature, or documentation improvement.
- Ensure `cargo test` and `npm run build` pass before opening a PR.
- Attach before/after Light and Dark screenshots for UI changes.
- Keep user-facing text concise and accurate in both English and Chinese where applicable.

Release notes (`docs/release-notes/`) and the changelog are in English. Add a Chinese translation of each new version in `docs/release-notes/zh-CN/`; the app shows it in the update window when the interface is in Chinese. Keep `README.md` and `README.zh-CN.md` in step, and add both languages when you change website text. The website embeds only the MiSans characters it uses, so run `web/site/scripts/subset-fonts.sh <folder with the MiSans OTF files>` after changing its text.

## License

By contributing to FastDesk, you agree that your contributions will be licensed under the **GNU General Public License v3.0** (`LICENSE`).

# Changelog

All notable changes to FastDesk are documented in this file.

## [0.2.6] - 2026-12-07

### Added
- Native mobile live video streaming & real-time ENet input pipeline in `apps/mobile/rust-core` (zero-OpenSSL `moonlight-common-c` C bridge + pure-Rust `PlatformCrypto` shim + pure-Rust `rustls` mTLS Apollo/Sunshine pairing & launcher), wired end-to-end into iOS (`AVSampleBufferDisplayLayer`) and Android (`MediaCodec`) with live HUD telemetry and automated iOS/Android CI compilation checks.
- Physical NIC VPN bypass (`crates/transport/src/net_bypass.rs`), 4 MiB QUIC datagram buffers & non-blocking P2P datagram path, 160/200 Mbps direct presets, and compact monospace telemetry HUD with adjustable opacity.
- Redesigned studio workstation desktop demo on `fastdesk.pages.dev`, refreshed light/dark GitHub visual assets, and full open-source privacy hardening across docs, benchmarks, and UI.

### Fixed
- Eliminated WKWebView `backdrop-filter`/scale button stutter, stuck focus states, and clipped quick cards in desktop UI.

## [0.2.5] - 2026-12-07

### Added
- Multi-route discovery per device (`LAN`, `FastDesk P2P`, `Tailscale`, `Encrypted Relay`) with pre-connect route selection, live in-session hot-switching, and automatic better-route upgrade prompts.
- TOFU TLS certificate pinning (`moonlight_pinned_certs.json`) for direct LAN/Tailscale hosts, exclusive loopback stream-bridge locking, and serverless QR peer pairing on iOS & Android.
- Architecture decision record & upgrade roadmap ([docs/ARCHITECTURE_ROADMAP.md](docs/ARCHITECTURE_ROADMAP.md)).

### Fixed
- Prevented client `TunnelBridge` from shadowing local `127.0.0.1` sidecar/media ports during bidirectional sessions.
- Resolved Windows→macOS white screen (`media_ready` pre-flight check), native window close residue, accurate relay/idle Tailscale link classification, and deterministic Windows synchronous MFT + staging-texture fallback decoding.

## [0.2.4] - 2026-12-07

### Changed
- Replaced the header-level device scan strip with zero-shift in-card latency probing (`probe_device_rtt`), eliminating layout movement when refreshing link metrics.
- Refined desktop, Control Center, and mobile UI copy to concise, platform-native wording.
- Hardened mobile workspace key generation to match desktop's 125-bit Base32 format (`XXXXX-XXXXX-XXXXX-XXXXX-XXXXX`).
- Scrubbed personal fixtures, standardized GPL-3.0 metadata across all Cargo workspace crates, and updated architecture and benchmark documentation.

## [0.2.3] - 2026-12-06

### Added
- Apple-styled full-canvas frosted topology overlay and morphing bottom progress dock during session connection.
- Native 120–160 ms window open, close, borderless fullscreen, and Mini Mode (`520×340`) transitions on macOS and Windows.

## [0.2.2] - 2026-12-06

### Added
- Multi-stage connection telemetry events (`fastdesk-connect-stage`) with real per-step millisecond timings.

## [0.2.1] - 2026-12-06

### Added
- In-app self-updater (`SHA-256` verification, CDN manifest + GitHub Releases fallback, atomic in-place replace and relaunch).
- Windowless Windows `Sidecar` background service (`windows_subsystem = "windows"` + `CREATE_NO_WINDOW`) eliminating console popups.
- Responsive Mini Mode (`520×340`) topbar layout with automatic HUD hide and one-click restore.
- Optimized incremental desktop release build pipeline (`scripts/fast-release.sh`, parallel codegen units, `rust-lld`).

## [0.2.0] - 2026-12-05

### Added
- Cross-platform `iroh` QUIC direct-first P2P transport, encrypted LAN `mDNS` discovery, and optional self-hosted blind relay (`fastdesk-server`).
- Native iOS / iPadOS (SwiftUI + `AVSampleBufferDisplayLayer`) and Android (Jetpack Compose + `MediaCodec`) clients backed by a shared Rust FFI core.
- Windows `Win32` + Media Foundation `D3D11VA` + WASAPI desktop client and Inno Setup installer (`FastDesk-Setup-x64.exe`).
- Bidirectional text/image clipboard sync, file browser transfer, remote Windows DPI control, and SSH port forwarding.

# FastDesk Architecture

FastDesk is structured around a **dual-plane design** that keeps real-time GPU video streaming strictly isolated from UI and control-plane logic.

## 1. Dual-Plane Design

| Plane | Responsibility | Implementation |
| --- | --- | --- |
| **Media Data Plane** | Low-latency 120Hz HEVC/AV1 video, audio, and mouse/keyboard events | `moonlight-common-c` (RTP/ENet/FEC/RFI) over direct LAN/P2P UDP; hardware capture/encode (`NVENC` / `VideoToolbox` via Apollo/Sunshine) → hardware decode (`AVSampleBufferDisplayLayer` on macOS, Media Foundation `D3D11VA` on Windows, `MediaCodec` on Android) directly into a native OS GPU window. Video frames never enter WebView or JS. |
| **Control & Workspace Plane** | Device discovery, pairing, virtual display, privacy screen, DPI, clipboard, file transfer, self-updater | `Tauri v2` + React console & transparent child overlay topbar (`apps/desktop`) communicating with a windowless Rust `Sidecar` HTTP daemon (`crates/sidecar`, `:27995`) over local LAN or `iroh` QUIC BiStreams. |

## 2. Native Rendering & Overlay Shell

- **macOS (`crates/render-mac`)**:
  - Creates a dedicated `NSWindow` hosting an `AVSampleBufferDisplayLayer` fed directly by VideoToolbox decoded `CMSampleBuffer` frames (with a `CAMetalLayer` idle/transition backdrop).
  - Attaches the Tauri `orb` webview window as a transparent borderless `NSWindow` child (`addChildWindow:ordered:NSWindowAbove`) anchored to the top 38 pt chrome (expanding downward only when Control Center is open) so resizing, dragging, fullscreen morphing, and Mini Mode (`520×340`) track with zero frame drops.
- **Windows (`crates/render-win`)**:
  - Dedicated `Win32` window with a Media Foundation `D3D11VA` decoder (`MFVideoFormat_NV12`) presenting into a `DXGI` swapchain (`DXGI_FORMAT_B8G8R8A8_UNORM`) and WASAPI audio playback, with a synchronized transparent child overlay bar.
- **Mobile (`apps/mobile`)**:
  - Shared independent Rust FFI core (`apps/mobile/rust-core`, C ABI for Swift + JNI for Kotlin) paired with SwiftUI + `AVSampleBufferDisplayLayer` (iOS/iPadOS) and Jetpack Compose + `MediaCodec` (Android).

## 3. Transport & Zero-Knowledge Workspace Protocol

### Key Derivation & Domain Separation (`crates/p2p/src/crypto.rs`)

1. Each workspace starts from a locally generated 125-bit Base32 random key (`XXXXX-XXXXX-XXXXX-XXXXX-XXXXX`).
2. `PBKDF2-HMAC-SHA256` (`100,000` iterations, salt `fastdesk-zk-workspace-v1`) stretches the key into a 64-byte master secret.
3. `BLAKE3` derives three domain-separated keys:
   - `namespace_id = hex(blake3::derive_key("fastdesk/v1/namespace", master))` — 64-char blinded discovery bucket ID.
   - `meta_key = blake3::derive_key("fastdesk/v1/meta", master)` — `ChaCha20Poly1305` AEAD key (`[12B nonce || ciphertext+tag]`) encrypting device announcements (`hostname`, OS, `endpoint_id`, `direct_addrs`, ports).
   - `auth_key = blake3::derive_key("fastdesk/v1/tunnel-auth", master)` — `HMAC-SHA256` authentication key.

### Concurrent Route Discovery & Tunnel Framing (`crates/p2p/src/tunnel.rs`)

- **Route Priority**: LAN `mDNS` encrypted beacon → Routed LAN / Campus L3 → `iroh` QUIC P2P direct hole-punching → Encrypted relay fallback.
- **Default Relay Behavior**: By default (`direct_only = false` and `relay_url = ""`), `iroh` uses n0's public STUN/relay signaling (`presets::N0`) for NAT traversal while keeping all QUIC payloads end-to-end encrypted. Enabling **Direct-Only** disables all relays (`RelayMode::Disabled`), or configuring a **Self-Hosted Blind Relay** (`crates/relay-server`, TCP `:3340` relay & `:3341` blinded rendezvous) replaces third-party infrastructure completely.
- **Tunnel ALPN (`fastdesk/tunnel/1`)**:
  - **Stream `#0` (Auth BiStream)**: Client sends `[0xFD, 0x00, 8B BE unix_secs, 32B HMAC-SHA256(auth_key, client_ep || host_ep || floor(unix_secs / 60))]`. Host verifies `Ed25519` allowlist (if enabled) and `±1` minute-bucket clock skew (`≤ 119 s`), returning `[0xFD, 0x01]` on accept or `[0xFD, 0xFF]` on reject.
  - **TCP Proxy BiStream**: `[0xFD, 0x01, port_hi, port_lo]` forwards bidirectional TCP traffic to host loopback ports (`:27995` Sidecar, `:27984/:27989/:28010` media signaling).
  - **UDP Datagrams**: `[channel_id, port_hi, port_lo, ...payload]` (`1 = video`, `2 = control`, `3 = audio`).

## 4. Host Sidecar REST API (`crates/sidecar`, `:27995`)

The windowless background `fastdesk-sidecar` daemon exposes a local HTTP/1.1 Axum REST API authenticated via a per-host 256-bit `trust_token` (`X-FastDesk-Token` header), reached either over trusted LAN or tunneled inside the authenticated `iroh` QUIC connection:

| Endpoint | Method | Purpose |
| --- | --- | --- |
| `/v1/health` | `GET` | Host version, OS, media engine readiness (`Apollo` / `Sunshine`), port |
| `/v1/auto-pair` | `POST` | Zero-browser Moonlight/Apollo PIN pairing relay |
| `/v1/grant-full-perm` | `POST` | Grants desktop launch & input permissions on managed Apollo hosts |
| `/v1/preview` | `GET` | Live desktop thumbnail or system wallpaper fallback |
| `/v1/privacy` | `POST` | Toggles physical display blanking (Apollo virtual display mode) |
| `/v1/display-scale` | `GET` / `POST` | Reads and applies Windows per-monitor DPI scaling (`100%–200%`) |
| `/v1/clipboard` | `GET` / `POST` | Bidirectional text and PNG image clipboard sync with SHA-256 deduplication |
| `/v1/files/list` · `/upload` · `/download` | `GET` / `POST` | Remote directory browsing and file transfer |
| `/v1/system-action` | `POST` | Remote lock, host audio mute, task manager, desktop toggle |

## 5. Workspace Crate Map

- `crates/proto` — Shared data types, stream presets, telemetry, and workspace schema
- `crates/p2p` — Key derivation, encrypted LAN beacon, blinded rendezvous client, `iroh` QUIC tunnel
- `crates/transport` — Peer discovery, link classification, and deduplication
- `crates/input-map` — 2×2 cross-OS shortcut matrix (`Cmd ↔ Ctrl`, terminal `Ctrl` passthrough, local `Cmd+Q/H/Tab` guards)
- `crates/clipboard` — Cross-device clipboard history and deduplicated sync
- `crates/sidecar` — Background host control daemon (`:27995`)
- `crates/moonlight-sys` & `crates/moonlight-client` — `moonlight-common-c` FFI and HTTPS/RTSP session negotiation
- `crates/render-mac` & `crates/render-win` — Platform-native GPU streaming windows
- `crates/relay-server` — Optional self-hosted blinded rendezvous + `iroh` relay server
- `apps/desktop` — Tauri v2 + React console, overlay bar, and SHA-256 in-app updater
- `apps/mobile` — Independent Rust FFI core + SwiftUI (iOS/iPadOS) + Jetpack Compose (Android)

## 6. Host Mode Status & Roadmap

- **Windows Host (Shipped)**: `FastDesk-Setup-x64.exe` automatically installs and configures `Apollo` (SudoVDA virtual display + NVENC/AMF/QSV hardware encoder) alongside `fastdesk-sidecar`.
- **macOS Host (Current vs. Roadmap)**: The macOS `.dmg` ships the full native 120Hz zero-copy **client** plus `fastdesk-sidecar`. Hosting video *from* macOS currently pairs with **Sunshine** (`:47989`). Native `CGVirtualDisplay` + `ScreenCaptureKit` → `VideoToolbox` HEVC 10-bit 4:4:4 hosting has been verified in [probes/probe1-mac-vt444/](../probes/probe1-mac-vt444/) (see [PROBE_RESULTS.md](PROBE_RESULTS.md)) and is planned for direct integration.

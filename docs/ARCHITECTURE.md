# FastDesk Architecture

FastDesk is structured around a **dual-plane design** that keeps real-time GPU video streaming strictly isolated from UI and control-plane logic.

## 1. Dual-Plane Design

| Plane | Responsibility | Implementation |
| --- | --- | --- |
| **Media Data Plane** | Low-latency 120Hz HEVC/H.264 video, Opus audio, and coalesced mouse/keyboard events | **Default (`FastDesk Core`, `fastdesk-core/1`)**: single authenticated `iroh` QUIC connection carrying interleaved-FEC video datagrams, Opus audio, and binary input streams between native hosts (`DXGI → NVENC/MF` on Windows, `ScreenCaptureKit → VideoToolbox` on macOS) and zero-copy native GPU decoders (`AVSampleBufferDisplayLayer` on macOS, `MediaFoundation D3D11VA` on Windows), including independent auxiliary windows for simultaneous multi-monitor viewing. iOS and Android also try Core first. Desktop and mobile clients use `moonlight-common-c` (RTP/ENet/FEC) for Apollo/Sunshine compatibility. Video frames never enter WebView or JS. |
| **Control & Workspace Plane** | Device discovery, pairing, virtual display, privacy screen, DPI, clipboard, file transfer, self-updater | `Tauri v2` + React console & transparent child overlay topbar (`apps/desktop`) communicating with a windowless Rust `Sidecar` HTTP daemon (`crates/sidecar`, `:27995`) over local LAN or `iroh` QUIC BiStreams. |

## 2. Native Rendering & Overlay Shell

- **macOS (`crates/render-mac`)**:
  - Creates a dedicated `NSWindow` hosting an `AVSampleBufferDisplayLayer` fed directly by VideoToolbox decoded `CMSampleBuffer` frames (with a `CAMetalLayer` idle/transition backdrop).
  - Attaches the Tauri `orb` webview window as a transparent borderless `NSWindow` child (`addChildWindow:ordered:NSWindowAbove`) anchored to the top 38 pt chrome (expanding downward only when Control Center is open) so resizing, dragging, fullscreen morphing, and Mini Mode (`520×340`) track with zero frame drops.
- **Windows (`crates/render-win`)**:
  - Dedicated `Win32` window with a Media Foundation `D3D11VA` decoder presenting **true 10-bit 4:4:4 Full-Range (`DXGI_FORMAT_Y410`)** via HLSL BT.709 shaders into a `DXGI` swapchain (`DXGI_FORMAT_B8G8R8A8_UNORM`), with automatic fallback to `P010` / `NV12` on older GPUs, WASAPI audio playback, independent auxiliary windows (`WinAuxStreamHandle`), and a synchronized transparent child overlay bar.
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
- **Desktop relay selection.** The Shenzhen public relay (`http://39.108.69.118:3340`) is enabled by default. Manual mode puts the selected enabled node first. Automatic selection probes candidates and chooses the lowest measured RTT. An empty candidate list or failed automatic probes select `RelayMode::Default` (iroh public relays). `direct_only` takes precedence and sets `RelayMode::Disabled`.
- **Device discovery.** `WorkspaceConfig::effective_rendezvous_url()` uses `http://39.108.69.118:3341` when the configured URL is blank, independently of relay mode. Self-hosting supports separate relay and rendezvous services (`crates/relay-server`, TCP `:3340` and `:3341`, UDP `:3340`). Importing a private relay enables relaying and retains other candidates.
- **Relay over UDP (`crates/udp-relay`).** The same server relays over UDP at the port number of the relay, as a custom `iroh` transport on both devices. Packets go out unchanged and at once. After each burst follow random linear combinations of the last 48 packets over GF(256), as many as the measured loss of that leg calls for, so the relay and the device repair losses without asking again. A round trip that grows shows a full line, and then there is almost no repair traffic. Video uses datagrams with NACK there, as on direct paths. Devices fall back to the relay over TCP, and `path_choice.rs` and the mobile `lines.rs` prefer UDP while it works.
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
| `/v1/exec` · `/v1/exec/{id}` | `POST` / `GET` / `DELETE` | Runs one command as the signed-in user, waits for it or stops it |
| `/v1/system-action` | `POST` | Remote lock, host audio mute, task manager, desktop toggle |

## 5. Workspace Crate Map

- `crates/proto` — Shared data types, stream presets, telemetry, and workspace schema
- `crates/p2p` — Key derivation, encrypted LAN beacon, blinded rendezvous client, `iroh` QUIC tunnel
- `crates/transport` — Peer discovery, link classification, and deduplication
- `crates/input-map` — 2×2 cross-OS shortcut matrix (`Cmd ↔ Ctrl`, terminal `Ctrl` passthrough, local `Cmd+Q/H/Tab` guards)
- `crates/clipboard` — Cross-device clipboard history and deduplicated sync
- `crates/sidecar` — Background host control daemon (`:27995`)
- `crates/moonlight-sys` & `crates/moonlight-client` — `moonlight-common-c` FFI and HTTPS/RTSP session negotiation
- `crates/core-proto` — FastDesk Core v1 single-QUIC framing, interleaved XOR-FEC, jitter-aware ABR, `LocalDecoderCaps` negotiation, and concurrent primary + auxiliary display sessions
- `crates/host-win` & `crates/host-mac` — Native Windows (`DXGI → NVENC/MF`, single-pass packed 24-bit RGB + 3-slot `STAGING` DMA for hybrid Optimus laptops, `SudoVDA` single 120Hz Super Screen + `WDA_EXCLUDEFROMCAPTURE` privacy curtain + `QueryDisplayConfig` per-display ON/OFF toggles + `~0.7 s` Session 0 Win11 unlock) and macOS (`ScreenCaptureKit → VideoToolbox` + `CGGetActiveDisplayList`) host backends
- `crates/render-mac` & `crates/render-win` — Platform-native primary (`MacStreamHandle` / `WinStreamHandle`) and independent auxiliary (`MacAuxStreamHandle` / `WinAuxStreamHandle`) GPU streaming windows
- `crates/relay-server` — Optional self-hosted blinded rendezvous + `iroh` relay server
- `apps/desktop` — Tauri v2 + React console, overlay bar, and SHA-256 in-app updater
- `apps/mobile` — Independent Rust FFI core + SwiftUI (iOS/iPadOS) + Jetpack Compose (Android)

## 6. Host Mode Status

- **Windows Host (`FastDesk Core` + Optional Apollo Fallback)**: `fastdesk-sidecar` runs as a Session 0 service (`FastDeskService`) with a Session 1 capture helper, natively driving `DXGI Desktop Duplication → NVENC / MediaFoundation` (zero-copy `same_gpu` on Super Screen and packed 24-bit RGB + 3-slot `STAGING` DMA on hybrid laptops), `SudoVDA` Super Screen, `<5 ms` `WDA_EXCLUDEFROMCAPTURE` privacy blackout curtain, per-display ON/OFF toggles, multi-monitor Tab/dual-window capture, and `~0.7 s` encrypted lock-screen unlock.
- **macOS Host (`FastDesk Core` In-Process)**: `FastDesk.app` runs `MacCoreBackend` (`ScreenCaptureKit → VideoToolbox` + `CGEventPost`) directly inside the signed app bundle so macOS Screen Recording & Accessibility TCC permissions apply cleanly without external Sunshine installation.

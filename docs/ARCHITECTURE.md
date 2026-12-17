# FastDesk Architecture

FastDesk is structured around a **dual-plane design** that keeps real-time GPU video streaming strictly isolated from UI and control-plane logic.

## 1. Dual-Plane Design

| Plane | Responsibility | Implementation |
| --- | --- | --- |
| **Media Data Plane** | Low-latency 120Hz HEVC/H.264 video, Opus audio, and coalesced mouse/keyboard events | **Default (`FastDesk Core`, `fastdesk-core/1`)**: single authenticated `iroh` QUIC connection carrying interleaved-FEC video datagrams, Opus audio, and binary input streams between native hosts (`DXGI → NVENC/MF` on Windows, `ScreenCaptureKit → VideoToolbox` on macOS) and zero-copy native GPU decoders (`AVSampleBufferDisplayLayer` on macOS, `MediaFoundation D3D11VA` on Windows), including independent auxiliary windows for simultaneous multi-monitor viewing. iOS and Android also try Core first. Desktop and mobile clients use `moonlight-common-c` (RTP/ENet/FEC) for Apollo/Sunshine compatibility. Video frames never enter WebView or JS. |
| **Control & Workspace Plane** | Device discovery, pairing, virtual display, privacy screen, DPI, clipboard, file transfer, self-updater | `Tauri v2` + React console & transparent child overlay topbar (`apps/desktop`) communicating with a windowless Rust `Sidecar` HTTP daemon (`crates/sidecar`, `:27995`) over local LAN or `iroh` QUIC BiStreams. |

### Opt-in return channels

Microphone and gamepad support are disabled by default. Both peers must negotiate the matching capability before the session opens a return channel. The gamepad prototype separates replaceable axis snapshots from reliable button edges, resets slots on timeout or replacement, and confines rumble to the owning session. The user-mode Windows example creates no system device. See [validation evidence](TRACK1_VALIDATION.md).

### Mobile stream controls

Android and iOS use a shared Rust precision pad. Profile negotiation computes geometry before a Core display switch. The authenticated desktop service resolves local windows, hit tests and selections. The native stream surface remains the only video renderer. See the [mobile handoff](TRACK2_HANDOFF.md) for user actions, host preparation and device tests.

An enabled assistant requires an enrolled endpoint, an authenticated primary stream and a bilateral `supports_agent_focus` exchange. Control replies carry bounded normalized focus metadata. An independent priority stream can revoke ongoing work while a display request is pending. The host exposes a local stdio MCP adapter and a credentialed direct-loopback bridge. Mobile never passes assistant commands to the generic HTTP terminal. Confirmation, foreground ownership, timeouts and process supervision remain on the host.

## 2. Native Rendering & Overlay Shell

- **macOS (`crates/render-mac`)**:
  - Creates a dedicated `NSWindow` hosting an `AVSampleBufferDisplayLayer` fed directly by VideoToolbox decoded `CMSampleBuffer` frames (with a `CAMetalLayer` idle/transition backdrop).
  - Attaches the Tauri `orb` webview window as a transparent borderless `NSWindow` child (`addChildWindow:ordered:NSWindowAbove`) anchored to the top 38 pt chrome (expanding downward only when Control Center is open) so resizing, dragging, fullscreen morphing, and Mini Mode (`520×340`) track with zero frame drops.
- **Windows (`crates/render-win`)**:
  - Dedicated `Win32` window with a Media Foundation `D3D11VA` decoder presenting **true 10-bit 4:4:4 Full-Range (`DXGI_FORMAT_Y410`)** via HLSL BT.709 shaders into a `DXGI` swapchain (`DXGI_FORMAT_B8G8R8A8_UNORM`), with automatic fallback to `P010` / `NV12` on older GPUs, WASAPI audio playback, independent auxiliary windows (`WinAuxStreamHandle`), and a synchronized transparent child overlay bar.
- **Linux controller prototype (`crates/render-linux`)**:
  - The Linux Tauri configuration creates a single opaque console. The [native controller](research/results/t1-4/report.md) runs separately, with a winit event loop, one EGL surface per stream window and a GPU toolbar composited onto the same surface. D5 rules out a transparent companion window for Linux.
  - Before a Core connection, the window probes the selected FFmpeg hardware backend, direct DRM PRIME export and EGL import. Missing H.264 capability blocks the session. HEVC, bit depth and chroma are negotiated through the existing Core fields. The player retains decoder surfaces until GPU sampling completes. No decoded image crosses the web bridge.
- **Mobile (`apps/mobile`)**:
  - Shared independent Rust FFI core (`apps/mobile/rust-core`, C ABI for Swift + JNI for Kotlin) paired with SwiftUI + `AVSampleBufferDisplayLayer` (iOS/iPadOS) and Jetpack Compose + `MediaCodec` (Android).

## 3. Transport & Zero-Knowledge Workspace Protocol

### Core v1 extension negotiation

`ClientHello` offers optional features as top-level booleans. On an accepted connection, the host returns only mutually supported extensions in `ServerHello.capabilities`. The client intersects the reply with its own offer on every handshake, including path migration. Missing flags mean `false`. Disabled flags are omitted from the wire.

Windows hosts implement `supports_cursor_sync`. The microphone QA endpoints implement `supports_mic_passthrough` on an explicitly opted-in primary session. The gamepad prototype negotiates `supports_gamepad` only with an enabled backend. A primary stream with an explicitly enrolled assistant can negotiate `supports_agent_focus`. Only `supports_multipath_attach` remains reserved here. Send an extension message or datagram only after its flag has been negotiated on that connection.

After the handshake, readers skip unknown control tags and media datagram kinds. `extension_stats` counts them separately per client session and across authenticated connections on the host. Invalid frame lengths and malformed known control messages still fail the control stream. Desktop and mobile run the same [v1 handshake fixtures](../crates/core-proto/tests/fixtures/core_v1_handshake.json).

### Cursor shape prototype

The ordinary desktop and mobile launchers keep the pointer in the host video. An opt-in Windows primary Core window can request native cursors with `FASTDESK_CURSOR_SYNC=1`, free-absolute input, `CursorTarget::free_absolute_window()` and `CoreClientSession::attach_with_cursor`. Auxiliary windows and relative capture keep video cursors. Switching to relative, read-only or mini mode drops the window receiver and preserves the input-release sequence. Reopen the stream to negotiate again. See the [two-PC procedure](../scripts/windows-validation/README.md).

After an accepted mutual handshake, the host opens a reliable ordered QUIC unidirectional stream starting with `0xFA`. It sends only changed snapshots. The [shared binary codec](../crates/core-proto/src/cursor.rs) defines hidden, standard, custom bitmap and reference records. Bitmap dimensions are capped at 256 by 256. Hotspots, DPI and straight RGBA pixels contribute to the hash. Each connection owns a fresh pair of 64-entry caches. Intermediate changes may be coalesced before encoding.

The first visible shape triggers a five-byte receipt on a separate client-to-host unidirectional stream (`0xFA` and the big-endian sequence). The decoding prototype confirms publication. The native Windows consumer waits for the window thread to prepare the matching cursor handle before sending the same receipt. The host keeps embedding until that receipt matches the current connection. No receipt is sent for an unnegotiated stream. Receiver withdrawal, invalid data and partial-record timeouts stop the extension independently of video and input. The receipt does not synchronize presentation to a particular video frame. Verify transition artifacts on both screens. See the [T1-3 measurements](research/results/t1-3/report.md).

### Key Derivation & Domain Separation (`crates/workspace-kdf`)

The desktop and the independent mobile workspace use the same local KDF crate.
Phase A keeps version 1 as the default for stored and newly created workspaces.
The version is selected **before** discovery using local configuration or a
pairing invitation. It never changes during a transport handshake.

1. Each workspace starts from a locally generated 125-bit Base32 random key (`XXXXX-XXXXX-XXXXX-XXXXX-XXXXX`).
2. `PBKDF2-HMAC-SHA256` (`100,000` iterations, salt `fastdesk-zk-workspace-v1`) stretches the key into a 64-byte master secret.
3. `BLAKE3` derives three domain-separated keys:
   - `namespace_id = hex(blake3::derive_key("fastdesk/v1/namespace", master))` — 64-char blinded discovery bucket ID.
   - `meta_key = blake3::derive_key("fastdesk/v1/meta", master)` — `ChaCha20Poly1305` AEAD key (`[12B nonce || ciphertext+tag]`) encrypting device announcements (`hostname`, OS, `endpoint_id`, `direct_addrs`, ports).
   - `auth_key = blake3::derive_key("fastdesk/v1/tunnel-auth", master)` — `HMAC-SHA256` authentication key.

Explicit version 2 invitations use `v=2` and `kdf_v=2`. The receiver rejects
contradictory or unknown versions. Version 2 uses Argon2id v0x13 with 32 MiB,
three passes, one lane, salt `fastdesk-zk-workspace-v2`, a 64-byte master, and
the corresponding `fastdesk/v2/` domains. The two namespaces remain separate.
The desktop checks local Windows service support before saving a v2 workspace.
See [Track 1 validation](TRACK1_VALIDATION.md) for rollout and device checks.

### Concurrent Route Discovery & Tunnel Framing (`crates/p2p/src/tunnel.rs`)

- **Route Priority**: LAN `mDNS` encrypted beacon → Routed LAN / Campus L3 → `iroh` QUIC P2P direct hole-punching → Encrypted relay fallback.
- **Desktop relay selection.** The Shenzhen public relay (`http://39.108.69.118:3340`) is enabled by default. Manual mode puts the selected enabled node first. Automatic selection probes candidates and chooses the lowest measured RTT. An empty candidate list or failed automatic probes select `RelayMode::Default` (iroh public relays). `direct_only` takes precedence and sets `RelayMode::Disabled`.
- **Device discovery.** `WorkspaceConfig::effective_rendezvous_url()` uses `http://39.108.69.118:3341` when the configured URL is blank, independently of relay mode. Self-hosting supports separate relay and rendezvous services (`crates/relay-server`, TCP `:3340` and `:3341`). Importing a private relay enables relaying and retains other candidates.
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
- `crates/workspace-kdf` — Shared v1 and v2 workspace key derivation, cache and compatibility fixtures
- `crates/p2p` — Key derivation, encrypted LAN beacon, blinded rendezvous client, `iroh` QUIC tunnel
- `crates/transport` — Peer discovery, link classification, and deduplication
- `crates/input-map` — Cross-OS shortcut matrix for Linux, macOS and Windows clients (`Cmd ↔ Ctrl`, terminal `Ctrl` passthrough, local `Cmd+Q/H/Tab` guards)
- `crates/clipboard` — Cross-device clipboard history and deduplicated sync
- `crates/sidecar` — Background host control daemon (`:27995`)
- `crates/moonlight-sys` & `crates/moonlight-client` — `moonlight-common-c` FFI and HTTPS/RTSP session negotiation
- `crates/core-proto` — FastDesk Core v1 single-QUIC framing, interleaved XOR-FEC, jitter-aware ABR, `LocalDecoderCaps` negotiation, and concurrent primary + auxiliary display sessions
- `crates/host-win` & `crates/host-mac` — Native Windows (`DXGI → NVENC/MF`, single-pass packed 24-bit RGB + 3-slot `STAGING` DMA for hybrid Optimus laptops, `SudoVDA` single 120Hz Super Screen + `WDA_EXCLUDEFROMCAPTURE` privacy curtain + `QueryDisplayConfig` per-display ON/OFF toggles + `~0.7 s` Session 0 Win11 unlock) and macOS (`ScreenCaptureKit → VideoToolbox` + `CGGetActiveDisplayList`) host backends
- `crates/render-api` defines `NativeStreamHandle` and `NativeAuxStreamHandle` for window control. Each backend supplies a concrete feeder before the desktop stores its handle as a trait object. Video and audio go directly to native decoders without locking the desktop window slot or crossing the WebView.
- `crates/render-linux` implements the same window, auxiliary handle and feeder traits for the standalone Linux controller prototype. It keeps a bounded compressed queue and independent pressed-key state for each window.
- `crates/render-mac` and `crates/render-win` implement these traits for primary and independent auxiliary GPU streaming windows. The desktop binds platform constructors and OS window addresses in `native_stream.rs`. Each window has its own input queue. A local reset expands to individual releases for that window, and the desktop waits for the input write before switching displays or closing the connection. Delayed close callbacks must match the window instance as well as the display ID.
- `crates/relay-server` — Optional self-hosted blinded rendezvous + `iroh` relay server
- `apps/desktop` — Tauri v2 + React console, overlay bar, and SHA-256 in-app updater
- `apps/mobile` — Independent Rust FFI core + SwiftUI (iOS/iPadOS) + Jetpack Compose (Android)

## 6. Host Mode Status

- **Windows Host (`FastDesk Core` + Optional Apollo Fallback)**: `fastdesk-sidecar` runs as a Session 0 service (`FastDeskService`) with a Session 1 capture helper, natively driving `DXGI Desktop Duplication → NVENC / MediaFoundation` (zero-copy `same_gpu` on Super Screen and packed 24-bit RGB + 3-slot `STAGING` DMA on hybrid laptops), `SudoVDA` Super Screen, `<5 ms` `WDA_EXCLUDEFROMCAPTURE` privacy blackout curtain, per-display ON/OFF toggles, multi-monitor Tab/dual-window capture, and `~0.7 s` encrypted lock-screen unlock.
- **macOS Host (`FastDesk Core` In-Process)**: `FastDesk.app` runs `MacCoreBackend` (`ScreenCaptureKit → VideoToolbox` + `CGEventPost`) directly inside the signed app bundle so macOS Screen Recording & Accessibility TCC permissions apply cleanly without external Sunshine installation.

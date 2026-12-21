# FastDesk Mobile Suite (`apps/mobile/`)

Zero-knowledge encrypted, peer-to-peer QUIC (`iroh 1.6.0`) mobile clients and companion UI simulator for FastDesk, built to match FastDesk Desktop & Server byte-for-byte while staying decoupled from the root Cargo workspace.

See the [native mobile UI guidelines](MOBILE_UI.md) for device cards, stream shortcuts, and visual regression checks.

[Try voice control on iPhone and iPad](ios/VOICE.md) during a remote session.

## Directory Structure

```text
apps/mobile/
├── README.md
├── rust-core/                 # Independent Cargo [workspace] (staticlib, cdylib, rlib)
│   ├── Cargo.toml
│   ├── build.rs               # Compiles moonlight-common-c + ENet + NanoRS (zero OpenSSL)
│   ├── csrc/
│   │   └── ml_bridge.c        # Limelight C callback & LENTRY Annex-B reassembly bridge
│   ├── include/
│   │   └── fastdesk_mobile.h  # C ABI for iOS / Swift & native consumers
│   └── src/
│       ├── lib.rs             # Shared Tokio runtime, TunnelRegistry, full unit & e2e tests
│       ├── crypto.rs          # PBKDF2-HMAC-SHA256 + BLAKE3 + ChaCha20Poly1305 + QR + Tunnel HMAC
│       ├── core_client.rs     # Native Core QUIC video, input and compatibility fallback
│       ├── ml_crypto.rs       # Pure-Rust PlatformCrypto.h shim (AES-GCM 12B/16B IV + CBC + replay)
│       ├── ml_client.rs       # Pure-Rust Apollo/Sunshine Gen7 pairing, rustls mTLS & /launch
│       ├── stream_engine.rs   # Annex-B splitter, HVCC/AVCC + Annex-B output, live ENet input
│       ├── audio_stream.rs    # Session-scoped Opus queue for Core and compatible Moonlight stereo
│       ├── rendezvous.rs      # Blinded Rendezvous HTTP API (/v1/rooms/{ns}/announce|peers)
│       ├── tunnel.rs          # iroh 1.6.0 ALPN + Stream #0 auth + TCP/UDP loopback proxies
│       ├── sidecar.rs         # Sidecar :27995 REST client (preview, clipboard, files, DPI, actions)
│       ├── touch.rs           # TrackpadRelative / DirectTouch / PinchZoomPan / Shortcut translator
│       ├── ffi.rs             # extern "C" exports matching fastdesk_mobile.h
│       └── jni_bridge.rs      # #[cfg(target_os = "android")] JNI exports for com.fastdesk.mobile
├── ios/                       # SwiftUI + AVSampleBufferDisplayLayer iOS 16+ project
│   ├── project.yml            # XcodeGen specification
│   └── FastDeskMobile/
│       ├── Bridging-Header.h
│       ├── Info.plist
│       └── Sources/
├── android/                   # Jetpack Compose + MediaCodec + CameraX/MLKit Android project
│   ├── settings.gradle.kts
│   ├── build.gradle.kts
│   ├── gradle.properties
│   └── app/
└── companion-web/             # Interactive Vite + React iPhone simulator & WebCrypto companion
    ├── package.json
    ├── index.html
    └── src/
```

## Frozen Protocol Contract

- **Workspace KDF**: `PBKDF2-HMAC-SHA256` (`100,000` iterations, salt `fastdesk-zk-workspace-v1`) -> `64-byte` master key.
- **BLAKE3 Domain Separation**:
  - `namespace_id`: lowercase hex of `blake3::derive_key("fastdesk/v1/namespace", &master)` (32 bytes = 64 hex chars).
  - `meta_key`: `blake3::derive_key("fastdesk/v1/meta", &master)` (encrypts `DeviceAnnouncement` JSON using `ChaCha20Poly1305` with `[12B random nonce || ciphertext+tag]`, base64 standard encoded).
  - `auth_key`: `blake3::derive_key("fastdesk/v1/tunnel-auth", &master)` (HMAC-SHA256 over `client_endpoint_id (32B) || host_endpoint_id (32B) || (unix_secs / 60).to_be_bytes() (8B)`, accepting `±1` minute skew).
- **QR Pairing URI**: `fastdesk://join?data=<base64url_nopad_json>` encoding `{"v":1,"passphrase","rendezvous_url","relay_url","invite_code"}`.
- **Blinded Rendezvous HTTP API**:
  - `POST /v1/rooms/{namespace_id}/announce` (`X-Invite-Code` header, JSON `{"device_id","ciphertext_b64","ttl_secs":90}`)
  - `GET /v1/rooms/{namespace_id}/peers` (`X-Invite-Code` header)
- **FastDesk Core**: iOS and Android first try native QUIC streaming with ALPN `fastdesk-core/1`. Compatible hosts can also use the Apollo/Moonlight fallback.
- **Sidecar and compatibility tunnel** (`iroh 1.6.0`):
  - ALPN: `fastdesk/tunnel/1`
  - Stream #0 (BiStream): `[0xFD, 0x00, 8B BE unix_secs, 32B HMAC-SHA256]` -> Host replies `[0xFD, 0x01]` or `[0xFD, 0xFF]`.
  - TCP Proxy BiStream: `[0xFD, 0x01, port_hi, port_lo]` followed by bidirectional TCP stream (`27995` Sidecar, `27984/27989/28010` Apollo).
  - UDP Datagram framing: `[channel_id, port_hi, port_lo, ...payload]` (`1 = video`, `2 = control`, `3 = audio`).

## Build & Verification Commands

Start each section at the repository root. Before the first native build, run `bash scripts/setup-deps.sh` to fetch the pinned Moonlight sources and submodules. If the checkout shares `third_party/` with another worktree, use `bash scripts/setup-deps.sh --check` to verify them in place.

### 1. Rust Core (`rust-core/`)

The mobile core uses Rust for crypto and mTLS. It builds without OpenSSL.

```bash
cd apps/mobile/rust-core
RUSTFLAGS="-D warnings" cargo test --all-targets
cargo build --release
```

### 2. iOS (`ios/`)

Use Xcode 26 or later to build the SwiftUI controls. The deployment target remains iOS 16. XcodeGen links the device archive and the universal simulator archive from `rust-core/target/`. Use a worktree-local target directory for these builds even if the desktop workspace sets `CARGO_TARGET_DIR`.

```bash
# Install Rust iOS targets if needed
rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios

cd apps/mobile/rust-core
cargo build --release --target-dir target --target aarch64-apple-ios
cargo build --release --target-dir target --target aarch64-apple-ios-sim
cargo build --release --target-dir target --target x86_64-apple-ios
# Remove companion .dylib so Xcode always links the static archive libfastdesk_mobile_core.a
rm -f target/*/release/libfastdesk_mobile_core.dylib

# Required for the simulator target in ios/project.yml
mkdir -p target/universal-ios/release
lipo -create \
  target/aarch64-apple-ios-sim/release/libfastdesk_mobile_core.a \
  target/x86_64-apple-ios/release/libfastdesk_mobile_core.a \
  -output target/universal-ios/release/libfastdesk_mobile_core.a

# Generate Xcode project & open
cd ../ios
xcodegen generate
open FastDeskMobile.xcodeproj
```

### 3. Android (`android/`)

Install Android SDK 35, the NDK, JDK 17 and Gradle 8.10.2 on `PATH` (the version used by CI). There is no Gradle wrapper. Build the JNI libraries before assembling the APK. CI covers ARM64 and x86-64. The commands below also include 32-bit ARM.

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk

cd apps/mobile/rust-core
cargo ndk \
  -t arm64-v8a \
  -t armeabi-v7a \
  -t x86_64 \
  -o ../android/app/src/main/jniLibs \
  build --release

cd ../android
gradle assembleDebug

# Expect one entry for each ABI passed to cargo ndk.
unzip -Z1 app/build/outputs/apk/debug/app-debug.apk | grep '/libfastdesk_mobile_core\.so$'
```

See [Android release signing and upgrades](ANDROID_RELEASE.md) for the isolated device test, release configuration and migration from debug builds.

### 4. Mobile Companion Web Simulator (`companion-web/`)

```bash
cd apps/mobile/companion-web
npm ci
npm run build    # Type-check & production bundle verification
npm run dev      # Optional interactive simulator (http://localhost:5178)
```

## Quick-bar input regression check

Run on each native client in portrait and landscape, in both direct-touch and relative
trackpad modes. Use a disposable drawing surface with a click counter and a focused text
field on the remote host. Record the starting counts and focus before opening the bar.

| Action | Expected result |
| --- | --- |
| Tap outside the open bar, then tap the canvas again | The first tap only closes the bar. Focus and counts stay unchanged. The second tap produces one left press and one release. |
| Reopen the bar before each long press, drag across the bar, second-finger contact or system cancellation | No stroke, context menu, keyboard toggle or stuck button. The next gesture works normally. |
| Tap a bar action or swipe along an overflowing bar | The action runs once or the row scrolls. No canvas input reaches the host. |
| On iOS, dismiss with a trackpad scroll or a three-finger tap | No scroll deltas or keyboard toggle from the dismissing gesture, including its final callback. A fresh gesture works. |
| Start a normal drag, then release or cancel it | The remote button is released once. Moving the pointer leaves no further marks. |

Record OS, orientation, mode, commit and remote observations. A local input callback
trace can check event routing but does not establish remote focus or drawing behavior.

## Keyboard, reconnect and audio regression checks

Run `cargo test --manifest-path apps/mobile/rust-core/Cargo.toml --lib` from the
repository root after setting up Moonlight. This includes the touch translator,
session changes, packet validation and a local Core peer. Test playback and
system keyboards on a device as well.

| Scenario | What to check |
| --- | --- |
| Pairing and discovery | Try an invalid QR code, paste a valid code, then refresh twice during discovery. Verify that one scan is in flight and each peer appears once. At 200% font size check a long host name, an offline peer with a wake address and a paused host with terminal, files and clipboard access. |
| Chinese input | Show a remote four-corner target with a central text field. Rotate to landscape, zoom to 1.5× and toggle the keyboard with three fingers. Check the center and four visible corners while composing. Commit one candidate, then press Enter. The remote field receives the candidate once, followed by Enter. |
| Insets and mode changes | Close the keyboard with system Back or the accessory button. Check that the full canvas returns and that touch still agrees with the image. On iPad, compare a floating keyboard with a docked keyboard. Switch input modes during a drag and after holding a modifier. No button or modifier remains down. |
| Recovery | After Core displays video, switch networks or restart the host. Watch for retries after 1, 2 and 4 seconds. Verify that a fresh frame restores control, or that manual retry is available after the third failure. Cancel during backoff, then leave the screen and verify that no further connections start. Initial failures still require manual retry. |
| Audio | Play a short stereo sample over Core, toggle local mute twice, reconnect and exit. Listen for stale audio on resume and confirm that playback stops on exit. Repeat with an Apollo host using standard 48 kHz stereo Opus. Record the negotiated format and host version. |

For recovery tests record the last displayed frame before disconnect, time to
the first new frame and any repeated input. Use a test workspace and omit
passphrases, tokens and clipboard contents from logs.

## Manual clipboard checks

During an active Core session, **Send** writes text to the desktop clipboard.
The app waits for a matching SHA-256 acknowledgement from that session before
reporting success. Sending does not simulate a paste keystroke. The device
list, Moonlight sessions, and older hosts without `supports_clipboard` use
the authenticated Sidecar. **Pull** also uses Sidecar to read the current
desktop clipboard, including content copied before the session began.

| Scenario | Expected result |
| --- | --- |
| Send synthetic text with Chinese characters and an emoji | The desktop receives the full text. An unrelated acknowledgement cannot complete the request. |
| Change the local clipboard, then pull the same remote text again | The app copies the current remote value again. An HTTP or decoding error is shown as an error. |
| Suppress the host acknowledgement | The app preserves the draft. It does not repeat the write over Sidecar. Check the desktop before trying again. |
| Reconnect while a send is pending | A stale generation cannot write into the new session or report success on its behalf. |
| Use a host without Core clipboard support | Each explicit send issues one authenticated Sidecar write. |

Use `gradle testDebugUnitTest` from `apps/mobile/android` to exercise Android
stream ownership when a screen closes during startup or after replacement.

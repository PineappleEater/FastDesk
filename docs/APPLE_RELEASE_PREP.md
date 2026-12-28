# Apple Release Preparation (macOS Notarization, iOS TestFlight & App Store)

This document summarizes the local build/packaging configuration for official Apple Developer distribution and the remaining account/credential steps that must be executed by the maintainer.

---

## 1. Unified FastDesk Core Architecture (No Moonlight Fallback on Mobile)

| Capability | GitHub Open-Source IPA (`default = []`) | TestFlight / App Store Build (`default = []`) | Android APK (`default = []`) |
|---|---|---|---|
| FastDesk Core native QUIC streaming (up to 144 fps, HEVC/H.264, 4:4:4 10-bit, 200 Mbps LAN) | Included | Included | Included |
| FastDesk Core retries, direct/relay fallback, line switching, keepalive & ABR | Included | Included | Included |
| Direct Touch, Trackpad, Full Trackpad, 3-finger Windows/Mac gestures | Included | Included | Included |
| Remote Microphone takeover, File Transfer, Terminal, Clipboard Sync, WoL, Unlock, Virtual/Multi-Display | Included | Included | Included |
| Legacy Moonlight / Apollo fallback (`third_party/moonlight-common-c`) | **Disabled by default** | **Disabled by default** | **Disabled by default** |

Why unified on FastDesk Core:
- All mobile builds (GitHub Releases IPA, TestFlight / App Store `.xcarchive`, Android APK, and mobile CI) now use the exact same `default = []` pure-Core configuration in `apps/mobile/rust-core`, with zero `third_party/moonlight-common-c` cloned, compiled, or linked (verified with `nm -gU` for zero `LiStartConnection` symbols), and zero unused Moonlight crypto crates (`aes`, `aes-gcm`, `pem`, `rcgen`, `rsa`, `rustls`, `tokio-rustls`, `x509-parser` moved to optional `moonlight-fallback`).
- All FastDesk Core native transport behavior (direct/relay route fallback, line switching, retries, reconnects, ABR, compatible-video retry) is preserved unchanged.
- The `moonlight-fallback` feature gate remains recoverable in git (`--features moonlight-fallback`) rather than irreversibly deleting code mid-release.
- **Stage B1 (Done locally — Desktop & Host foundation)**:
  - `crates/p2p` (`WorkspaceP2pRuntime::refresh_local_media_status`), `crates/sidecar` (`core_host_ready` in `/v1/health` and Rendezvous announcements), and `apps/desktop/src-tauri/src/sidecar_client.rs` now report and accept `fastdesk-core` readiness independently of the legacy `:37989` host port, without deleting any still-in-use Host implementation.
  - `apps/desktop/src-tauri` disables legacy Moonlight/Apollo fallback by default (`legacy-moonlight-fallback` feature is opt-in only) while keeping 100% of FastDesk Core retries (`CORE_RETRY`), direct/relay/Tailscale routing, standby relays, and auto-unlock unchanged.
- **Stage B2 & B3 (Follow-up cross-platform PR — requires desktop npm + Windows toolchain)**:
  - B2 (Client UI & native renderers): remove the "Compatibility Mode (Apollo)" UI toggle / `Fallback Pairing Modal` in `apps/desktop/src` (needs `apps/desktop/node_modules` for `tsc`/`vite build`), split macOS Core media/input hooks out of `crates/render-mac/objc/moonlight_engine.m` before dropping `Limelight.h`, and strip `LiStartConnection` / `LiSend*` from Windows-only `crates/render-win` (requires Windows build/test).
  - B3 (Retire legacy `:37989` Host & `moonlight-common-c`): after B1+B2 soak across macOS & Windows, stop spawning `MacHostHandle`/`WinHostHandle` on `:37989`, decouple `host-mac`/`host-win` from `host-proto`/`moonlight-sys`, remove `crates/host-proto`, `crates/moonlight-client`, `crates/moonlight-sys`, and `scripts/setup-deps.sh`, and separately review Windows `SudoVDA` virtual display driver licensing.
- **FastDesk own license**: FastDesk root `LICENSE` is still `GPL-3.0-only` without a Section 7 App Store Distribution Exception; review and adopt a Section 7 exception (or license update) for FastDesk itself before public App Store / TestFlight distribution.

---

## 2. Stage 1 — macOS Developer ID Signing & Apple Notarization

### Local scripts already updated
- `installers/macos/mic-driver/build.sh`: supports `FASTDESK_SKIP_DRIVER_SIGN=1` (used by `build_dmg.sh` so the driver is signed once inside-out with the active keychain and Hardened Runtime).
- `installers/macos/sidecar.entitlements`: adds `com.apple.security.device.audio-input` for `fastdesk-sidecar` under Hardened Runtime.
- `installers/macos/build_dmg.sh`: prefers `Developer ID Application` when auto-discovering identities, signs `FastDeskMicrophone.driver` → `fastdesk-sidecar` → `FastDesk.app` inside-out with `--options runtime --timestamp`, and enforces verification of Hardened Runtime + secure timestamp on all three Mach-O targets.
- `.github/workflows/release.yml`: refuses to submit non-`Developer ID Application` DMGs to Apple notarization, prints `notarytool log` on failure, staples and validates the ticket, and checks `spctl -a -vvv -t open --context context:primary-signature`.

### Remaining maintainer steps (requires Apple Developer account & GitHub Admin)
1. In Apple Developer Portal, create/install a **Developer ID Application** certificate on your Mac and export an encrypted `.p12` backup.
2. In App Store Connect → Users and Access → Integrations → App Store Connect API, generate a Team API Key (`.p8`, Key ID, Issuer ID).
3. Run one local verification build + notarization with your `Developer ID Application` identity, then verify on macOS:
   - `spctl -a -vvv -t exec FastDesk.app` → `accepted` (`source=Notarized Developer ID`)
   - `xcrun stapler validate FastDesk_<ver>_arm64.dmg`
   - Real-machine regression: Screen Recording, Accessibility mouse/keyboard injection, and Remote Microphone (`FastDeskMicrophone.driver`).
4. Update GitHub Repository Secrets (names only — never commit values):
   - `MACOS_CERT_P12_BASE64`, `MACOS_CERT_PASSWORD`, `MACOS_SIGN_IDENTITY` (replace self-signed `"FastDesk Release Signing"` with `"Developer ID Application: ... (<TEAM_ID>)"`)
   - `APPLE_NOTARY_KEY_P8_BASE64`, `APPLE_NOTARY_KEY_ID`, `APPLE_NOTARY_ISSUER_ID`
5. In the release notes for the first notarized version, notify existing macOS users that migrating from the old self-signed certificate requires toggling **Screen Recording** and **Accessibility** off and on once; future notarized updates will retain TCC grants.
6. After publishing the notarized DMG, update `web/site/src/downloads.ts` (lines 26–29) and `web/site/src/homeCopy.ts` (lines 167 & 332) and deploy `web/site`.
7. Optional Homebrew Cask (`PineappleEater/homebrew-tap`, `Casks/fastdesk.rb`):
   ```ruby
   cask "fastdesk" do
     version "0.3.29"
     sha256 "<DMG_SHA256>"
     url "https://github.com/PineappleEater/FastDesk/releases/download/v#{version}/FastDesk_#{version}_arm64.dmg"
     name "FastDesk"
     desc "Open-source, end-to-end encrypted remote desktop"
     homepage "https://fastdesk.pages.dev"
     depends_on macos: ">= :ventura"
     depends_on arch: :arm64
     app "FastDesk.app"
   end
   ```

---

## 3. Stage 2 & 3 — iOS / iPadOS TestFlight & App Store

### Local configuration already updated
- `apps/mobile/ios/project.yml`, `.github/workflows/release.yml`, `apps/mobile/ios/verify_bundle.py`: synced to the registered iOS App ID **`io.github.pineappleater.fastdesk`** (verified in `verify_bundle.py`).
- `apps/mobile/ios/FastDeskMobile/Resources/{en,zh-Hans}.lproj/InfoPlist.strings`: bilingual permission prompts for Camera, Microphone, Local Network, and Photos.
- `apps/mobile/ios/verify_bundle.py`: verifies `CFBundleIdentifier`, `Info.plist` keys (including `NSMicrophoneUsageDescription` and `ITSAppUsesNonExemptEncryption`), `PrivacyInfo.xcprivacy`, and both `en.lproj` / `zh-Hans.lproj` `InfoPlist.strings`.
- `.github/workflows/ci.yml` & `.github/workflows/release.yml`: remove `Clone moonlight-common-c` (`setup-deps.sh`) from all mobile CI & Release jobs (`mobile-rust-core`, `mobile-ios-build`, `mobile-android-build`, `android-apk`, `ios-ipa`), enforce zero `LiStartConnection` symbols on the single unified `libfastdesk_mobile_core.a` shared by GitHub IPA and TestFlight/App Store, align `BUNDLE_ID` to `io.github.pineappleater.fastdesk`, and pin `destination=export` + `signingCertificate=Apple Distribution` in `ExportOptions.plist`.
- `web/site/src/i18n.ts`: updated Privacy Policy date to `2026-12-28` and added Microphone and Photos permission disclosures (ZH + EN). **Deploy `web/site` before submitting to App Store / TestFlight Beta App Review** so `https://fastdesk.pages.dev/privacy` reflects the updated policy.
- `web/site/src/downloads.ts` + `Home.tsx` + `Navbar.tsx` + `home.css`: prepared the direct TestFlight download entry (`IOS_TESTFLIGHT_URL` / `VITE_IOS_TESTFLIGHT_URL`). While empty, the site honestly displays "TestFlight pending / TestFlight 待开放" alongside the working unsigned IPA fallback; once the real `https://testflight.apple.com/join/<code>` link is filled in, Hero, Navbar (on iOS/iPadOS), and Downloads all jump directly to TestFlight while keeping the unsigned IPA link as a secondary option.

### Remaining maintainer steps (requires Apple Developer Portal & App Store Connect)
1. **Registered Team ID, Bundle ID & Extensions (Confirmed)**:
   - **Official Apple Developer Team ID**: `8K2958578F`.
   - **Registered Main iOS/iPadOS App Bundle ID**: `io.github.pineappleater.fastdesk` (`TARGETED_DEVICE_FAMILY: "1,2"`, `SUPPORTS_MACCATALYST: NO`).
   - **Extensions**: **None** (no Widget, Share, Broadcast Upload, Keyboard, or Network Extension targets currently exist).
2. **Capabilities & Entitlements**:
   - Currently no `.entitlements` file is required for initial TestFlight/App Store builds (no App Groups, Keychain Sharing, Push Notifications, Background Modes, Associated Domains, iCloud, or IAP in source).
   - **Optional future entitlement (`com.apple.developer.networking.multicast`)**: `apps/mobile/rust-core/src/lan_mdns.rs` uses raw UDP multicast via `mdns-sd` and `wol.rs` sends raw UDP broadcast Wake-on-LAN packets. On iOS 14+, `NSBonjourServices` alone does not permit raw POSIX multicast/broadcast sockets in App Store builds. Core connectivity (Rendezvous discovery, LAN unicast `direct_addrs`, and relayed WoL) still works without it; apply for Apple's Multicast Networking entitlement in parallel after launching TestFlight if direct offline LAN mDNS/WoL is needed.
3. **Certificates & Profile (for Team `8K2958578F` — Verified Locally)**:
   - **Apple Distribution** certificate (`Apple Distribution: xuange liang (8K2958578F)`) and matching App Store Connect profile **`FastDesk App Store`** (UUID `fd3e4524-ce61-439d-9e6d-d95b8ac5d9c9`, bound to `8K2958578F.io.github.pineappleater.fastdesk`) verified locally via `xcodebuild archive` + `xcodebuild -exportArchive` using the unified Core-only `default = []` build (0 Moonlight symbols, `codesign --verify --deep --strict`, `verify_bundle.py`, and all 4 iOS Swift unit test suites passed).
   - For GitHub Actions CI auto-upload, export an encrypted `.p12` from the Apple Distribution identity and upload Secrets (`IOS_CERT_P12_BASE64`, `IOS_CERT_PASSWORD`, `IOS_PROFILE_BASE64`).
4. **App Store Connect New App Record**:
   - **Primary Language**: `English (U.S.)` (matches `CFBundleDevelopmentRegion = en` and `MobileActionLabel.swift` fallback to English for all non-Chinese locales), plus add `Chinese (Simplified)` localization.
   - **SKU**: `fastdesk-ios` (unique, immutable, platform-clear, version-free, decoupled from Bundle ID prefix changes).
   - Confirm agreements/tax/banking, and set:
     - Privacy Policy URL: `https://fastdesk.pages.dev/privacy` (deploy updated `web/site` first)
     - Support URL: `https://fastdesk.pages.dev` (or GitHub Issues)
     - App Privacy label: **Data Not Collected** / No Tracking (`NSPrivacyTracking = false`)
     - Export Compliance: review encryption exemption (`ITSAppUsesNonExemptEncryption = false`; for publicly available open-source encryption, confirm EAR TSU eligibility / BIS public URL notification as required).
5. **Upload to TestFlight & Enable Public Link (Stage 2)**:
   - Generate an App Store Connect API Key (`.p8`, Key ID, Issuer ID; App Manager or Admin role) and either configure the 6 iOS GitHub Secrets (`IOS_CERT_P12_BASE64`, `IOS_CERT_PASSWORD`, `IOS_PROFILE_BASE64`, `ASC_API_KEY_P8_BASE64`, `ASC_API_KEY_ID`, `ASC_API_ISSUER_ID`) or archive & upload locally with `xcodebuild` + `xcrun altool --upload-app`.
   - After build processing completes in App Store Connect, complete Export Compliance, fill in TestFlight Beta App Information (feedback email, test notes, reviewer notes explaining how to pair with a FastDesk computer), create an **External Testing Group**, and submit for **TestFlight Beta App Review** (typically 24–48h for the first build of a version).
   - Once approved, enable **Public Link** in the external group to obtain the real `https://testflight.apple.com/join/<CODE>` URL, set `IOS_TESTFLIGHT_URL` in `web/site/src/downloads.ts` (or `VITE_IOS_TESTFLIGHT_URL`), and deploy `web/site`.
6. **App Store Review Submission (Stage 3)**:
   - Upload 6.9" iPhone and 13" iPad screenshots plus EN/ZH descriptions.
   - Include clear App Review Notes explaining how to pair with a FastDesk desktop host (and provide a short demo video link or temporary demo host credentials if requested by review).
   - Once approved, switch `web/site/src/downloads.ts` and `README*.md` to the App Store URL (keeping TestFlight as a beta channel if desired).

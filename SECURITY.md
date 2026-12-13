# Security Policy

## Security & Trust Model

FastDesk separates end-to-end cryptographic identity from network transport:

- **Workspace Key Derivation**: A locally generated 125-bit random Base32 key (`XXXXX-XXXXX-XXXXX-XXXXX-XXXXX`) is stretched with `PBKDF2-HMAC-SHA256` (`100,000` iterations) and domain-separated via `BLAKE3` into:
  - `namespace_id`: 64-character blinded discovery identifier (relays and rendezvous servers never see plaintext workspace names);
  - `meta_key`: `ChaCha20Poly1305` AEAD key encrypting all device announcements and endpoints;
  - `auth_key`: `HMAC-SHA256` client-to-host authentication key sent on `iroh` Stream `#0` over `[client_endpoint_id || host_endpoint_id || floor(unix_secs / 60)]`, accepting a `±1` minute-bucket clock skew (`≤ 119 s`).
- **Device Identity**: Each peer maintains a persistent `Ed25519` `iroh` EndpointId used for mutual QUIC TLS identity verification and optional strict allowlisting.
- **Transport & Default Relay Disclosure**: Direct LAN (`mDNS`), routed LAN / campus L3, and `iroh` QUIC P2P are attempted first. By default (`direct_only = false` and no custom relay configured), FastDesk enables its built-in Hong Kong public relay (`https://relay.alex-liang.com`) and blinded rendezvous (`https://rv.alex-liang.com`) for zero-config discovery and encrypted QUIC relay fallback while keeping all QUIC streams end-to-end encrypted; disabling the built-in HK relay falls back to `iroh`'s default relays (`RelayMode::Default`). Enabling **Direct-Only** disables all relays (`RelayMode::Disabled`), or configuring a **Self-Hosted Blind Relay** (`crates/relay-server`) replaces public infrastructure completely.
- **Host Sidecar Boundary (`:27995`)**: The local `fastdesk-sidecar` daemon serves HTTP/1.1 authenticated by a per-host 256-bit `trust_token` (`X-FastDesk-Token`) and is designed to be reached over the encrypted `iroh` tunnel or a trusted LAN. On Windows, the optional host bootstrap task runs with elevated privileges to control virtual displays and system actions; disable host mode if you only need a controller.

## Supported Versions

Security fixes are shipped on the latest release.

| Version | Supported |
| --- | --- |
| Latest release | Yes |
| Older releases | No |

## Out of Scope & Known Limitations

- Gatekeeper / SmartScreen warnings on currently unnotarized macOS `.dmg` or unsigned Windows/iOS builds.
- Local physical access to an unlocked host machine.
- Mobile apps currently persist workspace settings in platform preferences (`UserDefaults` / `SharedPreferences`, with Keychain / `EncryptedSharedPreferences` migration planned), and Android permits cleartext HTTP for local loopback `127.0.0.1` Sidecar proxying.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities (authentication bypass, key leakage, sidecar privilege escalation, or memory safety flaws in native decoders).

Report vulnerabilities privately through [GitHub Security Advisories](https://github.com/PineappleEater/FastDesk/security/advisories/new) with:

1. Affected component (`desktop`, `sidecar`, `p2p`, `relay-server`, `render-mac`, `render-win`, or `mobile`) and version.
2. Reproduction steps or a minimal proof of concept.
3. Estimated impact and any suggested remediation.

We aim to acknowledge reports within 72 hours and coordinate disclosure once a fix is ready.

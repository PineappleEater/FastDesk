# Agent & Multi-Contributor Collaboration Guide

This file defines repository conventions for automated coding agents (Codex, Antigravity, Claude Code, etc.) and human collaborators working on FastDesk in parallel.

## Git & Worktree Isolation

- **Prefer a clean `main` in the primary clone.** Check `git worktree list` and `git status -sb` first. If the primary clone already contains active work, leave it in place and create a worktree from the intended base commit.
- **Use a dedicated Git worktree and branch per task** so concurrent agents never collide on files or `.git/index.lock`:
  - Branch naming: `codex/<topic>`, `agy/<topic>`, or `<contributor>/<topic>`.
  - Never work in another agent's dirty worktree or run destructive Git operations (`reset --hard`, `checkout --`, force-push) on shared branches.
- **Never push directly to `main`.** Open a focused pull request per verifiable issue or feature and wait for CI checks before merging.

## Fresh Worktree Setup

1. Install native Opus before desktop builds (`brew install opus` on macOS, or `vcpkg install opus:x64-windows-static-md` with `OPUS_ROOT_DIR` on Windows). FastDesk uses its unified native FastDesk Core engine across all platforms and no longer needs `third_party/moonlight-common-c`, OpenSSL, or CMake.
2. Keep Cargo build outputs separate. The default `target/` directories already belong to each worktree. If you override `CARGO_TARGET_DIR`, use a distinct path for each checkout and workspace, even for sequential builds. Reusing an output directory can link stale native objects from another branch. The iOS project expects the archives under `apps/mobile/rust-core/target/`.
3. **Verify Git identity**: Ensure `user.name` and `user.email` are configured before committing.

## Verification Checklist Before Opening a PR

Run the checks matching the areas you changed (see [CONTRIBUTING.md](CONTRIBUTING.md) and [.github/workflows/ci.yml](.github/workflows/ci.yml)):

- **Rust workspace**:
  - macOS: `cargo test --workspace --exclude fastdesk-render-win`
  - Windows: `cargo test --workspace --exclude fastdesk-render-mac`
  - Formatting on modified Rust files: `rustfmt --edition 2021 --check <changed-files>` (avoid reformatting unrelated files)
- **Mobile Rust core**: `(cd apps/mobile/rust-core && RUSTFLAGS="-D warnings" cargo test --all-targets)`
- **Desktop frontend**: `(cd apps/desktop && npm ci && npm run build)`
- **Website (`web/site`)**: `(cd web/site && npm ci && npm run build)`
- **Mobile companion simulator (`apps/mobile/companion-web`)**: `(cd apps/mobile/companion-web && npm ci && npm run build)`
- **Android**: Follow the [mobile build steps](apps/mobile/README.md#3-android-android) to build the JNI libraries before `gradle assembleDebug`. Check that the APK includes `libfastdesk_mobile_core.so` for each requested ABI.
- **iOS**: Build the [Rust archives](apps/mobile/README.md#2-ios-ios) before `xcodegen generate` and the unsigned Xcode build on macOS.
- When a PR depends on a fix in another PR, verify the tested commit contains the fix. [Rerunning an older workflow](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs) tests its original commit. Update the dependent branch or test a local merge to validate the combination.

## Security & Hygiene

- Never commit personal IP addresses, hostnames, invite codes, tokens, certificates, `.env*` files, or build caches (`.gradle/`, `app/build/`, `target/`, `node_modules/`, `dist/`).
- After finishing a task or merging a PR, remove temporary `target/` build caches and merged/obsolete `git worktree` directories to keep local disk usage lean.
- Keep line endings normalized via `.gitattributes` (LF for source/docs/shell scripts; CRLF for Windows scripts).

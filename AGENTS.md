# Agent & Multi-Contributor Collaboration Guide

This file defines repository conventions for automated coding agents (Codex, Antigravity, Claude Code, etc.) and human collaborators working on FastDesk in parallel.

## Git & Worktree Isolation

- **Keep the primary clone on a clean `main` branch.** Use it only for `git fetch`/`git pull` and as a shared source for local caches (`third_party/`).
- **Use a dedicated Git worktree and branch per task** so concurrent agents never collide on files or `.git/index.lock`:
  - Branch naming: `codex/<topic>`, `agy/<topic>`, or `<contributor>/<topic>`.
  - Never work in another agent's dirty worktree or run destructive Git operations (`reset --hard`, `checkout --`, force-push) on shared branches.
- **Never push directly to `main`.** Open a focused pull request per verifiable issue or feature and wait for CI checks before merging.

## Fresh Worktree Setup

1. **Pinned `third_party/moonlight-common-c`**: `third_party/` is gitignored. In any new worktree, either run `bash scripts/setup-deps.sh` (which checks out the pinned verified commit) or link/junction `third_party/` from an existing local checkout of this repository. Do not clone upstream `moonlight-common-c` `HEAD` unpinned.
2. **Isolate `CARGO_TARGET_DIR` across concurrent builds**: If multiple agents compile Rust concurrently in different worktrees, set distinct `CARGO_TARGET_DIR` paths per agent/worktree to avoid Cargo build-directory lock contention.
3. **Verify Git identity**: Ensure `user.name` and `user.email` are configured before committing.

## Verification Checklist Before Opening a PR

Run the checks matching the areas you changed (see [CONTRIBUTING.md](CONTRIBUTING.md) and [.github/workflows/ci.yml](.github/workflows/ci.yml)):

- **Rust workspace**:
  - macOS: `cargo test --workspace --exclude fastdesk-render-win`
  - Windows: `cargo test --workspace --exclude fastdesk-render-mac`
  - Formatting on modified Rust files: `rustfmt --check <changed-files>` (avoid reformatting unrelated files)
- **Mobile Rust core**: `(cd apps/mobile/rust-core && RUSTFLAGS="-D warnings" cargo test --all-targets)`
- **Desktop frontend**: `(cd apps/desktop && npm ci && npm run build)`
- **Website (`web/site`)**: `(cd web/site && npm ci && npm run build)`
- **Mobile companion simulator (`apps/mobile/companion-web`)**: `(cd apps/mobile/companion-web && npm ci && npm run build)`
- **Android**: `gradle assembleDebug` inside `apps/mobile/android` (there is no checked-in Gradle wrapper).
- **iOS**: `xcodegen generate` + unsigned `xcodebuild` check (verified on macOS / CI).

## Security & Hygiene

- Never commit personal IP addresses, hostnames, invite codes, tokens, certificates, `.env*` files, or build caches (`.gradle/`, `app/build/`, `target/`, `node_modules/`, `dist/`).
- Keep line endings normalized via `.gitattributes` (LF for source/docs/shell scripts; CRLF for Windows scripts).

#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
source "$HOME/.cargo/env" 2>/dev/null || true
cd "$ROOT/apps/desktop"
npm run build
cd "$ROOT"
cargo build --release -p fastdesk-desktop
exec "$ROOT/target/release/fastdesk-desktop"

#!/usr/bin/env bash
# Fast incremental local build & optional GitHub Release hot-publish (~15-25s on Apple Silicon)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
VER="${1:-$(grep -m1 '^version = "' "$ROOT_DIR/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')}"
PUBLISH="${2:-}"

echo "==> [FastBuild] Building FastDesk v${VER} macOS App & DMG (incremental release cache)..."
cd "$ROOT_DIR"
FASTDESK_VERSION="$VER" bash installers/macos/build_dmg.sh

echo "==> [FastBuild] Updating local /Applications/FastDesk.app..."
pkill -x fastdesk-desktop 2>/dev/null || true
pkill -x fastdesk-sidecar 2>/dev/null || true
sleep 0.25
rm -rf /Applications/FastDesk.app
ditto "$ROOT_DIR/dist-release/FastDesk.app" /Applications/FastDesk.app
xattr -cr /Applications/FastDesk.app

if [ "$PUBLISH" = "--publish" ]; then
  TAG="v${VER}"
  echo "==> [FastBuild] Uploading macOS DMG to GitHub Release ${TAG}..."
  if ! gh release view "$TAG" >/dev/null 2>&1; then
    gh release create "$TAG" --title "FastDesk $TAG" --notes "FastDesk $TAG incremental release"
  fi
  gh release upload "$TAG" \
    "$ROOT_DIR/dist-release/FastDesk-macOS-arm64.dmg" \
    "$ROOT_DIR/dist-release/FastDesk_${VER}_arm64.dmg" \
    --clobber
fi

echo "==> [FastBuild] Done in incremental mode: /Applications/FastDesk.app (v${VER})"

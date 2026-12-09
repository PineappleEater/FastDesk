#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MLC_REPO="https://github.com/moonlight-stream/moonlight-common-c.git"
# Pinned verified revision (upstream HEAD after this commit removed
# CONNECTION_LISTENER_CALLBACKS.logMessage and added a required libexpat dep).
MLC_REV="f007641bd148a0d2f3b611178f4f606facb9156b"
MLC_DIR="$ROOT/third_party/moonlight-common-c"

mkdir -p "$ROOT/third_party"

CURRENT_REV=""
if [ -d "$MLC_DIR/.git" ]; then
  CURRENT_REV="$(git -C "$MLC_DIR" rev-parse HEAD 2>/dev/null || true)"
fi

if [ "$CURRENT_REV" != "$MLC_REV" ]; then
  rm -rf "$MLC_DIR"
  mkdir -p "$MLC_DIR"
  git -C "$MLC_DIR" init -q
  git -C "$MLC_DIR" remote add origin "$MLC_REPO"
  git -C "$MLC_DIR" fetch --depth 1 origin "$MLC_REV"
  git -C "$MLC_DIR" -c advice.detachedHead=false checkout -q FETCH_HEAD
fi

git -C "$MLC_DIR" submodule update --init --recursive --depth 1 \
  || git -C "$MLC_DIR" submodule update --init --recursive

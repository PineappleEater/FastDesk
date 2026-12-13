#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MLC_REPO="https://github.com/moonlight-stream/moonlight-common-c.git"
# Pinned verified revision (upstream HEAD after this commit removed
# CONNECTION_LISTENER_CALLBACKS.logMessage and added a required libexpat dep).
MLC_REV="f007641bd148a0d2f3b611178f4f606facb9156b"
MLC_DIR="$ROOT/third_party/moonlight-common-c"

if [[ $# -gt 1 || ( $# -eq 1 && "$1" != --check ) ]]; then
  echo "Usage: bash scripts/setup-deps.sh [--check]" >&2
  exit 2
fi

CURRENT_REV=""
if [ -e "$MLC_DIR/.git" ]; then
  CURRENT_REV="$(git -C "$MLC_DIR" rev-parse --verify HEAD 2>/dev/null || true)"
fi

if [[ "${1:-}" == --check ]]; then
  if [[ "$CURRENT_REV" != "$MLC_REV" ]]; then
    echo "Expected $MLC_REV at $MLC_DIR, found ${CURRENT_REV:-no checkout}" >&2
    exit 1
  fi
  modules="$(git -C "$MLC_DIR" submodule status --recursive)"
  if grep -q '^[-+U]' <<< "$modules"; then
    echo "Uninitialized, mismatched or conflicted Moonlight submodules:" >&2
    echo "$modules" >&2
    exit 1
  fi
  exit 0
fi

if [ "$CURRENT_REV" != "$MLC_REV" ]; then
  # Other worktrees may share third_party via a junction. Never remove an
  # existing checkout or switch a shared dependency out from under a build.
  if [[ ! -e "$MLC_DIR" || -z "$(ls -A "$MLC_DIR")" ]]; then
    mkdir -p "$MLC_DIR"
    git -C "$MLC_DIR" init -q
    git -C "$MLC_DIR" remote add origin "$MLC_REPO"
  elif [[ -n "$CURRENT_REV" || ! -e "$MLC_DIR/.git" ||
          "$(git -C "$MLC_DIR" config --local --get remote.origin.url)" != "$MLC_REPO" ]]; then
    echo "Preserving existing $MLC_DIR. Use a separate checkout pinned to $MLC_REV." >&2
    exit 1
  fi
  git -C "$MLC_DIR" fetch --depth 1 origin "$MLC_REV"
  git -C "$MLC_DIR" -c advice.detachedHead=false checkout -q FETCH_HEAD
fi

git -C "$MLC_DIR" submodule update --init --recursive --depth 1 \
  || git -C "$MLC_DIR" submodule update --init --recursive

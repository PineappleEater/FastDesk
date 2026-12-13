#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "Usage: bash probes/probe2-mac-displays/run.sh [--build-only | --inspect | --virtual SECONDS]"
  echo "Inspect is read-only. --virtual creates one display for 1–600 seconds."
}

case "${1---inspect}" in
  --help|-h)
    usage
    exit 0
    ;;
  --inspect|--build-only)
    if (( $# > 1 )); then usage >&2; exit 2; fi
    ;;
  --virtual)
    if (( $# != 2 )) || ! [[ "$2" =~ ^[1-9][0-9]{0,2}$ ]] || (( $2 > 600 )); then
      usage >&2
      exit 2
    fi
    ;;
  *)
    usage >&2
    exit 2
    ;;
esac

if [[ "$(uname -s)" != Darwin ]]; then
  echo "This probe requires macOS with a graphical login session." >&2
  exit 3
fi

source_dir="$(cd "$(dirname "$0")" && pwd)"
build_dir="$(mktemp -d "${TMPDIR:-/tmp}/fastdesk-display-probe.XXXXXXXX")"
binary="$build_dir/display-probe"
trap 'rm -f -- "$binary"; rmdir -- "$build_dir"' EXIT

xcrun --sdk macosx clang -std=c11 -fobjc-arc -Wall -Wextra -Werror \
  -framework Foundation -framework CoreGraphics -o "$binary" "$source_dir/display_probe.m"

if [[ "${1:-}" != --build-only ]]; then
  "$binary" "$@"
fi

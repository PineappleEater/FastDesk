#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
native="$here/../../crates/render-mac/objc"
build="$(mktemp -d "${TMPDIR:-/tmp}/fastdesk-fullscreen.XXXXXXXX")"
trap 'rm -f -- "$build/fullscreen"; rmdir -- "$build"' EXIT

xcrun --sdk macosx clang -fobjc-arc -Wno-deprecated-declarations -I"$native" \
    -framework AppKit -framework QuartzCore -framework AVFoundation -framework Metal \
    -framework CoreGraphics -framework CoreVideo -framework CoreMedia \
    "$native/stream_glass.m" "$here/fullscreen.m" -o "$build/fullscreen"
"$build/fullscreen"

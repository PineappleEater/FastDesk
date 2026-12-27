#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
OUT="${1:-$DIR/build/FastDeskMicrophone.driver}"

rm -rf "$OUT"
mkdir -p "$OUT/Contents/MacOS"
cp "$DIR/Info.plist" "$OUT/Contents/Info.plist"

clang -bundle -O2 -Wall -Wextra \
  -mmacosx-version-min=13.0 \
  -framework CoreAudio -framework CoreFoundation \
  "$DIR/FastDeskMicDriver.c" \
  -o "$OUT/Contents/MacOS/FastDeskMicrophone"

codesign --force --sign "${FASTDESK_SIGN_IDENTITY:--}" "$OUT"
echo "Built $OUT"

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

if [ "${FASTDESK_SKIP_DRIVER_SIGN:-0}" != "1" ]; then
  SIGN_ARGS=(codesign --force)
  if [ -n "${FASTDESK_SIGN_KEYCHAIN:-}" ]; then
    SIGN_ARGS+=(--keychain "$FASTDESK_SIGN_KEYCHAIN")
  fi
  if echo "${FASTDESK_SIGN_IDENTITY:-}" | grep -q "Developer ID Application"; then
    SIGN_ARGS+=(--options runtime --timestamp)
  fi
  "${SIGN_ARGS[@]}" --sign "${FASTDESK_SIGN_IDENTITY:--}" --identifier "com.fastdesk.FastDeskMicrophone" "$OUT"
fi
echo "Built $OUT"

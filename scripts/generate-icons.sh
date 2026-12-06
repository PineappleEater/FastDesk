#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_SVG="$ROOT_DIR/assets/logo/fastdesk-app-icon.svg"
MARK_SVG="$ROOT_DIR/assets/logo/fastdesk-mark.svg"
ICONS_DIR="$ROOT_DIR/apps/desktop/src-tauri/icons"
WEB_PUBLIC="$ROOT_DIR/web/site/public"

mkdir -p "$ICONS_DIR" "$WEB_PUBLIC"

TMP_ICONSET="/tmp/FastDeskIcon_$$.iconset"
cleanup() { rm -rf "$TMP_ICONSET"; }
trap cleanup EXIT
mkdir -p "$TMP_ICONSET"

echo "[1/3] Rendering PNG sizes from $APP_SVG..."
rsvg-convert -w 32   -h 32   "$APP_SVG" -o "$ICONS_DIR/32x32.png"
rsvg-convert -w 128  -h 128  "$APP_SVG" -o "$ICONS_DIR/128x128.png"
rsvg-convert -w 256  -h 256  "$APP_SVG" -o "$ICONS_DIR/128x128@2x.png"
rsvg-convert -w 512  -h 512  "$APP_SVG" -o "$ICONS_DIR/icon.png"

echo "[2/3] Generating macOS .icns and Windows multi-res .ico..."
rsvg-convert -w 16   -h 16   "$APP_SVG" -o "$TMP_ICONSET/icon_16x16.png"
rsvg-convert -w 32   -h 32   "$APP_SVG" -o "$TMP_ICONSET/icon_16x16@2x.png"
rsvg-convert -w 32   -h 32   "$APP_SVG" -o "$TMP_ICONSET/icon_32x32.png"
rsvg-convert -w 64   -h 64   "$APP_SVG" -o "$TMP_ICONSET/icon_32x32@2x.png"
rsvg-convert -w 128  -h 128  "$APP_SVG" -o "$TMP_ICONSET/icon_128x128.png"
rsvg-convert -w 256  -h 256  "$APP_SVG" -o "$TMP_ICONSET/icon_128x128@2x.png"
rsvg-convert -w 256  -h 256  "$APP_SVG" -o "$TMP_ICONSET/icon_256x256.png"
rsvg-convert -w 512  -h 512  "$APP_SVG" -o "$TMP_ICONSET/icon_256x256@2x.png"
rsvg-convert -w 512  -h 512  "$APP_SVG" -o "$TMP_ICONSET/icon_512x512.png"
rsvg-convert -w 1024 -h 1024 "$APP_SVG" -o "$TMP_ICONSET/icon_512x512@2x.png"

iconutil -c icns "$TMP_ICONSET" -o "$ICONS_DIR/icon.icns"

/usr/local/bin/python3 - "$TMP_ICONSET" "$ICONS_DIR/icon.ico" << 'PY'
import sys
from PIL import Image
iconset_dir, out_ico = sys.argv[1], sys.argv[2]
base = Image.open(f"{iconset_dir}/icon_256x256.png").convert("RGBA")
sizes = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
base.save(out_ico, format="ICO", sizes=sizes)
print(f"Generated {out_ico}")
PY

echo "[3/3] Updating web/site/public favicons & touch icon..."
cp "$MARK_SVG" "$WEB_PUBLIC/favicon.svg"
cp "$MARK_SVG" "$WEB_PUBLIC/logo-mark.svg"
rsvg-convert -w 180 -h 180 "$APP_SVG" -o "$WEB_PUBLIC/apple-touch-icon.png"

ls -lh "$ICONS_DIR" "$WEB_PUBLIC"

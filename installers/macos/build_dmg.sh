#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
OUT_DIR="$ROOT_DIR/dist-release"
APP_NAME="FastDesk.app"
APP_DIR="$OUT_DIR/$APP_NAME"
DMG_STAGING="$OUT_DIR/dmg-root"
ARCH="$(uname -m)"
VERSION="${FASTDESK_VERSION:-0.3.28}"
DMG_PATH="$OUT_DIR/FastDesk_${VERSION}_${ARCH}.dmg"
EVERGREEN_DMG="$OUT_DIR/FastDesk-macOS-${ARCH}.dmg"

# A local review build can share its release version with the last published DMG.
if [ -n "${FASTDESK_LOCAL_REVISION:-}" ] && ! [[ "$FASTDESK_LOCAL_REVISION" =~ ^[[:xdigit:]]{7,40}$ ]]; then
  echo "FASTDESK_LOCAL_REVISION must be a Git revision (7–40 hex digits)." >&2
  exit 1
fi

echo "[1/5] Building FastDesk frontend assets..."
cd "$ROOT_DIR/apps/desktop"
if [ "${FASTDESK_SKIP_FRONTEND_BUILD:-0}" = "1" ]; then
  if [ ! -f "$ROOT_DIR/apps/desktop/dist/index.html" ]; then
    echo "ERROR: FASTDESK_SKIP_FRONTEND_BUILD=1 set, but apps/desktop/dist/index.html is missing." >&2
    exit 1
  fi
  echo "    Skipping frontend build (reusing existing apps/desktop/dist)."
else
  if [ ! -d node_modules ]; then
    npm ci --prefer-offline >/dev/null 2>&1 || npm install
  fi
  npm run build
fi

echo "[2/5] Building static-linked release binaries (desktop + sidecar, zero Homebrew dylibs)..."
OPENSSL_PREFIX="${OPENSSL_DIR:-$(brew --prefix openssl@3)}"
OPUS_PREFIX="${OPUS_ROOT_DIR:-$(brew --prefix opus)}"
if [ ! -f "$OPENSSL_PREFIX/lib/libcrypto.a" ] || [ ! -f "$OPUS_PREFIX/lib/libopus.a" ]; then
  echo "ERROR: static archives missing (expected libcrypto.a in $OPENSSL_PREFIX/lib and libopus.a in $OPUS_PREFIX/lib)"
  exit 1
fi

cd "$ROOT_DIR"
OPENSSL_STATIC=1 \
OPENSSL_DIR="$OPENSSL_PREFIX" \
OPENSSL_ROOT_DIR="$OPENSSL_PREFIX" \
OPUS_ROOT_DIR="$OPUS_PREFIX" \
cargo build --release -p fastdesk-desktop -p fastdesk-sidecar

BIN_PATH="$ROOT_DIR/target/release/fastdesk-desktop"
SIDECAR_PATH="$ROOT_DIR/target/release/fastdesk-sidecar"
if [ ! -x "$BIN_PATH" ] || [ ! -x "$SIDECAR_PATH" ]; then
  echo "ERROR: release binary missing ($BIN_PATH or $SIDECAR_PATH)"
  exit 1
fi

echo "[3/5] Running zero-Homebrew dynamic library audit (otool -L)..."
for check_bin in "$BIN_PATH" "$SIDECAR_PATH"; do
  echo "--- otool -L $(basename "$check_bin") ---"
  OTOOL_OUT="$(otool -L "$check_bin")"
  echo "$OTOOL_OUT"
  if echo "$OTOOL_OUT" | grep -E '/opt/homebrew|/usr/local/opt|/usr/local/Cellar' >/dev/null; then
    echo "ERROR: $check_bin still references external Homebrew/local dylibs! Refusing to package."
    exit 1
  fi
done

echo "[4/5] Assembling and signing $APP_NAME..."
rm -rf "$APP_DIR" "$DMG_STAGING" "$DMG_PATH"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources" "$DMG_STAGING"

cp "$BIN_PATH" "$APP_DIR/Contents/MacOS/fastdesk-desktop"
cp "$SIDECAR_PATH" "$APP_DIR/Contents/MacOS/fastdesk-sidecar"
cp "$ROOT_DIR/apps/desktop/src-tauri/icons/icon.icns" "$APP_DIR/Contents/Resources/icon.icns"
if [ -f "$ROOT_DIR/installers/macos/mic-driver/build.sh" ]; then
  FASTDESK_SKIP_DRIVER_SIGN=1 bash "$ROOT_DIR/installers/macos/mic-driver/build.sh" "$APP_DIR/Contents/Resources/FastDeskMicrophone.driver"
  cp "$ROOT_DIR/installers/macos/mic-driver/install.sh" "$APP_DIR/Contents/Resources/install-mic-driver.sh"
  chmod +x "$APP_DIR/Contents/Resources/install-mic-driver.sh"
fi
printf 'APPL????' > "$APP_DIR/Contents/PkgInfo"

cat > "$APP_DIR/Contents/Info.plist" << PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>FastDesk</string>
  <key>CFBundleExecutable</key>
  <string>fastdesk-desktop</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundleIdentifier</key>
  <string>com.fastdesk.desktop</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>FastDesk</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSMicrophoneUsageDescription</key>
  <string>FastDesk uses your microphone while you control a remote desktop by voice.</string>
  <key>NSSpeechRecognitionUsageDescription</key>
  <string>FastDesk recognizes voice commands and dictation on this Mac.</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key>
      <string>FastDesk Pairing Link</string>
      <key>CFBundleURLSchemes</key>
      <array>
        <string>fastdesk</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST
if [ -n "${FASTDESK_LOCAL_REVISION:-}" ]; then
  plutil -insert FastDeskLocalRevision -string "$FASTDESK_LOCAL_REVISION" "$APP_DIR/Contents/Info.plist"
fi

if [ -z "${FASTDESK_SIGN_IDENTITY:-}" ] && [ -z "${FASTDESK_SIGN_KEYCHAIN:-}" ] && [ -z "${FASTDESK_SIGN_P12:-}" ]; then
  SIGN_ENV_FILE="${FASTDESK_SIGN_ENV:-$HOME/.config/fastdesk/signing.env}"
  if [ -f "$SIGN_ENV_FILE" ]; then
    # shellcheck disable=SC1090
    source "$SIGN_ENV_FILE"
  fi
fi

SIGN_ID="${FASTDESK_SIGN_IDENTITY:-}"
SIGN_KEYCHAIN="${FASTDESK_SIGN_KEYCHAIN:-}"
TEMP_SIGN_DIR=""
TEMP_SIGN_KC=""
ORIG_KEYCHAINS=()
cleanup_temp_sign_kc() {
  if [ "${#ORIG_KEYCHAINS[@]}" -gt 0 ]; then
    security list-keychains -d user -s "${ORIG_KEYCHAINS[@]}" >/dev/null 2>&1 || true
  fi
  if [ -n "${TEMP_SIGN_KC:-}" ]; then
    security delete-keychain "$TEMP_SIGN_KC" >/dev/null 2>&1 || true
  fi
  if [ -n "${TEMP_SIGN_DIR:-}" ]; then
    rm -rf "$TEMP_SIGN_DIR" >/dev/null 2>&1 || true
  fi
}

if [ -z "$SIGN_KEYCHAIN" ] && [ -n "${FASTDESK_SIGN_P12:-}" ] && [ -f "$FASTDESK_SIGN_P12" ]; then
  P12_PASS="${FASTDESK_SIGN_PASSWORD:-}"
  if [ -z "$P12_PASS" ] && [ -n "${FASTDESK_SIGN_PASS_FILE:-}" ] && [ -f "$FASTDESK_SIGN_PASS_FILE" ]; then
    P12_PASS="$(tr -d '\r\n' < "$FASTDESK_SIGN_PASS_FILE")"
  fi
  TEMP_SIGN_DIR="$(mktemp -d "${TMPDIR:-/tmp}/fastdesk-sign.XXXXXX")"
  chmod 700 "$TEMP_SIGN_DIR"
  TEMP_SIGN_KC="$TEMP_SIGN_DIR/signing.keychain-db"
  TEMP_KC_PASS="$(openssl rand -hex 24)"
  trap cleanup_temp_sign_kc EXIT

  security create-keychain -p "$TEMP_KC_PASS" "$TEMP_SIGN_KC" >/dev/null
  security set-keychain-settings -lut 3600 "$TEMP_SIGN_KC" >/dev/null
  security unlock-keychain -p "$TEMP_KC_PASS" "$TEMP_SIGN_KC" >/dev/null
  security import "$FASTDESK_SIGN_P12" -k "$TEMP_SIGN_KC" -P "$P12_PASS" -T /usr/bin/codesign -T /usr/bin/security >/dev/null
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$TEMP_KC_PASS" "$TEMP_SIGN_KC" >/dev/null
  unset P12_PASS TEMP_KC_PASS

  SIGN_KEYCHAIN="$TEMP_SIGN_KC"
  SIGN_ID="${SIGN_ID:-FastDesk Release Signing}"
fi

if [ -z "$SIGN_ID" ]; then
  SIGN_ID="$(security find-identity -v -p codesigning ${SIGN_KEYCHAIN:+"$SIGN_KEYCHAIN"} 2>/dev/null | sed -n 's/.*"\(Developer ID Application[^"]*\)".*/\1/p' | head -n 1 || true)"
  if [ -z "$SIGN_ID" ]; then
    if security find-identity -p codesigning ${SIGN_KEYCHAIN:+"$SIGN_KEYCHAIN"} 2>/dev/null | grep -q '"FastDesk Release Signing"'; then
      SIGN_ID="FastDesk Release Signing"
    elif security find-identity -p codesigning ${SIGN_KEYCHAIN:+"$SIGN_KEYCHAIN"} 2>/dev/null | grep -q '"FastDesk Local Dev"'; then
      SIGN_ID="FastDesk Local Dev"
    fi
  fi
  if [ -z "$SIGN_ID" ]; then
    SIGN_ID="$(security find-identity -v -p codesigning ${SIGN_KEYCHAIN:+"$SIGN_KEYCHAIN"} 2>/dev/null | sed -n 's/.*"\(Apple Development[^"]*\)".*/\1/p' | head -n 1 || true)"
  fi
fi

SIGN_CMD=(codesign --force)
if [ -n "$SIGN_KEYCHAIN" ]; then
  SIGN_CMD+=(--keychain "$SIGN_KEYCHAIN")
fi

IS_DEV_ID=0
if [ -n "$SIGN_ID" ]; then
  echo "    Signing $APP_NAME inside-out with stable identity: $SIGN_ID"
  if echo "$SIGN_ID" | grep -q "Developer ID Application"; then
    IS_DEV_ID=1
    SIGN_CMD+=(--options runtime --timestamp)
  fi
  if [ -d "$APP_DIR/Contents/Resources/FastDeskMicrophone.driver" ]; then
    "${SIGN_CMD[@]}" --sign "$SIGN_ID" --identifier "com.fastdesk.FastDeskMicrophone" "$APP_DIR/Contents/Resources/FastDeskMicrophone.driver"
  fi
  "${SIGN_CMD[@]}" --sign "$SIGN_ID" --identifier "com.fastdesk.sidecar" \
    --entitlements "$ROOT_DIR/installers/macos/sidecar.entitlements" "$APP_DIR/Contents/MacOS/fastdesk-sidecar"
  "${SIGN_CMD[@]}" --sign "$SIGN_ID" --identifier "com.fastdesk.desktop" \
    --entitlements "$ROOT_DIR/installers/macos/desktop.entitlements" "$APP_DIR"
else
  echo "    Signing $APP_NAME with ad-hoc identity (set FASTDESK_SIGN_IDENTITY or import a Developer ID Application cert for notarized releases)"
  if [ -d "$APP_DIR/Contents/Resources/FastDeskMicrophone.driver" ]; then
    codesign --force --sign - --identifier "com.fastdesk.FastDeskMicrophone" "$APP_DIR/Contents/Resources/FastDeskMicrophone.driver"
  fi
  codesign --force --sign - --identifier "com.fastdesk.sidecar" \
    --entitlements "$ROOT_DIR/installers/macos/sidecar.entitlements" "$APP_DIR/Contents/MacOS/fastdesk-sidecar"
  codesign --force --sign - --identifier "com.fastdesk.desktop" \
    --entitlements "$ROOT_DIR/installers/macos/desktop.entitlements" "$APP_DIR"
fi
codesign --verify --deep --strict --verbose=2 "$APP_DIR"
if [ "$IS_DEV_ID" = "1" ]; then
  for check_target in \
    "$APP_DIR" \
    "$APP_DIR/Contents/MacOS/fastdesk-sidecar" \
    "$APP_DIR/Contents/Resources/FastDeskMicrophone.driver"; do
    [ -e "$check_target" ] || continue
    INFO="$(codesign -dvvv "$check_target" 2>&1)"
    echo "$INFO" | grep -q "flags=.*(runtime)" || {
      echo "ERROR: Hardened Runtime missing on $check_target" >&2
      exit 1
    }
    echo "$INFO" | grep -q "^Timestamp=" || {
      echo "ERROR: Secure timestamp missing on $check_target" >&2
      exit 1
    }
  done
  echo "    Verified Hardened Runtime + secure timestamp on app, sidecar, and audio driver."
fi
codesign -dr - "$APP_DIR" 2>&1 || true

echo "[5/5] Creating compressed DMG installer..."
cp -R "$APP_DIR" "$DMG_STAGING/"
ln -s /Applications "$DMG_STAGING/Applications"
hdiutil create \
  -volname "FastDesk" \
  -srcfolder "$DMG_STAGING" \
  -ov -format UDZO \
  "$DMG_PATH" >/dev/null
rm -rf "$DMG_STAGING"

cp -f "$DMG_PATH" "$EVERGREEN_DMG"
ls -lh "$DMG_PATH" "$EVERGREEN_DMG"
echo "DONE: $DMG_PATH"

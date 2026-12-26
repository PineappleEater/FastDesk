#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
SRC="${1:-$DIR/build/FastDeskMicrophone.driver}"
if [ ! -d "$SRC" ]; then
  bash "$DIR/build.sh" "$SRC"
fi

DEST="/Library/Audio/Plug-Ins/HAL/FastDeskMicrophone.driver"
echo "Installing FastDeskMicrophone.driver to $DEST (requires administrator privileges)..."
sudo rm -rf "$DEST"
sudo cp -R "$SRC" "$DEST"
sudo chown -R root:wheel "$DEST"
sudo killall -9 coreaudiod || true
echo "Installed. 'FastDesk Microphone' is now available in System Settings -> Sound -> Input."

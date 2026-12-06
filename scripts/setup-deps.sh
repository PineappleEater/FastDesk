#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$ROOT/third_party"
if [ ! -d "$ROOT/third_party/moonlight-common-c" ]; then
  git clone --depth 1 --recurse-submodules --shallow-submodules \
    https://github.com/moonlight-stream/moonlight-common-c.git \
    "$ROOT/third_party/moonlight-common-c"
fi

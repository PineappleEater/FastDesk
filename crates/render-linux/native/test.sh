#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
out="$(mktemp -d)"
trap 'rm -f "$out/decoder" "$out/present"; rmdir "$out"' EXIT
flags=(-std=c11 -Wall -Wextra -Werror)
cc "${flags[@]}" decoder_test.c -o "$out/decoder" $(pkg-config --cflags --libs libavcodec libavutil libva libdrm) -ldl
"$out/decoder"
cc "${flags[@]}" present.c present_test.c -o "$out/present" $(pkg-config --cflags --libs egl glesv2 libdrm x11 wayland-egl)
xvfb-run -a env -u WAYLAND_DISPLAY LIBGL_ALWAYS_SOFTWARE=1 "$out/present"

#!/usr/bin/env python3
"""Subset local MiSans OTF fonts into compact webfont assets for FastDesk web/site."""

import glob
import os
import pathlib
import shutil
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC_FILES = sorted(
    glob.glob(str(ROOT / "src" / "**" / "*.ts"), recursive=True)
    + glob.glob(str(ROOT / "src" / "**" / "*.tsx"), recursive=True)
    + [str(ROOT / "index.html")]
)
OUT_DIR = ROOT / "public" / "fonts"
OUT_DIR.mkdir(parents=True, exist_ok=True)

PYFTSUBSET = os.environ.get("PYFTSUBSET", shutil.which("pyftsubset") or "pyftsubset")
SRC_FONTS = {
    "MiSans-Regular": os.path.expanduser("~/Library/Fonts/MiSans-Regular.otf"),
    "MiSans-Medium": os.path.expanduser("~/Library/Fonts/MiSans-Medium.otf"),
    "MiSans-Semibold": os.path.expanduser("~/Library/Fonts/MiSans-Semibold.otf"),
    "MiSans-Bold": os.path.expanduser("~/Library/Fonts/MiSans-Bold.otf"),
}

chars = set(
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
    " !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"
    "，。、：；！？（）【】《》「」『』—…·×÷±°•→←↔⌘"
)
for path in SRC_FILES:
    with open(path, "r", encoding="utf-8") as fh:
        chars.update(fh.read())

text_file = ROOT / "scripts" / ".subset-chars.txt"
text_file.write_text("".join(sorted(chars)), encoding="utf-8")

try:
    print(f"Collected {len(chars)} unique characters across {len(SRC_FILES)} source files.")
    for name, src in SRC_FONTS.items():
        out_path = OUT_DIR / f"{name}.woff"
        subprocess.check_call(
            [
                PYFTSUBSET,
                src,
                f"--text-file={text_file}",
                "--flavor=woff",
                "--layout-features=kern,liga,calt",
                f"--output-file={out_path}",
            ]
        )
        kb = out_path.stat().st_size / 1024.0
        print(f"  {out_path.name}: {kb:.1f} KB")
finally:
    if text_file.exists():
        text_file.unlink()

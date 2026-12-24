#!/bin/sh
# Cut the MiSans fonts down to the characters this site uses.
# Usage: scripts/subset-fonts.sh <folder with MiSans-*.otf>   (needs: pip install fonttools brotli)
set -e
cd "$(dirname "$0")/.."
text=$(mktemp)
cat index.html $(find src -name '*.ts' -o -name '*.tsx') > "$text"
for weight in Regular Medium Semibold; do
  pyftsubset "$1/MiSans-$weight.otf" --text-file="$text" --unicodes="U+0020-007E,U+00A0-00FF,U+2010-2026,U+2190-2193,U+2318,U+3000-3011,U+FF01-FF1F" \
    --layout-features='*' --flavor=woff2 --output-file="public/fonts/MiSans-$weight.woff2"
done
rm "$text"
# Browsers keep fonts for a day, so the address changes with the content.
for file in public/fonts/*.woff2; do
  name=$(basename "$file")
  hash=$(shasum -a 256 "$file" | cut -c1-8)
  perl -pi -e "s{/fonts/\Q$name\E(\?v=\w+)?}{/fonts/$name?v=$hash}g" src/styles.css index.html
done

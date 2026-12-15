#!/usr/bin/env bash
# Assembles the website into a folder (default _site): the pages, the app icon and the screenshots.
#   bash pages/build.sh [out-dir]     then open <out-dir>/index.html, or serve it.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-_site}"
rm -rf "$out"
mkdir -p "$out/assets/screens"
cp "$root"/pages/index.html "$root"/pages/style.css "$root"/pages/app.js "$out/"
touch "$out/.nojekyll"
cp "$root/assets/brand/app-icon.svg" "$root/assets/brand/png/app-icon-256.png" "$out/assets/"
for f in details-window download-file-dialog video-dialog scheduler; do
  cp "$root/docs/screenshots/$f.png" "$out/assets/screens/"
done
echo "site in $out"

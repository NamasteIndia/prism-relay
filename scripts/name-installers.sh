#!/usr/bin/env bash
# Names the finished installers after the app: Prism_1.3.18_x64-setup.exe becomes
# Prism-Relay_1.3.18_x64-setup.exe, together with its update signature (.sig).
#   bash scripts/name-installers.sh target/<triple>/release/bundle
# Tauri names them after productName, which stays "Prism": the install folder, the registry keys and
# the package names that updates look for come from it.
set -euo pipefail
found=
while IFS= read -r -d '' file; do
  name=$(basename "$file")
  mv "$file" "$(dirname "$file")/Prism-Relay${name#Prism}"
  echo "Prism-Relay${name#Prism}"
  found=1
done < <(find "$1" -mindepth 2 -maxdepth 2 -type f \( -name 'Prism_*' -o -name 'Prism-[0-9]*' \) -print0)
[ -n "$found" ] || { echo "no installers to name in $1" >&2; exit 1; }

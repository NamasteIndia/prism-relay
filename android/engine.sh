#!/usr/bin/env bash
# Puts V2Ray's engine (Xray, MPL 2.0) where Gradle takes libraries from, for both kinds of processor. Android only lets an
# app run programs that came with it as a library. The same version as ENGINE_VERSION in crates/prism-core/src/v2ray.rs.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(grep -oP 'ENGINE_VERSION: &str = "\K[^"]+' crates/prism-core/src/v2ray.rs)
work=$(mktemp -d)
fetch() { # <name of the file> <its SHA-256> <where it goes>
  curl -fsSL -o "$work/x.zip" "https://github.com/XTLS/Xray-core/releases/download/v$version/$1"
  echo "$2  $work/x.zip" | sha256sum -c
  unzip -qo "$work/x.zip" xray -d "$work"
  mkdir -p "$(dirname "$3")"
  mv "$work/xray" "$3"
  ls -l "$3"
}
libs=android/app/src/main/jniLibs
fetch Xray-android-arm64-v8a.zip ba5dd0993cb79f43f061cdc786d1b01bd7476782696d787b4e43388daf129373 $libs/arm64-v8a/libxray.so
fetch Xray-android-amd64.zip f64de50be70dbb916ffc1f780e1e69f633026be41939856c6e06039c8bc1d9c3 $libs/x86_64/libxray.so
# A server for the emulators to connect to.
if [ -n "${CI:-}" ]; then fetch Xray-linux-64.zip 70d9c5eaee8950b117c1a00ee118ae1e65d3bfd4217c7447a4b37b0cb9d7d34e ./xray; fi
rm -r "$work"

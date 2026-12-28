# Building Prism Relay (Windows)

Prism Relay is built for Windows only. The original project's notes for a Mac are in
[`docs/BUILD_MACOS.md`](docs/BUILD_MACOS.md); nothing here builds or tests that.

## Prerequisites

| Tool | Version | Notes |
|---|---|---|
| Rust | stable ≥ 1.88 (tested 1.99) | `rustup default stable` |
| Node.js | 24 LTS (npm 11) | builds the UI and the extension |
| Windows | Visual Studio 2022 Build Tools with "Desktop development with C++", Windows 10/11 SDK | WebView2 runtime is preinstalled on Windows 10/11 |
| Optional | `ffmpeg` on PATH | otherwise Prism Relay downloads a verified build on first video download |

## One-time setup

```bash
git clone <repo> prism && cd prism
npm ci --prefix app
npm ci --prefix extension
```

## Development

```bash
# Terminal 1 – everything (sidecar + Vite + Tauri with hot reload)
cd app
npm run tauri:dev
```

The UI also runs in a normal browser with a built-in demo backend (`npm run dev` in `app/`,
then open http://localhost:1420) — handy for UI work without compiling Rust.

## Tests

```bash
cargo test --workspace --exclude prism-app        # engine, core, video, torrent, native host
cargo clippy --workspace --all-targets -- -D warnings
npm test --prefix app && npm run typecheck --prefix app
npm test --prefix extension && npm run typecheck --prefix extension
npm run e2e --prefix extension                    # browser ↔ native host ↔ app (Playwright)
```

## Release builds

```bash
npm run build --prefix extension      # extension/build/{chromium,firefox} + zips
cd app
npm run tauri:build                   # builds the native host sidecar, the UI and all bundles
```

Outputs (in `target/release/bundle/`):

| Platform | Artifacts |
|---|---|
| Windows | `nsis/Prism-Relay_<ver>_x64-setup.exe`, `msi/Prism-Relay_<ver>_x64_en-US.msi` |

Windows portable zip (after `tauri:build`):

```powershell
./scripts/make-portable.ps1          # -> packaging/out/Prism-Relay-<ver>-windows-x64-portable.zip
```

Building only some bundles: `npx tauri build --bundles nsis` (or `msi`).

## What the installers do

* **NSIS / MSI (Windows):** install per user (NSIS) or per machine (MSI), add Start-menu
  entries and an uninstaller, associate `.torrent` files, register the `magnet:` handler,
  and run `prism-native-host register` so Chrome, Edge, Brave, Opera, Vivaldi, Chromium
  and Firefox can reach the app. Uninstalling removes the registrations.
* **Autostart** is a setting (on by default) handled by the app itself.

## Continuous integration

`.github/workflows/ci.yml` runs tests, clippy and type checks on Windows.
`.github/workflows/release.yml` builds the installers (Windows x64) on a tag push and attaches
them to the release.

## Browser extension

See [`extension/README.md`](extension/README.md). In short: load
`extension/build/chromium` unpacked in Chromium-based browsers (Developer mode), and
`extension/build/firefox/manifest.json` as a temporary add-on in Firefox (or sign the
generated zip on addons.mozilla.org as an unlisted add-on for a permanent install).

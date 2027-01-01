# Notes for Claude: the NamasteIndia fork of Prism

This is a fork of FortoGraphy/prism-download-manager. In-app updates come from this fork's
releases (`app/src-tauri/tauri.conf.json` → `plugins.updater`), signed with the fork's own key
(the `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` secrets).

## Windows only

This edition is built, tested and released for Windows only (since 1.3.19). The Linux code, packages
and CI jobs are gone: don't bring them back when merging from upstream. Upstream's macOS code is still
there (`cfg(target_os = "macos")`, `cfg(not(windows))`) but nothing builds or tests it.

The one exception is the Android app (`android/README.md`), a separate program around the same engine:
`crates/prism-android` (the list, called from Kotlin in JSON) and `android/` (the app). `prism-engine` therefore has to
keep building for Android. Downloads there run only between `run` and `hold`, called by the job or service that Android
lets work in the background. `android.yml` builds the APK and uses it on emulators through adb (`android/e2e/run.py`);
never turn that into an instrumented test, which would keep the app alive and hide what is tested.

Its browser (`Browser.kt`, `Shield.kt`) is GeckoView with an extension of ours (`assets/shield`) that asks `crates/prism-android/src/shield.rs` about every
request; the filter lists are downloaded, never bundled (their licence). Cookies given to a download stay out of `Core::state` and the log. Keep the line
that pages don't go through the relay. GeckoView runs pages in processes of their own, where `App.kt` must do nothing. The engine's version
is in `android/gradle/libs.versions.toml`, alone: Dependabot raises it, `android.yml` tests it, and `android-engine.yml` leaves a draft release (tag
`android-v…`, always a pre-release, or the Windows app would look for its update there), which the owner publishes. So keep `android/` and the
crates it uses on `main` fit for release. The app's own version is `number` in `android/app/build.gradle.kts`, apart from the Windows app's; raise it with every
release that changes the app. It updates itself (`Update.kt`) from the newest `Prism-Relay_<number>_android.apk` in the releases.

The APK is signed with the owner's key from the `ANDROID_*` secrets (test builds without them with a cached one; releases refuse); keep
`useLegacyPackaging`, or APKs signed again by hand stop installing. Xray's version and checksums for Android are in `android/engine.sh`: raise them with
`ENGINE_VERSION`. Torrents, night downloads and the whole device: `torrents.rs`, `Night.kt`, `device.rs` and `Device.kt`. "Pair a phone" in the Windows
app's Settings › Proxy shows `pairingLink` (`app/src/lib/relay.ts`), which `Pairing.kt` reads: change both together; it holds the key, so it is
never a link that other apps or pages can open.

## Fork additions

- Cloudflare Worker relay for downloads, and torrents through it (beta): `crates/prism-engine/src/http/relay.rs`,
  `crates/prism-engine/src/tunnel.rs`, Worker in `relay/cloudflare-worker.js`, guide in `relay/README.md`.
  The Worker reports where redirects ended (`x-relay-final-url`) so segments skip one-time links; after
  `RELAY_STRIKES` relayed failures (at probe, one if it won't pass by itself) a download goes direct for
  that run (`DownloadEvent::RelayBypassed`, saved as `relayBypassed` in the item's request). Exclusions: `proxy.relayExclude`, the progress window's
  "Skip relay" (`ItemPatch.direct`, restarts a running job).
- The Worker follows redirects itself (`follow`), dropping cookies and logins when the site changes;
  never go back to `redirect: "follow"`. Its tests: `node --test relay/cloudflare-worker.test.mjs`.
- Strict relay (`proxy.relayStrict`, `RelayConfig::strict`): the engine never falls back to a direct
  connection, and `jobs::strict_refusal` stops the kinds the Worker can't carry. "Skip relay",
  excluded sites and local addresses still connect directly; torrents have their own switch.
- Torrents can be turned off (`connection.torrentsEnabled`): `torrent_engine()` refuses, startup skips the
  session, and turning it off pauses torrents and shuts the session down (`stop_torrents`). While off,
  `.torrent` links are ordinary downloads (`torrent_link_as_file`), unstarted torrents in the list save
  their `.torrent` file (`save_as_torrent_file`), and magnets fail with `MAGNET_WHILE_OFF`; never
  resolve a magnet through peers then.
- Connection log: lines starting `connection:` for every automatic connection (updates.rs, the tools'
  `log_connection`, the torrent session, each download's `ServerInfo::describe`). Keep new automatic
  network calls logged the same way.
- Captured downloads: Chromium stops holding a download 15 s after `onDeterminingFilename`, so the
  extension pauses it and stops waiting at 14 s (`CAPTURE_TIMEOUT_MS`); the app declines past the
  message's `deadline` (`browser_deadline`, sooner for extensions up to 1.3.1). Bump the version in
  `extension/package.json` (and its lock) with the app's at every release: an unpacked extension older
  than the app is reported as outdated. The stores carry
  upstream's extension: extension fixes reach only those who load the bundled one, so Settings ›
  Browser integration, the first start and What's new guide to its folder and warn about the Chrome
  Web Store's copy (`isStoreCopy`). Only Firefox still uses its store (it drops loaded add-ons).
- The browser loads the bundled extension from a copy in `%APPDATA%\Prism\extension` (`paths::extension_dir`,
  the portable copy too), refreshed file by file at each start (`integration.rs`, `sync_dir`): browsers drop
  an unpacked extension whose folder is missing, or whose ID changed, when they start. Never point them
  at the install folder again, and don't change `extension/keys`. An entry from before 1.3.18 (the old ID) on
  the same folder makes Chromium drop both at every start.
- Chromium goes on running an unpacked extension's old background script after its files changed, also after
  a restart or loading it again; only a reload replaces it. `extension/src/shared/refresh.ts` compares the version
  built into each script (`__VERSION__`) with the folder's manifest and reloads, once per version.
- Capture like Motrix's extension: `capture.allTypes` (`captureAll`: every file but web pages) and
  `capture.magnetLinks` (`captureMagnets`, sent as false while torrents are off; the click is caught
  in `extension/src/content/magnet.ts`). For a captured download, `refused` in `manager/capture.rs`
  leaves links that work only once (404/410, or a web page instead of the file) to the browser.
- Extension popup: IPC messages `downloads` (`popup_downloads`, one `tab` with counts and speeds; no addresses
  or folders) and `control` (pause, resume, `reveal` through `CoreEvent::RevealItem`, `remove` from the list
  only), polled each second while it is open; an app without them answers `bad_request`, one before 1.3.23
  knows no tabs (`forTab`). The Sniffer's pictures are read from the page when the popup opens
  (`imagesInPage`), never by watching requests: they'd crowd out the streams and the badge.
  The popup's and settings page's theme is in `localStorage` (`shared/theme.ts`); `ui.css` holds the
  dark values twice, change both.
- Toolbar icon (`extension/src/background/activity.ts`, `badge.ts`): the IPC message `activity` with
  `wait` is held by the app until a download starts (50 s at most; the host waits 60 s), then asked every
  2 s. It counts the running downloads (green) and the torrents uploading at that moment (red), in turns when
  there are both; the percentage is in the tooltip. Its badge replaces the tabs' media counts while something downloads. While the app is closed it asks
  every 5 s; never let one failed answer end the loop. `extension/e2e/installed-app.mjs` checks icon and popup
  with the installed app in `fork-build.yml`.
- Sharing torrents (`manager/sharing.rs`): finished ones up to `connection.torrentSeedRatio` /
  `torrentSeedMinutes` (`torrentSeeding`, off by default) and created ones (`crates/prism-torrent/src/create.rs`, window
  `maketorrent`) until stopped. Since 1.5.0 they go on after a restart (table `shares`, `load_shares` before the
  session starts): only while their files are still there, or librqbit would create them again (#82). Whatever moves
  or deletes the files must stop the share first. `torrentSeeding` missing means "ratio above 0" (before 1.5.0);
  with it on, ratio 0 is no limit. `seededBytes` in the settings table is the total uploaded. Settings › Torrents
  (`TorrentsSection.tsx`) holds all of it.
- Tracker lists (`manager/trackers.rs`, `connection.trackerListsEnabled`, off by default): read daily,
  each tracker probed, kept in `trackers.json`; never added to private torrents or used while torrents are off.
- Automatic slowdown (`autolimit.rs`, `manager/limits.rs`): every change of the global limit goes
  through `push_speed_limit`, which takes the lowest of the user's limit and the automatic one.
- `prism-relay://add?url=…` (`link_to_add` in the shell's `main.rs`) only prefills the Add window; it must
  never start a download by itself. Registered by both installers, not by the portable copy.
- Relay regions (since 1.6.0): a Worker's region is fixed when it is deployed, so each is a copy of it
  (`relay/wrangler.toml`, one environment per entry of `REGIONS` in `app/src/lib/relay.ts`). `proxy.relayRegions` holds their
  addresses, `proxy.relayRegion` the one in use; always take the address from `Proxy::relay_address` /
  `relayAddress`, never from `relayUrl`. `TcpTunnel::switch` moves running torrents over. What sites and
  peers see is asked from ipinfo.io, through the Worker's fetch and its tunnel (checkip.amazonaws.com seems to believe
  Cloudflare's headers and names one address for every Worker). Measured from a Singapore VPN with a Tokyo copy: ipinfo.io and the tunnel see
  Japan, sites behind Cloudflare still see the country the user reaches Cloudflare from.
  Since 1.8.0 `relay_region_pings` asks every region in the list while Settings › Proxy shows it, and `regionsToAsk` finds
  copies by name in the account of one that is known. Test a new region with a real Worker before adding it: Cloudflare runs
  some elsewhere (Dubai in Mumbai, Vienna in Bratislava), and a cloud region it doesn't know near the user.
- Relay status (`manager/relay.rs`, since 1.4.0): the Worker is asked with its key but no link, which every
  version of it answers; only while something asks (`relay_status`, or `relay` in the popup's `downloads`
  answer), at most every 10 s. Without an answer in time it is `busy`, not unreachable, while downloads or the torrent
  tunnel get bytes from it (`relay_heard` in the engine's `heard.rs`). `relayUse` (`app/src/lib/relay.ts`) says per download whether the relay carries it, for
  torrents from `request.torrentRoute`, which each run sets from how the session was started. Shown by `app/src/components/Relay.tsx` and the popup's `#relay`.
- V2Ray (`v2ray.rs` links and Xray configuration, `manager/v2ray.rs` runs it, `browser_proxy.rs`, Settings › V2Ray, since
  1.7.0): Xray is downloaded into `tools/xray-<version>` when first turned on, never bundled. `ENGINE_VERSION` is pinned because
  Xray drops settings in ordinary releases (`vnext` in 26.x): after changing it, run `real_engine` (ignored by default; `ci.yml`
  runs it). It listens on `v2ray.port`; `jobs::proxy_config` is V2Ray while it carries files, `own_proxy` the proxy from
  Settings. Never fall back to a direct connection when it fails. The browser gets a PAC script the app serves, not a fixed
  proxy, so that a crash can't leave it without internet. Server links hold passwords: keep them out of logs and diagnostics.
- WireGuard servers (since 1.11.0) are a kind of V2Ray server: `v2ray.rs` turns a pasted configuration into a `wireguard://` link. A key is
  good for one connection, so with the whole device `device` leads to the engine's own port by SOCKS5 instead of being a second copy; never
  give the engine two outbounds with the same key. The app looks up the server's host itself (`wireguard_host`): the engine picks one of its addresses at
  random, also an unreachable IPv6 one, and with the whole device it would ask through the tunnel itself.
- Cloudflare WARP (`manager/warp.rs`, "Get WARP" in Settings › V2Ray): registers a device through the interface of Cloudflare's app, which isn't
  public, only after the user agreed, and reuses the one in the list. It asks by our own name: never imitate Cloudflare's app (headers, TLS
  fingerprint) to get past a refusal. Keep the notice. `warp_for_real` tries it on a runner: run CI by hand with "Try Cloudflare WARP", sparingly, as
  each run is a new device.
- V2Ray for the whole device (`v2ray.tunnel`, `manager/tunnel.rs`): Xray's own `tun` inbound with Wintun, run by a second copy of
  the app as administrator (`--v2ray-tunnel <pipe>`, one UAC prompt per start of the app or switch). The helper checks the
  engine's files against `v2ray::TUNNEL_FILES`: update them with `ENGINE_VERSION`, `real_engine` prints them. Never retry by itself
  what would show the prompt again, and give the helper nothing it would run or write unchecked. Prism Relay's own connections stay
  outside (the `process` rule), so its switches keep their meaning. `real_tunnel` in `ci.yml` tries it on the runner.
- Whole device from Settings › Proxy (`proxy.tunnel`: `proxy` or `relay`, since 1.9.0) uses V2Ray's engine, runner, helper and local port, only
  while V2Ray is off (`proxy_tunnel` in `manager/v2ray.rs`; `Way` in its status says which). The relay is a SOCKS5 server of the app
  (`start_tcp_tunnel_at`) that the engine leads to; its host is looked up before the tunnel starts, as Windows' lookups then go through it.
  Workers can't connect to `CLOUDFLARE`'s addresses: direct, or blocked with `tunnelBlockCloudflare`. Companies' own addresses on Cloudflare
  (Claude's) aren't in its list: `Around` in the engine's `tunnel.rs` asks an address the Worker couldn't reach, never while blocked
  or for torrents, and never goes direct for any other failure. Keep the terms warning.
- Kill switch (`killSwitch` in `v2ray` and `proxy`, `manager/killswitch.rs`): WFP filters in a dynamic session of the helper, set before the engine
  starts. Only `Order::Release` ends them; a broken pipe is a crash and they stay until `release_held` (the app's next start) or a
  restart of Windows. Every way out of the app must go through `Core::shutdown`. Never make the filters persistent.
- Resource usage (`usage.rs`, `manager/usage.rs`, table `usage`, Settings › Resource usage): the app, its child
  processes and the native host, every 10 s, stored by hour for 800 days. `Core::speeds` holds the last
  minute's total speeds for every graph; never draw one from progress events again.
- Relay usage (`traffic.rs` in the engine and in core, `manager/traffic.rs`, table `traffic`, Settings › Relay usage, since 1.10.0):
  the engine counts what the relay carries where it passes (`HttpStream::next_chunk`, the tunnel's `pump`), by `Carried`; anything new that
  goes through the Worker must be counted there too. What the whole-device tunnel carries beside the relay is read from Xray's
  `/debug/vars` on a free local port, from its outbounds `device` and `around`; with the relay only `around`, or it would count twice.
  Prism Relay's own connections go out by `direct` and aren't counted as the device's. Stored by hour, amounts only, for 800 days.
- Capture off: the extension's switches save at once (`options.ts`), and the app answers `captureOff` to messages with
  `source: "capture"` while `capture.enabled` is off.
- Statistics group sites by registrable domain (`stats::site_domain`, `psl` crate, ICANN part only).
- Memory and processor use: `scripts/measure-usage.ps1` measures the installed app on a Windows runner
  (workflow "Memory and processor use": a release, or a Fork build run's installer; the table is in
  its summary and log). Keep idle windows cheap: no endless animation over a `backdrop-filter`.
  A minimized window's page is hidden (`rest_while_minimized`), and `win-away` on the root stops
  decoration while another window is in use.
- Benchmark against other download managers: `scripts/benchmark/` (workflow "Benchmark", by hand, 80 minutes; results in
  `docs/benchmarks.md`). Each measurement has its own 127.x.y.z, because apps remember a host's connection limit, and IDM's
  programs are renamed while others run, or it takes over Edge's downloads.
- Glass and motion layer: `app/src/styles/glass.css` (loaded last in `app/src/main.tsx`), with view transitions and
  the light under the pointer in `app/src/lib/motion.ts`. New motion needs its `.reduce-motion` rule there.
  File-type icons: `appearance.fileIcons` ("glass" default, "classic") sets `data-file-icons` on the
  root; the glass tile is CSS on `.file-tile` there. Type colours `--type-*` in `design/tokens.css`.
- Server country flags: the engine records the answering address (`ProbeInfo::server_ip`), core
  looks up its country in the bundled DB-IP Lite database (`crates/prism-core/src/geo.rs`,
  stored on the item as `server`), and the details pane shows it (`app/src/components/ServerFlag.tsx`).
  The database is not committed: `node scripts/fetch-geo.mjs` puts it in `packaging/geo/` before
  every build (both workflows do this). DB-IP's CC BY 4.0 licence needs the "IP Geolocation by
  DB-IP" credit, shown in the flag's tooltip and in Settings › About.
- Name: this edition is **Prism Relay** everywhere the user reads it: windows, texts, the bundled
  extension, installers, file names, README, website. "Prism" alone means the original project or its
  store extension. What installed copies depend on keeps the old name: `productName`, `publisher`,
  the data folder, `dev.prism.host`, the Firefox add-on's ID, the registry keys, the protocol's `"name": "Prism"` and the `Prism/x.y` user agent.
  Credit the original author, Jan Sechovec (@FortoGraphy), wherever the name appears prominently.
- Program and app ID: `prism-relay(.exe)` and `io.github.namasteindia.prismrelay` since 1.3.18
  (`prism.exe` and `dev.prism.manager` before). `installer-hooks.nsh` moves shortcuts and taskbar pins
  over, `paths::adopt_app_dirs` the web view's folders, and the startup entry is rewritten at start.
  The Chromium extension has its own ID since 1.3.18 (`extension/keys`); the host still answers the
  original's (`ORIGINAL_CHROME_EXTENSION_ID`) so the app can warn about it.
  Links go to this repository; only credits, and history in the release notes, link to upstream.
- Installer names: `packaging/windows/installer.nsi` and `main.wxs` are Tauri's templates with the
  shown name changed; when `@tauri-apps/cli` is updated, redo them from its new templates (the note
  at the top of each says how). `installer-hooks.nsh` renames older "Prism.lnk" shortcuts,
  `scripts/set-exe-info.mjs` (`build.beforeBundleCommand`, rcedit) sets the exe's description, and
  `scripts/name-installers.sh` names the files `Prism-Relay_*` after the build (`make-latest-json.py`
  expects that). `fork-build.yml` updates an installed 1.3.17 with them (`scripts/test-installers.ps1`).
- Logo: the prism arrow (a download arrow with a coral, violet and teal prism head), generated by
  `assets/brand/_build/` (see `docs/design-system.md` §10). The same shapes are drawn in
  `app/src/components/LogoMark.tsx` and `extension/src/shared/icons.ts`; change all three together.
  `site/`, `marketing/` and `design/` keep upstream's logo.
- Logo and icons in the accent: any accent but the default ("prism") recolours them. In the page
  through `--logo-*` (`design/tokens.css`, end of `glass.css`; `logoBase` in `color.ts` for custom
  colours); title bar, taskbar and tray icons while the app runs, in `app/src-tauri/src/accent.rs` with the
  same colours from `crates/prism-core/src/accent.rs`, out of `app/src-tauri/icons/accent/` (icon and
  facet mask side by side, from `assets/brand/_build/`). Shortcuts, pinned buttons and the installer keep the
  file's own icon.
- Notifications on add/start: `general.notifyOnAdd` / `notifyOnStart` (off by default), sent from
  `side_effects` in `app/src-tauri/src/main.rs` (`Bursts.started` remembers announced runs).
- Screenshots in `docs/screenshots/` (README, guides, website) come from `node scripts/screenshots.mjs`, which draws the
  interface's demo (`app/src/lib/mock.ts`) and the built extension's popup with made-up data; run it again when what they show
  changes, and never use pictures of a real computer.
- Website: `pages/` (assembled by `pages/build.sh`, deployed by `pages.yml` to
  https://namasteindia.github.io/prism-relay/). `site/` is upstream's site, not deployed.
- Torrents through the relay are experimental and likely against Cloudflare's terms: keep the
  disclaimer (README, `relay/README.md`, website) wherever that feature is described.
- `release.yml` publishes without signing secrets and Authenticode-signs Windows builds when
  `WINDOWS_CERTIFICATE` is set (`scripts/sign-windows.ps1`).

## Releasing

Build and test in the cloud: push and let GitHub Actions (`ci.yml`, `fork-build.yml`) compile,
test and build the installers. Don't run cargo builds, tests or clippy in the session first; read
the workflow results (`gh run view <id> --log-failed`) instead. Quick app checks (`tsc`, `vitest`)
are fine locally.

1. Bump the version in `Cargo.toml` (workspace), the prism-* entries in `Cargo.lock`,
   `app/package.json`, `app/package-lock.json` (top two entries) and `app/src-tauri/tauri.conf.json`.
2. Add `## What's new in <version>` at the top of `docs/RELEASE_NOTES.md` and update its `# Prism <version>` title.
3. If the Android app changed, raise its `number` (above).
4. The owner publishes a GitHub release with tag `v<version>` on `main` (sessions here cannot
   create tags). `release.yml` attaches the installers, the APK, `latest.json` and the notes.

## Open items: check these at the next update

- [x] **Release page text.** The workflow fills in the notes once the build finishes (checked on
      v1.3.5 and v1.3.6); right after publishing, the page shows only "Full Changelog".
- [ ] **Windows code signing.** The installers are not Authenticode-signed (SmartScreen warns).
      Waiting on the owner to get a certificate and add `WINDOWS_CERTIFICATE` and
      `WINDOWS_CERTIFICATE_PASSWORD`.
- [ ] **Relay speed.** Downloads through the Worker ran at about 200 kbps versus 4 MB/s direct for one
      host. The Worker's `?test=1` and `?test=down` checks are there to show which leg is slow;
      results not yet received.
- [ ] **Broken Worker.** `empty-forest-32fd.troytorrentss.workers.dev` returned Error 1101 even
      for a hello-world script, so the fault is in that Worker or its account, not the code.
      `lively-fire-8370` works.

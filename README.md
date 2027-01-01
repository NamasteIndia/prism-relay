<p align="center">
  <img src="assets/brand/png/app-icon-256.png" width="120" alt="Prism Relay">
</p>

<h1 align="center">Prism Relay</h1>

<p align="center">
  <b>One beam. Many rays. Any route.</b><br>
  The fast, open-source download manager, with your own Cloudflare relay built in.<br>
  <sub>An edition of <a href="https://github.com/FortoGraphy/prism-download-manager">Prism</a> by Jan Sechovec.</sub>
</p>

<p align="center">
  <a href="https://github.com/NamasteIndia/prism-relay/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/NamasteIndia/prism-relay?style=flat-square&label=release&color=6461f2"></a>
  <a href="https://github.com/NamasteIndia/prism-relay/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/NamasteIndia/prism-relay/ci.yml?branch=main&style=flat-square&label=CI"></a>
  <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/license-MIT-2ecc71?style=flat-square"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/Windows%20%7C%20Android-555?style=flat-square">
  <a href="https://github.com/FortoGraphy/prism-download-manager"><img alt="Based on Prism" src="https://img.shields.io/badge/based%20on-Prism%20by%20Jan%20Sechovec-8a5cf6?style=flat-square"></a>
</p>

<p align="center">
  <a href="https://github.com/NamasteIndia/prism-relay/releases/latest"><b>⬇&nbsp;Download</b></a> ·
  <a href="https://namasteindia.github.io/prism-relay/"><b>Website</b></a> ·
  <a href="relay/README.md"><b>☁&nbsp;Set&nbsp;up&nbsp;the&nbsp;relay</b></a> ·
  <a href="#-on-your-phone">📱&nbsp;Android</a> ·
  <a href="docs/guide/installation.md">Install&nbsp;guide</a> ·
  <a href="docs/guide/browser-extension.md">Browser&nbsp;extension</a> ·
  <a href="#-credits">Credits</a>
</p>

<p align="center">
  <img src="docs/media/teaser.gif" width="860" alt="Prism Relay in motion: one beam splits into many connections">
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/main-window-light.webp">
    <img src="docs/screenshots/main-window.webp" width="1000" alt="Prism Relay's main window: the list of downloads with speeds and progress, and the live connections of the selected one">
  </picture>
</p>

## 🌈 What Prism Relay adds

Prism Relay is everything Prism is, plus:

| | |
|---|---|
| ☁ **Your own Cloudflare relay** | Send every download through a free Cloudflare Worker you own: around a slow route, a blocked host or a throttled connection. Segments and resume keep working. Built-in speed checks show which leg is slow, and a strict mode never falls back to a direct connection ([relay guide](relay/README.md)). |
| 🧲 **Torrents through the relay (experimental)** | Peer connections and HTTP trackers can go through the same Worker. **For testing only: unstable, and likely against Cloudflare's terms** ([read this first](#disclaimer)). |
| 🔀 **V2Ray and WireGuard built in** | Paste a `vless://`, `vmess://` or `trojan://` link, or a WireGuard configuration, in Settings › V2Ray, or get Cloudflare WARP in one click, and send files, torrents, the browser or the whole computer through that server, without another app. Cloudflare's terms don't allow such a server on a Worker ([read this](#disclaimer)). |
| 🛟 **Fewer "browser only" downloads** | When a site refuses the browser's request as Prism Relay replays it, Prism Relay tries every reasonable form of it (as pasted, without cookies, as a browser navigation…) before handing the download back to the browser. |
| 🏳 **Where your file comes from** | Each download's details show its server's flag, country and address, looked up on your computer (no address is sent anywhere). |
| 🌏 **Relay regions in 31 countries** | Send files and torrents through a copy of your Worker in Singapore, Japan, India, Germany, the UK, the US, Brazil, South Africa and more. The list shows each region's flag and its live ping from your computer, and switching is one click. You also see the country and address that websites and peers see. It is a region, not a VPN ([how to set it up](relay/README.md#regions)). |
| 📶 **The relay at a glance** | Its ping, address and data centre are in the status bar, in Settings and in the browser popup, and each download says whether the relay carries it. |
| 🌱 **Seeding you control** | Share finished torrents up to a ratio or a time, with an upload limit and the total you have shared. It goes on after a restart. |
| 📶 **Relay usage** | What your relay received and sent, live and by hour, day or month: links, torrents and Whole device apart. Amounts only, kept on your computer. |
| 📈 **Resource usage** | The memory, processor time and speeds of Prism Relay, now and over the last two years. Measured and kept on your computer only. |
| 🔄 **Updates from this edition** | The app updates itself from this repository's signed releases. |
| ✨ **More glass, more motion** | A deeper liquid-glass layer and gentle animations, which step back when you turn off transparency or motion. |

---

Prism Relay splits every download into up to **32 parallel connections**, keeps them all busy until
the last byte, and survives crashes, sleep and pulled cables. Click a link in your browser and
Prism Relay takes over; hover a video and grab it as **MP4 in the quality you want — or just the MP3**.
All of it in a calm, liquid-glass interface with dark and light themes.

Free, open source, no ads, no accounts, no telemetry.

## ✨ Why Prism Relay

| | |
|---|---|
| ⚡ **Up to 14× faster than a browser** | On a server that limits each connection, Prism Relay took 9 seconds with 16 connections, the default since 1.9.0, for a file that took Microsoft Edge 128 ([benchmarks](#-benchmarks)). |
| 🔁 **Never start over** | Pause, close the laptop, lose power — Prism Relay resumes exactly where it stopped and checks that the file on the server hasn't changed. |
| 🌐 **Lives in your browser** | Chrome, Edge, Brave, Opera, Vivaldi and Firefox. Downloads jump into Prism Relay in about a quarter of a second, and the toolbar popup shows speeds and downloads, pauses, removes and opens their folder, takes pasted links and lists the video, audio and pictures on the page. `prism-relay://add?url=…` links open the Add window. |
| 🎬 **Video & music** | YouTube and [1,800+ sites](https://github.com/yt-dlp/yt-dlp/blob/master/supportedsites.md): MP4 up to 8K/HDR or MP3 only, with subtitles, chapters and SponsorBlock. |
| 🧲 **Every protocol** | HTTP(S), FTP/FTPS, HLS and DASH streams, BitTorrent and magnet links. Share finished torrents up to a limit you choose, create your own, and keep trackers fresh from public lists. |
| 🦾 **For AI agents** | An MCP server and a command line: Claude, Cursor, VS Code and other agents (or your scripts) can download files, videos and magnet links with Prism Relay, follow them and wait until they finish. Off until you turn it on ([guide](docs/guide/agents-and-command-line.md)). |
| 🤖 **AI models** | Download models from [Hugging Face](https://huggingface.co) by name, link or search. Prism Relay picks the files you need (one GGUF version, the weights in one format), downloads them over many connections and checks each against its SHA-256. Gated models, mirrors like hf-mirror.com and LM Studio's folder work too. |
| 🗂 **Organised** | Categories, queues with schedules and speed limits, automatic slowdown while programs you name run, "shut down when done", site grabber, batch downloads, clipboard monitor. |
| 🌍 **Your language** | English, Bengali (বাংলা), Czech, German, Greek, Spanish, French, Italian, Indonesian, Japanese, Brazilian Portuguese, Russian, Turkish, Vietnamese, Simplified Chinese, Arabic and Persian. Prism Relay follows your system's language, or pick one in Settings. |
| 🎨 **Gorgeous** | Liquid-glass design, dark & light themes, six accent colours, a mini window — and fast with thousands of downloads. |

<p align="center">
  <img src="docs/screenshots/details-window.webp" width="760" alt="Prism Relay download details: 16 live connections, file map, speed graph and the flag of the server's country">
</p>

## 📱 On your phone

<p align="center">
  <img src="docs/media/android-tour.gif" width="290" alt="A walk through Prism Relay for Android">
</p>

Prism Relay for Android has the same engine, with a phone's interface around it:

| | |
|---|---|
| ⬇ **Downloads that finish** | Many connections, pause and resume, and they go on with the screen off. Only on Wi-Fi, only while charging or only at night, if you like. |
| 🛡 **A browser without ads** | Mozilla's engine, Firefox add-ons, private tabs, and a switch each for ads, trackers, cookies, tracking codes and pop-ups. Files and media on a page download with a tap. |
| 🧲 **Torrents** | Magnet links and `.torrent` files, shared up to a limit you choose. |
| ☁ **Your relay** | The same Worker and regions. Scan them from your PC: Settings › Proxy › Pair a phone. |
| 🔀 **Whole device** | Every app, or those you choose, through your V2Ray or WireGuard server, with a kill switch. |
| 🧩 **Around the app** | A home screen widget, a Quick Settings tile and a tutorial for the first start. |

<p align="center">
  <img src="docs/screenshots/android-downloads.webp" width="195" alt="Downloads">
  <img src="docs/screenshots/android-browser.webp" width="195" alt="The browser with an advert and two trackers blocked">
  <img src="docs/screenshots/android-torrents.webp" width="195" alt="Torrents">
  <img src="docs/screenshots/android-device.webp" width="195" alt="The whole phone through a V2Ray server">
</p>

More about it, and how to build it: **[Prism Relay for Android](android/README.md)**.

## ⬇ Download

Grab the file from the **[latest release](https://github.com/NamasteIndia/prism-relay/releases/latest)**:

| System | File |
|---|---|
| **Windows** 10 / 11 | `Prism-Relay_<version>_x64-setup.exe` — recommended, no admin rights needed<br>`…_x64_en-US.msi` for all users · `…-windows-x64-portable.zip` for USB sticks |
| **Android** 8 or later, 64-bit | `Prism-Relay_<version>_android.apk`; the app updates itself after that |

An installed Prism (from before the app was called Prism Relay) updates in place and keeps your
downloads and settings. On computers, Prism Relay is for Windows: 1.3.18 is the last version with Linux packages.

> **First start:** the installers are not code-signed yet.
> Windows: *More info → Run anyway*.
> Step by step: **[Installation guide](docs/guide/installation.md)**.

## 🌐 Browser extension (1 minute)

Prism Relay comes with its own extension. **Settings → Browser integration** walks you through adding
it to Chrome, Edge, Brave, Opera, Vivaldi or Helium: turn on **Developer mode**, click **Load
unpacked**, choose the folder shown there, and it says **Connected**. That folder stays where it is when
Prism Relay is updated or installed again. After a Prism Relay update, click
↻ next to it on the extensions page.

The extension in the Chrome Web Store belongs to the original Prism and doesn't have this edition's
fixes. Firefox, troubleshooting and privacy details:
**[Browser extension guide](docs/guide/browser-extension.md)**.

<p align="center">
  <img src="docs/screenshots/extension-popup.webp" width="300" alt="The extension's popup: relay status, speeds and the running downloads">
  &nbsp;&nbsp;
  <img src="docs/screenshots/extension-sniffer.webp" width="300" alt="The popup's Sniffer: the video, audio and pictures found on the page">
</p>

## 📸 Screenshots

All of them show made-up sample downloads and addresses.

### Relay and V2Ray

| | |
|---|---|
| ![Settings › Proxy: relay status, region and address](docs/screenshots/settings-relay.webp) | ![A download through the relay](docs/screenshots/details-relay.webp) |
| **Your relay** — ping, region and the country sites see | **Through the relay** — 32 connections carried by your Worker |
| ![Settings › Proxy: relay regions with their flags and pings](docs/screenshots/settings-regions.webp) | ![Settings › V2Ray: connected, with its ping, the country sites see and the servers](docs/screenshots/settings-v2ray.webp) |
| **Relay regions** — 32 in 31 countries, with live pings | **V2Ray** — paste a link, pick a server and see that it works |

### Downloading

| | |
|---|---|
| ![Download File dialog](docs/screenshots/download-file-dialog.webp) | ![Video: MP4 or MP3](docs/screenshots/video-dialog.webp) |
| **Click a link** — Prism Relay asks where to save it | **Grab a video** — MP4 + quality, or audio only |
| ![Download complete](docs/screenshots/complete-dialog.webp) | ![Mini window](docs/screenshots/mini-window.webp) |
| **Done** — open it or show it in its folder | **Mini window** — stays out of your way |
| ![Scheduler](docs/screenshots/scheduler.webp) | ![Download a model from Hugging Face](docs/screenshots/model-window.webp) |
| **Queues & scheduler** — download at night, then sleep | **AI models** — pick the version you need |

### Settings

| | |
|---|---|
| ![Settings › Torrents](docs/screenshots/settings-torrents.webp) | ![Settings › Resource usage](docs/screenshots/settings-usage.webp) |
| **Torrents** — seeding, limits and trackers in one place | **Resource usage** — memory, processor and speeds over time |
| ![Browser integration](docs/screenshots/settings-browser-integration.webp) | ![Settings › Appearance](docs/screenshots/settings-appearance.webp) |
| **Browser integration** — step by step, with a repair button | **Appearance** — light or dark, and your accent colour |
| ![Settings › Relay usage](docs/screenshots/settings-traffic.webp) | |
| **Relay usage** — links, torrents and the whole device, live and by day | |

## 📊 Benchmarks

Prism Relay 1.8.0 and seven other apps, downloading the same files on the same Windows machine on 30 December 2026.
The times are the median of three runs, so lower is better; the fastest in each column is bold
([method, memory use and caveats](docs/benchmarks.md)).

| App (connections) | Limited per connection, 512 MiB | At most 4 connections, 256 MiB | Connections keep breaking, 256 MiB | Debian installer from Sweden, 758 MiB | No limit, 2 GiB |
|---|---|---|---|---|---|
| **Prism Relay 1.8.0**, set to 16 connections | 8.8 s | 16.0 s | **4.5 s** | **9.6 s** | 17.2 s |
| **Prism Relay 1.8.0**, as installed (8) | 16.3 s | 16.1 s | 8.2 s | 10.4 s | 17.0 s |
| Free Download Manager 6.38 (15) | 8.5 s | **14.7 s** | 5.8 s | 13.4 s | 29.0 s |
| Motrix 2.7.3 (16) | 10.2 s | 16.4 s | 5.4 s | 18.5 s | 33.2 s |
| Gopeed 2.0.0 (16) | **8.2 s** | 23.2 s | 7.7 s | 11.2 s | 42.7 s |
| aria2 1.37.0, `-x16 -s16` | 11.8 s | 16.7 s | 6.5 s | 20.5 s | 43.9 s |
| AB Download Manager 1.12.0 (8) | 16.5 s | 17.3 s | 11.6 s | 12.6 s | 22.3 s |
| Internet Download Manager 6.43 (8) | 17.5 s | 16.4 s | 9.3 s | 11.4 s | **12.7 s** |
| Microsoft Edge 159 (1) | 128.2 s | 64.2 s | ✘ gave up | 11.0 s | 17.4 s |

- **How many connections an app opens matters most** on servers that limit each one. With 16, the default since 1.9.0,
  Prism Relay is close to the fastest, Gopeed. *Connections per download* in Settings changes it.
- **Others win too:** Free Download Manager where only 4 connections are allowed, and Internet Download Manager with no limit.
- **On the real server** the leading apps are close: the differences are about as large as those between two runs of one app.
- **Memory:** Prism Relay used the most here, 363 MB, because it draws its window with a browser engine.

## 🧠 How it works

<p align="center">
  <img src="docs/media/banner.jpg" width="860" alt="One beam, many rays">
</p>

* **Dynamic segmentation.** When a connection finishes its part, it takes over half of the
  largest part still remaining — so every connection stays busy until the very end and the
  slow tail gets split down instead of waiting on one slow socket.
* **Server-aware.** Prism Relay notices when a server refuses extra connections, settles on what it
  allows and remembers it per host.
* **Straight to disk.** Data is written directly into the final file (sparse on NTFS) —
  no slow "assembling" step at the end.
* **Crash-safe.** Progress is checkpointed only after data is flushed to disk; on resume Prism Relay
  validates size, ETag and Last-Modified with `If-Range`.
* **Rust + Tauri.** A Rust engine (tokio, rustls), a React UI in a native Tauri 2 shell — small
  and fast.

Deep dive: [ARCHITECTURE.md](ARCHITECTURE.md).

## 🛠 Build from source

```bash
git clone https://github.com/NamasteIndia/prism-relay
cd prism-relay
npm ci --prefix app && npm ci --prefix extension
npm run build --prefix extension
cd app && npm run tauri:build
```

Prerequisites and notes: [BUILD.md](BUILD.md).

```text
crates/prism-engine       download engine: segmented HTTP/FTP, HLS/DASH, resume, speed limiter
crates/prism-core         app logic: manager, SQLite, queues, scheduler, grabber, browser IPC
crates/prism-video        yt-dlp / ffmpeg management, quality choices, muxing
crates/prism-torrent      BitTorrent / magnet
crates/prism-native-host  browser ↔ app bridge (native messaging) and browser registration
crates/prism-testserver   configurable HTTP server for tests and benchmarks
app/                      React UI + Tauri 2 shell
extension/                MV3 extension (Chromium + Firefox)
pages/                    Prism Relay website (GitHub Pages, no domain needed)
site/                     the original Prism website (prismdl.site)
```

## ❓ FAQ

<details><summary><b>Is it really free?</b></summary>

Yes. MIT-licensed, no ads, no trial, no account, no telemetry. The extension talks only to
the app on your own computer.
</details>

<details><summary><b>Windows says the app is unsafe.</b></summary>

The installers aren't signed with a paid certificate. The code is all here and every release
is built by GitHub Actions from this repository, with `SHA256SUMS.txt` to verify your file.
</details>

<details><summary><b>Can I use it together with IDM or another download manager?</b></summary>

Yes, but disable their browser extension — two extensions fighting over the same download
means neither works reliably.
</details>

<details><summary><b>Which sites can it download video from?</b></summary>

Every site supported by [yt-dlp](https://github.com/yt-dlp/yt-dlp), which Prism Relay installs and
keeps up to date for you (together with ffmpeg). Please download only content you have the
right to download.
</details>

<details><summary><b>How do I download a model from Hugging Face?</b></summary>

Click the model button in the toolbar (or paste a model's name like `Qwen/Qwen3-8B`, or its link,
into *Add URL*). Pick a version if the model has several, and click *Download*: the files go into
the *Hugging Face* queue. For gated or private models, add an access token in Settings › AI models
(Prism Relay also uses the one `hf auth login` saved). The token is sent only to Hugging Face, never to
the servers the files come from.
</details>

## 🤝 Contributing

Issues and pull requests for the relay, the torrent tunnel, the retries and the server flags are
welcome here. Ideas and fixes for the rest of Prism help most people in the
[original project](https://github.com/FortoGraphy/prism-download-manager), and a ⭐ there helps more people find it.

<a id="disclaimer"></a>

## ⚠️ Disclaimer

- **Torrents through Cloudflare are an experiment, for testing only.** The tunnel is not stable:
  connections drop, the free plan's limits stop it, and speeds vary. Carrying BitTorrent traffic
  through Cloudflare is very likely against
  [Cloudflare's terms of service](https://www.cloudflare.com/terms/) and
  [acceptable use policy](https://www.cloudflare.com/service-specific-terms-application-services/),
  and Cloudflare may suspend or close the account that runs the Worker. It is off unless you turn
  it on in both Prism Relay and the Worker. Don't rely on it, and don't use it on an account you need.
- **A V2Ray server on a Cloudflare Worker** is against Cloudflare's terms, which don't allow VPN or proxy
  services on Workers. Cloudflare may suspend or close that account. A server you rent elsewhere follows its host's terms.
- **Cloudflare WARP in one click** registers your computer through an interface that Cloudflare doesn't offer officially, under
  [Cloudflare's terms](https://www.cloudflare.com/application/terms/). It may stop working, or Cloudflare may block it, at any time.
- **Sending the whole device through the relay** is for testing only, and against the same terms: Cloudflare may suspend
  the account, and all your relay regions with it. Sites on Cloudflare's own network then connect directly and see your real
  address, unless you block them.
- **The download relay** runs in your own Cloudflare account, under Cloudflare's terms and your
  plan's limits. Heavy use may be throttled or stopped. Whether a site allows downloads through a
  relay is up to that site.
- **You are responsible for what you download** and for following the law, the sites' terms and
  Cloudflare's terms. Don't use Prism Relay for content you have no right to download or share.
- Prism Relay comes **as is, with no warranty** (see the [MIT License](LICENSE)). It is not
  affiliated with or endorsed by Cloudflare, or by the original Prism project.

## 🙏 Credits

- **[Prism](https://github.com/FortoGraphy/prism-download-manager)** was created by **Jan Sechovec** ([@FortoGraphy](https://github.com/FortoGraphy))
  with the Prism contributors. The engine, the interface, the browser extension, the design and
  almost everything you see are their work; Prism Relay builds on it under the MIT License.
  If you enjoy it, [support the original author](https://ko-fi.com/prismdownloadmanager).
- **Prism Relay** additions by [NamasteIndia](https://github.com/NamasteIndia/prism-relay).
- **Server countries:** [IP Geolocation by DB-IP](https://db-ip.com) (IP to Country Lite,
  [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)), read with
  [maxminddb](https://github.com/oschwald/maxminddb-rust).
- **Flags:** [flag-icons](https://github.com/lipis/flag-icons) (MIT).
- **Relay:** runs on [Cloudflare Workers](https://workers.cloudflare.com) in your own account.
- Video, merging and torrents: [yt-dlp](https://github.com/yt-dlp/yt-dlp),
  [FFmpeg](https://ffmpeg.org) and [librqbit](https://github.com/ikatson/rqbit). The full list is
  in [THIRD_PARTY.md](THIRD_PARTY.md).

## 📄 License

[MIT](LICENSE) for Prism's and Prism Relay's own code; the copyright notice of the original
authors stays in it. Bundled and downloaded components keep their own licenses —
see [THIRD_PARTY.md](THIRD_PARTY.md).

<sub>Prism and Prism Relay are independent projects. It is not affiliated with, endorsed by or derived from
Internet Download Manager or Tonec Inc.; all names are trademarks of their respective owners.</sub>

# Benchmarks

## Prism Relay and other download managers (2026-12-30)

The installed apps, each downloading the same files three times on the same machine. The numbers are the median time
from handing over the link to the finished file, so lower is better. Every file was checked by SHA-256.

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

In the first two columns a connection gets 4 MiB/s. The number after each app is how many connections it opened by itself;
Prism Relay was measured a second time with Settings › Connections per download set to 16. Since 1.9.0, 16 is the default.

### What the numbers say

- **How many connections an app opens decides the first column.** With 16, Prism Relay takes about as long as the fastest
  (8.8 s against 8.2 s for Gopeed). As installed it opens 8 and takes 16.3 s, like the other apps that open 8. A browser takes 128 s.
- **Servers that allow only 4 connections:** 16 s is the best possible. Prism Relay reaches it with either setting.
  Free Download Manager is a little faster, most likely because it already downloads while it asks where to save the file.
- **Connections that keep breaking:** Prism Relay with 16 is the fastest. Edge gave up all three times.
- **The real server:** Prism Relay is the fastest with either setting, but the differences between the first five
  apps are about as large as those between two runs of one app.
- **No limit:** this measures the program and the disk more than the download. Internet Download Manager is the fastest. The
  disk of the cloud machine is slow and uneven, so one app's runs differ by up to 2.7 times.

### Memory and processor time

While downloading the Debian installer, with the app's window open (highest memory, all its processes; total processor time):

| App | Memory | Processor time |
|---|---|---|
| aria2 1.37.0, `-x16 -s16` | 23 MB | 2.6 s |
| Internet Download Manager 6.43 (8) | 38 MB | 4.4 s |
| Gopeed 2.0.0 (16) | 76 MB | 4.7 s |
| Free Download Manager 6.38 (15) | 190 MB | 20.5 s |
| Microsoft Edge 159 (1) | 200 MB | 6.5 s |
| Motrix 2.7.3 (16) | 245 MB | 6.1 s |
| AB Download Manager 1.12.0 (8) | 309 MB | 14.2 s |
| **Prism Relay 1.8.0**, as installed (8) | 363 MB | 6.9 s |
| **Prism Relay 1.8.0**, set to 16 connections | 369 MB | 7.1 s |

Prism Relay needs the most memory of all here: it draws its window with a browser engine. aria2 has no window, and
Gopeed was measured without one. With no limit on the speed, Free Download Manager took up to 4.3 GB, the others 384 MB at most.

### How it was measured

- **Machine:** GitHub's `windows-latest` (Windows Server 2025, 4 processor cores), all apps installed next to each other, one running
  at a time, in a different order each round. [The run](https://github.com/NamasteIndia/prism-relay/actions/runs/52702887494) has
  every single result.
- **Server:** `scripts/benchmark/server.mjs` on the same machine for all but the Debian installer, which came from
  cdimage.debian.org. "Keep breaking" means a 2 % chance before each 256 KiB.
- **Settings:** as installed, except that Prism Relay's windows and video tool updates were off. aria2 opens one connection unless told
  otherwise, so it got the usual options. Gopeed is its web edition, which has the same engine.
- **Free Download Manager** always asks before it downloads; its time starts when the question is answered.
- **Internet Download Manager** is the trial version. Its first download from Debian failed twice in the first round
  ("An error occurred during download"), so its median there is of the other two rounds.
- **Not measured:** the Cloudflare relay, V2Ray, torrents and JDownloader.

Repeat it with the workflow "Benchmark" (Actions › Benchmark › Run workflow), which measures the latest release.

## Relay regions and direct downloads (2026-12-30)

One home connection, on Wi-Fi, without VPN. All 32 regions fetched parts of Ubuntu's server ISO
(4 GB) from mirrors in three places, with 16 connections for 6 seconds or 25 MB, one download at a time. Median MB/s once up to speed, and the time to the first byte:

| Route | Singapore | Germany | US East |
|---|---|---|---|
| Direct (5 tries) | 4.1 · 0.5 s | 3.9 · 0.8 s | 4.0 · 0.9 s |
| Six best relays on the first try (3 tries each) | 3.7–4.0 · 0.4–0.8 s | 3.9–4.1 · 0.7–1.6 s | 3.8–4.1 · 0.7–1.0 s |
| All 32 relays | 3.0–4.0 · 0.4–4.4 s | 2.3–4.1 · 0.7–5.4 s | 2.4–4.1 · 0.7–3.6 s |

- **No region was faster than a direct download.** Everything stops at about 4 MB/s, probably the line's own limit, so the order
  of the good regions is chance. Most regions were tried only once per file.
- **A region far from both you and the server starts slowly**, by up to five seconds.
- It says nothing about sites that slow down or block your direct connection, which is what the relay is for.
- The first range asked of a region for a new file came back as the whole file (one connection of 16; seven through Mumbai).
  Most likely Cloudflare's cache does this, so the Worker now asks past it. These figures are from before that change.

Repeat it with your own Workers: `scripts/benchmark/relay-regions.mjs`.

## The engine alone, against aria2 and curl

These are measurements of the original Prism's engine, from which Prism Relay's comes.

Prism's engine (`prism-get`, the engine's CLI example — the app uses the same engine) versus
**aria2c 1.37.0** and **curl** on identical downloads. Every result is verified by SHA-256
against the server's content. Reproduce with:

```bash
ARIA2C=/path/to/aria2c bash scripts/bench.sh --internet      # BENCH_ONLY="A B" to pick scenarios
```

**Machine:** Windows 11, 16 logical CPUs, 61 GB RAM, NVMe SSD; internet line ≈ 200 Mbit/s.
**Server:** `prism-testserver` on localhost (deterministic content, per-connection throttling,
connection limits, fault injection) for A–D; public servers for E.

### Results (2026-10-15)

| Scenario | Tool | Time | Average | Verified |
|---|---|---|---|---|
| A · 1 GiB, 4 MiB/s per connection | curl | 256.06 s | 4.0 MiB/s | ✔ |
| A · 1 GiB, 4 MiB/s per connection | aria2c -x16 -s16 | 16.79 s | 61.0 MiB/s | ✔ |
| A · 1 GiB, 4 MiB/s per connection | **Prism, 16 conns** | 16.82 s | 60.9 MiB/s | ✔ |
| B · 2 GiB, unthrottled localhost | curl | 3.05 s | 671.5 MiB/s | ✔ |
| B · 2 GiB, unthrottled localhost | aria2c -x8 -s8 | 6.33 s | 323.5 MiB/s | ✔ |
| B · 2 GiB, unthrottled localhost | **Prism, 8 conns** | 1.99 s | **1029.1 MiB/s** | ✔ |
| C · 256 MiB, server allows 4 connections (503 beyond), 2 MiB/s each | curl | 128.05 s | 2.0 MiB/s | ✔ |
| C · same | aria2c -x16 | 32.11 s | 8.0 MiB/s | ✔ |
| C · same | **Prism, 16 conns** | 32.14 s | 8.0 MiB/s (= theoretical max) | ✔ |
| D · 256 MiB, 2 % chance per chunk that a connection drops | aria2c -x16 | — | — | ✘ gave up (exit 1) |
| D · same | **Prism, 16 conns** | 6.79 s | 37.7 MiB/s | ✔ completed |
| E · Debian 13.7 netinst ISO, 756 MiB, cdimage.debian.org | curl | 29.17 s | 25.9 MiB/s | ✔ |
| E · same | aria2c -x16 | 30.00 s | 25.2 MiB/s | ✔ |
| E · same | **Prism, 16 conns** | 30.07 s | 25.1 MiB/s | ✔ |

### Reading the numbers

* **A — per-connection throttling** (what most CDNs and mirrors do): segmentation is the whole
  game; Prism reaches 95 % of the theoretical 64 MiB/s, on par with aria2 and 15× faster than
  a single connection.
* **B — raw efficiency:** with no network bottleneck Prism writes 2 GiB in 2.0 s
  (1029 MiB/s): positioned writes into the final file, no assembly copy, large buffers. It is
  3.2× faster than aria2c and 1.5× faster than single-stream curl.
* **C — servers that limit connections:** Prism detects the limit (503 on extra
  connections), settles on 4 connections without failing and hits the theoretical maximum.
* **D — very unreliable server** (on average a drop every ~50 chunks per connection): aria2c
  aborts; Prism retries every dropped range immediately, keeps all connections busy and
  finishes with a correct file.
* **E — real internet:** all tools saturate the ~200 Mbit/s line; segmentation can't beat the
  line itself. On servers that throttle per connection (scenario A) the difference is 15×.

### In-app measurements (real Prism app, Windows)

| Download | Result |
|---|---|
| 64 MiB from a 4 MiB/s-per-connection server via the UI | 29.3 MiB/s average incl. probe and start, SHA-256 ✔ |
| 2 GiB, 16 connections × 1.5 MiB/s, with a live 2 MiB/s limit, pause and resume | 23.4 MiB/s unlimited, 2.0 MiB/s limited, SHA-256 ✔ after pause/resume |
| Browser click (Chromium + extension) → Prism "Download File" window | 257 ms, file SHA-256 ✔ |
| YouTube 720p60 (Big Buck Bunny) via the accelerated path | 181 MB, H.264 + AAC + cover + metadata, muxed by ffmpeg ✔ |
| BitTorrent: Debian 13.7 netinst (793 MB) | < 40 s, SHA-256 matches Debian's SHA256SUMS ✔ |

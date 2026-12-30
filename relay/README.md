# Cloudflare Worker relay

Prism Relay can send every HTTP(S) download through your own Cloudflare Worker. The Worker
fetches the file and streams it back. It passes `Range` requests through, so downloads still
use many connections and still resume.

This helps when the route from Cloudflare to the server is faster than your own: per-IP speed
limits, poor routing from your ISP, or a server that's blocked on your network.

## Set up the Worker

1. In the Cloudflare dashboard, go to **Workers & Pages → Create → Worker**, then deploy the
   starter Worker.
2. Click **Edit code**, replace everything with [`cloudflare-worker.js`](cloudflare-worker.js),
   and click **Deploy**.
3. Under **Settings → Variables and Secrets**, add a **Secret** named `KEY` with a long random
   value, then deploy again.
4. Optional: add a text variable `ALLOWED_HOSTS` (for example
   `github.com,.githubusercontent.com`) to limit which sites the Worker fetches from.

## Turn it on in Prism Relay

**Settings › Proxy › Cloudflare Worker relay**: switch on *Download through a Cloudflare
Worker*, then enter the Worker's URL (`https://<name>.<account>.workers.dev/`) and the key.

![Settings › Proxy with the relay connected: ping, location, the address sites see, and the region](../docs/screenshots/settings-relay.webp)

What goes through the Worker:

| Goes through it | Connects directly |
|---|---|
| HTTP(S) downloads, including browser captures, batch downloads and Hugging Face models | Links to this computer or your local network |
| | Videos (yt-dlp), FTP, and torrents unless the beta below is on |
| | POST downloads and NTLM logins |
| | Sites under *Excluded sites*, and downloads with *Skip relay* on |

A download's window says whether the relay carries it:

<img src="../docs/screenshots/details-relay.webp" width="640" alt="A download's window: Cloudflare relay (FRA), its ping and address, and 32 connections">

**Excluded sites** (same Settings group): one site per line, such as `devuploads.com`; its
subdomains are included. In a download's progress window, **Skip relay** sends just that download
directly (a running one restarts and keeps its progress), and **Always for this site** adds the
site to the list.

**One-time links and the failsafe.** The Worker answers with `x-relay-final-url`, the address its
redirects ended at, and Prism Relay sends the download's other connections there, not back to the
original link. That is what one-time links (devuploads.com's `?op=dl_go` links, for example)
need: they redirect once and refuse a second visit. Use the Worker code from Prism Relay 1.3.10 or later
for this. If the Worker still refuses a file (403, 404, 410, 429, a server error, or a whole file
where a part was asked for) three times in a row, or on the first request for errors that won't pass
by themselves, Prism Relay stops using it for that run of the download and continues directly. The progress
window then shows **Relay skipped**.

**Strict relay mode** (same Settings group) turns that off: a download the Worker can't fetch fails
instead of connecting directly. Videos, streams, FTP, POST downloads and NTLM logins don't start
unless the site is excluded or **Skip relay** is on. Torrents, video format lookups and the site
grabber still connect directly.

**Logins.** The Worker (from Prism Relay 1.3.14) follows redirects step by step and drops cookies and
passwords when a redirect leaves the site, as a browser does. Older Worker code passed them on.

The proxy set above it in Settings still applies to Prism Relay's connection to the Worker.

## Regions

Your Worker normally runs in the Cloudflare data centre nearest to you (nearest to your
VPN's server while a VPN is on). **Relay region** (since
Prism Relay 1.6.0, same Settings group) sends files and torrents through a copy of it that runs
elsewhere, such as Singapore or Tokyo. A Worker's region is fixed when it is deployed, so each
region needs its own copy, once:

1. Install [Node.js](https://nodejs.org), and download [`cloudflare-worker.js`](cloudflare-worker.js)
   and [`wrangler.toml`](wrangler.toml) into one folder.
2. Open a terminal in that folder and run these two commands. The first opens Cloudflare's sign-in in
   your browser and makes the Worker `prism-relay-singapore`; the second asks for the key: use the
   same one as for your main Worker.

   ```
   npx wrangler deploy -e singapore
   npx wrangler secret put KEY -e singapore
   ```

   Other regions: the names in brackets in `wrangler.toml`, such as `tokyo`, `jakarta`, `paris`,
   `toronto` or `sao-paulo` (`[env.tokyo]` is `tokyo`).
3. For torrents (read the warning below first), add `--var TCP_TUNNEL:on` to the first command.
4. In Prism Relay, choose the region under **Relay region** and enter the address that the first command
   printed. That is needed once: other regions you deploy to the same account are found by their names.

![Settings › Proxy: the regions with their flags, green dots and pings](../docs/screenshots/settings-regions.webp)

**Relay region** lists the countries. A region whose Worker answers has a green dot, which pulses each time it is
measured, and its ping from your computer on the connection it uses now (so it changes with your VPN). Ten
seconds later it is measured again, only while the list is open.

After a new deployment or key, the Worker can answer with errors or "Wrong key" for a few minutes until
Cloudflare has it everywhere.

From then on, switching is one click. Running torrents reconnect through the new region at once;
files use it from the next download or resume on.

What to expect:

- **It is a region, not a promised country.** In a test with a Tokyo copy, reached from Singapore, ordinary sites
  and torrent-style connections saw Japan. Sites that use Cloudflare themselves can still see the country you
  reach Cloudflare from, and some sites read a general Cloudflare address that counts as the US. Settings ›
  Proxy shows the address and country that ipinfo.io sees and, with *Torrents too* on, that torrent
  peers see.
- **It isn't a VPN.** Your browser, videos, FTP, the DHT, UDP trackers and peers that connect to you don't go
  through it, unless you turn on [Whole device](#whole-device).
- **Not every country works.** Each region in the list came out in its own country when tested from Singapore in
  December 2026. Cloudflare ran copies meant for some others, such as the United Arab Emirates or Austria, in a
  neighbouring country, so they aren't in the list.
- A region far from you and from the file's server is slower. All copies share your account's request limit.

<a id="whole-device"></a>

## Whole device (for testing only)

> **Warning.** Cloudflare's terms don't allow VPN or proxy services on Workers, and this is one. Cloudflare may
> suspend the account, and every relay region in it. Use it only to test, on an account you can lose.

**Settings › Proxy › Cloudflare Worker relay › Whole device** sends every program on the computer through the Worker in use.
Set `TCP_TUNNEL` to `on` in it first, as for torrents below.

- Workers can't connect to sites on Cloudflare's own network. They connect directly and see your real address, or
  don't open at all with **Block sites on Cloudflare**. Some companies use Cloudflare with addresses of their own, so an
  address the Worker can't connect to is asked directly whether it is on Cloudflare, and sees your real address then
  too. With the block on, it isn't asked.
- UDP doesn't go through a Worker, so some games and calls don't work. IPv6 is blocked.
- Every connection is one Worker request. The free plan stops at 100,000 a day, for downloads as well.
- With **Kill switch**, the computer stays offline when the tunnel breaks, instead of connecting directly.

## Torrents (experimental, for testing only)

> **Warning.** The torrent tunnel is an experiment. It is not stable (connections drop, and the free
> plan's CPU and connection limits stop it), and carrying BitTorrent traffic through Cloudflare is
> very likely against Cloudflare's terms of service and acceptable use policy: Cloudflare may
> suspend or close the account that runs the Worker. Use it only to test, on an account you can
> lose, and only for content you have the right to share. You are responsible for how you use it.

If you still want to try it, Prism Relay can send torrent traffic through the Worker:

1. In the Worker's **Settings → Variables and Secrets**, add a text variable `TCP_TUNNEL`
   with the value `on`, then deploy again.
2. In Prism Relay, tick **Torrents too (beta)** under the relay settings, then restart Prism Relay.

Prism Relay then runs a small SOCKS5 server on `127.0.0.1`. Each connection to a peer or an HTTP
tracker becomes a WebSocket to `<worker>/tcp`, and the Worker opens the TCP connection with
`connect()`.

A Worker can only make outgoing TCP connections, so these still connect directly:

- the DHT, UDP trackers and uTP, which use UDP
- peers connecting to you
- peers or trackers that sit behind Cloudflare, or on private addresses, which Workers can't
  connect to

Each tunnelled connection is one Worker request, and every byte passes through the Worker's
code. On the free plan, the 10 ms CPU limit per request can cut off busy connections (error
1102); the paid plan allows up to 5 minutes. Cloudflare may also object to heavy proxy
traffic on an account, so treat this as an experiment.

## Slower through the Worker than directly?

The relay has two legs: Cloudflare to the file host, then Cloudflare to you. Test each one
(replace `<worker>`, `<KEY>` and the link; encode the link if it contains `&`):

1. **Cloudflare → file host:** open `https://<worker>/?key=<KEY>&test=1&url=<link>` in a
   browser. The Worker downloads part of the file and shows the speed, the Cloudflare data
   centre it ran in (`colo`) and your network.
2. **Cloudflare → you:** open `https://<worker>/?key=<KEY>&test=down` and watch the browser's
   download speed for this 100 MB file of zeros.

What the numbers mean:

| Test 1 (to the host) | Test 2 (to you) | Cause | What helps |
|---|---|---|---|
| Slow | Fast | The file host limits Cloudflare's addresses, or each connection | More connections per download in Prism Relay; otherwise download that host directly |
| Fast | Slow | Your ISP's route to Cloudflare, often a distant data centre (check `colo`) | Nothing in the Worker can fix this; try another network, or skip the relay |
| Fast | Fast | — | Compare Prism Relay's connection count with and without the relay |

The test runs on one connection, while Prism Relay uses several, so the relay can reach a multiple of
test 1's speed when the host allows it.

## Limits

- Cloudflare's free plan allows 100,000 Worker requests a day. Every connection and retry
  counts as one.
- Cookies and logins for a site reach that site through your Worker. Use only a Worker you
  control.
- Some servers limit how many connections one IP may open (HTTP 429), whether or not a relay
  is in the way.

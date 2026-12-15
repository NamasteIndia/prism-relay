# Cloudflare Worker relay

Prism can send every HTTP(S) download through your own Cloudflare Worker. The Worker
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

## Turn it on in Prism

**Settings › Proxy › Cloudflare Worker relay**: switch on *Download through a Cloudflare
Worker*, then enter the Worker's URL (`https://<name>.<account>.workers.dev/`) and the key.

What goes through the Worker:

| Goes through it | Connects directly |
|---|---|
| HTTP(S) downloads, including browser captures, batch downloads and Hugging Face models | Links to this computer or your local network |
| | Videos (yt-dlp), torrents, FTP |
| | POST downloads and NTLM logins |

The proxy set above it in Settings still applies to Prism's connection to the Worker.

## Limits

- Cloudflare's free plan allows 100,000 Worker requests a day. Every connection and retry
  counts as one.
- Cookies and logins for a site reach that site through your Worker. Use only a Worker you
  control.
- Some servers limit how many connections one IP may open (HTTP 429), whether or not a relay
  is in the way.

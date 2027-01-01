// For run.py: the real Worker (relay/cloudflare-worker.js) on port 8787, and a file server on port 9000
// that only this computer reaches, so a file can only arrive through the Worker.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import http from "node:http";
import { Readable } from "node:stream";

const KEY = "test-key";
const RATE = 300 * 1024; // bytes per second and connection
const SIZES = { "holiday-video-4k.mp4": 130 << 20, "notes.zip": 50 << 20, "members.zip": 5 << 20, "small.zip": 3 << 20 };
// For the built-in browser: two scripts it has to block, a file only for those with the page's cookie, a video.
const PAGE = `<!doctype html><meta name=viewport content="width=device-width"><title>Test page</title>
<body style="font:20px sans-serif;padding:16px"><h1>Files</h1><p id=ran>checking</p>
<ins class="adsbygoogle ad-banner" data-ad-client="x" data-ad-slot="1" style="display:block;background:gold;padding:20px">advert</ins>
<p><a href="/members.zip">Members file</a></p><video src="/clip.mp4" width=200 height=80 preload=auto></video>
<script src="https://www.googletagmanager.com/gtag/js?id=G-TEST"></script>
<script src="https://securepubads.g.doubleclick.net/tag/js/gpt.js"></script>
<script>onload=()=>{ran.textContent=(window.google_tag_manager||window.googletag?.pubads)?"scripts ran":"scripts stopped"}</script>`;

const block = Buffer.alloc(1 << 20);
for (let i = 0, x = 1; i < block.length; i++) block[i] = (x = (x * 48271) % 2147483647) & 255;
const served = {};

const files = (req, res) => {
  const name = req.url.slice(1);
  if (name.startsWith("page")) {
    console.log("page:", req.url);
    return res.writeHead(200, { "content-type": "text/html", "set-cookie": "member=7" }).end(PAGE);
  }
  if (name === "clip.mp4") return res.writeHead(200, { "content-type": "video/mp4" }).end(block.subarray(0, 1000));
  if (name === "members.zip" && !req.headers.cookie?.includes("member=7")) return res.writeHead(403).end();
  if (name === "stats") return res.end(JSON.stringify(served));
  const size = SIZES[name];
  if (!size) return res.writeHead(404).end();
  if (req.headers["x-proxy-key"]) console.log("THE KEY REACHED THE FILE SERVER");
  const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? "");
  const from = range ? +range[1] : 0;
  const to = range?.[2] ? Math.min(+range[2], size - 1) : size - 1;
  res.writeHead(range ? 206 : 200, {
    "content-type": "application/octet-stream", "accept-ranges": "bytes", etag: '"1"', "content-length": to - from + 1,
    ...(range && { "content-range": `bytes ${from}-${to}/${size}` }),
  });
  let at = from;
  const timer = setInterval(() => {
    const n = Math.min(RATE / 10, to + 1 - at, block.length - (at % block.length));
    res.write(block.subarray(at % block.length, (at % block.length) + n));
    at += n;
    served[name] = (served[name] ?? 0) + n;
    if (at > to) { clearInterval(timer); res.end(); }
  }, 100);
  res.on("close", () => clearInterval(timer));
};
http.createServer(files).listen(9000, "127.0.0.1");
// The same for the browser on the phone.
http.createServer(files).listen(9001, "127.0.0.1");

const source = readFileSync(new URL("../../relay/cloudflare-worker.js", import.meta.url), "utf8")
  .replace('import { connect } from "cloudflare:sockets";', "const connect = undefined;");
const worker = (await import(`data:text/javascript,${encodeURIComponent(source)}`)).default;

http.createServer(async (req, res) => {
  const gone = new AbortController();
  res.on("close", () => gone.abort());
  const answer = await worker.fetch(
    new Request(`http://relay.test${req.url}`, { headers: req.headers, signal: gone.signal }), { KEY });
  res.writeHead(answer.status, Object.fromEntries(answer.headers));
  if (!answer.body) return res.end();
  Readable.fromWeb(answer.body).on("error", () => res.destroy()).pipe(res);
}).listen(8787, "127.0.0.1");

process.on("unhandledRejection", (e) => console.log("rejected:", e?.message));
process.on("uncaughtException", (e) => console.log("error:", e?.message));
for (const [name, size] of Object.entries(SIZES)) {
  const h = createHash("sha256");
  for (let at = 0; at < size; at += block.length) h.update(block);
  console.log("sha256", name, h.digest("hex"));
}
console.log("ready");

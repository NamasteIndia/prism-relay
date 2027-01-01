// For run.py: the real Worker (relay/cloudflare-worker.js) on port 8787, and a file server on port 9000
// that only this computer reaches, so a file can only arrive through the Worker.
import { createHash } from "node:crypto";
import { createReadStream, readFileSync, statSync } from "node:fs";
import http from "node:http";
import net from "node:net";
import { Readable } from "node:stream";

const KEY = "test-key";
const RATE = 300 * 1024; // bytes per second and connection
const SIZES = { "holiday-video-4k.mp4": 130 << 20, "notes.zip": 50 << 20, "members.zip": 5 << 20, "small.zip": 3 << 20, "night.zip": 3 << 20, "garden-film.mkv": 12 << 20 };
// For the built-in browser: two scripts it has to block, a file only for those with the page's cookie, a video.
const PAGE = `<!doctype html><meta name=viewport content="width=device-width"><title>Test page</title>
<body style="font:20px sans-serif;padding:16px"><h1>Files</h1><p id=ran>checking</p>
<ins class="adsbygoogle ad-banner" data-ad-client="x" data-ad-slot="1" style="display:block;background:gold;padding:20px">advert</ins>
<p><a href="/members.zip">Members file</a></p><video src="/clip.mp4" width=200 height=80 preload=auto></video>
<script src="https://www.googletagmanager.com/gtag/js?id=G-TEST"></script>
<script src="https://securepubads.g.doubleclick.net/tag/js/gpt.js"></script>
<script>onload=()=>{ran.textContent=(window.google_tag_manager||window.googletag?.pubads)?"scripts ran":"scripts stopped"}</script>`;

// For the README's pictures (tour.py): a page as people know them, with two adverts that must not show.
const hill = (a, b, c) => `<svg viewBox="0 0 360 200" style="width:100%;border-radius:16px;display:block"><defs><linearGradient id="${a.slice(1)}" x2="0" y2="1"><stop stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs><rect width="360" height="200" fill="url(#${a.slice(1)})"/><circle cx="270" cy="62" r="26" fill="#fff" opacity=".85"/><path d="M0 150q90-70 180-18t180-30v98H0z" fill="${c}"/><path d="M0 178q110-50 210-14t150-16v52H0z" fill="#0b1a14" opacity=".35"/></svg>`;
const GARDEN = `<!doctype html><meta name=viewport content="width=device-width"><title>The garden diary</title>
<style>body{font:16px/1.5 sans-serif;margin:0;padding:20px;color:#1b1f2a}h1{font-size:28px;line-height:1.2;margin:4px 0 14px}small{color:#6b7280}p{margin:14px 0}.ad-banner{background:gold;padding:50px;margin:16px 0}</style>
<small>Spring issue</small><h1>What grows after the rain</h1>${hill("#7cc5ff", "#dff3ff", "#4f9d69")}
<ins class="adsbygoogle ad-banner" data-ad-client="x" data-ad-slot="1" style="display:block">advert</ins>
<p>Three warm nights were enough. The beans have climbed past the fence, and the pond has its first visitors.</p>
<p><a href="/garden-film.mkv">Watch the film</a> or read on.</p>${hill("#ffb37c", "#ffe9d6", "#a5623f")}
<ins class="adsbygoogle ad-banner" data-ad-client="x" data-ad-slot="2" style="display:block">advert</ins>
<p>By noon the light had reached the far beds.</p>
<script src="https://www.googletagmanager.com/gtag/js?id=G-TEST"></script><script src="https://securepubads.g.doubleclick.net/tag/js/gpt.js"></script>`;

const ASK = `<!doctype html><meta name=viewport content="width=device-width"><title>Questions</title><p id=a>-<p id=b>-<p id=c>-
<script>onload = () => setTimeout(() => {
  a.textContent = "rain: " + confirm("Is it raining?");
  setTimeout(() => {
    b.textContent = "now: " + confirm("And now?");
    setTimeout(() => { c.textContent = "name: " + prompt("What is your name?", ""); }, 1500);
  }, 1500);
}, 500);</script>`;

const block = Buffer.alloc(1 << 20);
for (let i = 0, x = 1; i < block.length; i++) block[i] = (x = (x * 48271) % 2147483647) & 255;
const served = {};
let offered = false;

// A torrent, its tracker and the one peer that has it, at the address the emulator knows this computer by.
const FILM = "garden-film.mkv";
const PIECE = 256 << 10;
const sha1 = (...parts) => parts.reduce((h, p) => h.update(p), createHash("sha1")).digest();
const part = (at, length) => block.subarray(at % block.length, (at % block.length) + length);
const pieces = Buffer.concat(Array.from({ length: SIZES[FILM] / PIECE }, (_, n) => sha1(part(n * PIECE, PIECE))));
const info = Buffer.concat([
  Buffer.from(`d6:lengthi${SIZES[FILM]}e4:name${FILM.length}:${FILM}12:piece lengthi${PIECE}e6:pieces${pieces.length}:`), pieces, Buffer.from("e"),
]);
const ANNOUNCE = "http://10.0.2.2:9000/announce";
const TORRENT = Buffer.concat([Buffer.from(`d8:announce${ANNOUNCE.length}:${ANNOUNCE}4:info`), info, Buffer.from("e")]);

net.createServer((peer) => {
  let got = Buffer.alloc(0);
  let met = false;
  const message = (id, ...body) => {
    const all = Buffer.concat([Buffer.from([id]), ...body]);
    const size = Buffer.alloc(4);
    size.writeUInt32BE(all.length);
    peer.write(Buffer.concat([size, all]));
  };
  peer.on("error", () => {});
  peer.on("data", (d) => {
    got = Buffer.concat([got, d]);
    if (!met) {
      if (got.length < 68) return;
      met = true;
      got = got.subarray(68);
      peer.write(Buffer.concat([Buffer.from("\x13BitTorrent protocol", "latin1"), Buffer.alloc(8), sha1(info), Buffer.from("-PR0001-abcdefghijkl")]));
      message(5, Buffer.alloc(pieces.length / 20 / 8, 255));
      message(1);
    }
    while (got.length >= 4 && got.length >= 4 + got.readUInt32BE(0)) {
      const m = got.subarray(4, 4 + got.readUInt32BE(0));
      got = got.subarray(4 + m.length);
      if (m[0] !== 6) continue;
      const [piece, from, length] = [1, 5, 9].map((at) => m.readUInt32BE(at));
      // Slowly enough to be seen.
      setTimeout(() => peer.writable && message(7, m.subarray(1, 9), part(piece * PIECE + from, length)), 400);
    }
  });
}).listen(6881, "127.0.0.1");

const files = (req, res) => {
  const name = req.url.slice(1);
  if (name.startsWith("announce")) {
    return res.end(Buffer.concat([Buffer.from("d8:intervali60e5:peers6:"), Buffer.from([10, 0, 2, 2, 6881 >> 8, 6881 & 255]), Buffer.from("e")]));
  }
  // GitHub's answer about this repository's releases, and the newer version's APK beside app.apk.
  if (name === "offer") offered = true;
  if (name === "releases" && !offered) return res.end("[]");
  if (name === "releases") {
    const size = statSync("newer.apk").size;
    const digest = "sha256:" + createHash("sha256").update(readFileSync("newer.apk")).digest("hex");
    const asset = (v) => ({ name: `Prism-Relay_${v}_android.apk`, size, digest, browser_download_url: "http://127.0.0.1:9001/newer.apk" });
    return res.end(JSON.stringify([{ assets: [{ name: "Prism-Relay_1.0.0_x64-setup.exe", size: 1 }] }, { assets: [asset("0.9.0"), asset("99.0.0")] }]));
  }
  if (name === "newer.apk") return createReadStream("newer.apk").pipe(res.writeHead(200));
  if (name === "garden-film.torrent") return res.writeHead(200, { "content-type": "application/x-bittorrent" }).end(TORRENT);
  if (name.startsWith("page")) {
    console.log("page:", req.url);
    return res.writeHead(200, { "content-type": "text/html", "set-cookie": "member=7" })
      .end(name.includes("private") ? PAGE.replace("Test page", "Private test page").replace("Files", "Private test page") : PAGE);
  }
  if (name === "ask") return res.writeHead(200, { "content-type": "text/html" }).end(ASK);
  if (name === "garden") return res.writeHead(200, { "content-type": "text/html; charset=utf-8" }).end(GARDEN);
  if (name === "clip.mp4") return res.writeHead(200, { "content-type": "video/mp4" }).end(block.subarray(0, 1000));
  if (name === "members.zip") console.log("members.zip asked for, cookie:", !!req.headers.cookie);
  if (name === "members.zip" && !req.headers.cookie?.includes("member=7")) return res.writeHead(403).end();
  if (name === "stats" || name === "offer") return res.end(JSON.stringify(served));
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

/**
 * Prism relay: a streaming, Range-aware download proxy on Cloudflare Workers.
 * Settings › Proxy › Cloudflare Worker relay sends every HTTP(S) download through it.
 *
 *   GET /?url=<encoded link>        key in the x-proxy-key header (what Prism sends)
 *   GET /?key=<KEY>&url=<...>       key in the address (for a browser or another app)
 *
 * Redirects are followed here one by one: cookies and logins go only to the site they were sent
 * for, and every address on the way must be in ALLOWED_HOSTS (when that is set).
 *
 * Every request (each download segment) follows the link's redirects again, so expiring
 * signed CDN links never go stale when a download resumes.
 *
 * Speed checks, to find which leg is slow when the relay is slower than a direct download:
 *   GET /?key=<KEY>&url=<link>&test=1   Cloudflare → file host: the Worker downloads up to
 *                                       32 MB of the link for up to 8 s and reports the speed
 *   GET /?key=<KEY>&test=down           Cloudflare → you: a 100 MB file of zeros to download
 * Every answer also carries x-relay-colo, the Cloudflare data centre that served it.
 *
 * Beta, torrents: a WebSocket to /tcp?host=<host>&port=<port> becomes a TCP connection to
 * that host (Prism's "Torrents too" setting). The Worker sends "ok" once it is open, then
 * passes the bytes both ways. Off unless TCP_TUNNEL is "on".
 *
 * Settings › Variables and Secrets:
 *   KEY            (secret, required)  the key Prism sends
 *   ALLOWED_HOSTS  (text, optional)    comma list, e.g. "github.com,.githubusercontent.com";
 *                                      a leading dot allows all subdomains. Empty = any host.
 *                                      (Downloads only; torrent peers can be anywhere.)
 *   TCP_TUNNEL     (text, optional)    "on" lets torrents through (experimental).
 *
 * The torrent tunnel is for testing only: it is not stable, and carrying BitTorrent traffic through
 * Cloudflare is very likely against Cloudflare's terms; they may suspend the account that runs it.
 */

import { connect } from "cloudflare:sockets";

const FORWARD_REQ = [
  "range", "if-range", "if-none-match", "if-modified-since", "user-agent", "accept",
  "accept-language", "referer", "cookie", "authorization",
];
const FORWARD_RES = [
  "content-type", "content-length", "content-range", "accept-ranges", "content-disposition",
  "etag", "last-modified", "content-md5", "x-ms-blob-content-md5", "x-goog-hash", "retry-after", "www-authenticate",
];

export default {
  async fetch(req, env) {
    try {
      return await handle(req, env);
    } catch (e) {
      // Say what went wrong instead of Cloudflare's bare "Error 1101".
      return text(500, `worker error: ${e && e.stack ? e.stack : e}`, { "x-relay-error": "exception" });
    }
  },
};

async function handle(req, env) {
  {
    if (req.method !== "GET" && req.method !== "HEAD") {
      return text(405, "method not allowed", { allow: "GET, HEAD" });
    }

    const u = new URL(req.url);
    const key = u.searchParams.get("key") ?? req.headers.get("x-proxy-key") ?? "";
    const expected = await secret(env.KEY);
    if (!expected || !safeEqual(key, expected)) return text(403, "forbidden", { "x-relay-error": "key" });

    if ((req.headers.get("upgrade") ?? "").toLowerCase() === "websocket") {
      if (!u.pathname.endsWith("/tcp")) return text(404, "not found");
      if (String(env.TCP_TUNNEL ?? "").toLowerCase() !== "on") {
        return text(403, "the TCP tunnel is off (set TCP_TUNNEL to on)", { "x-relay-error": "tunnel-off" });
      }
      return tunnel(u);
    }

    if (u.searchParams.get("test") === "down") return downTest(req, u);

    let target;
    try {
      target = new URL(u.searchParams.get("url") ?? "");
    } catch {
      return text(400, "missing or invalid ?url=");
    }
    if (target.protocol !== "https:" && target.protocol !== "http:") return text(400, "only http(s) urls");
    if (!hostAllowed(target.hostname, env.ALLOWED_HOSTS)) return text(403, "host not allowed", { "x-relay-error": "host" });

    const fwd = new Headers();
    for (const k of FORWARD_REQ) {
      const v = req.headers.get(k);
      if (v) fwd.set(k, v);
    }
    // Raw bytes only: a compressed body breaks Content-Length and byte ranges.
    fwd.set("accept-encoding", "identity");

    if (u.searchParams.get("test") === "1") return upTest(req, target, fwd, env.ALLOWED_HOSTS);

    const started = Date.now();
    let up, finalUrl;
    try {
      ({ up, finalUrl } = await follow(target, req.method, fwd, env.ALLOWED_HOSTS));
    } catch (e) {
      if (e instanceof HostNotAllowed) return text(403, "redirect target host not allowed", { "x-relay-error": "host" });
      return text(502, `upstream fetch failed: ${e.message}`, { "x-relay-error": "upstream" });
    }

    const out = new Headers();
    for (const k of FORWARD_RES) {
      const v = up.headers.get(k);
      if (v) out.set(k, v);
    }
    // A file name when the source sends none, or only a bare "attachment".
    if (up.ok && !/filename/i.test(out.get("content-disposition") ?? "")) {
      out.set("content-disposition", attachment(filenameFrom(finalUrl) ?? filenameFrom(target) ?? "download"));
    }
    // no-transform stops Cloudflare from compressing the body on the way out.
    out.set("cache-control", "private, no-store, no-transform");
    out.set("x-upstream-host", finalUrl.hostname);
    // Where the redirects ended: Prism sends the other segments there, not back to a one-time
    // link (devuploads "dl_go" links refuse a second use and the download would stall).
    out.set("x-relay-final-url", finalUrl.toString());
    out.set("x-relay-colo", colo(req));
    // Time until the file host answered (redirects included).
    out.set("server-timing", `upstream;dur=${Date.now() - started}`);

    // Streamed straight through: nothing is buffered, so the file's size doesn't matter.
    return new Response(req.method === "HEAD" ? null : up.body, { status: up.status, headers: out });
  }
}

class HostNotAllowed extends Error {}

const MAX_REDIRECTS = 20;

/**
 * Keeps Cloudflare's cache out of the way. For a file it may cache (.zip, .iso, .bin…), it asks
 * the server for the whole file the first time, so the first range came back as 200 with
 * all of it. Workers deployed with a compatibility date before 2024-11-11 refuse the option.
 */
const NO_CACHE = (() => {
  try {
    new Request("https://example.com/", { cache: "no-store" });
    return { cache: "no-store" };
  } catch {
    return {};
  }
})();

/**
 * Fetches `url`, following redirects. fetch() can follow them itself, but then it sends the
 * Cookie header on to whatever site the redirect points to; here a login stays with its site.
 */
async function follow(url, method, headers, allowed) {
  headers = new Headers(headers);
  for (let hops = 0; ; hops++) {
    const up = await fetch(url.toString(), { method, headers, redirect: "manual", ...NO_CACHE });
    const location = [301, 302, 303, 307, 308].includes(up.status) ? up.headers.get("location") : null;
    if (!location) return { up, finalUrl: url };
    if (hops >= MAX_REDIRECTS) throw new Error("too many redirects");
    const next = new URL(utf8(location), url);
    if (next.protocol !== "https:" && next.protocol !== "http:") throw new Error("redirect to an unsupported address");
    if (!hostAllowed(next.hostname, allowed)) throw new HostNotAllowed();
    if (!sameSite(url, next)) {
      headers.delete("cookie");
      headers.delete("authorization");
    }
    await up.body?.cancel();
    url = next;
  }
}

/** The same server, or its https address after its http one. */
function sameSite(from, to) {
  return from.origin === to.origin ||
    (from.hostname === to.hostname && from.protocol === "http:" && to.protocol === "https:" && !from.port && !to.port);
}

/** A Location with raw UTF-8 in it, if it was read byte by byte. */
function utf8(s) {
  if (!/[\x80-\xff]/.test(s) || /[^\x00-\xff]/.test(s)) return s;
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(Uint8Array.from(s, (c) => c.charCodeAt(0)));
  } catch {
    return s;
  }
}

function colo(req) {
  return String(req.cf?.colo ?? "?");
}

/** Cloudflare → file host: download part of the link inside the Worker and time it. */
async function upTest(req, target, fwd, allowed) {
  const LIMIT_BYTES = 32 * 1024 * 1024;
  const LIMIT_MS = 8000;
  const t0 = Date.now();
  let up, finalUrl;
  try {
    ({ up, finalUrl } = await follow(target, "GET", fwd, allowed));
  } catch (e) {
    if (e instanceof HostNotAllowed) return text(403, "redirect target host not allowed", { "x-relay-error": "host" });
    return text(502, `upstream fetch failed: ${e.message}`, { "x-relay-error": "upstream" });
  }
  const ttfb = Date.now() - t0;
  let bytes = 0;
  const t1 = Date.now();
  if (up.body) {
    const reader = up.body.getReader();
    try {
      while (bytes < LIMIT_BYTES && Date.now() - t1 < LIMIT_MS) {
        const { value, done } = await reader.read();
        if (done) break;
        bytes += value.byteLength;
      }
    } finally {
      reader.cancel().catch(() => {});
    }
  }
  const secs = Math.max((Date.now() - t1) / 1000, 0.001);
  const mbps = bytes / secs / (1024 * 1024);
  const cf = req.cf ?? {};
  const lines = [
    `Cloudflare -> file host: ${mbps.toFixed(2)} MB/s (${(mbps * 8.39).toFixed(1)} Mbit/s)`,
    `  ${(bytes / 1048576).toFixed(1)} MB in ${secs.toFixed(1)} s on one connection; first answer after ${ttfb} ms`,
    `  upstream status ${up.status}, host ${finalUrl.hostname}, server "${up.headers.get("server") ?? "?"}"`,
    `  size ${up.headers.get("content-length") ?? "unknown"}, ranges "${up.headers.get("accept-ranges") ?? "not advertised"}"`,
    `Worker ran in data centre ${colo(req)}`,
    `You reached it from ${cf.country ?? "?"}, network ${cf.asOrganization ?? "?"} (AS${cf.asn ?? "?"})`,
    ``,
    `Now open the same Worker with ?key=...&test=down and note the browser's download speed.`,
  ];
  return text(200, lines.join("\n"), { "cache-control": "no-store", "x-relay-colo": colo(req) });
}

/** Cloudflare → you: zeros, so the file host plays no part. */
function downTest(req, u) {
  const MB = 1024 * 1024;
  const total = Math.min(Math.max(Number(u.searchParams.get("mb")) || 100, 1), 1024);
  let sent = 0;
  const body = new ReadableStream({
    pull(c) {
      if (sent >= total) return c.close();
      sent++;
      c.enqueue(new Uint8Array(MB));
    },
  });
  return new Response(req.method === "HEAD" ? null : body, {
    headers: {
      "content-type": "application/octet-stream",
      "content-length": String(total * MB),
      "content-disposition": `attachment; filename="relay-speed-${total}MB.bin"`,
      "cache-control": "private, no-store, no-transform",
      "x-relay-colo": colo(req),
    },
  });
}

/** One TCP connection carried over a WebSocket. */
function tunnel(u) {
  const host = (u.searchParams.get("host") ?? "").replace(/^\[|\]$/g, "");
  const port = Number(u.searchParams.get("port"));
  if (!host || !Number.isInteger(port) || port < 1 || port > 65535 || port === 25) {
    return text(400, "bad host or port");
  }
  const [client, server] = Object.values(new WebSocketPair());
  server.accept();
  (async () => {
    let socket;
    try {
      socket = connect({ hostname: host, port });
      await socket.opened;
    } catch (e) {
      safeClose(server, 1011, "connect failed");
      return;
    }
    const writer = socket.writable.getWriter();
    // Binary messages can arrive as an ArrayBuffer, a typed array or a Blob; the chain keeps
    // them in order while a Blob is read.
    let chain = Promise.resolve();
    server.addEventListener("message", (e) => {
      if (typeof e.data === "string") return;
      const d = e.data;
      chain = chain
        .then(async () => writer.write(
          d instanceof ArrayBuffer ? new Uint8Array(d)
            : ArrayBuffer.isView(d) ? new Uint8Array(d.buffer, d.byteOffset, d.byteLength)
            : new Uint8Array(await d.arrayBuffer()),
        ))
        .catch(() => {});
    });
    const end = () => {
      writer.close().catch(() => {});
      socket.close().catch(() => {});
    };
    server.addEventListener("close", end);
    server.addEventListener("error", end);
    server.send("ok");
    const reader = socket.readable.getReader();
    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        server.send(value);
      }
    } catch {
      // The peer went away.
    }
    safeClose(server, 1000, "closed");
  })();
  return new Response(null, { status: 101, webSocket: client });
}

/** A plain secret or text variable is a string; a Secrets Store binding has an async get(). */
async function secret(v) {
  if (v && typeof v === "object" && typeof v.get === "function") v = await v.get();
  return v == null ? "" : String(v).trim();
}

function safeClose(ws, code, reason) {
  try {
    ws.close(code, reason);
  } catch {
    // Already closed.
  }
}

function text(status, body, extra = {}) {
  return new Response(body + "\n", { status, headers: { "content-type": "text/plain; charset=utf-8", ...extra } });
}

function safeEqual(a, b) {
  const ea = new TextEncoder().encode(a);
  const eb = new TextEncoder().encode(b);
  let diff = ea.length ^ eb.length;
  for (let i = 0; i < Math.max(ea.length, eb.length); i++) diff |= (ea[i] ?? 0) ^ (eb[i] ?? 0);
  return diff === 0;
}

function hostAllowed(host, list) {
  if (!list || !list.trim()) return true;
  host = host.toLowerCase();
  return list.split(",").map((s) => s.trim().toLowerCase()).filter(Boolean).some((rule) =>
    rule.startsWith(".") ? host === rule.slice(1) || host.endsWith(rule) : host === rule
  );
}

function filenameFrom(url) {
  const last = url.pathname.split("/").filter(Boolean).pop();
  if (!last) return null;
  try {
    return decodeURIComponent(last);
  } catch {
    return last;
  }
}

function attachment(name) {
  const ascii = name.replace(/[^\x20-\x7e]/g, "_").replace(/["\\]/g, "_");
  return `attachment; filename="${ascii}"; filename*=UTF-8''${encodeURIComponent(name)}`;
}

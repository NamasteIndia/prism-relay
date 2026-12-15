/**
 * Prism relay: a streaming, Range-aware download proxy on Cloudflare Workers.
 * Settings › Proxy › Cloudflare Worker relay sends every HTTP(S) download through it.
 *
 *   GET /?url=<encoded link>        key in the x-proxy-key header (what Prism sends)
 *   GET /?key=<KEY>&url=<...>       key in the address (for a browser or another app)
 *
 * Every request (each download segment) follows the link's redirects again, so expiring
 * signed CDN links never go stale when a download resumes.
 *
 * Settings › Variables and Secrets:
 *   KEY            (secret, required)  the key Prism sends
 *   ALLOWED_HOSTS  (text, optional)    comma list, e.g. "github.com,.githubusercontent.com";
 *                                      a leading dot allows all subdomains. Empty = any host.
 */

const FORWARD_REQ = [
  "range", "if-range", "if-none-match", "if-modified-since", "user-agent", "accept",
  "accept-language", "referer", "cookie", "authorization",
];
const FORWARD_RES = [
  "content-type", "content-length", "content-range", "accept-ranges", "content-disposition",
  "etag", "last-modified", "content-md5", "retry-after", "www-authenticate",
];

export default {
  async fetch(req, env) {
    if (req.method !== "GET" && req.method !== "HEAD") {
      return text(405, "method not allowed", { allow: "GET, HEAD" });
    }

    const u = new URL(req.url);
    const key = u.searchParams.get("key") ?? req.headers.get("x-proxy-key") ?? "";
    if (!env.KEY || !safeEqual(key, env.KEY)) return text(403, "forbidden", { "x-relay-error": "key" });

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

    let up;
    try {
      up = await fetch(target.toString(), { method: req.method, headers: fwd, redirect: "follow" });
    } catch (e) {
      return text(502, `upstream fetch failed: ${e.message}`, { "x-relay-error": "upstream" });
    }

    // Redirects are followed above, but the final hop still has to be allowed.
    const finalUrl = new URL(up.url || target.toString());
    if (!hostAllowed(finalUrl.hostname, env.ALLOWED_HOSTS)) return text(403, "redirect target host not allowed", { "x-relay-error": "host" });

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

    // Streamed straight through: nothing is buffered, so the file's size doesn't matter.
    return new Response(req.method === "HEAD" ? null : up.body, { status: up.status, headers: out });
  },
};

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

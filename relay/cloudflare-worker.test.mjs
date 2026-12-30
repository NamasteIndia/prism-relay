// node --test relay/   The Worker against local servers (Node has the same fetch API).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import http from "node:http";
import { after, before, test } from "node:test";

const source = readFileSync(new URL("./cloudflare-worker.js", import.meta.url), "utf8")
  .replace('import { connect } from "cloudflare:sockets";', "const connect = undefined;");
const worker = (await import(`data:text/javascript,${encodeURIComponent(source)}`)).default;

/** Requests each server got. */
const seen = { site: [], cdn: [] };
let site, cdn;

function listen(handler) {
  return new Promise((resolve) => {
    const s = http.createServer(handler).listen(0, "127.0.0.1", () => resolve(s));
  });
}
const base = (s, host = "127.0.0.1") => `http://${host}:${s.address().port}`;

before(async () => {
  cdn = await listen((req, res) => {
    seen.cdn.push(req.headers);
    res.writeHead(200, { "x-ms-blob-content-md5": "abc==" });
    res.end("file");
  });
  site = await listen((req, res) => {
    seen.site.push(req.headers);
    const to = { "/away": `${base(cdn)}/f.bin`, "/here": "/file.bin", "/loop": "/loop", "/odd": "ftp://x/y" }[req.url];
    if (to) res.writeHead(302, { location: to }).end();
    else res.end("own file");
  });
});
after(() => {
  site.close();
  cdn.close();
});

const ask = (url, env = {}) =>
  worker.fetch(
    new Request(`https://relay.example/?url=${encodeURIComponent(url)}`, {
      headers: { "x-proxy-key": "k", cookie: "sid=secret", authorization: "Basic dTpw", range: "bytes=0-" },
    }),
    { KEY: "k", ...env },
  );

test("a redirect to another site doesn't get the login", async () => {
  const r = await ask(`${base(site)}/away`);
  assert.equal(await r.text(), "file");
  assert.equal(r.headers.get("x-relay-final-url"), `${base(cdn)}/f.bin`);
  assert.equal(r.headers.get("x-ms-blob-content-md5"), "abc==");
  assert.equal(seen.site.at(-1).cookie, "sid=secret");
  const got = seen.cdn.at(-1);
  assert.equal(got.cookie, undefined);
  assert.equal(got.authorization, undefined);
  assert.equal(got.range, "bytes=0-");
});

test("a redirect within the site keeps it", async () => {
  const r = await ask(`${base(site)}/here`);
  assert.equal(await r.text(), "own file");
  assert.equal(r.headers.get("x-relay-final-url"), `${base(site)}/file.bin`);
  assert.equal(seen.site.at(-1).cookie, "sid=secret");
  assert.equal(seen.site.at(-1).authorization, "Basic dTpw");
});

test("a site that isn't allowed is never contacted", async () => {
  const before = seen.cdn.length;
  const r = await ask(`${base(site, "localhost")}/away`, { ALLOWED_HOSTS: "localhost" });
  assert.equal(r.status, 403);
  assert.equal(r.headers.get("x-relay-error"), "host");
  assert.equal(seen.cdn.length, before);
});

test("endless and odd redirects end", async () => {
  for (const path of ["/loop", "/odd"]) {
    const r = await ask(base(site) + path);
    assert.equal(r.status, 502);
    assert.equal(r.headers.get("x-relay-error"), "upstream");
  }
});

test("Cloudflare's cache is left out, or the first range gets the whole file", async (t) => {
  const real = globalThis.fetch;
  t.after(() => (globalThis.fetch = real));
  let option;
  globalThis.fetch = (url, init) => {
    option = init.cache;
    return real(url, init);
  };
  await ask(`${base(site)}/file.bin`);
  assert.equal(option, "no-store");
});

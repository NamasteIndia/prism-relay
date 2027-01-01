import { describe, expect, it } from "vitest";
import { activeRegion, pairingLink, REGIONS, regionUrlExample, relayAddress, relayTone, relayUse, regionsToAsk, withRegionUrl } from "./relay";
import type { DownloadItem, RelayStatus, Settings } from "./types";

declare const process: { getBuiltinModule(id: "node:fs"): { readFileSync(path: URL, encoding: "utf8"): string } };

const on = { proxy: { relayEnabled: true, relayUrl: "https://r.example.workers.dev" } } as unknown as Settings;
const off = { proxy: { relayEnabled: false, relayUrl: "https://r.example.workers.dev" } } as unknown as Settings;
const item = (over: Partial<DownloadItem>) => ({ kind: "http", ...over }) as DownloadItem;

describe("relayUse", () => {
  it("says what is true for a torrent", () => {
    expect(relayUse(item({ kind: "torrent", request: { torrentRoute: "relay" } }), on)?.used).toBe(true);
    expect(relayUse(item({ kind: "torrent", request: { torrentRoute: "direct" } }), on)).toMatchObject({ used: false, text: "Not used: torrents connect directly to peers" });
    // One that hasn't run yet: not known.
    expect(relayUse(item({ kind: "torrent", request: {} }), on)).toBeNull();
  });

  it("says what is true for a file", () => {
    expect(relayUse(item({ server: { relayColo: "SIN", viaProxy: true } }), on)).toMatchObject({ used: true, text: "Cloudflare relay (SIN)" });
    expect(relayUse(item({ server: { ip: "192.0.2.1" } }), on)?.text).toContain("connected directly");
    expect(relayUse(item({ request: { relayBypassed: true }, server: { ip: "192.0.2.1" } }), on)?.text).toContain("didn't work");
    expect(relayUse(item({ kind: "hls" }), on)?.text).toContain("can't carry");
    expect(relayUse(item({}), on)).toBeNull();
  });

  it("is quiet while the relay is off, except for what it carried", () => {
    expect(relayUse(item({ server: { ip: "192.0.2.1" } }), off)).toBeNull();
    expect(relayUse(item({ server: { relayColo: "SIN" } }), off)?.used).toBe(true);
  });
});

describe("regions", () => {
  const p = on.proxy;
  it("a region counts once it has an address, and stops when that is cleared", () => {
    expect(relayAddress({ ...p, relayRegion: "tokyo" })).toBe(p.relayUrl);
    const set = { ...p, ...withRegionUrl(p, "singapore", " https://sg.example.workers.dev/ ") };
    expect(activeRegion(set)?.country).toBe("SG");
    expect(relayAddress(set)).toBe("https://sg.example.workers.dev/");
    const cleared = { ...set, ...withRegionUrl(set, "singapore", "") };
    expect(activeRegion(cleared)).toBeUndefined();
    expect(relayAddress(cleared)).toBe(p.relayUrl);
  });

  it("one region's address tells where the others are", () => {
    const urls = (q: Settings["proxy"]) => Object.fromEntries(regionsToAsk(q).map((r) => [r.id, r.url]));
    expect(urls(p)).toMatchObject({ "": p.relayUrl, tokyo: "https://prism-relay-tokyo.example.workers.dev/" });
    // The copies may be in another account than the main Worker.
    const other = { ...p, relayRegions: [{ id: "tokyo", url: "https://prism-relay-tokyo.second.workers.dev" }] };
    expect(urls(other)).toMatchObject({ "": p.relayUrl, tokyo: "https://prism-relay-tokyo.second.workers.dev", london: "https://prism-relay-london.second.workers.dev/" });
    // An address of one's own says nothing about the others, and none is guessed.
    expect(regionsToAsk({ ...p, relayUrl: "https://relay.example.com/" }).map((r) => r.id)).toEqual([""]);
  });

  it("a phone gets the Worker, its key and the regions", () => {
    const q = { ...p, relayKey: "a+b &c", relayRegions: [{ id: "tokyo", url: "https://prism-relay-tokyo.example.workers.dev" }, { id: "paris", url: "https://paris.example.com/" }], relayRegion: "tokyo" };
    const url = new URL(pairingLink(q));
    expect(url.protocol + url.host).toBe("prism-relay:pair");
    expect(Object.fromEntries(url.searchParams)).toEqual({ u: p.relayUrl, k: "a+b &c", a: "example", c: "tokyo", x: "paris https://paris.example.com/", r: "tokyo" });
  });

  it("each region is an environment in relay/wrangler.toml", () => {
    const toml = process.getBuiltinModule("node:fs").readFileSync(new URL("../../../relay/wrangler.toml", import.meta.url), "utf8");
    expect([...toml.matchAll(/^\[env\.([a-z-]+)\]/gm)].map((m) => m[1])).toEqual(REGIONS.map((r) => r.id));
    expect(regionUrlExample(p, "singapore")).toBe("https://prism-relay-singapore.example.workers.dev/");
  });
});

it("a busy relay is neither gone nor quick", () => {
  expect(relayTone({ state: "ok", busy: true, pingMs: null } as RelayStatus)).toBe("fair");
});

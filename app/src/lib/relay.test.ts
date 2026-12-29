import { describe, expect, it } from "vitest";
import { relayTone, relayUse } from "./relay";
import type { DownloadItem, RelayStatus, Settings } from "./types";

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

it("a busy relay is neither gone nor quick", () => {
  expect(relayTone({ state: "ok", busy: true, pingMs: null } as RelayStatus)).toBe("fair");
});

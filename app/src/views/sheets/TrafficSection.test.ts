import { describe, expect, it } from "vitest";
import { sumOf } from "./TrafficSection";

describe("sumOf", () => {
  it("adds up one direction of links, torrents and the whole device", () => {
    const p = { key: "2026-12-30", link: { received: 5, sent: 1 }, torrent: { received: 7, sent: 2 }, device: { received: 11, sent: 4 } };
    expect(sumOf(p, "received")).toBe(23);
    expect(sumOf(p, "sent")).toBe(7);
  });
});

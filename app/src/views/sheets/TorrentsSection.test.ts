import { expect, it } from "vitest";
import type { Settings } from "../../lib/types";
import { seedingOn } from "./TorrentsSection";

it("reads the seeding switch, and older settings that only had a ratio", () => {
  const on = (c: Partial<Settings["connection"]>) => seedingOn(c as Settings["connection"]);
  expect([on({}), on({ torrentSeedRatio: 0 }), on({ torrentSeeding: null, torrentSeedRatio: 2 })]).toEqual([false, false, true]);
  expect([on({ torrentSeeding: true, torrentSeedRatio: 0 }), on({ torrentSeeding: false, torrentSeedRatio: 2 })]).toEqual([true, false]);
});

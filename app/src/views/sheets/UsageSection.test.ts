import { describe, expect, it } from "vitest";
import { groupings, rangeDays, usageKeys } from "./UsageSection";

describe("resource usage", () => {
  it("knows the days of each range", () => {
    const now = new Date(2026, 11, 29, 14);
    expect(rangeDays("today", now)).toEqual({ from: "2026-12-29", to: "2026-12-29" });
    expect(rangeDays("week", now)).toEqual({ from: "2026-12-23", to: "2026-12-29" });
    expect(rangeDays("month", now)).toEqual({ from: "2026-11-30", to: "2026-12-29" });
    expect(rangeDays("year", now)).toEqual({ from: "2026-01-01", to: "2026-12-29" });
  });

  it("has a column for every hour, day or month, also the empty ones", () => {
    const hours = usageKeys("2026-12-29", "2026-12-29", "hour");
    expect([hours.length, hours[0], hours[23]]).toEqual([24, "2026-12-29T00", "2026-12-29T23"]);
    expect(usageKeys("2026-02-27", "2026-03-02", "day")).toEqual(["2026-02-27", "2026-02-28", "2026-03-01", "2026-03-02"]);
    expect(usageKeys("2026-10-31", "2026-12-01", "month")).toEqual(["2026-10", "2026-11", "2026-12"]);
  });

  it("offers only columns that stay readable", () => {
    expect(groupings("2026-12-29", "2026-12-29")).toEqual(["hour"]);
    expect(groupings("2026-12-27", "2026-12-29")).toEqual(["hour", "day"]);
    expect(groupings("2026-11-01", "2026-12-29")).toEqual(["day", "month"]);
    expect(groupings("2025-01-01", "2026-12-29")).toEqual(["month"]);
  });
});

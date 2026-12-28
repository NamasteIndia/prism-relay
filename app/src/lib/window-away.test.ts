import { expect, it } from "vitest";
import { watchWindowAway } from "./window-away";

it("marks the page while another window is in use", () => {
  const classes = new Set<string>();
  const win = Object.assign(new EventTarget(), {
    document: { hasFocus: () => false, documentElement: { classList: { add: (c: string) => classes.add(c), remove: (c: string) => classes.delete(c) } } },
  });
  const stop = watchWindowAway(win as unknown as Window);
  expect([...classes]).toEqual(["win-away"]);
  win.dispatchEvent(new Event("focus"));
  expect(classes.size).toBe(0);
  win.dispatchEvent(new Event("blur"));
  expect(classes.size).toBe(1);
  stop();
  win.dispatchEvent(new Event("focus"));
  expect(classes.size).toBe(1);
});

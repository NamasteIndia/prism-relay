import { flushSync } from "react-dom";

/** Nothing should move: nobody sees it, or motion is reduced. */
export const still = () => document.hidden || document.documentElement.classList.contains("reduce-motion") || !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

/** Makes a change of the page, with the browser blending the list from before into the one after
 *  (glass.css, "view changes"). Right away where that isn't available or motion is reduced. */
export function smoothly(change: () => void) {
  if (still() || typeof document.startViewTransition !== "function") return change();
  // A transition that gives way to the next one rejects these; the change is made all the same.
  const v = document.startViewTransition(() => flushSync(change));
  v.ready.catch(() => {});
  v.finished.catch(() => {});
}

/** Cards light up under the pointer: tells them where it is (`--mx`, `--my`), once a frame at most.
 *  Costs nothing while the pointer rests. */
export function followPointer(win: Window = window) {
  let last: PointerEvent | null = null;
  const place = () => {
    const e = last;
    last = null;
    const card = e && (e.target as Element | null)?.closest?.<HTMLElement>(".card, .speedcard");
    if (!card || still()) return;
    const box = card.getBoundingClientRect();
    card.style.setProperty("--mx", `${Math.round(e.clientX - box.left)}px`);
    card.style.setProperty("--my", `${Math.round(e.clientY - box.top)}px`);
  };
  const move = (e: PointerEvent) => {
    if (e.pointerType === "touch") return;
    if (!last) win.requestAnimationFrame(place);
    last = e;
  };
  win.document.addEventListener("pointermove", move, { passive: true });
  return () => win.document.removeEventListener("pointermove", move);
}

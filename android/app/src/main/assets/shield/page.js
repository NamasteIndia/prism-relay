// Runs in every page: names its classes and ids, for the styles that hide the places ads leave.
"use strict";

// The app knows tabs by their sessions, extensions by numbers: this brings the two together.
if (window === window.top) browser.runtime.sendMessage("who").then((tab) => browser.runtime.sendNativeMessage("browser", { tab }));

const seen = new Set();
let first = true;
let timer = 0;

function look() {
  timer = 0;
  const classes = [];
  const ids = [];
  for (const e of document.querySelectorAll("[class],[id]")) {
    for (const c of e.classList) if (!seen.has(`.${c}`) && seen.add(`.${c}`)) classes.push(c);
    if (e.id && !seen.has(`#${e.id}`) && seen.add(`#${e.id}`)) ids.push(e.id);
    if (classes.length + ids.length > 4000) break;
  }
  if (first || classes.length || ids.length) browser.runtime.sendMessage({ classes, ids }).catch(() => {});
  first = false;
}

look();
document.addEventListener("DOMContentLoaded", look);
new MutationObserver(() => (timer ||= setTimeout(look, 400))).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "id"] });
browser.runtime.onMessage.addListener((m) => {
  if (m !== "again") return;
  seen.clear();
  first = true;
  look();
});

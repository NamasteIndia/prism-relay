// The part of the browser's blocking that runs inside GeckoView: asks the app (Shield.kt) about everything a page loads.
"use strict";

const port = browser.runtime.connectNative("browser");
const waiting = new Map();
let next = 1;

const ask = (question) =>
  new Promise((done) => {
    const id = next++;
    waiting.set(id, done);
    port.postMessage({ ...question, id });
  });

port.onMessage.addListener(async (m) => {
  if (m.what === "cookies") {
    // For a download, which the app makes itself.
    let all = [];
    try {
      all = await browser.cookies.getAll({ url: m.url, storeId: m.private ? "firefox-private" : "firefox-default" });
    } catch (e) {
      console.error(`no cookies: ${e}`);
    }
    port.postMessage({ what: "cookies", id: m.id, cookies: all.map((c) => `${c.name}=${c.value}`).join("; ") });
  } else if (m.what === "again") {
    for (const tab of await browser.tabs.query({})) browser.tabs.sendMessage(tab.id, "again").catch(() => {});
  } else {
    waiting.get(m.id)?.(m);
    waiting.delete(m.id);
  }
});

const pageOf = (d) => d.frameAncestors?.at(-1)?.url ?? d.documentUrl ?? d.originUrl ?? "";

browser.webRequest.onBeforeRequest.addListener(
  async (d) => {
    const answer = await ask({ what: "request", url: d.url, type: d.type, tab: d.tabId, get: d.method === "GET", page: d.type === "main_frame" ? "" : pageOf(d) });
    if (answer.cancel) return { cancel: true };
    return answer.url ? { redirectUrl: answer.url } : {};
  },
  { urls: ["http://*/*", "https://*/*", "ws://*/*", "wss://*/*"] },
  ["blocking"],
);

// Streams are told by what the server calls them, not only by their names.
browser.webRequest.onHeadersReceived.addListener(
  (d) => {
    const type = d.responseHeaders?.find((h) => h.name.toLowerCase() === "content-type")?.value ?? "";
    if (/mpegurl|dash\+xml/i.test(type) || (d.type === "media" && /^(video|audio)\/(?!mp2t)/i.test(type))) {
      port.postMessage({ what: "media", tab: d.tabId, url: d.url });
    }
  },
  { urls: ["http://*/*", "https://*/*"], types: ["media", "xmlhttprequest", "other"] },
  ["responseHeaders"],
);

browser.webNavigation.onCommitted.addListener((d) => {
  if (d.frameId === 0) port.postMessage({ what: "page", tab: d.tabId });
});

browser.runtime.onMessage.addListener(async (m, sender) => {
  if (m === "who") return sender.tab?.id;
  if (!sender.tab) return;
  const { css } = await ask({ what: "hide", url: sender.url, page: sender.tab.url, classes: m.classes, ids: m.ids });
  // As the user's own style: no page can forbid or override it.
  if (css) await browser.tabs.insertCSS(sender.tab.id, { code: css, frameId: sender.frameId, cssOrigin: "user", matchAboutBlank: true, runAt: "document_start" });
});

// The engine learns of the listeners above a moment later. It answers this after them, so from now on no page loads past them.
browser.tabs.query({}).finally(() => port.postMessage({ what: "listening" }));

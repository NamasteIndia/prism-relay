import { useEffect, useState } from "react";
import { api } from "./api";
import { countryName } from "../components/ServerFlag";
import { t } from "./i18n";
import { useApp } from "./store";
import type { DownloadItem, RegionPing, RelayStatus, Settings } from "./types";

/** Regions a copy of the Worker can run in. The names are the environments in relay/wrangler.toml. */
export const REGIONS: { id: string; country: string; city?: string }[] = [
  { id: "singapore", country: "SG" },
  { id: "tokyo", country: "JP", city: "Tokyo" },
  { id: "hong-kong", country: "HK" },
  { id: "seoul", country: "KR", city: "Seoul" },
  { id: "mumbai", country: "IN", city: "Mumbai" },
  { id: "sydney", country: "AU", city: "Sydney" },
  { id: "frankfurt", country: "DE", city: "Frankfurt" },
  { id: "london", country: "GB", city: "London" },
  { id: "us-east", country: "US", city: "Ashburn" },
  { id: "us-west", country: "US", city: "San Jose" },
  { id: "taipei", country: "TW", city: "Taipei" },
  { id: "jakarta", country: "ID", city: "Jakarta" },
  { id: "kuala-lumpur", country: "MY", city: "Kuala Lumpur" },
  { id: "doha", country: "QA", city: "Doha" },
  { id: "tel-aviv", country: "IL", city: "Tel Aviv" },
  { id: "auckland", country: "NZ", city: "Auckland" },
  { id: "paris", country: "FR", city: "Paris" },
  { id: "amsterdam", country: "NL", city: "Amsterdam" },
  { id: "brussels", country: "BE", city: "Brussels" },
  { id: "dublin", country: "IE", city: "Dublin" },
  { id: "madrid", country: "ES", city: "Madrid" },
  { id: "milan", country: "IT", city: "Milan" },
  { id: "zurich", country: "CH", city: "Zurich" },
  { id: "warsaw", country: "PL", city: "Warsaw" },
  { id: "stockholm", country: "SE", city: "Stockholm" },
  { id: "oslo", country: "NO", city: "Oslo" },
  { id: "helsinki", country: "FI", city: "Helsinki" },
  { id: "toronto", country: "CA", city: "Toronto" },
  { id: "mexico", country: "MX", city: "Mexico City" },
  { id: "sao-paulo", country: "BR", city: "São Paulo" },
  { id: "santiago", country: "CL", city: "Santiago" },
  { id: "johannesburg", country: "ZA", city: "Johannesburg" },
];

type Region = (typeof REGIONS)[number];
export const regionName = (r: Region) => (r.city ? `${r.city}, ${countryName(r.country)}` : countryName(r.country));

/** The address of a region's Worker, "" when it has none yet. */
export const regionUrl = (p: Settings["proxy"], id: string) => p.relayRegions?.find((r) => r.id === id)?.url.trim() ?? "";

/** The region in use; undefined = automatic, near the user. */
export const activeRegion = (p: Settings["proxy"]) => REGIONS.find((r) => r.id === p.relayRegion && regionUrl(p, r.id));

/** The address of the Worker in use, like `Proxy::relay_address` in the core. */
export const relayAddress = (p: Settings["proxy"]) => (p.relayRegion && regionUrl(p, p.relayRegion)) || p.relayUrl?.trim() || "";

/** What to save when a region's address was entered: it is used from now on; without one, automatic again. */
export function withRegionUrl(p: Settings["proxy"], id: string, url: string) {
  const rest = (p.relayRegions ?? []).filter((r) => r.id !== id);
  const u = url.trim();
  return u ? { relayRegions: [...rest, { id, url: u }], relayRegion: id } : { relayRegions: rest, relayRegion: p.relayRegion === id ? "" : (p.relayRegion ?? "") };
}

const accountOf = (url: string, name = "") => new RegExp(`^https://${name}[a-z0-9-]*\\.([a-z0-9-]+)\\.workers\\.dev(/|$)`, "i").exec(url.trim())?.[1];

/** The Cloudflare account (its workers.dev name) with the regions' copies: that of a region set up before,
 *  else the main Worker's. */
const regionAccount = (p: Settings["proxy"]) => p.relayRegions?.map((r) => accountOf(r.url, "prism-relay-")).find(Boolean) ?? accountOf(p.relayUrl ?? "");

/** The address wrangler gives a region's copy. */
export const regionUrlExample = (p: Settings["proxy"], id: string) => `https://prism-relay-${id}.${regionAccount(p) ?? "account"}.workers.dev/`;

/** Where each region's Worker is, or would be in the same account: once one is set up, the others are found by
 *  their names. "" is the main Worker. */
export function regionsToAsk(p: Settings["proxy"]): { id: string; url: string }[] {
  const known = !!regionAccount(p);
  const list = REGIONS.map((r) => ({ id: r.id, url: regionUrl(p, r.id) || (known ? regionUrlExample(p, r.id) : "") }));
  return [{ id: "", url: p.relayUrl?.trim() ?? "" }, ...list].filter((r) => r.url);
}

/** What a phone needs to use this relay (Pairing.kt reads it): the Worker, its key, and the regions. Those with the address
 *  wrangler gives them only by name, so that the code stays small enough to scan. */
export function pairingLink(p: Settings["proxy"]): string {
  const q = new URLSearchParams({ u: p.relayUrl?.trim() ?? "", k: p.relayKey ?? "" });
  const usual: string[] = [];
  for (const r of p.relayRegions ?? []) {
    if (r.url.trim().replace(/\/?$/, "/") === regionUrlExample(p, r.id)) usual.push(r.id);
    else q.append("x", `${r.id} ${r.url.trim()}`);
  }
  if (usual.length) {
    q.set("a", regionAccount(p) ?? "");
    q.set("c", usual.join(" "));
  }
  if (activeRegion(p)) q.set("r", p.relayRegion ?? "");
  return `prism-relay://pair?${q}`;
}

/** The regions' pings while the list is on screen, again every ten seconds. Workers that were only guessed and
 *  don't answer are asked once. */
export function useRegionPings(p: Settings["proxy"]): Record<string, RegionPing & { at: number }> {
  const list = regionsToAsk(p);
  const saved = (p.relayRegions ?? []).map((r) => r.id).join();
  const what = JSON.stringify([list, p.relayKey]);
  const [pings, setPings] = useState<Record<string, RegionPing & { at: number }>>({});
  useEffect(() => {
    let live = true;
    let timer = 0;
    let asking = false;
    let ask = list;
    setPings({});
    const look = async () => {
      window.clearTimeout(timer);
      if (document.hidden || asking || !ask.length) return;
      asking = true;
      const found = await api.relayRegionPings(ask).catch(() => []);
      asking = false;
      if (!live) return;
      const at = Date.now();
      setPings((old) => ({ ...old, ...Object.fromEntries(found.map((f) => [f.id, { ...f, at }])) }));
      const sure = ["", ...saved.split(",")];
      const gone = new Set(found.filter((f) => f.state === "error" && !sure.includes(f.id)).map((f) => f.id));
      ask = ask.filter((r) => !gone.has(r.id));
      timer = window.setTimeout(() => void look(), 10_000);
    };
    const seen = () => void look();
    void look();
    document.addEventListener("visibilitychange", seen);
    return () => {
      live = false;
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", seen);
    };
  }, [what, saved]);
  return pings;
}

/** The Worker relay's status while it is switched on and this window can be seen. The core looks
 *  again only when it is asked (manager/relay.rs), at most every ten seconds. */
export function useRelay(): RelayStatus | null {
  const on = useApp((s) => !!s.settings?.proxy.relayEnabled && !!relayAddress(s.settings.proxy));
  const [status, setStatus] = useState<RelayStatus | null>(null);
  useEffect(() => {
    if (!on) return setStatus(null);
    let live = true;
    let timer = 0;
    const ask = async () => {
      window.clearTimeout(timer);
      let next = 10_000;
      if (!document.hidden) {
        const s = await api.relayStatus().catch(() => null);
        if (!live) return;
        setStatus(s);
        if (s?.state === "checking") next = 1000;
      }
      window.clearTimeout(timer);
      timer = window.setTimeout(() => void ask(), next);
    };
    const seen = () => void (document.hidden || ask());
    void ask();
    document.addEventListener("visibilitychange", seen);
    return () => {
      live = false;
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", seen);
    };
  }, [on]);
  return status;
}

/** Colours of a ping: up to 150 ms is quick, from 400 ms every new connection waits noticeably. */
export const pingLevel = (ms: number) => (ms < 150 ? "good" : ms < 400 ? "fair" : "slow");

export function relayState(s: Pick<RelayStatus, "state">): string {
  switch (s.state) {
    case "ok":
      return t("Connected");
    case "key":
      return t("Wrong key");
    case "error":
      return t("Not working");
    case "unreachable":
      return t("No answer");
    case "off":
      return t("Off");
    default:
      return t("Checking…");
  }
}

export const relayTone = (s: RelayStatus) => (s.state === "ok" ? (s.busy ? "fair" : pingLevel(s.pingMs ?? 0)) : s.state === "checking" || s.state === "off" ? "wait" : "bad");

/** Why there is no ping although it works. */
export const relayBusy = (s: RelayStatus) => (s.busy ? t("Your connection is busy, so there is no ping right now") : "");

/** "Mumbai, India" */
export const relayPlace = (s: RelayStatus) => [s.city ?? s.colo, s.country && countryName(s.country)].filter(Boolean).join(", ");

export const cloudflareText = (level: string) => (level === "none" ? t("No problems") : t("Problems reported"));

/** Like the engine: an entry covers its host and every subdomain; a pasted link counts by its host. */
export function siteMatches(host: string, entry: string): boolean {
  let e = entry.trim().toLowerCase();
  try {
    e = e.includes("://") ? new URL(e).hostname : e.split(/[/:]/)[0];
  } catch {
    return false;
  }
  e = e.replace(/^\.+|\.+$/g, "");
  return !!e && !!host && (host === e || host.endsWith(`.${e}`));
}

/** Whether the relay carries a download, in words that are true for this one. `null` while that isn't known
 *  (it hasn't connected yet), or when the relay is off and didn't carry it. */
export function relayUse(item: DownloadItem, s: Settings | null | undefined): { used: boolean; text: string; tip?: string } | null {
  const { server, request, kind } = item;
  if (kind === "torrent" ? request?.torrentRoute === "relay" : !!server?.relayColo) {
    return kind === "torrent"
      ? {
          used: true,
          text: t("Peers through the Cloudflare relay"),
          tip: t("Connections to peers and HTTP trackers go through your Worker. Peers that connect to you, the DHT and UDP trackers connect directly."),
        }
      : { used: true, text: t("Cloudflare relay ({colo})", { colo: server!.relayColo! }) };
  }
  if (!s?.proxy.relayEnabled || !relayAddress(s.proxy)) return null;
  const not = (text: string, tip?: string) => ({ used: false, text, tip });
  if (kind === "torrent") {
    if (request?.torrentRoute === "proxy" || request?.torrentRoute === "v2ray") return not(t("Not used: a proxy carries this download"));
    return request?.torrentRoute === "direct" ? not(t("Not used: torrents connect directly to peers"), t("Settings › Proxy › Torrents too (beta) sends them through your Worker, after a restart.")) : null;
  }
  if (request?.relayBypassed) return not(t("Not used: it didn't work for this file"), t("The relay didn't work for this file, so it connected directly: the server sees your own address."));
  if (kind !== "http") return not(t("Not used: it can't carry this kind of download"));
  if (!server) return null;
  return server.viaProxy ? not(t("Not used: a proxy carries this download")) : not(t("Not used: this download connected directly"));
}

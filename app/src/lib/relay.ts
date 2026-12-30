import { useEffect, useState } from "react";
import { api } from "./api";
import { countryName } from "../components/ServerFlag";
import { t } from "./i18n";
import { useApp } from "./store";
import type { DownloadItem, RelayStatus, Settings } from "./types";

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

/** The address wrangler gives a region's copy, if it is in the same account as the main Worker. */
export function regionUrlExample(p: Settings["proxy"], id: string): string {
  const account = /\.([a-z0-9-]+)\.workers\.dev/i.exec(p.relayUrl ?? "")?.[1] ?? "account";
  return `https://prism-relay-${id}.${account}.workers.dev/`;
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

export function relayState(s: RelayStatus): string {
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

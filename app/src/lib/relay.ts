import { useEffect, useState } from "react";
import { api } from "./api";
import { countryName } from "../components/ServerFlag";
import { t } from "./i18n";
import { useApp } from "./store";
import type { RelayStatus } from "./types";

/** The Worker relay's status while it is switched on and this window can be seen. The core looks
 *  again only when it is asked (manager/relay.rs), at most every ten seconds. */
export function useRelay(): RelayStatus | null {
  const on = useApp((s) => !!s.settings?.proxy.relayEnabled && !!s.settings.proxy.relayUrl?.trim());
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

export const relayTone = (s: RelayStatus) => (s.state === "ok" ? pingLevel(s.pingMs ?? 0) : s.state === "checking" || s.state === "off" ? "wait" : "bad");

/** "Mumbai, India" */
export const relayPlace = (s: RelayStatus) => [s.city ?? s.colo, s.country && countryName(s.country)].filter(Boolean).join(", ");

export const cloudflareText = (level: string) => (level === "none" ? t("No problems") : t("Problems reported"));

import { useEffect, useState } from "react";
import { Icon } from "../design/icons";
import { getLocale, t } from "../lib/i18n";
import type { ServerInfo } from "../lib/types";

// flag-icons (MIT): one small SVG per country, each loaded only when a download from there is shown.
const FLAGS = import.meta.glob<string>("../../node_modules/flag-icons/flags/4x3/*.svg", { query: "?url", import: "default" });

function flagLoader(code: string) {
  return FLAGS[`../../node_modules/flag-icons/flags/4x3/${code.toLowerCase()}.svg`];
}

/** The country's name in the app's language ("DE" → "Germany"), or the code when unknown. */
export function countryName(code: string): string {
  try {
    return new Intl.DisplayNames([getLocale()], { type: "region" }).of(code.toUpperCase()) ?? code;
  } catch {
    return code;
  }
}

/** The flag of a country, from its two-letter code. Nothing while it loads or when there is none. */
export function Flag({ code }: { code: string }) {
  const [src, setSrc] = useState<string>();
  useEffect(() => {
    let live = true;
    setSrc(undefined);
    void flagLoader(code)?.()
      .then((url) => live && setSrc(url))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [code]);
  return src ? <img className="server-flag" src={src} alt="" width={20} height={15} draggable={false} /> : null;
}

/** What the details show for a download's server: flag, country and address, or the relay. */
export function ServerLine({ server }: { server: ServerInfo }) {
  if (server.relayColo) {
    return <span className="server-line">{t("Cloudflare relay ({colo})", { colo: server.relayColo })}</span>;
  }
  const parts: string[] = [];
  if (server.viaProxy) parts.push(t("Through a proxy"));
  else if (server.country) parts.push(countryName(server.country));
  if (server.ip) parts.push(server.ip);
  return (
    <span className="server-line" data-tip={server.country && !server.viaProxy ? t("IP Geolocation by DB-IP") : undefined}>
      {server.country && !server.viaProxy && <Flag code={server.country} />}
      <span>{parts.join(" · ") || "—"}</span>
    </span>
  );
}

/** A compact badge for the progress window: flag and country code, or the relay's data centre. */
export function ServerBadge({ server }: { server: ServerInfo }) {
  if (server.relayColo) {
    return (
      <span className="badge badge--server" data-tip={t("Cloudflare relay ({colo})", { colo: server.relayColo })}>
        <Icon name="globe" size={12} strokeWidth={2} />
        {server.relayColo}
      </span>
    );
  }
  if (!server.country || server.viaProxy) return null;
  const tip = [countryName(server.country), server.ip].filter(Boolean).join(" · ");
  return (
    <span className="badge badge--server" data-tip={`${tip} — ${t("IP Geolocation by DB-IP")}`}>
      <Flag code={server.country} />
      {server.country.toUpperCase()}
    </span>
  );
}

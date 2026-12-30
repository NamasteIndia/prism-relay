// Whole device: the switches in Settings › Proxy, and the state of the engine that carries it there and in
// Settings › V2Ray (manager/v2ray.rs and manager/tunnel.rs in the core).

import { useEffect, useState } from "react";
import { Icon } from "../design/icons";
import { patchSettings } from "../lib/actions";
import { api } from "../lib/api";
import { t } from "../lib/i18n";
import { pingLevel } from "../lib/relay";
import type { Settings, V2rayStatus } from "../lib/types";
import { attempt } from "../lib/ui";
import { Toggle } from "./Controls";
import { countryName, Flag } from "./ServerFlag";

type Way = V2rayStatus["way"];

export function KillSwitch({ value, onChange }: { value?: boolean; onChange: (on: boolean) => void }) {
  return (
    <Toggle
      title={t("Kill switch")}
      hint={t("If the tunnel breaks or Prism Relay crashes, this computer stays offline instead of connecting directly, until the tunnel is back or you turn off Whole device. Your home network and Prism Relay's own connections aren't blocked.")}
      value={!!value}
      onChange={onChange}
    />
  );
}

/** Settings › Proxy: the whole computer through the proxy, or through the relay. Only one of them can be on. */
export function WholeDevice({ way, s }: { way: "proxy" | "relay"; s: Settings }) {
  const p = s.proxy;
  const on = p.tunnel === way;
  const save = (proxy: Partial<Settings["proxy"]>) => void patchSettings({ proxy });
  return (
    <>
      <Toggle
        title={t("Whole device")}
        hint={
          way === "proxy"
            ? t("Every program on this computer goes through this proxy, not only downloads. Windows asks for permission each time it starts. Its engine, Xray, is downloaded from GitHub the first time. IPv6 is blocked, and games or calls that need UDP may not work.")
            : t("Every program on this computer goes through your Worker (set TCP_TUNNEL to on there). Windows asks for permission each time it starts. Its engine, Xray, is downloaded from GitHub the first time. IPv6 is blocked, and games or calls that need UDP don't work.")
        }
        value={on}
        onChange={(v) => save({ tunnel: v ? way : "off" })}
      />
      {on && <KillSwitch value={p.killSwitch} onChange={(v) => save({ killSwitch: v })} />}
      {on && way === "relay" && (
        <>
          <Toggle
            title={t("Block sites on Cloudflare")}
            hint={t("A Worker can't connect to sites on Cloudflare's own network, and there are many. They connect directly and see your real address. With this on, they don't open at all.")}
            value={!!p.tunnelBlockCloudflare}
            onChange={(v) => save({ tunnelBlockCloudflare: v })}
          />
          <p className="rcard__note rcard__note--row">
            <Icon name="warning" size={13} /> {t("Cloudflare's terms don't allow VPN or proxy services on Workers. It can suspend the account for this, and all your relay regions with it, so use a spare account.")}
          </p>
        </>
      )}
      {on && s.v2ray?.enabled ? <p className="rcard__note rcard__note--row">{t("Not in use now: V2Ray is on and takes its place.")}</p> : <EngineStatus way={way} tunnel={on} />}
    </>
  );
}

const text = (s: V2rayStatus): string => {
  switch (s.state) {
    case "off":
      return t("Off");
    case "noServer":
      return t("Add a server first");
    case "installing":
      return s.progress == null ? t("Downloading the engine…") : `${t("Downloading the engine…")} ${s.progress}%`;
    case "starting":
      return t("Starting…");
    case "on":
      return s.pingMs == null ? t("Checking…") : t("Connected");
    case "noAnswer":
      return t("No answer");
    default:
      return t("Not working");
  }
};

const tone = (s: V2rayStatus) => (s.state === "error" || s.state === "noAnswer" ? "bad" : s.state === "on" && s.pingMs != null ? pingLevel(s.pingMs) : "wait");

/** The engine's state, while it leads to `way`. Asked for every second while it can be seen; the core
 *  only reads it out. */
export function EngineStatus({ way, tunnel }: { way: Way; tunnel: boolean }) {
  const [s, setS] = useState<V2rayStatus | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    const ask = () => {
      if (!document.hidden) void api.v2rayStatus().then((x) => live && setS(x), () => undefined);
    };
    ask();
    const timer = window.setInterval(ask, 1000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, []);
  if (!s) return null;
  const declined = s.tunnelDeclined === way && !tunnel && (
    <p className="rcard__note">
      <Icon name="warning" size={13} /> {t("Windows didn't get your permission, so Whole device was turned off.")}
    </p>
  );
  // V2Ray's switch is above; the proxy's and the relay's is this tunnel's own.
  if (s.way !== way || (way !== "v2ray" && !tunnel)) return declined ? <div className="rcard">{declined}</div> : null;
  const test = async () => {
    setBusy(true);
    const r = await attempt(api.v2rayTest());
    if (r) setS(r);
    setBusy(false);
  };
  const again = s.state === "error" || s.state === "noAnswer";
  return (
    <div className="rcard" data-tone={tone(s)}>
      <div className="rcard__top">
        <span className="rpulse" data-tone={tone(s)} />
        <div className="rcard__state v2state" role="status">
          <b>{text(s)}</b>
          <span>{s.error ?? (s.tunnel ? `Xray ${s.version} · ${t("Whole device")}` : `Xray ${s.version}`)}</span>
        </div>
        {s.pingMs != null && (
          <div className="rcard__ping tnum">
            {s.pingMs}
            <small> ms</small>
          </div>
        )}
        {(again || s.state === "on") && (
          <button type="button" className="btn btn--sm" disabled={busy} onClick={() => void test()}>
            {again ? t("Try again") : t("Test")}
          </button>
        )}
      </div>
      {s.exitIp && (
        <dl className="rcard__facts">
          <div>
            <dt>{t("Address sites see")}</dt>
            <dd>
              {s.exitCountry && (
                <>
                  <Flag code={s.exitCountry} /> {countryName(s.exitCountry)}
                </>
              )}
              <span className="mono selectable">{s.exitIp}</span>
            </dd>
          </div>
        </dl>
      )}
      {s.blocked && (
        <p className="rcard__note">
          <Icon name="warning" size={13} /> {t("The kill switch keeps this computer offline until the tunnel works again. Turn off Whole device to connect directly.")}
        </p>
      )}
      {declined}
      {way === "v2ray" && s.restartForTorrents && (
        <p className="rcard__note">
          <Icon name="warning" size={13} /> {t("Restart Prism Relay for the change to count for torrents.")}
        </p>
      )}
    </div>
  );
}

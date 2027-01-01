import { useMemo, useState } from "react";
import { encode } from "uqr";
import { Icon } from "../design/icons";
import { t } from "../lib/i18n";
import { openUrl, REPO_URL } from "../lib/links";
import { activeRegion, cloudflareText, pairingLink, pingLevel, REGIONS, regionName, regionUrl, regionUrlExample, relayBusy, relayPlace, relayState, relayTone, relayUse, regionsToAsk, useRegionPings, useRelay, withRegionUrl } from "../lib/relay";
import { patchSettings } from "../lib/actions";
import { useApp } from "../lib/store";
import type { DownloadItem, RegionPing, RelayStatus, Settings } from "../lib/types";
import { copyText } from "../lib/win";
import { useUi } from "../lib/ui";
import { Row, TextField } from "./Controls";
import { countryName, Flag } from "./ServerFlag";

/** The dot of the relay's state; each new look sends a ring out from it. */
function Pulse({ s }: { s: RelayStatus }) {
  return (
    <span className="rpulse" data-tone={relayTone(s)}>
      <i key={s.checkedAt ?? 0} />
    </span>
  );
}

/** The latest pings, one bar each, newest at the end. */
function PingBars({ s }: { s: RelayStatus }) {
  const top = Math.max(200, ...s.pings);
  return (
    <span className="pings" aria-hidden="true">
      {s.pings.map((ms, i) => (
        <i key={i} data-tone={pingLevel(ms)} style={{ height: `${Math.max(10, (ms / top) * 100)}%` }} data-tip={`${ms} ms`} data-tip-now="" />
      ))}
    </span>
  );
}

/** Status bar: whether the relay answers, how fast, and its address. */
export function RelayChip() {
  const s = useRelay();
  if (!s || s.state === "off") return null;
  const tip = [`${t("Relay")}: ${relayState(s)}`, relayPlace(s), s.ip, relayBusy(s)].filter(Boolean).join(" · ");
  return (
    <button type="button" className="sb sb--btn rchip" onClick={() => useUi.getState().openSheet({ kind: "settings", section: "proxy" })} data-tip={tip} aria-label={tip}>
      <Pulse s={s} />
      {t("Relay")} <b>{s.state === "ok" && s.pingMs != null ? `${s.pingMs} ms` : relayState(s)}</b>
      {s.state === "ok" && s.ip && <span className="rchip__ip">{s.ip}</span>}
    </button>
  );
}

/** Settings › Proxy: everything known about the relay. */
export function RelayCard() {
  const s = useRelay();
  const region = useApp((x) => x.settings && activeRegion(x.settings.proxy));
  if (!s || s.state === "off") return null;
  const place = relayPlace(s);
  const facts: [string, React.ReactNode][] = [];
  if (place) facts.push([t("Location"), <>{s.country && <Flag code={s.country} />} {place}</>]);
  if (s.ip) facts.push([t("Relay address"), <span className="mono selectable">{s.ip}</span>]);
  if (s.exitIp) facts.push([t("Address sites see"), <Address ip={s.exitIp} country={s.exitCountry} />]);
  if (s.peerIp) facts.push([t("Address torrent peers see"), <Address ip={s.peerIp} country={s.peerCountry} />]);
  const elsewhere = region && [s.exitCountry, s.peerCountry].find((c) => c && c !== region.country);
  if (s.cloudflare)
    facts.push([
      t("Cloudflare worldwide"),
      <button type="button" className={`linklike ${s.cloudflare === "none" ? "ok" : "warn"}`} onClick={() => openUrl("https://www.cloudflarestatus.com/")}>
        <Icon name={s.cloudflare === "none" ? "check" : "warning"} size={13} /> {cloudflareText(s.cloudflare)}
      </button>,
    ]);
  return (
    <div className="rcard" data-tone={relayTone(s)}>
      <div className="rcard__top">
        <Pulse s={s} />
        <div className="rcard__state" role="status">
          <b>{relayState(s)}</b>
          <span className="ellipsis">{s.error && s.state !== "ok" ? s.error : relayBusy(s) || s.host}</span>
        </div>
        <PingBars s={s} />
        {s.pingMs != null && (
          <div className="rcard__ping tnum">
            {s.pingMs}
            <small> ms</small>
          </div>
        )}
      </div>
      {facts.length > 0 && (
        <dl className="rcard__facts">
          {facts.map(([k, v]) => (
            <div key={k}>
              <dt>{k}</dt>
              <dd>{v}</dd>
            </div>
          ))}
        </dl>
      )}
      {elsewhere && (
        <p className="rcard__note">
          <Icon name="warning" size={13} /> {t("The Worker is set to {region}, but its address counts as {country}. Sites that check the country may see that one.", { region: regionName(region), country: countryName(elsewhere) })}
        </p>
      )}
    </div>
  );
}

function Address({ ip, country }: { ip: string; country?: string | null }) {
  return (
    <span className="rcard__addr" data-tip={country ? "ipinfo.io" : undefined}>
      {country && (
        <>
          <Flag code={country} /> {countryName(country)}
        </>
      )}
      <span className="mono selectable">{ip}</span>
    </span>
  );
}

/** Settings › Proxy: this relay as a code for the Android app to scan. Hidden until it is asked for, as it holds the key. */
export function PairPhone({ proxy }: { proxy: Settings["proxy"] }) {
  const [shown, setShown] = useState(false);
  const link = pairingLink(proxy);
  const code = useMemo(() => {
    if (!shown) return null;
    try {
      return encode(link, { border: 3 });
    } catch {
      // Too long for a code, with many addresses of their own.
      return null;
    }
  }, [shown, link]);
  if (!proxy.relayUrl?.trim() || !proxy.relayKey) return null;
  return (
    <>
      <Row title={t("Pair a phone")} hint={t("Copies your relay to Prism Relay for Android: the Worker, its key and your regions.")}>
        <button className="btn" onClick={() => setShown(!shown)}>{shown ? t("Hide code") : t("Show code")}</button>
      </Row>
      {shown && (
        <div className="pair">
          {code && <svg viewBox={`0 0 ${code.size} ${code.size}`} role="img" aria-label={t("Pair a phone")} shapeRendering="crispEdges">
            <rect width={code.size} height={code.size} fill="#fff" />
            <path fill="#000" d={code.data.flatMap((row, y) => row.map((on, x) => (on ? `M${x} ${y}h1v1h-1z` : ""))).join("")} />
          </svg>}
          <div>
            {code && <p>{t("On your phone, open Relay and tap Pair with PC, then scan this. Whoever sees this code can use your Worker.")}</p>}
            <button className="btn" onClick={() => void copyText(link)}>{t("Copy as text")}</button>
          </div>
        </div>
      )}
    </>
  );
}

/** Settings › Proxy: which region's Worker carries files and torrents, with each one's ping. A region counts
 *  once its address is known: entered, or found in the same account as another one. */
export function RelayRegionRows({ proxy }: { proxy: Settings["proxy"] }) {
  const active = activeRegion(proxy)?.id ?? "";
  // A region without an address: chosen here, but not in use yet.
  const [wanted, setWanted] = useState("");
  const pings = useRegionPings(proxy);
  const asked = new Set(regionsToAsk(proxy).map((r) => r.id));
  const shown = wanted || active;
  const region = REGIONS.find((r) => r.id === shown);
  const pick = (id: string) => {
    const saved = !id || !!regionUrl(proxy, id);
    const found = !saved && pings[id]?.state === "ok";
    setWanted(saved || found ? "" : id);
    if (found) void patchSettings({ proxy: withRegionUrl(proxy, id, regionUrlExample(proxy, id)) });
    else if (saved) void patchSettings({ proxy: { relayRegion: id } });
  };
  const setUrl = (url: string) => {
    void patchSettings({ proxy: withRegionUrl(proxy, shown, url) });
    setWanted("");
  };
  return (
    <>
      <Row
        title={t("Relay region")}
        hint={
          <>
            {t("Where your relay connects from, for files and torrents. Automatic is near your internet connection, or near your VPN's server. Running torrents reconnect at once; for files it applies to downloads that start after the change.")}{" "}
            {t("The pings are measured from this computer, on the connection it uses now.")}
          </>
        }
      />
      <div className="regions" role="radiogroup" aria-label={t("Relay region")}>
        {[undefined, ...REGIONS].map((r) => {
          const id = r?.id ?? "";
          return <RegionTile key={id} region={r} ping={pings[id]} asked={asked.has(id)} saved={!id || !!regionUrl(proxy, id)} on={shown === id} onPick={() => pick(id)} />;
        })}
      </div>
      {region && (
        <Row
          title={t("Worker URL for {region}", { region: regionName(region) })}
          hint={
            <>
              {wanted ? t("Not in use yet: each region needs its own copy of your Worker, with the same key.") : t("Clear it to go back to automatic.")}{" "}
              <button type="button" className="linklike" onClick={() => openUrl(`${REPO_URL}/blob/main/relay/README.md#regions`)}>
                {t("How to set it up")}
              </button>
            </>
          }
        >
          <TextField key={region.id} value={regionUrl(proxy, region.id)} onCommit={setUrl} label={t("Worker URL for {region}", { region: regionName(region) })} mono placeholder={regionUrlExample(proxy, region.id)} />
        </Row>
      )}
    </>
  );
}

function RegionTile({ region, ping, asked, saved, on, onPick }: { region?: (typeof REGIONS)[number]; ping?: RegionPing & { at: number }; asked: boolean; saved: boolean; on: boolean; onPick: () => void }) {
  const name = region ? countryName(region.country) : t("Automatic");
  const works = ping?.state === "ok";
  // A guessed address that nobody answers at: this region has no Worker yet.
  const none = !asked || (!saved && !!ping && ping.state === "error");
  const waiting = !ping && asked;
  return (
    <button type="button" role="radio" aria-checked={on} className="region" data-tip={region ? regionName(region) : undefined} data-none={none || undefined} onClick={onPick}>
      {region ? <Flag code={region.country} /> : <Icon name="globe" size={18} />}
      <span className="region__name">
        <span className="ellipsis">{name}</span>
        {region?.city && <small className="ellipsis">{region.city}</small>}
      </span>
      {none ? (
        <span className="region__ping">{t("not set up")}</span>
      ) : (
        <>
          <span className="region__ping tnum" data-tone={works ? ((ping.pingMs ?? 0) < 150 ? "good" : "fair") : waiting ? "wait" : "bad"}>
            {works ? `${ping.pingMs} ms` : waiting ? "…" : relayState(ping!)}
          </span>
          <span className="rpulse" data-tone={works ? "good" : waiting ? "wait" : "bad"}>
            {works && <i key={ping.at} />}
          </span>
        </>
      )}
    </button>
  );
}

/** One download: whether the relay carries it, and while it does, the ping and address. */
export function RelayLine({ item, running, label }: { item: DownloadItem; running: boolean; label?: boolean }) {
  const settings = useApp((s) => s.settings);
  const use = relayUse(item, settings);
  if (!use) return null;
  return (
    <span className="rline" data-tip={use.tip}>
      {use.used && running ? <LiveRelay text={use.text} label={label} /> : <RelayText text={use.text} label={label} />}
    </span>
  );
}

const RelayText = ({ text, label }: { text: string; label?: boolean }) => (
  <>
    {label && <b>{t("Relay")}</b>}
    <span>{text}</span>
  </>
);

/** Asks for the status only while a relayed download runs in view. */
function LiveRelay({ text, label }: { text: string; label?: boolean }) {
  const s = useRelay();
  if (!s || s.state === "off") return <RelayText text={text} label={label} />;
  const now = s.state === "ok" && s.pingMs != null ? `${s.pingMs} ms` : relayState(s);
  return (
    <>
      <Pulse s={s} />
      <RelayText text={[text, now, s.ip].filter(Boolean).join(" · ")} label={label} />
    </>
  );
}

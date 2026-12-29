import { Icon } from "../design/icons";
import { t } from "../lib/i18n";
import { openUrl } from "../lib/links";
import { cloudflareText, pingLevel, relayBusy, relayPlace, relayState, relayTone, relayUse, useRelay } from "../lib/relay";
import { useApp } from "../lib/store";
import type { DownloadItem, RelayStatus } from "../lib/types";
import { useUi } from "../lib/ui";
import { Flag } from "./ServerFlag";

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
  if (!s || s.state === "off") return null;
  const place = relayPlace(s);
  const facts: [string, React.ReactNode][] = [];
  if (place) facts.push([t("Location"), <>{s.country && <Flag code={s.country} />} {place}</>]);
  if (s.ip) facts.push([t("Relay address"), <span className="mono selectable">{s.ip}</span>]);
  if (s.exitIp) facts.push([t("Address sites see"), <span className="mono selectable">{s.exitIp}</span>]);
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
    </div>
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

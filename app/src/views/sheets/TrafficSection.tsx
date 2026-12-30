// Settings › Relay usage: what went through the relay and the whole-device tunnel, now and over any
// days: downloads from links, torrents and the whole device apart. Counted by the core (traffic.rs).

import { type CSSProperties, useEffect, useRef, useState } from "react";
import { Segmented } from "../../components/Controls";
import { Icon } from "../../design/icons";
import { api } from "../../lib/api";
import { formatBytes, formatSpeed } from "../../lib/format";
import { getLocale, t, tk } from "../../lib/i18n";
import { still } from "../../lib/motion";
import { REGIONS, regionName } from "../../lib/relay";
import type { TrafficAmount, TrafficHistory, TrafficKind, TrafficNow, TrafficPoint, UsageBy } from "../../lib/types";
import { attempt, toast } from "../../lib/ui";
import { pickSavePath } from "../../lib/win";
import { byteTicks, dayKey, Group } from "./StatisticsSection";
import { groupings, keyLabel, rangeDays, usageKeys } from "./UsageSection";

type Range = "today" | "week" | "month" | "year" | "custom";
type Way = "received" | "sent";

const KINDS: { id: TrafficKind; label: string }[] = [
  { id: "link", label: tk("Links") },
  { id: "torrent", label: tk("Torrents") },
  { id: "device", label: tk("Whole device") },
];
const WAYS: Record<string, string> = {
  relay: tk("Through the relay"),
  v2ray: tk("Through V2Ray"),
  proxy: tk("Through your proxy"),
  direct: tk("Directly"),
};
/** Requests a day on Cloudflare's free plan. */
const FREE_REQUESTS = 100_000;
/** Rows of the table before "Show all". */
const FEW = 7;

const NONE: TrafficAmount = { received: 0, sent: 0 };
const color = (kind: TrafficKind) => ({ ["--c" as string]: `var(--traffic-${kind})` }) as CSSProperties;
export const sumOf = (p: TrafficPoint, way: Way) => KINDS.reduce((n, k) => n + p[k.id][way], 0);

/** Glides from the number shown before to `value`. */
function useGlide(value: number, ms = 600): number {
  const [shown, setShown] = useState(value);
  const at = useRef(value);
  useEffect(() => {
    const from = at.current;
    const show = (v: number) => {
      at.current = v;
      setShown(v);
    };
    if (from === value || still()) return show(value);
    const began = performance.now();
    let frame = requestAnimationFrame(function step(now) {
      const p = Math.min(1, Math.max(0, (now - began) / ms));
      show(p < 1 ? from + (value - from) * (1 - (1 - p) ** 3) : value);
      if (p < 1) frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  }, [value, ms]);
  return shown;
}

function Bytes({ value }: { value: number }) {
  return <>{formatBytes(Math.round(useGlide(value)))}</>;
}

/** Received and sent, with their arrows. */
function Both({ amount }: { amount: TrafficAmount }) {
  return (
    <span className="tboth tnum">
      <span title={t("Received")}>
        <Icon name="arrow-down" size={12} />
        <Bytes value={amount.received} />
      </span>
      <span title={t("Sent")}>
        <Icon name="arrow-up" size={12} />
        <Bytes value={amount.sent} />
      </span>
    </span>
  );
}

/** Asks every `ms` while the window can be seen. */
function usePolled<T>(ask: () => Promise<T>, ms: number, key: string): T | null {
  const [seen, setSeen] = useState<T | null>(null);
  const asking = useRef(ask);
  asking.current = ask;
  useEffect(() => {
    let live = true;
    const look = () => {
      if (!document.hidden) void asking.current().then((v) => live && setSeen(v), () => undefined);
    };
    look();
    const timer = window.setInterval(look, ms);
    document.addEventListener("visibilitychange", look);
    return () => {
      live = false;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", look);
    };
  }, [ms, key]);
  return seen;
}

/** The last minute, which slides on with each second while anything moves. */
function LiveCard({ kind, label, speeds }: { kind: TrafficKind; label: string; speeds?: { download: number[]; upload: number[] } }) {
  const down = speeds?.download ?? [];
  const up = speeds?.upload ?? [];
  const nowDown = useGlide(down[down.length - 1] ?? 0, 800);
  const nowUp = useGlide(up[up.length - 1] ?? 0, 800);
  const turn = useRef(0);
  const last = useRef(speeds);
  if (last.current !== speeds) {
    last.current = speeds;
    turn.current++;
  }
  const [W, H, STEP] = [236, 40, 4];
  const top = Math.max(1024, ...down, ...up) * 1.08;
  // One second more than the card shows waits outside of it on the left.
  const line = (list: number[]) => list.map((v, i) => `${i ? "L" : "M"}${W - (list.length - 1 - i) * STEP} ${(H - (v / top) * (H - 2)).toFixed(1)}`).join("");
  const moving = [...down, ...up].some((v) => v > 0);
  return (
    <div className="card tlive" style={color(kind)}>
      <div className="tname">
        <i />
        {label}
      </div>
      <div className="tlive__v tnum">
        <b>
          <Icon name="arrow-down" size={15} />
          {speeds ? formatSpeed(Math.round(nowDown)) : "—"}
        </b>
        <span>
          <Icon name="arrow-up" size={12} />
          {speeds ? formatSpeed(Math.round(nowUp)) : "—"}
        </span>
      </div>
      <svg viewBox={`0 0 ${W - STEP} ${H}`} preserveAspectRatio="none" aria-hidden="true">
        {moving && (
          <g key={turn.current} className="tlive__move" style={{ ["--step" as string]: `${STEP}px` }}>
            <g transform={`translate(${-STEP} 0)`}>
              <path className="tlive__area" d={`${line(down)}L${W} ${H}L${W - (down.length - 1) * STEP} ${H}Z`} />
              <path className="tlive__up" d={line(up)} />
              <path className="tlive__down" d={line(down)} />
            </g>
          </g>
        )}
      </svg>
    </div>
  );
}

export function TrafficSection() {
  const now = usePolled<TrafficNow>(api.trafficNow, 1000, "");
  const [range, setRange] = useState<Range>("month");
  const [custom, setCustom] = useState(() => rangeDays("month"));
  const [picked, setPicked] = useState<UsageBy>("day");
  const [way, setWay] = useState<Way>("received");
  const [all, setAll] = useState(false);
  const [asking, setAsking] = useState(false);
  const [turn, setTurn] = useState(0);

  const { from, to } = range === "custom" ? custom : rangeDays(range);
  const allowed = groupings(from, to);
  const by = allowed.includes(picked) ? picked : allowed[0];
  const view = `${from} ${to} ${by}`;
  // With what it was asked for: the days before stay on screen until the new ones are here.
  const answer = usePolled(() => api.trafficHistory(from, to, by).then((history) => ({ history, from, to, by, view })), 5000, `${view} ${turn}`);
  const history: TrafficHistory | undefined = answer?.history;
  const total = history?.total;
  const empty = !!history && !history.since;

  const pick = (part: "from" | "to", day: string) => {
    if (!day) return;
    // The other end moves along rather than leaving a range that ends before it starts.
    setCustom((c) => (part === "from" ? { from: day, to: day > c.to ? day : c.to } : { from: day < c.from ? day : c.from, to: day }));
  };
  const save = async () => {
    const path = await pickSavePath(`prism-relay-usage-${from}-${to}.csv`, [{ name: "CSV", extensions: ["csv"] }]);
    if (path) void attempt(api.exportTraffic(path, from, to, by).then(() => toast(t("Saved"))), t("Could not save the file"));
  };

  const byLabel = { hour: t("By hour"), day: t("By day"), month: t("By month") };
  const rows = (history?.points ?? []).filter((p) => sumOf(p, "received") + sumOf(p, "sent") > 0).reverse();
  const requests = history?.requestsToday ?? 0;

  return (
    <>
      <p className="lead">{t("What went through your relay and the whole-device tunnel. Links, torrents and the whole device are counted apart.")}</p>
      <div className="group">
        <div className="group__t">{t("Now")}</div>
        <div className="stiles stiles--three">
          {KINDS.map((k) => (
            <LiveCard key={k.id} kind={k.id} label={t(k.label)} speeds={now?.[k.id]} />
          ))}
        </div>
      </div>

      <Group title={t("History")}>
        <div className="ubar">
          <Segmented
            size="sm"
            label={t("Time range")}
            value={range}
            onChange={setRange}
            options={[
              { value: "today", label: t("Today") },
              { value: "week", label: t("Last 7 days") },
              { value: "month", label: t("Last 30 days") },
              { value: "year", label: t("Last 12 months") },
              { value: "custom", label: t("From – to") },
            ]}
          />
          {range === "custom" && (
            <span className="ubar__dates tdates">
              <label className="input">
                <input type="date" aria-label={t("First day")} data-tip={t("First day")} value={custom.from} max={dayKey(new Date())} onChange={(e) => pick("from", e.target.value)} />
              </label>
              –
              <label className="input">
                <input type="date" aria-label={t("Last day")} data-tip={t("Last day")} value={custom.to} max={dayKey(new Date())} onChange={(e) => pick("to", e.target.value)} />
              </label>
            </span>
          )}
          {allowed.length > 1 && <Segmented size="sm" label={t("Columns")} value={by} onChange={setPicked} options={allowed.map((v) => ({ value: v, label: byLabel[v] }))} />}
        </div>
        <div className="ttiles">
          <div className="ttile">
            <div className="tname">{t("Everything")}</div>
            <b className="tnum">{total ? <Bytes value={sumOf(total, "received") + sumOf(total, "sent")} /> : "—"}</b>
            <Both amount={total ? { received: sumOf(total, "received"), sent: sumOf(total, "sent") } : NONE} />
          </div>
          {KINDS.map((k) => (
            <div key={k.id} className="ttile" style={color(k.id)}>
              <div className="tname">
                <i />
                {t(k.label)}
              </div>
              <b className="tnum">{total ? <Bytes value={total[k.id].received + total[k.id].sent} /> : "—"}</b>
              <Both amount={total?.[k.id] ?? NONE} />
            </div>
          ))}
        </div>
        {empty ? (
          <p className="snone">
            <Icon name="proxy" size={18} />
            {t("Nothing counted yet. It starts with the first download, torrent or whole-device connection through the relay.")}
          </p>
        ) : (
          answer && (
            <>
              <div className="tbar">
                <div className="lgnd">
                  {KINDS.map((k) => (
                    <span key={k.id} className="tname" style={color(k.id)}>
                      <i />
                      {t(k.label)}
                    </span>
                  ))}
                </div>
                <Segmented
                  size="sm"
                  label={t("Direction")}
                  value={way}
                  onChange={setWay}
                  options={[
                    { value: "received", label: t("Received") },
                    { value: "sent", label: t("Sent") },
                  ]}
                />
              </div>
              <TrafficChart key={answer.view} way={way} keys={usageKeys(answer.from, answer.to, answer.by)} points={answer.history.points} />
            </>
          )
        )}
      </Group>

      {answer && total && rows.length > 0 && (
        <Group title={{ hour: t("Hour by hour"), day: t("Day by day"), month: t("Month by month") }[answer.by]}>
          <div className="ttable">
            <table>
              <thead>
                <tr>
                  <th scope="col" />
                  {KINDS.map((k) => (
                    <th key={k.id} scope="col" colSpan={2}>
                      <span className="tname" style={color(k.id)}>
                        <i />
                        {t(k.label)}
                      </span>
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody key={answer.view}>
                {(all ? rows : rows.slice(0, FEW)).map((p, i) => (
                  <tr key={p.key} style={{ ["--i" as string]: all ? Math.max(0, Math.min(i - FEW, 12)) : i }}>
                    <th scope="row">{keyLabel(p.key, answer.by === "hour" && answer.from !== answer.to)}</th>
                    <Cells point={p} />
                  </tr>
                ))}
              </tbody>
              <tfoot>
                <tr>
                  <th scope="row">{t("Total")}</th>
                  <Cells point={total} />
                </tr>
              </tfoot>
            </table>
            {rows.length > FEW && (
              <button type="button" className="btn btn--sm" onClick={() => setAll(!all)}>
                {all ? t("Show fewer") : t("Show all ({count})", { count: rows.length })}
              </button>
            )}
          </div>
        </Group>
      )}

      {history && !empty && (
        <div className="twocol">
          <Group title={t("By relay region")}>
            <Bars
              rows={history.regions.map((r) => {
                const region = REGIONS.find((x) => x.id === r.region);
                return { key: r.region, label: region ? regionName(region) : t("Main Worker"), bytes: r.bytes };
              })}
            />
          </Group>
          <Group title={t("Whole device, by way")}>
            <Bars rows={history.ways.map((w) => ({ key: w.way, label: t(WAYS[w.way] ?? w.way), bytes: w.received + w.sent, amount: w, tip: w.way === "direct" ? t("Excluded sites, and sites on Cloudflare, which a Worker can't connect to") : undefined }))} />
          </Group>
        </div>
      )}

      <Group>
        <div className="srow">
          <div className="srow__txt">
            <div className="srow__t1">{t("Worker requests today")}</div>
            <div className="srow__t2">{t("Since midnight UTC, when Cloudflare starts over. Only this app's: other devices with the same Worker aren't included.")}</div>
            <div className="tmeter" data-level={requests >= FREE_REQUESTS * 0.9 ? "high" : undefined}>
              <i style={{ ["--p" as string]: Math.min(1, requests / FREE_REQUESTS) }} />
            </div>
          </div>
          <div className="treq tnum">
            <b>
              <Count value={requests} />
            </b>
            <small>{t("of {limit} on the free plan", { limit: FREE_REQUESTS.toLocaleString(getLocale()) })}</small>
          </div>
        </div>
        <div className="srow">
          <div className="srow__txt">
            <div className="srow__t1">{asking ? t("Clear the relay usage?") : t("Counted on this computer")}</div>
            <div className="srow__t2">
              {asking
                ? t("This can't be undone.")
                : history?.since
                  ? t("Since {date}. Amounts only, never addresses or file names. Kept for about two years.", { date: new Date(`${history.since}T12:00:00`).toLocaleDateString(getLocale(), { day: "numeric", month: "long", year: "numeric" }) })
                  : t("Amounts only, never addresses or file names. Kept for about two years.")}
            </div>
          </div>
          {asking ? (
            <div className="inline">
              <button type="button" className="btn btn--ghost" onClick={() => setAsking(false)}>
                {t("Cancel")}
              </button>
              <button
                type="button"
                className="btn btn--danger-solid"
                onClick={() => {
                  setAsking(false);
                  void attempt(api.clearTraffic().then(() => setTurn((n) => n + 1)), t("Could not clear the relay usage"));
                }}
              >
                {t("Clear")}
              </button>
            </div>
          ) : (
            <div className="inline">
              <button type="button" className="btn" disabled={!rows.length} onClick={() => void save()}>
                <Icon name="export" size={14} />
                {t("Export CSV…")}
              </button>
              <button type="button" className="btn" disabled={!history?.since} onClick={() => setAsking(true)}>
                {t("Clear…")}
              </button>
            </div>
          )}
        </div>
      </Group>
    </>
  );
}

function Count({ value }: { value: number }) {
  return <>{Math.round(useGlide(value)).toLocaleString(getLocale())}</>;
}

function Cells({ point }: { point: TrafficPoint }) {
  return KINDS.map((k) => [
    <td key={`${k.id}d`}>
      <Icon name="arrow-down" size={11} />
      {formatBytes(point[k.id].received)}
    </td>,
    <td key={`${k.id}u`} className="up">
      <Icon name="arrow-up" size={11} />
      {formatBytes(point[k.id].sent)}
    </td>,
  ]);
}

/** One stacked column an hour, day or month. */
function TrafficChart({ way, keys, points }: { way: Way; keys: string[]; points: TrafficPoint[] }) {
  const by = new Map(points.map((p) => [p.key, p]));
  const ticks = byteTicks(Math.max(0, ...points.map((p) => sumOf(p, way))));
  const top = ticks[ticks.length - 1] || 1;
  const middle = Math.floor((keys.length - 1) / 2);
  return (
    <div className="schart uchart tchart" role="img" aria-label={way === "received" ? t("Received") : t("Sent")}>
      <div className="schart__plot">
        {ticks.map((v) => (
          <div key={v} className="schart__grid" style={{ bottom: `${(v / top) * 100}%` }}>
            <span>{v ? formatBytes(v, 0) : "0"}</span>
          </div>
        ))}
        <div className="schart__cols">
          {keys.map((key, i) => {
            const p = by.get(key);
            const sum = p ? sumOf(p, way) : 0;
            const tip = [keyLabel(key, true), ...(p && sum ? KINDS.filter((k) => p[k.id][way] > 0).map((k) => `${t(k.label)}: ${formatBytes(p[k.id][way])}`) : [])].join(" · ");
            return (
              <div key={key} className="schart__col" data-tip={tip} data-tip-now="">
                <div className="tcol" style={{ height: sum ? `max(3px, ${(sum / top) * 100}%)` : 0, ["--i" as string]: (i / keys.length).toFixed(3) }}>
                  {/* From the top down: links stand on the base line. */}
                  {[...KINDS].reverse().map((k) => (
                    <i key={k.id} data-none={!p?.[k.id][way] || undefined} style={{ ...color(k.id), flexGrow: sum && p ? p[k.id][way] / sum : 0 }} />
                  ))}
                </div>
              </div>
            );
          })}
        </div>
      </div>
      <div className="schart__x">
        <span>{keyLabel(keys[0])}</span>
        {keys.length > 2 && <span>{keyLabel(keys[middle])}</span>}
        {keys.length > 1 && <span>{keyLabel(keys[keys.length - 1])}</span>}
      </div>
    </div>
  );
}

function Bars({ rows }: { rows: { key: string; label: string; bytes: number; amount?: TrafficAmount; tip?: string }[] }) {
  const max = Math.max(1, ...rows.map((r) => r.bytes));
  if (!rows.length) return <p className="snone">{t("Nothing on these days.")}</p>;
  return (
    <div className="srank tbars">
      {rows.map((r) => (
        <div key={r.key} className="srank__row" data-tip={r.tip}>
          <div className="srank__top">
            <span className="srank__name">{r.label}</span>
            <span className="srank__v">{r.amount ? <Both amount={r.amount} /> : <Bytes value={r.bytes} />}</span>
          </div>
          <div className="srank__bar">
            <i style={{ width: `${Math.max(1, (r.bytes / max) * 100)}%` }} />
          </div>
        </div>
      ))}
    </div>
  );
}

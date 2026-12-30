// Settings › Resource usage: the memory, processor time and traffic of the app and the programs it
// starts, now and over any days. Measured and kept by the core (usage.rs) on this computer.

import { useEffect, useState } from "react";
import { Segmented } from "../../components/Controls";
import { Sparkline } from "../../components/Visuals";
import { Icon } from "../../design/icons";
import { api } from "../../lib/api";
import { formatBytes, formatDuration } from "../../lib/format";
import { getLocale, t } from "../../lib/i18n";
import type { UsageBy, UsageHistory, UsageNow, UsagePoint } from "../../lib/types";
import { attempt } from "../../lib/ui";
import { byteTicks, dayKey, Group } from "./StatisticsSection";

type Metric = "memory" | "cpu" | "download" | "upload";
type Range = "today" | "week" | "month" | "year" | "custom";

const pad = (n: number) => String(n).padStart(2, "0");
const at = (key: string) => new Date(key.length === 7 ? `${key}-01T12:00:00` : key.length === 10 ? `${key}T12:00:00` : `${key}:00:00`);

/** The days of a range, both included. */
export function rangeDays(range: Exclude<Range, "custom">, now = new Date()): { from: string; to: string } {
  const [y, m, d] = [now.getFullYear(), now.getMonth(), now.getDate()];
  const from = { today: new Date(y, m, d), week: new Date(y, m, d - 6), month: new Date(y, m, d - 29), year: new Date(y, m - 11, 1) }[range];
  return { from: dayKey(from), to: dayKey(now) };
}

/** Every hour, day or month from one day to another, also those the app didn't run in. */
export function usageKeys(from: string, to: string, by: UsageBy): string[] {
  const end = at(to);
  const keys: string[] = [];
  const d = at(from);
  if (by === "month") d.setDate(1);
  while (d <= end && keys.length < 1000) {
    const day = dayKey(d);
    if (by === "hour") for (let h = 0; h < 24; h++) keys.push(`${day}T${pad(h)}`);
    else keys.push(by === "day" ? day : day.slice(0, 7));
    if (by === "month") d.setMonth(d.getMonth() + 1);
    else d.setDate(d.getDate() + 1);
  }
  return keys;
}

/** The columns that stay readable: hours for up to three days, then days, then months. */
export function groupings(from: string, to: string): UsageBy[] {
  const days = Math.round((at(to).getTime() - at(from).getTime()) / 86_400_000) + 1;
  if (days <= 1) return ["hour"];
  if (days <= 3) return ["hour", "day"];
  if (days <= 31) return ["day"];
  return days <= 100 ? ["day", "month"] : ["month"];
}

const peakOf = (p: UsagePoint, m: Metric) => ({ memory: p.memoryPeak, cpu: p.cpuPeak, download: p.downloadPeak, upload: p.uploadPeak })[m];
const cpuText = (v: number) => `${new Intl.NumberFormat(getLocale(), { maximumFractionDigits: v < 10 ? 1 : 0 }).format(v)}%`;
const show = (m: Metric, v: number, digits = 1) => (m === "cpu" ? cpuText(v) : m === "memory" ? formatBytes(v, digits) : `${formatBytes(v, digits)}/s`);

function ticksFor(m: Metric, max: number): number[] {
  if (m !== "cpu") return byteTicks(max);
  const step = [0.5, 1, 2, 5, 10, 20, 25].find((s) => max / s <= 4) ?? 25;
  return Array.from({ length: Math.max(1, Math.ceil(max / step)) + 1 }, (_, i) => i * step);
}

/** An hour, day or month of the history in words. */
export function keyLabel(key: string, long = false): string {
  const f: Intl.DateTimeFormatOptions =
    key.length === 7 ? { month: long ? "long" : "short", year: "numeric" } : key.length === 10 ? { day: "numeric", month: "short", ...(long && { weekday: "short" }) } : { hour: "numeric", minute: "2-digit", ...(long && { day: "numeric", month: "short" }) };
  return new Intl.DateTimeFormat(getLocale(), f).format(at(key));
}
const moment = (ms: number) => new Intl.DateTimeFormat(getLocale(), { day: "numeric", month: "short", hour: "numeric", minute: "2-digit" }).format(new Date(ms));

/** What it takes now, looked up while this page is open, with the last few minutes. */
function useNow() {
  const [seen, setSeen] = useState<UsageNow[]>([]);
  useEffect(() => {
    let live = true;
    const ask = () => {
      if (document.hidden) return;
      void api.usageNow().then((n) => live && n.at > 0 && setSeen((s) => (s[s.length - 1]?.at === n.at ? s : [...s.slice(-59), n])), () => undefined);
    };
    ask();
    const timer = window.setInterval(ask, 2000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, []);
  return seen;
}

export function UsageSection() {
  const seen = useNow();
  const now = seen[seen.length - 1];
  const [range, setRange] = useState<Range>("week");
  const [custom, setCustom] = useState(() => rangeDays("month"));
  const [metric, setMetric] = useState<Metric>("memory");
  const [picked, setPicked] = useState<UsageBy>("day");
  const [history, setHistory] = useState<UsageHistory | null>(null);
  const [asking, setAsking] = useState(false);
  const [turn, setTurn] = useState(0);

  const { from, to } = range === "custom" ? custom : rangeDays(range);
  const allowed = groupings(from, to);
  const by = allowed.includes(picked) ? picked : allowed[0];

  useEffect(() => {
    let live = true;
    const load = () => void api.usageHistory(from, to, by).then((h) => live && setHistory(h), () => undefined);
    load();
    const timer = window.setInterval(load, 30_000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [from, to, by, turn]);

  const total = history?.total;
  const metrics: { value: Metric; label: string }[] = [
    { value: "memory", label: t("Memory") },
    { value: "cpu", label: t("Processor") },
    { value: "download", label: t("Download speed") },
    { value: "upload", label: t("Upload speed") },
  ];
  const byLabel = { hour: t("By hour"), day: t("By day"), month: t("By month") };
  const pick = (part: "from" | "to", day: string) => {
    if (!day) return;
    // The other end moves along rather than leaving a range that ends before it starts.
    setCustom((c) => (part === "from" ? { from: day, to: day > c.to ? day : c.to } : { from: day < c.from ? day : c.from, to: day }));
  };

  return (
    <>
      <p className="lead">{t("How much memory and processor time Prism Relay takes, with the programs it starts. Measured on this computer only, while it runs.")}</p>
      <div className="group">
        <div className="group__t">{t("Now")}</div>
        <div className="stiles stiles--two">
          <div className="stile card stile--live">
            <div className="stile__l">{t("Memory")}</div>
            <div className="stile__v tnum">{now ? formatBytes(now.memory) : "—"}</div>
            <Sparkline samples={seen.map((n) => n.memory)} />
          </div>
          <div className="stile card stile--live">
            <div className="stile__l">{t("Processor")}</div>
            <div className="stile__v tnum">{now ? cpuText(now.cpu) : "—"}</div>
            <Sparkline samples={seen.map((n) => Math.max(n.cpu, 0) * 100)} />
          </div>
        </div>
        {now && now.programs.length > 0 && (
          <div className="card uprogs">
            {now.programs.map((p) => (
              <div key={p.name} className="uprogs__row">
                <span className="ellipsis">
                  {p.name}
                  {p.count > 1 && <small> ×{p.count}</small>}
                </span>
                <span className="tnum">{formatBytes(p.memory)}</span>
                <span className="tnum">{cpuText(p.cpu)}</span>
              </div>
            ))}
          </div>
        )}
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
              { value: "custom", label: t("Custom") },
            ]}
          />
          {range === "custom" && (
            <span className="ubar__dates">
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
        <div className="umetrics" role="tablist" aria-label={t("Resource usage")}>
          {metrics.map((m) => (
            <button key={m.value} type="button" role="tab" aria-selected={metric === m.value} className="umetric" onClick={() => setMetric(m.value)}>
              <span className="stile__l">{m.label}</span>
              <b className="tnum">{total?.secs ? show(m.value, total[m.value]) : "—"}</b>
              <small className="tnum">{total?.secs ? t("Peak: {value}", { value: show(m.value, peakOf(total, m.value)) }) : " "}</small>
              <small>{total?.secs && m.value === "memory" ? moment(total.memoryPeakAt) : total?.secs && m.value === "cpu" ? moment(total.cpuPeakAt) : " "}</small>
            </button>
          ))}
        </div>
        {total && !total.secs ? (
          <p className="snone">
            <Icon name="activity" size={18} />
            {t("Nothing was measured on these days.")}
          </p>
        ) : (
          <UsageChart metric={metric} name={metrics.find((m) => m.value === metric)!.label} keys={usageKeys(from, to, by)} points={history?.points ?? []} />
        )}
      </Group>

      <Group>
        <div className="srow">
          <div className="srow__txt">
            <div className="srow__t1">{asking ? t("Clear the usage history?") : t("Usage history")}</div>
            <div className="srow__t2">
              {asking
                ? t("This can't be undone.")
                : history?.since
                  ? t("Measured since {date}. Kept for about two years.", { date: at(history.since).toLocaleDateString(getLocale(), { day: "numeric", month: "long", year: "numeric" }) })
                  : t("Kept for about two years.")}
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
                  void attempt(api.clearUsage().then(() => setTurn((n) => n + 1)), t("Could not clear the usage history"));
                }}
              >
                {t("Clear")}
              </button>
            </div>
          ) : (
            <button type="button" className="btn" disabled={!history?.since} onClick={() => setAsking(true)}>
              {t("Clear usage history…")}
            </button>
          )}
        </div>
      </Group>
    </>
  );
}

/** One column an hour, day or month: solid up to the average, faint up to the peak. */
function UsageChart({ metric, name, keys, points }: { metric: Metric; name: string; keys: string[]; points: UsagePoint[] }) {
  const by = new Map(points.map((p) => [p.key, p]));
  const ticks = ticksFor(metric, Math.max(0, ...points.map((p) => peakOf(p, metric))));
  const top = ticks[ticks.length - 1] || 1;
  const middle = Math.floor((keys.length - 1) / 2);
  return (
    <div className="schart uchart" role="img" aria-label={name}>
      <div className="uchart__legend">
        <span>
          <i /> {t("Average")}
        </span>
        <span>
          <i className="peak" /> {t("Peak")}
        </span>
      </div>
      <div className="schart__plot">
        {ticks.map((v) => (
          <div key={v} className="schart__grid" style={{ bottom: `${(v / top) * 100}%` }}>
            <span>{v ? show(metric, v, 0) : "0"}</span>
          </div>
        ))}
        <div className="schart__cols">
          {keys.map((key) => {
            const p = by.get(key);
            const tip = p ? [keyLabel(key, true), t("Average {value}", { value: show(metric, p[metric]) }), t("Peak: {value}", { value: show(metric, peakOf(p, metric)) }), t("Open for {time}", { time: formatDuration(p.secs) })].join(" · ") : keyLabel(key, true);
            return (
              <div key={key} className="schart__col" data-tip={tip} data-tip-now="">
                {p && (
                  <>
                    <i className="peak" style={{ height: `${(peakOf(p, metric) / top) * 100}%` }} />
                    <i style={{ height: p[metric] > 0 ? `max(2px, ${(p[metric] / top) * 100}%)` : 0 }} />
                  </>
                )}
              </div>
            );
          })}
        </div>
      </div>
      <div className="schart__x">
        <span>{keyLabel(keys[0])}</span>
        {keys.length > 2 && <span>{keyLabel(keys[middle])}</span>}
        <span>{keyLabel(keys[keys.length - 1])}</span>
      </div>
    </div>
  );
}

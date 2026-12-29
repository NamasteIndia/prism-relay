// Settings › Torrents: torrents on or off, seeding (sharing finished ones) with its limits, what is
// shared now and has been uploaded so far, trackers, and creating torrents.

import { useEffect, useState } from "react";
import { ListField, NumberField, RateField, Row, Select, Toggle } from "../../components/Controls";
import { Icon } from "../../design/icons";
import { patchSettings } from "../../lib/actions";
import { api, type TrackerListStatus } from "../../lib/api";
import { formatBytes, formatDate, formatDuration, formatSpeed } from "../../lib/format";
import { getLocale, t } from "../../lib/i18n";
import { useApp } from "../../lib/store";
import type { Settings } from "../../lib/types";
import { attempt } from "../../lib/ui";
import { Group } from "./StatisticsSection";

const save = (connection: Partial<Settings["connection"]>) => void patchSettings({ connection });

/** Settings from before 1.5.0 have no switch: a ratio of 0 meant off there. */
export const seedingOn = (c: Settings["connection"]) => c.torrentSeeding ?? (c.torrentSeedRatio ?? 0) > 0;

export function TorrentsSection({ s }: { s: Settings }) {
  const c = s.connection;
  const on = c.torrentsEnabled !== false;
  const seeding = seedingOn(c);
  const ratio = c.torrentSeedRatio ?? 0;
  const ratios = [...new Set([0, 0.5, 1, 2, 3, 5, 10, ratio])].sort((a, b) => a - b);
  const create = c.torrentCreate !== false;
  return (
    <>
      <Group>
        <Toggle
          title={t("Torrents")}
          hint={t("Off: Prism Relay makes no BitTorrent connections at all (DHT, peers, trackers, UPnP), even with torrents in the list. Turning it off stops running torrents; after turning it back on, restart Prism Relay.")}
          value={on}
          onChange={(v) => save({ torrentsEnabled: v })}
        />
        {!on && <Row title={t(".torrent files")} hint={t("With torrents off, links to .torrent files are saved as ordinary files. Magnet links need torrents on.")} />}
      </Group>
      {on && (
        <>
          <Group title={t("Seeding")}>
            <Toggle
              title={t("Share finished torrents")}
              hint={t("Others can download from you once a torrent is complete. It goes on after a restart, as long as the files stay where they are.")}
              value={seeding}
              onChange={(v) => save(v && !ratio ? { torrentSeeding: true, torrentSeedRatio: 1 } : { torrentSeeding: v })}
            />
            {seeding && (
              <>
                <Row title={t("Stop at ratio")} hint={t("How many times its own size a torrent uploads")}>
                  <Select
                    label={t("Stop at ratio")}
                    value={ratio}
                    onChange={(v) => save({ torrentSeeding: true, torrentSeedRatio: v })}
                    options={ratios.map((r) => ({ value: r, label: r ? t("Up to {ratio}× its size", { ratio: r }) : t("No limit") }))}
                    width={210}
                  />
                </Row>
                <Row title={t("Share for at most")} hint={t("In minutes; 0 = no time limit")}>
                  <NumberField value={c.torrentSeedMinutes ?? 0} min={0} max={100_000} suffix="min" label={t("Share for at most")} onCommit={(v) => save({ torrentSeedMinutes: v })} width={110} />
                </Row>
              </>
            )}
            <Row title={t("Upload limit")} hint={t("For all torrents together")}>
              <RateField value={c.torrentUploadLimit ?? 0} onCommit={(v) => save({ torrentUploadLimit: v })} label={t("Upload limit")} width={150} />
            </Row>
          </Group>
          <Shares />
          <Group title={t("Trackers")}>
            <Row title={t("Extra trackers")} hint={t("Added to every torrent next to its own; private torrents keep only theirs")} align="start">
              <ListField value={c.torrentTrackers ?? []} onCommit={(v) => save({ torrentTrackers: v })} label={t("Extra trackers")} placeholder="udp://tracker.example.org:1337/announce" rows={3} />
            </Row>
            <Toggle
              title={t("Tracker lists that update themselves")}
              hint={t("Reads these public lists once a day and adds the trackers that work to every torrent.")}
              value={c.trackerListsEnabled ?? false}
              onChange={(v) => save({ trackerListsEnabled: v })}
            />
            {c.trackerListsEnabled && (
              <>
                <Row title={t("Tracker lists")} align="start">
                  <ListField value={c.trackerLists ?? []} onCommit={(v) => save({ trackerLists: v })} label={t("Tracker lists")} placeholder="https://example.org/trackers.txt" rows={2} />
                </Row>
                <TrackerListRow lists={(c.trackerLists ?? []).join(" ")} />
              </>
            )}
          </Group>
        </>
      )}
      <Group title={t("Create torrent")}>
        <Toggle title={t("Create torrents")} hint={t("Makes a .torrent file and a magnet link for your own files. In the sidebar under Tools.")} value={create} onChange={(v) => save({ torrentCreate: v })} />
        {create && (
          <Row title={t("Create torrent")}>
            <button type="button" className="btn" onClick={() => void attempt(api.openWindow("maketorrent"))}>
              <Icon name="plus" size={14} /> {t("Choose files…")}
            </button>
          </Row>
        )}
      </Group>
    </>
  );
}

/** What is shared now, and everything uploaded so far. */
function Shares() {
  const sharing = useApp((s) => s.sharing);
  const [total, setTotal] = useState<number | null>(null);
  // The list is reported anew every two seconds while something is shared.
  useEffect(() => void api.seededBytes().then(setTotal, () => undefined), [sharing]);
  const speed = sharing.reduce((sum, x) => sum + x.uploadSpeed, 0);
  const ratio = new Intl.NumberFormat(getLocale(), { maximumFractionDigits: 2 });
  return (
    <div className="group">
      <div className="stiles stiles--three">
        <div className="stile card">
          <div className="stile__l">{t("Uploaded in total")}</div>
          <div className="stile__v tnum">{total == null ? "—" : formatBytes(total)}</div>
        </div>
        <div className="stile card">
          <div className="stile__l">{t("Sharing")}</div>
          <div className="stile__v tnum">{sharing.length}</div>
        </div>
        <div className="stile card">
          <div className="stile__l">{t("Upload speed")}</div>
          <div className="stile__v tnum">{speed ? formatSpeed(speed) : "0 B/s"}</div>
        </div>
      </div>
      <div className="card">
        {sharing.length === 0 ? (
          <p className="snone">
            <Icon name="upload" size={18} />
            {t("Nothing is shared at the moment.")}
          </p>
        ) : (
          sharing.map((x) => (
            <Row key={x.infoHash} title={x.name} hint={[formatBytes(x.uploaded), `${ratio.format(x.size ? x.uploaded / x.size : 0)}×`, formatDuration(x.secs), `${t("Peers")}: ${x.peers}`].join(" · ")}>
              <button type="button" className="btn btn--sm" aria-label={t("Stop sharing {name}", { name: x.name })} onClick={() => void attempt(api.stopSharing(x.infoHash), t("Could not stop sharing"))}>
                {t("Stop")}
              </button>
            </Row>
          ))
        )}
      </div>
    </div>
  );
}

function TrackerListRow({ lists }: { lists: string }) {
  const [status, setStatus] = useState<TrackerListStatus | null>(null);
  const [busy, setBusy] = useState(false);
  // Turned on or changed, the lists are read right away: look again until that is done.
  useEffect(() => {
    const load = () => void api.trackerListStatus().then(setStatus, () => undefined);
    load();
    const timer = window.setInterval(load, 3000);
    return () => window.clearInterval(timer);
  }, [lists]);
  const update = async () => {
    setBusy(true);
    const r = await attempt(api.updateTrackerLists(), t("Could not read the tracker lists"));
    if (r) setStatus(r);
    setBusy(false);
  };
  const found = status?.updatedAt ? `${t("{working} of {listed} trackers work", { working: status.working, listed: status.listed })} · ${formatDate(status.updatedAt)}` : t("Not read yet");
  return (
    <Row title={t("Trackers found")} hint={status?.error ? `${found} · ${status.error}` : found}>
      <button type="button" className="btn btn--sm" disabled={busy} onClick={() => void update()}>
        {busy ? t("Updating…") : t("Update now")}
      </button>
    </Row>
  );
}

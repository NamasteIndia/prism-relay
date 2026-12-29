// Settings › V2Ray: the servers, what goes through the one in use, and whether it works. The engine
// that connects to them is run by the core (manager/v2ray.rs).

import { useEffect, useState } from "react";
import { ListField, NumberField, Row, TextArea, Toggle } from "../../components/Controls";
import { countryName, Flag } from "../../components/ServerFlag";
import { Icon } from "../../design/icons";
import { type DeepPartial, patchSettings } from "../../lib/actions";
import { api } from "../../lib/api";
import { t } from "../../lib/i18n";
import { pingLevel } from "../../lib/relay";
import type { Settings, V2rayStatus } from "../../lib/types";
import { attempt } from "../../lib/ui";
import { copyText } from "../../lib/win";
import { Group } from "./StatisticsSection";

type V2ray = NonNullable<Settings["v2ray"]>;
const save = (v2ray: Partial<V2ray>) => void patchSettings({ v2ray } as DeepPartial<Settings>);

/** Like the core: the first one if the chosen one is gone. */
export const chosenServer = (v: V2ray) => v.servers.find((x) => x.id === v.server) ?? v.servers[0];

/** Settings from before 1.7.0 don't have it. */
const OFF: V2ray = { enabled: false, servers: [], server: "", files: true, torrents: false, browser: false, tunnel: false, direct: [], port: 10818 };

export function V2raySection({ s }: { s: Settings }) {
  const v = s.v2ray ?? OFF;
  const [text, setText] = useState("");
  const inUse = chosenServer(v);
  const add = async () => {
    if ((await attempt(api.v2rayAdd(text), t("Could not add the server"))) !== undefined) setText("");
  };
  return (
    <>
      <p className="lead">{t("Connects through a V2Ray server without another app. Its engine, Xray, is downloaded from GitHub the first time you turn this on.")}</p>
      <Group>
        <Toggle title={t("Use V2Ray")} hint={t("Takes the place of the proxy and the Cloudflare relay. If the server stops working, downloads fail instead of connecting directly.")} value={v.enabled} onChange={(on) => save({ enabled: on })} />
        {v.enabled && <Status tunnel={!!v.tunnel} />}
      </Group>
      <Group title={t("Servers")}>
        {v.servers.length > 0 && (
          <div role="radiogroup" aria-label={t("Servers")}>
            {v.servers.map((x) => (
              <div key={x.id} className="srow v2srv">
                <button type="button" role="radio" aria-checked={x === inUse} className="v2srv__pick" onClick={() => save({ server: x.id })}>
                  <span className="v2srv__dot" />
                  <span className="srow__txt">
                    <span className="srow__t1">{x.name}</span>
                    <span className="srow__t2">{`${x.kind.toUpperCase()} · ${x.address}`}</span>
                  </span>
                </button>
                <button type="button" className="btn btn--sm" onClick={() => void copyText(x.link)}>
                  {t("Copy link")}
                </button>
                <button type="button" className="btn btn--sm" aria-label={`${t("Remove")}: ${x.name}`} onClick={() => save({ servers: v.servers.filter((o) => o.id !== x.id) })}>
                  <Icon name="delete" size={14} />
                </button>
              </div>
            ))}
          </div>
        )}
        <Row title={t("Add servers")} hint={t("Paste vless://, vmess:// or trojan:// links, one per line")} align="start">
          <div className="v2add">
            <TextArea value={text} onChange={setText} label={t("Add servers")} placeholder="vless://…" rows={3} />
            <button type="button" className="btn" disabled={!text.trim()} onClick={() => void add()}>
              <Icon name="plus" size={14} /> {t("Add")}
            </button>
          </div>
        </Row>
      </Group>
      <Group title={t("What goes through it")}>
        <Toggle title={t("Files and videos")} hint={t("Applies to downloads that start after the change. FTP and the site grabber connect directly.")} value={v.files} onChange={(on) => save({ files: on })} />
        <Toggle title={t("Torrents")} hint={t("Connections to peers go through it; the DHT and UDP trackers connect directly. Takes effect after a restart.")} value={v.torrents} onChange={(on) => save({ torrents: on })} />
        <Toggle title={t("Browser")} hint={t("Sets the proxy script in Windows, which most browsers follow. They connect directly again when V2Ray stops.")} value={v.browser} onChange={(on) => save({ browser: on })} />
        <Toggle title={t("Whole device")} hint={t("Every program on this computer, like sing-box or v2rayN's TUN mode. Windows asks for permission each time it starts. Downloads in Prism Relay still follow the switches above.")} value={!!v.tunnel} onChange={(on) => save({ tunnel: on })} />
        <Row title={t("Excluded sites")} hint={t("These connect directly, with their subdomains. Your home network always does.")} align="start">
          <ListField value={v.direct} onCommit={(direct) => save({ direct })} label={t("Excluded sites")} placeholder="example.com" rows={2} />
        </Row>
        <Row title={t("Local port")} hint={t("Other apps on this computer can use it too, as a SOCKS5 or HTTP proxy at {address}", { address: `127.0.0.1:${v.port}` })}>
          <NumberField value={v.port} min={1024} max={65535} label={t("Local port")} onCommit={(port) => save({ port })} width={110} />
        </Row>
      </Group>
      <p className="v2note">{t("Cloudflare's terms don't allow VPN or proxy services on Workers, so a server that runs on a Worker can get that account suspended.")}</p>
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

/** Asked for every second while it can be seen; the core only reads it out. */
function Status({ tunnel }: { tunnel: boolean }) {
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
      {s.tunnelDeclined && !tunnel && (
        <p className="rcard__note">
          <Icon name="warning" size={13} /> {t("Windows didn't get your permission, so Whole device was turned off.")}
        </p>
      )}
      {s.restartForTorrents && (
        <p className="rcard__note">
          <Icon name="warning" size={13} /> {t("Restart Prism Relay for the change to count for torrents.")}
        </p>
      )}
    </div>
  );
}

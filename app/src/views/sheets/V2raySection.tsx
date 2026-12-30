// Settings › V2Ray: the servers, what goes through the one in use, and whether it works. The engine
// that connects to them is run by the core (manager/v2ray.rs).

import { useState } from "react";
import { ListField, NumberField, Row, TextArea, Toggle } from "../../components/Controls";
import { EngineStatus, KillSwitch } from "../../components/WholeDevice";
import { Icon } from "../../design/icons";
import { type DeepPartial, patchSettings } from "../../lib/actions";
import { api } from "../../lib/api";
import { t } from "../../lib/i18n";
import { openUrl } from "../../lib/links";
import type { Settings } from "../../lib/types";
import { attempt } from "../../lib/ui";
import { copyText } from "../../lib/win";
import { Group } from "./StatisticsSection";

type V2ray = NonNullable<Settings["v2ray"]>;
const save = (v2ray: Partial<V2ray>) => void patchSettings({ v2ray } as DeepPartial<Settings>);

/** Like the core: the first one if the chosen one is gone. */
export const chosenServer = (v: V2ray) => v.servers.find((x) => x.id === v.server) ?? v.servers[0];

/** One click to Cloudflare WARP, after a word on what that does. Gone once WARP is in the list. */
function Warp() {
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const get = async () => {
    setBusy(true);
    await attempt(api.v2rayWarp(), t("Could not get Cloudflare WARP"));
    setBusy(false);
  };
  return (
    <>
      <Row title="Cloudflare WARP" hint={t("Cloudflare's free VPN, in one click. It carries sites on Cloudflare and UDP too, but gives you an address in or near your own country.")}>
        <button type="button" className="btn" aria-expanded={asking} disabled={asking} onClick={() => setAsking(true)}>
          {t("Get WARP")}
        </button>
      </Row>
      {asking && (
        <div className="v2warp">
          <p>
            {t("This registers your computer with Cloudflare as a new WARP device and turns V2Ray on. Prism Relay isn't Cloudflare's app and uses an interface Cloudflare doesn't offer officially: it may stop working or be blocked at any time.")}{" "}
            <button type="button" className="linklike" onClick={() => void attempt(openUrl("https://www.cloudflare.com/application/terms/"))}>
              {t("Read Cloudflare's terms")}
            </button>
          </p>
          <div>
            <button type="button" className="btn" disabled={busy} onClick={() => setAsking(false)}>
              {t("Cancel")}
            </button>
            <button type="button" className="btn btn--primary" disabled={busy} onClick={() => void get()}>
              {busy ? t("Connecting…") : t("Agree and connect")}
            </button>
          </div>
        </div>
      )}
    </>
  );
}

const isWarp = (address: string) => /\.cloudflareclient\.com:\d+$/i.test(address);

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
      <p className="lead">{t("Connects through a V2Ray or WireGuard server without another app. Its engine, Xray, is downloaded from GitHub the first time you turn this on.")}</p>
      <Group>
        <Toggle title={t("Use V2Ray")} hint={t("Takes the place of the proxy and the Cloudflare relay. If the server stops working, downloads fail instead of connecting directly.")} value={v.enabled} onChange={(on) => save({ enabled: on })} />
        {v.enabled && <EngineStatus way="v2ray" tunnel={!!v.tunnel} />}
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
                    <span className="srow__t2">{`${x.kind === "wireguard" ? "WireGuard" : x.kind.toUpperCase()} · ${x.address}`}</span>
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
        {!v.servers.some((x) => isWarp(x.address)) && <Warp />}
        <Row title={t("Add servers")} hint={t("Paste vless://, vmess://, trojan:// or wireguard:// links, one per line, or a whole WireGuard configuration")} align="start">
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
        {v.tunnel && <KillSwitch value={v.killSwitch} onChange={(on) => save({ killSwitch: on })} />}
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

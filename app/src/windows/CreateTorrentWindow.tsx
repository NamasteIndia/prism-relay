import { useEffect, useRef, useState } from "react";
import { Checkbox, ListField, TextField } from "../components/Controls";
import { ProgressBar } from "../components/Visuals";
import { WindowFrame } from "../components/WindowFrame";
import { Icon } from "../design/icons";
import { api, type CreatedTorrent, inTauri, onCoreEvent, type TorrentContent } from "../lib/api";
import { formatBytes } from "../lib/format";
import { t } from "../lib/i18n";
import { showInFolderLabel } from "../lib/platform";
import { useApp } from "../lib/store";
import { attempt } from "../lib/ui";
import { copyText, pickFile, pickFolder, pickSavePath, win } from "../lib/win";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** "Create torrent": a `.torrent` file for a file or folder on this computer, and sharing it. */
export default function CreateTorrentWindow() {
  const ownTrackers = useApp((s) => s.settings?.connection.torrentTrackers);
  const torrentsOn = useApp((s) => s.settings?.connection.torrentsEnabled !== false);
  const [content, setContent] = useState<TorrentContent | null>(null);
  const [reading, setReading] = useState(false);
  const [trackers, setTrackers] = useState<string[]>(ownTrackers ?? []);
  const [comment, setComment] = useState("");
  const [isPrivate, setPrivate] = useState(false);
  const [share, setShare] = useState(true);
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState("");
  const [made, setMade] = useState<CreatedTorrent | null>(null);
  const [copied, setCopied] = useState(false);
  const [over, setOver] = useState(false);
  const working = useRef(false);

  const choose = async (path: string | null) => {
    if (!path || working.current) return;
    setReading(true);
    setError("");
    setMade(null);
    try {
      setContent(await api.torrentContent(path));
    } catch (e) {
      setContent(null);
      setError(message(e));
    } finally {
      setReading(false);
    }
  };
  const chooseRef = useRef(choose);
  chooseRef.current = choose;

  useEffect(() => {
    const off: (() => void)[] = [];
    let gone = false;
    const keep = (u: () => void) => (gone ? u() : void off.push(u));
    void onCoreEvent((e) => {
      if (e.type === "torrentCreation" && working.current) setProgress(e.payload.total ? e.payload.done / e.payload.total : 0);
    }).then(keep);
    if (inTauri) {
      void import("@tauri-apps/api/webview")
        .then(({ getCurrentWebview }) =>
          getCurrentWebview().onDragDropEvent((e) => {
            const p = e.payload;
            if (p.type === "enter" || p.type === "over") setOver(true);
            else setOver(false);
            if (p.type === "drop") void chooseRef.current(p.paths[0] ?? null);
          }),
        )
        .then(keep);
    }
    return () => {
      gone = true;
      off.forEach((u) => u());
      // Closed while it reads the files: nobody is waiting for the result.
      if (working.current) void api.cancelCreateTorrent();
    };
  }, []);

  const create = async () => {
    if (!content || working.current) return;
    const saveTo = inTauri ? await pickSavePath(content.saveTo, [{ name: "Torrent", extensions: ["torrent"] }]) : content.saveTo;
    if (!saveTo) return;
    working.current = true;
    setProgress(0);
    setError("");
    try {
      setMade(await api.createTorrent({ path: content.path, saveTo, trackers, comment, private: isPrivate, share: share && torrentsOn }));
    } catch (e) {
      const why = message(e);
      if (why !== "cancelled") setError(why);
    } finally {
      working.current = false;
      setProgress(null);
    }
  };

  const busy = progress !== null;
  const needsTracker = isPrivate && !trackers.length;

  return (
    <WindowFrame kind="maketorrent" title={t("Create torrent")} icon={<Icon name="torrent" size={17} className="text-accent" />} className="maketorrent" minimizable>
      <div className="wbody">
        {content ? (
          <div className="filecard">
            <span className="file-tile" style={{ ["--tint" as string]: "var(--type-archive)", width: 44, height: 44 }}>
              <Icon name={content.folder ? "folder" : "file"} size={24} />
            </span>
            <div className="grow">
              <b className="fname-static">{content.name}</b>
              <div className="tags">
                <span className="badge">{formatBytes(content.size)}</span>
                <span className="badge">{t("{count} files", { count: content.fileCount })}</span>
              </div>
            </div>
            {!busy && (
              <button type="button" className="btn btn--ghost btn--sm" onClick={() => setContent(null)}>
                {t("Change…")}
              </button>
            )}
          </div>
        ) : (
          <div className={`tdrop tdrop--pick${over ? " is-over" : ""}`}>
            <span className="tdrop__icon">
              <Icon name={reading ? "retry" : "torrent"} size={26} className={reading ? "anim-spin" : undefined} />
            </span>
            <b>{reading ? t("Reading…") : t("Drop a file or folder here")}</b>
            <span className="inline">
              <button type="button" className="btn btn--sm" onClick={() => void pickFile([{ name: t("All files"), extensions: ["*"] }]).then((p) => choose(p ?? demo("Holiday.mp4")))}>
                {t("Choose a file…")}
              </button>
              <button type="button" className="btn btn--sm" onClick={() => void pickFolder().then((p) => choose(p ?? demo("Holiday photos")))}>
                {t("Choose a folder…")}
              </button>
            </span>
          </div>
        )}

        {made ? (
          <div className="banner banner--info" role="status">
            <Icon name="status-completed" size={16} />
            <span className="grow">
              <b>{t("The torrent file is ready.")}</b>{" "}
              {made.sharing && t("It is being shared until you stop it in the status bar or in Settings › Torrents.")}
              {made.shareError && <span className="text-danger">{made.shareError}</span>}
            </span>
          </div>
        ) : (
          <>
            <div className="field">
              <span className="field__label">{t("Trackers")}</span>
              <ListField value={trackers} onCommit={setTrackers} label={t("Trackers")} placeholder="udp://tracker.example.org:1337/announce" rows={3} />
              <span className={`field__hint${needsTracker ? " text-danger" : ""}`}>
                {needsTracker ? t("A private torrent needs a tracker.") : t("They help others find it. Without one, a torrent is found more slowly.")}
              </span>
            </div>
            <div className="field">
              <span className="field__label">{t("Comment")}</span>
              <TextField value={comment} onChange={setComment} label={t("Comment")} />
            </div>
            <Checkbox checked={isPrivate} onChange={setPrivate}>
              {t("Private: only its own trackers may find people for it")}
            </Checkbox>
            {torrentsOn && (
              <Checkbox checked={share} onChange={setShare}>
                {t("Share it from this computer now")}
              </Checkbox>
            )}
          </>
        )}
        {busy && <ProgressBar value={progress} state="active" size="thin" label={t("Create torrent")} />}
        {error && (
          <span className="field__hint text-danger" role="alert">
            {error}
          </span>
        )}
      </div>
      <footer className="dialog__footer">
        <span className="spacer" />
        {made ? (
          <>
            {made.magnet && (
              <button type="button" className="btn btn--ghost" onClick={() => void copyText(made.magnet!).then(setCopied)}>
                <Icon name="magnet" size={15} /> {copied ? t("Copied") : t("Copy magnet link")}
              </button>
            )}
            <button type="button" className="btn btn--ghost" onClick={() => void attempt(api.revealPath(made.path), t("Could not open the folder"))}>
              {showInFolderLabel()}
            </button>
            <button type="button" className="btn btn--primary" onClick={() => void win.close()}>
              {t("Close")}
            </button>
          </>
        ) : busy ? (
          <button type="button" className="btn btn--ghost" onClick={() => void api.cancelCreateTorrent()}>
            {t("Stop")}
          </button>
        ) : (
          <>
            <button type="button" className="btn btn--ghost" onClick={() => void win.close()}>
              {t("Cancel")}
            </button>
            <button type="button" className="btn btn--primary" disabled={!content || needsTracker} onClick={() => void create()}>
              {t("Create torrent")}
            </button>
          </>
        )}
      </footer>
    </WindowFrame>
  );
}

/** The browser preview has no file picker with real paths. */
const demo = (name: string) => (inTauri ? null : `C:\\Users\\you\\Videos\\${name}`);

"""Downloads the same files with Prism Relay and other download managers and measures each.

    python scripts/benchmark/bench.py --managers C:\\managers --out bench [--rounds 3] [--only prism,idm] [--quick]

Run it on a throwaway Windows machine after install.ps1 (benchmark.yml does): it changes the apps'
settings and closes them. How it measures, and what the results mean: docs/benchmarks.md.
"""
import argparse, base64, hashlib, io, json, os, shutil, sqlite3, statistics, subprocess, sys, threading, time
import urllib.request
from pathlib import Path

import psutil

HERE = Path(__file__).resolve().parent
PORT = 8099
MIB = 1 << 20
LOCAL, ROAMING, HOME = Path(os.environ["LOCALAPPDATA"]), Path(os.environ["APPDATA"]), Path.home()
# On the drive of the user's folders, where the apps keep their temporary files, too.
WORK = Path("C:/bench")
PARTIAL = (".prismpart", ".aria2", ".crdownload", ".fdmdownload", ".part", ".tmp", ".motrix", ".abdm")

# id, title, size, server options, time limit in seconds
SCENARIOS = [
    ("throttled", "Each connection limited to 4 MiB/s (512 MiB)", 512 * MIB, f"throttle={4 * MIB}", 200),
    ("limit4", "At most 4 connections, 4 MiB/s each (256 MiB)", 256 * MIB, f"throttle={4 * MIB}&limit=4", 200),
    ("drops", "Connections keep breaking, 4 MiB/s each (256 MiB)", 256 * MIB, f"throttle={4 * MIB}&drop=0.02", 200),
    ("raw", "No limit at all (2 GiB)", 2048 * MIB, "", 120),
]
# The Debian installer from Debian's own server in Sweden; its name and SHA-256 are read from there.
DEBIAN = "https://cdimage.debian.org/debian-cd/current/amd64/iso-cd/"


def http(url, body=None, headers=None, timeout=30):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(url, data, {"content-type": "application/json", **(headers or {})})
    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(req, timeout=timeout) as r:
        return r.read().decode()


def wait_for(what, seconds, check):
    end = time.time() + seconds
    while True:
        try:
            if check():
                return
        except Exception as e:  # not up yet
            if time.time() > end:
                raise RuntimeError(f"{what}: {e}")
        if time.time() > end:
            raise RuntimeError(f"{what}: not in time")
        time.sleep(0.5)


def first(root, pattern):
    return next(iter(sorted(Path(root).glob(pattern))), None)


def screenshot(name):
    """Into the log as well: `base64 -d` of the line gives the picture."""
    try:
        from PIL import ImageGrab
        img = ImageGrab.grab()
        img.save(OUT / f"{name}.png")
        img.thumbnail((1000, 800))
        b = io.BytesIO()
        img.convert("RGB").save(b, "JPEG", quality=45)
        print(f"SHOT {name} {base64.b64encode(b.getvalue()).decode()}", flush=True)
    except Exception as e:
        print("no screenshot:", e)


class Tool:
    """One app. `names`: its processes. `folder`: where it saves."""
    names, folder, note = (), WORK / "files", ""

    def start(self): ...
    def add(self, url, name): raise NotImplementedError

    def tick(self):
        """Called once a second while it downloads."""

    def spawn(self, *args, **kw):
        return subprocess.Popen([str(a) for a in args], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **kw)

    def processes(self):
        return [p for p in psutil.process_iter(["name"]) if (p.info["name"] or "").lower() in self.names]

    def stop(self):
        for p in self.processes():
            try:
                p.kill()
            except psutil.Error:
                pass
        time.sleep(2)


class Prism(Tool):
    title, names = "Prism Relay", ("prism-relay.exe", "msedgewebview2.exe")
    connections = None

    def __init__(self):
        self.dir = LOCAL / "Prism"
        self.cli = first(self.dir, "**/prism-native-host*.exe")
        self.exe = self.dir / "prism-relay.exe"
        self.data = WORK / "prism-data"
        self.version = version(self.exe)

    def start(self):
        os.environ["PRISM_DATA_DIR"] = str(self.data)
        db = self.data / "prism.db"
        if not db.exists():  # the first start creates it
            self.spawn(self.exe, "--show")
            wait_for("Prism's database", 60, db.exists)
            time.sleep(8)
            self.stop()
        settings = {
            "automation": {"enabled": True}, "onboardingDone": True, "lastSeenVersion": "999.0.0",
            "general": {"checkUpdates": False, "showProgressWindow": False, "showCompletionDialog": False, "language": "en"},
            "video": {"autoUpdate": False},
        }
        if self.connections:
            settings["downloads"] = {"defaultConnections": self.connections}
        con = sqlite3.connect(db)
        con.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('settings',?)", (json.dumps(settings),))
        con.commit()
        con.close()
        self.spawn(self.exe, "--show")
        wait_for("Prism", 60, lambda: subprocess.run([self.cli, "stats"], capture_output=True).returncode == 0)

    def add(self, url, name):
        r = subprocess.run([self.cli, "add", url, "--folder", self.folder, "--name", name], capture_output=True, text=True)
        if r.returncode:
            raise RuntimeError(r.stderr)


class Prism16(Prism):
    title, connections = "Prism Relay, set to 16 connections", 16


class Idm(Tool):
    title, names = "Internet Download Manager", ("idman.exe", "iemonitor.exe", "idmmsghost.exe", "idmintegrator64.exe", "idmbroker.exe")

    def __init__(self):
        self.exe = Path("C:/Program Files (x86)/Internet Download Manager/IDMan.exe")
        self.version = version(self.exe).replace(", ", ".")
        self.stop()

    def programs(self, old, new):
        """Without its programs, it can't take over the browser's downloads while others are measured."""
        for f in list(self.exe.parent.glob("*" + old)):
            if f.name.lower().startswith(("idman.", "iemonitor.", "idmmsghost.", "idmintegrator64.", "idmbroker.")):
                f.rename(f.with_name(f.name[:-len(old)] + new))

    def start(self):
        self.programs(".exe.off", ".exe")
        self.spawn(self.exe)
        for _ in range(15):
            time.sleep(1)
            self.tick()

    def stop(self):
        super().stop()
        self.programs(".exe", ".exe.off")

    def tick(self):
        """Answers what the trial version asks (No to buying it now) and closes its notes, which hold up downloads."""
        import ctypes
        from ctypes import wintypes
        user, found = ctypes.windll.user32, []
        mine = {p.pid for p in self.processes()}

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def each(window, _):
            pid, text = wintypes.DWORD(), ctypes.create_unicode_buffer(200)
            user.GetWindowThreadProcessId(window, ctypes.byref(pid))
            user.GetWindowTextW(window, text, 200)
            if pid.value in mine and user.IsWindowVisible(window):
                found.append((window, text.value))
            return True

        user.EnumWindows(each, 0)
        for window, text in found:
            if user.GetDlgItem(window, 7) and text.startswith(("IDM", "Internet Download Manager 6.")):
                user.PostMessageW(window, 0x111, 7, 0)  # No
            elif text.lower() in ("idm", "idm browser integration", "download complete", "tip of the day"):
                user.PostMessageW(window, 0x10, 0, 0)  # close

    def add(self, url, name):
        self.spawn(self.exe, "/d", url, "/p", self.folder, "/f", name, "/n")


class Fdm(Tool):
    title, names = "Free Download Manager", ("fdm.exe", "helperservice.exe", "wenativehost.exe", "crashreporter.exe")
    folder = HOME / "Downloads"

    def __init__(self):
        self.exe = Path("C:/Program Files/Softdeluxe/Free Download Manager/fdm.exe")
        self.version = version(self.exe)

    def start(self):
        self.spawn(self.exe)
        time.sleep(15)

    def add(self, url, name):
        # It asks before each download; the time starts when the question is answered.
        self.spawn(self.exe, url)
        time.sleep(6)
        if CHECK:
            screenshot("fdm-question")
        press_enter()
        return time.time()


class Motrix(Tool):
    title, names = "Motrix", ("motrix.exe", "aria2c.exe", "motrix-native-host.exe")

    def __init__(self):
        self.exe = LOCAL / "Programs/Motrix/Motrix.exe"
        self.version = version(self.exe)
        self.settings = ROAMING / "Motrix/settings.json"

    def start(self):
        if not self.settings.exists():
            self.spawn(self.exe)
            wait_for("Motrix's settings", 60, self.settings.exists)
            time.sleep(8)
            self.stop()
        s = json.loads(self.settings.read_text("utf-8"))
        s.setdefault("onboarding", {})["disclaimerAccepted"] = True
        self.settings.write_text(json.dumps(s), "utf-8")
        self.token = "token:" + s["engine"]["rpcSecret"]
        self.spawn(self.exe)
        wait_for("Motrix", 60, lambda: self.rpc("getVersion"))
        time.sleep(3)

    def rpc(self, method, *params):
        return http("http://127.0.0.1:16800/jsonrpc", {"jsonrpc": "2.0", "id": "1", "method": "aria2." + method, "params": [self.token, *params]})

    def add(self, url, name):
        self.rpc("addUri", [url], {"dir": str(self.folder), "out": name})


class Abdm(Tool):
    title, names = "AB Download Manager", ("abdownloadmanager.exe",)

    def __init__(self):
        self.exe = first(MANAGERS / "abdm", "**/ABDownloadManager.exe")
        self.version = version(self.exe)

    def start(self):
        config = HOME / ".abdm/config/appSettings.json"
        config.parent.mkdir(parents=True, exist_ok=True)
        config.write_text(json.dumps({"apiEnabled": True, "apiPort": 15151, "apiAuthEnabled": True, "apiAuthKey": "benchmark"}))
        self.spawn(self.exe)
        wait_for("AB Download Manager", 60, lambda: self.ask("queues"))
        time.sleep(5)

    def ask(self, path, body=None):
        return http("http://127.0.0.1:15151/" + path, body, {"X-API-Key": "benchmark", "X-Api-Key": "benchmark"})

    def add(self, url, name):
        self.ask("start-headless-download", {"downloadSource": {"link": url}, "folder": self.folder.as_posix(), "name": name, "startDownload": True})


class Gopeed(Tool):
    title, names = "Gopeed", ("gopeed.exe",)

    def __init__(self):
        self.exe = first(MANAGERS / "gopeed", "**/gopeed.exe")
        self.version = self.exe.parent.name.split("-")[2]

    def start(self):
        self.spawn(self.exe, "-A", "127.0.0.1", "-P", "9999", "-d", WORK / "gopeed-data", cwd=self.exe.parent)
        wait_for("Gopeed", 30, lambda: http("http://127.0.0.1:9999/api/v1/config"))

    def add(self, url, name):
        r = json.loads(http("http://127.0.0.1:9999/api/v1/tasks", {"req": {"url": url}, "opts": {"name": name, "path": str(self.folder)}}))
        if r.get("code"):
            raise RuntimeError(r)


class Aria2(Tool):
    title, names = "aria2 (-x16 -s16)", ("aria2c.exe",)

    def __init__(self):
        self.exe = first(MANAGERS / "aria2", "**/aria2c.exe")
        self.version = self.exe.parent.name.split("-")[1]

    def add(self, url, name):
        self.spawn(self.exe, "-x16", "-s16", "-k1M", "--file-allocation=none", "-d", self.folder, "-o", name, url)


class Edge(Tool):
    title, names = "Microsoft Edge (no download manager)", ("msedge.exe",)
    folder = HOME / "Downloads"

    def __init__(self):
        self.exe = Path("C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe")
        self.version = version(self.exe)
        self.profile = WORK / "edge"

    def start(self):
        self.stop()  # the one Windows opens at the first sign-in
        self.open("about:blank")
        time.sleep(6)

    def open(self, url):
        self.spawn(self.exe, f"--user-data-dir={self.profile}", "--no-first-run", "--no-default-browser-check", "--disable-extensions", url)

    def add(self, url, name):
        self.open(url)


TOOLS = {"prism": Prism, "prism16": Prism16, "idm": Idm, "fdm": Fdm, "motrix": Motrix, "abdm": Abdm, "gopeed": Gopeed, "aria2": Aria2, "edge": Edge}


def version(exe):
    cmd = f"(Get-Item '{exe}').VersionInfo.ProductVersion"
    return subprocess.run(["powershell", "-NoProfile", "-Command", cmd], capture_output=True, text=True).stdout.strip()


def press_enter():
    import ctypes
    for flags in (0, 2):
        ctypes.windll.user32.keybd_event(0x0D, 0, flags, 0)


def expected(size, cache={}):
    if size not in cache:
        cache[size] = hash_url(f"http://127.0.0.1:{PORT}/reference.bin?size={size}&run=reference")
    return cache[size]


def hash_url(url):
    h = hashlib.sha256()
    with urllib.request.urlopen(url) as r:
        while chunk := r.read(4 * MIB):
            h.update(chunk)
    return h.hexdigest()


def hash_file(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def state(folder, name):
    """Size and time of the last write of the file under its final name; None while parts are there."""
    stem = name.rsplit(".", 1)[0]
    found = None
    for f in folder.iterdir():
        if f.name.startswith(stem):
            if f.name != name:
                return None
            with open(f, "rb") as h:  # a stat by name can be out of date while another program writes
                s = os.fstat(h.fileno())
            found = (s.st_size, s.st_mtime)
    return found


class Watch(threading.Thread):
    """The app's memory (private working set) while it downloads, and its processor time."""
    def __init__(self, tool):
        super().__init__(daemon=True)
        self.tool, self.memory, self.cpu, self.running = tool, [], {}, True
        self.before = self.times()

    def times(self):
        out = {}
        for p in self.tool.processes():
            try:
                t = p.cpu_times()
                out[p.pid] = t.user + t.system
            except psutil.Error:
                pass
        return out

    def run(self):
        while self.running:
            total = 0
            for p in self.tool.processes():
                try:
                    total += p.memory_full_info().uss
                except psutil.Error:
                    pass
            self.memory.append(total)
            self.cpu.update(self.times())
            time.sleep(1)

    def result(self):
        self.cpu.update(self.times())
        self.running = False
        self.join()
        return max(self.memory, default=0) / MIB, sum(t - self.before.get(pid, 0) for pid, t in self.cpu.items())


def download(tool, url, name, size, want, limit, run=None):
    folder = tool.folder
    folder.mkdir(parents=True, exist_ok=True)
    stats = lambda: json.loads(http(f"http://127.0.0.1:{PORT}/stats?run={run}")) if run else None
    watch = Watch(tool)
    watch.start()
    began = time.time()
    began = tool.add(url, name) or began
    since = done = last = None
    ticked = 0
    checked = set()
    # Done: the whole file has its final name, nothing was sent or written for a second and its
    # SHA-256 is right. The time is when that second started.
    while time.time() - began < limit:
        try:
            now = state(folder, name)
        except OSError:
            now = None
        t = time.time()
        if t - ticked > 1:
            tool.tick()
            ticked = t
        # Never ask the server more often than needed: it is busy.
        ready = now is not None and now[0] == size
        if not ready or now != last:
            last, since = now, t if ready else None
        elif t - since > 1 and now not in checked:
            s = stats()
            if s and (s["active"] or s["bytes"] < size or s["last"] / 1000 > since + 0.1):
                since = t
            else:
                got = hash_file(folder / name)
                if got == want:
                    done = max(since, now[1] if began < now[1] < t else 0)
                    break
                checked.add(now)
        time.sleep(0.02)
    memory, cpu = watch.result()
    s = stats()
    result = {"seconds": round(done - began, 2) if done else None, "peak": s and s["peak"], "refused": s and s["refused"], "dropped": s and s["dropped"],
              "sent": s and s["bytes"], "memory": round(memory), "cpu": round(cpu, 1)}
    if not done:
        screenshot(f"{type(tool).__name__}-{name}")
        print("  files:", [(f.name, f.stat().st_size) for f in folder.iterdir()][:8], "wrong content" if checked else "", flush=True)
    return result


def clean(tool):
    for f in (list(tool.folder.iterdir()) if tool.folder.exists() else []):
        for _ in range(20):
            try:
                shutil.rmtree(f) if f.is_dir() else f.unlink()
                break
            except OSError:
                time.sleep(0.5)


def report(results, versions):
    names = [t for t in versions if any(r["tool"] == t for r in results)]
    lines = []
    for sid in dict.fromkeys(r["scenario"] for r in results):
        rows = [r for r in results if r["scenario"] == sid]
        lines += [f"### {rows[0]['title']}", "", "| App | Time (median) | Speed | Each run | Connections | Memory | Processor time |", "|---|---|---|---|---|---|---|"]
        table = []
        for t in names:
            mine = list({r["round"]: r for r in rows if r["tool"] == t}.values())  # the last try of each round
            ok = [r["seconds"] for r in mine if r["seconds"]]
            if not mine:
                continue
            mid = statistics.median(ok) if len(ok) * 2 > len(mine) else None
            each = ", ".join(f"{r['seconds']:.1f}" if r["seconds"] else "✘" for r in mine)
            peak = max((r["peak"] or 0 for r in mine), default=0) or "—"
            again = sum(r["attempt"] == 2 and bool(r["seconds"]) for r in mine)
            each += f" ({again} on the second try)" if again else ""
            table.append((mid or 1e9, f"| {TOOLS[t].title} {versions[t]} | {f'{mid:.1f} s' if mid else 'not finished'} | {f'{rows[0]['size'] / MIB / mid:.1f} MiB/s' if mid else '—'} | {each} "
                          f"| {peak} | {statistics.median(r['memory'] for r in mine):.0f} MB | {statistics.median(r['cpu'] for r in mine):.1f} s |"))
        lines += [row for _, row in sorted(table)] + [""]
    return "\n".join(lines)


def main():
    global OUT, MANAGERS, CHECK
    a = argparse.ArgumentParser()
    a.add_argument("--managers", type=Path, required=True)
    a.add_argument("--out", type=Path, required=True)
    a.add_argument("--rounds", type=int, default=3)
    a.add_argument("--only", default="")
    a.add_argument("--quick", action="store_true", help="small files, to see that every app works")
    a = a.parse_args()
    OUT, MANAGERS, CHECK = a.out, a.managers, a.quick
    OUT.mkdir(parents=True, exist_ok=True)
    WORK.mkdir(exist_ok=True)
    server = subprocess.Popen(["node", str(HERE / "server.mjs"), str(PORT)])
    results, versions = [], {}
    try:
        wait_for("the server", 20, lambda: http(f"http://127.0.0.1:{PORT}/stats"))
        ids = [i for i in (a.only.split(",") if a.only else TOOLS)]
        tools = {}
        for i in ids:
            try:
                tools[i] = TOOLS[i]()
                versions[i] = tools[i].version
            except Exception as e:
                print(f"::warning::{i} is not there: {e}")
        print("versions", versions, flush=True)
        internet = None
        for n in range(a.rounds):
            order = list(tools)[n * 3 % len(tools):] + list(tools)[:n * 3 % len(tools)]
            for i in order:
                tool = tools[i]
                try:
                    tool.start()
                except Exception as e:
                    print(f"::warning::{i} did not start: {e}", flush=True)
                    screenshot(f"{i}-start")
                    tool.stop()
                    continue
                if a.quick:
                    screenshot(f"{i}-started")
                for sid, title, size, options, limit in SCENARIOS + [("internet", "A real server: the Debian installer from Sweden", None, None, 300)]:
                    if a.quick:
                        size, limit = size and size // 8, 60
                    name, run = f"{i}-{sid}-{n + 1}.bin", f"{i}-{sid}-{n + 1}"
                    if sid == "internet":
                        if internet is None:
                            with urllib.request.urlopen(DEBIAN + "SHA256SUMS") as r:
                                sums = [line.split() for line in r.read().decode().splitlines()]
                            want, file = next(x for x in sums if x[1].startswith("debian-1") and x[1].endswith("-netinst.iso"))
                            with urllib.request.urlopen(urllib.request.Request(DEBIAN + file, method="HEAD")) as r:
                                internet = (DEBIAN + file, int(r.headers["content-length"]), want)
                            print("the file from the internet:", internet, flush=True)
                        url, size, want = internet
                        run = None
                        if i in ("edge", "fdm"):  # they choose the name themselves
                            name = url.rsplit("/", 1)[1]
                    else:
                        host = f"127.0.{n + 1}.{10 * (1 + ids.index(i)) + [x[0] for x in SCENARIOS].index(sid)}"
                        url, want = f"http://{host}:{PORT}/{name}?size={size}&run={run}&{options}", expected(size)
                    # A failure gets one more try after a restart (some apps stumble when just installed), except
                    # where connections break: there, giving up is the result.
                    for attempt in (1, 2):
                        try:
                            r = download(tool, url, name, size, want, limit, run)
                        except Exception as e:
                            r = {"seconds": None, "peak": None, "refused": None, "dropped": None, "sent": None, "memory": 0, "cpu": 0, "error": repr(e)}
                            screenshot(f"{i}-{sid}-error")
                        r = {"tool": i, "scenario": sid, "title": title, "round": n + 1, "attempt": attempt, "size": size, **r}
                        results.append(r)
                        print("RESULT", json.dumps(r), flush=True)
                        if r["seconds"]:
                            break
                        tool.stop()  # what is left of it must not disturb the next one
                        clean(tool)
                        tool.start()
                        if sid == "drops":
                            break
                    clean(tool)
                    time.sleep(1)
                tool.stop()
    finally:
        server.kill()
        (OUT / "results.json").write_text(json.dumps({"versions": versions, "results": results}, indent=1), "utf-8")
        text = report(results, versions)
        (OUT / "results.md").write_text(text, "utf-8")
        print(text)
        if os.environ.get("GITHUB_STEP_SUMMARY"):
            with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as f:
                f.write(text)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()

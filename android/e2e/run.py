#!/usr/bin/env python3
"""Uses the installed app as a person would, on a connected emulator:  run.py <apk> <folder for screenshots>

Through adb only, without an instrumented test: that would keep the app alive, and whether Android lets it go on
with the screen off is what has to be seen."""
import json
import os
import pathlib
import re
import shlex
import subprocess
import sys
import time
import urllib.request
import xml.etree.ElementTree as ET

APP = "io.github.namasteindia.prismrelay"
MAIN = f"{APP}/.MainActivity"
FOLDER = "/sdcard/Download/Prism Relay"
HERE = pathlib.Path(__file__).parent
apk, shots = sys.argv[1], pathlib.Path(sys.argv[2])
shots.mkdir(parents=True, exist_ok=True)


def adb(*args, check=True):
    return subprocess.run(["adb", *args], check=check, capture_output=True, timeout=180).stdout


def sh(command, check=True):
    return adb("shell", command, check=check).decode(errors="replace").strip()


def screen():
    for _ in range(8):
        out = sh("uiautomator dump /sdcard/ui.xml >/dev/null 2>&1 && cat /sdcard/ui.xml", check=False)
        if out.startswith("<?xml"):
            return list(ET.fromstring(out).iter("node"))
        time.sleep(0.5)
    raise SystemExit("the screen can't be read")


def find(text, seconds=20):
    """The node that shows `text` (a regular expression, all of it)."""
    end = time.time() + seconds
    while True:
        nodes = screen()
        # A slow emulator: "Pixel Launcher isn't responding".
        if text != "Wait" and any("responding" in (n.get("text") or "") for n in nodes):
            tap(find("Wait"))
            continue
        for n in nodes:
            if any(re.fullmatch(text, n.get(a) or "", re.S) for a in ("text", "content-desc")):
                return n
        if time.time() > end:
            shot("missing")
            raise SystemExit(f"not on the screen: {text}\n" + "\n".join(n.get("text") for n in nodes if n.get("text")))


def tap(node):
    a, b, c, d = map(int, re.findall(r"\d+", node.get("bounds")))
    sh(f"input tap {(a + c) // 2} {(b + d) // 2}")
    time.sleep(0.7)


def shot(name):
    (shots / f"{name}.png").write_bytes(adb("exec-out", "screencap", "-p"))


def type_into(label, text):
    """Replaces what the field holds."""
    tap(find(label))
    # Wherever the tap put the cursor: delete forwards, then backwards.
    sh("input keyevent " + " ".join(["112"] * 12 + ["67"] * 12))
    read = lambda: [n.get("text") for n in screen() if n.get("focused") == "true" and n.get("class", "").endswith("EditText")]
    right = lambda fields: not fields or any(f == text or f == "•" * len(text) for f in fields)
    # A busy emulator loses a letter now and then, more of them in a long text at once.
    for attempt in range(5):
        if attempt:
            sh("input keyevent 123 " + " ".join(["67"] * (len(text) + 5)))
        for at in range(0, len(text), 25):
            sh("input text " + shlex.quote(text[at:at + 25]))
        # It may still be typing when this looks: until nothing changed twice.
        fields, same = read(), 0
        while not right(fields) and same < 2:
            time.sleep(1.5)
            before, fields = fields, read()
            same = same + 1 if fields == before else 0
        if right(fields):
            return
    raise SystemExit(f"can't type into {label}: {fields}")


def hide_keyboard():
    # Without a keyboard on the screen, Back would leave the app.
    if "mInputShown=true" in sh("dumpsys input_method"):
        sh("input keyevent 4")
        time.sleep(0.7)


def tap_switch(n):
    """The nth switch on the screen."""
    tap([s for s in screen() if s.get("checkable") == "true"][n])


def sign_again():
    """What people do who sign the APK with their own key. Returns the new file."""
    tools = max((pathlib.Path(os.environ["ANDROID_HOME"]) / "build-tools").iterdir(), key=lambda p: [int(x) for x in re.findall(r"\d+", p.name)])
    run = lambda *a: subprocess.run([str(x) for x in a], check=True, capture_output=True)
    run("keytool", "-genkeypair", "-keystore", "own.keystore", "-alias", "own", "-storepass", "own-key", "-keyalg", "RSA",
        "-keysize", "2048", "-validity", "1000", "-dname", "CN=Own")
    run(tools / "zipalign", "-f", "-p", "4", apk, "own.apk")
    run(tools / "apksigner", "sign", "--ks", "own.keystore", "--ks-pass", "pass:own-key", "own.apk")
    return "own.apk"


def install_signed_again():
    own = sign_again()
    adb("install", apk)
    refused = subprocess.run(["adb", "install", "-r", own], capture_output=True, text=True)
    assert "SIGNATURES" in refused.stdout + refused.stderr or "UPDATE_INCOMPATIBLE" in refused.stdout + refused.stderr, refused
    adb("uninstall", APP)
    adb("install", own)
    step("signed with another key it doesn't install over the old one, but does after that is removed")
    adb("uninstall", APP)
    adb("install", apk)


def served(name):
    return json.load(urllib.request.urlopen("http://127.0.0.1:9000/stats")).get(name, 0)


def share(url):
    sh(f"am start -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT {shlex.quote(url)} -n {MAIN}")


def saved(name, sha, seconds):
    """Waits until the file is there under its final name, and compares it."""
    end = time.time() + seconds
    while sh(f"ls {shlex.quote(f'{FOLDER}/{name}')}", check=False).endswith(name) is False:
        if time.time() > end:
            raise SystemExit(f"{name} didn't finish: {sh(f'ls -la {shlex.quote(FOLDER)}', check=False)}")
        time.sleep(2)
    got = sh(f"sha256sum {shlex.quote(f'{FOLDER}/{name}')}").split()[0]
    assert sha is None or got == sha, f"{name} is damaged"


def step(text):
    print(f"✓ {text}", flush=True)


def root():
    """To change the clock. Android's own images for emulators allow it."""
    # The connection breaks as the phone's side starts again, sometimes before the answer.
    for _ in range(10):
        adb("root", check=False)
        adb("wait-for-device")
        time.sleep(2)
        if sh("id -u", check=False) == "0":
            return
    raise SystemExit("the emulator doesn't allow root")


def main():
    root()
    said = shots / "server.txt"
    server = subprocess.Popen(["node", HERE / "server.mjs"], stdout=open(said, "w"), text=True)
    while "ready" not in said.read_text():
        assert server.poll() is None, "the server didn't start"
        time.sleep(0.5)
    sums = dict(line.split()[1:] for line in said.read_text().splitlines() if line.startswith("sha256"))
    api = int(sh("getprop ro.build.version.sdk"))
    try:
        run(sums, api)
    finally:
        (shots / "logcat.txt").write_bytes(adb("logcat", "-d", "-v", "time", check=False))
        (shots / "jobs.txt").write_bytes(adb("shell", f"dumpsys jobscheduler {APP}", check=False))
        server.kill()
        if sys.exc_info()[0]:
            log = (shots / "logcat.txt").read_text(errors="replace").splitlines()
            print("\n".join([l for l in log if re.search(r"PrismRelay|E/AndroidRuntime|chromium|JobScheduler.*prismrelay", l)][-60:]))
    rest = said.read_text()
    assert "THE KEY" not in rest, rest
    assert "page: /page?a=1\n" in rest and "page: /page?private\n" in rest and "utm_source" not in rest, rest


SUMS = {}


def run(sums, api):
    SUMS.update(sums)
    sh("settings put global hide_error_dialogs 1")
    sh("svc power stayon false; settings put system screen_off_timeout 600000; cmd uimode night yes", check=False)
    adb("reverse", "tcp:8787", "tcp:8787")
    adb("reverse", "tcp:9001", "tcp:9001")
    install_signed_again()
    sh(f"pm grant {APP} android.permission." + ("POST_NOTIFICATIONS" if api >= 33 else "WRITE_EXTERNAL_STORAGE"), check=False)
    adb("logcat", "-c")
    sh(f"am start -W -n {MAIN}")
    find("Welcome to Prism Relay")
    time.sleep(1)
    shot("01-tutorial")
    for page, title in enumerate(["Three ways to download", "A browser without ads", "Your own relay"]):
        tap(find("Next"))
        find(title)
        time.sleep(0.5)
        shot(f"0{page + 2}-tutorial")
    tap(find("Set one up"))
    find("Copy the code")
    shot("05-guide")
    tap(find("I have a Worker"))
    type_into("Worker address", "http://127.0.0.1:8787/")
    hide_keyboard()
    type_into("Worker key", "wrong")
    hide_keyboard()
    tap(find("Save and check"))
    find(".*the key is wrong.*")
    step("a wrong key is named")
    type_into("Worker key", "test-key")
    hide_keyboard()
    tap(find("Save and check"))
    find("The relay works.*")
    tap(find("Next"))
    find("Keep downloads running")
    shot("06-background")
    tap(find("Next"))
    find("You're ready")
    shot("07-ready")
    tap(find("Home screen widget"))
    tap(find("(?i)add automatically|add to home screen|add"))
    time.sleep(2)
    sh(f"am start -W -n {MAIN}")
    tap(find("Start"))
    find("No downloads yet")
    shot("10-empty")
    step("the tutorial sets up the relay and the widget")
    tap(find("Relay"))
    find("Relay is on")
    shot("11-relay")

    video = "holiday-video-4k.mp4"
    share(f"http://127.0.0.1:9000/{video}")
    find("Through the relay")
    find("Near you")
    time.sleep(1)
    shot("12-add")
    assert served(video) == 0, "a shared link started by itself"
    tap(find("Download"))
    find(r".* of 1[34]\d.*/s")
    shot("13-running")
    tap(find(video))
    find("Connections: .*")
    time.sleep(4)
    shot("14-details")
    sh("input keyevent 4")
    find("Add link")
    step("a shared link downloads through the relay")
    sh("cmd statusbar expand-notifications")
    time.sleep(2)
    shot("15-notification")
    sh("cmd statusbar collapse")
    sh("input keyevent 3")
    time.sleep(2)
    if not any(n.get("package") == APP or n.get("text") == video for n in screen()):
        sh("input swipe 900 1000 150 1000 200")  # the launcher put it on the next page
        time.sleep(1)
    shot("16-widget")
    sh(f"am start -W -n {MAIN}")
    find("Add link")

    sh("dumpsys battery unplug")
    sh("input keyevent 223")
    time.sleep(3)
    sh("dumpsys deviceidle force-idle", check=False)
    print("  idle:", sh("dumpsys deviceidle get deep"), "screen:", re.findall(r"mWakefulness=\w+", sh("dumpsys power")))
    before = served(video)
    time.sleep(20)
    moved = served(video) - before
    print(f"  {moved >> 20} MB in 20 s with the screen off and the phone idle")
    assert moved > 10 << 20, "it stopped with the screen off"
    saved(video, sums[video], 180)
    step("it goes on and finishes with the screen off, and the file is right")
    sh("dumpsys deviceidle unforce; dumpsys battery reset; input keyevent 224; wm dismiss-keyguard", check=False)
    time.sleep(2)
    sh(f"am start -W -n {MAIN}")
    find("Finished, .*")

    notes = "notes.zip"
    share(f"http://127.0.0.1:9000/{notes}")
    tap(find("Download"))
    find(r".* of 5\d.*/s")
    time.sleep(6)
    tap(find("Pause"))
    find("Paused at .*")
    time.sleep(2)
    before = served(notes)
    time.sleep(3)
    assert served(notes) == before, "it went on while paused"
    shot("17-paused")
    tap(find("Resume"))
    find(r".* of 5\d.*/s")
    step("pause and resume")
    time.sleep(5)
    sh(f"am force-stop {APP}")
    time.sleep(1)
    killed = served(notes)
    sh(f"am start -W -n {MAIN}")
    saved(notes, sums[notes], 120)
    after = served(notes) - killed
    print(f"  {killed >> 20} MB served when it was killed, {after >> 20} MB after that, for a file of 50 MB")
    assert after < 45 << 20, "it started over after the app was killed"
    step("it goes on where it was after the app was killed")

    for each in (browser, pair, night, torrent, device, wifi, system):
        part(each)
    part(lambda: update(api))
    if FAILED:
        raise SystemExit("failed: " + "; ".join(FAILED))


FAILED = []


def part(use):
    """One that fails doesn't hide what the others would show: the run fails at its end."""
    try:
        use()
    except (AssertionError, SystemExit, subprocess.SubprocessError) as e:
        where = e.__traceback__
        while where.tb_next and where.tb_next.tb_frame.f_code.co_filename == __file__ and where.tb_next.tb_frame.f_code.co_name not in ("find", "tap", "sh", "adb"):
            where = where.tb_next
        name = f"{where.tb_frame.f_code.co_name}, line {where.tb_lineno}"
        print(f"✗ {name}: {e}", flush=True)
        FAILED.append(name)
        log = adb("logcat", "-d", "-v", "time", "-t", "6000", check=False).decode(errors="replace").splitlines()
        print("\n".join([l[:300] for l in log if re.search(r"PrismRelay|E/AndroidRuntime|E/Gecko|GeckoConsole", l) and "asking the relay" not in l][-40:]), flush=True)
        print("the server:", "".join((shots / "server.txt").read_text().splitlines(True)[-12:]), flush=True)
        shot(f"failed-{where.tb_lineno}")
        set_clock(time.strftime("%m%d%H%M%Y.%S", time.gmtime()))
        sh(f"svc wifi enable; input keyevent 224; wm dismiss-keyguard; am force-stop {APP}; am start -W -n {MAIN}", check=False)
        tap(find("Downloads"))


def wifi():
    # Android calls a phone's own network metered, as most are.
    sh("svc wifi disable")
    time.sleep(3)
    share("http://127.0.0.1:9000/small.zip")
    find("Only on Wi-Fi")
    tap_switch(1)
    tap(find("Download"))
    find("Waiting for Wi-Fi")
    time.sleep(3)
    assert served("small.zip") == 0
    shot("30-wifi")
    sh("svc wifi enable")
    saved("small.zip", SUMS["small.zip"], 120)
    step("a download waits for Wi-Fi")


def system():
    # A real server, with Android checking its certificate.
    share("https://raw.githubusercontent.com/NamasteIndia/prism-download-manager/main/README.md")
    find("Through the relay")
    tap_switch(0)
    find("Connects directly")
    tap(find("Download"))
    saved("README.md", None, 60)
    step("HTTPS, directly")
    find("README.md")

    tile = f"{APP}/.RelayTile"
    sh(f"cmd statusbar add-tile {tile}; cmd statusbar expand-settings")
    time.sleep(3)
    shot("31-tile")
    sh(f"cmd statusbar click-tile {tile}")
    time.sleep(1)
    sh("cmd statusbar collapse")
    tap(find("Relay"))
    find("Relay is off")
    step("the Quick Settings tile turns the relay off")
    tap_switch(0)
    find("Relay is on")

    tap(find("Settings"))
    find("Accent colour")
    shot("32-settings")
    tap(find("Downloads and rules"))
    find("Only while charging")
    shot("33-rules")
    sh("input keyevent 4")
    tap(find("About"))
    find("Source code")
    shot("34-about")
    sh("input keyevent 4")
    find("Accent colour")
    tap_switch(0)
    time.sleep(1)
    shot("35-light")
    sh("input keyevent 4")
    tap(find("Downloads"))
    time.sleep(1)
    shot("36-light")
    step("settings")


def update(api):
    assert "versionName=99" not in sh(f"dumpsys package {APP}")
    sh(f"appops set {APP} REQUEST_INSTALL_PACKAGES allow")  # which ends the app
    time.sleep(1)
    sh(f"am start -W -n {MAIN}")
    urllib.request.urlopen("http://127.0.0.1:9000/offer")
    tap(find("Settings"))
    sh("input swipe 500 1800 500 600 300")
    time.sleep(1)
    tap(find("Check now"))
    find("Version 99.0.0 is ready")
    time.sleep(1)
    shot("37-update")
    tap(find("Update"))
    # From Android 12 on it may install without a question, as the app updates itself. Before, Android asks.
    installed = lambda: "versionName=99.0.0" in sh(f"dumpsys package {APP}")
    end = time.time() + 90
    while not (done := installed()):
        ask = [n for n in screen() if n.get("package") != APP and re.fullmatch("(?i)update|install", n.get("text") or "")]
        if ask:
            shot("37-update-asked")
            tap(ask[0])
            break
        assert time.time() < end, "Android neither asks nor installs"
    print("  without a question" if done else "  after Android's question")
    end = time.time() + 90
    while "versionName=99.0.0" not in sh(f"dumpsys package {APP}"):
        assert time.time() < end, "the update wasn't installed"
        time.sleep(2)
    time.sleep(3)
    sh(f"am start -W -n {MAIN}")
    find("README.md", 40)
    assert not any("is ready" in (n.get("text") or "") for n in screen())
    step("the app updates itself and keeps its list")


def address(url):
    tap(find("address|Search or enter an address"))
    sh("input keyevent 123 " + " ".join(["67"] * 60))
    sh("input text " + shlex.quote(url))
    sh("input keyevent 66")


def browser():
    tap(find("Browser"))
    find("Bookmarks")
    shot("20-browser")
    # By a name: EasyList may leave everything on local IP addresses visible. The browser finds *.localhost by itself.
    address("http://site.localhost:9001/page?a=1&utm_source=mail")
    find("scripts stopped", 60)
    find("Blocked: [2-9]")
    # Once the lists are downloaded.
    end = time.time() + 40
    while any("advert" == (n.get("text") or "") for n in screen()):
        if time.time() > end:
            shot("missing")
            raise AssertionError("the advert still shows")
        time.sleep(1)
    shot("21-page")
    step("ads and trackers are stopped, and the place of the advert is hidden")
    address("http://garden.localhost:9001/garden")
    find("What grows after the rain")
    time.sleep(2)
    assert not any("advert" == (n.get("text") or "") for n in screen())
    shot("21-garden")
    address("http://site.localhost:9001/ask")
    # The page itself can be read only once no question is in front of it.
    for question, answer in [("Is it raining\\?", "OK"), ("And now\\?", "Cancel")]:
        find(question)
        tap(find(answer))
    find("What is your name\\?")
    type_into("Answer", "Ada")
    hide_keyboard()
    tap(find("OK"))
    for said in ["rain: true", "now: false", "name: Ada"]:
        find(said)
    step("a page gets the answers to its questions")
    address("http://127.0.0.1:9001/page")  # the downloads below need an address the engine knows too
    time.sleep(4)  # both pages look the same
    find(r"Download media \(1\)")

    tap(find("Members file"))
    find("5.* from 127.0.0.1")
    find("members.zip")
    time.sleep(1)
    shot("22-browser-download")
    tap(find("Download"))
    saved("members.zip", SUMS["members.zip"], 60)
    step("a file behind a sign-in downloads from the browser")
    tap(find("Browser"))
    tap(find("Blocked: .*"))
    find("Block trackers")
    shot("23-shield")
    # After "Protect me on": ads, then trackers.
    tap_switch(1)
    tap_switch(2)
    sh("input keyevent 4")
    find("scripts ran", 60)
    find("Blocked: 0")
    step("with both switches off the same scripts run")
    tap(find("Blocked: 0"))
    find("Block trackers")
    time.sleep(1)  # until the sheet has stopped moving
    tap_switch(1)
    tap_switch(2)
    shot("24-shield-on")
    sh("input keyevent 4")
    find("scripts stopped", 60)
    find("Blocked: [2-9]")
    step("switched on again, they are stopped again")
    tap(find("More"))
    shot("25-browser-menu")
    tap(find("Find in page"))
    sh("input text Members")
    find("1/1")
    shot("26-find")
    tap(find("Close"))
    step("words are found in the page")
    tap(find("More"))
    tap(find("New private tab"))
    find("Private tabs leave no.*")
    shot("27-private")
    address("http://127.0.0.1:9001/page?private&utm_source=mail")
    find("Private test page", 60)
    find("scripts stopped", 60)
    find("Blocked: [2-9]")
    step("private tabs are protected too")
    tap(find("More"))
    tap(find("History"))
    find("Test page")
    assert not any("Private test page" in (n.get("text") or "") or "?private" in (n.get("text") or "") for n in screen())
    shot("28-history")
    sh("input keyevent 4")
    tap(find("More"))
    tap(find("Add-ons"))
    find("uBlock Origin")
    tap(find("Install"))
    find("(?s)Install uBlock Origin.*", 90)
    shot("29-addon")
    tap(find("Allow"))
    find("Version .*", 60)
    shot("29-addons")
    step("a Firefox add-on installs")
    sh("input keyevent 4")
    tap(find("Downloads"))


def pair():
    tap(find("Relay"))
    tap(find("Pair with PC"))
    find("Scan the code")
    shot("38-pair")
    type_into("Or paste it as text", "hello")
    hide_keyboard()
    tap(find("Use the text"))
    find("That isn't a code.*")
    type_into("Or paste it as text", "prism-relay://pair?u=http%3A%2F%2F127.0.0.1%3A8787%2F&k=test-key&a=example&c=tokyo+singapore")
    hide_keyboard()
    tap(find("Use the text"))
    find("127.0.0.1, with 2 more regions.*")
    shot("39-pair")
    tap(find("Use it"))
    find("Relay is on")
    find("Singapore")
    step("the relay is copied from the PC's code")
    tap(find("Downloads"))


def set_clock(text):
    sh(f"date {text}")
    time.sleep(1)


def night():
    sh("settings put global auto_time 0")
    now = time.gmtime()
    sh("setprop persist.sys.timezone UTC; cmd alarm set-timezone UTC", check=False)
    day = time.strftime("%m%d", now)
    year = time.strftime("%Y", now)
    set_clock(f"{day}0030{year}.00")
    share("http://127.0.0.1:9000/night.zip")
    find(r"Only at night \(01:00 to 07:00\)")
    tap_switch(2)
    shot("40-night-add")
    tap(find("Download"))
    find("Waiting for the night")
    shot("41-night-waiting")
    time.sleep(3)
    assert served("night.zip") == 0, "it didn't wait for the night"
    sh("input keyevent 3")
    time.sleep(6)
    assert "TransferJob" not in sh(f"dumpsys activity services {APP}"), "something runs all day for the night"
    sh("input keyevent 223")
    set_clock(f"{day}0059{year}.57")
    saved("night.zip", SUMS["night.zip"], 120)
    step("a download waits for the night, and starts then with the app closed and the screen off")
    sh("input keyevent 224; wm dismiss-keyguard", check=False)
    set_clock(time.strftime("%m%d%H%M%Y.%S", time.gmtime()))
    sh("settings put global auto_time 1")
    time.sleep(2)
    sh(f"am start -W -n {MAIN}")


def torrent():
    tap(find("Torrents"))
    find("No torrents yet")
    shot("42-torrents-empty")
    tap(find("Share after finishing"))
    name = "garden-film.mkv"
    share("http://127.0.0.1:9000/garden-film.torrent")
    find("Peers see")
    time.sleep(1)
    shot("43-torrent-add")
    tap(find("Download"))
    find(r".* of .*/s", 60)
    shot("44-torrent")
    tap(find("garden-film.*"))
    find("Uploaded")
    shot("45-torrent-details")
    sh("input keyevent 4")
    saved(name, SUMS[name], 120)
    find("Sharing, ratio .*")
    shot("46-sharing")
    tap(find("Stop sharing"))
    find("Finished, .*")
    tap(find("Share after finishing"))
    step("a torrent downloads from a peer, and is shared after that")


def through_shell(address):
    """What a program on the phone that isn't this app gets from a server."""
    return sh(f"printf 'GET /stats HTTP/1.0\\r\\n\\r\\n' | timeout 6 nc -w 5 {address}", check=False)


def device():
    here, there = "10.0.2.2 9001", "203.0.113.7 80"
    assert "200 OK" in through_shell(here)
    assert "200 OK" not in through_shell(there)
    config = HERE / "v2ray.json"
    os.chmod("xray", 0o755)
    start = lambda: subprocess.Popen(["./xray", "run", "-c", str(config)], stdout=open(shots / "v2ray.txt", "a"), stderr=subprocess.STDOUT)
    server = start()
    try:
        tap(find("Device"))
        find("Add a V2Ray or WireGuard server first")
        shot("50-device")
        tap(find("Add a server"))
        type_into("Server link", "vless://b831381d-6324-4d53-ad4f-8cda48b30811@10.0.2.2:10443?encryption=none&type=tcp&security=none#Home")
        shot("51-server")
        tap(find("Add"))
        find("Tap to connect")
        tap(find("Connect"))
        tap(find("(?i)ok"))  # Android's own question
        find("Connected", 40)
        time.sleep(1)
        shot("52-connected")
        assert "200 OK" in through_shell(there), "the phone's connections don't go through the server"
        step("every program on the phone goes through the V2Ray server")
        tap(find("All apps"))
        find("Apps without a tick.*")
        time.sleep(2)
        shot("53-apps")
        sh("input keyevent 4")
        server.kill()
        server.wait()
        time.sleep(2)
        # Any answer at all means a way around: 1.1.1.1 answers with a redirect.
        assert "HTTP/" not in through_shell(there) and "HTTP/" not in through_shell("1.1.1.1 80")
        step("nothing slips by while the server is gone")
        server = start()
        time.sleep(3)
        assert "200 OK" in through_shell(there), "it doesn't go on when the server is back"
        tap(find("Disconnect"))
        find("Tap to connect")
        time.sleep(1)
        assert "200 OK" in through_shell(here)
        assert "200 OK" not in through_shell(there)
        step("disconnected, the phone connects by itself again")
    finally:
        server.kill()
    tap(find("Downloads"))


main()

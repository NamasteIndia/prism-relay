#!/usr/bin/env python3
"""Uses the installed app as a person would, on a connected emulator:  run.py <apk> <folder for screenshots>

Through adb only, without an instrumented test: that would keep the app alive, and whether Android lets it go on
with the screen off is what has to be seen."""
import json
import pathlib
import re
import shlex
import subprocess
import sys
import time
import urllib.request
import xml.etree.ElementTree as ET

APP = "io.github.namasteindia.prismrelay.test"
MAIN = f"{APP}/io.github.namasteindia.prismrelay.MainActivity"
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
    sh("input keyevent 123 " + " ".join(["67"] * 12))  # to the end, then delete
    sh("input text " + shlex.quote(text))
    time.sleep(0.5)


def hide_keyboard():
    # Without a keyboard on the screen, Back would leave the app.
    if "mInputShown=true" in sh("dumpsys input_method"):
        sh("input keyevent 4")
        time.sleep(0.7)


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


def main():
    server = subprocess.Popen(["node", HERE / "server.mjs"], stdout=subprocess.PIPE, text=True)
    sums = {}
    for line in server.stdout:
        if line.startswith("sha256"):
            _, name, value = line.split()
            sums[name] = value
        if line.startswith("ready"):
            break
    api = int(sh("getprop ro.build.version.sdk"))
    try:
        run(sums, api)
    finally:
        (shots / "logcat.txt").write_bytes(adb("logcat", "-d", "-v", "time", check=False))
        (shots / "jobs.txt").write_bytes(adb("shell", f"dumpsys jobscheduler {APP}", check=False))
        server.kill()
        if sys.exc_info()[0]:
            log = (shots / "logcat.txt").read_text(errors="replace").splitlines()
            print("\n".join([l for l in log if re.search(r"PrismRelay|AndroidRuntime|JobScheduler.*prismrelay", l)][-60:]))
    rest = server.stdout.read()
    assert "THE KEY" not in rest, rest


def run(sums, api):
    sh("settings put global hide_error_dialogs 1")
    sh("svc power stayon false; settings put system screen_off_timeout 600000; cmd uimode night yes", check=False)
    adb("reverse", "tcp:8787", "tcp:8787")
    adb("install", "-r", apk)
    sh(f"pm grant {APP} android.permission." + ("POST_NOTIFICATIONS" if api >= 33 else "WRITE_EXTERNAL_STORAGE"), check=False)
    adb("logcat", "-c")
    sh(f"am start -W -n {MAIN}")
    find("No downloads yet")
    shot("1-empty")
    step("the app opens")

    tap(find("Relay"))
    type_into("Worker address", "http://127.0.0.1:8787/")
    type_into("Worker key", "wrong")
    hide_keyboard()
    tap(find("Save and check"))
    find(".*the key is wrong.*")
    step("a wrong key is named")
    type_into("Worker key", "test-key")
    hide_keyboard()
    tap(find("Save and check"))
    find("The relay works.*")
    shot("2-relay")
    step("the relay works and is on")

    video = "holiday-video-4k.mp4"
    share(f"http://127.0.0.1:9000/{video}")
    find("Goes through your relay")
    shot("3-share")
    assert served(video) == 0, "a shared link started by itself"
    tap(find("Download"))
    find(r".* of 1[34]\d.*/s")
    shot("4-running")
    step("a shared link downloads through the relay")
    sh("cmd statusbar expand-notifications")
    time.sleep(2)
    shot("5-notification")
    sh("cmd statusbar collapse")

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
    shot("6-paused")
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

    # A real server, with Android checking its certificate.
    tap(find("Relay"))
    tap(find("Download through the relay"))
    share("https://raw.githubusercontent.com/NamasteIndia/prism-download-manager/main/README.md")
    find("Connects directly.*")
    tap(find("Download"))
    saved("README.md", None, 60)
    step("HTTPS, directly")
    find("README.md")
    sh("cmd uimode night no", check=False)
    time.sleep(3)
    shot("7-light")


main()

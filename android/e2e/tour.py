#!/usr/bin/env python3
"""Makes the README's pictures of the app from a test run's screenshots:  tour.py <folder with screenshots>

They show the real app with the test's made-up files. Writes docs/media/android-tour.gif and docs/screenshots/android-*.webp."""
import pathlib
import subprocess
import sys
import tempfile

from PIL import Image, ImageDraw, ImageFont

ROOT = pathlib.Path(__file__).resolve().parents[2]
FONT = ROOT / "android/app/src/main/res/font/inter.ttf"
shots = pathlib.Path(sys.argv[1])

TOUR = [
    ("13-running", "Downloads that go on by themselves"),
    ("14-details", "Every connection at a glance"),
    ("12-add", "Share a link from any app"),
    ("21-garden", "A browser without ads"),
    ("23-shield", "A switch for everything it blocks"),
    ("29-addons", "Firefox add-ons"),
    ("44-torrent", "Torrents"),
    ("45-torrent-details", "With sharing up to your limit"),
    ("11-relay", "Your own relay"),
    ("38-pair", "Scanned from your PC"),
    ("52-connected", "The whole phone through your server"),
    ("53-apps", "Or only the apps you choose"),
    ("33-rules", "On Wi-Fi, charging or at night"),
    ("35-light", "In the dark or the light"),
]
SINGLE = {
    "downloads": "30-wifi", "browser": "21-garden", "torrents": "44-torrent", "device": "52-connected",
}
W, H, TOP, EDGE = 360, 800, 64, 14
BACK, TEXT = (11, 12, 18), (236, 237, 245)


def picture(name):
    file = next(p for end in ("png", "jpg") if (p := shots / f"{name}.{end}").exists())
    return Image.open(file).convert("RGB")


def corners(size, radius):
    mask = Image.new("L", (size[0] * 2, size[1] * 2), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, size[0] * 2 - 1, size[1] * 2 - 1), radius * 2, fill=255)
    return mask.resize(size, Image.LANCZOS)


def frame(name, text):
    out = Image.new("RGB", (W + 2 * EDGE, H + TOP + EDGE), BACK)
    font = ImageFont.truetype(FONT, 17)
    font.set_variation_by_axes([17, 600] if len(font.get_variation_axes()) == 2 else [600])
    draw = ImageDraw.Draw(out)
    draw.text((out.width / 2, TOP / 2), text, TEXT, font, "mm")
    draw.rounded_rectangle((EDGE - 3, TOP - 3, EDGE + W + 2, TOP + H + 2), 31, fill=(52, 54, 72))
    out.paste(picture(name).resize((W, H), Image.LANCZOS), (EDGE, TOP), corners((W, H), 28))
    return out


frames = [frame(*s) for s in TOUR]
with tempfile.TemporaryDirectory() as work:
    n, lines = 0, []
    for now, after in zip(frames, frames[1:] + frames[:1]):
        for part, seconds in ((0, 2.0), (0.25, 0.06), (0.5, 0.06), (0.75, 0.06)):
            Image.blend(now, after, part).save(f"{work}/{n:03}.png")
            lines += [f"file '{work}/{n:03}.png'", f"duration {seconds}"]
            n += 1
    pathlib.Path(work, "list.txt").write_text("\n".join(lines + [lines[-2]]))
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", f"{work}/list.txt", "-vf",
         "split[a][b];[a]palettegen=max_colors=200:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle",
         "-fps_mode", "vfr", str(ROOT / "docs/media/android-tour.gif")], check=True)
for name, shot in SINGLE.items():
    image = picture(shot)
    image.putalpha(corners(image.size, image.width // 13))
    image.save(ROOT / f"docs/screenshots/android-{name}.webp", quality=88, method=6)

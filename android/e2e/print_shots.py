#!/usr/bin/env python3
"""Prints the screenshots in a folder as small JPEGs in base64, lines `SHOT <name> <part>`."""
import base64
import io
import pathlib
import sys

from PIL import Image

for file in sorted(pathlib.Path(sys.argv[1]).glob("*.png")):
    picture = Image.open(file).convert("RGB")
    picture.thumbnail((540, 1200))
    out = io.BytesIO()
    picture.save(out, "JPEG", quality=72)
    text = base64.b64encode(out.getvalue()).decode()
    for at in range(0, len(text), 4000):
        print("SHOT", file.stem, text[at:at + 4000])

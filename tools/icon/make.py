"""Draw the app icon in every size from assets/icon.svg.

    python tools/icon/make.py

Needs Pillow and rsvg-convert (librsvg). Writes src-tauri/icons/*.png and icon.ico, and the
Vita's icon0.png (which has to be a 128x128 palette image without transparency). Android's
icons are made from icon.png by tools/android/build.sh. Run tools/steam-art/make.py
afterwards: Steam's artwork has the icon in it.
"""

import io
import subprocess
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
SVG = ROOT / "assets" / "icon.svg"
OUT = ROOT / "src-tauri" / "icons"
TILE = (22, 22, 30)


def draw(size):
    png = subprocess.run(
        ["rsvg-convert", "-w", str(size), "-h", str(size), str(SVG)], check=True, capture_output=True
    ).stdout
    return Image.open(io.BytesIO(png)).convert("RGBA")


def main():
    for name, size in [("32x32", 32), ("64x64", 64), ("128x128", 128), ("128x128@2x", 256), ("icon", 512)]:
        draw(size).save(OUT / f"{name}.png", optimize=True)
    sizes = [16, 32, 48, 64, 128, 256]
    images = [draw(s) for s in sizes]
    images[-1].save(OUT / "icon.ico", sizes=[(s, s) for s in sizes], append_images=images[:-1])
    vita = Image.new("RGBA", (128, 128), TILE + (255,))
    vita.alpha_composite(draw(128))
    vita.convert("RGB").quantize(256).save(ROOT / "vita/static/sce_sys/icon0.png", optimize=True)


if __name__ == "__main__":
    main()

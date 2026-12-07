#!/usr/bin/env python3
"""Make the PS Vita bubble and LiveArea images from the app's icons.

    python3 tools/vita/make-assets.py

The Vita wants 8-bit palette PNGs in sce_sys (VitaShell refuses to install a VPK with
other kinds), at fixed sizes: icon0 128x128, bg 840x500, startup 280x158.
"""

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
ICONS = ROOT / "src-tauri" / "icons"
OUT = ROOT / "vita" / "static" / "sce_sys"
BG = (11, 13, 18)


def save(img, path):
    img.convert("RGB").quantize(colors=256, method=Image.Quantize.MEDIANCUT).save(path, optimize=True)


def cover(img, w, h):
    s = max(w / img.width, h / img.height)
    img = img.resize((round(img.width * s), round(img.height * s)), Image.LANCZOS)
    x, y = (img.width - w) // 2, (img.height - h) // 2
    return img.crop((x, y, x + w, y + h))


def on_bg(img, w, h, scale):
    canvas = Image.new("RGBA", (w, h), BG + (255,))
    s = min(w * scale / img.width, h * scale / img.height)
    img = img.resize((round(img.width * s), round(img.height * s)), Image.LANCZOS)
    canvas.alpha_composite(img, ((w - img.width) // 2, (h - img.height) // 2))
    return canvas


def main():
    icon = Image.open(ICONS / "icon.png").convert("RGBA")
    save(on_bg(icon, 128, 128, 1.0), OUT / "icon0.png")
    save(cover(Image.open(ICONS / "steam" / "hero.png").convert("RGB"), 840, 500),
         OUT / "livearea" / "contents" / "bg.png")
    save(on_bg(Image.open(ICONS / "steam" / "logo.png").convert("RGBA"), 280, 158, 0.85),
         OUT / "livearea" / "contents" / "startup.png")


if __name__ == "__main__":
    main()

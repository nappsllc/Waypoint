# Render the MSIX package's images from assets/icon.svg into msix-assets/:
# the app icon at every taskbar/Start target size (plated, unplated and
# light-unplated, all transparent around the icon's own rounded square) and
# the tiles and Store logo at every scale. msix.ps1 indexes them in
# resources.pri, which is how Windows finds the qualified names.
#
#   pip install resvg-py pillow
#   python packaging/windows/msix-assets.py
import io
import os
import sys

import resvg_py
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
SVG = os.path.join(HERE, '..', '..', 'assets', 'icon.svg')
OUT = os.path.join(HERE, 'msix-assets')

TARGETS = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256]
SCALES = [100, 125, 150, 200, 400]


def icon(px):
    """The icon `px` square, its rounded square filling the canvas as in the exe."""
    png = bytes(resvg_py.svg_to_bytes(svg_path=SVG, width=px, height=px))
    return Image.open(io.BytesIO(png)).convert('RGBA')


def on_canvas(w, h, side):
    """The icon `side` square centred on a transparent `w`x`h` canvas."""
    c = Image.new('RGBA', (w, h), (0, 0, 0, 0))
    c.alpha_composite(icon(side), ((w - side) // 2, (h - side) // 2))
    return c


def main():
    for f in os.listdir(OUT):
        if f.endswith('.png'):
            os.remove(os.path.join(OUT, f))
    save = lambda im, name: im.save(os.path.join(OUT, name), optimize=True)
    for t in TARGETS:
        im = icon(t)
        for alt in ('', '_altform-unplated', '_altform-lightunplated'):
            save(im, f'Square44x44Logo.targetsize-{t}{alt}.png')
    for s in SCALES:
        k = s / 100
        n = lambda v: round(v * k)
        save(icon(n(44)), f'Square44x44Logo.scale-{s}.png')
        save(icon(n(50)), f'StoreLogo.scale-{s}.png')
        # Tiles: the icon with a margin, as Start shows other apps' logos.
        save(on_canvas(n(150), n(150), n(100)), f'Square150x150Logo.scale-{s}.png')
        save(on_canvas(n(310), n(150), n(100)), f'Wide310x150Logo.scale-{s}.png')
    print(len([f for f in os.listdir(OUT) if f.endswith('.png')]), 'images in', OUT)


if __name__ == '__main__':
    sys.exit(main())

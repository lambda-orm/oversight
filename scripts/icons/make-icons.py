#!/usr/bin/env python3
"""
The icon of oversight (the IDE in the browser and the desktop app): an eye over a rounded square. Pure geometry, no
fonts, so nothing to license. Needs Pillow (pip install pillow). From the root of the repository:

    python3 scripts/icons/make-icons.py

writes packages/ide/public/ (favicon.svg, favicon.ico, apple-touch-icon.png, icon-192.png, icon-512.png) and
packages/ide-desktop/build/ (icon.svg, icon.png 1024, icon.ico, icons/<n>x<n>.png for Linux).
"""
import os

from PIL import Image, ImageDraw

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
PUBLIC = os.path.join(ROOT, 'packages', 'ide', 'public')
BUILD = os.path.join(ROOT, 'packages', 'ide-desktop', 'build')
BG, FG, IRIS = '#1f4f8f', '#ffffff', '#3fb37f'

SVG = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
<rect width="100" height="100" rx="22" fill="{BG}"/>
<path d="M12 50 Q50 14 88 50 Q50 86 12 50 Z" fill="{FG}"/>
<circle cx="50" cy="50" r="17" fill="{IRIS}"/>
<circle cx="50" cy="50" r="7" fill="{BG}"/>
</svg>
"""


def draw(size):
    s = 4  # drawn larger, then reduced: smooth edges
    n = size * s
    img = Image.new('RGBA', (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    u = n / 100
    d.rounded_rectangle([0, 0, n - 1, n - 1], radius=22 * u, fill=BG)
    # the eye: two quadratic curves (12,50)→(88,50) through (50,14) and (50,86)
    pts = []
    for top in (True, False):
        for i in range(61):
            t = i / 60
            cy = 14 if top else 86
            x = (1 - t) ** 2 * 12 + 2 * (1 - t) * t * 50 + t ** 2 * 88
            y = (1 - t) ** 2 * 50 + 2 * (1 - t) * t * cy + t ** 2 * 50
            pts.append((x * u, y * u))
        if top:
            pts.reverse()
    d.polygon(pts, fill=FG)
    d.ellipse([(50 - 17) * u, (50 - 17) * u, (50 + 17) * u, (50 + 17) * u], fill=IRIS)
    d.ellipse([(50 - 7) * u, (50 - 7) * u, (50 + 7) * u, (50 + 7) * u], fill=BG)
    return img.resize((size, size), Image.LANCZOS)


def main():
    os.makedirs(PUBLIC, exist_ok=True)
    os.makedirs(os.path.join(BUILD, 'icons'), exist_ok=True)
    for folder, name in ((PUBLIC, 'favicon.svg'), (BUILD, 'icon.svg')):
        with open(os.path.join(folder, name), 'w') as f:
            f.write(SVG)
    draw(180).save(os.path.join(PUBLIC, 'apple-touch-icon.png'))
    draw(192).save(os.path.join(PUBLIC, 'icon-192.png'))
    draw(512).save(os.path.join(PUBLIC, 'icon-512.png'))
    big = draw(1024)
    big.save(os.path.join(BUILD, 'icon.png'))
    big.save(os.path.join(PUBLIC, 'favicon.ico'), sizes=[(16, 16), (32, 32), (48, 48)])
    big.save(os.path.join(BUILD, 'icon.ico'), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    for n in (16, 24, 32, 48, 64, 128, 256, 512, 1024):
        draw(n).save(os.path.join(BUILD, 'icons', f'{n}x{n}.png'))


if __name__ == '__main__':
    main()

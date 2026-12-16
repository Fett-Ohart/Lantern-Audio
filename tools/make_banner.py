# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
# Draws the README banner and the GitHub social preview picture from our own
# app icon (assets/lantern.svg). All shapes here are our own; the text uses
# Manrope (assets/fonts/manrope, SIL OFL 1.1), which must be installed for
# rsvg-convert to find it (for example: copy the .ttf files to ~/.fonts).
#
#   python3 tools/make_banner.py docs/images
#
# Needs rsvg-convert and Python's Pillow (to measure the text).
#
# Writes banner.svg/.png (1280x400) and social-preview.svg/.png (1280x640).
import math, os, re, subprocess, sys

from PIL import ImageFont

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
here = os.path.dirname(os.path.abspath(__file__))
icon = open(os.path.join(here, "..", "assets", "lantern.svg")).read()
# Keep only the drawing inside the icon's <svg> so it can be placed and scaled.
inner = re.search(r"<svg[^>]*>(.*)</svg>", icon, re.S).group(1)
inner = re.sub(r"<!--.*?-->", "", inner, flags=re.S)

CHANNELS = ["#3fe0ff", "#ff5fd2", "#8f7bff", "#3fe09a", "#ffb84d", "#ff6b6b", "#5f9dff"]


def meters(x0, y_base, width, height, seed):
    """A row of soft level bars, like the app's meters, fading to the right."""
    bars, n = [], 34
    step = width / n
    for i in range(n):
        h = height * (0.25 + 0.75 * abs(math.sin(i * 0.55 + seed) * math.cos(i * 0.23 + seed / 2)))
        colour = CHANNELS[i % len(CHANNELS)]
        fade = 0.32 * (i / n) + 0.06
        bars.append(f'<rect x="{x0 + i * step:.1f}" y="{y_base - h:.1f}" width="{step * 0.5:.1f}" '
                    f'height="{h:.1f}" rx="{step * 0.25:.1f}" fill="{colour}" opacity="{fade:.2f}"/>')
    return "\n".join(bars)


def picture(w, h, icon_size, title_size, tag_size, pill_y_gap, meter_h):
    cx = w * 0.07
    icon_y = (h - icon_size) / 2
    text_x = cx + icon_size + w * 0.035
    title_y = h / 2 - title_size * 0.12
    tag_y = title_y + tag_size * 1.7
    pill_y = tag_y + pill_y_gap
    pill_text = "Not made by or affiliated with Beacn · Free software (GPL-3.0)"
    font = ImageFont.truetype(os.path.join(here, "..", "assets", "fonts", "manrope", "Manrope-SemiBold.ttf"),
                              round(tag_size * 0.72))
    pill_w = font.getlength(pill_text) + 36
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#121735"/>
      <stop offset="0.6" stop-color="#0b1024"/>
      <stop offset="1" stop-color="#1b0f2e"/>
    </linearGradient>
    <radialGradient id="halo" cx="0.5" cy="0.5" r="0.5">
      <stop offset="0" stop-color="#3fe0ff" stop-opacity="0.35"/>
      <stop offset="1" stop-color="#3fe0ff" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <rect width="{w}" height="{h}" fill="url(#bg)"/>
  <g transform="translate({w * 0.36:.0f},0)">{meters(0, h, w * 0.64, meter_h, 1.3)}</g>
  <circle cx="{cx + icon_size / 2:.1f}" cy="{h / 2:.1f}" r="{icon_size * 0.95:.1f}" fill="url(#halo)"/>
  <svg x="{cx:.1f}" y="{icon_y:.1f}" width="{icon_size}" height="{icon_size}" viewBox="0 0 64 64">{inner}</svg>
  <text x="{text_x:.1f}" y="{title_y:.1f}" font-family="Manrope" font-weight="700" font-size="{title_size}" fill="#eef0ff">Lantern Audio</text>
  <text x="{text_x:.1f}" y="{tag_y:.1f}" font-family="Manrope" font-weight="500" font-size="{tag_size}" fill="#b9c0e8">Unofficial native Linux app for Beacn audio gear</text>
  <rect x="{text_x:.1f}" y="{pill_y - tag_size * 0.95:.1f}" width="{pill_w:.0f}" height="{tag_size * 1.5:.1f}" rx="{tag_size * 0.75:.1f}" fill="#ffffff" fill-opacity="0.07" stroke="#3fe0ff" stroke-opacity="0.45"/>
  <text x="{text_x + 18:.1f}" y="{pill_y:.1f}" font-family="Manrope" font-weight="600" font-size="{tag_size * 0.72:.1f}" fill="#8fe9ff">{pill_text}</text>
</svg>
'''


for name, args in {"banner": (1280, 400, 200, 76, 30, 62, 110),
                   "social-preview": (1280, 640, 260, 84, 32, 70, 170)}.items():
    svg = os.path.join(out, name + ".svg")
    with open(svg, "w") as f:
        f.write(picture(*args))
    subprocess.run(["rsvg-convert", "-o", os.path.join(out, name + ".png"), svg], check=True)
    print("wrote", name)

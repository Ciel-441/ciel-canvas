#!/usr/bin/env python3
"""Build the signed distance field of the hero name for the liquid glass pass.

Reads `content/content.json` (`name`) and `assets/fonts/newsreader.woff2`, draws the name the way
`.hero-name` is set in CSS (Newsreader, opsz 72, wght 400 when the font has that axis, letter-spacing
-0.03 em after every glyph including the last, line-height 1.04) and writes:

  assets/hero/name_sdf.png   grayscale, 128 = glyph edge, 255 = 0.12 em inside, 0 = 0.12 em outside
  assets/hero/name_sdf.json  geometry the renderer needs (all lengths in texture pixels unless noted)

JSON fields:
  tex_w, tex_h   texture size
  em             em size in texture px (one CSS font-size maps to this many texture px)
  spread_em      distance covered by one side of the 8 bit range, in em
  line           {x, y, w, h}: the CSS line box of the text. w is the advance width with letter-spacing
                 (what `.hero-name` offsetWidth measures), h is 1.04 em (its offsetHeight)
  ink            {x0, y0, x1, y1}: bounding box of the drawn glyphs
  baseline_y     baseline y inside the texture. The CSS half-leading model puts it at
                 (line_height - (ascent + descent)) / 2 + ascent below the line box top, with the
                 hhea ascent and descent.

The texture has a margin of 0.16 em around the line box so the glass bevel and its refraction are never
cut off. Needs Pillow (with raqm for kerning), fontTools, brotli, numpy and scipy.

usage: python tools/build_hero_sdf.py
"""

import io
import json
import os

import numpy as np
from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import distance_transform_edt

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EM = 192  # texture px per em
SS = 4  # supersampling
SPREAD = 0.12  # em on each side of the edge
MARGIN = 0.16  # em around the line box
LINE_HEIGHT = 1.04
LETTER_SPACING = -0.03  # em, CSS adds it after every glyph
OPSZ = 72.0
WGHT = 400.0


def load_font(px):
    tt = TTFont(os.path.join(ROOT, "assets", "fonts", "newsreader.woff2"))
    tt.flavor = None
    buf = io.BytesIO()
    tt.save(buf)
    upem = tt["head"].unitsPerEm
    asc, desc = tt["hhea"].ascent, -tt["hhea"].descent
    axes = {a.axisTag: a for a in tt["fvar"].axes} if "fvar" in tt else {}
    font = ImageFont.truetype(io.BytesIO(buf.getvalue()), px)
    if axes:
        vals = []
        for a in font.get_variation_axes():
            tag = a["name"].decode() if isinstance(a["name"], bytes) else a["name"]
            vals.append(OPSZ if "ptical" in tag else WGHT if "eight" in tag else a["default"])
        font.set_variation_by_axes(vals)
    return font, upem, asc, desc


def main():
    name = json.load(open(os.path.join(ROOT, "content", "content.json"), encoding="utf-8"))["name"]
    px = EM * SS
    font, upem, asc, desc = load_font(px)

    # Glyph origins: prefix advances keep the font's kerning, letter-spacing is added per glyph.
    ls = LETTER_SPACING * px
    xs = []
    for i, ch in enumerate(name):
        xs.append(font.getlength(name[: i + 1]) - font.getlength(ch) + i * ls)
    adv = font.getlength(name) + len(name) * ls

    margin = int(round(MARGIN * EM)) * SS
    line_h = LINE_HEIGHT * px
    # Half-leading model: content area is ascent + descent, the rest of the line height is split evenly.
    baseline = (line_h - (asc + desc) / upem * px) / 2 + asc / upem * px
    w4 = int(np.ceil(adv + 2 * margin))
    h4 = int(np.ceil(line_h + 2 * margin))
    w4 += (-w4) % SS
    h4 += (-h4) % SS

    img = Image.new("L", (w4, h4), 0)
    d = ImageDraw.Draw(img)
    for ch, x in zip(name, xs):
        d.text((margin + x, margin + baseline), ch, font=font, fill=255, anchor="ls")
    mask = np.asarray(img) >= 128

    inside = distance_transform_edt(mask)
    outside = distance_transform_edt(~mask)
    sd = (inside - outside) / SS  # texture px, positive inside
    sd = sd.reshape(h4 // SS, SS, w4 // SS, SS).mean(axis=(1, 3))
    byte = np.clip(128 + sd / (SPREAD * EM) * 127, 0, 255).round().astype(np.uint8)

    out_dir = os.path.join(ROOT, "assets", "hero")
    os.makedirs(out_dir, exist_ok=True)
    Image.fromarray(byte, "L").save(os.path.join(out_dir, "name_sdf.png"), optimize=True)

    ys, xs_ = np.where(mask)
    meta = {
        "tex_w": w4 // SS,
        "tex_h": h4 // SS,
        "em": EM,
        "spread_em": SPREAD,
        "line": {"x": margin / SS, "y": margin / SS, "w": adv / SS, "h": line_h / SS},
        "ink": {
            "x0": float(xs_.min()) / SS,
            "y0": float(ys.min()) / SS,
            "x1": float(xs_.max() + 1) / SS,
            "y1": float(ys.max() + 1) / SS,
        },
        "baseline_y": (margin + baseline) / SS,
    }
    json.dump(meta, open(os.path.join(out_dir, "name_sdf.json"), "w"), indent=2)
    size = os.path.getsize(os.path.join(out_dir, "name_sdf.png"))
    print(f"name_sdf.png {meta['tex_w']}x{meta['tex_h']} {size} B")
    assert size <= 40 * 1024, "name_sdf.png exceeds 40 KB"


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Turn the official project logos in tools/logo_src/ into coin-face textures.

Sources (official files, unchanged):
  kiln.png       Kiln mark (Salivo ecosystem site, public/logos/kiln.png)
  csotic.png     github.com/Ciel-441/Csotic       public/logo.png
  ingrassia.png  github.com/Ciel-441/Ingrassia    public/logo.png
  uip.png        github.com/Ciel-441/UIP          assets/logo-clean.png (emblem only, the wordmark is cropped off)
  salivo.png     Salivo mark; the canvas builds it as 3D geometry, so it is kept here only as the reference

Output: assets/logos/<id>.webp, 512 x 512, transparent, logo centered. Needs Pillow only.
"""

import os

import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, "logo_src")
OUT = os.path.join(os.path.dirname(HERE), "assets", "logos")
SIZE = 512


def fit(im, fill):
    """Crop to the visible pixels and center inside a SIZE square, the long side = fill * SIZE."""
    im = im.convert("RGBA")
    box = im.getchannel("A").point(lambda a: 255 if a > 12 else 0).getbbox()
    if box:
        im = im.crop(box)
    w, h = im.size
    s = fill * SIZE / max(w, h)
    im = im.resize((max(1, round(w * s)), max(1, round(h * s))), Image.LANCZOS)
    out = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    out.paste(im, ((SIZE - im.width) // 2, (SIZE - im.height) // 2), im)
    return out


def skills_glyph():
    """Code brackets for the skills coin (it has no product logo)."""
    big = 4 * SIZE
    im = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    col = (156, 195, 255, 255)
    w = 150
    c = big // 2
    d.line([(c - 520, c - 420), (c - 900, c), (c - 520, c + 420)], fill=col, width=w, joint="curve")
    d.line([(c + 520, c - 420), (c + 900, c), (c + 520, c + 420)], fill=col, width=w, joint="curve")
    d.line([(c + 230, c - 520), (c - 230, c + 520)], fill=col, width=w)
    for x, y in [(c - 520, c - 420), (c - 900, c), (c - 520, c + 420), (c + 520, c - 420), (c + 900, c),
                 (c + 520, c + 420), (c + 230, c - 520), (c - 230, c + 520)]:
        d.ellipse([x - w // 2, y - w // 2, x + w // 2, y + w // 2], fill=col)
    return im.resize((SIZE, SIZE), Image.LANCZOS)


def part_number(i):
    """Index number for a part coin (01, 02, ...) in Geist, sky."""
    big = 2 * SIZE
    im = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    font = ImageFont.truetype(os.path.join(os.path.dirname(HERE), "assets", "fonts", "geist.woff2"), 520)
    d = ImageDraw.Draw(im)
    d.text((big / 2, big / 2), f"{i:02d}", font=font, fill=(156, 195, 255, 255), anchor="mm")
    return im


def main():
    os.makedirs(OUT, exist_ok=True)
    jobs = {
        "kiln": (Image.open(os.path.join(SRC, "kiln.png")), 0.96),
        "csotic": (Image.open(os.path.join(SRC, "csotic.png")), 0.90),
        "ingrassia": (Image.open(os.path.join(SRC, "ingrassia.png")), 0.94),
        "skills": (skills_glyph(), 0.80),
    }
    uip = Image.open(os.path.join(SRC, "uip.png")).convert("RGBA")
    jobs["uip"] = (uip.crop((0, 0, uip.width, 166)), 0.92)  # emblem above the wordmark
    for i in range(1, 7):
        jobs[f"part{i}"] = (part_number(i), 0.46)
    for name, (im, fill) in jobs.items():
        path = os.path.join(OUT, f"{name}.webp")
        out = fit(im, fill)
        if name == "kiln":
            # Clean dark premultiplied halo RGB and center the extruded mask vertically for pixel-exact UV alignment.
            arr = np.array(out)
            a = arr[..., 3]
            rgb = arr[..., :3].copy()
            valid = a >= 165
            for _ in range(12):
                v_f = valid.astype(np.float32)
                r_f = rgb.astype(np.float32) * v_f[..., None]
                sum_v = np.zeros_like(v_f)
                sum_r = np.zeros_like(r_f)
                for dy, dx in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1)]:
                    sum_v += np.roll(np.roll(v_f, dy, axis=0), dx, axis=1)
                    sum_r += np.roll(np.roll(r_f, dy, axis=0), dx, axis=1)
                fill_mask = (~valid) & (sum_v > 0)
                rgb[fill_mask] = np.clip(sum_r[fill_mask] / sum_v[fill_mask, None], 0, 255).astype(np.uint8)
                valid = valid | fill_mask
            out = Image.fromarray(np.dstack([rgb, a]))
            ys = np.where(a > 110)[0]
            if len(ys):
                dy = round(SIZE / 2 - 0.5 * (ys.min() + ys.max()))
                if dy != 0:
                    shifted = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
                    shifted.paste(out, (0, dy))
                    out = shifted
        out.save(path, "WEBP", quality=82, method=6)
        print(f"{path}: {os.path.getsize(path)} bytes")


if __name__ == "__main__":
    main()

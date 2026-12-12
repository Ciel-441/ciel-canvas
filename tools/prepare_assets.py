#!/usr/bin/env python3
"""Prepare avatar, subset woff2 fonts, and 256px porcelain/glaze matcaps."""

import math
import os
import tempfile
import urllib.request
from PIL import Image
from fontTools import subset

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ASSETS = os.path.join(ROOT, "assets")
FONTS_DIR = os.path.join(ASSETS, "fonts")
MATCAPS_DIR = os.path.join(ASSETS, "matcaps")


def fetch_bytes(url: str) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": "ciel-canvas-asset-builder/1.0"})
    with urllib.request.urlopen(req, timeout=30) as resp:
        return resp.read()


def build_avatar() -> None:
    os.makedirs(ASSETS, exist_ok=True)
    out = os.path.join(ASSETS, "avatar.webp")
    data = fetch_bytes("https://avatars.githubusercontent.com/u/327354846?v=4&s=512")
    with tempfile.NamedTemporaryFile(suffix=".png", delete=False) as tf:
        tf.write(data)
        tmp = tf.name
    try:
        im = Image.open(tmp).convert("RGBA").resize((512, 512), Image.Resampling.LANCZOS)
        im.save(out, "WEBP", quality=85, method=6)
    finally:
        os.remove(tmp)
    print(f"Avatar: {out} ({os.path.getsize(out)} B)")


def subset_font(
    src_bytes: bytes,
    src_ext: str,
    out_path: str,
    unicodes: str,
    pin_axes: dict[str, float] | None = None,
) -> None:
    with tempfile.NamedTemporaryFile(suffix=src_ext, delete=False) as tf:
        tf.write(src_bytes)
        tmp_in = tf.name
    tmp_inst = tmp_in + ".inst.ttf"
    target = tmp_in
    try:
        if pin_axes:
            from fontTools.ttLib import TTFont
            from fontTools.varLib import instancer

            font = TTFont(tmp_in)
            instancer.instantiateVariableFont(font, pin_axes, inplace=True)
            font.save(tmp_inst)
            target = tmp_inst
        args = [
            target,
            f"--output-file={out_path}",
            "--flavor=woff2",
            f"--unicodes={unicodes}",
            "--layout-features=kern,liga,tnum,lnum",
            "--no-hinting",
            "--desubroutinize",
        ]
        subset.main(args)
    finally:
        if os.path.exists(tmp_in):
            os.remove(tmp_in)
        if os.path.exists(tmp_inst):
            os.remove(tmp_inst)
    print(f"Font: {out_path} ({os.path.getsize(out_path)} B)")


def build_fonts() -> None:
    os.makedirs(FONTS_DIR, exist_ok=True)
    # Latin basic + Résumé accent + ·, →, —, ×, :, –, ', ", …
    unicodes = "U+0020-007E,U+00C9,U+00E9,U+00B7,U+00D7,U+2013,U+2014,U+2018,U+2019,U+201C,U+201D,U+2026,U+2192"

    # Newsreader variable (keep opsz axis variable, pin wght=400 per Section 3.2)
    nr_urls = [
        "https://github.com/google/fonts/raw/main/ofl/newsreader/Newsreader%5Bopsz%2Cwght%5D.ttf",
        "https://raw.githubusercontent.com/google/fonts/main/ofl/newsreader/Newsreader%5Bopsz%2Cwght%5D.ttf",
    ]
    nr_bytes = None
    for u in nr_urls:
        try:
            nr_bytes = fetch_bytes(u)
            break
        except Exception as exc:
            print(f"Newsreader mirror failed ({u}): {exc}")
    if nr_bytes is None:
        raise RuntimeError("Could not download Newsreader font")
    subset_font(nr_bytes, ".ttf", os.path.join(FONTS_DIR, "newsreader.woff2"), unicodes, pin_axes={"wght": 400})

    # Geist variable sans
    geist_urls = [
        ("https://cdn.jsdelivr.net/npm/geist@1.3.1/dist/fonts/geist-sans/Geist-Variable.woff2", ".woff2"),
        ("https://github.com/vercel/geist-font/raw/main/packages/next/dist/fonts/geist-sans/GeistVF.woff2", ".woff2"),
        ("https://cdn.jsdelivr.net/npm/@fontsource-variable/geist@5.2.5/files/geist-latin-wght-normal.woff2", ".woff2"),
    ]
    g_bytes = None
    g_ext = ".woff2"
    for u, ext in geist_urls:
        try:
            g_bytes = fetch_bytes(u)
            g_ext = ext
            break
        except Exception as exc:
            print(f"Geist mirror failed ({u}): {exc}")
    if g_bytes is None:
        raise RuntimeError("Could not download Geist font")
    subset_font(g_bytes, g_ext, os.path.join(FONTS_DIR, "geist.woff2"), unicodes)


def clamp01(v: float) -> float:
    return 0.0 if v < 0.0 else (1.0 if v > 1.0 else v)


def norm3(v: tuple[float, float, float]) -> tuple[float, float, float]:
    l = math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
    if l < 1e-8:
        return (0.0, 0.0, 1.0)
    return (v[0] / l, v[1] / l, v[2] / l)


def dot3(a: tuple[float, float, float], b: tuple[float, float, float]) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def generate_matcap(out_path: str, kind: str, size: int = 256) -> None:
    """Render a physically grounded 256x256 spherical matcap for porcelain / glaze."""
    im = Image.new("RGB", (size, size))
    px = im.load()

    # Key light from top-left-front, warm fill from below, cool rim
    key_dir = norm3((-0.55, 0.68, 0.48))
    fill_dir = norm3((0.25, -0.82, 0.51))
    rim_dir = norm3((0.45, 0.42, -0.78))
    view_dir = (0.0, 0.0, 1.0)

    half_key = norm3((key_dir[0] + view_dir[0], key_dir[1] + view_dir[1], key_dir[2] + view_dir[2]))

    for py in range(size):
        ny = 1.0 - 2.0 * (py + 0.5) / size
        for px_i in range(size):
            nx = 2.0 * (px_i + 0.5) / size - 1.0
            r2 = nx * nx + ny * ny
            if r2 > 1.0:
                # Clamp outside unit disk cleanly to edge normal to avoid border bleeding
                l = math.sqrt(r2)
                n = (nx / l, ny / l, 0.0)
            else:
                nz = math.sqrt(max(0.0, 1.0 - r2))
                n = (nx, ny, nz)

            ndotl_key = max(0.0, dot3(n, key_dir))
            wrap_key = clamp01((dot3(n, key_dir) + 0.35) / 1.35)
            ndotl_fill = max(0.0, dot3(n, fill_dir))
            ndotv = max(0.0, n[2])
            fresnel = (1.0 - ndotv) ** 3.2
            ndoth = max(0.0, dot3(n, half_key))

            if kind == "porcelain":
                # White porcelain: #EEF0F5 highlights, cool ink shadow, soft top-left key, warm subtle fill below, cool rim
                base_dark = (0.36, 0.39, 0.46)
                base_mid = (0.76, 0.78, 0.83)
                hi_col = (0.933, 0.941, 0.961)  # #EEF0F5
                warm_fill = (0.88, 0.84, 0.80)
                cool_rim = (0.72, 0.80, 0.94)

                spec = (ndoth ** 26.0) * 0.24 + (ndoth ** 6.0) * 0.06
                r = base_dark[0] * (1.0 - wrap_key) + base_mid[0] * wrap_key
                g = base_dark[1] * (1.0 - wrap_key) + base_mid[1] * wrap_key
                b = base_dark[2] * (1.0 - wrap_key) + base_mid[2] * wrap_key

                # Add key diffuse lift
                r += ndotl_key * 0.16
                g += ndotl_key * 0.16
                b += ndotl_key * 0.17

                # Warm fill from below
                r += ndotl_fill * warm_fill[0] * 0.11
                g += ndotl_fill * warm_fill[1] * 0.10
                b += ndotl_fill * warm_fill[2] * 0.08

                # Faint cool rim light
                rim_mask = fresnel * clamp01(0.45 + 0.55 * max(0.0, -dot3(n, rim_dir)))
                r += rim_mask * cool_rim[0] * 0.22
                g += rim_mask * cool_rim[1] * 0.24
                b += rim_mask * cool_rim[2] * 0.28

                # Soft porcelain specular
                r += spec * hi_col[0]
                g += spec * hi_col[1]
                b += spec * hi_col[2]

            elif kind == "porcelain-dark":
                # Muted slate-porcelain for subtle recessed contrast
                base_dark = (0.14, 0.16, 0.22)
                base_mid = (0.42, 0.45, 0.52)
                spec = (ndoth ** 22.0) * 0.18
                r = base_dark[0] * (1.0 - wrap_key) + base_mid[0] * wrap_key + ndotl_fill * 0.08 + fresnel * 0.14 + spec
                g = base_dark[1] * (1.0 - wrap_key) + base_mid[1] * wrap_key + ndotl_fill * 0.07 + fresnel * 0.16 + spec
                b = base_dark[2] * (1.0 - wrap_key) + base_mid[2] * wrap_key + ndotl_fill * 0.06 + fresnel * 0.21 + spec

            else:  # glaze
                # Darker, glossier glaze with tight specular highlight
                base_dark = (0.06, 0.08, 0.12)
                base_mid = (0.20, 0.24, 0.32)
                spec_sharp = (ndoth ** 96.0) * 0.72 + (ndoth ** 18.0) * 0.14
                r = base_dark[0] * (1.0 - wrap_key) + base_mid[0] * wrap_key + ndotl_fill * 0.05 + fresnel * 0.22 + spec_sharp * 0.93
                g = base_dark[1] * (1.0 - wrap_key) + base_mid[1] * wrap_key + ndotl_fill * 0.05 + fresnel * 0.26 + spec_sharp * 0.95
                b = base_dark[2] * (1.0 - wrap_key) + base_mid[2] * wrap_key + ndotl_fill * 0.04 + fresnel * 0.34 + spec_sharp * 0.98

            # Linear to sRGB gamma ~2.2
            sr = int(round(clamp01(r) ** (1.0 / 2.2) * 255.0))
            sg = int(round(clamp01(g) ** (1.0 / 2.2) * 255.0))
            sb = int(round(clamp01(b) ** (1.0 / 2.2) * 255.0))
            px[px_i, py] = (sr, sg, sb)

    im.save(out_path, "WEBP", quality=88, method=6)
    print(f"Matcap: {out_path} ({os.path.getsize(out_path)} B)")


def build_matcaps() -> None:
    os.makedirs(MATCAPS_DIR, exist_ok=True)
    generate_matcap(os.path.join(MATCAPS_DIR, "porcelain.webp"), "porcelain")
    generate_matcap(os.path.join(MATCAPS_DIR, "porcelain-dark.webp"), "porcelain-dark")
    generate_matcap(os.path.join(MATCAPS_DIR, "glaze.webp"), "glaze")


if __name__ == "__main__":
    build_avatar()
    build_fonts()
    build_matcaps()

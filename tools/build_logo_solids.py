#!/usr/bin/env python3
"""Extrude official logos into solid 3D meshes (.cmsh): the logo's own outline, with depth.

Reads assets/logos/<id>.webp (from prepare_logos.py), traces its outline with OpenCV,
triangulates it (ear clipping, holes bridged in) and writes assets/meshes/<id>_solid.cmsh.
Front face vertices carry glaze 255: mesh.frag paints the logo texture there. Side walls
and back carry glaze 0 (the object's body material).

The texture maps onto the front face the same way as on a coin: the 512 px square spans
2 * FACE_R mesh units, centered. Needs opencv-python and numpy only.
"""

import os
import struct

import cv2
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
FACE_R = 0.86 - 0.075  # must match procgen::COIN_R - 0.075
HALF_DEPTH = 0.075
SIZE = 512


def area(poly):
    a = 0.0
    for i in range(len(poly)):
        x0, y0 = poly[i]
        x1, y1 = poly[(i + 1) % len(poly)]
        a += x0 * y1 - x1 * y0
    return 0.5 * a


def seg_cross(p, q, a, b):
    def orient(o, s, t):
        return (s[0] - o[0]) * (t[1] - o[1]) - (s[1] - o[1]) * (t[0] - o[0])
    d1, d2 = orient(p, q, a), orient(p, q, b)
    d3, d4 = orient(a, b, p), orient(a, b, q)
    return (d1 > 0) != (d2 > 0) and (d3 > 0) != (d4 > 0)


def bridge(outer, hole, others):
    """Splice `hole` (clockwise) into `outer` (counter-clockwise) through a segment crossing nothing."""
    hi = max(range(len(hole)), key=lambda i: hole[i][0])
    h = hole[hi]
    edges = []
    for poly in [outer] + others:
        for i in range(len(poly)):
            edges.append((poly[i], poly[(i + 1) % len(poly)]))
    best = None
    for oi in sorted(range(len(outer)), key=lambda i: (outer[i][0] - h[0]) ** 2 + (outer[i][1] - h[1]) ** 2):
        o = outer[oi]
        if all(not seg_cross(h, o, a, b) for a, b in edges if a != o and b != o and a != h and b != h):
            best = oi
            break
    if best is None:
        best = 0
    ring = hole[hi:] + hole[:hi + 1]
    return outer[:best + 1] + ring + [outer[best]] + outer[best + 1:]


def ear_clip(poly):
    idx = list(range(len(poly)))
    tris = []

    def cross(o, a, b):
        return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])

    guard = 0
    while len(idx) > 3 and guard < 200000:
        guard += 1
        n = len(idx)
        cut = False
        for k in range(n):
            ia, ib, ic = idx[k - 1], idx[k], idx[(k + 1) % n]
            a, b, c = poly[ia], poly[ib], poly[ic]
            if cross(a, b, c) <= 1e-9:
                continue
            ok = True
            for j in idx:
                if j in (ia, ib, ic):
                    continue
                p = poly[j]
                if p in (a, b, c):
                    continue
                if cross(a, b, p) >= 0 and cross(b, c, p) >= 0 and cross(c, a, p) >= 0:
                    ok = False
                    break
            if ok:
                tris.append((ia, ib, ic))
                idx.pop(k)
                cut = True
                break
        if not cut:
            # Degenerate leftovers: drop one collinear vertex and go on
            idx.pop(0)
    if len(idx) == 3:
        tris.append(tuple(idx))
    return tris


def trace(path, eps, min_hole, alpha_thr=127, blur_sigma=0.0):
    alpha = np.array(Image.open(path).convert("RGBA"))[..., 3]
    if blur_sigma > 0:
        alpha = cv2.GaussianBlur(alpha, (3, 3), blur_sigma)
    mask = (alpha > alpha_thr).astype(np.uint8) * 255
    cs, hier = cv2.findContours(mask, cv2.RETR_CCOMP, cv2.CHAIN_APPROX_NONE)
    hier = hier[0]
    shapes = []
    for i, c in enumerate(cs):
        if hier[i][3] != -1 or cv2.contourArea(c) < 40:
            continue
        outer = [tuple(map(float, p)) for p in cv2.approxPolyDP(c, eps, True)[:, 0, :]]
        holes = []
        j = hier[i][2]
        while j != -1:
            if cv2.contourArea(cs[j]) >= min_hole:
                holes.append([tuple(map(float, p)) for p in cv2.approxPolyDP(cs[j], eps, True)[:, 0, :]])
            j = hier[j][0]
        shapes.append((outer, holes))
    return shapes


def to_mesh(p):
    # texture px -> mesh units; texture center sits at (0, FACE_R) so the bottom is near y = 0
    return ((p[0] / SIZE - 0.5) * 2 * FACE_R, (0.5 - p[1] / SIZE) * 2 * FACE_R + FACE_R)


def write_cmsh(name, pos, nrm, glz, idx):
    if len(pos) > 65535:
        raise SystemExit(f"{name}: too many vertices ({len(pos)})")
    out = os.path.join(ROOT, "assets", "meshes", f"{name}_solid.cmsh")
    with open(out, "wb") as f:
        f.write(b"CMSH")
        f.write(struct.pack("<HHII", 1, 1, len(pos), len(idx)))
        for p in pos:
            f.write(struct.pack("<3f", *p))
        for n in nrm:
            f.write(struct.pack("<3h", *(int(round(max(-1.0, min(1.0, c)) * 32767)) for c in n)))
        f.write(bytes(glz))
        f.write(struct.pack(f"<{len(idx)}H", *idx))
    print(f"{out}: {len(pos)} verts, {len(idx) // 3} tris, {os.path.getsize(out)} bytes")


def build_kiln():
    """Build Kiln preserving the full brush silhouette & tapered tips with front face glaze 255."""
    build("kiln", eps=1.35, min_hole=40, alpha_thr=110, blur_sigma=0.75, half_depth=0.060)


def build(name, eps, min_hole, alpha_thr=127, blur_sigma=0.0, half_depth=HALF_DEPTH):
    src = os.path.join(ROOT, "assets", "logos", f"{name}.webp")
    pos, nrm, glz, idx = [], [], [], []

    def vert(x, y, z, n, g):
        pos.append((x, y, z))
        nrm.append(n)
        glz.append(g)
        return len(pos) - 1

    for outer, holes in trace(src, eps, min_hole, alpha_thr=alpha_thr, blur_sigma=blur_sigma):
        pts_outer = [to_mesh(p) for p in outer]
        if area(pts_outer) < 0:
            pts_outer.reverse()
        pts_holes = []
        for h in holes:
            ph = [to_mesh(p) for p in h]
            if area(ph) > 0:
                ph.reverse()
            pts_holes.append(ph)

        # Side walls (outer and holes), flat normals pointing out of the solid
        for ring in [pts_outer] + pts_holes:
            for i in range(len(ring)):
                a, b = ring[i], ring[(i + 1) % len(ring)]
                ex, ey = b[0] - a[0], b[1] - a[1]
                ln = (ex * ex + ey * ey) ** 0.5
                if ln < 1e-7:
                    continue
                n = (ey / ln, -ex / ln, 0.0)
                v0 = vert(a[0], a[1], -half_depth, n, 0)
                v1 = vert(b[0], b[1], -half_depth, n, 0)
                v2 = vert(b[0], b[1], half_depth, n, 0)
                v3 = vert(a[0], a[1], half_depth, n, 0)
                idx += [v0, v1, v2, v0, v2, v3]

        # Front and back caps
        merged = pts_outer
        for k, h in enumerate(sorted(pts_holes, key=lambda r: -max(p[0] for p in r))):
            rest = [r for r in pts_holes if r is not h]
            merged = bridge(merged, h, rest)
        tris = ear_clip(merged)
        front = [vert(p[0], p[1], half_depth, (0.0, 0.0, 1.0), 255) for p in merged]
        back = [vert(p[0], p[1], -half_depth, (0.0, 0.0, -1.0), 0) for p in merged]
        for a, b, c in tris:
            idx += [front[a], front[b], front[c]]
            idx += [back[a], back[c], back[b]]

    write_cmsh(name, pos, nrm, glz, idx)


if __name__ == "__main__":
    build("csotic", eps=1.2, min_hole=60)
    build("uip", eps=1.0, min_hole=40)
    build_kiln()
    build("ingrassia", eps=0.9, min_hole=40)

"""Headless Blender script to model all 8 porcelain objects + 6 part shapes and export .cmsh.

Run via:
  blender --background --python tools/build_meshes.py
"""

import math
import os
import sys

import bmesh
import bpy
from mathutils import Matrix, Vector

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(SCRIPT_DIR)
OUT_DIR = os.path.join(ROOT, "assets", "meshes")
sys.path.insert(0, SCRIPT_DIR)
from export_cmsh import export_selected  # noqa: E402


def clear_scene() -> None:
    bpy.ops.wm.read_factory_settings(use_empty=True)


def ensure_materials():
    mat_porcelain = bpy.data.materials.new("Porcelain")
    mat_glaze = bpy.data.materials.new("Glaze")
    return mat_porcelain, mat_glaze


def add_bevel(obj, width: float, segments: int = 2) -> None:
    mod = obj.modifiers.new(name="Bevel", type="BEVEL")
    mod.width = width
    mod.segments = segments
    mod.limit_method = "ANGLE"
    mod.angle_limit = math.radians(28.0)
    mod.harden_normals = False
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.modifier_apply(modifier=mod.name)


def normalize_to_unit_bottom_origin(obj, target_radius: float = 0.88) -> None:
    """Shift origin to bottom center (z=0) and scale so object fits inside unit sphere."""
    bpy.context.view_layer.update()
    me = obj.data
    verts = [obj.matrix_world @ v.co for v in me.vertices]
    if not verts:
        return
    min_x = min(v.x for v in verts)
    max_x = max(v.x for v in verts)
    min_y = min(v.y for v in verts)
    max_y = max(v.y for v in verts)
    min_z = min(v.z for v in verts)
    max_z = max(v.z for v in verts)

    cx = 0.5 * (min_x + max_x)
    cy = 0.5 * (min_y + max_y)
    cz = 0.5 * (min_z + max_z)

    # Max distance from bounding center
    max_r = max((v - Vector((cx, cy, cz))).length for v in verts)
    scale = target_radius / max(max_r, 1e-5)

    for v in me.vertices:
        world_p = obj.matrix_world @ v.co
        # Center XY, place bottom at Z = 0
        v.co = Vector((
            (world_p.x - cx) * scale,
            (world_p.y - cy) * scale,
            (world_p.z - min_z) * scale,
        ))
    obj.matrix_world = Matrix.Identity(4)
    me.update()


def set_smooth(obj) -> None:
    for p in obj.data.polygons:
        p.use_smooth = True


def join_and_export(parts: list[tuple[bpy.types.Object, bool]], out_name: str) -> None:
    mat_porc, mat_glaze = ensure_materials()
    objs = []
    for obj, is_glaze in parts:
        obj.data.materials.clear()
        obj.data.materials.append(mat_glaze if is_glaze else mat_porc)
        objs.append(obj)

    bpy.ops.object.select_all(action="DESELECT")
    for o in objs:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    if len(objs) > 1:
        bpy.ops.object.join()
    merged = bpy.context.active_object
    set_smooth(merged)
    normalize_to_unit_bottom_origin(merged)
    tri_count = sum(max(1, len(p.vertices) - 2) for p in merged.data.polygons)
    if tri_count > 3000:
        mod = merged.modifiers.new("Decimate", type="DECIMATE")
        mod.ratio = 2800.0 / tri_count
        bpy.ops.object.modifier_apply(modifier=mod.name)
    out_path = os.path.join(OUT_DIR, out_name)
    export_selected(out_path)


def make_box(name: str, sx: float, sy: float, sz: float, loc=(0, 0, 0), rot=(0, 0, 0), bevel=0.04):
    bpy.ops.mesh.primitive_cube_add(size=1.0, location=loc, rotation=rot)
    o = bpy.context.active_object
    o.name = name
    o.scale = (sx, sy, sz)
    bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)
    if bevel > 0:
        add_bevel(o, bevel, segments=2)
    return o


def make_cyl(name: str, r: float, depth: float, verts=28, loc=(0, 0, 0), rot=(0, 0, 0), bevel=0.025):
    bpy.ops.mesh.primitive_cylinder_add(vertices=verts, radius=r, depth=depth, location=loc, rotation=rot)
    o = bpy.context.active_object
    o.name = name
    bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)
    if bevel > 0:
        add_bevel(o, bevel, segments=2)
    return o


def make_torus(name: str, major_r: float, minor_r: float, major_seg=28, minor_seg=10, loc=(0, 0, 0), rot=(0, 0, 0)):
    bpy.ops.mesh.primitive_torus_add(
        major_radius=major_r,
        minor_radius=minor_r,
        major_segments=major_seg,
        minor_segments=minor_seg,
        location=loc,
        rotation=rot,
    )
    o = bpy.context.active_object
    o.name = name
    bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)
    return o


def new_mats():
    return bpy.data.materials.new("Porcelain"), bpy.data.materials.new("Glaze")


def obj_from_bm(bm, name, mats, glaze_fn=None, smooth=False):
    """Bmesh -> object. glaze_fn(face) decides the Glaze slot; smooth shades every face."""
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    for f in bm.faces:
        f.material_index = 1 if (glaze_fn and glaze_fn(f)) else 0
        f.smooth = smooth
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    for m in mats:
        me.materials.append(m)
    o = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(o)
    bpy.context.view_layer.objects.active = o
    return o


def extrude_flat(verts2d, polys, y0, depth, name, mats, glaze_fn=None, bevel=0.0):
    """Extrude 2D (x, z) polygons (index lists into verts2d) from y=y0 to y=y0+depth. Front faces -Y."""
    bm = bmesh.new()
    vs = [bm.verts.new((x, y0, z)) for x, z in verts2d]
    faces = [bm.faces.new([vs[i] for i in poly]) for poly in polys]
    ret = bmesh.ops.extrude_face_region(bm, geom=faces)
    back = [e for e in ret["geom"] if isinstance(e, bmesh.types.BMVert)]
    bmesh.ops.translate(bm, verts=back, vec=(0, depth, 0))
    o = obj_from_bm(bm, name, mats, glaze_fn)
    if bevel > 0:
        add_bevel(o, bevel, segments=2)
    return o


def finish(objs, out_name):
    """Join objects (materials and per-object smooth flags kept), fit, export."""
    bpy.ops.object.select_all(action="DESELECT")
    for o in objs:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    if len(objs) > 1:
        bpy.ops.object.join()
    merged = bpy.context.active_object
    normalize_to_unit_bottom_origin(merged)
    tri_count = sum(max(1, len(p.vertices) - 2) for p in merged.data.polygons)
    if tri_count > 3000:
        raise RuntimeError(f"{out_name}: {tri_count} tris > 3000")
    export_selected(os.path.join(OUT_DIR, out_name))


def build_about() -> None:
    clear_scene()
    # Upright porcelain medallion facing +Y -> Blender -Y is front (becomes +Z in WebGL)
    # Wait: in export_cmsh.py, Blender (x, y, z) -> WebGL (x, z, -y)
    # So Blender -Y faces WebGL +Z (toward camera)!
    parts = []
    # Base disc
    disc = make_cyl("AboutBase", 0.92, 0.24, verts=32, loc=(0, 0, 0), rot=(math.radians(90), 0, 0), bevel=0.04)
    parts.append((disc, False))
    # Glazed ring around the avatar
    ring = make_torus("AboutRing", 0.78, 0.09, major_seg=32, minor_seg=10, loc=(0, -0.10, 0), rot=(math.radians(90), 0, 0))
    parts.append((ring, True))
    # Subtle glass dome cap (slightly convex shallow front)
    bpy.ops.mesh.primitive_uv_sphere_add(segments=24, ring_count=12, radius=0.72, location=(0, -0.05, 0))
    dome = bpy.context.active_object
    dome.scale = (1.0, 0.18, 1.0)
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    parts.append((dome, True))
    join_and_export(parts, "about.cmsh")


def build_salivo() -> None:
    clear_scene()
    mats = new_mats()
    s = 1.0 / 256.0

    def conv(pts, dz=0.0):
        return [((px - 256) * s, (256 - py) * s + dz) for px, py in pts]

    top = [(200, 76), (456, 76), (366, 150), (232, 150), (144, 226), (284, 354), (196, 354), (68, 226)]
    bot = [(312, 436), (56, 436), (146, 362), (280, 362), (368, 286), (228, 158), (316, 158), (444, 286)]
    depth = 0.30  # ~20% of the 1.52 wide logo
    n = len(top)
    # Top blade in front (porcelain); bottom blade (Glaze) stepped 0.14 behind it.
    a = extrude_flat(conv(top), [list(range(n))], -0.20, depth, "SalivoTop", mats, None, bevel=0.035)
    b = extrude_flat(conv(bot, 0.05), [list(range(n))], -0.06, depth, "SalivoBottom", mats, lambda f: True, bevel=0.035)
    finish([a, b], "salivo.cmsh")


def build_kiln() -> None:
    clear_scene()
    parts = []
    # Plinth base
    base = make_cyl("KilnBase", 0.85, 0.24, verts=28, loc=(0, 0, 0.12), bevel=0.03)
    parts.append((base, False))
    # Drum and dome as ONE lathe profile (same ring of 28 verts, no seam): wall up to z=0.90,
    # then an exact quarter-ellipse dome closing on the axis.
    bm = bmesh.new()
    prof = [(0.72, 0.20), (0.72, 0.55), (0.72, 0.90)]
    rd, hd, steps = 0.72, 0.54, 8
    for i in range(1, steps + 1):
        t = math.radians(90.0 * i / steps)
        prof.append((rd * math.cos(t), 0.90 + hd * math.sin(t)))
    pv = [bm.verts.new((r, 0.0, z)) for r, z in prof]
    for i in range(len(pv) - 1):
        bm.edges.new((pv[i], pv[i + 1]))
    bmesh.ops.spin(bm, geom=bm.verts[:] + bm.edges[:], cent=(0, 0, 0), axis=(0, 0, 1),
                   angle=math.radians(360.0), steps=28)
    bmesh.ops.remove_doubles(bm, verts=bm.verts[:], dist=1e-5)
    me = bpy.data.meshes.new("KilnShell")
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    bm.to_mesh(me)
    bm.free()
    shell = bpy.data.objects.new("KilnShell", me)
    bpy.context.scene.collection.objects.link(shell)
    parts.append((shell, False))
    # Chimney
    chim = make_cyl("KilnChimney", 0.18, 0.36, verts=16, loc=(0, 0.06, 1.46), bevel=0.025)
    parts.append((chim, False))
    # Arch surround on front (-Y)
    arch_ring = make_torus("KilnArch", 0.30, 0.075, major_seg=20, minor_seg=8, loc=(0, -0.66, 0.44), rot=(math.radians(90), 0, 0))
    parts.append((arch_ring, False))
    # Ember-lit inner opening (glaze = 255)
    ember_core = make_cyl("KilnOpening", 0.25, 0.16, verts=18, loc=(0, -0.64, 0.44), rot=(math.radians(90), 0, 0), bevel=0.015)
    parts.append((ember_core, True))
    join_and_export(parts, "kiln.cmsh")


def build_skills() -> None:
    clear_scene()
    parts = []
    # Shallow tilted type-case tray: +48 deg around X tilts +Z open face toward -Y viewer!
    tilt = math.radians(48)
    ct, st = math.cos(tilt), math.sin(tilt)

    def xform(ly: float, lz: float) -> tuple[float, float]:
        return (ly * ct - lz * st, ly * st + lz * ct)

    tray = make_box("Tray", 1.54, 1.16, 0.18, loc=(0, 0, 0), rot=(tilt, 0, 0), bevel=0.04)
    parts.append((tray, False))

    # Raised outer rim rails (top, bottom, left, right)
    wy, wz = xform(0.54, 0.08)
    parts.append((make_box("RimTop", 1.54, 0.09, 0.22, loc=(0, wy, wz), rot=(tilt, 0, 0), bevel=0.02), False))
    wy, wz = xform(-0.54, 0.08)
    parts.append((make_box("RimBot", 1.54, 0.09, 0.22, loc=(0, wy, wz), rot=(tilt, 0, 0), bevel=0.02), False))
    wy, wz = xform(0.0, 0.08)
    parts.append((make_box("RimLeft", 0.09, 1.16, 0.22, loc=(-0.73, wy, wz), rot=(tilt, 0, 0), bevel=0.02), False))
    parts.append((make_box("RimRight", 0.09, 1.16, 0.22, loc=(0.73, wy, wz), rot=(tilt, 0, 0), bevel=0.02), False))

    # 12 glossy ceramic letter blocks in a 4x3 printer's type-case grid
    for row in range(3):
        for col in range(4):
            lx = -0.45 + col * 0.30
            ly = -0.30 + row * 0.30
            lz = 0.14
            bwy, bwz = xform(ly, lz)
            blk = make_box(f"Block_{row}_{col}", 0.23, 0.22, 0.14, loc=(lx, bwy, bwz), rot=(tilt, 0, 0), bevel=0.026)
            parts.append((blk, True))
    join_and_export(parts, "skills.cmsh")


def build_csotic() -> None:
    clear_scene()
    mats = new_mats()
    # Folded ribbon C: ~300 deg arc, 10 flat segments, cross-section twisted alternately
    # so every segment is a crisp non-planar fold. Opening faces +X.
    R, w, t, nseg = 0.75, 0.34, 0.10, 10
    a0, a1 = math.radians(30), math.radians(330)
    bm = bmesh.new()
    rings = []
    for i in range(nseg + 1):
        th = a0 + (a1 - a0) * i / nseg
        rh = Vector((math.cos(th), 0.0, math.sin(th)))
        yh = Vector((0.0, 1.0, 0.0))
        phi = math.radians(10 + 40 * (i % 2))
        u = rh * math.cos(phi) + yh * math.sin(phi)
        nn = -rh * math.sin(phi) + yh * math.cos(phi)
        c = rh * R
        corners = [c + u * w / 2 + nn * t / 2, c - u * w / 2 + nn * t / 2,
                   c - u * w / 2 - nn * t / 2, c + u * w / 2 - nn * t / 2]
        rings.append([bm.verts.new(p) for p in corners])
    for i in range(nseg):
        for k in range(4):
            a, b = rings[i][k], rings[i][(k + 1) % 4]
            c2, d = rings[i + 1][(k + 1) % 4], rings[i + 1][k]
            bm.faces.new((a, b, c2, d))
    bm.faces.ensure_lookup_table()
    bm.faces.new(rings[0])
    bm.faces.new(list(reversed(rings[-1])))

    # Inner (-u) faces of the fold and both end caps are Glaze.
    cap_ids = {len(bm.faces) - 1, len(bm.faces) - 2}
    inner_ids = {i * 4 + 1 for i in range(nseg)}
    fold_ids = set(range((nseg - 2) * 4, nseg * 4))  # last two segments: the end fold
    glaze_ids = cap_ids | inner_ids | fold_ids
    bm.faces.index_update()
    o = obj_from_bm(bm, "CsoticRibbon", mats, None)
    for p in o.data.polygons:
        p.material_index = 1 if p.index in glaze_ids else 0
    add_bevel(o, 0.016, segments=2)
    finish([o], "csotic.cmsh")


def build_ingrassia() -> None:
    clear_scene()
    mats = new_mats()
    # Isometric capital I beam: flanges with chamfered ends, narrow web, depth 40% of width.
    W, H, ft, ww, c = 0.70, 0.75, 0.28, 0.25, 0.13
    pts = [(-W + c, H), (W - c, H), (W, H - c), (W, H - ft), (ww, H - ft), (ww, -H + ft), (W, -H + ft),
           (W, -H + c), (W - c, -H), (-W + c, -H), (-W, -H + c), (-W, -H + ft), (-ww, -H + ft),
           (-ww, H - ft), (-W, H - ft), (-W, H - c)]
    depth = 0.40 * 2 * W

    def glaze(f):
        n = f.normal
        return abs(n.y) < 0.5 and n.x > 0.2

    o = extrude_flat(pts, [list(range(len(pts)))], -depth / 2, depth, "IngrassiaBeam", mats, glaze, bevel=0.03)
    finish([o], "ingrassia.cmsh")


def build_uip() -> None:
    clear_scene()
    mats = new_mats()
    # Hexagonal shield ring (porcelain, beveled)
    Ro, Ri = 0.85, 0.64
    vs = []
    for r in (Ro, Ri):
        for k in range(6):
            a = math.radians(90 + 60 * k)
            vs.append((r * math.cos(a), r * math.sin(a)))
    polys = [[k, (k + 1) % 6, 6 + (k + 1) % 6, 6 + k] for k in range(6)]
    parts = [extrude_flat(vs, polys, -0.12, 0.24, "UipRing", mats, None, bevel=0.03)]

    # Node graph, 9 spheres (Glaze) + thin rods (porcelain), all at y=0
    nodes = [(0, 0.5), (-0.42, 0.26), (0.42, 0.26), (-0.2, 0.0), (0.25, -0.05),
             (-0.42, -0.3), (0.42, -0.3), (0, -0.52), (0.0, 0.22)]
    edges = [(0, 1), (0, 2), (0, 8), (8, 3), (8, 4), (1, 3), (2, 4), (1, 5), (2, 6), (3, 5), (4, 6), (5, 7), (6, 7), (3, 7)]
    for i, (x, z) in enumerate(nodes):
        bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1, radius=0.10, location=(x, 0, z))
        sph = bpy.context.active_object
        sph.name = f"UipNode{i}"
        sph.data.materials.append(mats[0])
        sph.data.materials.append(mats[1])
        for p in sph.data.polygons:
            p.material_index = 1
            p.use_smooth = True
        parts.append(sph)
    for i, (a, b) in enumerate(edges):
        pa, pb = Vector((nodes[a][0], 0, nodes[a][1])), Vector((nodes[b][0], 0, nodes[b][1]))
        d = pb - pa
        bpy.ops.mesh.primitive_cylinder_add(vertices=6, radius=0.024, depth=d.length, location=(pa + pb) / 2)
        rod = bpy.context.active_object
        rod.name = f"UipRod{i}"
        rod.rotation_mode = "QUATERNION"
        rod.rotation_quaternion = Vector((0, 0, 1)).rotation_difference(d.normalized())
        bpy.ops.object.transform_apply(location=False, rotation=True, scale=False)
        rod.data.materials.append(mats[0])
        rod.data.materials.append(mats[1])
        parts.append(rod)
    finish(parts, "uip.cmsh")


def build_frame() -> None:
    clear_scene()
    parts = []
    # Gallery picture frame on a porcelain easel, facing camera (-Y).
    # Keep all easel struts strictly behind frame plane so recursive Droste canvas is unobstructed!
    fw = 1.34
    fh = 0.98
    bar = 0.14
    depth = 0.14
    tilt = math.radians(-8)

    def add_frame_piece(name, sx, sy, sz, lx, ly, lz, is_glaze=True):
        wy = ly * math.cos(tilt) - lz * math.sin(tilt)
        wz = ly * math.sin(tilt) + lz * math.cos(tilt)
        o = make_box(name, sx, sy, sz, loc=(lx, wy, wz), rot=(tilt, 0, 0), bevel=0.024)
        parts.append((o, is_glaze))

    # Front moulding sits clearly in front (y = -0.14)
    add_frame_piece("FrameTop", fw, depth, bar, 0, -0.14, fh * 0.5 - bar * 0.5, True)
    add_frame_piece("FrameBot", fw, depth, bar, 0, -0.14, -fh * 0.5 + bar * 0.5, True)
    add_frame_piece("FrameLeft", bar, depth, fh - bar * 2, -fw * 0.5 + bar * 0.5, -0.14, 0, True)
    add_frame_piece("FrameRight", bar, depth, fh - bar * 2, fw * 0.5 - bar * 0.5, -0.14, 0, True)

    # Easel legs sit cleanly BEHIND (y = +0.20..+0.46, never crossing the opening!)
    leg_l = make_box("EaselLeft", 0.08, 0.08, 0.72, loc=(-0.44, 0.18, -0.62), rot=(math.radians(8), math.radians(10), 0), bevel=0.015)
    leg_r = make_box("EaselRight", 0.08, 0.08, 0.72, loc=(0.44, 0.18, -0.62), rot=(math.radians(8), math.radians(-10), 0), bevel=0.015)
    leg_back = make_box("EaselBack", 0.08, 0.08, 1.15, loc=(0.0, 0.42, -0.30), rot=(math.radians(22), 0, 0), bevel=0.015)
    ledge = make_box("EaselLedge", 1.42, 0.20, 0.07, loc=(0, -0.12, -fh * 0.5 - 0.04), rot=(tilt, 0, 0), bevel=0.015)
    for o in (leg_l, leg_r, leg_back, ledge):
        parts.append((o, False))

    join_and_export(parts, "frame.cmsh")


def build_part_shapes() -> None:
    # 6 reused geometric shapes for parts (cube, cylinder, torus, cone, sphere, prism)
    clear_scene()
    o = make_box("PartCube", 1.0, 1.0, 1.0, bevel=0.09)
    join_and_export([(o, False)], "part_cube.cmsh")

    clear_scene()
    o = make_cyl("PartCylinder", 0.62, 1.15, verts=24, bevel=0.06)
    join_and_export([(o, False)], "part_cylinder.cmsh")

    clear_scene()
    o = make_torus("PartTorus", 0.55, 0.23, major_seg=26, minor_seg=12, rot=(math.radians(65), 0, 0))
    join_and_export([(o, False)], "part_torus.cmsh")

    clear_scene()
    bpy.ops.mesh.primitive_cone_add(vertices=24, radius1=0.68, radius2=0.08, depth=1.22, location=(0, 0, 0))
    o = bpy.context.active_object
    add_bevel(o, 0.04, segments=2)
    join_and_export([(o, False)], "part_cone.cmsh")

    clear_scene()
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=3, radius=0.65, location=(0, 0, 0))
    o = bpy.context.active_object
    join_and_export([(o, False)], "part_sphere.cmsh")

    clear_scene()
    o = make_cyl("PartPrism", 0.68, 1.12, verts=6, bevel=0.07)
    join_and_export([(o, False)], "part_prism.cmsh")


def main() -> None:
    os.makedirs(OUT_DIR, exist_ok=True)
    build_about()
    build_salivo()
    build_kiln()
    build_skills()
    build_csotic()
    build_ingrassia()
    build_uip()
    build_frame()
    build_part_shapes()


if __name__ == "__main__":
    main()

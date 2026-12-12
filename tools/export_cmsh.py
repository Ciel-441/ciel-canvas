"""Blender 4.x / 5.x exporter for Ciel's .cmsh binary mesh format.

Usage inside Blender:
  Select a mesh object (origin at bottom center, fitted in unit sphere) and run:
  blender --background scene.blend --python tools/export_cmsh.py -- --out assets/meshes/obj.cmsh

Format (little-endian):
  magic      4 bytes  "CMSH"
  version    u16      1
  flags      u16      bit0 = has glaze mask
  vcount     u32
  icount     u32
  positions  vcount * 3 * f32
  normals    vcount * 3 * i16   (normalized to -1..1)
  glaze      vcount * u8        (if flag bit0; 0 = porcelain, 255 = glaze)
  indices    icount * u16
"""

import argparse
import os
import struct
import sys

import bmesh
import bpy


def pack_i16(v: float) -> int:
    clamped = max(-1.0, min(1.0, v))
    return int(round(clamped * 32767.0))


def export_selected(out_path: str) -> None:
    obj = bpy.context.active_object
    if obj is None or obj.type != "MESH":
        raise RuntimeError("Active object must be a MESH")

    depsgraph = bpy.context.evaluated_depsgraph_get()
    eval_obj = obj.evaluated_get(depsgraph)
    mesh = eval_obj.to_mesh()

    # Apply world transform so exported coordinates match scene space
    mesh.transform(obj.matrix_world)

    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.triangulate(bm, faces=bm.faces[:])
    bm.normal_update()

    glaze_layer = bm.loops.layers.color.get("glaze") or bm.verts.layers.float.get("glaze")
    vcol_layer = bm.loops.layers.color.get("Col") or bm.loops.layers.color.get("Attribute")
    vert_glaze_attr = mesh.attributes.get("glaze")

    # Build indexed vertex table split by sharp normals / glaze
    vert_map = {}
    positions = []
    normals = []
    glazes = []
    indices = []

    has_glaze = (
        glaze_layer is not None
        or vcol_layer is not None
        or vert_glaze_attr is not None
        or any(m and "glaze" in m.name.lower() for m in mesh.materials)
    )

    for face in bm.faces:
        if len(face.loops) != 3:
            continue
        mat_is_glaze = False
        if 0 <= face.material_index < len(mesh.materials):
            mat = mesh.materials[face.material_index]
            if mat and ("glaze" in mat.name.lower() or "ember" in mat.name.lower()):
                mat_is_glaze = True

        for loop in face.loops:
            v = loop.vert
            co = v.co
            no = v.normal if face.smooth else face.normal
            no = no.normalized() if no.length > 1e-6 else face.normal

            g_val = 255 if mat_is_glaze else 0
            if vert_glaze_attr is not None and vert_glaze_attr.domain == "POINT":
                g_val = max(g_val, int(round(max(0.0, min(1.0, vert_glaze_attr.data[v.index].value)) * 255.0)))
            elif glaze_layer is not None and hasattr(loop, "__getitem__"):
                try:
                    c = loop[glaze_layer]
                    g_val = max(g_val, int(round(c[0] * 255.0)))
                except Exception:
                    pass

            key = (
                round(co.x, 5),
                round(co.y, 5),
                round(co.z, 5),
                pack_i16(no.x),
                pack_i16(no.y),
                pack_i16(no.z),
                g_val,
            )
            idx = vert_map.get(key)
            if idx is None:
                idx = len(positions) // 3
                if idx >= 65535:
                    raise RuntimeError(f"Vertex count exceeds u16 limit for {out_path}")
                vert_map[key] = idx
                # Convert Blender Z-up to WebGL Y-up: (x, z, -y)
                positions.extend([co.x, co.z, -co.y])
                normals.extend([pack_i16(no.x), pack_i16(no.z), pack_i16(-no.y)])
                glazes.append(g_val)
            indices.append(idx)

    vcount = len(positions) // 3
    icount = len(indices)
    flags = 1 if has_glaze else 0

    os.makedirs(os.path.dirname(os.path.abspath(out_path)), exist_ok=True)
    with open(out_path, "wb") as f:
        f.write(b"CMSH")
        f.write(struct.pack("<HHII", 1, flags, vcount, icount))
        f.write(struct.pack(f"<{vcount * 3}f", *positions))
        f.write(struct.pack(f"<{vcount * 3}h", *normals))
        if has_glaze:
            f.write(bytes(glazes))
        f.write(struct.pack(f"<{icount}H", *indices))

    bm.free()
    eval_obj.to_mesh_clear()
    print(f"Exported {out_path}: {vcount} verts, {icount // 3} tris, {os.path.getsize(out_path)} bytes")


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", required=True)
    args = parser.parse_args(argv)
    export_selected(args.out)


if __name__ == "__main__":
    main()

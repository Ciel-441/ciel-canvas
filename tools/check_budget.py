#!/usr/bin/env python3
"""Verify all size budgets from promptforciel.md Section 2."""

import glob
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DIST = os.path.join(ROOT, "dist")

KB = 1024
MB = 1024 * 1024

BUDGETS = {
    "wasm": 1 * MB,
    "js": 34 * KB,  # raised from 30 KB for the X-ray, particle and spatial passes (WebGL2 transform feedback glue)
    "meshes": 400 * KB,
    "matcap_each": 40 * KB,
    "fonts": 90 * KB,
    "avatar": 60 * KB,
    "shot_each": 250 * KB,
    "initial_total": int(1.8 * MB),
}


def find_files(directory: str, pattern: str) -> list[str]:
    if not os.path.isdir(directory):
        return []
    return sorted(glob.glob(os.path.join(directory, "**", pattern), recursive=True))


def main() -> int:
    failures: list[str] = []

    wasm_files = find_files(DIST, "*.wasm")
    wasm_total = sum(os.path.getsize(p) for p in wasm_files)
    if not wasm_files:
        failures.append("No .wasm found in dist/ (run trunk build --release first)")

    js_files = find_files(DIST, "*.js")
    js_total = sum(os.path.getsize(p) for p in js_files)

    mesh_dir = os.path.join(DIST, "assets", "meshes")
    if not os.path.isdir(mesh_dir):
        mesh_dir = os.path.join(ROOT, "assets", "meshes")
    mesh_files = find_files(mesh_dir, "*.cmsh")
    mesh_total = sum(os.path.getsize(p) for p in mesh_files)

    matcap_dir = os.path.join(DIST, "assets", "matcaps")
    if not os.path.isdir(matcap_dir):
        matcap_dir = os.path.join(ROOT, "assets", "matcaps")
    matcap_files = find_files(matcap_dir, "*.webp")
    matcap_max = max((os.path.getsize(p) for p in matcap_files), default=0)
    matcap_total = sum(os.path.getsize(p) for p in matcap_files)

    font_dir = os.path.join(DIST, "assets", "fonts")
    if not os.path.isdir(font_dir):
        font_dir = os.path.join(ROOT, "assets", "fonts")
    font_files = find_files(font_dir, "*.woff2")
    font_total = sum(os.path.getsize(p) for p in font_files)

    avatar_path = os.path.join(DIST, "assets", "avatar.webp")
    if not os.path.isfile(avatar_path):
        avatar_path = os.path.join(ROOT, "assets", "avatar.webp")
    avatar_size = os.path.getsize(avatar_path) if os.path.isfile(avatar_path) else 0


    shots_dir = os.path.join(DIST, "assets", "shots")
    if not os.path.isdir(shots_dir):
        shots_dir = os.path.join(ROOT, "assets", "shots")
    shot_files = find_files(shots_dir, "*.*")
    shot_max = max((os.path.getsize(p) for p in shot_files), default=0)

    hero_dir = os.path.join(DIST, "assets", "hero")
    if not os.path.isdir(hero_dir):
        hero_dir = os.path.join(ROOT, "assets", "hero")
    hero_total = sum(os.path.getsize(p) for p in find_files(hero_dir, "*.*"))

    index_path = os.path.join(DIST, "index.html")
    index_size = os.path.getsize(index_path) if os.path.isfile(index_path) else 0
    css_files = find_files(DIST, "*.css")
    css_total = sum(os.path.getsize(p) for p in css_files)
    content_path = os.path.join(DIST, "content", "content.json")
    if not os.path.isfile(content_path):
        content_path = os.path.join(ROOT, "content", "content.json")
    content_size = os.path.getsize(content_path) if os.path.isfile(content_path) else 0

    initial_total = (
        index_size
        + css_total
        + js_total
        + wasm_total
        + font_total
        + matcap_total
        + mesh_total
        + avatar_size
        + hero_total
        + content_size
    )

    rows = [
        ("wasm", wasm_total, BUDGETS["wasm"]),
        ("js glue", js_total, BUDGETS["js"]),
        ("meshes total", mesh_total, BUDGETS["meshes"]),
        ("matcap max", matcap_max, BUDGETS["matcap_each"]),
        ("fonts total", font_total, BUDGETS["fonts"]),
        ("avatar", avatar_size, BUDGETS["avatar"]),
        ("screenshot max", shot_max, BUDGETS["shot_each"]),
        ("initial total", initial_total, BUDGETS["initial_total"]),
    ]

    print("Budget check:")
    for label, size, limit in rows:
        ok = size <= limit
        status = "OK" if ok else "FAIL"
        print(f"  [{status}] {label:16s} {size:9d} B / {limit:9d} B ({size / KB:.1f} KB)")
        if not ok:
            failures.append(f"{label} exceeded budget ({size} > {limit})")

    if failures:
        print("\nFAILED:")
        for err in failures:
            print(f"  - {err}")
        return 1
    print("\nAll budgets passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

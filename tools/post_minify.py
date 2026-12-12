#!/usr/bin/env python3
"""Minify dist/*.js after trunk build --release using esbuild and update SRI in dist/index.html."""

import base64
import glob
import hashlib
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DIST = os.environ.get("TRUNK_STAGING_DIR") or os.path.join(ROOT, "dist")


def main() -> int:
    profile = os.environ.get("TRUNK_PROFILE", "release")
    if profile != "release":
        return 0

    index_path = os.path.join(DIST, "index.html")
    index_html = open(index_path, "r", encoding="utf-8").read() if os.path.isfile(index_path) else ""

    js_files = glob.glob(os.path.join(DIST, "*.js"))
    for path in js_files:
        tmp = path + ".min.js"
        cmd = ["npx", "--yes", "esbuild", path, "--minify", f"--outfile={tmp}"]
        res = subprocess.run(cmd, shell=(os.name == "nt"), check=False)
        if res.returncode == 0 and os.path.isfile(tmp):
            os.replace(tmp, path)
            data = open(path, "rb").read()
            digest = base64.b64encode(hashlib.sha384(data).digest()).decode("ascii")
            name = re.escape(os.path.basename(path))
            # Update integrity=sha384-... (with or without quotes after HTML minification)
            index_html = re.sub(
                rf'({name}["\']?[^>]*?integrity=["\']?)sha384-[A-Za-z0-9+/=]+(["\']?)',
                rf"\g<1>sha384-{digest}\g<2>",
                index_html,
            )
            index_html = re.sub(
                rf'(integrity=["\']?)sha384-[A-Za-z0-9+/=]+(["\']?[^>]*?{name})',
                rf"\g<1>sha384-{digest}\g<2>",
                index_html,
            )
            print(f"Minified {os.path.basename(path)}: {len(data)} B (SRI updated)")

    if index_html and os.path.isfile(index_path):
        with open(index_path, "w", encoding="utf-8") as f:
            f.write(index_html)
    return 0


if __name__ == "__main__":
    sys.exit(main())

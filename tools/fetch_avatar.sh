#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/assets/avatar.webp"
TMP="$(mktemp -t avatar.XXXXXX.png)"

mkdir -p "$(dirname "$OUT")"
curl -fsSL "https://avatars.githubusercontent.com/u/327354846?v=4&s=512" -o "$TMP"

if command -v cwebp >/dev/null 2>&1; then
  cwebp -q 85 -resize 512 512 "$TMP" -o "$OUT"
else
  python3 -c "
from PIL import Image
im = Image.open('$TMP').convert('RGBA').resize((512, 512), Image.Resampling.LANCZOS)
im.save('$OUT', 'WEBP', quality=85, method=6)
"
fi

rm -f "$TMP"
ls -lh "$OUT"

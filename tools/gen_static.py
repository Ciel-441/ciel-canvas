#!/usr/bin/env python3
"""Generate index.html with build-time static List View from content/content.json
and print all [CONFIRM] items for Ciel to review."""

import html
import json
import os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CONTENT_PATH = os.path.join(ROOT, "content", "content.json")
INDEX_PATH = os.path.join(ROOT, "index.html")

ICON_LIST = '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="8" y1="6" x2="21" y2="6"/><line x1="8" y1="12" x2="21" y2="12"/><line x1="8" y1="18" x2="21" y2="18"/><line x1="3" y1="6" x2="3.01" y2="6"/><line x1="3" y1="12" x2="3.01" y2="12"/><line x1="3" y1="18" x2="3.01" y2="18"/></svg>'
ICON_EXT = '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M7 7h10v10"/><path d="M7 17 17 7"/></svg>'


def esc(s: str) -> str:
    return html.escape(s, quote=True)


def collect_confirms(data: dict) -> list[tuple[str, str]]:
    out: list[tuple[str, str]] = []
    for item in data.get("items", []):
        iid = item["id"]
        if item.get("confirm"):
            out.append((iid, item.get("confirm_note") or "[CONFIRM]"))
        for f in item.get("facts", []):
            if f.get("confirm"):
                out.append((f"{iid}.{f['label']}", f.get("note") or f.get("value", "[CONFIRM]")))
        for l in item.get("links", []):
            if l.get("confirm"):
                out.append((f"{iid}.link.{l['label']}", l.get("value", "[CONFIRM]")))
        for p in item.get("parts", []):
            pid = p["id"]
            if p.get("confirm"):
                out.append((pid, " / ".join(p.get("body", [])) or "[CONFIRM]"))
            for cn in p.get("confirm_notes", []):
                if cn.get("confirm"):
                    out.append((pid, cn["text"]))
    return out


def render_list_view(data: dict) -> str:
    parts_html: list[str] = []
    parts_html.append('<div class="lv-inner">')
    parts_html.append(
        '<p id="no-webgl-note" class="lv-note" hidden>'
        "This browser can't draw the canvas, so here is everything as a page"
        "</p>"
    )
    parts_html.append(
        '<div class="lv-topbar">'
        f'<button id="list-to-canvas-btn" class="hud-list-btn" type="button" style="position:static">'
        f"{ICON_LIST}<span>Canvas view</span></button>"
        "</div>"
    )
    parts_html.append(f'<header><h1 class="lv-hero-name">{esc(data["name"])}</h1>')
    parts_html.append(f'<p class="lv-hero-tag">{esc(data["tagline"])}</p></header>')

    for item in data["items"]:
        iid = item["id"]
        parts_html.append(f'<section class="lv-section" id="lv-{esc(iid)}">')
        parts_html.append(f'<div class="panel-eyebrow-row"><div class="lv-eyebrow">{esc(item["eyebrow"])}</div></div>')
        parts_html.append(
            f'<h2 class="lv-h2"><a class="lv-item-link" data-slug="{esc(iid)}" href="#/{esc(iid)}">'
            f'{esc(item["title"])}</a></h2>'
        )
        for p in item.get("body", []):
            parts_html.append(f'<p class="lv-p">{esc(p)}</p>')
        if item.get("confirm_note"):
            parts_html.append(f'<p class="lv-p panel-confirm">{esc(item["confirm_note"])}</p>')

        if item.get("facts"):
            parts_html.append('<dl class="lv-facts">')
            for f in item["facts"]:
                val_cls = "fact-val fact-ember" if f.get("ember") else ("fact-val fact-confirm" if f.get("confirm") else "fact-val")
                note = f' <span class="fact-note">{esc(f["note"])}</span>' if f.get("note") else ""
                parts_html.append(
                    f'<div class="fact-row"><dt class="fact-label">{esc(f["label"])}</dt>'
                    f'<dd class="{val_cls}">{esc(f["value"])}{note}</dd></div>'
                )
            parts_html.append("</dl>")

        if item.get("links"):
            parts_html.append('<div class="lv-links">')
            for l in item["links"]:
                if l.get("url"):
                    ext = ' target="_blank" rel="noopener noreferrer"' if l.get("external") else ""
                    icon = ICON_EXT if l.get("external") else ""
                    parts_html.append(
                        f'<a class="panel-link" href="{esc(l["url"])}"{ext}>'
                        f'<span>{esc(l["label"])}</span>{icon}</a>'
                    )
                else:
                    parts_html.append(
                        f'<span class="panel-link-pending"><span class="fact-label">{esc(l["label"])}</span> '
                        f'<span class="fact-confirm">{esc(l.get("value", "[CONFIRM]"))}</span></span>'
                    )
            parts_html.append("</div>")

        for sub in item.get("parts", []):
            parts_html.append(f'<h3 class="lv-h3">{esc(sub["title"])}</h3>')
            for p in sub.get("body", []):
                parts_html.append(f'<p class="lv-p">{esc(p)}</p>')
            for cn in sub.get("confirm_notes", []):
                parts_html.append(f'<p class="lv-p panel-confirm">{esc(cn["text"])}</p>')

        for shot in item.get("screenshots", []):
            parts_html.append(
                f'<figure><img src="{esc(shot["src"])}" alt="{esc(shot["alt"])}" loading="lazy" decoding="async" /></figure>'
            )

        parts_html.append("</section>")

    parts_html.append("</div>")
    return "\n".join(parts_html)


def main() -> None:
    with open(CONTENT_PATH, "r", encoding="utf-8") as f:
        data = json.load(f)

    confirms = collect_confirms(data)
    print(f"[CONFIRM] items ({len(confirms)}):")
    for where, text in confirms:
        print(f"  - {where}: {text}")

    title = f'{data["name"]} — Developer'
    desc = data["tagline"]
    list_html = render_list_view(data)

    index_html = f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover" />
  <title>{esc(title)}</title>
  <meta name="description" content="{esc(desc)}" />
  <meta property="og:title" content="{esc(title)}" />
  <meta property="og:description" content="{esc(desc)}" />
  <meta property="og:type" content="website" />
  <meta property="og:image" content="/assets/og.png" />
  <link rel="icon" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Crect width='16' height='16' rx='3' fill='%230B0D14'/%3E%3Crect x='7' y='3' width='2' height='10' fill='%239CC3FF'/%3E%3C/svg%3E" />
  <script>document.documentElement.classList.add('has-js');</script>
  <link rel="preload" href="/assets/fonts/newsreader.woff2" as="font" type="font/woff2" crossorigin />
  <link rel="preload" href="/assets/fonts/geist.woff2" as="font" type="font/woff2" crossorigin />
  <link data-trunk rel="copy-dir" href="assets" />
  <link data-trunk rel="copy-file" href="_headers" />
  <link data-trunk rel="css" href="style.css" />
  <link data-trunk rel="rust" data-wasm-opt="z" />
  <style>
    html, body {{
      margin: 0;
      padding: 0;
      width: 100%;
      height: 100%;
      background: #0B0D14;
      color: #EEF0F5;
      font-family: 'Geist', system-ui, -apple-system, sans-serif;
    }}
    #gl-canvas {{
      position: fixed;
      inset: 0;
      width: 100%;
      height: 100%;
      display: block;
      z-index: 1;
      touch-action: none;
      cursor: grab;
    }}
    #load-bar {{
      position: fixed;
      top: 0;
      left: 0;
      height: 1px;
      width: 100%;
      background: #9CC3FF;
      transform-origin: 0 50%;
      transform: scaleX(0);
      opacity: 0;
      z-index: 10;
      pointer-events: none;
    }}
    #overlay-root {{
      position: fixed;
      inset: 0;
      z-index: 2;
      pointer-events: none;
      overflow: hidden;
    }}
    #a11y-root {{
      position: fixed;
      z-index: 3;
    }}
    .sr-only {{
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip: rect(0, 0, 0, 0);
      white-space: nowrap;
      border: 0;
    }}
    html:not(.has-js) #list-view {{
      display: block !important;
    }}
  </style>
</head>
<body>
  <div id="load-bar" aria-hidden="true"></div>
  <canvas id="gl-canvas" aria-hidden="true"></canvas>
  <div id="overlay-root"></div>
  <div id="a11y-root"></div>
  <main id="list-view" class="list-view" tabindex="-1" hidden>
{list_html}
  </main>
</body>
</html>
"""
    with open(INDEX_PATH, "w", encoding="utf-8") as f:
        f.write(index_html)
    print(f"Wrote {INDEX_PATH}")


if __name__ == "__main__":
    main()

# Ciel's canvas

My portfolio as one infinite zoom canvas: a tree of projects you can fly into, from the whole tree down to the parts of each project. Rust compiled to WebAssembly, drawn with WebGL2.

## What's in it

- **Infinite zoom without jitter.** Every object keeps its own coordinate space and the camera hands itself from parent to child, so precision never runs out. Flights follow a smooth zoom-and-pan path.
- **Blueprints.** Opening a project draws a drafting schematic around it with numbered callouts; hover one to read it, click to pin it.
- **Architecture diagrams.** Each project's panel has a diagram of how it is built; hover a block to trace its connections.
- **Search.** `Ctrl+K`, `⌘K` or `/` finds any project, part or link and flies there.
- **List view.** `L` shows everything as a plain page, which is also what browsers without WebGL get.
- Keyboard first: arrows move between objects, `Enter` goes in, `Esc` comes back, `?` lists every key.

## Build

Needs Rust with the `wasm32-unknown-unknown` target, [Trunk](https://trunkrs.dev) and Python 3.

```sh
python tools/gen_static.py   # list view and no-WebGL fallback from content/content.json
trunk serve                  # dev server on http://localhost:8080
trunk build --release        # production build in dist/
python tools/check_budget.py # size budgets (wasm under 1 MB)
```

All text lives in `content/content.json`. After editing it, run `tools/gen_static.py` again.

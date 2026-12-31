# cgsg: graphics

**Exact graphics made by code.** Charts, diagrams, icons, cards, and picture markups rendered deterministically to SVG (master) and PNG (through `cgs-convert`), with real font measurement, spatial marks, and pixel/layout quality checks.

## What `cgsg` makes

| Kind | Role |
|---|---|
| `graphic.chart` | Bar, line, area, and scatter charts from data and takeaway |
| `graphic.diagram` | Boxes, groups, and directed/undirected connections laid out in four flow directions |
| `graphic.icon` | Icons built from simple typed primitives (`line`, `rect`, `circle`, `polygon`, `arc`) on a grid |
| `graphic.card` | Editorial or KPI cards combining title, kicker, body text, number, and optional picture |
| `graphic.markup` | Arrows, frames, callouts, and text placed over an input picture in `0..1000` coordinates |

Every run writes an SVG master (`role: "svg"`, `image/svg+xml`) and a PNG conversion (`role: "png"`, `image/png`) through `cgs-convert`. Same order and description yield byte-for-byte identical outputs. Where the look or the brand names a family there is a file of, the SVG carries its faces, cut to the drawing's characters, so that it reads the same on a machine without the family; the PNG is the same either way.

## What `cgsg` does not make (and where its border is)

- **Pictures, illustrations, scenes, diegetic text-in-image**: `cgsi` (images, model-made).
- **Motion, transitions, frame-by-frame animation**: `cgsm` (motion) and `cgsf` (film clips).
- **Multi-slide decks**: `cgsd` (decks), which may contract out charts, diagrams, or cards to `cgsg` and point at its marks.
- **Web pages and interactive UI**: `cgsw` and `cgsu`.
- **3D CAD parts**: `cgsc`.

## Layout

| Path | Holds |
|---|---|
| [skill/README.md](skill/README.md) | How to choose a kind, check `works/` first, and write a brief |
| [skill/mistakes.md](skill/mistakes.md) | Typical graphic defects (critic only, never maker) |
| [uses.toml](uses.toml) | Every `cdsg`, `cdsl`, and `cdst` field followed by `cgsg` and how |
| [orders/](orders/) | 22 standalone ordinary orders verified by `cgs conform --generator` |
| [line/](line/) | Integration orders and minimal `cds` overlay entries exercised by `cgs-line` |
| [schema/](schema/) | JSON Schemas (2020-12) for the five brief kinds |
| [src/](src/) | Generator library, CLI, layout/rendering code, and quality checks |
| [tools/](tools/) | Kitchen tool catalog (`default.toml`) and built-in `cgsg-own` tool (`tools/own/`) |
| [docs/PATTERN.md](docs/PATTERN.md) | Step-by-step pattern for building the next generator on `cgs` |
| [works/README.md](works/README.md) | Works made by this generator, each with its whole chain; `reference-*` show one of each kind |

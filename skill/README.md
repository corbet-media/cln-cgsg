---
name: cgsg
description: Make exact graphics (charts, diagrams, icons, cards, picture markups) deterministically by code from JSON briefs.
---

# cgsg: exact graphics

1. **Look at `works/` first.** Run `cgsg list --store .` and `cgsg find --store . <words>` to inspect similar works and `works/<name>/notes.md`. When derived description fields disagree with the person's verbatim `words`, the person's words win.
2. **All works here are code-made (`repeatable`).** No model generates the graphic; same order and description give identical SVG (master) and PNG (`cgs-convert`) bytes.

## Which kind to order

| Kind | Use when | Does not belong here |
|---|---|---|
| `graphic.chart` | Data series (`bar`, `line`, `area`, `scatter`) + `takeaway` | 3D/pie/radar plots; animated charts (`cgsm`) |
| `graphic.diagram` | Boxes, groups, and edges laid out in 4 directions | Freehand art or photos (`cgsi`) |
| `graphic.icon` | Simple shapes (`line`, `rect`, `circle`, `polygon`, `arc`) on a grid | Arbitrary SVG paths, text-heavy art (`cgsi`) |
| `graphic.card` | Editorial or KPI card (`title`, `kicker`, `text`, `number`, `picture`) | Multi-slide decks (`cgsd`), web pages (`cgsw`/`cgsu`) |
| `graphic.markup` | `arrow`, `frame`, `callout`, `text` at `0..=1000` over an input picture | Moving video overlays (`cgsm`/`cgsf`) |

**Outside `cgsg`**: photographs/illustrations/diegetic text (`cgsi`), motion/video (`cgsm`/`cgsf`), decks (`cgsd`), web/UI (`cgsw`/`cgsu`), 3D CAD (`cgsc`), sound/voice (`cgsz`/`cgsa`).

## Brief rules

- Schemas live in `schema/graphic.<kind>.brief.json` (run `cgsg schema <kind>`).
- Every brief states `rights` (`holder`, SPDX `license`, `territories`, `audience`) — never assume rights.
- Pass `cds` descriptions via `entries` (`{"graphic": "...", "look": "...", "tone": "..."}`). Without entries, `cgsg` uses `cgsg-neutral-light`.
- Unknown fields or unsupported features (e.g. `chart: "pie"`, pixel coordinates in charts/diagrams, coordinates past `grid` or `0..=1000`) are refused listing all faults at once with what to write instead.
- Bar charts with long or many category names automatically flip to horizontal (`orientation`: `auto` | `vertical` | `horizontal`), sorted biggest-first unless points follow a meaningful sequence such as time, steps, or sizes (`ordered`: `true` to force input order).
- Where each bar carries its own value, `"valueAxis": "bare"` leaves the numbers and grid lines of the value axis out. The bars then begin at zero, and lie down when their values are too wide to stand beside each other.
- A category without a value takes `"y": null` in a bar chart: it keeps its place and its name, and no bar of zero stands there.
- Set `"narrowestWidth"` (`120..=4096`) when mobile readability matters so layout/type adapts to stay >= 9 px or refuses naming the smallest serviceable width; omit it when unpinned (`g.phone_text` reports the readable threshold as unproven).
- Set `"rough": true` for fast wireframe/plain-shape placement with complete `marks`.
- Faces come with the design: a font among `order.inputs` wins over the look's; a family without a file is replaced and told in `adjustments`. Where the brand keeps a logo file, a card shows it at its foot, right of the source.

## Examples (`brief` payloads)

### `graphic.chart`

```json
{
  "chart": "bar",
  "title": "Latency fell after batching",
  "takeaway": "p95 dropped 48% in Q3",
  "source": "Internal telemetry, Q1-Q3",
  "yLabel": "ms",
  "highlightX": ["Q3"],
  "series": [
    {
      "name": "p95 latency",
      "highlight": true,
      "points": [
        { "x": "Q1", "y": 210 },
        { "x": "Q2", "y": 185 },
        { "x": "Q3", "y": 110, "label": "110 ms" }
      ]
    }
  ],
  "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
}
```

### `graphic.diagram`

```json
{
  "title": "Order flow",
  "direction": "left-to-right",
  "groups": [{ "id": "core", "label": "Root" }],
  "nodes": [
    { "id": "order", "label": "Order JSON" },
    { "id": "kit", "label": "cgs::kit", "group": "core", "highlight": true },
    { "id": "render", "label": "cgsg SVG + PNG" }
  ],
  "edges": [
    { "from": "order", "to": "kit", "label": "validate" },
    { "from": "kit", "to": "render" }
  ],
  "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
}
```

### `graphic.icon`

```json
{
  "name": "Check badge",
  "grid": 24,
  "shapes": [
    { "type": "circle", "id": "ring", "cx": 12, "cy": 12, "r": 9 },
    { "type": "polygon", "id": "tick", "points": [[8, 12], [11, 15], [16, 9]], "closed": false, "accent": true }
  ],
  "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
}
```

### `graphic.card`

```json
{
  "title": "Build time cut in half",
  "kicker": "BENCHMARK",
  "number": { "value": "48%", "label": "faster CI", "delta": "-19 s" },
  "text": "Incremental caching removed duplicate font scans across worker builds.",
  "source": "Runner logs",
  "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
}
```

### `graphic.markup` (requires image input in `order.inputs`)

Outputs: `svg` and `png` (the marked picture), and `layer`: only what was drawn, on a clear ground, in the picture's own size. A film lays `layer` over its own frames.

```json
{
  "title": "Highlighted defect",
  "picture": "picture",
  "items": [
    { "type": "frame", "id": "focus", "x": 120, "y": 140, "width": 320, "height": 220, "label": "Joint", "color": "orange" },
    { "type": "callout", "id": "note", "at": [280, 250], "labelAt": [540, 200], "text": "Inspect seam", "color": "yellow" }
  ],
  "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
}
```

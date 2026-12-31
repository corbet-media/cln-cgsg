# `own` tool (`cgsg-own`)

Built-in deterministic Rust SVG renderer paired with `cgs-convert` (`SvgPng`) over the faces the design hands over (`cds door --files`). Requires no external executables on `PATH`.

## Strengths

- Byte-identical SVG masters and PNG rasters across hosts (no system font discovery).
- Measures text boxes with `usvg` before placing labels, bars, nodes, cards, and callouts.
- Emits spatial `<g id="mark-*">` elements and matching `MarkPosition::Coords` records for downstream composition (`cgsm`, `cgsd`, `cgsk`) and self-checks.

## Traps and rules

- **Faces come with the design:** a font among `order.inputs` wins over the design's. A family of `look.display-face`, `look.body-face` or `look.mono-face` without a file is replaced and told in `adjustments`. No font is kept here, so a saved door (`--door <file.json>`) needs its files beside it.
- **Logo on a card:** where the brand keeps a logo file, a `graphic.card` shows it at its foot, right of the source: two lines of the body text high, never below `brand.min-size-px`, at most half the card wide, with `brand.clear-space` free around it; the brand's name is its alternative text.
- **Single-layer CSS shadow:** `look.shadow` supports one shadow layer with optional blur and `#hex` or `rgb()/rgba()` colour; multi-layer, `inset`, or spread radii stay unfollowed.
- **Coordinate bounds:** `graphic.icon` primitives stay strictly inside `0..=grid`; `graphic.markup` items stay inside `0..=1000`.
- **Narrow viewports:** Supply `brief.narrowestWidth` when readable scaling (`>= 9 px` CSS) is required; unachievable widths refuse naming the smallest serviceable width.

# `own` tool (`cgsg-own`)

Built-in deterministic Rust SVG renderer paired with `cgs-convert` (`SvgPng`) over bundled SIL OFL 1.1 Noto fonts (`Noto Sans`, `Noto Sans Bold`, `Noto Sans Mono`). Requires no external executables on `PATH`.

## Strengths

- Byte-identical SVG masters and PNG rasters across hosts (no system font discovery).
- Measures text boxes with `usvg` before placing labels, bars, nodes, cards, and callouts.
- Emits spatial `<g id="mark-*">` elements and matching `MarkPosition::Coords` records for downstream composition (`cgsm`, `cgsd`, `cgsk`) and self-checks.

## Traps and rules

- **Bundled fonts only unless inputs carry TTF/OTF:** Non-bundled font stacks in `look.display-face` or `look.body-face` report in `not_followed` unless matching `font/*` blobs are supplied in `order.inputs`.
- **Single-layer CSS shadow:** `look.shadow` supports one shadow layer with optional blur and `#hex` or `rgb()/rgba()` colour; multi-layer, `inset`, or spread radii stay unfollowed.
- **Coordinate bounds:** `graphic.icon` primitives stay strictly inside `0..=grid`; `graphic.markup` items stay inside `0..=1000`.
- **Narrow viewports:** Supply `brief.narrowestWidth` when readable scaling (`>= 9 px` CSS) is required; unachievable widths refuse naming the smallest serviceable width.

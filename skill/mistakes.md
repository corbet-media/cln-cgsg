# Typical mistakes with graphics

Handed to a fresh blind critic only (`cgs` `docs/LAYOUT.md`). Every entry reports what goes wrong, how to spot it, and what to do.

## 1. Tiny text at phone viewing size
- **what goes wrong**: Labels sized for a wide canvas (`760–1000 px`) shrink below legible size when viewed on a phone (`360–480 px`), or thumbnails hide mushy joins (`cdsg/guide.md`).
- **how to spot it**: Scale the rendered PNG down to `360 px` wide and check whether axis ticks, footnotes, or node labels drop below `9 px` (`12 px` at `480 px`) or become unreadable at one glance.
- **what to do**: Raise `type-base` or shrink `canvas-width` so every text element stays at least `9 px` tall at `360 px` width (`10+ px` for primary labels).

## 2. Weak contrast after alpha blending or over imagery
- **what goes wrong**: Text or marks drawn with `fill-opacity < 1` or bare text over busy photos/tints drop below `4.5:1` (text) or `3.0:1` (marks) after compositing (`cdsg/guide.md`).
- **how to spot it**: Inspect the actual rendered pixels directly under each label and mark—never rely on nominal hex tokens—and check in greyscale.
- **what to do**: Add an opaque `pill`, `box`, or `halo` `label-backing`, lift `ink-muted` above `4.6:1` on tinted surfaces, or replace translucent text with opaque ink.

## 3. Colour-only category encoding failing under colour-vision deficiency
- **what goes wrong**: Roughly 1 in 12 viewers confuse red and green (`cdsg/guide.md`); unlabelled red/green or closely matched hues collapse together.
- **how to spot it**: Check the graphic in greyscale and under protanopia, deuteranopia, and tritanopia simulation; see if any two series/states become indistinguishable without reading a legend.
- **what to do**: Pair hue with lightness separation, direct labels, distinct point-marker shapes, dash patterns, or `patterned` hatch/dot fills.

## 4. Truncated zero baseline on bars or areas
- **what goes wrong**: Starting a bar or area chart above zero exaggerates small differences and misleads the reader (`cdsg/guide.md`).
- **how to spot it**: Read the lowest tick on the quantitative axis; if bars or filled areas do not start at `0`, the visual length ratio is false.
- **what to do**: Set `zero-baseline` to `always-for-length` (or `always`) and start bar/area scales at `0`.

## 5. Distant legends and non-data clutter instead of direct labels
- **what goes wrong**: Forcing the reader's eye to bounce between a distant legend and chart lines, or adding heavy gridlines, top/right spines, and 3D shadows (`cdsg/guide.md`).
- **how to spot it**: Check whether a reader can identify each series immediately at its line end or bar without scanning back and forth, and whether non-data borders dominate the ink.
- **what to do**: Prefer `label-placement = "direct"` or `"callout"`, drop top/right spines, and keep muted `value-axis` gridlines.

## 6. Text cut, overlapping labels, or connectors crossing boxes
- **what goes wrong**: Diagram boxes clip long labels, adjacent chart labels collide, or connector lines pass straight through intermediate boxes (`cdsg/guide.md`).
- **how to spot it**: Zoom to `100%` on every node, edge label, and axis tick; trace every connector path from source to target and check for overlaps or clipped characters.
- **what to do**: Wrap text using real font metrics, enlarge node padding, stagger or offset colliding labels, and route connectors through open inter-rank/lane corridors.

## 7. Overloaded encoding and optical weight clash
- **what goes wrong**: Mixing `multi-series` colour, `patterned` fills, and `all` point markers on one chart, or placing `1 px` hairline strokes next to heavy solid blocks (`cdsg/guide.md`).
- **how to spot it**: Blur the graphic mentally; if every mark screams equally or thin strokes disappear beside solid fills, optical mass is unbalanced.
- **what to do**: Keep one focal mechanism (`accent-highlight` or clean direct labels), strip redundant markers (`sparse` or `none`), and balance `stroke-width` against solid fills.

## 8. Fake polish hiding weak structure
- **what goes wrong**: Glow, bloom, soft gradients, or drop shadows disguise weak figure-ground separation or cluttered composition (`cdsg/guide.md`).
- **how to spot it**: Strip decorative shadows/glows mentally and check greyscale value contrast; see if the hierarchy collapses.
- **what to do**: Use flat matte fills, crisp edges, and explicit `ground`/`surface`/`ink` contrast before any elevation effect.

## 9. Doubled crossing borders and edge tangents
- **what goes wrong**: Overlapping semi-transparent strokes darken where lines cross, or shapes barely touch canvas edges without safe-zone margin (`cdsg/guide.md`).
- **how to spot it**: Inspect stroke intersections and outer `5%` / `padding` margins at `100%` zoom for dark overlap knots or tangent edges.
- **what to do**: Draw frames as single solid pre-mixed paths and keep at least `padding` clear space inside all four canvas sides.

## 10. Template thinking across works
- **what goes wrong**: Reusing identical layouts, phrasing, or chart defaults across unrelated topics so swapping two works loses nothing (`cdsg/guide.md`).
- **how to spot it**: Compare adjacent works in `works/` side by side; check whether the layout highlights the specific `takeaway` or point of the order.
- **what to do**: Highlight the single focal takeaway (`highlight`, `annotations`, `callout`) rather than rendering every series uniformly.

## 11. Unreadable picture markups and missing `alt` / `rights`
- **what goes wrong**: Markup arrows or callout text blend into bright/dark photo regions, cover the subject they point to, or omit explicit `alt` and `rights` (`cdsg/guide.md`).
- **how to spot it**: Inspect callout stems, anchor rings, and text over the actual input image pixels, and check `CreationInfo.alt` and `rights`.
- **what to do**: Use haloed leader stems with ringed anchor dots, `pill`/`box` label backing, place labels in open space clear of the target, and state `alt` and `rights` explicitly.

## 12. Invented spline curves and mixed number formats
- **what goes wrong**: Drawing unrequested smooth curves implies non-existent peaks or troughs between discrete measurements (or overshoots neighbor bounds), and mixing `"1,241"` beside `"1103"` across bars, ticks, and subtitles breaks quantitative reading.
- **how to spot it**: Trace line vertices against data values for false local extrema, and compare axis ticks against value labels for grouping consistency.
- **what to do**: Default discrete data to straight segments, clamp smoothed control points strictly between neighbor values, and format axes, point values, and pure-number strings with one rule (`grouped-from-10000` by default).

## 13. Cramped diagram geometry, skip collisions, and flattened KPI cards
- **what goes wrong**: Unhighlighted solid grey nodes look dull, node text sits off-center, group titles sit tight on top frames, chained boxes wobble horizontally by a few pixels, skip connectors cross sibling forks with labels covering fork junctions, long bar categories stagger into multi-row ladders, and KPI cards bury metric deltas in brackets or leave empty space beside the hero number.
- **how to spot it**: Inspect at `100%` zoom: verify neutral nodes are light bordered surfaces against the ground, chained boxes share exact centerlines, skip connectors detour on the outer side with labels on clear straight segments, long bar names lie horizontally sorted biggest-first, and KPI `delta` sits cleanly beside the hero number when width permits.
- **what to do**: Flip uncrowded-failed bars to horizontal (sorting unless chronological/ordered), route skip/return edges cleanly on opposite outer channels away from forks, align chained centers exactly, place card `delta` beside `number.value` when it fits `text_col_w`, and never let edge labels cover foreign lines or corners.

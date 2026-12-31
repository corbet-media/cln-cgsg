//! Renderer for `graphic.icon`: simple typed primitives on a square grid.

use std::fmt::Write as _;

use cgs::Result;
use cgs_colour::{Rgba, contrast, ensure_contrast};
use serde_json::{Map, json};

use crate::brief::{IconBrief, IconShape};
use crate::render::{
    Rect, Rendered, SvgBuilder, canvas_height_for_aspect, sketch_path_for_points, sketch_rect_path,
    snap_geom, svg_id,
};
use crate::style::{CanvasGround, ColourStrategy, Geometry, PaintMode, ResolvedStyle};
use crate::text::FontSet;

pub fn render(brief: &IconBrief, style: &ResolvedStyle, fonts: &FontSet) -> Result<Rendered> {
    let grid = f64::from(brief.grid_size());
    let canvas_w = if style.canvas_width_explicit {
        style.canvas_width
    } else {
        grid
    };
    let canvas_h = canvas_height_for_aspect(style.aspect, canvas_w, canvas_w);
    let pad = if style.padding_explicit {
        style.padding
    } else {
        canvas_w / grid
    };
    let base_stroke_w = if style.stroke_width_explicit {
        style.stroke_width
    } else {
        2.0 * ((canvas_w - 2.0 * pad).max(1.0) / grid)
    };
    // Reserve half stroke width inside the safe zone so shapes on 0..grid never poke past padding.
    let stroke_inset = 0.5 * base_stroke_w;
    let draw_w = (canvas_w - 2.0 * (pad + stroke_inset)).max(1.0);
    let draw_h = (canvas_h - 2.0 * (pad + stroke_inset)).max(1.0);
    let scale = (draw_w / grid).min(draw_h / grid);
    let off_x = pad + stroke_inset + 0.5 * (draw_w - grid * scale);
    let off_y = pad + stroke_inset + 0.5 * (draw_h - grid * scale);

    let mut b = SvgBuilder::new(canvas_w, canvas_h, style, fonts);
    b.push_bg();

    let bg_ref = style.bg_fill();

    let primary = match bg_ref {
        Some(bg) => b.ensure_contrast_tracked(
            "look",
            "ink",
            style.ink,
            bg,
            style.mark_contrast_min,
            "adjusted icon ink colour to meet mark-contrast-min",
        ),
        None => style.ink,
    };
    let accent = match style.colour_strategy {
        ColourStrategy::Achromatic => primary,
        _ => match bg_ref {
            Some(bg) => b.ensure_contrast_tracked(
                "look",
                "accent",
                style.accent,
                bg,
                style.mark_contrast_min,
                "adjusted icon accent colour to meet mark-contrast-min",
            ),
            None => style.accent,
        },
    };

    let geom = style.geometry;
    let sx = |x: f64| snap_geom(off_x + x * scale, geom);
    let sy = |y: f64| snap_geom(off_y + y * scale, geom);

    let mut prior_fills: Vec<(Rect, Rgba)> = Vec::new();
    for (idx, shape) in brief.shapes.iter().enumerate() {
        let mark_id = shape
            .id()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("shape-{}", idx + 1));
        let gid = svg_id("mark", &mark_id);
        let is_accent = match shape {
            IconShape::Line { accent, .. }
            | IconShape::Rect { accent, .. }
            | IconShape::Circle { accent, .. }
            | IconShape::Polygon { accent, .. }
            | IconShape::Arc { accent, .. } => *accent,
        };
        let pre_bbox = icon_shape_bbox(shape, sx, sy, scale, base_stroke_w);
        let mut col = if is_accent { accent } else { primary };
        let mut overlap_halo: Option<Rgba> = None;
        if let Some((_, under_bg)) = prior_fills
            .iter()
            .rev()
            .find(|(r, _)| r.intersects(pre_bbox.expand(1.0)))
        {
            let needs_under = contrast(col, *under_bg) + 0.05 < style.mark_contrast_min;
            let needs_bg =
                bg_ref.is_some_and(|bg| contrast(col, bg) + 0.05 < style.mark_contrast_min);
            if needs_under || needs_bg {
                let (seed_field, seed) =
                    if is_accent && style.colour_strategy != ColourStrategy::Achromatic {
                        ("accent", style.accent)
                    } else {
                        ("accent-ink", style.accent_ink)
                    };
                let ok_both = |c: Rgba| {
                    contrast(c, *under_bg) + 0.05 >= style.mark_contrast_min
                        && bg_ref.is_none_or(|bg| contrast(c, bg) + 0.05 >= style.mark_contrast_min)
                };
                let mut found: Option<Rgba> = if ok_both(seed) { Some(seed) } else { None };
                if found.is_none() {
                    let c_under = ensure_contrast(seed, *under_bg, style.mark_contrast_min);
                    if ok_both(c_under) {
                        found = Some(c_under);
                    }
                }
                if found.is_none() {
                    for target in [Rgba::rgb(0, 0, 0), Rgba::rgb(255, 255, 255)] {
                        for step in 1..=20 {
                            let cand = seed.mix(target, f64::from(step) * 0.05);
                            if ok_both(cand) {
                                found = Some(cand);
                                break;
                            }
                        }
                        if found.is_some() {
                            break;
                        }
                    }
                }
                if let Some(next_col) = found {
                    b.record_adjustment(
                        "look",
                        seed_field,
                        col,
                        next_col,
                        "adjusted overlaid icon shape to meet mark-contrast-min against shape and backdrop",
                    );
                    col = next_col;
                } else {
                    // When under_bg and bg_ref have opposite polarities that no single hue satisfies,
                    // keep col readable on bg_ref and separate overlapping pixels with a canvas-ground halo.
                    let halo = bg_ref.unwrap_or(*under_bg);
                    let next_col = ensure_contrast(col, halo, style.mark_contrast_min);
                    b.record_adjustment(
                        "look",
                        seed_field,
                        col,
                        next_col,
                        "adjusted overlaid icon shape against separation halo",
                    );
                    col = next_col;
                    overlap_halo = Some(halo);
                }
            }
        }
        let explicit_fill = matches!(
            shape,
            IconShape::Rect { fill: true, .. }
                | IconShape::Circle { fill: true, .. }
                | IconShape::Polygon {
                    fill: true,
                    closed: true,
                    ..
                }
        );
        let forced_outline = style.paint_explicit && style.paint == PaintMode::Outline;
        let closed_shape = matches!(
            shape,
            IconShape::Rect { .. }
                | IconShape::Circle { .. }
                | IconShape::Polygon { closed: true, .. }
        );
        let wants_fill = !forced_outline
            && closed_shape
            && (explicit_fill
                || matches!(
                    style.paint,
                    PaintMode::Solid
                        | PaintMode::OutlinedFill
                        | PaintMode::Gradient
                        | PaintMode::Patterned
                ));

        let (fill_c, fill_url, stroke_c) = if wants_fill {
            let furl = if matches!(style.paint, PaintMode::Gradient | PaintMode::Patterned) {
                Some(b.register_series_paint(idx, col))
            } else {
                None
            };
            let sc = if style.paint == PaintMode::OutlinedFill {
                Some(primary)
            } else {
                None
            };
            (Some(col), furl, sc)
        } else {
            (None, None, Some(col))
        };

        let attrs = b.shape_attrs(
            fill_c,
            fill_url.as_deref(),
            stroke_c,
            base_stroke_w,
            style.dash_style,
        );

        let (elem, bbox) = match shape {
            IconShape::Line { x1, y1, x2, y2, .. } => {
                let (px1, py1, px2, py2) = (sx(*x1), sy(*y1), sx(*x2), sy(*y2));
                let elem = format!(
                    r#"<line x1="{px1:.2}" y1="{py1:.2}" x2="{px2:.2}" y2="{py2:.2}"{attrs}/>"#
                );
                let min_x = px1.min(px2);
                let min_y = py1.min(py2);
                let rect = Rect::new(
                    min_x,
                    min_y,
                    (px1.max(px2) - min_x).max(base_stroke_w),
                    (py1.max(py2) - min_y).max(base_stroke_w),
                );
                (elem, rect)
            }
            IconShape::Rect {
                x,
                y,
                width,
                height,
                radius,
                ..
            } => {
                let radius_explicit = style
                    .used_fields
                    .get("graphic")
                    .is_some_and(|f| f.iter().any(|k| k == "radius"))
                    || style
                        .used_fields
                        .get("look")
                        .is_some_and(|f| f.iter().any(|k| k == "radius"));
                let rx = if radius_explicit {
                    style.radius
                } else {
                    radius.map(|r| r * scale).unwrap_or(style.radius)
                };
                let px = sx(*x);
                let py = sy(*y);
                let pw = width * scale;
                let ph = height * scale;
                let rect = Rect::new(px, py, pw, ph);
                let elem = if geom == Geometry::Sketch {
                    let d = sketch_rect_path(rect, idx as u64 + 1);
                    format!(r#"<path d="{d}"{attrs}/>"#)
                } else {
                    format!(
                        r#"<rect x="{px:.2}" y="{py:.2}" width="{pw:.2}" height="{ph:.2}" rx="{rx:.2}" ry="{rx:.2}"{attrs}/>"#
                    )
                };
                (elem, rect)
            }
            IconShape::Circle { cx, cy, r, .. } => {
                let pcx = sx(*cx);
                let pcy = sy(*cy);
                let pr = r * scale;
                let elem = format!(r#"<circle cx="{pcx:.2}" cy="{pcy:.2}" r="{pr:.2}"{attrs}/>"#);
                (elem, Rect::new(pcx - pr, pcy - pr, 2.0 * pr, 2.0 * pr))
            }
            IconShape::Polygon { points, closed, .. } => {
                let pts: Vec<(f64, f64)> = points.iter().map(|[x, y]| (sx(*x), sy(*y))).collect();
                let d = if geom == Geometry::Sketch {
                    let raw_pts: Vec<[f64; 2]> = pts.iter().map(|&(a, b)| [a, b]).collect();
                    sketch_path_for_points(&raw_pts, *closed, idx as u64 + 7)
                } else {
                    let mut d = String::new();
                    for (pi, (px, py)) in pts.iter().enumerate() {
                        if pi == 0 {
                            let _ = write!(d, "M {px:.2} {py:.2}");
                        } else {
                            let _ = write!(d, " L {px:.2} {py:.2}");
                        }
                    }
                    if *closed {
                        d.push_str(" Z");
                    }
                    d
                };
                let elem = format!(r#"<path d="{d}"{attrs}/>"#);
                let min_x = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
                let max_x = pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
                let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
                let max_y = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
                (
                    elem,
                    Rect::new(
                        min_x,
                        min_y,
                        (max_x - min_x).max(base_stroke_w),
                        (max_y - min_y).max(base_stroke_w),
                    ),
                )
            }
            IconShape::Arc {
                cx,
                cy,
                r,
                start_deg,
                end_deg,
                ..
            } => {
                let pcx = sx(*cx);
                let pcy = sy(*cy);
                let pr = r * scale;
                let span = (end_deg - start_deg).abs();
                let elem = if span >= 360.0 - 1e-4 {
                    format!(r#"<circle cx="{pcx:.2}" cy="{pcy:.2}" r="{pr:.2}"{attrs}/>"#)
                } else {
                    let a1 = start_deg.to_radians();
                    let a2 = end_deg.to_radians();
                    let x1 = pcx + pr * a1.cos();
                    let y1 = pcy + pr * a1.sin();
                    let x2 = pcx + pr * a2.cos();
                    let y2 = pcy + pr * a2.sin();
                    let large = if span > 180.0 { 1 } else { 0 };
                    let sweep = if *end_deg > *start_deg { 1 } else { 0 };
                    format!(
                        r#"<path d="M {x1:.2} {y1:.2} A {pr:.2} {pr:.2} 0 {large} {sweep} {x2:.2} {y2:.2}"{attrs}/>"#
                    )
                };
                (elem, Rect::new(pcx - pr, pcy - pr, 2.0 * pr, 2.0 * pr))
            }
        };

        let halo_elem = if let Some(hcol) = overlap_halo {
            let halo_id = b.next_aux_id("cgsg-halo");
            let halo_w = (base_stroke_w + 2.2).max(3.0);
            let hattrs = b.shape_attrs(
                fill_c.map(|_| hcol),
                None,
                Some(hcol),
                halo_w,
                style.dash_style,
            );
            match shape {
                IconShape::Line { x1, y1, x2, y2, .. } => format!(
                    r#"<line id="{halo_id}" x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}"{hattrs}/>"#,
                    sx(*x1),
                    sy(*y1),
                    sx(*x2),
                    sy(*y2)
                ),
                IconShape::Rect {
                    x,
                    y,
                    width,
                    height,
                    radius,
                    ..
                } => {
                    let rx = radius.map(|r| r * scale).unwrap_or(style.radius);
                    format!(
                        r#"<rect id="{halo_id}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{rx:.2}" ry="{rx:.2}"{hattrs}/>"#,
                        sx(*x),
                        sy(*y),
                        width * scale,
                        height * scale
                    )
                }
                IconShape::Circle { cx, cy, r, .. } => format!(
                    r#"<circle id="{halo_id}" cx="{:.2}" cy="{:.2}" r="{:.2}"{hattrs}/>"#,
                    sx(*cx),
                    sy(*cy),
                    r * scale
                ),
                IconShape::Polygon { points, closed, .. } => {
                    let pts: Vec<(f64, f64)> =
                        points.iter().map(|[x, y]| (sx(*x), sy(*y))).collect();
                    let mut d = String::new();
                    for (pi, (px, py)) in pts.iter().enumerate() {
                        if pi == 0 {
                            let _ = write!(d, "M {px:.2} {py:.2}");
                        } else {
                            let _ = write!(d, " L {px:.2} {py:.2}");
                        }
                    }
                    if *closed {
                        d.push_str(" Z");
                    }
                    format!(r#"<path id="{halo_id}" d="{d}"{hattrs}/>"#)
                }
                IconShape::Arc {
                    cx,
                    cy,
                    r,
                    start_deg,
                    end_deg,
                    ..
                } => {
                    let pcx = sx(*cx);
                    let pcy = sy(*cy);
                    let pr = r * scale;
                    let span = (end_deg - start_deg).abs();
                    if span >= 360.0 - 1e-4 {
                        format!(
                            r#"<circle id="{halo_id}" cx="{pcx:.2}" cy="{pcy:.2}" r="{pr:.2}"{hattrs}/>"#
                        )
                    } else {
                        let a1 = start_deg.to_radians();
                        let a2 = end_deg.to_radians();
                        let x1 = pcx + pr * a1.cos();
                        let y1 = pcy + pr * a1.sin();
                        let x2 = pcx + pr * a2.cos();
                        let y2 = pcy + pr * a2.sin();
                        let large = if span > 180.0 { 1 } else { 0 };
                        let sweep = if *end_deg > *start_deg { 1 } else { 0 };
                        format!(
                            r#"<path id="{halo_id}" d="M {x1:.2} {y1:.2} A {pr:.2} {pr:.2} 0 {large} {sweep} {x2:.2} {y2:.2}"{hattrs}/>"#
                        )
                    }
                }
            }
        } else {
            String::new()
        };

        b.body.push(format!(
            r#"<g id="{gid}" data-mark="{}">{halo_elem}{elem}</g>"#,
            crate::text::xml_escape(&mark_id)
        ));
        if let Some(fc) = fill_c {
            prior_fills.push((bbox, fc));
        }
        b.add_mark(mark_id, bbox, None);
    }

    b.add_mark(
        "canvas",
        Rect::new(0.0, 0.0, canvas_w, canvas_h),
        Some(brief.name.clone()),
    );

    let svg = b.finish_svg();
    let (png, width, height) = b.convert_to_png(&svg, fonts)?;
    let mut settings = Map::new();
    settings.insert("description".to_owned(), json!(style.description_name));
    settings.insert(
        "transparent".to_owned(),
        json!(style.canvas_ground == CanvasGround::Transparent),
    );
    let colour_adjustments = b.into_adjustments();
    Ok(Rendered {
        svg,
        png,
        layer: None,
        width,
        height,
        marks: b.marks,
        settings,
        colour_adjustments,
    })
}

fn icon_shape_bbox(
    shape: &IconShape,
    sx: impl Fn(f64) -> f64,
    sy: impl Fn(f64) -> f64,
    scale: f64,
    base_stroke_w: f64,
) -> Rect {
    match shape {
        IconShape::Line { x1, y1, x2, y2, .. } => {
            let (px1, py1, px2, py2) = (sx(*x1), sy(*y1), sx(*x2), sy(*y2));
            let min_x = px1.min(px2);
            let min_y = py1.min(py2);
            Rect::new(
                min_x,
                min_y,
                (px1.max(px2) - min_x).max(base_stroke_w),
                (py1.max(py2) - min_y).max(base_stroke_w),
            )
        }
        IconShape::Rect {
            x,
            y,
            width,
            height,
            ..
        } => Rect::new(sx(*x), sy(*y), width * scale, height * scale),
        IconShape::Circle { cx, cy, r, .. } | IconShape::Arc { cx, cy, r, .. } => {
            let pcx = sx(*cx);
            let pcy = sy(*cy);
            let pr = r * scale;
            Rect::new(pcx - pr, pcy - pr, 2.0 * pr, 2.0 * pr)
        }
        IconShape::Polygon { points, .. } => {
            let pts: Vec<(f64, f64)> = points.iter().map(|[x, y]| (sx(*x), sy(*y))).collect();
            let min_x = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
            let max_x = pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
            let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
            let max_y = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
            Rect::new(
                min_x,
                min_y,
                (max_x - min_x).max(base_stroke_w),
                (max_y - min_y).max(base_stroke_w),
            )
        }
    }
}

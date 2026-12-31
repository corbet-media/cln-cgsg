//! Renderer for `graphic.markup`: arrows, frames, callouts, and text in `0..=1000` normalized coordinates over an input picture.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use cgs::Result;
use cgs_colour::{Rgba, contrast, ensure_contrast};
use serde_json::{Map, json};

use crate::brief::{MarkupBrief, MarkupColor, MarkupItem, TextAnchor};
use crate::render::{
    Rect, RenderInput, Rendered, SvgBuilder, TypeAdaptResult, adapt_style_for_narrowest,
    canvas_height_for_aspect, data_url_for, image_dimensions, pick_image_input, snap_geom, svg_id,
};
use crate::style::{LabelBacking, ResolvedStyle};
use crate::text::{FontSet, xml_escape};

fn swatch_color_field(c: Option<MarkupColor>) -> (&'static str, &'static str) {
    match c {
        None | Some(MarkupColor::Accent) => ("look", "accent"),
        Some(MarkupColor::Danger) => ("look", "danger"),
        Some(MarkupColor::Success) => ("look", "success"),
        Some(MarkupColor::Warning) => ("look", "warning"),
        Some(MarkupColor::Info) => ("look", "info"),
        _ => ("brief", "color"),
    }
}

pub(crate) fn has_text_items(brief: &MarkupBrief) -> bool {
    brief.items.iter().any(|it| {
        matches!(it, MarkupItem::Callout { .. } | MarkupItem::Text { .. })
            || matches!(
                it,
                MarkupItem::Arrow { label: Some(s), .. }
                    | MarkupItem::Frame { label: Some(s), .. }
                    if !s.trim().is_empty()
            )
    })
}

pub(crate) fn effective_backing(style: &ResolvedStyle) -> LabelBacking {
    if style.label_backing_explicit {
        style.label_backing
    } else if style.label_backing == LabelBacking::None {
        LabelBacking::Pill
    } else {
        style.label_backing
    }
}

fn halo_and_swatch_color(
    b: &SvgBuilder<'_>,
    c: Option<MarkupColor>,
    style: &ResolvedStyle,
) -> (Rgba, Rgba) {
    let seed = swatch_color(c, style);
    let dark_halo = Rgba::rgb(17, 17, 17);
    let light_halo = Rgba::rgb(255, 255, 255);
    let halo = if contrast(seed, dark_halo) >= contrast(seed, light_halo) {
        dark_halo
    } else {
        light_halo
    };
    let adjusted = ensure_contrast(seed, halo, style.mark_contrast_min);
    if adjusted.hex() != seed.hex() {
        let (cat, field) = swatch_color_field(c);
        b.record_adjustment(
            cat,
            field,
            seed,
            adjusted,
            format!(
                "adjusted markup swatch against {} halo to reach mark-contrast-min {:.1}",
                halo.hex(),
                style.mark_contrast_min
            ),
        );
    }
    (adjusted, halo)
}

fn swatch_color(c: Option<MarkupColor>, style: &ResolvedStyle) -> Rgba {
    match c {
        Some(MarkupColor::Yellow) => Rgba::rgb(240, 228, 66),
        Some(MarkupColor::Blue) => Rgba::rgb(0, 114, 178),
        Some(MarkupColor::Orange) => Rgba::rgb(213, 94, 0),
        Some(MarkupColor::Pink) => Rgba::rgb(204, 121, 167),
        Some(MarkupColor::White) => Rgba::rgb(255, 255, 255),
        Some(MarkupColor::Black) => Rgba::rgb(17, 17, 17),
        Some(MarkupColor::Danger) => style.danger,
        Some(MarkupColor::Success) => style.success,
        Some(MarkupColor::Warning) => style.warning,
        Some(MarkupColor::Info) => style.info,
        Some(MarkupColor::Accent) | None => style.accent,
    }
}

pub(crate) fn min_font(canvas_w: f64, style: &ResolvedStyle) -> f64 {
    (style.type_base * 1.15 * (canvas_w / 1000.0))
        .max(28.0 * canvas_w / 1000.0)
        .max(style.small_size())
}

pub(crate) fn adapt_for_narrowest(
    brief: &MarkupBrief,
    style: &ResolvedStyle,
) -> Result<(f64, TypeAdaptResult, f64)> {
    let canvas_w = style.canvas_width.max(360.0);
    let has_text = has_text_items(brief);
    let Some(nw) = brief.narrowest_width else {
        let label_sz = (style.type_base * 1.15 * (canvas_w / 1000.0))
            .max(28.0 * canvas_w / 1000.0)
            .max(if has_text { style.small_size() } else { 0.0 });
        return Ok((
            canvas_w,
            TypeAdaptResult {
                style: style.clone(),
                adjustments: Vec::new(),
            },
            label_sz,
        ));
    };
    if !has_text {
        return Ok((
            canvas_w,
            TypeAdaptResult {
                style: style.clone(),
                adjustments: Vec::new(),
            },
            0.0,
        ));
    }
    let try_at = |w: f64| -> Result<(f64, TypeAdaptResult, f64)> {
        let res = adapt_style_for_narrowest(style, w, Some(nw), |st| min_font(w, st))?;
        let label_sz = min_font(w, &res.style);
        Ok((w, res, label_sz))
    };
    // Try a narrower canvas (640 px) before enlarging or refusing when canvas width is not locked.
    if !style.canvas_width_explicit
        && canvas_w > 640.0
        && min_font(canvas_w, style) * (f64::from(nw) / canvas_w).min(1.0) + 0.05 < 9.0
    {
        return try_at(640.0);
    }
    try_at(canvas_w)
}

pub fn render(
    brief: &MarkupBrief,
    style: &ResolvedStyle,
    fonts: &FontSet,
    inputs: &BTreeMap<String, Vec<RenderInput>>,
) -> Result<Rendered> {
    let pic = pick_image_input(inputs, brief.picture.as_deref())?;
    let (img_w, img_h) = image_dimensions(pic)?;

    let (
        canvas_w,
        TypeAdaptResult {
            style: adapted_style,
            adjustments: type_adjs,
        },
        label_sz,
    ) = adapt_for_narrowest(brief, style)?;
    let style = &adapted_style;
    let natural_h = (canvas_w * f64::from(img_h) / f64::from(img_w))
        .round()
        .max(1.0);
    let canvas_h = canvas_height_for_aspect(style.aspect, canvas_w, natural_h);

    let pad = style.padding;
    let avail_w = (canvas_w - 2.0 * pad).max(1.0);
    let avail_h = (canvas_h - 2.0 * pad).max(1.0);
    let scale = (avail_w / f64::from(img_w)).min(avail_h / f64::from(img_h));
    let draw_w = f64::from(img_w) * scale;
    let draw_h = f64::from(img_h) * scale;
    let img_rect = Rect::new(
        pad + 0.5 * (avail_w - draw_w),
        pad + 0.5 * (avail_h - draw_h),
        draw_w,
        draw_h,
    );

    let mut b = SvgBuilder::new(canvas_w, canvas_h, style, fonts);
    for adj in type_adjs {
        b.record_raw_adjustment(adj);
    }
    b.push_bg();

    let pic_elem = if style.rough {
        format!(
            r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{}" stroke="{}" stroke-width="2"/>"#,
            // Half the line lies outside a rectangle: drawn at the edge it would leave the canvas.
            img_rect.x + 1.0,
            img_rect.y + 1.0,
            img_rect.w - 2.0,
            img_rect.h - 2.0,
            style.surface_alt.hex(),
            style.border.hex()
        )
    } else {
        format!(
            r#"<image x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" href="{}" preserveAspectRatio="xMidYMid meet"/>"#,
            img_rect.x,
            img_rect.y,
            img_rect.w,
            img_rect.h,
            data_url_for(pic)
        )
    };
    b.body.push(format!(
        r#"<g id="mark-picture" data-mark="picture">{pic_elem}</g>"#
    ));
    b.add_mark("picture", img_rect, None);

    let stroke_w = if style.stroke_width_explicit {
        style.stroke_width
    } else {
        (4.0 * canvas_w / 1000.0).max(2.0)
    };
    let backing = effective_backing(style);
    let decoded_png = if !style.rough {
        if pic.media_type == "image/png" {
            resvg::tiny_skia::Pixmap::decode_png(&pic.bytes).ok()
        } else if pic.media_type == "image/svg+xml" {
            fonts.parse_svg_tree(&pic.bytes).ok().and_then(|tree| {
                let sz = tree.size().to_int_size();
                let mut px = resvg::tiny_skia::Pixmap::new(sz.width(), sz.height())?;
                resvg::render(
                    &tree,
                    resvg::tiny_skia::Transform::identity(),
                    &mut px.as_mut(),
                );
                Some(px)
            })
        } else {
            None
        }
    } else {
        None
    };
    let base_canvas_bg = style.bg_fill().unwrap_or(style.ground);
    let bare_label_style = |target: Rect, fixed_fg: Option<Rgba>| -> (Rgba, LabelBacking) {
        if backing != LabelBacking::None {
            return (fixed_fg.unwrap_or(style.ink), backing);
        }
        let sampled = decoded_png
            .as_ref()
            .and_then(|px| sample_rect_contrast(px, img_rect, target, base_canvas_bg));
        if let Some(fg) = fixed_fg {
            let needs_halo = sampled
                .map(|stats| stats.min_contrast(fg) + 0.05 < style.contrast_min)
                .unwrap_or(false);
            return (
                fg,
                if needs_halo {
                    LabelBacking::Halo
                } else {
                    backing
                },
            );
        }
        let light = Rgba::rgb(255, 255, 255);
        let dark = Rgba::rgb(17, 24, 39);
        match sampled {
            Some(stats) => {
                let c_light = stats.contrast_10th(light);
                let c_dark = stats.contrast_10th(dark);
                let fg = if c_light > c_dark
                    || ((c_light - c_dark).abs() < 0.1
                        && contrast(light, stats.avg) >= contrast(dark, stats.avg))
                {
                    light
                } else {
                    dark
                };
                let worst = stats.min_contrast(fg);
                let use_backing = if worst + 0.05 < style.contrast_min {
                    LabelBacking::Halo
                } else {
                    backing
                };
                (fg, use_backing)
            }
            None => {
                let fg = if contrast(light, base_canvas_bg) >= contrast(dark, base_canvas_bg) {
                    light
                } else {
                    dark
                };
                (fg, backing)
            }
        }
    };
    let geom = style.geometry;
    let map_x = |nx: u16| snap_geom(img_rect.x + (f64::from(nx) / 1000.0) * img_rect.w, geom);
    let map_y = |ny: u16| snap_geom(img_rect.y + (f64::from(ny) / 1000.0) * img_rect.h, geom);

    let mut used_swatches: Vec<(String, Rgba, bool)> = Vec::new();
    let mut placed_labels: Vec<Rect> = Vec::new();

    for item in &brief.items {
        let mid = item.id().to_owned();
        let gid = svg_id("mark", &mid);
        let mut g = format!(r#"<g id="{gid}" data-mark="{}">"#, xml_escape(&mid));
        let mark_rect: Rect;
        let mark_words: Option<String>;

        match item {
            MarkupItem::Arrow {
                from,
                to,
                label,
                color,
                ..
            } => {
                let (col, halo) = halo_and_swatch_color(&b, *color, style);
                used_swatches.push((mid.clone(), col, true));
                let (x1, y1) = (map_x(from[0]), map_y(from[1]));
                let (x2, y2) = (map_x(to[0]), map_y(to[1]));
                let dx = x2 - x1;
                let dy = y2 - y1;
                let len = dx.hypot(dy).max(1.0);
                let ux = dx / len;
                let uy = dy / len;
                let head_len = (stroke_w * 3.8).max(12.0).min(len * 0.45);
                let head_w = head_len * 0.65;
                let sx2 = x2 - ux * head_len * 0.7;
                let sy2 = y2 - uy * head_len * 0.7;
                let halo_id1 = b.next_aux_id("cgsg-halo");
                let _ = write!(
                    g,
                    r#"<line id="{halo_id1}" x1="{x1:.2}" y1="{y1:.2}" x2="{sx2:.2}" y2="{sy2:.2}" stroke="{}" stroke-width="{:.2}" stroke-linecap="round"/>"#,
                    halo.hex(),
                    stroke_w + 2.5
                );
                let _ = write!(
                    g,
                    r#"<line x1="{x1:.2}" y1="{y1:.2}" x2="{sx2:.2}" y2="{sy2:.2}" stroke="{}" stroke-width="{stroke_w:.2}" stroke-linecap="{}"/>"#,
                    col.hex(),
                    style.line_cap.svg()
                );
                let px = -uy;
                let py = ux;
                let bx = x2 - ux * head_len;
                let by = y2 - uy * head_len;
                let p1x = bx + px * head_w;
                let p1y = by + py * head_w;
                let p2x = bx - px * head_w;
                let p2y = by - py * head_w;
                let halo_id2 = b.next_aux_id("cgsg-halo");
                let _ = write!(
                    g,
                    r#"<polygon id="{halo_id2}" points="{x2:.2},{y2:.2} {p1x:.2},{p1y:.2} {p2x:.2},{p2y:.2}" fill="{}" stroke="{}" stroke-width="2.4" stroke-linejoin="round"/>"#,
                    halo.hex(),
                    halo.hex()
                );
                let _ = write!(
                    g,
                    r#"<polygon points="{x2:.2},{y2:.2} {p1x:.2},{p1y:.2} {p2x:.2},{p2y:.2}" fill="{}"/>"#,
                    col.hex()
                );
                let min_x = x1.min(x2).min(p1x).min(p2x);
                let min_y = y1.min(y2).min(p1y).min(p2y);
                let max_x = x1.max(x2).max(p1x).max(p2x);
                let max_y = y1.max(y2).max(p1y).max(p2y);
                mark_rect = Rect::new(
                    min_x,
                    min_y,
                    (max_x - min_x).max(1.0),
                    (max_y - min_y).max(1.0),
                );
                if let Some(lbl) = label.as_deref().filter(|s| !s.trim().is_empty()) {
                    let lw = fonts
                        .measure(
                            lbl,
                            &b.body_family,
                            label_sz,
                            fonts.snap_weight(&b.body_family, 600),
                            0.0,
                        )
                        .width
                        + 16.0;
                    let lh = label_sz + 10.0;
                    let (nx, ny) = if py <= 0.0 { (px, py) } else { (-px, -py) };
                    let clear_d = 0.5 * lw * nx.abs() + 0.5 * lh * ny.abs() + stroke_w + 8.0;
                    let (lx, ly) = clamp_label_center(
                        &b,
                        fonts,
                        lbl,
                        0.5 * (x1 + x2) + nx * clear_d,
                        0.5 * (y1 + y2) + ny * clear_d,
                        "middle",
                        label_sz,
                        canvas_w,
                        canvas_h,
                        &placed_labels,
                    );
                    let (fg, lbl_backing) = bare_label_style(
                        Rect::new(lx - 0.5 * lw, ly - 0.5 * label_sz, lw, label_sz * 1.2),
                        None,
                    );
                    let (lsvg, lbox) = b.label_svg_on_picture(
                        fonts,
                        lbl,
                        lx,
                        ly,
                        "middle",
                        label_sz,
                        600,
                        fg,
                        lbl_backing,
                    );
                    g.push_str(&lsvg);
                    placed_labels.push(lbox);
                    mark_words = Some(lbl.to_owned());
                } else {
                    mark_words = None;
                }
            }
            MarkupItem::Frame {
                x,
                y,
                width,
                height,
                label,
                color,
                ..
            } => {
                let (col, halo) = halo_and_swatch_color(&b, *color, style);
                used_swatches.push((mid.clone(), col, true));
                let fx = map_x(*x);
                let fy = map_y(*y);
                let fw = (f64::from(*width) / 1000.0) * img_rect.w;
                let fh = (f64::from(*height) / 1000.0) * img_rect.h;
                let rx = style.radius.min(fw * 0.25).min(fh * 0.25);
                let halo_id = b.next_aux_id("cgsg-halo");
                let _ = write!(
                    g,
                    r#"<rect id="{halo_id}" x="{fx:.2}" y="{fy:.2}" width="{fw:.2}" height="{fh:.2}" rx="{rx:.2}" ry="{rx:.2}" fill="none" stroke="{}" stroke-width="{:.2}"/>"#,
                    halo.hex(),
                    stroke_w + 2.5
                );
                let attrs = b.shape_attrs(None, None, Some(col), stroke_w, style.dash_style);
                let _ = write!(
                    g,
                    r#"<rect x="{fx:.2}" y="{fy:.2}" width="{fw:.2}" height="{fh:.2}" rx="{rx:.2}" ry="{rx:.2}"{attrs}/>"#
                );
                mark_rect = Rect::new(fx, fy, fw, fh);
                if let Some(lbl) = label.as_deref().filter(|s| !s.trim().is_empty()) {
                    let target_y = if fy > label_sz + 14.0 {
                        fy - label_sz * 0.85
                    } else {
                        fy + label_sz * 0.85 + 6.0
                    };
                    let (lx, ly) = clamp_label_center(
                        &b,
                        fonts,
                        lbl,
                        fx + 8.0,
                        target_y,
                        "start",
                        label_sz,
                        canvas_w,
                        canvas_h,
                        &placed_labels,
                    );
                    let (fg, lbl_backing) = bare_label_style(
                        Rect::new(lx, ly - label_sz * 0.6, 120.0, label_sz * 1.2),
                        None,
                    );
                    let (lsvg, lbox) = b.label_svg_on_picture(
                        fonts,
                        lbl,
                        lx,
                        ly,
                        "start",
                        label_sz,
                        600,
                        fg,
                        lbl_backing,
                    );
                    g.push_str(&lsvg);
                    placed_labels.push(lbox);
                    mark_words = Some(lbl.to_owned());
                } else {
                    mark_words = None;
                }
            }
            MarkupItem::Callout {
                at,
                label_at,
                text,
                color,
                ..
            } => {
                let (col, halo) = halo_and_swatch_color(&b, *color, style);
                used_swatches.push((mid.clone(), col, true));
                let (ax, ay) = (map_x(at[0]), map_y(at[1]));
                let raw_lx = map_x(label_at[0]);
                let raw_ly = map_y(label_at[1]);
                let anchor = if raw_lx >= ax { "start" } else { "end" };
                let (lx, ly) = clamp_label_center(
                    &b,
                    fonts,
                    text,
                    raw_lx,
                    raw_ly,
                    anchor,
                    label_sz,
                    canvas_w,
                    canvas_h,
                    &placed_labels,
                );
                let halo_id1 = b.next_aux_id("cgsg-halo");
                let halo_id2 = b.next_aux_id("cgsg-halo");
                let stem_end_x = if backing == LabelBacking::None {
                    if anchor == "start" {
                        lx - 6.0
                    } else {
                        lx + 6.0
                    }
                } else {
                    lx
                };
                // Haloed leader stem + ringed anchor dot.
                let _ = write!(
                    g,
                    r#"<line id="{halo_id1}" x1="{ax:.2}" y1="{ay:.2}" x2="{stem_end_x:.2}" y2="{ly:.2}" stroke="{}" stroke-width="{:.2}" stroke-linecap="round"/>"#,
                    halo.hex(),
                    stroke_w + 2.5
                );
                let _ = write!(
                    g,
                    r#"<line x1="{ax:.2}" y1="{ay:.2}" x2="{stem_end_x:.2}" y2="{ly:.2}" stroke="{}" stroke-width="{stroke_w:.2}" stroke-linecap="round"/>"#,
                    col.hex()
                );
                let r = (stroke_w * 1.6).max(6.0);
                let _ = write!(
                    g,
                    r#"<circle id="{halo_id2}" cx="{ax:.2}" cy="{ay:.2}" r="{:.2}" fill="{}"/>"#,
                    r + 2.4,
                    halo.hex()
                );
                let _ = write!(
                    g,
                    r#"<circle cx="{ax:.2}" cy="{ay:.2}" r="{:.2}" fill="{}"/>"#,
                    r,
                    col.hex()
                );
                let est_x = if anchor == "end" { lx - 110.0 } else { lx };
                let (fg, lbl_backing) = bare_label_style(
                    Rect::new(est_x, ly - label_sz * 0.6, 110.0, label_sz * 1.2),
                    None,
                );
                let (lsvg, lbox) = b.label_svg_on_picture(
                    fonts,
                    text,
                    lx,
                    ly,
                    anchor,
                    label_sz,
                    600,
                    fg,
                    lbl_backing,
                );
                g.push_str(&lsvg);
                placed_labels.push(lbox);
                let min_x = lbox.x.min(ax - r);
                let min_y = lbox.y.min(ay - r);
                let max_x = lbox.right().max(ax + r);
                let max_y = lbox.bottom().max(ay + r);
                mark_rect = Rect::new(min_x, min_y, max_x - min_x, max_y - min_y);
                mark_words = Some(text.clone());
            }
            MarkupItem::Text {
                at,
                text,
                anchor,
                color,
                ..
            } => {
                let anchor_str = match anchor {
                    Some(TextAnchor::Middle) => "middle",
                    Some(TextAnchor::End) => "end",
                    _ => "start",
                };
                let (lx, ly) = clamp_label_center(
                    &b,
                    fonts,
                    text,
                    map_x(at[0]),
                    map_y(at[1]),
                    anchor_str,
                    label_sz,
                    canvas_w,
                    canvas_h,
                    &placed_labels,
                );
                let est_x = match anchor_str {
                    "end" => lx - 100.0,
                    "middle" => lx - 50.0,
                    _ => lx,
                };
                let (fg, lbl_backing) = bare_label_style(
                    Rect::new(est_x, ly - label_sz * 0.6, 100.0, label_sz * 1.2),
                    color.map(|c| swatch_color(Some(c), style)),
                );
                let (lsvg, lbox) = b.label_svg_on_picture(
                    fonts,
                    text,
                    lx,
                    ly,
                    anchor_str,
                    label_sz,
                    600,
                    fg,
                    lbl_backing,
                );
                g.push_str(&lsvg);
                placed_labels.push(lbox);
                mark_rect = lbox;
                mark_words = Some(text.clone());
            }
        }
        g.push_str("</g>");
        b.body.push(g);
        b.add_mark(mid, mark_rect, mark_words);
    }

    b.add_mark(
        "canvas",
        Rect::new(0.0, 0.0, canvas_w, canvas_h),
        brief.title.clone(),
    );

    let svg = b.finish_svg();
    let (png, width, height) = b.convert_to_png(&svg, fonts)?;
    let layer = Some(b.layer_png(img_rect, (img_w, img_h), fonts)?);
    let mut settings = Map::new();
    settings.insert("description".to_owned(), json!(style.description_name));
    settings.insert(
        "categoryColours".to_owned(),
        json!(
            used_swatches
                .iter()
                .map(|(name, col, enc)| json!({
                    "name": name,
                    "hex": col.hex(),
                    "hasNonColourEncoding": enc
                }))
                .collect::<Vec<_>>()
        ),
    );
    let colour_adjustments = b.into_adjustments();
    Ok(Rendered {
        svg,
        png,
        layer,
        width,
        height,
        marks: b.marks,
        settings,
        colour_adjustments,
    })
}

struct RectSample {
    avg: Rgba,
    samples: Vec<Rgba>,
}

impl RectSample {
    fn contrast_10th(&self, fg: Rgba) -> f64 {
        let mut ratios: Vec<f64> = self.samples.iter().map(|&bg| contrast(fg, bg)).collect();
        ratios.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        if ratios.is_empty() {
            return contrast(fg, self.avg);
        }
        let idx = (ratios.len() / 10).min(ratios.len() - 1);
        ratios[idx]
    }

    fn min_contrast(&self, fg: Rgba) -> f64 {
        self.samples
            .iter()
            .map(|&bg| contrast(fg, bg))
            .fold(f64::INFINITY, f64::min)
    }
}

fn sample_rect_contrast(
    px: &resvg::tiny_skia::Pixmap,
    img_rect: Rect,
    target: Rect,
    base: Rgba,
) -> Option<RectSample> {
    if img_rect.w <= 0.0 || img_rect.h <= 0.0 {
        return None;
    }
    let pw = f64::from(px.width());
    let ph = f64::from(px.height());
    let x0 = (((target.x - img_rect.x) / img_rect.w) * pw)
        .floor()
        .clamp(0.0, pw - 1.0) as u32;
    let x1 = (((target.right() - img_rect.x) / img_rect.w) * pw)
        .ceil()
        .clamp(0.0, pw) as u32;
    let y0 = (((target.y - img_rect.y) / img_rect.h) * ph)
        .floor()
        .clamp(0.0, ph - 1.0) as u32;
    let y1 = (((target.bottom() - img_rect.y) / img_rect.h) * ph)
        .ceil()
        .clamp(0.0, ph) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut rs = 0_u64;
    let mut gs = 0_u64;
    let mut bs = 0_u64;
    let mut cnt = 0_u64;
    let mut samples = Vec::new();
    let step_x = ((x1 - x0) / 80).max(1);
    let step_y = ((y1 - y0) / 40).max(1);
    let pixels = px.pixels();
    let w = px.width() as usize;
    for py in (y0..y1).step_by(step_y as usize) {
        for px_i in (x0..x1).step_by(step_x as usize) {
            let p = pixels[py as usize * w + px_i as usize].demultiply();
            let c = Rgba {
                r: p.red(),
                g: p.green(),
                b: p.blue(),
                a: p.alpha(),
            }
            .over(base);
            rs += u64::from(c.r);
            gs += u64::from(c.g);
            bs += u64::from(c.b);
            cnt += 1;
            samples.push(c);
        }
    }
    (cnt > 0).then(|| RectSample {
        avg: Rgba::rgb((rs / cnt) as u8, (gs / cnt) as u8, (bs / cnt) as u8),
        samples,
    })
}

#[allow(clippy::too_many_arguments)]
fn clamp_label_center(
    b: &SvgBuilder<'_>,
    fonts: &FontSet,
    text: &str,
    raw_x: f64,
    raw_y: f64,
    anchor: &str,
    size: f64,
    canvas_w: f64,
    canvas_h: f64,
    placed: &[Rect],
) -> (f64, f64) {
    let w = fonts.snap_weight(&b.body_family, 600);
    let m = fonts.measure(text, &b.body_family, size, w, 0.0);
    let pad_x = 10.0;
    let pad_y = 6.0;
    let bw = m.width + 2.0 * pad_x;
    let bh = m.height + 2.0 * pad_y;
    let margin = 6.0;

    let min_x = match anchor {
        "middle" => margin + 0.5 * bw,
        "end" => margin + bw,
        _ => margin + pad_x,
    };
    let max_x = match anchor {
        "middle" => (canvas_w - margin - 0.5 * bw).max(min_x),
        "end" => (canvas_w - margin - pad_x).max(min_x),
        _ => (canvas_w - margin - bw + pad_x).max(min_x),
    };
    let x = raw_x.clamp(min_x, max_x);
    let mut y = raw_y.clamp(
        margin + 0.5 * bh,
        (canvas_h - margin - 0.5 * bh).max(margin + 0.5 * bh),
    );

    let box_at = |cx: f64, cy: f64| -> Rect {
        let bx = match anchor {
            "middle" => cx - 0.5 * m.width - pad_x,
            "end" => cx - m.width - pad_x,
            _ => cx - pad_x,
        };
        Rect::new(bx, cy - 0.5 * m.height - pad_y, bw, bh)
    };

    // Nudge vertically if overlapping an already-placed label.
    for _ in 0..8 {
        let cand = box_at(x, y);
        if !placed.iter().any(|p| p.intersects(cand)) {
            break;
        }
        let step = bh + 6.0;
        if y + step + 0.5 * bh <= canvas_h - margin {
            y += step;
        } else if y - step - 0.5 * bh >= margin {
            y -= step;
        } else {
            break;
        }
    }
    (x, y)
}

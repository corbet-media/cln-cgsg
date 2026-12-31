//! Drawing-measured quality checks for `cgsg` and offered `cdsq` entry checks.

use std::collections::BTreeMap;

use cgs::descriptions::EntryView;
use cgs::kit::{Check, Fault, Finding, Made, MadeOutput, Make};
use cgs::noun::{CdsqAnswer, Mark, MarkPosition};
use cgs::reason::{Cause, ReasonCode};
use cgs_colour::{CvdKind, Rgba, contrast, oklab_distance};
use cgs_design::LeftOut;
use cgs_design::number::Numbers;
use resvg::tiny_skia::{IntSize, Pixmap, PixmapPaint, PremultipliedColorU8, Transform};
use usvg::roxmltree::Document;
use usvg::{Node, Tree};

use crate::brief::{ChartBrief, KIND_CHART, KIND_DIAGRAM, KIND_ICON, KIND_MARKUP};
use crate::render::Rect;
use crate::render::diagram::segment_intersects_rect;
use crate::style::{Aspect, CanvasGround, Polarity, ResolvedStyle, ZeroBaseline};
use crate::text::FontSet;
use cgs::noun::cdsq_answer as ans;

/// Minimum legible text size in CSS px at narrowest viewing width (`cdsg/guide.md`: 9 px at 360 px).
pub const MIN_PHONE_TEXT_PX: f64 = 9.0;

pub const CHECKS: [(&str, ReasonCode); 24] = [
    ("g.format", ReasonCode::Format),
    ("g.canvas_bounds", ReasonCode::Dimensions),
    ("g.text_fit", ReasonCode::TextUnreadable),
    ("g.phone_text", ReasonCode::TextUnreadable),
    ("g.contrast", ReasonCode::Contrast),
    ("g.cvd_separation", ReasonCode::Palette),
    ("g.zero_baseline", ReasonCode::OffStyle),
    ("g.diagram_layout", ReasonCode::Defect),
    ("g.polarity", ReasonCode::Palette),
    ("g.canvas_ground", ReasonCode::Palette),
    ("g.canvas_width", ReasonCode::Dimensions),
    ("g.aspect", ReasonCode::Dimensions),
    ("g.stroke_width", ReasonCode::OffStyle),
    ("g.radius", ReasonCode::OffStyle),
    ("g.line_cap", ReasonCode::OffStyle),
    ("g.line_join", ReasonCode::OffStyle),
    ("g.fill_opacity", ReasonCode::OffStyle),
    ("g.tone_language", ReasonCode::Language),
    ("g.tone_contractions", ReasonCode::OffStyle),
    ("g.tone_prefer_words", ReasonCode::OffStyle),
    ("g.tone_aside_marks", ReasonCode::OffStyle),
    ("g.tone_heading_case", ReasonCode::Type),
    ("g.tone_exclamation_marks", ReasonCode::OffStyle),
    ("g.tone_emoji", ReasonCode::OffStyle),
];

/// `cdsq` description checks directly answered by each declared `cgsg` check.
pub fn cdsq_answers(id: &str) -> Vec<CdsqAnswer> {
    match id {
        "g.canvas_bounds" => vec![ans("graphic", "padding", "layout.margin")],
        "g.contrast" => vec![
            ans("graphic", "mark-contrast-min", "colour.contrast"),
            ans("look", "contrast-min", "colour.contrast"),
            ans("look", "whole", "colour.contrast_composited"),
        ],
        "g.cvd_separation" => vec![ans("look", "whole", "colour.colourblind")],
        "g.polarity" => vec![
            ans("graphic", "polarity", "colour.polarity"),
            ans("look", "polarity", "colour.polarity"),
        ],
        "g.canvas_ground" => vec![ans("graphic", "canvas-ground", "colour.ground_mode")],
        "g.canvas_width" => vec![ans("graphic", "canvas-width", "layout.canvas_width")],
        "g.aspect" => vec![ans("graphic", "aspect", "image.aspect")],
        "g.stroke_width" => vec![ans("graphic", "stroke-width", "stroke.width")],
        "g.radius" => vec![ans("graphic", "radius", "shape.corner_radius")],
        "g.line_cap" => vec![ans("graphic", "line-cap", "stroke.line_cap")],
        "g.line_join" => vec![ans("graphic", "line-join", "stroke.line_join")],
        "g.fill_opacity" => vec![ans("graphic", "fill-opacity", "colour.fill_opacity")],
        "g.tone_language" => vec![ans("tone", "language-tag", "text.language_tag")],
        "g.tone_contractions" => vec![ans("tone", "contractions", "text.contractions")],
        "g.tone_prefer_words" => vec![ans("tone", "prefer-words", "text.prefer_words")],
        "g.tone_aside_marks" => vec![ans("tone", "aside-marks", "text.aside_marks")],
        "g.tone_heading_case" => vec![ans("tone", "heading-case", "text.heading_case")],
        "g.tone_exclamation_marks" => {
            vec![ans("tone", "exclamation-marks", "text.exclamation_marks")]
        }
        "g.tone_emoji" => vec![ans("tone", "emoji", "text.emoji")],
        _ => Vec::new(),
    }
}

/// What a check measures against: the order, and its description without the fields that this
/// work left out.
struct Asked<'a> {
    make: &'a Make<'a>,
    entries: BTreeMap<String, EntryView>,
}

impl<'a> std::ops::Deref for Asked<'a> {
    type Target = Make<'a>;

    fn deref(&self) -> &Self::Target {
        self.make
    }
}

struct GCheck(&'static str, ReasonCode, fn(&Made, &Asked<'_>) -> Finding);

/// What the drawing's own checks have against this work, made from these entries.
///
/// The checks of the tone are not among them: they measure the ordered words, and no field that
/// is left out changes those.
#[must_use]
pub fn faults(made: &Made, make: &Make<'_>, entries: &BTreeMap<String, EntryView>) -> Vec<String> {
    let asked = Asked {
        make,
        entries: entries.clone(),
    };
    checks()
        .iter()
        .filter(|check| !check.0.starts_with("g.tone_"))
        .flat_map(|check| match (check.2)(made, &asked) {
            Finding::Faults(faults) => faults.into_iter().map(|fault| fault.note).collect(),
            Finding::Fail { note, .. } => vec![note],
            Finding::Pass | Finding::Unproven { .. } => Vec::new(),
        })
        .collect()
}

impl Check for GCheck {
    fn id(&self) -> &str {
        self.0
    }
    fn code(&self) -> ReasonCode {
        self.1
    }
    fn commit(&self) -> Option<String> {
        option_env!("CGS_BUILD_COMMIT").map(str::to_owned)
    }
    fn run(&self, made: &Made, make: &Make<'_>) -> Finding {
        let entries = LeftOut::noted(made).without(make.entries);
        (self.2)(made, &Asked { make, entries })
    }
}

pub fn all() -> Vec<Box<dyn Check>> {
    checks()
        .into_iter()
        .map(|check| Box::new(check) as Box<dyn Check>)
        .collect()
}

fn checks() -> Vec<GCheck> {
    vec![
        GCheck("g.format", ReasonCode::Format, check_format),
        GCheck(
            "g.canvas_bounds",
            ReasonCode::Dimensions,
            check_canvas_bounds,
        ),
        GCheck("g.text_fit", ReasonCode::TextUnreadable, check_text_fit),
        GCheck("g.phone_text", ReasonCode::TextUnreadable, check_phone_text),
        GCheck("g.contrast", ReasonCode::Contrast, check_contrast),
        GCheck(
            "g.cvd_separation",
            ReasonCode::Palette,
            check_cvd_separation,
        ),
        GCheck("g.zero_baseline", ReasonCode::OffStyle, check_zero_baseline),
        GCheck("g.diagram_layout", ReasonCode::Defect, check_diagram_layout),
        GCheck("g.polarity", ReasonCode::Palette, check_polarity),
        GCheck("g.canvas_ground", ReasonCode::Palette, check_canvas_ground),
        GCheck("g.canvas_width", ReasonCode::Dimensions, check_canvas_width),
        GCheck("g.aspect", ReasonCode::Dimensions, check_aspect),
        GCheck("g.stroke_width", ReasonCode::OffStyle, check_stroke_width),
        GCheck("g.radius", ReasonCode::OffStyle, check_radius),
        GCheck("g.line_cap", ReasonCode::OffStyle, check_line_cap),
        GCheck("g.line_join", ReasonCode::OffStyle, check_line_join),
        GCheck("g.fill_opacity", ReasonCode::OffStyle, check_fill_opacity),
        GCheck("g.tone_language", ReasonCode::Language, check_tone_language),
        GCheck(
            "g.tone_contractions",
            ReasonCode::OffStyle,
            check_tone_contractions,
        ),
        GCheck(
            "g.tone_prefer_words",
            ReasonCode::OffStyle,
            check_tone_prefer_words,
        ),
        GCheck(
            "g.tone_aside_marks",
            ReasonCode::OffStyle,
            check_tone_aside_marks,
        ),
        GCheck(
            "g.tone_heading_case",
            ReasonCode::Type,
            check_tone_heading_case,
        ),
        GCheck(
            "g.tone_exclamation_marks",
            ReasonCode::OffStyle,
            check_tone_exclamation_marks,
        ),
        GCheck("g.tone_emoji", ReasonCode::OffStyle, check_tone_emoji),
    ]
}

fn svg_output(outputs: &[MadeOutput]) -> Result<&MadeOutput, String> {
    outputs
        .iter()
        .find(|o| o.media_type == "image/svg+xml")
        .ok_or_else(|| "missing image/svg+xml master output".to_owned())
}

fn png_output(outputs: &[MadeOutput]) -> Result<&MadeOutput, String> {
    outputs
        .iter()
        .find(|o| o.media_type == "image/png")
        .ok_or_else(|| "missing image/png output".to_owned())
}

fn parse_svg(svg_bytes: &[u8], make: &Asked<'_>) -> Result<Tree, String> {
    let fonts = FontSet::load(make.design, make.inputs).map_err(|r| r.reason)?;
    fonts.parse_svg_tree(svg_bytes)
}

fn resolved_style(make: &Asked<'_>) -> ResolvedStyle {
    let (kind, rough) = (&make.order.kind, make.order.rough);
    let mut style = ResolvedStyle::resolve(
        kind,
        rough,
        &make.entries,
        make.person_words,
        make.design.usual(),
    )
    .unwrap_or_else(|_| ResolvedStyle::neutral(kind, rough));
    // A check reads numbers back as the graphic writes them.
    if let Ok(uses) = cgs::descriptions::Uses::from_toml(crate::generator::USES_TOML) {
        let language = make.order.language.as_deref();
        let (tone, _, _) = ResolvedStyle::resolve_tone_entry(&make.entries, language, &uses);
        style.take_language(language, &tone);
    }
    style
}

fn check_format(made: &Made, make: &Asked<'_>) -> Finding {
    let mut faults = Vec::new();
    match svg_output(&made.outputs) {
        Err(msg) => faults.push(Fault::new(msg, "emit an SVG master output")),
        Ok(svg) => {
            if let Err(err) = parse_svg(&svg.bytes, make) {
                faults.push(Fault::new(err, "emit valid UTF-8 SVG using loaded fonts"));
            }
        }
    }
    match png_output(&made.outputs) {
        Err(msg) => faults.push(Fault::new(msg, "convert the SVG master via cgs-convert")),
        Ok(png) => match Pixmap::decode_png(&png.bytes) {
            Err(e) => faults.push(Fault::new(
                format!("PNG does not decode: {e}"),
                "convert valid PNG via cgs-convert",
            )),
            Ok(pix) => {
                if let Some(px) = png.pixels
                    && (px.width != pix.width() || px.height != pix.height())
                {
                    faults.push(Fault::new(
                        format!(
                            "PNG pixels ({}x{}) do not match stated {}x{}",
                            pix.width(),
                            pix.height(),
                            px.width,
                            px.height
                        ),
                        "match Output.pixels to decoded PNG dimensions",
                    ));
                }
            }
        },
    }
    Finding::from_faults(faults)
}

fn collect_drawn_boxes(node: &Node, out: &mut Vec<(String, Rect)>) {
    let id = node.id();
    if id == "cgsg-canvas-bg" || id == "cgsg-canvas-pattern" {
        return;
    }
    match node {
        Node::Group(g) => {
            for child in g.children() {
                collect_drawn_boxes(child, out);
            }
        }
        Node::Path(p) => {
            if let Some(bb) = p.abs_stroke_bounding_box() {
                out.push((
                    p.id().to_owned(),
                    Rect::new(
                        f64::from(bb.x()),
                        f64::from(bb.y()),
                        f64::from(bb.width()),
                        f64::from(bb.height()),
                    ),
                ));
            }
        }
        Node::Image(im) => {
            let bb = im.abs_bounding_box();
            out.push((
                im.id().to_owned(),
                Rect::new(
                    f64::from(bb.x()),
                    f64::from(bb.y()),
                    f64::from(bb.width()),
                    f64::from(bb.height()),
                ),
            ));
        }
        Node::Text(t) => {
            if t.id().starts_with("cgsg-halo") {
                return;
            }
            let bb = t.abs_bounding_box();
            out.push((
                t.id().to_owned(),
                Rect::new(
                    f64::from(bb.x()),
                    f64::from(bb.y()),
                    f64::from(bb.width()),
                    f64::from(bb.height()),
                ),
            ));
        }
    }
}

fn check_canvas_bounds(made: &Made, make: &Asked<'_>) -> Finding {
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output to measure bounds");
    };
    let Ok(tree) = parse_svg(&svg.bytes, make) else {
        return Finding::fail("cannot parse SVG to measure bounds");
    };
    let cw = f64::from(tree.size().width());
    let ch = f64::from(tree.size().height());
    let style = resolved_style(make);
    let pad = if style.padding_explicit {
        style.padding
    } else if make.order.kind == KIND_MARKUP {
        0.0
    } else if make.order.kind == KIND_ICON {
        cw / 24.0
    } else {
        style.padding
    };

    let mut boxes = Vec::new();
    for child in tree.root().children() {
        collect_drawn_boxes(child, &mut boxes);
    }

    let mut faults = Vec::new();
    let tol = 0.75;
    let pad_tol = 1.25;
    for (id, r) in &boxes {
        if r.x < -tol || r.y < -tol || r.right() > cw + tol || r.bottom() > ch + tol {
            faults.push(
                Fault::new(
                    format!(
                        "element {id:?} ({:.1},{:.1}..{:.1},{:.1}) lies outside canvas {cw:.1}x{ch:.1}",
                        r.x,
                        r.y,
                        r.right(),
                        r.bottom()
                    ),
                    "keep all drawn geometry inside the canvas viewBox",
                )
                .with_place(id.clone()),
            );
        } else if pad > 0.0
            && (make.order.kind != KIND_MARKUP || !id.contains("picture"))
            && (r.x < pad - pad_tol
                || r.y < pad - pad_tol
                || r.right() > cw - pad + pad_tol
                || r.bottom() > ch - pad + pad_tol)
        {
            faults.push(
                Fault::new(
                    format!(
                        "element {id:?} ({:.1},{:.1}..{:.1},{:.1}) intrudes into padding {pad:.1} on {cw:.1}x{ch:.1}",
                        r.x,
                        r.y,
                        r.right(),
                        r.bottom()
                    ),
                    format!("keep content at least {pad:.1} px inside canvas edges"),
                )
                .with_place(id.clone())
                .with_cause(Cause::Ours),
            );
        }
    }
    Finding::from_faults(faults)
}

#[derive(Clone, Debug)]
struct TextNodeInfo {
    group_id: String,
    text: String,
    rect: Rect,
    font_size: f64,
    is_stroke_only: bool,
}

fn collect_texts(node: &Node, group_id: &str, out: &mut Vec<TextNodeInfo>) {
    let cur_group = if node.id().is_empty() {
        group_id
    } else {
        node.id()
    };
    match node {
        Node::Group(g) => {
            for child in g.children() {
                collect_texts(child, cur_group, out);
            }
        }
        Node::Text(t) => {
            if cur_group.starts_with("cgsg-halo") {
                return;
            }
            // What the reader sees is the ink. The line box of a font is 1.36 times its size, so
            // two lines at an ordinary line height of 1.25 share some of it and never touch.
            let ink = t.flattened();
            let bb = ink
                .abs_bounding_box()
                .unwrap_or_else(|| t.abs_bounding_box());
            let text: String = t.chunks().iter().map(|c| c.text()).collect();
            let mut max_fs = 0.0_f64;
            let mut has_fill = false;
            for ch in t.chunks() {
                for sp in ch.spans() {
                    max_fs = max_fs.max(f64::from(sp.font_size().get()));
                    if sp.fill().is_some() {
                        has_fill = true;
                    }
                }
            }
            out.push(TextNodeInfo {
                group_id: cur_group.to_owned(),
                text,
                rect: Rect::new(
                    f64::from(bb.x()),
                    f64::from(bb.y()),
                    f64::from(bb.width()),
                    f64::from(bb.height()),
                ),
                font_size: max_fs,
                is_stroke_only: !has_fill,
            });
        }
        _ => {}
    }
}

fn check_text_fit(made: &Made, make: &Asked<'_>) -> Finding {
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output to measure text");
    };
    let Ok(tree) = parse_svg(&svg.bytes, make) else {
        return Finding::fail("cannot parse SVG to inspect text");
    };
    let cw = f64::from(tree.size().width());
    let ch = f64::from(tree.size().height());
    let mut texts = Vec::new();
    for child in tree.root().children() {
        collect_texts(child, "", &mut texts);
    }
    let filled_texts: Vec<&TextNodeInfo> = texts.iter().filter(|t| !t.is_stroke_only).collect();

    let mut faults = Vec::new();
    for t in &filled_texts {
        if t.rect.x < -0.5
            || t.rect.y < -0.5
            || t.rect.right() > cw + 0.5
            || t.rect.bottom() > ch + 0.5
        {
            faults.push(
                Fault::new(
                    format!(
                        "text {:?} ({:.1},{:.1}..{:.1},{:.1}) is cut by canvas {cw:.1}x{ch:.1}",
                        t.text,
                        t.rect.x,
                        t.rect.y,
                        t.rect.right(),
                        t.rect.bottom()
                    ),
                    "wrap or reposition text inside canvas bounds",
                )
                .with_place(t.group_id.clone()),
            );
        }
    }
    for i in 0..filled_texts.len() {
        for j in i + 1..filled_texts.len() {
            let a = filled_texts[i];
            let b = filled_texts[j];
            let ox = a.rect.right().min(b.rect.right()) - a.rect.x.max(b.rect.x);
            let oy = a.rect.bottom().min(b.rect.bottom()) - a.rect.y.max(b.rect.y);
            if ox > 1.5 && oy > 1.5 {
                faults.push(
                    Fault::new(
                        format!(
                            "texts {:?} and {:?} overlap by {:.1}x{:.1} px",
                            a.text, b.text, ox, oy
                        ),
                        "increase spacing, wrap, or offset one label",
                    )
                    .with_place(a.group_id.clone()),
                );
            }
        }
    }

    // For diagrams, verify text inside node boxes is not cut by its SVG node box.
    if make.order.kind == KIND_DIAGRAM {
        let (svg_nodes, _) = extract_diagram_svg_geometry(&tree);
        for t in &filled_texts {
            if let Some(node_gid) = t.group_id.strip_prefix("mark-node-")
                && let Some((_, nr)) = svg_nodes.iter().find(|(id, _)| id == node_gid)
                && (t.rect.x < nr.x - 0.5
                    || t.rect.right() > nr.right() + 0.5
                    || t.rect.y < nr.y - 0.5
                    || t.rect.bottom() > nr.bottom() + 0.5)
            {
                faults.push(
                    Fault::new(
                        format!("node {node_gid:?} label {:?} overflows its box", t.text),
                        "enlarge node box or wrap label text",
                    )
                    .with_place(t.group_id.clone()),
                );
            }
        }
    }

    Finding::from_faults(faults)
}

fn check_phone_text(made: &Made, make: &Asked<'_>) -> Finding {
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output to check phone text size");
    };
    let Ok(tree) = parse_svg(&svg.bytes, make) else {
        return Finding::fail("cannot parse SVG to check phone text size");
    };
    let cw = f64::from(tree.size().width()).max(1.0);
    let mut texts = Vec::new();
    for child in tree.root().children() {
        collect_texts(child, "", &mut texts);
    }
    let filled: Vec<&TextNodeInfo> = texts.iter().filter(|t| !t.is_stroke_only).collect();
    if filled.is_empty() {
        return Finding::Pass;
    }

    let smallest_px = filled
        .iter()
        .map(|t| t.font_size)
        .fold(f64::INFINITY, f64::min);
    let readable_from_px = ((MIN_PHONE_TEXT_PX * cw) / smallest_px.max(0.1)).ceil() as u32;

    let Some(target_w) = make
        .order
        .brief
        .get("narrowestWidth")
        .and_then(serde_json::Value::as_f64)
    else {
        return Finding::unproven(format!(
            "no narrowestWidth ordered; readable from {readable_from_px} px width (smallest text {smallest_px:.1} px in {cw:.0} px SVG)"
        ));
    };

    let scale = (target_w / cw).min(1.0);
    let mut faults = Vec::new();
    for t in filled {
        let shown_px = t.font_size * scale;
        if shown_px + 0.05 < MIN_PHONE_TEXT_PX {
            let min_svg_px = (MIN_PHONE_TEXT_PX / scale).ceil();
            let (note, fix) = if t.font_size + 0.05 < MIN_PHONE_TEXT_PX {
                (
                    format!(
                        "text {:?} ({:.1} px in {:.0} px SVG) shrinks to {:.1} px at {:.0} px width and is already below {MIN_PHONE_TEXT_PX:.1} px even at 1x",
                        t.text, t.font_size, cw, shown_px, target_w
                    ),
                    format!("raise font-size to at least {min_svg_px:.0} px"),
                )
            } else {
                let serve_w = ((MIN_PHONE_TEXT_PX * cw) / t.font_size.max(0.1)).ceil() as u32;
                (
                    format!(
                        "text {:?} ({:.1} px in {:.0} px SVG) shrinks to {:.1} px at {:.0} px width (< {MIN_PHONE_TEXT_PX:.1} px; readable from {serve_w} px width)",
                        t.text, t.font_size, cw, shown_px, target_w
                    ),
                    format!(
                        "raise font-size to at least {min_svg_px:.0} px or order narrowestWidth >= {serve_w}"
                    ),
                )
            };
            faults.push(Fault::new(note, fix).with_place(t.group_id.clone()));
        }
    }
    Finding::from_faults(faults)
}

fn demultiply(px: PremultipliedColorU8) -> Rgba {
    let c = px.demultiply();
    Rgba {
        r: c.red(),
        g: c.green(),
        b: c.blue(),
        a: c.alpha(),
    }
}

fn node_has_text(node: &Node) -> bool {
    match node {
        Node::Text(_) => true,
        Node::Group(g) => g.children().iter().any(node_has_text),
        _ => false,
    }
}

fn node_has_non_text(node: &Node) -> bool {
    match node {
        Node::Path(_) | Node::Image(_) => true,
        Node::Group(g) => g.children().iter().any(node_has_non_text),
        Node::Text(_) => false,
    }
}

/// Measures contrast of every mark and label against the actual rendered pixels beneath it after alpha compositing.
fn check_contrast(made: &Made, make: &Asked<'_>) -> Finding {
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output to measure contrast");
    };
    let Ok(tree) = parse_svg(&svg.bytes, make) else {
        return Finding::fail("cannot parse SVG to measure contrast");
    };
    let w = tree.size().width().round().max(1.0) as u32;
    let h = tree.size().height().round().max(1.0) as u32;
    let Some(mut bg_pixmap) = Pixmap::new(w, h) else {
        return Finding::unproven("canvas too large for pixel contrast check");
    };

    let style = resolved_style(make);
    let mut faults = Vec::new();
    let mut any_unproven_transparent = false;

    let mut shape_bg = bg_pixmap.clone();
    for child in tree.root().children() {
        check_contrast_node(
            child,
            "",
            &mut bg_pixmap,
            &mut shape_bg,
            &style,
            &mut any_unproven_transparent,
            &mut faults,
            false,
        );
    }

    if !faults.is_empty() {
        return Finding::Faults(faults);
    }
    if any_unproven_transparent && style.canvas_ground == CanvasGround::Transparent {
        return Finding::unproven(
            "canvas-ground is transparent without an opaque backing under marks; host surface contrast cannot be measured",
        );
    }
    Finding::Pass
}

fn is_structural_or_surface_id(id: &str) -> bool {
    id == "cgsg-canvas-bg"
        || id == "cgsg-canvas-pattern"
        || id == "mark-picture"
        || id == "mark-card"
        || id.starts_with("cgsg-chart-grid")
        || id.starts_with("cgsg-group-bg")
        || id.starts_with("cgsg-surface")
        || id.starts_with("cgsg-backing")
        || id.starts_with("cgsg-halo")
        || id.starts_with("cgsg-elev")
}

fn node_is_structural(node: &Node) -> bool {
    let nid = node.id();
    if is_structural_or_surface_id(nid) {
        return true;
    }
    if nid.is_empty()
        && let Node::Group(g) = node
    {
        return !g.children().is_empty() && g.children().iter().all(node_is_structural);
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn check_contrast_node(
    node: &Node,
    parent_mark: &str,
    bg_pixmap: &mut Pixmap,
    shape_bg: &mut Pixmap,
    style: &ResolvedStyle,
    any_unproven_transparent: &mut bool,
    faults: &mut Vec<Fault>,
    in_mark_group: bool,
) {
    let nid = node.id();
    let is_named_mark = !nid.is_empty() && !nid.starts_with("cgsg-");
    let mark_id = if is_named_mark { nid } else { parent_mark };
    if let Node::Group(g) = node
        && !nid.starts_with("cgsg-elev")
        && !nid.starts_with("cgsg-halo")
        && nid != "mark-picture"
        && nid != "mark-card"
        && g.opacity().get() >= 0.999
        && g.filters().is_empty()
        && g.clip_path().is_none()
        && g.mask().is_none()
    {
        // Snapshot the background before drawing sibling non-text primitives of the same mark,
        // so e.g. a line-chart dot touching its own line or a callout circle touching its stem
        // is measured against the real backdrop underneath rather than itself.
        let mut group_shape_bg = if !in_mark_group {
            bg_pixmap.clone()
        } else {
            shape_bg.clone()
        };
        for child in g.children() {
            check_contrast_node(
                child,
                mark_id,
                bg_pixmap,
                &mut group_shape_bg,
                style,
                any_unproven_transparent,
                faults,
                true,
            );
        }
        return;
    }

    let w = bg_pixmap.width();
    let h = bg_pixmap.height();
    let Some(bbox) = node.abs_layer_bounding_box() else {
        return;
    };
    let bx_i = bbox.x().floor() as i32;
    let by_i = bbox.y().floor() as i32;
    if bx_i >= w as i32
        || by_i >= h as i32
        || bbox.right().ceil() <= 0.0
        || bbox.bottom().ceil() <= 0.0
    {
        return;
    }
    let bx = bx_i.max(0);
    let by = by_i.max(0);
    let bw = ((bbox.right().ceil() as i32) - bx).clamp(1, w as i32 - bx) as u32;
    let bh = ((bbox.bottom().ceil() as i32) - by).clamp(1, h as i32 - by) as u32;
    if IntSize::from_wh(bw, bh).is_none() {
        return;
    }

    let mut fg_pixmap = Pixmap::new(bw, bh).unwrap();
    let tr = Transform::from_translate(bbox.x() - bx as f32, bbox.y() - by as f32);
    resvg::render_node(node, tr, &mut fg_pixmap.as_mut());

    let skip_measure = node_is_structural(node);
    if !skip_measure {
        let max_alpha = fg_pixmap
            .pixels()
            .iter()
            .map(|p| p.alpha())
            .max()
            .unwrap_or(0);
        if max_alpha >= 1 {
            let threshold = ((f64::from(max_alpha) * 0.85).round() as u8).max(1);
            let mut ratios = Vec::new();
            let mut saw_transparent_bg = false;

            let is_text = node_has_text(node);
            let backdrop = if is_text {
                bg_pixmap.pixels()
            } else {
                shape_bg.pixels()
            };
            let fg_pixels = fg_pixmap.pixels();
            for ly in 0..bh as usize {
                let gy = by as usize + ly;
                if gy >= h as usize {
                    continue;
                }
                for lx in 0..bw as usize {
                    let gx = bx as usize + lx;
                    if gx >= w as usize {
                        continue;
                    }
                    let fp = fg_pixels[ly * bw as usize + lx];
                    if fp.alpha() < threshold {
                        continue;
                    }
                    let bp = backdrop[gy * w as usize + gx];
                    if bp.alpha() < 255 {
                        saw_transparent_bg = true;
                        continue;
                    }
                    let mut fg_rgba = demultiply(fp);
                    fg_rgba.a = max_alpha;
                    let bg_rgba = demultiply(bp);
                    ratios.push(contrast(fg_rgba, bg_rgba));
                }
            }

            if saw_transparent_bg {
                *any_unproven_transparent = true;
            }
            if !ratios.is_empty() {
                ratios.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let idx = (ratios.len() / 10).min(ratios.len() - 1);
                let measured = ratios[idx];
                let min_req = if is_text && !node_has_non_text(node) {
                    style.contrast_min
                } else if is_text {
                    style.mark_contrast_min.min(style.contrast_min)
                } else {
                    style.mark_contrast_min
                };
                if measured + 0.05 < min_req {
                    faults.push(
                        Fault::new(
                            format!(
                                "mark {mark_id:?} has rendered contrast {measured:.2}:1 against pixels underneath (< {min_req:.2}:1)"
                            ),
                            "adjust mark/text colour or add an opaque pill/box label-backing",
                        )
                        .with_place(mark_id.to_owned()),
                    );
                }
            }
        }
    }

    bg_pixmap.draw_pixmap(
        bx,
        by,
        fg_pixmap.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    if skip_measure {
        shape_bg.draw_pixmap(
            bx,
            by,
            fg_pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
}

fn check_cvd_separation(made: &Made, make: &Asked<'_>) -> Finding {
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output to measure category colours");
    };
    let Ok(xml) = std::str::from_utf8(&svg.bytes) else {
        return Finding::fail("SVG not UTF-8");
    };
    let Ok(tree) = parse_svg(&svg.bytes, make) else {
        return Finding::fail("cannot parse SVG to inspect category colours");
    };
    let doc = Document::parse(xml).ok();

    let style = resolved_style(make);
    let series = extract_svg_series_colours(&tree, doc.as_ref(), make.order.kind.as_str(), &style);
    if series.len() < 2 {
        return Finding::Pass;
    }
    let mut faults = Vec::new();
    for i in 0..series.len() {
        for j in i + 1..series.len() {
            let sa = &series[i];
            let sb = &series[j];
            if sa.name == sb.name {
                continue;
            }
            let diff_dash =
                !sa.dashes.is_empty() && !sb.dashes.is_empty() && sa.dashes != sb.dashes;
            let diff_pat =
                (!sa.patterns.is_empty() || !sb.patterns.is_empty()) && sa.patterns != sb.patterns;
            let diff_marker = !sa.marker_shapes.is_empty()
                && !sb.marker_shapes.is_empty()
                && sa.marker_shapes != sb.marker_shapes;
            let has_enc = (sa.has_direct_label && sb.has_direct_label)
                || diff_dash
                || diff_pat
                || diff_marker;
            if has_enc || (sa.colour.hex() == sb.colour.hex() && make.order.kind != KIND_CHART) {
                continue;
            }
            let min_de = 0.06;
            for cvd in CvdKind::ALL_CVD {
                let de = oklab_distance(sa.colour, sb.colour, cvd);
                if de < min_de {
                    faults.push(
                        Fault::new(
                            format!(
                                "categories {:?} ({}) and {:?} ({}) collapse under {} (OKLab dE {de:.3} < {min_de:.3})",
                                sa.name,
                                sa.colour.hex(),
                                sb.name,
                                sb.colour.hex(),
                                cvd.name()
                            ),
                            "choose colours separated in lightness/hue or add distinct pattern/marker/label encoding",
                        )
                        .with_place(format!("{} vs {}", sa.name, sb.name)),
                    );
                    break;
                }
            }
        }
    }
    Finding::from_faults(faults)
}

fn parse_svg_pattern_swatches(doc: Option<&Document<'_>>) -> BTreeMap<String, Rgba> {
    let mut map = BTreeMap::new();
    let Some(doc) = doc else {
        return map;
    };
    for node in doc.descendants() {
        if node.has_tag_name("pattern")
            && let Some(pid) = node.attribute("id")
        {
            let mut swatch = None;
            for child in node.descendants() {
                for attr in ["fill", "stroke"] {
                    if let Some(raw) = child.attribute(attr)
                        && let Ok(c) = Rgba::parse(raw)
                        && c.a > 0
                    {
                        swatch = Some(c);
                    }
                }
            }
            if let Some(c) = swatch {
                map.insert(pid.to_owned(), c);
            }
        }
    }
    map
}

struct SeriesPaintInfo {
    name: String,
    colour: Rgba,
    has_direct_label: bool,
    dashes: std::collections::BTreeSet<String>,
    patterns: std::collections::BTreeSet<String>,
    marker_shapes: std::collections::BTreeSet<String>,
}

fn extract_svg_series_colours(
    tree: &Tree,
    doc: Option<&Document<'_>>,
    kind: &str,
    style: &ResolvedStyle,
) -> Vec<SeriesPaintInfo> {
    let mut out = Vec::new();
    let pat_swatches = parse_svg_pattern_swatches(doc);
    let numbers = style.numbers().0;
    let collect_group_paint = |g: &usvg::Group, doc_ref: Option<&Document<'_>>| {
        let mut colours: Vec<Rgba> = Vec::new();
        let mut push_col = |c: Rgba| {
            if !colours.iter().any(|existing| existing.hex() == c.hex()) {
                colours.push(c);
            }
        };
        let mut has_direct_label = false;
        let mut dashes = std::collections::BTreeSet::new();
        let mut patterns = std::collections::BTreeSet::new();
        let mut marker_shapes = std::collections::BTreeSet::new();
        for child in g.children() {
            if let Node::Path(p) = child {
                if p.id().starts_with("cgsg-") {
                    continue;
                }
                let mut had_fill_paint = false;
                if let Some(fill) = p.fill() {
                    match fill.paint() {
                        usvg::Paint::Color(c) => {
                            had_fill_paint = true;
                            push_col(Rgba {
                                r: c.red,
                                g: c.green,
                                b: c.blue,
                                a: fill.opacity().to_u8(),
                            });
                        }
                        usvg::Paint::Pattern(pat) => {
                            had_fill_paint = true;
                            patterns.insert(pat.id().to_owned());
                            if let Some(&c) = pat_swatches.get(pat.id()) {
                                push_col(c);
                            }
                        }
                        usvg::Paint::LinearGradient(lg) => {
                            had_fill_paint = true;
                            if let Some(stop) = lg.stops().first() {
                                let c = stop.color();
                                push_col(Rgba::rgb(c.red, c.green, c.blue));
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(st) = p.stroke() {
                    if let Some(da) = st.dasharray() {
                        let key = da
                            .iter()
                            .map(|v| format!("{v:.2}"))
                            .collect::<Vec<_>>()
                            .join(",");
                        dashes.insert(key);
                    } else {
                        dashes.insert("solid".to_owned());
                    }
                    if !had_fill_paint && let usvg::Paint::Color(c) = st.paint() {
                        push_col(Rgba {
                            r: c.red,
                            g: c.green,
                            b: c.blue,
                            a: st.opacity().to_u8(),
                        });
                    }
                }
            }
        }
        if let Some(doc) = doc_ref
            && let Some(xml_g) = doc
                .descendants()
                .find(|n| n.attribute("id") == Some(g.id()))
        {
            for d in xml_g.descendants() {
                let tag = d.tag_name().name();
                if d.attribute("id").is_some_and(|i| i.starts_with("cgsg-")) {
                    continue;
                }
                if d.attribute("data-series-label").is_some()
                    && d.descendants()
                        .any(|t| t.is_text() && !t.text().unwrap_or("").trim().is_empty())
                {
                    has_direct_label = true;
                }
                if matches!(tag, "circle" | "rect" | "polygon" | "line" | "path") {
                    let shape_key = if tag == "polygon" {
                        let npts = d
                            .attribute("points")
                            .map(|pts| pts.split_whitespace().count())
                            .unwrap_or(0);
                        format!("{tag}{npts}")
                    } else {
                        tag.to_owned()
                    };
                    marker_shapes.insert(shape_key);
                }
                if let Some(pat_ref) = d.attribute("fill").and_then(|f| {
                    f.strip_prefix("url(#")
                        .and_then(|rest| rest.strip_suffix(')'))
                }) {
                    patterns.insert(pat_ref.to_owned());
                    if let Some(&c) = pat_swatches.get(pat_ref) {
                        push_col(c);
                    }
                }
            }
        }
        (colours, has_direct_label, dashes, patterns, marker_shapes)
    };

    let mut top_groups = Vec::new();
    collect_mark_groups(tree.root(), &mut top_groups);

    if kind == KIND_CHART {
        let mut series_groups = Vec::new();
        for &g in &top_groups {
            if g.id().starts_with("mark-series-") {
                let (cols, direct_lbl, dashes, patterns, marker_shapes) =
                    collect_group_paint(g, doc);
                series_groups.push((
                    g.id().to_owned(),
                    cols,
                    direct_lbl,
                    dashes,
                    patterns,
                    marker_shapes,
                ));
            }
        }
        if !series_groups.is_empty() {
            // Multiple series -> check series primary colours against each other;
            // single series with >= 2 distinct bar/highlight colours -> check each distinct colour against the others.
            let single_multi_col = series_groups.len() == 1 && series_groups[0].1.len() >= 2;
            for (gid, cols, direct_lbl, dashes, patterns, marker_shapes) in series_groups {
                if single_multi_col {
                    for c in cols {
                        out.push(SeriesPaintInfo {
                            name: format!("{gid}:{}", c.hex()),
                            colour: c,
                            has_direct_label: direct_lbl,
                            dashes: dashes.clone(),
                            patterns: patterns.clone(),
                            marker_shapes: marker_shapes.clone(),
                        });
                    }
                } else if let Some(&c) = cols.first() {
                    out.push(SeriesPaintInfo {
                        name: gid,
                        colour: c,
                        has_direct_label: direct_lbl,
                        dashes,
                        patterns,
                        marker_shapes,
                    });
                }
            }
            return out;
        }
    }

    // For icon / diagram / markup, inspect distinct non-neutral mark colours in the SVG.
    let neutral_hexes = [
        style.ink.hex(),
        style.ink_muted.hex(),
        style.border.hex(),
        style.surface.hex(),
        style.surface_alt.hex(),
        style.ground.hex(),
        "#111111".to_owned(),
        "#ffffff".to_owned(),
    ];
    for g in top_groups {
        if g.id().starts_with("mark-")
            && !matches!(
                g.id(),
                "mark-title"
                    | "mark-subtitle"
                    | "mark-takeaway"
                    | "mark-kicker"
                    | "mark-source"
                    | "mark-plot"
                    | "mark-card"
                    | "mark-picture"
                    | "mark-legend"
            )
            && !g.id().starts_with("mark-group-")
            && !g.id().starts_with("mark-edge-")
        {
            let (cols, mut direct_lbl, dashes, patterns, marker_shapes) =
                collect_group_paint(g, doc);
            if !direct_lbl {
                direct_lbl = g.children().iter().any(|ch| {
                    if let Node::Text(t) = ch {
                        let txt: String = t.chunks().iter().map(|c| c.text()).collect();
                        let trimmed = txt.trim();
                        !trimmed.is_empty() && parse_compact_number(trimmed, &numbers).is_none()
                    } else {
                        false
                    }
                });
            }
            if let Some(c) = cols.into_iter().find(|c| !neutral_hexes.contains(&c.hex())) {
                out.push(SeriesPaintInfo {
                    name: g.id().to_owned(),
                    colour: c,
                    has_direct_label: direct_lbl,
                    dashes,
                    patterns,
                    marker_shapes,
                });
            }
        }
    }
    out
}

/// The value of a number as the graphic writes it, shortened or not.
fn parse_compact_number(raw: &str, numbers: &Numbers) -> Option<f64> {
    let s = raw.trim();
    if let Some(v) = s.strip_suffix('k').or_else(|| s.strip_suffix('K')) {
        return numbers.read(v).map(|n| n * 1_000.0);
    }
    if let Some(v) = s.strip_suffix('M') {
        return numbers.read(v).map(|n| n * 1_000_000.0);
    }
    if let Some(v) = s.strip_suffix('B') {
        return numbers.read(v).map(|n| n * 1_000_000_000.0);
    }
    numbers.read(s)
}

/// On a bare value axis no number says where the bars begin, so the bars themselves are measured:
/// only where they begin at zero is each one as long as its value.
fn check_bars_begin_at_zero(marks: &[Mark], brief: &ChartBrief) -> Finding {
    let bars: Vec<&[i64]> = marks
        .iter()
        .filter(|mark| mark.id.starts_with("bar."))
        .filter_map(|mark| match &mark.position {
            MarkPosition::Coords(rect) if rect.len() == 4 => Some(rect.as_slice()),
            _ => None,
        })
        .collect();
    // The bars are drawn series by series, point by point: the order of the brief.
    let values: Vec<f64> = brief.values().collect();
    if bars.len() != values.len() || bars.len() < 2 {
        return Finding::unproven("too few bars to compare their lengths with their values");
    }
    // Upright bars all stand on one line; lying ones are stacked above each other.
    let feet: Vec<i64> = bars
        .iter()
        .zip(&values)
        // A bar of zero hangs from the line, only so that it is seen.
        .filter(|(_, value)| **value != 0.0)
        .map(|(rect, value)| {
            if *value < 0.0 {
                rect[1]
            } else {
                rect[1] + rect[3]
            }
        })
        .collect();
    let upright = feet.iter().all(|foot| foot.abs_diff(feet[0]) <= 1);
    let lengths: Vec<f64> = bars
        .iter()
        .map(|rect| (if upright { rect[3] } else { rect[2] }) as f64)
        .collect();
    let Some((longest, largest)) = lengths
        .iter()
        .zip(&values)
        .map(|(length, value)| (*length, value.abs()))
        .filter(|(_, value)| *value > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1))
    else {
        return Finding::Pass;
    };
    for (length, value) in lengths.iter().zip(&values) {
        // Marks are whole pixels, and the smallest bar is two pixels long so that it is seen.
        let expected = (value.abs() / largest * longest).max(2.0);
        if (length - expected).abs() > 2.0 {
            return Finding::Faults(vec![Fault::new(
                format!(
                    "the bar of {value} is {length:.0} px long and would be {expected:.0} px if the bars began at zero"
                ),
                "let the bars of a chart without axis numbers begin at zero",
            )]);
        }
    }
    Finding::Pass
}

fn check_zero_baseline(made: &Made, make: &Asked<'_>) -> Finding {
    if make.order.kind != KIND_CHART {
        return Finding::Pass;
    }
    if let Ok(brief) = ChartBrief::from_map(&make.order.brief)
        && brief.bare_value_axis()
    {
        return check_bars_begin_at_zero(&made.marks, &brief);
    }
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output to measure baseline");
    };
    let Ok(xml) = std::str::from_utf8(&svg.bytes) else {
        return Finding::fail("SVG not UTF-8");
    };
    let Ok(doc) = Document::parse(xml) else {
        return Finding::fail("invalid SVG XML");
    };
    let Some(plot) = doc
        .descendants()
        .find(|n| n.attribute("id") == Some("mark-plot"))
    else {
        return Finding::unproven("SVG lacks mark-plot axis ticks");
    };
    let numbers = resolved_style(make).numbers().0;
    let mut y_vals = Vec::new();
    for t in plot
        .descendants()
        .filter(|n| n.has_tag_name("text") && n.attribute("data-value-tick") == Some("1"))
    {
        let text: String = t.children().filter_map(|c| c.text()).collect();
        if let Some(v) = parse_compact_number(&text, &numbers) {
            y_vals.push(v);
        }
    }
    if y_vals.is_empty() {
        for t in plot
            .descendants()
            .filter(|n| n.has_tag_name("text") && n.attribute("text-anchor") == Some("end"))
        {
            let text: String = t.children().filter_map(|c| c.text()).collect();
            if let Some(v) = parse_compact_number(&text, &numbers) {
                y_vals.push(v);
            }
        }
    }
    if y_vals.is_empty() {
        return Finding::unproven("no numeric Y-axis ticks rendered inside mark-plot");
    }
    let y_lo = y_vals.iter().copied().fold(f64::INFINITY, f64::min);
    let y_hi = y_vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);

    let chart_kind = make
        .order
        .brief
        .get("chart")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let style = resolved_style(make);
    let must_include_zero = match style.zero_baseline {
        ZeroBaseline::Always => true,
        ZeroBaseline::AlwaysForLength => {
            chart_kind == "bar" || chart_kind == "area" || matches!(chart_kind, "Bar" | "Area")
        }
        ZeroBaseline::DataRange => false,
    };
    if must_include_zero && !(y_lo <= 0.0 && y_hi >= 0.0) {
        return Finding::Faults(vec![Fault::new(
            format!("rendered Y-axis ticks [{y_lo}, {y_hi}] omit zero baseline"),
            "set y-axis domain to include 0",
        )]);
    }
    Finding::Pass
}

fn flatten_svg_path(path: &usvg::Path) -> Vec<[f64; 2]> {
    let mut pts = Vec::new();
    let mut cur = [0.0_f64, 0.0_f64];
    for seg in path.data().segments() {
        match seg {
            usvg::tiny_skia_path::PathSegment::MoveTo(p) => {
                cur = [f64::from(p.x), f64::from(p.y)];
                pts.push(cur);
            }
            usvg::tiny_skia_path::PathSegment::LineTo(p) => {
                cur = [f64::from(p.x), f64::from(p.y)];
                pts.push(cur);
            }
            usvg::tiny_skia_path::PathSegment::QuadTo(p1, p2) => {
                let c = [f64::from(p1.x), f64::from(p1.y)];
                let e = [f64::from(p2.x), f64::from(p2.y)];
                for step in 1..=6 {
                    let t = f64::from(step) / 6.0;
                    let mt = 1.0 - t;
                    pts.push([
                        mt * mt * cur[0] + 2.0 * mt * t * c[0] + t * t * e[0],
                        mt * mt * cur[1] + 2.0 * mt * t * c[1] + t * t * e[1],
                    ]);
                }
                cur = e;
            }
            usvg::tiny_skia_path::PathSegment::CubicTo(p1, p2, p3) => {
                let c1 = [f64::from(p1.x), f64::from(p1.y)];
                let c2 = [f64::from(p2.x), f64::from(p2.y)];
                let e = [f64::from(p3.x), f64::from(p3.y)];
                for step in 1..=6 {
                    let t = f64::from(step) / 6.0;
                    let mt = 1.0 - t;
                    pts.push([
                        mt * mt * mt * cur[0]
                            + 3.0 * mt * mt * t * c1[0]
                            + 3.0 * mt * t * t * c2[0]
                            + t * t * t * e[0],
                        mt * mt * mt * cur[1]
                            + 3.0 * mt * mt * t * c1[1]
                            + 3.0 * mt * t * t * c2[1]
                            + t * t * t * e[1],
                    ]);
                }
                cur = e;
            }
            usvg::tiny_skia_path::PathSegment::Close => {}
        }
    }
    pts
}

fn collect_mark_groups<'a>(group: &'a usvg::Group, out: &mut Vec<&'a usvg::Group>) {
    for node in group.children() {
        if let Node::Group(g) = node {
            if g.id().is_empty() {
                collect_mark_groups(g, out);
            } else {
                out.push(g);
            }
        }
    }
}

struct SvgEdgeGeom {
    id: String,
    pts: Vec<[f64; 2]>,
    corners: Vec<[f64; 2]>,
    label_rect: Option<Rect>,
}

fn path_corner_vertices(path: &usvg::Path) -> Vec<[f64; 2]> {
    let mut corners = Vec::new();
    let mut pts = Vec::new();
    for seg in path.data().segments() {
        match seg {
            usvg::tiny_skia_path::PathSegment::MoveTo(p) => {
                pts.push([f64::from(p.x), f64::from(p.y)]);
            }
            usvg::tiny_skia_path::PathSegment::LineTo(p) => {
                pts.push([f64::from(p.x), f64::from(p.y)]);
            }
            usvg::tiny_skia_path::PathSegment::QuadTo(p1, p2) => {
                corners.push([f64::from(p1.x), f64::from(p1.y)]);
                pts.push([f64::from(p2.x), f64::from(p2.y)]);
            }
            usvg::tiny_skia_path::PathSegment::CubicTo(_, _, p3) => {
                pts.push([f64::from(p3.x), f64::from(p3.y)]);
            }
            usvg::tiny_skia_path::PathSegment::Close => {}
        }
    }
    for w in pts.windows(3) {
        let a = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let b = [w[2][0] - w[1][0], w[2][1] - w[1][1]];
        let la = a[0].hypot(a[1]);
        let lb = b[0].hypot(b[1]);
        if la > 1.0 && lb > 1.0 {
            let dot = (a[0] * b[0] + a[1] * b[1]) / (la * lb);
            if dot < 0.94 {
                corners.push(w[1]);
            }
        }
    }
    corners
}

fn segments_properly_cross(a1: [f64; 2], a2: [f64; 2], b1: [f64; 2], b2: [f64; 2]) -> bool {
    let dax = a2[0] - a1[0];
    let day = a2[1] - a1[1];
    let dbx = b2[0] - b1[0];
    let dby = b2[1] - b1[1];
    let denom = dax * dby - day * dbx;
    if denom.abs() < 1e-6 {
        return false;
    }
    let qpx = b1[0] - a1[0];
    let qpy = b1[1] - a1[1];
    let t = (qpx * dby - qpy * dbx) / denom;
    let u = (qpx * day - qpy * dax) / denom;
    t > 0.02 && t < 0.98 && u > 0.02 && u < 0.98
}

type DiagramSvgNodes = Vec<(String, Rect)>;

fn extract_diagram_svg_geometry(tree: &Tree) -> (DiagramSvgNodes, Vec<SvgEdgeGeom>) {
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut top_groups = Vec::new();
    collect_mark_groups(tree.root(), &mut top_groups);
    for g in top_groups {
        if let Some(short) = g.id().strip_prefix("mark-node-") {
            let mut box_rect: Option<Rect> = None;
            for ch in g.children() {
                if let Node::Path(p) = ch
                    && let Some(bb) = p.abs_bounding_box()
                {
                    let r = Rect::new(
                        f64::from(bb.x()),
                        f64::from(bb.y()),
                        f64::from(bb.width()),
                        f64::from(bb.height()),
                    );
                    box_rect = Some(match box_rect {
                        None => r,
                        Some(prev) => {
                            let x0 = prev.x.min(r.x);
                            let y0 = prev.y.min(r.y);
                            let x1 = prev.right().max(r.right());
                            let y1 = prev.bottom().max(r.bottom());
                            Rect::new(x0, y0, x1 - x0, y1 - y0)
                        }
                    });
                }
            }
            if let Some(r) = box_rect {
                nodes.push((short.to_owned(), r));
            } else if let Some(bb) = g.abs_bounding_box() {
                nodes.push((
                    short.to_owned(),
                    Rect::new(
                        f64::from(bb.x()),
                        f64::from(bb.y()),
                        f64::from(bb.width()),
                        f64::from(bb.height()),
                    ),
                ));
            }
        } else if g.id().starts_with("mark-edge-") {
            let mut main_pts = Vec::new();
            let mut corners = Vec::new();
            let mut label_rect: Option<Rect> = None;
            let mut found_main = false;
            for ch in g.children() {
                if let Node::Path(p) = ch
                    && !found_main
                    && p.stroke().is_some()
                    && p.fill().is_none()
                    && !p.id().starts_with("cgsg-backing-")
                {
                    let pts = flatten_svg_path(p);
                    if pts.len() >= 2 {
                        main_pts = pts;
                        corners = path_corner_vertices(p);
                        found_main = true;
                        continue;
                    }
                }
                let item_bb = match ch {
                    Node::Path(p) if p.id().starts_with("cgsg-backing-") => p.abs_bounding_box(),
                    Node::Text(t) => Some(t.abs_bounding_box()),
                    _ => None,
                };
                if let Some(bb) = item_bb {
                    let r = Rect::new(
                        f64::from(bb.x()),
                        f64::from(bb.y()),
                        f64::from(bb.width()),
                        f64::from(bb.height()),
                    );
                    label_rect = Some(match label_rect {
                        None => r,
                        Some(prev) => {
                            let x0 = prev.x.min(r.x);
                            let y0 = prev.y.min(r.y);
                            let x1 = prev.right().max(r.right());
                            let y1 = prev.bottom().max(r.bottom());
                            Rect::new(x0, y0, x1 - x0, y1 - y0)
                        }
                    });
                }
            }
            if found_main {
                edges.push(SvgEdgeGeom {
                    id: g.id().to_owned(),
                    pts: main_pts,
                    corners,
                    label_rect,
                });
            }
        }
    }
    (nodes, edges)
}

fn nearest_node_index(pt: [f64; 2], nodes: &[(String, Rect)]) -> Option<usize> {
    nodes
        .iter()
        .enumerate()
        .min_by(|(_, (_, a)), (_, (_, b))| {
            let dist_sq = |r: Rect| {
                let dx = if pt[0] < r.x {
                    r.x - pt[0]
                } else if pt[0] > r.right() {
                    pt[0] - r.right()
                } else {
                    0.0
                };
                let dy = if pt[1] < r.y {
                    r.y - pt[1]
                } else if pt[1] > r.bottom() {
                    pt[1] - r.bottom()
                } else {
                    0.0
                };
                dx * dx + dy * dy
            };
            dist_sq(*a)
                .partial_cmp(&dist_sq(*b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(idx, _)| idx)
}

fn check_diagram_layout(made: &Made, make: &Asked<'_>) -> Finding {
    if make.order.kind != KIND_DIAGRAM {
        return Finding::Pass;
    }
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output to measure diagram layout");
    };
    let Ok(tree) = parse_svg(&svg.bytes, make) else {
        return Finding::fail("cannot parse SVG to inspect diagram layout");
    };
    let (nodes, edges) = extract_diagram_svg_geometry(&tree);
    if nodes.is_empty() {
        return Finding::unproven("no mark-node-* boxes found in rendered SVG");
    }

    let mut faults = Vec::new();
    for i in 0..nodes.len() {
        for j in i + 1..nodes.len() {
            if nodes[i].1.intersects(nodes[j].1) {
                faults.push(
                    Fault::new(
                        format!(
                            "diagram nodes {:?} and {:?} overlap",
                            nodes[i].0, nodes[j].0
                        ),
                        "increase rank or lane spacing",
                    )
                    .with_place(nodes[i].0.clone()),
                );
            }
        }
    }

    for e in &edges {
        let src_idx = nearest_node_index(e.pts[0], &nodes);
        let dst_idx = nearest_node_index(*e.pts.last().unwrap(), &nodes);
        for w in e.pts.windows(2) {
            for (ni, (nid, nrect)) in nodes.iter().enumerate() {
                if Some(ni) == src_idx || Some(ni) == dst_idx {
                    continue;
                }
                if segment_intersects_rect(w[0], w[1], nrect.inset(0.5)) {
                    faults.push(
                        Fault::new(
                            format!("connector {} crosses through box {nid:?}", e.id),
                            "route edge around node box through corridor channels",
                        )
                        .with_place(e.id.clone()),
                    );
                }
            }
        }
    }

    // Check edge labels do not cover their own bend corners, foreign segments, or foreign corners.
    for (ei, e) in edges.iter().enumerate() {
        let Some(lrect) = e.label_rect else {
            continue;
        };
        let label_hit = lrect.inset(1.0);
        let mut reported_corners: Vec<[i64; 2]> = Vec::new();
        let mut check_corner = |c: [f64; 2], owner_id: &str| -> Option<Fault> {
            let key = [(c[0] * 2.0).round() as i64, (c[1] * 2.0).round() as i64];
            if reported_corners.contains(&key) {
                return None;
            }
            let corner_box = Rect::new(c[0] - 2.5, c[1] - 2.5, 5.0, 5.0);
            if corner_box.intersects(label_hit) {
                reported_corners.push(key);
                Some(
                    Fault::new(
                        format!("edge label on {} covers corner of {}", e.id, owner_id),
                        "center edge label on a straight segment away from bends",
                    )
                    .with_place(e.id.clone()),
                )
            } else {
                None
            }
        };
        let mut extra_corner_faults = Vec::new();
        for &c in &e.corners {
            if let Some(f) = check_corner(c, &e.id) {
                extra_corner_faults.push(f);
            }
        }
        for (oi, other) in edges.iter().enumerate() {
            if oi != ei
                && other
                    .pts
                    .windows(2)
                    .any(|w| segment_intersects_rect(w[0], w[1], label_hit))
            {
                faults.push(
                    Fault::new(
                        format!(
                            "edge label on {} overlaps foreign connector {}",
                            e.id, other.id
                        ),
                        "place edge label on an unobstructed straight segment of its own line",
                    )
                    .with_place(e.id.clone()),
                );
            }
            if oi != ei {
                for &c in &other.corners {
                    if let Some(f) = check_corner(c, &other.id) {
                        extra_corner_faults.push(f);
                    }
                }
            }
        }
        faults.extend(extra_corner_faults);
    }

    // Check pairs do not cross unnecessarily.
    for i in 0..edges.len() {
        for j in (i + 1)..edges.len() {
            if edges[i].pts.windows(2).any(|wi| {
                edges[j]
                    .pts
                    .windows(2)
                    .any(|wj| segments_properly_cross(wi[0], wi[1], wj[0], wj[1]))
            }) {
                faults.push(
                    Fault::new(
                        format!(
                            "connectors {} and {} cross unnecessarily",
                            edges[i].id, edges[j].id
                        ),
                        "order ports or assign outer skip/return channels to avoid crossings",
                    )
                    .with_place(edges[i].id.clone()),
                );
            }
        }
    }

    Finding::from_faults(faults)
}

fn has_entry_field(make: &Asked<'_>, cat: &str, field: &str) -> bool {
    make.entries.get(cat).and_then(|e| e.value(field)).is_some()
}

fn check_polarity(made: &Made, make: &Asked<'_>) -> Finding {
    if !has_entry_field(make, "graphic", "polarity") && !has_entry_field(make, "look", "polarity") {
        return Finding::Pass;
    }
    check_cdsq_polarity(made, make)
}

fn check_canvas_ground(made: &Made, make: &Asked<'_>) -> Finding {
    if !has_entry_field(make, "graphic", "canvas-ground") {
        return Finding::Pass;
    }
    check_cdsq_canvas_ground(made, make)
}

fn check_canvas_width(made: &Made, make: &Asked<'_>) -> Finding {
    if !has_entry_field(make, "graphic", "canvas-width") {
        return Finding::Pass;
    }
    check_cdsq_canvas_width(made, make)
}

fn check_aspect(made: &Made, make: &Asked<'_>) -> Finding {
    if !has_entry_field(make, "graphic", "aspect") {
        return Finding::Pass;
    }
    check_cdsq_aspect(made, make)
}

fn check_graphic_attr(field: &str, made: &Made, make: &Asked<'_>) -> Finding {
    if !has_entry_field(make, "graphic", field) {
        return Finding::Pass;
    }
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output");
    };
    let Ok(xml) = std::str::from_utf8(&svg.bytes) else {
        return Finding::fail("SVG not UTF-8");
    };
    let Ok(doc) = Document::parse(xml) else {
        return Finding::fail("invalid SVG XML");
    };
    verify_svg_attr_field(field, &doc, make)
}

fn check_stroke_width(made: &Made, make: &Asked<'_>) -> Finding {
    check_graphic_attr("stroke-width", made, make)
}

fn check_radius(made: &Made, make: &Asked<'_>) -> Finding {
    check_graphic_attr("radius", made, make)
}

fn check_line_cap(made: &Made, make: &Asked<'_>) -> Finding {
    check_graphic_attr("line-cap", made, make)
}

fn check_line_join(made: &Made, make: &Asked<'_>) -> Finding {
    check_graphic_attr("line-join", made, make)
}

fn check_fill_opacity(made: &Made, make: &Asked<'_>) -> Finding {
    check_graphic_attr("fill-opacity", made, make)
}

fn check_cdsq_canvas_width(made: &Made, make: &Asked<'_>) -> Finding {
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output");
    };
    let Ok(tree) = parse_svg(&svg.bytes, make) else {
        return Finding::fail("cannot parse SVG");
    };
    let wanted = make
        .entries
        .get("graphic")
        .and_then(|e| e.value("canvas-width"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let got = f64::from(tree.size().width());
    if (got - wanted).abs() <= 1.0 {
        Finding::Pass
    } else {
        Finding::fail(format!("SVG width {got:.1} != canvas-width {wanted:.1}"))
    }
}

fn check_cdsq_aspect(made: &Made, make: &Asked<'_>) -> Finding {
    let Some(raw) = make
        .entries
        .get("graphic")
        .and_then(|e| e.value("aspect"))
        .and_then(|v| v.as_str())
    else {
        return Finding::Pass;
    };
    let Ok(Aspect::Ratio(aw, ah)) = crate::style::parse_aspect(raw) else {
        return Finding::Pass;
    };
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output");
    };
    let Ok(tree) = parse_svg(&svg.bytes, make) else {
        return Finding::fail("cannot parse SVG");
    };
    let got = f64::from(tree.size().width()) / f64::from(tree.size().height()).max(1.0);
    let want = f64::from(aw) / f64::from(ah);
    if (got - want).abs() / want <= 0.01 {
        Finding::Pass
    } else {
        Finding::fail(format!("aspect {got:.3} != {raw} ({want:.3})"))
    }
}

fn check_cdsq_canvas_ground(made: &Made, make: &Asked<'_>) -> Finding {
    let style = resolved_style(make);
    let Ok(png) = png_output(&made.outputs) else {
        return Finding::unproven("no PNG output");
    };
    let Ok(pix) = Pixmap::decode_png(&png.bytes) else {
        return Finding::fail("invalid PNG");
    };
    let w = pix.width() as usize;
    let h = pix.height() as usize;
    let px = pix.pixels();
    let corners = [
        demultiply(px[0]),
        demultiply(px[w - 1]),
        demultiply(px[(h - 1) * w]),
        demultiply(px[h * w - 1]),
    ];
    let corner_matches = |expected: Rgba| {
        corners.iter().all(|&c| {
            c.a == 255
                && (i16::from(c.r) - i16::from(expected.r)).abs() <= 4
                && (i16::from(c.g) - i16::from(expected.g)).abs() <= 4
                && (i16::from(c.b) - i16::from(expected.b)).abs() <= 4
        })
    };
    match style.canvas_ground {
        CanvasGround::Transparent => {
            if corners.iter().any(|c| c.a == 0) {
                Finding::Pass
            } else if make.order.kind == KIND_MARKUP {
                Finding::unproven(
                    "input picture fills all canvas corners; no transparent canvas pixel exposed",
                )
            } else {
                Finding::fail("expected transparent canvas corners")
            }
        }
        CanvasGround::LookGround => {
            if corner_matches(style.ground) {
                Finding::Pass
            } else {
                Finding::fail("canvas corners do not match look.ground")
            }
        }
        CanvasGround::LookSurface => {
            if corner_matches(style.surface) {
                Finding::Pass
            } else {
                Finding::fail("canvas corners do not match look.surface")
            }
        }
    }
}

fn find_bg_luminance(group: &usvg::Group) -> Option<f64> {
    for node in group.children() {
        if node.id() == "cgsg-canvas-bg"
            && let Node::Path(p) = node
            && let Some(fill) = p.fill()
            && let usvg::Paint::Color(c) = fill.paint()
        {
            return Some(Rgba::rgb(c.red, c.green, c.blue).luminance());
        }
        if let Node::Group(sub) = node
            && let Some(lum) = find_bg_luminance(sub)
        {
            return Some(lum);
        }
    }
    None
}

fn check_cdsq_polarity(made: &Made, make: &Asked<'_>) -> Finding {
    let style = resolved_style(make);
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output");
    };
    let Ok(tree) = parse_svg(&svg.bytes, make) else {
        return Finding::fail("cannot parse SVG");
    };
    let Ok(png) = png_output(&made.outputs) else {
        return Finding::unproven("no PNG output");
    };
    let Ok(pix) = Pixmap::decode_png(&png.bytes) else {
        return Finding::fail("invalid PNG");
    };
    let (mut bg_sum, mut bg_cnt) = match find_bg_luminance(tree.root()) {
        Some(lum) => (lum, 1_usize),
        None => (0.0_f64, 0_usize),
    };
    if bg_cnt == 0 {
        // An opaque canvas backdrop is absent when ground is transparent (e.g., light input PNG
        // corners reading as bg=1.000 under polarity="dark"); skip rather than misreading edges.
        if style.canvas_ground == CanvasGround::Transparent {
            return Finding::unproven(
                "transparent ground has no opaque backdrop to measure polarity",
            );
        }
        // Fallback to decoded PNG corners when no cgsg-canvas-bg exists on an opaque ground.
        let w = pix.width() as usize;
        let h = pix.height() as usize;
        let px = pix.pixels();
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            let c = demultiply(px[y * w + x]);
            if c.a == 255 {
                bg_sum += c.luminance();
                bg_cnt += 1;
            }
        }
        if bg_cnt > 0 {
            bg_sum /= bg_cnt as f64;
        }
    }
    if bg_cnt == 0 {
        return Finding::unproven("transparent ground has no opaque backdrop to measure polarity");
    }
    let mut fg_sum = 0.0_f64;
    let mut fg_cnt = 0_usize;
    collect_primary_fg_luminance(tree.root(), &mut fg_sum, &mut fg_cnt);
    if fg_cnt == 0 {
        return Finding::unproven("no text or primary mark luminance found");
    }
    let fg_lum = fg_sum / fg_cnt as f64;
    let want_dark = style.polarity == Polarity::Dark;
    let got_dark = bg_sum < fg_lum;
    if want_dark == got_dark {
        Finding::Pass
    } else {
        Finding::fail(format!(
            "rendered polarity (bg={bg_sum:.3}, fg={fg_lum:.3}) contradicts {:?}",
            style.polarity
        ))
    }
}

fn collect_primary_fg_luminance(group: &usvg::Group, sum: &mut f64, cnt: &mut usize) {
    for node in group.children() {
        let nid = node.id();
        if nid.starts_with("cgsg-") || nid == "mark-picture" || nid == "mark-card" {
            continue;
        }
        match node {
            Node::Group(g) => collect_primary_fg_luminance(g, sum, cnt),
            Node::Text(t) => {
                for c in t.chunks() {
                    for sp in c.spans() {
                        if let Some(fill) = sp.fill()
                            && let usvg::Paint::Color(col) = fill.paint()
                        {
                            *sum += Rgba::rgb(col.red, col.green, col.blue).luminance();
                            *cnt += 1;
                        }
                    }
                }
            }
            Node::Path(p) => {
                if let Some(fill) = p.fill()
                    && let usvg::Paint::Color(col) = fill.paint()
                {
                    *sum += Rgba::rgb(col.red, col.green, col.blue).luminance();
                    *cnt += 1;
                } else if let Some(st) = p.stroke()
                    && let usvg::Paint::Color(col) = st.paint()
                {
                    *sum += Rgba::rgb(col.red, col.green, col.blue).luminance();
                    *cnt += 1;
                }
            }
            _ => {}
        }
    }
}

fn verify_svg_attr_field(field: &str, doc: &Document<'_>, make: &Asked<'_>) -> Finding {
    let style = resolved_style(make);
    let ignore_card_stroke = matches!(field, "stroke-width" | "line-cap" | "line-join");
    let in_aux_or_ui = |node: usvg::roxmltree::Node<'_, '_>| -> bool {
        let is_aux = |n: usvg::roxmltree::Node<'_, '_>| {
            n.attribute("id").is_some_and(|i| {
                i.starts_with("cgsg-")
                    || (ignore_card_stroke && i == "mark-card")
                    || matches!(
                        i,
                        "mark-plot"
                            | "mark-legend"
                            | "mark-source"
                            | "mark-title"
                            | "mark-subtitle"
                            | "mark-takeaway"
                            | "mark-kicker"
                            | "mark-picture"
                    )
            })
        };
        is_aux(node) || node.ancestors().any(is_aux)
    };
    match field {
        "line-cap" => {
            let wanted = style.line_cap.svg();
            let mut inspected = 0usize;
            for node in doc.descendants() {
                if in_aux_or_ui(node) {
                    continue;
                }
                if let Some(got) = node.attribute("stroke-linecap") {
                    inspected += 1;
                    if got != wanted {
                        return Finding::fail(format!("stroke-linecap {got:?} != {wanted:?}"));
                    }
                }
            }
            if inspected == 0 {
                Finding::unproven("no primary stroked element with stroke-linecap found")
            } else {
                Finding::Pass
            }
        }
        "line-join" => {
            let wanted = style.line_join.svg();
            let mut inspected = 0usize;
            for node in doc.descendants() {
                if in_aux_or_ui(node) {
                    continue;
                }
                if let Some(got) = node.attribute("stroke-linejoin") {
                    inspected += 1;
                    if got != wanted {
                        return Finding::fail(format!("stroke-linejoin {got:?} != {wanted:?}"));
                    }
                }
            }
            if inspected == 0 {
                Finding::unproven("no primary stroked element with stroke-linejoin found")
            } else {
                Finding::Pass
            }
        }
        "stroke-width" => {
            let wanted = style.stroke_width;
            let mut inspected = 0usize;
            for node in doc.descendants() {
                if in_aux_or_ui(node) {
                    continue;
                }
                if node.attribute("stroke").is_some_and(|s| s != "none")
                    && let Some(sw) = node
                        .attribute("stroke-width")
                        .and_then(|v| v.parse::<f64>().ok())
                {
                    inspected += 1;
                    if (sw - wanted).abs() > 0.25 {
                        return Finding::fail(format!(
                            "primary mark stroke-width {sw:.2} != {wanted:.2}"
                        ));
                    }
                }
            }
            if inspected == 0 {
                Finding::unproven("no primary stroked path found to measure stroke-width")
            } else {
                Finding::Pass
            }
        }
        "radius" => {
            let wanted = style.radius;
            let mut inspected = 0usize;
            for node in doc.descendants() {
                if in_aux_or_ui(node) {
                    continue;
                }
                if node.has_tag_name("rect")
                    && let Some(rx) = node.attribute("rx").and_then(|v| v.parse::<f64>().ok())
                {
                    let w = node
                        .attribute("width")
                        .and_then(|v| v.parse::<f64>().ok())
                        .unwrap_or(f64::INFINITY);
                    let h = node
                        .attribute("height")
                        .and_then(|v| v.parse::<f64>().ok())
                        .unwrap_or(f64::INFINITY);
                    let capped_want = wanted.min(w * 0.5).min(h * 0.5);
                    inspected += 1;
                    if (rx - capped_want).abs() > 0.5 && (rx - wanted).abs() > 0.5 {
                        return Finding::fail(format!("rect radius rx={rx:.2} != {wanted:.2}"));
                    }
                }
            }
            if inspected == 0 {
                Finding::unproven("no rounded primary mark rect found to measure radius")
            } else {
                Finding::Pass
            }
        }
        "fill-opacity" => {
            let wanted = style.fill_opacity;
            let mut inspected = 0usize;
            for node in doc.descendants() {
                if in_aux_or_ui(node) {
                    continue;
                }
                if let Some(op) = node
                    .attribute("fill-opacity")
                    .and_then(|v| v.parse::<f64>().ok())
                {
                    inspected += 1;
                    if (op - wanted).abs() > 0.02 {
                        return Finding::fail(format!("fill-opacity {op:.2} != {wanted:.2}"));
                    }
                }
            }
            if inspected == 0 && wanted < 0.999 {
                Finding::unproven("no primary filled mark found to measure fill-opacity")
            } else {
                Finding::Pass
            }
        }
        _ => Finding::unproven("not measured"),
    }
}

fn check_tone_language(made: &Made, make: &Asked<'_>) -> Finding {
    run_tone_check("cdsq.tone.language-tag", made, make)
}

fn check_tone_contractions(made: &Made, make: &Asked<'_>) -> Finding {
    run_tone_check("cdsq.tone.contractions", made, make)
}

fn check_tone_prefer_words(made: &Made, make: &Asked<'_>) -> Finding {
    run_tone_check("cdsq.tone.prefer-words", made, make)
}

fn check_tone_aside_marks(made: &Made, make: &Asked<'_>) -> Finding {
    run_tone_check("cdsq.tone.aside-marks", made, make)
}

fn check_tone_heading_case(made: &Made, make: &Asked<'_>) -> Finding {
    run_tone_check("cdsq.tone.heading-case", made, make)
}

fn check_tone_exclamation_marks(made: &Made, make: &Asked<'_>) -> Finding {
    run_tone_check("cdsq.tone.exclamation-marks", made, make)
}

fn check_tone_emoji(made: &Made, make: &Asked<'_>) -> Finding {
    run_tone_check("cdsq.tone.emoji", made, make)
}

fn run_tone_check(cdsq_id: &str, made: &Made, make: &Asked<'_>) -> Finding {
    if !make.entries.contains_key("tone") {
        return Finding::Pass;
    }
    let Ok(mut uses) = cgs::descriptions::Uses::from_toml(crate::generator::USES_TOML) else {
        return Finding::unproven("cannot parse uses.toml for tone checks");
    };
    if let Some(tc) = make.tool {
        for cf in tc.spec().uses.less_far.keys() {
            if let Some((cat, field)) = cf.split_once('.')
                && let Some(fields) = uses.category.get_mut(cat)
            {
                fields.remove(field);
            }
        }
    }
    let (tone, _, _) =
        ResolvedStyle::resolve_tone_entry(&make.entries, make.order.language.as_deref(), &uses);
    let Ok(svg) = svg_output(&made.outputs) else {
        return Finding::unproven("no SVG output to check tone");
    };
    let Ok(xml) = std::str::from_utf8(&svg.bytes) else {
        return Finding::fail("SVG not UTF-8");
    };
    let Ok(doc) = Document::parse(xml) else {
        return Finding::fail("invalid SVG XML");
    };
    let md = extract_svg_tone_markdown(&doc);
    let opts = cgs_tone::CheckOptions {
        language_override: make.order.language.as_deref(),
        bare_title: false,
        is_sung: false,
        known_proper_nouns: &[],
    };
    match cgs_tone::check(cdsq_id, &tone, &md, &opts) {
        cgs_tone::CheckOutcome::Pass => Finding::Pass,
        cgs_tone::CheckOutcome::Fail(faults) => Finding::Faults(
            faults
                .into_iter()
                .map(|f| {
                    let mut ft = Fault::new(f.note, f.fix);
                    if !f.place.is_empty() {
                        ft = ft.with_place(f.place);
                    }
                    ft
                })
                .collect(),
        ),
        cgs_tone::CheckOutcome::Unproven { reason } => Finding::Unproven { note: reason },
    }
}

fn neutralize_markdown_block_syntax(text: &str) -> String {
    let trimmed = text.trim_start();
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    let is_atx_heading = (1..=6).contains(&hashes)
        && trimmed[hashes..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace);
    let is_fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
    if is_atx_heading || is_fence {
        format!("\\{text}")
    } else {
        text.to_owned()
    }
}

fn extract_svg_tone_markdown(doc: &Document<'_>) -> String {
    fn collect_text(node: usvg::roxmltree::Node<'_, '_>, out: &mut String) {
        if node.is_text() {
            if let Some(t) = node.text() {
                out.push_str(t);
            }
            return;
        }
        for child in node.children() {
            collect_text(child, out);
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum GroupRole {
        Title,
        Subtitle,
        Body,
    }

    let mut groups: Vec<(String, GroupRole, Vec<String>)> = Vec::new();
    let mut ungrouped_seq = 0usize;

    for node in doc.descendants() {
        if !node.has_tag_name("text") {
            continue;
        }
        if node
            .attribute("id")
            .is_some_and(|i| i.starts_with("cgsg-halo"))
            || node.ancestors().any(|a| {
                a.attribute("id")
                    .is_some_and(|i| i.starts_with("cgsg-halo"))
            })
        {
            continue;
        }
        let mut txt = String::new();
        collect_text(node, &mut txt);
        let trimmed = txt.trim();
        if trimmed.is_empty() {
            continue;
        }

        let enclosing_mark = node.ancestors().find(|a| {
            a.has_tag_name("g") && a.attribute("id").is_some_and(|i| i.starts_with("mark-"))
        });
        let (key, role) = match enclosing_mark {
            Some(g) => {
                let gid = g.attribute("id").unwrap_or("");
                let data_mark = g.attribute("data-mark");
                let r = if gid == "mark-title" {
                    GroupRole::Title
                } else if gid == "mark-subtitle" && data_mark != Some("takeaway") {
                    GroupRole::Subtitle
                } else {
                    GroupRole::Body
                };
                (format!("mark:{gid}"), r)
            }
            None => {
                ungrouped_seq += 1;
                (format!("ungrouped:{ungrouped_seq}"), GroupRole::Body)
            }
        };

        if let Some(existing) = groups.iter_mut().find(|(k, _, _)| k == &key) {
            existing.2.push(trimmed.to_owned());
        } else {
            groups.push((key, role, vec![trimmed.to_owned()]));
        }
    }

    let mut md = String::new();
    for (_, role, parts) in groups {
        let joined = parts.join(" ");
        match role {
            GroupRole::Title => {
                md.push_str("# ");
                md.push_str(&joined);
            }
            GroupRole::Subtitle => {
                md.push_str("## ");
                md.push_str(&joined);
            }
            GroupRole::Body => {
                md.push_str(&neutralize_markdown_block_syntax(&joined));
            }
        }
        md.push_str("\n\n");
    }
    md
}

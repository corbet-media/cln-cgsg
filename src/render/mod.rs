//! Shared SVG assembly, styling primitives, marks, and PNG conversion through `cgs-convert`.

pub mod card;
pub mod chart;
pub mod diagram;
pub mod icon;
pub mod markup;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use cgs::noun::{Mark, MarkKind, MarkPosition, Pixels};
use cgs::{CONTRACT, Refusal, Result};
use cgs_colour::{Rgba, contrast, ensure_contrast};
use cgs_convert::{Converter, Options, SvgPng, picture_size};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::style::{
    Aspect, ColourAdjustment, DashStyle, Elevation, Geometry, LabelBacking, PaintMode,
    ResolvedStyle, SourceLine, SurfacePattern, TitleAlign,
};
use crate::text::{FontSet, xml_escape};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(self) -> f64 {
        self.y + self.h
    }

    pub fn cx(self) -> f64 {
        self.x + 0.5 * self.w
    }

    pub fn cy(self) -> f64 {
        self.y + 0.5 * self.h
    }

    pub fn inset(self, pad: f64) -> Self {
        Self {
            x: self.x + pad,
            y: self.y + pad,
            w: (self.w - 2.0 * pad).max(1.0),
            h: (self.h - 2.0 * pad).max(1.0),
        }
    }

    pub fn expand(self, pad: f64) -> Self {
        Self {
            x: self.x - pad,
            y: self.y - pad,
            w: self.w + 2.0 * pad,
            h: self.h + 2.0 * pad,
        }
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    pub fn to_mark_coords(self) -> Vec<i64> {
        vec![
            self.x.round() as i64,
            self.y.round() as i64,
            self.w.round().max(1.0) as i64,
            self.h.round().max(1.0) as i64,
        ]
    }
}

/// Margin of a label on each side of its text.
const LABEL_PAD_X: f64 = 7.0;
/// Margin of a label above and below its text.
const LABEL_PAD_Y: f64 = 4.0;

/// A clear PNG that lies exactly over the picture it was drawn for.
pub struct Layer {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub struct Rendered {
    pub svg: String,
    pub png: Vec<u8>,
    /// What was drawn on a picture, without the picture (`SvgBuilder::layer_png`).
    pub layer: Option<Layer>,
    pub width: u32,
    pub height: u32,
    pub marks: Vec<Mark>,
    pub settings: Map<String, Value>,
    pub colour_adjustments: Vec<ColourAdjustment>,
}

/// The role of a face the design handed over, among a plan's inputs.
pub const DESIGN_FONT_ROLE: &str = "design:font";
/// The role of the brand's logo file, among a plan's inputs.
pub const LOGO_ROLE: &str = "design:logo";

/// Input file passed in a tool build plan (path relative to plan folder).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanInput {
    pub role: String,
    pub media_type: String,
    pub path: String,
    pub digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixels: Option<Pixels>,
}

/// Generic tool build plan emitted by `src/` without naming any tool.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenderPlan {
    pub contract: u16,
    pub kind: String,
    pub rough: bool,
    pub brief: Value,
    pub style: ResolvedStyle,
    #[serde(default)]
    pub inputs: Vec<PlanInput>,
}

/// Input file payload passed into `render_plan` without `CreationInfo` store coupling.
#[derive(Clone, Debug)]
pub struct RenderInput {
    pub media_type: String,
    pub bytes: Vec<u8>,
    pub pixels: Option<Pixels>,
}

/// A file that holds only what was drawn on a picture, in that picture's size.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanLayer {
    pub path: String,
    pub width: u32,
    pub height: u32,
}

/// Output manifest written by any graphic tool (`out/result.json`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanResult {
    pub svg_path: String,
    pub png_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<PlanLayer>,
    pub width: u32,
    pub height: u32,
    pub marks: Vec<Mark>,
    #[serde(default)]
    pub settings: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colour_adjustments: Vec<ColourAdjustment>,
}

/// Executes a `RenderPlan` using the crate's shared brief parsers and renderers.
pub fn render_plan(
    plan: &RenderPlan,
    inputs: &BTreeMap<String, Vec<RenderInput>>,
) -> Result<Rendered> {
    if plan.contract != CONTRACT {
        return Err(Refusal::invalid(format!(
            "unsupported render plan contract {}; expected {CONTRACT}",
            plan.contract
        )));
    }
    let map = plan
        .brief
        .as_object()
        .ok_or_else(|| Refusal::invalid("render plan brief must be a JSON object"))?;
    let fonts = FontSet::load_slices(inputs.iter().flat_map(|(role, blobs)| {
        blobs
            .iter()
            .map(move |b| (role.as_str(), b.media_type.as_str(), b.bytes.as_slice()))
    }));
    match plan.kind.as_str() {
        crate::brief::KIND_CHART => {
            let b = crate::brief::ChartBrief::from_map(map)?;
            chart::render(&b, &plan.style, &fonts)
        }
        crate::brief::KIND_DIAGRAM => {
            let b = crate::brief::DiagramBrief::from_map(map)?;
            diagram::render(&b, &plan.style, &fonts)
        }
        crate::brief::KIND_ICON => {
            let b = crate::brief::IconBrief::from_map(map)?;
            icon::render(&b, &plan.style, &fonts)
        }
        crate::brief::KIND_CARD => {
            let b = crate::brief::CardBrief::from_map(map)?;
            card::render(&b, &plan.style, &fonts, inputs)
        }
        crate::brief::KIND_MARKUP => {
            let b = crate::brief::MarkupBrief::from_map(map)?;
            markup::render(&b, &plan.style, &fonts, inputs)
        }
        other => Err(Refusal::invalid(format!("cgsg makes no kind {other:?}"))),
    }
}

pub struct SvgBuilder<'a> {
    pub width: f64,
    pub height: f64,
    pub style: &'a ResolvedStyle,
    pub defs: Vec<String>,
    pub body: Vec<String>,
    pub marks: Vec<Mark>,
    pub display_family: String,
    pub display_weight: u16,
    pub body_family: String,
    pub body_weight: u16,
    pub mono_family: String,
    pub mono_weight: u16,
    aux_seq: std::cell::Cell<u64>,
    adjustments: std::cell::RefCell<Vec<ColourAdjustment>>,
}

impl<'a> SvgBuilder<'a> {
    pub fn new(width: f64, height: f64, style: &'a ResolvedStyle, fonts: &FontSet) -> Self {
        let (display_family, display_weight) =
            fonts.pick_family(&style.display_face, style.weight_display);
        let (body_family, body_weight) = fonts.pick_family(&style.body_face, style.weight_body);
        let (mono_family, mono_weight) = fonts.pick_family(&style.mono_face, style.weight_body);
        Self {
            width,
            height,
            style,
            defs: Vec::new(),
            body: Vec::new(),
            marks: Vec::new(),
            display_family,
            display_weight,
            body_family,
            body_weight,
            mono_family,
            mono_weight,
            aux_seq: std::cell::Cell::new(0),
            adjustments: std::cell::RefCell::new(Vec::new()),
        }
    }

    pub fn record_raw_adjustment(&self, adj: ColourAdjustment) {
        let mut adjs = self.adjustments.borrow_mut();
        if !adjs.iter().any(|a| {
            a.category == adj.category
                && a.field == adj.field
                && a.requested == adj.requested
                && a.rendered == adj.rendered
        }) {
            adjs.push(adj);
        }
    }

    pub fn record_adjustment(
        &self,
        category: &str,
        field: &str,
        requested: Rgba,
        rendered: Rgba,
        reason: impl Into<String>,
    ) {
        if requested.hex() != rendered.hex() {
            self.record_raw_adjustment(ColourAdjustment {
                category: category.to_owned(),
                field: field.to_owned(),
                requested: requested.hex(),
                rendered: rendered.hex(),
                reason: reason.into(),
            });
        }
    }

    pub fn ensure_contrast_tracked(
        &self,
        category: &str,
        field: &str,
        fg: Rgba,
        bg: Rgba,
        min_ratio: f64,
        reason: &str,
    ) -> Rgba {
        let out = ensure_contrast(fg, bg, min_ratio);
        self.record_adjustment(category, field, fg, out, reason);
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ensure_text_contrast_tracked(
        &self,
        category: &str,
        field: &str,
        fg: Rgba,
        bg: Rgba,
        min_ratio: f64,
        font_size: f64,
        weight: u16,
        reason: &str,
    ) -> Rgba {
        let out = ensure_text_contrast(fg, bg, min_ratio, font_size, weight);
        self.record_adjustment(category, field, fg, out, reason);
        out
    }

    pub fn into_adjustments(&self) -> Vec<ColourAdjustment> {
        self.adjustments.borrow().clone()
    }

    pub fn next_aux_id(&self, prefix: &str) -> String {
        let n = self.aux_seq.get();
        self.aux_seq.set(n + 1);
        format!("{prefix}-{n}")
    }

    pub fn numeric_family(&self) -> &str {
        if self.style.mono_face_explicit {
            &self.mono_family
        } else {
            &self.body_family
        }
    }

    pub fn add_mark(&mut self, id: impl Into<String>, rect: Rect, words: Option<String>) {
        self.marks.push(Mark {
            id: id.into(),
            kind: MarkKind::Place,
            position: MarkPosition::Coords(rect.to_mark_coords()),
            length: None,
            words,
        });
    }

    pub fn push_bg(&mut self) {
        if let Some(bg) = self.style.bg_fill() {
            let mut rect = format!(
                r#"<rect id="cgsg-canvas-bg" x="0" y="0" width="{:.2}" height="{:.2}" fill="{}"/>"#,
                self.width,
                self.height,
                bg.hex()
            );
            if !self.style.rough && self.style.pattern != SurfacePattern::None {
                let pat_id = "cgsg-bg-pattern";
                let stroke = self.style.border.mix(bg, 0.45).hex();
                let pat = match self.style.pattern {
                    SurfacePattern::Dots => format!(
                        r#"<pattern id="{pat_id}" width="16" height="16" patternUnits="userSpaceOnUse"><circle cx="4" cy="4" r="1.2" fill="{stroke}"/></pattern>"#
                    ),
                    SurfacePattern::Grid => format!(
                        r#"<pattern id="{pat_id}" width="24" height="24" patternUnits="userSpaceOnUse"><path d="M 24 0 L 0 0 0 24" fill="none" stroke="{stroke}" stroke-width="0.8"/></pattern>"#
                    ),
                    SurfacePattern::Lines => format!(
                        r#"<pattern id="{pat_id}" width="12" height="12" patternUnits="userSpaceOnUse"><line x1="0" y1="12" x2="12" y2="0" stroke="{stroke}" stroke-width="0.8"/></pattern>"#
                    ),
                    SurfacePattern::None => String::new(),
                };
                if !pat.is_empty() {
                    self.defs.push(pat);
                    let _ = write!(
                        rect,
                        "\n  <rect id=\"cgsg-canvas-pattern\" x=\"0\" y=\"0\" width=\"{:.2}\" height=\"{:.2}\" fill=\"url(#{pat_id})\"/>",
                        self.width, self.height
                    );
                }
            }
            self.body.push(rect);
        }
    }

    /// Registers an SVG `<linearGradient>` or `<pattern>` for `PaintMode::Gradient` / `Patterned` and returns its fill attribute value.
    pub fn register_series_paint(&mut self, idx: usize, color: Rgba) -> String {
        if self.style.rough {
            return color.hex();
        }
        match self.style.paint {
            PaintMode::Gradient => {
                let gid = format!("cgsg-grad-{idx}");
                let top = color.hex();
                // It fades towards the ground, and only as far as the mark can still be seen.
                let bot = ensure_contrast(
                    color.mix(self.style.ground, 0.25),
                    self.style.bg_fill().unwrap_or(self.style.ground),
                    self.style.mark_contrast_min,
                )
                .hex();
                self.defs.push(format!(
                    r#"<linearGradient id="{gid}" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="{top}"/><stop offset="100%" stop-color="{bot}"/></linearGradient>"#
                ));
                format!("url(#{gid})")
            }
            PaintMode::Patterned => {
                let pid = format!("cgsg-pat-{idx}");
                let url = format!("url(#{pid})");
                if self
                    .defs
                    .iter()
                    .any(|d| d.contains(&format!("id=\"{pid}\"")))
                {
                    return url;
                }
                let fg = color.hex();
                let (w, h, glyph) = match idx % 16 {
                    0 => (8, 8, format!(r#"<rect width="8" height="8" fill="{fg}"/>"#)),
                    1 => (
                        8,
                        8,
                        format!(
                            r#"<path d="M0,8 L8,0 M-2,2 L2,-2 M6,10 L10,6" stroke="{fg}" stroke-width="2.2"/>"#
                        ),
                    ),
                    2 => (
                        8,
                        8,
                        format!(r#"<circle cx="4" cy="4" r="2.2" fill="{fg}"/>"#),
                    ),
                    3 => (
                        8,
                        8,
                        format!(
                            r#"<path d="M0,4 L8,4 M4,0 L4,8" stroke="{fg}" stroke-width="2.2"/>"#
                        ),
                    ),
                    4 => (
                        8,
                        8,
                        format!(
                            r#"<path d="M0,2 L8,2 M0,6 L8,6" stroke="{fg}" stroke-width="2.2"/>"#
                        ),
                    ),
                    5 => (
                        8,
                        8,
                        format!(
                            r#"<path d="M2,0 L2,8 M6,0 L6,8" stroke="{fg}" stroke-width="2.2"/>"#
                        ),
                    ),
                    6 => (
                        8,
                        8,
                        format!(
                            r#"<path d="M0,0 L8,8 M-2,6 L2,10 M6,-2 L10,2" stroke="{fg}" stroke-width="2.4"/>"#
                        ),
                    ),
                    7 => (
                        8,
                        8,
                        format!(
                            r#"<circle cx="2" cy="2" r="2.0" fill="{fg}"/><circle cx="6" cy="6" r="2.0" fill="{fg}"/>"#
                        ),
                    ),
                    8 => (
                        10,
                        10,
                        format!(
                            r#"<path d="M0,5 L10,5 M5,0 L5,10" stroke="{fg}" stroke-width="2.4"/><rect x="0" y="0" width="3" height="3" fill="{fg}"/>"#
                        ),
                    ),
                    9 => (
                        6,
                        6,
                        format!(
                            r#"<path d="M0,6 L6,0 M-1,1 L1,-1 M5,7 L7,5" stroke="{fg}" stroke-width="2.2"/>"#
                        ),
                    ),
                    10 => (
                        10,
                        10,
                        format!(
                            r#"<circle cx="5" cy="5" r="3.0" fill="none" stroke="{fg}" stroke-width="2.4"/>"#
                        ),
                    ),
                    11 => (
                        10,
                        8,
                        format!(
                            r#"<path d="M0,5 L5,2 L10,5" fill="none" stroke="{fg}" stroke-width="2.4"/>"#
                        ),
                    ),
                    12 => (
                        8,
                        8,
                        format!(
                            r#"<path d="M0,4 L8,4 M4,0 L4,4 M0,4 L0,8 M8,4 L8,8" stroke="{fg}" stroke-width="2.2"/>"#
                        ),
                    ),
                    13 => (
                        6,
                        6,
                        format!(
                            r#"<path d="M0,0 L6,6 M-1,5 L1,7 M5,-1 L7,1" stroke="{fg}" stroke-width="2.2"/>"#
                        ),
                    ),
                    14 => (
                        10,
                        10,
                        format!(
                            r#"<path d="M0,3 L10,3 M0,7 L10,7 M5,0 L5,10" stroke="{fg}" stroke-width="2.2"/>"#
                        ),
                    ),
                    _ => (
                        8,
                        8,
                        format!(
                            r#"<rect x="0" y="0" width="4" height="4" fill="{fg}"/><rect x="4" y="4" width="4" height="4" fill="{fg}"/>"#
                        ),
                    ),
                };
                self.defs.push(format!(
                    r#"<pattern id="{pid}" width="{w}" height="{h}" patternUnits="userSpaceOnUse">{glyph}</pattern>"#
                ));
                url
            }
            _ => color.hex(),
        }
    }

    pub fn shape_attrs(
        &self,
        fill: Option<Rgba>,
        fill_url: Option<&str>,
        stroke: Option<Rgba>,
        stroke_w: f64,
        dash: DashStyle,
    ) -> String {
        let mut out = String::new();
        match fill_url {
            Some(url) => {
                let _ = write!(out, " fill=\"{url}\"");
                if self.style.fill_opacity < 0.999 {
                    let _ = write!(out, " fill-opacity=\"{:.3}\"", self.style.fill_opacity);
                }
            }
            None => match fill {
                Some(c) => {
                    let _ = write!(out, " fill=\"{}\"", c.hex());
                    let op = (f64::from(c.a) / 255.0) * self.style.fill_opacity;
                    if op < 0.999 {
                        let _ = write!(out, " fill-opacity=\"{op:.3}\"");
                    }
                }
                None => out.push_str(" fill=\"none\""),
            },
        }
        if let Some(sc) = stroke
            && stroke_w > 0.0
        {
            let _ = write!(
                out,
                " stroke=\"{}\" stroke-width=\"{:.2}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\"",
                sc.hex(),
                stroke_w,
                self.style.line_cap.svg(),
                self.style.line_join.svg()
            );
            if let Some(da) = dash.svg_dasharray(stroke_w) {
                let _ = write!(out, " stroke-dasharray=\"{da}\"");
            }
        } else {
            out.push_str(" stroke=\"none\"");
        }
        if self.style.geometry == Geometry::CrispEdges {
            out.push_str(" shape-rendering=\"crispEdges\"");
        }
        out
    }

    pub fn draw_title_block(
        &mut self,
        fonts: &FontSet,
        inner: Rect,
        title: &str,
        subtitle: Option<&str>,
    ) -> f64 {
        self.draw_title_block_with_sub_mark(fonts, inner, title, subtitle, "subtitle")
    }

    pub fn draw_title_block_with_sub_mark(
        &mut self,
        fonts: &FontSet,
        inner: Rect,
        title: &str,
        subtitle: Option<&str>,
        sub_mark_name: &str,
    ) -> f64 {
        if self.style.title_align == TitleAlign::None {
            return inner.y;
        }
        let title_sz = self.style.title_size();
        let sub_sz = self.style.subtitle_size();
        let anchor = match self.style.title_align {
            TitleAlign::Left => "start",
            TitleAlign::Centre => "middle",
            TitleAlign::Right => "end",
            TitleAlign::None => return inner.y,
        };
        let x = match self.style.title_align {
            TitleAlign::Left => inner.x,
            TitleAlign::Centre => inner.cx(),
            TitleAlign::Right => inner.right(),
            TitleAlign::None => inner.x,
        };
        let title_lines = fonts.wrap_lines(
            title,
            inner.w,
            &self.display_family,
            title_sz,
            self.display_weight,
            self.style.tracking_display,
        );
        let title_lh = title_sz * self.style.line_height_display;
        let bg = self.style.bg_fill().unwrap_or(self.style.ground);
        let title_col = self.ensure_text_contrast_tracked(
            "look",
            "ink",
            self.style.ink,
            bg,
            self.style.contrast_min,
            title_sz,
            self.display_weight,
            "adjusted title colour to meet contrast-min against background",
        );
        let mut y = inner.y + (title_sz * 0.16).ceil();
        let start_y = inner.y;
        let mut group = String::from(r#"<g id="mark-title" data-mark="title">"#);
        let tracking = if self.style.tracking_display.abs() > 1e-6 {
            format!(" letter-spacing=\"{:.4}em\"", self.style.tracking_display)
        } else {
            String::new()
        };
        for (li, line) in title_lines.iter().enumerate() {
            y += title_sz;
            let _ = write!(
                group,
                r#"<text x="{:.2}" y="{:.2}" text-anchor="{anchor}" font-family="{}" font-size="{:.2}" font-weight="{}"{} fill="{}">{}</text>"#,
                self.snap(x),
                self.snap(y),
                xml_escape(&self.display_family),
                title_sz,
                self.display_weight,
                tracking,
                title_col.hex(),
                xml_escape(line)
            );
            if li + 1 < title_lines.len() {
                y += title_lh - title_sz;
            }
        }
        group.push_str("</g>");
        self.body.push(group);
        self.add_mark(
            "title",
            Rect::new(inner.x, start_y, inner.w, (y - start_y).max(title_sz)),
            Some(title.to_owned()),
        );

        if let Some(sub) = subtitle
            && !sub.trim().is_empty()
        {
            y += (title_sz * 0.35).ceil().max(8.0);
            let sub_start = y;
            let sub_lines = fonts.wrap_lines(
                sub,
                inner.w,
                &self.body_family,
                sub_sz,
                self.body_weight,
                0.0,
            );
            let sub_lh = sub_sz * self.style.line_height;
            let sub_col = self.ensure_text_contrast_tracked(
                "look",
                "ink-muted",
                self.style.ink_muted,
                bg,
                self.style.contrast_min,
                sub_sz,
                self.body_weight,
                "adjusted subtitle colour to meet contrast-min against background",
            );
            let sub_gid = format!("mark-{sub_mark_name}");
            let mut sub_g = format!(r#"<g id="{sub_gid}" data-mark="{sub_mark_name}">"#);
            for (li, line) in sub_lines.iter().enumerate() {
                y += sub_sz;
                let _ = write!(
                    sub_g,
                    r#"<text x="{:.2}" y="{:.2}" text-anchor="{anchor}" font-family="{}" font-size="{:.2}" font-weight="{}" fill="{}">{}</text>"#,
                    self.snap(x),
                    self.snap(y),
                    xml_escape(&self.body_family),
                    sub_sz,
                    self.body_weight,
                    sub_col.hex(),
                    xml_escape(line)
                );
                if li + 1 < sub_lines.len() {
                    y += sub_lh - sub_sz;
                }
            }
            sub_g.push_str("</g>");
            self.body.push(sub_g);
            self.add_mark(
                sub_mark_name,
                Rect::new(inner.x, sub_start, inner.w, (y - sub_start).max(sub_sz)),
                Some(sub.to_owned()),
            );
        }
        y + self.style.element_gap
    }

    pub fn footer_height(&self, fonts: &FontSet, inner_w: f64, source: Option<&str>) -> f64 {
        if self.style.source_line == SourceLine::Omitted {
            return 0.0;
        }
        let Some(src) = source.filter(|s| !s.trim().is_empty()) else {
            return 0.0;
        };
        let sz = self.style.small_size();
        let lines = fonts.wrap_lines(src, inner_w, &self.body_family, sz, self.body_weight, 0.0);
        lines.len() as f64 * (sz * self.style.line_height) + 8.0
    }

    pub fn draw_source_footer(
        &mut self,
        fonts: &FontSet,
        inner: Rect,
        source: Option<&str>,
        right_note: Option<&str>,
        backdrop: Rgba,
    ) {
        if self.style.source_line == SourceLine::Omitted {
            return;
        }
        let Some(src) = source.filter(|s| !s.trim().is_empty()) else {
            return;
        };
        let sz = self.style.small_size();
        let max_w = if self.style.source_line == SourceLine::FooterSplit && right_note.is_some() {
            inner.w * 0.68
        } else {
            inner.w
        };
        let lines = fonts.wrap_lines(src, max_w, &self.body_family, sz, self.body_weight, 0.0);
        let lh = sz * self.style.line_height;
        let col = self.ensure_text_contrast_tracked(
            "look",
            "ink-muted",
            self.style.ink_muted,
            backdrop,
            self.style.contrast_min,
            sz,
            self.body_weight,
            "adjusted source footer colour to meet contrast-min against backdrop",
        );
        let start_y = inner.bottom() - (lines.len() as f64 * lh);
        let mut y = start_y;
        let mut g = String::from(r#"<g id="mark-source" data-mark="source">"#);
        for line in &lines {
            y += sz;
            let _ = write!(
                g,
                r#"<text x="{:.2}" y="{:.2}" text-anchor="start" font-family="{}" font-size="{:.2}" font-weight="{}" fill="{}">{}</text>"#,
                self.snap(inner.x),
                self.snap(y),
                xml_escape(&self.body_family),
                sz,
                self.body_weight,
                col.hex(),
                xml_escape(line)
            );
            y += lh - sz;
        }
        if self.style.source_line == SourceLine::FooterSplit
            && let Some(rn) = right_note.filter(|r| !r.trim().is_empty())
        {
            let ry = start_y + sz;
            let _ = write!(
                g,
                r#"<text x="{:.2}" y="{:.2}" text-anchor="end" font-family="{}" font-size="{:.2}" font-weight="{}" fill="{}">{}</text>"#,
                self.snap(inner.right()),
                self.snap(ry),
                xml_escape(&self.body_family),
                sz,
                self.body_weight,
                col.hex(),
                xml_escape(rn)
            );
        }
        g.push_str("</g>");
        self.body.push(g);
        self.add_mark(
            "source",
            Rect::new(
                inner.x,
                start_y,
                inner.w,
                (inner.bottom() - start_y).max(sz),
            ),
            Some(src.to_owned()),
        );
    }

    /// Width and height that a label takes, its margin included.
    pub fn label_size(&self, fonts: &FontSet, text: &str, size: f64, weight: u16) -> (f64, f64) {
        let weight = fonts.snap_weight(&self.body_family, weight);
        let m = fonts.measure(text, &self.body_family, size, weight, 0.0);
        (m.width + 2.0 * LABEL_PAD_X, m.height + 2.0 * LABEL_PAD_Y)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn label_svg(
        &self,
        fonts: &FontSet,
        text: &str,
        x: f64,
        y_center: f64,
        anchor: &str,
        size: f64,
        weight: u16,
        fg: Rgba,
        backing: LabelBacking,
    ) -> (String, Rect) {
        self.label_svg_with_backdrop(
            fonts,
            text,
            x,
            y_center,
            anchor,
            size,
            weight,
            fg,
            backing,
            self.style.bg_fill(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn label_svg_on_picture(
        &self,
        fonts: &FontSet,
        text: &str,
        x: f64,
        y_center: f64,
        anchor: &str,
        size: f64,
        weight: u16,
        fg: Rgba,
        backing: LabelBacking,
    ) -> (String, Rect) {
        self.label_svg_with_backdrop(
            fonts, text, x, y_center, anchor, size, weight, fg, backing, None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn label_svg_with_backdrop(
        &self,
        fonts: &FontSet,
        text: &str,
        x: f64,
        y_center: f64,
        anchor: &str,
        size: f64,
        weight: u16,
        fg: Rgba,
        backing: LabelBacking,
        bare_bg: Option<Rgba>,
    ) -> (String, Rect) {
        let weight = fonts.snap_weight(&self.body_family, weight);
        let (box_w, box_h) = self.label_size(fonts, text, size, weight);
        let bx = match anchor {
            "middle" => x - 0.5 * box_w,
            "end" => x - box_w + LABEL_PAD_X,
            _ => x - LABEL_PAD_X,
        };
        let box_rect = Rect::new(bx, y_center - 0.5 * box_h, box_w, box_h);
        let baseline_y = y_center + 0.35 * size;
        let mut out = String::new();
        let fg_field = if fg.hex() == self.style.ink_muted.hex() {
            "ink-muted"
        } else if fg.hex() == self.style.accent.hex() {
            "accent"
        } else {
            "ink"
        };
        let effective_fg = match backing {
            LabelBacking::None => match bare_bg {
                Some(bg) => self.ensure_text_contrast_tracked(
                    "look",
                    fg_field,
                    fg,
                    bg,
                    self.style.contrast_min,
                    size,
                    weight,
                    "adjusted bare label colour to meet contrast-min against background",
                ),
                None => fg,
            },
            LabelBacking::Pill | LabelBacking::Box | LabelBacking::Scrim => {
                let back = match backing {
                    LabelBacking::Scrim => Rgba {
                        a: 224,
                        ..self.style.surface
                    },
                    _ => self.style.surface,
                };
                let opaque_back = back.over(self.style.ground);
                let text_col = self.ensure_text_contrast_tracked(
                    "look",
                    fg_field,
                    fg,
                    opaque_back,
                    self.style.contrast_min,
                    size,
                    weight,
                    "adjusted label colour to meet contrast-min against label backing",
                );
                let rx = if backing == LabelBacking::Pill {
                    box_rect.h * 0.5
                } else {
                    self.style.radius.min(6.0)
                };
                let op_attr = if back.a < 255 {
                    format!(" fill-opacity=\"{:.3}\"", f64::from(back.a) / 255.0)
                } else {
                    String::new()
                };
                let stroke_attr = if backing == LabelBacking::Scrim {
                    " stroke=\"none\"".to_owned()
                } else {
                    format!(" stroke=\"{}\" stroke-width=\"1\"", self.style.border.hex())
                };
                let backing_id = self.next_aux_id("cgsg-backing");
                let _ = write!(
                    out,
                    r#"<rect id="{backing_id}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{:.2}" ry="{:.2}" fill="{}"{}{}/>"#,
                    self.snap(box_rect.x),
                    self.snap(box_rect.y),
                    self.snap(box_rect.w),
                    self.snap(box_rect.h),
                    rx,
                    rx,
                    back.hex(),
                    op_attr,
                    stroke_attr
                );
                text_col
            }
            LabelBacking::Halo => {
                let halo = if fg.luminance() < 0.3 {
                    Rgba::rgb(255, 255, 255)
                } else {
                    Rgba::rgb(11, 15, 25)
                };
                let text_col = self.ensure_text_contrast_tracked(
                    "look",
                    fg_field,
                    fg,
                    halo,
                    self.style.contrast_min,
                    size,
                    weight,
                    "adjusted halo label colour to meet contrast-min",
                );
                let halo_id = self.next_aux_id("cgsg-halo");
                let _ = write!(
                    out,
                    r#"<text id="{halo_id}" x="{:.2}" y="{:.2}" text-anchor="{anchor}" font-family="{}" font-size="{:.2}" font-weight="{}" fill="{}" stroke="{}" stroke-width="4.5" stroke-linejoin="round">{}</text>"#,
                    self.snap(x),
                    self.snap(baseline_y),
                    xml_escape(&self.body_family),
                    size,
                    weight,
                    halo.hex(),
                    halo.hex(),
                    xml_escape(text)
                );
                text_col
            }
        };
        let _ = write!(
            out,
            r#"<text x="{:.2}" y="{:.2}" text-anchor="{anchor}" font-family="{}" font-size="{:.2}" font-weight="{}" fill="{}">{}</text>"#,
            self.snap(x),
            self.snap(baseline_y),
            xml_escape(&self.body_family),
            size,
            weight,
            effective_fg.hex(),
            xml_escape(text)
        );
        (out, box_rect)
    }

    pub fn draw_elevation_rect(
        &mut self,
        rect: Rect,
        rx: f64,
        fill: Rgba,
        stroke: Option<(Rgba, f64)>,
    ) -> String {
        self.draw_elevation_split(rect, rx, fill, stroke, None)
    }

    pub fn draw_elevation_split(
        &mut self,
        rect: Rect,
        rx: f64,
        fill: Rgba,
        stroke: Option<(Rgba, f64)>,
        surface_id: Option<&str>,
    ) -> String {
        let mut out = String::new();
        if !self.style.rough {
            match self.style.elevation {
                Elevation::HardShadow => {
                    let (dx, dy, col) = if let Some(ps) = self.style.parsed_shadow {
                        (ps.dx, ps.dy, ps.color)
                    } else {
                        (
                            3.0,
                            3.0,
                            self.style.surface_alt.mix(self.style.border, 0.45),
                        )
                    };
                    let mut attrs = String::new();
                    let _ = write!(attrs, " fill=\"{}\"", col.hex());
                    if col.a < 255 {
                        let _ = write!(attrs, " fill-opacity=\"{:.3}\"", f64::from(col.a) / 255.0);
                    }
                    let elev_id = self.next_aux_id("cgsg-elev");
                    let _ = write!(
                        out,
                        r#"<rect id="{elev_id}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{:.2}" ry="{:.2}"{attrs}/>"#,
                        self.snap(rect.x + dx),
                        self.snap(rect.y + dy),
                        self.snap(rect.w),
                        self.snap(rect.h),
                        rx,
                        rx
                    );
                }
                Elevation::SoftShadow | Elevation::Glow => {
                    let fid = "cgsg-elev-shadow";
                    if !self.defs.iter().any(|d| d.contains(fid)) {
                        let (dx, dy, blur, col, op) = if let Some(ps) = self.style.parsed_shadow {
                            (
                                format!("{:.2}", ps.dx),
                                format!("{:.2}", ps.dy),
                                format!("{:.2}", (ps.blur * 0.5).max(0.5)),
                                ps.color.hex(),
                                format!("{:.3}", f64::from(ps.color.a) / 255.0),
                            )
                        } else if self.style.elevation == Elevation::Glow {
                            (
                                "0".to_owned(),
                                "0".to_owned(),
                                "4".to_owned(),
                                self.style.accent.hex(),
                                "0.35".to_owned(),
                            )
                        } else {
                            (
                                "0".to_owned(),
                                "3".to_owned(),
                                "4".to_owned(),
                                "#000000".to_owned(),
                                "0.18".to_owned(),
                            )
                        };
                        self.defs.push(format!(
                            r#"<filter id="{fid}" x="-15%" y="-15%" width="140%" height="140%"><feGaussianBlur in="SourceAlpha" stdDeviation="{blur}" result="blur"/><feOffset in="blur" dx="{dx}" dy="{dy}" result="off"/><feFlood flood-color="{col}" flood-opacity="{op}" result="col"/><feComposite in="col" in2="off" operator="in"/></filter>"#
                        ));
                    }
                    let elev_id = self.next_aux_id("cgsg-elev");
                    let _ = write!(
                        out,
                        r#"<g id="{elev_id}"><rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{:.2}" ry="{:.2}" fill="{}" filter="url(#{fid})"/></g>"#,
                        self.snap(rect.x),
                        self.snap(rect.y),
                        self.snap(rect.w),
                        self.snap(rect.h),
                        rx,
                        rx,
                        fill.hex()
                    );
                }
                _ => {}
            }
        }
        let eff_fill = if !self.style.rough && self.style.elevation == Elevation::Translucent {
            Rgba {
                a: ((f64::from(fill.a) * 0.86).round() as u8).max(16),
                ..fill
            }
        } else {
            fill
        };
        let emit_shape = |id_attr: &str, attrs: &str, buf: &mut String| {
            if self.style.geometry == Geometry::Sketch {
                let d =
                    sketch_rect_path(rect, (rect.x.to_bits() ^ rect.y.to_bits()).wrapping_add(1));
                let _ = write!(buf, r#"<path{id_attr} d="{d}"{attrs}/>"#);
            } else {
                let _ = write!(
                    buf,
                    r#"<rect{id_attr} x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{:.2}" ry="{:.2}"{attrs}/>"#,
                    self.snap(rect.x),
                    self.snap(rect.y),
                    self.snap(rect.w),
                    self.snap(rect.h),
                    rx,
                    rx
                );
            }
        };
        if let Some(surf_id) = surface_id {
            let fill_attrs = self.shape_attrs(Some(eff_fill), None, None, 0.0, DashStyle::Solid);
            emit_shape(&format!(r#" id="{surf_id}""#), &fill_attrs, &mut out);
            if let Some((sc, sw)) = stroke {
                let stroke_attrs =
                    self.shape_attrs(None, None, Some(sc), sw, self.style.border_style);
                emit_shape("", &stroke_attrs, &mut out);
            }
        } else {
            let (sc, sw) = match stroke {
                Some((c, w)) => (Some(c), w),
                None => (None, 0.0),
            };
            let attrs = self.shape_attrs(Some(eff_fill), None, sc, sw, self.style.border_style);
            emit_shape("", &attrs, &mut out);
        }
        out
    }

    pub fn snap(&self, v: f64) -> f64 {
        snap_geom(v, self.style.geometry)
    }

    /// What was drawn on the picture that lies at `picture`, without that picture and without a
    /// ground: `width` by `height` clear pixels to lay over the same picture elsewhere, such as
    /// over a film that goes on moving underneath.
    pub fn layer_png(
        &self,
        picture: Rect,
        (width, height): (u32, u32),
        fonts: &FontSet,
    ) -> Result<Layer> {
        let under = [r#"<rect id="cgsg-canvas-bg""#, r#"<g id="mark-picture""#];
        let drawn = self
            .body
            .iter()
            .filter(|part| !under.iter().any(|u| part.starts_with(u)))
            .map(String::as_str)
            .collect::<String>();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="{} {} {} {}"><defs>{}</defs>{drawn}</svg>"#,
            picture.x,
            picture.y,
            picture.w,
            picture.h,
            self.defs.concat(),
        );
        let (png, width, height) = self.convert_to_png(&svg, fonts)?;
        Ok(Layer { png, width, height })
    }

    pub fn finish_svg(&self) -> String {
        let mut svg = String::new();
        let fmt_dim = |v: f64| {
            let v = v.max(1.0);
            if (v - v.round()).abs() < 0.005 {
                format!("{}", v.round() as u32)
            } else {
                format!("{v:.2}")
            }
        };
        let w = fmt_dim(self.width);
        let h = fmt_dim(self.height);
        let _ = writeln!(
            svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {:.2} {:.2}">"#,
            self.width, self.height
        );
        if !self.defs.is_empty() {
            svg.push_str("  <defs>\n");
            for d in &self.defs {
                let _ = writeln!(svg, "    {d}");
            }
            svg.push_str("  </defs>\n");
        }
        for b in &self.body {
            let _ = writeln!(svg, "  {b}");
        }
        svg.push_str("</svg>\n");
        svg
    }

    pub fn convert_to_png(&self, svg: &str, fonts: &FontSet) -> Result<(Vec<u8>, u32, u32)> {
        let conv = SvgPng
            .convert(
                svg.as_bytes(),
                &Options {
                    width: None,
                    height: None,
                    fonts: None,
                    font_bytes: fonts.raw_bytes().to_vec(),
                },
            )
            .map_err(|r| Refusal::unavailable(format!("cgs-convert svg-png: {}", r.reason)))?;
        Ok((conv.bytes, conv.width, conv.height))
    }
}

pub fn canvas_height_for_aspect(aspect: Aspect, width: f64, content_height: f64) -> f64 {
    match aspect {
        Aspect::Auto => content_height.max(1.0),
        Aspect::Ratio(aw, ah) => (width * f64::from(ah) / f64::from(aw)).round().max(1.0),
    }
}

pub fn svg_id(prefix: &str, raw: &str) -> String {
    let mut out = format!("{prefix}-");
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' {
            out.push(ch);
        } else if ch == '_' {
            out.push_str("__");
        } else {
            let _ = write!(out, "_{:x}_", ch as u32);
        }
    }
    out
}

/// Finds an image `RenderInput` by explicit role or default `"picture"`/`"image"` or sole image input.
pub fn pick_image_input<'a>(
    inputs: &'a std::collections::BTreeMap<String, Vec<RenderInput>>,
    asked_role: Option<&str>,
) -> Result<&'a RenderInput> {
    let is_image = |b: &RenderInput| {
        matches!(
            b.media_type.as_str(),
            "image/png" | "image/jpeg" | "image/svg+xml"
        )
    };
    if let Some(role) = asked_role {
        let list = inputs.get(role).ok_or_else(|| {
            Refusal::invalid(format!(
                "input picture role {role:?} is missing from order.inputs; supply an image creation or blob under role {role:?}"
            ))
        })?;
        return list.iter().find(|b| is_image(b)).ok_or_else(|| {
            Refusal::invalid(format!(
                "input role {role:?} holds no PNG, JPEG, or SVG image"
            ))
        });
    }
    for default_role in ["picture", "image"] {
        if let Some(list) = inputs.get(default_role)
            && let Some(b) = list.iter().find(|b| is_image(b))
        {
            return Ok(b);
        }
    }
    let all_images: Vec<&RenderInput> = inputs.values().flatten().filter(|b| is_image(b)).collect();
    if all_images.len() == 1 {
        return Ok(all_images[0]);
    }
    Err(Refusal::invalid(
        "input picture missing: pass an image (PNG, JPEG, or SVG) in order.inputs under role \"picture\"",
    ))
}

/// Measures an embedded input image's dimensions (`pixels` if stated, or decoded from PNG/JPEG/SVG).
pub fn image_dimensions(blob: &RenderInput) -> Result<(u32, u32)> {
    if let Some(px) = blob.pixels
        && px.width > 0
        && px.height > 0
    {
        return Ok((px.width, px.height));
    }
    match blob.media_type.as_str() {
        "image/png" | "image/jpeg" | "image/webp" => {
            picture_size(&blob.bytes).map_err(|r| Refusal::invalid(r.reason))
        }
        "image/svg+xml" => {
            let opt = usvg::Options::default();
            let res = usvg::Resolvers::default();
            let tree = usvg::Tree::from_data(&blob.bytes, &opt, &res)
                .map_err(|e| Refusal::invalid(format!("invalid input SVG: {e}")))?;
            Ok((
                tree.size().width().round().max(1.0) as u32,
                tree.size().height().round().max(1.0) as u32,
            ))
        }
        other => Err(Refusal::invalid(format!(
            "unsupported input picture media type {other:?}; use image/png, image/jpeg, or image/svg+xml"
        ))),
    }
}

pub fn data_url_for(blob: &RenderInput) -> String {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&blob.bytes);
    format!("data:{};base64,{b64}", blob.media_type)
}

pub fn snap_geom(v: f64, geom: Geometry) -> f64 {
    if geom == Geometry::PixelGrid {
        v.round()
    } else {
        v
    }
}

pub(crate) fn glyph_coverage_alpha(font_size: f64, weight: u16) -> u8 {
    if weight >= 600 {
        if font_size < 12.0 {
            212
        } else if font_size < 16.0 {
            236
        } else {
            248
        }
    } else if font_size < 11.5 {
        186
    } else if font_size < 13.5 {
        205
    } else if font_size < 16.5 {
        228
    } else {
        242
    }
}

/// Shades `fg` toward black or white via `cgs-colour` until both its full-opacity WCAG 2
/// contrast and its rasterized thin-glyph contrast at `(font_size, weight)` clear `min_contrast`.
pub fn ensure_text_contrast(
    fg: Rgba,
    bg: Rgba,
    min_contrast: f64,
    font_size: f64,
    weight: u16,
) -> Rgba {
    let cov_a = glyph_coverage_alpha(font_size, weight);
    let holds = |c: Rgba| {
        contrast(c, bg) >= min_contrast
            && contrast(Rgba::new(c.r, c.g, c.b, cov_a), bg) >= min_contrast + 0.15
    };
    if holds(fg) {
        return fg;
    }
    let black = Rgba::rgb(0, 0, 0);
    let white = Rgba::rgb(255, 255, 255);
    let target = if contrast(Rgba::new(0, 0, 0, cov_a), bg)
        >= contrast(Rgba::new(255, 255, 255, cov_a), bg)
    {
        black
    } else {
        white
    };
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    for _ in 0..22 {
        let mid = 0.5 * (lo + hi);
        let cand = fg.mix(target, mid);
        if holds(cand) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let res = fg.mix(target, hi);
    if holds(res) { res } else { target }
}

/// Jointly contrasts a solid shape `fill` against `bg` and ensures interior text `ink` hits
/// `text_min` on `fill` at `(font_size, weight)`.
pub fn ensure_filled_text_pair(
    fill: Rgba,
    ink: Rgba,
    bg: Rgba,
    mark_min: f64,
    text_min: f64,
    font_size: f64,
    weight: u16,
) -> (Rgba, Rgba) {
    let mut f = ensure_contrast(fill, bg, mark_min);
    let mut t = ensure_text_contrast(ink, f, text_min, font_size, weight);
    let cov_a = glyph_coverage_alpha(font_size, weight);
    if contrast(Rgba::new(t.r, t.g, t.b, cov_a), f) >= text_min + 0.15 {
        return (f, t);
    }
    let primary_target = if ink.luminance() >= 0.5 {
        Rgba::rgb(0, 0, 0)
    } else {
        Rgba::rgb(255, 255, 255)
    };
    let secondary_target = if primary_target == Rgba::rgb(0, 0, 0) {
        Rgba::rgb(255, 255, 255)
    } else {
        Rgba::rgb(0, 0, 0)
    };
    for shift_target in [primary_target, secondary_target] {
        let mut found = false;
        for step in 1..=20 {
            let frac = f64::from(step) * 0.05;
            let cand_f = fill.mix(shift_target, frac);
            if contrast(cand_f, bg) < mark_min {
                continue;
            }
            let cand_t = ensure_text_contrast(ink, cand_f, text_min, font_size, weight);
            if contrast(Rgba::new(cand_t.r, cand_t.g, cand_t.b, cov_a), cand_f) >= text_min + 0.15 {
                f = cand_f;
                t = cand_t;
                found = true;
                break;
            }
        }
        if found {
            break;
        }
    }
    (f, t)
}

/// Picks a muted complement for single-series `highlightX` bars that keeps `min_contrast` against
/// `bg` and stays CVD-distinct (`min_cvd_oklab >= 0.075`) from `hl`.
pub fn pick_muted_highlight_complement(seed: Rgba, hl: Rgba, bg: Rgba, min_contrast: f64) -> Rgba {
    let base = ensure_contrast(seed, bg, min_contrast);
    if crate::style::min_cvd_oklab(base, hl) >= 0.075 {
        return base;
    }
    let mut best = (crate::style::min_cvd_oklab(base, hl), base);
    for target in [bg, Rgba::rgb(0, 0, 0), Rgba::rgb(255, 255, 255)] {
        for step in 1..=19 {
            let cand = seed.mix(target, f64::from(step) * 0.05);
            if contrast(cand, bg) + 0.01 < min_contrast {
                continue;
            }
            let s = crate::style::min_cvd_oklab(cand, hl);
            if s >= 0.075 {
                return cand;
            }
            if s > best.0 {
                best = (s, cand);
            }
        }
    }
    best.1
}

pub fn sketch_path_for_points(pts: &[[f64; 2]], closed: bool, seed: u64) -> String {
    if pts.is_empty() {
        return String::new();
    }
    let mut out = format!("M {:.2} {:.2}", pts[0][0], pts[0][1]);
    let count = if closed {
        pts.len()
    } else {
        pts.len().saturating_sub(1)
    };
    for i in 0..count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len < 2.0 {
            let _ = write!(out, " L {:.2} {:.2}", b[0], b[1]);
            continue;
        }
        let h = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add((i as u64).wrapping_mul(1442695040888963407) ^ 0x9e3779b97f4a7c15);
        let sign = if (h >> 63) == 0 { 1.0 } else { -1.0 };
        let amp = (len * 0.015).clamp(0.4, 1.4) * sign;
        let nx = -dy / len;
        let ny = dx / len;
        let mx = 0.5 * (a[0] + b[0]) + nx * amp;
        let my = 0.5 * (a[1] + b[1]) + ny * amp;
        let _ = write!(out, " Q {mx:.2} {my:.2} {:.2} {:.2}", b[0], b[1]);
    }
    if closed {
        out.push_str(" Z");
    }
    out
}

pub fn sketch_rect_path(rect: Rect, seed: u64) -> String {
    sketch_path_for_points(
        &[
            [rect.x, rect.y],
            [rect.right(), rect.y],
            [rect.right(), rect.bottom()],
            [rect.x, rect.bottom()],
        ],
        true,
        seed,
    )
}

pub const MAX_ADAPT_TYPE_BASE: f64 = 34.0;

pub struct TypeAdaptResult {
    pub style: ResolvedStyle,
    pub adjustments: Vec<ColourAdjustment>,
}

fn format_px(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0} px", v.round())
    } else {
        format!("{v:.1} px")
    }
}

fn format_steps(steps: &[f64]) -> String {
    let parts: Vec<String> = steps.iter().map(|&v| format_px(v)).collect();
    format!("[{}]", parts.join(", "))
}

pub fn adapt_style_for_narrowest<F>(
    style: &ResolvedStyle,
    canvas_w: f64,
    narrowest_width: Option<u32>,
    min_font_fn: F,
) -> Result<TypeAdaptResult>
where
    F: Fn(&ResolvedStyle) -> f64,
{
    let Some(nw) = narrowest_width else {
        return Ok(TypeAdaptResult {
            style: style.clone(),
            adjustments: Vec::new(),
        });
    };
    let canvas_w = canvas_w.max(1.0);
    let nw_f = f64::from(nw);
    let scale = (nw_f / canvas_w).min(1.0);
    let cur_sf = min_font_fn(style);
    if cur_sf * scale + 0.05 >= 9.0 {
        return Ok(TypeAdaptResult {
            style: style.clone(),
            adjustments: Vec::new(),
        });
    }

    let scale_with = |factor: f64| -> ResolvedStyle {
        let mut s = style.clone();
        s.type_base = style.type_base * factor;
        if let Some(steps) = &style.type_steps {
            s.type_steps = Some(steps.iter().map(|v| v * factor).collect());
        }
        s
    };

    let base_val = style.type_base.max(1.0);
    let max_factor = (MAX_ADAPT_TYPE_BASE / base_val).max(1.0);
    let max_style = scale_with(max_factor);
    let max_sf = min_font_fn(&max_style);
    if max_factor <= 1.0001 || max_sf * scale + 0.05 < 9.0 {
        let limit_sf = if max_factor > 1.0001 { max_sf } else { cur_sf };
        let serve_w = (9.0 * canvas_w / limit_sf.max(0.1)).ceil() as u32;
        return Err(Refusal::invalid(format!(
            "text ({limit_sf:.1} px at max {MAX_ADAPT_TYPE_BASE:.0} px type-base in {canvas_w:.0} px SVG) shrinks below 9.0 px at narrowestWidth {nw} px; smallest serviceable width is {serve_w} px"
        )));
    }

    // Binary search the smallest uniform scale factor so every look step maintains its exact ratio.
    let mut lo = 1.0_f64;
    let mut hi = max_factor;
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if min_font_fn(&scale_with(mid)) * scale >= 9.2 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let factor_hi = if min_font_fn(&scale_with(hi)) * scale + 0.05 >= 9.0 {
        hi
    } else {
        max_factor
    };
    let rounded_base =
        ((style.type_base * factor_hi * 10.0).ceil() / 10.0).min(MAX_ADAPT_TYPE_BASE);
    let cand_factor = rounded_base / base_val;
    let applied_factor = if min_font_fn(&scale_with(cand_factor)) * scale + 0.05 >= 9.0 {
        cand_factor
    } else {
        factor_hi
    };
    let adapted = scale_with(applied_factor);
    let mut adjustments = Vec::new();
    if applied_factor > 1.0001 {
        let reason = format!(
            "enlarged uniformly by {applied_factor:.3}x so smallest text stays readable at narrowestWidth {nw} px in {canvas_w:.0} px SVG"
        );
        if style.type_base_explicit {
            adjustments.push(ColourAdjustment {
                category: "look".to_owned(),
                field: "type-base".to_owned(),
                requested: format_px(style.type_base),
                rendered: format_px(adapted.type_base),
                reason: reason.clone(),
            });
        }
        if let (Some(req_steps), Some(ren_steps)) = (&style.type_steps, &adapted.type_steps) {
            adjustments.push(ColourAdjustment {
                category: "look".to_owned(),
                field: "type-steps".to_owned(),
                requested: format_steps(req_steps),
                rendered: format_steps(ren_steps),
                reason,
            });
        }
    }
    Ok(TypeAdaptResult {
        style: adapted,
        adjustments,
    })
}

pub fn sync_type_adjustment_width(adjustments: &mut [ColourAdjustment], final_w: f64) {
    for adj in adjustments {
        if adj.category == "look"
            && matches!(adj.field.as_str(), "type-base" | "type-steps")
            && let Some((prefix, _)) = adj.reason.rsplit_once(" in ")
        {
            adj.reason = format!("{prefix} in {final_w:.0} px SVG");
        }
    }
}

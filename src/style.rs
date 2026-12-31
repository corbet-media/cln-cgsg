//! What a graphic looks like: the description (`cdsg`, `cdsl`) read once, for every kind.
//!
//! No usual value is written here. What nobody says comes from `cds` through its door, or from the
//! copy in `usual.json`. Only what depends on the kind that is drawn (the grid of an icon, the
//! lines on a picture) belongs to this kitchen: [`OfTheKind`].

use std::collections::BTreeMap;

use cgs::descriptions::{EntryView, FieldAdjustment, MadeNotFollowed, Uses};
use cgs::door::Usual;
use cgs::noun::PersonNote;
use cgs::{Refusal, Result};
use cgs_colour::{Rgba, contrast};
pub use cgs_design::min_cvd_oklab;
use cgs_design::number::{Compact, Form, Habit, Numbers};
use cgs_design::{
    APART, DesignReader, MarkRules, Palette, PaletteOptions, Spacing, SurfaceStyle, Typography,
    told_apart,
};
use cgs_tone::{ExampleWordsRef, FieldInput, Tone};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};

mod rgba_serde {
    use super::*;
    pub fn serialize<S: Serializer>(c: &Rgba, s: S) -> std::result::Result<S::Ok, S::Error> {
        [c.r, c.g, c.b, c.a].serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Rgba, D::Error> {
        let [r, g, b, a] = <[u8; 4]>::deserialize(d)?;
        Ok(Rgba::new(r, g, b, a))
    }
}

mod rgba_vec_serde {
    use super::*;
    pub fn serialize<S: Serializer>(v: &[Rgba], s: S) -> std::result::Result<S::Ok, S::Error> {
        let rows: Vec<[u8; 4]> = v.iter().map(|c| [c.r, c.g, c.b, c.a]).collect();
        rows.serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<Vec<Rgba>, D::Error> {
        let rows = Vec::<[u8; 4]>::deserialize(d)?;
        Ok(rows
            .into_iter()
            .map(|[r, g, b, a]| Rgba::new(r, g, b, a))
            .collect())
    }
}

use crate::brief::{FlowDirection, KIND_CARD, KIND_DIAGRAM, KIND_ICON, KIND_MARKUP};
use crate::usual;

fn parse_rgba(raw: &str) -> Result<Rgba> {
    Rgba::parse(raw).map_err(|e| Refusal::invalid(e.0))
}

/// The name of the look when no entry is given: only usual values.
pub const NEUTRAL_LOOK_NAME: &str = "cgsg-neutral-light";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Geometry {
    Geometric,
    PixelGrid,
    CrispEdges,
    Sketch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaintMode {
    Outline,
    Solid,
    OutlinedFill,
    Gradient,
    Patterned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColourStrategy {
    AccentHighlight,
    MultiSeries,
    TwoTone,
    Monochrome,
    Achromatic,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColourAdjustment {
    pub category: String,
    pub field: String,
    pub requested: String,
    pub rendered: String,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Polarity {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CanvasGround {
    Transparent,
    LookGround,
    LookSurface,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LabelPlacement {
    Direct,
    Callout,
    Legend,
    Mixed,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LabelBacking {
    None,
    Pill,
    Box,
    Scrim,
    Halo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TitleAlign {
    Left,
    Centre,
    Right,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceLine {
    FooterLeft,
    FooterSplit,
    Omitted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LegendPosition {
    Top,
    Bottom,
    Left,
    Right,
    Inside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumberFormat {
    GroupedFrom10k,
    CompactSi,
    Grouped,
    Plain,
    Scientific,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gridlines {
    None,
    ValueAxis,
    CategoryAxis,
    Both,
    MajorAndMinor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ticks {
    None,
    Outside,
    Inside,
    Cross,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZeroBaseline {
    AlwaysForLength,
    Always,
    DataRange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurveInterpolation {
    Linear,
    Monotone,
    Step,
    Cardinal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointMarkers {
    None,
    All,
    EndpointsOnly,
    Sparse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectorRouting {
    Orthogonal,
    StepRounded,
    Curved,
    Straight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arrowhead {
    SolidTriangle,
    OpenChevron,
    Dot,
    Diamond,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeShape {
    Rectangle,
    Pill,
    Circle,
    Diamond,
    PlainLabel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContainerStyle {
    OutlinedBand,
    FilledZone,
    DashedBoundary,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineCap {
    Butt,
    Round,
    Square,
}

impl LineCap {
    pub fn svg(self) -> &'static str {
        match self {
            LineCap::Butt => "butt",
            LineCap::Round => "round",
            LineCap::Square => "square",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineJoin {
    Miter,
    Round,
    Bevel,
}

impl LineJoin {
    pub fn svg(self) -> &'static str {
        match self {
            LineJoin::Miter => "miter",
            LineJoin::Round => "round",
            LineJoin::Bevel => "bevel",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DashStyle {
    Solid,
    Dashed,
    Dotted,
    DashDot,
}

impl DashStyle {
    pub fn svg_dasharray(self, stroke_w: f64) -> Option<String> {
        let w = stroke_w.max(1.0);
        match self {
            DashStyle::Solid => None,
            DashStyle::Dashed => Some(format!("{:.2} {:.2}", w * 3.0, w * 2.0)),
            DashStyle::Dotted => Some(format!("{:.2} {:.2}", w * 0.8, w * 2.0)),
            DashStyle::DashDot => Some(format!(
                "{:.2} {:.2} {:.2} {:.2}",
                w * 3.5,
                w * 1.8,
                w * 0.8,
                w * 1.8
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aspect {
    Ratio(u32, u32),
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfacePattern {
    None,
    Dots,
    Grid,
    Lines,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Elevation {
    Flat,
    Hairline,
    Tonal,
    SoftShadow,
    HardShadow,
    Glow,
    Translucent,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParsedShadow {
    pub dx: f64,
    pub dy: f64,
    pub blur: f64,
    #[serde(with = "rgba_serde")]
    pub color: Rgba,
}

/// The brand's logo on a card: what the drawing needs beside the file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CardLogo {
    /// The brand's name, as the picture's alternative text.
    pub alt: String,
    /// Width over height, as the file says it.
    pub aspect: f64,
    /// The brand's smallest height in px.
    pub min_height: Option<f64>,
    /// The brand's free space around the mark, in mark heights.
    pub clear_space: Option<f64>,
}

/// Complete resolved visual tokens for rendering a graphic.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResolvedStyle {
    pub description_name: String,
    #[serde(skip)]
    pub used_fields: BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    pub not_followed: Vec<MadeNotFollowed>,
    // What a card shows of the brand (cdsb)
    #[serde(skip)]
    pub brand_name: Option<String>,
    #[serde(skip)]
    pub mark_rules: MarkRules,
    /// Set by the generator where the design holds a logo file for a card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<CardLogo>,
    /// The language numbers are written in: the order's, else the tone's; `None` is English. In
    /// the plan, so that the tool writes them as the generator reads them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    // Look tokens (cdsl)
    pub polarity: Polarity,
    #[serde(with = "rgba_serde")]
    pub ground: Rgba,
    #[serde(with = "rgba_serde")]
    pub surface: Rgba,
    #[serde(with = "rgba_serde")]
    pub surface_alt: Rgba,
    #[serde(with = "rgba_serde")]
    pub ink: Rgba,
    #[serde(with = "rgba_serde")]
    pub ink_muted: Rgba,
    #[serde(with = "rgba_serde")]
    pub accent: Rgba,
    #[serde(with = "rgba_serde")]
    pub accent_ink: Rgba,
    #[serde(with = "rgba_serde")]
    pub border: Rgba,
    #[serde(with = "rgba_vec_serde")]
    pub palette: Vec<Rgba>,
    #[serde(with = "rgba_serde")]
    pub info: Rgba,
    #[serde(with = "rgba_serde")]
    pub success: Rgba,
    #[serde(with = "rgba_serde")]
    pub warning: Rgba,
    #[serde(with = "rgba_serde")]
    pub danger: Rgba,
    pub contrast_min: f64,
    pub display_face: Vec<String>,
    pub body_face: Vec<String>,
    pub mono_face: Vec<String>,
    pub mono_face_explicit: bool,
    pub type_base: f64,
    pub type_base_explicit: bool,
    pub type_ratio: f64,
    pub type_steps: Option<Vec<f64>>,
    pub weight_display: u16,
    pub weight_body: u16,
    pub line_height: f64,
    pub line_height_display: f64,
    pub tracking_display: f64,
    pub border_width: f64,
    pub border_style: DashStyle,
    pub pattern: SurfacePattern,
    pub elevation: Elevation,
    pub shadow: Option<String>,
    pub parsed_shadow: Option<ParsedShadow>,
    pub space_base: f64,
    pub space_steps: Option<Vec<f64>>,
    // Graphic tokens (cdsg)
    pub geometry: Geometry,
    pub paint: PaintMode,
    pub paint_explicit: bool,
    pub stroke_width: f64,
    pub stroke_width_explicit: bool,
    pub radius: f64,
    pub colour_strategy: ColourStrategy,
    pub canvas_ground: CanvasGround,
    pub mark_contrast_min: f64,
    pub label_placement: LabelPlacement,
    pub label_backing: LabelBacking,
    pub label_backing_explicit: bool,
    pub title_align: TitleAlign,
    pub source_line: SourceLine,
    pub legend_position: LegendPosition,
    pub number_format: NumberFormat,
    pub spines: Vec<String>,
    pub gridlines: Gridlines,
    pub ticks: Ticks,
    pub zero_baseline: ZeroBaseline,
    pub curve_interpolation: CurveInterpolation,
    pub point_markers: PointMarkers,
    pub connector_routing: ConnectorRouting,
    pub arrowhead: Arrowhead,
    pub node_shape: NodeShape,
    pub flow_direction: FlowDirection,
    pub container_style: ContainerStyle,
    pub line_cap: LineCap,
    pub line_join: LineJoin,
    pub dash_style: DashStyle,
    pub fill_opacity: f64,
    pub fill_opacity_explicit: bool,
    pub canvas_width: f64,
    pub canvas_width_explicit: bool,
    pub aspect: Aspect,
    pub padding: f64,
    pub padding_explicit: bool,
    pub element_gap: f64,
    pub rough: bool,
}

/// What a kind brings along because of what it is; everything else that nobody says is usual.
struct OfTheKind {
    canvas_width: Option<f64>,
    padding: Option<f64>,
    aspect: Option<Aspect>,
    stroke_width: Option<f64>,
    element_gap: Option<f64>,
    canvas_ground: Option<CanvasGround>,
    label_backing: Option<LabelBacking>,
    paint: PaintMode,
}

impl OfTheKind {
    fn new(kind: &str) -> Self {
        let plain = Self {
            canvas_width: None,
            padding: None,
            aspect: None,
            stroke_width: None,
            element_gap: None,
            canvas_ground: None,
            label_backing: None,
            paint: PaintMode::Solid,
        };
        match kind {
            // Icon sets are drawn on a square of 24 with a line of 2 and a free edge of 1.
            KIND_ICON => Self {
                canvas_width: Some(24.0),
                padding: Some(1.0),
                aspect: Some(Aspect::Ratio(1, 1)),
                stroke_width: Some(2.0),
                element_gap: Some(2.0),
                paint: PaintMode::Outline,
                ..plain
            },
            // Lines and words that lie on a picture: they need weight and something behind them,
            // and the picture stays as large as it is.
            KIND_MARKUP => Self {
                canvas_width: Some(1000.0),
                padding: Some(0.0),
                stroke_width: Some(4.0),
                canvas_ground: Some(CanvasGround::Transparent),
                label_backing: Some(LabelBacking::Pill),
                paint: PaintMode::Outline,
                ..plain
            },
            KIND_DIAGRAM => Self {
                paint: PaintMode::OutlinedFill,
                ..plain
            },
            _ => plain,
        }
    }
}

/// The said value of a choice, if it was said.
fn said<T: Copy>(reader: &mut DesignReader<'_>, field: &str, values: &[(&str, T)]) -> Option<T> {
    let names: Vec<&str> = values.iter().map(|(name, _)| *name).collect();
    let name = reader.opt_choice(&[field], &names)?;
    values.iter().find(|(id, _)| *id == name).map(|(_, v)| *v)
}

/// The said value of a choice, else the usual one, else the first.
fn choose<T: Copy>(reader: &mut DesignReader<'_>, field: &str, values: &[(&str, T)]) -> T {
    let names: Vec<&str> = values.iter().map(|(name, _)| *name).collect();
    let name = reader.choice(&[field], &names, names[0]);
    let found = values.iter().find(|(id, _)| *id == name);
    found.map_or(values[0].1, |(_, v)| *v)
}

/// A length in pixels: the said one, else what the kind brings, else the usual one.
fn length(reader: &mut DesignReader<'_>, field: &str, min: f64, of_the_kind: Option<f64>) -> f64 {
    let fallback = of_the_kind.unwrap_or_else(|| reader.usual_number(field, min));
    reader
        .opt_number(&[field], Some("px"), Some(min), None)
        .unwrap_or(fallback)
}

/// The ratios `cds` knows.
const ASPECTS: &[&str] = &["auto", "1:1", "4:3", "16:9", "3:2", "4:5", "9:16"];

const LABEL_BACKINGS: &[(&str, LabelBacking)] = &[
    ("none", LabelBacking::None),
    ("pill", LabelBacking::Pill),
    ("box", LabelBacking::Box),
    ("scrim", LabelBacking::Scrim),
    ("halo", LabelBacking::Halo),
];

const CANVAS_GROUNDS: &[(&str, CanvasGround)] = &[
    ("look-ground", CanvasGround::LookGround),
    ("look-surface", CanvasGround::LookSurface),
    ("transparent", CanvasGround::Transparent),
];

const NUMBER_FORMATS: &[(&str, NumberFormat)] = &[
    ("grouped", NumberFormat::Grouped),
    ("compact-si", NumberFormat::CompactSi),
    ("plain", NumberFormat::Plain),
    ("scientific", NumberFormat::Scientific),
];

const LINE_STYLES: &[(&str, DashStyle)] = &[
    ("solid", DashStyle::Solid),
    ("dashed", DashStyle::Dashed),
    ("dotted", DashStyle::Dotted),
    ("dash-dot", DashStyle::DashDot),
];

impl ResolvedStyle {
    /// The colour of the card itself, set off from a canvas that is a surface already.
    pub fn card_fill(&self) -> Rgba {
        if self.canvas_ground == CanvasGround::LookSurface {
            self.surface_alt
        } else {
            self.surface
        }
    }

    /// No logo is drawn: what the brand asks of one was not followed by anything.
    pub fn forget_mark_rules(&mut self) {
        if let Some(fields) = self.used_fields.get_mut("brand") {
            fields.retain(|field| field != "clear-space" && field != "min-size-px");
            if fields.is_empty() {
                self.used_fields.remove("brand");
            }
        }
    }

    /// How this kind looks when nobody says anything.
    pub fn neutral(kind: &str, rough: bool) -> Self {
        Self::resolve(kind, rough, &BTreeMap::new(), &[], usual::copy())
            .expect("the usual values fit each other")
    }

    /// Reads the description of `kind`: what the entries say, else what `usual` says.
    pub fn resolve(
        kind: &str,
        rough: bool,
        entries: &BTreeMap<String, EntryView>,
        person_words: &[PersonNote],
        usual: &Usual,
    ) -> Result<Self> {
        let uses = Uses::from_toml(crate::generator::USES_TOML)?;
        let usual = usual.or(usual::copy());
        let mut description =
            DesignReader::new(entries, person_words, Some(&uses)).with_usual(usual);
        description.delegate_category("tone");
        // Only a card has a place for the brand; the other kinds say nothing about it.
        if kind != KIND_CARD {
            description.delegate_category("brand");
        }
        let reader = &mut description;
        let (brand_name, mark_rules) = if kind == KIND_CARD {
            (
                reader.text(&["brand.display-name"]),
                MarkRules::on_screen(reader),
            )
        } else {
            (None, MarkRules::default())
        };

        let own = OfTheKind::new(kind);
        reader.reference(&["graphic.look"], "look", false);
        let colours = Palette::read(
            reader,
            PaletteOptions {
                allow_substrate: false,
                graphic_polarity_fallback: true,
                graphic_overrides_look_polarity: false,
            },
        );
        // An icon carries no text, so what text needs is no contradiction there.
        if kind != KIND_ICON {
            colours.refuse_contradictions()?;
        }
        let letters = Typography::read(reader, None);
        let spacing = Spacing::read(reader);
        let surface = SurfaceStyle::read(reader);
        let parsed_shadow = match surface.shadow.as_deref().map(str::trim) {
            None => None,
            Some(none) if none.eq_ignore_ascii_case("none") => None,
            Some(shadow) => parse_css_shadow(shadow, Rgba::new(0, 0, 0, 46))
                .inspect_err(|reason| reader.reject_used("look", "shadow", reason))
                .ok(),
        };

        let paint = said(
            reader,
            "graphic.paint",
            &[
                ("outline", PaintMode::Outline),
                ("solid", PaintMode::Solid),
                ("outlined-fill", PaintMode::OutlinedFill),
                ("gradient", PaintMode::Gradient),
                ("patterned", PaintMode::Patterned),
            ],
        );
        let label_backing = said(reader, "graphic.label-backing", LABEL_BACKINGS);
        let canvas_ground = said(reader, "graphic.canvas-ground", CANVAS_GROUNDS);
        let number_format = said(reader, "graphic.number-format", NUMBER_FORMATS);
        let ratio = reader
            .opt_open_choice(&["graphic.aspect"], ASPECTS)
            .and_then(|ratio| {
                parse_aspect(ratio.as_str())
                    .inspect_err(|e| reader.reject_used("graphic", "aspect", &e.reason))
                    .ok()
            });
        let spines = reader.choices(
            &["graphic.spines"],
            &["bottom", "left", "top", "right"],
            true,
            &["bottom"],
        );

        let mut s = Self {
            description_name: reader
                .first_description_name(&["graphic", "look"], NEUTRAL_LOOK_NAME),
            used_fields: BTreeMap::new(),
            not_followed: Vec::new(),
            brand_name,
            mark_rules,
            logo: None,
            language: None,
            polarity: match colours.polarity {
                cgs_design::Polarity::Dark => Polarity::Dark,
                _ => Polarity::Light,
            },
            ground: colours.ground,
            surface: colours.surface,
            surface_alt: colours.surface_alt,
            ink: colours.ink,
            ink_muted: colours.ink_muted,
            accent: colours.accent,
            accent_ink: colours.accent_ink,
            border: colours.border,
            palette: colours.series.clone(),
            info: colours.info,
            success: colours.success,
            warning: colours.warning,
            danger: colours.danger,
            contrast_min: colours.contrast_min,
            display_face: letters.display_face,
            body_face: letters.body_face,
            mono_face: letters.mono_face,
            mono_face_explicit: reader.followed("look.mono-face"),
            type_base: letters.type_base_px,
            type_base_explicit: reader.followed("look.type-base"),
            type_ratio: letters.type_ratio,
            type_steps: letters.type_steps_px,
            weight_display: letters.weight_display as u16,
            weight_body: letters.weight_body as u16,
            line_height: letters.line_height,
            line_height_display: letters.line_height_display,
            tracking_display: letters.tracking_display_em,
            border_width: surface.border_width_px,
            border_style: line_style(&surface.border_style),
            pattern: match surface.pattern.as_str() {
                "dots" => SurfacePattern::Dots,
                "grid" => SurfacePattern::Grid,
                "lines" => SurfacePattern::Lines,
                _ => SurfacePattern::None,
            },
            elevation: match surface.elevation.as_str() {
                "hairline" => Elevation::Hairline,
                "tonal" => Elevation::Tonal,
                "soft-shadow" => Elevation::SoftShadow,
                "hard-shadow" => Elevation::HardShadow,
                "glow" => Elevation::Glow,
                "translucent" => Elevation::Translucent,
                _ => Elevation::Flat,
            },
            shadow: surface.shadow.clone(),
            parsed_shadow,
            space_base: spacing.base_px,
            space_steps: spacing.steps.clone(),
            geometry: choose(
                reader,
                "graphic.geometry",
                &[
                    ("geometric", Geometry::Geometric),
                    ("pixel-grid", Geometry::PixelGrid),
                    ("crisp-edges", Geometry::CrispEdges),
                    ("sketch", Geometry::Sketch),
                ],
            ),
            paint: paint.unwrap_or(own.paint),
            paint_explicit: paint.is_some(),
            stroke_width: length(reader, "graphic.stroke-width", 0.0, own.stroke_width),
            stroke_width_explicit: reader.followed("graphic.stroke-width"),
            radius: surface.radius_px,
            colour_strategy: choose(
                reader,
                "graphic.colour-strategy",
                &[
                    ("multi-series", ColourStrategy::MultiSeries),
                    ("accent-highlight", ColourStrategy::AccentHighlight),
                    ("two-tone", ColourStrategy::TwoTone),
                    ("monochrome", ColourStrategy::Monochrome),
                    ("achromatic", ColourStrategy::Achromatic),
                ],
            ),
            canvas_ground: canvas_ground
                .or(own.canvas_ground)
                .unwrap_or_else(|| choose(reader, "graphic.canvas-ground", CANVAS_GROUNDS)),
            mark_contrast_min: colours.mark_contrast_min,
            label_placement: choose(
                reader,
                "graphic.label-placement",
                &[
                    ("direct", LabelPlacement::Direct),
                    ("callout", LabelPlacement::Callout),
                    ("legend", LabelPlacement::Legend),
                    ("mixed", LabelPlacement::Mixed),
                    ("none", LabelPlacement::None),
                ],
            ),
            label_backing: label_backing
                .or(own.label_backing)
                .unwrap_or_else(|| choose(reader, "graphic.label-backing", LABEL_BACKINGS)),
            label_backing_explicit: label_backing.is_some(),
            title_align: choose(
                reader,
                "graphic.title-align",
                &[
                    ("left", TitleAlign::Left),
                    ("centre", TitleAlign::Centre),
                    ("right", TitleAlign::Right),
                    ("none", TitleAlign::None),
                ],
            ),
            source_line: choose(
                reader,
                "graphic.source-line",
                &[
                    ("footer-split", SourceLine::FooterSplit),
                    ("footer-left", SourceLine::FooterLeft),
                    ("omitted", SourceLine::Omitted),
                ],
            ),
            legend_position: choose(
                reader,
                "graphic.legend-position",
                &[
                    ("top", LegendPosition::Top),
                    ("bottom", LegendPosition::Bottom),
                    ("left", LegendPosition::Left),
                    ("right", LegendPosition::Right),
                    ("inside", LegendPosition::Inside),
                ],
            ),
            // Unless a description says "grouped", a year on an axis stays 2026.
            number_format: number_format.unwrap_or_else(|| {
                match choose(reader, "graphic.number-format", NUMBER_FORMATS) {
                    NumberFormat::Grouped => NumberFormat::GroupedFrom10k,
                    other => other,
                }
            }),
            spines,
            gridlines: choose(
                reader,
                "graphic.gridlines",
                &[
                    ("value-axis", Gridlines::ValueAxis),
                    ("none", Gridlines::None),
                    ("category-axis", Gridlines::CategoryAxis),
                    ("both", Gridlines::Both),
                    ("major-and-minor", Gridlines::MajorAndMinor),
                ],
            ),
            ticks: choose(
                reader,
                "graphic.ticks",
                &[
                    ("none", Ticks::None),
                    ("outside", Ticks::Outside),
                    ("inside", Ticks::Inside),
                    ("cross", Ticks::Cross),
                ],
            ),
            zero_baseline: choose(
                reader,
                "graphic.zero-baseline",
                &[
                    ("always-for-length", ZeroBaseline::AlwaysForLength),
                    ("always", ZeroBaseline::Always),
                    ("data-range", ZeroBaseline::DataRange),
                ],
            ),
            curve_interpolation: choose(
                reader,
                "graphic.curve-interpolation",
                &[
                    ("linear", CurveInterpolation::Linear),
                    ("monotone", CurveInterpolation::Monotone),
                    ("step", CurveInterpolation::Step),
                    ("cardinal", CurveInterpolation::Cardinal),
                ],
            ),
            point_markers: choose(
                reader,
                "graphic.point-markers",
                &[
                    ("sparse", PointMarkers::Sparse),
                    ("none", PointMarkers::None),
                    ("all", PointMarkers::All),
                    ("endpoints-only", PointMarkers::EndpointsOnly),
                ],
            ),
            connector_routing: choose(
                reader,
                "graphic.connector-routing",
                &[
                    ("step-rounded", ConnectorRouting::StepRounded),
                    ("orthogonal", ConnectorRouting::Orthogonal),
                    ("curved", ConnectorRouting::Curved),
                    ("straight", ConnectorRouting::Straight),
                ],
            ),
            arrowhead: choose(
                reader,
                "graphic.arrowhead",
                &[
                    ("solid-triangle", Arrowhead::SolidTriangle),
                    ("open-chevron", Arrowhead::OpenChevron),
                    ("dot", Arrowhead::Dot),
                    ("diamond", Arrowhead::Diamond),
                    ("none", Arrowhead::None),
                ],
            ),
            node_shape: choose(
                reader,
                "graphic.node-shape",
                &[
                    ("rectangle", NodeShape::Rectangle),
                    ("pill", NodeShape::Pill),
                    ("circle", NodeShape::Circle),
                    ("diamond", NodeShape::Diamond),
                    ("plain-label", NodeShape::PlainLabel),
                ],
            ),
            flow_direction: choose(
                reader,
                "graphic.flow-direction",
                &[
                    ("left-to-right", FlowDirection::LeftToRight),
                    ("top-to-bottom", FlowDirection::TopToBottom),
                    ("right-to-left", FlowDirection::RightToLeft),
                    ("bottom-to-top", FlowDirection::BottomToTop),
                ],
            ),
            container_style: choose(
                reader,
                "graphic.container-style",
                &[
                    ("outlined-band", ContainerStyle::OutlinedBand),
                    ("filled-zone", ContainerStyle::FilledZone),
                    ("dashed-boundary", ContainerStyle::DashedBoundary),
                    ("none", ContainerStyle::None),
                ],
            ),
            line_cap: choose(
                reader,
                "graphic.line-cap",
                &[
                    ("round", LineCap::Round),
                    ("butt", LineCap::Butt),
                    ("square", LineCap::Square),
                ],
            ),
            line_join: choose(
                reader,
                "graphic.line-join",
                &[
                    ("round", LineJoin::Round),
                    ("miter", LineJoin::Miter),
                    ("bevel", LineJoin::Bevel),
                ],
            ),
            dash_style: match &surface.dash_style {
                Some(said) => line_style(said),
                None => choose(reader, "graphic.dash-style", LINE_STYLES),
            },
            fill_opacity: colours.fill_opacity / 100.0,
            fill_opacity_explicit: reader.followed("graphic.fill-opacity"),
            canvas_width: length(reader, "graphic.canvas-width", 1.0, own.canvas_width),
            canvas_width_explicit: reader.followed("graphic.canvas-width"),
            aspect: match ratio.or(own.aspect) {
                Some(aspect) => aspect,
                None => parse_aspect(&reader.choice(&["graphic.aspect"], ASPECTS, "auto"))?,
            },
            padding: length(reader, "graphic.padding", 0.0, own.padding),
            padding_explicit: reader.followed("graphic.padding"),
            element_gap: length(reader, "graphic.element-gap", 0.0, own.element_gap),
            rough,
        };
        let record = description.finish();
        s.used_fields = record.used_fields;
        s.not_followed = record.not_followed;
        if rough {
            s.keep_plain();
        }
        Ok(s)
    }

    /// A first try is drawn without what costs time or hides a fault.
    fn keep_plain(&mut self) {
        self.paint = match self.paint {
            PaintMode::Gradient | PaintMode::Patterned => PaintMode::OutlinedFill,
            other => other,
        };
        self.elevation = Elevation::Flat;
        self.shadow = None;
        self.parsed_shadow = None;
        self.pattern = SurfacePattern::None;
        self.curve_interpolation = CurveInterpolation::Linear;
        if self.connector_routing == ConnectorRouting::Curved {
            self.connector_routing = ConnectorRouting::Orthogonal;
        }
    }

    /// Takes the language the graphic is written in: the order's, else the tone's.
    pub fn take_language(&mut self, order_language: Option<&str>, tone: &Tone) {
        let said = tone.language_tag.as_ref().and_then(|s| s.as_value());
        self.language = order_language.map(str::to_owned).or_else(|| said.cloned());
    }

    /// Resolves followed `cdst` (`tone`) fields via `cgs-tone`, forwarding overridden
    /// `language-tag` and unfollowed field entries without duplicating `cgs-tone`.
    pub fn resolve_tone_entry(
        entries: &BTreeMap<String, EntryView>,
        order_language: Option<&str>,
        uses: &Uses,
    ) -> (Tone, Vec<String>, Vec<MadeNotFollowed>) {
        let Some(tone_entry) = entries.get("tone") else {
            return (Tone::default(), Vec::new(), Vec::new());
        };
        let followed_tone = uses.category.get("tone");
        let inputs = tone_entry
            .fields
            .iter()
            .filter(|f| followed_tone.is_some_and(|m| m.contains_key(f.id.as_str())))
            .map(|f| FieldInput {
                id: &f.id,
                value: f.value.as_ref(),
                example: f.example.as_ref().map(|ex| ExampleWordsRef {
                    id: &ex.id,
                    level: &ex.level,
                    note: &ex.note,
                }),
            });
        let mut read = Tone::read(inputs);
        let mut not_followed: Vec<MadeNotFollowed> = read
            .not_followed
            .into_iter()
            .map(|nf| MadeNotFollowed {
                category: "tone".to_owned(),
                field: nf.field,
                value: nf.value,
                reason: nf.reason,
            })
            .collect();
        for f in &tone_entry.fields {
            if !followed_tone.is_some_and(|m| m.contains_key(f.id.as_str())) {
                continue;
            }
            if let Some(ex) = &f.example {
                if f.id == "language-tag" && order_language.is_some() {
                    continue;
                }
                read.used_fields.retain(|u| u != &f.id);
                not_followed.push(MadeNotFollowed {
                    category: "tone".to_owned(),
                    field: f.id.clone(),
                    value: json!({ "example": ex.id }),
                    reason: "code-only generator cannot follow example-only tone field".to_owned(),
                });
            }
        }
        if order_language.is_some() && read.tone.language_tag.is_some() {
            read.used_fields.retain(|f| f != "language-tag");
            let raw_val = tone_entry
                .field("language-tag")
                .and_then(|f| {
                    f.value
                        .clone()
                        .or_else(|| f.example.as_ref().map(|ex| json!({ "example": ex.id })))
                })
                .unwrap_or(Value::Null);
            not_followed.push(MadeNotFollowed {
                category: "tone".to_owned(),
                field: "language-tag".to_owned(),
                value: raw_val,
                reason: "overridden by order.language".to_owned(),
            });
        }
        (read.tone, read.used_fields, not_followed)
    }

    /// A step of the spacing scale; the last one where a scale is shorter. The usual scale is
    /// 0.5, 1, 1.5, 2, 3, 4 and 6 times the base.
    pub fn space_step(&self, idx: usize) -> f64 {
        let steps = self.space_steps.as_deref().unwrap_or_default();
        let times = steps.get(idx).or(steps.last()).copied().unwrap_or(1.0);
        (self.space_base * times).max(0.0)
    }

    fn effective_type_base(&self) -> f64 {
        if self.type_base_explicit || self.type_steps.is_some() {
            self.type_base
        } else {
            // Keep default small text >= 9 px at 360 px phone width (>= 12 px at 480 px).
            self.type_base
                .max(16.0 * (self.canvas_width / 640.0).max(1.0))
        }
    }

    pub fn title_size(&self) -> f64 {
        if let Some(steps) = &self.type_steps
            && let Some(&last) = steps.last()
        {
            return last;
        }
        (self.effective_type_base() * self.type_ratio * self.type_ratio).round()
    }

    pub fn subtitle_size(&self) -> f64 {
        if let Some(steps) = &self.type_steps
            && steps.len() >= 2
        {
            return steps[steps.len() - 2];
        }
        (self.effective_type_base() * 1.06).max(14.0)
    }

    pub fn label_size(&self) -> f64 {
        (self.effective_type_base() * 1.0).max(11.0)
    }

    /// How thick the outline of a shape is: what is said of lines, else the look's border, and never
    /// thinner than `least` when nobody said it.
    #[must_use]
    pub fn outline_width(&self, least: f64) -> f64 {
        if self.stroke_width_explicit {
            self.stroke_width
        } else {
            self.border_width.max(least)
        }
    }

    pub fn small_size(&self) -> f64 {
        if self.type_base_explicit || self.type_steps.is_some() {
            (self.type_base * 0.75).max(10.5)
        } else {
            self.effective_type_base().max(16.0)
        }
    }

    pub fn bg_fill(&self) -> Option<Rgba> {
        match self.canvas_ground {
            CanvasGround::Transparent => None,
            CanvasGround::LookGround => Some(self.ground),
            CanvasGround::LookSurface => Some(self.surface),
        }
    }

    /// Series colours honoring `colour_strategy`.
    pub fn series_colours(&self, count: usize, highlighted: Option<usize>) -> Vec<Rgba> {
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let c = match self.colour_strategy {
                ColourStrategy::AccentHighlight => {
                    if highlighted == Some(i) || (highlighted.is_none() && i == 0) {
                        self.accent
                    } else {
                        self.ink_muted.mix(self.border, 0.35 + (i as f64) * 0.12)
                    }
                }
                ColourStrategy::MultiSeries => {
                    if self.palette.is_empty() {
                        self.accent
                    } else {
                        self.palette[i % self.palette.len()]
                    }
                }
                ColourStrategy::TwoTone => {
                    if i.is_multiple_of(2) {
                        self.accent
                    } else {
                        self.palette.get(1).copied().unwrap_or(self.ink_muted)
                    }
                }
                ColourStrategy::Monochrome => {
                    let frac = (i as f64) / (count.max(2) as f64);
                    self.accent.mix(self.ground, frac * 0.55)
                }
                ColourStrategy::Achromatic => {
                    let frac = (i as f64) / (count.max(2) as f64);
                    self.ink.mix(self.border, frac * 0.6)
                }
            };
            out.push(c);
        }
        out
    }

    pub fn check_base_text_backdrop_contrast(&self, kind: &str) -> Result<()> {
        if kind == crate::brief::KIND_ICON {
            return Ok(());
        }
        let mut text_backdrops: Vec<(&'static str, Rgba, f64, u16)> = Vec::new();
        let min_text_sz = self.small_size().max(if kind == crate::brief::KIND_CARD {
            12.0
        } else {
            10.5
        });
        if kind == crate::brief::KIND_CARD {
            let (token, card_bg) = if self.canvas_ground == CanvasGround::LookSurface {
                ("look.surface-alt", self.surface_alt)
            } else {
                ("look.surface", self.surface)
            };
            text_backdrops.push((token, card_bg, min_text_sz, self.weight_body));
        } else if let Some(bg) = self.bg_fill() {
            let token = if self.canvas_ground == CanvasGround::LookSurface {
                "look.surface"
            } else {
                "look.ground"
            };
            text_backdrops.push((token, bg, min_text_sz, self.weight_body));
        }
        if kind == crate::brief::KIND_DIAGRAM && self.paint != PaintMode::Outline {
            text_backdrops.push((
                "look.surface",
                self.surface,
                min_text_sz,
                600.max(self.weight_body),
            ));
        }
        for (token, bg, font_sz, font_w) in text_backdrops {
            self.check_text_backdrop_contrast(token, bg, font_sz, font_w)?;
        }
        Ok(())
    }

    pub fn check_text_backdrop_contrast(
        &self,
        token: &str,
        bg: Rgba,
        font_sz: f64,
        font_w: u16,
    ) -> Result<()> {
        let cov_a = crate::render::glyph_coverage_alpha(font_sz, font_w);
        let max_tc = contrast(Rgba::new(0, 0, 0, cov_a), bg)
            .max(contrast(Rgba::new(255, 255, 255, cov_a), bg));
        if max_tc + 0.01 < self.contrast_min {
            return Err(Refusal::invalid(format!(
                "look.contrast-min ({:.1}) cannot be met for {font_sz:.1} px text on {token} ({}) (max rasterized {max_tc:.2}:1); lower look.contrast-min, increase type-base, or change {token}",
                self.contrast_min,
                bg.hex()
            )));
        }
        Ok(())
    }

    pub fn series_seed_field(&self, idx: usize, highlighted: Option<usize>) -> &'static str {
        match self.colour_strategy {
            ColourStrategy::AccentHighlight => {
                if highlighted == Some(idx) || (highlighted.is_none() && idx == 0) {
                    "accent"
                } else {
                    "ink-muted"
                }
            }
            ColourStrategy::MultiSeries => "palette",
            ColourStrategy::TwoTone => {
                if idx.is_multiple_of(2) {
                    "accent"
                } else {
                    "palette"
                }
            }
            ColourStrategy::Monochrome => "accent",
            ColourStrategy::Achromatic => "ink",
        }
    }

    pub fn paint_name(&self) -> &'static str {
        match self.paint {
            PaintMode::Outline => "outline",
            PaintMode::Solid => "solid",
            PaintMode::OutlinedFill => "outlined-fill",
            PaintMode::Gradient => "gradient",
            PaintMode::Patterned => "patterned",
        }
    }

    /// Resolves series colours with contrast against `bg` and CVD-safe separation.
    pub fn resolved_series_colours(
        &self,
        count: usize,
        highlighted: Option<usize>,
        bg: Rgba,
    ) -> Vec<Rgba> {
        self.resolved_series_colours_tracked(count, highlighted, bg)
            .0
    }

    /// Resolves series colours, returning `(colours, adjustments, all_cvd_distinct)`.
    pub fn resolved_series_colours_tracked(
        &self,
        count: usize,
        highlighted: Option<usize>,
        bg: Rgba,
    ) -> (Vec<Rgba>, Vec<ColourAdjustment>, bool) {
        let said = self.series_colours(count, highlighted);
        // The highlighted series keeps its colour; the others make room for it.
        let first = highlighted.filter(|&at| at < count).unwrap_or(0);
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by_key(|&at| at != first);
        let hues: Vec<Rgba> = order.iter().map(|&at| said[at]).collect();
        let mut colours = said.clone();
        for (at, colour) in
            order
                .into_iter()
                .zip(told_apart(&hues, count, bg, self.mark_contrast_min))
        {
            colours[at] = colour;
        }
        let adjustments = (0..count)
            .filter(|&at| colours[at].hex() != said[at].hex())
            .map(|at| ColourAdjustment {
                category: "look".to_owned(),
                field: self.series_seed_field(at, highlighted).to_owned(),
                requested: said[at].hex(),
                rendered: colours[at].hex(),
                reason: format!(
                    "adjusted series colour for CVD separation and mark-contrast-min {:.1} on {}",
                    self.mark_contrast_min,
                    bg.hex()
                ),
            })
            .collect();
        let distinct = (0..count)
            .all(|a| (a + 1..count).all(|b| min_cvd_oklab(colours[a], colours[b]) >= APART - 1e-3));
        (colours, adjustments, distinct)
    }

    /// The writer of this graphic's numbers, and what to tell where its language cannot be
    /// written as the design asks.
    pub fn numbers(&self) -> (Numbers, Option<FieldAdjustment>) {
        let form = match self.number_format {
            NumberFormat::Grouped | NumberFormat::GroupedFrom10k => Form::Grouped,
            NumberFormat::CompactSi => Form::CompactSi,
            NumberFormat::Plain => Form::Plain,
            NumberFormat::Scientific => Form::Scientific,
        };
        self.numbers_in(form)
    }

    fn numbers_in(&self, form: Form) -> (Numbers, Option<FieldAdjustment>) {
        let group_from = match self.number_format {
            // Where no description says "grouped", a year on an axis stays 2026.
            NumberFormat::GroupedFrom10k => 5,
            _ => 4,
        };
        let habit = Habit {
            group_from,
            // Up to 9999 a chart writes the digits.
            compact: Compact {
                from: 5,
                ..Habit::USUAL.compact
            },
            ..Habit::USUAL
        };
        Numbers::new(form, habit, self.language.as_deref())
    }

    /// A computed value as the graphic writes it: the one place a float becomes decimal text.
    pub fn written(&self, val: f64) -> String {
        if !val.is_finite() {
            return String::new();
        }
        let (mut numbers, _) = self.numbers();
        let size = val.abs();
        let shortens = numbers.form() == Form::CompactSi && size >= 1e4;
        // Too small or too large to be read digit by digit.
        if size != 0.0 && !(1e-5..1e15).contains(&size) && !shortens {
            numbers = self.numbers_in(Form::Scientific).0;
        }
        // A power of ten and a shortened number reckon with the value as it is.
        let decimal = if shortens || numbers.form() == Form::Scientific {
            val.to_string()
        } else {
            six_places(val)
        };
        numbers.write(&decimal).unwrap_or(decimal)
    }
}

/// Decimal text with six decimals at the most, so that a sum does not show its binary tail.
fn six_places(v: f64) -> String {
    if v == 0.0 {
        return "0".to_owned();
    }
    if (v - v.round()).abs() < 1e-9 {
        let s = format!("{:.0}", v.round());
        return if s == "-0" { "0".to_owned() } else { s };
    }
    let s = format!("{v:.6}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// One of the line styles of `cds`; each reader has already refused any other word.
fn line_style(name: &str) -> DashStyle {
    let found = LINE_STYLES.iter().find(|(id, _)| *id == name);
    found.map_or(DashStyle::Solid, |(_, style)| *style)
}

fn first_shadow_layer(raw: &str) -> &str {
    let mut depth = 0usize;
    for (idx, ch) in raw.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => return raw[..idx].trim(),
            _ => {}
        }
    }
    raw.trim()
}

fn parse_css_shadow(
    raw: &str,
    default_col: Rgba,
) -> std::result::Result<ParsedShadow, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty CSS box-shadow");
    }
    let first = first_shadow_layer(trimmed);
    if first.len() != trimmed.len() {
        return Err("multi-layer CSS box-shadow is not supported");
    }
    let mut nums = Vec::new();
    let mut col_str = None;
    let mut rest = first;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.starts_with("rgb(") || rest.starts_with("rgba(") {
            let end = rest.find(')').ok_or("unclosed rgb()/rgba() in shadow")?;
            col_str = Some(&rest[..=end]);
            rest = &rest[end + 1..];
            continue;
        }
        let next_ws = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let tok = &rest[..next_ws];
        rest = &rest[next_ws..];
        if tok == "inset" {
            return Err("inset CSS box-shadow is not supported");
        }
        if tok.starts_with('#') {
            col_str = Some(tok);
        } else if let Ok(v) = tok.trim_end_matches("px").parse::<f64>() {
            nums.push(v);
        } else {
            return Err("unsupported CSS box-shadow token or colour syntax");
        }
    }
    if nums.len() < 2 {
        return Err("CSS box-shadow requires at least dx and dy offsets");
    }
    if nums.len() > 3 {
        return Err("CSS box-shadow spread radius is not supported");
    }
    let color = match col_str {
        Some(c) => parse_rgba(c).map_err(|_| "unsupported colour value in CSS box-shadow")?,
        None => default_col,
    };
    Ok(ParsedShadow {
        dx: nums[0],
        dy: nums[1],
        blur: nums.get(2).copied().unwrap_or(0.0).max(0.0),
        color,
    })
}

pub fn parse_aspect(v: &str) -> Result<Aspect> {
    if v == "auto" {
        return Ok(Aspect::Auto);
    }
    if let Some((w, h)) = v.split_once(':')
        && let (Ok(wn), Ok(hn)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>())
        && wn > 0
        && hn > 0
    {
        return Ok(Aspect::Ratio(wn, hn));
    }
    Err(Refusal::invalid(format!(
        "aspect {v:?}: expected \"auto\" or \"W:H\""
    )))
}

//! The `cgsg` implementation of `cgs::kit::Generator`.

use std::collections::BTreeMap;

use cgs::descriptions::{EntryView, FieldAdjustment, Uses};
use cgs::door::{Bundle, HeldFile};
use cgs::faces::Fonts;
use cgs::kit::{Check, Generator, Made, MadeOutput, Make};
use cgs::noun::{
    By, CheckDecl, Declaration, Determinism, Digest, KindDecl, Mark, MarkDecl, MarkKind,
    MarkPosition, Pixels, Styles,
};
use cgs::process::TempDir;
use cgs::tools::ToolCatalog;
use cgs::{CONTRACT, Refusal, Result, below, mark};
use cgs_design::{LeftOut, ground_of};

use crate::brief::{
    self, CardBrief, ChartBrief, DiagramBrief, IconBrief, KIND_CARD, KIND_CHART, KIND_DIAGRAM,
    KIND_ICON, KIND_MARKUP, MarkupBrief,
};
use crate::carry;
use crate::checks;
use crate::render::{DESIGN_FONT_ROLE, LOGO_ROLE, PlanInput, PlanResult, RenderPlan};
use crate::style::{CardLogo, ResolvedStyle};
use crate::text::{self, FontSet};

pub const USES_TOML: &str = include_str!("../uses.toml");
pub const MISTAKES_MD: &str = include_str!("../skill/mistakes.md");
pub const TOOLS_DEFAULT_TOML: &str = include_str!("../tools/default.toml");
pub const TOOL_OWN_TOML: &str = include_str!("../tools/own/tool.toml");

/// What a description may ask for and the ordered words, numbers and shapes may not keep, or what
/// two of its fields may not keep together; the most important first.
const GIVES_WAY: &[&str] = &[
    "look.type-base",
    "look.type-steps",
    "look.type-ratio",
    "graphic.canvas-width",
    "graphic.canvas-ground",
    "graphic.padding",
    "graphic.aspect",
    "graphic.node-shape",
    "graphic.paint",
    "graphic.stroke-width",
    "graphic.radius",
    "graphic.fill-opacity",
    "graphic.element-gap",
    "graphic.mark-contrast-min",
    "graphic.line-cap",
    "graphic.line-join",
    "graphic.arrowhead",
    "look.border-width",
    "look.line-height",
    "look.line-height-display",
    "look.tracking-display",
    "look.space-base",
    "look.space-steps",
    "look.pattern",
    "look.elevation",
];

/// Code-made exact graphics generator.
pub struct Graphics;

impl Generator for Graphics {
    fn declaration(&self) -> Declaration {
        let kind = |name: &str| KindDecl {
            kind: name.to_owned(),
            brief: brief::schema_for(name).expect("valid schema"),
            // `Styles::none()` lets orders omit `style` (using `entries` or the built-in neutral look);
            // see Layout proposal on optional `Styles` in `cgs`.
            styles: Styles::none(),
            presets: BTreeMap::new(),
            determinism: Determinism::Repeatable,
            needs: Vec::new(),
            marks: vec![MarkDecl::new("canvas", MarkKind::Place)],
            rough: true,
        };
        Declaration {
            contract: CONTRACT,
            letter: "g".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            kinds: vec![
                kind(KIND_CHART),
                kind(KIND_DIAGRAM),
                kind(KIND_ICON),
                kind(KIND_CARD),
                kind(KIND_MARKUP),
            ],
            checks: checks::CHECKS
                .iter()
                .map(|&(id, code)| CheckDecl {
                    id: id.to_owned(),
                    code,
                    answers: checks::cdsq_answers(id),
                })
                .collect(),
        }
    }

    fn corrects_itself(&self) -> bool {
        false
    }

    fn uses(&self) -> Result<Option<Uses>> {
        Uses::from_toml(USES_TOML).map(Some)
    }

    fn tools(&self) -> Result<Option<ToolCatalog>> {
        ToolCatalog::from_texts(TOOLS_DEFAULT_TOML, &[("own", TOOL_OWN_TOML)]).map(Some)
    }

    fn mistakes(&self) -> Result<Option<String>> {
        Ok(Some(MISTAKES_MD.to_owned()))
    }

    fn build_commit(&self) -> Option<&'static str> {
        option_env!("CGS_BUILD_COMMIT")
    }

    fn takes_files(&self) -> bool {
        true
    }

    fn checks(&self) -> Vec<Box<dyn Check>> {
        checks::all()
    }

    fn assemble(&self, make: &Make<'_>) -> Result<Made> {
        let (mut made, left) = LeftOut::make(
            make.entries,
            GIVES_WAY,
            |entries| self.draw(make, entries),
            |made, entries| checks::faults(made, make, entries),
        )?;
        left.tell(make.entries, &mut made.not_followed);
        left.note(&mut made.settings);
        Ok(made)
    }
}

impl Graphics {
    /// Draws the graphic that these entries describe.
    fn draw(&self, make: &Make<'_>, entries: &BTreeMap<String, EntryView>) -> Result<Made> {
        let tc = make
            .tool
            .ok_or_else(|| Refusal::unavailable("no tool selected for graphics assembly"))?;
        let mut uses = self.uses()?.unwrap_or_default();
        for cf in tc.spec().uses.less_far.keys() {
            if let Some((cat, field)) = cf.split_once('.')
                && let Some(fields) = uses.category.get_mut(cat)
            {
                fields.remove(field);
            }
        }
        let faces = Fonts::new(make.design, make.inputs)?;
        let fonts = FontSet::of(&faces);
        let mut style = ResolvedStyle::resolve(
            &make.order.kind,
            make.order.rough,
            entries,
            make.person_words,
            make.design.usual(),
        )?;
        let asked = carry::asked(&style, &faces);
        let mut adjustments = take_faces(&mut style, &faces)?;
        let logo = match make.order.kind.as_str() {
            KIND_CARD => take_logo(&mut style, make.design, &mut adjustments),
            _ => None,
        };
        if logo.is_none() {
            style.forget_mark_rules();
        }
        let (tone, tone_used, tone_nf) =
            ResolvedStyle::resolve_tone_entry(entries, make.order.language.as_deref(), &uses);
        style.take_language(make.order.language.as_deref(), &tone);
        // Only a chart writes numbers of its own.
        if make.order.kind == KIND_CHART {
            adjustments.extend(style.numbers().1);
        }
        style.not_followed.extend(tone_nf);
        if !tone_used.is_empty() {
            style.used_fields.insert("tone".to_owned(), tone_used);
        }
        for cf in tc.spec().uses.less_far.keys() {
            if let Some((cat, field)) = cf.split_once('.') {
                if let Some(fields) = style.used_fields.get_mut(cat) {
                    fields.retain(|f| f != field);
                    if fields.is_empty() {
                        style.used_fields.remove(cat);
                    }
                }
                style
                    .not_followed
                    .retain(|nf| !(nf.category == cat && nf.field == field));
            }
        }

        // The words stay the order's; how a heading is written is the description's.
        let mut brief = make.order.brief.clone();
        for field in ["title", "subtitle"] {
            if let Some(serde_json::Value::String(heading)) = brief.get_mut(field) {
                *heading = tone.rewrite_heading(heading).text;
            }
        }

        let pill_backdrop =
            |backing: crate::style::LabelBacking| -> Option<(&'static str, cgs_colour::Rgba)> {
                match backing {
                    crate::style::LabelBacking::Pill | crate::style::LabelBacking::Box => {
                        Some(("look.surface", style.surface))
                    }
                    crate::style::LabelBacking::Scrim => Some((
                        "look.surface",
                        cgs_colour::Rgba {
                            a: 224,
                            ..style.surface
                        }
                        .over(style.ground),
                    )),
                    crate::style::LabelBacking::None | crate::style::LabelBacking::Halo => None,
                }
            };

        let (rights, default_alt) = match make.order.kind.as_str() {
            KIND_CHART => {
                let b = ChartBrief::from_map(&brief)?;
                let adapted = crate::render::chart::adapt_chart_for_narrowest(&b, &style, &fonts)?;
                let active = &adapted.style;
                if !make.order.rough {
                    active.check_base_text_backdrop_contrast(&make.order.kind)?;
                    let tick_sz = active.small_size().max(10.5);
                    let body_fam = fonts.pick_family(&active.body_face, active.weight_body).0;
                    let pill_w = fonts.snap_weight(&body_fam, 600);
                    let needs_ann_pill = !b.annotations.is_empty()
                        || active.label_placement == crate::style::LabelPlacement::Callout;
                    let backing_used = if needs_ann_pill
                        && active.label_backing == crate::style::LabelBacking::None
                    {
                        crate::style::LabelBacking::Pill
                    } else {
                        active.label_backing
                    };
                    if let Some((tok, bg)) = pill_backdrop(backing_used)
                        && (needs_ann_pill
                            || active.label_backing != crate::style::LabelBacking::None)
                    {
                        active.check_text_backdrop_contrast(tok, bg, tick_sz, pill_w)?;
                    }
                }
                let bg_ref = active.bg_fill().unwrap_or(active.ground);
                crate::render::chart::resolve_chart_series_style(&b, active, bg_ref)?;
                let alt = b
                    .alt
                    .clone()
                    .unwrap_or_else(|| format!("{}: {}", b.title, b.takeaway));
                (b.rights, alt)
            }
            KIND_DIAGRAM => {
                let b = DiagramBrief::from_map(&brief)?;
                let (adapted, _, _) =
                    crate::render::diagram::adapt_diagram_for_narrowest(&b, &style, &fonts)?;
                let active = &adapted.style;
                if !make.order.rough {
                    active.check_base_text_backdrop_contrast(&make.order.kind)?;
                }
                if !make.order.rough
                    && !b.groups.is_empty()
                    && active.container_style != crate::style::ContainerStyle::None
                {
                    let grp_sz = active.small_size().max(11.0);
                    let grp_w = 700.max(active.weight_body);
                    active.check_text_backdrop_contrast(
                        "look.surface-alt",
                        active.surface_alt,
                        grp_sz,
                        grp_w,
                    )?;
                }
                if !make.order.rough
                    && b.edges
                        .iter()
                        .any(|e| e.label.as_deref().is_some_and(|s| !s.trim().is_empty()))
                {
                    let lbl_sz = active.small_size().max(10.5);
                    let body_fam = fonts.pick_family(&active.body_face, active.weight_body).0;
                    let edge_w = fonts.snap_weight(&body_fam, 500);
                    active.check_text_backdrop_contrast(
                        "look.surface",
                        active.surface,
                        lbl_sz,
                        edge_w,
                    )?;
                }
                let alt = b.alt.clone().unwrap_or_else(|| {
                    format!(
                        "{}: diagram with {} nodes and {} connections",
                        b.title,
                        b.nodes.len(),
                        b.edges.len()
                    )
                });
                (b.rights, alt)
            }
            KIND_ICON => {
                let b = IconBrief::from_map(&brief)?;
                let alt = b.alt.clone().unwrap_or_else(|| format!("Icon: {}", b.name));
                (b.rights, alt)
            }
            KIND_CARD => {
                let b = CardBrief::from_map(&brief)?;
                let (_, adapted) = crate::render::card::adapt_card_for_narrowest(&b, &style)?;
                let active = &adapted.style;
                if !make.order.rough {
                    active.check_base_text_backdrop_contrast(&make.order.kind)?;
                    let (card_tok, card_bg) =
                        if active.canvas_ground == crate::style::CanvasGround::LookSurface {
                            ("look.surface-alt", active.surface_alt)
                        } else {
                            ("look.surface", active.surface)
                        };
                    if active.source_line != crate::style::SourceLine::Omitted
                        && b.source.as_deref().is_some_and(|s| !s.trim().is_empty())
                    {
                        active.check_text_backdrop_contrast(
                            card_tok,
                            card_bg,
                            active.small_size(),
                            active.weight_body,
                        )?;
                    }
                    if b.number
                        .as_ref()
                        .and_then(|n| n.delta.as_deref())
                        .is_some_and(|d| !d.trim().is_empty())
                    {
                        let pill_sz = active.subtitle_size().max(active.small_size()).max(12.0);
                        active.check_text_backdrop_contrast(
                            "look.surface-alt",
                            active.surface_alt,
                            pill_sz,
                            700,
                        )?;
                    }
                }
                let alt = b.alt.clone().unwrap_or_else(|| {
                    if let Some(num) = &b.number {
                        format!("{}: {}", b.title, num.value)
                    } else {
                        b.title.clone()
                    }
                });
                (b.rights, alt)
            }
            KIND_MARKUP => {
                let b = MarkupBrief::from_map(&brief)?;
                let (_, adapted, label_sz) =
                    crate::render::markup::adapt_for_narrowest(&b, &style)?;
                let active = &adapted.style;
                if !make.order.rough {
                    active.check_base_text_backdrop_contrast(&make.order.kind)?;
                    if crate::render::markup::has_text_items(&b) {
                        let backing = crate::render::markup::effective_backing(active);
                        if let Some((tok, bg)) = pill_backdrop(backing) {
                            let body_fam =
                                fonts.pick_family(&active.body_face, active.weight_body).0;
                            let lbl_w = fonts.snap_weight(&body_fam, 600);
                            active.check_text_backdrop_contrast(tok, bg, label_sz, lbl_w)?;
                        }
                    }
                }
                let alt = b.alt.clone().unwrap_or_else(|| {
                    let prefix = b.title.as_deref().unwrap_or("Marked picture");
                    format!("{prefix} ({} annotations)", b.items.len())
                });
                (b.rights, alt)
            }
            other => {
                return Err(Refusal::invalid(format!("cgsg makes no kind {other:?}")));
            }
        };

        let work_dir = TempDir::new("tool")?;
        let mut plan_inputs = Vec::new();
        if !make.inputs.is_empty() {
            let inputs_dir = work_dir.path().join("inputs");
            std::fs::create_dir_all(&inputs_dir)
                .map_err(|e| Refusal::unavailable(format!("{}: {e}", inputs_dir.display())))?;
            let mut idx = 0usize;
            for (role, blobs) in make.inputs {
                for blob in blobs {
                    let rel = format!("inputs/in-{idx}");
                    idx += 1;
                    let dst = work_dir.path().join(&rel);
                    std::fs::write(&dst, &blob.bytes)
                        .map_err(|e| Refusal::unavailable(format!("{}: {e}", dst.display())))?;
                    plan_inputs.push(PlanInput {
                        role: role.clone(),
                        media_type: blob.descriptor.media_type.clone(),
                        path: rel,
                        digest: blob.descriptor.digest.as_str().to_owned(),
                        pixels: blob.output.as_ref().and_then(|o| o.pixels),
                    });
                }
            }
        }
        // The design's faces and the logo go to the tool as inputs too; a font of the order is
        // among them already.
        let mut extra: Vec<(&str, &str, &[u8])> = text::used(&faces)
            .filter(|font| font.level != "order")
            .flat_map(|font| &font.faces)
            .map(|face| (DESIGN_FONT_ROLE, face.media_type.as_str(), &face.bytes[..]))
            .collect();
        if let Some(file) = logo {
            extra.push((LOGO_ROLE, file.media_type.as_str(), &file.bytes[..]));
        }
        for (number, (role, media_type, bytes)) in extra.into_iter().enumerate() {
            let rel = format!("inputs/design-{number}");
            below::write_file(work_dir.path(), &rel, bytes)?;
            plan_inputs.push(PlanInput {
                role: role.to_owned(),
                media_type: media_type.to_owned(),
                path: rel,
                digest: Digest::of(bytes).as_str().to_owned(),
                pixels: None,
            });
        }
        let plan = RenderPlan {
            contract: CONTRACT,
            kind: make.order.kind.clone(),
            rough: make.order.rough,
            brief: serde_json::Value::Object(brief),
            style: style.clone(),
            inputs: plan_inputs,
        };
        let built = tc.build(&plan, work_dir.path())?;
        let res: PlanResult = built.parse_result()?;
        let svg_bytes = built.read_file(&res.svg_path)?;
        let svg_bytes = carry::into_svg(svg_bytes, &asked, &faces, &mut adjustments);
        let png_bytes = built.read_file(&res.png_path)?;
        let mut settings = res.settings;
        settings.insert("rough".to_owned(), serde_json::json!(make.order.rough));
        if !res.colour_adjustments.is_empty() {
            let mut grouped: BTreeMap<(String, String), Vec<&crate::style::ColourAdjustment>> =
                BTreeMap::new();
            for adj in &res.colour_adjustments {
                grouped
                    .entry((adj.category.clone(), adj.field.clone()))
                    .or_default()
                    .push(adj);
            }
            for ((cat, field), items) in grouped {
                let qual = format!("{cat}.{field}");
                if tc.spec().uses.less_far.contains_key(&qual) {
                    continue;
                }
                if matches!(qual.as_str(), "look.type-base" | "look.type-steps") {
                    // Look typography holds for the viewer at narrowestWidth; keep the field in
                    // used_fields while recording the SVG scaling in settings["colourAdjustments"].
                    continue;
                }
                let was_used = style.used_fields.get_mut(&cat).is_some_and(|fs| {
                    let before = fs.len();
                    fs.retain(|f| f != &field);
                    fs.len() < before
                });
                if style.used_fields.get(&cat).is_some_and(Vec::is_empty) {
                    style.used_fields.remove(&cat);
                }
                if was_used
                    && !style
                        .not_followed
                        .iter()
                        .any(|nf| nf.category == cat && nf.field == field)
                {
                    let orig_value = entries
                        .get(&cat)
                        .and_then(|e| e.value(&field))
                        .cloned()
                        .unwrap_or_else(|| serde_json::json!(items[0].requested));
                    let combined_reason = items
                        .iter()
                        .map(|a| format!("{} -> {} ({})", a.requested, a.rendered, a.reason))
                        .collect::<Vec<_>>()
                        .join("; ");
                    style.not_followed.push(cgs::kit::MadeNotFollowed {
                        category: cat,
                        field,
                        value: orig_value,
                        reason: combined_reason,
                    });
                }
            }
            settings.insert(
                "colourAdjustments".to_owned(),
                serde_json::json!(res.colour_adjustments),
            );
        }
        let width = res.width;
        let height = res.height;
        let marks = res.marks;
        adjustments.extend(logo_below_min(&style, &marks));

        let made_language = style.language.clone();
        let alt_lang = made_language.clone().unwrap_or_else(|| "und".to_owned());
        let mut made = Made {
            outputs: vec![
                MadeOutput {
                    role: "svg".to_owned(),
                    bytes: svg_bytes,
                    media_type: "image/svg+xml".to_owned(),
                    pixels: Some(Pixels { width, height }),
                    duration_ms: None,
                },
                MadeOutput {
                    role: "png".to_owned(),
                    bytes: png_bytes,
                    media_type: "image/png".to_owned(),
                    pixels: Some(Pixels { width, height }),
                    duration_ms: None,
                },
            ],
            alt: BTreeMap::from([(alt_lang, default_alt)]),
            captions: Vec::new(),
            language: made_language,
            rights: rights.to_cgs_rights(),
            people: Vec::new(),
            settings,
            prompt: None,
            seed: None,
            by: By::CODE,
            used_fields: style.used_fields,
            not_followed: style.not_followed,
            adjustments,
            check_results: Vec::new(),
            marks,
        };
        if let Some(layer) = res.layer {
            made.outputs.push(MadeOutput {
                role: "layer".to_owned(),
                bytes: built.read_file(&layer.path)?,
                media_type: "image/png".to_owned(),
                pixels: Some(Pixels {
                    width: layer.width,
                    height: layer.height,
                }),
                duration_ms: None,
            });
        }

        Ok(made)
    }
}

/// Puts the family that has files at the head of each of the three lists, and says which of the
/// look's families were passed over.
fn take_faces(style: &mut ResolvedStyle, faces: &Fonts) -> Result<Vec<FieldAdjustment>> {
    let mut told = Vec::new();
    for (field, list) in [
        ("look.display-face", &mut style.display_face),
        ("look.body-face", &mut style.body_face),
        ("look.mono-face", &mut style.mono_face),
    ] {
        told.extend(faces.take(field, list)?);
        // A drawing asks for a face by the name its file carries, which the design may shorten.
        let in_file = list
            .first()
            .and_then(|family| faces.named(family))
            .and_then(|font| font.faces.first())
            .and_then(|face| text::family_in_file(&face.bytes));
        if let Some(name) = in_file
            && !list[0].eq_ignore_ascii_case(&name)
        {
            list.insert(0, name);
        }
    }
    Ok(told)
}

/// The brand's mark for a card, where the brand keeps one: the wide form, else the square one,
/// drawn for the ground the card has.
fn take_logo<'a>(
    style: &mut ResolvedStyle,
    design: &'a Bundle,
    told: &mut Vec<FieldAdjustment>,
) -> Option<&'a HeldFile> {
    let files = design.files("brand");
    let ground = ground_of(&style.card_fill().hex());
    let file = mark::pick(files, mark::Slot::Wide, ground)
        .or_else(|| mark::pick(files, mark::Slot::Square, ground))?;
    let Some(aspect) = mark::aspect(file) else {
        told.push(mark::no_size(file, "no logo"));
        return None;
    };
    style.logo = Some(CardLogo {
        alt: style
            .brand_name
            .clone()
            .unwrap_or_else(|| "Logo".to_owned()),
        aspect,
        min_height: style.mark_rules.min_height,
        clear_space: style.mark_rules.clear_space,
    });
    Some(file)
}

/// Told where the width of the card made the logo lower than the brand's smallest height.
fn logo_below_min(style: &ResolvedStyle, marks: &[Mark]) -> Option<FieldAdjustment> {
    let min = style.logo.as_ref()?.min_height?;
    let drawn = marks.iter().find_map(|mark| match &mark.position {
        MarkPosition::Coords(rect) if mark.id == "logo" => rect.get(3).copied(),
        _ => None,
    })? as f64;
    // The card is drawn in whole pixels: half of one is the rounding's.
    if drawn >= min - 0.5 {
        return None;
    }
    mark::below_min(Some(min), drawn, mark::Unit::Px, "half the card")
}

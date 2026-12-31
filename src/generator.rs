//! The `cgsg` implementation of `cgs::kit::Generator`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use cgs::descriptions::{EntryView, Uses};
use cgs::kit::{Check, Generator, Made, MadeOutput, Make};
use cgs::noun::{
    By, CheckDecl, Declaration, Determinism, KindDecl, MarkDecl, MarkKind, Pixels, Rights, Styles,
};
use cgs::tools::ToolCatalog;
use cgs::{CONTRACT, Refusal, Result};
use cgs_design::LeftOut;

use crate::brief::{
    self, BriefRights, CardBrief, ChartBrief, DiagramBrief, IconBrief, KIND_CARD, KIND_CHART,
    KIND_DIAGRAM, KIND_ICON, KIND_MARKUP, MarkupBrief,
};
use crate::checks;
use crate::render::{PlanInput, PlanResult, RenderPlan};
use crate::style::ResolvedStyle;
use crate::text::FontSet;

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

struct TempWorkDir(PathBuf);

impl TempWorkDir {
    fn new(label: &str) -> Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::DirBuilderExt as _;

        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = std::env::temp_dir();
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("cgsg-{label}-{}-{id}", std::process::id()));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            builder.mode(0o700);
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    return Err(Refusal::unavailable(format!("{}: {e}", path.display())));
                }
            }
        }
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempWorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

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
        let fonts = FontSet::load(make.inputs)?;
        let mut style = ResolvedStyle::resolve(
            &make.order.kind,
            make.order.rough,
            entries,
            make.person_words,
            make.design.usual(),
            Some(&fonts),
        )?;
        let (tone, tone_used, tone_nf) =
            ResolvedStyle::resolve_tone_entry(entries, make.order.language.as_deref(), &uses);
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
                    let body_fam = fonts
                        .pick_family(&active.body_face, active.weight_body, false)
                        .0;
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
                    let body_fam = fonts
                        .pick_family(&active.body_face, active.weight_body, false)
                        .0;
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
                            let body_fam = fonts
                                .pick_family(&active.body_face, active.weight_body, false)
                                .0;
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

        let work_dir = TempWorkDir::new("tool")?;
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

        let made_language = make.order.language.clone().or_else(|| {
            tone.language_tag
                .as_ref()
                .and_then(|s| s.as_value().cloned())
        });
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
            rights: to_cgs_rights(rights),
            people: Vec::new(),
            settings,
            prompt: None,
            seed: None,
            by: By::CODE,
            used_fields: style.used_fields,
            not_followed: style.not_followed,
            adjustments: Vec::new(),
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

fn to_cgs_rights(r: BriefRights) -> Rights {
    Rights {
        holder: r.holder,
        license: r.license,
        territories: r.territories,
        audience: r.audience,
        third_party: Vec::new(),
    }
}

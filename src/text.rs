//! Deterministic real-font loading (`src/fonts/` + order font inputs) in memory and text measurement via `usvg`.
//!
//! No system fonts are ever read and no temp directories are created: the same brief and
//! description produce identical bytes everywhere.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use cgs::Result;
use cgs::kit::InputBlob;
use usvg::fontdb::{self, Database};
use usvg::{Font, FontData, FontKey, FontResolver, ImageHrefResolver, Resolvers, Tree};

const NOTO_REGULAR: &[u8] = include_bytes!("fonts/NotoSans-Regular.ttf");
const NOTO_BOLD: &[u8] = include_bytes!("fonts/NotoSans-Bold.ttf");
const NOTO_MONO: &[u8] = include_bytes!("fonts/NotoSansMono-Regular.ttf");

const BUNDLED_FILES: [&[u8]; 3] = [NOTO_REGULAR, NOTO_BOLD, NOTO_MONO];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextBox {
    pub width: f64,
    pub height: f64,
}

struct BundledMemFonts {
    db: Database,
    faces: Vec<fontdb::ID>,
    raw_bytes: Vec<Vec<u8>>,
}

static BUNDLED_MEM: OnceLock<Arc<BundledMemFonts>> = OnceLock::new();

fn bundled_mem_fonts() -> Arc<BundledMemFonts> {
    Arc::clone(BUNDLED_MEM.get_or_init(|| {
        let mut db = Database::new();
        let mut raw_bytes = Vec::with_capacity(BUNDLED_FILES.len());
        for bytes in BUNDLED_FILES {
            let v = bytes.to_vec();
            db.load_font_data(v.clone());
            raw_bytes.push(v);
        }
        let faces = db.faces().map(|f| f.id).collect();
        Arc::new(BundledMemFonts {
            db,
            faces,
            raw_bytes,
        })
    }))
}

/// Loaded in-memory font database and raw font files passed to `cgs_convert::SvgPng`.
type TextMeasureKey = (String, String, u32, u16, i32);

struct OwnedFonts {
    db: Database,
    faces: Vec<fontdb::ID>,
    raw_bytes: Vec<Vec<u8>>,
}

enum FontDbBacking {
    BundledMem(Arc<BundledMemFonts>),
    Owned(Box<OwnedFonts>),
}

pub struct FontSet {
    backing: FontDbBacking,
    cache: Mutex<BTreeMap<TextMeasureKey, TextBox>>,
}

impl FontSet {
    pub fn load(inputs: &BTreeMap<String, Vec<InputBlob>>) -> Result<Self> {
        Self::load_slices(inputs.iter().flat_map(|(role, blobs)| {
            blobs.iter().map(move |b| {
                (
                    role.as_str(),
                    b.descriptor.media_type.as_str(),
                    b.bytes.as_slice(),
                )
            })
        }))
    }

    pub fn load_slices<'a>(
        items: impl IntoIterator<Item = (&'a str, &'a str, &'a [u8])>,
    ) -> Result<Self> {
        let mut custom_fonts: Vec<Vec<u8>> = Vec::new();
        for (role, media_type, bytes) in items {
            let is_font = role == "font" || role == "fonts" || media_type.starts_with("font/");
            if is_font {
                custom_fonts.push(bytes.to_vec());
            }
        }

        let backing = if custom_fonts.is_empty() {
            FontDbBacking::BundledMem(bundled_mem_fonts())
        } else {
            let mut db = Database::new();
            let mut raw_bytes = Vec::with_capacity(BUNDLED_FILES.len() + custom_fonts.len());
            for bytes in BUNDLED_FILES {
                let v = bytes.to_vec();
                db.load_font_data(v.clone());
                raw_bytes.push(v);
            }
            for bytes in custom_fonts {
                db.load_font_data(bytes.clone());
                raw_bytes.push(bytes);
            }
            let faces = db.faces().map(|f| f.id).collect();
            FontDbBacking::Owned(Box::new(OwnedFonts {
                db,
                faces,
                raw_bytes,
            }))
        };

        Ok(Self {
            backing,
            cache: Mutex::new(BTreeMap::new()),
        })
    }

    pub fn db(&self) -> &Database {
        match &self.backing {
            FontDbBacking::BundledMem(b) => &b.db,
            FontDbBacking::Owned(o) => &o.db,
        }
    }

    pub fn faces(&self) -> &[fontdb::ID] {
        match &self.backing {
            FontDbBacking::BundledMem(b) => &b.faces,
            FontDbBacking::Owned(o) => &o.faces,
        }
    }

    pub fn raw_bytes(&self) -> &[Vec<u8>] {
        match &self.backing {
            FontDbBacking::BundledMem(b) => &b.raw_bytes,
            FontDbBacking::Owned(o) => &o.raw_bytes,
        }
    }

    /// Snaps an asked font weight to the closest loaded weight for `family`.
    pub fn snap_weight(&self, family: &str, asked_weight: u16) -> u16 {
        self.available_weight(family, asked_weight).unwrap_or(400)
    }

    /// Resolves a CSS/design font stack to a loaded family name and available numeric weight.
    pub fn pick_family(&self, stack: &[String], asked_weight: u16, mono: bool) -> (String, u16) {
        let default_family = if mono { "Noto Sans Mono" } else { "Noto Sans" };
        for raw in stack {
            let candidate = map_family_alias(raw);
            if let Some(weight) = self.available_weight(candidate, asked_weight) {
                return (candidate.to_owned(), weight);
            }
        }
        let weight = self
            .available_weight(default_family, asked_weight)
            .unwrap_or(400);
        (default_family.to_owned(), weight)
    }

    /// Reports whether at least one font family in `stack` is loaded in this `FontSet`.
    pub fn resolves_any(&self, stack: &[String]) -> bool {
        stack
            .iter()
            .any(|raw| self.available_weight(map_family_alias(raw), 400).is_some())
    }

    fn available_weight(&self, family: &str, asked_weight: u16) -> Option<u16> {
        let mut weights: Vec<u16> = self
            .db()
            .faces()
            .filter(|f| {
                f.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(family))
            })
            .map(|f| f.weight.0)
            .collect();
        if weights.is_empty() {
            return None;
        }
        weights.sort_unstable();
        weights.dedup();
        if weights.contains(&asked_weight) {
            return Some(asked_weight);
        }
        // Snap to closest loaded weight so cgs_convert::SvgPng never refuses a weight.
        weights.into_iter().min_by_key(|w| w.abs_diff(asked_weight))
    }

    /// Measures exact rendered text dimensions using `usvg` and the loaded font database.
    pub fn measure(
        &self,
        text: &str,
        family: &str,
        size_px: f64,
        weight: u16,
        letter_spacing_em: f64,
    ) -> TextBox {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return TextBox {
                width: 0.0,
                height: size_px * 1.15,
            };
        }
        let key = (
            text.to_owned(),
            family.to_owned(),
            (size_px * 100.0).round() as u32,
            weight,
            (letter_spacing_em * 1000.0).round() as i32,
        );
        if let Some(hit) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .copied()
        {
            return hit;
        }
        let esc = xml_escape(text);
        let spacing = if letter_spacing_em.abs() > 1e-6 {
            format!(" letter-spacing=\"{letter_spacing_em:.4}em\"")
        } else {
            String::new()
        };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="4000" height="800"><text x="100" y="400" font-family="{}" font-size="{:.3}" font-weight="{weight}"{spacing}>{esc}</text></svg>"#,
            xml_escape(family),
            size_px
        );
        let opt = usvg::Options {
            font_family: String::new(),
            ..usvg::Options::default()
        };
        let resolvers = Resolvers {
            image_href: ImageHrefResolver::default(),
            font: self,
        };
        let measured = Tree::from_str(&svg, &opt, &resolvers)
            .ok()
            .and_then(|tree| {
                tree.root().abs_bounding_box().map(|bb| TextBox {
                    width: f64::from(bb.width()).max(0.0),
                    height: f64::from(bb.height()).max(size_px * 0.9),
                })
            })
            .unwrap_or(TextBox {
                width: text.chars().count() as f64 * size_px * 0.56,
                height: size_px * 1.15,
            });
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, measured);
        measured
    }

    /// Word-wraps `text` using real font measurements so every line fits within `max_width`.
    pub fn wrap_lines(
        &self,
        text: &str,
        max_width: f64,
        family: &str,
        size_px: f64,
        weight: u16,
        letter_spacing_em: f64,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        let max_w = max_width.max(size_px);
        for para in text.split('\n') {
            let words: Vec<&str> = para.split_whitespace().collect();
            if words.is_empty() {
                lines.push(String::new());
                continue;
            }
            let mut cur = String::new();
            for word in words {
                let candidate = if cur.is_empty() {
                    word.to_owned()
                } else {
                    format!("{cur} {word}")
                };
                let w = self
                    .measure(&candidate, family, size_px, weight, letter_spacing_em)
                    .width;
                if w <= max_w {
                    cur = candidate;
                } else if cur.is_empty() {
                    // Single word exceeds max_width: break by character deterministically.
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        let next = format!("{chunk}{ch}");
                        if !chunk.is_empty()
                            && self
                                .measure(&next, family, size_px, weight, letter_spacing_em)
                                .width
                                > max_w
                        {
                            lines.push(chunk);
                            chunk = ch.to_string();
                        } else {
                            chunk = next;
                        }
                    }
                    cur = chunk;
                } else {
                    lines.push(cur);
                    cur = word.to_owned();
                }
            }
            if !cur.is_empty() {
                lines.push(cur);
            }
        }
        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }

    pub fn parse_svg_tree(&self, svg_bytes: &[u8]) -> std::result::Result<Tree, String> {
        let text = std::str::from_utf8(svg_bytes).map_err(|e| format!("SVG not UTF-8: {e}"))?;
        let opt = usvg::Options {
            font_family: String::new(),
            ..usvg::Options::default()
        };
        let resolvers = Resolvers {
            image_href: ImageHrefResolver::default(),
            font: self,
        };
        Tree::from_str(text, &opt, &resolvers).map_err(|e| format!("SVG parse: {e}"))
    }
}

impl FontResolver for FontSet {
    fn select_font(&self, font: &Font) -> Option<FontKey> {
        let families: Vec<fontdb::Family> = font
            .families()
            .iter()
            .map(|family| match family {
                usvg::FontFamily::Serif => fontdb::Family::Serif,
                usvg::FontFamily::SansSerif => fontdb::Family::SansSerif,
                usvg::FontFamily::Cursive => fontdb::Family::Cursive,
                usvg::FontFamily::Fantasy => fontdb::Family::Fantasy,
                usvg::FontFamily::Monospace => fontdb::Family::Monospace,
                usvg::FontFamily::Named(name) => fontdb::Family::Name(name),
            })
            .collect();
        self.db()
            .query(&fontdb::Query {
                families: &families,
                weight: fontdb::Weight(font.weight()),
                stretch: font.stretch().into(),
                style: font.style().into(),
            })
            .and_then(|id| self.faces().iter().position(|face| *face == id))
            .map(|idx| FontKey(idx as u64))
    }

    fn select_fallback(&self, _c: char, _font: &Font, _used: &[FontKey]) -> Option<FontKey> {
        None
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        let id = *self.faces().get(usize::try_from(key.0).ok()?)?;
        self.db()
            .with_face_data(id, |data, index| FontData::new(data.to_vec(), index))
    }
}

fn map_family_alias(raw: &str) -> &str {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    match trimmed.to_ascii_lowercase().as_str() {
        "sans-serif" | "ui-sans-serif" | "system-ui" | "-apple-system" => "Noto Sans",
        "monospace" | "ui-monospace" => "Noto Sans Mono",
        _ => trimmed,
    }
}

/// Checks whether a static bundled font matches any requested stack entry without falling back.
pub fn bundled_resolves_any(stack: &[String]) -> bool {
    stack.iter().any(|raw| {
        let m = map_family_alias(raw).to_ascii_lowercase();
        m == "noto sans" || m == "noto sans mono"
    })
}

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

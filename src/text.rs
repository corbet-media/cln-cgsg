//! Text measurement and drawing with the faces an order comes with: its own font inputs and those
//! the design hands over ([`cgs::faces::Fonts`]).
//!
//! No system fonts are ever read and none is kept here: the same brief, description and faces
//! produce identical bytes everywhere. `usvg` finds a face by the family name the file itself
//! carries, so that name is what a text element says.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use cgs::Result;
use cgs::door::Bundle;
use cgs::faces::{Fonts, is_font};
use cgs::kit::InputBlob;
use usvg::fontdb::{self, Database};
use usvg::{Font, FontData, FontKey, FontResolver, ImageHrefResolver, Resolvers, Tree};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextBox {
    pub width: f64,
    pub height: f64,
}

/// What a measurement depends on: text, family, size, weight, letter spacing.
type TextMeasureKey = (String, String, u32, u16, i32);

/// The family name a font file carries, which is the name a text element asks for. The design may
/// list the same font under a shorter one.
pub fn family_in_file(bytes: &[u8]) -> Option<String> {
    let mut db = Database::new();
    db.load_font_data(bytes.to_vec());
    let face = db.faces().next()?;
    face.families.first().map(|(name, _)| name.clone())
}

/// The families that are drawn with: of two of one name the first, which is the order's
/// ([`Fonts::named`]).
pub fn used(fonts: &Fonts) -> impl Iterator<Item = &cgs::faces::Font> {
    fonts.all().iter().filter(|font| {
        fonts
            .named(&font.family)
            .is_some_and(|first| std::ptr::eq(first, *font))
    })
}

/// Loaded in-memory font database and raw font files passed to `cgs_convert::SvgPng`.
pub struct FontSet {
    db: Database,
    faces: Vec<fontdb::ID>,
    raw_bytes: Vec<Vec<u8>>,
    cache: Mutex<BTreeMap<TextMeasureKey, TextBox>>,
}

impl FontSet {
    /// The faces of an order: its font inputs and the design's.
    pub fn load(design: &Bundle, inputs: &BTreeMap<String, Vec<InputBlob>>) -> Result<Self> {
        Ok(Self::of(&Fonts::new(design, inputs)?))
    }

    pub fn of(fonts: &Fonts) -> Self {
        Self::from_files(
            used(fonts)
                .flat_map(|font| &font.faces)
                .map(|face| face.bytes.to_vec()),
        )
    }

    /// The fonts among the files of a render plan, given as role, media type and bytes.
    pub fn load_slices<'a>(items: impl IntoIterator<Item = (&'a str, &'a str, &'a [u8])>) -> Self {
        Self::from_files(
            items
                .into_iter()
                .filter(|(role, media_type, _)| {
                    matches!(*role, "font" | "fonts") || is_font(media_type)
                })
                .map(|(_, _, bytes)| bytes.to_vec()),
        )
    }

    pub fn from_files(files: impl IntoIterator<Item = Vec<u8>>) -> Self {
        let mut db = Database::new();
        let raw_bytes: Vec<Vec<u8>> = files.into_iter().collect();
        for bytes in &raw_bytes {
            db.load_font_source(fontdb::Source::Binary(Arc::new(bytes.clone())));
        }
        let faces = db.faces().map(|f| f.id).collect();
        Self {
            db,
            faces,
            raw_bytes,
            cache: Mutex::new(BTreeMap::new()),
        }
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn faces(&self) -> &[fontdb::ID] {
        &self.faces
    }

    pub fn raw_bytes(&self) -> &[Vec<u8>] {
        &self.raw_bytes
    }

    /// Snaps an asked font weight to the closest loaded weight for `family`.
    pub fn snap_weight(&self, family: &str, asked_weight: u16) -> u16 {
        self.available_weight(family, asked_weight).unwrap_or(400)
    }

    /// The first family of `stack` that is loaded, with the loaded weight nearest to the asked
    /// one. The generator puts the family it took at the head of each list
    /// ([`cgs::faces::Fonts::take`]), so the last resort, the first face there is, is only
    /// reached by a plan nobody took faces for.
    pub fn pick_family(&self, stack: &[String], asked_weight: u16) -> (String, u16) {
        for raw in stack {
            let name = unquoted(raw);
            if let Some(weight) = self.available_weight(name, asked_weight) {
                return (name.to_owned(), weight);
            }
        }
        let first = self
            .db()
            .faces()
            .next()
            .and_then(|face| face.families.first())
            .map_or_else(String::new, |(name, _)| name.clone());
        let weight = self.available_weight(&first, asked_weight).unwrap_or(400);
        (first, weight)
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

fn unquoted(raw: &str) -> &str {
    raw.trim().trim_matches('"').trim_matches('\'')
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

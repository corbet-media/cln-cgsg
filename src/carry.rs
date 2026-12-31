//! The faces a drawing carries. The PNG is drawn here with the design's files, but the SVG is set
//! by whoever opens it: one that names Archivo showed it only to a reader who has Archivo. A
//! family the design asks for itself goes into the SVG, cut to the drawing's characters. A list
//! nobody asked for is the usual one (`Noto Sans`), and such a drawing is byte for byte as
//! before. The PNG does not change: its renderer reads no `@font-face`.

use std::collections::BTreeSet;

use cgs::descriptions::FieldAdjustment;
use cgs::faces::{Face, Fonts};

use crate::style::ResolvedStyle;
use crate::text;

/// The families the design asks for itself, each with the `look` field that names it. To be read
/// before the lists are rewritten to what is drawn.
pub fn asked(style: &ResolvedStyle, fonts: &Fonts) -> Vec<(&'static str, String)> {
    let by_design = |field: &str| {
        ["brand", "look"].iter().any(|category| {
            style
                .used_fields
                .get(*category)
                .is_some_and(|fields| fields.iter().any(|used| used == field))
        })
    };
    [
        ("display-face", &style.display_face),
        ("body-face", &style.body_face),
        ("mono-face", &style.mono_face),
    ]
    .into_iter()
    .filter(|(field, _)| by_design(field))
    .filter_map(|(field, list)| Some((field, fonts.first_named(list)?.family.clone())))
    .collect()
}

/// `svg` with the `@font-face` rules of the `asked` families it writes in: of each the faces of
/// the weights it uses.
pub fn into_svg(
    svg: Vec<u8>,
    asked: &[(&'static str, String)],
    fonts: &Fonts,
    told: &mut Vec<FieldAdjustment>,
) -> Vec<u8> {
    let Ok(drawing) = std::str::from_utf8(&svg) else {
        return svg;
    };
    // Behind the opening tag of the root.
    let Some(at) = drawing
        .find("<svg")
        .and_then(|start| Some(start + drawing[start..].find('>')? + 1))
    else {
        return svg;
    };
    let named: BTreeSet<&str> = values(drawing, "font-family").collect();
    let weights: BTreeSet<u16> = values(drawing, "font-weight")
        .filter_map(|weight| weight.parse().ok())
        // Text that says no weight is set in the regular one.
        .chain([400])
        .collect();
    let italic = drawing.contains("font-style=\"italic\"");
    let chars: BTreeSet<char> = drawing.chars().collect();

    let mut rules = String::new();
    let mut done = BTreeSet::new();
    for (field, family) in asked {
        let Some(font) = fonts.named(family) else {
            continue;
        };
        // The drawing may ask by the name the files carry, which the design may shorten.
        let in_file = font
            .faces
            .first()
            .and_then(|face| text::family_in_file(&face.bytes));
        let Some(name) = [Some(font.family.clone()), in_file]
            .into_iter()
            .flatten()
            .find(|name| named.contains(name.as_str()))
        else {
            continue;
        };
        let mut faces: Vec<&Face> = Vec::new();
        for weight in &weights {
            for style in [false, true] {
                if (!style || italic)
                    && let Some(face) = font.face(*weight, style)
                    && done.insert(face.file.clone())
                {
                    faces.push(face);
                }
            }
        }
        for face in faces {
            let cut = font.cut(face, chars.iter().copied());
            if let Some(why) = cut.failed {
                told.push(FieldAdjustment {
                    category: "look".to_owned(),
                    field: (*field).to_owned(),
                    requested: format!("{} cut to the drawing's characters", face.file),
                    rendered: "the whole face".to_owned(),
                    reason: why,
                });
            }
            rules.push_str(&face.rule(&name, &cut.bytes));
        }
    }
    if rules.is_empty() {
        return svg;
    }
    let mut carried = drawing.to_owned();
    carried.insert_str(at, &format!("<style>{rules}</style>"));
    carried.into_bytes()
}

/// The values of an attribute, wherever it is written.
fn values<'a>(drawing: &'a str, attribute: &'a str) -> impl Iterator<Item = &'a str> {
    drawing
        .split(attribute)
        .skip(1)
        .filter_map(|rest| rest.strip_prefix("=\"")?.split('"').next())
}

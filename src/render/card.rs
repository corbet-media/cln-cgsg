//! Renderer for `graphic.card`: title, kicker, number, text, optional picture, and source.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use cgs::Result;
use cgs::mark::{self, Room};
use serde_json::{Map, json};

use crate::brief::CardBrief;
use crate::render::{
    LOGO_ROLE, Rect, RenderInput, Rendered, SvgBuilder, TypeAdaptResult, adapt_style_for_narrowest,
    canvas_height_for_aspect, data_url_for, image_dimensions, pick_image_input,
};
use crate::style::{CanvasGround, Elevation, Polarity, ResolvedStyle, TitleAlign};
use crate::text::{FontSet, xml_escape};

pub(crate) fn min_font(brief: &CardBrief, style: &ResolvedStyle) -> f64 {
    let kicker_sz = style.small_size().max(11.0);
    let title_sz = style.title_size();
    let body_sz = style.label_size().max(12.0);
    let sub_sz = style.subtitle_size().max(style.small_size());
    let mut sf = f64::INFINITY;
    if style.title_align != TitleAlign::None {
        sf = sf.min(title_sz);
    }
    if brief
        .kicker
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        sf = sf.min(kicker_sz);
    }
    if let Some(num) = &brief.number {
        sf = sf.min(body_sz);
        if num.label.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            sf = sf.min(sub_sz);
        }
        if num.delta.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            sf = sf.min(sub_sz.max(style.small_size()).max(12.0));
        }
    }
    if brief.text.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        sf = sf.min(body_sz);
    }
    if style.source_line != crate::style::SourceLine::Omitted
        && brief
            .source
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    {
        sf = sf.min(style.small_size());
    }
    if sf.is_finite() {
        sf
    } else {
        style.small_size()
    }
}

pub(crate) fn adapt_card_for_narrowest(
    brief: &CardBrief,
    style: &ResolvedStyle,
) -> Result<(f64, TypeAdaptResult)> {
    let canvas_w = style.canvas_width.max(240.0);
    let res = adapt_style_for_narrowest(style, canvas_w, brief.narrowest_width, |st| {
        min_font(brief, st)
    })?;
    Ok((canvas_w, res))
}

pub fn render(
    brief: &CardBrief,
    style: &ResolvedStyle,
    fonts: &FontSet,
    inputs: &BTreeMap<String, Vec<RenderInput>>,
) -> Result<Rendered> {
    let (
        canvas_w,
        TypeAdaptResult {
            style: adapted_style,
            adjustments: type_adjs,
        },
    ) = adapt_card_for_narrowest(brief, style)?;
    let style = &adapted_style;
    let pad = style.padding;
    let inner_pad =
        if style.elevation == Elevation::Flat && style.canvas_ground == CanvasGround::Transparent {
            0.0
        } else {
            style.space_step(4).clamp(20.0, 24.0)
        };
    let (sx_neg, sx_pos, sy_neg, sy_pos) =
        if !style.rough && style.elevation == Elevation::HardShadow {
            let (dx, dy) = if let Some(ps) = style.parsed_shadow {
                (ps.dx, ps.dy)
            } else {
                (3.0, 3.0)
            };
            ((-dx).max(0.0), dx.max(0.0), (-dy).max(0.0), dy.max(0.0))
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };
    let card_x = pad + sx_neg;
    let card_y = pad + sy_neg;
    let card_w = (canvas_w - 2.0 * pad - sx_neg - sx_pos).max(120.0);
    let content_x = card_x + inner_pad;
    let content_w = (card_w - 2.0 * inner_pad).max(80.0);

    let pic_info = match &brief.picture {
        Some(role) => {
            let blob = pick_image_input(inputs, Some(role))?;
            let (pw, ph) = image_dimensions(blob)?;
            Some((blob, pw, ph))
        }
        None => None,
    };

    let b_tmp = SvgBuilder::new(canvas_w, 400.0, style, fonts);
    let display_family = b_tmp.display_family.clone();
    let display_weight = b_tmp.display_weight;
    let body_family = b_tmp.body_family.clone();
    let body_weight = b_tmp.body_weight;
    let num_family = b_tmp.numeric_family().to_owned();
    let num_weight = fonts.snap_weight(&num_family, display_weight);

    // Two-column split when a picture is provided and card is wide enough.
    let gap = style
        .element_gap
        .max(style.space_step(3).min(24.0))
        .max(14.0);
    let (text_col_w, pic_col) = if let Some((_, pw, ph)) = pic_info {
        if content_w >= 420.0 {
            let pw_box = (content_w * 0.38).round();
            let ph_box = (pw_box * f64::from(ph) / f64::from(pw))
                .round()
                .clamp(80.0, 320.0);
            (content_w - pw_box - gap, Some((pw_box, ph_box)))
        } else {
            let ph_box = (content_w * f64::from(ph) / f64::from(pw))
                .round()
                .clamp(80.0, 280.0);
            (content_w, Some((content_w, ph_box)))
        }
    } else {
        (content_w, None)
    };

    let kicker_sz = style.small_size().max(11.0);
    let title_sz = style.title_size();
    let body_sz = style.label_size().max(12.0);
    let base_num_sz = (title_sz * 1.75).round().max(28.0);
    let sub_sz = style.subtitle_size().max(style.small_size());
    let sub_w = fonts.snap_weight(&body_family, 600);
    let (num_sz, num_lines, num_label_lines) = if let Some(num) = &brief.number {
        let mut sz = base_num_sz;
        let phone_ref = f64::from(brief.narrowest_width.unwrap_or(360).min(360));
        let min_sz = body_sz.max((9.0 * canvas_w / phone_ref).ceil());
        while sz > min_sz
            && fonts
                .measure(&num.value, &num_family, sz, num_weight, 0.0)
                .width
                > text_col_w
        {
            sz = (sz - 2.0).max(min_sz);
        }
        let wrapped = fonts.wrap_lines(&num.value, text_col_w, &num_family, sz, num_weight, 0.0);
        let lbl_wrapped = num
            .label
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|lbl| fonts.wrap_lines(lbl, text_col_w, &body_family, sub_sz, sub_w, 0.0));
        (sz, Some(wrapped), lbl_wrapped)
    } else {
        (base_num_sz, None, None)
    };

    let kicker_w = fonts.snap_weight(&body_family, 700);
    let kicker_lines = brief
        .kicker
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|k| fonts.wrap_lines(k, text_col_w, &body_family, kicker_sz, kicker_w, 0.04));
    let title_lines = if style.title_align == TitleAlign::None {
        Vec::new()
    } else {
        fonts.wrap_lines(
            &brief.title,
            text_col_w,
            &display_family,
            title_sz,
            display_weight,
            style.tracking_display,
        )
    };
    let text_lines = brief
        .text
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|t| fonts.wrap_lines(t, text_col_w, &body_family, body_sz, body_weight, 0.0));
    // The brand's logo stands at the foot of the card, on the right; the source keeps the rest of
    // that line. Its size: two lines of the body text, never below the brand's smallest, at most
    // half the card. The brand's free space is kept to the text and to the card's edge.
    let logo = style.logo.as_ref().and_then(|logo| {
        let blob = inputs.get(LOGO_ROLE)?.first()?;
        let fit = mark::fit_aspect(
            logo.aspect,
            &Room {
                height: 2.0 * body_sz * style.line_height,
                width: content_w / 2.0,
                min_height: logo.min_height,
                clear_space: logo.clear_space,
            },
        );
        let inset = (fit.clear - inner_pad).max(0.0);
        Some((blob, fit, inset, logo.alt.clone()))
    });
    let source_w = logo.as_ref().map_or(content_w, |(_, fit, inset, _)| {
        (content_w - fit.width - inset - fit.clear.max(gap)).max(80.0)
    });
    let source_h = b_tmp.footer_height(fonts, source_w, brief.source.as_deref());
    let footer_h = logo.as_ref().map_or(source_h, |(_, fit, inset, _)| {
        source_h.max(fit.height + inset)
    });
    // What stands between the body and the foot: the brand's free space where that is more.
    let footer_gap = logo
        .as_ref()
        .map_or(8.0, |(_, fit, _, _)| fit.clear.max(8.0));

    let mut text_h = 0.0;
    let has_below_kicker = !title_lines.is_empty() || num_lines.is_some() || text_lines.is_some();
    let next_below_kicker_sz = if !title_lines.is_empty() {
        title_sz
    } else if num_lines.is_some() {
        num_sz
    } else {
        body_sz
    };
    let kicker_gap = (kicker_sz * 0.34 + next_below_kicker_sz * 0.10 + 4.0)
        .ceil()
        .max(10.0);
    if let Some(kl) = &kicker_lines {
        text_h += (kl.len().saturating_sub(1) as f64) * (kicker_sz * 1.4) + kicker_sz;
        if has_below_kicker {
            text_h += kicker_gap;
        }
    }
    let has_below_title = num_lines.is_some() || text_lines.is_some();
    let next_below_title_sz = if num_lines.is_some() { num_sz } else { body_sz };
    let title_gap = (title_sz * 0.34 + next_below_title_sz * 0.10 + 4.0)
        .ceil()
        .max(10.0);
    if !title_lines.is_empty() {
        let lh_disp = title_sz * style.line_height_display;
        text_h += (title_lines.len().saturating_sub(1) as f64) * lh_disp + title_sz;
        if has_below_title {
            text_h += title_gap;
        }
    }
    let pill_sz = sub_sz.max(style.small_size()).max(12.0);
    let delta_pill_h = pill_sz + 8.0;
    let delta_info = brief
        .number
        .as_ref()
        .and_then(|n| n.delta.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|delta| {
            let delta_w = fonts.snap_weight(&body_family, 700);
            let dm = fonts.measure(delta, &body_family, pill_sz, delta_w, 0.0);
            let pill_w = dm.width + 20.0;
            let num_w = num_lines.as_ref().filter(|nl| nl.len() == 1).map(|nl| {
                fonts
                    .measure(&nl[0], &num_family, num_sz, num_weight, 0.0)
                    .width
            });
            let side_by_side = num_w.is_some_and(|w| w + 14.0 + pill_w <= text_col_w);
            (delta.to_owned(), pill_w, delta_w, num_w, side_by_side)
        });
    let num_to_label_gap = (num_sz * 0.34 + sub_sz * 0.10 + 4.0).ceil().max(16.0);
    let after_num_gap = if delta_info.as_ref().is_some_and(|d| !d.4) {
        14.0
    } else {
        let last_num_sz = if num_label_lines.as_ref().is_some_and(|ll| !ll.is_empty()) {
            sub_sz
        } else {
            num_sz
        };
        (last_num_sz * 0.34 + body_sz * 0.10 + 4.0).ceil().max(14.0)
    };
    if let (Some(_num), Some(n_lines)) = (&brief.number, &num_lines) {
        let side_by_side = delta_info.as_ref().is_some_and(|d| d.4);
        let mut block_h = (n_lines.len().saturating_sub(1) as f64) * (num_sz * 1.4) + num_sz;
        if side_by_side {
            block_h = block_h.max(delta_pill_h);
        }
        text_h += block_h;
        if let Some(ll) = &num_label_lines
            && !ll.is_empty()
        {
            text_h +=
                num_to_label_gap + (ll.len().saturating_sub(1) as f64) * (sub_sz * 1.4) + sub_sz;
        }
        if delta_info.is_some() && !side_by_side {
            text_h += 12.0 + delta_pill_h;
        }
        if text_lines.is_some() {
            text_h += after_num_gap;
        }
    }
    if let Some(tl) = &text_lines {
        let lh = body_sz * style.line_height;
        text_h += (tl.len().saturating_sub(1) as f64) * lh + body_sz;
    }

    let body_h = match pic_col {
        Some((_pw_box, ph_box)) if text_col_w < content_w => text_h.max(ph_box),
        Some((_, ph_box)) => text_h + gap + ph_box,
        None => text_h,
    };

    let min_card_h = inner_pad * 2.0
        + body_h
        + if footer_h > 0.0 {
            footer_h + footer_gap
        } else {
            0.0
        };
    let canvas_h = canvas_height_for_aspect(
        style.aspect,
        canvas_w,
        (min_card_h + 2.0 * pad + sy_neg + sy_pos).ceil(),
    );
    let card_h = (canvas_h - 2.0 * pad - sy_neg - sy_pos).max(min_card_h);
    let total_h = (card_h + 2.0 * pad + sy_neg + sy_pos).max(canvas_h).ceil();

    let mut b = SvgBuilder::new(canvas_w, total_h, style, fonts);
    b.push_bg();

    let card_rect = Rect::new(card_x, card_y, card_w, card_h);
    let card_fill = style.card_fill();
    let card_stroke = match style.elevation {
        Elevation::Flat | Elevation::Tonal => None,
        _ => Some((style.border, style.border_width.max(1.0))),
    };
    let card_bg = if style.rough {
        format!(
            r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{:.2}" ry="{:.2}" fill="{}" stroke="{}" stroke-width="1.5"/>"#,
            b.snap(card_rect.x),
            b.snap(card_rect.y),
            b.snap(card_rect.w),
            b.snap(card_rect.h),
            style.radius,
            style.radius,
            card_fill.hex(),
            style.border.hex()
        )
    } else {
        // A border is drawn along the middle of its line: half of it would stand outside the card.
        let half = card_stroke.map_or(0.0, |(_, width)| 0.5 * width);
        let inside = Rect::new(
            card_rect.x + half,
            card_rect.y + half,
            card_rect.w - 2.0 * half,
            card_rect.h - 2.0 * half,
        );
        b.draw_elevation_rect(inside, style.radius, card_fill, card_stroke)
    };
    b.body.push(format!(
        r#"<g id="mark-card" data-mark="card">{card_bg}</g>"#
    ));
    b.add_mark("card", card_rect, None);

    let mut y = card_y + inner_pad;
    let text_x = content_x;
    let text_col_anchor = match style.title_align {
        TitleAlign::Centre if text_col_w == content_w => ("middle", text_x + 0.5 * text_col_w),
        TitleAlign::Right if text_col_w == content_w => ("end", text_x + text_col_w),
        _ => ("start", text_x),
    };

    if let Some(kl) = &kicker_lines {
        let start_y = y;
        let col = b.ensure_text_contrast_tracked(
            "look",
            "accent",
            style.accent,
            card_fill,
            style.contrast_min,
            kicker_sz,
            kicker_w,
            "adjusted card kicker colour to meet contrast-min",
        );
        let mut g = String::from(r#"<g id="mark-kicker" data-mark="kicker">"#);
        for (li, line) in kl.iter().enumerate() {
            y += kicker_sz;
            let _ = write!(
                g,
                r#"<text x="{:.2}" y="{:.2}" text-anchor="{}" font-family="{}" font-size="{:.2}" font-weight="{kicker_w}" letter-spacing="0.04em" fill="{}">{}</text>"#,
                b.snap(text_col_anchor.1),
                b.snap(y),
                text_col_anchor.0,
                xml_escape(&b.body_family),
                kicker_sz,
                col.hex(),
                xml_escape(line)
            );
            if li + 1 < kl.len() {
                y += kicker_sz * 0.4;
            }
        }
        g.push_str("</g>");
        b.body.push(g);
        b.add_mark(
            "kicker",
            Rect::new(text_x, start_y, text_col_w, (y - start_y).max(kicker_sz)),
            brief.kicker.clone(),
        );
        if has_below_kicker {
            y += kicker_gap;
        }
    }

    if !title_lines.is_empty() {
        let start_y = y;
        let col = b.ensure_text_contrast_tracked(
            "look",
            "ink",
            style.ink,
            card_fill,
            style.contrast_min,
            title_sz,
            b.display_weight,
            "adjusted card title colour to meet contrast-min",
        );
        let lh = title_sz * style.line_height_display;
        let tracking = if style.tracking_display.abs() > 1e-6 {
            format!(" letter-spacing=\"{:.4}em\"", style.tracking_display)
        } else {
            String::new()
        };
        let mut g = String::from(r#"<g id="mark-title" data-mark="title">"#);
        for (li, line) in title_lines.iter().enumerate() {
            y += title_sz;
            let _ = write!(
                g,
                r#"<text x="{:.2}" y="{:.2}" text-anchor="{}" font-family="{}" font-size="{:.2}" font-weight="{}"{} fill="{}">{}</text>"#,
                b.snap(text_col_anchor.1),
                b.snap(y),
                text_col_anchor.0,
                xml_escape(&b.display_family),
                title_sz,
                b.display_weight,
                tracking,
                col.hex(),
                xml_escape(line)
            );
            if li + 1 < title_lines.len() {
                y += lh - title_sz;
            }
        }
        g.push_str("</g>");
        b.body.push(g);
        b.add_mark(
            "title",
            Rect::new(text_x, start_y, text_col_w, (y - start_y).max(title_sz)),
            Some(brief.title.clone()),
        );
        if has_below_title {
            y += title_gap;
        }
    }

    if let (Some(_num_brief), Some(n_lines)) = (&brief.number, &num_lines) {
        let start_y = y;
        let col = b.ensure_text_contrast_tracked(
            "look",
            "accent",
            style.accent,
            card_fill,
            style.contrast_min,
            num_sz,
            num_weight,
            "adjusted card KPI number colour to meet contrast-min",
        );
        let mut g = String::from(r#"<g id="mark-number" data-mark="number">"#);
        let num_lh = num_sz * 1.4;
        let draw_delta_pill = |g: &mut String,
                               b: &SvgBuilder<'_>,
                               pill_x: f64,
                               pill_top: f64,
                               delta: &str,
                               pill_w: f64,
                               delta_w: u16| {
            let pill_rx = (delta_pill_h * 0.5).min(style.radius.max(6.0));
            let (delta_field, base_delta_col) = if delta.starts_with('+') {
                ("success", style.success)
            } else if delta.starts_with('-') {
                ("accent", style.accent)
            } else {
                ("ink-muted", style.ink_muted)
            };
            let pill_fill = style.surface_alt;
            let pill_border = b.ensure_contrast_tracked(
                "look",
                delta_field,
                base_delta_col,
                card_fill,
                style.mark_contrast_min,
                "adjusted card delta border to meet mark-contrast-min",
            );
            let delta_ink = b.ensure_text_contrast_tracked(
                "look",
                delta_field,
                base_delta_col,
                pill_fill,
                style.contrast_min,
                pill_sz,
                delta_w,
                "adjusted card delta text colour to meet contrast-min",
            );
            let pill_bg_id = b.next_aux_id("cgsg-backing");
            let text_center_x = pill_x + 0.5 * pill_w;
            let baseline_y = pill_top + 0.5 * delta_pill_h + 0.35 * pill_sz;
            let _ = write!(
                g,
                r#"<rect id="{pill_bg_id}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{pill_rx:.2}" ry="{pill_rx:.2}" fill="{}" stroke="{}" stroke-width="1.2"/><text x="{:.2}" y="{:.2}" text-anchor="middle" font-family="{}" font-size="{pill_sz:.2}" font-weight="{delta_w}" fill="{}">{}</text>"#,
                b.snap(pill_x),
                b.snap(pill_top),
                b.snap(pill_w),
                b.snap(delta_pill_h),
                pill_fill.hex(),
                pill_border.hex(),
                b.snap(text_center_x),
                b.snap(baseline_y),
                xml_escape(&b.body_family),
                delta_ink.hex(),
                xml_escape(delta)
            );
        };
        let (num_anchor, num_x, side_pill_x) = if let Some((_, pw, _, Some(nw), true)) = &delta_info
        {
            match text_col_anchor.0 {
                "middle" => {
                    let left = text_col_anchor.1 - 0.5 * (*nw + 14.0 + *pw);
                    ("start", left, left + *nw + 14.0)
                }
                "end" => {
                    let px = text_col_anchor.1 - *pw;
                    ("end", px - 14.0, px)
                }
                _ => (
                    text_col_anchor.0,
                    text_col_anchor.1,
                    text_col_anchor.1 + *nw + 14.0,
                ),
            }
        } else {
            (text_col_anchor.0, text_col_anchor.1, text_col_anchor.1)
        };
        for (li, line) in n_lines.iter().enumerate() {
            y += num_sz;
            let _ = write!(
                g,
                r#"<text x="{:.2}" y="{:.2}" text-anchor="{num_anchor}" font-family="{}" font-size="{num_sz:.2}" font-weight="{num_weight}" fill="{}">{}</text>"#,
                b.snap(num_x),
                b.snap(y),
                xml_escape(&num_family),
                col.hex(),
                xml_escape(line)
            );
            if li + 1 < n_lines.len() {
                y += num_lh - num_sz;
            }
        }
        if let Some((delta, pw, dw, _, true)) = &delta_info {
            let pill_top = (y - 0.5 * (num_sz * 0.72) - 0.5 * delta_pill_h).max(start_y);
            draw_delta_pill(&mut g, &b, side_pill_x, pill_top, delta, *pw, *dw);
            y = y.max(start_y + delta_pill_h);
        }
        // Separate label and delta cleanly: never combine them with brackets behind the label.
        if let Some(ll) = &num_label_lines
            && !ll.is_empty()
        {
            y += num_to_label_gap;
            let label_ink = b.ensure_text_contrast_tracked(
                "look",
                "ink-muted",
                style.ink_muted,
                card_fill,
                style.contrast_min,
                sub_sz,
                sub_w,
                "adjusted card number label to meet contrast-min",
            );
            for (li, line) in ll.iter().enumerate() {
                y += sub_sz;
                let _ = write!(
                    g,
                    r#"<text x="{:.2}" y="{:.2}" text-anchor="{}" font-family="{}" font-size="{:.2}" font-weight="{sub_w}" fill="{}">{}</text>"#,
                    b.snap(text_col_anchor.1),
                    b.snap(y),
                    text_col_anchor.0,
                    xml_escape(&b.body_family),
                    sub_sz,
                    label_ink.hex(),
                    xml_escape(line)
                );
                if li + 1 < ll.len() {
                    y += sub_sz * 0.4;
                }
            }
        }
        if let Some((delta, pw, dw, _, false)) = &delta_info {
            let pill_top = y + 12.0;
            let pill_x = match text_col_anchor.0 {
                "middle" => text_col_anchor.1 - 0.5 * *pw,
                "end" => text_col_anchor.1 - *pw,
                _ => text_col_anchor.1,
            };
            draw_delta_pill(&mut g, &b, pill_x, pill_top, delta, *pw, *dw);
            y = pill_top + delta_pill_h;
        }
        g.push_str("</g>");
        b.body.push(g);
        b.add_mark(
            "number",
            Rect::new(text_x, start_y, text_col_w, (y - start_y).max(num_sz)),
            Some(_num_brief.value.clone()),
        );
        if text_lines.is_some() {
            y += after_num_gap;
        }
    }

    if let Some(tl) = &text_lines {
        let start_y = y;
        let col = b.ensure_text_contrast_tracked(
            "look",
            "ink",
            style.ink,
            card_fill,
            style.contrast_min,
            body_sz,
            b.body_weight,
            "adjusted card body text to meet contrast-min",
        );
        let lh = body_sz * style.line_height;
        let mut g = String::from(r#"<g id="mark-text" data-mark="text">"#);
        for (li, line) in tl.iter().enumerate() {
            y += body_sz;
            let _ = write!(
                g,
                r#"<text x="{:.2}" y="{:.2}" text-anchor="{}" font-family="{}" font-size="{:.2}" font-weight="{}" fill="{}">{}</text>"#,
                b.snap(text_col_anchor.1),
                b.snap(y),
                text_col_anchor.0,
                xml_escape(&b.body_family),
                body_sz,
                b.body_weight,
                col.hex(),
                xml_escape(line)
            );
            if li + 1 < tl.len() {
                y += lh - body_sz;
            }
        }
        g.push_str("</g>");
        b.body.push(g);
        b.add_mark(
            "text",
            Rect::new(text_x, start_y, text_col_w, (y - start_y).max(body_sz)),
            brief.text.clone(),
        );
    }

    if let (Some((blob, _, _)), Some((pw_box, ph_box))) = (pic_info, pic_col) {
        let (px, py) = if text_col_w < content_w {
            (content_x + text_col_w + gap, card_y + inner_pad)
        } else {
            (content_x, y + gap)
        };
        let pic_rect = Rect::new(px, py, pw_box, ph_box);
        let rx = style.radius.min(12.0);
        let clip_id = "cgsg-card-pic-clip";
        b.defs.push(format!(
            r#"<clipPath id="{clip_id}"><rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{rx:.2}" ry="{rx:.2}"/></clipPath>"#,
            pic_rect.x, pic_rect.y, pic_rect.w, pic_rect.h
        ));
        let inner_elem = if style.rough {
            format!(
                r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{rx:.2}" ry="{rx:.2}" fill="{}" stroke="{}" stroke-width="1.5"/>"#,
                pic_rect.x,
                pic_rect.y,
                pic_rect.w,
                pic_rect.h,
                style.surface_alt.hex(),
                style.border.hex()
            )
        } else {
            let url = data_url_for(blob);
            format!(
                r#"<image x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" href="{}" preserveAspectRatio="xMidYMid slice" clip-path="url(#{clip_id})"/>"#,
                pic_rect.x, pic_rect.y, pic_rect.w, pic_rect.h, url
            )
        };
        b.body.push(format!(
            r#"<g id="mark-picture" data-mark="picture">{inner_elem}</g>"#
        ));
        b.add_mark("picture", pic_rect, None);
    }

    b.draw_source_footer(
        fonts,
        Rect::new(
            content_x,
            card_y + inner_pad,
            source_w,
            card_h - 2.0 * inner_pad,
        ),
        brief.source.as_deref(),
        None,
        card_fill,
    );
    if let Some((blob, fit, inset, alt)) = logo {
        let rect = Rect::new(
            content_x + content_w - inset - fit.width,
            card_y + card_h - inner_pad - inset - fit.height,
            fit.width,
            fit.height,
        );
        let picture = if style.rough {
            format!(
                r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{}" stroke="{}" stroke-width="1.5"/>"#,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                style.surface_alt.hex(),
                style.border.hex()
            )
        } else {
            format!(
                r#"<image x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" href="{}" preserveAspectRatio="xMidYMid meet" aria-label="{}"/>"#,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                data_url_for(blob),
                xml_escape(&alt)
            )
        };
        b.body.push(format!(
            r#"<g id="mark-logo" data-mark="logo">{picture}</g>"#
        ));
        b.add_mark("logo", rect, Some(alt));
    }
    b.add_mark(
        "canvas",
        Rect::new(0.0, 0.0, canvas_w, total_h),
        Some(brief.title.clone()),
    );

    let svg = b.finish_svg();
    let (png, width, height) = b.convert_to_png(&svg, fonts)?;
    let mut settings = Map::new();
    settings.insert("description".to_owned(), json!(style.description_name));
    settings.insert(
        "polarity".to_owned(),
        json!(if style.polarity == Polarity::Dark {
            "dark"
        } else {
            "light"
        }),
    );
    let colour_adjustments = {
        for adj in type_adjs {
            b.record_raw_adjustment(adj);
        }
        b.into_adjustments()
    };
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

//! Renderer for `graphic.chart`: bar, line, area, and scatter charts.

use std::fmt::Write as _;

use cgs::{Refusal, Result};
use cgs_colour::{Rgba, ensure_contrast};
use cgs_design::number::Form;
use serde_json::{Map, json};

use crate::brief::{BarOrientation, ChartBrief, ChartKind, ChartX};
use crate::render::{
    MAX_ADAPT_TYPE_BASE, Rect, Rendered, SvgBuilder, TypeAdaptResult, adapt_style_for_narrowest,
    canvas_height_for_aspect, pick_muted_highlight_complement, snap_geom, svg_id,
    sync_type_adjustment_width,
};
use crate::style::{
    ColourAdjustment, CurveInterpolation, DashStyle, Gridlines, LabelBacking, LabelPlacement,
    LegendPosition, NumberFormat, PaintMode, PointMarkers, Polarity, ResolvedStyle, Ticks,
    ZeroBaseline,
};
use crate::text::{FontSet, xml_escape};

fn series_pair_has_encoding(brief: &ChartBrief, style: &ResolvedStyle, i: usize, j: usize) -> bool {
    if i == j {
        return true;
    }
    match brief.chart {
        ChartKind::Bar => style.paint == PaintMode::Patterned && brief.series.len() <= 16,
        ChartKind::Scatter => i % 4 != j % 4,
        ChartKind::Line | ChartKind::Area => {
            let has_direct_end = matches!(
                style.label_placement,
                LabelPlacement::Direct | LabelPlacement::Mixed | LabelPlacement::Callout
            );
            if has_direct_end {
                return true;
            }
            let dash_kind = |idx: usize| -> u8 {
                if brief.series.len() > 1 && idx > 0 && style.dash_style == DashStyle::Solid {
                    match idx % 3 {
                        1 => 1,
                        2 => 2,
                        _ => 0,
                    }
                } else {
                    0
                }
            };
            if dash_kind(i) != dash_kind(j) {
                return true;
            }
            style.point_markers != PointMarkers::None && i % 4 != j % 4
        }
    }
}

fn series_lacks_separation(brief: &ChartBrief, style: &ResolvedStyle, colors: &[Rgba]) -> bool {
    for i in 0..colors.len() {
        for j in (i + 1)..colors.len() {
            if !series_pair_has_encoding(brief, style, i, j)
                && crate::style::min_cvd_oklab(colors[i], colors[j]) < 0.062
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn resolve_chart_series_style(
    brief: &ChartBrief,
    style: &ResolvedStyle,
    bg_ref: Rgba,
) -> Result<(ResolvedStyle, Vec<Rgba>, Vec<ColourAdjustment>)> {
    let mut active = style.clone();
    let highlighted_idx = brief.series.iter().position(|s| s.highlight);
    let (colors, mut adjs, _) =
        active.resolved_series_colours_tracked(brief.series.len(), highlighted_idx, bg_ref);
    if series_lacks_separation(brief, &active, &colors) {
        if brief.chart == ChartKind::Bar
            && !active.paint_explicit
            && !active.rough
            && brief.series.len() <= 16
        {
            let requested = active.paint_name().to_owned();
            active.paint = PaintMode::Patterned;
            adjs.push(ColourAdjustment {
                category: "graphic".to_owned(),
                field: "paint".to_owned(),
                requested,
                rendered: "patterned".to_owned(),
                reason: format!(
                    "{} series cannot keep CVD separation by solid colour alone at graphic.mark-contrast-min {:.1}; added distinct pattern fills",
                    brief.series.len(),
                    active.mark_contrast_min
                ),
            });
        } else {
            return Err(Refusal::invalid(format!(
                "{} series cannot keep CVD separation under graphic.mark-contrast-min {:.1} on {}{}; reduce series, enable direct/marker encoding, or allow patterned paint",
                brief.series.len(),
                active.mark_contrast_min,
                bg_ref.hex(),
                if active.paint_explicit {
                    " with explicit graphic.paint"
                } else {
                    ""
                }
            )));
        }
    }
    if brief.bare_value_axis() && active.zero_baseline == ZeroBaseline::DataRange {
        adjs.push(ColourAdjustment {
            category: "graphic".to_owned(),
            field: "zero-baseline".to_owned(),
            requested: "data-range".to_owned(),
            rendered: "always".to_owned(),
            reason: "without numbers on the axis nothing tells the reader where the bars begin, so they begin at zero".to_owned(),
        });
    }
    Ok((active, colors, adjs))
}

/// On a bare value axis the values at the bars are all the reader has, so a look that writes none
/// there cannot draw it.
fn refuse_bare_axis_without_values(brief: &ChartBrief, style: &ResolvedStyle) -> Result<()> {
    if brief.bare_value_axis()
        && matches!(
            style.label_placement,
            LabelPlacement::Legend | LabelPlacement::None
        )
    {
        return Err(Refusal::invalid(
            "valueAxis \"bare\" needs the values at the bars, and graphic.label-placement writes none there; omit valueAxis or use a description with direct labels",
        ));
    }
    Ok(())
}

/// Whether the value written in `at` is not covered by one that is there already. With numbers on
/// the axis a bar can be read against them without its value; on a bare axis the value would be
/// lost, so there one that is covered, or cut at the edge of the picture, refuses the chart.
fn value_has_room(
    brief: &ChartBrief,
    value: &str,
    at: Rect,
    others: &[Rect],
    canvas_w: f64,
) -> Result<bool> {
    let free = !others.iter().any(|other| other.intersects(at));
    let cut = at.x < 0.0 || at.right() > canvas_w;
    if brief.bare_value_axis() && (!free || cut) {
        return Err(Refusal::invalid(format!(
            "the value {value:?} has no room at its bar, and valueAxis \"bare\" leaves no other place to read it; omit valueAxis, write shorter labels, or use orientation \"horizontal\""
        )));
    }
    Ok(free)
}

/// The gap around the bars of one category, the gap between them, and the width of one bar, in a
/// plot `plot_w` wide. No bar is wider than one of three that share the plot: a single one would
/// fill it like a wall, and two would read as areas.
fn bar_widths(plot_w: f64, n_cats: usize, n_series: usize, element_gap: f64) -> (f64, f64, f64) {
    let gap_in = |slot: f64| (slot * 0.24).max(element_gap.min(slot * 0.4));
    let cat_slot = plot_w / n_cats as f64;
    let outer_gap = gap_in(cat_slot);
    let inner_gap = if n_series > 1 { 3.0 } else { 0.0 };
    let inner_gaps = inner_gap * (n_series - 1) as f64;
    let bar_w = ((cat_slot - outer_gap - inner_gaps) / n_series as f64).max(4.0);
    let third = plot_w / 3.0;
    let widest = third - gap_in(third);
    if bar_w <= widest {
        return (outer_gap, inner_gap, bar_w);
    }
    let bars = widest * n_series as f64 + inner_gaps;
    (cat_slot - bars, inner_gap, widest)
}

fn chart_min_font(style: &ResolvedStyle) -> f64 {
    let mut sf = style.small_size().max(10.5);
    if style.title_align != crate::style::TitleAlign::None {
        sf = sf.min(style.title_size()).min(style.subtitle_size());
    }
    sf
}

fn max_serviceable_width(style: &ResolvedStyle, nw: Option<u32>) -> f64 {
    let Some(nw) = nw else {
        return 1400.0;
    };
    let base = style.type_base.max(1.0);
    let factor = (MAX_ADAPT_TYPE_BASE / base).max(1.0);
    let mut max_s = style.clone();
    max_s.type_base = style.type_base * factor;
    if let Some(steps) = &style.type_steps {
        max_s.type_steps = Some(steps.iter().map(|v| v * factor).collect());
    }
    let max_sf = chart_min_font(&max_s);
    (max_sf * f64::from(nw) / 9.0).floor().max(360.0)
}

pub(crate) fn adapt_chart_for_narrowest(
    brief: &ChartBrief,
    style: &ResolvedStyle,
    fonts: &FontSet,
) -> Result<TypeAdaptResult> {
    let mut adapted_w = style.canvas_width.max(360.0);
    let mut adapted =
        adapt_style_for_narrowest(style, adapted_w, brief.narrowest_width, chart_min_font)?;
    if let Some(nw) = brief.narrowest_width {
        let mut out = render_inner(brief, &adapted.style, fonts, true)?;
        for _ in 0..16 {
            let final_w = f64::from(out.width);
            let min_f = chart_min_font(&adapted.style);
            let ok = min_f * (f64::from(nw) / final_w).min(1.0) + 0.05 >= 9.0;
            if ok && (final_w - adapted_w).abs() <= 0.5 {
                break;
            }
            let next = adapt_style_for_narrowest(style, final_w, Some(nw), chart_min_font)?;
            let tb_changed = (next.style.type_base - adapted.style.type_base).abs() > 0.05;
            adapted = next;
            adapted_w = final_w;
            if !tb_changed && min_f * (f64::from(nw) / final_w).min(1.0) + 0.05 >= 9.0 {
                break;
            }
            out = render_inner(brief, &adapted.style, fonts, true)?;
        }
        let final_w = f64::from(out.width);
        let sf = chart_min_font(&adapted.style);
        if sf * (f64::from(nw) / final_w).min(1.0) + 0.05 < 9.0 {
            let serve_w = (9.0 * final_w / sf.max(1.0)).ceil() as u32;
            return Err(cgs::Refusal::invalid(format!(
                "chart text ({sf:.1} px in {final_w:.0} px SVG) cannot stay readable at narrowestWidth {nw} px; smallest serviceable width is {serve_w} px"
            )));
        }
        if (final_w - adapted_w).abs() > 0.5 {
            sync_type_adjustment_width(&mut adapted.adjustments, final_w);
        }
    }
    Ok(adapted)
}

/// Draws the chart, or refuses what [`ChartBrief::check`] refuses: a brief filled by a program and
/// not read from an order comes here unchecked.
pub fn render(brief: &ChartBrief, style: &ResolvedStyle, fonts: &FontSet) -> Result<Rendered> {
    brief.check()?;
    let adapted = adapt_chart_for_narrowest(brief, style, fonts)?;
    let mut out = render_inner(brief, &adapted.style, fonts, false)?;
    for adj in adapted.adjustments {
        if !out
            .colour_adjustments
            .iter()
            .any(|a| a.category == adj.category && a.field == adj.field)
        {
            out.colour_adjustments.push(adj);
        }
    }
    Ok(out)
}

fn render_inner(
    brief: &ChartBrief,
    style: &ResolvedStyle,
    fonts: &FontSet,
    width_only: bool,
) -> Result<Rendered> {
    refuse_bare_axis_without_values(brief, style)?;
    let bare_axis = brief.bare_value_axis();
    let canvas_w = style.canvas_width.max(360.0);
    let pad = style.padding;
    let explicit_subtitle = brief.subtitle.as_deref().filter(|s| !s.trim().is_empty());
    let (subtitle, sub_mark_name) = match explicit_subtitle {
        Some(s) => (Some(s), "subtitle"),
        None => (Some(brief.takeaway.as_str()), "takeaway"),
    };

    let probe = SvgBuilder::new(canvas_w, 500.0, style, fonts);
    let inner_w = (canvas_w - 2.0 * pad).max(160.0);
    let footer_h = probe.footer_height(fonts, inner_w, brief.source.as_deref());

    let needs_legend = (matches!(
        style.label_placement,
        LabelPlacement::Legend | LabelPlacement::Mixed
    ) && (brief.series.len() > 1
        || style.label_placement == LabelPlacement::Legend))
        || (matches!(brief.chart, ChartKind::Bar | ChartKind::Scatter)
            && brief.series.len() > 1
            && style.label_placement != LabelPlacement::None);

    let legend_sz = style.small_size().max(11.0);
    let legend_side_w = if needs_legend
        && matches!(
            style.legend_position,
            LegendPosition::Left | LegendPosition::Right
        ) {
        brief
            .series
            .iter()
            .map(|s| {
                let lw = fonts.snap_weight(&probe.body_family, 500);
                fonts
                    .measure(&s.name, &probe.body_family, legend_sz, lw, 0.0)
                    .width
                    + 32.0
            })
            .fold(80.0_f64, f64::max)
            .min(inner_w * 0.28)
    } else {
        0.0
    };

    // Compute Y domain honoring zero-baseline.
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    for y in brief.values() {
        y_min = y_min.min(y);
        y_max = y_max.max(y);
    }
    let force_zero = match style.zero_baseline {
        ZeroBaseline::Always => true,
        ZeroBaseline::AlwaysForLength => matches!(brief.chart, ChartKind::Bar | ChartKind::Area),
        ZeroBaseline::DataRange => bare_axis,
    };
    if force_zero {
        y_min = y_min.min(0.0);
        y_max = y_max.max(0.0);
    }
    if (y_max - y_min).abs() < 1e-9 {
        y_max = y_min + 1.0;
    }
    let (y_lo, y_hi, mut y_ticks) = nice_ticks(y_min, y_max, 5, force_zero);
    if bare_axis {
        // Numbers, tick marks and grid lines are all drawn from this list.
        y_ticks.clear();
    }

    let numeric_x_mode = brief.chart == ChartKind::Scatter
        || (matches!(brief.chart, ChartKind::Line | ChartKind::Area)
            && brief
                .series
                .iter()
                .all(|s| s.points.iter().all(|p| matches!(p.x, ChartX::Number(_)))));
    let (x_lo, x_hi, x_num_ticks) = if numeric_x_mode {
        let mut xmin = f64::INFINITY;
        let mut xmax = f64::NEG_INFINITY;
        for s in &brief.series {
            for p in &s.points {
                if let ChartX::Number(v) = p.x {
                    xmin = xmin.min(v);
                    xmax = xmax.max(v);
                }
            }
        }
        if (xmax - xmin).abs() < 1e-9 {
            xmax = xmin + 1.0;
        }
        nice_ticks(xmin, xmax, 5, false)
    } else {
        (0.0, 0.0, Vec::new())
    };

    // If any value or axis tick (including numeric X ticks) reaches 10,000 under the default rule,
    // group every number from 1,000 up; otherwise group none. Explicit number-format always wins.
    let mut resolved_style_buf = style.clone();
    if style.number_format == NumberFormat::GroupedFrom10k {
        let mut max_abs = y_ticks
            .iter()
            .chain(x_num_ticks.iter())
            .map(|v| v.abs())
            .fold(0.0_f64, f64::max);
        max_abs = brief.values().fold(max_abs, |max, y| max.max(y.abs()));
        for s in &brief.series {
            for p in &s.points {
                if let ChartX::Number(xv) = p.x {
                    max_abs = max_abs.max(xv.abs());
                }
            }
        }
        for a in &brief.annotations {
            max_abs = max_abs.max(a.y.abs());
            if let ChartX::Number(xv) = a.x {
                max_abs = max_abs.max(xv.abs());
            }
        }
        resolved_style_buf.number_format = if max_abs >= 10_000.0 {
            NumberFormat::Grouped
        } else {
            NumberFormat::Plain
        };
    }
    let style = &resolved_style_buf;

    let tick_sz = style.small_size().max(10.5);
    let y_tick_labels: Vec<String> = y_ticks.iter().map(|&v| style.written(v)).collect();
    let max_y_tick_w = y_tick_labels
        .iter()
        .map(|l| {
            let nf = probe.numeric_family().to_owned();
            let nw = fonts.snap_weight(&nf, 400);
            fonts.measure(l, &nf, tick_sz, nw, 0.0).width
        })
        .fold(if bare_axis { 0.0 } else { 24.0_f64 }, f64::max);

    let y_axis_title_w = if brief.y_label.is_some() || brief.unit.is_some() {
        tick_sz * 2.0
    } else {
        0.0
    };
    let bar_top_label_h = if brief.chart == ChartKind::Bar
        && matches!(
            style.label_placement,
            LabelPlacement::Direct | LabelPlacement::Mixed | LabelPlacement::Callout
        ) {
        let extra = if style.label_placement == LabelPlacement::Callout {
            10.0
        } else {
            0.0
        };
        tick_sz * 1.5 + 6.0 + extra
    } else {
        0.0
    };
    let has_negative_bars = brief.chart == ChartKind::Bar
        && brief.values().any(|y| y < 0.0)
        && matches!(
            style.label_placement,
            LabelPlacement::Direct | LabelPlacement::Mixed | LabelPlacement::Callout
        );
    let bar_bot_label_h = if has_negative_bars {
        tick_sz * 1.5 + 8.0
    } else {
        0.0
    };
    let x_axis_title_h = if brief.x_label.is_some() {
        tick_sz * 1.7
    } else {
        0.0
    };
    let n_cat_est = brief
        .series
        .iter()
        .map(|s| s.points.len())
        .max()
        .unwrap_or(1)
        .max(1);
    let end_lbl_est = if matches!(brief.chart, ChartKind::Line | ChartKind::Area)
        && matches!(
            style.label_placement,
            LabelPlacement::Direct | LabelPlacement::Mixed | LabelPlacement::Callout
        ) {
        let ew = brief
            .series
            .iter()
            .map(|s| {
                let lw = fonts.snap_weight(&probe.body_family, 600);
                fonts
                    .measure(&s.name, &probe.body_family, tick_sz, lw, 0.0)
                    .width
                    + if style.label_placement == LabelPlacement::Callout {
                        36.0
                    } else {
                        28.0
                    }
            })
            .fold(0.0_f64, f64::max);
        ew.min(inner_w * 0.42)
    } else {
        0.0
    };
    let x_pad_est = if matches!(brief.chart, ChartKind::Bar) {
        0.0
    } else {
        36.0
    };
    let est_non_plot_w = canvas_w
        - (inner_w
            - max_y_tick_w
            - y_axis_title_w
            - legend_side_w
            - end_lbl_est
            - x_pad_est
            - 20.0);
    let x_lbl_snap_w = fonts.snap_weight(&probe.body_family, 400);
    let measure_wrapped_x = |lbl: &str, max_w: f64, sz: f64| -> (Vec<String>, f64) {
        let lines = fonts.wrap_lines(
            lbl,
            max_w.max(54.0),
            &probe.body_family,
            sz,
            x_lbl_snap_w,
            0.0,
        );
        let w = lines
            .iter()
            .map(|ln| {
                fonts
                    .measure(ln, &probe.body_family, sz, x_lbl_snap_w, 0.0)
                    .width
            })
            .fold(0.0_f64, f64::max);
        (lines, w)
    };
    let max_cat_w_at = |sz: f64| -> f64 {
        brief
            .series
            .iter()
            .flat_map(|s| s.points.iter())
            .map(|p| {
                let lbl = match &p.x {
                    ChartX::Label(l) => l.clone(),
                    ChartX::Number(n) => style.written(*n),
                };
                fonts
                    .measure(&lbl, &probe.body_family, sz, x_lbl_snap_w, 0.0)
                    .width
            })
            .fold(0.0_f64, f64::max)
    };
    let mut raw_cat_names = Vec::new();
    for s in &brief.series {
        for p in &s.points {
            let lbl = match &p.x {
                ChartX::Label(l) => l.clone(),
                ChartX::Number(n) => style.written(*n),
            };
            if !raw_cat_names.contains(&lbl) {
                raw_cat_names.push(lbl);
            }
        }
    }
    let ordered_seq = has_meaningful_order(&raw_cat_names);
    let max_cat_w = max_cat_w_at(tick_sz);
    let is_horizontal_bar = if brief.chart == ChartKind::Bar {
        match brief.orientation {
            Some(BarOrientation::Horizontal) => true,
            Some(BarOrientation::Vertical) => false,
            None | Some(BarOrientation::Auto) => {
                let plot_w = (canvas_w - est_non_plot_w).max(120.0);
                n_cat_est > 1
                    && (max_cat_w + 10.0 > plot_w / n_cat_est as f64
                        || (bare_axis
                            && !values_fit_beside_each_other(
                                brief, style, fonts, &probe, plot_w, n_cat_est,
                            )))
            }
        }
    } else {
        false
    };
    if is_horizontal_bar {
        return render_horizontal_bar_chart(
            brief,
            style,
            fonts,
            canvas_w,
            subtitle,
            sub_mark_name,
            needs_legend,
            legend_sz,
            legend_side_w,
            y_lo,
            y_hi,
            &y_ticks,
            &y_tick_labels,
            footer_h,
            width_only,
        );
    }

    // Try fitting categorical X labels on a single row using smaller legible type (>= phone
    // floor) or every-second-label thinning (for ordered sequences) before staggering rows.
    let min_x_tick_sz = brief.narrowest_width.map_or(10.5, |nw| {
        let scale = (f64::from(nw) / canvas_w).min(1.0);
        (9.2 / scale).ceil().max(10.5)
    });
    let base_plot_w = (canvas_w - est_non_plot_w).max(120.0);
    let slot_1row = base_plot_w / n_cat_est as f64;
    let mut x_tick_sz = tick_sz;
    let mut max_cat_w_eff = max_cat_w;
    let mut x_tick_step = 1usize;
    let mut stagger_rows = 1usize;
    if !numeric_x_mode && n_cat_est > 1 && max_cat_w + 8.0 > slot_1row {
        let mut fitted_1row = None;
        for cand in [14.0, 12.5, 11.5, 10.5] {
            if cand < tick_sz && cand >= min_x_tick_sz {
                let w = max_cat_w_at(cand);
                if w + 8.0 <= slot_1row {
                    fitted_1row = Some((cand, w));
                    break;
                }
            }
        }
        if let Some((cand, w)) = fitted_1row {
            x_tick_sz = cand;
            max_cat_w_eff = w;
        } else if !matches!(brief.chart, ChartKind::Bar) && ordered_seq && n_cat_est >= 6 {
            let mut fitted_2step = None;
            for cand in [tick_sz, 14.0, 12.5, 11.5, 10.5] {
                if cand <= tick_sz && cand >= min_x_tick_sz {
                    let w = max_cat_w_at(cand);
                    if w + 8.0 <= 2.0 * slot_1row {
                        fitted_2step = Some((cand, w));
                        break;
                    }
                }
            }
            if let Some((cand, w)) = fitted_2step {
                x_tick_sz = cand;
                max_cat_w_eff = w;
                x_tick_step = 2;
            } else {
                stagger_rows = 2;
            }
        } else {
            stagger_rows = 2;
        }
    }
    let mut canvas_w = canvas_w;
    let mut x_wrap_w = f64::INFINITY;
    let mut max_cat_lines = 1usize;
    let mut max_w_after_wrap = max_cat_w_eff;
    if !numeric_x_mode && n_cat_est > 1 && x_tick_step == 1 && stagger_rows > 1 {
        let slot_2row = 2.0 * base_plot_w / n_cat_est as f64 - 10.0;
        if max_cat_w_eff > slot_2row {
            // Try wrapping multi-word categorical labels inside 2-row horizontal space.
            let target_wrap = slot_2row.max(92.0);
            max_w_after_wrap = 0.0_f64;
            for p in brief.series.iter().flat_map(|s| s.points.iter()) {
                let lbl = match &p.x {
                    ChartX::Label(l) => l.clone(),
                    ChartX::Number(n) => style.written(*n),
                };
                let (lines, w) = measure_wrapped_x(&lbl, target_wrap, x_tick_sz);
                max_cat_lines = max_cat_lines.max(lines.len());
                max_w_after_wrap = max_w_after_wrap.max(w);
            }
            x_wrap_w = target_wrap;
            let needed_plot_w = (max_w_after_wrap + 16.0) * (n_cat_est as f64 / 2.0);
            if !style.canvas_width_explicit && needed_plot_w > base_plot_w {
                let cap_w = max_serviceable_width(style, brief.narrowest_width);
                let widened = (est_non_plot_w + needed_plot_w)
                    .min(1400.0)
                    .min(cap_w)
                    .max(canvas_w);
                if adapt_style_for_narrowest(style, widened, brief.narrowest_width, chart_min_font)
                    .is_ok()
                {
                    canvas_w = widened;
                }
            }
            let final_plot_w = (canvas_w - est_non_plot_w).max(120.0);
            while stagger_rows < 4
                && (max_w_after_wrap + 10.0) * (n_cat_est as f64)
                    > (stagger_rows as f64) * final_plot_w
            {
                stagger_rows += 1;
            }
        }
    }
    let x_edge_overhang = if !numeric_x_mode && n_cat_est > 0 {
        let final_slot = (canvas_w - est_non_plot_w).max(120.0) / n_cat_est as f64;
        (0.5 * max_w_after_wrap - 0.5 * final_slot + 8.0).max(0.0)
    } else {
        0.0
    };
    let inner_w = (canvas_w - 2.0 * pad).max(180.0);
    let title_h = {
        let mut tprobe = SvgBuilder::new(canvas_w, 500.0, style, fonts);
        tprobe.draw_title_block_with_sub_mark(
            fonts,
            Rect::new(pad, pad, inner_w, 400.0),
            &brief.title,
            subtitle,
            sub_mark_name,
        ) - pad
    };
    let legend_h = if needs_legend
        && matches!(
            style.legend_position,
            LegendPosition::Top | LegendPosition::Bottom
        ) {
        let rows =
            horizontal_legend_rows(fonts, &probe.body_family, legend_sz, inner_w, &brief.series);
        (rows as f64) * (legend_sz * 1.6) + 14.0
    } else {
        0.0
    };
    let eff_x_sz = if numeric_x_mode { tick_sz } else { x_tick_sz };
    let x_axis_clear = (0.45 * eff_x_sz).max(8.0);
    let x_line_step = eff_x_sz * style.line_height.max(1.45);
    let x_row_h = max_cat_lines as f64 * x_line_step + 6.0;
    let x_tick_h = (stagger_rows as f64) * x_row_h + 16.0 + x_axis_clear + bar_bot_label_h;

    let has_direct_end_labels = matches!(brief.chart, ChartKind::Line | ChartKind::Area)
        && matches!(
            style.label_placement,
            LabelPlacement::Direct | LabelPlacement::Mixed | LabelPlacement::Callout
        );
    let end_lbl_min_h = if has_direct_end_labels {
        (brief.series.len() as f64) * (tick_sz * 1.7 + 10.0)
    } else {
        0.0
    };
    let min_plot_h = 220.0_f64.max(end_lbl_min_h);
    let inside_legend_pad = if needs_legend && style.legend_position == LegendPosition::Inside {
        (brief.series.len() as f64 * (legend_sz * 1.5)).min(80.0)
    } else {
        0.0
    };
    let plot_top_pad = (8.0 + bar_top_label_h)
        .max((style.subtitle_size() * 0.32 + tick_sz * 0.75 + 4.0 - style.element_gap).max(8.0));
    let natural_h = pad
        + title_h
        + legend_h
        + inside_legend_pad
        + plot_top_pad
        + min_plot_h
        + x_tick_h
        + x_axis_title_h
        + footer_h
        + pad;
    let canvas_h = canvas_height_for_aspect(style.aspect, canvas_w, natural_h);
    if width_only {
        return Ok(Rendered {
            svg: String::new(),
            png: Vec::new(),
            layer: None,
            width: canvas_w.round().max(1.0) as u32,
            height: canvas_h.round().max(1.0) as u32,
            marks: Vec::new(),
            settings: Map::new(),
            colour_adjustments: Vec::new(),
        });
    }

    let bg_ref = resolved_style_buf
        .bg_fill()
        .unwrap_or(resolved_style_buf.ground);
    let (active_style_buf, colors, series_adjs) =
        resolve_chart_series_style(brief, &resolved_style_buf, bg_ref)?;
    let style = &active_style_buf;

    let mut b = SvgBuilder::new(canvas_w, canvas_h, style, fonts);
    for adj in series_adjs {
        b.record_raw_adjustment(adj);
    }
    b.push_bg();

    let inner = Rect::new(pad, pad, inner_w, (canvas_h - 2.0 * pad).max(160.0));
    let mut top_y =
        b.draw_title_block_with_sub_mark(fonts, inner, &brief.title, subtitle, sub_mark_name);

    let left_legend_w = if needs_legend && style.legend_position == LegendPosition::Left {
        legend_side_w
    } else {
        0.0
    };
    let right_legend_w = if needs_legend && style.legend_position == LegendPosition::Right {
        legend_side_w
    } else {
        0.0
    };
    if needs_legend && style.legend_position == LegendPosition::Top {
        draw_horizontal_legend(
            &mut b,
            fonts,
            inner.x,
            top_y,
            inner.w,
            &brief.series,
            &colors,
            legend_sz,
            bg_ref,
            brief.chart == ChartKind::Scatter,
        );
        top_y += legend_h;
    }

    let bottom_legend_h = if needs_legend && style.legend_position == LegendPosition::Bottom {
        legend_h
    } else {
        0.0
    };

    // Reserve right space if direct line/area end-labels are drawn.
    let raw_end_label_w = if matches!(brief.chart, ChartKind::Line | ChartKind::Area)
        && matches!(
            style.label_placement,
            LabelPlacement::Direct | LabelPlacement::Mixed | LabelPlacement::Callout
        ) {
        brief
            .series
            .iter()
            .map(|s| {
                let lw = fonts.snap_weight(&b.body_family, 600);
                fonts
                    .measure(&s.name, &b.body_family, tick_sz, lw, 0.0)
                    .width
                    + if style.label_placement == LabelPlacement::Callout {
                        36.0
                    } else {
                        28.0
                    }
            })
            .fold(0.0_f64, f64::max)
    } else {
        0.0
    };
    let direct_end_label_w = raw_end_label_w.min(inner.w * 0.42);

    let plot_x = (inner.x + left_legend_w + y_axis_title_w + max_y_tick_w + 10.0)
        .max(inner.x + left_legend_w + x_edge_overhang);
    let plot_right = inner.right() - right_legend_w - direct_end_label_w.max(x_edge_overhang) - 6.0;
    let plot_y = top_y + plot_top_pad + inside_legend_pad;
    let plot_bottom = (inner.bottom() - footer_h - bottom_legend_h - x_axis_title_h - x_tick_h)
        .max(plot_y + 80.0);
    let plot = Rect::new(
        plot_x,
        plot_y,
        (plot_right - plot_x).max(100.0),
        plot_bottom - plot_y,
    );

    if needs_legend && style.legend_position == LegendPosition::Bottom {
        draw_horizontal_legend(
            &mut b,
            fonts,
            inner.x,
            plot.bottom() + x_tick_h + x_axis_title_h + 4.0,
            inner.w,
            &brief.series,
            &colors,
            legend_sz,
            bg_ref,
            brief.chart == ChartKind::Scatter,
        );
    } else if needs_legend
        && matches!(
            style.legend_position,
            LegendPosition::Left | LegendPosition::Right
        )
    {
        let lx = if style.legend_position == LegendPosition::Left {
            inner.x
        } else {
            plot.right() + 12.0
        };
        draw_vertical_legend(
            &mut b,
            fonts,
            lx,
            plot.y,
            legend_side_w,
            &brief.series,
            &colors,
            legend_sz,
            bg_ref,
            brief.chart == ChartKind::Scatter,
        );
    }

    let geom = style.geometry;
    let y_to_px = |y: f64| -> f64 {
        let frac = (y - y_lo) / (y_hi - y_lo);
        snap_geom(plot.bottom() - frac * plot.h, geom)
    };

    // Determine X categories when non-numeric (numeric X domain was computed above).
    let numeric_x = numeric_x_mode;
    let categories = if numeric_x {
        Vec::new()
    } else {
        raw_cat_names.clone()
    };

    let x_pad = if brief.chart == ChartKind::Bar {
        0.0
    } else {
        18.0_f64.min(plot.w * 0.08)
    };
    let x_draw_w = (plot.w - 2.0 * x_pad).max(40.0);

    let x_cat_center = |idx: usize| -> f64 {
        let count = categories.len().max(1);
        if brief.chart == ChartKind::Bar {
            let slot_w = plot.w / count as f64;
            snap_geom(plot.x + (idx as f64 + 0.5) * slot_w, geom)
        } else if count == 1 {
            snap_geom(plot.cx(), geom)
        } else {
            snap_geom(
                plot.x + x_pad + (idx as f64 / (count - 1) as f64) * x_draw_w,
                geom,
            )
        }
    };

    let x_to_px = |x: &ChartX| -> f64 {
        match (numeric_x, x) {
            (true, ChartX::Number(v)) => {
                let frac = (*v - x_lo) / (x_hi - x_lo);
                snap_geom(plot.x + x_pad + frac * x_draw_w, geom)
            }
            _ => {
                let lbl = match x {
                    ChartX::Label(l) => l.clone(),
                    ChartX::Number(n) => style.written(*n),
                };
                let idx = categories.iter().position(|c| c == &lbl).unwrap_or(0);
                x_cat_center(idx)
            }
        }
    };

    // Gridlines (kept in auxiliary group so low-emphasis rules don't trip mark contrast).
    let grid_col = style.border.mix(bg_ref, 0.35);
    let mut grid_g = String::from(r#"<g id="cgsg-chart-grid">"#);
    if matches!(
        style.gridlines,
        Gridlines::ValueAxis | Gridlines::Both | Gridlines::MajorAndMinor
    ) {
        for &tv in &y_ticks {
            let py = y_to_px(tv);
            let _ = write!(
                grid_g,
                r#"<line x1="{:.2}" y1="{py:.2}" x2="{:.2}" y2="{py:.2}" stroke="{}" stroke-width="1"/>"#,
                plot.x,
                plot.right(),
                grid_col.hex()
            );
        }
        if style.gridlines == Gridlines::MajorAndMinor {
            for w in y_ticks.windows(2) {
                let py = y_to_px(0.5 * (w[0] + w[1]));
                let _ = write!(
                    grid_g,
                    r#"<line x1="{:.2}" y1="{py:.2}" x2="{:.2}" y2="{py:.2}" stroke="{}" stroke-width="0.6" stroke-dasharray="2 3"/>"#,
                    plot.x,
                    plot.right(),
                    grid_col.hex()
                );
            }
        }
    }
    if matches!(
        style.gridlines,
        Gridlines::CategoryAxis | Gridlines::Both | Gridlines::MajorAndMinor
    ) {
        let xs_grid: Vec<f64> = if numeric_x {
            x_num_ticks
                .iter()
                .map(|&v| snap_geom(plot.x + x_pad + (v - x_lo) / (x_hi - x_lo) * x_draw_w, geom))
                .collect()
        } else {
            (0..categories.len()).map(x_cat_center).collect()
        };
        for gx in xs_grid {
            let _ = write!(
                grid_g,
                r#"<line x1="{gx:.2}" y1="{:.2}" x2="{gx:.2}" y2="{:.2}" stroke="{}" stroke-width="1"/>"#,
                plot.y,
                plot.bottom(),
                grid_col.hex()
            );
        }
    }
    grid_g.push_str("</g>");
    b.body.push(grid_g);

    // Spines & zero baseline.
    let mut axes_g = String::from(r#"<g id="mark-plot" data-mark="plot">"#);
    let spine_col = b.ensure_contrast_tracked(
        "look",
        "border",
        style.border,
        bg_ref,
        style.mark_contrast_min,
        "adjusted axis spine stroke to meet mark-contrast-min",
    );
    let tick_w = fonts.snap_weight(&b.body_family, 400);
    let title_ax_w = fonts.snap_weight(&b.body_family, 600);
    let spine_ink = b.ensure_text_contrast_tracked(
        "look",
        "ink-muted",
        style.ink_muted,
        bg_ref,
        style.contrast_min,
        tick_sz,
        tick_w,
        "adjusted Y axis tick label colour to meet contrast-min",
    );
    let x_spine_ink = b.ensure_text_contrast_tracked(
        "look",
        "ink-muted",
        style.ink_muted,
        bg_ref,
        style.contrast_min,
        x_tick_sz,
        tick_w,
        "adjusted X axis tick label colour to meet contrast-min",
    );
    let axis_title_ink = b.ensure_text_contrast_tracked(
        "look",
        "ink-muted",
        style.ink_muted,
        bg_ref,
        style.contrast_min,
        tick_sz,
        title_ax_w,
        "adjusted axis title colour to meet contrast-min",
    );
    let zero_y = y_to_px(0.0_f64.clamp(y_lo, y_hi));
    let neg_span = y_lo < 0.0 && y_hi >= 0.0;
    for sp in &style.spines {
        if sp == "bottom" && neg_span {
            // Place the strong baseline at 0 rather than the lowest negative grid line.
            let _ = write!(
                axes_g,
                r#"<line id="cgsg-zero-line" x1="{:.2}" y1="{zero_y:.2}" x2="{:.2}" y2="{zero_y:.2}" stroke="{}" stroke-width="1.2"/>"#,
                plot.x,
                plot.right(),
                spine_col.hex()
            );
            continue;
        }
        let (x1, y1, x2, y2) = match sp.as_str() {
            "bottom" => (plot.x, plot.bottom(), plot.right(), plot.bottom()),
            "left" => (plot.x, plot.y, plot.x, plot.bottom()),
            "top" => (plot.x, plot.y, plot.right(), plot.y),
            "right" => (plot.right(), plot.y, plot.right(), plot.bottom()),
            _ => continue,
        };
        let _ = write!(
            axes_g,
            r#"<line x1="{x1:.2}" y1="{y1:.2}" x2="{x2:.2}" y2="{y2:.2}" stroke="{}" stroke-width="1.2"/>"#,
            spine_col.hex()
        );
    }
    if neg_span && !style.spines.iter().any(|sp| sp == "bottom") {
        let _ = write!(
            axes_g,
            r#"<line id="cgsg-zero-line" x1="{:.2}" y1="{zero_y:.2}" x2="{:.2}" y2="{zero_y:.2}" stroke="{}" stroke-width="1.2"/>"#,
            plot.x,
            plot.right(),
            spine_col.hex()
        );
    }

    // Y ticks and labels.
    for (&tv, lbl) in y_ticks.iter().zip(&y_tick_labels) {
        let py = y_to_px(tv);
        match style.ticks {
            Ticks::None => {}
            Ticks::Outside => {
                let _ = write!(
                    axes_g,
                    r#"<line x1="{:.2}" y1="{py:.2}" x2="{:.2}" y2="{py:.2}" stroke="{}" stroke-width="1"/>"#,
                    plot.x - 5.0,
                    plot.x,
                    spine_col.hex()
                );
            }
            Ticks::Inside => {
                let _ = write!(
                    axes_g,
                    r#"<line x1="{:.2}" y1="{py:.2}" x2="{:.2}" y2="{py:.2}" stroke="{}" stroke-width="1"/>"#,
                    plot.x,
                    plot.x + 5.0,
                    spine_col.hex()
                );
            }
            Ticks::Cross => {
                let _ = write!(
                    axes_g,
                    r#"<line x1="{:.2}" y1="{py:.2}" x2="{:.2}" y2="{py:.2}" stroke="{}" stroke-width="1"/>"#,
                    plot.x - 4.0,
                    plot.x + 4.0,
                    spine_col.hex()
                );
            }
        }
        let _ = write!(
            axes_g,
            r#"<text x="{:.2}" y="{:.2}" text-anchor="end" font-family="{}" font-size="{tick_sz:.2}" fill="{}">{}</text>"#,
            plot.x - 8.0,
            py + tick_sz * 0.35,
            xml_escape(b.numeric_family()),
            spine_ink.hex(),
            xml_escape(lbl)
        );
    }

    // X ticks and staggered horizontal / wrapped labels.
    let mut row_right = vec![f64::NEG_INFINITY; stagger_rows.max(1)];
    let x_items: Vec<(f64, String)> = if numeric_x {
        x_num_ticks
            .iter()
            .map(|&v| {
                (
                    snap_geom(plot.x + x_pad + (v - x_lo) / (x_hi - x_lo) * x_draw_w, geom),
                    style.written(v),
                )
            })
            .collect()
    } else {
        categories
            .iter()
            .enumerate()
            .map(|(i, c)| (x_cat_center(i), c.clone()))
            .collect()
    };
    let x_lbl_w = fonts.snap_weight(&b.body_family, 400);
    let x_draw_sz = if numeric_x { tick_sz } else { x_tick_sz };
    for (xi, (px, lbl)) in x_items.iter().enumerate() {
        if !numeric_x && x_tick_step > 1 && !xi.is_multiple_of(x_tick_step) {
            continue;
        }
        let lines = if x_wrap_w.is_finite() && !numeric_x {
            fonts.wrap_lines(lbl, x_wrap_w, &b.body_family, x_draw_sz, x_lbl_w, 0.0)
        } else {
            vec![lbl.clone()]
        };
        let lw = lines
            .iter()
            .map(|ln| {
                fonts
                    .measure(ln, &b.body_family, x_draw_sz, x_lbl_w, 0.0)
                    .width
            })
            .fold(0.0_f64, f64::max);
        let left_edge = px - 0.5 * lw;
        let row = if numeric_x {
            if left_edge < row_right[0] + 8.0 {
                continue;
            }
            0
        } else if stagger_rows > 1 {
            let pref = xi % stagger_rows;
            if left_edge >= row_right[pref] + 6.0 {
                pref
            } else if let Some(r) = (0..stagger_rows).find(|&r| left_edge >= row_right[r] + 6.0) {
                r
            } else {
                // Pick least-overlapping row rather than dropping a categorical bar label.
                (0..stagger_rows)
                    .min_by(|&a, &b| {
                        row_right[a]
                            .partial_cmp(&row_right[b])
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .unwrap_or(0)
            }
        } else {
            0
        };
        row_right[row] = (px + 0.5 * lw).max(row_right[row]);
        match style.ticks {
            Ticks::None => {}
            Ticks::Outside => {
                let _ = write!(
                    axes_g,
                    r#"<line x1="{px:.2}" y1="{:.2}" x2="{px:.2}" y2="{:.2}" stroke="{}" stroke-width="1"/>"#,
                    plot.bottom(),
                    plot.bottom() + 5.0,
                    spine_col.hex()
                );
            }
            Ticks::Inside => {
                let _ = write!(
                    axes_g,
                    r#"<line x1="{px:.2}" y1="{:.2}" x2="{px:.2}" y2="{:.2}" stroke="{}" stroke-width="1"/>"#,
                    plot.bottom() - 5.0,
                    plot.bottom(),
                    spine_col.hex()
                );
            }
            Ticks::Cross => {
                let _ = write!(
                    axes_g,
                    r#"<line x1="{px:.2}" y1="{:.2}" x2="{px:.2}" y2="{:.2}" stroke="{}" stroke-width="1"/>"#,
                    plot.bottom() - 4.0,
                    plot.bottom() + 4.0,
                    spine_col.hex()
                );
            }
        }
        let dy_row = (row as f64) * x_row_h;
        let x_fam = if numeric_x {
            b.numeric_family()
        } else {
            &b.body_family
        };
        for (li, ln) in lines.iter().enumerate() {
            let line_y = plot.bottom()
                + bar_bot_label_h
                + x_draw_sz
                + 10.0
                + x_axis_clear
                + dy_row
                + (li as f64) * x_line_step;
            let _ = write!(
                axes_g,
                r#"<text x="{px:.2}" y="{line_y:.2}" text-anchor="middle" font-family="{}" font-size="{x_draw_sz:.2}" fill="{}">{}</text>"#,
                xml_escape(x_fam),
                x_spine_ink.hex(),
                xml_escape(ln)
            );
        }
    }

    if let Some(yl) = brief.y_label.as_deref().or(brief.unit.as_deref()) {
        let tx = inner.x + left_legend_w + tick_sz * 1.35;
        let ty = plot.cy();
        let w = fonts.snap_weight(&b.body_family, 600);
        let _ = write!(
            axes_g,
            r#"<text x="{tx:.2}" y="{ty:.2}" text-anchor="middle" transform="rotate(-90 {tx:.2} {ty:.2})" font-family="{}" font-size="{tick_sz:.2}" font-weight="{w}" fill="{}">{}</text>"#,
            xml_escape(&b.body_family),
            axis_title_ink.hex(),
            xml_escape(yl)
        );
    }
    if let Some(xl) = brief.x_label.as_deref() {
        let w = fonts.snap_weight(&b.body_family, 600);
        let _ = write!(
            axes_g,
            r#"<text x="{:.2}" y="{:.2}" text-anchor="middle" font-family="{}" font-size="{tick_sz:.2}" font-weight="{w}" fill="{}">{}</text>"#,
            plot.cx(),
            plot.bottom() + x_tick_h + tick_sz * 0.9,
            xml_escape(&b.body_family),
            axis_title_ink.hex(),
            xml_escape(xl)
        );
    }
    axes_g.push_str("</g>");
    b.body.push(axes_g);
    b.add_mark("plot", plot, None);

    // Draw marks by chart kind.
    let mut category_colours: Vec<(String, Rgba, bool)> = Vec::new();
    let mut placed_labels: Vec<Rect> = Vec::new();
    let stroke_w = if style.stroke_width_explicit {
        style.stroke_width
    } else {
        style.stroke_width.max(2.0)
    };

    match brief.chart {
        ChartKind::Bar => {
            let n_cats = categories.len().max(1);
            let n_series = brief.series.len().max(1);
            let cat_slot = plot.w / n_cats as f64;
            let (outer_gap, inner_gap, bar_w) =
                bar_widths(plot.w, n_cats, n_series, style.element_gap);
            let rx = style.radius.min(bar_w * 0.4);

            let mut seen_bar_marks = std::collections::BTreeSet::new();
            for (si, ser) in brief.series.iter().enumerate() {
                let base_col = colors[si];
                let col = ensure_contrast(base_col, bg_ref, style.mark_contrast_min);
                let has_non_col = n_series == 1 || matches!(style.paint, PaintMode::Patterned);
                category_colours.push((ser.name.clone(), col, has_non_col));
                let furl = if matches!(style.paint, PaintMode::Gradient | PaintMode::Patterned) {
                    Some(b.register_series_paint(si, col))
                } else {
                    None
                };

                let mut sg = format!(
                    r#"<g id="{}" data-mark="series.{}">"#,
                    svg_id("mark-series", &ser.name),
                    xml_escape(&ser.name)
                );
                let mut ser_min_x = f64::INFINITY;
                let mut ser_max_x = f64::NEG_INFINITY;
                let mut ser_min_y = f64::INFINITY;
                let mut ser_max_y = f64::NEG_INFINITY;

                for (pi, p) in ser.points.iter().enumerate() {
                    let Some(y) = p.y else { continue };
                    let cat = match &p.x {
                        ChartX::Label(l) => l.clone(),
                        ChartX::Number(n) => style.written(*n),
                    };
                    let ci = categories.iter().position(|c| c == &cat).unwrap_or(0);
                    let group_start = plot.x + ci as f64 * cat_slot + 0.5 * outer_gap;
                    let bx = b.snap(group_start + si as f64 * (bar_w + inner_gap));
                    let py = y_to_px(y);
                    let by = py.min(zero_y);
                    let bh = (zero_y - py).abs().max(2.0);
                    let is_hl = !brief.highlight_x.is_empty() && brief.highlight_x.contains(&cat);
                    let hl_outline = b.ensure_contrast_tracked(
                        "look",
                        "ink",
                        style.ink,
                        bg_ref,
                        style.mark_contrast_min,
                        "adjusted highlighted bar outline to meet mark-contrast-min",
                    );
                    let bar_col = if brief.series.len() == 1 && !brief.highlight_x.is_empty() {
                        let hl_accent = b.ensure_contrast_tracked(
                            "look",
                            "accent",
                            style.accent,
                            bg_ref,
                            style.mark_contrast_min,
                            "adjusted highlighted bar accent colour to meet mark-contrast-min",
                        );
                        if is_hl {
                            hl_accent
                        } else {
                            let base_muted = style.ink_muted.mix(style.border, 0.35);
                            let out = pick_muted_highlight_complement(
                                base_muted,
                                hl_accent,
                                bg_ref,
                                style.mark_contrast_min,
                            );
                            b.record_adjustment(
                                "look",
                                "ink-muted",
                                style.ink_muted,
                                out,
                                "adjusted muted bar colour to stay distinct from highlighted accent",
                            );
                            out
                        }
                    } else {
                        col
                    };
                    let multi_hl_stroke = brief.series.len() > 1 && is_hl;
                    let outlined_sw = if style.stroke_width_explicit {
                        style.stroke_width
                    } else if multi_hl_stroke {
                        2.4
                    } else {
                        1.2
                    };
                    let hl_sw = if style.stroke_width_explicit {
                        style.stroke_width
                    } else {
                        2.2
                    };
                    let attrs = match style.paint {
                        PaintMode::Outline => {
                            b.shape_attrs(None, None, Some(bar_col), stroke_w, style.dash_style)
                        }
                        PaintMode::OutlinedFill => b.shape_attrs(
                            Some(bar_col),
                            None,
                            Some(if multi_hl_stroke {
                                hl_outline
                            } else {
                                style.ink
                            }),
                            outlined_sw,
                            DashStyle::Solid,
                        ),
                        _ if multi_hl_stroke => b.shape_attrs(
                            Some(bar_col),
                            furl.as_deref(),
                            Some(hl_outline),
                            hl_sw,
                            DashStyle::Solid,
                        ),
                        _ => b.shape_attrs(
                            Some(bar_col),
                            furl.as_deref(),
                            None,
                            0.0,
                            DashStyle::Solid,
                        ),
                    };
                    let _ = write!(
                        sg,
                        r#"<rect x="{bx:.2}" y="{by:.2}" width="{bar_w:.2}" height="{bh:.2}" rx="{rx:.2}" ry="{rx:.2}"{attrs}/>"#
                    );
                    let bar_rect = Rect::new(bx, by, bar_w, bh);
                    ser_min_x = ser_min_x.min(bar_rect.x);
                    ser_max_x = ser_max_x.max(bar_rect.right());
                    ser_min_y = ser_min_y.min(bar_rect.y);
                    ser_max_y = ser_max_y.max(bar_rect.bottom());
                    let cand_mark = format!("bar.{}.{cat}", ser.name);
                    let bar_mark_id = if seen_bar_marks.insert(cand_mark.clone()) {
                        cand_mark
                    } else {
                        let indexed = format!("bar.{}.{cat}#{pi}", ser.name);
                        seen_bar_marks.insert(indexed.clone());
                        indexed
                    };
                    b.add_mark(bar_mark_id, bar_rect, Some(style.written(y)));

                    if matches!(
                        style.label_placement,
                        LabelPlacement::Direct | LabelPlacement::Mixed | LabelPlacement::Callout
                    ) {
                        let lbl_txt = format_point_label(p.label.as_deref(), y, style);
                        let is_neg = y < 0.0;
                        let callout_extra = if style.label_placement == LabelPlacement::Callout {
                            10.0
                        } else {
                            0.0
                        };
                        let ly = if is_neg {
                            bar_rect.bottom() + (tick_sz * 0.6 + 6.0 + callout_extra)
                        } else {
                            bar_rect.y - (tick_sz * 0.6 + 6.0 + callout_extra)
                        };
                        let backing = if style.label_placement == LabelPlacement::Callout
                            && style.label_backing == LabelBacking::None
                        {
                            LabelBacking::Pill
                        } else {
                            style.label_backing
                        };
                        let (lsvg, lbox) = b.label_svg(
                            fonts,
                            &lbl_txt,
                            bx + 0.5 * bar_w,
                            ly,
                            "middle",
                            tick_sz,
                            600,
                            style.ink,
                            backing,
                        );
                        if value_has_room(brief, &lbl_txt, lbox, &placed_labels, b.width)? {
                            if style.label_placement == LabelPlacement::Callout {
                                let anchor_y = if is_neg {
                                    bar_rect.bottom()
                                } else {
                                    bar_rect.y
                                };
                                let label_edge_y = if is_neg { lbox.y } else { lbox.bottom() };
                                let cx = bx + 0.5 * bar_w;
                                let leader_id = b.next_aux_id("cgsg-leader");
                                let _ = write!(
                                    sg,
                                    r#"<line id="{leader_id}" x1="{cx:.2}" y1="{anchor_y:.2}" x2="{cx:.2}" y2="{label_edge_y:.2}" stroke="{}" stroke-width="1.3"/>"#,
                                    bar_col.hex()
                                );
                            }
                            sg.push_str(&lsvg);
                            placed_labels.push(lbox);
                        }
                    }
                }
                sg.push_str("</g>");
                b.body.push(sg);
                if ser_min_x.is_finite() {
                    b.add_mark(
                        format!("series.{}", ser.name),
                        Rect::new(
                            ser_min_x,
                            ser_min_y,
                            ser_max_x - ser_min_x,
                            ser_max_y - ser_min_y,
                        ),
                        Some(ser.name.clone()),
                    );
                }
            }
        }
        ChartKind::Line | ChartKind::Area => {
            let area_op = if style.fill_opacity_explicit || style.fill_opacity < 0.999 {
                style.fill_opacity
            } else if brief.series.len() > 1 {
                (0.28 / brief.series.len() as f64).clamp(0.045, 0.16)
            } else {
                0.28
            };
            let series_pts: Vec<Vec<[f64; 2]>> = brief
                .series
                .iter()
                .map(|ser| {
                    ser.points
                        .iter()
                        .filter_map(|p| Some([x_to_px(&p.x), y_to_px(p.y?)]))
                        .collect()
                })
                .collect();
            if brief.chart == ChartKind::Area {
                let mut fills_g = String::from(r#"<g id="cgsg-area-fills">"#);
                for (si, pts) in series_pts.iter().enumerate() {
                    if !pts.is_empty() {
                        let col = ensure_contrast(colors[si], bg_ref, style.mark_contrast_min);
                        let d_line = chart_curve_path(pts, style.curve_interpolation);
                        let first_x = pts[0][0];
                        let last_x = pts[pts.len() - 1][0];
                        let area_d = format!(
                            "{d_line} L {last_x:.2} {zero_y:.2} L {first_x:.2} {zero_y:.2} Z"
                        );
                        let surf_id = b.next_aux_id("cgsg-surface");
                        let _ = write!(
                            fills_g,
                            r#"<path id="{surf_id}" d="{area_d}" fill="{}" fill-opacity="{area_op:.3}" stroke="none"/>"#,
                            col.hex()
                        );
                    }
                }
                fills_g.push_str("</g>");
                b.body.push(fills_g);
            }

            let mut series_groups: Vec<(usize, String, Rgba, Option<[f64; 2]>)> =
                Vec::with_capacity(brief.series.len());
            for (si, ser) in brief.series.iter().enumerate() {
                let col = ensure_contrast(colors[si], bg_ref, style.mark_contrast_min);
                let has_non_col = brief.series.len() == 1
                    || style.point_markers != PointMarkers::None
                    || matches!(
                        style.label_placement,
                        LabelPlacement::Direct | LabelPlacement::Mixed
                    );
                category_colours.push((ser.name.clone(), col, has_non_col));
                let pts = &series_pts[si];

                let mut sg = format!(
                    r#"<g id="{}" data-mark="series.{}">"#,
                    svg_id("mark-series", &ser.name),
                    xml_escape(&ser.name)
                );
                let d_line = chart_curve_path(pts, style.curve_interpolation);

                let dash =
                    if brief.series.len() > 1 && si > 0 && style.dash_style == DashStyle::Solid {
                        match si % 3 {
                            1 => DashStyle::Dashed,
                            2 => DashStyle::DashDot,
                            _ => DashStyle::Solid,
                        }
                    } else {
                        style.dash_style
                    };
                if brief.chart == ChartKind::Area {
                    let halo_id = b.next_aux_id("cgsg-halo");
                    let _ = write!(
                        sg,
                        r#"<path id="{halo_id}" d="{d_line}" fill="none" stroke="{}" stroke-width="{:.2}" stroke-linecap="round" stroke-linejoin="round"/>"#,
                        bg_ref.hex(),
                        stroke_w + 2.0
                    );
                }
                let attrs = b.shape_attrs(None, None, Some(col), stroke_w, dash);
                let _ = write!(sg, r#"<path d="{d_line}"{attrs}/>"#);

                for (pi, p) in ser.points.iter().enumerate() {
                    let (Some(y), Some(&[px, py])) = (p.y, pts.get(pi)) else {
                        continue;
                    };
                    let draw_marker = match style.point_markers {
                        PointMarkers::None => false,
                        PointMarkers::All => true,
                        PointMarkers::EndpointsOnly => pi == 0 || pi + 1 == pts.len(),
                        PointMarkers::Sparse => p.label.is_some() || pi + 1 == pts.len(),
                    };
                    if draw_marker {
                        let halo_id = b.next_aux_id("cgsg-halo");
                        sg.push_str(&point_symbol(px, py, 4.2, si, col, bg_ref, &halo_id));
                    }
                    let formatted_lbl = p
                        .label
                        .as_deref()
                        .map(|raw| format_point_label(Some(raw), y, style));
                    b.add_mark(
                        format!("point.{}.{}", ser.name, pi),
                        Rect::new(px - 4.0, py - 4.0, 8.0, 8.0),
                        formatted_lbl.clone().or_else(|| Some(style.written(y))),
                    );
                    if let Some(plbl) = formatted_lbl.as_deref()
                        && style.label_placement != LabelPlacement::None
                    {
                        let ly = if py - 18.0 >= plot.y + 8.0 {
                            py - 16.0
                        } else {
                            (py + 20.0).min(plot.bottom() - 8.0)
                        };
                        let (lbl_x, lbl_anchor) = if pi + 1 == pts.len() && has_direct_end_labels {
                            (px, "end")
                        } else if pi == 0 {
                            (px, "start")
                        } else {
                            (px, "middle")
                        };
                        let (lsvg, lbox) = b.label_svg(
                            fonts,
                            plbl,
                            lbl_x,
                            ly,
                            lbl_anchor,
                            tick_sz,
                            600,
                            style.ink,
                            style.label_backing,
                        );
                        if !placed_labels.iter().any(|pl| pl.intersects(lbox)) {
                            sg.push_str(&lsvg);
                            placed_labels.push(lbox);
                        }
                    }
                }
                series_groups.push((si, sg, col, pts.last().copied()));
            }

            if matches!(
                style.label_placement,
                LabelPlacement::Direct | LabelPlacement::Mixed | LabelPlacement::Callout
            ) {
                let mut indices: Vec<usize> = (0..series_groups.len())
                    .filter(|&i| series_groups[i].3.is_some())
                    .collect();
                indices.sort_by(|&a, &b_i| {
                    let ya = series_groups[a].3.unwrap()[1];
                    let yb = series_groups[b_i].3.unwrap()[1];
                    ya.partial_cmp(&yb)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| a.cmp(&b_i))
                });
                let lbl_w_font = fonts.snap_weight(&b.body_family, 600);
                let step_h = (fonts
                    .measure("Ag", &b.body_family, tick_sz, lbl_w_font, 0.0)
                    .height
                    + 10.0)
                    .max(tick_sz * 1.35 + 8.0);
                let min_ly = plot.y + 0.5 * step_h;
                let max_ly = (plot.bottom() - 0.5 * step_h).max(min_ly);
                let mut ys: Vec<f64> = indices
                    .iter()
                    .map(|&idx| series_groups[idx].3.unwrap()[1].clamp(min_ly, max_ly))
                    .collect();
                for k in 1..ys.len() {
                    if ys[k] < ys[k - 1] + step_h {
                        ys[k] = ys[k - 1] + step_h;
                    }
                }
                if let Some(last) = ys.last_mut() {
                    *last = last.min(max_ly);
                }
                for k in (0..ys.len().saturating_sub(1)).rev() {
                    if ys[k] > ys[k + 1] - step_h {
                        ys[k] = ys[k + 1] - step_h;
                    }
                }
                let is_callout = style.label_placement == LabelPlacement::Callout;
                let label_ink = b.ensure_text_contrast_tracked(
                    "look",
                    "ink",
                    style.ink,
                    bg_ref,
                    style.contrast_min,
                    tick_sz,
                    lbl_w_font,
                    "adjusted direct series end label colour to meet contrast-min",
                );
                for (pos, &idx) in indices.iter().enumerate() {
                    let ly = ys[pos].clamp(min_ly, max_ly);
                    let (si, ref mut sg, col, last_pt) = series_groups[idx];
                    let [lx, orig_ly] = last_pt.unwrap();
                    let cand_x = lx + if is_callout { 16.0 } else { 8.0 };
                    let swatch_id = b.next_aux_id("cgsg-leader");
                    if is_callout || (ly - orig_ly).abs() > 4.0 {
                        let leader_id = b.next_aux_id("cgsg-leader");
                        let _ = write!(
                            sg,
                            r#"<line id="{leader_id}" x1="{lx:.2}" y1="{orig_ly:.2}" x2="{cand_x:.2}" y2="{ly:.2}" stroke="{}" stroke-width="1.3"/>"#,
                            col.hex()
                        );
                    }
                    let (lsvg, _) = b.label_svg(
                        fonts,
                        &brief.series[si].name,
                        cand_x + 14.0,
                        ly,
                        "start",
                        tick_sz,
                        600,
                        label_ink,
                        if is_callout && style.label_backing == LabelBacking::None {
                            LabelBacking::Pill
                        } else {
                            LabelBacking::None
                        },
                    );
                    let _ = write!(
                        sg,
                        r#"<rect id="{swatch_id}" x="{cand_x:.2}" y="{:.2}" width="10" height="3.2" rx="1.6" fill="{}"/><g data-series-label="1">{lsvg}</g>"#,
                        ly - 1.6,
                        col.hex()
                    );
                }
            }

            for (si, mut sg, _, _) in series_groups {
                let ser = &brief.series[si];
                let pts = &series_pts[si];
                sg.push_str("</g>");
                b.body.push(sg);
                let min_x = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
                let max_x = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
                let min_y = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
                let max_y = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
                if min_x.is_finite() {
                    b.add_mark(
                        format!("series.{}", ser.name),
                        Rect::new(
                            min_x,
                            min_y,
                            (max_x - min_x).max(4.0),
                            (max_y - min_y).max(4.0),
                        ),
                        Some(ser.name.clone()),
                    );
                }
            }
        }
        ChartKind::Scatter => {
            for (si, ser) in brief.series.iter().enumerate() {
                let col = ensure_contrast(colors[si], bg_ref, style.mark_contrast_min);
                category_colours.push((ser.name.clone(), col, true));
                let mut sg = format!(
                    r#"<g id="{}" data-mark="series.{}">"#,
                    svg_id("mark-series", &ser.name),
                    xml_escape(&ser.name)
                );
                let mut ser_min_x = f64::INFINITY;
                let mut ser_max_x = f64::NEG_INFINITY;
                let mut ser_min_y = f64::INFINITY;
                let mut ser_max_y = f64::NEG_INFINITY;
                for (pi, p) in ser.points.iter().enumerate() {
                    let Some(y) = p.y else { continue };
                    let px = x_to_px(&p.x);
                    let py = y_to_px(y);
                    let halo_id = b.next_aux_id("cgsg-halo");
                    sg.push_str(&point_symbol(px, py, 5.2, si, col, bg_ref, &halo_id));
                    ser_min_x = ser_min_x.min(px - 5.2);
                    ser_max_x = ser_max_x.max(px + 5.2);
                    ser_min_y = ser_min_y.min(py - 5.2);
                    ser_max_y = ser_max_y.max(py + 5.2);
                    let formatted_lbl = p
                        .label
                        .as_deref()
                        .map(|raw| format_point_label(Some(raw), y, style));
                    b.add_mark(
                        format!("point.{}.{}", ser.name, pi),
                        Rect::new(px - 5.0, py - 5.0, 10.0, 10.0),
                        formatted_lbl.clone().or_else(|| Some(style.written(y))),
                    );
                    if let Some(plbl) = formatted_lbl.as_deref()
                        && style.label_placement != LabelPlacement::None
                    {
                        let ly = if py - 18.0 >= plot.y + 8.0 {
                            py - 16.0
                        } else {
                            (py + 20.0).min(plot.bottom() - 8.0)
                        };
                        let lbl_w_font = fonts.snap_weight(&b.body_family, 600);
                        let lm = fonts.measure(plbl, &b.body_family, tick_sz, lbl_w_font, 0.0);
                        let clamped_px = px.clamp(
                            plot.x + 0.5 * lm.width + 6.0,
                            (plot.right() - 0.5 * lm.width - 6.0)
                                .max(plot.x + 0.5 * lm.width + 6.0),
                        );
                        let (lsvg, lbox) = b.label_svg(
                            fonts,
                            plbl,
                            clamped_px,
                            ly,
                            "middle",
                            tick_sz,
                            600,
                            style.ink,
                            style.label_backing,
                        );
                        if !placed_labels.iter().any(|pl| pl.intersects(lbox)) {
                            sg.push_str(&lsvg);
                            placed_labels.push(lbox);
                        }
                    }
                }
                sg.push_str("</g>");
                b.body.push(sg);
                if ser_min_x.is_finite() {
                    b.add_mark(
                        format!("series.{}", ser.name),
                        Rect::new(
                            ser_min_x,
                            ser_min_y,
                            (ser_max_x - ser_min_x).max(6.0),
                            (ser_max_y - ser_min_y).max(6.0),
                        ),
                        Some(ser.name.clone()),
                    );
                }
            }
        }
    }

    // Brief callout annotations.
    for (ai, ann) in brief.annotations.iter().enumerate() {
        let ax = x_to_px(&ann.x);
        let ay = y_to_px(ann.y);
        let lx = ax.clamp(plot.x + 60.0, plot.right() - 60.0);
        let ly = (ay - 28.0).max(plot.y + 14.0);
        let (lsvg, lbox) = b.label_svg(
            fonts,
            &ann.text,
            lx,
            ly,
            "middle",
            tick_sz,
            600,
            style.ink,
            if style.label_backing == LabelBacking::None {
                LabelBacking::Pill
            } else {
                style.label_backing
            },
        );
        let col = b.ensure_contrast_tracked(
            "look",
            "accent",
            style.accent,
            bg_ref,
            style.mark_contrast_min,
            "adjusted annotation leader colour to meet mark-contrast-min",
        );
        let gid = svg_id("mark", &format!("annotation-{ai}"));
        let leader_halo_id = b.next_aux_id("cgsg-halo");
        let leader_id = b.next_aux_id("cgsg-leader");
        let halo_id = b.next_aux_id("cgsg-halo");
        let elem = format!(
            r#"<g id="{gid}" data-mark="annotation.{ai}"><line id="{leader_halo_id}" x1="{ax:.2}" y1="{ay:.2}" x2="{lx:.2}" y2="{:.2}" stroke="{}" stroke-width="3.6" stroke-linecap="round"/><line id="{leader_id}" x1="{ax:.2}" y1="{ay:.2}" x2="{lx:.2}" y2="{:.2}" stroke="{}" stroke-width="1.5"/><circle id="{halo_id}" cx="{ax:.2}" cy="{ay:.2}" r="5.0" fill="{}"/><circle cx="{ax:.2}" cy="{ay:.2}" r="3.5" fill="{}"/>{lsvg}</g>"#,
            lbox.bottom(),
            bg_ref.hex(),
            lbox.bottom(),
            col.hex(),
            bg_ref.hex(),
            col.hex()
        );
        b.body.push(elem);
        b.add_mark(format!("annotation.{ai}"), lbox, Some(ann.text.clone()));
    }

    if needs_legend && style.legend_position == LegendPosition::Inside {
        draw_vertical_legend(
            &mut b,
            fonts,
            plot.x + 12.0,
            plot.y + 10.0,
            160.0,
            &brief.series,
            &colors,
            legend_sz,
            bg_ref,
            brief.chart == ChartKind::Scatter,
        );
    }

    let right_note = brief.unit.as_deref().map(|u| format!("Units: {u}"));
    b.draw_source_footer(
        fonts,
        inner,
        brief.source.as_deref(),
        right_note.as_deref(),
        bg_ref,
    );
    b.add_mark(
        "canvas",
        Rect::new(0.0, 0.0, canvas_w, canvas_h),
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
    settings.insert("yDomain".to_owned(), json!([y_lo, y_hi]));
    settings.insert(
        "categoryColours".to_owned(),
        json!(
            category_colours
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
        layer: None,
        width,
        height,
        marks: b.marks,
        settings,
        colour_adjustments,
    })
}

fn nice_ticks(min: f64, max: f64, count: usize, include_zero: bool) -> (f64, f64, Vec<f64>) {
    let range = (max - min).max(1e-6);
    let raw_step = range / (count.saturating_sub(1).max(1)) as f64;
    let mag = 10.0_f64.powf(raw_step.log10().floor());
    let norm = raw_step / mag;
    let nice = if norm <= 1.5 {
        1.0
    } else if norm <= 3.0 {
        2.0
    } else if norm <= 7.0 {
        5.0
    } else {
        10.0
    };
    let step = nice * mag;
    let mut lo = (min / step).floor() * step;
    let mut hi = (max / step).ceil() * step;
    if include_zero {
        if min >= 0.0 {
            lo = 0.0;
        }
        if max <= 0.0 {
            hi = 0.0;
        }
    }
    let mut ticks = Vec::new();
    let mut cur = lo;
    for _ in 0..16 {
        ticks.push(if cur.abs() < step * 1e-6 { 0.0 } else { cur });
        if cur >= hi - step * 1e-6 {
            break;
        }
        cur += step;
    }
    let actual_hi = ticks.last().copied().unwrap_or(hi);
    (lo, actual_hi.max(lo + step), ticks)
}

fn chart_curve_path(pts: &[[f64; 2]], mode: CurveInterpolation) -> String {
    if pts.is_empty() {
        return String::new();
    }
    let mut d = format!("M {:.2} {:.2}", pts[0][0], pts[0][1]);
    if pts.len() == 1 {
        return d;
    }
    match mode {
        CurveInterpolation::Linear => {
            for p in &pts[1..] {
                let _ = write!(d, " L {:.2} {:.2}", p[0], p[1]);
            }
        }
        CurveInterpolation::Step => {
            for w in pts.windows(2) {
                let _ = write!(d, " H {:.2} V {:.2}", w[1][0], w[1][1]);
            }
        }
        CurveInterpolation::Monotone => {
            let n = pts.len();
            let mut m = vec![0.0_f64; n];
            let mut slopes = Vec::with_capacity(n - 1);
            for i in 0..n - 1 {
                let dx = (pts[i + 1][0] - pts[i][0]).max(1e-3);
                slopes.push((pts[i + 1][1] - pts[i][1]) / dx);
            }
            m[0] = slopes[0];
            m[n - 1] = slopes[n - 2];
            for i in 1..n - 1 {
                if slopes[i - 1] * slopes[i] <= 0.0 {
                    m[i] = 0.0;
                } else {
                    m[i] = 0.5 * (slopes[i - 1] + slopes[i]);
                }
            }
            // Fritsch-Carlson slope limiting guarantees no overshoot between neighbouring points.
            for i in 0..n - 1 {
                if slopes[i].abs() < 1e-12 {
                    m[i] = 0.0;
                    m[i + 1] = 0.0;
                } else {
                    let a = m[i] / slopes[i];
                    let b = m[i + 1] / slopes[i];
                    let sum_sq = a * a + b * b;
                    if sum_sq > 9.0 {
                        let tau = 3.0 / sum_sq.sqrt();
                        m[i] = tau * a * slopes[i];
                        m[i + 1] = tau * b * slopes[i];
                    }
                }
            }
            for i in 0..n - 1 {
                let dx = (pts[i + 1][0] - pts[i][0]) / 3.0;
                let y_lo = pts[i][1].min(pts[i + 1][1]);
                let y_hi = pts[i][1].max(pts[i + 1][1]);
                let c1 = [pts[i][0] + dx, (pts[i][1] + m[i] * dx).clamp(y_lo, y_hi)];
                let c2 = [
                    pts[i + 1][0] - dx,
                    (pts[i + 1][1] - m[i + 1] * dx).clamp(y_lo, y_hi),
                ];
                let _ = write!(
                    d,
                    " C {:.2} {:.2}, {:.2} {:.2}, {:.2} {:.2}",
                    c1[0],
                    c1[1],
                    c2[0],
                    c2[1],
                    pts[i + 1][0],
                    pts[i + 1][1]
                );
            }
        }
        CurveInterpolation::Cardinal => {
            for i in 0..pts.len() - 1 {
                let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
                let p1 = pts[i];
                let p2 = pts[i + 1];
                let p3 = if i + 2 < pts.len() { pts[i + 2] } else { p2 };
                let t = 0.18;
                let x_lo_b = p1[0].min(p2[0]);
                let x_hi_b = p1[0].max(p2[0]);
                let y_lo = p1[1].min(p2[1]);
                let y_hi = p1[1].max(p2[1]);
                let c1 = [
                    (p1[0] + (p2[0] - p0[0]) * t).clamp(x_lo_b, x_hi_b),
                    (p1[1] + (p2[1] - p0[1]) * t).clamp(y_lo, y_hi),
                ];
                let c2 = [
                    (p2[0] - (p3[0] - p1[0]) * t).clamp(x_lo_b, x_hi_b),
                    (p2[1] - (p3[1] - p1[1]) * t).clamp(y_lo, y_hi),
                ];
                let _ = write!(
                    d,
                    " C {:.2} {:.2}, {:.2} {:.2}, {:.2} {:.2}",
                    c1[0], c1[1], c2[0], c2[1], p2[0], p2[1]
                );
            }
        }
    }
    d
}

fn point_symbol(
    cx: f64,
    cy: f64,
    r: f64,
    idx: usize,
    fill: Rgba,
    ring: Rgba,
    halo_id: &str,
) -> String {
    match idx % 4 {
        0 => format!(
            r#"<circle id="{halo_id}" cx="{cx:.2}" cy="{cy:.2}" r="{:.2}" fill="{}" stroke="{}" stroke-width="2.0"/><circle cx="{cx:.2}" cy="{cy:.2}" r="{r:.2}" fill="{}"/>"#,
            r + 0.5,
            ring.hex(),
            ring.hex(),
            fill.hex(),
        ),
        1 => format!(
            r#"<rect id="{halo_id}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{}" stroke="{}" stroke-width="2.0"/><rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{}"/>"#,
            cx - r * 0.85 - 0.5,
            cy - r * 0.85 - 0.5,
            r * 1.7 + 1.0,
            r * 1.7 + 1.0,
            ring.hex(),
            ring.hex(),
            cx - r * 0.85,
            cy - r * 0.85,
            r * 1.7,
            r * 1.7,
            fill.hex(),
        ),
        2 => format!(
            r#"<polygon id="{halo_id}" points="{cx:.2},{:.2} {:.2},{cy:.2} {cx:.2},{:.2} {:.2},{cy:.2}" fill="{}" stroke="{}" stroke-width="2.0"/><polygon points="{cx:.2},{:.2} {:.2},{cy:.2} {cx:.2},{:.2} {:.2},{cy:.2}" fill="{}"/>"#,
            cy - r * 1.15,
            cx + r * 1.15,
            cy + r * 1.15,
            cx - r * 1.15,
            ring.hex(),
            ring.hex(),
            cy - r * 1.1,
            cx + r * 1.1,
            cy + r * 1.1,
            cx - r * 1.1,
            fill.hex(),
        ),
        _ => format!(
            r#"<polygon id="{halo_id}" points="{cx:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="{}" stroke="{}" stroke-width="2.0"/><polygon points="{cx:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="{}"/>"#,
            cy - r * 1.15,
            cx + r + 0.5,
            cy + r * 0.95,
            cx - r - 0.5,
            cy + r * 0.95,
            ring.hex(),
            ring.hex(),
            cy - r * 1.1,
            cx + r,
            cy + r * 0.9,
            cx - r,
            cy + r * 0.9,
            fill.hex(),
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_horizontal_legend(
    b: &mut SvgBuilder<'_>,
    fonts: &FontSet,
    x: f64,
    y: f64,
    max_w: f64,
    series: &[crate::brief::ChartSeries],
    colors: &[Rgba],
    sz: f64,
    bg_ref: Rgba,
    scatter: bool,
) {
    let mut cx = x;
    let mut cy = y + sz + 2.0;
    let leg_w = fonts.snap_weight(&b.body_family, 500);
    let ink = b.ensure_text_contrast_tracked(
        "look",
        "ink",
        b.style.ink,
        bg_ref,
        b.style.contrast_min,
        sz,
        leg_w,
        "adjusted horizontal legend text colour to meet contrast-min",
    );
    let mut g = String::from(r#"<g id="mark-legend" data-mark="legend">"#);
    for (i, s) in series.iter().enumerate() {
        let w = fonts.snap_weight(&b.body_family, 500);
        let lw = fonts.measure(&s.name, &b.body_family, sz, w, 0.0).width;
        let item_w = 20.0 + lw + 18.0;
        if cx > x && cx + item_w > x + max_w {
            cx = x;
            cy += sz * 1.6;
        }
        let col = ensure_contrast(colors[i], bg_ref, b.style.mark_contrast_min);
        if scatter {
            let halo_id = b.next_aux_id("cgsg-halo");
            g.push_str(&point_symbol(
                cx + 7.0,
                cy - 4.0,
                4.5,
                i,
                col,
                bg_ref,
                &halo_id,
            ));
        } else if b.style.paint == PaintMode::Patterned && !b.style.rough {
            let pat_url = b.register_series_paint(i, col);
            let _ = write!(
                g,
                r#"<rect x="{:.2}" y="{:.2}" width="10" height="10" rx="2" fill="{pat_url}" stroke="{}" stroke-width="1.2"/>"#,
                cx + 2.0,
                cy - 9.0,
                col.hex(),
            );
        } else {
            let _ = write!(
                g,
                r#"<rect x="{:.2}" y="{:.2}" width="10" height="10" rx="2" fill="{}"/>"#,
                cx + 2.0,
                cy - 9.0,
                col.hex(),
            );
        }
        let _ = write!(
            g,
            r#"<text x="{:.2}" y="{cy:.2}" font-family="{}" font-size="{sz:.2}" font-weight="{w}" fill="{}">{}</text>"#,
            cx + 17.0,
            xml_escape(&b.body_family),
            ink.hex(),
            xml_escape(&s.name)
        );
        cx += item_w;
    }
    g.push_str("</g>");
    b.body.push(g);
    b.add_mark("legend", Rect::new(x, y, max_w, cy - y + 6.0), None);
}

#[allow(clippy::too_many_arguments)]
fn draw_vertical_legend(
    b: &mut SvgBuilder<'_>,
    fonts: &FontSet,
    x: f64,
    y: f64,
    max_w: f64,
    series: &[crate::brief::ChartSeries],
    colors: &[Rgba],
    sz: f64,
    bg_ref: Rgba,
    scatter: bool,
) {
    let mut cy = y + sz;
    let leg_w = fonts.snap_weight(&b.body_family, 500);
    let ink = b.ensure_text_contrast_tracked(
        "look",
        "ink",
        b.style.ink,
        bg_ref,
        b.style.contrast_min,
        sz,
        leg_w,
        "adjusted vertical legend text colour to meet contrast-min",
    );
    let mut g = String::from(r#"<g id="mark-legend" data-mark="legend">"#);
    for (i, s) in series.iter().enumerate() {
        let col = ensure_contrast(colors[i], bg_ref, b.style.mark_contrast_min);
        let w = fonts.snap_weight(&b.body_family, 500);
        if scatter {
            let halo_id = b.next_aux_id("cgsg-halo");
            g.push_str(&point_symbol(
                x + 7.0,
                cy - 4.0,
                4.5,
                i,
                col,
                bg_ref,
                &halo_id,
            ));
        } else if b.style.paint == PaintMode::Patterned && !b.style.rough {
            let pat_url = b.register_series_paint(i, col);
            let _ = write!(
                g,
                r#"<rect x="{:.2}" y="{:.2}" width="10" height="10" rx="2" fill="{pat_url}" stroke="{}" stroke-width="1.2"/>"#,
                x + 2.0,
                cy - 9.0,
                col.hex(),
            );
        } else {
            let _ = write!(
                g,
                r#"<rect x="{:.2}" y="{:.2}" width="10" height="10" rx="2" fill="{}"/>"#,
                x + 2.0,
                cy - 9.0,
                col.hex(),
            );
        }
        let _ = write!(
            g,
            r#"<text x="{:.2}" y="{cy:.2}" font-family="{}" font-size="{sz:.2}" font-weight="{w}" fill="{}">{}</text>"#,
            x + 17.0,
            xml_escape(&b.body_family),
            ink.hex(),
            xml_escape(&s.name)
        );
        cy += sz * 1.6;
    }
    g.push_str("</g>");
    b.body.push(g);
    b.add_mark("legend", Rect::new(x, y, max_w, (cy - y).max(sz)), None);
}

fn horizontal_legend_rows(
    fonts: &FontSet,
    body_family: &str,
    sz: f64,
    max_w: f64,
    series: &[crate::brief::ChartSeries],
) -> usize {
    if series.is_empty() {
        return 0;
    }
    let w = fonts.snap_weight(body_family, 500);
    let mut cx = 0.0;
    let mut rows = 1usize;
    for s in series {
        let lw = fonts.measure(&s.name, body_family, sz, w, 0.0).width;
        let item_w = 20.0 + lw + 18.0;
        if cx > 0.0 && cx + item_w > max_w {
            cx = 0.0;
            rows += 1;
        }
        cx += item_w;
    }
    rows
}

/// Whether the values above upright bars fit beside each other, in a plot `plot_w` wide.
fn values_fit_beside_each_other(
    brief: &ChartBrief,
    style: &ResolvedStyle,
    fonts: &FontSet,
    probe: &SvgBuilder<'_>,
    plot_w: f64,
    n_cats: usize,
) -> bool {
    let n_series = brief.series.len().max(1);
    let (outer_gap, inner_gap, bar_w) = bar_widths(plot_w, n_cats, n_series, style.element_gap);
    // One series: from bar to bar is a whole category. Several: the next bar stands right beside.
    let apart = bar_w + if n_series > 1 { inner_gap } else { outer_gap };
    brief.series.iter().flat_map(|s| &s.points).all(|p| {
        let Some(y) = p.y else { return true };
        let text = format_point_label(p.label.as_deref(), y, style);
        probe
            .label_size(fonts, &text, style.small_size().max(10.5), 600)
            .0
            <= apart
    })
}

fn format_point_label(raw: Option<&str>, y: f64, style: &ResolvedStyle) -> String {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return style.written(y);
    };
    // A label that is a number is written by the graphic's language; any other stays.
    let (numbers, _) = style.numbers();
    let ungrouped = numbers.ungrouped(s);
    if !ungrouped.is_empty()
        && ungrouped
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+'))
        && let Ok(parsed) = ungrouped.parse::<f64>()
        && parsed.is_finite()
    {
        // The orderer's own decimals are kept, not only the six of a computed value.
        if let Some((raw_whole, frac)) = ungrouped.split_once('.')
            && !frac.is_empty()
            && parsed.abs() < 1e15
            && matches!(numbers.form(), Form::Plain | Form::Grouped)
        {
            let (sign, mag_whole) = if let Some(rest) = raw_whole.strip_prefix('-') {
                ("-", rest)
            } else if let Some(rest) = raw_whole.strip_prefix('+') {
                ("", rest)
            } else {
                ("", raw_whole)
            };
            let norm_whole = mag_whole.trim_start_matches('0');
            let whole = if norm_whole.is_empty() {
                "0"
            } else {
                norm_whole
            };
            let trimmed_frac = frac.trim_end_matches('0');
            if whole == "0" && trimmed_frac.is_empty() {
                return "0".to_owned();
            }
            let tidy = if trimmed_frac.is_empty() {
                format!("{sign}{whole}")
            } else {
                format!("{sign}{whole}.{trimmed_frac}")
            };
            if let Some(written) = numbers.write(&tidy) {
                return written;
            }
        }
        return style.written(parsed);
    }
    s.to_owned()
}

fn has_meaningful_order(cats: &[String]) -> bool {
    if cats.len() <= 1 {
        return true;
    }
    let trimmed: Vec<String> = cats.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
    if trimmed
        .iter()
        .all(|s| s.replace(',', "").parse::<f64>().is_ok())
    {
        return true;
    }
    const MONTHS: [&str; 24] = [
        "jan",
        "feb",
        "mar",
        "apr",
        "may",
        "jun",
        "jul",
        "aug",
        "sep",
        "oct",
        "nov",
        "dec",
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    const DAYS: [&str; 14] = [
        "mon",
        "tue",
        "wed",
        "thu",
        "fri",
        "sat",
        "sun",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    const SIZES: [&str; 8] = ["xxxs", "xxs", "xs", "s", "m", "l", "xl", "xxl"];
    if trimmed.iter().all(|s| {
        MONTHS
            .iter()
            .any(|m| s == m || s.starts_with(&format!("{m} ")))
    }) || trimmed.iter().all(|s| {
        DAYS.iter()
            .any(|d| s == d || s.starts_with(&format!("{d} ")))
    }) || trimmed.iter().all(|s| SIZES.contains(&s.as_str()))
    {
        return true;
    }
    let is_quarter = |s: &str| {
        (s.starts_with('q') && s.len() >= 2 && matches!(s.as_bytes()[1], b'1'..=b'4'))
            || s.split_whitespace().any(|w| {
                w.starts_with('q') && w.len() == 2 && matches!(w.as_bytes()[1], b'1'..=b'4')
            })
    };
    if trimmed.iter().all(|s| is_quarter(s)) {
        return true;
    }
    let seq_prefixes = [
        "step ", "stage ", "phase ", "week ", "day ", "month ", "sprint ", "tier ", "level ",
        "round ", "loop ",
    ];
    if trimmed
        .iter()
        .all(|s| seq_prefixes.iter().any(|p| s.starts_with(p)))
    {
        return true;
    }
    // Size buckets with leading digit + range or unit suffix (e.g. "0-10", "10 kb", "<5").
    let is_bucket = |s: &str| {
        let b = s.as_bytes();
        let starts_num = b
            .first()
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'<' | b'>'));
        let has_unit_or_sep = s.contains('-')
            || s.contains('+')
            || ["kb", "mb", "gb", "tb", "ms", "px", "b", "s"]
                .iter()
                .any(|u| s.ends_with(u));
        starts_num && has_unit_or_sep
    };
    trimmed.iter().all(|s| is_bucket(s))
}

#[allow(clippy::too_many_arguments)]
fn render_horizontal_bar_chart(
    brief: &ChartBrief,
    style: &ResolvedStyle,
    fonts: &FontSet,
    initial_w: f64,
    subtitle: Option<&str>,
    sub_mark_name: &str,
    needs_legend: bool,
    legend_sz: f64,
    legend_side_w: f64,
    y_lo: f64,
    y_hi: f64,
    val_ticks: &[f64],
    val_tick_labels: &[String],
    footer_h: f64,
    width_only: bool,
) -> Result<Rendered> {
    let pad = style.padding;
    let tick_sz = style.small_size().max(10.5);
    let probe = SvgBuilder::new(initial_w, 500.0, style, fonts);
    let cat_w = fonts.snap_weight(&probe.body_family, 500);
    let val_lbl_w = fonts.snap_weight(&probe.body_family, 600);

    let mut raw_cats: Vec<(usize, String, f64)> = Vec::new();
    for ser in &brief.series {
        for p in &ser.points {
            let lbl = match &p.x {
                ChartX::Label(l) => l.clone(),
                ChartX::Number(n) => style.written(*n),
            };
            // What has no value anywhere comes last where the biggest comes first.
            let y = p.y.unwrap_or(f64::NEG_INFINITY);
            if let Some(slot) = raw_cats.iter_mut().find(|(_, c, _)| c == &lbl) {
                slot.2 = slot.2.max(y);
            } else {
                raw_cats.push((raw_cats.len(), lbl, y));
            }
        }
    }
    let cat_only: Vec<String> = raw_cats.iter().map(|(_, c, _)| c.clone()).collect();
    let keep_order = match brief.ordered {
        Some(true) => true,
        Some(false) => false,
        None => has_meaningful_order(&cat_only),
    };
    if !keep_order {
        raw_cats.sort_by(|a, b| {
            b.2.partial_cmp(&a.2)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
    }
    let categories: Vec<String> = raw_cats.into_iter().map(|(_, c, _)| c).collect();

    let max_cat_unwrapped = categories
        .iter()
        .map(|c| {
            fonts
                .measure(c, &probe.body_family, tick_sz, cat_w, 0.0)
                .width
        })
        .fold(40.0_f64, f64::max);
    let mut canvas_w = initial_w;
    if !style.canvas_width_explicit && max_cat_unwrapped > 190.0 {
        let cap_w = max_serviceable_width(style, brief.narrowest_width);
        let widened = canvas_w.max(720.0).min(cap_w).max(canvas_w);
        if adapt_style_for_narrowest(style, widened, brief.narrowest_width, chart_min_font).is_ok()
        {
            canvas_w = widened;
        }
    }
    let inner_w = (canvas_w - 2.0 * pad).max(180.0);
    let left_legend_w = if needs_legend && style.legend_position == LegendPosition::Left {
        legend_side_w
    } else {
        0.0
    };
    let right_legend_w = if needs_legend && style.legend_position == LegendPosition::Right {
        legend_side_w
    } else {
        0.0
    };
    let avail_after_legends = (inner_w - left_legend_w - right_legend_w).max(200.0);
    let max_lbl_col = (avail_after_legends * 0.44).max(120.0);
    let wrapped_cats: Vec<(Vec<String>, f64)> = categories
        .iter()
        .map(|c| {
            let lines = fonts.wrap_lines(c, max_lbl_col, &probe.body_family, tick_sz, cat_w, 0.0);
            let w = lines
                .iter()
                .map(|l| {
                    fonts
                        .measure(l, &probe.body_family, tick_sz, cat_w, 0.0)
                        .width
                })
                .fold(0.0_f64, f64::max);
            (lines, w)
        })
        .collect();
    let left_lbl_w = wrapped_cats
        .iter()
        .map(|(_, w)| *w)
        .fold(48.0_f64, f64::max)
        .min(max_lbl_col);

    let show_bar_labels = matches!(
        style.label_placement,
        LabelPlacement::Direct | LabelPlacement::Mixed | LabelPlacement::Callout
    );
    let callout_extra = if style.label_placement == LabelPlacement::Callout {
        10.0
    } else {
        0.0
    };
    let mut right_bar_lbl_pad = 8.0_f64;
    let mut left_neg_bar_lbl_pad = 0.0_f64;
    if show_bar_labels {
        for ser in &brief.series {
            for p in &ser.points {
                let Some(y) = p.y else { continue };
                let lbl_txt = format_point_label(p.label.as_deref(), y, style);
                let lw = fonts
                    .measure(&lbl_txt, &probe.body_family, tick_sz, val_lbl_w, 0.0)
                    .width
                    + 18.0
                    + callout_extra;
                if y < 0.0 {
                    left_neg_bar_lbl_pad = left_neg_bar_lbl_pad.max(lw);
                } else {
                    right_bar_lbl_pad = right_bar_lbl_pad.max(lw);
                }
            }
        }
    }

    let n_series = brief.series.len().max(1);
    let n_cats = categories.len().max(1);
    let bar_h: f64 = if n_series == 1 {
        26.0
    } else if n_series <= 3 {
        18.0
    } else {
        14.0
    };
    // The values stand one below the other, so on a bare axis a bar is as thick as its value's line:
    // every value must find its place there.
    let bar_h = if brief.bare_value_axis() {
        bar_h.max(probe.label_size(fonts, "Ag", tick_sz, 600).1)
    } else {
        bar_h
    };
    let inner_gap = if n_series > 1 { 3.0 } else { 0.0 };
    let bars_band_h = n_series as f64 * bar_h + (n_series - 1) as f64 * inner_gap;
    let cat_line_h = tick_sz * style.line_height.max(1.3);
    let max_lbl_block_h = wrapped_cats
        .iter()
        .map(|(ls, _)| ((ls.len().saturating_sub(1)) as f64 * cat_line_h + tick_sz).max(tick_sz))
        .fold(tick_sz, f64::max);
    let row_gap = 16.0_f64.max(style.element_gap);
    let row_slot = (bars_band_h + row_gap).max(max_lbl_block_h + 14.0);
    let plot_h = (n_cats as f64 * row_slot).max(160.0);

    let title_h = {
        let mut tprobe = SvgBuilder::new(canvas_w, 500.0, style, fonts);
        tprobe.draw_title_block_with_sub_mark(
            fonts,
            Rect::new(pad, pad, inner_w, 400.0),
            &brief.title,
            subtitle,
            sub_mark_name,
        ) - pad
    };
    let legend_h = if needs_legend
        && matches!(
            style.legend_position,
            LegendPosition::Top | LegendPosition::Bottom
        ) {
        let rows =
            horizontal_legend_rows(fonts, &probe.body_family, legend_sz, inner_w, &brief.series);
        (rows as f64) * (legend_sz * 1.6) + 14.0
    } else {
        0.0
    };
    let bottom_legend_h = if needs_legend && style.legend_position == LegendPosition::Bottom {
        legend_h
    } else {
        0.0
    };
    let inside_legend_pad = if needs_legend && style.legend_position == LegendPosition::Inside {
        (brief.series.len() as f64 * (legend_sz * 1.5)).min(80.0)
    } else {
        0.0
    };
    let val_axis_label = brief
        .y_label
        .as_deref()
        .or(brief.unit.as_deref())
        .or(brief.x_label.as_deref());
    let x_tick_h = if val_ticks.is_empty() {
        8.0
    } else {
        tick_sz * 1.5 + 16.0
    };
    let x_axis_title_h = if val_axis_label.is_some() {
        tick_sz * 1.7
    } else {
        0.0
    };
    let natural_h = pad
        + title_h
        + (if needs_legend && style.legend_position == LegendPosition::Top {
            legend_h
        } else {
            0.0
        })
        + inside_legend_pad
        + 8.0
        + plot_h
        + x_tick_h
        + x_axis_title_h
        + bottom_legend_h
        + footer_h
        + pad;
    let canvas_h = canvas_height_for_aspect(style.aspect, canvas_w, natural_h);
    if width_only {
        return Ok(Rendered {
            svg: String::new(),
            png: Vec::new(),
            layer: None,
            width: canvas_w.round().max(1.0) as u32,
            height: canvas_h.round().max(1.0) as u32,
            marks: Vec::new(),
            settings: Map::new(),
            colour_adjustments: Vec::new(),
        });
    }

    let bg_ref = style.bg_fill().unwrap_or(style.ground);
    let (horiz_style_buf, colors, series_adjs) = resolve_chart_series_style(brief, style, bg_ref)?;
    let style = &horiz_style_buf;

    let mut b = SvgBuilder::new(canvas_w, canvas_h, style, fonts);
    for adj in series_adjs {
        b.record_raw_adjustment(adj);
    }
    b.push_bg();

    let inner = Rect::new(pad, pad, inner_w, (canvas_h - 2.0 * pad).max(160.0));
    let mut top_y =
        b.draw_title_block_with_sub_mark(fonts, inner, &brief.title, subtitle, sub_mark_name);

    if needs_legend && style.legend_position == LegendPosition::Top {
        draw_horizontal_legend(
            &mut b,
            fonts,
            inner.x,
            top_y,
            inner.w,
            &brief.series,
            &colors,
            legend_sz,
            bg_ref,
            false,
        );
        top_y += legend_h;
    }

    let plot_x = inner.x + left_legend_w + left_lbl_w + left_neg_bar_lbl_pad + 14.0;
    let plot_right = inner.right() - right_legend_w - right_bar_lbl_pad - 4.0;
    let plot_y = top_y + 8.0 + inside_legend_pad;
    let plot_bottom = (inner.bottom() - footer_h - bottom_legend_h - x_axis_title_h - x_tick_h)
        .max(plot_y + 80.0);
    let plot = Rect::new(
        plot_x,
        plot_y,
        (plot_right - plot_x).max(100.0),
        plot_bottom - plot_y,
    );

    if needs_legend && style.legend_position == LegendPosition::Bottom {
        draw_horizontal_legend(
            &mut b,
            fonts,
            inner.x,
            plot.bottom() + x_tick_h + x_axis_title_h + 4.0,
            inner.w,
            &brief.series,
            &colors,
            legend_sz,
            bg_ref,
            false,
        );
    } else if needs_legend
        && matches!(
            style.legend_position,
            LegendPosition::Left | LegendPosition::Right
        )
    {
        let lx = if style.legend_position == LegendPosition::Left {
            inner.x
        } else {
            plot.right() + right_bar_lbl_pad + 10.0
        };
        draw_vertical_legend(
            &mut b,
            fonts,
            lx,
            plot.y,
            legend_side_w,
            &brief.series,
            &colors,
            legend_sz,
            bg_ref,
            false,
        );
    }

    let geom = style.geometry;
    let val_to_px = |v: f64| -> f64 {
        let frac = (v - y_lo) / (y_hi - y_lo);
        snap_geom(plot.x + frac * plot.w, geom)
    };
    let slot_eff = plot.h / n_cats as f64;
    let cat_cy = |ci: usize| plot.y + (ci as f64 + 0.5) * slot_eff;

    // Gridlines.
    let grid_col = style.border.mix(bg_ref, 0.35);
    let mut grid_g = String::from(r#"<g id="cgsg-chart-grid">"#);
    if matches!(
        style.gridlines,
        Gridlines::ValueAxis | Gridlines::Both | Gridlines::MajorAndMinor
    ) {
        for &tv in val_ticks {
            let px = val_to_px(tv);
            let _ = write!(
                grid_g,
                r#"<line x1="{px:.2}" y1="{:.2}" x2="{px:.2}" y2="{:.2}" stroke="{}" stroke-width="1"/>"#,
                plot.y,
                plot.bottom(),
                grid_col.hex()
            );
        }
    }
    if matches!(
        style.gridlines,
        Gridlines::CategoryAxis | Gridlines::Both | Gridlines::MajorAndMinor
    ) {
        for ci in 0..n_cats {
            let py = snap_geom(cat_cy(ci), geom);
            let _ = write!(
                grid_g,
                r#"<line x1="{:.2}" y1="{py:.2}" x2="{:.2}" y2="{py:.2}" stroke="{}" stroke-width="1"/>"#,
                plot.x,
                plot.right(),
                grid_col.hex()
            );
        }
    }
    grid_g.push_str("</g>");
    b.body.push(grid_g);

    // Spines & axes.
    let mut axes_g = String::from(r#"<g id="mark-plot" data-mark="plot">"#);
    let spine_col = b.ensure_contrast_tracked(
        "look",
        "border",
        style.border,
        bg_ref,
        style.mark_contrast_min,
        "adjusted axis spine stroke to meet mark-contrast-min",
    );
    let tick_w_h = fonts.snap_weight(&b.body_family, 400);
    let title_ax_w_h = fonts.snap_weight(&b.body_family, 600);
    let spine_ink = b.ensure_text_contrast_tracked(
        "look",
        "ink-muted",
        style.ink_muted,
        bg_ref,
        style.contrast_min,
        tick_sz,
        tick_w_h,
        "adjusted X value tick label colour to meet contrast-min",
    );
    let cat_ink = b.ensure_text_contrast_tracked(
        "look",
        "ink",
        style.ink,
        bg_ref,
        style.contrast_min,
        tick_sz,
        cat_w,
        "adjusted horizontal bar category label colour to meet contrast-min",
    );
    let axis_title_ink = b.ensure_text_contrast_tracked(
        "look",
        "ink-muted",
        style.ink_muted,
        bg_ref,
        style.contrast_min,
        tick_sz,
        title_ax_w_h,
        "adjusted horizontal axis title colour to meet contrast-min",
    );
    let zero_x = val_to_px(0.0_f64.clamp(y_lo, y_hi));
    let neg_span = y_lo < 0.0 && y_hi >= 0.0;
    let mut spines: Vec<&str> = style.spines.iter().map(String::as_str).collect();
    if brief.bare_value_axis() && !spines.contains(&"top") {
        // The line below lying bars belongs to the numbers, and there are none: it is drawn where
        // the bars begin instead, as it is under upright ones. A frame of all sides stays whole.
        spines.retain(|sp| !matches!(*sp, "bottom" | "left"));
        if style.spines.iter().any(|sp| sp == "bottom" || sp == "left") {
            spines.push("left");
        }
    }
    let base_line_drawn = spines.contains(&"left");
    for sp in spines {
        if sp == "left" && neg_span {
            let _ = write!(
                axes_g,
                r#"<line id="cgsg-zero-line" x1="{zero_x:.2}" y1="{:.2}" x2="{zero_x:.2}" y2="{:.2}" stroke="{}" stroke-width="1.2"/>"#,
                plot.y,
                plot.bottom(),
                spine_col.hex()
            );
            continue;
        }
        let (x1, y1, x2, y2) = match sp {
            "bottom" => (plot.x, plot.bottom(), plot.right(), plot.bottom()),
            "left" => (plot.x, plot.y, plot.x, plot.bottom()),
            "top" => (plot.x, plot.y, plot.right(), plot.y),
            "right" => (plot.right(), plot.y, plot.right(), plot.bottom()),
            _ => continue,
        };
        let _ = write!(
            axes_g,
            r#"<line x1="{x1:.2}" y1="{y1:.2}" x2="{x2:.2}" y2="{y2:.2}" stroke="{}" stroke-width="1.2"/>"#,
            spine_col.hex()
        );
    }
    if neg_span && !base_line_drawn {
        let _ = write!(
            axes_g,
            r#"<line id="cgsg-zero-line" x1="{zero_x:.2}" y1="{:.2}" x2="{zero_x:.2}" y2="{:.2}" stroke="{}" stroke-width="1.2"/>"#,
            plot.y,
            plot.bottom(),
            spine_col.hex()
        );
    }

    // Bottom numeric value ticks.
    let mut prev_tick_right = f64::NEG_INFINITY;
    let tick_fam = b.numeric_family().to_owned();
    let tick_w = fonts.snap_weight(&tick_fam, 400);
    for (&tv, lbl) in val_ticks.iter().zip(val_tick_labels) {
        let px = val_to_px(tv);
        let tw = fonts.measure(lbl, &tick_fam, tick_sz, tick_w, 0.0).width;
        if px - 0.5 * tw < prev_tick_right + 8.0 {
            continue;
        }
        prev_tick_right = px + 0.5 * tw;
        match style.ticks {
            Ticks::None => {}
            Ticks::Outside => {
                let _ = write!(
                    axes_g,
                    r#"<line x1="{px:.2}" y1="{:.2}" x2="{px:.2}" y2="{:.2}" stroke="{}" stroke-width="1"/>"#,
                    plot.bottom(),
                    plot.bottom() + 5.0,
                    spine_col.hex()
                );
            }
            Ticks::Inside => {
                let _ = write!(
                    axes_g,
                    r#"<line x1="{px:.2}" y1="{:.2}" x2="{px:.2}" y2="{:.2}" stroke="{}" stroke-width="1"/>"#,
                    plot.bottom() - 5.0,
                    plot.bottom(),
                    spine_col.hex()
                );
            }
            Ticks::Cross => {
                let _ = write!(
                    axes_g,
                    r#"<line x1="{px:.2}" y1="{:.2}" x2="{px:.2}" y2="{:.2}" stroke="{}" stroke-width="1"/>"#,
                    plot.bottom() - 4.0,
                    plot.bottom() + 4.0,
                    spine_col.hex()
                );
            }
        }
        let _ = write!(
            axes_g,
            r#"<text data-value-tick="1" x="{px:.2}" y="{:.2}" text-anchor="middle" font-family="{}" font-size="{tick_sz:.2}" fill="{}">{}</text>"#,
            plot.bottom() + tick_sz + 10.0,
            xml_escape(&tick_fam),
            spine_ink.hex(),
            xml_escape(lbl)
        );
    }

    // Left category labels centered beside each row band (left of any negative-bar label gutter).
    for (ci, (lines, _)) in wrapped_cats.iter().enumerate() {
        let cy = cat_cy(ci);
        let block_h = ((lines.len().saturating_sub(1)) as f64) * cat_line_h;
        let mut ty = cy - 0.5 * block_h + 0.36 * tick_sz;
        for ln in lines {
            let _ = write!(
                axes_g,
                r#"<text x="{:.2}" y="{ty:.2}" text-anchor="end" font-family="{}" font-size="{tick_sz:.2}" font-weight="{cat_w}" fill="{}">{}</text>"#,
                plot.x - left_neg_bar_lbl_pad - 10.0,
                xml_escape(&b.body_family),
                cat_ink.hex(),
                xml_escape(ln)
            );
            ty += cat_line_h;
        }
    }

    if let Some(xl) = val_axis_label {
        let w = fonts.snap_weight(&b.body_family, 600);
        let _ = write!(
            axes_g,
            r#"<text x="{:.2}" y="{:.2}" text-anchor="middle" font-family="{}" font-size="{tick_sz:.2}" font-weight="{w}" fill="{}">{}</text>"#,
            plot.cx(),
            plot.bottom() + x_tick_h + tick_sz * 0.9,
            xml_escape(&b.body_family),
            axis_title_ink.hex(),
            xml_escape(xl)
        );
    }
    axes_g.push_str("</g>");
    b.body.push(axes_g);
    b.add_mark("plot", plot, None);

    // Draw horizontal bars.
    let bar_rx = style.radius.min(bar_h * 0.4);
    let mut category_colours: Vec<(String, Rgba, bool)> = Vec::new();
    let mut placed_labels: Vec<Rect> = Vec::new();
    let stroke_w = if style.stroke_width_explicit {
        style.stroke_width
    } else {
        style.stroke_width.max(2.0)
    };
    let mut seen_bar_marks = std::collections::BTreeSet::new();

    for (si, ser) in brief.series.iter().enumerate() {
        let base_col = colors[si];
        let col = ensure_contrast(base_col, bg_ref, style.mark_contrast_min);
        let has_non_col = n_series == 1 || matches!(style.paint, PaintMode::Patterned);
        category_colours.push((ser.name.clone(), col, has_non_col));
        let furl = if matches!(style.paint, PaintMode::Gradient | PaintMode::Patterned) {
            Some(b.register_series_paint(si, col))
        } else {
            None
        };
        let mut sg = format!(
            r#"<g id="{}" data-mark="series.{}">"#,
            svg_id("mark-series", &ser.name),
            xml_escape(&ser.name)
        );
        let mut ser_min_x = f64::INFINITY;
        let mut ser_max_x = f64::NEG_INFINITY;
        let mut ser_min_y = f64::INFINITY;
        let mut ser_max_y = f64::NEG_INFINITY;

        for (pi, p) in ser.points.iter().enumerate() {
            let Some(y) = p.y else { continue };
            let cat = match &p.x {
                ChartX::Label(l) => l.clone(),
                ChartX::Number(n) => style.written(*n),
            };
            let ci = categories.iter().position(|c| c == &cat).unwrap_or(0);
            let group_top = cat_cy(ci) - 0.5 * bars_band_h;
            let by = b.snap(group_top + si as f64 * (bar_h + inner_gap));
            let px = val_to_px(y);
            let bx = px.min(zero_x);
            let bw = (px - zero_x).abs().max(2.0);
            let is_hl = !brief.highlight_x.is_empty() && brief.highlight_x.contains(&cat);
            let hl_outline = b.ensure_contrast_tracked(
                "look",
                "ink",
                style.ink,
                bg_ref,
                style.mark_contrast_min,
                "adjusted highlighted bar outline to meet mark-contrast-min",
            );
            let bar_col = if brief.series.len() == 1 && !brief.highlight_x.is_empty() {
                let hl_accent = b.ensure_contrast_tracked(
                    "look",
                    "accent",
                    style.accent,
                    bg_ref,
                    style.mark_contrast_min,
                    "adjusted highlighted bar accent colour to meet mark-contrast-min",
                );
                if is_hl {
                    hl_accent
                } else {
                    let base_muted = style.ink_muted.mix(style.border, 0.35);
                    let out = pick_muted_highlight_complement(
                        base_muted,
                        hl_accent,
                        bg_ref,
                        style.mark_contrast_min,
                    );
                    b.record_adjustment(
                        "look",
                        "ink-muted",
                        style.ink_muted,
                        out,
                        "adjusted muted bar colour to stay distinct from highlighted accent",
                    );
                    out
                }
            } else {
                col
            };
            let multi_hl_stroke = brief.series.len() > 1 && is_hl;
            let outlined_sw = if style.stroke_width_explicit {
                style.stroke_width
            } else if multi_hl_stroke {
                2.4
            } else {
                1.2
            };
            let hl_sw = if style.stroke_width_explicit {
                style.stroke_width
            } else {
                2.2
            };
            let attrs = match style.paint {
                PaintMode::Outline => {
                    b.shape_attrs(None, None, Some(bar_col), stroke_w, style.dash_style)
                }
                PaintMode::OutlinedFill => b.shape_attrs(
                    Some(bar_col),
                    None,
                    Some(if multi_hl_stroke {
                        hl_outline
                    } else {
                        style.ink
                    }),
                    outlined_sw,
                    DashStyle::Solid,
                ),
                _ if multi_hl_stroke => b.shape_attrs(
                    Some(bar_col),
                    furl.as_deref(),
                    Some(hl_outline),
                    hl_sw,
                    DashStyle::Solid,
                ),
                _ => b.shape_attrs(Some(bar_col), furl.as_deref(), None, 0.0, DashStyle::Solid),
            };
            let _ = write!(
                sg,
                r#"<rect x="{bx:.2}" y="{by:.2}" width="{bw:.2}" height="{bar_h:.2}" rx="{bar_rx:.2}" ry="{bar_rx:.2}"{attrs}/>"#
            );
            let bar_rect = Rect::new(bx, by, bw, bar_h);
            ser_min_x = ser_min_x.min(bar_rect.x);
            ser_max_x = ser_max_x.max(bar_rect.right());
            ser_min_y = ser_min_y.min(bar_rect.y);
            ser_max_y = ser_max_y.max(bar_rect.bottom());
            let cand_mark = format!("bar.{}.{cat}", ser.name);
            let bar_mark_id = if seen_bar_marks.insert(cand_mark.clone()) {
                cand_mark
            } else {
                let indexed = format!("bar.{}.{cat}#{pi}", ser.name);
                seen_bar_marks.insert(indexed.clone());
                indexed
            };
            b.add_mark(bar_mark_id, bar_rect, Some(style.written(y)));

            if show_bar_labels {
                let lbl_txt = format_point_label(p.label.as_deref(), y, style);
                let is_neg = y < 0.0;
                let anchor = if is_neg { "end" } else { "start" };
                let gap_x = 8.0 + callout_extra;
                let lx = if is_neg {
                    bar_rect.x - gap_x
                } else {
                    bar_rect.right() + gap_x
                };
                let ly = bar_rect.cy();
                let backing = if style.label_placement == LabelPlacement::Callout
                    && style.label_backing == LabelBacking::None
                {
                    LabelBacking::Pill
                } else {
                    style.label_backing
                };
                let (lsvg, lbox) = b.label_svg(
                    fonts, &lbl_txt, lx, ly, anchor, tick_sz, 600, style.ink, backing,
                );
                if value_has_room(brief, &lbl_txt, lbox, &placed_labels, b.width)? {
                    if style.label_placement == LabelPlacement::Callout {
                        let ax = if is_neg { bar_rect.x } else { bar_rect.right() };
                        let ex = if is_neg { lbox.right() } else { lbox.x };
                        let leader_id = b.next_aux_id("cgsg-leader");
                        let _ = write!(
                            sg,
                            r#"<line id="{leader_id}" x1="{ax:.2}" y1="{ly:.2}" x2="{ex:.2}" y2="{ly:.2}" stroke="{}" stroke-width="1.3"/>"#,
                            bar_col.hex()
                        );
                    }
                    sg.push_str(&lsvg);
                    placed_labels.push(lbox);
                }
            }
        }
        sg.push_str("</g>");
        b.body.push(sg);
        if ser_min_x.is_finite() {
            b.add_mark(
                format!("series.{}", ser.name),
                Rect::new(
                    ser_min_x,
                    ser_min_y,
                    ser_max_x - ser_min_x,
                    ser_max_y - ser_min_y,
                ),
                Some(ser.name.clone()),
            );
        }
    }

    // Brief callout annotations.
    let ann_backing = if style.label_backing == LabelBacking::None {
        LabelBacking::Pill
    } else {
        style.label_backing
    };
    let ann_col = b.ensure_contrast_tracked(
        "look",
        "accent",
        style.accent,
        bg_ref,
        style.mark_contrast_min,
        "adjusted horizontal annotation leader colour to meet mark-contrast-min",
    );
    for (ai, ann) in brief.annotations.iter().enumerate() {
        let cat_lbl = match &ann.x {
            ChartX::Label(l) => l.clone(),
            ChartX::Number(n) => style.written(*n),
        };
        let ay = categories
            .iter()
            .position(|c| c == &cat_lbl)
            .map(cat_cy)
            .unwrap_or_else(|| plot.cy());
        let ax = val_to_px(ann.y);
        let half_w = 0.5
            * (fonts
                .measure(
                    &ann.text,
                    &b.body_family,
                    tick_sz,
                    fonts.snap_weight(&b.body_family, 600),
                    0.0,
                )
                .width
                + 18.0);
        let lx = ax.clamp(
            plot.x + half_w + 4.0,
            (plot.right() - half_w - 4.0).max(plot.x + half_w + 4.0),
        );
        let mut chosen = None;
        for dy in [-28.0, 28.0, -48.0, 48.0] {
            let cand_y = (ay + dy).clamp(plot.y + 14.0, plot.bottom() - 14.0);
            let (lsvg, lbox) = b.label_svg(
                fonts,
                &ann.text,
                lx,
                cand_y,
                "middle",
                tick_sz,
                600,
                style.ink,
                ann_backing,
            );
            if !placed_labels.iter().any(|pl| pl.intersects(lbox)) {
                chosen = Some((lsvg, lbox));
                break;
            }
        }
        let (lsvg, lbox) = chosen.unwrap_or_else(|| {
            let cand_y = (ay - 28.0).max(plot.y + 14.0);
            b.label_svg(
                fonts,
                &ann.text,
                lx,
                cand_y,
                "middle",
                tick_sz,
                600,
                style.ink,
                ann_backing,
            )
        });
        let end_y = if lbox.cy() >= ay {
            lbox.y
        } else {
            lbox.bottom()
        };
        let gid = svg_id("mark", &format!("annotation-{ai}"));
        let leader_halo_id = b.next_aux_id("cgsg-halo");
        let leader_id = b.next_aux_id("cgsg-leader");
        let halo_id = b.next_aux_id("cgsg-halo");
        let elem = format!(
            r#"<g id="{gid}" data-mark="annotation.{ai}"><line id="{leader_halo_id}" x1="{ax:.2}" y1="{ay:.2}" x2="{lx:.2}" y2="{end_y:.2}" stroke="{}" stroke-width="3.6" stroke-linecap="round"/><line id="{leader_id}" x1="{ax:.2}" y1="{ay:.2}" x2="{lx:.2}" y2="{end_y:.2}" stroke="{}" stroke-width="1.5"/><circle id="{halo_id}" cx="{ax:.2}" cy="{ay:.2}" r="5.0" fill="{}"/><circle cx="{ax:.2}" cy="{ay:.2}" r="3.5" fill="{}"/>{lsvg}</g>"#,
            bg_ref.hex(),
            ann_col.hex(),
            bg_ref.hex(),
            ann_col.hex()
        );
        b.body.push(elem);
        placed_labels.push(lbox);
        b.add_mark(format!("annotation.{ai}"), lbox, Some(ann.text.clone()));
    }

    if needs_legend && style.legend_position == LegendPosition::Inside {
        draw_vertical_legend(
            &mut b,
            fonts,
            plot.right() - 165.0,
            plot.y + 10.0,
            160.0,
            &brief.series,
            &colors,
            legend_sz,
            bg_ref,
            false,
        );
    }

    let right_note = brief.unit.as_deref().map(|u| format!("Units: {u}"));
    b.draw_source_footer(
        fonts,
        inner,
        brief.source.as_deref(),
        right_note.as_deref(),
        bg_ref,
    );
    b.add_mark(
        "canvas",
        Rect::new(0.0, 0.0, canvas_w, canvas_h),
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
    settings.insert("yDomain".to_owned(), json!([y_lo, y_hi]));
    settings.insert(
        "categoryColours".to_owned(),
        json!(
            category_colours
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
        layer: None,
        width,
        height,
        marks: b.marks,
        settings,
        colour_adjustments,
    })
}

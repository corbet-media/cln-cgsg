//! Renderer for `graphic.diagram`: 4-direction layered layout, groups, obstacle-free connectors, and non-cut labels.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};
use std::fmt::Write as _;

use cgs::Result;
use cgs_colour::{Rgba, ensure_contrast};
use serde_json::{Map, json};

use crate::brief::{DiagramBrief, DiagramNodeShape, FlowDirection};
use crate::render::{
    Rect, Rendered, SvgBuilder, TypeAdaptResult, adapt_style_for_narrowest,
    canvas_height_for_aspect, ensure_filled_text_pair, ensure_text_contrast, svg_id,
    sync_type_adjustment_width,
};
use crate::style::{
    Arrowhead, Aspect, ConnectorRouting, ContainerStyle, DashStyle, NodeShape, PaintMode, Polarity,
    ResolvedStyle,
};
use crate::text::{FontSet, xml_escape};

#[derive(Clone, Debug)]
struct NodeLayout {
    id: String,
    label: String,
    lines: Vec<String>,
    shape: NodeShape,
    group: Option<String>,
    highlight: bool,
    rank: usize,
    cross_center: f64,
    rect: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

pub(crate) fn smallest_diagram_font(brief: &DiagramBrief, style: &ResolvedStyle) -> f64 {
    let mut sf = style.label_size().min(style.title_size());
    if !brief.groups.is_empty() {
        sf = sf.min(style.small_size().max(11.0));
    }
    if brief
        .edges
        .iter()
        .any(|e| e.label.as_deref().is_some_and(|s| !s.trim().is_empty()))
    {
        sf = sf.min(style.small_size().max(10.5));
    }
    sf
}

fn adapt_direction_for_narrowest(
    brief: &DiagramBrief,
    style: &ResolvedStyle,
    fonts: &FontSet,
    direction: FlowDirection,
    wrap_w: f64,
    nw: u32,
) -> Result<(TypeAdaptResult, FlowDirection, f64, f64)> {
    let mut adapted = TypeAdaptResult {
        style: style.clone(),
        adjustments: Vec::new(),
    };
    let mut layout_w =
        f64::from(render_with_layout(brief, &adapted.style, fonts, direction, wrap_w, true)?.width);
    let nw_f = f64::from(nw);
    if smallest_diagram_font(brief, &adapted.style) * (nw_f / layout_w).min(1.0) + 0.05 < 9.0 {
        // Enlarge uniformly via adapt_style_for_narrowest up to the 34 px type-base limit,
        // re-measuring layout width when wrapped nodes widen the canvas.
        let mut adapted_w = layout_w;
        for _ in 0..16 {
            let target_w = layout_w;
            let next = adapt_style_for_narrowest(style, target_w, Some(nw), |st| {
                smallest_diagram_font(brief, st)
            })?;
            adapted_w = target_w;
            let prev_tb = adapted.style.type_base;
            adapted = next;
            layout_w = f64::from(
                render_with_layout(brief, &adapted.style, fonts, direction, wrap_w, true)?.width,
            );
            if smallest_diagram_font(brief, &adapted.style) * (nw_f / layout_w).min(1.0) + 0.05
                >= 9.0
                && ((layout_w - adapted_w).abs() <= 0.5
                    || (adapted.style.type_base - prev_tb).abs() < 0.05)
            {
                break;
            }
        }
        let sf_pre = smallest_diagram_font(brief, &adapted.style);
        if sf_pre * (nw_f / layout_w).min(1.0) + 0.05 < 9.0 {
            let target_w = layout_w;
            adapted = adapt_style_for_narrowest(style, target_w, Some(nw), |st| {
                smallest_diagram_font(brief, st)
            })?;
            adapted_w = target_w;
            layout_w = f64::from(
                render_with_layout(brief, &adapted.style, fonts, direction, wrap_w, true)?.width,
            );
        }
        let sf = smallest_diagram_font(brief, &adapted.style);
        if sf * (nw_f / layout_w).min(1.0) + 0.05 < 9.0 {
            let serve_w = (9.0 * layout_w / sf.max(0.1)).ceil() as u32;
            return Err(cgs::Refusal::invalid(format!(
                "diagram text ({sf:.1} px in {layout_w:.0} px SVG) cannot stay readable at narrowestWidth {nw} px; smallest serviceable width is {serve_w} px",
            )));
        }
        if (layout_w - adapted_w).abs() > 0.5 {
            sync_type_adjustment_width(&mut adapted.adjustments, layout_w);
        }
    }
    Ok((adapted, direction, wrap_w, layout_w))
}

pub(crate) fn adapt_diagram_for_narrowest(
    brief: &DiagramBrief,
    style: &ResolvedStyle,
    fonts: &FontSet,
) -> Result<(TypeAdaptResult, FlowDirection, f64)> {
    let base_dir = brief.direction.unwrap_or(style.flow_direction);
    let wrap_w = 135.0;
    let Some(nw) = brief.narrowest_width else {
        return Ok((
            TypeAdaptResult {
                style: style.clone(),
                adjustments: Vec::new(),
            },
            base_dir,
            wrap_w,
        ));
    };

    let base_res = adapt_direction_for_narrowest(brief, style, fonts, base_dir, wrap_w, nw);
    if matches!(
        base_dir,
        FlowDirection::LeftToRight | FlowDirection::RightToLeft
    ) {
        if matches!(&base_res, Ok((_, _, _, w)) if *w <= style.canvas_width + 1.0) {
            return base_res.map(|(adapted, dir, ww, _)| (adapted, dir, ww));
        }
        let flipped_dir = if base_dir == FlowDirection::RightToLeft {
            FlowDirection::BottomToTop
        } else {
            FlowDirection::TopToBottom
        };
        let flip_res = adapt_direction_for_narrowest(brief, style, fonts, flipped_dir, 110.0, nw);
        match (base_res, flip_res) {
            (Ok(b), Ok(f)) if b.3 <= f.3 + 1.0 => return Ok((b.0, b.1, b.2)),
            (_, Ok(f)) => return Ok((f.0, f.1, f.2)),
            (Ok(b), Err(_)) => return Ok((b.0, b.1, b.2)),
            (Err(_), Err(e)) => return Err(e),
        }
    }
    let (adapted, dir, ww, _) = base_res?;
    Ok((adapted, dir, ww))
}

pub fn render(brief: &DiagramBrief, style: &ResolvedStyle, fonts: &FontSet) -> Result<Rendered> {
    let (adapted, active_dir, wrap_w) = adapt_diagram_for_narrowest(brief, style, fonts)?;
    let mut rendered = render_with_layout(brief, &adapted.style, fonts, active_dir, wrap_w, false)?;
    for adj in adapted.adjustments {
        if !rendered.colour_adjustments.iter().any(|a| {
            a.category == adj.category
                && a.field == adj.field
                && a.requested == adj.requested
                && a.rendered == adj.rendered
        }) {
            rendered.colour_adjustments.push(adj);
        }
    }
    Ok(rendered)
}

fn render_with_layout(
    brief: &DiagramBrief,
    style: &ResolvedStyle,
    fonts: &FontSet,
    direction: FlowDirection,
    max_label_w: f64,
    width_only: bool,
) -> Result<Rendered> {
    let n = brief.nodes.len();
    let id_to_idx: BTreeMap<&str, usize> = brief
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.id.as_str(), i))
        .collect();

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &brief.edges {
        if let (Some(&u), Some(&v)) = (id_to_idx.get(e.from.as_str()), id_to_idx.get(e.to.as_str()))
        {
            adj[u].push(v);
        }
    }

    // Break cycles deterministically via DFS back-edge removal for rank assignment.
    let mut state = vec![0u8; n]; // 0=unvisited, 1=visiting, 2=done
    let mut dag_adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    fn dfs(u: usize, adj: &[Vec<usize>], state: &mut [u8], dag_adj: &mut [Vec<usize>]) {
        state[u] = 1;
        for &v in &adj[u] {
            if state[v] == 0 {
                dag_adj[u].push(v);
                dfs(v, adj, state, dag_adj);
            } else if state[v] == 2 {
                dag_adj[u].push(v);
            }
        }
        state[u] = 2;
    }
    for i in 0..n {
        if state[i] == 0 {
            dfs(i, &adj, &mut state, &mut dag_adj);
        }
    }

    // Longest-path rank assignment on DAG.
    let mut ranks = vec![0usize; n];
    for _ in 0..n {
        let mut changed = false;
        for u in 0..n {
            for &v in &dag_adj[u] {
                if ranks[v] < ranks[u] + 1 {
                    ranks[v] = ranks[u] + 1;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let max_rank = ranks.iter().copied().max().unwrap_or(0);

    let tmp_b = SvgBuilder::new(style.canvas_width, 400.0, style, fonts);
    let label_sz = style.label_size();
    let label_lh = label_sz * style.line_height;
    let mut nodes: Vec<NodeLayout> = Vec::with_capacity(n);

    for (i, node) in brief.nodes.iter().enumerate() {
        let shape = match node.shape {
            Some(DiagramNodeShape::Rectangle) => NodeShape::Rectangle,
            Some(DiagramNodeShape::Pill) => NodeShape::Pill,
            Some(DiagramNodeShape::Circle) => NodeShape::Circle,
            Some(DiagramNodeShape::Diamond) => NodeShape::Diamond,
            Some(DiagramNodeShape::PlainLabel) => NodeShape::PlainLabel,
            None => style.node_shape,
        };
        let node_w = fonts.snap_weight(&tmp_b.body_family, 600);
        // Never break a single word mid-word unless it exceeds the inner canvas width.
        let max_word_w = node
            .label
            .split_whitespace()
            .map(|w| {
                fonts
                    .measure(w, &tmp_b.body_family, label_sz, node_w, 0.0)
                    .width
            })
            .fold(0.0_f64, f64::max);
        let canvas_word_cap = (style.canvas_width - 2.0 * style.padding - 32.0).max(max_label_w);
        let eff_wrap_w = max_label_w.max(max_word_w.min(canvas_word_cap));
        let lines = fonts.wrap_lines(
            &node.label,
            eff_wrap_w,
            &tmp_b.body_family,
            label_sz,
            node_w,
            0.0,
        );
        let text_w = lines
            .iter()
            .map(|l| {
                fonts
                    .measure(l, &tmp_b.body_family, label_sz, node_w, 0.0)
                    .width
            })
            .fold(0.0_f64, f64::max)
            .max(40.0);
        let text_block_h = if lines.is_empty() {
            label_sz
        } else {
            ((lines.len() - 1) as f64 * label_lh + label_sz).max(label_sz)
        };
        let (nw, nh) = match shape {
            NodeShape::Rectangle => (text_w + 26.0, text_block_h + 24.0),
            NodeShape::Pill => (text_w + text_block_h + 30.0, text_block_h + 24.0),
            NodeShape::Circle => {
                let d = text_w.hypot(text_block_h) + 26.0;
                (d, d)
            }
            NodeShape::Diamond => (text_w * 1.5 + 34.0, text_block_h * 1.65 + 28.0),
            NodeShape::PlainLabel => (text_w + 16.0, text_block_h + 12.0),
        };
        nodes.push(NodeLayout {
            id: node.id.clone(),
            label: node.label.clone(),
            lines,
            shape,
            group: node.group.clone(),
            highlight: node.highlight,
            rank: ranks[i],
            cross_center: 0.0,
            rect: Rect::new(0.0, 0.0, nw.ceil(), nh.ceil()),
        });
    }

    let horizontal = matches!(
        direction,
        FlowDirection::LeftToRight | FlowDirection::RightToLeft
    );
    let reversed = matches!(
        direction,
        FlowDirection::RightToLeft | FlowDirection::BottomToTop
    );

    // Ensure any node side receiving or emitting multiple edges has at least 16 px spacing per port.
    let mut side_edge_counts: BTreeMap<(usize, Side), usize> = BTreeMap::new();
    for edge in &brief.edges {
        if let (Some(&u), Some(&v)) = (
            id_to_idx.get(edge.from.as_str()),
            id_to_idx.get(edge.to.as_str()),
        ) {
            let (ss, ds) = match (horizontal, reversed) {
                (true, _) if ranks[v] >= ranks[u] + 2 => (Side::Bottom, Side::Bottom),
                (false, _) if ranks[v] >= ranks[u] + 2 => (Side::Right, Side::Right),
                (true, _) if ranks[v] < ranks[u] => (Side::Top, Side::Top),
                (false, _) if ranks[v] < ranks[u] => (Side::Left, Side::Left),
                (true, false) if ranks[u] < ranks[v] => (Side::Right, Side::Left),
                (true, true) if ranks[u] < ranks[v] => (Side::Left, Side::Right),
                (false, false) if ranks[u] < ranks[v] => (Side::Bottom, Side::Top),
                (false, true) if ranks[u] < ranks[v] => (Side::Top, Side::Bottom),
                _ => (Side::Bottom, Side::Top),
            };
            *side_edge_counts.entry((u, ss)).or_insert(0) += 1;
            *side_edge_counts.entry((v, ds)).or_insert(0) += 1;
        }
    }
    for (i, nd) in nodes.iter_mut().enumerate() {
        let max_v = side_edge_counts
            .get(&(i, Side::Left))
            .copied()
            .unwrap_or(0)
            .max(
                side_edge_counts
                    .get(&(i, Side::Right))
                    .copied()
                    .unwrap_or(0),
            );
        if max_v >= 2 {
            let need_h = ((max_v - 1) as f64) * 16.0 + 24.0;
            nd.rect.h = nd.rect.h.max(need_h.ceil());
        }
        let max_h = side_edge_counts
            .get(&(i, Side::Top))
            .copied()
            .unwrap_or(0)
            .max(
                side_edge_counts
                    .get(&(i, Side::Bottom))
                    .copied()
                    .unwrap_or(0),
            );
        if max_h >= 2 {
            let need_w = ((max_h - 1) as f64) * 20.0 + 28.0;
            nd.rect.w = nd.rect.w.max(need_w.ceil());
        }
    }

    let edge_lbl_sz = style.small_size().max(11.0);
    let probe_b = SvgBuilder::new(style.canvas_width, 400.0, style, fonts);
    let max_edge_label_w = brief
        .edges
        .iter()
        .filter(|e| {
            matches!(
                (id_to_idx.get(e.from.as_str()), id_to_idx.get(e.to.as_str())),
                (Some(&u), Some(&v)) if ranks[v] == ranks[u] + 1
            )
        })
        .filter_map(|e| e.label.as_deref())
        .map(|l| {
            fonts
                .measure(l, &probe_b.body_family, edge_lbl_sz, 500, 0.0)
                .width
                + 22.0
        })
        .fold(0.0_f64, f64::max);
    let has_labeled_edge = brief
        .edges
        .iter()
        .any(|e| e.label.as_deref().is_some_and(|s| !s.trim().is_empty()));
    let rank_gap = (if !horizontal && has_labeled_edge {
        68.0_f64
    } else {
        56.0_f64
    }
    .max(style.element_gap * 2.5)
    .max(style.space_step(5)))
    .max(max_edge_label_w + 16.0);
    let lane_gap = 28.0_f64
        .max(style.element_gap * 2.0)
        .max(style.space_step(4));
    let grp_lbl_sz = style.small_size().max(11.0);
    let grp_lbl_w_font = fonts.snap_weight(&probe_b.body_family, 700);
    let group_header_pad = if brief.groups.is_empty() {
        0.0
    } else {
        (grp_lbl_sz * 1.4 + 22.0).ceil()
    };
    let group_pad = 16.0;

    // Assign balanced cross-axis positions per rank (grouping same-group siblings contiguously,
    // centered around predecessors' barycenter like D2/Dagre so forks & merges stay balanced).
    let cross_span = |nd: &NodeLayout| if horizontal { nd.rect.h } else { nd.rect.w };
    let mut preds_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &brief.edges {
        if let (Some(&u), Some(&v)) = (id_to_idx.get(e.from.as_str()), id_to_idx.get(e.to.as_str()))
            && ranks[u] < ranks[v]
        {
            preds_of[v].push(u);
        }
    }

    let mut chain_axis: Option<f64> = None;
    for r in 0..=max_rank {
        let rank_idxs: Vec<usize> = (0..n).filter(|&i| nodes[i].rank == r).collect();
        if rank_idxs.is_empty() {
            continue;
        }
        // Group nodes at this rank into contiguous blocks (group id or unique node idx).
        let mut blocks: Vec<(Option<String>, Vec<usize>)> = Vec::new();
        for &idx in &rank_idxs {
            if let Some(gid) = &nodes[idx].group {
                if let Some(blk) = blocks
                    .iter_mut()
                    .find(|(bg, _)| bg.as_deref() == Some(gid.as_str()))
                {
                    blk.1.push(idx);
                } else {
                    blocks.push((Some(gid.clone()), vec![idx]));
                }
            } else {
                blocks.push((None, vec![idx]));
            }
        }
        let block_desired = |indices: &[usize]| -> Option<f64> {
            let mut sum = 0.0;
            let mut cnt = 0usize;
            for &ni in indices {
                for &p in &preds_of[ni] {
                    sum += nodes[p].cross_center;
                    cnt += 1;
                }
            }
            (cnt > 0).then_some(sum / cnt as f64)
        };
        let mut keyed_blocks: Vec<(f64, usize, Option<String>, Vec<usize>)> = blocks
            .into_iter()
            .map(|(bg, mut idxs)| {
                idxs.sort_by(|&a, &b| {
                    let pa = block_desired(&[a]).unwrap_or(a as f64);
                    let pb = block_desired(&[b]).unwrap_or(b as f64);
                    pa.partial_cmp(&pb)
                        .unwrap_or(Ordering::Equal)
                        .then_with(|| a.cmp(&b))
                });
                let key = block_desired(&idxs).unwrap_or(idxs[0] as f64);
                (key, idxs[0], bg, idxs)
            })
            .collect();
        keyed_blocks.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.1.cmp(&b.1))
        });

        let mut total_cross = 0.0_f64;
        let mut target_sum = 0.0_f64;
        let mut target_cnt = 0usize;
        for (bi, (_, _, bg, idxs)) in keyed_blocks.iter().enumerate() {
            if bi > 0 {
                let extra_grp = if bg.is_some() || keyed_blocks[bi - 1].2.is_some() {
                    group_pad * 1.4
                } else {
                    0.0
                };
                total_cross += lane_gap + extra_grp;
            }
            let inner_sum: f64 = idxs.iter().map(|&ni| cross_span(&nodes[ni])).sum();
            let inner_gaps = (idxs.len().saturating_sub(1) as f64) * lane_gap;
            total_cross += inner_sum + inner_gaps;
            if let Some(d) = block_desired(idxs) {
                target_sum += d;
                target_cnt += 1;
            }
        }
        let target_center = if target_cnt > 0 {
            target_sum / target_cnt as f64
        } else {
            chain_axis.unwrap_or(0.0)
        };
        if rank_idxs.len() == 1 {
            let ni = rank_idxs[0];
            let c = if let Some(axis) = chain_axis
                && (preds_of[ni].len() > 1 || (target_center - axis).abs() <= 24.0)
            {
                axis
            } else {
                target_center
            };
            nodes[ni].cross_center = c;
            chain_axis = Some(c);
        } else if rank_idxs.len() == 2 && !keyed_blocks.is_empty() {
            // Balance 2-branch fork symmetrically by the inner gap around the upstream axis so
            // differently-sized siblings don't pull the downstream merge node off-center.
            let axis = chain_axis.unwrap_or(target_center);
            let mut flat: Vec<usize> = Vec::with_capacity(2);
            for (_, _, _, idxs) in &keyed_blocks {
                flat.extend(idxs.iter().copied());
            }
            if flat.len() == 2 {
                let extra = if keyed_blocks.len() == 2
                    && (keyed_blocks[0].2.is_some() || keyed_blocks[1].2.is_some())
                {
                    group_pad * 1.4
                } else {
                    0.0
                };
                let half_gap = 0.5 * (lane_gap + extra);
                nodes[flat[0]].cross_center = axis - half_gap - 0.5 * cross_span(&nodes[flat[0]]);
                nodes[flat[1]].cross_center = axis + half_gap + 0.5 * cross_span(&nodes[flat[1]]);
            }
        } else {
            let mut cur = target_center - 0.5 * total_cross;
            for (bi, (_, _, bg, idxs)) in keyed_blocks.iter().enumerate() {
                if bi > 0 {
                    let extra_grp = if bg.is_some() || keyed_blocks[bi - 1].2.is_some() {
                        group_pad * 1.4
                    } else {
                        0.0
                    };
                    cur += lane_gap + extra_grp;
                }
                for &ni in idxs {
                    let s = cross_span(&nodes[ni]);
                    nodes[ni].cross_center = cur + 0.5 * s;
                    cur += s + lane_gap;
                }
                cur -= lane_gap;
            }
        }
    }

    // Check horizontal group label width for LTR/RTL.
    let mut rank_dim = vec![0.0_f64; max_rank + 1];
    for nd in &nodes {
        let m = if horizontal { nd.rect.w } else { nd.rect.h };
        rank_dim[nd.rank] = rank_dim[nd.rank].max(m);
    }
    for group in &brief.groups {
        let members: Vec<&NodeLayout> = nodes
            .iter()
            .filter(|nd| nd.group.as_deref() == Some(group.id.as_str()))
            .collect();
        if members.is_empty() {
            continue;
        }
        let needed_w = fonts
            .measure(
                &group.label,
                &probe_b.body_family,
                grp_lbl_sz,
                grp_lbl_w_font,
                0.0,
            )
            .width
            + 32.0;
        if horizontal {
            let r0 = members.iter().map(|m| m.rank).min().unwrap();
            let r1 = members.iter().map(|m| m.rank).max().unwrap();
            let span_w: f64 = (r0..=r1).map(|r| rank_dim[r]).sum::<f64>()
                + ((r1 - r0) as f64) * rank_gap
                + 2.0 * group_pad;
            if span_w < needed_w {
                rank_dim[r1] += needed_w - span_w;
            }
        }
    }

    let min_cross_edge = nodes
        .iter()
        .map(|nd| nd.cross_center - 0.5 * cross_span(nd))
        .fold(f64::INFINITY, f64::min);
    let max_cross_edge = nodes
        .iter()
        .map(|nd| nd.cross_center + 0.5 * cross_span(nd))
        .fold(f64::NEG_INFINITY, f64::max);
    let cross_origin_shift = -min_cross_edge;
    for nd in &mut nodes {
        nd.cross_center += cross_origin_shift;
    }

    let mut rank_gaps = vec![rank_gap; max_rank];
    if !brief.groups.is_empty() {
        for group in &brief.groups {
            let members: Vec<&NodeLayout> = nodes
                .iter()
                .filter(|nd| nd.group.as_deref() == Some(group.id.as_str()))
                .collect();
            if members.is_empty() {
                continue;
            }
            let r_lo = members.iter().map(|m| m.rank).min().unwrap();
            let r_hi = members.iter().map(|m| m.rank).max().unwrap();
            if !horizontal {
                if !reversed && r_lo > 0 {
                    rank_gaps[r_lo - 1] =
                        rank_gaps[r_lo - 1].max(group_pad + group_header_pad + 38.0);
                } else if reversed && r_hi < max_rank {
                    rank_gaps[r_hi] = rank_gaps[r_hi].max(group_pad + group_header_pad + 38.0);
                }
                if !reversed && r_hi < max_rank {
                    rank_gaps[r_hi] = rank_gaps[r_hi].max(group_pad + 26.0);
                } else if reversed && r_lo > 0 {
                    rank_gaps[r_lo - 1] = rank_gaps[r_lo - 1].max(group_pad + 26.0);
                }
            } else {
                if r_lo > 0 {
                    rank_gaps[r_lo - 1] = rank_gaps[r_lo - 1].max(group_pad + 26.0);
                }
                if r_hi < max_rank {
                    rank_gaps[r_hi] = rank_gaps[r_hi].max(group_pad + 26.0);
                }
            }
        }
    }

    let mut rank_start = vec![0.0_f64; max_rank + 1];
    for r in 1..=max_rank {
        rank_start[r] = rank_start[r - 1] + rank_dim[r - 1] + rank_gaps[r - 1];
    }
    let graph_main = rank_start[max_rank] + rank_dim[max_rank];
    let graph_cross = (max_cross_edge - min_cross_edge).max(40.0);
    let (graph_w, graph_h) = if horizontal {
        (graph_main, graph_cross)
    } else {
        (graph_cross, graph_main)
    };

    let pad = style.padding;
    let outer_margin_x = if brief.groups.is_empty() {
        8.0
    } else {
        group_pad
    };
    let outer_margin_y = if brief.groups.is_empty() {
        16.0
    } else {
        group_pad + group_header_pad
    };
    let min_w = graph_w + 2.0 * (pad + outer_margin_x);
    let canvas_w = style.canvas_width.max(min_w);
    let mut title_probe = SvgBuilder::new(canvas_w, 400.0, style, fonts);
    let title_h = title_probe.draw_title_block(
        fonts,
        Rect::new(pad, pad, canvas_w - 2.0 * pad, 400.0),
        &brief.title,
        None,
    ) - pad;
    let min_h = pad + title_h + outer_margin_y + graph_h + outer_margin_y + pad;

    let ox = pad + 0.5 * ((canvas_w - 2.0 * pad) - graph_w).max(0.0);
    let oy = pad + title_h + outer_margin_y;

    for nd in &mut nodes {
        let rm = rank_start[nd.rank];
        let (nw, nh) = (nd.rect.w, nd.rect.h);
        let (x, y) = if horizontal {
            let mx = if reversed {
                graph_main - rm - nw - 0.5 * (rank_dim[nd.rank] - nw)
            } else {
                rm + 0.5 * (rank_dim[nd.rank] - nw)
            };
            let cy = (oy + nd.cross_center).round();
            (ox + mx, cy - 0.5 * nh)
        } else {
            let cx = (ox + nd.cross_center).round();
            let my = if reversed {
                graph_main - rm - nh - 0.5 * (rank_dim[nd.rank] - nh)
            } else {
                rm + 0.5 * (rank_dim[nd.rank] - nh)
            };
            (cx - 0.5 * nw, oy + my)
        };
        nd.rect = Rect::new(x, y, nw, nh);
    }

    // Group edges per (node, side) ordered by opposite coordinate and outer lane nesting.
    let all_boxes: Vec<Rect> = nodes.iter().map(|nd| nd.rect).collect();
    let mid_cross = if horizontal {
        let min_y = all_boxes.iter().map(|r| r.y).fold(f64::INFINITY, f64::min);
        let max_y = all_boxes
            .iter()
            .map(|r| r.bottom())
            .fold(f64::NEG_INFINITY, f64::max);
        0.5 * (min_y + max_y)
    } else {
        let min_x = all_boxes.iter().map(|r| r.x).fold(f64::INFINITY, f64::min);
        let max_x = all_boxes
            .iter()
            .map(|r| r.right())
            .fold(f64::NEG_INFINITY, f64::max);
        0.5 * (min_x + max_x)
    };
    let mut edge_sides: Vec<(Side, Side)> = Vec::with_capacity(brief.edges.len());
    for edge in &brief.edges {
        let u = id_to_idx[edge.from.as_str()];
        let v = id_to_idx[edge.to.as_str()];
        let (ss, ds) = choose_edge_sides_with_ranks(u, v, &nodes, &all_boxes, mid_cross, direction);
        edge_sides.push((ss, ds));
    }

    // Assign a distinct non-negative outer-channel lane offset per outer side so edges with
    // different rank spans (e.g. 0->2 and 0->3) or skip+return pairs never overlap or cross.
    let mut outer_lanes: BTreeMap<Side, Vec<usize>> = BTreeMap::new();
    for (ei, &(ss, ds)) in edge_sides.iter().enumerate() {
        if ss == ds {
            outer_lanes.entry(ss).or_default().push(ei);
        }
    }
    let mut outer_lane_off = vec![0.0_f64; brief.edges.len()];
    for list in outer_lanes.values_mut() {
        list.sort_by(|&a, &b| {
            let ua = id_to_idx[brief.edges[a].from.as_str()];
            let va = id_to_idx[brief.edges[a].to.as_str()];
            let ub = id_to_idx[brief.edges[b].from.as_str()];
            let vb = id_to_idx[brief.edges[b].to.as_str()];
            let span_a = nodes[ua].rank.abs_diff(nodes[va].rank);
            let span_b = nodes[ub].rank.abs_diff(nodes[vb].rank);
            span_a
                .cmp(&span_b)
                .then_with(|| {
                    nodes[ua]
                        .rank
                        .min(nodes[va].rank)
                        .cmp(&nodes[ub].rank.min(nodes[vb].rank))
                })
                .then_with(|| a.cmp(&b))
        });
        for (lane_idx, &ei) in list.iter().enumerate() {
            outer_lane_off[ei] = (lane_idx as f64) * 14.0;
        }
    }

    type SidePorts = BTreeMap<(usize, Side), Vec<(usize, f64, f64)>>;
    let mut side_lists: SidePorts = BTreeMap::new();
    for (ei, edge) in brief.edges.iter().enumerate() {
        let u = id_to_idx[edge.from.as_str()];
        let v = id_to_idx[edge.to.as_str()];
        let (ss, ds) = edge_sides[ei];
        let perp_coord = |side: Side, anchor: Rect, opp: Rect| -> (f64, f64) {
            let raw = match side {
                Side::Left | Side::Right => opp.cy(),
                Side::Top | Side::Bottom => opp.cx(),
            };
            // When nested outer-channel edges head in the same direction on the same outer side,
            // shift the outer-lane edge away from the destination so horizontal/vertical stubs nest cleanly.
            let nested_nudge = if ss == ds {
                let d = match side {
                    Side::Left | Side::Right => opp.cy() - anchor.cy(),
                    Side::Top | Side::Bottom => opp.cx() - anchor.cx(),
                };
                if d < -2.0 {
                    outer_lane_off[ei] * 100.0
                } else if d > 2.0 {
                    -outer_lane_off[ei] * 100.0
                } else {
                    0.0
                }
            } else {
                0.0
            };
            (raw, nested_nudge)
        };
        let (rc_u, nu) = perp_coord(ss, all_boxes[u], all_boxes[v]);
        side_lists.entry((u, ss)).or_default().push((ei, rc_u, nu));
        let (rc_v, nv) = perp_coord(ds, all_boxes[v], all_boxes[u]);
        side_lists.entry((v, ds)).or_default().push((ei, rc_v, nv));
    }
    for list in side_lists.values_mut() {
        list.sort_by(|a, b| {
            // If all entries use outer-lane nudges with same-direction nesting, let nested order lead when far apart, else opp coordinate.
            (a.1 + a.2)
                .partial_cmp(&(b.1 + b.2))
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
    }

    let routing = if style.rough && style.connector_routing == ConnectorRouting::Curved {
        ConnectorRouting::Orthogonal
    } else {
        style.connector_routing
    };
    let pre_bounds = Rect::new(
        pad + 12.0,
        pad + title_h + 18.0,
        (canvas_w - 2.0 * (pad + 12.0)).max(120.0),
        (min_h * 2.0).max(600.0),
    );

    let port_pos = |node_idx: usize, side: Side, ei: usize| -> [f64; 2] {
        let r = all_boxes[node_idx];
        let list = &side_lists[&(node_idx, side)];
        let k = list.len();
        let pos = list.iter().position(|&(x, _, _)| x == ei).unwrap_or(0) as f64;
        let span = match side {
            Side::Left | Side::Right => r.h,
            Side::Top | Side::Bottom => r.w,
        };
        let off = if k <= 1 {
            0.0
        } else {
            let step = ((span - 24.0) / (k - 1) as f64).clamp(14.0, 22.0);
            (pos - 0.5 * (k - 1) as f64) * step
        };
        match side {
            Side::Left => [r.x, (r.cy() + off).clamp(r.y + 8.0, r.bottom() - 8.0)],
            Side::Right => [r.right(), (r.cy() + off).clamp(r.y + 8.0, r.bottom() - 8.0)],
            Side::Top => [(r.cx() + off).clamp(r.x + 8.0, r.right() - 8.0), r.y],
            Side::Bottom => [(r.cx() + off).clamp(r.x + 8.0, r.right() - 8.0), r.bottom()],
        }
    };

    // Group outer container bounds so back-edges hop clear over group borders and headers.
    let pre_group_rects: Vec<Rect> = brief
        .groups
        .iter()
        .filter_map(|group| {
            let members: Vec<&NodeLayout> = nodes
                .iter()
                .filter(|nd| nd.group.as_deref() == Some(group.id.as_str()))
                .collect();
            if members.is_empty() {
                return None;
            }
            let min_x = members
                .iter()
                .map(|m| m.rect.x)
                .fold(f64::INFINITY, f64::min)
                - group_pad;
            let max_x = members
                .iter()
                .map(|m| m.rect.right())
                .fold(f64::NEG_INFINITY, f64::max)
                + group_pad;
            let min_y = members
                .iter()
                .map(|m| m.rect.y)
                .fold(f64::INFINITY, f64::min)
                - group_pad
                - group_header_pad;
            let max_y = members
                .iter()
                .map(|m| m.rect.bottom())
                .fold(f64::NEG_INFINITY, f64::max)
                + group_pad;
            Some(Rect::new(min_x, min_y, max_x - min_x, max_y - min_y))
        })
        .collect();

    let mut routed_edges: Vec<(usize, usize, Vec<[f64; 2]>)> =
        Vec::with_capacity(brief.edges.len());
    let mut min_edge_x = pad;
    let mut max_edge_x = canvas_w - pad;
    let mut min_edge_y = oy;
    let mut max_edge_bottom = min_h - pad;
    for (ei, edge) in brief.edges.iter().enumerate() {
        let u = id_to_idx[edge.from.as_str()];
        let v = id_to_idx[edge.to.as_str()];
        let (ss, ds) = edge_sides[ei];
        let s = port_pos(u, ss, ei);
        let t = port_pos(v, ds, ei);
        let corridor_off = outer_lane_off[ei];
        // Symmetric fanout/merge bend fraction so outer arms turn near parent/child and never cross inner stems.
        let opposite_lr = matches!(
            (ss, ds),
            (Side::Right, Side::Left) | (Side::Left, Side::Right)
        );
        let opposite_tb = matches!(
            (ss, ds),
            (Side::Bottom, Side::Top) | (Side::Top, Side::Bottom)
        );
        let mut parallel_detour = None;
        let same_pair: Vec<usize> = brief
            .edges
            .iter()
            .enumerate()
            .filter(|&(_, e2)| id_to_idx[e2.from.as_str()] == u && id_to_idx[e2.to.as_str()] == v)
            .map(|(j, _)| j)
            .collect();
        if same_pair.len() > 1 {
            let par_idx = same_pair.iter().position(|&x| x == ei).unwrap_or(0);
            if par_idx == 0 && (opposite_lr || opposite_tb) {
                parallel_detour = Some(-38.0);
            }
        }
        let bend_t = if opposite_lr || opposite_tb {
            let out_n = side_lists.get(&(u, ss)).map_or(1, Vec::len);
            let in_n = side_lists.get(&(v, ds)).map_or(1, Vec::len);
            let signed_disp = if opposite_lr {
                t[1] - s[1]
            } else {
                t[0] - s[0]
            };
            let abs_disp = signed_disp.abs();
            if abs_disp <= 4.0 {
                0.5
            } else if out_n >= in_n {
                let peers = &side_lists[&(u, ss)];
                let mut same_dir_disps: Vec<f64> = peers
                    .iter()
                    .filter_map(|&(pei, _, _)| {
                        let pu = id_to_idx[brief.edges[pei].from.as_str()];
                        let pv = id_to_idx[brief.edges[pei].to.as_str()];
                        let (pss, pds) = edge_sides[pei];
                        let ps = port_pos(pu, pss, pei);
                        let pt = port_pos(pv, pds, pei);
                        let d = if opposite_lr {
                            pt[1] - ps[1]
                        } else {
                            pt[0] - ps[0]
                        };
                        ((d > 4.0 && signed_disp > 4.0) || (d < -4.0 && signed_disp < -4.0))
                            .then_some(d.abs())
                    })
                    .collect();
                same_dir_disps.sort_by(|a, b| b.partial_cmp(a).unwrap_or(Ordering::Equal));
                let m = same_dir_disps.len();
                if m <= 1 {
                    0.5
                } else {
                    let k = same_dir_disps
                        .iter()
                        .position(|&d| (d - abs_disp).abs() < 0.5)
                        .unwrap_or(0);
                    0.26 + 0.44 * (k as f64 / (m - 1) as f64)
                }
            } else {
                let peers = &side_lists[&(v, ds)];
                let mut same_dir_disps: Vec<f64> = peers
                    .iter()
                    .filter_map(|&(pei, _, _)| {
                        let pu = id_to_idx[brief.edges[pei].from.as_str()];
                        let pv = id_to_idx[brief.edges[pei].to.as_str()];
                        let (pss, pds) = edge_sides[pei];
                        let ps = port_pos(pu, pss, pei);
                        let pt = port_pos(pv, pds, pei);
                        let d = if opposite_lr {
                            pt[1] - ps[1]
                        } else {
                            pt[0] - ps[0]
                        };
                        ((d > 4.0 && signed_disp > 4.0) || (d < -4.0 && signed_disp < -4.0))
                            .then_some(d.abs())
                    })
                    .collect();
                same_dir_disps.sort_by(|a, b| b.partial_cmp(a).unwrap_or(Ordering::Equal));
                let m = same_dir_disps.len();
                if m <= 1 {
                    0.5
                } else {
                    let k = same_dir_disps
                        .iter()
                        .position(|&d| (d - abs_disp).abs() < 0.5)
                        .unwrap_or(0);
                    0.74 - 0.44 * (k as f64 / (m - 1) as f64)
                }
            }
        } else {
            0.5
        };
        let pts = route_edge(
            u,
            v,
            &all_boxes,
            &pre_group_rects,
            s,
            t,
            ss,
            ds,
            direction,
            routing,
            pre_bounds,
            corridor_off,
            bend_t,
            parallel_detour,
        );
        let (pill_hx, pill_hy) =
            if let Some(lbl) = edge.label.as_deref().filter(|s| !s.trim().is_empty()) {
                let lbl_sz = style.small_size().max(10.5);
                let m = fonts.measure(
                    lbl,
                    &probe_b.body_family,
                    lbl_sz,
                    fonts.snap_weight(&probe_b.body_family, 500),
                    0.0,
                );
                (
                    0.5 * (m.width + 20.0) + 16.0,
                    0.5 * (m.height + 12.0) + 14.0,
                )
            } else {
                (10.0, 10.0)
            };
        for p in &pts {
            min_edge_x = min_edge_x.min(p[0] - pill_hx);
            max_edge_x = max_edge_x.max(p[0] + pill_hx);
            min_edge_y = min_edge_y.min(p[1] - pill_hy);
            max_edge_bottom = max_edge_bottom.max(p[1] + pill_hy);
        }
        routed_edges.push((u, v, pts));
    }
    let shift_x = (pad - min_edge_x).max(0.0);
    let shift_y = ((pad + title_h + outer_margin_y) - min_edge_y).max(0.0);
    let needed_w = canvas_w.max(max_edge_x + shift_x + pad);
    let needed_h = min_h.max(max_edge_bottom + shift_y + pad);
    // A said ratio is kept by adding room beside or below the drawing, never by cutting it.
    let final_w = match style.aspect {
        Aspect::Ratio(w, h) => needed_w.max(needed_h * f64::from(w) / f64::from(h)),
        Aspect::Auto => needed_w,
    };
    let canvas_h = canvas_height_for_aspect(style.aspect, final_w, needed_h).max(needed_h);
    let shift_x = shift_x + (final_w - needed_w) / 2.0;
    let shift_y = shift_y + (canvas_h - needed_h) / 2.0;
    if shift_x > 0.0 || shift_y > 0.0 {
        for nd in &mut nodes {
            nd.rect.x += shift_x;
            nd.rect.y += shift_y;
        }
        for (_, _, pts) in &mut routed_edges {
            for p in pts {
                p[0] += shift_x;
                p[1] += shift_y;
            }
        }
    }
    let canvas_w = final_w;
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

    let mut b = SvgBuilder::new(canvas_w, canvas_h, style, fonts);
    b.push_bg();
    b.draw_title_block(
        fonts,
        Rect::new(pad, pad, canvas_w - 2.0 * pad, canvas_h - 2.0 * pad),
        &brief.title,
        None,
    );

    let bg_ref = style.bg_fill().unwrap_or(style.ground);

    // Draw group containers behind nodes and edges, recording header bounds as obstacles.
    let mut group_header_obstacles: Vec<Rect> = Vec::new();
    for group in &brief.groups {
        let members: Vec<&NodeLayout> = nodes
            .iter()
            .filter(|nd| nd.group.as_deref() == Some(group.id.as_str()))
            .collect();
        if members.is_empty() {
            continue;
        }
        let min_x_base = members
            .iter()
            .map(|m| m.rect.x)
            .fold(f64::INFINITY, f64::min)
            - group_pad;
        let max_x_base = members
            .iter()
            .map(|m| m.rect.right())
            .fold(f64::NEG_INFINITY, f64::max)
            + group_pad;
        let grp_lbl_w_needed = fonts
            .measure(
                &group.label,
                &b.body_family,
                grp_lbl_sz,
                grp_lbl_w_font,
                0.0,
            )
            .width
            + 26.0;
        let (min_x, max_x) = if max_x_base - min_x_base < grp_lbl_w_needed {
            let cx = 0.5 * (min_x_base + max_x_base);
            let mut x0 = cx - 0.5 * grp_lbl_w_needed;
            let mut x1 = cx + 0.5 * grp_lbl_w_needed;
            if x0 < pad {
                x1 += pad - x0;
                x0 = pad;
            }
            if x1 > canvas_w - pad {
                x0 = (x0 - (x1 - (canvas_w - pad))).max(pad);
                x1 = canvas_w - pad;
            }
            (x0, x1)
        } else {
            (min_x_base, max_x_base)
        };
        let min_y = members
            .iter()
            .map(|m| m.rect.y)
            .fold(f64::INFINITY, f64::min)
            - group_pad
            - group_header_pad;
        let max_y = members
            .iter()
            .map(|m| m.rect.bottom())
            .fold(f64::NEG_INFINITY, f64::max)
            + group_pad;
        let grect = Rect::new(min_x, min_y, max_x - min_x, max_y - min_y);
        let gid = svg_id("mark-group", &group.id);
        let mut g_svg = format!(
            r#"<g id="{gid}" data-mark="group.{}">"#,
            xml_escape(&group.id)
        );
        let rx = style.radius.min(0.5 * grect.w.min(grect.h));
        let group_bg_id = b.next_aux_id("cgsg-group-bg");
        match style.container_style {
            ContainerStyle::None => {}
            ContainerStyle::FilledZone => {
                let attrs =
                    b.shape_attrs(Some(style.surface_alt), None, None, 0.0, DashStyle::Solid);
                let _ = write!(
                    g_svg,
                    r#"<rect id="{group_bg_id}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{rx:.2}" ry="{rx:.2}"{attrs}/>"#,
                    grect.x, grect.y, grect.w, grect.h
                );
            }
            ContainerStyle::DashedBoundary => {
                let dash = if style.dash_style == DashStyle::Solid {
                    DashStyle::Dashed
                } else {
                    style.dash_style
                };
                let attrs = b.shape_attrs(
                    Some(style.surface_alt),
                    None,
                    Some(style.border),
                    style.border_width.max(1.2),
                    dash,
                );
                let _ = write!(
                    g_svg,
                    r#"<rect id="{group_bg_id}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{rx:.2}" ry="{rx:.2}"{attrs}/>"#,
                    grect.x, grect.y, grect.w, grect.h
                );
            }
            ContainerStyle::OutlinedBand => {
                let attrs = b.shape_attrs(
                    Some(style.surface_alt),
                    None,
                    Some(style.border),
                    style.border_width.max(1.2),
                    DashStyle::Solid,
                );
                let _ = write!(
                    g_svg,
                    r#"<rect id="{group_bg_id}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{rx:.2}" ry="{rx:.2}"{attrs}/>"#,
                    grect.x, grect.y, grect.w, grect.h
                );
            }
        }
        let lbl_sz = style.small_size().max(11.0);
        let lbl_w = fonts.snap_weight(&b.body_family, 700);
        let lbl_col = b.ensure_text_contrast_tracked(
            "look",
            "ink-muted",
            style.ink_muted,
            style.surface_alt,
            style.contrast_min,
            lbl_sz,
            lbl_w,
            "adjusted diagram group label to meet contrast-min",
        );
        let grp_lbl_y = grect.y + 0.5 * group_header_pad + 0.36 * lbl_sz;
        let _ = write!(
            g_svg,
            r#"<text x="{:.2}" y="{:.2}" text-anchor="start" font-family="{}" font-size="{lbl_sz:.2}" font-weight="{lbl_w}" fill="{}">{}</text>"#,
            grect.x + 14.0,
            grp_lbl_y,
            xml_escape(&b.body_family),
            lbl_col.hex(),
            xml_escape(&group.label)
        );
        g_svg.push_str("</g>");
        b.body.push(g_svg);
        b.add_mark(
            format!("group.{}", group.id),
            grect,
            Some(group.label.clone()),
        );
        let actual_lbl_w = fonts
            .measure(&group.label, &b.body_family, lbl_sz, lbl_w, 0.0)
            .width;
        group_header_obstacles.push(Rect::new(
            grect.x + 8.0,
            grect.y + 4.0,
            actual_lbl_w + 18.0,
            group_header_pad,
        ));
    }

    // Collect obstacles after any shift for edge label placement.
    let mut obstacle_boxes: Vec<Rect> = nodes.iter().map(|nd| nd.rect.expand(4.0)).collect();
    obstacle_boxes.extend(group_header_obstacles);
    let mut placed_edge_labels: Vec<Rect> = Vec::new();
    let mut edge_stroke = b.ensure_contrast_tracked(
        "look",
        "ink-muted",
        style.ink_muted,
        bg_ref,
        style.mark_contrast_min,
        "adjusted diagram edge stroke to meet mark-contrast-min",
    );
    if !brief.groups.is_empty() && style.container_style != ContainerStyle::None {
        let on_grp = ensure_contrast(edge_stroke, style.surface_alt, style.mark_contrast_min);
        if on_grp.hex() != edge_stroke.hex() {
            b.record_adjustment(
                "look",
                "ink-muted",
                style.ink_muted,
                on_grp,
                "adjusted diagram edge stroke to clear mark-contrast-min over group surface-alt",
            );
            edge_stroke = on_grp;
        }
    }
    let edge_w = if style.stroke_width_explicit {
        style.stroke_width
    } else {
        style.stroke_width.max(1.6)
    };

    let mut pair_counts: std::collections::BTreeMap<(usize, usize), usize> =
        std::collections::BTreeMap::new();
    for (u, v, _) in &routed_edges {
        *pair_counts.entry((*u, *v)).or_insert(0) += 1;
    }

    for (ei, (edge, (u, v, pts))) in brief.edges.iter().zip(&routed_edges).enumerate() {
        let d = path_for_points(pts, routing);
        let dash = if edge.dashed {
            DashStyle::Dashed
        } else {
            style.dash_style
        };
        let attrs = b.shape_attrs(None, None, Some(edge_stroke), edge_w, dash);
        let base_mark_id = format!("edge.{}-to-{}", edge.from, edge.to);
        let mark_id = if pair_counts.get(&(*u, *v)).copied().unwrap_or(1) > 1 {
            format!("{base_mark_id}.{ei}")
        } else {
            base_mark_id
        };
        let gid = svg_id("mark-edge", &format!("{}-to-{}-{ei}", edge.from, edge.to));
        let mut g = format!(r#"<g id="{gid}" data-mark="{}">"#, xml_escape(&mark_id));
        let _ = write!(g, r#"<path d="{d}"{attrs}/>"#);

        if pts.len() >= 2 && style.arrowhead != Arrowhead::None {
            let p_prev = pts[pts.len() - 2];
            let p_end = pts[pts.len() - 1];
            let marker = arrowhead_svg(p_prev, p_end, edge_stroke, edge_w, style);
            g.push_str(&marker);
        }

        if let Some(lbl) = edge.label.as_deref().filter(|s| !s.trim().is_empty()) {
            let lbl_sz = style.small_size().max(10.5);
            let safe_bounds = Rect::new(
                pad,
                pad,
                (canvas_w - 2.0 * pad).max(40.0),
                (canvas_h - 2.0 * pad).max(40.0),
            );
            let (mx, my) = best_label_anchor(
                ei,
                pts,
                &routed_edges,
                &obstacle_boxes,
                &placed_edge_labels,
                safe_bounds,
                fonts,
                &b.body_family,
                lbl_sz,
                lbl,
            );
            let (lsvg, lbox) = b.label_svg(
                fonts,
                lbl,
                mx,
                my,
                "middle",
                lbl_sz,
                500,
                style.ink,
                crate::style::LabelBacking::Pill,
            );
            g.push_str(&lsvg);
            placed_edge_labels.push(lbox);
        }
        g.push_str("</g>");
        b.body.push(g);

        let min_x = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let max_x = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        let min_y = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let max_y = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        b.add_mark(
            mark_id,
            Rect::new(
                min_x,
                min_y,
                (max_x - min_x).max(edge_w),
                (max_y - min_y).max(edge_w),
            ),
            edge.label.clone(),
        );
    }

    let min_c = style.mark_contrast_min.max(3.15);
    let has_solid_unhighlighted = style.paint == PaintMode::Solid
        && nodes
            .iter()
            .any(|nd| !nd.highlight && nd.shape != NodeShape::PlainLabel);
    let solid_unhighlighted_fill = if has_solid_unhighlighted {
        let backdrop = if brief.groups.is_empty() || style.container_style == ContainerStyle::None {
            bg_ref
        } else {
            style.surface_alt
        };
        let seed = style.surface_alt.mix(style.border, 0.35);
        let f1 = ensure_contrast(seed, backdrop, min_c);
        let eff = ensure_contrast(f1, bg_ref, min_c);
        b.record_adjustment(
            "look",
            "surface-alt",
            style.surface_alt,
            eff,
            "adjusted unhighlighted solid node fill to meet mark-contrast-min",
        );
        eff
    } else {
        style.surface
    };

    // Draw nodes on top of edge endpoints.
    for nd in &nodes {
        let mark_id = format!("node.{}", nd.id);
        let gid = svg_id("mark-node", &nd.id);
        let solid_unhighlighted = !nd.highlight && style.paint == PaintMode::Solid;
        let node_w = fonts.snap_weight(&b.body_family, 600);
        let mut fill = if nd.highlight {
            style.accent
        } else if solid_unhighlighted {
            solid_unhighlighted_fill
        } else {
            style.surface
        };
        let mut highlight_paired_ink = None;
        if nd.highlight && style.paint != PaintMode::Outline && nd.shape != NodeShape::PlainLabel {
            let (adj_fill, adj_ink) = ensure_filled_text_pair(
                fill,
                style.accent_ink,
                bg_ref,
                style.mark_contrast_min,
                style.contrast_min,
                label_sz,
                node_w,
            );
            // Keep explicit accent fill when it already holds at rasterized coverage; otherwise shade the fill+ink pair.
            let cov_a = crate::render::glyph_coverage_alpha(label_sz, node_w);
            let cov_check =
                ensure_text_contrast(style.accent_ink, fill, style.contrast_min, label_sz, node_w);
            if cgs_colour::contrast(
                cgs_colour::Rgba::new(cov_check.r, cov_check.g, cov_check.b, cov_a),
                fill,
            ) + 0.05
                < style.contrast_min
            {
                b.record_adjustment(
                    "look",
                    "accent",
                    fill,
                    adj_fill,
                    "shaded highlighted node fill so accent-ink stays readable",
                );
                b.record_adjustment(
                    "look",
                    "accent-ink",
                    style.accent_ink,
                    adj_ink,
                    "adjusted highlighted node text to meet contrast-min",
                );
                fill = adj_fill;
                highlight_paired_ink = Some(adj_ink);
            }
        }
        let sh_col = if style.elevation == crate::style::Elevation::HardShadow {
            Some(
                style
                    .parsed_shadow
                    .map_or(style.surface_alt.mix(style.border, 0.45), |ps| {
                        ps.color.over(bg_ref)
                    }),
            )
        } else {
            None
        };
        let node_backdrop = if nd.group.is_some() && style.container_style != ContainerStyle::None {
            style.surface_alt
        } else {
            bg_ref
        };
        let highlight_stands_out = cgs_colour::contrast(fill, bg_ref) + 0.05
            >= style.mark_contrast_min
            && cgs_colour::contrast(fill, node_backdrop) + 0.05 >= style.mark_contrast_min
            && sh_col
                .is_none_or(|sc| cgs_colour::contrast(fill, sc) + 0.05 >= style.mark_contrast_min);
        let highlight_needs_split_outline = nd.highlight && !highlight_stands_out;
        let stroke_col = if highlight_needs_split_outline {
            let candidates = [
                style.ink,
                style.accent_ink,
                ensure_contrast(style.border, node_backdrop, style.mark_contrast_min),
                cgs_colour::Rgba::rgb(26, 20, 16),
                cgs_colour::Rgba::rgb(255, 255, 255),
            ];
            let best = candidates
                .into_iter()
                .max_by(|&a, &b| {
                    let score = |c: cgs_colour::Rgba| {
                        let m_bg = cgs_colour::contrast(c, node_backdrop)
                            .min(cgs_colour::contrast(c, bg_ref))
                            .min(sh_col.map_or(21.0, |sc| cgs_colour::contrast(c, sc)));
                        let m_fill = cgs_colour::contrast(c, fill);
                        m_bg.min(m_fill)
                    };
                    score(a).partial_cmp(&score(b)).unwrap_or(Ordering::Equal)
                })
                .unwrap_or(style.ink);
            ensure_contrast(best, node_backdrop, style.mark_contrast_min)
        } else if nd.highlight {
            ensure_contrast(style.accent, bg_ref, style.mark_contrast_min)
        } else {
            let mut c = ensure_contrast(
                style.border,
                node_backdrop,
                (style.mark_contrast_min + 0.6).max(3.6),
            );
            if let Some(sc) = sh_col {
                c = ensure_contrast(c, sc, style.mark_contrast_min);
            }
            ensure_contrast(c, bg_ref, style.mark_contrast_min)
        };
        let (fill_c, stroke_opt) = match (nd.shape, style.paint) {
            (NodeShape::PlainLabel, _) => (None, None),
            (_, PaintMode::Outline) => (None, Some((stroke_col, style.outline_width(1.5)))),
            (_, PaintMode::Solid) if highlight_needs_split_outline => {
                (Some(fill), Some((stroke_col, style.outline_width(1.5))))
            }
            (_, PaintMode::Solid) => (Some(fill), None),
            _ => (Some(fill), Some((stroke_col, style.outline_width(1.5)))),
        };
        if stroke_opt.is_some() && !nd.highlight {
            b.record_adjustment(
                "look",
                "border",
                style.border,
                stroke_col,
                "adjusted diagram node border to meet mark-contrast-min",
            );
        } else if stroke_opt.is_some() && nd.highlight && !highlight_needs_split_outline {
            b.record_adjustment(
                "look",
                "accent",
                style.accent,
                stroke_col,
                "adjusted highlighted diagram node stroke to meet mark-contrast-min",
            );
        }
        let text_bg = fill_c.unwrap_or(bg_ref);
        let text_col = if let Some(paired) = highlight_paired_ink {
            let _ = text_bg;
            paired
        } else if nd.highlight && fill_c.is_some() {
            b.ensure_text_contrast_tracked(
                "look",
                "accent-ink",
                style.accent_ink,
                text_bg,
                style.contrast_min,
                label_sz,
                node_w,
                "adjusted highlighted node text to meet contrast-min",
            )
        } else {
            b.ensure_text_contrast_tracked(
                "look",
                "ink",
                style.ink,
                text_bg,
                style.contrast_min,
                label_sz,
                node_w,
                "adjusted diagram node label to meet contrast-min",
            )
        };
        let split_outline =
            (!nd.highlight || highlight_needs_split_outline) && stroke_opt.is_some();

        let mut g = format!(r#"<g id="{gid}" data-mark="{}">"#, xml_escape(&mark_id));
        let r = nd.rect;
        // For Rect/Pill OutlinedFill nodes (or highlighted boxes whose fill needs a contrasting
        // outer rim), delegate to draw_elevation_split so boxes retain shadows and geometry while
        // keeping cgsg-surface-* separated from its contrasting outer border stroke.
        match nd.shape {
            NodeShape::Rectangle => {
                let rx = style.radius.min(0.5 * r.w.min(r.h));
                if let Some(fc) = fill_c {
                    if !split_outline {
                        g.push_str(&b.draw_elevation_rect(r, rx, fc, stroke_opt));
                    } else {
                        let surf_id = b.next_aux_id("cgsg-surface");
                        g.push_str(&b.draw_elevation_split(r, rx, fc, stroke_opt, Some(&surf_id)));
                    }
                } else if let Some((sc, sw)) = stroke_opt {
                    let attrs = b.shape_attrs(None, None, Some(sc), sw, style.border_style);
                    let _ = write!(
                        g,
                        r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{rx:.2}" ry="{rx:.2}"{attrs}/>"#,
                        r.x, r.y, r.w, r.h
                    );
                }
            }
            NodeShape::Pill => {
                let rx = 0.5 * r.h;
                if let Some(fc) = fill_c {
                    if !split_outline {
                        g.push_str(&b.draw_elevation_rect(r, rx, fc, stroke_opt));
                    } else {
                        let surf_id = b.next_aux_id("cgsg-surface");
                        g.push_str(&b.draw_elevation_split(r, rx, fc, stroke_opt, Some(&surf_id)));
                    }
                } else if let Some((sc, sw)) = stroke_opt {
                    let attrs = b.shape_attrs(None, None, Some(sc), sw, style.border_style);
                    let _ = write!(
                        g,
                        r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{rx:.2}" ry="{rx:.2}"{attrs}/>"#,
                        r.x, r.y, r.w, r.h
                    );
                }
            }
            NodeShape::Circle => {
                let box_fill = if !split_outline {
                    fill_c
                } else {
                    if let Some(fc) = fill_c {
                        let surf_id = b.next_aux_id("cgsg-surface");
                        let _ = write!(
                            g,
                            r#"<circle id="{surf_id}" cx="{:.2}" cy="{:.2}" r="{:.2}" fill="{}"/>"#,
                            r.cx(),
                            r.cy(),
                            0.5 * r.w.min(r.h),
                            fc.hex()
                        );
                    }
                    None
                };
                let (sc, sw) = stroke_opt.map_or((None, 0.0), |(c, w)| (Some(c), w));
                let attrs = b.shape_attrs(box_fill, None, sc, sw, style.border_style);
                let _ = write!(
                    g,
                    r#"<circle cx="{:.2}" cy="{:.2}" r="{:.2}"{attrs}/>"#,
                    r.cx(),
                    r.cy(),
                    0.5 * r.w.min(r.h)
                );
            }
            NodeShape::Diamond => {
                let box_fill = if !split_outline {
                    fill_c
                } else {
                    if let Some(fc) = fill_c {
                        let surf_id = b.next_aux_id("cgsg-surface");
                        let _ = write!(
                            g,
                            r#"<polygon id="{surf_id}" points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="{}"/>"#,
                            r.cx(),
                            r.y,
                            r.right(),
                            r.cy(),
                            r.cx(),
                            r.bottom(),
                            r.x,
                            r.cy(),
                            fc.hex()
                        );
                    }
                    None
                };
                let (sc, sw) = stroke_opt.map_or((None, 0.0), |(c, w)| (Some(c), w));
                let attrs = b.shape_attrs(box_fill, None, sc, sw, style.border_style);
                let _ = write!(
                    g,
                    r#"<polygon points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2}"{attrs}/>"#,
                    r.cx(),
                    r.y,
                    r.right(),
                    r.cy(),
                    r.cx(),
                    r.bottom(),
                    r.x,
                    r.cy()
                );
            }
            NodeShape::PlainLabel => {}
        }

        let mut ty =
            r.cy() - 0.5 * ((nd.lines.len().saturating_sub(1) as f64) * label_lh) + 0.36 * label_sz;
        for line in &nd.lines {
            let _ = write!(
                g,
                r#"<text x="{:.2}" y="{:.2}" text-anchor="middle" font-family="{}" font-size="{label_sz:.2}" font-weight="{node_w}" fill="{}">{}</text>"#,
                b.snap(r.cx()),
                b.snap(ty),
                xml_escape(&b.body_family),
                text_col.hex(),
                xml_escape(line)
            );
            ty += label_lh;
        }
        g.push_str("</g>");
        b.body.push(g);
        b.add_mark(mark_id, r, Some(nd.label.clone()));
    }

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
    settings.insert(
        "diagramNodes".to_owned(),
        json!(
            nodes
                .iter()
                .map(|nd| json!({
                    "id": nd.id,
                    "x": nd.rect.x,
                    "y": nd.rect.y,
                    "w": nd.rect.w,
                    "h": nd.rect.h
                }))
                .collect::<Vec<_>>()
        ),
    );
    settings.insert(
        "diagramEdges".to_owned(),
        json!(
            routed_edges
                .iter()
                .map(|(u, v, pts)| json!({
                    "from": nodes[*u].id,
                    "to": nodes[*v].id,
                    "points": pts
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

fn choose_edge_sides_with_ranks(
    u: usize,
    v: usize,
    nodes: &[NodeLayout],
    boxes: &[Rect],
    mid_cross: f64,
    direction: FlowDirection,
) -> (Side, Side) {
    let src = boxes[u];
    let dst = boxes[v];
    let src_rank = nodes[u].rank;
    let dst_rank = nodes[v].rank;
    let horizontal = matches!(
        direction,
        FlowDirection::LeftToRight | FlowDirection::RightToLeft
    );
    if dst_rank >= src_rank + 2 || src_rank > dst_rank {
        let (lo_r, hi_r) = if src_rank <= dst_rank {
            (src_rank, dst_rank)
        } else {
            (dst_rank, src_rank)
        };
        let side_blocked = |check_top_or_left: bool| -> bool {
            nodes.iter().enumerate().any(|(k, nd)| {
                if k == u || k == v || nd.rank < lo_r || nd.rank > hi_r {
                    return false;
                }
                let ref_lo = if nd.rank == src_rank {
                    if horizontal { src.y } else { src.x }
                } else if nd.rank == dst_rank {
                    if horizontal { dst.y } else { dst.x }
                } else if horizontal {
                    src.y.min(dst.y)
                } else {
                    src.x.min(dst.x)
                };
                let ref_hi = if nd.rank == src_rank {
                    if horizontal {
                        src.bottom()
                    } else {
                        src.right()
                    }
                } else if nd.rank == dst_rank {
                    if horizontal {
                        dst.bottom()
                    } else {
                        dst.right()
                    }
                } else if horizontal {
                    src.bottom().max(dst.bottom())
                } else {
                    src.right().max(dst.right())
                };
                if check_top_or_left {
                    (if horizontal { boxes[k].y } else { boxes[k].x }) < ref_lo - 1.0
                } else {
                    (if horizontal {
                        boxes[k].bottom()
                    } else {
                        boxes[k].right()
                    }) > ref_hi + 1.0
                }
            })
        };
        let first_blocked = side_blocked(true);
        let second_blocked = side_blocked(false);
        return if dst_rank >= src_rank + 2 {
            // Skip edges prefer outer-side branches cleanly, defaulting to Bottom / Right.
            if horizontal {
                if !first_blocked && (second_blocked || src.cy() < mid_cross - 2.0) {
                    (Side::Top, Side::Top)
                } else {
                    (Side::Bottom, Side::Bottom)
                }
            } else if !first_blocked && (second_blocked || src.cx() < mid_cross - 2.0) {
                (Side::Left, Side::Left)
            } else {
                (Side::Right, Side::Right)
            }
        } else {
            // Return edges default to Top / Left unless blocked or strictly on the opposite outer branch.
            if horizontal {
                let prefer_second = first_blocked && !second_blocked
                    || (!second_blocked
                        && src.cy() > mid_cross + 2.0
                        && dst.cy() >= mid_cross - 2.0);
                if prefer_second {
                    (Side::Bottom, Side::Bottom)
                } else {
                    (Side::Top, Side::Top)
                }
            } else {
                let prefer_second = first_blocked && !second_blocked
                    || (!second_blocked
                        && src.cx() > mid_cross + 2.0
                        && dst.cx() >= mid_cross - 2.0);
                if prefer_second {
                    (Side::Right, Side::Right)
                } else {
                    (Side::Left, Side::Left)
                }
            }
        };
    }
    match direction {
        FlowDirection::LeftToRight => {
            if src.right() <= dst.x + 1.0 {
                (Side::Right, Side::Left)
            } else if dst.right() <= src.x + 1.0 {
                (Side::Top, Side::Top)
            } else if src.bottom() <= dst.y {
                (Side::Bottom, Side::Top)
            } else {
                (Side::Top, Side::Bottom)
            }
        }
        FlowDirection::RightToLeft => {
            if dst.right() <= src.x + 1.0 {
                (Side::Left, Side::Right)
            } else if src.right() <= dst.x + 1.0 {
                (Side::Top, Side::Top)
            } else if src.bottom() <= dst.y {
                (Side::Bottom, Side::Top)
            } else {
                (Side::Top, Side::Bottom)
            }
        }
        FlowDirection::TopToBottom => {
            if src.bottom() <= dst.y + 1.0 {
                (Side::Bottom, Side::Top)
            } else if dst.bottom() <= src.y + 1.0 {
                (Side::Left, Side::Left)
            } else if src.right() <= dst.x {
                (Side::Right, Side::Left)
            } else {
                (Side::Left, Side::Right)
            }
        }
        FlowDirection::BottomToTop => {
            if dst.bottom() <= src.y + 1.0 {
                (Side::Top, Side::Bottom)
            } else if src.bottom() <= dst.y + 1.0 {
                (Side::Left, Side::Left)
            } else if src.right() <= dst.x {
                (Side::Right, Side::Left)
            } else {
                (Side::Left, Side::Right)
            }
        }
    }
}

pub fn segment_intersects_rect(a: [f64; 2], b: [f64; 2], r: Rect) -> bool {
    let min_x = a[0].min(b[0]);
    let max_x = a[0].max(b[0]);
    let min_y = a[1].min(b[1]);
    let max_y = a[1].max(b[1]);
    if max_x <= r.x || min_x >= r.right() || max_y <= r.y || min_y >= r.bottom() {
        return false;
    }
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    for (p, q) in [
        (-dx, a[0] - r.x),
        (dx, r.right() - a[0]),
        (-dy, a[1] - r.y),
        (dy, r.bottom() - a[1]),
    ] {
        if p.abs() < 1e-9 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return false;
                }
                if t > t0 {
                    t0 = t;
                }
            } else {
                if t < t0 {
                    return false;
                }
                if t < t1 {
                    t1 = t;
                }
            }
        }
    }
    t0 < t1 - 1e-6
}

#[allow(clippy::too_many_arguments)]
fn route_edge(
    u: usize,
    v: usize,
    boxes: &[Rect],
    group_boxes: &[Rect],
    s: [f64; 2],
    t: [f64; 2],
    ss: Side,
    ds: Side,
    _direction: FlowDirection,
    routing: ConnectorRouting,
    bounds: Rect,
    corridor_off: f64,
    bend_t: f64,
    parallel_detour: Option<f64>,
) -> Vec<[f64; 2]> {
    let src = boxes[u];
    let dst = boxes[v];
    let obstacles: Vec<Rect> = boxes
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != u && i != v)
        .map(|(_, r)| r.expand(6.0))
        .collect();

    let path_clear = |pts: &[[f64; 2]]| {
        pts.windows(2).all(|w| {
            !obstacles
                .iter()
                .any(|ob| segment_intersects_rect(w[0], w[1], *ob))
        })
    };

    if matches!(
        routing,
        ConnectorRouting::Straight | ConnectorRouting::Curved
    ) {
        let direct = vec![s, t];
        if path_clear(&direct) {
            return direct;
        }
    }

    // Opposite-side aligned connection: emit clean straight segment unless parallel sibling needs detour clearance.
    let opposite_lr = matches!(
        (ss, ds),
        (Side::Right, Side::Left) | (Side::Left, Side::Right)
    );
    let opposite_tb = matches!(
        (ss, ds),
        (Side::Bottom, Side::Top) | (Side::Top, Side::Bottom)
    );
    if let Some(d_perp) = parallel_detour {
        if opposite_lr {
            let x1 = s[0] + (t[0] - s[0]) * 0.18;
            let x2 = s[0] + (t[0] - s[0]) * 0.82;
            let by = s[1] + d_perp;
            let cand = vec![s, [x1, s[1]], [x1, by], [x2, by], [x2, t[1]], t];
            if path_clear(&cand) {
                return cand;
            }
        } else if opposite_tb {
            let y1 = s[1] + (t[1] - s[1]) * 0.16;
            let y2 = s[1] + (t[1] - s[1]) * 0.84;
            let bx = s[0] + d_perp;
            let cand = vec![s, [s[0], y1], [bx, y1], [bx, y2], [t[0], y2], t];
            if path_clear(&cand) {
                return cand;
            }
        }
    }
    if opposite_lr && (s[1] - t[1]).abs() <= 4.0 && path_clear(&[s, [t[0], s[1]]]) {
        return vec![s, [t[0], s[1]]];
    }
    if opposite_tb && (s[0] - t[0]).abs() <= 4.0 && path_clear(&[s, [s[0], t[1]]]) {
        return vec![s, [s[0], t[1]]];
    }

    // Standard 3-segment elbow ordered by fanout/merge bend_t, or outer channel for skip/return edges.
    let elbow = if opposite_lr {
        let mx = s[0] + (t[0] - s[0]) * bend_t;
        vec![s, [mx, s[1]], [mx, t[1]], t]
    } else if opposite_tb {
        let my = s[1] + (t[1] - s[1]) * bend_t;
        vec![s, [s[0], my], [t[0], my], t]
    } else if ss == Side::Top && ds == Side::Top {
        let top_y = boxes
            .iter()
            .chain(group_boxes.iter())
            .map(|r| r.y)
            .fold(f64::INFINITY, f64::min)
            .min(s[1])
            .min(t[1])
            - 32.0
            - corridor_off.abs();
        vec![s, [s[0], top_y], [t[0], top_y], t]
    } else if ss == Side::Bottom && ds == Side::Bottom {
        let bot_y = boxes
            .iter()
            .chain(group_boxes.iter())
            .map(|r| r.bottom())
            .fold(f64::NEG_INFINITY, f64::max)
            .max(s[1])
            .max(t[1])
            + 32.0
            + corridor_off.abs();
        vec![s, [s[0], bot_y], [t[0], bot_y], t]
    } else if ss == Side::Right && ds == Side::Right {
        let right_x = boxes
            .iter()
            .chain(group_boxes.iter())
            .map(|r| r.right())
            .fold(f64::NEG_INFINITY, f64::max)
            .max(s[0])
            .max(t[0])
            + 32.0
            + corridor_off.abs();
        vec![s, [right_x, s[1]], [right_x, t[1]], t]
    } else if ss == Side::Left && ds == Side::Left {
        let left_x = boxes
            .iter()
            .chain(group_boxes.iter())
            .map(|r| r.x)
            .fold(f64::INFINITY, f64::min)
            .min(s[0])
            .min(t[0])
            - 32.0
            - corridor_off.abs();
        vec![s, [left_x, s[1]], [left_x, t[1]], t]
    } else {
        vec![s, [t[0], s[1]], t]
    };
    if path_clear(&elbow) {
        return elbow;
    }

    // Corridor grid shortest orthogonal path around all obstacles.
    let stub = 14.0;
    let s_out = stub_point(s, src, stub);
    let t_out = stub_point(t, dst, stub);

    let mut xs: Vec<f64> = vec![
        s_out[0],
        t_out[0],
        (boxes.iter().map(|r| r.x).fold(f64::INFINITY, f64::min) - 18.0).max(bounds.x + 6.0),
        (boxes
            .iter()
            .map(|r| r.right())
            .fold(f64::NEG_INFINITY, f64::max)
            + 18.0)
            .min(bounds.right() - 6.0),
    ];
    let mut ys: Vec<f64> = vec![
        s_out[1],
        t_out[1],
        (boxes.iter().map(|r| r.y).fold(f64::INFINITY, f64::min) - 18.0).max(bounds.y + 6.0),
        (boxes
            .iter()
            .map(|r| r.bottom())
            .fold(f64::NEG_INFINITY, f64::max)
            + 18.0)
            .min(bounds.bottom() - 6.0),
    ];

    let mut sorted_x: Vec<f64> = boxes.iter().flat_map(|r| [r.x, r.right()]).collect();
    sorted_x.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    for w in sorted_x.windows(2) {
        if w[1] - w[0] > 10.0 {
            xs.push(0.5 * (w[0] + w[1]));
        }
    }
    let mut sorted_y: Vec<f64> = boxes.iter().flat_map(|r| [r.y, r.bottom()]).collect();
    sorted_y.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    for w in sorted_y.windows(2) {
        if w[1] - w[0] > 10.0 {
            ys.push(0.5 * (w[0] + w[1]));
        }
    }
    dedup_coords(&mut xs);
    dedup_coords(&mut ys);

    let all_obs: Vec<Rect> = boxes
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != u && i != v)
        .map(|(_, r)| r.expand(5.0))
        .collect();

    if let Some(mid_pts) = grid_dijkstra(&xs, &ys, s_out, t_out, &all_obs) {
        let mut full = Vec::with_capacity(mid_pts.len() + 2);
        full.push(s);
        full.extend(mid_pts);
        full.push(t);
        simplify_collinear(&mut full);
        return full;
    }

    elbow
}

fn stub_point(anchor: [f64; 2], box_rect: Rect, dist: f64) -> [f64; 2] {
    if (anchor[0] - box_rect.x).abs() < 1.0 {
        [anchor[0] - dist, anchor[1]]
    } else if (anchor[0] - box_rect.right()).abs() < 1.0 {
        [anchor[0] + dist, anchor[1]]
    } else if (anchor[1] - box_rect.y).abs() < 1.0 {
        [anchor[0], anchor[1] - dist]
    } else {
        [anchor[0], anchor[1] + dist]
    }
}

fn dedup_coords(vals: &mut Vec<f64>) {
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let mut out = Vec::with_capacity(vals.len());
    for &v in vals.iter() {
        if out.last().is_none_or(|&prev: &f64| (v - prev).abs() > 2.0) {
            out.push(v);
        }
    }
    *vals = out;
}

#[derive(Clone, Copy, PartialEq)]
struct GridState {
    cost: f64,
    idx: usize,
}

impl Eq for GridState {}

impl Ord for GridState {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .partial_cmp(&self.cost)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.idx.cmp(&other.idx))
    }
}

impl PartialOrd for GridState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn grid_dijkstra(
    xs: &[f64],
    ys: &[f64],
    start: [f64; 2],
    goal: [f64; 2],
    obstacles: &[Rect],
) -> Option<Vec<[f64; 2]>> {
    let nx = xs.len();
    let ny = ys.len();
    if nx == 0 || ny == 0 {
        return None;
    }
    let nearest = |coords: &[f64], v: f64| {
        coords
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                (*a - v)
                    .abs()
                    .partial_cmp(&(*b - v).abs())
                    .unwrap_or(Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(0)
    };
    let sx = nearest(xs, start[0]);
    let sy = nearest(ys, start[1]);
    let gx = nearest(xs, goal[0]);
    let gy = nearest(ys, goal[1]);

    let total = nx * ny;
    let mut dist = vec![f64::INFINITY; total];
    let mut prev = vec![usize::MAX; total];
    let mut pq = BinaryHeap::new();

    let start_idx = sy * nx + sx;
    let goal_idx = gy * nx + gx;
    dist[start_idx] = 0.0;
    pq.push(GridState {
        cost: 0.0,
        idx: start_idx,
    });

    while let Some(GridState { cost, idx }) = pq.pop() {
        if idx == goal_idx {
            let mut path = Vec::new();
            let mut cur = idx;
            while cur != usize::MAX {
                let x = xs[cur % nx];
                let y = ys[cur / nx];
                path.push([x, y]);
                if cur == start_idx {
                    break;
                }
                cur = prev[cur];
            }
            path.reverse();
            return Some(path);
        }
        if cost > dist[idx] + 1e-6 {
            continue;
        }
        let cx = idx % nx;
        let cy = idx / nx;
        let p = [xs[cx], ys[cy]];
        let neighbors = [
            cx.checked_sub(1).map(|nx_i| (nx_i, cy)),
            (cx + 1 < nx).then_some((cx + 1, cy)),
            cy.checked_sub(1).map(|ny_i| (cx, ny_i)),
            (cy + 1 < ny).then_some((cx, cy + 1)),
        ];
        for (nx_i, ny_i) in neighbors.into_iter().flatten() {
            let q = [xs[nx_i], ys[ny_i]];
            if obstacles
                .iter()
                .any(|ob| segment_intersects_rect(p, q, *ob))
            {
                continue;
            }
            let step = (q[0] - p[0]).abs() + (q[1] - p[1]).abs();
            let nidx = ny_i * nx + nx_i;
            let ncost = cost + step;
            if ncost + 1e-6 < dist[nidx] {
                dist[nidx] = ncost;
                prev[nidx] = idx;
                pq.push(GridState {
                    cost: ncost,
                    idx: nidx,
                });
            }
        }
    }
    None
}

fn simplify_collinear(pts: &mut Vec<[f64; 2]>) {
    let mut i = 1;
    while i + 1 < pts.len() {
        let a = pts[i - 1];
        let b = pts[i];
        let c = pts[i + 1];
        let same_x = (a[0] - b[0]).abs() < 0.5 && (b[0] - c[0]).abs() < 0.5;
        let same_y = (a[1] - b[1]).abs() < 0.5 && (b[1] - c[1]).abs() < 0.5;
        if same_x || same_y {
            pts.remove(i);
        } else {
            i += 1;
        }
    }
}

fn path_for_points(pts: &[[f64; 2]], routing: ConnectorRouting) -> String {
    if pts.is_empty() {
        return String::new();
    }
    let mut d = format!("M {:.2} {:.2}", pts[0][0], pts[0][1]);
    if pts.len() == 2
        || routing == ConnectorRouting::Straight
        || routing == ConnectorRouting::Orthogonal
    {
        for p in &pts[1..] {
            let _ = write!(d, " L {:.2} {:.2}", p[0], p[1]);
        }
        return d;
    }
    if routing == ConnectorRouting::Curved && pts.len() == 4 {
        let [_, p1, p2, p3] = [pts[0], pts[1], pts[2], pts[3]];
        let _ = write!(
            d,
            " C {:.2} {:.2}, {:.2} {:.2}, {:.2} {:.2}",
            p1[0], p1[1], p2[0], p2[1], p3[0], p3[1]
        );
        return d;
    }
    // StepRounded / smooth corners: round each interior vertex within half segment length.
    for i in 1..pts.len() - 1 {
        let prev = pts[i - 1];
        let curr = pts[i];
        let next = pts[i + 1];
        let d1 = (curr[0] - prev[0]).hypot(curr[1] - prev[1]);
        let d2 = (next[0] - curr[0]).hypot(next[1] - curr[1]);
        let r = 8.0_f64.min(d1 * 0.4).min(d2 * 0.4);
        if r < 1.0 {
            let _ = write!(d, " L {:.2} {:.2}", curr[0], curr[1]);
            continue;
        }
        let in_pt = [
            curr[0] - (curr[0] - prev[0]) / d1 * r,
            curr[1] - (curr[1] - prev[1]) / d1 * r,
        ];
        let out_pt = [
            curr[0] + (next[0] - curr[0]) / d2 * r,
            curr[1] + (next[1] - curr[1]) / d2 * r,
        ];
        let _ = write!(
            d,
            " L {:.2} {:.2} Q {:.2} {:.2} {:.2} {:.2}",
            in_pt[0], in_pt[1], curr[0], curr[1], out_pt[0], out_pt[1]
        );
    }
    let last = pts[pts.len() - 1];
    let _ = write!(d, " L {:.2} {:.2}", last[0], last[1]);
    d
}

fn arrowhead_svg(
    prev: [f64; 2],
    end: [f64; 2],
    color: Rgba,
    stroke_w: f64,
    style: &ResolvedStyle,
) -> String {
    let dx = end[0] - prev[0];
    let dy = end[1] - prev[1];
    let len = dx.hypot(dy).max(1.0);
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;
    let size = (stroke_w * 4.2).max(9.0);
    let w = size * 0.55;
    let bx = end[0] - ux * size;
    let by = end[1] - uy * size;
    let p1 = [bx + px * w, by + py * w];
    let p2 = [bx - px * w, by - py * w];
    // An open head is a line, with the ends and corners that are said of lines.
    let (cap, join) = (style.line_cap.svg(), style.line_join.svg());
    match style.arrowhead {
        Arrowhead::SolidTriangle => format!(
            r#"<polygon points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="{}"/>"#,
            end[0],
            end[1],
            p1[0],
            p1[1],
            p2[0],
            p2[1],
            color.hex()
        ),
        Arrowhead::OpenChevron => format!(
            r#"<path d="M {:.2} {:.2} L {:.2} {:.2} L {:.2} {:.2}" fill="none" stroke="{}" stroke-width="{stroke_w:.2}" stroke-linecap="{cap}" stroke-linejoin="{join}"/>"#,
            p1[0],
            p1[1],
            end[0],
            end[1],
            p2[0],
            p2[1],
            color.hex()
        ),
        Arrowhead::Dot => format!(
            r#"<circle cx="{:.2}" cy="{:.2}" r="{:.2}" fill="{}"/>"#,
            end[0] - ux * 3.5,
            end[1] - uy * 3.5,
            (stroke_w * 1.8).max(4.0),
            color.hex()
        ),
        Arrowhead::Diamond => {
            let mx = end[0] - ux * size * 0.55;
            let my = end[1] - uy * size * 0.55;
            let tail = [end[0] - ux * size * 1.1, end[1] - uy * size * 1.1];
            format!(
                r#"<polygon points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="{}"/>"#,
                end[0],
                end[1],
                mx + px * w,
                my + py * w,
                tail[0],
                tail[1],
                mx - px * w,
                my - py * w,
                color.hex()
            )
        }
        Arrowhead::None => String::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn best_label_anchor(
    edge_idx: usize,
    pts: &[[f64; 2]],
    all_edges: &[(usize, usize, Vec<[f64; 2]>)],
    boxes: &[Rect],
    placed: &[Rect],
    bounds: Rect,
    fonts: &FontSet,
    family: &str,
    sz: f64,
    lbl: &str,
) -> (f64, f64) {
    let m = fonts.measure(lbl, family, sz, fonts.snap_weight(family, 500), 0.0);
    let bw = m.width + 16.0;
    let bh = m.height + 10.0;
    let mut segs: Vec<([f64; 2], [f64; 2], f64)> = pts
        .windows(2)
        .map(|w| (w[0], w[1], (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])))
        .collect();
    if segs.is_empty() {
        return (pts[0][0], pts[0][1]);
    }
    segs.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(Ordering::Equal));
    let inside_bounds = |r: Rect| {
        r.x >= bounds.x - 0.5
            && r.right() <= bounds.right() + 0.5
            && r.y >= bounds.y - 0.5
            && r.bottom() <= bounds.bottom() + 0.5
    };
    let corners: Vec<[f64; 2]> = all_edges
        .iter()
        .flat_map(|(_, _, epts)| {
            if epts.len() >= 3 {
                epts[1..epts.len() - 1].to_vec()
            } else {
                Vec::new()
            }
        })
        .collect();
    let is_clear = |cand: Rect| {
        let padded_foreign = cand.expand(4.0);
        inside_bounds(cand)
            && !boxes.iter().any(|b| b.intersects(cand.expand(2.0)))
            && !placed.iter().any(|p| p.intersects(padded_foreign))
            && !all_edges
                .iter()
                .enumerate()
                .filter(|&(oi, _)| oi != edge_idx)
                .any(|(_, (_, _, o_pts))| {
                    o_pts
                        .windows(2)
                        .any(|w| segment_intersects_rect(w[0], w[1], padded_foreign))
                })
            && !corners
                .iter()
                .any(|c| Rect::new(c[0] - 4.0, c[1] - 4.0, 8.0, 8.0).intersects(cand))
    };
    for &(s0, s1, _len) in &segs {
        let lerp =
            |t: f64| -> [f64; 2] { [s0[0] + (s1[0] - s0[0]) * t, s0[1] + (s1[1] - s0[1]) * t] };
        let is_mostly_vertical = (s1[1] - s0[1]).abs() > (s1[0] - s0[0]).abs();
        let offsets: &[(f64, f64)] = if is_mostly_vertical {
            &[
                (0.0, 0.0),
                (-26.0, 0.0),
                (26.0, 0.0),
                (-44.0, 0.0),
                (44.0, 0.0),
                (0.0, -18.0),
                (0.0, 18.0),
                (0.0, -34.0),
                (0.0, 34.0),
            ]
        } else {
            &[
                (0.0, 0.0),
                (0.0, -18.0),
                (0.0, 18.0),
                (0.0, -36.0),
                (0.0, 36.0),
                (-26.0, 0.0),
                (26.0, 0.0),
            ]
        };
        for t in [0.5, 0.35, 0.65, 0.25, 0.75] {
            let base = lerp(t);
            for &(dx, dy) in offsets {
                let cx = base[0] + dx;
                let cy = base[1] + dy;
                let cand = Rect::new(cx - 0.5 * bw, cy - 0.5 * bh, bw, bh);
                if is_clear(cand) {
                    return (cx, cy);
                }
            }
        }
    }
    let min_cx = bounds.x + 0.5 * bw;
    let max_cx = (bounds.right() - 0.5 * bw).max(min_cx);
    let min_cy = bounds.y + 0.5 * bh;
    let max_cy = (bounds.bottom() - 0.5 * bh).max(min_cy);
    let s0 = segs[0].0;
    let s1 = segs[0].1;
    let mid = [0.5 * (s0[0] + s1[0]), 0.5 * (s0[1] + s1[1])];
    (mid[0].clamp(min_cx, max_cx), mid[1].clamp(min_cy, max_cy))
}

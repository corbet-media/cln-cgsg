//! Brief types, JSON Schemas, and all-faults-at-once validation for the five `cgsg` kinds.

use std::collections::BTreeSet;

pub use cgs::rights::OwnRights as BriefRights;
use cgs::{Refusal, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub const KIND_CHART: &str = "graphic.chart";
pub const KIND_DIAGRAM: &str = "graphic.diagram";
pub const KIND_ICON: &str = "graphic.icon";
pub const KIND_CARD: &str = "graphic.card";
pub const KIND_MARKUP: &str = "graphic.markup";

/// Chart family supported by `graphic.chart`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ChartKind {
    Bar,
    Line,
    Area,
    Scatter,
}

/// Bar orientation: `auto` flips to `horizontal` when category names do not fit on one row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BarOrientation {
    Auto,
    Vertical,
    Horizontal,
}

/// What the axis of the values shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ValueAxis {
    /// Numbers, with the ticks and grid lines the description asks for.
    Numbers,
    /// No numbers, and so no ticks or grid lines either: each bar carries its own value.
    Bare,
}

/// X-axis value: either a category/time label or a numeric coordinate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ChartX {
    Number(f64),
    Label(String),
}

/// One data point inside a chart series.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("required" = ["x", "y"]))]
pub struct ChartPoint {
    pub x: ChartX,
    /// The value. `null` says that there is none: the category of a bar chart keeps its place and its name, and nothing stands over it.
    // Without `with`, serde would read a point that says nothing about `y` like one that says `null`.
    #[serde(deserialize_with = "value_or_null")]
    pub y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

fn value_or_null<'de, D>(from: D) -> std::result::Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::deserialize(from)
}

/// One named series in a chart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChartSeries {
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub name: String,
    #[serde(default)]
    pub highlight: bool,
    #[schemars(length(min = 1))]
    pub points: Vec<ChartPoint>,
}

/// Callout annotation anchored to a chart data point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChartAnnotation {
    pub x: ChartX,
    pub y: f64,
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub text: String,
}

/// Brief for `graphic.chart`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChartBrief {
    pub chart: ChartKind,
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// What the reader should take away from the chart.
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub takeaway: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[schemars(length(min = 1))]
    pub series: Vec<ChartSeries>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlight_x: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<ChartAnnotation>,
    /// Orientation for bar charts (`auto` flips to `horizontal` when names do not fit in one row).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<BarOrientation>,
    /// True when category order is meaningful (time, steps, sizes) and horizontal bars must not sort biggest-first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ordered: Option<bool>,
    /// `bare` leaves the numbers and grid lines of the value axis out of a bar chart, since each bar carries its own value (`numbers` otherwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_axis: Option<ValueAxis>,
    pub rights: BriefRights,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    /// Optional narrowest viewing width in CSS px where all text must stay readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 120, max = 4096))]
    pub narrowest_width: Option<u32>,
}

impl ChartBrief {
    pub fn from_map(map: &Map<String, Value>) -> Result<Self> {
        let mut pre_faults = Vec::new();
        if let Some(raw_chart) = map.get("chart").and_then(Value::as_str)
            && !matches!(raw_chart, "bar" | "line" | "area" | "scatter")
        {
            pre_faults.push(format!(
                "chart {raw_chart:?} is not supported by graphic.chart; write bar, line, area, or scatter"
            ));
        }
        if let Some(raw_ori) = map.get("orientation").and_then(Value::as_str)
            && !matches!(raw_ori, "auto" | "vertical" | "horizontal")
        {
            pre_faults.push(format!(
                "orientation {raw_ori:?} is not supported; write auto, vertical, or horizontal"
            ));
        }
        if let Some(raw_axis) = map.get("valueAxis").and_then(Value::as_str)
            && !matches!(raw_axis, "numbers" | "bare")
        {
            pre_faults.push(format!(
                "valueAxis {raw_axis:?} is not supported; write numbers or bare"
            ));
        }
        check_unknown_keys(
            map,
            &[
                "chart",
                "title",
                "subtitle",
                "takeaway",
                "source",
                "xLabel",
                "yLabel",
                "unit",
                "series",
                "highlightX",
                "annotations",
                "orientation",
                "ordered",
                "valueAxis",
                "rights",
                "alt",
                "narrowestWidth",
            ],
            "graphic.chart takes data and takeaway, not pixel geometry",
            &mut pre_faults,
        );
        let brief: ChartBrief = deserialize_with_raw_faults(
            map,
            pre_faults,
            collect_chart_raw_faults,
            |b: &ChartBrief, extra| b.check_with_extra(extra),
        )?;
        Ok(brief)
    }

    pub fn check(&self) -> Result<()> {
        self.check_with_extra(Vec::new())
    }

    /// Every value there is, series by series and point by point.
    pub fn values(&self) -> impl Iterator<Item = f64> + '_ {
        self.series
            .iter()
            .flat_map(|series| series.points.iter().filter_map(|point| point.y))
    }

    /// Whether the value axis goes without numbers and grid lines.
    pub fn bare_value_axis(&self) -> bool {
        self.value_axis == Some(ValueAxis::Bare)
    }

    fn check_with_extra(&self, mut faults: Vec<String>) -> Result<()> {
        if self.title.trim().is_empty() {
            faults.push("title: must not be blank".to_owned());
        }
        if self.takeaway.trim().is_empty() {
            faults.push("takeaway: state what the reader is to see".to_owned());
        }
        if self.chart != ChartKind::Bar && self.orientation == Some(BarOrientation::Horizontal) {
            faults.push(
                "orientation \"horizontal\" applies only to bar charts; omit it or use chart \"bar\""
                    .to_owned(),
            );
        }
        // A line or an area writes no value at its points, so nothing would be left to read.
        if self.chart != ChartKind::Bar && self.bare_value_axis() {
            faults.push(
                "valueAxis \"bare\" applies only to bar charts; omit it or use chart \"bar\""
                    .to_owned(),
            );
        }
        if self.series.is_empty() {
            faults.push("series: provide at least one data series".to_owned());
        }
        let mut series_names = BTreeSet::new();
        for (si, s) in self.series.iter().enumerate() {
            if s.name.trim().is_empty() {
                faults.push(format!("series[{si}].name: must not be blank"));
            } else if !series_names.insert(s.name.as_str()) {
                faults.push(format!(
                    "series[{si}].name {:?}: duplicate series name",
                    s.name
                ));
            }
            if s.points.is_empty() {
                faults.push(format!("series[{si}].points: provide at least one point"));
            }
            let mut seen_cats = BTreeSet::new();
            for (pi, p) in s.points.iter().enumerate() {
                match p.y {
                    Some(y) if y.is_finite() => {}
                    Some(_) => faults.push(format!(
                        "series[{si}].points[{pi}].y: must be a finite number"
                    )),
                    // A line would run on to the next point and hide that one is missing.
                    None if self.chart != ChartKind::Bar => faults.push(format!(
                        "series[{si}].points[{pi}].y: only a bar chart can show that a value is missing; leave the point out"
                    )),
                    None if p.label.is_some() => faults.push(format!(
                        "series[{si}].points[{pi}].label: there is no value to write it at"
                    )),
                    None => {}
                }
                match &p.x {
                    ChartX::Number(n) => {
                        if !n.is_finite() {
                            faults.push(format!(
                                "series[{si}].points[{pi}].x: must be a finite number"
                            ));
                        } else if self.chart == ChartKind::Bar {
                            let key = format!("num:{}", n.to_bits());
                            if !seen_cats.insert(key) {
                                faults.push(format!(
                                    "series[{si}].points[{pi}].x ({n}): duplicate category in bar series"
                                ));
                            }
                        }
                    }
                    ChartX::Label(lbl) => {
                        if self.chart == ChartKind::Scatter {
                            faults.push(format!(
                                "series[{si}].points[{pi}].x {lbl:?}: scatter requires numeric x values; use chart \"bar\" or \"line\" for category labels"
                            ));
                        }
                        if lbl.trim().is_empty() {
                            faults.push(format!(
                                "series[{si}].points[{pi}].x: category label must not be blank"
                            ));
                        } else if self.chart == ChartKind::Bar
                            && !seen_cats.insert(format!("lbl:{lbl}"))
                        {
                            faults.push(format!(
                                "series[{si}].points[{pi}].x {lbl:?}: duplicate category in bar series"
                            ));
                        }
                    }
                }
            }
        }
        if !self.series.is_empty() && self.values().next().is_none() {
            faults.push("series: every value is missing, so there is nothing to draw".to_owned());
        }
        for (ai, ann) in self.annotations.iter().enumerate() {
            if !ann.y.is_finite() {
                faults.push(format!("annotations[{ai}].y: must be finite"));
            }
            if ann.text.trim().is_empty() {
                faults.push(format!("annotations[{ai}].text: must not be blank"));
            }
        }
        self.rights.collect_faults(&mut faults);
        check_narrowest_width_val(self.narrowest_width, &mut faults);
        cgs::raw::refuse_faults(faults)
    }
}

/// Flow direction for `graphic.diagram`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FlowDirection {
    LeftToRight,
    TopToBottom,
    RightToLeft,
    BottomToTop,
}

/// Node shape in `graphic.diagram`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DiagramNodeShape {
    Rectangle,
    Pill,
    Circle,
    Diamond,
    PlainLabel,
}

/// Named group container in `graphic.diagram`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiagramGroup {
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub id: String,
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub label: String,
}

/// Node box in `graphic.diagram`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiagramNode {
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub id: String,
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<DiagramNodeShape>,
    #[serde(default)]
    pub highlight: bool,
}

/// Directed edge between two diagram nodes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiagramEdge {
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub from: String,
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default)]
    pub dashed: bool,
}

/// Brief for `graphic.diagram`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiagramBrief {
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<FlowDirection>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<DiagramGroup>,
    #[schemars(length(min = 1))]
    pub nodes: Vec<DiagramNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<DiagramEdge>,
    pub rights: BriefRights,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "narrowestWidth"
    )]
    #[schemars(range(min = 120, max = 4096))]
    pub narrowest_width: Option<u32>,
}

impl DiagramBrief {
    pub fn from_map(map: &Map<String, Value>) -> Result<Self> {
        let mut pre_faults = Vec::new();
        check_unknown_keys(
            map,
            &[
                "title",
                "direction",
                "groups",
                "nodes",
                "edges",
                "rights",
                "alt",
                "narrowestWidth",
            ],
            "graphic.diagram lays out boxes automatically; remove pixel positions",
            &mut pre_faults,
        );
        if let Some(nodes) = map.get("nodes").and_then(Value::as_array) {
            for (ni, n) in nodes.iter().enumerate() {
                if let Some(obj) = n.as_object() {
                    check_unknown_keys(
                        obj,
                        &["id", "label", "group", "shape", "highlight"],
                        &format!("nodes[{ni}]: diagram layout chooses positions automatically"),
                        &mut pre_faults,
                    );
                }
            }
        }
        if let Some(edges) = map.get("edges").and_then(Value::as_array) {
            for (ei, e) in edges.iter().enumerate() {
                if let Some(obj) = e.as_object() {
                    check_unknown_keys(
                        obj,
                        &["from", "to", "label", "dashed"],
                        &format!("edges[{ei}]: diagram edges use from, to, label, dashed"),
                        &mut pre_faults,
                    );
                }
            }
        }
        deserialize_with_raw_faults(
            map,
            pre_faults,
            collect_diagram_raw_faults,
            |b: &DiagramBrief, extra| b.check_with_extra(extra),
        )
    }

    pub fn check(&self) -> Result<()> {
        self.check_with_extra(Vec::new())
    }

    fn check_with_extra(&self, mut faults: Vec<String>) -> Result<()> {
        if self.title.trim().is_empty() {
            faults.push("title: must not be blank".to_owned());
        }
        let mut group_ids = BTreeSet::new();
        for (gi, g) in self.groups.iter().enumerate() {
            if g.id.trim().is_empty() {
                faults.push(format!("groups[{gi}].id: must not be blank"));
            } else if !group_ids.insert(g.id.as_str()) {
                faults.push(format!("groups[{gi}].id {:?}: duplicate group id", g.id));
            }
            if g.label.trim().is_empty() {
                faults.push(format!("groups[{gi}].label: must not be blank"));
            }
        }
        if self.nodes.is_empty() {
            faults.push("nodes: provide at least one node".to_owned());
        }
        let mut node_ids = BTreeSet::new();
        for (ni, n) in self.nodes.iter().enumerate() {
            if n.id.trim().is_empty() {
                faults.push(format!("nodes[{ni}].id: must not be blank"));
            } else if !node_ids.insert(n.id.as_str()) {
                faults.push(format!("nodes[{ni}].id {:?}: duplicate node id", n.id));
            }
            if n.label.trim().is_empty() {
                faults.push(format!("nodes[{ni}].label: must not be blank"));
            }
            if let Some(gid) = &n.group
                && !group_ids.contains(gid.as_str())
            {
                faults.push(format!(
                    "nodes[{ni}].group {gid:?} does not match any group id; add it to groups or remove group"
                ));
            }
        }
        for (ei, e) in self.edges.iter().enumerate() {
            if !node_ids.contains(e.from.as_str()) {
                faults.push(format!(
                    "edges[{ei}].from {:?} is not a known node id; add that node or fix the id",
                    e.from
                ));
            }
            if !node_ids.contains(e.to.as_str()) {
                faults.push(format!(
                    "edges[{ei}].to {:?} is not a known node id; add that node or fix the id",
                    e.to
                ));
            }
            if e.from == e.to && !e.from.trim().is_empty() {
                faults.push(format!(
                    "edges[{ei}]: self-loop on {:?} is not supported; connect two distinct nodes",
                    e.from
                ));
            }
            if e.label.as_ref().is_some_and(|l| l.trim().is_empty()) {
                faults.push(format!(
                    "edges[{ei}].label: must not be blank when set (remove label or write text)"
                ));
            }
        }
        self.rights.collect_faults(&mut faults);
        check_narrowest_width_val(self.narrowest_width, &mut faults);
        cgs::raw::refuse_faults(faults)
    }
}

fn default_true() -> bool {
    true
}

/// Simple grid-aligned primitives allowed in `graphic.icon`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum IconShape {
    Line {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        #[serde(default)]
        accent: bool,
    },
    Rect {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f64>,
        #[serde(default)]
        fill: bool,
        #[serde(default)]
        accent: bool,
    },
    Circle {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        cx: f64,
        cy: f64,
        r: f64,
        #[serde(default)]
        fill: bool,
        #[serde(default)]
        accent: bool,
    },
    Polygon {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[schemars(length(min = 2))]
        points: Vec<[f64; 2]>,
        #[serde(default = "default_true")]
        closed: bool,
        #[serde(default)]
        fill: bool,
        #[serde(default)]
        accent: bool,
    },
    Arc {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        cx: f64,
        cy: f64,
        r: f64,
        #[serde(rename = "startDeg")]
        start_deg: f64,
        #[serde(rename = "endDeg")]
        end_deg: f64,
        #[serde(default)]
        accent: bool,
    },
}

impl IconShape {
    pub fn id(&self) -> Option<&str> {
        match self {
            IconShape::Line { id, .. }
            | IconShape::Rect { id, .. }
            | IconShape::Circle { id, .. }
            | IconShape::Polygon { id, .. }
            | IconShape::Arc { id, .. } => id.as_deref(),
        }
    }
}

/// Brief for `graphic.icon`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IconBrief {
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 8, max = 256))]
    pub grid: Option<u32>,
    #[schemars(length(min = 1))]
    pub shapes: Vec<IconShape>,
    pub rights: BriefRights,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "narrowestWidth"
    )]
    #[schemars(range(min = 120, max = 4096))]
    pub narrowest_width: Option<u32>,
}

impl IconBrief {
    pub fn from_map(map: &Map<String, Value>) -> Result<Self> {
        let mut pre_faults = Vec::new();
        check_unknown_keys(
            map,
            &["name", "grid", "shapes", "rights", "alt", "narrowestWidth"],
            "graphic.icon accepts name, grid, shapes, rights, alt, and narrowestWidth",
            &mut pre_faults,
        );
        if let Some(shapes) = map.get("shapes").and_then(Value::as_array) {
            for (si, s) in shapes.iter().enumerate() {
                if let Some(kind) = s.get("type").and_then(Value::as_str)
                    && !matches!(kind, "line" | "rect" | "circle" | "polygon" | "arc")
                {
                    pre_faults.push(format!(
                        "shapes[{si}].type {kind:?} is not supported by graphic.icon; use line, rect, circle, polygon, or arc"
                    ));
                }
            }
        }
        deserialize_with_raw_faults(
            map,
            pre_faults,
            collect_icon_raw_faults,
            |b: &IconBrief, extra| b.check_with_extra(extra),
        )
    }

    pub fn grid_size(&self) -> u32 {
        self.grid.unwrap_or(24)
    }

    pub fn check(&self) -> Result<()> {
        self.check_with_extra(Vec::new())
    }

    fn check_with_extra(&self, mut faults: Vec<String>) -> Result<()> {
        if self.name.trim().is_empty() {
            faults.push("name: must not be blank".to_owned());
        }
        let grid = self.grid_size();
        if !(8..=256).contains(&grid) {
            faults.push(format!(
                "grid ({grid}): must be between 8 and 256 (default 24)"
            ));
        }
        if self.shapes.is_empty() {
            faults.push("shapes: provide at least one primitive shape".to_owned());
        }
        let g = f64::from(grid);
        let mut seen_ids = BTreeSet::new();
        for (i, shape) in self.shapes.iter().enumerate() {
            if let Some(id) = shape.id() {
                if id.trim().is_empty() {
                    faults.push(format!("shapes[{i}].id: must not be blank when set"));
                } else if id == "canvas" {
                    faults.push(format!(
                        "shapes[{i}].id \"canvas\" is reserved for the canvas mark; choose another shape id"
                    ));
                } else if !seen_ids.insert(id) {
                    faults.push(format!("shapes[{i}].id {id:?}: duplicate shape id"));
                }
            }
            let in_grid = |v: f64| v.is_finite() && (0.0..=g).contains(&v);
            match shape {
                IconShape::Line { x1, y1, x2, y2, .. } => {
                    for (field, v) in [("x1", *x1), ("y1", *y1), ("x2", *x2), ("y2", *y2)] {
                        if !in_grid(v) {
                            faults.push(format!(
                                "shapes[{i}].{field} ({v}) is outside 0..={grid}; keep coordinates on the grid"
                            ));
                        }
                    }
                }
                IconShape::Rect {
                    x,
                    y,
                    width,
                    height,
                    radius,
                    ..
                } => {
                    if !in_grid(*x) || !in_grid(*y) {
                        faults.push(format!(
                            "shapes[{i}]: rect origin ({x}, {y}) is outside 0..={grid}"
                        ));
                    }
                    if !width.is_finite() || *width <= 0.0 || !height.is_finite() || *height <= 0.0
                    {
                        faults.push(format!(
                            "shapes[{i}]: rect width and height must be positive"
                        ));
                    } else if x + width > g || y + height > g {
                        faults.push(format!("shapes[{i}]: rect extends past grid 0..={grid}"));
                    }
                    if let Some(r) = radius
                        && (!r.is_finite() || *r < 0.0)
                    {
                        faults.push(format!("shapes[{i}].radius must be >= 0"));
                    }
                }
                IconShape::Circle { cx, cy, r, .. } => {
                    if !r.is_finite() || *r <= 0.0 {
                        faults.push(format!("shapes[{i}].r must be positive"));
                    } else if !in_grid(cx - r)
                        || !in_grid(cx + r)
                        || !in_grid(cy - r)
                        || !in_grid(cy + r)
                    {
                        faults.push(format!(
                            "shapes[{i}]: circle ({cx}, {cy}) r={r} extends outside 0..={grid}"
                        ));
                    }
                }
                IconShape::Polygon { points, .. } => {
                    if points.len() < 2 {
                        faults.push(format!("shapes[{i}].points: need at least 2 points"));
                    }
                    for (pi, [px, py]) in points.iter().enumerate() {
                        if !in_grid(*px) || !in_grid(*py) {
                            faults.push(format!(
                                "shapes[{i}].points[{pi}] ({px}, {py}) is outside 0..={grid}"
                            ));
                        }
                    }
                }
                IconShape::Arc {
                    cx,
                    cy,
                    r,
                    start_deg,
                    end_deg,
                    ..
                } => {
                    if !r.is_finite() || *r <= 0.0 {
                        faults.push(format!("shapes[{i}].r must be positive"));
                    } else if !in_grid(cx - r)
                        || !in_grid(cx + r)
                        || !in_grid(cy - r)
                        || !in_grid(cy + r)
                    {
                        faults.push(format!(
                            "shapes[{i}]: arc ({cx}, {cy}) r={r} extends outside 0..={grid}"
                        ));
                    }
                    if !start_deg.is_finite() || !end_deg.is_finite() || start_deg == end_deg {
                        faults.push(format!(
                            "shapes[{i}]: startDeg and endDeg must be finite and distinct"
                        ));
                    }
                }
            }
        }
        self.rights.collect_faults(&mut faults);
        check_narrowest_width_val(self.narrowest_width, &mut faults);
        cgs::raw::refuse_faults(faults)
    }
}

/// Big KPI number block inside `graphic.card`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardNumber {
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
}

/// Brief for `graphic.card`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardBrief {
    #[schemars(length(min = 1), regex(pattern = r"\S"))]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kicker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<CardNumber>,
    /// Input role in `order.inputs` supplying an embedded picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub rights: BriefRights,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "narrowestWidth"
    )]
    #[schemars(range(min = 120, max = 4096))]
    pub narrowest_width: Option<u32>,
}

impl CardBrief {
    pub fn from_map(map: &Map<String, Value>) -> Result<Self> {
        let mut pre_faults = Vec::new();
        check_unknown_keys(
            map,
            &[
                "title",
                "kicker",
                "text",
                "number",
                "picture",
                "source",
                "rights",
                "alt",
                "narrowestWidth",
            ],
            "graphic.card accepts title, kicker, text, number, picture, source, rights, alt, and narrowestWidth",
            &mut pre_faults,
        );
        deserialize_with_raw_faults(
            map,
            pre_faults,
            collect_card_raw_faults,
            |b: &CardBrief, extra| b.check_with_extra(extra),
        )
    }

    pub fn check(&self) -> Result<()> {
        self.check_with_extra(Vec::new())
    }

    fn check_with_extra(&self, mut faults: Vec<String>) -> Result<()> {
        if self.title.trim().is_empty() {
            faults.push("title: must not be blank".to_owned());
        }
        if let Some(num) = &self.number
            && num.value.trim().is_empty()
        {
            faults.push("number.value: must not be blank".to_owned());
        }
        if let Some(pic) = &self.picture
            && pic.trim().is_empty()
        {
            faults.push("picture: name the input role in order.inputs or omit picture".to_owned());
        }
        self.rights.collect_faults(&mut faults);
        check_narrowest_width_val(self.narrowest_width, &mut faults);
        cgs::raw::refuse_faults(faults)
    }
}

/// Colour choice for `graphic.markup` items (including Okabe-Ito high-visibility swatches).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MarkupColor {
    Accent,
    Yellow,
    Blue,
    Orange,
    Pink,
    White,
    Black,
    Danger,
    Success,
    Warning,
    Info,
}

/// Horizontal text anchor in `graphic.markup`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TextAnchor {
    Start,
    Middle,
    End,
}

/// Overlay item in `graphic.markup` using normalized `0..=1000` frame coordinates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum MarkupItem {
    Arrow {
        #[schemars(length(min = 1), regex(pattern = r"\S"))]
        id: String,
        from: [u16; 2],
        to: [u16; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<MarkupColor>,
    },
    Frame {
        #[schemars(length(min = 1), regex(pattern = r"\S"))]
        id: String,
        x: u16,
        y: u16,
        width: u16,
        height: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<MarkupColor>,
    },
    Callout {
        #[schemars(length(min = 1), regex(pattern = r"\S"))]
        id: String,
        at: [u16; 2],
        #[serde(rename = "labelAt")]
        label_at: [u16; 2],
        #[schemars(length(min = 1), regex(pattern = r"\S"))]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<MarkupColor>,
    },
    Text {
        #[schemars(length(min = 1), regex(pattern = r"\S"))]
        id: String,
        at: [u16; 2],
        #[schemars(length(min = 1), regex(pattern = r"\S"))]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<TextAnchor>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<MarkupColor>,
    },
}

impl MarkupItem {
    pub fn id(&self) -> &str {
        match self {
            MarkupItem::Arrow { id, .. }
            | MarkupItem::Frame { id, .. }
            | MarkupItem::Callout { id, .. }
            | MarkupItem::Text { id, .. } => id,
        }
    }
}

/// Brief for `graphic.markup`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkupBrief {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Input role in `order.inputs` holding the picture to mark up (defaults to `"picture"` or sole image input).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[schemars(length(min = 1))]
    pub items: Vec<MarkupItem>,
    pub rights: BriefRights,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "narrowestWidth"
    )]
    #[schemars(range(min = 120, max = 4096))]
    pub narrowest_width: Option<u32>,
}

impl MarkupBrief {
    pub fn from_map(map: &Map<String, Value>) -> Result<Self> {
        let mut pre_faults = Vec::new();
        check_unknown_keys(
            map,
            &[
                "title",
                "picture",
                "items",
                "rights",
                "alt",
                "narrowestWidth",
            ],
            "graphic.markup accepts title, picture, items, rights, alt, and narrowestWidth",
            &mut pre_faults,
        );
        if let Some(items) = map.get("items").and_then(Value::as_array) {
            for (ii, item) in items.iter().enumerate() {
                if let Some(kind) = item.get("type").and_then(Value::as_str)
                    && !matches!(kind, "arrow" | "frame" | "callout" | "text")
                {
                    pre_faults.push(format!(
                        "items[{ii}].type {kind:?} is not supported by graphic.markup; use arrow, frame, callout, or text"
                    ));
                }
            }
        }
        deserialize_with_raw_faults(
            map,
            pre_faults,
            collect_markup_raw_faults,
            |b: &MarkupBrief, extra| b.check_with_extra(extra),
        )
    }

    pub fn check(&self) -> Result<()> {
        self.check_with_extra(Vec::new())
    }

    fn check_with_extra(&self, mut faults: Vec<String>) -> Result<()> {
        if self.items.is_empty() {
            faults.push("items: provide at least one markup item".to_owned());
        }
        let mut seen_ids = BTreeSet::new();
        for (i, item) in self.items.iter().enumerate() {
            let id = item.id();
            if id.trim().is_empty() {
                faults.push(format!("items[{i}].id: must not be blank"));
            } else if matches!(id, "canvas" | "picture") {
                faults.push(format!(
                    "items[{i}].id {id:?} is reserved for built-in marks; choose another item id"
                ));
            } else if !seen_ids.insert(id) {
                faults.push(format!("items[{i}].id {id:?}: duplicate markup id"));
            }
            let check_pt = |faults: &mut Vec<String>, label: &str, pt: [u16; 2]| {
                if pt[0] > 1000 || pt[1] > 1000 {
                    faults.push(format!(
                        "items[{i}].{label} [{}, {}] exceeds 0..=1000; scale normalized positions to 0..=1000",
                        pt[0], pt[1]
                    ));
                }
            };
            match item {
                MarkupItem::Arrow { from, to, .. } => {
                    check_pt(&mut faults, "from", *from);
                    check_pt(&mut faults, "to", *to);
                    if from == to {
                        faults.push(format!(
                            "items[{i}]: arrow from and to are identical ({:?}); give distinct endpoints",
                            from
                        ));
                    }
                }
                MarkupItem::Frame {
                    x,
                    y,
                    width,
                    height,
                    ..
                } => {
                    if *width == 0 || *height == 0 {
                        faults.push(format!(
                            "items[{i}]: frame width and height must be positive"
                        ));
                    }
                    if u32::from(*x) + u32::from(*width) > 1000 {
                        faults.push(format!(
                            "items[{i}]: frame x ({x}) + width ({width}) exceeds 1000"
                        ));
                    }
                    if u32::from(*y) + u32::from(*height) > 1000 {
                        faults.push(format!(
                            "items[{i}]: frame y ({y}) + height ({height}) exceeds 1000"
                        ));
                    }
                }
                MarkupItem::Callout {
                    at, label_at, text, ..
                } => {
                    check_pt(&mut faults, "at", *at);
                    check_pt(&mut faults, "labelAt", *label_at);
                    if text.trim().is_empty() {
                        faults.push(format!("items[{i}].text: must not be blank"));
                    }
                }
                MarkupItem::Text { at, text, .. } => {
                    check_pt(&mut faults, "at", *at);
                    if text.trim().is_empty() {
                        faults.push(format!("items[{i}].text: must not be blank"));
                    }
                }
            }
        }
        self.rights.collect_faults(&mut faults);
        check_narrowest_width_val(self.narrowest_width, &mut faults);
        cgs::raw::refuse_faults(faults)
    }
}

fn deserialize_with_raw_faults<T, F, C>(
    map: &Map<String, Value>,
    mut pre_faults: Vec<String>,
    raw_collect: F,
    post_check: C,
) -> Result<T>
where
    T: serde::de::DeserializeOwned,
    F: FnOnce(&Map<String, Value>, &mut Vec<String>),
    C: FnOnce(&T, Vec<String>) -> Result<()>,
{
    match serde_json::from_value::<T>(Value::Object(map.clone())) {
        Ok(brief) => {
            post_check(&brief, pre_faults)?;
            Ok(brief)
        }
        Err(e) => {
            let before = pre_faults.len();
            raw_collect(map, &mut pre_faults);
            if pre_faults.len() == before && pre_faults.is_empty() {
                pre_faults.push(format!("brief: {e}"));
            } else if pre_faults.len() == before {
                pre_faults.push(format!("brief structure: {e}"));
            }
            Err(Refusal::invalid(pre_faults.join("; ")))
        }
    }
}

fn check_req_nonblank(map: &Map<String, Value>, key: &str, msg: &str, faults: &mut Vec<String>) {
    match map.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => {}
        _ => faults.push(format!("{key}: {msg}")),
    }
}

fn collect_rights_raw_faults(val: Option<&Value>, faults: &mut Vec<String>) {
    let Some(obj) = val.and_then(Value::as_object) else {
        faults
            .push("rights: missing object with holder, license, territories, audience".to_owned());
        return;
    };
    let start = faults.len();
    check_req_nonblank(
        obj,
        "holder",
        "must not be blank (state the rights holder)",
        faults,
    );
    check_req_nonblank(
        obj,
        "license",
        "must not be blank (state an SPDX licence)",
        faults,
    );
    check_req_nonblank(
        obj,
        "audience",
        "must not be blank (state intended audience)",
        faults,
    );
    for f in &mut faults[start..] {
        *f = format!("rights.{f}");
    }
    match obj.get("territories").and_then(Value::as_array) {
        Some(arr)
            if !arr.is_empty()
                && arr
                    .iter()
                    .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty())) => {}
        _ => faults
            .push("rights.territories: list at least one territory (e.g. [\"001\"])".to_owned()),
    }
}

fn collect_chart_raw_faults(map: &Map<String, Value>, faults: &mut Vec<String>) {
    let raw_chart = map.get("chart").and_then(Value::as_str);
    if raw_chart.is_none() {
        faults.push("chart: state chart kind (bar, line, area, or scatter)".to_owned());
    }
    check_req_nonblank(map, "title", "must not be blank", faults);
    check_req_nonblank(map, "takeaway", "state what the reader is to see", faults);
    match map.get("series").and_then(Value::as_array) {
        Some(series) if !series.is_empty() => {
            for (si, s) in series.iter().enumerate() {
                let Some(so) = s.as_object() else {
                    faults.push(format!("series[{si}]: must be an object"));
                    continue;
                };
                if !so
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.trim().is_empty())
                {
                    faults.push(format!("series[{si}].name: must not be blank"));
                }
                match so.get("points").and_then(Value::as_array) {
                    Some(pts) if !pts.is_empty() => {
                        for (pi, p) in pts.iter().enumerate() {
                            if raw_chart == Some("scatter")
                                && p.get("x").is_some_and(Value::is_string)
                            {
                                faults.push(format!(
                                    "series[{si}].points[{pi}].x: scatter requires numeric x values; use chart \"bar\" or \"line\" for category labels"
                                ));
                            }
                            if !p.get("y").is_some_and(|y| {
                                y.is_null() || y.as_f64().is_some_and(f64::is_finite)
                            }) {
                                faults.push(format!(
                                    "series[{si}].points[{pi}].y: must be a finite number, or null where there is none"
                                ));
                            }
                        }
                    }
                    _ => faults.push(format!("series[{si}].points: provide at least one point")),
                }
            }
        }
        _ => faults.push("series: provide at least one data series".to_owned()),
    }
    collect_rights_raw_faults(map.get("rights"), faults);
    collect_narrowest_raw_fault(map.get("narrowestWidth"), faults);
}

fn collect_diagram_raw_faults(map: &Map<String, Value>, faults: &mut Vec<String>) {
    check_req_nonblank(map, "title", "must not be blank", faults);
    if let Some(dir) = map.get("direction").and_then(Value::as_str)
        && !matches!(
            dir,
            "left-to-right" | "top-to-bottom" | "right-to-left" | "bottom-to-top"
        )
    {
        faults.push(format!(
            "direction {dir:?} is not supported; use left-to-right, top-to-bottom, right-to-left, or bottom-to-top"
        ));
    }
    let mut group_ids = BTreeSet::new();
    if let Some(groups) = map.get("groups").and_then(Value::as_array) {
        for (gi, g) in groups.iter().enumerate() {
            if let Some(id) = g.get("id").and_then(Value::as_str)
                && !id.trim().is_empty()
            {
                group_ids.insert(id.to_owned());
            } else {
                faults.push(format!("groups[{gi}].id: must not be blank"));
            }
            if !g
                .get("label")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
            {
                faults.push(format!("groups[{gi}].label: must not be blank"));
            }
        }
    }
    let mut node_ids = BTreeSet::new();
    match map.get("nodes").and_then(Value::as_array) {
        Some(nodes) if !nodes.is_empty() => {
            for (ni, n) in nodes.iter().enumerate() {
                if let Some(id) = n.get("id").and_then(Value::as_str)
                    && !id.trim().is_empty()
                {
                    node_ids.insert(id.to_owned());
                } else {
                    faults.push(format!("nodes[{ni}].id: must not be blank"));
                }
                if !n
                    .get("label")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty())
                {
                    faults.push(format!("nodes[{ni}].label: must not be blank"));
                }
                if let Some(gid) = n.get("group").and_then(Value::as_str)
                    && !group_ids.contains(gid)
                {
                    faults.push(format!(
                        "nodes[{ni}].group {gid:?} does not match any group id"
                    ));
                }
            }
        }
        _ => faults.push("nodes: provide at least one node".to_owned()),
    }
    if let Some(edges) = map.get("edges").and_then(Value::as_array) {
        for (ei, e) in edges.iter().enumerate() {
            let from = e.get("from").and_then(Value::as_str).unwrap_or("");
            let to = e.get("to").and_then(Value::as_str).unwrap_or("");
            if !node_ids.contains(from) {
                faults.push(format!("edges[{ei}].from {from:?} is not a known node id"));
            }
            if !node_ids.contains(to) {
                faults.push(format!("edges[{ei}].to {to:?} is not a known node id"));
            }
            if !from.is_empty() && from == to {
                faults.push(format!(
                    "edges[{ei}]: self-loop on {from:?} is not supported"
                ));
            }
        }
    }
    collect_rights_raw_faults(map.get("rights"), faults);
    collect_narrowest_raw_fault(map.get("narrowestWidth"), faults);
}

fn collect_icon_raw_faults(map: &Map<String, Value>, faults: &mut Vec<String>) {
    check_req_nonblank(map, "name", "must not be blank", faults);
    let grid = map.get("grid").and_then(Value::as_u64).unwrap_or(24);
    if !(8..=256).contains(&grid) {
        faults.push(format!(
            "grid ({grid}): must be between 8 and 256 (default 24)"
        ));
    }
    let g = grid as f64;
    if let Some(shapes) = map.get("shapes").and_then(Value::as_array) {
        if shapes.is_empty() {
            faults.push("shapes: provide at least one primitive shape".to_owned());
        }
        for (si, s) in shapes.iter().enumerate() {
            if let Some(id) = s.get("id").and_then(Value::as_str)
                && id == "canvas"
            {
                faults.push(format!(
                    "shapes[{si}].id \"canvas\" is reserved for the canvas mark"
                ));
            }
            for coord in ["x1", "y1", "x2", "y2", "x", "y", "cx", "cy"] {
                if let Some(v) = s.get(coord).and_then(Value::as_f64)
                    && (v < 0.0 || v > g)
                {
                    faults.push(format!(
                        "shapes[{si}].{coord} ({v}) is outside 0..={grid}; keep coordinates on the grid"
                    ));
                }
            }
        }
    } else {
        faults.push("shapes: provide at least one primitive shape".to_owned());
    }
    collect_rights_raw_faults(map.get("rights"), faults);
    collect_narrowest_raw_fault(map.get("narrowestWidth"), faults);
}

fn collect_card_raw_faults(map: &Map<String, Value>, faults: &mut Vec<String>) {
    check_req_nonblank(map, "title", "must not be blank", faults);
    if let Some(num) = map.get("number")
        && let Some(obj) = num.as_object()
        && !obj
            .get("value")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
    {
        faults.push("number.value: must not be blank".to_owned());
    }
    if let Some(pic) = map.get("picture").and_then(Value::as_str)
        && pic.trim().is_empty()
    {
        faults.push("picture: name the input role in order.inputs or omit picture".to_owned());
    }
    collect_rights_raw_faults(map.get("rights"), faults);
    collect_narrowest_raw_fault(map.get("narrowestWidth"), faults);
}

fn collect_markup_raw_faults(map: &Map<String, Value>, faults: &mut Vec<String>) {
    if let Some(items) = map.get("items").and_then(Value::as_array) {
        if items.is_empty() {
            faults.push("items: provide at least one markup item".to_owned());
        }
        for (ii, item) in items.iter().enumerate() {
            if let Some(id) = item.get("id").and_then(Value::as_str)
                && (id.trim().is_empty() || matches!(id, "canvas" | "picture"))
            {
                faults.push(format!("items[{ii}].id {id:?} is invalid or reserved"));
            }
            for pt_key in ["from", "to", "at", "labelAt"] {
                if let Some(arr) = item.get(pt_key).and_then(Value::as_array) {
                    for v in arr {
                        if let Some(n) = v.as_u64()
                            && n > 1000
                        {
                            faults.push(format!(
                                "items[{ii}].{pt_key} exceeds 0..=1000; scale normalized positions to 0..=1000"
                            ));
                        }
                    }
                }
            }
        }
    } else {
        faults.push("items: provide at least one markup item".to_owned());
    }
    collect_rights_raw_faults(map.get("rights"), faults);
    collect_narrowest_raw_fault(map.get("narrowestWidth"), faults);
}

fn check_narrowest_width_val(w: Option<u32>, faults: &mut Vec<String>) {
    if let Some(v) = w
        && !(120..=4096).contains(&v)
    {
        faults.push(format!(
            "narrowestWidth ({v}): must be between 120 and 4096 px"
        ));
    }
}

fn collect_narrowest_raw_fault(val: Option<&Value>, faults: &mut Vec<String>) {
    let Some(v) = val else {
        return;
    };
    if v.is_null() {
        return;
    }
    match v.as_u64() {
        Some(n) if (120..=4096).contains(&n) => {}
        Some(n) => faults.push(format!(
            "narrowestWidth ({n}): must be between 120 and 4096 px"
        )),
        None => faults.push(
            "narrowestWidth: must be a whole number of pixels between 120 and 4096".to_owned(),
        ),
    }
}

pub fn example_brief(kind: &str) -> Result<Value> {
    let val = match kind {
        KIND_CHART => json!({
            "chart": "bar",
            "title": "Latency fell after batching",
            "takeaway": "p95 dropped 48% in Q3",
            "source": "Internal telemetry, Q1-Q3",
            "yLabel": "ms",
            "highlightX": ["Q3"],
            "series": [{
                "name": "p95 latency",
                "highlight": true,
                "points": [
                    { "x": "Q1", "y": 210 },
                    { "x": "Q2", "y": 185 },
                    { "x": "Q3", "y": 110, "label": "110 ms" }
                ]
            }],
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        }),
        KIND_DIAGRAM => json!({
            "title": "Order flow",
            "direction": "left-to-right",
            "groups": [{ "id": "core", "label": "Root" }],
            "nodes": [
                { "id": "order", "label": "Order JSON" },
                { "id": "kit", "label": "cgs::kit", "group": "core", "highlight": true },
                { "id": "render", "label": "cgsg SVG + PNG" }
            ],
            "edges": [
                { "from": "order", "to": "kit", "label": "validate" },
                { "from": "kit", "to": "render" }
            ],
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        }),
        KIND_ICON => json!({
            "name": "Check badge",
            "grid": 24,
            "shapes": [
                { "type": "circle", "id": "ring", "cx": 12, "cy": 12, "r": 9 },
                { "type": "polygon", "id": "tick", "points": [[8, 12], [11, 15], [16, 9]], "closed": false, "accent": true }
            ],
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        }),
        KIND_CARD => json!({
            "title": "Build time cut in half",
            "kicker": "BENCHMARK",
            "number": { "value": "48%", "label": "faster CI", "delta": "-19 s" },
            "text": "Incremental caching removed duplicate font scans across worker builds.",
            "source": "Runner logs",
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        }),
        KIND_MARKUP => json!({
            "title": "Highlighted defect",
            "picture": "picture",
            "items": [
                { "type": "frame", "id": "focus", "x": 120, "y": 140, "width": 320, "height": 220, "label": "Joint", "color": "orange" },
                { "type": "callout", "id": "note", "at": [280, 250], "labelAt": [540, 200], "text": "Inspect seam", "color": "yellow" }
            ],
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        }),
        other => {
            return Err(Refusal::invalid(format!("unknown graphic kind {other:?}")));
        }
    };
    Ok(val)
}

fn check_unknown_keys(
    map: &Map<String, Value>,
    known: &[&str],
    guidance: &str,
    faults: &mut Vec<String>,
) {
    let unknown: Vec<&str> = map
        .keys()
        .map(String::as_str)
        .filter(|k| !known.contains(k))
        .collect();
    if !unknown.is_empty() {
        faults.push(format!(
            "unsupported field(s) {}: {guidance}",
            unknown.join(", ")
        ));
    }
}

/// Validates a brief map for any supported kind and collects all faults.
pub fn validate(kind: &str, map: &Map<String, Value>) -> Result<()> {
    match kind {
        KIND_CHART => ChartBrief::from_map(map).map(|_| ()),
        KIND_DIAGRAM => DiagramBrief::from_map(map).map(|_| ()),
        KIND_ICON => IconBrief::from_map(map).map(|_| ()),
        KIND_CARD => CardBrief::from_map(map).map(|_| ()),
        KIND_MARKUP => MarkupBrief::from_map(map).map(|_| ()),
        other => Err(Refusal::invalid(format!(
            "unknown graphic kind {other:?}; use {KIND_CHART}, {KIND_DIAGRAM}, {KIND_ICON}, {KIND_CARD}, or {KIND_MARKUP}"
        ))),
    }
}

pub fn schema_for(kind: &str) -> Result<Value> {
    let mut s = match kind {
        KIND_CHART => schemars::schema_for!(ChartBrief).to_value(),
        KIND_DIAGRAM => schemars::schema_for!(DiagramBrief).to_value(),
        KIND_ICON => schemars::schema_for!(IconBrief).to_value(),
        KIND_CARD => schemars::schema_for!(CardBrief).to_value(),
        KIND_MARKUP => schemars::schema_for!(MarkupBrief).to_value(),
        other => {
            return Err(Refusal::invalid(format!("unknown graphic kind {other:?}")));
        }
    };
    cgs::rights::require_nonblank_territories(&mut s);
    if kind == KIND_MARKUP {
        for def_key in ["from", "to", "at", "labelAt"] {
            if let Some(prop) = s.pointer_mut("/$defs/MarkupItem/oneOf")
                && let Some(variants) = prop.as_array_mut()
            {
                for v in variants {
                    if let Some(p) = v.pointer_mut(&format!("/properties/{def_key}"))
                        && let Some(obj) = p.as_object_mut()
                    {
                        obj.insert(
                            "items".to_owned(),
                            json!({ "type": "integer", "minimum": 0, "maximum": 1000 }),
                        );
                    }
                }
            }
        }
    }
    if let Some(obj) = s.as_object_mut() {
        obj.insert(
            "examples".to_owned(),
            Value::Array(vec![example_brief(kind)?]),
        );
    }
    Ok(s)
}

pub fn schema_files() -> Vec<(&'static str, String)> {
    [
        (KIND_CHART, "graphic.chart.brief.json"),
        (KIND_DIAGRAM, "graphic.diagram.brief.json"),
        (KIND_ICON, "graphic.icon.brief.json"),
        (KIND_CARD, "graphic.card.brief.json"),
        (KIND_MARKUP, "graphic.markup.brief.json"),
    ]
    .into_iter()
    .map(|(kind, file)| {
        let s = schema_for(kind).expect("known kind schema");
        (file, format!("{s:#}\n"))
    })
    .collect()
}

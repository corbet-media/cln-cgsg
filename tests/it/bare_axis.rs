//! `valueAxis: "bare"`: a bar chart whose bars carry their own values, without numbers on the axis.

use cgs::kit;
use cgs::noun::MarkPosition;
use cgs::store::OrderState;
use cgsg::brief::KIND_CHART;
use cgsg::generator::Graphics;
use serde_json::{Value, json};

use crate::common::{StaticDoor, World, make_order, read_outputs};

/// What was drawn: the picture and where each bar stands (`x`, `y`, width, height).
struct Drawn {
    svg: String,
    bars: Vec<Vec<i64>>,
    outcome: kit::Outcome,
}

/// Draws bars of one or more series with fields of the description `graphic`.
fn draw(
    name: &str,
    axis: Option<&str>,
    series: Value,
    graphic: &[(&str, &str)],
) -> Result<Drawn, String> {
    let world = World::new(&format!("bare-axis-{name}"));
    let mut brief = json!({
        "chart": "bar",
        "title": "Takings of the bakery",
        "takeaway": "Saturday is the strongest day",
        "series": series,
        "rights": {
            "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general"
        }
    });
    if let Some(axis) = axis {
        brief["valueAxis"] = json!(axis);
    }
    let mut order = make_order(KIND_CHART, brief);
    order.work = Some(name.to_owned());
    let mut entries = json!({});
    if !graphic.is_empty() {
        order
            .entries
            .insert("graphic".to_owned(), "g-test".to_owned());
        entries["graphic"] = json!({
            "piece": "cdsg",
            "commit": "2222222222222222222222222222222222222222",
            "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000001",
            "asked": "g-test",
            "resolved": "g-test",
            "about": "test graphic",
            "fields": graphic.iter().map(|(id, value)| json!({
                "id": id, "value": value, "level": "g-test", "about": id
            })).collect::<Vec<_>>(),
            "words": [],
            "examples": []
        });
    }
    let door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": KIND_CHART },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsg", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsg", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": entries
    }));
    let outcome = kit::run(&Graphics, &order, &world.env(&order, &door))
        .map_err(|refusal| refusal.reason.to_string())?;
    assert_eq!(outcome.state, OrderState::Made, "{:?}", outcome.reasons);
    let made = &outcome.creations[0];
    let files = read_outputs(&world.store, made.creation, made.version);
    let chain: cgs::chain::ChainFile = toml::from_str(
        &std::fs::read_to_string(
            world
                .dir
                .join(format!("works/{name}/versions/1/chain.toml")),
        )
        .unwrap(),
    )
    .unwrap();
    let bars = chain
        .marks
        .unwrap()
        .items
        .into_iter()
        .filter(|mark| mark.id.starts_with("bar."))
        .map(|mark| match mark.position {
            MarkPosition::Coords(rect) => rect,
            other => panic!("a bar has a place, not {other:?}"),
        })
        .collect();
    Ok(Drawn {
        svg: String::from_utf8(files["svg"].clone()).unwrap(),
        bars,
        outcome,
    })
}

fn series(points: &[(&str, f64, &str)]) -> Value {
    json!([{
        "name": "takings",
        "points": points.iter().map(|(x, y, label)| json!({ "x": x, "y": y, "label": label })).collect::<Vec<_>>()
    }])
}

fn week() -> Value {
    series(&[
        ("Mon", 1240.0, "1,240 euros"),
        ("Sat", 2610.0, "2,610 euros"),
    ])
}

/// The numbers below lie on the axis from 0 to 3,000 in steps of 500 or 1,000.
fn axis_numbers(svg: &str) -> usize {
    [">1000<", ">2000<", ">3000<"]
        .iter()
        .filter(|number| svg.contains(**number))
        .count()
}

fn grid_lines(svg: &str) -> usize {
    let grid = svg.split(r#"id="cgsg-chart-grid">"#).nth(1).unwrap();
    grid.split("</g>").next().unwrap().matches("<line").count()
}

#[test]
fn a_bare_axis_has_no_numbers_and_no_grid_lines_and_every_bar_its_value() {
    let grid = [("gridlines", "value-axis")];
    let usual = draw("usual", None, week(), &grid).unwrap();
    assert!(axis_numbers(&usual.svg) >= 2, "{}", usual.svg);
    assert!(grid_lines(&usual.svg) >= 3, "{}", usual.svg);
    // Said or not said, numbers are drawn the same.
    assert_eq!(
        draw("said", Some("numbers"), week(), &grid).unwrap().svg,
        usual.svg
    );

    let bare = draw("bare", Some("bare"), week(), &grid).unwrap();
    assert_eq!(axis_numbers(&bare.svg), 0, "{}", bare.svg);
    assert_eq!(grid_lines(&bare.svg), 0, "{}", bare.svg);
    for value in [">1,240 euros<", ">2,610 euros<"] {
        assert!(bare.svg.contains(value), "{value} missing in {}", bare.svg);
    }
    // The room of the numbers goes to the bars.
    assert!(bare.bars[0][2] > usual.bars[0][2]);
    assert!(
        !bare
            .outcome
            .unproven_checks
            .iter()
            .any(|check| check.check == "g.zero_baseline"),
        "the bars are measured where no number says where they begin"
    );
}

#[test]
fn values_too_wide_to_stand_beside_each_other_lay_the_bars_down() {
    let long = series(&[
        ("Mon", 1240.0, "about 1,240 euros in all"),
        ("Tue", 1310.0, "about 1,310 euros in all"),
        ("Sat", 2610.0, "about 2,610 euros in all"),
    ]);
    let same_height = |bars: &[Vec<i64>]| bars.iter().all(|bar| bar[3] == bars[0][3]);
    // With numbers on the axis the bars stay upright.
    assert!(!same_height(
        &draw("long", None, long.clone(), &[]).unwrap().bars
    ));
    let bare = draw("long-bare", Some("bare"), long, &[]).unwrap();
    assert!(same_height(&bare.bars), "{:?}", bare.bars);
    for value in [
        "about 1,240 euros in all<",
        "about 1,310 euros in all<",
        "about 2,610 euros in all<",
    ] {
        assert!(bare.svg.contains(value), "{value} missing in {}", bare.svg);
    }
}

#[test]
fn lying_bars_of_two_series_are_thick_enough_for_every_value() {
    let two = json!([
        { "name": "last year", "points": [
            { "x": "Old town", "y": -1204, "label": "1,204 less" },
            { "x": "Station", "y": 880, "label": "880 more" },
            { "x": "Harbour", "y": 1310, "label": "1,310 more" }
        ]},
        { "name": "this year", "points": [
            { "x": "Old town", "y": -1220, "label": "1,220 less" },
            { "x": "Station", "y": 870, "label": "870 more" },
            { "x": "Harbour", "y": 1330, "label": "1,330 more" }
        ]}
    ]);
    let laid = [("spines", "bottom")];
    let mut brief_series = two.clone();
    // Long names lay the bars down.
    for one in brief_series.as_array_mut().unwrap() {
        one["points"][0]["x"] = json!("Old town, on the market square beside the well");
    }
    let bare = draw("two-series", Some("bare"), brief_series, &laid).unwrap();
    for value in [
        "1,204 less",
        "880 more",
        "1,310 more",
        "1,220 less",
        "870 more",
        "1,330 more",
    ] {
        assert!(bare.svg.contains(value), "{value} missing in {}", bare.svg);
    }
    // One line in the plot: the one the bars begin at, and none below them.
    let plot = bare.svg.split(r#"id="mark-plot""#).nth(1).unwrap();
    let plot = plot.split("</g>").next().unwrap();
    assert_eq!(plot.matches("<line").count(), 1, "{plot}");
    assert!(plot.contains(r#"id="cgsg-zero-line""#), "{plot}");
}

#[test]
fn bars_without_axis_numbers_begin_at_zero_whatever_the_look_says() {
    let near = || series(&[("Mon", 100.0, "100"), ("Sat", 110.0, "110")]);
    let range = [("zero-baseline", "data-range")];
    let usual = draw("range", None, near(), &range).unwrap();
    let bare = draw("range-bare", Some("bare"), near(), &range).unwrap();
    let ratio = |bars: &[Vec<i64>]| bars[0][3] as f64 / bars[1][3] as f64;
    assert!(ratio(&usual.bars) < 0.5, "{:?}", usual.bars);
    assert!(
        (ratio(&bare.bars) - 100.0 / 110.0).abs() < 0.02,
        "{:?}",
        bare.bars
    );
    assert!(
        bare.outcome
            .adjustments
            .iter()
            .any(|told| told.field == "zero-baseline"),
        "{:?}",
        bare.outcome.adjustments
    );
}

#[test]
fn a_bare_axis_without_a_place_for_the_values_is_refused() {
    let refused = |result: Result<Drawn, String>| result.err().expect("refused");
    for placement in ["none", "legend"] {
        let reason = refused(draw(
            &format!("no-values-{placement}"),
            Some("bare"),
            week(),
            &[("label-placement", placement)],
        ));
        assert!(reason.contains("graphic.label-placement"), "{reason}");
    }
    // Wider than the picture: it would be cut at the edge.
    let endless = "euros and more euros ".repeat(12);
    let reason = refused(draw(
        "too-wide",
        Some("bare"),
        series(&[("Mon", 1240.0, &endless), ("Sat", 2610.0, "2,610")]),
        &[],
    ));
    assert!(reason.contains("has no room at its bar"), "{reason}");
    let reason = refused(draw("wrong-word", Some("none"), week(), &[]));
    assert!(reason.contains("valueAxis"), "{reason}");
}

/// Four months, of which one has no report.
fn months(missing: Value) -> Value {
    json!([{
        "name": "takings",
        "points": [
            { "x": "January", "y": 1240 },
            missing,
            { "x": "March", "y": 2610 },
            { "x": "April", "y": 1900 }
        ]
    }])
}

#[test]
fn a_category_without_a_value_keeps_its_place_and_its_name_and_no_bar_stands_there() {
    let zero = months(json!({ "x": "February", "y": 0 }));
    let none = months(json!({ "x": "February", "y": null }));
    for (name, axis) in [("numbers", None), ("bare", Some("bare"))] {
        let with = draw(&format!("zero-{name}"), axis, zero.clone(), &[]).unwrap();
        let without = draw(&format!("none-{name}"), axis, none.clone(), &[]).unwrap();
        assert_eq!((with.bars.len(), without.bars.len()), (4, 3), "{name}");
        // The other bars stand where they do beside a bar of zero.
        let others: Vec<_> = with
            .bars
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != 1)
            .map(|(_, bar)| bar.clone())
            .collect();
        assert_eq!(others, without.bars, "{name}");
        assert!(without.svg.contains(">February<"), "{}", without.svg);
    }
}

#[test]
fn lying_bars_without_a_value_come_last_and_keep_their_name() {
    let long = |x: &str| format!("{x}, the shop beside the old market hall");
    let shops = json!([{
        "name": "takings",
        "points": [
            { "x": long("Harbour"), "y": null },
            { "x": long("Station"), "y": 880 },
            { "x": long("Old town"), "y": 1310 }
        ]
    }]);
    let drawn = draw("lying-none", None, shops, &[]).unwrap();
    assert_eq!(drawn.bars.len(), 2);
    let at = |name: &str| {
        drawn
            .svg
            .find(name)
            .unwrap_or_else(|| panic!("{name} is missing"))
    };
    // Names are drawn from the top.
    assert!(at(">Old town") < at(">Station") && at(">Station") < at(">Harbour"));
}

#[test]
fn a_missing_value_is_refused_where_it_cannot_be_shown() {
    let reason = |chart: &str, series: Value| {
        let brief = json!({
            "chart": chart,
            "title": "Takings of the bakery",
            "takeaway": "Saturday is the strongest day",
            "series": series,
            "rights": {
                "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general"
            }
        });
        cgsg::brief::ChartBrief::from_map(brief.as_object().unwrap())
            .err()
            .map(|refusal| refusal.reason.to_string())
            .unwrap_or_default()
    };
    let none = months(json!({ "x": "February", "y": null }));
    assert_eq!(reason("bar", none.clone()), "");
    assert!(reason("line", none).contains("only a bar chart"));
    // Saying nothing is not the same as saying that there is no value.
    let forgotten = reason("bar", months(json!({ "x": "February" })));
    assert!(forgotten.contains("points[1].y"), "{forgotten}");
    let labelled = reason(
        "bar",
        months(json!({ "x": "February", "y": null, "label": "12" })),
    );
    assert!(labelled.contains("no value to write it at"), "{labelled}");
    let nothing = json!([{ "name": "takings", "points": [{ "x": "January", "y": null }] }]);
    assert!(reason("bar", nothing).contains("every value is missing"));
}

#[test]
fn no_bar_is_wider_than_one_of_three() {
    let series = |cats: &[&str], name: &str| {
        let points: Vec<Value> = cats.iter().map(|x| json!({ "x": x, "y": 40 })).collect();
        json!({ "name": name, "points": points })
    };
    let cats = ["Kitchen", "Garden", "Cellar"];
    let bars = |name: &str, all: Value| draw(name, None, all, &[]).unwrap().bars;
    let three = bars("three", json!([series(&cats, "hours")]));
    for (name, all, count) in [
        ("one", json!([series(&cats[..1], "hours")]), 1),
        ("two", json!([series(&cats[..2], "hours")]), 2),
        (
            "one-twice",
            json!([series(&cats[..1], "2025"), series(&cats[..1], "2026")]),
            2,
        ),
    ] {
        let few = bars(name, all);
        assert_eq!(few.len(), count, "{name}");
        for bar in &few {
            assert!((bar[2] - three[0][2]).abs() <= 1, "{name}: {bar:?}");
        }
        // They stand around the same middle as the three.
        let middle = |bars: &[Vec<i64>]| {
            let last = bars.last().unwrap();
            (bars[0][0] + last[0] + last[2]) / 2
        };
        assert!((middle(&few) - middle(&three)).abs() <= 2, "{name}");
    }
}

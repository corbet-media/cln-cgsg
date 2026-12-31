use cgs::chain::ChainFile;
use cgs::door::FileDoor;
use cgs::kit;
use cgs::store::{OrderState, Store, VersionQuery};
use cgsg::brief::{KIND_CARD, KIND_CHART, KIND_DIAGRAM, KIND_ICON, KIND_MARKUP};
use cgsg::generator::Graphics;
use serde_json::{Map, Value, json};

use crate::common::{
    StaticDoor, World, entry_from_toml, make_order, read_outputs, write_bundle_file,
};

fn rights() -> Value {
    json!({
        "holder": "House",
        "license": "CC-BY-4.0",
        "territories": ["001"],
        "audience": "general"
    })
}

#[test]
fn all_five_kinds_render_deterministically_with_marks_and_neutral_look() {
    let world = World::new("all-five-kinds");
    let bundle_path = world.dir.join("bundle.json");
    write_bundle_file(&bundle_path, Map::new());
    let door = FileDoor::new(&bundle_path);

    // Seed an input picture in the store for card & markup, plus test arc direction & fill: true.
    let seed_order = make_order(
        KIND_ICON,
        json!({
            "name": "Seed",
            "shapes": [
                { "type": "circle", "id": "dot", "cx": 12, "cy": 12, "r": 6, "fill": true },
                { "type": "arc", "id": "arc90", "cx": 12, "cy": 12, "r": 9, "startDeg": 90, "endDeg": 0 }
            ],
            "rights": rights()
        }),
    );
    let seed_out = kit::run(&Graphics, &seed_order, &world.env(&seed_order, &door)).unwrap();
    assert_eq!(seed_out.state, OrderState::Made);
    let seed_files = read_outputs(
        &world.store,
        seed_out.creations[0].creation,
        seed_out.creations[0].version,
    );
    let seed_svg = std::str::from_utf8(&seed_files["svg"]).unwrap();
    // Explicit fill: true filled the circle even in default outline mode; 90->0 arc uses large=0, sweep=0.
    let ink: String = cgsg::usual::copy().copied("look.ink");
    assert!(seed_svg.contains(&format!("fill=\"{ink}\"")), "{seed_svg}");
    assert!(seed_svg.contains(" 0 0 0 "), "{seed_svg}");

    // 1. Charts: bar, line, area, scatter
    for (chart_kind, pts) in [
        (
            "bar",
            json!([{"x":"Q1","y":120},{"x":"Q2","y":240,"label":"Peak"},{"x":"Q3","y":190}]),
        ),
        (
            "line",
            json!([{"x":1,"y":10},{"x":2,"y":28},{"x":3,"y":22}]),
        ),
        (
            "area",
            json!([{"x":"Jan","y":40},{"x":"Feb","y":85},{"x":"Mar","y":60}]),
        ),
        (
            "scatter",
            json!([{"x":1.0,"y":12.0},{"x":2.5,"y":44.0,"label":"Outlier"},{"x":4.0,"y":29.0}]),
        ),
    ] {
        let ord = make_order(
            KIND_CHART,
            json!({
                "chart": chart_kind,
                "title": format!("{chart_kind} chart"),
                "takeaway": "Clear upward shift",
                "source": "Test data",
                "series": [{ "name": "Primary", "highlight": true, "points": pts }],
                "rights": rights()
            }),
        );
        let out = kit::run(&Graphics, &ord, &world.env(&ord, &door)).unwrap();
        assert_eq!(
            out.state,
            OrderState::Made,
            "{chart_kind}: {:?}\n{}",
            out.reasons,
            world.failure_summary()
        );
        let files = read_outputs(
            &world.store,
            out.creations[0].creation,
            out.creations[0].version,
        );
        let svg = std::str::from_utf8(&files["svg"]).unwrap();
        assert!(svg.contains("<svg"), "{chart_kind}");
        assert!(svg.contains("id=\"mark-title\""));
        assert!(svg.contains("id=\"mark-plot\""));
        assert!(!files["png"].is_empty());

        // Determinism: run an identical brief against a fresh store so reuse cache is bypassed.
        let world2 = World::new("determinism-fresh");
        let b2 = world2.dir.join("bundle.json");
        write_bundle_file(&b2, Map::new());
        let door2 = FileDoor::new(&b2);
        let ord2 = make_order(KIND_CHART, ord.brief.clone().into());
        let out2 = kit::run(&Graphics, &ord2, &world2.env(&ord2, &door2)).unwrap();
        assert!(!out2.reused);
        let files2 = read_outputs(
            &world2.store,
            out2.creations[0].creation,
            out2.creations[0].version,
        );
        assert_eq!(files["svg"], files2["svg"]);
        assert_eq!(files["png"], files2["png"]);

        let info = world
            .store
            .info(out.creations[0].creation, VersionQuery::Latest)
            .unwrap();
        assert!(!info.rough);
        let chain_txt = std::fs::read_to_string(
            world
                .dir
                .join("works")
                .join(out.work.as_deref().unwrap())
                .join("versions/1/chain.toml"),
        )
        .unwrap();
        assert!(chain_txt.contains("cgsg-neutral-light"), "{chain_txt}");
    }

    // Multi-series bar chart carries a legend identifying series names.
    let ms_bar = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Before vs After",
            "takeaway": "Latency cut across services",
            "series": [
                { "name": "Before", "points": [{ "x": "API", "y": 140 }, { "x": "Worker", "y": 90 }] },
                { "name": "After", "points": [{ "x": "API", "y": 55 }, { "x": "Worker", "y": 35 }] }
            ],
            "rights": rights()
        }),
    );
    let ms_out = kit::run(&Graphics, &ms_bar, &world.env(&ms_bar, &door)).unwrap();
    assert_eq!(ms_out.state, OrderState::Made, "{:?}", ms_out.reasons);
    let ms_files = read_outputs(
        &world.store,
        ms_out.creations[0].creation,
        ms_out.creations[0].version,
    );
    let ms_svg = std::str::from_utf8(&ms_files["svg"]).unwrap();
    assert!(ms_svg.contains("id=\"mark-legend\""));
    assert!(ms_svg.contains(">Before<"));
    assert!(ms_svg.contains(">After<"));

    // 2. Diagram in all four directions, with groups, skip-rank edge, and parallel edge
    for dir in [
        "left-to-right",
        "top-to-bottom",
        "right-to-left",
        "bottom-to-top",
    ] {
        let ord = make_order(
            KIND_DIAGRAM,
            json!({
                "title": format!("Flow {dir}"),
                "direction": dir,
                "groups": [{ "id": "core", "label": "Core" }],
                "nodes": [
                    { "id": "a", "label": "Input brief" },
                    { "id": "b", "label": "Validate", "group": "core", "highlight": true },
                    { "id": "c", "label": "Render", "group": "core" },
                    { "id": "d", "label": "Output" }
                ],
                "edges": [
                    { "from": "a", "to": "b", "label": "check" },
                    { "from": "a", "to": "b" },
                    { "from": "b", "to": "c" },
                    { "from": "c", "to": "d" },
                    { "from": "a", "to": "d", "label": "skip" }
                ],
                "rights": rights()
            }),
        );
        let out = kit::run(&Graphics, &ord, &world.env(&ord, &door)).unwrap();
        assert_eq!(out.state, OrderState::Made, "{dir}: {:?}", out.reasons);
        assert!(
            out.unproven_checks
                .iter()
                .all(|u| u.check == "g.phone_text"),
            "{dir} unexpected unproven_checks: {:?}",
            out.unproven_checks
        );
        let dfiles = read_outputs(
            &world.store,
            out.creations[0].creation,
            out.creations[0].version,
        );
        let dsvg = std::str::from_utf8(&dfiles["svg"]).unwrap();
        assert!(dsvg.contains(r#"id="mark-node-a""#), "{dir}: {dsvg}");
        assert!(dsvg.contains(r#"id="mark-edge-a-to-b-0""#), "{dir}: {dsvg}");
        assert!(dsvg.contains(r#"id="cgsg-surface-"#), "{dir}: {dsvg}");
        let work_path = world
            .dir
            .join("works")
            .join(out.work.as_deref().unwrap())
            .join("versions/1/chain.toml");
        let chain: ChainFile =
            toml::from_str(&std::fs::read_to_string(work_path).unwrap()).unwrap();
        let marks = chain.marks.as_ref().unwrap();
        let pos = |id: &str| -> (i64, i64) {
            let m = marks.items.iter().find(|m| m.id == id).unwrap();
            match &m.position {
                cgs::noun::MarkPosition::Coords(c) => (c[0], c[1]),
                _ => panic!("expected coords for {id}"),
            }
        };
        let (ax, ay) = pos("node.a");
        let (bx, by) = pos("node.b");
        let (dx, dy) = pos("node.d");
        match dir {
            "left-to-right" => assert!(ax < bx && bx < dx, "{dir}: {ax},{bx},{dx}"),
            "right-to-left" => assert!(ax > bx && bx > dx, "{dir}: {ax},{bx},{dx}"),
            "top-to-bottom" => assert!(ay < by && by < dy, "{dir}: {ay},{by},{dy}"),
            "bottom-to-top" => assert!(ay > by && by > dy, "{dir}: {ay},{by},{dy}"),
            _ => {}
        }
        assert!(marks.items.iter().any(|m| m.id == "group.core"));
        assert!(marks.items.iter().any(|m| m.id == "edge.a-to-d"));
        assert!(marks.items.iter().any(|m| m.id == "edge.a-to-b.0"));
    }

    // 3. Card with embedded picture (including wide KPI number fitting)
    let seed_info = world
        .store
        .info(seed_out.creations[0].creation, VersionQuery::Latest)
        .unwrap();
    let seed_png_desc = seed_info
        .outputs
        .iter()
        .find(|o| o.role == "png")
        .unwrap()
        .descriptor
        .clone();
    let mut card_ord = make_order(
        KIND_CARD,
        json!({
            "title": "Throughput doubled",
            "kicker": "RELEASE",
            "number": { "value": "2.1x", "label": "requests/s", "delta": "+110%" },
            "text": "Deterministic vector layout avoids browser startup latency on every graphic.",
            "picture": "picture",
            "source": "Bench suite",
            "rights": rights()
        }),
    );
    card_ord.inputs.push(cgs::noun::Input::Blob {
        role: "picture".to_owned(),
        descriptor: seed_png_desc.clone(),
    });
    let card_out = kit::run(&Graphics, &card_ord, &world.env(&card_ord, &door)).unwrap();
    assert_eq!(card_out.state, OrderState::Made, "{:?}", card_out.reasons);

    // 4. Markup over input picture in 0..1000 coordinates
    let mut markup_ord = make_order(
        KIND_MARKUP,
        json!({
            "title": "Marked icon",
            "picture": "picture",
            "items": [
                { "type": "frame", "id": "ring", "x": 150, "y": 150, "width": 700, "height": 700, "label": "Outer", "color": "orange" },
                { "type": "arrow", "id": "ptr", "from": [50, 50], "to": [300, 300], "color": "blue" },
                { "type": "callout", "id": "note", "at": [500, 500], "labelAt": [720, 220], "text": "Center", "color": "pink" },
                { "type": "text", "id": "cap", "at": [500, 920], "text": "0..1000 frame", "anchor": "middle", "color": "white" }
            ],
            "rights": rights()
        }),
    );
    markup_ord.inputs.push(cgs::noun::Input::Blob {
        role: "picture".to_owned(),
        descriptor: seed_png_desc,
    });
    let markup_out = kit::run(&Graphics, &markup_ord, &world.env(&markup_ord, &door)).unwrap();
    assert_eq!(
        markup_out.state,
        OrderState::Made,
        "{:?}",
        markup_out.reasons
    );
    let markup_files = read_outputs(
        &world.store,
        markup_out.creations[0].creation,
        markup_out.creations[0].version,
    );
    let markup_svg = std::str::from_utf8(&markup_files["svg"]).unwrap();
    assert!(markup_svg.contains("id=\"mark-ring\""));
    assert!(markup_svg.contains("id=\"mark-ptr\""));
    assert!(markup_svg.contains("id=\"mark-note\""));
    assert!(markup_svg.contains("id=\"mark-cap\""));
    // The layer holds what was drawn and nothing of the picture, in the picture's own size.
    let layer = resvg::tiny_skia::Pixmap::decode_png(&markup_files["layer"]).unwrap();
    let picture = seed_info.outputs.iter().find_map(|o| o.pixels).unwrap();
    assert_eq!(
        (layer.width(), layer.height()),
        (picture.width, picture.height)
    );
    let clear = |x: u32, y: u32| {
        let at = |v: u32, of: u32| v * of / 1000;
        let (w, h) = (layer.width(), layer.height());
        layer.pixel(at(x, w), at(y, h)).unwrap().alpha() == 0
    };
    assert!(clear(10, 500), "the picture's edge is no part of the layer");
    assert!(!clear(150, 500), "the frame's line is");

    // A first look stands in a grey box for the picture and still stays inside its canvas.
    let mut rough_markup = markup_ord.clone();
    rough_markup.order = cgs::noun::OrderId::mint().unwrap();
    rough_markup.rough = true;
    let out = kit::run(&Graphics, &rough_markup, &world.env(&rough_markup, &door)).unwrap();
    assert_eq!(out.state, OrderState::Made, "{:?}", out.reasons);

    // 5. Rough mode: plain shapes, complete marks, Outcome.rough = true, no latest symlink
    let mut rough_ord = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "Rough diagram",
            "nodes": [
                { "id": "a", "label": "Start" },
                { "id": "b", "label": "End" }
            ],
            "edges": [{ "from": "a", "to": "b" }],
            "rights": rights()
        }),
    );
    rough_ord.rough = true;
    rough_ord.work = Some("rough-diagram".to_owned());
    let rough_out = kit::run(&Graphics, &rough_ord, &world.env(&rough_ord, &door)).unwrap();
    assert_eq!(rough_out.state, OrderState::Made);
    assert!(rough_out.rough);
    assert!(world.dir.join("works/rough-diagram/current").exists());
    assert!(!world.dir.join("works/rough-diagram/latest").exists());
    let rough_files = read_outputs(
        &world.store,
        rough_out.creations[0].creation,
        rough_out.creations[0].version,
    );
    let rough_svg = std::str::from_utf8(&rough_files["svg"]).unwrap();
    assert!(!rough_svg.contains("<filter"));
    assert!(!rough_svg.contains("<linearGradient"));
    let rough_chain: ChainFile = toml::from_str(
        &std::fs::read_to_string(world.dir.join("works/rough-diagram/versions/1/chain.toml"))
            .unwrap(),
    )
    .unwrap();
    let rough_marks = rough_chain.marks.as_ref().unwrap();
    assert!(rough_marks.items.iter().any(|m| m.id == "node.a"));
    assert!(rough_marks.items.iter().any(|m| m.id == "node.b"));
    assert!(rough_marks.items.iter().any(|m| m.id == "edge.a-to-b"));
    assert!(rough_marks.items.iter().any(|m| m.id == "canvas"));
}

#[test]
fn cdsg_and_cdsl_descriptions_and_trials_are_followed_and_unfollowed_reported() {
    let world = World::new("descriptions-and-trials");
    // Synthetic icon description exercising cdsg look-surface + unfollowed fields without bundling non-MIT trials.
    let dark_icon_toml = r#"
contract = 1
about = "Synthetic flat dark geometric icon description."
state = "draft"

[fields]
character = ["flat", "geometric", "legible"]
signature = "Two-tone geometric shapes on dark tile surface."
never = ["blurred glow filters"]
geometry = "geometric"
projection = "flat"
paint = "solid"
stroke-width = 3
radius = 12
colour-strategy = "two-tone"
polarity = "dark"
canvas-ground = "look-surface"
mark-contrast-min = 4.5
canvas-width = 96
aspect = "1:1"
padding = 12
"#;
    let okabe_ito = include_str!("fixtures/trials/graphic/okabe-ito-video-markup-overlay.toml");

    // 1. Test synthetic dark icon description + referenced dark cdsl look
    let mut entries = Map::new();
    let mut g_entry = entry_from_toml(
        "cdsg",
        "graphic",
        "synthetic-dark-split-icon",
        dark_icon_toml,
    );
    g_entry["references"] = json!({
        "look/dark-slate": {
            "piece": "cdsl",
            "commit": "5555555555555555555555555555555555555555",
            "digest": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
            "asked": "dark-slate",
            "resolved": "dark-slate",
            "about": "Dark slate",
            "state": "draft",
            "fields": [
                { "id": "polarity", "value": "dark", "level": "dark-slate", "about": "polarity" },
                { "id": "ground", "value": "#0b1120", "level": "dark-slate", "about": "ground" },
                { "id": "surface", "value": "#151f30", "level": "dark-slate", "about": "surface" },
                { "id": "ink", "value": "#f1f5f9", "level": "dark-slate", "about": "ink" },
                { "id": "accent", "value": "#38bdf8", "level": "dark-slate", "about": "accent" },
                { "id": "border", "value": "#334155", "level": "dark-slate", "about": "border" }
            ],
            "words": [],
            "examples": []
        }
    });
    entries.insert("graphic".to_owned(), g_entry);

    let bundle_val = json!({
        "contract": 1,
        "query": { "kind": "graphic.icon" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": entries
    });
    let door = StaticDoor(bundle_val);

    let mut ord = make_order(
        KIND_ICON,
        json!({
            "name": "Split shield",
            "grid": 24,
            "shapes": [
                { "type": "rect", "id": "lit-half", "x": 3, "y": 4, "width": 8, "height": 16, "fill": true },
                { "type": "rect", "id": "shade-half", "x": 13, "y": 4, "width": 8, "height": 16, "fill": true, "accent": true }
            ],
            "rights": rights()
        }),
    );
    ord.entries
        .insert("graphic".to_owned(), "synthetic-dark-split-icon".to_owned());
    let out = kit::run(&Graphics, &ord, &world.env(&ord, &door)).unwrap();
    assert_eq!(out.state, OrderState::Made, "{:?}", out.reasons);

    // Unfollowed fields (character, signature, never, projection) MUST be reported in not_followed!
    let nf_fields: Vec<&str> = out
        .not_followed
        .iter()
        .map(|nf| nf.field.as_str())
        .collect();
    for expected in ["character", "signature", "never", "projection"] {
        assert!(
            nf_fields.contains(&expected),
            "expected {expected} in {nf_fields:?}"
        );
    }

    let files = read_outputs(
        &world.store,
        out.creations[0].creation,
        out.creations[0].version,
    );
    let svg = std::str::from_utf8(&files["svg"]).unwrap();
    // Follows canvas-width = 96, aspect = 1:1, canvas-ground = look-surface (#151f30), radius = 12
    assert!(svg.contains(r#"width="96" height="96""#), "{svg}");
    assert!(svg.contains("#151f30"), "{svg}");

    // 2. Test okabe-ito-video-markup-overlay trial
    let mut entries2 = Map::new();
    entries2.insert(
        "graphic".to_owned(),
        entry_from_toml(
            "cdsg",
            "graphic",
            "okabe-ito-video-markup-overlay",
            okabe_ito,
        ),
    );
    let door2 = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.markup" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": entries2
    }));
    let info = world
        .store
        .info(out.creations[0].creation, VersionQuery::Latest)
        .unwrap();
    let icon_png = info
        .outputs
        .iter()
        .find(|o| o.role == "png")
        .unwrap()
        .descriptor
        .clone();
    let mut ord2 = make_order(
        KIND_MARKUP,
        json!({
            "title": "Okabe-Ito test",
            "picture": "picture",
            "items": [
                { "type": "arrow", "id": "a1", "from": [100, 100], "to": [450, 450], "color": "orange" },
                { "type": "callout", "id": "c1", "at": [500, 500], "labelAt": [820, 500], "text": "Target", "color": "blue" }
            ],
            "rights": rights()
        }),
    );
    ord2.entries.insert(
        "graphic".to_owned(),
        "okabe-ito-video-markup-overlay".to_owned(),
    );
    ord2.inputs.push(cgs::noun::Input::Blob {
        role: "picture".to_owned(),
        descriptor: icon_png,
    });
    let out2 = kit::run(&Graphics, &ord2, &world.env(&ord2, &door2)).unwrap();
    assert_eq!(
        out2.state,
        OrderState::Made,
        "{:?}\n{}",
        out2.reasons,
        world.failure_summary()
    );
    let files2 = read_outputs(
        &world.store,
        out2.creations[0].creation,
        out2.creations[0].version,
    );
    let svg2 = std::str::from_utf8(&files2["svg"]).unwrap();
    assert!(svg2.contains(r#"width="1000" height="563""#), "{svg2}");
    assert!(svg2.contains(r#"stroke-linecap="round""#));
    assert!(svg2.contains(r#"stroke-linejoin="round""#));
    // `geometry = "organic"` in okabe-ito is unmapped and must NOT be marked in `fields_used`.
    let markup_chain_txt = std::fs::read_to_string(
        world
            .dir
            .join("works")
            .join(out2.work.as_deref().unwrap())
            .join("versions/1/chain.toml"),
    )
    .unwrap();
    let markup_chain: ChainFile = toml::from_str(&markup_chain_txt).unwrap();
    let graphic_de = markup_chain
        .design_entries
        .iter()
        .find(|de| de.part == "graphic")
        .unwrap_or_else(|| panic!("missing graphic design_entry in {markup_chain_txt}"));
    assert!(
        !graphic_de.fields_used.iter().any(|f| f == "geometry"),
        "unexpected geometry in fields_used: {:?}",
        graphic_de.fields_used
    );
    assert!(
        graphic_de.fields_used.iter().any(|f| f == "paint"),
        "expected paint in fields_used: {:?}\nchain:\n{markup_chain_txt}",
        graphic_de.fields_used
    );
    assert!(
        out2.not_followed.iter().any(|nf| nf.field == "projection"),
        "{:?}",
        out2.not_followed
    );
    assert!(
        out2.not_followed.iter().any(|nf| nf.category == "graphic"
            && nf.field == "geometry"
            && nf.reason.as_deref().is_some_and(|r| !r.is_empty())),
        "expected geometry=\"organic\" in not_followed with reason: {:?}",
        out2.not_followed
    );
    // Explicit label-backing = "none" keeps bare text cleanly without forcing a <rect id="cgsg-backing-*">.
    assert!(!svg2.contains("cgsg-backing-"), "{svg2}");
}

#[test]
fn cdsq_graphic_code_checks_run_and_model_checks_stay_open_unproven() {
    let world = World::new("cdsq-checks");
    let cdsq_dir = world.dir.join("cdsq");
    std::fs::create_dir_all(cdsq_dir.join("checks")).unwrap();
    std::fs::write(
        cdsq_dir.join("checks/graphic.toml"),
        r#"
contract = 1
category = "graphic"

[[check]]
field = "canvas-width"
who = "code"
how = "Check viewBox width."
measure = "layout.canvas_width"
tool = ""
kept = "Matches canvas-width."
reason = "dimensions"

[[check]]
field = "aspect"
who = "code"
how = "Check aspect."
measure = "image.aspect"
tool = ""
kept = "Matches aspect."
reason = "dimensions"

[[check]]
field = "mark-contrast-min"
who = "code"
how = "Check mark contrast."
measure = "colour.contrast"
tool = ""
kept = "Meets mark-contrast-min."
reason = "contrast"

[[check]]
field = "paint"
who = "model"
how = "Check paint craft quality."
ask = "Is paint consistent?"
kept = "Aligns."
reason = "off_style"

[[check]]
field = "character"
who = "model"
how = "Check character adjectives."
ask = "Does it fit character?"
kept = "Aligns."
reason = "off_style"
"#,
    )
    .unwrap();

    let bundle = json!({
        "contract": 1,
        "query": { "kind": "graphic.card" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "4444444444444444444444444444444444444444",
                "digest": "sha256:2222222222222222222222222222222222222222222222222222222222222222",
                "asked": "editorial",
                "resolved": "editorial",
                "about": "Editorial",
                "fields": [
                    { "id": "character", "value": ["crisp"], "level": "editorial", "about": "char" },
                    { "id": "paint", "value": "solid", "level": "editorial", "about": "paint" },
                    { "id": "canvas-width", "value": 640, "level": "editorial", "about": "cw" },
                    { "id": "aspect", "value": "16:9", "level": "editorial", "about": "aspect" },
                    { "id": "mark-contrast-min", "value": 3.0, "level": "editorial", "about": "contrast" }
                ],
                "words": [],
                "examples": []
            }
        }
    });
    let door = StaticDoor(bundle);
    let mut ord = make_order(
        KIND_CARD,
        json!({
            "title": "Editorial KPI",
            "number": { "value": "99.4%", "label": "uptime" },
            "rights": rights()
        }),
    );
    ord.entries
        .insert("graphic".to_owned(), "editorial".to_owned());
    ord.work = Some("cdsq-card".to_owned());
    let mut env = world.env(&ord, &door);
    env.cdsq = Some(cdsq_dir);

    let out = kit::run(&Graphics, &ord, &env).unwrap();
    assert_eq!(out.state, OrderState::Made, "{:?}", out.reasons);
    assert!(
        out.not_followed
            .iter()
            .any(|n| n.category == "graphic" && n.field == "character")
    );
    let chain_txt =
        std::fs::read_to_string(world.dir.join("works/cdsq-card/versions/1/chain.toml")).unwrap();
    let chain: ChainFile = toml::from_str(&chain_txt).unwrap();
    let check_entries: Vec<&cgs::chain::CheckEntry> = chain
        .step
        .iter()
        .filter_map(|s| match s {
            cgs::chain::Step::Check { checks, .. } => Some(checks.iter()),
            _ => None,
        })
        .flatten()
        .collect();
    for expected in [
        "cdsq.graphic.canvas-width",
        "cdsq.graphic.aspect",
        "cdsq.graphic.mark-contrast-min",
    ] {
        let entry = check_entries
            .iter()
            .find(|c| c.check == expected)
            .unwrap_or_else(|| panic!("missing {expected} in {check_entries:?}"));
        assert!(entry.passed, "{expected} did not pass: {entry:?}");
    }
    let info1 = world
        .store
        .info(out.creations[0].creation, VersionQuery::Latest)
        .unwrap();
    for expected in [
        "cdsq.graphic.canvas-width",
        "cdsq.graphic.aspect",
        "cdsq.graphic.mark-contrast-min",
    ] {
        assert!(
            !info1.unproven_checks.iter().any(|u| u.check == expected),
            "{expected} stayed unproven: {:?}",
            info1.unproven_checks
        );
    }
    // Model-judged field `paint` must remain open / unproven in chain open_checks or unproven_checks.
    assert!(
        chain
            .open_checks
            .iter()
            .any(|o| o.category == "graphic" && o.field == "paint")
            || info1
                .unproven_checks
                .iter()
                .any(|u| u.check.contains("paint")),
        "expected open/unproven model check for paint: open={:?}, unproven={:?}",
        chain.open_checks,
        info1.unproven_checks
    );

    // Verbatim cdsq/checks/graphic.toml who="code" with tool="" on a field NOT answered by CheckDecl::answers
    // stays open without running, whereas answered checks (`canvas-width`) are closed by CheckDecl::answers.
    let mut verbatim_ord = make_order(
        KIND_CARD,
        json!({
            "title": "Editorial KPI",
            "number": { "value": "99.4%", "label": "uptime" },
            "rights": rights()
        }),
    );
    verbatim_ord
        .entries
        .insert("graphic".to_owned(), "editorial".to_owned());
    let verbatim_cdsq = world.dir.join("cdsq-verbatim");
    std::fs::create_dir_all(verbatim_cdsq.join("checks")).unwrap();
    std::fs::write(
        verbatim_cdsq.join("checks/graphic.toml"),
        r#"
contract = 1
category = "graphic"

[[check]]
field = "canvas-width"
who = "code"
how = "Check viewBox width."
measure = "layout.canvas_width"
tool = ""
kept = "Matches canvas-width."
reason = "dimensions"

[[check]]
field = "whole"
who = "code"
how = "Unanswered whole-work code check."
measure = "layout.custom_unanswered"
tool = ""
kept = "Matches."
reason = "dimensions"
"#,
    )
    .unwrap();
    let mut env_verbatim = world.env(&verbatim_ord, &door);
    env_verbatim.cdsq = Some(verbatim_cdsq);
    let out_verbatim = kit::run(&Graphics, &verbatim_ord, &env_verbatim).unwrap();
    assert_eq!(out_verbatim.state, OrderState::Made);
    assert!(
        !out_verbatim
            .open_checks
            .iter()
            .any(|o| o.category == "graphic" && o.field == "canvas-width"),
        "expected answered canvas-width to leave open_checks: {:?}",
        out_verbatim.open_checks
    );
    assert!(
        out_verbatim
            .open_checks
            .iter()
            .any(|o| o.category == "graphic" && o.field == "whole"),
        "expected unanswered empty tool cdsq check in open_checks: {:?}",
        out_verbatim.open_checks
    );

    // Unprovable code check (`card` has no primary stroked mark) appears in out2.unproven_checks.
    let unproven_bundle = json!({
        "contract": 1,
        "query": { "kind": "graphic.card" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "4444444444444444444444444444444444444444",
                "digest": "sha256:2222222222222222222222222222222222222222222222222222222222222222",
                "asked": "editorial",
                "resolved": "editorial",
                "about": "Editorial",
                "fields": [
                    { "id": "stroke-width", "value": 2, "level": "editorial", "about": "sw" }
                ],
                "words": [],
                "examples": []
            }
        }
    });
    let unproven_door = StaticDoor(unproven_bundle);
    let mut ord2 = make_order(
        KIND_CARD,
        json!({
            "title": "Editorial KPI",
            "number": { "value": "99.4%", "label": "uptime" },
            "rights": rights()
        }),
    );
    ord2.entries
        .insert("graphic".to_owned(), "editorial".to_owned());
    let mut env2 = world.env(&ord2, &unproven_door);
    let unproven_cdsq = world.dir.join("cdsq-unproven");
    std::fs::create_dir_all(unproven_cdsq.join("checks")).unwrap();
    std::fs::write(
        unproven_cdsq.join("checks/graphic.toml"),
        r#"
contract = 1
category = "graphic"

[[check]]
field = "stroke-width"
who = "code"
how = "Check primary mark stroke-width."
measure = "stroke.width"
tool = ""
kept = "Matches."
reason = "defect"
"#,
    )
    .unwrap();
    env2.cdsq = Some(unproven_cdsq);
    let out2 = kit::run(&Graphics, &ord2, &env2).unwrap();
    assert_eq!(
        out2.state,
        OrderState::Made,
        "{:?}\n{}",
        out2.reasons,
        world.failure_summary()
    );
    assert!(
        out2.unproven_checks
            .iter()
            .any(|u| u.check == "cdsq.graphic.stroke-width"),
        "expected unproven stroke-width check: {:?}",
        out2.unproven_checks
    );

    // `polarity = "dark"` over a said light ground: the ground is the more exact word. The graphic
    // is light, its check passes, and the polarity is told.
    let bad_bundle = json!({
        "contract": 1,
        "query": { "kind": "graphic.card" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "look": {
                "piece": "cdsl",
                "commit": "5555555555555555555555555555555555555555",
                "digest": "sha256:3333333333333333333333333333333333333333333333333333333333333333",
                "asked": "contradictory",
                "resolved": "contradictory",
                "about": "Light colours claiming dark polarity",
                "fields": [
                    { "id": "polarity", "value": "dark", "level": "contradictory", "about": "pol" },
                    { "id": "ground", "value": "#ffffff", "level": "contradictory", "about": "bg" },
                    { "id": "surface", "value": "#f8fafc", "level": "contradictory", "about": "sf" },
                    { "id": "ink", "value": "#111827", "level": "contradictory", "about": "ink" }
                ],
                "words": [],
                "examples": []
            }
        }
    });
    let bad_door = StaticDoor(bad_bundle);
    let mut ord3 = make_order(
        KIND_CARD,
        json!({
            "title": "Contradictory polarity",
            "number": { "value": "10", "label": "items" },
            "rights": rights()
        }),
    );
    ord3.entries
        .insert("look".to_owned(), "contradictory".to_owned());
    let mut env3 = world.env(&ord3, &bad_door);
    let fail_cdsq = world.dir.join("cdsq-fail");
    std::fs::create_dir_all(fail_cdsq.join("checks")).unwrap();
    std::fs::write(
        fail_cdsq.join("checks/look.toml"),
        r#"
contract = 1
category = "look"

[[check]]
field = "polarity"
who = "code"
how = "Check rendered bg vs fg polarity."
measure = "colour.polarity"
tool = ""
kept = "Matches."
reason = "off_style"
"#,
    )
    .unwrap();
    env3.cdsq = Some(fail_cdsq);
    ord3.work = Some("cdsq-told-polarity".to_owned());
    let out3 = kit::run(&Graphics, &ord3, &env3).unwrap();
    let c3 = std::fs::read_to_string(
        world
            .dir
            .join("works/cdsq-told-polarity/versions/1/chain.toml"),
    )
    .unwrap_or_default();
    assert_eq!(out3.state, OrderState::Made, "{:?}\n{c3}", out3.reasons);
    assert!(
        out3.not_followed
            .iter()
            .any(|nf| nf.field == "polarity" && nf.reason.as_deref() != Some("")),
        "{:?}",
        out3.not_followed
    );
}

#[test]
fn group_header_space_steps_rgba_shadow_callout_chart_and_crowded_x_labels_render_cleanly() {
    let world = World::new("layout-tokens-and-labels");
    let empty_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.diagram" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [],
        "pieces": [],
        "rules": {},
        "provenance": {},
        "entries": {}
    }));

    // 1. Long group label wrapping single short node stays inside widened grect & canvas.
    let grp_ord = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "Auth flow",
            "groups": [{ "id": "auth", "label": "Authentication & Session Management" }],
            "nodes": [{ "id": "n1", "label": "Auth", "group": "auth" }],
            "edges": [],
            "rights": rights()
        }),
    );
    let grp_out = kit::run(&Graphics, &grp_ord, &world.env(&grp_ord, &empty_door)).unwrap();
    assert_eq!(grp_out.state, OrderState::Made, "{:?}", grp_out.reasons);
    assert!(
        grp_out
            .unproven_checks
            .iter()
            .all(|u| u.check == "g.phone_text"),
        "{:?}",
        grp_out.unproven_checks
    );
    let grp_svg = String::from_utf8(
        read_outputs(
            &world.store,
            grp_out.creations[0].creation,
            grp_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    assert!(grp_svg.contains("Authentication &amp; Session Management"));

    // 2. space-steps multiplier, rgba() CSS shadow, callout stroke-width check, and crowded categorical bar labels.
    let token_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "look": {
                "piece": "cdsl",
                "commit": "5555555555555555555555555555555555555555",
                "digest": "sha256:4444444444444444444444444444444444444444444444444444444444444444",
                "asked": "shadowed",
                "resolved": "shadowed",
                "about": "Shadow & steps",
                "fields": [
                    { "id": "elevation", "value": "hard-shadow", "level": "shadowed", "about": "elev" },
                    { "id": "shadow", "value": "0 4px 12px rgba(0, 0, 0, 0.25)", "level": "shadowed", "about": "shadow" },
                    { "id": "space-base", "value": 8, "level": "shadowed", "about": "sb" },
                    { "id": "space-steps", "value": [0.5, 1.5, 2.0], "level": "shadowed", "about": "ss" }
                ],
                "words": [],
                "examples": []
            },
            "graphic": {
                "piece": "cdsg",
                "commit": "4444444444444444444444444444444444444444",
                "digest": "sha256:5555555555555555555555555555555555555555555555555555555555555555",
                "asked": "callout",
                "resolved": "callout",
                "about": "Callout chart",
                "fields": [
                    { "id": "stroke-width", "value": 4, "level": "callout", "about": "sw" },
                    { "id": "label-placement", "value": "callout", "level": "callout", "about": "lp" },
                    { "id": "paint", "value": "outline", "level": "callout", "about": "paint" }
                ],
                "words": [],
                "examples": []
            }
        }
    }));

    // Verify space-steps multiplies space-base (0.5 * 8 = 4, 1.5 * 8 = 12) and rgba shadow is applied cleanly.
    let card_shadow_ord = make_order(
        KIND_CARD,
        json!({
            "title": "Shadow card",
            "text": "Spaced and shadowed.",
            "rights": rights()
        }),
    );
    let mut cs_ord = card_shadow_ord;
    cs_ord
        .entries
        .insert("look".to_owned(), "shadowed".to_owned());
    let cs_out = kit::run(&Graphics, &cs_ord, &world.env(&cs_ord, &token_door)).unwrap();
    assert_eq!(
        cs_out.state,
        OrderState::Made,
        "{:?}\n{}",
        cs_out.reasons,
        world.failure_summary()
    );
    let cs_svg = String::from_utf8(
        read_outputs(
            &world.store,
            cs_out.creations[0].creation,
            cs_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    assert!(
        cs_svg.contains("fill-opacity=\"0.251\"") || cs_svg.contains("fill-opacity=\"0.250\""),
        "{cs_svg}"
    );

    // Line chart with stroke-width=4 + callout + annotations passes cdsq stroke-width check (leaders tagged cgsg-leader-*).
    let cdsq_sw = world.dir.join("cdsq-sw");
    std::fs::create_dir_all(cdsq_sw.join("checks")).unwrap();
    std::fs::write(
        cdsq_sw.join("checks/graphic.toml"),
        r#"
contract = 1
category = "graphic"

[[check]]
field = "stroke-width"
who = "code"
how = "Check primary mark stroke-width."
measure = "stroke.width"
tool = ""
kept = "Matches."
reason = "defect"
"#,
    )
    .unwrap();
    let mut line_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "line",
            "title": "Callout stroke width",
            "takeaway": "Trend holds.",
            "series": [{
                "name": "Latency",
                "points": [{ "x": 0, "y": 12 }, { "x": 1, "y": 18 }, { "x": 2, "y": 15 }]
            }],
            "annotations": [{ "x": 1, "y": 18, "text": "Peak" }],
            "rights": rights()
        }),
    );
    line_ord
        .entries
        .insert("graphic".to_owned(), "callout".to_owned());
    let mut line_env = world.env(&line_ord, &token_door);
    line_env.cdsq = Some(cdsq_sw);
    let line_out = kit::run(&Graphics, &line_ord, &line_env).unwrap();
    assert_eq!(line_out.state, OrderState::Made, "{:?}", line_out.reasons);
    let line_svg = String::from_utf8(
        read_outputs(
            &world.store,
            line_out.creations[0].creation,
            line_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    assert!(line_svg.contains("id=\"cgsg-leader-"), "{line_svg}");

    // Crowded categorical bar x-labels rotate instead of being dropped.
    let cats = [
        "Authentication Service",
        "Authorization Policy",
        "Billing Settlement",
        "Customer Onboarding",
        "Document Ingestion",
        "Notification Worker",
        "Telemetry Collector",
        "Search Indexer",
    ];
    let points: Vec<Value> = cats
        .iter()
        .enumerate()
        .map(|(i, c)| json!({ "x": c, "y": (i + 1) * 10 }))
        .collect();
    let bar_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Requests by worker",
            "takeaway": "All eight services labelled.",
            "series": [{ "name": "Count", "points": points }],
            "rights": rights()
        }),
    );
    let bar_out = kit::run(&Graphics, &bar_ord, &world.env(&bar_ord, &empty_door)).unwrap();
    assert_eq!(
        bar_out.state,
        OrderState::Made,
        "{:?}\n{}",
        bar_out.reasons,
        world.failure_summary()
    );
    let bar_svg = String::from_utf8(
        read_outputs(
            &world.store,
            bar_out.creations[0].creation,
            bar_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    for c in cats {
        for word in c.split_whitespace() {
            assert!(
                bar_svg.contains(word),
                "missing crowded label word {word:?} for {c:?} in {bar_svg}"
            );
        }
    }
}

#[test]
fn neutral_look_passes_all_series_counts_fixes_curves_numbers_cards_diagrams_and_twelve_ordinary_briefs()
 {
    let world = World::new("order2-ordinary");
    let bundle_path = world.dir.join("bundle.json");
    write_bundle_file(&bundle_path, Map::new());
    let door = FileDoor::new(&bundle_path);

    // Seed an input PNG for photo-backed ordinary briefs.
    let pic_ord = make_order(
        KIND_ICON,
        json!({
            "name": "Target",
            "grid": 24,
            "shapes": [
                { "type": "rect", "id": "bg", "x": 2, "y": 2, "width": 20, "height": 20, "fill": true },
                { "type": "circle", "id": "dot", "cx": 12, "cy": 12, "r": 5, "fill": true, "accent": true }
            ],
            "rights": rights()
        }),
    );
    let pic_out = kit::run(&Graphics, &pic_ord, &world.env(&pic_ord, &door)).unwrap();
    let pic_info = world
        .store
        .info(pic_out.creations[0].creation, VersionQuery::Latest)
        .unwrap();
    let pic_desc = pic_info
        .outputs
        .iter()
        .find(|o| o.role == "png")
        .unwrap()
        .descriptor
        .clone();

    // 1. Neutral look must pass up to 6 series (and 1..=6 series) on both line and bar charts,
    // with straight segments (no invented smooth cubic curves without a description).
    for chart_kind in ["bar", "line", "area", "scatter"] {
        for count in 1..=6usize {
            let series: Vec<Value> = (0..count)
                .map(|i| {
                    let y0 = 15 + (i as i64) * 6;
                    let pts = if chart_kind == "scatter" {
                        json!([
                            { "x": 10 + (i as i64) * 3, "y": y0 },
                            { "x": 25 + (i as i64) * 3, "y": y0 + 8 },
                            { "x": 40 + (i as i64) * 3, "y": y0 + 3 }
                        ])
                    } else {
                        json!([
                            { "x": "Loop A", "y": y0 },
                            { "x": "Loop B", "y": y0 + 8 },
                            { "x": "Loop C", "y": y0 + 3 }
                        ])
                    };
                    json!({
                        "name": format!("Comparison Series {}", i + 1),
                        "highlight": i == 0,
                        "points": pts
                    })
                })
                .collect();
            let ord = make_order(
                KIND_CHART,
                json!({
                    "chart": chart_kind,
                    "title": format!("{count}-series {chart_kind} comparison"),
                    "takeaway": "All series pass neutral contrast and CVD checks.",
                    "yLabel": "points",
                    "narrowestWidth": 360,
                    "series": series,
                    "rights": rights()
                }),
            );
            let out = kit::run(&Graphics, &ord, &world.env(&ord, &door)).unwrap();
            assert_eq!(
                out.state,
                OrderState::Made,
                "{chart_kind} {count}: {:?}",
                out.reasons
            );
            assert!(
                out.unproven_checks.is_empty(),
                "{chart_kind} {count}: unexpected unproven checks {:?}",
                out.unproven_checks
            );
            let files = read_outputs(
                &world.store,
                out.creations[0].creation,
                out.creations[0].version,
            );
            let svg = std::str::from_utf8(&files["svg"]).unwrap();
            if chart_kind == "line" {
                // Straight segments without a curve-interpolation description: no <path ... C ...>
                assert!(
                    !svg.contains(" C "),
                    "{count}-series neutral line must be straight: {svg}"
                );
            }
        }
    }

    // 2. Five ordinary sample briefs + 7 more ordinary briefs (12 total).
    let mut made_refs = std::collections::BTreeMap::new();
    let twelve_briefs: Vec<(&str, &str, Value, bool)> = vec![
        // (1) Highlighted bars with grouped-from-10000 consistency (1,241 normalized beside 1103)
        (
            "bars-sample",
            KIND_CHART,
            json!({
                "chart": "bar",
                "title": "Ten ovens baked more than a hundred",
                "takeaway": "1,241 loaves against 1103, at a twelfth of the flour",
                "source": "Bakery log, 2026",
                "yLabel": "loaves in one week",
                "highlightX": ["10 ovens"],
                "series": [{
                    "name": "loaves",
                    "points": [
                        { "x": "1 oven", "y": 108 },
                        { "x": "10 ovens", "y": 1241, "label": "1,241" },
                        { "x": "100 ovens", "y": 1103 }
                    ]
                }],
                "rights": rights()
            }),
            false,
        ),
        // (2) KPI card with separate number, label, and delta (never brackets behind label)
        (
            "kpi-card",
            KIND_CARD,
            json!({
                "title": "Build time cut in half",
                "kicker": "BENCHMARK",
                "number": { "value": "48%", "label": "faster CI", "delta": "-19 s" },
                "text": "Incremental caching removed duplicate font scans across worker builds.",
                "source": "Runner logs",
                "rights": rights()
            }),
            false,
        ),
        // (3) Explaining how a program works (9-node diagram with groups and feedback edge)
        (
            "program-flow",
            KIND_DIAGRAM,
            json!({
                "title": "How an order becomes a work",
                "direction": "left-to-right",
                "groups": [
                    { "id": "in", "label": "What goes in" },
                    { "id": "check", "label": "Checked by" }
                ],
                "nodes": [
                    { "id": "order", "label": "Order in your words", "group": "in" },
                    { "id": "cds", "label": "Style, such as Ada", "group": "in" },
                    { "id": "cai", "label": "Model and its profile", "group": "in" },
                    { "id": "gen", "label": "Generator", "highlight": true },
                    { "id": "rough", "label": "Rough version" },
                    { "id": "code", "label": "Code", "group": "check" },
                    { "id": "critic", "label": "Fresh critic", "group": "check" },
                    { "id": "you", "label": "You choose" },
                    { "id": "work", "label": "Finished work" }
                ],
                "edges": [
                    { "from": "order", "to": "gen" },
                    { "from": "cds", "to": "gen" },
                    { "from": "cai", "to": "gen" },
                    { "from": "gen", "to": "rough" },
                    { "from": "rough", "to": "code" },
                    { "from": "rough", "to": "critic" },
                    { "from": "code", "to": "you" },
                    { "from": "critic", "to": "you" },
                    { "from": "you", "to": "work", "label": "yes" },
                    { "from": "you", "to": "gen", "label": "again, with a note" }
                ],
                "rights": rights()
            }),
            false,
        ),
        // (4) Four-series line chart
        (
            "four-lines",
            KIND_CHART,
            json!({
                "chart": "line",
                "title": "Deck ovens bake twice as much as stone",
                "takeaway": "The stone oven never went above 19 of 50",
                "yLabel": "loaves of 50",
                "series": [
                    { "name": "Stone", "highlight": true, "points": [{ "x": "Week A", "y": 18.75 }, { "x": "Week B", "y": 18 }, { "x": "Week C", "y": 14 }] },
                    { "name": "Deck 1", "points": [{ "x": "Week A", "y": 31 }, { "x": "Week B", "y": 40 }, { "x": "Week C", "y": 34 }] },
                    { "name": "Deck 2", "points": [{ "x": "Week A", "y": 38 }, { "x": "Week B", "y": 38 }, { "x": "Week C", "y": 41 }] },
                    { "name": "Deck 3", "points": [{ "x": "Week A", "y": 29 }, { "x": "Week B", "y": 41 }, { "x": "Week C", "y": 25 }] }
                ],
                "rights": rights()
            }),
            false,
        ),
        // (5) Check badge icon
        (
            "badge-icon",
            KIND_ICON,
            json!({
                "name": "Check badge",
                "grid": 24,
                "shapes": [
                    { "type": "circle", "id": "ring", "cx": 12, "cy": 12, "r": 9 },
                    { "type": "polygon", "id": "tick", "points": [[8, 12], [11, 15], [16, 9]], "closed": false, "accent": true }
                ],
                "rights": rights()
            }),
            false,
        ),
        // (6) A comparison (two-series grouped bars with narrowestWidth = 360)
        (
            "two-way-comparison",
            KIND_CHART,
            json!({
                "chart": "bar",
                "title": "Median parse latency fell across every size",
                "takeaway": "New scanner cuts 10 MB files by 62%",
                "yLabel": "ms",
                "narrowestWidth": 360,
                "series": [
                    { "name": "Before", "points": [{ "x": "10 KB", "y": 14 }, { "x": "1 MB", "y": 98 }, { "x": "10 MB", "y": 620 }] },
                    { "name": "After", "highlight": true, "points": [{ "x": "10 KB", "y": 7 }, { "x": "1 MB", "y": 38 }, { "x": "10 MB", "y": 235 }] }
                ],
                "rights": rights()
            }),
            false,
        ),
        // (7) Development over a year (12 monthly points + numbers >= 10,000 grouped from 10k)
        (
            "year-trend",
            KIND_CHART,
            json!({
                "chart": "area",
                "title": "Monthly active builds grew steadily over 2026",
                "takeaway": "Doubled from 8500 in Jan to 17,400 in Dec",
                "yLabel": "builds",
                "series": [{
                    "name": "Active builds",
                    "highlight": true,
                    "points": [
                        { "x": "Jan", "y": 8500 },
                        { "x": "Feb", "y": 9100 },
                        { "x": "Mar", "y": 9800 },
                        { "x": "Apr", "y": 10600 },
                        { "x": "May", "y": 11400 },
                        { "x": "Jun", "y": 12200 },
                        { "x": "Jul", "y": 12900 },
                        { "x": "Aug", "y": 13500 },
                        { "x": "Sep", "y": 14300 },
                        { "x": "Oct", "y": 15200 },
                        { "x": "Nov", "y": 16100 },
                        { "x": "Dec", "y": 17400 }
                    ]
                }],
                "rights": rights()
            }),
            false,
        ),
        // (8) Many categories with long names
        (
            "long-categories",
            KIND_CHART,
            json!({
                "chart": "bar",
                "title": "Queue wait time by pipeline stage",
                "takeaway": "Artifact upload and image scan dominate wall time",
                "yLabel": "seconds",
                "narrowestWidth": 360,
                "series": [{
                    "name": "p95 wait",
                    "points": [
                        { "x": "Source Checkout", "y": 4 },
                        { "x": "Dependency Resolve", "y": 19 },
                        { "x": "Incremental Compile", "y": 28 },
                        { "x": "Integration Suite", "y": 41 },
                        { "x": "Container Layer Build", "y": 53 },
                        { "x": "SBOM Verification", "y": 16 },
                        { "x": "Artifact Upload", "y": 64 }
                    ]
                }],
                "rights": rights()
            }),
            false,
        ),
        // (9) Tall top-to-bottom diagram (with narrowestWidth = 360 adapting flow!)
        (
            "tall-diagram",
            KIND_DIAGRAM,
            json!({
                "title": "Nightly verification steps",
                "direction": "left-to-right",
                "narrowestWidth": 360,
                "nodes": [
                    { "id": "fetch", "label": "Fetch pinned sources" },
                    { "id": "build", "label": "Compile release binary" },
                    { "id": "lint", "label": "Clippy & format" },
                    { "id": "test", "label": "Run full suite", "highlight": true },
                    { "id": "sign", "label": "Sign provenance" }
                ],
                "edges": [
                    { "from": "fetch", "to": "build" },
                    { "from": "build", "to": "lint" },
                    { "from": "lint", "to": "test" },
                    { "from": "test", "to": "sign" }
                ],
                "rights": rights()
            }),
            false,
        ),
        // (10) Picture with three callouts
        (
            "photo-three-callouts",
            KIND_MARKUP,
            json!({
                "title": "Key inspection zones",
                "picture": "picture",
                "narrowestWidth": 360,
                "items": [
                    { "type": "frame", "id": "housing", "x": 90, "y": 90, "width": 820, "height": 820, "label": "Outer housing", "color": "blue" },
                    { "type": "callout", "id": "seam", "at": [220, 220], "labelAt": [190, 90], "text": "Corner seal", "color": "orange" },
                    { "type": "callout", "id": "core", "at": [500, 500], "labelAt": [780, 320], "text": "Center sensor", "color": "pink" },
                    { "type": "callout", "id": "mount", "at": [500, 740], "labelAt": [760, 810], "text": "Base collar", "color": "success" }
                ],
                "rights": rights()
            }),
            true,
        ),
        // (11) Card without a number
        (
            "card-no-number",
            KIND_CARD,
            json!({
                "title": "Schema stays frozen once published",
                "kicker": "CONTRACT",
                "text": "Orders validate every field upfront and refuse unknown keys with concrete replacements before rendering starts.",
                "source": "Design note 04",
                "narrowestWidth": 360,
                "rights": rights()
            }),
            false,
        ),
        // (12) Scatter correlation chart
        (
            "scatter-correlation",
            KIND_CHART,
            json!({
                "chart": "scatter",
                "title": "Larger binaries spend longer in linking",
                "takeaway": "Debug symbols drive link duration above 40 MB",
                "xLabel": "artifact MB",
                "yLabel": "link s",
                "narrowestWidth": 420,
                "series": [
                    {
                        "name": "Strip off",
                        "highlight": true,
                        "points": [
                            { "x": 12, "y": 1.8 },
                            { "x": 28, "y": 3.4 },
                            { "x": 45, "y": 5.9 },
                            { "x": 64, "y": 8.6 }
                        ]
                    },
                    {
                        "name": "Strip on",
                        "points": [
                            { "x": 8, "y": 1.1 },
                            { "x": 18, "y": 2.0 },
                            { "x": 31, "y": 3.1 }
                        ]
                    }
                ],
                "rights": rights()
            }),
            false,
        ),
    ];

    for (name, kind, brief, needs_pic) in &twelve_briefs {
        let mut ord = make_order(kind, brief.clone());
        ord.work = Some((*name).to_owned());
        if *needs_pic {
            ord.inputs.push(cgs::noun::Input::Blob {
                role: "picture".to_owned(),
                descriptor: pic_desc.clone(),
            });
        }
        let out = kit::run(&Graphics, &ord, &world.env(&ord, &door)).unwrap();
        assert_eq!(out.state, OrderState::Made, "{name}: {:?}", out.reasons);
        made_refs.insert(*name, out.creations[0]);
        if brief.get("narrowestWidth").is_some() {
            assert!(
                out.unproven_checks.is_empty(),
                "{name}: unexpected unproven {:?}",
                out.unproven_checks
            );
        } else {
            // Only g.phone_text may stay unproven (and must report the minimum readable width) when narrowestWidth is omitted.
            assert!(
                out.unproven_checks
                    .iter()
                    .all(|u| u.check == "g.phone_text"),
                "{name}: unexpected unproven checks {:?}",
                out.unproven_checks
            );
            if let Some(phone_u) = out
                .unproven_checks
                .iter()
                .find(|u| u.check == "g.phone_text")
            {
                let note = phone_u.note.as_deref().unwrap_or("");
                assert!(note.contains("readable from"), "{name}: {note}");
            }
        }
    }

    // Specific contract checks on the rendered SVGs:
    // - bars-sample: single number format inside chart plot/series ("1241", "1103"), never mixed "1,241" beside "1103"
    let bars_files = read_outputs(
        &world.store,
        made_refs["bars-sample"].creation,
        made_refs["bars-sample"].version,
    );
    let bars_svg = std::str::from_utf8(&bars_files["svg"]).unwrap();
    let series_tail = bars_svg.split("<g id=\"mark-series-").nth(1).unwrap();
    assert!(!series_tail.contains("1,241"), "{bars_svg}");
    assert!(
        bars_svg.contains(">1241<") && bars_svg.contains(">1103<"),
        "{bars_svg}"
    );

    // - year-trend: when any number >= 10,000 is grouped, all numbers >= 1,000 are grouped ("5,000", "10,000", "15,000")
    let year_files = read_outputs(
        &world.store,
        made_refs["year-trend"].creation,
        made_refs["year-trend"].version,
    );
    let year_svg = std::str::from_utf8(&year_files["svg"]).unwrap();
    assert!(
        year_svg.contains(">5,000<") && !year_svg.contains(">5000<"),
        "{year_svg}"
    );
    assert!(
        year_svg.contains(">10,000<") && year_svg.contains(">15,000<"),
        "{year_svg}"
    );

    // - kpi-card: change is not in brackets behind label
    let card_files = read_outputs(
        &world.store,
        made_refs["kpi-card"].creation,
        made_refs["kpi-card"].version,
    );
    let card_svg = std::str::from_utf8(&card_files["svg"]).unwrap();
    assert!(!card_svg.contains("(-19 s)"), "{card_svg}");
    assert!(
        card_svg.contains("faster CI") && card_svg.contains("-19 s"),
        "{card_svg}"
    );

    // - program-flow: light surface boxes with clear border stroke (#f8fafc + stroke), highlighted filled
    let flow_files = read_outputs(
        &world.store,
        made_refs["program-flow"].creation,
        made_refs["program-flow"].version,
    );
    let flow_svg = std::str::from_utf8(&flow_files["svg"]).unwrap();
    assert!(flow_svg.contains("fill=\"#f8fafc\""), "{flow_svg}");

    // - tall-diagram: narrowestWidth = 360 adapted LTR flow into a vertical layout cleanly
    let tall_chain: ChainFile = toml::from_str(
        &std::fs::read_to_string(world.dir.join("works/tall-diagram/versions/1/chain.toml"))
            .unwrap(),
    )
    .unwrap();
    let tall_marks = tall_chain.marks.as_ref().unwrap();
    let node_y = |id: &str| match &tall_marks
        .items
        .iter()
        .find(|m| m.id == id)
        .unwrap()
        .position
    {
        cgs::noun::MarkPosition::Coords(c) => c[1],
        _ => panic!("expected coords"),
    };
    assert!(
        node_y("node.fetch") < node_y("node.sign"),
        "tall diagram should flow vertically for 360 px"
    );

    // - impossible narrowestWidth is refused naming the serviceable width
    let imp_ord = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "Too narrow",
            "narrowestWidth": 130,
            "nodes": [
                { "id": "a", "label": "VeryLongFirstParallelStepName" },
                { "id": "b", "label": "VeryLongSecondParallelStepName" },
                { "id": "c", "label": "VeryLongThirdParallelStepName" },
                { "id": "d", "label": "VeryLongFourthParallelStepName" }
            ],
            "edges": [],
            "rights": rights()
        }),
    );
    let imp_err = kit::run(&Graphics, &imp_ord, &world.env(&imp_ord, &door)).unwrap_err();
    assert!(
        imp_err.reason.contains("px") && imp_err.reason.contains("width"),
        "expected refusal with serviceable width: {imp_err:?}"
    );

    // - cardinal curve-interpolation emits C segments and never overshoots flat [1200, 1200] plateau
    let curve_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsg", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsg", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:4444444444444444444444444444444444444444444444444444444444444444",
                "asked": "cardinal",
                "resolved": "cardinal",
                "about": "Cardinal curve + grouped numbers",
                "fields": [
                    { "id": "curve-interpolation", "value": "cardinal", "level": "cardinal", "about": "ci" },
                    { "id": "number-format", "value": "grouped", "level": "cardinal", "about": "nf" }
                ],
                "words": [],
                "examples": [],
                "checks": []
            }
        }
    }));
    let mut curve_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "line",
            "title": "Smooth curve stays bounded on a plateau",
            "takeaway": "Plateau segments between 1,200 and 1,200 have flat control points.",
            "yLabel": "count",
            "narrowestWidth": 360,
            "series": [{
                "name": "load",
                "highlight": true,
                "points": [
                    { "x": "t0", "y": 0 },
                    { "x": "t1", "y": 1200 },
                    { "x": "t2", "y": 1200 },
                    { "x": "t3", "y": 0 }
                ]
            }],
            "rights": rights()
        }),
    );
    curve_ord
        .entries
        .insert("graphic".to_owned(), "cardinal".to_owned());
    let curve_out = kit::run(&Graphics, &curve_ord, &world.env(&curve_ord, &curve_door)).unwrap();
    assert_eq!(curve_out.state, OrderState::Made, "{:?}", curve_out.reasons);
    let curve_svg = String::from_utf8(
        read_outputs(
            &world.store,
            curve_out.creations[0].creation,
            curve_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    assert!(
        curve_svg.contains(" C "),
        "expected smooth curves: {curve_svg}"
    );
    assert!(
        curve_svg.contains(">1,200<"),
        "expected grouped format: {curve_svg}"
    );
    let d_start = curve_svg.find("d=\"M ").unwrap() + 3;
    let d_end = curve_svg[d_start..].find('"').unwrap() + d_start;
    let path_d = &curve_svg[d_start..d_end];
    // Extract the three C segments: plateau is the middle C segment (p1.y == p2.y), so cy1 == cy2 == p1.y.
    let segs: Vec<&str> = path_d.split(" C ").skip(1).collect();
    assert_eq!(segs.len(), 3, "{path_d}");
    let plateau: Vec<f64> = segs[1]
        .replace(',', " ")
        .split_whitespace()
        .map(|s| s.parse::<f64>().unwrap())
        .collect();
    assert!(
        (plateau[1] - plateau[5]).abs() < 0.01 && (plateau[3] - plateau[5]).abs() < 0.01,
        "plateau overshoot: {plateau:?}"
    );
}

#[test]
fn regressions_card_diagram_markup_chart_decimals_and_single_round() {
    let world = World::new("adv2");
    let door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {}
    }));

    // 1. KPI card with delta + wrapped multi-word num.label + narrowestWidth: 360 passes g.phone_text and never overflows bottom.
    let kpi_360 = make_order(
        KIND_CARD,
        json!({
            "title": "Build time cut in half",
            "kicker": "BENCHMARK",
            "narrowestWidth": 360,
            "number": { "value": "48%", "label": "much faster continuous integration pipeline runs", "delta": "-19 s" },
            "text": "Incremental caching removed duplicate font scans.",
            "source": "Runner logs",
            "rights": rights()
        }),
    );
    let kpi_out = kit::run(&Graphics, &kpi_360, &world.env(&kpi_360, &door)).unwrap();
    assert_eq!(
        kpi_out.state,
        OrderState::Made,
        "{:?}\n{}",
        kpi_out.reasons,
        world.failure_summary()
    );
    assert!(
        kpi_out.unproven_checks.is_empty(),
        "{:?}",
        kpi_out.unproven_checks
    );

    // 2. Diagram with groups + edge labels flipped to TopToBottom at narrowestWidth = 360 stays inside canvas without overlap,
    // and LeftToRight back-edge clears group container headers cleanly.
    let flow_top_360 = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "How an order becomes a work",
            "direction": "left-to-right",
            "narrowestWidth": 360,
            "groups": [
                { "id": "in", "label": "What goes in" },
                { "id": "check", "label": "Checked by" }
            ],
            "nodes": [
                { "id": "order", "label": "Order in your words", "group": "in" },
                { "id": "cds", "label": "Style, such as Ada", "group": "in" },
                { "id": "gen", "label": "Generator", "highlight": true },
                { "id": "rough", "label": "Rough version" },
                { "id": "code", "label": "Code", "group": "check" },
                { "id": "critic", "label": "Fresh critic", "group": "check" },
                { "id": "you", "label": "You choose" },
                { "id": "work", "label": "Finished work" }
            ],
            "edges": [
                { "from": "order", "to": "gen" },
                { "from": "cds", "to": "gen" },
                { "from": "gen", "to": "rough" },
                { "from": "rough", "to": "code" },
                { "from": "rough", "to": "critic" },
                { "from": "code", "to": "you" },
                { "from": "critic", "to": "you" },
                { "from": "you", "to": "work", "label": "yes" },
                { "from": "you", "to": "gen", "label": "again, with a note" }
            ],
            "rights": rights()
        }),
    );
    let flow_out = kit::run(&Graphics, &flow_top_360, &world.env(&flow_top_360, &door)).unwrap();
    assert_eq!(
        flow_out.state,
        OrderState::Made,
        "{:?}\n{}",
        flow_out.reasons,
        world.failure_summary()
    );
    assert!(
        flow_out.unproven_checks.is_empty(),
        "{:?}",
        flow_out.unproven_checks
    );

    // 3. Diagram with narrow width 720 px and narrowestWidth = 360 cleanly auto-bumps type_base (> 16 <= 34) without flipping type_base_explicit.
    let mid_diag = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "Three stage chain",
            "direction": "top-to-bottom",
            "narrowestWidth": 360,
            "nodes": [
                { "id": "a", "label": "Alpha" },
                { "id": "b", "label": "Beta" }
            ],
            "edges": [{ "from": "a", "to": "b" }],
            "rights": rights()
        }),
    );
    let mid_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.diagram" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [
            { "kind": "own", "source": "cdsg", "commit": "2222222222222222222222222222222222222222" },
            { "kind": "own", "source": "cdsl", "commit": "3333333333333333333333333333333333333333" }
        ],
        "pieces": [
            { "piece": "cdsg", "commit": "2222222222222222222222222222222222222222" },
            { "piece": "cdsl", "commit": "3333333333333333333333333333333333333333" }
        ],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:4444444444444444444444444444444444444444444444444444444444444444",
                "asked": "wide",
                "resolved": "wide",
                "about": "720px canvas",
                "fields": [
                    { "id": "canvas-width", "value": 720, "level": "wide", "about": "cw" }
                ],
                "words": [],
                "examples": [],
                "checks": []
            },
            "look": {
                "piece": "cdsl",
                "commit": "3333333333333333333333333333333333333333",
                "digest": "sha256:5555555555555555555555555555555555555555555555555555555555555555",
                "asked": "shadow",
                "resolved": "shadow",
                "about": "Hard shadow look",
                "fields": [
                    { "id": "elevation", "value": "hard-shadow", "level": "shadow", "about": "el" }
                ],
                "words": [],
                "examples": [],
                "checks": []
            }
        }
    }));
    let mut mid_ord = mid_diag;
    mid_ord
        .entries
        .insert("graphic".to_owned(), "wide".to_owned());
    mid_ord
        .entries
        .insert("look".to_owned(), "shadow".to_owned());
    let mid_out = kit::run(&Graphics, &mid_ord, &world.env(&mid_ord, &mid_door)).unwrap();
    assert_eq!(
        mid_out.state,
        OrderState::Made,
        "{:?}\n{}",
        mid_out.reasons,
        world.failure_summary()
    );
    assert!(
        mid_out.unproven_checks.is_empty(),
        "{:?}",
        mid_out.unproven_checks
    );
    let mid_svg = String::from_utf8(
        read_outputs(
            &world.store,
            mid_out.creations[0].creation,
            mid_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    assert!(
        mid_svg.contains("id=\"cgsg-elev-"),
        "expected hard-shadow elevation on OutlinedFill unhighlighted nodes: {mid_svg}"
    );

    // 3b. Neutral top-to-bottom diagram (unset canvas-width) wider than 640 px actually auto-bumps font > 16 px for narrowestWidth: 360.
    let wide_diag = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "Four-branch fanout stage",
            "direction": "top-to-bottom",
            "narrowestWidth": 360,
            "nodes": [
                { "id": "root", "label": "Start", "highlight": true },
                { "id": "b1", "label": "Check Alpha" },
                { "id": "b2", "label": "Check Beta" },
                { "id": "b3", "label": "Check Gamma" },
                { "id": "b4", "label": "Check Delta" }
            ],
            "edges": [
                { "from": "root", "to": "b1" },
                { "from": "root", "to": "b2" },
                { "from": "root", "to": "b3" },
                { "from": "root", "to": "b4" }
            ],
            "rights": rights()
        }),
    );
    let wd_out = kit::run(&Graphics, &wide_diag, &world.env(&wide_diag, &door)).unwrap();
    assert_eq!(
        wd_out.state,
        OrderState::Made,
        "{:?}\n{}",
        wd_out.reasons,
        world.failure_summary()
    );
    assert!(
        wd_out.unproven_checks.is_empty(),
        "{:?}",
        wd_out.unproven_checks
    );
    let wd_svg = String::from_utf8(
        read_outputs(
            &world.store,
            wd_out.creations[0].creation,
            wd_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    assert!(
        wd_svg.contains("font-size=\"2") || wd_svg.contains("font-size=\"19"),
        "expected bumped node font-size >= 19 px on widened diagram: {wd_svg}"
    );

    // 3c. Card footer ink-muted contrasted against card_fill (#cbd5e1 surface) rather than ground (#ffffff).
    let slate_door = |ink_muted: &str| {
        StaticDoor(json!({
            "contract": 1,
            "query": { "kind": "graphic.card" },
            "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
            "layers": [{ "kind": "own", "source": "cdsl", "commit": "3333333333333333333333333333333333333333" }],
            "pieces": [{ "piece": "cdsl", "commit": "3333333333333333333333333333333333333333" }],
            "rules": {},
            "provenance": {},
            "entries": {
                "look": {
                    "piece": "cdsl",
                    "commit": "3333333333333333333333333333333333333333",
                    "digest": "sha256:5555555555555555555555555555555555555555555555555555555555555555",
                    "asked": "slate",
                    "resolved": "slate",
                    "about": "Slate card surface with muted grey",
                    "fields": [
                        { "id": "ground", "value": "#ffffff", "level": "slate", "about": "g" },
                        { "id": "surface", "value": "#cbd5e1", "level": "slate", "about": "s" },
                        { "id": "ink-muted", "value": ink_muted, "level": "slate", "about": "im" }
                    ],
                    "words": [],
                    "examples": [],
                    "checks": []
                }
            }
        }))
    };
    let mut fc_ord = make_order(
        KIND_CARD,
        json!({
            "title": "Surface contrast check",
            "text": "Body text stays readable.",
            "source": "Logs",
            "narrowestWidth": 360,
            "rights": rights()
        }),
    );
    fc_ord.entries.insert("look".to_owned(), "slate".to_owned());
    // Two said colours that cannot be read on each other: the description contradicts itself.
    let grey = slate_door("#6b7280");
    let refused = kit::run(&Graphics, &fc_ord, &world.env(&fc_ord, &grey)).unwrap_err();
    assert!(
        refused
            .reason
            .contains("look.ink-muted (#6b7280) and look.surface (#cbd5e1)"),
        "{}",
        refused.reason
    );
    let footer_door = slate_door("#4b5563");
    let fc_out = kit::run(&Graphics, &fc_ord, &world.env(&fc_ord, &footer_door)).unwrap();
    assert_eq!(
        fc_out.state,
        OrderState::Made,
        "{:?}\n{}",
        fc_out.reasons,
        world.failure_summary()
    );

    // 4. Arrow-only markup with narrowestWidth = 200 and narrow canvas-width=600 + narrowestWidth=250 both pass g.phone_text.
    let pic_ord = make_order(KIND_CARD, json!({ "title": "Seed", "rights": rights() }));
    let pic_out = kit::run(&Graphics, &pic_ord, &world.env(&pic_ord, &door)).unwrap();
    let pic_desc = world
        .store
        .info(pic_out.creations[0].creation, VersionQuery::Latest)
        .unwrap()
        .outputs
        .into_iter()
        .find(|o| o.role == "png")
        .unwrap()
        .descriptor;

    let mut arrow_ord = make_order(
        KIND_MARKUP,
        json!({
            "title": "Gap pointer",
            "narrowestWidth": 200,
            "items": [{ "type": "arrow", "id": "arr", "from": [100, 100], "to": [700, 700], "label": "Gap", "color": "blue" }],
            "rights": rights()
        }),
    );
    arrow_ord.inputs.push(cgs::noun::Input::Blob {
        role: "picture".to_owned(),
        descriptor: pic_desc.clone(),
    });
    let arrow_out = kit::run(&Graphics, &arrow_ord, &world.env(&arrow_ord, &door)).unwrap();
    assert_eq!(
        arrow_out.state,
        OrderState::Made,
        "{:?}\n{}",
        arrow_out.reasons,
        world.failure_summary()
    );

    // 5. Scatter point label "1,241" uses grouped-from-10k ("1241") and decimals 0.001..0.005 & "1.235" keep precision.
    let scatter_fmt = make_order(
        KIND_CHART,
        json!({
            "chart": "scatter",
            "title": "Small steps and normalized labels",
            "takeaway": "Sub-percent deltas stay distinct",
            "yLabel": "rate",
            "narrowestWidth": 360,
            "series": [{
                "name": "s",
                "points": [
                    { "x": 10, "y": 1241, "label": "1,241" },
                    { "x": 20, "y": 1103 }
                ]
            }],
            "rights": rights()
        }),
    );
    let sf_out = kit::run(&Graphics, &scatter_fmt, &world.env(&scatter_fmt, &door)).unwrap();
    assert_eq!(sf_out.state, OrderState::Made, "{:?}", sf_out.reasons);
    let sf_svg = String::from_utf8(
        read_outputs(
            &world.store,
            sf_out.creations[0].creation,
            sf_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    assert!(
        sf_svg.contains(">1241<") && !sf_svg.contains(">1,241<"),
        "{sf_svg}"
    );
    let sf_chain_txt = std::fs::read_to_string(
        world
            .dir
            .join("works")
            .join(sf_out.work.as_deref().unwrap())
            .join("versions/1/chain.toml"),
    )
    .unwrap();
    let sf_chain: ChainFile = toml::from_str(&sf_chain_txt).unwrap();
    let pt_mark = sf_chain
        .marks
        .as_ref()
        .unwrap()
        .items
        .iter()
        .find(|m| m.id == "point.s.0")
        .unwrap();
    assert_eq!(pt_mark.words.as_deref(), Some("1241"), "{pt_mark:?}");

    let tiny_dec = make_order(
        KIND_CHART,
        json!({
            "chart": "line",
            "title": "Tiny decimal deltas stay readable",
            "takeaway": "0.004 is distinct from 0.001 and 1.235 keeps 3 decimals",
            "yLabel": "err",
            "narrowestWidth": 360,
            "series": [{
                "name": "rate",
                "points": [
                    { "x": "a", "y": 0.000001, "label": "0.000001" },
                    { "x": "b", "y": 0.004, "label": "0.004" },
                    { "x": "c", "y": 0.005, "label": "1.235" },
                    { "x": "d", "y": 0.9999999, "label": "0.9999999" }
                ]
            }],
            "rights": rights()
        }),
    );
    let td_out = kit::run(&Graphics, &tiny_dec, &world.env(&tiny_dec, &door)).unwrap();
    assert_eq!(td_out.state, OrderState::Made, "{:?}", td_out.reasons);
    let td_svg = String::from_utf8(
        read_outputs(
            &world.store,
            td_out.creations[0].creation,
            td_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    assert!(
        td_svg.contains(">0.000001<")
            && td_svg.contains(">0.004<")
            && td_svg.contains(">1.235<")
            && td_svg.contains(">0.9999999<"),
        "{td_svg}"
    );

    // 6. Impossible chart narrowestWidth: 150 refuses naming smallest serviceable width instead of ballooning font into g.text_fit failure.
    let imp_chart = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Too narrow",
            "takeaway": "Refused cleanly",
            "narrowestWidth": 150,
            "series": [{ "name": "s", "points": [{ "x": "A", "y": 10 }] }],
            "rights": rights()
        }),
    );
    let imp_err = kit::run(&Graphics, &imp_chart, &world.env(&imp_chart, &door)).unwrap_err();
    assert!(
        imp_err.reason.contains("smallest serviceable width"),
        "expected refusal naming serviceable width, got {imp_err:?}"
    );

    // 7. canvas-width=600 markup with narrowestWidth=250 enforces readable label_sz >= 23 px.
    let mut cw600_ord = make_order(
        KIND_MARKUP,
        json!({
            "title": "Narrow photo markup",
            "narrowestWidth": 250,
            "items": [{ "type": "callout", "id": "c1", "at": [300, 300], "labelAt": [600, 300], "text": "Inspect" }],
            "rights": rights()
        }),
    );
    cw600_ord.inputs.push(cgs::noun::Input::Blob {
        role: "picture".to_owned(),
        descriptor: pic_desc,
    });
    cw600_ord
        .entries
        .insert("graphic".to_owned(), "narrow".to_owned());
    let cw600_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.markup" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsg", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsg", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:4444444444444444444444444444444444444444444444444444444444444444",
                "asked": "narrow",
                "resolved": "narrow",
                "about": "600px canvas",
                "fields": [{ "id": "canvas-width", "value": 600, "level": "narrow", "about": "cw" }],
                "words": [],
                "examples": [],
                "checks": []
            }
        }
    }));
    let cw600_out = kit::run(&Graphics, &cw600_ord, &world.env(&cw600_ord, &cw600_door)).unwrap();
    assert_eq!(
        cw600_out.state,
        OrderState::Made,
        "{:?}\n{}",
        cw600_out.reasons,
        world.failure_summary()
    );

    // 8. Uneven numeric X [0, 1, 100] cardinal curve clamps c1.x/c2.x monotonically inside [p1.x, p2.x].
    let uneven_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsg", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsg", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:4444444444444444444444444444444444444444444444444444444444444444",
                "asked": "cardinal",
                "resolved": "cardinal",
                "about": "Cardinal curve",
                "fields": [{ "id": "curve-interpolation", "value": "cardinal", "level": "cardinal", "about": "ci" }],
                "words": [],
                "examples": [],
                "checks": []
            }
        }
    }));
    let mut uneven_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "line",
            "title": "Uneven X spacing",
            "takeaway": "Cardinal X control points never loop backward",
            "xLabel": "x",
            "yLabel": "y",
            "narrowestWidth": 360,
            "series": [{
                "name": "s",
                "points": [{ "x": 0, "y": 10 }, { "x": 1, "y": 40 }, { "x": 100, "y": 20 }]
            }],
            "rights": rights()
        }),
    );
    uneven_ord
        .entries
        .insert("graphic".to_owned(), "cardinal".to_owned());
    let uneven_out = kit::run(
        &Graphics,
        &uneven_ord,
        &world.env(&uneven_ord, &uneven_door),
    )
    .unwrap();
    assert_eq!(
        uneven_out.state,
        OrderState::Made,
        "{:?}",
        uneven_out.reasons
    );
    let uneven_svg = String::from_utf8(
        read_outputs(
            &world.store,
            uneven_out.creations[0].creation,
            uneven_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    let ud_start = uneven_svg.find("d=\"M ").unwrap() + 5;
    let ud_end = uneven_svg[ud_start..].find('"').unwrap() + ud_start;
    let ud_segs: Vec<&str> = uneven_svg[ud_start..ud_end].split(" C ").collect();
    let p0x: f64 = ud_segs[0]
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let seg1_nums: Vec<f64> = ud_segs[1]
        .replace(',', " ")
        .split_whitespace()
        .map(|s| s.parse().unwrap())
        .collect();
    assert!(
        seg1_nums[0] >= p0x - 0.01 && seg1_nums[2] <= seg1_nums[4] + 0.01,
        "{ud_segs:?}"
    );

    // 9. cgsg::corrects_itself() == false executes 1 round (verifies non-correction single round via tone rule on caller text).
    let mut single_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Single round fail",
            "takeaway": "Abandons once on an exclamation mark in the ordered text!",
            "series": [
                { "name": "A", "points": [{ "x": "X", "y": 10 }] },
                { "name": "B", "points": [{ "x": "X", "y": 20 }] }
            ],
            "rights": rights()
        }),
    );
    single_ord
        .entries
        .insert("tone".to_owned(), "no-exclaim".to_owned());
    let tiny_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdst", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdst", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "tone": {
                "piece": "cdst",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:4444444444444444444444444444444444444444444444444444444444444444",
                "asked": "no-exclaim",
                "resolved": "no-exclaim",
                "about": "No exclamation marks",
                "fields": [{ "id": "exclamation-marks", "value": "never", "level": "no-exclaim", "about": "excl" }],
                "words": [],
                "examples": [],
                "checks": []
            }
        }
    }));
    let single_out = kit::run(&Graphics, &single_ord, &world.env(&single_ord, &tiny_door)).unwrap();
    assert_eq!(single_out.state, OrderState::Abandoned);
    let mut round_events = 0usize;
    for ev in std::fs::read_dir(world.dir.join("outbox/events"))
        .unwrap()
        .flatten()
    {
        let txt = std::fs::read_to_string(ev.path()).unwrap();
        if txt.contains(&single_ord.order.to_string()) && txt.contains("cgs.round.judged") {
            round_events += 1;
        }
    }
    assert_eq!(
        round_events, 1,
        "cgsg must run only 1 round when corrects_itself() is false"
    );
}

#[test]
fn horizontal_bars_sort_biggest_first_and_respect_ordered_and_orientation() {
    let world = World::new("horiz-bars");
    let bundle_path = world.dir.join("bundle.json");
    write_bundle_file(&bundle_path, Map::new());
    let door = FileDoor::new(&bundle_path);

    // 1. Long categorical labels automatically flip to horizontal, names left, bars right, biggest first.
    let mut names_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Most time goes into reviewing",
            "takeaway": "Review takes three times as long as writing",
            "source": "Team log",
            "yLabel": "hours a week",
            "highlightX": ["Reviewing the results"],
            "series": [{
                "name": "hours",
                "points": [
                    { "x": "Writing the order", "y": 3.5 },
                    { "x": "Waiting for the first version", "y": 6 },
                    { "x": "Reviewing the results", "y": 11 },
                    { "x": "Asking for changes", "y": 4 },
                    { "x": "Publishing on every channel", "y": 2.5 }
                ]
            }],
            "rights": rights()
        }),
    );
    names_ord.work = Some("horiz-names".to_owned());
    let out = kit::run(&Graphics, &names_ord, &world.env(&names_ord, &door)).unwrap();
    assert_eq!(out.state, OrderState::Made, "{:?}", out.reasons);
    let chain: ChainFile = toml::from_str(
        &std::fs::read_to_string(world.dir.join("works/horiz-names/versions/1/chain.toml"))
            .unwrap(),
    )
    .unwrap();
    let marks = chain.marks.as_ref().unwrap();
    let coords = |id: &str| -> Vec<i64> {
        let m = marks
            .items
            .iter()
            .find(|m| m.id == id)
            .unwrap_or_else(|| panic!("missing mark {id} in {:?}", marks.items));
        match &m.position {
            cgs::noun::MarkPosition::Coords(c) => c.clone(),
            _ => panic!("expected coords for {id}"),
        }
    };
    let y_rev = coords("bar.hours.Reviewing the results")[1];
    let y_wait = coords("bar.hours.Waiting for the first version")[1];
    let y_ask = coords("bar.hours.Asking for changes")[1];
    let y_write = coords("bar.hours.Writing the order")[1];
    let y_pub = coords("bar.hours.Publishing on every channel")[1];
    assert!(
        y_rev < y_wait && y_wait < y_ask && y_ask < y_write && y_write < y_pub,
        "expected biggest-first top-to-bottom: rev={y_rev} wait={y_wait} ask={y_ask} write={y_write} pub={y_pub}"
    );
    assert!(
        coords("bar.hours.Reviewing the results")[2]
            > coords("bar.hours.Waiting for the first version")[2]
            && coords("bar.hours.Waiting for the first version")[2]
                > coords("bar.hours.Publishing on every channel")[2],
        "expected horizontal bar widths proportional to value"
    );

    // 2. Meaningful time order (months) preserves sequence even when laid horizontally.
    let mut time_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Long month names stay chronological",
            "takeaway": "Peak fell in March while summer stayed quiet",
            "series": [{
                "name": "builds",
                "points": [
                    { "x": "January", "y": 40 },
                    { "x": "February", "y": 75 },
                    { "x": "March", "y": 190 },
                    { "x": "April", "y": 85 },
                    { "x": "May", "y": 55 },
                    { "x": "June", "y": 30 },
                    { "x": "July", "y": 25 },
                    { "x": "August", "y": 28 }
                ]
            }],
            "rights": rights()
        }),
    );
    time_ord.work = Some("horiz-months".to_owned());
    let t_out = kit::run(&Graphics, &time_ord, &world.env(&time_ord, &door)).unwrap();
    assert_eq!(t_out.state, OrderState::Made, "{:?}", t_out.reasons);
    let t_chain: ChainFile = toml::from_str(
        &std::fs::read_to_string(world.dir.join("works/horiz-months/versions/1/chain.toml"))
            .unwrap(),
    )
    .unwrap();
    let t_marks = t_chain.marks.as_ref().unwrap();
    let t_y = |id: &str| match &t_marks.items.iter().find(|m| m.id == id).unwrap().position {
        cgs::noun::MarkPosition::Coords(c) => c[1],
        _ => panic!("expected coords"),
    };
    assert!(
        t_y("bar.builds.January") < t_y("bar.builds.February")
            && t_y("bar.builds.February") < t_y("bar.builds.March"),
        "expected chronological month order preserved"
    );

    // 3. Explicit orientation = "horizontal" + ordered = true on short categories.
    let mut exp_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "orientation": "horizontal",
            "ordered": true,
            "title": "Explicit horizontal bars keep order",
            "takeaway": "Beta leads while Alpha starts smaller",
            "series": [{
                "name": "score",
                "points": [
                    { "x": "Alpha", "y": 20 },
                    { "x": "Beta", "y": 90 }
                ]
            }],
            "rights": rights()
        }),
    );
    exp_ord.work = Some("horiz-explicit".to_owned());
    let e_out = kit::run(&Graphics, &exp_ord, &world.env(&exp_ord, &door)).unwrap();
    assert_eq!(e_out.state, OrderState::Made, "{:?}", e_out.reasons);
    let e_chain: ChainFile = toml::from_str(
        &std::fs::read_to_string(world.dir.join("works/horiz-explicit/versions/1/chain.toml"))
            .unwrap(),
    )
    .unwrap();
    let e_marks = e_chain.marks.as_ref().unwrap();
    let e_coords = |id: &str| match &e_marks.items.iter().find(|m| m.id == id).unwrap().position {
        cgs::noun::MarkPosition::Coords(c) => c.clone(),
        _ => panic!("expected coords"),
    };
    let m_a = e_coords("bar.score.Alpha");
    let m_b = e_coords("bar.score.Beta");
    assert!(m_a[1] < m_b[1], "ordered=true must keep Alpha above Beta");
    assert!(
        m_b[2] > m_a[2] * 3,
        "horizontal bars must scale width by value"
    );

    // 4. Horizontal bars render brief.annotations with mark-annotation-* and negative bars keep labels in gutter.
    let mut ann_neg_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "orientation": "horizontal",
            "title": "Latency delta and bottleneck",
            "takeaway": "Reviewing results is the bottleneck while Release A regressed.",
            "series": [{
                "name": "delta",
                "highlight": true,
                "points": [
                    { "x": "Release A", "y": -10 },
                    { "x": "Reviewing the results", "y": 11 },
                    { "x": "Release B", "y": 20 }
                ]
            }],
            "annotations": [{ "x": "Reviewing the results", "y": 11, "text": "Bottleneck" }],
            "rights": rights()
        }),
    );
    ann_neg_ord.work = Some("horiz-ann-neg".to_owned());
    let an_out = kit::run(&Graphics, &ann_neg_ord, &world.env(&ann_neg_ord, &door)).unwrap();
    assert_eq!(an_out.state, OrderState::Made, "{:?}", an_out.reasons);
    let an_files = read_outputs(
        &world.store,
        an_out.creations[0].creation,
        an_out.creations[0].version,
    );
    let an_svg = std::str::from_utf8(&an_files["svg"]).unwrap();
    assert!(an_svg.contains("mark-annotation-0"), "{an_svg}");
    assert!(an_svg.contains(">Bottleneck<"), "{an_svg}");
    let an_chain: ChainFile = toml::from_str(
        &std::fs::read_to_string(world.dir.join("works/horiz-ann-neg/versions/1/chain.toml"))
            .unwrap(),
    )
    .unwrap();
    assert!(
        an_chain
            .marks
            .as_ref()
            .unwrap()
            .items
            .iter()
            .any(|m| m.id == "annotation.0"),
        "{:?}",
        an_chain.marks
    );
}

#[test]
fn tall_diagram_with_skip_fork_and_return_aligns_chains_and_avoids_label_and_line_crossings() {
    let world = World::new("tall-skip-fork-return");
    let bundle_path = world.dir.join("bundle.json");
    write_bundle_file(&bundle_path, Map::new());
    let door = FileDoor::new(&bundle_path);

    // 1. Exact tall.json shape: fork under raw, merge at cut, skip edge raw -> clip ("picture").
    let mut tall_ord = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "From recording to clip",
            "direction": "top-to-bottom",
            "narrowestWidth": 360,
            "nodes": [
                { "id": "live", "label": "Live meeting" },
                { "id": "raw", "label": "Raw recording", "highlight": true },
                { "id": "text", "label": "Transcript" },
                { "id": "sound", "label": "Clean sound" },
                { "id": "cut", "label": "Cut list" },
                { "id": "clip", "label": "Clip" },
                { "id": "post", "label": "Published" }
            ],
            "edges": [
                { "from": "live", "to": "raw" },
                { "from": "raw", "to": "text" },
                { "from": "raw", "to": "sound" },
                { "from": "text", "to": "cut" },
                { "from": "sound", "to": "cut" },
                { "from": "raw", "to": "clip", "label": "picture" },
                { "from": "cut", "to": "clip" },
                { "from": "clip", "to": "post" }
            ],
            "rights": rights()
        }),
    );
    tall_ord.work = Some("tall-skip".to_owned());
    let out = kit::run(&Graphics, &tall_ord, &world.env(&tall_ord, &door)).unwrap();
    assert_eq!(out.state, OrderState::Made, "{:?}", out.reasons);
    assert!(
        out.unproven_checks.is_empty(),
        "unexpected unproven checks: {:?}",
        out.unproven_checks
    );
    let chain: ChainFile = toml::from_str(
        &std::fs::read_to_string(world.dir.join("works/tall-skip/versions/1/chain.toml")).unwrap(),
    )
    .unwrap();
    let marks = chain.marks.as_ref().unwrap();
    let coords = |id: &str| -> Vec<i64> {
        match &marks.items.iter().find(|m| m.id == id).unwrap().position {
            cgs::noun::MarkPosition::Coords(c) => c.clone(),
            _ => panic!("expected coords"),
        }
    };
    let cx = |id: &str| {
        let c = coords(&format!("node.{id}"));
        c[0] as f64 + 0.5 * c[2] as f64
    };
    let c_raw = cx("raw");
    for chain_id in ["live", "cut", "clip", "post"] {
        assert!(
            (cx(chain_id) - c_raw).abs() <= 1.0,
            "{chain_id} center {} drifted from raw center {c_raw}",
            cx(chain_id)
        );
    }
    // Check skipping edge raw -> clip routes strictly on the outer side outside sound/text in rendered SVG.
    let files = read_outputs(
        &world.store,
        out.creations[0].creation,
        out.creations[0].version,
    );
    let svg = String::from_utf8(files["svg"].clone()).unwrap();
    let doc = usvg::roxmltree::Document::parse(&svg).unwrap();
    let skip_path_d = doc
        .descendants()
        .find(|n| n.attribute("data-mark") == Some("edge.raw-to-clip"))
        .and_then(|g| g.descendants().find(|n| n.has_tag_name("path")))
        .and_then(|p| p.attribute("d"))
        .unwrap();
    let mut path_xs = Vec::new();
    let tokens: Vec<f64> = skip_path_d
        .replace(['M', 'L', 'Q', 'C', ','], " ")
        .split_whitespace()
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    for pair in tokens.as_chunks::<2>().0 {
        path_xs.push(pair[0]);
    }
    let sound_c = coords("node.sound");
    let text_c = coords("node.text");
    let sound_r = (sound_c[0] + sound_c[2]) as f64;
    let text_l = text_c[0] as f64;
    assert!(
        path_xs.iter().any(|&x| x > sound_r + 4.0) || path_xs.iter().any(|&x| x < text_l - 4.0),
        "skipping edge must detour outside intermediate fork nodes: d={skip_path_d}, text_l={text_l}, sound_r={sound_r}"
    );

    // 2. Simultaneous skip + fork + return in all 4 directions passes cleanly without label/crossing faults.
    for dir in [
        "top-to-bottom",
        "left-to-right",
        "bottom-to-top",
        "right-to-left",
    ] {
        let complex = make_order(
            KIND_DIAGRAM,
            json!({
                "title": format!("Skip fork return ({dir})"),
                "direction": dir,
                "nodes": [
                    { "id": "in", "label": "Input" },
                    { "id": "prep", "label": "Prepare", "highlight": true },
                    { "id": "left", "label": "Branch A" },
                    { "id": "right", "label": "Branch B" },
                    { "id": "join", "label": "Join" },
                    { "id": "done", "label": "Publish" }
                ],
                "edges": [
                    { "from": "in", "to": "prep" },
                    { "from": "prep", "to": "left" },
                    { "from": "prep", "to": "right" },
                    { "from": "left", "to": "join" },
                    { "from": "right", "to": "join" },
                    { "from": "prep", "to": "join", "label": "fast path" },
                    { "from": "join", "to": "done", "label": "ok" },
                    { "from": "join", "to": "prep", "label": "retry" }
                ],
                "rights": rights()
            }),
        );
        let cout = kit::run(&Graphics, &complex, &world.env(&complex, &door)).unwrap();
        assert_eq!(cout.state, OrderState::Made, "{dir}: {:?}", cout.reasons);

        // 3. Branch-skip topology: a -> {b_left, b_right} -> c -> d with b_left -> d + return d -> a
        let branch_skip = make_order(
            KIND_DIAGRAM,
            json!({
                "title": format!("Branch skip ({dir})"),
                "direction": dir,
                "nodes": [
                    { "id": "a", "label": "Start" },
                    { "id": "b_left", "label": "Fast lane" },
                    { "id": "b_right", "label": "Full check", "highlight": true },
                    { "id": "c", "label": "Audit" },
                    { "id": "d", "label": "Ship" }
                ],
                "edges": [
                    { "from": "a", "to": "b_left" },
                    { "from": "a", "to": "b_right" },
                    { "from": "b_right", "to": "c" },
                    { "from": "c", "to": "d" },
                    { "from": "b_left", "to": "d", "label": "bypass" },
                    { "from": "d", "to": "a", "label": "recheck" }
                ],
                "rights": rights()
            }),
        );
        let bout = kit::run(&Graphics, &branch_skip, &world.env(&branch_skip, &door)).unwrap();
        assert_eq!(
            bout.state,
            OrderState::Made,
            "branch {dir}: {:?}",
            bout.reasons
        );

        // 4. Grouped topology with dual distinct-span skips (0->2, 0->3) and return (3->0).
        let grouped_dual = make_order(
            KIND_DIAGRAM,
            json!({
                "title": format!("Dual skip ({dir})"),
                "direction": dir,
                "groups": [{ "id": "core", "label": "Core validation stage" }],
                "nodes": [
                    { "id": "s0", "label": "Ingest" },
                    { "id": "s1", "label": "Parse", "group": "core" },
                    { "id": "s2", "label": "Verify", "group": "core", "highlight": true },
                    { "id": "s3", "label": "Publish" }
                ],
                "edges": [
                    { "from": "s0", "to": "s1" },
                    { "from": "s1", "to": "s2" },
                    { "from": "s2", "to": "s3" },
                    { "from": "s0", "to": "s2", "label": "cache hit" },
                    { "from": "s0", "to": "s3", "label": "bypass" },
                    { "from": "s3", "to": "s0", "label": "refresh" }
                ],
                "rights": rights()
            }),
        );
        let gout = kit::run(&Graphics, &grouped_dual, &world.env(&grouped_dual, &door)).unwrap();
        assert_eq!(
            gout.state,
            OrderState::Made,
            "grouped {dir}: {:?}",
            gout.reasons
        );
    }
}

#[test]
fn kpi_card_places_number_and_delta_side_by_side_when_room_allows() {
    let world = World::new("card-side-by-side");
    let bundle_path = world.dir.join("bundle.json");
    write_bundle_file(&bundle_path, Map::new());
    let door = FileDoor::new(&bundle_path);

    let card_ord = make_order(
        KIND_CARD,
        json!({
            "title": "Build time cut in half",
            "kicker": "BENCHMARK",
            "number": { "value": "48%", "label": "faster CI", "delta": "-19 s" },
            "text": "Incremental caching removed duplicate font scans across worker builds.",
            "source": "Runner logs",
            "rights": rights()
        }),
    );
    let out = kit::run(&Graphics, &card_ord, &world.env(&card_ord, &door)).unwrap();
    assert_eq!(out.state, OrderState::Made, "{:?}", out.reasons);
    let files = read_outputs(
        &world.store,
        out.creations[0].creation,
        out.creations[0].version,
    );
    let svg = String::from_utf8(files["svg"].clone()).unwrap();
    let fonts = crate::common::test_fonts();
    let opt = usvg::Options::default();
    let res = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver::default(),
        font: &fonts,
    };
    let tree = usvg::Tree::from_str(&svg, &opt, &res).unwrap();
    fn find_bboxes(
        group: &usvg::Group,
        in_num: bool,
        num_rect: &mut Option<usvg::Rect>,
        pill_rect: &mut Option<usvg::Rect>,
    ) {
        for ch in group.children() {
            match ch {
                usvg::Node::Group(g) => {
                    find_bboxes(g, in_num || g.id() == "mark-number", num_rect, pill_rect);
                }
                usvg::Node::Text(t) if in_num => {
                    let txt: String = t.chunks().iter().map(|c| c.text()).collect();
                    if txt.contains("48%") {
                        *num_rect = Some(t.abs_bounding_box());
                    }
                }
                usvg::Node::Path(p) if in_num => {
                    *pill_rect = p.abs_bounding_box();
                }
                _ => {}
            }
        }
    }
    let mut num_rect = None;
    let mut pill_rect = None;
    find_bboxes(tree.root(), false, &mut num_rect, &mut pill_rect);
    let nr = num_rect.expect("missing 48% text bbox");
    let pr = pill_rect.expect("missing -19 s pill bbox");
    assert!(
        pr.x() > nr.right() + 4.0 && pr.y() < nr.bottom() && pr.bottom() > nr.y(),
        "expected delta pill beside 48%: num={nr:?}, pill={pr:?}"
    );
}

fn trial_door(piece: &str, category: &str, name: &str, raw_toml: &str) -> StaticDoor {
    let mut entries = Map::new();
    entries.insert(
        category.to_owned(),
        entry_from_toml(piece, category, name, raw_toml),
    );
    StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": entries
    }))
}

#[test]
fn trial_descriptions_on_ordinary_orders_pass_and_show_style() {
    let world = World::new("ordinary-trials");
    let studio_toml = include_str!("fixtures/trials/look/studio-matte-explainer.toml");
    let dark_toml = include_str!("fixtures/trials/look/dark-glass-hud.toml");
    let okabe_toml = include_str!("fixtures/trials/graphic/okabe-ito-video-markup-overlay.toml");

    // 1. look/studio-matte-explainer on ordinary diagram (exercises shadow filter contrast exclusion)
    let flow_order_val: Value =
        serde_json::from_str(include_str!("../../orders/03-flow-order-loop.json")).unwrap();
    let mut flow_ord: cgs::noun::Order = serde_json::from_value(flow_order_val).unwrap();
    flow_ord.work = Some("trial-studio-flow".to_owned());
    flow_ord
        .entries
        .insert("look".to_owned(), "studio-matte-explainer".to_owned());
    let studio_door = trial_door("cdsl", "look", "studio-matte-explainer", studio_toml);
    let flow_out = kit::run(&Graphics, &flow_ord, &world.env(&flow_ord, &studio_door)).unwrap();
    assert_eq!(flow_out.state, OrderState::Made, "{:?}", flow_out.reasons);
    let flow_files = read_outputs(
        &world.store,
        flow_out.creations[0].creation,
        flow_out.creations[0].version,
    );
    let flow_svg = std::str::from_utf8(&flow_files["svg"]).unwrap();
    assert!(flow_svg.contains("#ece9e2"), "{flow_svg}");
    assert!(flow_svg.contains("cgsg-elev-shadow"), "{flow_svg}");

    // 2. look/studio-matte-explainer on ordinary dual-series area chart
    let area_val: Value =
        serde_json::from_str(include_str!("../../orders/08-year-area-dual.json")).unwrap();
    let mut area_ord: cgs::noun::Order = serde_json::from_value(area_val).unwrap();
    area_ord.work = Some("trial-studio-area".to_owned());
    area_ord
        .entries
        .insert("look".to_owned(), "studio-matte-explainer".to_owned());
    let area_out = kit::run(&Graphics, &area_ord, &world.env(&area_ord, &studio_door)).unwrap();
    assert_eq!(area_out.state, OrderState::Made, "{:?}", area_out.reasons);
    let area_files = read_outputs(
        &world.store,
        area_out.creations[0].creation,
        area_out.creations[0].version,
    );
    let area_svg = std::str::from_utf8(&area_files["svg"]).unwrap();
    assert!(area_svg.contains("#ece9e2"), "{area_svg}");
    assert!(area_svg.contains("Noto Sans Mono"), "{area_svg}");

    // 3. look/dark-glass-hud on ordinary KPI card + skip/fork/return diagram
    let dark_door = trial_door("cdsl", "look", "dark-glass-hud", dark_toml);
    let card_val: Value =
        serde_json::from_str(include_str!("../../orders/02-card-kpi-side-by-side.json")).unwrap();
    let mut card_ord: cgs::noun::Order = serde_json::from_value(card_val).unwrap();
    card_ord.work = Some("trial-dark-card".to_owned());
    card_ord
        .entries
        .insert("look".to_owned(), "dark-glass-hud".to_owned());
    let card_out = kit::run(&Graphics, &card_ord, &world.env(&card_ord, &dark_door)).unwrap();
    assert_eq!(card_out.state, OrderState::Made, "{:?}", card_out.reasons);
    let card_files = read_outputs(
        &world.store,
        card_out.creations[0].creation,
        card_out.creations[0].version,
    );
    let card_svg = std::str::from_utf8(&card_files["svg"]).unwrap();
    assert!(card_svg.contains("#1c1d1f"), "{card_svg}");

    let diag_val: Value = serde_json::from_str(include_str!(
        "../../orders/18-diagram-skip-fork-return-ttb.json"
    ))
    .unwrap();
    let mut diag_ord: cgs::noun::Order = serde_json::from_value(diag_val).unwrap();
    diag_ord.work = Some("trial-dark-diagram".to_owned());
    diag_ord
        .entries
        .insert("look".to_owned(), "dark-glass-hud".to_owned());
    let diag_out = kit::run(&Graphics, &diag_ord, &world.env(&diag_ord, &dark_door)).unwrap();
    assert_eq!(diag_out.state, OrderState::Made, "{:?}", diag_out.reasons);

    // 4. graphic/okabe-ito-video-markup-overlay over studio-matte flow SVG (exercises opaque arrowhead halo + mixed-bg text halo)
    let okabe_door = trial_door(
        "cdsg",
        "graphic",
        "okabe-ito-video-markup-overlay",
        okabe_toml,
    );
    let flow_svg_blob = world
        .store
        .put_blob(&flow_files["svg"], "image/svg+xml")
        .expect("store flow svg blob");
    let mut markup_ord = make_order(
        KIND_MARKUP,
        json!({
            "title": "Annotated workflow zones",
            "picture": "picture",
            "items": [
                { "type": "frame", "id": "box", "x": 20, "y": 290, "width": 165, "height": 620, "label": "Inputs", "color": "blue" },
                { "type": "arrow", "id": "loop", "from": [720, 260], "to": [265, 610], "color": "orange", "label": "Revision path" },
                { "type": "callout", "id": "gate", "at": [620, 620], "labelAt": [720, 820], "text": "Quality gate", "color": "yellow" }
            ],
            "rights": rights()
        }),
    );
    markup_ord.work = Some("trial-okabe-markup".to_owned());
    markup_ord.entries.insert(
        "graphic".to_owned(),
        "okabe-ito-video-markup-overlay".to_owned(),
    );
    markup_ord.inputs.push(cgs::noun::Input::Blob {
        role: "picture".to_owned(),
        descriptor: flow_svg_blob,
    });
    let markup_out =
        kit::run(&Graphics, &markup_ord, &world.env(&markup_ord, &okabe_door)).unwrap();
    assert_eq!(
        markup_out.state,
        OrderState::Made,
        "{:?}",
        markup_out.reasons
    );
    assert!(
        markup_out
            .not_followed
            .iter()
            .any(|nf| nf.field == "geometry" && nf.reason.is_some()),
        "{:?}",
        markup_out.not_followed
    );
    let markup_files = read_outputs(
        &world.store,
        markup_out.creations[0].creation,
        markup_out.creations[0].version,
    );
    let markup_svg = std::str::from_utf8(&markup_files["svg"]).unwrap();
    assert!(markup_svg.contains("#d55e00"), "{markup_svg}");
    assert!(markup_svg.contains("cgsg-halo-3"), "{markup_svg}");
}

#[test]
fn cdsq_look_whole_checks_and_solid_icon_over_fill_and_style_not_followed() {
    let world = World::new("look-whole-icon-and-not-followed");

    // 1. Solid dark-polarity icon with overlapping open accent tick over solid circle (04-icon-check-badge.json pattern).
    let solid_icon_toml = r##"
contract = 1
about = "Solid dark icon with 4.5:1 mark contrast."
state = "draft"

[fields]
geometry = "geometric"
paint = "solid"
stroke-width = 3
radius = 12
colour-strategy = "two-tone"
polarity = "dark"
canvas-ground = "look-surface"
mark-contrast-min = 4.5
canvas-width = 96
aspect = "1:1"
padding = 12
"##;
    let icon_val: Value =
        serde_json::from_str(include_str!("../../orders/04-icon-check-badge.json")).unwrap();
    let mut icon_ord: cgs::noun::Order = serde_json::from_value(icon_val).unwrap();
    icon_ord.work = Some("solid-check-badge".to_owned());
    let mut icon_entries = Map::new();
    let mut g_icon = entry_from_toml("cdsg", "graphic", "solid-dark-icon", solid_icon_toml);
    g_icon["references"] = json!({
        "look/dark-slate": {
            "piece": "cdsl",
            "commit": "5555555555555555555555555555555555555555",
            "digest": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
            "asked": "dark-slate",
            "resolved": "dark-slate",
            "about": "Dark slate",
            "state": "draft",
            "fields": [
                { "id": "polarity", "value": "dark", "level": "dark-slate", "about": "polarity" },
                { "id": "ground", "value": "#0b1120", "level": "dark-slate", "about": "ground" },
                { "id": "surface", "value": "#151f30", "level": "dark-slate", "about": "surface" },
                { "id": "ink", "value": "#f1f5f9", "level": "dark-slate", "about": "ink" },
                { "id": "accent", "value": "#56b4e9", "level": "dark-slate", "about": "accent" },
                { "id": "accent-ink", "value": "#0c1424", "level": "dark-slate", "about": "accent-ink" },
                { "id": "border", "value": "#334155", "level": "dark-slate", "about": "border" }
            ],
            "words": [],
            "examples": []
        }
    });
    icon_entries.insert("graphic".to_owned(), g_icon);
    let icon_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.icon" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [],
        "pieces": [],
        "rules": {},
        "provenance": {},
        "entries": icon_entries
    }));
    icon_ord
        .entries
        .insert("graphic".to_owned(), "solid-dark-icon".to_owned());
    let icon_out = kit::run(&Graphics, &icon_ord, &world.env(&icon_ord, &icon_door)).unwrap();
    assert_eq!(icon_out.state, OrderState::Made, "{:?}", icon_out.reasons);

    // 2. cdsq look.toml field="whole" checks (colour.contrast_composited & colour.colourblind) answered via CheckDecl::answers.
    let look_whole_toml = r##"
contract = 1
about = "Look with whole checks."
state = "draft"

[fields]
polarity = "light"
ground = "#ffffff"
surface = "#f8fafc"
ink = "#111827"
accent = "#0072b2"
border = "#cbd5e1"
palette = ["#0072b2", "#d55e00"]
contrast-min = 4.5
elevation = "soft-shadow"
shadow = "0 2px 6px rgba(0, 0, 0, 0.12), 0 4px 12px rgba(0, 0, 0, 0.08)"
display-face = ["Blackletter", "serif"]
body-face = ["Georgia", "serif"]
mono-face = ["JetBrains Mono"]
"##;
    let look_door = trial_door("cdsl", "look", "whole-check-look", look_whole_toml);
    let mut card_ord = make_order(
        KIND_CARD,
        json!({
            "title": "Whole checks + honest not_followed",
            "number": { "value": "99%", "label": "coverage" },
            "rights": rights()
        }),
    );
    card_ord.work = Some("whole-checks-card".to_owned());
    card_ord
        .entries
        .insert("look".to_owned(), "whole-check-look".to_owned());
    let mut env = world.env(&card_ord, &look_door);
    let cdsq_dir = world.dir.join("cdsq-whole");
    std::fs::create_dir_all(cdsq_dir.join("checks")).unwrap();
    std::fs::write(
        cdsq_dir.join("checks/look.toml"),
        r#"
contract = 1
category = "look"

[[check]]
field = "whole"
who = "code"
how = "Composite semi-transparent washes before running contrast."
measure = "colour.contrast_composited"
tool = ""
kept = "Composited contrast holds."
reason = "contrast"

[[check]]
field = "whole"
who = "code"
how = "Verify CVD separation across protanopia, deuteranopia, tritanopia, and greyscale."
measure = "colour.colourblind"
tool = ""
kept = "Palette remains distinguishable under CVD."
reason = "palette"
"#,
    )
    .unwrap();
    env.cdsq = Some(cdsq_dir);
    let card_out = kit::run(&Graphics, &card_ord, &env).unwrap();
    assert_eq!(card_out.state, OrderState::Made, "{:?}", card_out.reasons);
    let chain: ChainFile = toml::from_str(
        &std::fs::read_to_string(
            world
                .dir
                .join("works/whole-checks-card/versions/1/chain.toml"),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        !chain
            .open_checks
            .iter()
            .any(|c| c.category == "look" && c.field == "whole"),
        "expected look.whole checks answered via CheckDecl::answers, open={:?}",
        chain.open_checks
    );
    assert!(
        card_out
            .not_followed
            .iter()
            .any(|nf| nf.field == "shadow" && nf.reason.is_some()),
        "expected shadow in not_followed with reason: {:?}",
        card_out.not_followed
    );
    // A family without a file is replaced, and that is told.
    for expected in ["display-face", "body-face", "mono-face"] {
        assert!(
            card_out.adjustments.iter().any(|a| a.field == expected),
            "expected {expected} in adjustments: {:?}",
            card_out.adjustments
        );
    }
}

#[test]
fn all_mit_looks_succeed_on_02_03_08_and_order4_polish() {
    let world = World::new("all-mit-looks-and-order4-polish");
    let mit_looks: [(&str, &str); 6] = [
        (
            "boomtown-diorama",
            include_str!("fixtures/trials/look/boomtown-diorama.toml"),
        ),
        (
            "dark-glass-hud",
            include_str!("fixtures/trials/look/dark-glass-hud.toml"),
        ),
        (
            "monochrome-screening-room",
            include_str!("fixtures/trials/look/monochrome-screening-room.toml"),
        ),
        (
            "parchment-and-blackletter-hud",
            include_str!("fixtures/trials/look/parchment-and-blackletter-hud.toml"),
        ),
        (
            "studio-matte-explainer",
            include_str!("fixtures/trials/look/studio-matte-explainer.toml"),
        ),
        (
            "warm-graphite-and-paper",
            include_str!("fixtures/trials/look/warm-graphite-and-paper.toml"),
        ),
    ];
    let ord02: Value =
        serde_json::from_str(include_str!("../../orders/02-card-kpi-side-by-side.json")).unwrap();
    let ord03: Value =
        serde_json::from_str(include_str!("../../orders/03-flow-order-loop.json")).unwrap();
    let ord08: Value =
        serde_json::from_str(include_str!("../../orders/08-year-area-dual.json")).unwrap();

    for (li, (look_name, look_toml)) in mit_looks.into_iter().enumerate() {
        let door = trial_door("cdsl", "look", look_name, look_toml);
        for (oi, (ord_tag, ord_val)) in [("02", &ord02), ("03", &ord03), ("08", &ord08)]
            .into_iter()
            .enumerate()
        {
            let mut v = ord_val.clone();
            v["order"] = json!(format!(
                "0194e162-0000-7000-8000-{:012}",
                4000 + li * 10 + oi
            ));
            let mut ord: cgs::noun::Order = serde_json::from_value(v).unwrap();
            ord.work = Some(format!("{look_name}-{ord_tag}"));
            ord.entries.insert("look".to_owned(), look_name.to_owned());
            let out = kit::run(&Graphics, &ord, &world.env(&ord, &door)).unwrap();
            assert_eq!(
                out.state,
                OrderState::Made,
                "{look_name} on order {ord_tag}: {:?}",
                out.reasons
            );
            if look_name == "parchment-and-blackletter-hud" && ord_tag == "03" {
                let f03 = read_outputs(
                    &world.store,
                    out.creations[0].creation,
                    out.creations[0].version,
                );
                let s03 = std::str::from_utf8(&f03["svg"]).unwrap();
                let doc03 = usvg::roxmltree::Document::parse(s03).unwrap();
                let gen_g = doc03
                    .descendants()
                    .find(|n| n.attribute("id") == Some("mark-node-gen"))
                    .expect("missing mark-node-gen");
                let has_fill = gen_g
                    .descendants()
                    .any(|n| n.attribute("fill") == Some("#c8923e"));
                let has_stroke = gen_g.descendants().any(|n| {
                    n.attribute("stroke")
                        .is_some_and(|st| st != "none" && st != "#c8923e")
                });
                assert!(
                    has_fill && has_stroke,
                    "expected #c8923e fill + contrasting stroke on mark-node-gen: {s03}"
                );
            }
        }
    }

    // Highlighted diamond in parchment-and-blackletter-hud splits fill (#c8923e) + contrasting outline and succeeds.
    let parchment_door = trial_door(
        "cdsl",
        "look",
        "parchment-and-blackletter-hud",
        include_str!("fixtures/trials/look/parchment-and-blackletter-hud.toml"),
    );
    let mut diamond_ord = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "Decision diamond in parchment",
            "nodes": [
                { "id": "in", "label": "Draft" },
                { "id": "gate", "label": "Gate", "shape": "diamond", "highlight": true },
                { "id": "ok", "label": "Publish" }
            ],
            "edges": [
                { "from": "in", "to": "gate" },
                { "from": "gate", "to": "ok" }
            ],
            "rights": rights()
        }),
    );
    diamond_ord.work = Some("parchment-diamond".to_owned());
    diamond_ord.entries.insert(
        "look".to_owned(),
        "parchment-and-blackletter-hud".to_owned(),
    );
    let dout = kit::run(
        &Graphics,
        &diamond_ord,
        &world.env(&diamond_ord, &parchment_door),
    )
    .unwrap();
    assert_eq!(dout.state, OrderState::Made, "{:?}", dout.reasons);
    let dfiles = read_outputs(
        &world.store,
        dout.creations[0].creation,
        dout.creations[0].version,
    );
    let dsvg = std::str::from_utf8(&dfiles["svg"]).unwrap();
    assert!(
        dsvg.contains(r##"fill="#c8923e""##) && dsvg.contains("cgsg-surface-"),
        "{dsvg}"
    );

    let empty_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [],
        "pieces": [],
        "rules": {},
        "provenance": {},
        "entries": {}
    }));

    // Return line with blocked Top (same-rank sibling directly above src) picks the free Bottom outer side.
    let mut ret_ord = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "Return takes free bottom outer side",
            "direction": "left-to-right",
            "nodes": [
                { "id": "r0a", "label": "Top start" },
                { "id": "r0b", "label": "Alt start" },
                { "id": "r1a", "label": "Upper guard" },
                { "id": "r1b", "label": "Main flow" },
                { "id": "r2a", "label": "Upper end" },
                { "id": "r2b", "label": "Loop back" }
            ],
            "edges": [
                { "from": "r0a", "to": "r1a" },
                { "from": "r0b", "to": "r1b" },
                { "from": "r1a", "to": "r2a" },
                { "from": "r1b", "to": "r2b" },
                { "from": "r2b", "to": "r0b", "label": "retry" }
            ],
            "rights": rights()
        }),
    );
    ret_ord.work = Some("return-free-bottom".to_owned());
    let ret_out = kit::run(&Graphics, &ret_ord, &world.env(&ret_ord, &empty_door)).unwrap();
    assert_eq!(ret_out.state, OrderState::Made, "{:?}", ret_out.reasons);
    let ret_chain: ChainFile = toml::from_str(
        &std::fs::read_to_string(
            world
                .dir
                .join("works/return-free-bottom/versions/1/chain.toml"),
        )
        .unwrap(),
    )
    .unwrap();
    let ret_marks = ret_chain.marks.as_ref().unwrap();
    let m_coords = |id: &str| match &ret_marks
        .items
        .iter()
        .find(|m| m.id == id)
        .unwrap()
        .position
    {
        cgs::noun::MarkPosition::Coords(c) => c.clone(),
        _ => panic!("expected coords"),
    };
    let ret_c = m_coords("edge.r2b-to-r0b");
    let r2b_c = m_coords("node.r2b");
    assert!(
        ret_c[1] + ret_c[3] > r2b_c[1] + r2b_c[3],
        "expected r2b->r0b return edge to take free bottom side below r2b: edge={ret_c:?}, r2b={r2b_c:?}"
    );

    // Unordered 6-category line chart must NOT drop categories with x_tick_step=2 and must NOT stay at 10.5 px on 2 rows.
    let mut unord_line = make_order(
        KIND_CHART,
        json!({
            "chart": "line",
            "title": "Service latency by module",
            "takeaway": "Storage leads while Webhooks and Billing stay under 20 ms.",
            "narrowestWidth": 360,
            "series": [{
                "name": "p95",
                "highlight": true,
                "points": [
                    { "x": "Auth", "y": 14 },
                    { "x": "Billing", "y": 18 },
                    { "x": "Cache", "y": 8 },
                    { "x": "Search", "y": 29 },
                    { "x": "Storage", "y": 42 },
                    { "x": "Webhooks", "y": 17 }
                ]
            }],
            "rights": rights()
        }),
    );
    unord_line.work = Some("unordered-six-line".to_owned());
    let uout = kit::run(&Graphics, &unord_line, &world.env(&unord_line, &empty_door)).unwrap();
    assert_eq!(uout.state, OrderState::Made, "{:?}", uout.reasons);
    let ufiles = read_outputs(
        &world.store,
        uout.creations[0].creation,
        uout.creations[0].version,
    );
    let usvg = std::str::from_utf8(&ufiles["svg"]).unwrap();
    for cat in ["Auth", "Billing", "Cache", "Search", "Storage", "Webhooks"] {
        assert!(
            usvg.contains(&format!(">{cat}<")),
            "missing {cat} in {usvg}"
        );
    }

    // Numeric-X scatter reaching 10,000 on x_num_ticks (data in [0, 9500]) groups >= 1,000 ("10,000", "2,000").
    let mut x10k = make_order(
        KIND_CHART,
        json!({
            "chart": "scatter",
            "title": "Throughput vs queue depth",
            "takeaway": "Throughput plateaus before 10k items.",
            "series": [{
                "name": "runs",
                "highlight": true,
                "points": [
                    { "x": 1500, "y": 30 },
                    { "x": 4500, "y": 65 },
                    { "x": 9500, "y": 90 }
                ]
            }],
            "rights": rights()
        }),
    );
    x10k.work = Some("scatter-x10k".to_owned());
    let xout = kit::run(&Graphics, &x10k, &world.env(&x10k, &empty_door)).unwrap();
    assert_eq!(xout.state, OrderState::Made, "{:?}", xout.reasons);
    let xfiles = read_outputs(
        &world.store,
        xout.creations[0].creation,
        xout.creations[0].version,
    );
    let xsvg = std::str::from_utf8(&xfiles["svg"]).unwrap();
    assert!(
        xsvg.contains(">10,000<") && xsvg.contains(">2,000<"),
        "{xsvg}"
    );

    // Order 10: all numbers >= 1,000 grouped ("5,000", "8,500", "10,000") AND months in a single horizontal row!
    let mut ord10: cgs::noun::Order = serde_json::from_value(
        serde_json::from_str(include_str!("../../orders/10-year-area-growth.json")).unwrap(),
    )
    .unwrap();
    ord10.work = Some("order-10-single-row".to_owned());
    let out10 = kit::run(&Graphics, &ord10, &world.env(&ord10, &empty_door)).unwrap();
    assert_eq!(out10.state, OrderState::Made, "{:?}", out10.reasons);
    let files10 = read_outputs(
        &world.store,
        out10.creations[0].creation,
        out10.creations[0].version,
    );
    let svg10 = std::str::from_utf8(&files10["svg"]).unwrap();
    assert!(
        svg10.contains(">5,000<") && !svg10.contains(">5000<"),
        "{svg10}"
    );
    assert!(svg10.contains(">10,000<"), "{svg10}");
    let doc10 = usvg::roxmltree::Document::parse(svg10).unwrap();
    let plot_g = doc10
        .descendants()
        .find(|n| n.attribute("id") == Some("mark-plot"))
        .unwrap();
    let month_ys: Vec<&str> = plot_g
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter(|n| {
            matches!(
                n.text().unwrap_or(""),
                "Jan"
                    | "Feb"
                    | "Mar"
                    | "Apr"
                    | "May"
                    | "Jun"
                    | "Jul"
                    | "Aug"
                    | "Sep"
                    | "Oct"
                    | "Nov"
                    | "Dec"
            )
        })
        .filter_map(|n| n.attribute("y"))
        .collect();
    assert!(
        month_ys.len() >= 6,
        "expected >= 6 month labels on one row: {svg10}"
    );
    assert!(
        month_ys.windows(2).all(|w| w[0] == w[1]),
        "months must sit on one horizontal row, got y={month_ys:?}"
    );

    // Order 17: negative values place the strong baseline (cgsg-zero-line) at 0, NOT a strong spine at max_grid_y.
    let mut ord17: cgs::noun::Order = serde_json::from_value(
        serde_json::from_str(include_str!("../../orders/17-vertical-negative-bars.json")).unwrap(),
    )
    .unwrap();
    ord17.work = Some("order-17-zero-line".to_owned());
    let out17 = kit::run(&Graphics, &ord17, &world.env(&ord17, &empty_door)).unwrap();
    assert_eq!(out17.state, OrderState::Made, "{:?}", out17.reasons);
    let files17 = read_outputs(
        &world.store,
        out17.creations[0].creation,
        out17.creations[0].version,
    );
    let svg17 = std::str::from_utf8(&files17["svg"]).unwrap();
    let doc17 = usvg::roxmltree::Document::parse(svg17).unwrap();
    let zero_line = doc17
        .descendants()
        .find(|n| n.attribute("id") == Some("cgsg-zero-line"))
        .expect("expected cgsg-zero-line on negative vertical bar chart");
    let zy: f64 = zero_line.attribute("y1").unwrap().parse().unwrap();
    let grid17 = doc17
        .descendants()
        .find(|n| n.attribute("id") == Some("cgsg-chart-grid"))
        .unwrap();
    let max_grid_y = grid17
        .descendants()
        .filter(|n| n.has_tag_name("line"))
        .filter_map(|n| n.attribute("y1")?.parse::<f64>().ok())
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        zy < max_grid_y - 10.0,
        "zero baseline {zy} must sit above lowest negative grid line {max_grid_y}"
    );
    let plot17 = doc17
        .descendants()
        .find(|n| n.attribute("id") == Some("mark-plot"))
        .unwrap();
    assert!(
        !plot17.descendants().any(|n| {
            n.has_tag_name("line")
                && n.attribute("y1")
                    .and_then(|v| v.parse::<f64>().ok())
                    .zip(n.attribute("y2").and_then(|v| v.parse::<f64>().ok()))
                    .is_some_and(|(y1, y2)| (y1 - y2).abs() < 0.5 && (y1 - max_grid_y).abs() < 1.5)
        }),
        "strong bottom spine must NOT stay at lowest negative grid line {max_grid_y}: {svg17}"
    );

    // All-negative bar chart [-14, -9, -26] also puts cgsg-zero-line at 0 (top grid line) with no bottom spine at -30.
    let mut all_neg = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "All-negative latency change",
            "takeaway": "Every release cut latency.",
            "series": [{
                "name": "delta",
                "points": [
                    { "x": "Q1", "y": -14 },
                    { "x": "Q2", "y": -9 },
                    { "x": "Q3", "y": -26 }
                ]
            }],
            "rights": rights()
        }),
    );
    all_neg.work = Some("all-neg-bars".to_owned());
    let an_out = kit::run(&Graphics, &all_neg, &world.env(&all_neg, &empty_door)).unwrap();
    assert_eq!(an_out.state, OrderState::Made, "{:?}", an_out.reasons);
    let an_files = read_outputs(
        &world.store,
        an_out.creations[0].creation,
        an_out.creations[0].version,
    );
    let an_svg = std::str::from_utf8(&an_files["svg"]).unwrap();
    assert!(an_svg.contains("cgsg-zero-line"), "{an_svg}");

    // Negative horizontal bar chart with explicit "left" spine puts strong cgsg-zero-line at 0, not at plot.x.
    let mut h_neg = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "orientation": "horizontal",
            "title": "Horizontal negative balance",
            "takeaway": "Zero sits inside the plot while left spine moves to zero.",
            "series": [{
                "name": "delta",
                "points": [
                    { "x": "Alpha", "y": -10 },
                    { "x": "Beta", "y": 20 }
                ]
            }],
            "rights": rights()
        }),
    );
    h_neg.work = Some("horiz-neg-left-spine".to_owned());
    let left_spine_door = trial_door(
        "cdsg",
        "graphic",
        "left-spine",
        "contract = 1\nstate = \"draft\"\n[fields]\nspines = [\"bottom\", \"left\"]\n",
    );
    h_neg
        .entries
        .insert("graphic".to_owned(), "left-spine".to_owned());
    let hn_out = kit::run(&Graphics, &h_neg, &world.env(&h_neg, &left_spine_door)).unwrap();
    assert_eq!(hn_out.state, OrderState::Made, "{:?}", hn_out.reasons);
    let hn_files = read_outputs(
        &world.store,
        hn_out.creations[0].creation,
        hn_out.creations[0].version,
    );
    let hn_svg = std::str::from_utf8(&hn_files["svg"]).unwrap();
    let hn_doc = usvg::roxmltree::Document::parse(hn_svg).unwrap();
    let hn_plot = hn_doc
        .descendants()
        .find(|n| n.attribute("id") == Some("mark-plot"))
        .unwrap();
    assert!(
        hn_plot
            .descendants()
            .any(|n| n.attribute("id") == Some("cgsg-zero-line")),
        "expected left spine moved to cgsg-zero-line on negative horizontal bars: {hn_svg}"
    );
}

#[test]
fn cdst_tone_is_read_checked_via_cgs_tone_and_answered_in_cdsq() {
    let world = World::new("cdst-tone");
    let tone_toml = r#"
contract = 1
state = "draft"

[fields]
formality = "formal"
language-tag = "en-GB"
heading-case = "upper"
prefer-words = ["utilize -> use"]
contractions = "never"
aside-marks = ["none"]
exclamation-marks = "never"
emoji = "never"
"#;
    let tone_door = trial_door("cdst", "tone", "strict-house", tone_toml);

    let cdsq_dir = world.dir.join("cdsq");
    std::fs::create_dir_all(cdsq_dir.join("checks")).unwrap();
    std::fs::write(
        cdsq_dir.join("checks/tone.toml"),
        r#"
contract = 1
category = "tone"

[[check]]
field = "prefer-words"
who = "code"
how = "Scan text for avoided terms"
measure = "text.prefer_words"
tool = ""
kept = "Zero avoided terms"
reason = "off_style"

[[check]]
field = "heading-case"
who = "code"
how = "Check headings match rule"
measure = "text.heading_case"
tool = ""
kept = "Headings match case rule"
reason = "type"

[[check]]
field = "exclamation-marks"
who = "code"
how = "Count '!'"
measure = "text.exclamation_marks"
tool = ""
kept = "Zero exclamation marks"
reason = "off_style"
"#,
    )
    .unwrap();

    // 1. Clean graphic complying with strict-house tone succeeds, sets Made.language = "en-GB",
    // closes cdsq code checks via CheckDecl::answers, and reports omitted model field `formality`.
    let mut ok_ord = make_order(
        KIND_CARD,
        json!({
            "title": "CLEAN CACHE METRICS",
            "text": "Use local storage for stable reads.",
            "rights": rights()
        }),
    );
    ok_ord.work = Some("tone-ok".to_owned());
    ok_ord
        .entries
        .insert("tone".to_owned(), "strict-house".to_owned());
    let mut ok_env = world.env(&ok_ord, &tone_door);
    ok_env.cdsq = Some(cdsq_dir.clone());
    let ok_out = kit::run(&Graphics, &ok_ord, &ok_env).unwrap();
    assert_eq!(ok_out.state, OrderState::Made, "{:?}", ok_out.reasons);
    assert!(
        ok_out.open_checks.is_empty(),
        "cdsq.tone code checks answered by CheckDecl::answers must not stay open: {:?}",
        ok_out.open_checks
    );
    assert!(
        ok_out
            .not_followed
            .iter()
            .any(|nf| nf.category == "tone" && nf.field == "formality"),
        "expected model-only tone.formality in not_followed: {:?}",
        ok_out.not_followed
    );
    let ok_info = world
        .store
        .info(ok_out.creations[0].creation, VersionQuery::Latest)
        .unwrap();
    assert_eq!(ok_info.language.as_deref(), Some("en-GB"));
    let ok_chain =
        std::fs::read_to_string(world.dir.join("works/tone-ok/versions/1/chain.toml")).unwrap();
    assert!(ok_chain.contains("prefer-words"), "{ok_chain}");
    assert!(ok_chain.contains("heading-case"), "{ok_chain}");

    // 2. order.language overrides tone.language-tag and reports it in not_followed.
    let mut ov_ord = make_order(
        KIND_CARD,
        json!({
            "title": "LOCAL READS",
            "text": "We use fast local reads.",
            "rights": rights()
        }),
    );
    ov_ord.language = Some("en-US".to_owned());
    ov_ord.work = Some("tone-override".to_owned());
    ov_ord
        .entries
        .insert("tone".to_owned(), "strict-house".to_owned());
    let ov_out = kit::run(&Graphics, &ov_ord, &world.env(&ov_ord, &tone_door)).unwrap();
    assert_eq!(ov_out.state, OrderState::Made, "{:?}", ov_out.reasons);
    assert!(
        ov_out.not_followed.iter().any(|nf| {
            nf.category == "tone"
                && nf.field == "language-tag"
                && nf.reason.as_deref() == Some("overridden by order.language")
        }),
        "expected overridden language-tag in not_followed: {:?}",
        ov_out.not_followed
    );
    let ov_info = world
        .store
        .info(ov_out.creations[0].creation, VersionQuery::Latest)
        .unwrap();
    assert_eq!(ov_info.language.as_deref(), Some("en-US"));

    // 3. Planted tone violations fail via cgs-tone checks and abandon the order; each g.tone_* check fails for itself.
    let mut bad_ord = make_order(
        KIND_CARD,
        json!({
            "title": "Mixed Title Case",
            "text": "We don't utilize color metrics (beta)!",
            "rights": rights()
        }),
    );
    bad_ord.work = Some("tone-bad".to_owned());
    bad_ord
        .entries
        .insert("tone".to_owned(), "strict-house".to_owned());
    let bad_out = kit::run(&Graphics, &bad_ord, &world.env(&bad_ord, &tone_door)).unwrap();
    assert_eq!(bad_out.state, OrderState::Abandoned);
    let bad_chain: toml::Value = toml::from_str(
        &std::fs::read_to_string(world.dir.join("works/tone-bad/versions/1/chain.toml")).unwrap(),
    )
    .unwrap();
    let mut failed_tone_checks = std::collections::BTreeSet::new();
    for step in bad_chain["step"].as_array().unwrap() {
        if let Some(checks) = step.get("checks").and_then(|v| v.as_array()) {
            for chk in checks {
                let id = chk.get("check").and_then(|v| v.as_str()).unwrap_or("");
                let passed = chk.get("passed").and_then(|v| v.as_bool()).unwrap_or(true);
                if id.starts_with("g.tone_") && !passed {
                    failed_tone_checks.insert(id.to_owned());
                }
            }
        }
    }
    for req in [
        "g.tone_language",
        "g.tone_contractions",
        "g.tone_prefer_words",
        "g.tone_aside_marks",
        "g.tone_exclamation_marks",
    ] {
        assert!(
            failed_tone_checks.contains(req),
            "expected {req} to fail individually in tone-bad chain: {failed_tone_checks:?}"
        );
    }

    // The way a heading is written is nobody's word but the description's: it is written that way.
    assert!(!failed_tone_checks.contains("g.tone_heading_case"));
    let bad_svg = std::fs::read_dir(world.dir.join("works/tone-bad/versions/1"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "svg"))
        .unwrap();
    let bad_svg = std::fs::read_to_string(bad_svg).unwrap();
    assert!(bad_svg.contains("MIXED TITLE CASE"), "{bad_svg}");

    // Also prove g.tone_emoji fails individually via cgs::kit::run (using a pre-rasterized blank PNG so bundled text-only Noto fonts are not asked to rasterize Unicode emoji).
    struct EmojiCheckGen;
    impl cgs::kit::Generator for EmojiCheckGen {
        fn declaration(&self) -> cgs::noun::Declaration {
            let mut decl = Graphics.declaration();
            for k in &mut decl.kinds {
                k.marks.clear();
            }
            decl.checks.retain(|c| c.id == "g.tone_emoji");
            decl
        }
        fn uses(&self) -> cgs::Result<Option<cgs::descriptions::Uses>> {
            Graphics.uses()
        }
        fn corrects_itself(&self) -> bool {
            false
        }
        fn checks(&self) -> Vec<Box<dyn cgs::kit::Check>> {
            Graphics
                .checks()
                .into_iter()
                .filter(|c| c.id() == "g.tone_emoji")
                .collect()
        }
        fn assemble(&self, _make: &cgs::kit::Make<'_>) -> cgs::Result<cgs::kit::Made> {
            use cgs_convert::Converter as _;
            let dummy_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40"><rect width="120" height="40" fill="#ffffff"/></svg>"##;
            let png = cgs_convert::SvgPng
                .convert(dummy_svg.as_bytes(), &cgs_convert::Options::default())
                .unwrap();
            let emoji_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40"><rect width="120" height="40" fill="#ffffff"/><g id="mark-title"><text x="10" y="25" font-family="Noto Sans" font-size="14" fill="#111827">ALERT &#x1F600;</text></g></svg>"##;
            Ok(cgs::kit::Made {
                outputs: vec![
                    cgs::kit::MadeOutput {
                        role: "svg".to_owned(),
                        bytes: emoji_svg.as_bytes().to_vec(),
                        media_type: "image/svg+xml".to_owned(),
                        pixels: Some(cgs::noun::Pixels {
                            width: png.width,
                            height: png.height,
                        }),
                        duration_ms: None,
                    },
                    cgs::kit::MadeOutput {
                        role: "png".to_owned(),
                        bytes: png.bytes,
                        media_type: "image/png".to_owned(),
                        pixels: Some(cgs::noun::Pixels {
                            width: png.width,
                            height: png.height,
                        }),
                        duration_ms: None,
                    },
                ],
                alt: std::collections::BTreeMap::from([("en".to_owned(), "emoji test".to_owned())]),
                captions: Vec::new(),
                language: None,
                rights: cgs::noun::Rights {
                    holder: "House".to_owned(),
                    license: "CC-BY-4.0".to_owned(),
                    territories: vec!["001".to_owned()],
                    audience: "general".to_owned(),
                    third_party: Vec::new(),
                },
                people: Vec::new(),
                settings: Map::new(),
                prompt: None,
                seed: None,
                by: cgs::noun::By::CODE,
                used_fields: std::collections::BTreeMap::new(),
                not_followed: Vec::new(),
                adjustments: Vec::new(),
                check_results: Vec::new(),
                marks: Vec::new(),
            })
        }
    }
    let mut emoji_ord = make_order(KIND_CARD, json!({ "title": "ALERT", "rights": rights() }));
    emoji_ord.work = Some("tone-emoji-bad".to_owned());
    emoji_ord
        .entries
        .insert("tone".to_owned(), "strict-house".to_owned());
    let em_out = kit::run(
        &EmojiCheckGen,
        &emoji_ord,
        &world.env(&emoji_ord, &tone_door),
    )
    .unwrap();
    assert_eq!(em_out.state, OrderState::Abandoned);
    let em_chain =
        std::fs::read_to_string(world.dir.join("works/tone-emoji-bad/versions/1/chain.toml"))
            .unwrap();
    assert!(
        em_chain.contains("g.tone_emoji") && em_chain.contains("passed = false"),
        "{em_chain}"
    );

    // 4. Wrapped card text must still catch multi-word prefer-words ("in order to -> to") and contractions ("do not" under preferred) across line breaks!
    let wrap_tone_door = trial_door(
        "cdst",
        "tone",
        "wrap-rules",
        r#"
contract = 1
state = "draft"

[fields]
prefer-words = ["in order to -> to"]
contractions = "preferred"
heading-case = "upper"
"#,
    );
    let mut wrap_ord = make_order(
        KIND_CARD,
        json!({
            "title": "WRAPPED PROSE CHECK",
            "text": "Keep all local cache entries synchronized across every node in order to avoid slow cold reads and do not skip checks.",
            "rights": rights()
        }),
    );
    wrap_ord.work = Some("tone-wrap".to_owned());
    wrap_ord
        .entries
        .insert("tone".to_owned(), "wrap-rules".to_owned());
    let wrap_out = kit::run(&Graphics, &wrap_ord, &world.env(&wrap_ord, &wrap_tone_door)).unwrap();
    assert_eq!(wrap_out.state, OrderState::Abandoned);
    let wrap_chain =
        std::fs::read_to_string(world.dir.join("works/tone-wrap/versions/1/chain.toml")).unwrap();
    assert!(
        wrap_chain.contains("in order to") && wrap_chain.contains("do not"),
        "expected wrapped multi-word phrase and contraction faults in {wrap_chain}"
    );

    // 5. Kicker starting with `# ` must not trigger g.tone_heading_case, and text starting with ``` must not hide later blocks from prefer-words!
    let mut md_ord = make_order(
        KIND_CARD,
        json!({
            "kicker": "# 1 in speed",
            "title": "CLEAN CACHE",
            "text": "```",
            "source": "We utilize caches.",
            "rights": rights()
        }),
    );
    md_ord.work = Some("tone-md-neutralize".to_owned());
    md_ord
        .entries
        .insert("tone".to_owned(), "wrap-rules".to_owned());
    let md_tone_door = trial_door(
        "cdst",
        "tone",
        "md-rules",
        r#"
contract = 1
state = "draft"

[fields]
prefer-words = ["utilize -> use"]
heading-case = "upper"
"#,
    );
    md_ord
        .entries
        .insert("tone".to_owned(), "md-rules".to_owned());
    let md_out = kit::run(&Graphics, &md_ord, &world.env(&md_ord, &md_tone_door)).unwrap();
    assert_eq!(md_out.state, OrderState::Abandoned);
    let md_chain: toml::Value = toml::from_str(
        &std::fs::read_to_string(
            world
                .dir
                .join("works/tone-md-neutralize/versions/1/chain.toml"),
        )
        .unwrap(),
    )
    .unwrap();
    let mut md_failed = Vec::new();
    for step in md_chain["step"].as_array().unwrap() {
        if let Some(checks) = step.get("checks").and_then(|v| v.as_array()) {
            for chk in checks {
                if !chk.get("passed").and_then(|v| v.as_bool()).unwrap_or(true) {
                    md_failed.push(
                        chk.get("check")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_owned(),
                    );
                }
            }
        }
    }
    assert!(
        md_failed.contains(&"g.tone_prefer_words".to_owned()),
        "expected g.tone_prefer_words to catch utilize after ``` block: {md_failed:?}"
    );
    assert!(
        !md_failed.contains(&"g.tone_heading_case".to_owned()),
        "# 1 in speed kicker must not trigger g.tone_heading_case: {md_failed:?}"
    );

    // 6. Chart prose takeaway without explicit subtitle is emitted as mark-takeaway and passes heading-case = "upper".
    let mut chart_tk = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "CLEAN CACHE READS",
            "takeaway": "Local caches stay stable under load.",
            "series": [{ "name": "reads", "points": [{ "x": "A", "y": 10 }, { "x": "B", "y": 20 }] }],
            "rights": rights()
        }),
    );
    chart_tk.work = Some("tone-chart-takeaway".to_owned());
    chart_tk
        .entries
        .insert("tone".to_owned(), "md-rules".to_owned());
    let ctk_out = kit::run(&Graphics, &chart_tk, &world.env(&chart_tk, &md_tone_door)).unwrap();
    assert_eq!(ctk_out.state, OrderState::Made, "{:?}", ctk_out.reasons);
    let ctk_files = read_outputs(
        &world.store,
        ctk_out.creations[0].creation,
        ctk_out.creations[0].version,
    );
    let ctk_svg = std::str::from_utf8(&ctk_files["svg"]).unwrap();
    assert!(
        ctk_svg.contains(r#"id="mark-takeaway" data-mark="takeaway""#),
        "{ctk_svg}"
    );

    // 7. Example-only tone fields stay out of used_fields and move into not_followed.
    let ex_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.card" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdst", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdst", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "tone": {
                "piece": "cdst",
                "commit": "3333333333333333333333333333333333333333",
                "digest": "sha256:4444444444444444444444444444444444444444444444444444444444444444",
                "asked": "ex-tone",
                "resolved": "ex-tone",
                "about": "Example-only tone override",
                "fields": [
                    {
                        "id": "language-tag",
                        "level": "ex-tone",
                        "about": "Language by example",
                        "example": { "id": "british-sample", "level": "ex-tone", "note": "Keep British prose" }
                    }
                ],
                "words": [],
                "examples": []
            }
        }
    }));
    let mut ex_ord = make_order(
        KIND_CARD,
        json!({
            "title": "Steady local reads",
            "text": "Keep local caches warm.",
            "rights": rights()
        }),
    );
    ex_ord.work = Some("tone-example-only".to_owned());
    ex_ord
        .entries
        .insert("tone".to_owned(), "ex-tone".to_owned());
    let ex_out = kit::run(&Graphics, &ex_ord, &world.env(&ex_ord, &ex_door)).unwrap();
    assert_eq!(ex_out.state, OrderState::Made, "{:?}", ex_out.reasons);
    let ex_info = world
        .store
        .info(ex_out.creations[0].creation, VersionQuery::Latest)
        .unwrap();
    assert_eq!(ex_info.language, None);
    let ex_chain: toml::Value = toml::from_str(
        &std::fs::read_to_string(
            world
                .dir
                .join("works/tone-example-only/versions/1/chain.toml"),
        )
        .unwrap(),
    )
    .unwrap();
    let tone_used_empty = ex_chain["design_entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d.get("part").and_then(|p| p.as_str()) == Some("tone"))
        .all(|d| d["fields_used"].as_array().is_some_and(Vec::is_empty));
    assert!(
        tone_used_empty,
        "example-only language-tag must not be in used_fields: {ex_chain:?}"
    );
    assert!(
        ex_out.not_followed.iter().any(|nf| {
            nf.category == "tone"
                && nf.field == "language-tag"
                && nf.reason.as_deref().is_some_and(|r| r.contains("example"))
        }),
        "expected example-only language-tag in not_followed: {:?}",
        ex_out.not_followed
    );
}

#[test]
fn kitchen_invented_second_tool_and_candidates_work_without_src_knowing_tool_names() {
    use cgs::kit::{Check, Generator, Made, Make};
    use cgs::noun::{Declaration, PickBy};
    use cgs::operation::{self, Chooser, PickDecision, PickRequest};
    use cgs::tools::{LocalTools, ToolCatalog, ToolFacts};
    use cgsg::generator::{TOOL_OWN_TOML, TOOLS_DEFAULT_TOML};

    struct SecondToolGen {
        catalog: ToolCatalog,
    }
    impl Generator for SecondToolGen {
        fn declaration(&self) -> Declaration {
            Graphics.declaration()
        }
        fn corrects_itself(&self) -> bool {
            Graphics.corrects_itself()
        }
        fn uses(&self) -> cgs::Result<Option<cgs::descriptions::Uses>> {
            Graphics.uses()
        }
        fn tools(&self) -> cgs::Result<Option<ToolCatalog>> {
            Ok(Some(self.catalog.clone()))
        }
        fn mistakes(&self) -> cgs::Result<Option<String>> {
            Graphics.mistakes()
        }
        fn takes_files(&self) -> bool {
            Graphics.takes_files()
        }
        fn checks(&self) -> Vec<Box<dyn Check>> {
            Graphics.checks()
        }
        fn assemble(&self, make: &Make<'_>) -> cgs::Result<Made> {
            // Delegates directly to Graphics::assemble to prove src/ knows no tool by name.
            Graphics.assemble(make)
        }
    }

    let invented_toml = r#"
contract = 1
name = "sketcher"
version = "0.2.0"
license = "MIT"
state = "trial"
needs = []
kinds = ["graphic.chart", "graphic.card"]

[uses.further]

[uses.less_far]
"look.shadow" = "flattened by sketcher"
"tone.heading-case" = "not enforced by sketcher"
"#;
    let catalog = ToolCatalog::from_texts(
        TOOLS_DEFAULT_TOML,
        &[("own", TOOL_OWN_TOML), ("sketcher", invented_toml)],
    )
    .unwrap();
    let gen_multi = SecondToolGen { catalog };

    let port = LocalTools::new()
        .register(
            "own",
            Ok(ToolFacts {
                name: "own".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                extra: Default::default(),
            }),
            |plan_val, dir| {
                let plan: cgsg::render::RenderPlan =
                    serde_json::from_value(plan_val.clone()).unwrap();
                let rendered = cgsg::render::render_plan(&plan, &crate::common::font_inputs())?;
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(dir.join("graphic.svg"), rendered.svg.as_bytes()).unwrap();
                std::fs::write(dir.join("graphic.png"), &rendered.png).unwrap();
                Ok(cgs::tools::ToolBuilt {
                    result: json!({
                        "svgPath": "graphic.svg",
                        "pngPath": "graphic.png",
                        "width": rendered.width,
                        "height": rendered.height,
                        "marks": rendered.marks,
                        "settings": rendered.settings,
                    }),
                    out_dir: dir.to_path_buf(),
                })
            },
        )
        .register(
            "sketcher",
            Ok(ToolFacts {
                name: "sketcher".to_owned(),
                version: "0.2.0".to_owned(),
                extra: Default::default(),
            }),
            |plan_val, dir| {
                let plan: cgsg::render::RenderPlan =
                    serde_json::from_value(plan_val.clone()).unwrap();
                let rendered = cgsg::render::render_plan(&plan, &crate::common::font_inputs())?;
                let marked_svg = rendered
                    .svg
                    .replacen("<svg", "<!-- tool: sketcher --><svg", 1);
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(dir.join("sketch.svg"), marked_svg.as_bytes()).unwrap();
                std::fs::write(dir.join("sketch.png"), &rendered.png).unwrap();
                Ok(cgs::tools::ToolBuilt {
                    result: json!({
                        "svgPath": "sketch.svg",
                        "pngPath": "sketch.png",
                        "width": rendered.width,
                        "height": rendered.height,
                        "marks": rendered.marks,
                        "settings": rendered.settings,
                    }),
                    out_dir: dir.to_path_buf(),
                })
            },
        );

    let world = World::new("second-tool");
    let bundle_path = world.dir.join("bundle.json");
    write_bundle_file(&bundle_path, Map::new());
    let empty_door = FileDoor::new(&bundle_path);
    let lf_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.card" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [
            { "kind": "own", "source": "cdsl", "commit": "2222222222222222222222222222222222222222" },
            { "kind": "own", "source": "cdst", "commit": "3333333333333333333333333333333333333333" }
        ],
        "pieces": [
            { "piece": "cdsl", "commit": "2222222222222222222222222222222222222222" },
            { "piece": "cdst", "commit": "3333333333333333333333333333333333333333" }
        ],
        "rules": {},
        "provenance": {},
        "entries": {
            "look": {
                "piece": "cdsl",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000001",
                "asked": "with-shadow",
                "resolved": "with-shadow",
                "about": "Look with shadow",
                "fields": [
                    { "id": "shadow", "value": "0 4px 12px rgba(0, 0, 0, 0.25)", "level": "with-shadow", "about": "shadow" }
                ],
                "words": [],
                "examples": []
            },
            "tone": {
                "piece": "cdst",
                "commit": "3333333333333333333333333333333333333333",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000002",
                "asked": "upper-tone",
                "resolved": "upper-tone",
                "about": "Upper heading tone",
                "fields": [
                    { "id": "heading-case", "value": "upper", "level": "upper-tone", "about": "heading-case" }
                ],
                "words": [],
                "examples": []
            }
        }
    }));

    // 1. Order explicitly naming the invented tool `sketcher` with [uses.less_far] fields
    let mut ord_single = make_order(
        KIND_CARD,
        json!({
            "title": "Latency dropped after batching",
            "number": { "value": "48%", "label": "p95 gain" },
            "rights": rights()
        }),
    );
    ord_single.tool = Some("sketcher".to_owned());
    ord_single.work = Some("sketcher-card".to_owned());
    ord_single
        .entries
        .insert("look".to_owned(), "with-shadow".to_owned());
    ord_single
        .entries
        .insert("tone".to_owned(), "upper-tone".to_owned());
    let mut env_single = world.env(&ord_single, &lf_door);
    env_single.tools = Some(&port);
    let out_single = kit::run(&gen_multi, &ord_single, &env_single).unwrap();
    assert_eq!(
        out_single.state,
        OrderState::Made,
        "{:?}",
        out_single.reasons
    );
    assert_eq!(out_single.tool.as_ref().unwrap().name, "sketcher");
    assert!(
        out_single
            .not_followed
            .iter()
            .any(|nf| nf.category == "look" && nf.field == "shadow")
            && out_single
                .not_followed
                .iter()
                .any(|nf| nf.category == "tone" && nf.field == "heading-case"),
        "expected less_far fields in not_followed: {:?}",
        out_single.not_followed
    );
    let single_files = read_outputs(
        &world.store,
        out_single.creations[0].creation,
        out_single.creations[0].version,
    );
    assert!(
        std::str::from_utf8(&single_files["svg"])
            .unwrap()
            .contains("<!-- tool: sketcher -->")
    );

    // 2. Side-by-side comparison (`tools = ["own", "sketcher"]`, `candidates = 2`)
    let mut ord_cand = make_order(
        KIND_CARD,
        json!({
            "title": "Side by side tool choice",
            "number": { "value": "99.9%", "label": "uptime" },
            "rights": rights()
        }),
    );
    ord_cand.work = Some("compare-tools".to_owned());
    ord_cand.candidates = Some(2);
    ord_cand.tools = vec!["own".to_owned(), "sketcher".to_owned()];
    ord_cand.pick = Some(PickBy::Person);
    let mut env_cand = world.env(&ord_cand, &empty_door);
    env_cand.tools = Some(&port);
    let out_cand = kit::run(&gen_multi, &ord_cand, &env_cand).unwrap();
    assert_eq!(out_cand.state, OrderState::NeedsChoice);
    assert!(out_cand.tool.is_none());

    let offer = operation::offer(&world.store, "compare-tools").unwrap();
    assert_eq!(offer.candidates.len(), 2);
    let mut cand_tools = std::collections::BTreeSet::new();
    let mut cand_markers = std::collections::BTreeSet::new();
    for cand in &offer.candidates {
        let vdir = world.dir.join(format!(
            "works/compare-tools/versions/{}",
            cand.version_number
        ));
        let chain: toml::Value =
            toml::from_str(&std::fs::read_to_string(vdir.join("chain.toml")).unwrap()).unwrap();
        let tname = chain["tool"]["name"].as_str().unwrap().to_owned();
        cand_tools.insert(tname);
        let svg = std::fs::read_to_string(vdir.join("svg.svg")).unwrap();
        if svg.contains("<!-- tool: sketcher -->") {
            cand_markers.insert("sketcher");
        } else {
            cand_markers.insert("own");
        }
    }
    assert_eq!(
        cand_tools,
        std::collections::BTreeSet::from(["own".to_owned(), "sketcher".to_owned()]),
        "both candidate versions must record distinct tools: {cand_tools:?}"
    );
    assert_eq!(
        cand_markers,
        std::collections::BTreeSet::from(["own", "sketcher"]),
        "both candidate SVGs must run their distinct tools: {cand_markers:?}"
    );
    let offer_json = serde_json::to_string(&offer).unwrap();
    assert!(!offer_json.contains("sketcher"));

    let picked = operation::pick(
        &world.store,
        &world.sink,
        &cgs::cal::convention::agent::Context {
            actor: cgs::cal::convention::envelope::Actor::rule("cgs.g.test"),
            cause: cgs::cal::convention::envelope::Cause::Outside(
                cgs::cal::convention::external::External::new("test", "pick", "compare-tools")
                    .unwrap(),
            ),
            run: None,
            key: cgs::cal::convention::agent::IdempotencyKey::new("test/pick/compare-tools")
                .unwrap(),
        },
        &PickRequest {
            target: "compare-tools".to_owned(),
            decision: PickDecision::Choose("b".to_owned()),
            note: Some("picked candidate b".to_owned()),
            chooser: Chooser::Person("Ada".to_owned()),
        },
    )
    .unwrap();
    assert_eq!(picked.state, OrderState::Made);
    let chosen_name = picked.tool.unwrap().name;
    assert!(matches!(chosen_name.as_str(), "own" | "sketcher"));
}

#[test]
fn regression_fractional_viewbox_canvas_ground_and_filled_halos_hold() {
    use resvg::tiny_skia::Pixmap;

    let world = World::new("a637877-reg");
    let door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [
            { "kind": "own", "source": "cdsg", "commit": "2222222222222222222222222222222222222222" },
            { "kind": "own", "source": "cdsl", "commit": "3333333333333333333333333333333333333333" }
        ],
        "pieces": [
            { "piece": "cdsg", "commit": "2222222222222222222222222222222222222222" },
            { "piece": "cdsl", "commit": "3333333333333333333333333333333333333333" }
        ],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000001",
                "asked": "ground-check",
                "resolved": "ground-check",
                "about": "Checks canvas-ground",
                "fields": [
                    { "id": "canvas-ground", "value": "look-ground", "level": "ground-check", "about": "ground" },
                    { "id": "canvas-width", "value": 640, "level": "ground-check", "about": "width" }
                ],
                "words": [],
                "examples": []
            },
            "look": {
                "piece": "cdsl",
                "commit": "3333333333333333333333333333333333333333",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000002",
                "asked": "white-ground",
                "resolved": "white-ground",
                "about": "White ground",
                "fields": [
                    { "id": "ground", "value": "#ffffff", "level": "white-ground", "about": "ground" }
                ],
                "words": [],
                "examples": []
            }
        }
    }));

    // 1. Fractional-height chart with canvas-ground = "look-ground" keeps opaque corner pixels (no resvg letterboxing).
    let mut gnd_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Monthly build duration",
            "takeaway": "Incremental caching cut median build time below five minutes.",
            "series": [{
                "name": "Duration",
                "highlight": true,
                "points": [{ "x": "Jan", "y": 420 }, { "x": "Feb", "y": 310 }, { "x": "Mar", "y": 245 }]
            }],
            "rights": rights()
        }),
    );
    gnd_ord.work = Some("fractional-ground".to_owned());
    gnd_ord
        .entries
        .insert("graphic".to_owned(), "ground-check".to_owned());
    gnd_ord
        .entries
        .insert("look".to_owned(), "white-ground".to_owned());
    let gnd_out = kit::run(&Graphics, &gnd_ord, &world.env(&gnd_ord, &door)).unwrap();
    assert_eq!(gnd_out.state, OrderState::Made, "{:?}", gnd_out.reasons);
    let gnd_files = read_outputs(
        &world.store,
        gnd_out.creations[0].creation,
        gnd_out.creations[0].version,
    );
    let pix = Pixmap::decode_png(&gnd_files["png"]).unwrap();
    let w = pix.width() as usize;
    let h = pix.height() as usize;
    for &idx in &[0, w - 1, (h - 1) * w, h * w - 1] {
        let p = pix.pixels()[idx];
        assert_eq!(
            (p.red(), p.green(), p.blue(), p.alpha()),
            (255, 255, 255, 255)
        );
    }

    // 2. Five-series area chart + annotation emits filled point/annotation halos and passes 1:1 contrast.
    let bundle_path = world.dir.join("empty.json");
    write_bundle_file(&bundle_path, Map::new());
    let empty_door = FileDoor::new(&bundle_path);
    let mut area_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "area",
            "title": "Five area series with annotation",
            "takeaway": "Filled halos keep point markers and annotations legible over overlapping tints.",
            "series": [
                { "name": "S1", "highlight": true, "points": [{ "x": "Jan", "y": 40 }, { "x": "Feb", "y": 48 }, { "x": "Mar", "y": 52 }] },
                { "name": "S2", "points": [{ "x": "Jan", "y": 30 }, { "x": "Feb", "y": 34 }, { "x": "Mar", "y": 38 }] },
                { "name": "S3", "points": [{ "x": "Jan", "y": 20 }, { "x": "Feb", "y": 22 }, { "x": "Mar", "y": 25 }] },
                { "name": "S4", "points": [{ "x": "Jan", "y": 12 }, { "x": "Feb", "y": 14 }, { "x": "Mar", "y": 16 }] },
                { "name": "S5", "points": [{ "x": "Jan", "y": 5 }, { "x": "Feb", "y": 7 }, { "x": "Mar", "y": 9 }] }
            ],
            "annotations": [{ "x": "Feb", "y": 48, "text": "Peak" }],
            "rights": rights()
        }),
    );
    area_ord.work = Some("area-filled-halos".to_owned());
    let area_out = kit::run(&Graphics, &area_ord, &world.env(&area_ord, &empty_door)).unwrap();
    assert_eq!(area_out.state, OrderState::Made, "{:?}", area_out.reasons);
    let area_files = read_outputs(
        &world.store,
        area_out.creations[0].creation,
        area_out.creations[0].version,
    );
    let area_svg = std::str::from_utf8(&area_files["svg"]).unwrap();
    let doc = usvg::roxmltree::Document::parse(area_svg).unwrap();
    let marker_halo_filled = doc.descendants().any(|n| {
        n.attribute("id")
            .is_some_and(|i| i.starts_with("cgsg-halo-"))
            && n.tag_name().name() == "polygon"
            && n.attribute("fill").is_some_and(|f| f != "none")
    });
    let ann_g = doc
        .descendants()
        .find(|n| n.attribute("id") == Some("mark-annotation-0"))
        .unwrap();
    let ann_halo_filled = ann_g.descendants().any(|n| {
        n.attribute("id")
            .is_some_and(|i| i.starts_with("cgsg-halo-"))
            && n.attribute("fill").is_some_and(|f| f != "none")
    });
    assert!(marker_halo_filled && ann_halo_filled, "{area_svg}");
}

#[test]
fn seats_line_case_passes_contrast_without_code_self_abandon() {
    let world = World::new("seats-line-case");
    let house_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [
            { "kind": "own", "source": "cdsg", "commit": "2222222222222222222222222222222222222222" },
            { "kind": "own", "source": "cdsl", "commit": "3333333333333333333333333333333333333333" }
        ],
        "pieces": [
            { "piece": "cdsg", "commit": "2222222222222222222222222222222222222222" },
            { "piece": "cdsl", "commit": "3333333333333333333333333333333333333333" }
        ],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000001",
                "asked": "house-chart",
                "resolved": "house-chart",
                "about": "House chart graphic",
                "fields": [
                    { "id": "look", "value": "house-light", "level": "house-chart", "about": "look" },
                    { "id": "number-format", "value": "grouped", "level": "house-chart", "about": "number-format" },
                    { "id": "mark-contrast-min", "value": 3.0, "level": "house-chart", "about": "mark-contrast-min" },
                    { "id": "colour-strategy", "value": "accent-highlight", "level": "house-chart", "about": "colour-strategy" }
                ],
                "words": [],
                "examples": []
            },
            "look": {
                "piece": "cdsl",
                "commit": "3333333333333333333333333333333333333333",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000002",
                "asked": "house-light",
                "resolved": "house-light",
                "about": "House light look",
                "fields": [
                    { "id": "polarity", "value": "light", "level": "house-light", "about": "polarity" },
                    { "id": "ground", "value": "#FFFFFF", "level": "house-light", "about": "ground" },
                    { "id": "surface", "value": "#F8FAFC", "level": "house-light", "about": "surface" },
                    { "id": "surface-alt", "value": "#F1F5F9", "level": "house-light", "about": "surface-alt" },
                    { "id": "ink", "value": "#0F172A", "level": "house-light", "about": "ink" },
                    { "id": "ink-muted", "value": "#475569", "level": "house-light", "about": "ink-muted" },
                    { "id": "accent", "value": "#1D4ED8", "level": "house-light", "about": "accent" },
                    { "id": "accent-ink", "value": "#FFFFFF", "level": "house-light", "about": "accent-ink" },
                    { "id": "border", "value": "#64748B", "level": "house-light", "about": "border" },
                    { "id": "palette", "value": ["#1E3A8A", "#0EA5E9"], "level": "house-light", "about": "palette" },
                    { "id": "contrast-min", "value": 4.5, "level": "house-light", "about": "contrast-min" },
                    { "id": "type-base", "value": 13, "level": "house-light", "about": "type-base" },
                    { "id": "weight-display", "value": 700, "level": "house-light", "about": "weight-display" },
                    { "id": "weight-body", "value": 400, "level": "house-light", "about": "weight-body" }
                ],
                "words": [],
                "examples": []
            }
        }
    }));

    let mut ord = make_order(
        KIND_CHART,
        json!({
            "chart": "line",
            "title": "Paid seats compounded annually",
            "takeaway": "Seats expanded from 100 to 156",
            "series": [{
                "name": "Seats",
                "highlight": true,
                "points": [{ "x": 1, "y": 100 }, { "x": 2, "y": 125 }, { "x": 3, "y": 156 }]
            }],
            "yLabel": "Seats",
            "ordered": true,
            "rights": rights()
        }),
    );
    ord.work = Some("seats-line".to_owned());
    ord.entries
        .insert("graphic".to_owned(), "house-chart".to_owned());
    ord.entries
        .insert("look".to_owned(), "house-light".to_owned());
    let out = kit::run(&Graphics, &ord, &world.env(&ord, &house_door)).unwrap();
    assert_eq!(out.state, OrderState::Made, "{:?}", out.reasons);
    assert!(
        out.not_followed
            .iter()
            .any(|nf| nf.category == "look" && nf.field == "ink-muted"),
        "expected shaded look.ink-muted in not_followed: {:?}",
        out.not_followed
    );
    let ch_txt =
        std::fs::read_to_string(world.dir.join("works/seats-line/versions/1/chain.toml")).unwrap();
    let ch_toml: toml::Value = toml::from_str(&ch_txt).unwrap();
    let step0 = ch_toml["step"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s.get("settings").is_some())
        .expect("expected Make step with settings in chain.toml");
    let adjs = step0["settings"]["colourAdjustments"]
        .as_array()
        .expect("expected colourAdjustments in step[0].settings");
    assert!(
        adjs.iter()
            .any(|a| a.get("field").and_then(|v| v.as_str()) == Some("ink-muted")),
        "{adjs:?}"
    );
    assert!(ch_txt.contains("ink-muted"), "{ch_txt}");
}

#[test]
fn matrix_combinations_succeed_or_refuse_before_rendering() {
    use cgs::noun::Order;

    let world = World::new("matrix");

    // Seed one small input PNG for graphic.markup / card matrix combinations.
    let empty_bundle = world.dir.join("empty-door.json");
    write_bundle_file(&empty_bundle, Map::new());
    let empty_door = FileDoor::new(&empty_bundle);
    let seed_ord = make_order(
        KIND_ICON,
        json!({
            "name": "Seed",
            "shapes": [{ "type": "rect", "x": 4, "y": 4, "width": 16, "height": 16, "fill": true }],
            "rights": rights()
        }),
    );
    let seed_out = kit::run(&Graphics, &seed_ord, &world.env(&seed_ord, &empty_door)).unwrap();
    assert_eq!(seed_out.state, OrderState::Made);
    let seed_info = world
        .store
        .info(seed_out.creations[0].creation, VersionQuery::Latest)
        .unwrap();
    let seed_png = seed_info
        .outputs
        .iter()
        .find(|o| o.role == "png")
        .unwrap()
        .descriptor
        .clone();

    #[derive(Clone)]
    struct LookProfile {
        name: &'static str,
        look_fields: Vec<(&'static str, Value)>,
        graphic_fields: Vec<(&'static str, Value)>,
    }

    let looks = vec![
        LookProfile {
            name: "none",
            look_fields: vec![],
            graphic_fields: vec![],
        },
        LookProfile {
            name: "light",
            look_fields: vec![
                ("polarity", json!("light")),
                ("ground", json!("#ffffff")),
                ("surface", json!("#f8fafc")),
                ("surface-alt", json!("#f1f5f9")),
                ("ink", json!("#0f172a")),
                ("ink-muted", json!("#475569")),
                ("accent", json!("#1d4ed8")),
                ("accent-ink", json!("#ffffff")),
                ("border", json!("#64748b")),
                ("palette", json!(["#1e3a8a", "#0284c7", "#0f766e"])),
                ("contrast-min", json!(4.5)),
                ("type-base", json!(13)),
            ],
            graphic_fields: vec![("mark-contrast-min", json!(3.0))],
        },
        LookProfile {
            name: "dark",
            look_fields: vec![
                ("polarity", json!("dark")),
                ("ground", json!("#111827")),
                ("surface", json!("#1f2937")),
                ("surface-alt", json!("#374151")),
                ("ink", json!("#f8fafc")),
                ("ink-muted", json!("#cbd5e1")),
                ("accent", json!("#38bdf8")),
                ("accent-ink", json!("#0f172a")),
                ("border", json!("#64748b")),
                ("palette", json!(["#38bdf8", "#fbbf24", "#34d399"])),
                ("contrast-min", json!(4.5)),
            ],
            graphic_fields: vec![
                ("polarity", json!("dark")),
                ("mark-contrast-min", json!(3.0)),
            ],
        },
        LookProfile {
            name: "pale-palette",
            look_fields: vec![
                ("polarity", json!("light")),
                ("ground", json!("#ffffff")),
                ("surface", json!("#f8fafc")),
                ("ink", json!("#111827")),
                ("ink-muted", json!("#6b7280")),
                ("accent", json!("#93c5fd")),
                ("accent-ink", json!("#111827")),
                ("border", json!("#cbd5e1")),
                ("palette", json!(["#bfdbfe", "#fde68a", "#fbcfe8"])),
                ("contrast-min", json!(4.5)),
            ],
            graphic_fields: vec![("mark-contrast-min", json!(3.0))],
        },
        LookProfile {
            name: "close-to-ground",
            look_fields: vec![
                ("polarity", json!("light")),
                ("ground", json!("#ffffff")),
                ("surface", json!("#f8fafc")),
                ("ink", json!("#0f172a")),
                ("ink-muted", json!("#475569")),
                ("accent", json!("#e2e8f0")),
                ("accent-ink", json!("#0f172a")),
                ("border", json!("#e2e8f0")),
                ("palette", json!(["#f1f5f9", "#1d4ed8", "#b45309"])),
                ("contrast-min", json!(4.5)),
            ],
            graphic_fields: vec![("mark-contrast-min", json!(3.0))],
        },
        LookProfile {
            name: "high-contrast",
            look_fields: vec![
                ("polarity", json!("light")),
                ("ground", json!("#ffffff")),
                ("surface", json!("#f8fafc")),
                ("ink", json!("#111827")),
                ("ink-muted", json!("#4b5563")),
                ("accent", json!("#075985")),
                ("accent-ink", json!("#ffffff")),
                ("border", json!("#4b5563")),
                ("palette", json!(["#0369a1", "#b45309", "#6d28d9"])),
                ("contrast-min", json!(7.0)),
                ("type-base", json!(14)),
            ],
            graphic_fields: vec![("mark-contrast-min", json!(4.5))],
        },
        LookProfile {
            name: "low-contrast-ink",
            look_fields: vec![
                ("polarity", json!("light")),
                ("ground", json!("#ffffff")),
                ("surface", json!("#f8fafc")),
                ("surface-alt", json!("#f1f5f9")),
                ("ink", json!("#6b7280")),
                ("ink-muted", json!("#94a3b8")),
                ("accent", json!("#1d4ed8")),
                ("accent-ink", json!("#ffffff")),
                ("border", json!("#cbd5e1")),
                ("contrast-min", json!(4.5)),
                ("type-base", json!(13)),
            ],
            graphic_fields: vec![("mark-contrast-min", json!(3.0))],
        },
        LookProfile {
            name: "mid-grey-accent",
            look_fields: vec![
                ("polarity", json!("light")),
                ("ground", json!("#ffffff")),
                ("surface", json!("#f8fafc")),
                ("surface-alt", json!("#f1f5f9")),
                ("ink", json!("#111827")),
                ("ink-muted", json!("#475569")),
                ("accent", json!("#808080")),
                ("accent-ink", json!("#000000")),
                ("border", json!("#64748b")),
                ("contrast-min", json!(4.5)),
                ("type-base", json!(13)),
            ],
            graphic_fields: vec![("mark-contrast-min", json!(3.0))],
        },
        LookProfile {
            name: "sized-steps",
            look_fields: vec![
                ("polarity", json!("light")),
                ("ground", json!("#ffffff")),
                ("surface", json!("#f8fafc")),
                ("surface-alt", json!("#f1f5f9")),
                ("ink", json!("#0f172a")),
                ("ink-muted", json!("#475569")),
                ("accent", json!("#0369a1")),
                ("accent-ink", json!("#ffffff")),
                ("border", json!("#64748b")),
                ("contrast-min", json!(4.5)),
                ("type-base", json!(18)),
                ("type-steps", json!([18, 22, 28, 36])),
            ],
            graphic_fields: vec![("mark-contrast-min", json!(3.0))],
        },
    ];

    let make_door = |kind: &str, look: &LookProfile, label_placement: Option<&str>| -> StaticDoor {
        let mut gfields: Vec<Value> = look
            .graphic_fields
            .iter()
            .map(|(id, val)| json!({ "id": id, "value": val, "level": "m-g", "about": id }))
            .collect();
        if let Some(lp) = label_placement {
            gfields.push(json!({ "id": "label-placement", "value": lp, "level": "m-g", "about": "label-placement" }));
        }
        let lfields: Vec<Value> = look
            .look_fields
            .iter()
            .map(|(id, val)| json!({ "id": id, "value": val, "level": "m-l", "about": id }))
            .collect();
        let mut entries = Map::new();
        if !gfields.is_empty() {
            entries.insert(
                "graphic".to_owned(),
                json!({
                    "piece": "cdsg",
                    "commit": "2222222222222222222222222222222222222222",
                    "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000001",
                    "asked": "m-g",
                    "resolved": "m-g",
                    "about": "matrix graphic",
                    "fields": gfields,
                    "words": [],
                    "examples": []
                }),
            );
        }
        if !lfields.is_empty() {
            entries.insert(
                "look".to_owned(),
                json!({
                    "piece": "cdsl",
                    "commit": "3333333333333333333333333333333333333333",
                    "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000002",
                    "asked": "m-l",
                    "resolved": "m-l",
                    "about": "matrix look",
                    "fields": lfields,
                    "words": [],
                    "examples": []
                }),
            );
        }
        StaticDoor(json!({
            "contract": 1,
            "query": { "kind": kind },
            "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
            "layers": [{ "kind": "own", "source": "cdsg", "commit": "2222222222222222222222222222222222222222" }],
            "pieces": [{ "piece": "cdsg", "commit": "2222222222222222222222222222222222222222" }],
            "rules": {},
            "provenance": {},
            "entries": entries
        }))
    };

    struct Case {
        label: String,
        order: Order,
        look_idx: usize,
        label_placement: Option<&'static str>,
    }

    let mut cases: Vec<Case> = Vec::new();
    let mut push_case =
        |label: String, mut order: Order, look_idx: usize, lp: Option<&'static str>| {
            let look = &looks[look_idx];
            if !look.graphic_fields.is_empty() || lp.is_some() {
                order.entries.insert("graphic".to_owned(), "m-g".to_owned());
            }
            if !look.look_fields.is_empty() {
                order.entries.insert("look".to_owned(), "m-l".to_owned());
            }
            cases.push(Case {
                label,
                order,
                look_idx,
                label_placement: lp,
            });
        };

    // Full product over chart choices: 4 chart kinds x 2 series counts x 2 highlights x 2 label placements x 6 looks = 96 chart cases.
    for (li, look) in looks.iter().enumerate() {
        for ck in ["bar", "line", "area", "scatter"] {
            for multi in [false, true] {
                for hl in [false, true] {
                    for lp in ["direct", "legend"] {
                        let s1_pts = if ck == "scatter" {
                            json!([{"x": 10, "y": 18}, {"x": 30, "y": 36}, {"x": 50, "y": 29}])
                        } else {
                            json!([{"x": "Jan", "y": 18}, {"x": "Feb", "y": 36}, {"x": "Mar", "y": 29}])
                        };
                        let mut series =
                            vec![json!({ "name": "Alpha", "highlight": hl, "points": s1_pts })];
                        if multi {
                            let s2_pts = if ck == "scatter" {
                                json!([{"x": 15, "y": 24}, {"x": 35, "y": 14}, {"x": 55, "y": 42}])
                            } else {
                                json!([{"x": "Jan", "y": 24}, {"x": "Feb", "y": 14}, {"x": "Mar", "y": 42}])
                            };
                            let s3_pts = if ck == "scatter" {
                                json!([{"x": 20, "y": 10}, {"x": 40, "y": 28}, {"x": 60, "y": 19}])
                            } else {
                                json!([{"x": "Jan", "y": 10}, {"x": "Feb", "y": 28}, {"x": "Mar", "y": 19}])
                            };
                            series.push(json!({ "name": "Beta", "points": s2_pts }));
                            series.push(json!({ "name": "Gamma", "points": s3_pts }));
                        }
                        let mut brief = json!({
                            "chart": ck,
                            "title": "Matrix chart",
                            "takeaway": "Clear separation holds",
                            "series": series,
                            "rights": rights()
                        });
                        if ck == "bar" && hl {
                            brief
                                .as_object_mut()
                                .unwrap()
                                .insert("highlightX".to_owned(), json!(["Feb"]));
                        }
                        let lbl = format!("chart/{ck}/m={multi}/hl={hl}/lp={lp}/{}", look.name);
                        let mut o = make_order(KIND_CHART, brief);
                        o.work = Some(lbl.replace(['/', '='], "-"));
                        push_case(lbl, o, li, Some(lp));
                    }
                }
            }
        }

        // Remaining 4 graphic kinds across all 6 looks (with highlight / fill variants):
        for hl in [false, true] {
            let mut d_ord = make_order(
                KIND_DIAGRAM,
                json!({
                    "title": "Matrix flow",
                    "direction": if hl { "top-to-bottom" } else { "left-to-right" },
                    "nodes": [
                        { "id": "a", "label": "Ingest" },
                        { "id": "b", "label": "Check", "highlight": hl },
                        { "id": "c", "label": "Emit" }
                    ],
                    "edges": [
                        { "from": "a", "to": "b", "label": "ok" },
                        { "from": "b", "to": "c" },
                        { "from": "a", "to": "c", "label": "skip" }
                    ],
                    "rights": rights()
                }),
            );
            let dlbl = format!("diagram/hl={hl}/{}", look.name);
            d_ord.work = Some(dlbl.replace(['/', '='], "-"));
            push_case(dlbl, d_ord, li, None);

            let mut i_ord = make_order(
                KIND_ICON,
                json!({
                    "name": "Matrix icon",
                    "grid": 24,
                    "shapes": [
                        { "type": "rect", "x": 3, "y": 3, "width": 18, "height": 18, "fill": hl },
                        { "type": "circle", "cx": 12, "cy": 12, "r": 5, "accent": hl }
                    ],
                    "rights": rights()
                }),
            );
            let ilbl = format!("icon/hl={hl}/{}", look.name);
            i_ord.work = Some(ilbl.replace(['/', '='], "-"));
            push_case(ilbl, i_ord, li, None);

            let mut c_brief = json!({
                "title": "Matrix card",
                "text": "Every surface and border clears contrast.",
                "rights": rights()
            });
            if hl {
                c_brief.as_object_mut().unwrap().insert(
                    "number".to_owned(),
                    json!({ "value": "99%", "label": "pass rate", "delta": "+4%" }),
                );
            }
            let mut c_ord = make_order(KIND_CARD, c_brief);
            let clbl = format!("card/num={hl}/{}", look.name);
            c_ord.work = Some(clbl.replace(['/', '='], "-"));
            push_case(clbl, c_ord, li, None);
        }

        let mut m_ord = make_order(
            KIND_MARKUP,
            json!({
                "title": "Matrix markup",
                "picture": "picture",
                "items": [
                    { "type": "frame", "id": "box", "x": 150, "y": 150, "width": 400, "height": 400, "label": "Target" },
                    { "type": "callout", "id": "note", "at": [350, 350], "labelAt": [720, 300], "text": "Focus" }
                ],
                "rights": rights()
            }),
        );
        m_ord.inputs.push(cgs::noun::Input::Blob {
            role: "picture".to_owned(),
            descriptor: seed_png.clone(),
        });
        let mlbl = format!("markup/{}", look.name);
        m_ord.work = Some(mlbl.replace('/', "-"));
        push_case(mlbl, m_ord, li, None);
    }

    // Cover all remaining brief choices (pairwise across diverse looks).
    for &li in &[0usize, 1, 2, 5, 6, 7] {
        let lname = looks[li].name;

        // Horizontal bars: ordered true/false, negative y, points[].label, annotations, xLabel/yLabel/source.
        for ordered in [false, true] {
            let mut hb_ord = make_order(
                KIND_CHART,
                json!({
                    "chart": "bar",
                    "orientation": "horizontal",
                    "ordered": ordered,
                    "title": format!("Horizontal bars {ordered}"),
                    "takeaway": "Negative and positive bars stay clear",
                    "xLabel": "Step",
                    "yLabel": "Delta",
                    "source": "Matrix log",
                    "annotations": [{ "x": "Step Alpha", "y": 40, "text": "Peak" }],
                    "series": [{
                        "name": "Change",
                        "highlight": true,
                        "points": [
                            { "x": "Step Alpha", "y": 40, "label": "+40" },
                            { "x": "Step Beta", "y": -15, "label": "-15" },
                            { "x": "Step Gamma", "y": 22 }
                        ]
                    }],
                    "rights": rights()
                }),
            );
            let hlbl = format!("chart-horiz/ord={ordered}/{lname}");
            hb_ord.work = Some(hlbl.replace(['/', '='], "-"));
            push_case(hlbl, hb_ord, li, Some("direct"));
        }

        // Bar series highlight without highlightX.
        let mut bhl_ord = make_order(
            KIND_CHART,
            json!({
                "chart": "bar",
                "title": "Series highlight without highlightX",
                "takeaway": "Highlighted series stands apart",
                "series": [
                    { "name": "Focus", "highlight": true, "points": [{ "x": "Q1", "y": 14 }, { "x": "Q2", "y": 26 }] },
                    { "name": "Base", "points": [{ "x": "Q1", "y": 22 }, { "x": "Q2", "y": 19 }] }
                ],
                "rights": rights()
            }),
        );
        let blbl = format!("chart-bar-series-hl/{lname}");
        bhl_ord.work = Some(blbl.replace('/', "-"));
        push_case(blbl, bhl_ord, li, Some("legend"));

        // Diagram with groups, all node shapes, RTL/BTT directions, dashed edges.
        for dir in ["right-to-left", "bottom-to-top"] {
            let mut dg_ord = make_order(
                KIND_DIAGRAM,
                json!({
                    "title": format!("Grouped {dir}"),
                    "direction": dir,
                    "groups": [{ "id": "core", "label": "Pipeline" }],
                    "nodes": [
                        { "id": "s1", "label": "Pill", "shape": "pill", "group": "core" },
                        { "id": "s2", "label": "Check", "shape": "diamond", "highlight": true, "group": "core" },
                        { "id": "s3", "label": "Gate", "shape": "circle" },
                        { "id": "s4", "label": "Note", "shape": "plain-label" }
                    ],
                    "edges": [
                        { "from": "s1", "to": "s2", "label": "pass" },
                        { "from": "s2", "to": "s3", "dashed": true },
                        { "from": "s3", "to": "s4" }
                    ],
                    "rights": rights()
                }),
            );
            let dlbl = format!("diagram-rich/{dir}/{lname}");
            dg_ord.work = Some(dlbl.replace('/', "-"));
            push_case(dlbl, dg_ord, li, None);
        }

        // Icon with line, polygon, arc.
        let mut ic_ord = make_order(
            KIND_ICON,
            json!({
                "name": "Rich shapes",
                "grid": 24,
                "shapes": [
                    { "type": "polygon", "points": [[4, 18], [12, 4], [20, 18]], "closed": true, "fill": true },
                    { "type": "arc", "cx": 12, "cy": 14, "r": 4, "startDeg": 0, "endDeg": 180, "accent": true },
                    { "type": "line", "x1": 4, "y1": 21, "x2": 20, "y2": 21, "accent": true }
                ],
                "rights": rights()
            }),
        );
        let ilbl = format!("icon-rich/{lname}");
        ic_ord.work = Some(ilbl.replace('/', "-"));
        push_case(ilbl, ic_ord, li, None);

        // Card with kicker, picture, negative & zero/neutral deltas.
        for (tag, delta) in [("neg", "-12%"), ("flat", "0%")] {
            let mut cd_ord = make_order(
                KIND_CARD,
                json!({
                    "kicker": "STATUS",
                    "title": format!("Card {tag}"),
                    "picture": "picture",
                    "number": { "value": "88%", "label": "availability", "delta": delta },
                    "text": "Kicker and image fit alongside metrics.",
                    "source": "Telemetry",
                    "rights": rights()
                }),
            );
            cd_ord.inputs.push(cgs::noun::Input::Blob {
                role: "picture".to_owned(),
                descriptor: seed_png.clone(),
            });
            let clbl = format!("card-rich/{tag}/{lname}");
            cd_ord.work = Some(clbl.replace('/', "-"));
            push_case(clbl, cd_ord, li, None);
        }

        // Markup with arrow, text, and swatch colours.
        let mut mk_ord = make_order(
            KIND_MARKUP,
            json!({
                "title": "All markup primitives",
                "picture": "picture",
                "items": [
                    { "type": "arrow", "id": "arr", "from": [100, 150], "to": [450, 450], "label": "Check", "color": "orange" },
                    { "type": "frame", "id": "fr1", "x": 460, "y": 400, "width": 320, "height": 300, "color": "danger" },
                    { "type": "text", "id": "txt", "at": [120, 820], "text": "Annotated region", "color": "blue" }
                ],
                "rights": rights()
            }),
        );
        mk_ord.inputs.push(cgs::noun::Input::Blob {
            role: "picture".to_owned(),
            descriptor: seed_png.clone(),
        });
        let mlbl = format!("markup-rich/{lname}");
        mk_ord.work = Some(mlbl.replace('/', "-"));
        push_case(mlbl, mk_ord, li, None);
    }

    // Looks with explicit type sizes tested at 240, 299, 420, and 640 px across all five kinds.
    let sized_look_idx = looks.len() - 1;
    for &li in &[1usize, 5, sized_look_idx] {
        let lname = looks[li].name;
        for nw in [240_u32, 299, 420, 640] {
            let mut ch_nw = make_order(
                KIND_CHART,
                json!({
                    "chart": "bar",
                    "title": format!("Sized chart {nw}"),
                    "takeaway": "Scaled look type holds at narrow width",
                    "narrowestWidth": nw,
                    "series": [{ "name": "Rev", "points": [{ "x": "Q1", "y": 14 }, { "x": "Q2", "y": 26 }] }],
                    "rights": rights()
                }),
            );
            let lbl_c = format!("sized-nw/chart/{nw}/{lname}");
            ch_nw.work = Some(lbl_c.replace('/', "-"));
            push_case(lbl_c, ch_nw, li, Some("direct"));

            let mut dg_nw = make_order(
                KIND_DIAGRAM,
                json!({
                    "title": format!("Sized diagram {nw}"),
                    "direction": "left-to-right",
                    "narrowestWidth": nw,
                    "nodes": [
                        { "id": "order", "label": "Deck order" },
                        { "id": "part", "label": "Diagram SVG", "highlight": true }
                    ],
                    "edges": [{ "from": "order", "to": "part", "label": "hand-over" }],
                    "rights": rights()
                }),
            );
            let lbl_d = format!("sized-nw/diagram/{nw}/{lname}");
            dg_nw.work = Some(lbl_d.replace('/', "-"));
            push_case(lbl_d, dg_nw, li, None);

            let mut cd_nw = make_order(
                KIND_CARD,
                json!({
                    "title": format!("Sized card {nw}"),
                    "narrowestWidth": nw,
                    "number": { "value": "94%", "label": "pass rate", "delta": "+3%" },
                    "text": "Card text stays legible across column widths.",
                    "source": "Bench",
                    "rights": rights()
                }),
            );
            let lbl_k = format!("sized-nw/card/{nw}/{lname}");
            cd_nw.work = Some(lbl_k.replace('/', "-"));
            push_case(lbl_k, cd_nw, li, None);

            let mut mk_nw = make_order(
                KIND_MARKUP,
                json!({
                    "title": format!("Sized markup {nw}"),
                    "narrowestWidth": nw,
                    "picture": "picture",
                    "items": [{ "type": "callout", "id": "note", "at": [350, 350], "labelAt": [700, 300], "text": "Focus" }],
                    "rights": rights()
                }),
            );
            mk_nw.inputs.push(cgs::noun::Input::Blob {
                role: "picture".to_owned(),
                descriptor: seed_png.clone(),
            });
            let lbl_m = format!("sized-nw/markup/{nw}/{lname}");
            mk_nw.work = Some(lbl_m.replace('/', "-"));
            push_case(lbl_m, mk_nw, li, None);

            // Icons contain no text and keep working with sized looks across all widths.
            let mut ic_nw = make_order(
                KIND_ICON,
                json!({
                    "name": format!("Sized icon {nw}"),
                    "narrowestWidth": nw,
                    "shapes": [{ "type": "circle", "cx": 12, "cy": 12, "r": 7, "fill": true }],
                    "rights": rights()
                }),
            );
            let lbl_i = format!("sized-nw/icon/{nw}/{lname}");
            ic_nw.work = Some(lbl_i.replace('/', "-"));
            push_case(lbl_i, ic_nw, li, None);
        }
    }

    let workers = std::thread::available_parallelism().map_or(8, |n| n.get().clamp(4, 24));
    let chunk_size = cases.len().div_ceil(workers).max(1);
    let looks_ref = &looks;
    let world_ref = &world;
    let make_door_ref = &make_door;
    let failures: Vec<String> = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for chunk in cases.chunks(chunk_size) {
            handles.push(s.spawn(move || {
                let mut local_fail = Vec::new();
                for case in chunk {
                    let look = &looks_ref[case.look_idx];
                    let door = make_door_ref(&case.order.kind, look, case.label_placement);
                    let env = world_ref.env(&case.order, &door);
                    // Said ink that cannot be read on the said ground is refused, naming both.
                    // An icon has no text to read.
                    let refused =
                        look.name == "low-contrast-ink" && case.order.kind != KIND_ICON;
                    match kit::run(&Graphics, &case.order, &env) {
                        Err(refusal)
                            if refused
                                && refusal.reason.contains(
                                    "look.ink-muted (#94a3b8) and look.ground (#ffffff)",
                                ) => {}
                        Ok(_) if refused => {
                            local_fail.push(format!("{}: not refused", case.label));
                        }
                        Ok(out) if out.state == OrderState::Made => {
                            let must_report_nf = case.order.kind != KIND_ICON
                                && ((look.name == "pale-palette"
                                    && case.label.contains("/m=true/"))
                                    || ((look.name == "close-to-ground"
                                        || (look.name == "mid-grey-accent"
                                            && case.order.kind != KIND_DIAGRAM))
                                        && (case.label.contains("hl=true")
                                            || case.label.contains("num=true"))));
                            if must_report_nf {
                                let ch = std::fs::read_to_string(
                                    world_ref
                                        .dir
                                        .join("works")
                                        .join(case.order.work.as_deref().unwrap())
                                        .join("versions/1/chain.toml"),
                                )
                                .unwrap_or_default();
                                if !ch.contains("colourAdjustments") {
                                    local_fail.push(format!(
                                        "{}: expected colourAdjustments in chain.toml",
                                        case.label
                                    ));
                                } else if !out.not_followed.iter().any(|nf| nf.category == "look")
                                {
                                    local_fail.push(format!(
                                        "{}: colourAdjustments missing look field from not_followed: {:?}",
                                        case.label, out.not_followed
                                    ));
                                }
                            }
                        }
                        Ok(out) => {
                            let ch = std::fs::read_to_string(
                                world_ref
                                    .dir
                                    .join("works")
                                    .join(case.order.work.as_deref().unwrap())
                                    .join("versions/1/chain.toml"),
                            )
                            .unwrap_or_default();
                            let errs: Vec<_> = ch
                                .lines()
                                .filter(|l| {
                                    l.starts_with("said = ")
                                        && !l.contains("pass")
                                        && !l.contains("unproven")
                                })
                                .map(str::to_owned)
                                .collect();
                            local_fail
                                .push(format!("{}: {:?} {:?}", case.label, out.reasons, errs));
                        }
                        Err(refusal) => {
                            local_fail.push(format!("{}: REFUSED: {}", case.label, refusal.reason));
                        }
                    }
                }
                local_fail
            }));
        }
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });

    assert!(
        failures.is_empty(),
        "{} of {} matrix cases failed:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn order_repro_cases_hold_and_refuse_upfront() {
    let world = World::new("repros");

    let run_custom = |work: &str,
                      kind: &str,
                      brief: Value,
                      look_fields: Vec<(&str, Value)>,
                      graphic_fields: Vec<(&str, Value)>,
                      inputs: Vec<cgs::noun::Input>| {
        let mut entries = Map::new();
        let mut ord = make_order(kind, brief);
        ord.work = Some(work.to_owned());
        ord.inputs = inputs;
        if !graphic_fields.is_empty() {
            entries.insert(
                "graphic".to_owned(),
                json!({
                    "piece": "cdsg",
                    "commit": "2222222222222222222222222222222222222222",
                    "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000001",
                    "asked": "g-test",
                    "resolved": "g-test",
                    "about": "test graphic",
                    "fields": graphic_fields.into_iter().map(|(id, val)| json!({
                        "id": id, "value": val, "level": "g-test", "about": id
                    })).collect::<Vec<_>>(),
                    "words": [],
                    "examples": []
                }),
            );
            ord.entries
                .insert("graphic".to_owned(), "g-test".to_owned());
        }
        if !look_fields.is_empty() {
            entries.insert(
                "look".to_owned(),
                json!({
                    "piece": "cdsl",
                    "commit": "3333333333333333333333333333333333333333",
                    "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000002",
                    "asked": "l-test",
                    "resolved": "l-test",
                    "about": "test look",
                    "fields": look_fields.into_iter().map(|(id, val)| json!({
                        "id": id, "value": val, "level": "l-test", "about": id
                    })).collect::<Vec<_>>(),
                    "words": [],
                    "examples": []
                }),
            );
            ord.entries.insert("look".to_owned(), "l-test".to_owned());
        }
        let door = StaticDoor(json!({
            "contract": 1,
            "query": { "kind": kind },
            "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
            "layers": [{ "kind": "own", "source": "cdsl", "commit": "3333333333333333333333333333333333333333" }],
            "pieces": [{ "piece": "cdsl", "commit": "3333333333333333333333333333333333333333" }],
            "rules": {},
            "provenance": {},
            "entries": entries
        }));
        kit::run(&Graphics, &ord, &world.env(&ord, &door))
    };

    // 1. Bare LabelBacking::None chart labels with muted look.ink (#6b7280 on #ffffff, type-base 13, contrast-min 4.5).
    let bare_res = run_custom(
        "repro-bare-ink",
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Bare labels hold",
            "takeaway": "Muted ink shades above 4.5:1",
            "series": [{ "name": "Rev", "points": [{ "x": "Jan", "y": 42 }, { "x": "Feb", "y": 58 }] }],
            "rights": rights()
        }),
        vec![
            ("ground", json!("#ffffff")),
            ("ink", json!("#6b7280")),
            ("contrast-min", json!(4.5)),
            ("type-base", json!(13)),
        ],
        vec![("label-placement", json!("direct"))],
        vec![],
    )
    .unwrap();
    assert_eq!(bare_res.state, OrderState::Made, "{:?}", bare_res.reasons);
    assert!(
        bare_res
            .not_followed
            .iter()
            .any(|nf| nf.category == "look" && nf.field == "ink"),
        "{:?}",
        bare_res.not_followed
    );

    // 2. Upfront contrast checks: thin-text #808080@4.5:1, diagram surface #808080@7:1, card surface-alt #808080@7:1, icon exempt from contrast-min.
    let thin_res = run_custom(
        "repro-thin-grey",
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Thin text grey",
            "takeaway": "Impossible rasterized 4.5:1",
            "series": [{ "name": "s", "points": [{ "x": "A", "y": 10 }] }],
            "rights": rights()
        }),
        vec![
            ("ground", json!("#808080")),
            ("contrast-min", json!(4.5)),
            ("type-base", json!(13)),
        ],
        vec![],
        vec![],
    );
    assert!(
        gave_way(
            thin_res.as_ref().unwrap(),
            "type-base",
            "contrast-min (4.5)"
        ),
        "13 px is too thin for 4.5 to 1 on this grey, the usual size is not: {thin_res:?}"
    );

    let diag_surf_res = run_custom(
        "repro-diag-surf",
        KIND_DIAGRAM,
        json!({
            "title": "Mid-grey diagram surface",
            "nodes": [{ "id": "a", "label": "Start" }, { "id": "b", "label": "End" }],
            "edges": [{ "from": "a", "to": "b" }],
            "rights": rights()
        }),
        vec![
            ("ground", json!("#ffffff")),
            ("surface", json!("#808080")),
            ("contrast-min", json!(7.0)),
        ],
        vec![],
        vec![],
    );
    assert!(
        matches!(diag_surf_res, Err(ref r) if r.reason.contains("contrast-min") && r.reason.contains("#808080")),
        "expected diagram surface refusal, got {diag_surf_res:?}"
    );

    let card_surf_alt_res = run_custom(
        "repro-card-surf-alt",
        KIND_CARD,
        json!({
            "title": "Card surface-alt",
            "text": "Should refuse mid-grey surface-alt at 7:1",
            "rights": rights()
        }),
        vec![
            ("surface", json!("#ffffff")),
            ("surface-alt", json!("#808080")),
            ("contrast-min", json!(7.0)),
        ],
        vec![("canvas-ground", json!("look-surface"))],
        vec![],
    );
    assert!(
        matches!(card_surf_alt_res, Err(ref r) if r.reason.contains("contrast-min") && r.reason.contains("#808080")),
        "expected card surface-alt refusal, got {card_surf_alt_res:?}"
    );

    let icon_ok = run_custom(
        "repro-icon-exempt",
        KIND_ICON,
        json!({
            "name": "Mark only",
            "shapes": [{ "type": "circle", "cx": 12, "cy": 12, "r": 8, "fill": true }],
            "rights": rights()
        }),
        vec![("ground", json!("#808080")), ("contrast-min", json!(7.0))],
        vec![("mark-contrast-min", json!(3.0))],
        vec![],
    )
    .unwrap();
    assert_eq!(icon_ok.state, OrderState::Made, "{:?}", icon_ok.reasons);

    // 3. Duplicate look.palette separates via fallback hues and reports look.palette in not_followed.
    let dup_pal_ok = run_custom(
        "repro-dup-pal",
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Duplicate palette separated",
            "takeaway": "Separates and reports look.palette",
            "series": [
                { "name": "One", "points": [{ "x": "A", "y": 10 }] },
                { "name": "Two", "points": [{ "x": "A", "y": 20 }] }
            ],
            "rights": rights()
        }),
        vec![("palette", json!(["#0072b2", "#0072b2"]))],
        vec![],
        vec![],
    )
    .unwrap();
    assert_eq!(
        dup_pal_ok.state,
        OrderState::Made,
        "{:?}",
        dup_pal_ok.reasons
    );
    assert!(
        dup_pal_ok
            .not_followed
            .iter()
            .any(|nf| nf.category == "look" && nf.field == "palette"),
        "{:?}",
        dup_pal_ok.not_followed
    );

    // 4. Mid-grey highlighted diagram box (#808080 accent, #000000 accent-ink, type-base 13, contrast-min 4.5).
    let diag_hl_ok = run_custom(
        "repro-diag-hl-grey",
        KIND_DIAGRAM,
        json!({
            "title": "Mid-grey accent highlight",
            "nodes": [{ "id": "a", "label": "Key", "highlight": true }, { "id": "b", "label": "Next" }],
            "edges": [{ "from": "a", "to": "b" }],
            "rights": rights()
        }),
        vec![
            ("ground", json!("#ffffff")),
            ("accent", json!("#808080")),
            ("accent-ink", json!("#000000")),
            ("contrast-min", json!(4.5)),
            ("type-base", json!(13)),
        ],
        vec![],
        vec![],
    )
    .unwrap();
    assert_eq!(
        diag_hl_ok.state,
        OrderState::Made,
        "{:?}",
        diag_hl_ok.reasons
    );

    // 5. Multi-series highlightX bars obey explicit graphic.stroke-width.
    let hl_sw_ok = run_custom(
        "repro-hl-stroke-width",
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Explicit stroke width on highlighted bars",
            "takeaway": "g.stroke_width passes",
            "highlightX": ["Feb"],
            "series": [
                { "name": "Alpha", "points": [{ "x": "Jan", "y": 10 }, { "x": "Feb", "y": 20 }] },
                { "name": "Beta", "points": [{ "x": "Jan", "y": 15 }, { "x": "Feb", "y": 25 }] }
            ],
            "rights": rights()
        }),
        vec![],
        vec![("stroke-width", json!(4.0))],
        vec![],
    )
    .unwrap();
    assert_eq!(hl_sw_ok.state, OrderState::Made, "{:?}", hl_sw_ok.reasons);

    // 6. Markup contrast_halo on #999999 picks dark halo and clears mark-contrast-min >= 3.0.
    let mut white_ord = make_order(
        KIND_ICON,
        json!({
            "name": "White Backdrop",
            "shapes": [{ "type": "rect", "x": 0, "y": 0, "width": 24, "height": 24, "fill": true }],
            "rights": rights()
        }),
    );
    white_ord.work = Some("repro-white-pic".to_owned());
    let empty_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": KIND_ICON },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [],
        "pieces": [],
        "rules": {},
        "provenance": {},
        "entries": {}
    }));
    let seed_out = kit::run(&Graphics, &white_ord, &world.env(&white_ord, &empty_door)).unwrap();
    let seed_info = world
        .store
        .info(seed_out.creations[0].creation, VersionQuery::Latest)
        .unwrap();
    let white_pic_desc = seed_info
        .outputs
        .iter()
        .find(|o| o.role == "png")
        .unwrap()
        .descriptor
        .clone();
    let markup_ok = run_custom(
        "repro-markup-999",
        KIND_MARKUP,
        json!({
            "title": "Medium grey swatch",
            "picture": "picture",
            "items": [{ "type": "frame", "id": "f", "x": 100, "y": 100, "width": 500, "height": 500, "color": "accent" }],
            "rights": rights()
        }),
        vec![("accent", json!("#999999"))],
        vec![("mark-contrast-min", json!(3.0))],
        vec![cgs::noun::Input::Blob {
            role: "picture".to_owned(),
            descriptor: white_pic_desc.clone(),
        }],
    )
    .unwrap();
    assert_eq!(markup_ok.state, OrderState::Made, "{:?}", markup_ok.reasons);

    // 7. 9-series bar chart with mark-contrast-min 7.0: switches to patterned unless paint="solid" explicit, which refuses upfront.
    let nine_series: Vec<Value> = (1..=9)
        .map(|k| json!({ "name": format!("S{k}"), "points": [{ "x": "A", "y": k * 10 }] }))
        .collect();
    let nine_auto_ok = run_custom(
        "repro-9-auto",
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Nine series patterned auto",
            "takeaway": "Auto-patterns when solid colours saturate",
            "series": nine_series,
            "rights": rights()
        }),
        vec![],
        vec![
            ("label-placement", json!("legend")),
            ("mark-contrast-min", json!(7.0)),
        ],
        vec![],
    )
    .unwrap();
    assert_eq!(
        nine_auto_ok.state,
        OrderState::Made,
        "{:?}",
        nine_auto_ok.reasons
    );
    let nine_chain_txt =
        std::fs::read_to_string(world.dir.join("works/repro-9-auto/versions/1/chain.toml"))
            .unwrap();
    let nine_chain: toml::Value = toml::from_str(&nine_chain_txt).unwrap();
    let nine_step = nine_chain["step"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s.get("settings").is_some())
        .unwrap();
    let nine_adjs = nine_step["settings"]["colourAdjustments"]
        .as_array()
        .expect("repro-9-auto must record paint -> patterned adjustment");
    assert!(
        nine_adjs.iter().any(|a| {
            a.get("field").and_then(|v| v.as_str()) == Some("paint")
                && a.get("rendered").and_then(|v| v.as_str()) == Some("patterned")
        }),
        "{nine_adjs:?}"
    );
    let nine_files = read_outputs(
        &world.store,
        nine_auto_ok.creations[0].creation,
        nine_auto_ok.creations[0].version,
    );
    let nine_svg = String::from_utf8(nine_files["svg"].clone()).unwrap();
    let nine_doc = usvg::roxmltree::Document::parse(&nine_svg).unwrap();
    let mut pat_bodies = std::collections::BTreeSet::new();
    let mut pat_count = 0usize;
    for node in nine_doc.descendants().filter(|n| {
        n.has_tag_name("pattern")
            && n.attribute("id")
                .is_some_and(|i| i.starts_with("cgsg-pat-"))
    }) {
        pat_count += 1;
        let id = node.attribute("id").unwrap();
        let body = nine_svg[node.range()].replace(&format!("id=\"{id}\""), "id=\"PAT\"");
        assert!(
            pat_bodies.insert(body.clone()),
            "duplicate pattern geometry for {id}: {body}"
        );
    }
    assert_eq!(
        pat_count, 9,
        "expected 9 deduplicated series patterns in SVG defs"
    );
    let legend_node = nine_doc
        .descendants()
        .find(|n| n.attribute("id") == Some("mark-legend"))
        .expect("expected mark-legend in repro-9-auto");
    let legend_pat_fills: Vec<_> = legend_node
        .descendants()
        .filter(|n| n.has_tag_name("rect"))
        .filter_map(|n| n.attribute("fill"))
        .collect();
    assert_eq!(legend_pat_fills.len(), 9, "{legend_pat_fills:?}");
    for i in 0..9 {
        let want = format!("url(#cgsg-pat-{i})");
        assert!(
            legend_pat_fills.contains(&want.as_str()),
            "legend must show pattern swatch {want}: {legend_pat_fills:?}"
        );
    }

    let nine_refuse = run_custom(
        "repro-9-solid-refuse",
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Nine series in solid paint",
            "takeaway": "Cannot hold 9 distinct solid hues at 7:1",
            "series": nine_series,
            "rights": rights()
        }),
        vec![],
        vec![
            ("paint", json!("solid")),
            ("label-placement", json!("legend")),
            ("mark-contrast-min", json!(7.0)),
        ],
        vec![],
    );
    assert!(
        nine_refuse.as_ref().is_ok_and(|out| {
            out.not_followed.iter().any(|nf| {
                nf.category == "graphic"
                    && nf.reason.as_deref().is_some_and(|r| r.contains("9 series"))
            })
        }),
        "nine series cannot all be told apart at 7 to 1, and that is told: {nine_refuse:?}"
    );

    // 8. Multi-series scatter (> 4 series share circle/rect markers) gives up the wish that keeps its colours from separating.
    let five_scatter: Vec<Value> = (1..=5)
        .map(|k| json!({ "name": format!("Sc{k}"), "points": [{ "x": k * 10, "y": k * 5 }] }))
        .collect();
    let scatter_out = run_custom(
        "repro-5-scatter-too-strict",
        KIND_CHART,
        json!({
            "chart": "scatter",
            "title": "Five series impossible scatter",
            "takeaway": "Series 0 and 4 share circle marker",
            "series": five_scatter,
            "rights": rights()
        }),
        vec![],
        vec![("mark-contrast-min", json!(18.0))],
        vec![],
    );
    assert!(
        scatter_out.as_ref().is_ok_and(|out| {
            out.not_followed.iter().any(|nf| {
                nf.category == "graphic"
                    && nf.field == "mark-contrast-min"
                    && nf.reason.as_deref().is_some_and(|r| r.contains("5 series"))
            })
        }),
        "18 to 1 leaves no five colours to tell apart, and that is told: {scatter_out:?}"
    );

    // 9. Opaque text backdrops missed before: markup pill surface, chart annotation pill surface,
    // outline diagram labeled edge surface, and card source footer at small_size (10.5 px).
    let mk_surf_refuse = run_custom(
        "repro-mk-surf-refuse",
        KIND_MARKUP,
        json!({
            "title": "Markup pill on mid-grey surface",
            "picture": "picture",
            "items": [{ "type": "callout", "id": "c", "at": [300, 300], "labelAt": [700, 300], "text": "Pill" }],
            "rights": rights()
        }),
        vec![("surface", json!("#808080")), ("contrast-min", json!(7.0))],
        vec![],
        vec![cgs::noun::Input::Blob {
            role: "picture".to_owned(),
            descriptor: white_pic_desc.clone(),
        }],
    );
    assert!(
        matches!(mk_surf_refuse, Err(ref r) if r.reason.contains("contrast-min") && r.reason.contains("surface")),
        "expected markup pill surface refusal, got {mk_surf_refuse:?}"
    );
    assert!(
        !world
            .dir
            .join("works/repro-mk-surf-refuse/versions")
            .exists()
    );

    let ch_ann_refuse = run_custom(
        "repro-ch-ann-refuse",
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Annotation pill on mid-grey surface",
            "takeaway": "Annotation uses surface pill",
            "annotations": [{ "x": "A", "y": 10, "text": "Peak" }],
            "series": [{ "name": "s", "points": [{ "x": "A", "y": 10 }] }],
            "rights": rights()
        }),
        vec![
            ("ground", json!("#ffffff")),
            ("surface", json!("#808080")),
            ("contrast-min", json!(7.0)),
        ],
        vec![],
        vec![],
    );
    assert!(
        matches!(ch_ann_refuse, Err(ref r) if r.reason.contains("contrast-min") && r.reason.contains("surface")),
        "expected chart annotation surface refusal, got {ch_ann_refuse:?}"
    );

    let dg_edge_refuse = run_custom(
        "repro-dg-edge-refuse",
        KIND_DIAGRAM,
        json!({
            "title": "Outline diagram edge pill on mid-grey surface",
            "nodes": [{ "id": "a", "label": "A" }, { "id": "b", "label": "B" }],
            "edges": [{ "from": "a", "to": "b", "label": "ok" }],
            "rights": rights()
        }),
        vec![
            ("ground", json!("#ffffff")),
            ("surface", json!("#808080")),
            ("contrast-min", json!(7.0)),
        ],
        vec![("paint", json!("outline"))],
        vec![],
    );
    assert!(
        matches!(dg_edge_refuse, Err(ref r) if r.reason.contains("contrast-min") && r.reason.contains("surface")),
        "expected outline diagram edge pill surface refusal, got {dg_edge_refuse:?}"
    );

    let cd_src_out = run_custom(
        "repro-cd-src-too-small",
        KIND_CARD,
        json!({
            "title": "Source footer at 10.5px on #858585",
            "text": "Body text",
            "source": "Telemetry",
            "rights": rights()
        }),
        vec![
            ("surface", json!("#858585")),
            ("contrast-min", json!(4.5)),
            ("type-base", json!(13)),
        ],
        vec![],
        vec![],
    );
    assert!(
        cd_src_out.as_ref().is_ok_and(|out| {
            out.not_followed.iter().any(|nf| {
                nf.category == "look"
                    && nf.field == "type-base"
                    && nf.reason.as_deref().is_some_and(|r| r.contains("#858585"))
            })
        }),
        "10.5 px is too thin on this grey, the usual size is not, and that is told: {cd_src_out:?}"
    );

    // 10. Diagram narrowestWidth 120 refuses upfront in Graphics::assemble without creating versions/.
    let dg_narrow_refuse = run_custom(
        "repro-dg-narrow-refuse",
        KIND_DIAGRAM,
        json!({
            "title": "Too narrow",
            "narrowestWidth": 120,
            "nodes": [{ "id": "a", "label": "A" }, { "id": "b", "label": "B" }],
            "edges": [{ "from": "a", "to": "b" }],
            "rights": rights()
        }),
        vec![],
        vec![],
        vec![],
    );
    assert!(
        matches!(dg_narrow_refuse, Err(ref r) if r.reason.contains("narrowestWidth")),
        "expected upfront narrowestWidth refusal on neutral diagram, got {dg_narrow_refuse:?}"
    );
    assert!(
        !world
            .dir
            .join("works/repro-dg-narrow-refuse/versions")
            .exists()
    );

    // 11. Grouping multiple palette adjustments preserves requested value array and all rendered changes.
    let pale_pal_ok = run_custom(
        "repro-pale-pal-group",
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Grouped palette not_followed",
            "takeaway": "Preserves array value and all reasons",
            "series": [
                { "name": "A", "points": [{ "x": "X", "y": 10 }] },
                { "name": "B", "points": [{ "x": "X", "y": 20 }] },
                { "name": "C", "points": [{ "x": "X", "y": 30 }] }
            ],
            "rights": rights()
        }),
        vec![("palette", json!(["#bfdbfe", "#fde68a", "#fbcfe8"]))],
        vec![],
        vec![],
    )
    .unwrap();
    assert_eq!(pale_pal_ok.state, OrderState::Made);
    let pal_nf = pale_pal_ok
        .not_followed
        .iter()
        .find(|nf| nf.category == "look" && nf.field == "palette")
        .expect("expected look.palette in not_followed");
    assert_eq!(
        pal_nf.value,
        Some(json!(["#bfdbfe", "#fde68a", "#fbcfe8"])),
        "not_followed value must keep the requested palette array: {pal_nf:?}"
    );
    let pal_reason = pal_nf.reason.as_deref().unwrap_or("");
    assert!(
        pal_reason.contains("#bfdbfe")
            && pal_reason.contains("#fde68a")
            && pal_reason.contains("#fbcfe8"),
        "not_followed reason must name every adjusted palette colour: {pal_reason}"
    );

    // 12. LabelBacking::Halo contrast + markup named swatch category != "graphic.palette".
    let halo_mk = run_custom(
        "repro-halo-swatch",
        KIND_MARKUP,
        json!({
            "title": "Halo & named swatch tracking",
            "picture": "picture",
            "items": [{ "type": "arrow", "id": "a", "from": [100, 100], "to": [700, 700], "label": "Mark", "color": "yellow" }],
            "rights": rights()
        }),
        vec![],
        vec![
            ("label-backing", json!("none")),
            ("mark-contrast-min", json!(4.5)),
        ],
        vec![cgs::noun::Input::Blob {
            role: "picture".to_owned(),
            descriptor: white_pic_desc.clone(),
        }],
    )
    .unwrap();
    assert_eq!(halo_mk.state, OrderState::Made, "{:?}", halo_mk.reasons);
    let halo_ch = std::fs::read_to_string(
        world
            .dir
            .join("works/repro-halo-swatch/versions/1/chain.toml"),
    )
    .unwrap();
    assert!(
        !halo_ch.contains("\"palette\""),
        "markup named swatch must not claim nonexistent graphic.palette: {halo_ch}"
    );
}

#[test]
fn look_type_sizes_scale_for_narrowest_width_and_record_in_chain() {
    let world = World::new("look-type-scale");

    // 1. Reproduce cgsd's contracted diagram order with slate-studio (type-base = 24) and narrowestWidth = 299.
    let slate_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.diagram" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [
            { "kind": "own", "source": "cdsg", "commit": "2222222222222222222222222222222222222222" },
            { "kind": "own", "source": "cdsl", "commit": "3333333333333333333333333333333333333333" }
        ],
        "pieces": [
            { "piece": "cdsg", "commit": "2222222222222222222222222222222222222222" },
            { "piece": "cdsl", "commit": "3333333333333333333333333333333333333333" }
        ],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000001",
                "asked": "clean-diagram",
                "resolved": "clean-diagram",
                "about": "Clean diagram",
                "fields": [
                    { "id": "look", "value": "slate-studio", "level": "clean-diagram", "about": "look" },
                    { "id": "stroke-width", "value": 1.5, "level": "clean-diagram", "about": "sw" },
                    { "id": "radius", "value": 8, "level": "clean-diagram", "about": "rad" },
                    { "id": "canvas-ground", "value": "look-surface", "level": "clean-diagram", "about": "cg" },
                    { "id": "mark-contrast-min", "value": 3.5, "level": "clean-diagram", "about": "mc" },
                    { "id": "label-backing", "value": "pill", "level": "clean-diagram", "about": "lb" },
                    { "id": "number-format", "value": "compact-si", "level": "clean-diagram", "about": "nf" },
                    { "id": "dash-style", "value": "solid", "level": "clean-diagram", "about": "ds" },
                    { "id": "element-gap", "value": 18, "level": "clean-diagram", "about": "eg" }
                ],
                "words": [],
                "examples": []
            },
            "look": {
                "piece": "cdsl",
                "commit": "3333333333333333333333333333333333333333",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000002",
                "asked": "slate-studio",
                "resolved": "slate-studio",
                "about": "Slate studio",
                "fields": [
                    { "id": "ground", "value": "#FFFFFF", "level": "slate-studio", "about": "g" },
                    { "id": "surface", "value": "#F8FAFC", "level": "slate-studio", "about": "s" },
                    { "id": "surface-alt", "value": "#F1F5F9", "level": "slate-studio", "about": "sa" },
                    { "id": "ink", "value": "#0F172A", "level": "slate-studio", "about": "ink" },
                    { "id": "ink-muted", "value": "#475569", "level": "slate-studio", "about": "im" },
                    { "id": "accent", "value": "#0369A1", "level": "slate-studio", "about": "ac" },
                    { "id": "accent-ink", "value": "#FFFFFF", "level": "slate-studio", "about": "ai" },
                    { "id": "border", "value": "#CBD5E1", "level": "slate-studio", "about": "b" },
                    { "id": "contrast-min", "value": 4.5, "level": "slate-studio", "about": "cm" },
                    { "id": "type-base", "value": 24, "level": "slate-studio", "about": "tb" },
                    { "id": "type-ratio", "value": 1.25, "level": "slate-studio", "about": "tr" }
                ],
                "words": [],
                "examples": []
            }
        }
    }));

    let mut deck_diag = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "Part hand-over flow",
            "direction": "left-to-right",
            "narrowestWidth": 299,
            "nodes": [
                { "id": "order", "label": "Deck order" },
                { "id": "part", "label": "Diagram SVG", "highlight": true }
            ],
            "edges": [
                { "from": "order", "to": "part", "label": "hand-over" }
            ],
            "rights": rights()
        }),
    );
    deck_diag.work = Some("slate-deck-299".to_owned());
    deck_diag
        .entries
        .insert("graphic".to_owned(), "clean-diagram".to_owned());
    deck_diag
        .entries
        .insert("look".to_owned(), "slate-studio".to_owned());
    let deck_out = kit::run(&Graphics, &deck_diag, &world.env(&deck_diag, &slate_door)).unwrap();
    assert_eq!(deck_out.state, OrderState::Made, "{:?}", deck_out.reasons);
    assert!(
        !deck_out
            .not_followed
            .iter()
            .any(|nf| nf.category == "look" && nf.field == "type-base"),
        "type-base holds at narrowestWidth and must stay in used fields, not not_followed: {:?}",
        deck_out.not_followed
    );
    let deck_ch_txt =
        std::fs::read_to_string(world.dir.join("works/slate-deck-299/versions/1/chain.toml"))
            .unwrap();
    let deck_ch: toml::Value = toml::from_str(&deck_ch_txt).unwrap();
    let design_step = deck_ch["step"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s.get("entries").is_some())
        .unwrap();
    let look_design = design_step["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e.get("part").and_then(|v| v.as_str()) == Some("look"))
        .unwrap();
    let used_vec: Vec<&str> = look_design["fields_used"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(
        used_vec.contains(&"type-base"),
        "type-base must appear in fields_used: {used_vec:?}"
    );
    let make_step = deck_ch["step"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s.get("settings").is_some())
        .unwrap();
    let adjs = make_step["settings"]["colourAdjustments"]
        .as_array()
        .expect("expected colourAdjustments reporting type-base scaling");
    assert!(
        adjs.iter().any(|a| {
            a.get("category").and_then(|v| v.as_str()) == Some("look")
                && a.get("field").and_then(|v| v.as_str()) == Some("type-base")
                && a.get("requested").and_then(|v| v.as_str()) == Some("24 px")
                && a.get("reason")
                    .and_then(|v| v.as_str())
                    .is_some_and(|r| r.contains("299"))
        }),
        "{adjs:?}"
    );
    let deck_svg = String::from_utf8(
        read_outputs(
            &world.store,
            deck_out.creations[0].creation,
            deck_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    assert!(
        !deck_svg.contains(">Diagra<"),
        "diagram node label should wrap between words, not mid-word: {deck_svg}"
    );
    let marks_items = deck_ch["marks"]["items"].as_array().unwrap();
    let order_pos = marks_items
        .iter()
        .find(|m| m.get("id").and_then(|v| v.as_str()) == Some("node.order"))
        .unwrap()["position"]
        .as_array()
        .unwrap();
    let part_pos = marks_items
        .iter()
        .find(|m| m.get("id").and_then(|v| v.as_str()) == Some("node.part"))
        .unwrap()["position"]
        .as_array()
        .unwrap();
    assert!(
        part_pos[0].as_integer().unwrap() > order_pos[0].as_integer().unwrap(),
        "left-to-right 2-node diagram fits canvas width and must not flip to vertical: order={order_pos:?} part={part_pos:?}"
    );

    // 2. Proportional scaling of both type-base and type-steps preserves their ratios across chart, card, and diagram.
    let steps_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsl", "commit": "3333333333333333333333333333333333333333" }],
        "pieces": [{ "piece": "cdsl", "commit": "3333333333333333333333333333333333333333" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "look": {
                "piece": "cdsl",
                "commit": "3333333333333333333333333333333333333333",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000003",
                "asked": "steps-look",
                "resolved": "steps-look",
                "about": "Steps look",
                "fields": [
                    { "id": "ground", "value": "#FFFFFF", "level": "steps-look", "about": "g" },
                    { "id": "surface", "value": "#F8FAFC", "level": "steps-look", "about": "s" },
                    { "id": "ink", "value": "#0F172A", "level": "steps-look", "about": "i" },
                    { "id": "contrast-min", "value": 4.5, "level": "steps-look", "about": "c" },
                    { "id": "type-base", "value": 16, "level": "steps-look", "about": "tb" },
                    { "id": "type-steps", "value": [12, 16, 22, 28], "level": "steps-look", "about": "ts" }
                ],
                "words": [],
                "examples": []
            }
        }
    }));
    let mut steps_card = make_order(
        KIND_CARD,
        json!({
            "title": "Steps card",
            "narrowestWidth": 299,
            "number": { "value": "42", "label": "ms median", "delta": "-4 ms" },
            "text": "Title and subtitle keep exact step ratio.",
            "source": "Latency log",
            "rights": rights()
        }),
    );
    steps_card.work = Some("steps-card-299".to_owned());
    steps_card
        .entries
        .insert("look".to_owned(), "steps-look".to_owned());
    let sc_out = kit::run(&Graphics, &steps_card, &world.env(&steps_card, &steps_door)).unwrap();
    assert_eq!(sc_out.state, OrderState::Made, "{:?}", sc_out.reasons);
    assert!(
        !sc_out.not_followed.iter().any(
            |nf| nf.category == "look" && (nf.field == "type-base" || nf.field == "type-steps")
        ),
        "{:?}",
        sc_out.not_followed
    );
    let sc_ch_txt =
        std::fs::read_to_string(world.dir.join("works/steps-card-299/versions/1/chain.toml"))
            .unwrap();
    let sc_ch: toml::Value = toml::from_str(&sc_ch_txt).unwrap();
    let sc_make = sc_ch["step"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s.get("settings").is_some())
        .unwrap();
    let sc_adjs = sc_make["settings"]["colourAdjustments"].as_array().unwrap();
    assert!(
        sc_adjs
            .iter()
            .any(|a| a.get("field").and_then(|v| v.as_str()) == Some("type-base")),
        "{sc_adjs:?}"
    );
    let ts_adj = sc_adjs
        .iter()
        .find(|a| a.get("field").and_then(|v| v.as_str()) == Some("type-steps"))
        .expect("expected type-steps scaling entry in colourAdjustments");
    // Verify title/subtitle ratio (28 / 22) is preserved in the rendered card SVG.
    let sc_svg = String::from_utf8(
        read_outputs(
            &world.store,
            sc_out.creations[0].creation,
            sc_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    let sc_doc = usvg::roxmltree::Document::parse(&sc_svg).unwrap();
    let title_fs: f64 = sc_doc
        .descendants()
        .find(|n| n.attribute("id") == Some("mark-title"))
        .and_then(|g| {
            g.descendants()
                .find_map(|t| t.attribute("font-size")?.parse().ok())
        })
        .unwrap();
    let sub_fs: f64 = sc_doc
        .descendants()
        .find(|n| n.attribute("id") == Some("mark-number"))
        .and_then(|g| {
            g.descendants()
                .filter(|t| t.text() == Some("ms median"))
                .find_map(|t| t.attribute("font-size")?.parse().ok())
        })
        .unwrap();
    let svg_tb = sc_svg_type_base(sc_adjs);
    assert!(
        (title_fs / sub_fs - 28.0 / 22.0).abs() < 0.03,
        "expected title/subtitle ratio 28/22, got {title_fs}/{sub_fs} ({ts_adj:?})"
    );
    assert!(
        (title_fs / (28.0 / 16.0 * svg_tb) - 1.0).abs() < 0.03,
        "expected title scaled proportionally to {svg_tb} px, got {title_fs} ({ts_adj:?})"
    );
    let rendered_steps: Vec<f64> = ts_adj["rendered"]
        .as_str()
        .unwrap()
        .trim_matches(['[', ']'])
        .split(',')
        .map(|s| s.trim().trim_end_matches(" px").parse().unwrap())
        .collect();
    let req_steps = [12.0, 16.0, 22.0, 28.0];
    let step_factor = svg_tb / 16.0;
    assert_eq!(rendered_steps.len(), req_steps.len(), "{ts_adj:?}");
    for (req, ren) in req_steps.iter().zip(&rendered_steps) {
        assert!(
            (*ren / (req * step_factor) - 1.0).abs() < 0.03,
            "step {req} -> {ren} diverged from factor {step_factor:.4} ({ts_adj:?})"
        );
    }

    // 3. A size that cannot be read at this width gives way, and that is told.
    let mut cap_ord = make_order(
        KIND_CARD,
        json!({
            "title": "Too narrow even at 34 px cap",
            "narrowestWidth": 180,
            "source": "Bench",
            "rights": rights()
        }),
    );
    cap_ord.work = Some("steps-cap-refuse".to_owned());
    cap_ord
        .entries
        .insert("look".to_owned(), "steps-look".to_owned());
    let capped = kit::run(&Graphics, &cap_ord, &world.env(&cap_ord, &steps_door)).unwrap();
    assert_eq!(capped.state, OrderState::Made, "{:?}", capped.reasons);
    assert!(
        gave_way(&capped, "type-base", "smallest serviceable width"),
        "{:?}",
        capped.not_followed
    );
}

fn sc_svg_type_base(adjs: &[toml::Value]) -> f64 {
    adjs.iter()
        .find(|a| a.get("field").and_then(|v| v.as_str()) == Some("type-base"))
        .and_then(|a| a.get("rendered")?.as_str())
        .and_then(|s| s.trim_end_matches(" px").trim().parse::<f64>().ok())
        .unwrap_or(16.0)
}

#[test]
fn type_scaling_regressions_hold_and_refuse_upfront() {
    let world = World::new("type-scale");

    // 1. Wide top-to-bottom sibling diagram exceeding 9.0 px readability after widening must refuse upfront.
    let diag_door = look_door(
        "diag-tb16",
        json!([
            { "id": "ground", "value": "#FFFFFF", "level": "diag-tb16", "about": "g" },
            { "id": "surface", "value": "#F8FAFC", "level": "diag-tb16", "about": "s" },
            { "id": "ink", "value": "#0F172A", "level": "diag-tb16", "about": "i" },
            { "id": "contrast-min", "value": 4.5, "level": "diag-tb16", "about": "c" },
            { "id": "type-base", "value": 16, "level": "diag-tb16", "about": "tb" }
        ]),
    );
    let mut wide_diag = make_order(
        KIND_DIAGRAM,
        json!({
            "title": "Wide top-to-bottom branches",
            "direction": "top-to-bottom",
            "narrowestWidth": 299,
            "nodes": [
                { "id": "root", "label": "Root" },
                { "id": "b1", "label": "AuthenticationModule" },
                { "id": "b2", "label": "OrchestrationService" },
                { "id": "b3", "label": "ObservabilityPipeline" }
            ],
            "edges": [
                { "from": "root", "to": "b1" },
                { "from": "root", "to": "b2" },
                { "from": "root", "to": "b3" }
            ],
            "rights": rights()
        }),
    );
    wide_diag.work = Some("wide-tb-refuse".to_owned());
    wide_diag
        .entries
        .insert("look".to_owned(), "diag-tb16".to_owned());
    let wide_err = kit::run(&Graphics, &wide_diag, &world.env(&wide_diag, &diag_door)).unwrap_err();
    assert!(
        wide_err.reason.contains("smallest serviceable width"),
        "{wide_err:?}"
    );
    assert!(!world.dir.join("works/wide-tb-refuse/versions").exists());

    // 2. Card with long KPI number shrinks num_sz no further than narrowestWidth allows.
    let card_door = look_door(
        "card-steps",
        json!([
            { "id": "ground", "value": "#FFFFFF", "level": "card-steps", "about": "g" },
            { "id": "surface", "value": "#F8FAFC", "level": "card-steps", "about": "s" },
            { "id": "ink", "value": "#0F172A", "level": "card-steps", "about": "i" },
            { "id": "contrast-min", "value": 4.5, "level": "card-steps", "about": "c" },
            { "id": "type-base", "value": 18, "level": "card-steps", "about": "tb" },
            { "id": "type-steps", "value": [18, 22, 28, 36], "level": "card-steps", "about": "ts" }
        ]),
    );
    let mut long_num_card = make_order(
        KIND_CARD,
        json!({
            "title": "KPI",
            "narrowestWidth": 240,
            "number": { "value": "999,999,999,999,999,999" },
            "rights": rights()
        }),
    );
    long_num_card.work = Some("card-long-num-240".to_owned());
    long_num_card
        .entries
        .insert("look".to_owned(), "card-steps".to_owned());
    let lc_out = kit::run(
        &Graphics,
        &long_num_card,
        &world.env(&long_num_card, &card_door),
    )
    .unwrap();
    assert_eq!(lc_out.state, OrderState::Made, "{:?}", lc_out.reasons);

    // 3. Chart whose type-steps set title/subtitle smaller than small_size scales to stay readable at 340 px.
    let chart_steps_door = look_door(
        "chart-sub-steps",
        json!([
            { "id": "ground", "value": "#FFFFFF", "level": "chart-sub-steps", "about": "g" },
            { "id": "surface", "value": "#F8FAFC", "level": "chart-sub-steps", "about": "s" },
            { "id": "ink", "value": "#0F172A", "level": "chart-sub-steps", "about": "i" },
            { "id": "contrast-min", "value": 4.5, "level": "chart-sub-steps", "about": "c" },
            { "id": "type-base", "value": 24, "level": "chart-sub-steps", "about": "tb" },
            { "id": "type-steps", "value": [12, 14, 16], "level": "chart-sub-steps", "about": "ts" }
        ]),
    );
    let mut sub_chart = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Compact heading",
            "takeaway": "Subtitle drives phone floor",
            "narrowestWidth": 340,
            "series": [{ "name": "Runs", "points": [{ "x": "A", "y": 10 }, { "x": "B", "y": 20 }] }],
            "rights": rights()
        }),
    );
    sub_chart.work = Some("chart-sub-340".to_owned());
    sub_chart
        .entries
        .insert("look".to_owned(), "chart-sub-steps".to_owned());
    let sc_out = kit::run(
        &Graphics,
        &sub_chart,
        &world.env(&sub_chart, &chart_steps_door),
    )
    .unwrap();
    assert_eq!(sc_out.state, OrderState::Made, "{:?}", sc_out.reasons);

    // 4. Markup tries narrower 640 px canvas before enlarging or refusing at 1000 px.
    let empty_bundle = world.dir.join("empty-door.json");
    write_bundle_file(&empty_bundle, Map::new());
    let empty_door = FileDoor::new(&empty_bundle);
    let seed_ord = make_order(
        KIND_ICON,
        json!({
            "name": "Seed",
            "shapes": [{ "type": "rect", "x": 4, "y": 4, "width": 16, "height": 16, "fill": true }],
            "rights": rights()
        }),
    );
    let seed_out = kit::run(&Graphics, &seed_ord, &world.env(&seed_ord, &empty_door)).unwrap();
    let seed_info = world
        .store
        .info(seed_out.creations[0].creation, VersionQuery::Latest)
        .unwrap();
    let seed_png = seed_info
        .outputs
        .iter()
        .find(|o| o.role == "png")
        .unwrap()
        .descriptor
        .clone();
    let mk_ok_door = look_door(
        "mk-26",
        json!([
            { "id": "ground", "value": "#FFFFFF", "level": "mk-26", "about": "g" },
            { "id": "surface", "value": "#F8FAFC", "level": "mk-26", "about": "s" },
            { "id": "ink", "value": "#0F172A", "level": "mk-26", "about": "i" },
            { "id": "contrast-min", "value": 4.5, "level": "mk-26", "about": "c" },
            { "id": "type-base", "value": 26, "level": "mk-26", "about": "tb" }
        ]),
    );
    let mut mk_ok = make_order(
        KIND_MARKUP,
        json!({
            "title": "Markup 640 first",
            "narrowestWidth": 299,
            "picture": "picture",
            "items": [{ "type": "callout", "id": "note", "at": [350, 350], "labelAt": [700, 300], "text": "Check" }],
            "rights": rights()
        }),
    );
    mk_ok.inputs.push(cgs::noun::Input::Blob {
        role: "picture".to_owned(),
        descriptor: seed_png.clone(),
    });
    mk_ok.work = Some("mk-640-first".to_owned());
    mk_ok.entries.insert("look".to_owned(), "mk-26".to_owned());
    let mk_ok_out = kit::run(&Graphics, &mk_ok, &world.env(&mk_ok, &mk_ok_door)).unwrap();
    assert_eq!(mk_ok_out.state, OrderState::Made, "{:?}", mk_ok_out.reasons);
    let mk_ch_txt =
        std::fs::read_to_string(world.dir.join("works/mk-640-first/versions/1/chain.toml"))
            .unwrap();
    let mk_ch: toml::Value = toml::from_str(&mk_ch_txt).unwrap();
    let mk_make = mk_ch["step"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s.get("settings").is_some())
        .unwrap();
    assert!(
        mk_make["settings"].get("colourAdjustments").is_none(),
        "640 px canvas needs no type-base enlargement: {:?}",
        mk_make["settings"]
    );

    let mk_refuse_door = look_door(
        "mk-24",
        json!([
            { "id": "ground", "value": "#FFFFFF", "level": "mk-24", "about": "g" },
            { "id": "surface", "value": "#F8FAFC", "level": "mk-24", "about": "s" },
            { "id": "ink", "value": "#0F172A", "level": "mk-24", "about": "i" },
            { "id": "contrast-min", "value": 4.5, "level": "mk-24", "about": "c" },
            { "id": "type-base", "value": 24, "level": "mk-24", "about": "tb" }
        ]),
    );
    let mut mk_ref = make_order(
        KIND_MARKUP,
        json!({
            "title": "Markup 640 refusal width",
            "narrowestWidth": 220,
            "picture": "picture",
            "items": [{ "type": "callout", "id": "note", "at": [350, 350], "labelAt": [700, 300], "text": "Gap" }],
            "rights": rights()
        }),
    );
    mk_ref.inputs.push(cgs::noun::Input::Blob {
        role: "picture".to_owned(),
        descriptor: seed_png,
    });
    mk_ref.work = Some("mk-640-refuse".to_owned());
    mk_ref.entries.insert("look".to_owned(), "mk-24".to_owned());
    let marked = kit::run(&Graphics, &mk_ref, &world.env(&mk_ref, &mk_refuse_door)).unwrap();
    assert_eq!(marked.state, OrderState::Made, "{:?}", marked.reasons);
    assert!(
        gave_way(&marked, "type-base", "smallest serviceable width is 226 px"),
        "{:?}",
        marked.not_followed
    );

    // 5. Colour-only look without type-base/type-steps must not log look.type-base in colourAdjustments.
    let no_tb_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [
            { "kind": "own", "source": "cdsl", "commit": "3333333333333333333333333333333333333333" },
            { "kind": "own", "source": "cdsg", "commit": "2222222222222222222222222222222222222222" }
        ],
        "pieces": [
            { "piece": "cdsl", "commit": "3333333333333333333333333333333333333333" },
            { "piece": "cdsg", "commit": "2222222222222222222222222222222222222222" }
        ],
        "rules": {},
        "provenance": {},
        "entries": {
            "look": {
                "piece": "cdsl",
                "commit": "3333333333333333333333333333333333333333",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000005",
                "asked": "colour-only",
                "resolved": "colour-only",
                "about": "Colour-only look",
                "fields": [
                    { "id": "ground", "value": "#FFFFFF", "level": "colour-only", "about": "g" },
                    { "id": "surface", "value": "#F8FAFC", "level": "colour-only", "about": "s" },
                    { "id": "ink", "value": "#0F172A", "level": "colour-only", "about": "i" }
                ],
                "words": [],
                "examples": []
            },
            "graphic": {
                "piece": "cdsg",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000006",
                "asked": "wide-chart",
                "resolved": "wide-chart",
                "about": "1000 px chart",
                "fields": [
                    { "id": "canvas-width", "value": 1000, "level": "wide-chart", "about": "cw" }
                ],
                "words": [],
                "examples": []
            }
        }
    }));
    let mut no_tb_ord = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Neutral sizing without look.type-base",
            "takeaway": "No unrequested type-base claim",
            "narrowestWidth": 320,
            "series": [{ "name": "Runs", "points": [{ "x": "A", "y": 10 }, { "x": "B", "y": 20 }] }],
            "rights": rights()
        }),
    );
    no_tb_ord.work = Some("chart-no-tb-adj".to_owned());
    no_tb_ord
        .entries
        .insert("look".to_owned(), "colour-only".to_owned());
    no_tb_ord
        .entries
        .insert("graphic".to_owned(), "wide-chart".to_owned());
    let no_tb_out = kit::run(&Graphics, &no_tb_ord, &world.env(&no_tb_ord, &no_tb_door)).unwrap();
    assert_eq!(no_tb_out.state, OrderState::Made, "{:?}", no_tb_out.reasons);
    let no_tb_ch_txt = std::fs::read_to_string(
        world
            .dir
            .join("works/chart-no-tb-adj/versions/1/chain.toml"),
    )
    .unwrap();
    let no_tb_ch: toml::Value = toml::from_str(&no_tb_ch_txt).unwrap();
    let no_tb_make = no_tb_ch["step"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s.get("settings").is_some())
        .unwrap();
    let no_tb_has_tb = no_tb_make["settings"]
        .get("colourAdjustments")
        .and_then(|v| v.as_array())
        .is_some_and(|arr| {
            arr.iter()
                .any(|a| a.get("field").and_then(|f| f.as_str()) == Some("type-base"))
        });
    assert!(
        !no_tb_has_tb,
        "look.type-base was not ordered so colourAdjustments must not claim it: {:?}",
        no_tb_make["settings"]
    );

    // 6. Backdrop contrast is evaluated against adapted text size rather than unscaled 10.5 px.
    let contrast_door = look_door(
        "pale-slate-hi",
        json!([
            { "id": "ground", "value": "#b8c0cc", "level": "pale-slate-hi", "about": "g" },
            { "id": "surface", "value": "#b8c0cc", "level": "pale-slate-hi", "about": "s" },
            { "id": "ink", "value": "#000000", "level": "pale-slate-hi", "about": "i" },
            { "id": "contrast-min", "value": 7.0, "level": "pale-slate-hi", "about": "c" },
            { "id": "type-base", "value": 14, "level": "pale-slate-hi", "about": "tb" }
        ]),
    );
    let mut hi_c_chart = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Scaled text meets 7:1 raster contrast",
            "takeaway": "Adapted font reaches required glyph coverage",
            "narrowestWidth": 299,
            "series": [{ "name": "Runs", "points": [{ "x": "A", "y": 10 }, { "x": "B", "y": 20 }] }],
            "rights": rights()
        }),
    );
    hi_c_chart.work = Some("chart-scaled-contrast".to_owned());
    hi_c_chart
        .entries
        .insert("look".to_owned(), "pale-slate-hi".to_owned());
    let hi_c_out = kit::run(
        &Graphics,
        &hi_c_chart,
        &world.env(&hi_c_chart, &contrast_door),
    )
    .unwrap();
    assert_eq!(hi_c_out.state, OrderState::Made, "{:?}", hi_c_out.reasons);

    // 7. Chart width widening caps cleanly at narrowestWidth limit and reports final width in colourAdjustments.
    let chart_widen_door = look_door(
        "chart-18",
        json!([
            { "id": "ground", "value": "#FFFFFF", "level": "chart-18", "about": "g" },
            { "id": "surface", "value": "#F8FAFC", "level": "chart-18", "about": "s" },
            { "id": "ink", "value": "#0F172A", "level": "chart-18", "about": "i" },
            { "id": "contrast-min", "value": 4.5, "level": "chart-18", "about": "c" },
            { "id": "type-base", "value": 18, "level": "chart-18", "about": "tb" }
        ]),
    );
    let mut widen_chart = make_order(
        KIND_CHART,
        json!({
            "chart": "line",
            "title": "Widened chart converges cleanly",
            "takeaway": "Final SVG width matches reported adjustment",
            "narrowestWidth": 420,
            "series": [{
                "name": "Throughput",
                "points": [
                    { "x": "Auth Gateway Step", "y": 12 },
                    { "x": "Validation Worker", "y": 18 },
                    { "x": "Schedule Coordinator", "y": 24 },
                    { "x": "Storage Replica", "y": 19 },
                    { "x": "Artifact Package", "y": 28 },
                    { "x": "Dispatch Telemetry", "y": 31 },
                    { "x": "Verifier Checksum", "y": 27 },
                    { "x": "Publication Signoff", "y": 35 },
                    { "x": "Ingress Router", "y": 22 },
                    { "x": "Egress Relay", "y": 25 }
                ]
            }],
            "rights": rights()
        }),
    );
    widen_chart.work = Some("chart-widen-cap".to_owned());
    widen_chart
        .entries
        .insert("look".to_owned(), "chart-18".to_owned());
    let wid_out = kit::run(
        &Graphics,
        &widen_chart,
        &world.env(&widen_chart, &chart_widen_door),
    )
    .unwrap();
    assert_eq!(
        wid_out.state,
        OrderState::Made,
        "{:?} | {}",
        wid_out.reasons,
        std::fs::read_to_string(
            world
                .dir
                .join("works/chart-widen-cap/versions/1/chain.toml")
        )
        .unwrap_or_default()
        .lines()
        .filter(|l| l.contains("said =") || l.contains("check ="))
        .collect::<Vec<_>>()
        .join("; ")
    );
    let wid_svg = String::from_utf8(
        read_outputs(
            &world.store,
            wid_out.creations[0].creation,
            wid_out.creations[0].version,
        )["svg"]
            .clone(),
    )
    .unwrap();
    let wid_doc = usvg::roxmltree::Document::parse(&wid_svg).unwrap();
    let actual_w: f64 = wid_doc
        .root_element()
        .attribute("width")
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        actual_w > 700.0,
        "expected widened chart > 700 px rather than snapping back to 640 px, got {actual_w}"
    );
    let wid_ch_txt = std::fs::read_to_string(
        world
            .dir
            .join("works/chart-widen-cap/versions/1/chain.toml"),
    )
    .unwrap();
    let wid_ch: toml::Value = toml::from_str(&wid_ch_txt).unwrap();
    let wid_make = wid_ch["step"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s.get("settings").is_some())
        .unwrap();
    let wid_adj = wid_make["settings"]["colourAdjustments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a.get("field").and_then(|v| v.as_str()) == Some("type-base"))
        .unwrap();
    let expected_w_tag = format!("in {:.0} px SVG", actual_w.round());
    assert!(
        wid_adj["reason"]
            .as_str()
            .is_some_and(|r| r.contains(&expected_w_tag)),
        "expected adjustment reason to cite actual width {expected_w_tag:?}: {wid_adj:?}"
    );
}

/// Whether the look's field was left out for this reason.
fn gave_way(out: &kit::Outcome, field: &str, reason: &str) -> bool {
    out.not_followed.iter().any(|nf| {
        nf.category == "look"
            && nf.field == field
            && nf.reason.as_deref().is_some_and(|r| r.contains(reason))
    })
}

/// What cannot be done is left out and told. A test of its own, so that it answers without the
/// matrix.
#[test]
fn what_cannot_be_done_gives_way_and_is_told() {
    let world = World::new("gives-way");
    let cases = [
        // (work, smallest width it is shown at, the look, field that gives way, its reason)
        (
            "narrow",
            Some(180),
            vec![("type-base", json!(13))],
            "type-base",
            "narrowestWidth",
        ),
        (
            "thin-on-grey",
            None,
            vec![
                ("ground", json!("#808080")),
                ("contrast-min", json!(4.5)),
                ("type-base", json!(13)),
            ],
            "type-base",
            "contrast-min",
        ),
    ];
    for (work, narrowest, look, field, reason) in cases {
        let fields: Vec<Value> = look
            .iter()
            .map(|(id, value)| json!({ "id": id, "value": value, "level": work, "about": id }))
            .collect();
        let mut brief = json!({
            "chart": "bar",
            "title": "What gives way",
            "takeaway": "Two bars",
            "series": [{ "name": "s", "points": [{ "x": "A", "y": 10 }, { "x": "B", "y": 20 }] }],
            "rights": rights()
        });
        if let Some(width) = narrowest {
            brief["narrowestWidth"] = json!(width);
        }
        let mut order = make_order(KIND_CHART, brief);
        order.work = Some(work.to_owned());
        order.entries.insert("look".to_owned(), work.to_owned());
        let door = look_door(work, Value::Array(fields));
        let out = kit::run(&Graphics, &order, &world.env(&order, &door)).unwrap();
        assert_eq!(out.state, OrderState::Made, "{work}: {:?}", out.reasons);
        assert!(
            gave_way(&out, field, reason),
            "{work}: {:?}",
            out.not_followed
        );
    }

    // Two said values that exclude each other are a contradiction, and only the person can end it.
    let look = json!([
        { "id": "ground", "value": "#808080", "level": "mid-grey", "about": "ground" },
        { "id": "contrast-min", "value": 7.0, "level": "mid-grey", "about": "contrast" }
    ]);
    let mut order = make_order(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "What contradicts itself",
            "takeaway": "Two bars",
            "series": [{ "name": "s", "points": [{ "x": "A", "y": 10 }, { "x": "B", "y": 20 }] }],
            "rights": rights()
        }),
    );
    order.work = Some("mid-grey".to_owned());
    order
        .entries
        .insert("look".to_owned(), "mid-grey".to_owned());
    let refused = kit::run(
        &Graphics,
        &order,
        &world.env(&order, &look_door("mid-grey", look)),
    )
    .unwrap_err();
    assert!(
        refused.reason.contains("look.ground (#808080)")
            && refused.reason.contains("look.contrast-min (7)"),
        "{}",
        refused.reason
    );
    assert!(!world.dir.join("works/mid-grey/versions").exists());
}

/// A door that hands over one look with these fields.
fn look_door(look_name: &str, fields: Value) -> StaticDoor {
    StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsl", "commit": "3333333333333333333333333333333333333333" }],
        "pieces": [{ "piece": "cdsl", "commit": "3333333333333333333333333333333333333333" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "look": {
                "piece": "cdsl",
                "commit": "3333333333333333333333333333333333333333",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000004",
                "asked": look_name,
                "resolved": look_name,
                "about": "Regression test look",
                "fields": fields,
                "words": [],
                "examples": []
            }
        }
    }))
}

#[test]
fn a_brand_with_a_logo_puts_it_on_the_card_beside_the_source() {
    let logo = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 100"><rect width="400" height="100" fill="#1d4ed8"/></svg>"##;
    let answer = json!({
        "contract": 1,
        "query": { "kind": "graphic.card" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "brand": {
                "piece": "cdsb",
                "commit": "2222222222222222222222222222222222222222",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000003",
                "asked": "house",
                "resolved": "house",
                "about": "A brand with a logo",
                "fields": [
                    { "id": "display-name", "value": "Demo Works", "level": "house", "about": "name" },
                    { "id": "min-size-px", "value": 20, "level": "house", "about": "size" },
                    { "id": "clear-space", "value": 0.5, "level": "house", "about": "space" }
                ],
                "words": [],
                "examples": []
            }
        }
    });
    struct LogoDoor(Value, &'static [u8]);
    impl cgs::door::Door for LogoDoor {
        fn bundle(&self, query: &cgs::door::Query) -> cgs::Result<cgs::door::Bundle> {
            crate::common::bundle_with(&self.0, query, &[("brand", "horizontal-light.svg", self.1)])
        }
    }
    let world = World::new("card-logo");
    let door = LogoDoor(answer, logo);
    let mut order = make_order(
        KIND_CARD,
        json!({ "title": "Scrub finished", "source": "Weekly run", "rights": rights() }),
    );
    order.entries.insert("brand".to_owned(), "house".to_owned());
    let out = kit::run(&Graphics, &order, &world.env(&order, &door)).unwrap();
    assert_eq!(out.state, OrderState::Made, "{:?}", out.reasons);
    let files = read_outputs(
        &world.store,
        out.creations[0].creation,
        out.creations[0].version,
    );
    let svg = String::from_utf8(files["svg"].clone()).unwrap();
    assert!(svg.contains("data-mark=\"logo\""), "{svg}");
    assert!(svg.contains("data:image/svg+xml;base64,"), "{svg}");
    assert!(svg.contains("aria-label=\"Demo Works\""), "{svg}");
    assert!(
        !out.not_followed.iter().any(|nf| nf.category == "brand"),
        "{:?}",
        out.not_followed
    );
}

#[test]
fn a_drawing_carries_the_faces_its_design_names_and_a_usual_one_none() {
    let world = World::new("carried-faces");
    let order = |work: &str| {
        let value: Value =
            serde_json::from_str(include_str!("../../orders/08-year-area-dual.json")).unwrap();
        let mut order: cgs::noun::Order = serde_json::from_value(value).unwrap();
        order.work = Some(work.to_owned());
        order.order = cgs::noun::OrderId::mint().unwrap();
        order
    };
    let drawn = |order: &cgs::noun::Order, door: &dyn cgs::door::Door| {
        let out = kit::run(&Graphics, order, &world.env(order, door)).unwrap();
        assert_eq!(out.state, OrderState::Made, "{:?}", out.reasons);
        let files = read_outputs(
            &world.store,
            out.creations[0].creation,
            out.creations[0].version,
        );
        String::from_utf8(files["svg"].clone()).unwrap()
    };

    let usual = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "layers": [],
        "pieces": [],
        "entries": {}
    }));
    let svg = drawn(&order("usual-faces"), &usual);
    assert!(!svg.contains("@font-face"), "{svg}");

    let entry = entry_from_toml(
        "cdsl",
        "look",
        "mono",
        "about = \"Mono.\"\n[fields]\nbody-face = [\"Noto Sans Mono\", \"monospace\"]\n",
    );
    let named = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "layers": [],
        "pieces": [],
        "entries": { "look": entry }
    }));
    let mut asking = order("named-faces");
    asking.entries.insert("look".to_owned(), "mono".to_owned());
    let svg = drawn(&asking, &named);
    assert!(
        svg.contains("<style>@font-face { font-family: \"Noto Sans Mono\";"),
        "{}",
        &svg[..svg.len().min(600)]
    );
    // The face is cut to the chart's characters.
    assert!(
        svg.len() < cgs_testfonts::MONO_REGULAR.len(),
        "{}",
        svg.len()
    );
}

#[test]
fn a_german_chart_writes_its_numbers_the_german_way() {
    let world = World::new("german-numbers");
    let door: Value = serde_json::from_str(include_str!("fixtures/door.json")).unwrap();
    let mut order = make_order(
        "graphic.chart",
        json!({
            "chart": "bar",
            "title": "Impulse je Standort",
            "takeaway": "Zuerich zaehlt die meisten Impulse",
            "yLabel": "Impulse",
            "series": [{
                "name": "Impulse",
                "points": [
                    { "x": "Zuerich", "y": 12500 },
                    { "x": "Basel", "y": 1241.5 },
                    { "x": "Bern", "y": 8000, "label": "8000" }
                ]
            }],
            "rights": rights()
        }),
    );
    order.language = Some("de".to_owned());
    let outcome = kit::run(&Graphics, &order, &world.env(&order, &StaticDoor(door))).unwrap();
    assert_eq!(outcome.state, OrderState::Made, "{:?}", outcome.reasons);
    let files = read_outputs(
        &world.store,
        outcome.creations[0].creation,
        outcome.creations[0].version,
    );
    let svg = std::str::from_utf8(&files["svg"]).unwrap();
    // One value reaches 10,000, so every number from 1,000 up is grouped.
    for written in [">12.500<", ">1.241,5<", ">8.000<"] {
        assert!(svg.contains(written), "{written} missing in {svg}");
    }
}

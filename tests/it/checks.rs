use std::collections::BTreeMap;
use std::sync::Mutex;

use cgs::descriptions::Uses;
use cgs::door::Door;
use cgs::kit::{Check, Finding, Generator, Made, MadeOutput, Make};
use cgs::noun::{By, CheckDecl, Declaration, Order, Pixels, Rights};
use cgs::reason::ReasonCode;
use cgs_convert::Converter as _;
use cgsg::generator::{Graphics, USES_TOML};
use serde_json::{Map, Value, json};

use crate::common::{StaticDoor, World, make_order};

struct CaptureCheck {
    inner: Box<dyn Check>,
    slot: std::sync::Arc<Mutex<Option<Finding>>>,
}

impl Check for CaptureCheck {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn code(&self) -> ReasonCode {
        self.inner.code()
    }
    fn run(&self, made: &Made, make: &Make<'_>) -> Finding {
        let finding = self.inner.run(made, make);
        *self.slot.lock().unwrap() = Some(finding.clone());
        finding
    }
}

struct SyntheticCheckGen {
    check_id: &'static str,
    svg: String,
    settings: Map<String, Value>,
    slot: std::sync::Arc<Mutex<Option<Finding>>>,
}

impl Generator for SyntheticCheckGen {
    fn declaration(&self) -> Declaration {
        let mut decl = Graphics.declaration();
        for k in &mut decl.kinds {
            k.marks.clear();
        }
        let code = Graphics
            .checks()
            .into_iter()
            .find(|c| c.id() == self.check_id)
            .map(|c| c.code())
            .unwrap_or(ReasonCode::Defect);
        decl.checks = vec![CheckDecl {
            id: self.check_id.to_owned(),
            code,
            answers: Vec::new(),
        }];
        decl
    }

    fn uses(&self) -> cgs::Result<Option<Uses>> {
        Uses::from_toml(USES_TOML).map(Some)
    }

    fn corrects_itself(&self) -> bool {
        false
    }

    fn checks(&self) -> Vec<Box<dyn Check>> {
        let inner = find_check(self.check_id);
        vec![Box::new(CaptureCheck {
            inner,
            slot: std::sync::Arc::clone(&self.slot),
        })]
    }

    fn assemble(&self, _make: &Make<'_>) -> cgs::Result<Made> {
        Ok(synthetic_made(&self.svg, self.settings.clone()))
    }
}

fn run_check_via_kit(
    check_id: &'static str,
    order: &Order,
    door: &dyn Door,
    svg: &str,
    settings: Map<String, Value>,
) -> Finding {
    let world = World::new("syn-check");
    let slot = std::sync::Arc::new(Mutex::new(None));
    let runner = SyntheticCheckGen {
        check_id,
        svg: svg.to_owned(),
        settings,
        slot: std::sync::Arc::clone(&slot),
    };
    let _ = cgs::kit::run(&runner, order, &world.env(order, door));
    let out = slot.lock().unwrap().take();
    out.unwrap_or_else(|| panic!("check {check_id} was not invoked by kit::run"))
}

fn empty_bundle_door() -> StaticDoor {
    StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.chart" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{
            "kind": "own",
            "source": "cdsb",
            "commit": "2222222222222222222222222222222222222222"
        }],
        "pieces": [{
            "piece": "cdsb",
            "commit": "2222222222222222222222222222222222222222"
        }],
        "rules": {},
        "provenance": {},
        "entries": {}
    }))
}

fn synthetic_made(svg: &str, settings: Map<String, serde_json::Value>) -> Made {
    let dummy_inputs = BTreeMap::new();
    let fonts = cgsg::text::FontSet::load(&dummy_inputs).unwrap();
    let png = cgs_convert::SvgPng
        .convert(
            svg.as_bytes(),
            &cgs_convert::Options {
                width: None,
                height: None,
                fonts: None,
                font_bytes: fonts.raw_bytes().to_vec(),
            },
        )
        .unwrap();
    Made {
        outputs: vec![
            MadeOutput {
                role: "svg".to_owned(),
                bytes: svg.as_bytes().to_vec(),
                media_type: "image/svg+xml".to_owned(),
                pixels: Some(Pixels {
                    width: png.width,
                    height: png.height,
                }),
                duration_ms: None,
            },
            MadeOutput {
                role: "png".to_owned(),
                bytes: png.bytes,
                media_type: "image/png".to_owned(),
                pixels: Some(Pixels {
                    width: png.width,
                    height: png.height,
                }),
                duration_ms: None,
            },
        ],
        alt: BTreeMap::from([("en".to_owned(), "synthetic".to_owned())]),
        captions: Vec::new(),
        language: None,
        rights: Rights {
            holder: "Test".to_owned(),
            license: "CC0-1.0".to_owned(),
            territories: vec!["001".to_owned()],
            audience: "general".to_owned(),
            third_party: Vec::new(),
        },
        people: Vec::new(),
        settings,
        prompt: None,
        seed: None,
        by: By::CODE,
        used_fields: BTreeMap::new(),
        not_followed: Vec::new(),
        adjustments: Vec::new(),
        check_results: Vec::new(),
        marks: Vec::new(),
    }
}

fn find_check(id: &str) -> Box<dyn Check> {
    Graphics
        .checks()
        .into_iter()
        .find(|c| c.id() == id)
        .unwrap_or_else(|| panic!("missing check {id}"))
}

#[test]
fn contrast_check_measures_pixels_after_alpha_and_reports_transparent_unproven() {
    let door = empty_bundle_door();
    let order = make_order(
        "graphic.card",
        json!({ "title": "t", "rights": { "holder": "T", "license": "CC0-1.0", "territories": ["001"], "audience": "general" } }),
    );

    // 1. Low-contrast light grey text on white ground (via translucent fill-opacity) MUST fail!
    let bad_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120" viewBox="0 0 360 120">
      <rect id="cgsg-canvas-bg" x="0" y="0" width="360" height="120" fill="#ffffff"/>
      <g id="mark-label"><text x="30" y="70" font-family="Noto Sans" font-size="24" fill="#111111" fill-opacity="0.22">Faint label</text></g>
      <g id="mark-oob"><rect x="400" y="10" width="40" height="20" fill="#0072b2"/></g>
    </svg>"##;
    let chk = find_check("g.contrast");
    assert_eq!(chk.code(), ReasonCode::Contrast);
    match run_check_via_kit("g.contrast", &order, &door, bad_svg, Map::new()) {
        Finding::Faults(faults) => assert!(!faults.is_empty()),
        other => panic!("expected contrast Faults, got {other:?}"),
    }

    // Extremely faint mark (alpha ~0.02, max_alpha < 16) MUST fail rather than slip past threshold!
    let micro_alpha_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120" viewBox="0 0 360 120">
      <rect id="cgsg-canvas-bg" x="0" y="0" width="360" height="120" fill="#ffffff"/>
      <g id="mark-ghost"><rect x="20" y="20" width="80" height="40" fill="#000000" fill-opacity="0.02"/></g>
    </svg>"##;
    match run_check_via_kit("g.contrast", &order, &door, micro_alpha_svg, Map::new()) {
        Finding::Faults(faults) => assert!(!faults.is_empty()),
        other => panic!("expected contrast fault for micro-alpha mark, got {other:?}"),
    }

    // 2. Transparent canvas without opaque backing under marks MUST be Unproven!
    let transparent_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96" viewBox="0 0 96 96">
      <g id="mark-ring"><circle cx="48" cy="48" r="24" fill="none" stroke="#111111" stroke-width="4"/></g>
    </svg>"##;
    let trans_door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.icon" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "4444444444444444444444444444444444444444",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                "asked": "trans",
                "resolved": "trans",
                "about": "trans",
                "fields": [{ "id": "canvas-ground", "value": "transparent", "level": "trans", "about": "bg" }],
                "words": [],
                "examples": []
            }
        }
    }));
    let trans_order = make_order(
        "graphic.icon",
        json!({ "name": "ring", "shapes": [{"type":"circle","cx":12,"cy":12,"r":6}], "rights": { "holder": "T", "license": "CC0-1.0", "territories": ["001"], "audience": "general" } }),
    );
    assert!(
        matches!(
            run_check_via_kit(
                "g.contrast",
                &trans_order,
                &trans_door,
                transparent_svg,
                Map::new()
            ),
            Finding::Unproven { .. }
        ),
        "transparent icon without backdrop must be Unproven"
    );
}

#[test]
fn cvd_check_catches_red_green_collapse() {
    let door = empty_bundle_door();
    let order = make_order(
        "graphic.chart",
        json!({ "chart": "bar", "title": "t", "takeaway": "x", "series": [{"name":"a","points":[{"x":"1","y":1}]}], "rights": { "holder": "T", "license": "CC0-1.0", "territories": ["001"], "audience": "general" } }),
    );

    // Derive colours directly from rendered SVG series marks (#8f5a20 vs #5d6e22).
    let chk = find_check("g.cvd_separation");
    assert_eq!(chk.code(), ReasonCode::Palette);
    match run_check_via_kit(
        "g.cvd_separation",
        &order,
        &door,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120">
          <rect id="cgsg-canvas-bg" width="360" height="120" fill="#ffffff"/>
          <g id="mark-series-a"><rect x="40" y="20" width="24" height="60" fill="#8f5a20"/></g>
          <g id="mark-series-b"><rect x="70" y="20" width="24" height="60" fill="#5d6e22"/></g>
        </svg>"##,
        Map::new(),
    ) {
        Finding::Faults(f) => assert!(
            f[0].note.contains("protanopia")
                || f[0].note.contains("deuteranopia")
                || f[0].note.contains("greyscale"),
            "{:?}",
            f
        ),
        other => panic!("expected CVD fault, got {other:?}"),
    }

    // Two series with identical #0072b2 palette and no non-colour encoding must fail CVD separation.
    match run_check_via_kit(
        "g.cvd_separation",
        &order,
        &door,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120">
          <rect id="cgsg-canvas-bg" width="360" height="120" fill="#ffffff"/>
          <g id="mark-series-a"><rect x="40" y="20" width="24" height="60" fill="#0072b2"/><text x="52" y="16" font-family="Noto Sans" font-size="12">10</text></g>
          <g id="mark-series-b"><rect x="70" y="20" width="24" height="60" fill="#0072b2"/><text x="82" y="16" font-family="Noto Sans" font-size="12">Peak</text></g>
        </svg>"##,
        Map::new(),
    ) {
        Finding::Faults(f) => assert!(f[0].note.contains("collapse"), "{f:?}"),
        other => panic!("expected identical-series CVD fault, got {other:?}"),
    }

    // Single bar series with red-green highlightX collapse inside the series must fail CVD separation.
    match run_check_via_kit(
        "g.cvd_separation",
        &order,
        &door,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120">
          <rect id="cgsg-canvas-bg" width="360" height="120" fill="#ffffff"/>
          <g id="mark-series-a">
            <rect x="40" y="20" width="24" height="60" fill="#8f5a20"/>
            <rect x="70" y="20" width="24" height="60" fill="#5d6e22"/>
            <text x="82" y="16" font-family="Noto Sans" font-size="12">Peak</text>
          </g>
        </svg>"##,
        Map::new(),
    ) {
        Finding::Faults(f) => assert!(f[0].note.contains("collapse"), "{f:?}"),
        other => panic!("expected highlightX CVD fault, got {other:?}"),
    }

    // Equal-greyscale #e69f00 vs #56b4e9 WITHOUT non-colour encodings (e.g. plain unlabelled bars) must FAIL.
    match run_check_via_kit(
        "g.cvd_separation",
        &order,
        &door,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120">
          <rect id="cgsg-canvas-bg" width="360" height="120" fill="#1c1d1f"/>
          <g id="mark-series-a"><rect x="40" y="20" width="24" height="60" fill="#e69f00"/></g>
          <g id="mark-series-b"><rect x="70" y="20" width="24" height="60" fill="#56b4e9"/></g>
        </svg>"##,
        Map::new(),
    ) {
        Finding::Faults(f) => assert!(f[0].note.contains("greyscale"), "{f:?}"),
        other => panic!("expected greyscale failure on unencoded bars, got {other:?}"),
    }

    // Same equal-greyscale #e69f00 vs #56b4e9 WITH dash, distinct markers, and direct end-labels must PASS.
    assert_eq!(
        run_check_via_kit(
            "g.cvd_separation",
            &order,
            &door,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120">
              <rect id="cgsg-canvas-bg" width="360" height="120" fill="#1c1d1f"/>
              <g id="mark-series-a">
                <path d="M 30 80 L 220 30" fill="none" stroke="#e69f00" stroke-width="2.5"/>
                <circle cx="220" cy="30" r="4" fill="#e69f00"/>
                <g data-series-label="1"><text x="230" y="34" font-family="Noto Sans" font-size="12" fill="#f4f2ee">Captures</text></g>
              </g>
              <g id="mark-series-b">
                <path d="M 30 90 L 220 60" fill="none" stroke="#56b4e9" stroke-width="2.5" stroke-dasharray="6 4"/>
                <rect x="216" y="56" width="8" height="8" fill="#56b4e9"/>
                <g data-series-label="1"><text x="230" y="64" font-family="Noto Sans" font-size="12" fill="#f4f2ee">Stills</text></g>
              </g>
            </svg>"##,
            Map::new(),
        ),
        Finding::Pass
    );

    // Identical dash style on two unlabelled collapsing line series must FAIL (no distinguishing difference).
    assert!(
        matches!(
            run_check_via_kit(
                "g.cvd_separation",
                &order,
                &door,
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120">
                  <rect id="cgsg-canvas-bg" width="360" height="120" fill="#ffffff"/>
                  <g id="mark-series-a"><path d="M 30 80 L 220 30" fill="none" stroke="#8f5a20" stroke-width="2.5" stroke-dasharray="6 4"/></g>
                  <g id="mark-series-b"><path d="M 30 90 L 220 60" fill="none" stroke="#5d6e22" stroke-width="2.5" stroke-dasharray="6 4"/></g>
                </svg>"##,
                Map::new(),
            ),
            Finding::Faults(_)
        ),
        "expected identical-dash collapsing lines to fail"
    );

    // Unequal bar counts (3 rects vs 2 rects) without pattern/label encoding must FAIL on collapsing colours.
    assert!(
        matches!(
            run_check_via_kit(
                "g.cvd_separation",
                &order,
                &door,
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120">
                  <rect id="cgsg-canvas-bg" width="360" height="120" fill="#ffffff"/>
                  <g id="mark-series-a">
                    <rect x="20" y="30" width="16" height="50" fill="#8f5a20"/>
                    <rect x="60" y="40" width="16" height="40" fill="#8f5a20"/>
                    <rect x="100" y="50" width="16" height="30" fill="#8f5a20"/>
                  </g>
                  <g id="mark-series-b">
                    <rect x="38" y="35" width="16" height="45" fill="#5d6e22"/>
                    <rect x="78" y="45" width="16" height="35" fill="#5d6e22"/>
                  </g>
                </svg>"##,
                Map::new(),
            ),
            Finding::Faults(_)
        ),
        "expected unequal-count collapsing bars to fail"
    );
}

#[test]
fn text_fit_phone_size_bounds_zero_baseline_and_diagram_checks_catch_faults() {
    let door = empty_bundle_door();

    // 1. Text overlap + text cut outside canvas + tiny phone text
    let card_order = make_order(
        "graphic.card",
        json!({ "title": "t", "rights": { "holder": "T", "license": "CC0-1.0", "territories": ["001"], "audience": "general" } }),
    );
    let bad_text_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="200" viewBox="0 0 1000 200">
      <rect id="cgsg-canvas-bg" x="0" y="0" width="1000" height="200" fill="#ffffff"/>
      <g id="mark-a"><text x="40" y="60" font-family="Noto Sans" font-size="14" fill="#111111">Overlapping first label</text></g>
      <g id="mark-b"><text x="50" y="62" font-family="Noto Sans" font-size="14" fill="#111111">Second colliding text</text></g>
      <g id="mark-cut"><text x="950" y="150" font-family="Noto Sans" font-size="14" fill="#111111">Cut outside canvas edge</text></g>
    </svg>"##;

    match run_check_via_kit("g.text_fit", &card_order, &door, bad_text_svg, Map::new()) {
        Finding::Faults(f) => {
            assert!(f.iter().any(|x| x.note.contains("overlap")), "{f:?}");
            assert!(f.iter().any(|x| x.note.contains("cut")), "{f:?}");
        }
        other => panic!("expected text_fit faults, got {other:?}"),
    }
    // Without narrowestWidth, g.phone_text is unproven and states readable viewing width.
    match run_check_via_kit("g.phone_text", &card_order, &door, bad_text_svg, Map::new()) {
        Finding::Unproven { note } => {
            assert!(note.contains("readable from 643 px"), "{note}");
        }
        other => panic!("expected unproven phone_text without narrowestWidth, got {other:?}"),
    }
    // With narrowestWidth = 360, g.phone_text fails and states the minimum serviceable width.
    let phone_card_order = make_order(
        "graphic.card",
        json!({ "title": "t", "narrowestWidth": 360, "rights": { "holder": "T", "license": "CC0-1.0", "territories": ["001"], "audience": "general" } }),
    );
    match run_check_via_kit(
        "g.phone_text",
        &phone_card_order,
        &door,
        bad_text_svg,
        Map::new(),
    ) {
        Finding::Faults(f) => {
            assert!(f[0].note.contains("360 px"), "{f:?}");
            assert!(f[0].note.contains("readable from 643 px"), "{f:?}");
        }
        other => panic!("expected phone_text fault with narrowestWidth=360, got {other:?}"),
    }
    // Text whose intrinsic SVG size is < 9 px cannot be rescued by wider viewport scaling.
    let sub_nine_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="120" viewBox="0 0 640 120">
      <rect id="cgsg-canvas-bg" x="0" y="0" width="640" height="120" fill="#ffffff"/>
      <g id="mark-a"><text x="40" y="60" font-family="Noto Sans" font-size="8" fill="#111111">Micro label</text></g>
    </svg>"##;
    match run_check_via_kit(
        "g.phone_text",
        &phone_card_order,
        &door,
        sub_nine_svg,
        Map::new(),
    ) {
        Finding::Faults(f) => {
            assert!(
                f[0].fix
                    .as_deref()
                    .is_some_and(|s| s.contains("font-size") && !s.contains("narrowestWidth >=")),
                "unexpected fix advising impossible viewport width: {:?}",
                f[0]
            );
        }
        other => panic!("expected sub-9px phone_text fault, got {other:?}"),
    }
    match run_check_via_kit(
        "g.canvas_bounds",
        &card_order,
        &door,
        bad_text_svg,
        Map::new(),
    ) {
        Finding::Faults(f) => assert!(!f.is_empty()),
        other => panic!("expected canvas_bounds fault, got {other:?}"),
    }

    // 2. Zero baseline violation measured from rendered Y-axis ticks in mark-plot
    let bar_order = make_order(
        "graphic.chart",
        json!({ "chart": "bar", "title": "t", "takeaway": "x", "series": [{"name":"a","points":[{"x":"A","y":80}]}], "rights": { "holder": "T", "license": "CC0-1.0", "territories": ["001"], "audience": "general" } }),
    );
    match run_check_via_kit(
        "g.zero_baseline",
        &bar_order,
        &door,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="120">
          <rect id="cgsg-canvas-bg" width="360" height="120" fill="#ffffff"/>
          <g id="mark-plot">
            <text x="48" y="95" text-anchor="end" font-family="Noto Sans" font-size="14">50</text>
            <text x="48" y="25" text-anchor="end" font-family="Noto Sans" font-size="14">100</text>
          </g>
        </svg>"##,
        Map::new(),
    ) {
        Finding::Faults(f) => assert!(f[0].note.contains("zero baseline"), "{f:?}"),
        other => panic!("expected zero_baseline fault, got {other:?}"),
    }

    // 3. Diagram curved/straight connector crossing SVG node box
    let diag_order = make_order(
        "graphic.diagram",
        json!({ "title": "d", "nodes": [{"id":"a","label":"A"},{"id":"b","label":"B"},{"id":"c","label":"C"}], "rights": { "holder": "T", "license": "CC0-1.0", "territories": ["001"], "audience": "general" } }),
    );
    match run_check_via_kit(
        "g.diagram_layout",
        &diag_order,
        &door,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="420" height="140">
          <rect id="cgsg-canvas-bg" width="420" height="140" fill="#ffffff"/>
          <g id="mark-node-a"><rect x="20" y="50" width="80" height="40" fill="#f8fafc" stroke="#475569"/></g>
          <g id="mark-node-b"><rect x="160" y="50" width="80" height="40" fill="#f8fafc" stroke="#475569"/></g>
          <g id="mark-node-c"><rect x="300" y="50" width="80" height="40" fill="#f8fafc" stroke="#475569"/></g>
          <g id="mark-edge-a-to-c"><path d="M 100 70 Q 200 70 300 70" fill="none" stroke="#111111" stroke-width="2"/></g>
        </svg>"##,
        Map::new(),
    ) {
        Finding::Faults(f) => assert!(f[0].note.contains("crosses through box \"b\""), "{f:?}"),
        other => panic!("expected diagram_layout fault, got {other:?}"),
    }
}

#[test]
fn cdsq_checks_measure_svg_and_png_and_catch_mismatches() {
    let field = |id: &str, value: serde_json::Value| {
        json!({
            "id": id,
            "value": value,
            "level": "strict",
            "about": id,
        })
    };
    let door = StaticDoor(json!({
        "contract": 1,
        "query": { "kind": "graphic.icon" },
        "loading": { "piece": "cdsa", "commit": "1111111111111111111111111111111111111111" },
        "layers": [{ "kind": "own", "source": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "pieces": [{ "piece": "cdsb", "commit": "2222222222222222222222222222222222222222" }],
        "rules": {},
        "provenance": {},
        "entries": {
            "graphic": {
                "piece": "cdsg",
                "commit": "4444444444444444444444444444444444444444",
                "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                "asked": "strict",
                "resolved": "strict",
                "about": "strict",
                "fields": [
                    field("polarity", json!("dark")),
                    field("canvas-ground", json!("look-ground")),
                    field("canvas-width", json!(96)),
                    field("aspect", json!("1:1")),
                    field("stroke-width", json!(4)),
                    field("radius", json!(10)),
                    field("line-cap", json!("round")),
                    field("line-join", json!("round")),
                    field("fill-opacity", json!(80)),
                ],
                "words": [],
                "examples": []
            },
            "look": {
                "piece": "cdsl",
                "commit": "5555555555555555555555555555555555555555",
                "digest": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
                "asked": "mid-grey",
                "resolved": "mid-grey",
                "about": "mid-grey",
                "fields": [
                    field("polarity", json!("dark")),
                    field("ground", json!("#7f7f7f")),
                    field("contrast-min", json!(3)),
                    field("surface", json!("#1f2937")),
                    field("ink", json!("#f8fafc")),
                    field("accent", json!("#38bdf8")),
                    field("border", json!("#475569")),
                ],
                "words": [],
                "examples": []
            }
        }
    }));
    let order = make_order(
        "graphic.icon",
        json!({ "name": "t", "shapes": [{"type":"circle","cx":12,"cy":12,"r":6}], "rights": { "holder": "T", "license": "CC0-1.0", "territories": ["001"], "audience": "general" } }),
    );

    // Wrong width (120 vs 96), aspect (120x60 vs 1:1), same-luminance wrong-hue ground (#ff0000 vs #7f7f7f),
    // wrong stroke-width, radius, line-cap, line-join, and fill-opacity, plus light-canvas g.polarity check.
    let wrong_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60">
      <rect id="cgsg-canvas-bg" width="120" height="60" fill="#ff0000"/>
      <g id="mark-main">
        <rect x="10" y="10" width="40" height="40" rx="2" fill="#e2e8f0" fill-opacity="0.30" stroke="#111111" stroke-width="2" stroke-linecap="butt" stroke-linejoin="miter"/>
      </g>
    </svg>"##;
    // Dark is said over a said ground of the light side: the ground is the more exact word.
    let dark_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96">
      <rect id="cgsg-canvas-bg" width="96" height="96" fill="#111111"/>
      <g id="mark-main"><circle cx="48" cy="48" r="20" fill="#ffffff"/></g>
    </svg>"##;
    let is_failure = |f: &Finding| matches!(f, Finding::Fail { .. } | Finding::Faults(_));
    assert!(
        is_failure(&run_check_via_kit(
            "g.polarity",
            &order,
            &door,
            dark_svg,
            Map::new()
        )),
        "expected g.polarity to fail on a dark SVG under a light ground"
    );
    for check_id in [
        "g.canvas_ground",
        "g.canvas_width",
        "g.aspect",
        "g.stroke_width",
        "g.radius",
        "g.line_cap",
        "g.line_join",
        "g.fill_opacity",
    ] {
        let f = run_check_via_kit(check_id, &order, &door, wrong_svg, Map::new());
        assert!(
            is_failure(&f),
            "expected {check_id} to fail on mismatched SVG/PNG, got {f:?}"
        );
    }

    // Zero stroked paths -> Unproven (never fake Pass!)
    let empty_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><rect id="cgsg-canvas-bg" width="96" height="96" fill="#0f172a"/></svg>"##;
    assert!(matches!(
        run_check_via_kit("g.line_cap", &order, &door, empty_svg, Map::new()),
        Finding::Unproven { .. }
    ));

    let dl_order = make_order(
        "graphic.diagram",
        json!({ "title": "Bad label", "nodes": [{"id":"a","label":"A"}], "edges": [], "rights": { "holder": "T", "license": "CC0-1.0", "territories": ["001"], "audience": "general" } }),
    );
    let empty_door = empty_bundle_door();

    // 1. g.diagram_layout catches an edge label overlapping a foreign edge.
    let bad_label_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300">
      <rect id="cgsg-canvas-bg" width="400" height="300" fill="#ffffff"/>
      <g id="mark-node-a"><rect x="160" y="20" width="80" height="40" rx="6" fill="#f8fafc" stroke="#111827" stroke-width="1.5"/></g>
      <g id="mark-node-b"><rect x="60" y="130" width="80" height="40" rx="6" fill="#f8fafc" stroke="#111827" stroke-width="1.5"/></g>
      <g id="mark-node-c"><rect x="260" y="130" width="80" height="40" rx="6" fill="#f8fafc" stroke="#111827" stroke-width="1.5"/></g>
      <g id="mark-node-d"><rect x="160" y="230" width="80" height="40" rx="6" fill="#f8fafc" stroke="#111827" stroke-width="1.5"/></g>
      <g id="mark-edge-a-to-b-0"><path d="M 190 60 L 190 95 L 100 95 L 100 130" fill="none" stroke="#4b5563" stroke-width="1.8"/></g>
      <g id="mark-edge-a-to-c-1"><path d="M 210 60 L 210 95 L 300 95 L 300 130" fill="none" stroke="#4b5563" stroke-width="1.8"/></g>
      <g id="mark-edge-a-to-d-2">
        <path d="M 200 60 L 200 230" fill="none" stroke="#4b5563" stroke-width="1.8"/>
        <rect id="cgsg-backing-0" x="170" y="80" width="60" height="26" rx="13" fill="#ffffff" stroke="#cbd5e1"/>
        <text x="200" y="97" text-anchor="middle" font-family="Noto Sans" font-size="13" fill="#111827">picture</text>
      </g>
    </svg>"##;
    let dl_finding = run_check_via_kit(
        "g.diagram_layout",
        &dl_order,
        &empty_door,
        bad_label_svg,
        Map::new(),
    );
    assert!(
        is_failure(&dl_finding),
        "expected g.diagram_layout to flag edge label over foreign edges: {dl_finding:?}"
    );

    // 2. g.diagram_layout catches an edge label covering a bend corner once (not twice even if two edges share that corner).
    let corner_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="240">
      <rect id="cgsg-canvas-bg" width="320" height="240" fill="#ffffff"/>
      <g id="mark-node-a"><rect x="30" y="30" width="80" height="40" rx="6" fill="#f8fafc" stroke="#111827" stroke-width="1.5"/></g>
      <g id="mark-node-b"><rect x="190" y="150" width="80" height="40" rx="6" fill="#f8fafc" stroke="#111827" stroke-width="1.5"/></g>
      <g id="mark-edge-a-to-b-0">
        <path d="M 110 50 L 230 50 L 230 150" fill="none" stroke="#4b5563" stroke-width="1.8"/>
        <rect id="cgsg-backing-0" x="200" y="37" width="60" height="26" rx="13" fill="#ffffff" stroke="#cbd5e1"/>
        <text x="230" y="54" text-anchor="middle" font-family="Noto Sans" font-size="13" fill="#111827">bend</text>
      </g>
      <g id="mark-edge-a-to-b-1">
        <path d="M 110 50 L 230 50 L 230 150" fill="none" stroke="#4b5563" stroke-width="1.8"/>
      </g>
    </svg>"##;
    match run_check_via_kit(
        "g.diagram_layout",
        &dl_order,
        &empty_door,
        corner_svg,
        Map::new(),
    ) {
        Finding::Faults(f) => {
            let corner_hits: Vec<_> = f
                .iter()
                .filter(|x| x.note.contains("covers corner"))
                .collect();
            assert_eq!(
                corner_hits.len(),
                1,
                "expected exactly 1 fault per covered corner: {f:?}"
            );
        }
        other => panic!("expected own-corner label fault, got {other:?}"),
    }

    // 3. g.diagram_layout catches crossing disjoint connectors cleanly.
    let cross_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="260">
      <rect id="cgsg-canvas-bg" width="360" height="260" fill="#ffffff"/>
      <g id="mark-node-a"><rect x="30" y="30" width="70" height="40" rx="6" fill="#f8fafc" stroke="#111827" stroke-width="1.5"/></g>
      <g id="mark-node-b"><rect x="30" y="160" width="70" height="40" rx="6" fill="#f8fafc" stroke="#111827" stroke-width="1.5"/></g>
      <g id="mark-node-c"><rect x="240" y="30" width="70" height="40" rx="6" fill="#f8fafc" stroke="#111827" stroke-width="1.5"/></g>
      <g id="mark-node-d"><rect x="240" y="160" width="70" height="40" rx="6" fill="#f8fafc" stroke="#111827" stroke-width="1.5"/></g>
      <g id="mark-edge-a-to-d-0"><path d="M 100 50 L 170 50 L 170 180 L 240 180" fill="none" stroke="#4b5563" stroke-width="1.8"/></g>
      <g id="mark-edge-b-to-c-1"><path d="M 100 180 L 140 180 L 140 115 L 240 115 L 240 70" fill="none" stroke="#4b5563" stroke-width="1.8"/></g>
    </svg>"##;
    match run_check_via_kit(
        "g.diagram_layout",
        &dl_order,
        &empty_door,
        cross_svg,
        Map::new(),
    ) {
        Finding::Faults(f) => assert!(
            f.iter().any(|x| x.note.contains("cross unnecessarily")),
            "{f:?}"
        ),
        other => panic!("expected crossing connectors fault, got {other:?}"),
    }
}

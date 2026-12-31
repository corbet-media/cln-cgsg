use std::path::Path;

use cgs::Code;
use cgs::descriptions::Uses;
use cgs::kit::Generator;
use cgsg::brief::{self, KIND_CARD, KIND_CHART, KIND_DIAGRAM, KIND_ICON, KIND_MARKUP};
use cgsg::generator::{Graphics, MISTAKES_MD, USES_TOML};
use serde_json::json;

#[test]
fn committed_schemas_match_generated_schemas() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("schema");
    for (kind, (file, expected)) in [KIND_CHART, KIND_DIAGRAM, KIND_ICON, KIND_CARD, KIND_MARKUP]
        .into_iter()
        .zip(brief::schema_files())
    {
        let on_disk = std::fs::read_to_string(root.join(file))
            .unwrap_or_else(|e| panic!("missing schema {file}: {e}"));
        assert_eq!(
            on_disk, expected,
            "stale schema {file}; run cgsg schema --write"
        );
        let schema_val: serde_json::Value = serde_json::from_str(&on_disk).unwrap();
        let examples = schema_val
            .get("examples")
            .and_then(|v| v.as_array())
            .unwrap_or_else(|| panic!("schema {file} missing non-empty examples"));
        assert!(!examples.is_empty(), "schema {file} examples array empty");
        let validator = jsonschema::validator_for(&schema_val).unwrap();
        for ex in examples {
            assert!(
                validator.is_valid(ex),
                "schema {file} rejected its own example for {kind}: {ex}"
            );
            brief::validate(kind, ex.as_object().unwrap()).unwrap();
        }
    }
}

#[test]
fn declaration_uses_and_mistakes_are_valid() {
    let decl = Graphics.declaration();
    decl.check().unwrap();
    let uses = Uses::from_toml(USES_TOML).unwrap();
    assert!(uses.category.contains_key("graphic"));
    assert!(uses.category.contains_key("look"));
    assert!(uses.category.contains_key("tone"));
    // Subjective essence fields stay out of uses.toml so the root reports them in not_followed.
    assert!(!uses.category["graphic"].contains_key("character"));
    assert!(!uses.category["graphic"].contains_key("signature"));
    assert!(!uses.category["graphic"].contains_key("never"));

    let catalog = Graphics
        .tools()
        .unwrap()
        .expect("Graphics must expose tools catalog");
    assert!(catalog.tools.contains_key("own"));
    let tool_findings = cgs::tools::ToolCatalog::validate_dir(Path::new("tools"), Some(&decl));
    assert!(
        tool_findings.is_empty(),
        "tools/ validation findings: {tool_findings:#?}"
    );

    let entries: Vec<&str> = MISTAKES_MD.split("\n## ").skip(1).collect();
    assert!(entries.len() >= 10, "expected typical mistakes catalogue");
    for entry in entries {
        assert!(entry.contains("**what goes wrong**"), "{entry}");
        assert!(entry.contains("**how to spot it**"), "{entry}");
        assert!(entry.contains("**what to do**"), "{entry}");
    }
}

#[test]
fn invalid_briefs_report_all_faults_at_once_with_fix_guidance() {
    let bad_rights = json!({
        "holder": " ",
        "license": "",
        "territories": [],
        "audience": ""
    });

    // Chart: unsupported chart type + blank title + blank takeaway + unknown pixel field + scatter string x
    let chart_err = brief::validate(
        KIND_CHART,
        json!({
            "chart": "pie",
            "title": "   ",
            "takeaway": "",
            "widthPx": 400,
            "series": [{ "name": "a", "points": [{ "x": "Jan", "y": 10 }] }],
            "rights": bad_rights
        })
        .as_object()
        .unwrap(),
    )
    .unwrap_err();
    assert_eq!(chart_err.code, Code::Invalid);
    assert!(chart_err.reason.contains("pie"), "{}", chart_err.reason);
    assert!(
        chart_err.reason.contains("bar, line, area, or scatter"),
        "{}",
        chart_err.reason
    );
    assert!(chart_err.reason.contains("widthPx"), "{}", chart_err.reason);
    assert!(chart_err.reason.contains("title"), "{}", chart_err.reason);
    assert!(
        chart_err.reason.contains("takeaway"),
        "{}",
        chart_err.reason
    );
    assert!(
        chart_err.reason.contains("rights.holder"),
        "{}",
        chart_err.reason
    );
    assert!(
        chart_err.reason.contains("rights.license"),
        "{}",
        chart_err.reason
    );
    assert!(
        chart_err.reason.contains("rights.territories"),
        "{}",
        chart_err.reason
    );
    assert!(
        chart_err.reason.contains("rights.audience"),
        "{}",
        chart_err.reason
    );

    let bar_dup = brief::validate(
        KIND_CHART,
        json!({
            "chart": "bar",
            "title": "Dup numeric x",
            "takeaway": "Refused",
            "series": [{ "name": "a", "points": [{ "x": 1, "y": 10 }, { "x": 1, "y": 20 }] }],
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        })
        .as_object()
        .unwrap(),
    )
    .unwrap_err();
    assert!(
        bar_dup.reason.contains("duplicate category"),
        "{}",
        bar_dup.reason
    );

    let null_nw_err = brief::validate(
        KIND_CARD,
        json!({
            "unknownKey": 1,
            "title": " ",
            "narrowestWidth": null,
            "rights": bad_rights
        })
        .as_object()
        .unwrap(),
    )
    .unwrap_err();
    assert!(
        null_nw_err.reason.contains("title"),
        "{}",
        null_nw_err.reason
    );
    assert!(
        !null_nw_err.reason.contains("narrowestWidth:")
            && !null_nw_err.reason.contains("narrowestWidth ("),
        "null narrowestWidth should not emit spurious fault: {}",
        null_nw_err.reason
    );

    let scatter_err = brief::validate(
        KIND_CHART,
        json!({
            "chart": "scatter",
            "title": " ",
            "takeaway": " ",
            "series": [{ "name": " ", "points": [{ "x": "Jan", "y": 1.0 }] }],
            "rights": bad_rights
        })
        .as_object()
        .unwrap(),
    )
    .unwrap_err();
    assert!(
        scatter_err.reason.contains("scatter requires numeric x"),
        "{}",
        scatter_err.reason
    );
    assert!(
        scatter_err.reason.contains("title"),
        "{}",
        scatter_err.reason
    );
    assert!(
        scatter_err.reason.contains("takeaway"),
        "{}",
        scatter_err.reason
    );
    assert!(
        scatter_err.reason.contains("rights.holder"),
        "{}",
        scatter_err.reason
    );

    // Diagram: unknown group + unknown edge target + self-loop + blank label
    let diag_err = brief::validate(
        KIND_DIAGRAM,
        json!({
            "title": "Flow",
            "groups": [{ "id": "g1", "label": "G1" }],
            "nodes": [
                { "id": "a", "label": "A", "group": "missing-group" },
                { "id": "b", "label": "" }
            ],
            "edges": [
                { "from": "a", "to": "missing-node" },
                { "from": "a", "to": "a" }
            ],
            "rights": bad_rights
        })
        .as_object()
        .unwrap(),
    )
    .unwrap_err();
    assert!(
        diag_err.reason.contains("missing-group"),
        "{}",
        diag_err.reason
    );
    assert!(
        diag_err.reason.contains("missing-node"),
        "{}",
        diag_err.reason
    );
    assert!(diag_err.reason.contains("self-loop"), "{}", diag_err.reason);
    assert!(
        diag_err.reason.contains("rights.license"),
        "{}",
        diag_err.reason
    );

    // Icon: unsupported shape type + coordinate past grid
    let icon_path_err = brief::validate(
        KIND_ICON,
        json!({
            "name": "Bad",
            "grid": 24,
            "shapes": [{ "type": "path", "d": "M0 0" }],
            "rights": bad_rights
        })
        .as_object()
        .unwrap(),
    )
    .unwrap_err();
    assert!(
        icon_path_err.reason.contains("\"path\""),
        "{}",
        icon_path_err.reason
    );
    assert!(
        icon_path_err
            .reason
            .contains("line, rect, circle, polygon, or arc"),
        "{}",
        icon_path_err.reason
    );

    let icon_oob_err = brief::validate(
        KIND_ICON,
        json!({
            "name": "OOB",
            "grid": 24,
            "shapes": [
                { "type": "line", "x1": 0, "y1": 0, "x2": 30, "y2": 10 },
                { "type": "circle", "cx": 22, "cy": 12, "r": 5 }
            ],
            "rights": bad_rights
        })
        .as_object()
        .unwrap(),
    )
    .unwrap_err();
    assert!(
        icon_oob_err.reason.contains("x2 (30)"),
        "{}",
        icon_oob_err.reason
    );
    assert!(
        icon_oob_err.reason.contains("circle"),
        "{}",
        icon_oob_err.reason
    );

    // Card: blank title + blank number value + blank picture
    let card_err = brief::validate(
        KIND_CARD,
        json!({
            "title": "",
            "number": { "value": " " },
            "picture": " ",
            "rights": bad_rights
        })
        .as_object()
        .unwrap(),
    )
    .unwrap_err();
    assert!(card_err.reason.contains("title"), "{}", card_err.reason);
    assert!(
        card_err.reason.contains("number.value"),
        "{}",
        card_err.reason
    );
    assert!(card_err.reason.contains("picture"), "{}", card_err.reason);

    // Markup: > 1000 coordinates, frame overflow, duplicate id, blank text
    let markup_err = brief::validate(
        KIND_MARKUP,
        json!({
            "items": [
                { "type": "frame", "id": "f1", "x": 800, "y": 100, "width": 300, "height": 100 },
                { "type": "callout", "id": "f1", "at": [1200, 100], "labelAt": [100, 100], "text": " " }
            ],
            "rights": bad_rights
        })
        .as_object()
        .unwrap(),
    )
    .unwrap_err();
    assert!(
        markup_err.reason.contains("exceeds 1000"),
        "{}",
        markup_err.reason
    );
    assert!(
        markup_err.reason.contains("duplicate markup id"),
        "{}",
        markup_err.reason
    );
    assert!(
        markup_err.reason.contains("items[1].text"),
        "{}",
        markup_err.reason
    );
}

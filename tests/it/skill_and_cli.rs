use std::path::PathBuf;
use std::process::Command;

use cgs::door::FileDoor;
use cgs::kit;
use cgs::noun::OrderId;
use cgs::store::{OrderState, Store, VersionQuery};
use cgsg::brief::{self, KIND_CHART, KIND_MARKUP};
use cgsg::generator::Graphics;
use serde_json::{Map, Value, json};

use crate::common::{World, make_order, write_bundle_file};

fn cgsg_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cgsg"))
}

#[test]
fn skill_examples_validate_and_render_cleanly() {
    let skill_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("skill/README.md");
    let skill = std::fs::read_to_string(&skill_path).unwrap();
    // At most two pages (~140 lines).
    assert!(
        skill.lines().count() <= 140,
        "skill/README.md should be <= 2 pages"
    );

    // Extract every `### \`graphic.<kind>\` ... ```json ... ``` ` block from skill/README.md.
    let mut examples: Vec<(String, Value)> = Vec::new();
    let mut current_kind: Option<String> = None;
    let mut lines = skill.lines().peekable();
    while let Some(line) = lines.next() {
        if let Some(rest) = line.strip_prefix("### `")
            && let Some(kind) = rest.split('`').next()
            && kind.starts_with("graphic.")
        {
            current_kind = Some(kind.to_owned());
        } else if line.trim() == "```json"
            && let Some(kind) = current_kind.clone()
        {
            let mut body = String::new();
            for inner in lines.by_ref() {
                if inner.trim() == "```" {
                    break;
                }
                body.push_str(inner);
                body.push('\n');
            }
            let val: Value = serde_json::from_str(&body)
                .unwrap_or_else(|e| panic!("invalid JSON example for {kind}: {e}\n{body}"));
            examples.push((kind, val));
        }
    }
    assert_eq!(
        examples.len(),
        5,
        "expected one brief example per kind in skill/README.md"
    );

    let world = World::new("skill-examples");
    let bundle_path = world.dir.join("bundle.json");
    write_bundle_file(&bundle_path, Map::new());
    let door = FileDoor::new(&bundle_path);

    // Seed an input PNG creation so the markup example has a valid store input.
    let seed_ord = make_order(
        "graphic.icon",
        json!({
            "name": "Seed",
            "shapes": [{ "type": "rect", "x": 4, "y": 4, "width": 16, "height": 16, "fill": true }],
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        }),
    );
    let seed_out = kit::run(&Graphics, &seed_ord, &world.env(&seed_ord, &door)).unwrap();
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

    for (kind, brief_val) in examples {
        let schema = brief::schema_for(&kind).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        assert!(
            validator.is_valid(&brief_val),
            "schema rejected skill example for {kind}"
        );

        let mut ord = make_order(&kind, brief_val);
        if kind == KIND_MARKUP {
            ord.inputs.push(cgs::noun::Input::Blob {
                role: "picture".to_owned(),
                descriptor: seed_png.clone(),
            });
        }
        let out = kit::run(&Graphics, &ord, &world.env(&ord, &door)).unwrap();
        assert_eq!(
            out.state,
            OrderState::Made,
            "skill example {kind} failed: {:?}\n{}",
            out.reasons,
            world.failure_summary()
        );
    }
}

#[test]
fn cli_runs_through_root_and_checks_schema_and_store_commands() {
    let bin = cgsg_bin();
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

    // 1. `--help` and `cgsg schema --check`
    let help_out = Command::new(&bin).arg("--help").output().unwrap();
    assert!(help_out.status.success());
    let help_txt = String::from_utf8_lossy(&help_out.stderr);
    assert!(help_txt.contains("offer"), "{help_txt}");
    assert!(help_txt.contains("pick"), "{help_txt}");
    assert!(help_txt.contains("parts"), "{help_txt}");
    assert!(help_txt.contains("schema"), "{help_txt}");

    let schema_check = Command::new(&bin)
        .current_dir(&manifest_dir)
        .args(["schema", "--check"])
        .output()
        .unwrap();
    assert!(
        schema_check.status.success(),
        "schema --check failed: {}",
        String::from_utf8_lossy(&schema_check.stderr)
    );

    // 2. `cgsg declaration`
    let decl_out = Command::new(&bin).arg("declaration").output().unwrap();
    assert!(decl_out.status.success());
    let decl: cgs::noun::Declaration = serde_json::from_slice(&decl_out.stdout).unwrap();
    assert_eq!(decl.letter, "g");
    assert_eq!(decl.kinds.len(), 5);

    // 3. `cgsg run`, `list`, `find`, `info`, `offer`, `pick` through root CLI
    let world = World::new("cli-end-to-end");
    let bundle_path = world.dir.join("bundle.json");
    write_bundle_file(&bundle_path, Map::new());

    // Single work run
    let order_path = world.dir.join("order.json");
    let ord = json!({
        "contract": 1,
        "order": OrderId::mint().unwrap(),
        "kind": KIND_CHART,
        "work": "q3-latency",
        "brief": {
            "chart": "bar",
            "title": "Q3 Latency",
            "takeaway": "Cut in half",
            "series": [{ "name": "p95", "points": [{"x":"Q1","y":200},{"x":"Q3","y":95}] }],
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        },
        "requestedAt": "2026-12-28T19:45:00.000Z[Europe/Zurich]"
    });
    std::fs::write(&order_path, serde_json::to_string_pretty(&ord).unwrap()).unwrap();

    // Run `cgsg run` from an unrelated temp CWD so embedded font materialization is proven offline.
    let run_out = Command::new(&bin)
        .current_dir(std::env::temp_dir())
        .args([
            "run",
            "--order",
            order_path.to_str().unwrap(),
            "--store",
            world.dir.to_str().unwrap(),
            "--door",
            bundle_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        run_out.status.success(),
        "cgsg run failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );

    let list_out = Command::new(&bin)
        .args(["list", "--store", world.dir.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(list_out.status.success());
    let list_json: Value = serde_json::from_slice(&list_out.stdout).unwrap();
    assert_eq!(list_json["works"][0]["name"], "q3-latency");

    let find_out = Command::new(&bin)
        .args(["find", "--store", world.dir.to_str().unwrap(), "q3-latency"])
        .output()
        .unwrap();
    assert!(find_out.status.success());
    assert!(String::from_utf8_lossy(&find_out.stdout).contains("q3-latency"));

    let parts_out = Command::new(&bin)
        .args([
            "parts",
            "--store",
            world.dir.to_str().unwrap(),
            "q3-latency",
        ])
        .output()
        .unwrap();
    assert!(
        parts_out.status.success(),
        "{}",
        String::from_utf8_lossy(&parts_out.stderr)
    );
    let parts_txt = String::from_utf8_lossy(&parts_out.stdout);
    assert!(parts_txt.contains("q3-latency"), "{parts_txt}");
    assert!(parts_txt.contains("cgsg"), "{parts_txt}");

    // Candidate run + offer + pick
    let cand_order_path = world.dir.join("cand-order.json");
    let cand_ord = json!({
        "contract": 1,
        "order": OrderId::mint().unwrap(),
        "kind": KIND_CHART,
        "work": "pick-chart",
        "candidates": 2,
        "pick": "person",
        "brief": ord["brief"],
        "requestedAt": "2026-12-28T19:46:00.000Z[Europe/Zurich]"
    });
    std::fs::write(
        &cand_order_path,
        serde_json::to_string_pretty(&cand_ord).unwrap(),
    )
    .unwrap();
    let cand_run = Command::new(&bin)
        .args([
            "run",
            "--order",
            cand_order_path.to_str().unwrap(),
            "--store",
            world.dir.to_str().unwrap(),
            "--door",
            bundle_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        cand_run.status.success(),
        "{}",
        String::from_utf8_lossy(&cand_run.stderr)
    );

    let offer_out = Command::new(&bin)
        .args([
            "offer",
            "--store",
            world.dir.to_str().unwrap(),
            "--json",
            "pick-chart",
        ])
        .output()
        .unwrap();
    assert!(
        offer_out.status.success(),
        "{}",
        String::from_utf8_lossy(&offer_out.stderr)
    );
    let offer_json: Value = serde_json::from_slice(&offer_out.stdout).unwrap();
    assert_eq!(offer_json["candidates"].as_array().unwrap().len(), 2);

    let pick_out = Command::new(&bin)
        .args([
            "pick",
            "--store",
            world.dir.to_str().unwrap(),
            "--choose",
            "a",
            "--by",
            "ada",
            "pick-chart",
        ])
        .output()
        .unwrap();
    assert!(
        pick_out.status.success(),
        "{}",
        String::from_utf8_lossy(&pick_out.stderr)
    );

    // Zero font directories may stay behind in TMPDIR after success, refusal, or CLI error.
    let tmp_iso = world.dir.join("isolated-tmp");
    std::fs::create_dir_all(&tmp_iso).unwrap();
    let count_font_dirs = || -> usize {
        std::fs::read_dir(&tmp_iso)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with("cgsg-"))
            })
            .count()
    };

    let fresh_ok_path = world.dir.join("fresh-ok-order.json");
    let fresh_ok_ord = json!({
        "contract": 1,
        "order": OrderId::mint().unwrap(),
        "kind": KIND_CHART,
        "work": "fresh-ok-chart",
        "brief": ord["brief"],
        "requestedAt": "2026-12-28T19:46:00.000Z[Europe/Zurich]"
    });
    std::fs::write(
        &fresh_ok_path,
        serde_json::to_string_pretty(&fresh_ok_ord).unwrap(),
    )
    .unwrap();
    let ok_out = Command::new(&bin)
        .env("TMPDIR", &tmp_iso)
        .args([
            "run",
            "--order",
            fresh_ok_path.to_str().unwrap(),
            "--store",
            world.dir.to_str().unwrap(),
            "--door",
            bundle_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(ok_out.status.success());
    assert_eq!(count_font_dirs(), 0, "left font dir after success");

    // Refusal inside assemble AFTER FontSet::load runs (e.g. impossible narrowestWidth).
    let refuse_order_path = world.dir.join("assemble-refuse.json");
    let refuse_order = json!({
        "contract": 1,
        "order": "0194e162-0000-7000-8000-000000000102",
        "kind": "graphic.diagram",
        "requestedAt": "2026-12-28T00:00:00Z[UTC]",
        "brief": {
            "title": "Too narrow",
            "narrowestWidth": 130,
            "nodes": [
                { "id": "a", "label": "VeryLongFirstParallelStepName" },
                { "id": "b", "label": "VeryLongSecondParallelStepName" },
                { "id": "c", "label": "VeryLongThirdParallelStepName" },
                { "id": "d", "label": "VeryLongFourthParallelStepName" }
            ],
            "edges": [],
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        }
    });
    std::fs::write(&refuse_order_path, refuse_order.to_string()).unwrap();
    let bad_out = Command::new(&bin)
        .env("TMPDIR", &tmp_iso)
        .args([
            "run",
            "--order",
            refuse_order_path.to_str().unwrap(),
            "--store",
            world.dir.to_str().unwrap(),
            "--door",
            bundle_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!bad_out.status.success());
    assert_eq!(count_font_dirs(), 0, "left font dir after assemble refusal");

    // Order abandoned by post-assemble caller-text tone check (exclamation mark against no-exclaim rule -> g.tone_exclamation_marks fail).
    let abandon_bundle_path = world.dir.join("abandon_bundle.json");
    let abandon_bundle = json!({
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
    });
    std::fs::write(&abandon_bundle_path, abandon_bundle.to_string()).unwrap();
    let abandon_order_path = world.dir.join("abandon.json");
    let abandon_order = json!({
        "contract": 1,
        "order": "0194e162-0000-7000-8000-000000000103",
        "kind": "graphic.chart",
        "requestedAt": "2026-12-28T00:00:00Z[UTC]",
        "entries": { "tone": "no-exclaim" },
        "brief": {
            "chart": "bar",
            "title": "Alert",
            "takeaway": "Abandons on an exclamation mark in the ordered text!",
            "series": [
                { "name": "One", "points": [{ "x": "A", "y": 10 }] },
                { "name": "Two", "points": [{ "x": "A", "y": 20 }] }
            ],
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        }
    });
    std::fs::write(&abandon_order_path, abandon_order.to_string()).unwrap();
    let ab_out = Command::new(&bin)
        .env("TMPDIR", &tmp_iso)
        .args([
            "run",
            "--order",
            abandon_order_path.to_str().unwrap(),
            "--store",
            world.dir.to_str().unwrap(),
            "--door",
            abandon_bundle_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !ab_out.status.success()
            && String::from_utf8_lossy(&ab_out.stdout).contains("\"abandoned\""),
        "expected abandoned JSON output: {} {}",
        String::from_utf8_lossy(&ab_out.stdout),
        String::from_utf8_lossy(&ab_out.stderr)
    );
    assert_eq!(
        count_font_dirs(),
        0,
        "left font dir after check abandonment"
    );

    let err_out = Command::new(&bin)
        .env("TMPDIR", &tmp_iso)
        .args([
            "run",
            "--order",
            world.dir.join("missing-order.json").to_str().unwrap(),
            "--store",
            world.dir.to_str().unwrap(),
            "--door",
            bundle_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!err_out.status.success());
    assert_eq!(count_font_dirs(), 0, "left font dir after CLI error");
}

#[test]
fn cgsg_own_uses_tool_toml_version_refuses_symlinks_and_cli_forwards_heard_returns() {
    use cgs::tools::ToolSpec;

    let world = World::new("own-bin-security");
    let cgsg_bin = cgsg_bin();
    let own_bin = PathBuf::from(env!("CARGO_BIN_EXE_cgsg-own"));
    let spec = ToolSpec::from_toml(cgsg::generator::TOOL_OWN_TOML, Some("own")).unwrap();

    // 1. cgsg-own facts version matches tools/own/tool.toml.
    let facts_out = Command::new(&own_bin).arg("facts").output().unwrap();
    assert!(facts_out.status.success());
    let facts: Value = serde_json::from_slice(&facts_out.stdout).unwrap();
    assert_eq!(facts["name"].as_str(), Some("own"));
    assert_eq!(facts["version"].as_str(), Some(spec.version.as_str()));

    // Valid minimal RenderPlan for build tests.
    let style = cgsg::style::ResolvedStyle::neutral("graphic.icon", false);
    let plan = cgsg::render::RenderPlan {
        contract: cgs::CONTRACT,
        kind: "graphic.icon".to_owned(),
        rough: false,
        brief: json!({
            "name": "Ok",
            "shapes": [{ "type": "rect", "x": 4, "y": 4, "width": 16, "height": 16, "fill": true }],
            "rights": { "holder": "House", "license": "CC-BY-4.0", "territories": ["001"], "audience": "general" }
        }),
        style,
        inputs: Vec::new(),
    };
    let real_plan = world.dir.join("plan.json");
    std::fs::write(&real_plan, serde_json::to_vec(&plan).unwrap()).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        // 2a. Symlinked --plan path is refused.
        let link_plan = world.dir.join("link-plan.json");
        symlink(&real_plan, &link_plan).unwrap();
        let real_out = world.dir.join("real-out");
        let p_out = Command::new(&own_bin)
            .args([
                "build",
                "--plan",
                link_plan.to_str().unwrap(),
                "--out",
                real_out.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(!p_out.status.success(), "must refuse symlinked --plan");

        // 2b. Symlinked --out directory is refused without touching target.
        let target_dir = world.dir.join("secret-dir");
        std::fs::create_dir_all(&target_dir).unwrap();
        let link_out = world.dir.join("link-out");
        symlink(&target_dir, &link_out).unwrap();
        let o_out = Command::new(&own_bin)
            .args([
                "build",
                "--plan",
                real_plan.to_str().unwrap(),
                "--out",
                link_out.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(!o_out.status.success(), "must refuse symlinked --out");
        assert!(!target_dir.join("graphic.svg").exists());

        // 2c. Pre-existing symlinked output file inside --out is refused without overwriting target.
        let pre_dir = world.dir.join("pre-symlink-out");
        std::fs::create_dir_all(&pre_dir).unwrap();
        let victim = world.dir.join("victim.txt");
        std::fs::write(&victim, "keep").unwrap();
        symlink(&victim, pre_dir.join("graphic.svg")).unwrap();
        let f_out = Command::new(&own_bin)
            .args([
                "build",
                "--plan",
                real_plan.to_str().unwrap(),
                "--out",
                pre_dir.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            !f_out.status.success(),
            "must refuse symlinked output file inside --out"
        );
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
    }

    // 3. cgsg heard & returns forward cleanly through cgs::cli::run_root.
    let events_file = world.dir.join("heard-empty.jsonl");
    std::fs::write(&events_file, "").unwrap();
    let heard_out = Command::new(&cgsg_bin)
        .args([
            "heard",
            "--store",
            world.dir.to_str().unwrap(),
            events_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        heard_out.status.success(),
        "heard failed: {}",
        String::from_utf8_lossy(&heard_out.stderr)
    );

    let returns_out = Command::new(&cgsg_bin)
        .args(["returns", "--store", world.dir.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        returns_out.status.success(),
        "returns failed: {}",
        String::from_utf8_lossy(&returns_out.stderr)
    );
}

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use cgs::cal::convention::agent::{Context, IdempotencyKey};
use cgs::cal::convention::envelope::{Actor, Cause};
use cgs::cal::convention::external::External;
use cgs::door::{Bundle, Door, Query};
use cgs::kit::Env;
use cgs::noun::{Digest, Order, OrderId};
use cgs::sink::MemorySink;
use cgs::store::{FsStore, Store as _};
use cgs::tools::CliTools;
use serde_json::{Map, Value, json};

pub fn temp_dir(label: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub struct StaticDoor(pub Value);

impl Door for StaticDoor {
    fn bundle(&self, _query: &Query) -> cgs::Result<Bundle> {
        Bundle::from_value(self.0.clone())
    }
}

pub struct World {
    pub dir: PathBuf,
    pub store: FsStore,
    pub sink: MemorySink,
    pub tools: CliTools,
}

impl World {
    pub fn new(label: &str) -> Self {
        let dir = temp_dir(label);
        let store = FsStore::new(dir.clone());
        let sink = MemorySink::default();
        let tools = CliTools::new()
            .with_letter("g")
            .with_program("own", env!("CARGO_BIN_EXE_cgsg-own"));
        Self {
            dir,
            store,
            sink,
            tools,
        }
    }

    pub fn env<'a>(&'a self, order: &Order, door: &'a dyn Door) -> Env<'a> {
        let context = Context {
            actor: Actor::rule("cgs.g.test"),
            cause: Cause::Outside(
                External::new("test", "order", &order.order.to_string()).unwrap(),
            ),
            run: None,
            key: IdempotencyKey::new(&format!("test/{}", order.order)).unwrap(),
        };
        let mut env = Env::new(&self.store, &self.sink, door, context);
        env.tools = Some(&self.tools);
        env
    }

    pub fn failure_summary(&self) -> String {
        fn walk(dir: &Path, out: &mut Vec<String>) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.is_file()
                    && let Ok(txt) = std::fs::read_to_string(&p)
                    && (txt.contains("contrast")
                        || txt.contains("overlap")
                        || txt.contains("cut")
                        || txt.contains("fault"))
                {
                    out.push(format!("{}: {txt}", p.display()));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.dir, &mut out);
        out.join("\n")
    }
}

pub fn make_order(kind: &str, brief: Value) -> Order {
    let id = OrderId::mint().unwrap();
    serde_json::from_value(json!({
        "contract": 1,
        "order": id,
        "kind": kind,
        "brief": brief,
        "requestedAt": "2026-12-28T19:30:00.000Z[Europe/Zurich]"
    }))
    .unwrap()
}

pub fn entry_from_toml(piece: &str, category: &str, name: &str, toml_text: &str) -> Value {
    let table: toml::Table = toml_text.parse().unwrap();
    let about = table.get("about").and_then(|v| v.as_str()).unwrap_or(name);
    let fields_tbl = table
        .get("fields")
        .and_then(|v| v.as_table())
        .cloned()
        .unwrap_or_default();
    let mut fields = Vec::new();
    for (fid, val) in fields_tbl {
        let jval = serde_json::to_value(val).unwrap();
        fields.push(json!({
            "id": fid,
            "value": jval,
            "level": name,
            "about": format!("field {fid}")
        }));
    }
    let digest = Digest::of(toml_text.as_bytes());
    let _ = category;
    json!({
        "piece": piece,
        "commit": "4444444444444444444444444444444444444444",
        "digest": digest.as_str(),
        "asked": name,
        "resolved": name,
        "about": about,
        "state": "draft",
        "fields": fields,
        "words": [],
        "examples": []
    })
}

pub fn write_bundle_file(path: &Path, entries: Map<String, Value>) {
    let val = json!({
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
        "entries": entries
    });
    std::fs::write(path, serde_json::to_string_pretty(&val).unwrap()).unwrap();
}

pub fn read_outputs(
    store: &FsStore,
    creation: cgs::noun::CreationId,
    version: cgs::noun::VersionId,
) -> BTreeMap<String, Vec<u8>> {
    let info = store
        .info(creation, cgs::store::VersionQuery::Version(version))
        .unwrap();
    let mut map = BTreeMap::new();
    for o in info.outputs {
        let bytes = store.read_blob(&o.descriptor.digest, 0, None).unwrap();
        map.insert(o.role, bytes);
    }
    map
}

# Building the next generator on `cgs`

Step-by-step pattern taken from building `cgsg` on `cgs` (its `docs/CONCEPT.md` and `docs/LAYOUT.md`).

## 1. Files to create in order

1. **`Cargo.toml` & `build.rs`**: Depend on `cgs` (`git` + fixed `main` `rev`, under `[dependencies]` and `[build-dependencies]`). `build.rs` calls `cgs::build::stamp()`. Put Rust modules under `src/` (`[lib] path = "src/lib.rs"`, `[[bin]] path = "src/main.rs"`) and tool programs under `tools/` (`tools/default.toml`, `tools/<tool>/tool.toml`, `skill.md`, `main.rs`) so the repository matches `docs/LAYOUT.md`.
2. **`.gitignore`, `.gitattributes`, `works/README.md`, `README.md`**: Have your CI run the `cargo` checks, ignore `.work/`, `.lock`, `.send.lock`, `events.jsonl`, `words/`, `/target/`, track binary works with Git LFS, and state the generator's border in `README.md`.
3. **`uses.toml` & `skill/mistakes.md`**: List every `cds` category and field the generator actually follows in `uses.toml` (leaving unfollowed fields out so the root reports `not_followed`). Write `skill/mistakes.md` with **what goes wrong / how to spot it / what to do** (for critics only).
4. **`src/brief.rs` & `schema/*.brief.json`**: Define typed `Brief` structs (`#[serde(deny_unknown_fields)]`, `schemars::JsonSchema`), collect **all** validation faults at once with what to write instead, and add `schema --check` / `schema --write`.
5. **`src/style.rs`**: Map resolved `Make::entries` (`cds` categories + `references`, using `cgs-tone` for `tone`) into generator parameters, record `used_fields` for followed fields and `Made::not_followed` with an explicit reason for unfollowed values, and define one named built-in neutral default when no description is given.
6. **`tools/` & `src/checks.rs`**: Declare `tools/default.toml` and `tools/<tool>/{tool.toml, skill.md}` (`Generator::tools()` via `ToolCatalog::from_texts`), build tool binaries (`cgs<letter>-<tool>` answering `facts` and `build --plan --out`) so `src/` knows no tool by name, support `make.order.rough`, read fonts from memory / `picture_size` via `cgs-convert`, compute colour via `cgs-colour`, and return `Finding::Faults` or `Finding::Unproven` in `src/checks.rs`.
7. **`src/generator.rs` & `src/main.rs`**: Implement `cgs::kit::Generator` (`declaration` including `CheckDecl::answers` for every `cdsq` code check measured by own checks, `tools`, `corrects_itself`, `uses`, `mistakes`, `build_commit`, `checks`, `assemble` dispatching through `make.tool`, `critique` if recorded). In `main.rs`, forward `run`/`declaration`/`conform` to `cgs::cli::run_generator`, store/root commands to `cgs::cli::run_root`, and `schema` to your brief schemas.
8. **`skill/README.md`, `orders/`, `line/`, & `tests/it/`**: Write a <= 2-page skill naming `works/` first, kind selection, brief rules, and out-of-scope borders; run every skill example and failing-check case in `tests/it/`; ship standalone `orders/` proved by `cgs conform --generator`; and add `line/` (`orders/`, `answers/`, `entries/`) proved clean by `cgs-line`.

## 2. What comes from the root (`cgs`) for free

- Order schema & unknown-field refusal (`Order::check`), `like` inheritance, `revises` / `part` / `redo` scoping, and `inputs` provenance (`rights.thirdParty`, `people`, `parents`).
- Design door (`CommandDoor` / `FileDoor`), `uses.toml` filtering, `notFollowed` reporting, open `cdsq` tracking, and `skill/mistakes.md` loading.
- `FsStore` (`works/<name>/current`, `latest`, `versions/<n>/chain.toml`, `notes.md`, `.work/`, Git LFS commits, lockfile), reuse-key deduplication, candidates & `pick`, `cgs.format` / `cgs.alt_text` checks, spend approvals, outbox delivery (`cgse`), and `cot` telemetry.

## 3. What each generator must answer

| Question | Answered in |
|---|---|
| Which kinds, schemas, marks, `rough` support, and medium checks exist? | `Generator::declaration` (`src/generator.rs`, `schema/*.brief.json`) |
| Which tools exist and what defaults apply? | `Generator::tools` (`tools/default.toml`, `tools/*/tool.toml`) |
| Which `cds` fields are followed and how (plus neutral fallback name)? | `uses.toml` and `src/style.rs` |
| How are brief + description + inputs planned and built by a tool? | `Generator::assemble` (`src/generator.rs`, `tools/*/`) |
| Which medium faults are proved by measuring the output bytes? | `Generator::checks` + `Made::check_results` (`src/checks.rs`) |
| When should an order use this generator vs a neighbour? | `README.md` and `skill/README.md` |

A generator is done when its connections are right, not when its results are beautiful:

- `orders/` passes `cgs conform --generator` in tests and CI;
- `cgs-line` passes all `orders/` and `line/` orders with zero findings;
- the real `cds door` answers for every kind and an order runs through it (`CommandDoor`), not only prepared bundles: they hide broken connections;
- every followed field changes something, and every other one is named in the answer;
- what a model makes goes through the root's port to cai, and every kind of answer is handled;
- somebody has opened a few works: tests alone miss what one sees at once.

Works lie in `works/` of the generator, made by the generator itself with their whole chain; a try at a new style is an experiment in `cdse`. Tests keep nothing, and nothing is made in a scratch folder.

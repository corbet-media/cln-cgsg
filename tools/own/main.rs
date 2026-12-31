//! `cgsg-own`: built-in graphic tool binary answering `facts` and `build --plan <file> --out <dir>`
//! over the shared `cgsg` library.

#![forbid(unsafe_code)]

use cgs::models::read_below;
use cgs::noun::Digest;
use cgs::tools::program::Out;
use cgs::{Refusal, Result};
use cgsg::render::{Layer, PlanLayer, PlanResult, RenderInput, RenderPlan, Rendered, render_plan};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    cgs::tools::program::main("cgsg-own", include_str!("tool.toml"), build)
}

fn build(plan: &[u8], plan_dir: &Path, out: &mut Out<'_>) -> Result<()> {
    let plan: RenderPlan = serde_json::from_slice(plan)
        .map_err(|e| Refusal::invalid(format!("invalid render plan JSON: {e}")))?;
    let mut inputs: BTreeMap<String, Vec<RenderInput>> = BTreeMap::new();
    for inp in &plan.inputs {
        let bytes = read_below(plan_dir, &inp.path)?.ok_or_else(|| {
            Refusal::unavailable(format!("missing plan input file {:?}", inp.path))
        })?;
        let digest = Digest::of(&bytes);
        if digest.as_str() != inp.digest {
            return Err(Refusal::conflict(format!(
                "plan input {:?} digest mismatch",
                inp.path
            )));
        }
        inputs
            .entry(inp.role.clone())
            .or_default()
            .push(RenderInput {
                media_type: inp.media_type.clone(),
                bytes,
                pixels: inp.pixels,
            });
    }

    let Rendered {
        svg,
        png,
        layer,
        width,
        height,
        marks,
        settings,
        colour_adjustments,
    } = render_plan(&plan, &inputs)?;

    let svg_path = "graphic.svg".to_owned();
    let png_path = "graphic.png".to_owned();
    out.write(&svg_path, svg.as_bytes())?;
    out.write(&png_path, &png)?;

    let layer = match layer {
        Some(Layer { png, width, height }) => {
            let path = "layer.png".to_owned();
            out.write(&path, &png)?;
            Some(PlanLayer {
                path,
                width,
                height,
            })
        }
        None => None,
    };

    let result = PlanResult {
        svg_path,
        png_path,
        layer,
        width,
        height,
        marks,
        settings,
        colour_adjustments,
    };
    out.result(&result)
}

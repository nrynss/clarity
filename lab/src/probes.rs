//! The v1-400 probe bodies (T2.1b: p1–p8, T2.1c: p9), rendered offline from
//! T2.2's `system.md` and `families.schema.json` plus the probe user turn
//! (`lab/probes/v1-400/probe.md`).
//!
//! T2.3's approved v1 body was rejected with `HTTP 400 INVALID_ARGUMENT`
//! before generation, and no error body was kept, so the failing field could
//! not be named. The suspects are schema keywords no live call has sent
//! (`pattern`, `minLength`, `maxLength`, `minItems`, `maxItems`, `minimum`,
//! `maximum`, `additionalProperties`) and `maxOutputTokens` 65,536 on the
//! streaming endpoint. Each probe changes exactly one thing, so the answers
//! (each sent by `clarity-lab send` under T2.3a, each approved by the user
//! first) isolate the cause; a probe asks for two families only, so a probe
//! that passes costs cents.
//!
//! Every probe schema bounds the families array at `minItems` 1, `maxItems` 2
//! instead of 22–42; nothing else in the schema changes but the named keyword
//! groups. The one exception is `p9`, the probe the user approved at T2.3a's
//! close: it carries v1's bounds `minItems` 22, `maxItems` 42 and is otherwise
//! exactly p1 — p1's acceptance excluded the keyword set and the cap, and the
//! v1 and p1 bodies differ, outside the user turn, in exactly these bounds
//! values. The bodies are written to `lab/probes/v1-400/` (committed, with a
//! README of hashes and worst cases) by the `render-probes` binary, and a test
//! checks the files on disk match what this module renders.

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Map, Value, json};

use crate::cost::{Estimate, estimate};
use crate::request::{PromptFiles, load_prompt_files, render_body_plain, sha256_hex};

/// The probe user turn, relative to the probe directory.
pub const PROBE_TURN_FILE: &str = "probe.md";

/// One probe: its file name, output cap, the families array bounds it carries,
/// and the schema keyword groups it removes relative to p1 (an empty `remove`
/// keeps the full keyword set).
pub struct ProbeSpec {
    pub name: &'static str,
    pub cap: u32,
    /// `(minItems, maxItems)` for the families array. A probe asks for exactly
    /// two families and must stay cheap, so p1–p8 bound it at 1 to 2; `p9`
    /// carries v1's 22 to 42 — its one difference from p1.
    pub bounds: (u64, u64),
    pub remove: &'static [&'static str],
    /// The one difference from p1, as the README states it.
    pub difference: &'static str,
}

/// The ladder, in T2.3a's sending order (p9 last: the user approved it at
/// T2.3a's close, after the ladder had stopped at p1's acceptance).
pub const PROBES: [ProbeSpec; 9] = [
    ProbeSpec {
        name: "p1",
        cap: 65_536,
        bounds: (1, 2),
        remove: &[],
        difference: "none — the baseline: the full keyword set, streamed, cap 65,536",
    },
    ProbeSpec {
        name: "p2",
        cap: 32_768,
        bounds: (1, 2),
        remove: &[],
        difference: "as p1 with cap 32,768 (the non-streaming ceiling)",
    },
    ProbeSpec {
        name: "p3",
        cap: 65_536,
        bounds: (1, 2),
        remove: &[
            "pattern",
            "minLength",
            "maxLength",
            "minItems",
            "maxItems",
            "minimum",
            "maximum",
            "additionalProperties",
        ],
        difference: "as p1 with pattern, minLength, maxLength, minItems, maxItems, minimum, maximum and additionalProperties all removed",
    },
    ProbeSpec {
        name: "p4",
        cap: 65_536,
        bounds: (1, 2),
        remove: &["pattern"],
        difference: "as p1 with pattern removed",
    },
    ProbeSpec {
        name: "p5",
        cap: 65_536,
        bounds: (1, 2),
        remove: &["minLength", "maxLength"],
        difference: "as p1 with minLength/maxLength removed",
    },
    ProbeSpec {
        name: "p6",
        cap: 65_536,
        bounds: (1, 2),
        remove: &["minItems", "maxItems"],
        difference: "as p1 with minItems/maxItems removed",
    },
    ProbeSpec {
        name: "p7",
        cap: 65_536,
        bounds: (1, 2),
        remove: &["minimum", "maximum"],
        difference: "as p1 with minimum/maximum removed",
    },
    ProbeSpec {
        name: "p8",
        cap: 65_536,
        bounds: (1, 2),
        remove: &["additionalProperties"],
        difference: "as p1 with additionalProperties removed",
    },
    ProbeSpec {
        name: "p9",
        cap: 65_536,
        bounds: (22, 42),
        remove: &[],
        difference: "as p1 with the families array bounds minItems 22, maxItems 42 (v1's values) — the only difference from p1",
    },
];

/// The probe schema: `families.schema.json` with the families array bounded at
/// `bounds` (1 to 2 for the cheap probes, v1's 22 to 42 for p9), then this
/// probe's keyword groups removed everywhere.
pub fn probe_schema(schema: &Value, bounds: (u64, u64), remove: &[&str]) -> Result<Value> {
    let mut v = schema.clone();
    let families = v
        .pointer_mut("/properties/families")
        .context("the schema has no properties.families array")?;
    families["minItems"] = json!(bounds.0);
    families["maxItems"] = json!(bounds.1);
    Ok(remove_keywords(v, remove))
}

/// Remove every named keyword, at any depth.
fn remove_keywords(value: Value, remove: &[&str]) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .filter(|(k, _)| !remove.contains(&k.as_str()))
                .map(|(k, v)| (k, remove_keywords(v, remove)))
                .collect::<Map<String, Value>>(),
        ),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|v| remove_keywords(v, remove))
                .collect(),
        ),
        other => other,
    }
}

/// The rendered bodies, in ladder order: `(file name, bytes)`.
pub fn render(prompts_dir: &Path, probe_dir: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let files = load_prompt_files(prompts_dir)?;
    let turn = std::fs::read_to_string(probe_dir.join(PROBE_TURN_FILE))
        .with_context(|| format!("cannot read {} in {}", PROBE_TURN_FILE, probe_dir.display()))?;
    let mut out = Vec::with_capacity(PROBES.len());
    for spec in &PROBES {
        let schema = probe_schema(&files.schema, spec.bounds, spec.remove)?;
        let probe_files = PromptFiles {
            system: files.system.clone(),
            user_template: turn.clone(),
            schema,
        };
        // Version 1, no thinking level (the probes predate T2.1d):
        // `render_body_plain` only substitutes `{{version}}`, which the
        // probe turn does not carry; the body's shape stays exactly
        // `distill`'s.
        let body = render_body_plain(&probe_files, 1, None, spec.cap)?;
        out.push((format!("{}.json", spec.name), body));
    }
    Ok(out)
}

/// The guard's worst case for one rendered probe body (the README column).
pub fn worst_case(body: &[u8]) -> Result<Estimate> {
    let v: Value = serde_json::from_slice(body)?;
    let cap = v
        .pointer("/generationConfig/maxOutputTokens")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .context("the probe body has no maxOutputTokens")?;
    Ok(estimate(body.len(), cap))
}

/// The README row for one probe: `(file name, sha256, size, worst case)`.
pub fn readme_row(name: &str, body: &[u8]) -> Result<(String, String, usize, f64)> {
    let est = worst_case(body)?;
    Ok((
        format!("{name}.json"),
        sha256_hex(body),
        body.len(),
        est.worst_case_usd,
    ))
}

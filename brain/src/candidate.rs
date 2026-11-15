//! Wrap the model's families into a definitions file and gate it with
//! `clarity_core::gate`: schema, regexes, hygiene and budget
//! (`Definitions::validate`), zero REAL-set false FAKEs, and FAKE recall no
//! worse than the published version.
//!
//! The wrapper is clarity-core's own [`Definitions`] type, serialised; the
//! gate is clarity-core's. A family the core's types do not accept is a gate
//! failure with a report, never an error, so the run still records why.

use clarity_core::definitions::{Definitions, Family, SCHEMA};
use clarity_core::gate::{GateResult, gate};
use clarity_core::{Allowlist, testset::Case};
use serde_json::Value;

/// The candidate's file text, or why the families do not make one.
pub fn wrap(
    version: u32,
    generated_by: &str,
    generated_at: &str,
    families: Vec<Value>,
) -> Result<String, String> {
    let mut parsed: Vec<Family> = Vec::with_capacity(families.len());
    for (i, f) in families.into_iter().enumerate() {
        let id = f
            .get("id")
            .and_then(Value::as_str)
            .map_or_else(|| format!("#{}", i + 1), str::to_string);
        let fam: Family = serde_json::from_value(f)
            .map_err(|e| format!("family {id} does not match the definitions schema: {e}"))?;
        parsed.push(fam);
    }
    let defs = Definitions {
        schema: SCHEMA,
        version,
        generated_by: generated_by.to_string(),
        generated_at: generated_at.to_string(),
        families: parsed,
    };
    let mut text = serde_json::to_string_pretty(&defs).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

/// A gate result for a candidate that never reached the gate.
pub fn not_gated(why: String) -> GateResult {
    GateResult {
        passed: false,
        failures: vec![why],
        warnings: Vec::new(),
        report: None,
        baseline_recall: None,
    }
}

/// Gate a candidate against the published version. The candidate's version
/// must be above the published one.
pub fn gate_candidate(
    text: &str,
    published: Option<&Definitions>,
    allowlist: &Allowlist,
    cases: &[Case],
) -> GateResult {
    let defs = match Definitions::from_json(text) {
        Ok(d) => d,
        Err(e) => return not_gated(e.to_string()),
    };
    if let Some(p) = published
        && defs.version <= p.version
    {
        return not_gated(format!(
            "version {} is not above the published version {}",
            defs.version, p.version
        ));
    }
    gate(defs, published.cloned(), allowlist, cases)
}

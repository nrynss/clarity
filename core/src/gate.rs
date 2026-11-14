//! The lab gate: what a definitions version must pass before it ships.
//!
//! * schema-valid, every regex compiles, hygiene (no brands / PII / real
//!   URLs), within the prompt token budget — [`Definitions::validate`]
//! * zero REAL-set false FAKEs
//! * FAKE recall no worse than the previous version
//! * every family earns its place: at least one hit on the test set is
//!   reported (not enforced — new families may target scams the set lacks)

use serde::Serialize;

use crate::allowlist::Allowlist;
use crate::definitions::{Definitions, LoadError};
use crate::testset::{Case, Report, evaluate};

#[derive(Debug, Serialize)]
pub struct GateResult {
    pub passed: bool,
    pub failures: Vec<String>,
    pub warnings: Vec<String>,
    pub report: Option<Report>,
    pub baseline_recall: Option<f64>,
}

pub fn gate(
    defs: Definitions,
    previous: Option<Definitions>,
    allowlist: &Allowlist,
    cases: &[Case],
) -> GateResult {
    let mut failures = Vec::new();
    let mut warnings = Vec::new();
    let ids: Vec<String> = defs.families.iter().map(|f| f.id.clone()).collect();

    let compiled = match defs.compile() {
        Ok(c) => c,
        Err(LoadError::Invalid(issues)) => {
            failures.extend(issues.iter().map(|i| i.to_string()));
            return GateResult {
                passed: false,
                failures,
                warnings,
                report: None,
                baseline_recall: None,
            };
        }
        Err(e) => {
            failures.push(e.to_string());
            return GateResult {
                passed: false,
                failures,
                warnings,
                report: None,
                baseline_recall: None,
            };
        }
    };

    let report = evaluate(Some(&compiled), allowlist, cases);
    if !report.real_false_fake.is_empty() {
        failures.push(format!(
            "{} REAL message(s) called FAKE: {}",
            report.real_false_fake.len(),
            report.real_false_fake.join(", ")
        ));
    }

    let baseline_recall = match previous {
        Some(prev) => match prev.compile() {
            Ok(p) => Some(evaluate(Some(&p), allowlist, cases).fake_recall()),
            Err(e) => {
                warnings.push(format!(
                    "previous version no longer loads, recall not compared: {e}"
                ));
                None
            }
        },
        None => None,
    };
    if let Some(base) = baseline_recall
        && report.fake_recall() + 1e-9 < base
    {
        failures.push(format!(
            "FAKE recall fell from {:.3} to {:.3}",
            base,
            report.fake_recall()
        ));
    }

    for id in ids {
        if !report.family_hits.contains_key(&id) {
            warnings.push(format!("family {id} matched nothing in the test set"));
        }
    }

    GateResult {
        passed: failures.is_empty(),
        failures,
        warnings,
        report: Some(report),
        baseline_recall,
    }
}

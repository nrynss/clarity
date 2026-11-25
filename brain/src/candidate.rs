//! Gate a candidate with the lab's gate, so the brain's gate equals the lab's:
//! `clarity_lab::distill::gate_defs` is the core's gate (schema, regexes,
//! hygiene and budget, zero REAL-set false FAKEs, FAKE recall no worse than the
//! published version) plus the lab's two id checks (T2.1e). The candidate's
//! text comes from the lab's `wrap`.
//!
//! The two id checks need what the lab reads from disk, supplied here:
//!
//! * the required ids are the distill prompt's own
//!   (`clarity_lab::ids::required_ids` over the configured prompt directory,
//!   read by the run before it spends);
//! * the removal record is **none**. The brain has no mechanism that records a
//!   user's decision to drop a published family, so [`NO_REMOVALS`] is empty and
//!   any family id the published version holds that the candidate does not
//!   cover fails the gate. That is fail-safe by construction: a drop is never
//!   excused by anything the brain can reach. Excusing one needs a recorded
//!   decision first (docs/brain.md, Handoffs); this is never weakened by
//!   letting the model or a file the run writes supply the record.

use std::collections::HashSet;

use clarity_core::definitions::{Definitions, Severity};
use clarity_core::gate::GateResult;
use clarity_core::normalize;
use clarity_core::{Allowlist, testset::Case};
use clarity_lab::distill::{IdRules, gate_defs, not_gated};
use serde_json::Value;

/// The removal record the brain supplies: none.
pub const NO_REMOVALS: &[String] = &[];

/// Gate a candidate against the published version. The candidate's version
/// must be above the published one. `required` is the distill prompt's
/// required family ids.
pub fn gate_candidate(
    text: &str,
    published: Option<&Definitions>,
    required: &[String],
    allowlist: &Allowlist,
    cases: &[Case],
) -> GateResult {
    if let (Some(p), Ok(defs)) = (published, Definitions::from_json(text))
        && defs.version <= p.version
    {
        return not_gated(format!(
            "version {} is not above the published version {}",
            defs.version, p.version
        ));
    }
    gate_defs(
        text,
        published,
        &IdRules {
            required,
            removed: NO_REMOVALS,
        },
        allowlist,
        cases,
    )
}

/// The brain's one check beyond the lab's gate (T6.6): the answer must
/// address the run's evidence. At least one family the answer **added or
/// changed** (an id the published version lacks, or a published id whose
/// family differs) must settle FAKE (a medium or high hit, triage's
/// [`caught_by`] row) at least one submission the run distilled (the texts
/// of its clusters). Returns the failure, or `None` when one does.
///
/// Why: T6.6's merge carries every published family the answer leaves out,
/// so the gate judges a complete set however short the answer. That made
/// T6.5's second answer (one family, a garbled rewrite of the published
/// `kyc-block`, nothing for the submitted water-cut scam) pass the lab's gate
/// merged over v1: recall no worse and no false FAKE, but nothing to do with
/// the run. Carried families cannot satisfy this check; only what the model
/// wrote can. It only adds a failure; it never passes what the gate failed.
/// A run whose clusters are no scam at all ends here too, which is right:
/// nothing changes, so nothing is published.
pub fn relevance_failure(
    candidate_text: &str,
    published: Option<&Value>,
    distilled: &[&str],
) -> Option<String> {
    let Ok(candidate_json) = serde_json::from_str::<Value>(candidate_text) else {
        return Some("the candidate is not JSON".to_string());
    };
    let compiled = match Definitions::from_json(candidate_text).map(Definitions::compile) {
        Ok(Ok(c)) => c,
        // A candidate that does not compile has failed the gate already.
        _ => return Some("the candidate does not compile".to_string()),
    };
    let families = |v: Option<&Value>| -> Vec<Value> {
        v.and_then(|v| v.get("families"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let before = families(published);
    let changed: HashSet<String> = families(Some(&candidate_json))
        .into_iter()
        .filter(|f| !before.contains(f))
        .filter_map(|f| f.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let addressed = distilled.iter().any(|text| {
        compiled
            .scan(&normalize(text), None)
            .iter()
            .any(|h| h.severity != Severity::Low && changed.contains(&h.family))
    });
    (!addressed).then(|| {
        format!(
            "none of the {} famil(ies) the answer added or changed settles FAKE any of the {} \
             submission(s) this run distilled: the answer does not address the run's evidence",
            changed.len(),
            distilled.len()
        )
    })
}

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

use clarity_core::definitions::Definitions;
use clarity_core::gate::GateResult;
use clarity_core::{Allowlist, testset::Case};
use clarity_lab::distill::{IdRules, gate_defs, not_gated};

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

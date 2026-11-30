//! Merge a distil answer over the published version (T6.6).
//!
//! The distil call asks the model to extend the published definitions with
//! the new clusters: the submissions section says "add a family, or widen an
//! existing one … keep every previous family that still works, with its id".
//! A model may answer that with the whole set, or with only the families it
//! added or changed. Before T6.6 the brain gated the answer as it came, so a
//! changes-only answer failed on every published id it left out (dropped, and
//! the distill prompt's required ids missing), however good its new family
//! was.
//!
//! The merge makes both kinds of answer mean the same thing:
//!
//! * every published family is kept, in the published order, unless the
//!   answer holds a family with the same id, which replaces it;
//! * every other family of the answer is appended, in the answer's order.
//!
//! What this changes and what it does not:
//!
//! * The gate is unchanged and sees the **whole** merged set: the schema,
//!   hygiene and budget, zero REAL-set false FAKEs, FAKE recall no worse than
//!   published, the required ids and the published ids. Nothing is checked
//!   less; the merged candidate is what would be published, byte for byte.
//! * A published family cannot be dropped by leaving it out; a drop failed
//!   the gate before, now it cannot happen. Only the user's removal records
//!   take a family out (`removed.rs`, applied around the merge). Coverage only grows or is changed by a
//!   same-id replacement, and a weaker replacement is still caught by the
//!   recall check.
//! * Nothing the answer holds is discarded or repaired. A family without a
//!   string id, or a second family with an id already used, is appended as it
//!   came, so the gate's schema and duplicate-id checks still see it.
//! * With nothing published there is nothing to merge: the answer is used as
//!   it came. The run refuses that case before any call (`run.rs`), because
//!   writing version 1 from nothing is the lab's task, not the brain's.

use serde::Serialize;
use serde_json::Value;

/// What the merge did, kept in `run.json` as `merge`.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MergeSummary {
    /// Families in the model's answer.
    pub answered: usize,
    /// Published ids the answer replaced, in the published order.
    pub replaced: Vec<String>,
    /// Published ids the answer left out, carried over unchanged.
    pub carried: Vec<String>,
    /// Families appended from the answer (new ids, or entries the gate will
    /// judge as they came), by id where they have one.
    pub added: Vec<String>,
    /// Families in the merged candidate.
    pub merged: usize,
}

fn id_of(family: &Value) -> Option<&str> {
    family.get("id").and_then(Value::as_str)
}

/// The published families of a definitions document: its `families` array,
/// or none.
fn published_families(published: Option<&Value>) -> Vec<Value> {
    published
        .and_then(|p| p.get("families"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Merge `answer` over the `published` definitions document. See the module
/// documentation for the rule.
pub fn merge_over_published(
    published: Option<&Value>,
    answer: Vec<Value>,
) -> (Vec<Value>, MergeSummary) {
    let mut summary = MergeSummary {
        answered: answer.len(),
        ..MergeSummary::default()
    };
    // Each answer family is used at most once: the first family with a
    // published id replaces it; anything else is appended as it came.
    let mut used = vec![false; answer.len()];
    let mut merged = Vec::new();
    for family in published_families(published) {
        let id = id_of(&family).map(str::to_string);
        let replacement = id.as_deref().and_then(|id| {
            answer
                .iter()
                .enumerate()
                .find(|(i, f)| !used[*i] && id_of(f) == Some(id))
                .map(|(i, _)| i)
        });
        match (replacement, id) {
            (Some(i), Some(id)) => {
                used[i] = true;
                merged.push(answer[i].clone());
                summary.replaced.push(id);
            }
            (_, id) => {
                merged.push(family);
                summary.carried.push(id.unwrap_or_default());
            }
        }
    }
    for (i, family) in answer.into_iter().enumerate() {
        if !used[i] {
            summary
                .added
                .push(id_of(&family).unwrap_or("(no id)").to_string());
            merged.push(family);
        }
    }
    summary.merged = merged.len();
    (merged, summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clarity_core::definitions::{Definitions, estimate_tokens, limits};
    use clarity_core::gate::GateResult;
    use clarity_core::{Allowlist, Lang};
    use clarity_lab::distill::{IdRules, gate_defs, wrap};
    use serde_json::json;

    /// The family-count cap `Definitions::validate` used to enforce. The
    /// tests below name it so a cap that comes back is caught: a merged set
    /// of one more than this must still pass the core gate.
    const OLD_FAMILY_CAP: usize = 48;

    fn fam(id: &str, tag: &str) -> Value {
        json!({"id": id, "tag": tag})
    }

    fn published() -> Value {
        json!({"version": 1, "families": [fam("a", "old"), fam("b", "old"), fam("c", "old")]})
    }

    /// One schema-valid family with short text: `OLD_FAMILY_CAP + 1` of
    /// these fit the prompt token budget together.
    fn valid_family(n: usize) -> Value {
        json!({
            "id": format!("family-{n:02}"),
            "name": {"en": format!("Invented family {n:02}")},
            "impersonates": "courier",
            "severity": "low",
            "asks_for": ["money"],
            "phrases": [format!("zynthex variant {n:02}")],
            "regex": [],
            "sender_patterns": [],
            "min_hits": 1,
            "explanation": {"en": "An invented explanation for the merge test."},
            "action": {"en": "Do not respond."}
        })
    }

    fn definitions(version: u32, families: Vec<Value>) -> Value {
        json!({
            "schema": 1,
            "version": version,
            "generated_by": "hand-written test fixture",
            "generated_at": "2026-11-14",
            "families": families
        })
    }

    /// Merge `answer` over `published` exactly as a run does, then wrap and
    /// gate the merged set through the lab and core gate.
    fn gate_merged(published: &Value, answer: Vec<Value>) -> (Definitions, GateResult) {
        let (families, _) = merge_over_published(Some(published), answer);
        let version = published["version"].as_u64().unwrap_or(1) as u32 + 1;
        let text = wrap(version, "hand-written test fixture", "2026-11-14", families)
            .expect("the merged families wrap");
        let previous = Definitions::from_json(&serde_json::to_string(published).unwrap())
            .expect("the published fixture parses");
        let candidate = Definitions::from_json(&text).expect("the wrapped merged candidate parses");
        let gate = gate_defs(
            &text,
            Some(&previous),
            &IdRules {
                required: &[],
                removed: &[],
            },
            &Allowlist::default(),
            &[],
        );
        (candidate, gate)
    }

    #[test]
    fn a_changes_only_answer_keeps_every_published_family() {
        let (merged, s) =
            merge_over_published(Some(&published()), vec![fam("b", "new"), fam("d", "new")]);
        assert_eq!(
            merged,
            vec![
                fam("a", "old"),
                fam("b", "new"),
                fam("c", "old"),
                fam("d", "new")
            ]
        );
        assert_eq!(s.answered, 2);
        assert_eq!(s.replaced, ["b"]);
        assert_eq!(s.carried, ["a", "c"]);
        assert_eq!(s.added, ["d"]);
        assert_eq!(s.merged, 4);
    }

    #[test]
    fn a_whole_set_answer_is_unchanged_by_the_merge() {
        let answer = vec![
            fam("a", "new"),
            fam("b", "new"),
            fam("c", "new"),
            fam("d", "new"),
        ];
        let (merged, s) = merge_over_published(Some(&published()), answer.clone());
        assert_eq!(merged, answer);
        assert!(s.carried.is_empty());
        assert_eq!(s.replaced, ["a", "b", "c"]);
        assert_eq!(s.added, ["d"]);
    }

    #[test]
    fn a_reordered_whole_set_takes_the_published_order_then_the_new_ones() {
        let answer = vec![
            fam("d", "new"),
            fam("c", "new"),
            fam("a", "new"),
            fam("b", "new"),
        ];
        let (merged, _) = merge_over_published(Some(&published()), answer);
        let ids: Vec<_> = merged.iter().map(|f| id_of(f).unwrap()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
    }

    #[test]
    fn nothing_the_answer_holds_is_discarded() {
        // A duplicate id and a family with no id reach the gate as they came,
        // so its duplicate-id and schema checks still fail them.
        let answer = vec![fam("a", "first"), fam("a", "second"), json!({"name": "x"})];
        let (merged, s) = merge_over_published(Some(&published()), answer);
        assert_eq!(merged.len(), 5);
        assert_eq!(merged[0], fam("a", "first"));
        assert!(merged.contains(&fam("a", "second")));
        assert!(merged.contains(&json!({"name": "x"})));
        assert_eq!(s.added, ["a", "(no id)"]);
    }

    #[test]
    fn with_nothing_published_the_answer_is_used_as_it_came() {
        let answer = vec![fam("x", "new")];
        let (merged, s) = merge_over_published(None, answer.clone());
        assert_eq!(merged, answer);
        assert!(s.carried.is_empty() && s.replaced.is_empty());
    }

    #[test]
    fn a_merged_set_above_the_old_family_cap_passes_the_core_gate() {
        let published = definitions(1, (0..OLD_FAMILY_CAP).map(valid_family).collect());
        let answer = vec![valid_family(OLD_FAMILY_CAP)];
        let (merged, summary) = merge_over_published(Some(&published), answer.clone());
        assert_eq!(merged.len(), OLD_FAMILY_CAP + 1);
        assert_eq!(summary.added, ["family-48"]);

        let (candidate, gate) = gate_merged(&published, answer);
        assert_eq!(candidate.families.len(), OLD_FAMILY_CAP + 1);
        assert_eq!(candidate.families[OLD_FAMILY_CAP].id, "family-48");
        assert!(
            estimate_tokens(&candidate.prompt_projection(Lang::En)) <= limits::PROMPT_TOKEN_BUDGET,
            "the fixture must fit the prompt budget for this proof"
        );
        assert!(
            gate.passed,
            "the core gate refused a merged set of {} families: {:#?}",
            candidate.families.len(),
            gate.failures
        );
        assert!(gate.failures.is_empty());
    }

    #[test]
    fn a_merged_set_over_the_prompt_token_budget_is_still_refused() {
        let explanation: String = "Genuine offices never ask for this over a message. "
            .repeat(5)
            .chars()
            .take(limits::MAX_EXPLANATION_CHARS)
            .collect();
        let name: String = "A long family name for the budget check "
            .repeat(2)
            .chars()
            .take(limits::MAX_NAME_CHARS)
            .collect();
        let mut families = Vec::new();
        for n in 0..OLD_FAMILY_CAP {
            let mut family = valid_family(n);
            family["name"]["en"] = json!(name);
            family["explanation"]["en"] = json!(explanation);
            families.push(family);
        }
        let published = definitions(1, families);

        let (candidate, gate) = gate_merged(&published, vec![valid_family(OLD_FAMILY_CAP)]);
        assert!(
            estimate_tokens(&candidate.prompt_projection(Lang::En)) > limits::PROMPT_TOKEN_BUDGET,
            "the fixture must exceed the prompt budget for this proof"
        );
        assert!(!gate.passed);
        assert!(
            gate.failures
                .iter()
                .any(|f| f.contains("prompt projection")),
            "expected the prompt-token limit to refuse: {:#?}",
            gate.failures
        );
    }

    #[test]
    fn the_per_family_limits_still_refuse_a_merged_set() {
        let published = definitions(1, vec![valid_family(0), valid_family(1)]);

        let mut too_many_phrases = valid_family(0);
        too_many_phrases["phrases"] = json!(
            (0..=limits::MAX_PHRASES)
                .map(|i| format!("zynthex phrase {i:02}"))
                .collect::<Vec<_>>()
        );

        let mut too_many_regex = valid_family(0);
        too_many_regex["regex"] = json!(
            (0..=limits::MAX_REGEX)
                .map(|i| format!(r"zynthex\s+marker{i:02}"))
                .collect::<Vec<_>>()
        );

        let mut too_many_sender_patterns = valid_family(0);
        too_many_sender_patterns["sender_patterns"] = json!(
            (0..=limits::MAX_SENDER_PATTERNS)
                .map(|i| format!("^ZYNTX{i:02}$"))
                .collect::<Vec<_>>()
        );

        for (answer, limit) in [
            (too_many_phrases, "phrases (max"),
            (too_many_regex, "regexes (max"),
            (too_many_sender_patterns, "sender patterns (max"),
        ] {
            let (_, gate) = gate_merged(&published, vec![answer]);
            assert!(!gate.passed);
            assert!(
                gate.failures.iter().any(|f| f.contains(limit)),
                "expected the {limit} limit to refuse: {:#?}",
                gate.failures
            );
        }
    }
}

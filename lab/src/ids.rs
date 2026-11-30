//! The two id checks the lab's gate step adds around the core's (T2.1e).
//!
//! The core enforces the schema, the prompt token budget and the per-family
//! limits, and scores the test set. The prompt demands more of an answer, and
//! the lab's gate step enforces it:
//!
//! * every required id of the distill prompt is present. The ids are read
//!   from `lab/prompts/distill.md` (T2.2's file) at gate time, so the gate
//!   and the prompt cannot drift; a test pins the parsed list against the
//!   file's 22 ids.
//! * with a previous version, every family id the previous version holds is
//!   still covered, unless the removal is recorded in a removal record beside
//!   the version's run — the shape of `lab/runs/v1/removed.json`, T2.3b's
//!   precedent.
//!
//! Both checks use one variant rule, taken from the prompt: a required family
//! may be split into variants whose ids start with its id, so
//! `digital-arrest-parcel` covers `digital-arrest`. A variant in the new
//! answer continues a base id of the previous version. The converse is
//! deliberately not granted: merging a variant back into its base can lose
//! the variant's words, so it counts as a drop and needs a removal record.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::request::PROMPT_FILE;

/// The sentence in `distill.md` that introduces the required ids; the list is
/// the next non-empty line after it, comma-separated.
const REQUIRED_MARKER: &str = "are required, each with exactly this id";

/// The required family ids of the distill prompt in `prompts`. A prompt
/// without the required-ids sentence (the lab's test fixtures) requires
/// nothing; a sentence with no non-empty line after it, or a garbled list
/// line, is an error, never a silent empty list.
pub fn required_ids(prompts: &Path) -> Result<Vec<String>> {
    let path = prompts.join(PROMPT_FILE);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    let mut lines = text
        .lines()
        .skip_while(|line| !line.contains(REQUIRED_MARKER));
    // The first line past `skip_while` is the marker line itself. Without it
    // the prompt carries no required-ids sentence and requires nothing; with
    // it, a prompt that stops before any list line is an error — a silent
    // empty requirement would fail the answer nothing, the unsafe direction.
    if lines.next().is_none() {
        return Ok(Vec::new());
    }
    let list = lines.map(str::trim).find(|line| !line.is_empty());
    let Some(list) = list else {
        bail!(
            "{} announces required family ids but no list line follows the sentence",
            path.display()
        );
    };
    let ids: Vec<String> = list
        .split(',')
        // The final entry carries the sentence's period. Trim first, strip
        // that period, then trim again: the period may be separated from the
        // id by whitespace (`theta-two .`, T2.1h), which the strip would
        // otherwise leave behind as a trailing space the kebab check rejects.
        .map(|id| id.trim().trim_end_matches('.').trim())
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect();
    if ids.is_empty() {
        bail!(
            "{} announces required family ids but the list that follows is empty",
            path.display()
        );
    }
    for id in &ids {
        if !is_family_id(id) {
            bail!(
                "{}: \"{}\" is not a kebab-case family id",
                path.display(),
                id
            );
        }
    }
    Ok(ids)
}

/// Kebab-case: lowercase letters and digits joined by single hyphens.
fn is_family_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The prompt's variant rule: `id` covers `base` when it is the base itself
/// or a variant of it — the base followed by a hyphen and more words.
/// `digital-arrest-parcel` covers `digital-arrest`; `digital-arrestx` covers
/// nothing but itself.
pub fn covers(base: &str, id: &str) -> bool {
    id == base
        || id
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('-'))
}

/// The required ids no family in the answer covers, in the prompt's order.
pub fn missing_required(required: &[String], ids: &[String]) -> Vec<String> {
    required
        .iter()
        .filter(|base| !ids.iter().any(|id| covers(base, id)))
        .cloned()
        .collect()
}

/// The previous version's ids no family in the answer continues and no
/// removal record excuses, in the previous version's order.
pub fn dropped_unrecorded(previous: &[String], ids: &[String], removed: &[String]) -> Vec<String> {
    previous
        .iter()
        .filter(|base| !removed.contains(base) && !ids.iter().any(|id| covers(base, id)))
        .cloned()
        .collect()
}

#[derive(Deserialize)]
struct RemovalRecord {
    removed: Vec<RemovedFamily>,
}

#[derive(Deserialize)]
struct RemovedFamily {
    id: String,
}

/// The family ids a removal record beside a version's run excuses: the shape
/// of `lab/runs/v1/removed.json` (T2.3b) — a `removed` array of objects with
/// an `id`, plus whatever provenance the record carries (`reason`,
/// `decided_by`, `task`), which the gate reads as the record's committed
/// evidence and does not judge. A missing file records nothing; a malformed
/// one is an error.
pub fn removed_ids(record: Option<&Path>) -> Result<Vec<String>> {
    let Some(path) = record else {
        return Ok(Vec::new());
    };
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let parsed: RemovalRecord = serde_json::from_str(&text).with_context(|| {
        format!(
            "{} is not a removal record in the shape of lab/runs/v1/removed.json",
            path.display()
        )
    })?;
    Ok(parsed.removed.into_iter().map(|family| family.id).collect())
}

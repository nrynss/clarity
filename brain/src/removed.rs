//! Removed ids are blocked (T6.6, the user's decision "Carbon, block removed
//! ids").
//!
//! The user removes a family by a removal record: `removed.json` beside a
//! version's run in `lab/runs/`, in the shape T2.3b set
//! (`lab/runs/v1/removed.json`): a `removed` array of `{id, reason}` and
//! `decided_by: "user"`. The brain reads every such record under
//! `CLARITY_BRAIN_REMOVALS` (the runs directory, one level down) before it
//! spends, and then:
//!
//! * drops from the model's answer, before the merge, every family whose id
//!   is a removed id or a variant of one under the lab's own variant rule
//!   ([`clarity_lab::ids::covers`]: `insurance-bonus-lapse` is a variant of
//!   `insurance-bonus`);
//! * drops the same from what the merge would carry from the published
//!   version, so a removed id cannot come back that way either;
//! * hands the removed ids to the gate as its removal record, so a published
//!   family the user removed may leave without failing the dropped-id check
//!   (the lab's gate reads the same record the same way).
//!
//! Each drop is kept in `run.json` (`blocked`) with the id, the removed id it
//! matched and the record that removed it. Only records the user decided
//! count: a record with any other `decided_by` is not a removal. A record
//! that does not parse stops the run before it spends.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clarity_lab::ids::{covers, removed_ids};
use serde::Serialize;
use serde_json::Value;

/// The file name of a removal record in a run's directory.
pub const REMOVAL_FILE: &str = "removed.json";

/// One removed id and the record that removed it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Removal {
    pub id: String,
    /// The record, relative to the runs directory (`v1/removed.json`).
    pub record: String,
}

/// One family the brain dropped because the user removed it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Blocked {
    /// The family's id.
    pub id: String,
    /// The removed id it is, or is a variant of.
    pub removed: String,
    pub record: String,
    /// `answer` (the model's answer) or `published` (what the merge would
    /// have carried).
    pub from: &'static str,
}

/// Every removal the user recorded under `runs`: `runs/*/removed.json`
/// whose `decided_by` is `user`, in directory-name order.
pub fn load_removals(runs: &Path) -> Result<Vec<Removal>> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(runs)
        .with_context(|| format!("cannot read the removal records in {}", runs.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join(REMOVAL_FILE).is_file())
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for dir in dirs {
        let path = dir.join(REMOVAL_FILE);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let doc: Value = serde_json::from_str(&text)
            .with_context(|| format!("{} is not JSON", path.display()))?;
        if doc.get("decided_by").and_then(Value::as_str) != Some("user") {
            continue;
        }
        let record = format!(
            "{}/{REMOVAL_FILE}",
            dir.file_name().unwrap_or_default().to_string_lossy()
        );
        for id in removed_ids(Some(&path))? {
            out.push(Removal {
                id,
                record: record.clone(),
            });
        }
    }
    Ok(out)
}

/// The removal that covers `id`, if any.
fn removal_for<'a>(id: &str, removals: &'a [Removal]) -> Option<&'a Removal> {
    removals.iter().find(|r| covers(&r.id, id))
}

/// Split `families` into those kept and those the user's removals block.
/// A family with no string id is kept, for the gate to judge.
pub fn block(
    families: Vec<Value>,
    removals: &[Removal],
    from: &'static str,
) -> (Vec<Value>, Vec<Blocked>) {
    let mut kept = Vec::new();
    let mut blocked = Vec::new();
    for f in families {
        match f
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| removal_for(id, removals).map(|r| (id, r)))
        {
            Some((id, r)) => blocked.push(Blocked {
                id: id.to_string(),
                removed: r.id.clone(),
                record: r.record.clone(),
                from,
            }),
            None => kept.push(f),
        }
    }
    (kept, blocked)
}

/// The removed ids alone, as the gate's removal record.
pub fn removed_id_list(removals: &[Removal]) -> Vec<String> {
    removals.iter().map(|r| r.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn removals() -> Vec<Removal> {
        vec![
            Removal {
                id: "insurance-bonus".to_string(),
                record: "v1/removed.json".to_string(),
            },
            Removal {
                id: "army-buyer-advance".to_string(),
                record: "v1/removed.json".to_string(),
            },
        ]
    }

    #[test]
    fn a_removed_id_and_its_variants_are_blocked_and_nothing_else() {
        let answer = vec![
            json!({"id": "army-buyer-advance"}),
            json!({"id": "insurance-bonus-lapse"}),
            json!({"id": "insurance-bonusx"}),
            json!({"id": "govt-subsidy-fee"}),
            json!({"name": "no id"}),
        ];
        let (kept, blocked) = block(answer, &removals(), "answer");
        assert_eq!(
            kept,
            vec![
                json!({"id": "insurance-bonusx"}),
                json!({"id": "govt-subsidy-fee"}),
                json!({"name": "no id"})
            ]
        );
        let ids: Vec<(&str, &str)> = blocked
            .iter()
            .map(|b| (b.id.as_str(), b.removed.as_str()))
            .collect();
        assert_eq!(
            ids,
            [
                ("army-buyer-advance", "army-buyer-advance"),
                ("insurance-bonus-lapse", "insurance-bonus")
            ]
        );
        assert!(blocked.iter().all(|b| b.from == "answer"));
    }

    #[test]
    fn with_no_removals_nothing_changes() {
        let answer = vec![json!({"id": "army-buyer-advance"})];
        let (kept, blocked) = block(answer.clone(), &[], "answer");
        assert_eq!(kept, answer);
        assert!(blocked.is_empty());
    }

    #[test]
    fn only_records_the_user_decided_count() {
        let dir = tempfile::tempdir().unwrap();
        for (name, by) in [("v1", "user"), ("v2", "model")] {
            std::fs::create_dir_all(dir.path().join(name)).unwrap();
            std::fs::write(
                dir.path().join(name).join(REMOVAL_FILE),
                json!({"removed": [{"id": format!("from-{name}"), "reason": "r"}], "decided_by": by})
                    .to_string(),
            )
            .unwrap();
        }
        std::fs::create_dir_all(dir.path().join("v3")).unwrap();
        let r = load_removals(dir.path()).unwrap();
        assert_eq!(
            r,
            vec![Removal {
                id: "from-v1".to_string(),
                record: "v1/removed.json".to_string()
            }]
        );
    }

    #[test]
    fn a_malformed_record_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("v1")).unwrap();
        std::fs::write(dir.path().join("v1").join(REMOVAL_FILE), "{").unwrap();
        assert!(load_removals(dir.path()).is_err());
        assert!(load_removals(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn the_repositorys_records_remove_the_four_t23b_ids() {
        let runs = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("lab/runs");
        let ids = removed_id_list(&load_removals(&runs).unwrap());
        assert_eq!(
            ids,
            [
                "army-buyer-advance",
                "insurance-bonus",
                "govt-scheme-fee",
                "crypto-doubling"
            ]
        );
    }
}

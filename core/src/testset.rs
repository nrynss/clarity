//! The synthetic labelled test set and the deterministic evaluation over it.
//!
//! Format: `testset/messages.jsonl`, one [`Case`] per line, plus
//! `testset/allowlist.json` (the synthetic user's personal allowlist).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::allowlist::Allowlist;
use crate::definitions::Compiled;
use crate::engine::{Message, Stage, assess};
use crate::verdict::{Lang, Verdict};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Sms,
    Whatsapp,
    /// Post-call debrief: the user typed what the caller wanted.
    Call,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    pub lang: Lang,
    pub label: Verdict,
    pub channel: Channel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    pub text: String,
    /// Free-text hint for humans (scam family, why it is ASK, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

pub fn load_cases(path: impl AsRef<Path>) -> Result<Vec<Case>, String> {
    let path = path.as_ref();
    let body = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut cases = Vec::new();
    let mut ids = HashSet::new();
    for (n, line) in body.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let c: Case =
            serde_json::from_str(line).map_err(|e| format!("{}:{}: {e}", path.display(), n + 1))?;
        if !ids.insert(c.id.clone()) {
            return Err(format!(
                "{}:{}: duplicate id {}",
                path.display(),
                n + 1,
                c.id
            ));
        }
        cases.push(c);
    }
    Ok(cases)
}

pub fn load_allowlist(path: impl AsRef<Path>) -> Result<Allowlist, String> {
    let path = path.as_ref();
    let body = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&body).map_err(|e| format!("{}: {e}", path.display()))
}

/// Deterministic (no model) evaluation of the engine over the test set.
/// The engine's *floor* is what is measured: the model stage can only raise it.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub total: usize,
    /// confusion[label][floor] = count
    pub confusion: BTreeMap<String, BTreeMap<String, usize>>,
    /// REAL-labelled messages the engine called FAKE. Must be empty.
    pub real_false_fake: Vec<String>,
    /// FAKE-labelled messages the engine called FAKE.
    pub fake_caught: Vec<String>,
    pub fake_total: usize,
    /// FAKE-labelled messages the engine floor left at REAL (only the model
    /// stands between these and the user).
    pub fake_floor_real: Vec<String>,
    /// Hit count per family id across the whole set.
    pub family_hits: BTreeMap<String, usize>,
    /// Messages settled without the model.
    pub settled: usize,
    /// Per-language breakdown: a full Report for each language code.
    pub by_language: BTreeMap<String, Box<Report>>,
    /// Held-out slice (cases whose id starts with "<lang>-h-"), if any.
    pub held_out: Option<Box<Report>>,
    /// Number of ASK-labelled cases in this slice.
    pub ask_total: usize,
    /// ASK-labelled cases the engine called FAKE (not a failure, but counted).
    pub ask_called_fake: usize,
    /// ASK-labelled cases the engine called ASK.
    pub ask_called_ask: usize,
    /// ASK-labelled cases the engine called REAL.
    pub ask_called_real: usize,
}

impl Report {
    pub fn fake_recall(&self) -> f64 {
        if self.fake_total == 0 {
            0.0
        } else {
            self.fake_caught.len() as f64 / self.fake_total as f64
        }
    }
}

fn key(v: Verdict) -> String {
    serde_json::to_value(v)
        .unwrap()
        .as_str()
        .unwrap()
        .to_string()
}

pub fn evaluate(defs: Option<&Compiled>, allowlist: &Allowlist, cases: &[Case]) -> Report {
    evaluate_with(defs, allowlist, cases, true)
}

fn evaluate_with(
    defs: Option<&Compiled>,
    allowlist: &Allowlist,
    cases: &[Case],
    partition: bool,
) -> Report {
    let mut r = Report {
        total: cases.len(),
        ..Default::default()
    };
    for c in cases {
        let a = assess(
            defs,
            allowlist,
            Message {
                text: &c.text,
                sender: c.sender.as_deref(),
            },
        );
        *r.confusion
            .entry(key(c.label))
            .or_default()
            .entry(key(a.floor))
            .or_default() += 1;
        for h in &a.hits {
            *r.family_hits.entry(h.family.clone()).or_default() += 1;
        }
        if a.stage == Stage::Settled {
            r.settled += 1;
        }
        match (c.label, a.floor) {
            (Verdict::Real, Verdict::Fake) => r.real_false_fake.push(c.id.clone()),
            (Verdict::Fake, Verdict::Fake) => r.fake_caught.push(c.id.clone()),
            (Verdict::Fake, Verdict::Real) => r.fake_floor_real.push(c.id.clone()),
            _ => {}
        }
        if c.label == Verdict::Fake {
            r.fake_total += 1;
        }
        if c.label == Verdict::Ask {
            r.ask_total += 1;
            match a.floor {
                Verdict::Fake => r.ask_called_fake += 1,
                Verdict::Ask => r.ask_called_ask += 1,
                Verdict::Real => r.ask_called_real += 1,
            }
        }
    }
    if partition {
        for lang in Lang::ALL {
            let lang_cases: Vec<Case> = cases.iter().filter(|c| c.lang == lang).cloned().collect();
            r.by_language.insert(
                lang.code().to_string(),
                Box::new(evaluate_with(defs, allowlist, &lang_cases, false)),
            );
        }
        let held_cases: Vec<Case> = cases
            .iter()
            .filter(|c| {
                Lang::ALL
                    .iter()
                    .any(|l| c.id.starts_with(&format!("{}-h-", l.code())))
            })
            .cloned()
            .collect();
        if !held_cases.is_empty() {
            r.held_out = Some(Box::new(evaluate_with(defs, allowlist, &held_cases, false)));
        }
    }
    r
}

//! The brain's input contract: one consented, redacted submission, as T6.1
//! writes it to Firestore (`docs/brain.md`, Input contract), and the store the
//! brain reads it from.
//!
//! The document carries only what the brain needs to learn from: the
//! redacted text, the verdict and stage the phone reached, the definitions
//! version it ran, the language, the channel and the consent marker. No
//! sender, device id, account or other identity: a document with any other
//! field is rejected whole (`deny_unknown_fields`), not partly read.
//!
//! The text is redacted on the phone by `clarity_core::redact`. The brain runs
//! the same function again before the text goes anywhere (it is idempotent, so
//! a conforming document is unchanged) and records only whether it changed.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clarity_core::redact;
use clarity_core::testset::Channel;
use clarity_core::{Lang, Verdict};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The document format version this brain reads.
pub const SCHEMA: u32 = 1;
/// The consent screen versions this brain accepts (T6.1 shows the redacted
/// text exactly as it will be sent; the marker says which screen it was).
pub const CONSENT_VERSIONS: [u32; 1] = [1];
/// Longest text accepted, in characters. The share sheet and the debrief are
/// one message each; a longer document is not a message.
pub const MAX_TEXT_CHARS: usize = 4000;
/// Longest submission id accepted (Firestore auto ids are 20 characters).
pub const MAX_ID_CHARS: usize = 64;

/// Where the phone's engine left the message (`clarity_core::engine::Stage`,
/// which is serialise-only, spelt the same way).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Settled,
    NeedsModel,
}

/// The Firestore document, field for field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmissionDoc {
    pub schema: u32,
    /// `clarity_core::redact` output, exactly what the consent screen showed.
    pub text: String,
    /// The verdict the phone showed.
    pub verdict: Verdict,
    /// Whether the engine settled it or routed it to the model.
    pub stage: Stage,
    /// The definitions version the phone ran.
    pub definitions_version: u32,
    pub lang: Lang,
    pub channel: Channel,
    pub consent: Consent,
    /// When the document was written: RFC 3339, set by the server (the
    /// Firestore rules pin it to `request.time`). Orders the queue.
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Consent {
    /// Always `true`: a document is only written after the person agreed.
    pub accepted: bool,
    /// The consent screen's version.
    pub screen: u32,
}

/// One document as a store hands it over: its id and its fields as plain
/// JSON. A Firestore store converts Firestore's typed values first.
#[derive(Debug, Clone, PartialEq)]
pub struct RawSubmission {
    pub id: String,
    pub doc: Value,
}

/// A submission that passed the contract, text redacted again.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Submission {
    pub id: String,
    /// Redacted text. Goes to the model; never into `run.json`.
    #[serde(skip)]
    pub text: String,
    pub verdict: Verdict,
    pub stage: Stage,
    pub definitions_version: u32,
    pub lang: Lang,
    pub channel: Channel,
    pub created_at: String,
    /// The brain's redaction changed the text: the phone sent something its
    /// own redaction should have removed. The changed text is what is used.
    pub redaction_changed: bool,
}

/// Why a document was not used. Fixed strings only: a parse error can quote
/// the text, so it is never recorded.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rejected {
    pub id: String,
    pub reason: &'static str,
}

/// Check one document against the contract.
pub fn accept(raw: &RawSubmission) -> Result<Submission, Rejected> {
    let reject = |reason| Rejected {
        id: safe_id(&raw.id),
        reason,
    };
    if !valid_id(&raw.id) {
        return Err(reject(
            "the id is not 1 to 64 ASCII letters, digits, - or _",
        ));
    }
    let doc: SubmissionDoc = serde_json::from_value(raw.doc.clone())
        .map_err(|_| reject("the document does not match the submission contract"))?;
    if doc.schema != SCHEMA {
        return Err(reject("unknown schema version"));
    }
    if !doc.consent.accepted || !CONSENT_VERSIONS.contains(&doc.consent.screen) {
        return Err(reject("no accepted consent from a known consent screen"));
    }
    if doc.text.trim().is_empty() {
        return Err(reject("the text is empty"));
    }
    if doc.text.chars().count() > MAX_TEXT_CHARS {
        return Err(reject("the text is longer than the contract allows"));
    }
    if doc.verdict == Verdict::Real {
        // Only an ASK or unrecognised verdict offers submission (T6.1).
        return Err(reject("a REAL verdict is never submitted"));
    }
    let text = redact(&doc.text);
    Ok(Submission {
        id: raw.id.clone(),
        redaction_changed: text != doc.text,
        text,
        verdict: doc.verdict,
        stage: doc.stage,
        definitions_version: doc.definitions_version,
        lang: doc.lang,
        channel: doc.channel,
        created_at: doc.created_at,
    })
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// An id fit for the record even when it is not a valid one.
fn safe_id(id: &str) -> String {
    if valid_id(id) {
        id.to_string()
    } else {
        "<invalid id>".to_string()
    }
}

/// Where submissions come from. T6.1 writes them to Firestore; the brain's
/// Firestore store implements this trait.
pub trait SubmissionStore {
    /// Documents no finished run has consumed, oldest first.
    fn pending(&self) -> Result<Vec<RawSubmission>>;
    /// Mark documents as consumed by `run_id`, so the next run skips them.
    fn mark_consumed(&self, ids: &[String], run_id: &str) -> Result<()>;
}

/// A directory of `<id>.json` documents, with the consumed ids kept in
/// `consumed.jsonl` beside them. Sorted by `created_at`, then id.
pub struct DirSubmissionStore {
    pub dir: PathBuf,
}

pub const CONSUMED_FILE: &str = "consumed.jsonl";

impl DirSubmissionStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        DirSubmissionStore { dir: dir.into() }
    }

    fn consumed(&self) -> Result<Vec<String>> {
        let path = self.dir.join(CONSUMED_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
        };
        let mut ids = Vec::new();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let v: Value = serde_json::from_str(line)
                .with_context(|| format!("{} holds a line that is not JSON", path.display()))?;
            if let Some(id) = v.get("id").and_then(Value::as_str) {
                ids.push(id.to_string());
            }
        }
        Ok(ids)
    }
}

fn created_at(doc: &Value) -> String {
    doc.get("created_at")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

impl SubmissionStore for DirSubmissionStore {
    fn pending(&self) -> Result<Vec<RawSubmission>> {
        let consumed = self.consumed()?;
        let mut out = Vec::new();
        let entries = std::fs::read_dir(&self.dir)
            .with_context(|| format!("cannot read {}", self.dir.display()))?;
        for entry in entries {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if consumed.iter().any(|c| c == id) {
                continue;
            }
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            // A file that is not JSON is still handed over, as a document the
            // contract will reject: the run records it instead of failing.
            let doc = serde_json::from_str(&text).unwrap_or(Value::Null);
            out.push(RawSubmission {
                id: id.to_string(),
                doc,
            });
        }
        out.sort_by(|a, b| {
            created_at(&a.doc)
                .cmp(&created_at(&b.doc))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(out)
    }

    fn mark_consumed(&self, ids: &[String], run_id: &str) -> Result<()> {
        use std::io::Write;
        if ids.is_empty() {
            return Ok(());
        }
        let path = self.dir.join(CONSUMED_FILE);
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        for id in ids {
            let line = serde_json::json!({"id": id, "run_id": run_id});
            writeln!(f, "{line}").with_context(|| format!("cannot write {}", path.display()))?;
        }
        Ok(())
    }
}

/// Read one directory of documents without ever marking them (`--dry-run`).
pub struct ReadOnlyStore<S>(pub S);

impl<S: SubmissionStore> SubmissionStore for ReadOnlyStore<S> {
    fn pending(&self) -> Result<Vec<RawSubmission>> {
        self.0.pending()
    }

    fn mark_consumed(&self, _ids: &[String], _run_id: &str) -> Result<()> {
        Ok(())
    }
}

/// A directory must exist to be a store.
pub fn dir_store(dir: &Path) -> Result<DirSubmissionStore> {
    if !dir.is_dir() {
        bail!("{} is not a directory of submissions", dir.display());
    }
    Ok(DirSubmissionStore::new(dir))
}

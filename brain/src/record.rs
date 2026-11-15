//! The run record: everything a run took in, spent and decided, kept for
//! every run whatever its outcome (`docs/brain.md`, Reading a run record).
//!
//! A record is a set of files under the run's id, in the lab's layout
//! (`lab/runs/vN/`): the distil call's `request.json`, `request.sha256`,
//! `response.sse`, `response.json`, `usage.json` (or `error.json`), the
//! `gate.json` report, and the brain's `run.json` summary. A published run
//! also holds the version as `vN.json`, byte for byte what was published, so
//! it can be committed to `definitions/` with its record beside it in
//! `lab/runs/`.
//!
//! Submissions appear by id and metadata only. Their redacted text is in
//! `request.json` (it is what the model was sent) and nowhere else.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::Value;

use crate::distiller::CallRecord;
use crate::spend::SpendGuard;
use crate::submission::{Rejected, Submission};
use crate::triage::TriageOutcome;

/// The `run.json` format version.
pub const RECORD_FORMAT: u32 = 1;
pub const RUN_FILE: &str = "run.json";
pub const GATE_FILE: &str = "gate.json";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunRecord {
    pub record_format: u32,
    pub run_id: String,
    pub started_at: String,
    pub dry_run: bool,
    pub config: RecordedConfig,
    /// The version phones had when the run started.
    pub published_before: Option<u32>,
    /// The version this run wrote, if it got that far.
    pub candidate_version: Option<u32>,
    pub inputs: Inputs,
    pub triage: Option<TriageOutcome>,
    /// Every model call, sent or refused by the guard.
    pub calls: Vec<CallRecord>,
    pub spend: SpendGuard,
    /// The gate report (also `gate.json`), when the run reached the gate.
    pub gate: Option<Value>,
    pub outcome: Outcome,
    /// Submission ids marked consumed after this record was written.
    pub consumed: Vec<String>,
}

/// The configuration the run used. The project is left out: it is an
/// account detail, and records are committed to the repository.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecordedConfig {
    pub location: String,
    pub distiller_model: String,
    pub triage_model: String,
    pub triage: String,
    pub remote_config: crate::config::RemoteConfigTarget,
    pub max_usd_per_run: f64,
    pub max_output_tokens: u32,
    pub max_submissions_per_run: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Inputs {
    /// Documents the store reported pending.
    pub pending: usize,
    /// Pending documents left for a later run by the per-run cap.
    pub deferred: usize,
    /// Accepted submissions: id and metadata, never text.
    pub accepted: Vec<Submission>,
    pub rejected: Vec<Rejected>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    /// The gate passed and the version was published.
    Published { version: u32, target: String },
    /// The gate failed: nothing was published.
    GateFailed { version: u32, failures: Vec<String> },
    /// No new cluster: no model call, nothing published.
    NothingNew { reason: String },
    /// The spend guard stopped the run before a call: nothing published.
    OverBudget { reason: String },
    /// The run stopped on an error at `stage`: nothing published.
    Failed { stage: String, reason: String },
}

impl Outcome {
    pub fn published(&self) -> bool {
        matches!(self, Outcome::Published { .. })
    }
}

/// One file of a record.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Where records go. T6.5 adds a Cloud Storage recorder for the deployed
/// service; the local one below writes the same files to a directory.
pub trait RunRecorder {
    /// Keep `files` under `run_id`; return where they went. A recorder never
    /// overwrites an earlier record.
    fn record(&self, run_id: &str, files: &[RecordFile]) -> Result<String>;
}

/// `root/<run-id>/<file>`.
pub struct DirRecorder {
    pub root: PathBuf,
}

impl RunRecorder for DirRecorder {
    fn record(&self, run_id: &str, files: &[RecordFile]) -> Result<String> {
        if run_id.is_empty()
            || !run_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            bail!("the run id must be ASCII letters, digits, - and _");
        }
        let dir = self.root.join(run_id);
        if dir.exists() {
            bail!("{} already exists; not overwriting a record", dir.display());
        }
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("cannot create {}", dir.display()))?;
        for f in files {
            if f.name.contains('/') || f.name.contains('\\') || f.name.starts_with('.') {
                bail!("a record file name must be a plain name");
            }
            let p = dir.join(&f.name);
            std::fs::write(&p, &f.bytes)
                .with_context(|| format!("cannot write {}", p.display()))?;
        }
        Ok(dir.display().to_string())
    }
}

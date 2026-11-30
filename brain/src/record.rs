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
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest};
use clarity_lab::secret::{Secret, scrub_remote};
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
    /// How the answer was merged over the published version (T6.6), when
    /// the run got an answer to merge.
    pub merge: Option<crate::merge::MergeSummary>,
    /// Families dropped because the user removed their id (T6.6), from the
    /// answer or from what the merge would have carried.
    pub blocked: Vec<crate::removed::Blocked>,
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

/// Where records go. T6.2a adds a Cloud Storage recorder for the deployed
/// service; the local one below writes the same files to a directory.
pub trait RunRecorder {
    /// Refuse now what `record` would refuse later, before a model call is
    /// paid for: the run id is valid and unused, and the destination can be
    /// written (issue #26). A failure here stops the run with no spend and
    /// nothing consumed.
    fn preflight(&self, run_id: &str) -> Result<()>;
    /// Keep `files` under `run_id`; return where they went. A recorder never
    /// overwrites an earlier record.
    fn record(&self, run_id: &str, files: &[RecordFile]) -> Result<String>;
}

/// `root/<run-id>/<file>`.
pub struct DirRecorder {
    pub root: PathBuf,
}

fn valid_run_id(run_id: &str) -> bool {
    !run_id.is_empty()
        && run_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn valid_file_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && !name.contains('\\') && !name.starts_with('.')
}

impl RunRecorder for DirRecorder {
    fn preflight(&self, run_id: &str) -> Result<()> {
        if !valid_run_id(run_id) {
            bail!("the run id must be ASCII letters, digits, - and _");
        }
        let dir = self.root.join(run_id);
        if dir.exists() {
            bail!("{} already exists; not overwriting a record", dir.display());
        }
        // The parent must be creatable now; `record` creates the run
        // directory itself, so `preflight` must not.
        std::fs::create_dir_all(&self.root)
            .with_context(|| format!("cannot create {}", self.root.display()))?;
        Ok(())
    }

    fn record(&self, run_id: &str, files: &[RecordFile]) -> Result<String> {
        if !valid_run_id(run_id) {
            bail!("the run id must be ASCII letters, digits, - and _");
        }
        let dir = self.root.join(run_id);
        if dir.exists() {
            bail!("{} already exists; not overwriting a record", dir.display());
        }
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("cannot create {}", dir.display()))?;
        for f in files {
            if !valid_file_name(&f.name) {
                bail!("a record file name must be a plain name");
            }
            let p = dir.join(&f.name);
            std::fs::write(&p, &f.bytes)
                .with_context(|| format!("cannot write {}", p.display()))?;
        }
        Ok(dir.display().to_string())
    }
}

// --- Cloud Storage (T6.2a) --------------------------------------------------

/// The bucket run records are written to.
pub const STORAGE_BUCKET: &str = "CLARITY_BRAIN_STORAGE_BUCKET";
/// An optional object-name prefix inside that bucket (default empty).
pub const RECORD_PREFIX: &str = "CLARITY_BRAIN_RECORD_PREFIX";

/// Cloud Storage's global JSON upload endpoint. No region or account is here.
const UPLOAD_URL: &str = "https://storage.googleapis.com/upload/storage/v1/b/{bucket}/o";
const DEFAULT_ATTEMPTS: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_millis(50);

fn query_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn env_lookup(var: &str) -> Option<String> {
    std::env::var(var).ok()
}

fn refs(values: &[String]) -> Vec<&str> {
    values.iter().map(String::as_str).collect()
}

/// The same files as [`DirRecorder`], as objects named
/// `<prefix><run-id>/<file>` in one Cloud Storage bucket. Every write uses the
/// runtime's service identity; the bucket is a configuration value, not a
/// constant. A write is create-only (`ifGenerationMatch=0`), so an earlier
/// record is never overwritten, and transient failures are retried a bounded
/// number of times before the run reports that its record could not be kept.
pub struct CloudStorageRecorder<'a> {
    pub bucket: String,
    pub prefix: String,
    pub attempts: u32,
    http: &'a dyn Http,
    tokens: &'a dyn TokenSource,
}

impl<'a> CloudStorageRecorder<'a> {
    pub fn new(
        bucket: &str,
        prefix: &str,
        http: &'a dyn Http,
        tokens: &'a dyn TokenSource,
    ) -> Self {
        CloudStorageRecorder {
            bucket: bucket.to_string(),
            prefix: prefix.to_string(),
            attempts: DEFAULT_ATTEMPTS,
            http,
            tokens,
        }
    }

    /// The bucket from the environment. The prefix is optional; a missing
    /// bucket is an error that names the variable, never a guessed value.
    pub fn from_env(http: &'a dyn Http, tokens: &'a dyn TokenSource) -> Result<Self> {
        Self::from_lookup(&env_lookup, http, tokens)
    }

    /// [`CloudStorageRecorder::from_env`] over any lookup, for tests.
    pub fn from_lookup(
        lookup: &dyn Fn(&str) -> Option<String>,
        http: &'a dyn Http,
        tokens: &'a dyn TokenSource,
    ) -> Result<Self> {
        let bucket = lookup(STORAGE_BUCKET)
            .filter(|v| !v.trim().is_empty())
            .with_context(|| format!("{STORAGE_BUCKET} is not set"))?;
        let prefix = lookup(RECORD_PREFIX).unwrap_or_default();
        Ok(Self::new(&bucket, &prefix, http, tokens))
    }

    fn head(&self) -> Result<(String, Vec<String>)> {
        let token: Secret = self
            .tokens
            .token()
            .context("cannot read the service identity's token")?;
        let mut secrets = self.tokens.scrub_values();
        secrets.push(token.expose().to_string());
        // The configured project id can be echoed by a Storage API error; add
        // it here as publish.rs and submission.rs already do (lane 12 handoff).
        if let Some(project) = env_lookup(crate::config::PROJECT).filter(|p| !p.trim().is_empty()) {
            secrets.push(project);
        }
        Ok((format!("Bearer {}", token.expose()), secrets))
    }

    /// Upload one file, retrying transport errors, 429s and 5xx. A 412 means
    /// the object exists: a record from an earlier run is never overwritten,
    /// unless an earlier attempt of this upload may have stored the object
    /// and lost its answer (issue #28).
    fn upload(
        &self,
        url: &str,
        bytes: &[u8],
        authorization: &str,
        secrets: &[String],
        name: &str,
    ) -> Result<()> {
        // Whether an earlier attempt of *this* upload may have stored the
        // object: a retryable answer or a transport error does not prove the
        // write did not land. A 412 after one of those is our own bytes.
        let mut ambiguous = false;
        for attempt in 0..self.attempts {
            // A media upload is a POST; the API has no PUT route here and
            // answers 404 (T6.6: the first live cloud record write).
            let result = self.http.post(&HttpRequest {
                url: url.to_string(),
                headers: vec![
                    ("Authorization".to_string(), authorization.to_string()),
                    (
                        "Content-Type".to_string(),
                        "application/octet-stream".to_string(),
                    ),
                ],
                body: bytes.to_vec(),
            });
            match result {
                Ok(resp) if (200..300).contains(&resp.status) => return Ok(()),
                // A retry after a lost successful answer: our own bytes are
                // already there, so this is not another run's record.
                Ok(resp) if resp.status == 412 && ambiguous => return Ok(()),
                Ok(resp) if resp.status == 412 => {
                    bail!("{name} already exists; not overwriting a record");
                }
                Ok(resp) if resp.status == 429 || resp.status >= 500 => {
                    ambiguous = true;
                    if attempt + 1 == self.attempts {
                        bail!("the Cloud Storage upload answered HTTP {}", resp.status);
                    }
                    sleep(RETRY_DELAY);
                }
                Ok(resp) => bail!("the Cloud Storage upload answered HTTP {}", resp.status),
                Err(e) => {
                    ambiguous = true;
                    if attempt + 1 == self.attempts {
                        return Err(anyhow!("{}", scrub_remote(&e.to_string(), &refs(secrets))))
                            .context("cannot write a record file");
                    }
                    sleep(RETRY_DELAY);
                }
            }
        }
        bail!("the Cloud Storage upload did not succeed")
    }
}

/// The create-only marker a cloud preflight writes: its success proves the
/// service identity may write to the bucket and that this run id is unused.
const STARTED_MARKER: &str = "started";
const STARTED_BYTES: &[u8] = b"started\n";

impl RunRecorder for CloudStorageRecorder<'_> {
    fn preflight(&self, run_id: &str) -> Result<()> {
        if !valid_run_id(run_id) {
            bail!("the run id must be ASCII letters, digits, - and _");
        }
        let (authorization, secrets) = self.head()?;
        let base = UPLOAD_URL.replace("{bucket}", &query_escape(&self.bucket));
        let name = format!("{}{run_id}/{STARTED_MARKER}", self.prefix);
        let url = format!(
            "{base}?uploadType=media&ifGenerationMatch=0&name={}",
            query_escape(&name)
        );
        self.upload(&url, STARTED_BYTES, &authorization, &secrets, &name)
    }

    fn record(&self, run_id: &str, files: &[RecordFile]) -> Result<String> {
        if !valid_run_id(run_id) {
            bail!("the run id must be ASCII letters, digits, - and _");
        }
        let (authorization, secrets) = self.head()?;
        let base = UPLOAD_URL.replace("{bucket}", &query_escape(&self.bucket));
        for f in files {
            if !valid_file_name(&f.name) {
                bail!("a record file name must be a plain name");
            }
            let name = format!("{}{}/{}", self.prefix, run_id, f.name);
            let url = format!(
                "{base}?uploadType=media&ifGenerationMatch=0&name={}",
                query_escape(&name)
            );
            self.upload(&url, &f.bytes, &authorization, &secrets, &name)?;
        }
        Ok(format!("gs://{}/{}{}", self.bucket, self.prefix, run_id))
    }
}

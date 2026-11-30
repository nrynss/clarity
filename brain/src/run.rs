//! One run: read new submissions, triage, distil, wrap and gate, publish,
//! record. Every outcome is recorded, and only a version that passed the gate
//! is ever handed to the publisher.
//!
//! Submissions are marked consumed only after the record is written, and only
//! when the run reached a decision that spent or settled them: a publish, a
//! gate failure, an unusable answer, a call the service answered with a
//! non-retryable status (it may be billed, so the batch is never paid for
//! twice), a deterministic distil-call render failure (a retry cannot fix it,
//! so the batch is settled, not repeated), nothing new, or a rejected
//! document. A run the guard stopped, one that failed before a request left,
//! or one whose call got no answer or a retryable 429/503 leaves its accepted
//! submissions pending for the next run (issues #31 and #32). A failing call
//! that was sent is still kept in the record, whatever the settlement.

use anyhow::Result;
use clarity_core::Definitions;
use clarity_core::testset::{load_allowlist, load_cases};
use clarity_lab::distill::{not_gated, wrap};
use clarity_lab::ids::required_ids;
use clarity_lab::secret::scrub;
use serde_json::Value;

use crate::candidate::{gate_candidate, relevance_failure};
use crate::config::Config;
use crate::distiller::{DistilFailure, DistilRequest, Distiller};
use crate::merge::merge_over_published;
use crate::publish::Publisher;
use crate::record::{
    GATE_FILE, Inputs, Outcome, RECORD_FORMAT, RUN_FILE, RecordFile, RecordedConfig, RunRecord,
    RunRecorder,
};
use crate::removed::{block, load_removals, removed_id_list};
use crate::spend::SpendGuard;
use crate::submission::{SubmissionStore, accept, safe_id};
use crate::triage::{Triage, TriageFailure};

/// The outside world of one run, every part behind a trait.
pub struct Services<'a> {
    pub store: &'a dyn SubmissionStore,
    pub triage: &'a dyn Triage,
    pub distiller: &'a dyn Distiller,
    pub publisher: &'a dyn Publisher,
    pub recorder: &'a dyn RunRecorder,
}

pub struct RunSettings {
    /// Names the record: ASCII letters, digits, `-` and `_`.
    pub run_id: String,
    /// RFC 3339 UTC (`YYYY-MM-DDThh:mm:ssZ`); also the candidate's
    /// `generated_at`.
    pub started_at: String,
    pub dry_run: bool,
}

#[derive(Debug)]
pub struct RunReport {
    pub record: RunRecord,
    /// Where the recorder put the record.
    pub location: String,
}

/// A run that did not return a report. `record` is present when the failure
/// happened after the run's steps, so a caller can still keep what the run
/// took in and spent (the comparison's paid row, issue #27).
#[derive(Debug)]
pub struct RunFailure {
    /// The run's record, when the failure came after the steps ran.
    pub record: Option<Box<RunRecord>>,
    error: anyhow::Error,
}

impl RunFailure {
    fn before_record(error: anyhow::Error) -> Self {
        Self {
            record: None,
            error,
        }
    }

    fn after_record(error: anyhow::Error, record: RunRecord) -> Self {
        Self {
            record: Some(Box::new(record)),
            error,
        }
    }
}

impl std::fmt::Display for RunFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#}", self.error)
    }
}

impl std::error::Error for RunFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.error.chain().nth(1)
    }
}

struct Run<'a> {
    cfg: &'a Config,
    svc: &'a Services<'a>,
    rec: RunRecord,
    files: Vec<RecordFile>,
    guard: SpendGuard,
    /// Ids to consume once the record is written.
    consume: Vec<String>,
}

/// Run once. An `Err` means the record itself could not be written (or the
/// store could not mark what the run consumed); every other failure is an
/// outcome in the record. A [`RunFailure`] carries the record when the steps
/// ran, so a caller can keep the paid call's row even when the record write
/// failed.
pub fn run_once(
    cfg: &Config,
    svc: &Services<'_>,
    settings: &RunSettings,
) -> Result<RunReport, RunFailure> {
    // The record destination first, beside the gate's inputs: a run whose
    // record cannot be written must not spend (issue #26). A failure here is
    // an error, not an outcome, because no record can hold it.
    svc.recorder
        .preflight(&settings.run_id)
        .map_err(|e| RunFailure::before_record(e.context("the run record cannot be written")))?;
    let mut run = Run {
        cfg,
        svc,
        rec: RunRecord {
            record_format: RECORD_FORMAT,
            run_id: settings.run_id.clone(),
            started_at: settings.started_at.clone(),
            dry_run: settings.dry_run,
            config: RecordedConfig {
                location: cfg.location.clone(),
                distiller_model: cfg.distiller_model.clone(),
                triage_model: cfg.triage_model.clone(),
                triage: svc.triage.name().to_string(),
                remote_config: cfg.remote_config.clone(),
                max_usd_per_run: cfg.max_usd_per_run,
                max_output_tokens: cfg.max_output_tokens,
                max_submissions_per_run: cfg.max_submissions_per_run,
            },
            published_before: None,
            candidate_version: None,
            inputs: Inputs::default(),
            triage: None,
            calls: Vec::new(),
            merge: None,
            blocked: Vec::new(),
            spend: SpendGuard::new(cfg.max_usd_per_run),
            gate: None,
            outcome: Outcome::NothingNew {
                reason: String::new(),
            },
            consumed: Vec::new(),
        },
        files: Vec::new(),
        guard: SpendGuard::new(cfg.max_usd_per_run),
        consume: Vec::new(),
    };
    let outcome = run.steps(&settings.started_at);
    run.rec.outcome = outcome;
    run.finish()
}

fn failed(stage: &str, e: impl std::fmt::Display) -> Outcome {
    Outcome::Failed {
        stage: stage.to_string(),
        reason: e.to_string(),
    }
}

impl Run<'_> {
    fn steps(&mut self, generated_at: &str) -> Outcome {
        let cfg = self.cfg;
        // Gate inputs first: a run that cannot gate must not spend.
        let cases = match load_cases(&cfg.testset) {
            Ok(c) => c,
            Err(e) => return failed("gate inputs", e),
        };
        let allowlist = match load_allowlist(&cfg.allowlist) {
            Ok(a) => a,
            Err(e) => return failed("gate inputs", e),
        };
        let required = match required_ids(&cfg.prompts) {
            Ok(r) => r,
            Err(e) => return failed("gate inputs", format!("{e:#}")),
        };
        // The user's removal records: read before anything is spent, so a
        // record that does not parse stops the run here.
        let removals = match load_removals(&cfg.removals) {
            Ok(r) => r,
            Err(e) => return failed("gate inputs", format!("{e:#}")),
        };
        let removed_ids = removed_id_list(&removals);

        let published = match self.svc.publisher.current() {
            Ok(p) => p,
            Err(e) => return failed("published version", format!("{e:#}")),
        };
        let (published_defs, published_json) = match &published {
            Some(p) => {
                let defs = match Definitions::from_json(&p.text) {
                    Ok(d) => d,
                    Err(e) => {
                        return failed(
                            "published version",
                            format!("the published version {} does not load: {e}", p.version),
                        );
                    }
                };
                let json: Value = match serde_json::from_str(&p.text) {
                    Ok(v) => v,
                    Err(e) => return failed("published version", e),
                };
                self.rec.published_before = Some(p.version);
                (Some(defs), Some(json))
            }
            // The brain writes vN+1 over a published version; it does not
            // write version 1 from nothing (T6.6). Both of T6.5's paid runs
            // did exactly that against an empty parameter pair: the request
            // carried no previous definitions, so the model was asked for the
            // lab's whole 36-to-42-family task while the submissions section
            // spoke of previous families that were not there, and the gate
            // refused both answers. Stop before anything is read or spent;
            // the submissions stay pending.
            None => {
                return failed(
                    "published version",
                    "nothing is published at the configured parameters: the brain extends a \
                     published version and does not write version 1 from nothing (publish the \
                     repository's definitions there first)",
                );
            }
        };
        // Above every number the publisher knows of, not only the current
        // one: after a rollback the previous slot still holds the number the
        // new pack must not reuse (issue #25).
        let highest = match self.svc.publisher.highest_known() {
            Ok(v) => v,
            Err(e) => return failed("published version", format!("{e:#}")),
        };
        let version = highest.map_or(1, |v| v.saturating_add(1));

        // Submissions: the oldest up to the cap, each checked against the
        // contract and redacted again.
        let pending = match self.svc.store.pending() {
            Ok(p) => p,
            Err(e) => return failed("submissions", format!("{e:#}")),
        };
        self.rec.inputs.pending = pending.len();
        let take = pending.len().min(cfg.max_submissions_per_run);
        self.rec.inputs.deferred = pending.len() - take;
        let mut accepted = Vec::new();
        for raw in &pending[..take] {
            match accept(raw) {
                Ok(s) => accepted.push(s),
                Err(r) => {
                    // A rejected document never becomes valid: consume it.
                    self.consume.push(raw.id.clone());
                    self.rec.inputs.rejected.push(r);
                }
            }
        }
        self.rec.inputs.accepted = accepted.clone();
        if accepted.is_empty() {
            return Outcome::NothingNew {
                reason: "no accepted submission".to_string(),
            };
        }
        let accepted_ids: Vec<String> = accepted.iter().map(|s| s.id.clone()).collect();

        // Triage.
        let current_compiled = match published_defs.clone().map(Definitions::compile) {
            Some(Ok(c)) => Some(c),
            Some(Err(e)) => {
                return failed(
                    "published version",
                    format!("the published version does not compile: {e}"),
                );
            }
            None => None,
        };
        let triaged =
            match self
                .svc
                .triage
                .triage(&accepted, current_compiled.as_ref(), &mut self.guard)
            {
                Ok(t) => t,
                Err(e) => {
                    // Keep whatever the triage paid for, so the record holds
                    // the request and answer a diagnosis reads. A sent but
                    // unanswered call, or a retryable 429/503, leaves the
                    // batch pending; anything else settled it (issue #31).
                    if let Some(f) = e.downcast_ref::<TriageFailure>() {
                        for call in &f.calls {
                            self.keep_call(call);
                        }
                        if !f.retry {
                            self.consume.extend(accepted_ids);
                        }
                    }
                    return failed("triage", format!("{e:#}"));
                }
            };
        for call in &triaged.calls {
            self.keep_call(call);
        }
        let clusters = triaged.clusters.clone();
        self.rec.triage = Some(triaged);
        if clusters.is_empty() {
            self.consume.extend(accepted_ids);
            return Outcome::NothingNew {
                reason: "triage found no new cluster".to_string(),
            };
        }

        // Distil.
        self.rec.candidate_version = Some(version);
        let d = self.svc.distiller.distil(
            &DistilRequest {
                version,
                current: published_json.as_ref(),
                clusters: &clusters,
                submissions: &accepted,
            },
            &mut self.guard,
        );
        let sent = d.call.as_ref().is_some_and(|c| c.sent);
        if let Some(call) = &d.call {
            self.keep_call(call);
        }
        let families = match d.result {
            Ok(f) => f,
            Err(DistilFailure::OverBudget(why)) => return Outcome::OverBudget { reason: why },
            Err(DistilFailure::Render(why)) => {
                // A deterministic failure: the same batch renders the same
                // way, so a retry would fail identically and repeat the run
                // for ever. The batch is settled here, and the record says
                // why. Nothing was sent and nothing was charged for it.
                self.consume.extend(accepted_ids);
                return failed("distil render", why);
            }
            Err(DistilFailure::Call(why)) => {
                // A request that left and was answered with a non-retryable
                // status may be billed, so it is not resent. With no answer
                // at all, or a retryable 429/503, the same batch may succeed
                // on the next run and stays pending (issue #32).
                if sent && !clarity_lab::distill::retryable_call_failure(&why) {
                    self.consume.extend(accepted_ids);
                }
                return failed("distil call", why);
            }
            Err(DistilFailure::Answer(why)) => {
                // Answered and billed: do not pay for the same batch again.
                self.consume.extend(accepted_ids);
                return failed("distil answer", why);
            }
        };

        // Merge the answer over the published version, so an answer that
        // holds only the families it adds or changes means the same as the
        // whole set; the gate then judges the whole merged set (merge.rs).
        // A family the user removed never reaches the merge or the gate:
        // the answer's are dropped first, and so is anything the merge would
        // carry back from the published version (removed.rs).
        let (families, mut blocked) = block(families, &removals, "answer");
        let (families, merge) = merge_over_published(published_json.as_ref(), families);
        let (families, carried_back) = block(families, &removals, "published");
        // The gate excuses only an id its removal record names exactly. A
        // published variant is dropped by the block above (issue #29) and was
        // never named there, so name every id this block removed from the
        // published version too: those are exactly the ids the user's records
        // took out.
        let mut excused = removed_ids.clone();
        excused.extend(carried_back.iter().map(|b| b.id.clone()));
        blocked.extend(carried_back);
        self.rec.merge = Some(merge);
        self.rec.blocked = blocked;

        // Wrap and gate.
        let gate = match wrap(version, self.svc.distiller.model(), generated_at, families) {
            Ok(text) => (
                gate_candidate(
                    &text,
                    published_defs.as_ref(),
                    &required,
                    &excused,
                    &allowlist,
                    &cases,
                ),
                Some(text),
            ),
            Err(why) => (not_gated(why), None),
        };
        let (mut result, text) = gate;
        // The brain's one check beyond the lab's gate: a family the answer
        // added or changed must settle FAKE at least one submission this run
        // distilled (candidate.rs). It only ever adds a failure.
        if let (true, Some(t)) = (result.passed, &text) {
            let distilled: Vec<&str> = clusters
                .iter()
                .flat_map(|c| &c.submission_ids)
                .filter_map(|id| accepted.iter().find(|s| &s.id == id))
                .map(|s| s.text.as_str())
                .collect();
            if let Some(why) = relevance_failure(t, published_json.as_ref(), &distilled) {
                result.passed = false;
                result.failures.push(why);
            }
        }
        let gate_json = serde_json::to_value(&result).unwrap_or(Value::Null);
        self.add_json(GATE_FILE, &gate_json);
        self.rec.gate = Some(gate_json);
        let text = match (result.passed, text) {
            (true, Some(t)) => t,
            _ => {
                // Answered and billed: the batch is not sent again.
                self.consume.extend(accepted_ids);
                return Outcome::GateFailed {
                    version,
                    failures: result.failures,
                };
            }
        };

        // Publish. A failure keeps the gated candidate, byte for byte, so a
        // version that passed the gate is never lost, and leaves the accepted
        // batch pending so the next run retries it. The retry reads the batch
        // and calls the distiller again, at the model call's cost; the kept
        // bytes are evidence, and what a manual recovery would publish.
        match self
            .svc
            .publisher
            .publish(published.as_ref(), version, &text)
        {
            Ok(receipt) => {
                self.consume.extend(accepted_ids);
                self.files.push(RecordFile {
                    name: format!("v{version}.json"),
                    bytes: text.into_bytes(),
                });
                Outcome::Published {
                    version: receipt.version,
                    target: receipt.target,
                }
            }
            Err(e) => {
                self.files.push(RecordFile {
                    name: format!("v{version}.json"),
                    bytes: text.into_bytes(),
                });
                failed("publish", format!("{e:#}"))
            }
        }
    }

    fn keep_call(&mut self, call: &crate::distiller::CallRecord) {
        for (name, bytes) in &call.files {
            self.files.push(RecordFile {
                name: format!("{}{name}", call.prefix),
                bytes: bytes.clone(),
            });
        }
        self.rec.calls.push(call.clone());
    }

    fn add_json(&mut self, name: &str, v: &Value) {
        let mut text = serde_json::to_string_pretty(v).unwrap_or_default();
        text.push('\n');
        self.files.push(RecordFile {
            name: name.to_string(),
            bytes: scrub(&text, &[&self.cfg.project]).into_bytes(),
        });
    }

    fn finish(mut self) -> Result<RunReport, RunFailure> {
        self.rec.spend = self.guard.clone();
        self.consume.sort();
        self.consume.dedup();
        // A caller-chosen document id can fail the contract's id check. The
        // store still gets the real id (below), but the record shows ids in
        // the same safe form `inputs.rejected` does, never the raw string.
        let mut recorded: Vec<String> = self.consume.iter().map(|id| safe_id(id)).collect();
        recorded.sort();
        recorded.dedup();
        self.rec.consumed = recorded;
        let run_json = match serde_json::to_value(&self.rec) {
            Ok(v) => v,
            Err(e) => {
                return Err(RunFailure::after_record(
                    anyhow::Error::new(e).context("cannot render run.json"),
                    self.rec,
                ));
            }
        };
        self.add_json(RUN_FILE, &run_json);
        let location = match self.svc.recorder.record(&self.rec.run_id, &self.files) {
            Ok(location) => location,
            Err(e) => {
                // A published version is live: the batch must not stay pending
                // or the next run pays for it again and publishes v(N+1) from
                // the same submissions. Consume it even without a record.
                if self.rec.outcome.published()
                    && let Err(mark) = self
                        .svc
                        .store
                        .mark_consumed(&self.consume, &self.rec.run_id)
                {
                    return Err(RunFailure::after_record(
                        mark.context(
                            "a version was published, but the batch could not be marked consumed",
                        ),
                        self.rec,
                    ));
                }
                return Err(RunFailure::after_record(
                    e.context("cannot write the run record"),
                    self.rec,
                ));
            }
        };
        if let Err(e) = self
            .svc
            .store
            .mark_consumed(&self.consume, &self.rec.run_id)
        {
            return Err(RunFailure::after_record(
                e.context(
                    "the record is written, but the submissions could not be marked consumed",
                ),
                self.rec,
            ));
        }
        Ok(RunReport {
            record: self.rec,
            location,
        })
    }
}

/// `YYYY-MM-DDThh:mm:ssZ` for a Unix time, on the lab's calendar.
pub fn rfc3339(unix_secs: u64) -> String {
    let date = clarity_lab::distill::civil_date((unix_secs / 86_400) as i64);
    let s = unix_secs % 86_400;
    format!("{date}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// A run id from a start time: `run-YYYYMMDDThhmmssZ`.
pub fn run_id(started_at: &str) -> String {
    let compact: String = started_at
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    format!("run-{compact}")
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

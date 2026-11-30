//! Triage: from the run's accepted submissions to the clusters the distiller
//! sees. Two stages:
//!
//! 1. **Deterministic, before any model call.** Every submission the
//!    compiled current definitions already settle FAKE (a medium or high
//!    family hit, the engine's `DefinitionMatch` row) is dropped with the
//!    fixed reason [`DropReason::AlreadyCaught`]; the definitions already
//!    catch it, so there is nothing to learn from it and no call is made
//!    for it.
//! 2. **One model call over what is left**, [`LabTriage`]: the redacted
//!    batch (id and text) rendered into the approved triage prompt's
//!    `{{submissions}}` placeholder, guarded by the run's [`SpendGuard`]
//!    with the lab's worst case, sent through the lab's request machinery
//!    with the configured triage model, charged what it used, and answered
//!    under a strict contract. A violation of that contract is a triage
//!    error: the run records `failed("triage")` and never repairs an
//!    answer. A failure after the request left carries its [`CallRecord`] in
//!    a [`TriageFailure`], so the run keeps the request and answer as
//!    evidence and settles a paid, unusable answer instead of sending the
//!    same batch to the same failure every run (issue #31).
//!
//! [`PassThroughTriage`] stays as the test stub that holds the triage stage
//! still while other stages are pinned.

use std::collections::HashSet;

use anyhow::{Result, bail};
use clarity_core::definitions::Severity;
use clarity_core::{Compiled, normalize};
use clarity_lab::auth::TokenSource;
use clarity_lab::cost::{Prices, estimate_with, prices_for};
use clarity_lab::distill::{CallOptions, call_in_memory};
use clarity_lab::http::Http;
use clarity_lab::request::{self, extract_output};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::distiller::{CallRecord, SUBMISSIONS_PLACEHOLDER};
use crate::spend::SpendGuard;
use crate::submission::Submission;

/// The run record's label for the triage call.
pub const LABEL: &str = "triage";
/// The prefix of the triage call's files in the record, so they sit beside
/// the distil call's own files.
pub const PREFIX: &str = "triage.";

/// A group of submissions the distiller treats as one candidate scam.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cluster {
    pub id: String,
    pub submission_ids: Vec<String>,
}

/// Why triage set a submission aside. A fixed set, so the record never
/// carries a free-form reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DropReason {
    /// The current definitions already settle it FAKE: no model call was
    /// made for it.
    AlreadyCaught,
    /// The triage model found no scam in it.
    NoScam,
}

/// A submission triage set aside, with one of the fixed reasons.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dropped {
    pub id: String,
    pub reason: DropReason,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TriageOutcome {
    pub clusters: Vec<Cluster>,
    pub dropped: Vec<Dropped>,
    /// Model calls triage made, for the run record.
    #[serde(skip)]
    pub calls: Vec<crate::distiller::CallRecord>,
}

/// A triage that failed, with the call it made (if any) and whether the same
/// batch may be sent again (issue #31). The run keeps `calls` in its record
/// either way, so a diagnosis reads the request and the answer instead of
/// paying for them again; `retry` is true only when nothing was sent or the
/// service refused with a retryable status (429, 503) or did not answer.
#[derive(Debug)]
pub struct TriageFailure {
    pub why: String,
    pub calls: Vec<CallRecord>,
    pub retry: bool,
}

impl std::fmt::Display for TriageFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for TriageFailure {}

pub trait Triage {
    /// What the record calls this triage.
    fn name(&self) -> &str;

    /// `current` is the published version, compiled. A triage that calls a
    /// model checks `guard` before each call and charges it after.
    fn triage(
        &self,
        submissions: &[Submission],
        current: Option<&Compiled>,
        guard: &mut SpendGuard,
    ) -> Result<TriageOutcome>;
}

/// The test stub: every accepted submission goes into one cluster and no
/// model call is made. `brain/tests/{run,cloud}.rs` hold the triage stage
/// still with it while they pin the other stages; the run's own triage is
/// [`LabTriage`].
pub struct PassThroughTriage;

impl Triage for PassThroughTriage {
    fn name(&self) -> &str {
        "pass-through"
    }

    fn triage(
        &self,
        submissions: &[Submission],
        _current: Option<&Compiled>,
        _guard: &mut SpendGuard,
    ) -> Result<TriageOutcome> {
        let clusters = if submissions.is_empty() {
            Vec::new()
        } else {
            vec![Cluster {
                id: "all".to_string(),
                submission_ids: submissions.iter().map(|s| s.id.clone()).collect(),
            }]
        };
        Ok(TriageOutcome {
            clusters,
            dropped: Vec::new(),
            calls: Vec::new(),
        })
    }
}

/// The triage on the lab's request path, over the approved prompt
/// (`lab/prompts/triage.md`, the fifth approved file).
pub struct LabTriage<'a> {
    http: &'a dyn Http,
    tokens: &'a dyn TokenSource,
    project: String,
    location: String,
    model: String,
    prices: Prices,
    prompt: String,
    max_output_tokens: u32,
}

impl<'a> LabTriage<'a> {
    /// The configured triage model and location are used as given. A model
    /// with no entry in the lab's price table is refused here, before any
    /// run: the cost guard cannot bound a call it has no price for. So is a
    /// configuration whose fixed prompt files are not the approved ones
    /// ([`Config::approved_prompts`]): no triage exists to call, in a live
    /// run or a dry run. The call is built from the very prompt text that
    /// was hashed; no prompt file is read again.
    pub fn new(cfg: &Config, http: &'a dyn Http, tokens: &'a dyn TokenSource) -> Result<Self> {
        let prices = prices_for(&cfg.triage_model)?;
        let approved = cfg.approved_prompts()?;
        let prompt = approved.triage;
        if !prompt.contains(SUBMISSIONS_PLACEHOLDER) {
            bail!("the triage prompt has no {SUBMISSIONS_PLACEHOLDER} placeholder");
        }
        Ok(LabTriage {
            http,
            tokens,
            project: cfg.project.clone(),
            location: cfg.location.clone(),
            model: cfg.triage_model.clone(),
            prices,
            prompt,
            max_output_tokens: cfg.max_output_tokens,
        })
    }
}

/// Whether the compiled current definitions settle `text` FAKE on their own:
/// a medium or high family hit, exactly the engine's `DefinitionMatch` row.
/// A low hit only raises the floor to ASK and asks the model, so it is not
/// "caught"; risk signals route to a model and are not a family's doing.
/// Submissions carry no sender, so none is scanned.
pub fn caught_by(current: &Compiled, text: &str) -> bool {
    current
        .scan(&normalize(text), None)
        .iter()
        .any(|h| h.severity != Severity::Low)
}

/// The batch the model sees: each submission's id and its redacted text,
/// the text as a JSON string so nothing in it can pass for prompt
/// structure.
fn render_batch(batch: &[Submission]) -> Result<String> {
    let mut out = String::new();
    for s in batch {
        out.push_str(&format!(
            "- {} · {}\n",
            s.id,
            serde_json::to_string(&s.text)?
        ));
    }
    Ok(out.trim_end().to_string())
}

/// The exact body of the triage call: the approved prompt with the batch
/// rendered into its placeholder, as one user turn, with the configured
/// output cap and JSON mode set. Thinking is pinned to the lab's `LOW`
/// (hydrogen's lowest level, `tune.rs`), so the guard's worst case — which
/// assumes the whole cap — covers it.
fn render_body(prompt: &str, batch: &[Submission], max_output_tokens: u32) -> Result<Vec<u8>> {
    let user = prompt.replace(SUBMISSIONS_PLACEHOLDER, &render_batch(batch)?);
    let body = serde_json::json!({
        "contents": [{"role": "user", "parts": [{"text": user}]}],
        "generationConfig": {
            "maxOutputTokens": max_output_tokens,
            "responseMimeType": "application/json",
            "thinkingConfig": {"thinkingLevel": request::THINKING_LEVEL},
        },
    });
    Ok(serde_json::to_vec_pretty(&body)?)
}

/// The triage answer, exactly the shape the approved prompt fixes —
/// `{"clusters": [{"id": "c1", "submission_ids": [...]}], "dropped":
/// [...]}` — with every other key refused.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    clusters: Vec<AnswerCluster>,
    dropped: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswerCluster {
    id: String,
    submission_ids: Vec<String>,
}

/// Parse the answer strictly. `known` are the ids the call was given: every
/// id the answer names must be one of them, each exactly once across the
/// clusters and `dropped`, and every one of them must be named. The cluster
/// ids are `c1` first with no gaps, and a cluster holds at least one
/// submission. No id is echoed back in an error: the answer itself is kept
/// in the record (`triage.response.sse`), scrubbed, so a diagnosis reads it
/// there.
fn parse_answer(text: &str, known: &[String]) -> Result<(Vec<Cluster>, Vec<String>)> {
    // Never interpolate serde's message: a type mismatch quotes the offending
    // value, which here is text the model wrote (issue #34). The category and
    // position say where it failed without repeating it; the answer itself is
    // kept in the record.
    let answer: Answer = serde_json::from_str(text).map_err(|e| {
        anyhow::anyhow!(
            "the triage answer is not the JSON the prompt fixes ({:?} at line {}, column {})",
            e.classify(),
            e.line(),
            e.column()
        )
    })?;
    let known: HashSet<&str> = known.iter().map(String::as_str).collect();
    let mut named: HashSet<&str> = HashSet::new();
    let mut clusters = Vec::with_capacity(answer.clusters.len());
    for (i, c) in answer.clusters.iter().enumerate() {
        let want = format!("c{}", i + 1);
        if c.id != want {
            bail!(
                "cluster {} of the triage answer is not id {want}: c1 comes first, no gaps",
                i + 1
            );
        }
        if c.submission_ids.is_empty() {
            bail!("cluster {} of the triage answer holds no submission", c.id);
        }
        for id in &c.submission_ids {
            if !known.contains(id.as_str()) {
                bail!("the triage answer names an id that is not one of its inputs");
            }
            if !named.insert(id.as_str()) {
                bail!("the triage answer names a submission more than once");
            }
        }
        clusters.push(Cluster {
            id: c.id.clone(),
            submission_ids: c.submission_ids.clone(),
        });
    }
    for id in &answer.dropped {
        if !known.contains(id.as_str()) {
            bail!("the triage answer drops an id that is not one of its inputs");
        }
        if !named.insert(id.as_str()) {
            bail!("the triage answer names a submission more than once");
        }
    }
    if named.len() != known.len() {
        bail!("the triage answer does not name every submission it was given");
    }
    Ok((clusters, answer.dropped))
}

impl Triage for LabTriage<'_> {
    fn name(&self) -> &str {
        "model"
    }

    fn triage(
        &self,
        submissions: &[Submission],
        current: Option<&Compiled>,
        guard: &mut SpendGuard,
    ) -> Result<TriageOutcome> {
        // Stage one, deterministic: what the current definitions already
        // catch never reaches the model.
        let mut dropped = Vec::new();
        let mut batch: Vec<Submission> = Vec::new();
        for s in submissions {
            if current.is_some_and(|c| caught_by(c, &s.text)) {
                dropped.push(Dropped {
                    id: s.id.clone(),
                    reason: DropReason::AlreadyCaught,
                });
            } else {
                batch.push(s.clone());
            }
        }
        if batch.is_empty() {
            // Nothing new to ask about: no call, nothing charged.
            return Ok(TriageOutcome {
                clusters: Vec::new(),
                dropped,
                calls: Vec::new(),
            });
        }

        // Stage two: one call over what is left.
        let body = render_body(&self.prompt, &batch, self.max_output_tokens)?;
        let est = estimate_with(&self.prices, body.len(), self.max_output_tokens);
        let mut call = CallRecord {
            label: LABEL.to_string(),
            prefix: PREFIX.to_string(),
            model: self.model.clone(),
            sent: false,
            request_sha256: Some(request::sha256_hex(&body)),
            estimate: est,
            usage: None,
            charged_usd: 0.0,
            files: Vec::new(),
        };
        // A guard stop is the run's failure at the triage stage, never an
        // over-budget outcome: nothing was sent, and the batch stays
        // pending for a later run.
        if let Err(why) = guard.check(&est) {
            return Err(TriageFailure {
                why,
                calls: Vec::new(),
                retry: true,
            }
            .into());
        }
        let made = call_in_memory(
            &CallOptions {
                body: &body,
                project: &self.project,
                location: &self.location,
                model: &self.model,
                max_usd: guard.remaining_usd(),
            },
            self.http,
            self.tokens,
        );
        call.sent = made.sent();
        call.files = made.files;
        let outcome = match made.result {
            Ok(o) => o,
            Err(e) => {
                // The request may have left: the guard keeps its charge. The
                // call is kept so the run records what it paid for, and the
                // batch is sent again only when the failure says that could
                // succeed (nothing was sent, no answer, or a retryable 429 or
                // 503).
                if call.sent {
                    guard.charge_worst_case(&est);
                    // The kept call reports the same charge the guard took,
                    // as the distiller's does: run.json's spend and its call
                    // must not disagree.
                    call.charged_usd = est.worst_case_usd;
                }
                let why = format!("{e:#}");
                let retry = !call.sent || clarity_lab::distill::retryable_call_failure(&why);
                return Err(TriageFailure {
                    why,
                    calls: vec![call],
                    retry,
                }
                .into());
            }
        };
        // A real answer always counts its prompt tokens; none reported means
        // the call cannot be priced, so a sent call is charged its worst
        // case (the distiller's rule).
        if outcome.usage.prompt_tokens > 0 {
            guard.charge(&outcome.usage);
            call.charged_usd = outcome.usage.cost_usd_list;
            call.usage = Some(outcome.usage);
        } else {
            guard.charge_worst_case(&est);
            call.charged_usd = est.worst_case_usd;
        }
        call.request_sha256 = Some(outcome.request_sha256);

        // Answered and billed: an unusable or contract-violating answer is
        // kept as evidence and settles the batch, as the distiller's own
        // unusable answer does. A retry would send the same batch and fail
        // the same way.
        let text = match extract_output(&outcome.response) {
            Ok(text) => text,
            Err(e) => {
                return Err(TriageFailure {
                    why: format!("the triage answer is unusable: {e:#}"),
                    calls: vec![call],
                    retry: false,
                }
                .into());
            }
        };
        let ids: Vec<String> = batch.iter().map(|s| s.id.clone()).collect();
        let (clusters, no_scam) = match parse_answer(&text, &ids) {
            Ok(answer) => answer,
            Err(e) => {
                return Err(TriageFailure {
                    why: format!("{e:#}"),
                    calls: vec![call],
                    retry: false,
                }
                .into());
            }
        };
        for id in no_scam {
            dropped.push(Dropped {
                id,
                reason: DropReason::NoScam,
            });
        }
        Ok(TriageOutcome {
            clusters,
            dropped,
            calls: vec![call],
        })
    }
}

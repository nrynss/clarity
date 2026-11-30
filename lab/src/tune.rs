//! `tune`: the verdict prompt (T3.1) over the English test set on the app's
//! cloud model, scored after `finalize` against the labels (T3.2; T3.2a
//! re-tuned it on the current model).
//!
//! For every English case the engine assesses the message as the phone does.
//! Settled cases keep their engine verdict (`finalize(None)`); only the cases
//! the engine routes to the model (`Stage::NeedsModel`) are sent, each as the
//! single user turn T3.1's [`prompt::assemble`] builds on the cloud path
//! (redacted), with [`model_verdict::JSON_SCHEMA`] as `responseJsonSchema`.
//! The answer text goes through [`model_verdict::finalize`], so the safety
//! invariant always decides last.
//!
//! The model is the one the app's Firebase AI Logic cloud path calls
//! ([`MODEL`]; why, in `dev-diary/research/tuning.md`), reached through
//! Vertex AI with ADC like the rest of the lab. Never Carbon.
//!
//! Slices: `en-NNN` is the tuning slice and `en-h-NNN` the held-out slice,
//! scored once at the end; Hindi and Malayalam cases are P9's and are left
//! out. A run of the tuning slice never sends, scores or records a held-out
//! case.
//!
//! Spend: every run passes a `--max-usd` guard on its worst case (each body at
//! the lab's two-bytes-a-token floor plus the full output cap, at list price)
//! before a token is fetched, and stops sending once the actual spend of all
//! runs under `lab/runs/tune/` plus the next attempt's worst case would pass
//! the task budget. Every posted attempt is charged: its reported usage where
//! an answer came back, its worst case where the outcome is unknown (a lost
//! response, a retryable error, an unreadable answer), so a retry can never
//! make the recorded spend lower than what may have been billed.
//!
//! Layout under `--root`:
//!
//! ```text
//! lab/runs/tune/<run-id>/spend.jsonl      one line per posted attempt: case,
//!                                         attempt number, charged cost
//! lab/runs/tune/<run-id>/run.json         prompt hash, model, generation config,
//!                                         usage, cost, confusion matrices
//! lab/runs/tune/<run-id>/cases.jsonl      per case: id, request hash, raw answer,
//!                                         finalized verdict (no message text)
//! lab/runs/tune/<run-id>/instruction.txt  the instruction text that was hashed
//! ```
//!
//! The run directory and its ledger exist before the first call, so a run that
//! is interrupted leaves what it spent on disk and its id can never be sent
//! again. Each ledger line is flushed and synced to the device before the next
//! call, so it survives a power loss as well as a stopped process. `run.json`
//! is replaced through a temporary file and a rename; `prior_spend` uses a
//! finished summary and otherwise, or when the summary is torn, sums the
//! ledger.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clarity_core::definitions::{Compiled, Definitions};
use clarity_core::engine::{Assessment, Reason, Stage};
use clarity_core::model_verdict::{self, JSON_SCHEMA, Rejection};
use clarity_core::prompt::{self, InferencePath, budget};
use clarity_core::testset::{Case, load_allowlist, load_cases};
use clarity_core::{Allowlist, Lang, Message, Verdict, assess};
use serde::Serialize;
use serde_json::{Value, json};

use crate::auth::TokenSource;
use crate::http::{Http, HttpRequest};
use crate::request::{is_path_segment, sha256_hex};
use crate::secret::scrub_remote;

/// The cloud model of the app's Firebase AI Logic hybrid path (Gemini
/// Developer API provider, `PREFER_*` modes), called here through Vertex AI.
/// T5.3 must name the same id. Why this one: `dev-diary/research/tuning.md`
/// (the user chose it over flash-lite; T3.2a re-tuned on it).
pub const MODEL: &str = "gemini-4-hydrogen";
/// The Gemini Developer API serves models globally only, so the lab calls
/// Vertex's global endpoint too (the same model on the same footprint).
pub const LOCATION: &str = "global";
pub const HOST: &str = "aiplatform.googleapis.com";
/// The output cap: the cloud path's output reserve, the `maxOutputTokens`
/// the app sets on the cloud path. The cloud model thinks against this cap
/// (`budget::CLOUD_OUTPUT_RESERVE` holds the measurement); Nano's on-device
/// reserve stays `budget::OUTPUT_TOKENS`.
pub const MAX_OUTPUT_TOKENS: u32 = budget::CLOUD_OUTPUT_RESERVE as u32;
/// `LOW` is this model's lowest thinking level and is sent explicitly so the
/// app (T5.3) can set the same. It has no `MINIMAL` level: `MINIMAL` returns
/// HTTP 400, and [`check_thinking_level`] refuses it before anything is sent.
pub const THINKING_LEVEL: &str = "LOW";

/// List price per 1M tokens, Vertex AI Standard PayGo, Gemini 4 Hydrogen,
/// region Global (<https://cloud.google.com/vertex-ai/generative-ai/pricing>).
/// Recorded with the source in `dev-diary/research/tuning.md`.
pub const INPUT_USD_PER_MTOK: f64 = 1.50;
/// Output, thinking included ("Text output (response and reasoning)").
pub const OUTPUT_USD_PER_MTOK: f64 = 7.50;
/// The lab's floor: at least two bytes of body per input token.
pub const BYTES_PER_INPUT_TOKEN_FLOOR: usize = 2;
/// T3.2a's total budget of actual spend at list (user decision), enforced by
/// the cumulative stop: the spend recorded under `lab/runs/tune/` (earlier
/// tasks' runs included) plus the next call's worst case must not pass it.
pub const TASK_BUDGET_USD: f64 = 5.00;

/// The marker where T3.1's instruction ends and the definitions begin.
const FAMILIES_MARK: &str = "Known scam families";
const CLOSE_MARK: &str = "</message>\n\n";

pub fn tune_dir(root: &Path) -> PathBuf {
    root.join("lab").join("runs").join("tune")
}

pub fn endpoint(project: &str) -> String {
    format!(
        "https://{HOST}/v1/projects/{project}/locations/{LOCATION}/publishers/google/models/{MODEL}:generateContent"
    )
}

/// `generationConfig` of a tune request at the default thinking level.
pub fn generation_config() -> Value {
    generation_config_with(THINKING_LEVEL)
}

/// `generationConfig` at a given thinking level (`MINIMAL`, `LOW`, `MEDIUM`
/// or `HIGH` for this model).
pub fn generation_config_with(thinking_level: &str) -> Value {
    let schema: Value = serde_json::from_str(JSON_SCHEMA).expect("JSON_SCHEMA is JSON");
    json!({
        "maxOutputTokens": MAX_OUTPUT_TOKENS,
        "responseMimeType": "application/json",
        "responseJsonSchema": schema,
        "thinkingConfig": {"thinkingLevel": thinking_level},
    })
}

/// `MINIMAL` is not a level of this model: the API returns HTTP 400 for it.
/// Refused before a token is fetched or a byte is written.
pub fn check_thinking_level(thinking_level: &str) -> Result<()> {
    if thinking_level.eq_ignore_ascii_case("MINIMAL") {
        bail!("{MODEL} has no MINIMAL thinking level (the API answers HTTP 400); use LOW");
    }
    Ok(())
}

/// The request body for one assembled prompt: one user turn, nothing else.
pub fn render_body(prompt_text: &str) -> Vec<u8> {
    render_body_with(prompt_text, THINKING_LEVEL)
}

pub fn render_body_with(prompt_text: &str, thinking_level: &str) -> Vec<u8> {
    let body = json!({
        "contents": [{"role": "user", "parts": [{"text": prompt_text}]}],
        "generationConfig": generation_config_with(thinking_level),
    });
    serde_json::to_vec(&body).expect("a JSON value serializes")
}

/// T3.1's fixed instruction text inside an assembled prompt: everything
/// before the definitions, and the closing line after the message.
pub fn instruction_text(prompt_text: &str) -> Result<String> {
    let (head, _) = prompt_text
        .split_once(FAMILIES_MARK)
        .context("the prompt has no definitions block")?;
    let (_, tail) = prompt_text
        .rsplit_once(CLOSE_MARK)
        .context("the prompt has no closing line")?;
    Ok(format!("{head}{tail}"))
}

/// sha256 of the instruction text, the model id and the generation config.
pub fn prompt_hash(instruction: &str) -> String {
    prompt_hash_with(instruction, THINKING_LEVEL)
}

pub fn prompt_hash_with(instruction: &str, thinking_level: &str) -> String {
    let config =
        serde_json::to_string(&generation_config_with(thinking_level)).expect("serializes");
    sha256_hex(format!("{instruction}\n{MODEL}\n{config}").as_bytes())
}

/// Worst case of one call, at list price.
pub fn worst_case_usd(body_len: usize) -> f64 {
    let input = body_len.div_ceil(BYTES_PER_INPUT_TOKEN_FLOOR) as f64;
    (input * INPUT_USD_PER_MTOK + f64::from(MAX_OUTPUT_TOKENS) * OUTPUT_USD_PER_MTOK) / 1e6
}

/// Which cases a run covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Slice {
    /// `en-NNN` only: the tuning slice.
    Tune,
    /// `en-h-NNN` only: scored once, with the final prompt.
    HeldOut,
    /// Both.
    All,
}

impl std::str::FromStr for Slice {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "tune" => Ok(Slice::Tune),
            "held-out" => Ok(Slice::HeldOut),
            "all" => Ok(Slice::All),
            _ => Err(format!("unknown slice {s:?}: tune, held-out or all")),
        }
    }
}

/// The part of the English set a case id belongs to; `None` for anything
/// else (Hindi and Malayalam are P9's).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Part {
    Tune,
    HeldOut,
}

pub fn part_of(case: &Case) -> Option<Part> {
    if case.lang != Lang::En {
        return None;
    }
    if case.id.starts_with("en-h-") {
        Some(Part::HeldOut)
    } else if case.id.starts_with("en-") {
        Some(Part::Tune)
    } else {
        None
    }
}

fn in_slice(part: Part, slice: Slice) -> bool {
    matches!(
        (slice, part),
        (Slice::All, _) | (Slice::Tune, Part::Tune) | (Slice::HeldOut, Part::HeldOut)
    )
}

/// One case of a run, before anything is sent.
pub struct Planned {
    pub case: Case,
    pub part: Part,
    pub assessment: Assessment,
    /// The request body, for a case the engine routes to the model.
    pub body: Option<Vec<u8>>,
    pub prompt_lang: Lang,
}

/// Assess every case of the slice and build the bodies of those that go to
/// the model. Also returns the instruction text (identical across cases).
pub fn plan(
    defs: &Compiled,
    allow: &Allowlist,
    cases: &[Case],
    slice: Slice,
    thinking_level: &str,
) -> Result<(Vec<Planned>, Option<String>)> {
    let mut out = Vec::new();
    let mut instruction: Option<String> = None;
    for c in cases {
        let Some(part) = part_of(c) else { continue };
        if !in_slice(part, slice) {
            continue;
        }
        let a = assess(
            Some(defs),
            allow,
            Message {
                text: &c.text,
                sender: c.sender.as_deref(),
            },
        );
        let (body, lang) = if a.stage == Stage::NeedsModel {
            let p = prompt::assemble(Some(defs), &a, &c.text, InferencePath::Cloud)
                .map_err(|e| anyhow::anyhow!("{}: {e}", c.id))?;
            let ins = instruction_text(&p.text)?;
            match &instruction {
                Some(i) if *i != ins => bail!("{}: the instruction text differs", c.id),
                Some(_) => {}
                None => instruction = Some(ins),
            }
            (Some(render_body_with(&p.text, thinking_level)), p.lang)
        } else {
            (None, prompt::PROMPT_LANG)
        };
        out.push(Planned {
            case: c.clone(),
            part,
            assessment: a,
            body,
            prompt_lang: lang,
        });
    }
    Ok((out, instruction))
}

// --- scoring -----------------------------------------------------------------

const ORDER: [Verdict; 3] = [Verdict::Real, Verdict::Ask, Verdict::Fake];

fn idx(v: Verdict) -> usize {
    match v {
        Verdict::Real => 0,
        Verdict::Ask => 1,
        Verdict::Fake => 2,
    }
}

fn name(v: Verdict) -> &'static str {
    match v {
        Verdict::Real => "REAL",
        Verdict::Ask => "ASK",
        Verdict::Fake => "FAKE",
    }
}

/// Rows are labels, columns final verdicts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Matrix(pub [[usize; 3]; 3]);

impl Matrix {
    pub fn add(&mut self, label: Verdict, got: Verdict) {
        self.0[idx(label)][idx(got)] += 1;
    }
    pub fn get(&self, label: Verdict, got: Verdict) -> usize {
        self.0[idx(label)][idx(got)]
    }
    pub fn total(&self) -> usize {
        self.0.iter().flatten().sum()
    }
    pub fn label_total(&self, label: Verdict) -> usize {
        self.0[idx(label)].iter().sum()
    }
    /// FAKE cases finalized FAKE, over all FAKE cases.
    pub fn fake_recall(&self) -> f64 {
        let n = self.label_total(Verdict::Fake);
        if n == 0 {
            0.0
        } else {
            self.get(Verdict::Fake, Verdict::Fake) as f64 / n as f64
        }
    }
    /// The table as markdown, labels down, verdicts across.
    pub fn markdown(&self) -> String {
        let mut s = String::from("| label \\ final | REAL | ASK | FAKE |\n|---|---|---|---|\n");
        for l in ORDER {
            s.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                name(l),
                self.get(l, Verdict::Real),
                self.get(l, Verdict::Ask),
                self.get(l, Verdict::Fake)
            ));
        }
        s
    }
}

impl Serialize for Matrix {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
        for l in ORDER {
            let row = m.entry(name(l)).or_default();
            for g in ORDER {
                row.insert(name(g), self.get(l, g));
            }
        }
        m.serialize(s)
    }
}

/// One slice's numbers.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SliceReport {
    pub cases: usize,
    /// Cases the engine routed to the model.
    pub needs_model: usize,
    pub sent: usize,
    /// Answers that passed `parse`.
    pub accepted: usize,
    pub rejected: BTreeMap<String, usize>,
    /// Sent but no answer text came back (error, block, budget stop).
    pub no_answer: usize,
    /// The final verdict after `finalize`, every case of the slice.
    pub confusion: Matrix,
    /// The same, cases the engine routed to the model only.
    pub confusion_model_stage: Matrix,
    /// What the engine alone gives (`finalize(None)` everywhere).
    pub confusion_engine_only: Matrix,
    /// Goal 1: REAL cases finalized FAKE.
    pub real_false_fake: Vec<String>,
    /// Goal 1: FAKE or ASK cases finalized REAL.
    pub unsafe_real: Vec<String>,
    /// Goal 2.
    pub fake_recall: f64,
    /// Goal 3: REAL cases finalized ASK.
    pub ask_on_real: Vec<String>,
}

/// What became of one case.
#[derive(Debug, Clone, Serialize)]
pub struct CaseRecord {
    pub id: String,
    pub part: Part,
    pub label: Verdict,
    pub floor: Verdict,
    pub reason: Reason,
    pub stage: Stage,
    /// sha256 of the exact request body, for a case sent to the model.
    pub request_sha256: Option<String>,
    pub sent: bool,
    /// Attempts posted for this case; a lost response still counts.
    pub attempts: u32,
    /// What those attempts are charged at list price.
    pub charged_usd: f64,
    pub status: Option<u16>,
    pub finish_reason: Option<String>,
    pub model_version: Option<String>,
    /// The model's answer text exactly as it came back (scrubbed).
    pub raw_answer: Option<String>,
    pub rejection: Option<Rejection>,
    pub model_verdict: Option<Verdict>,
    pub model_family: Option<String>,
    pub final_verdict: Verdict,
    pub engine_only: Verdict,
    pub usage: Option<CallUsage>,
    /// Why a case meant for the model was not sent or got no answer.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct CallUsage {
    pub prompt_tokens: u64,
    pub candidate_tokens: u64,
    pub thought_tokens: u64,
    pub cost_usd: f64,
}

impl CallUsage {
    pub fn from_metadata(meta: &Value) -> CallUsage {
        let n = |k: &str| meta.get(k).and_then(Value::as_u64).unwrap_or(0);
        let (p, c, t) = (
            n("promptTokenCount"),
            n("candidatesTokenCount"),
            n("thoughtsTokenCount"),
        );
        CallUsage {
            prompt_tokens: p,
            candidate_tokens: c,
            thought_tokens: t,
            cost_usd: (p as f64 * INPUT_USD_PER_MTOK + (c + t) as f64 * OUTPUT_USD_PER_MTOK) / 1e6,
        }
    }
    fn add(&mut self, o: &CallUsage) {
        self.prompt_tokens += o.prompt_tokens;
        self.candidate_tokens += o.candidate_tokens;
        self.thought_tokens += o.thought_tokens;
        self.cost_usd += o.cost_usd;
    }
}

pub fn score<'a>(records: impl IntoIterator<Item = &'a CaseRecord>) -> SliceReport {
    let mut r = SliceReport::default();
    for c in records {
        r.cases += 1;
        r.confusion.add(c.label, c.final_verdict);
        r.confusion_engine_only.add(c.label, c.engine_only);
        if c.stage == Stage::NeedsModel {
            r.needs_model += 1;
            r.confusion_model_stage.add(c.label, c.final_verdict);
        }
        if c.sent {
            r.sent += 1;
            if c.raw_answer.is_none() {
                r.no_answer += 1;
            }
        }
        if c.model_verdict.is_some() {
            r.accepted += 1;
        }
        if let Some(rej) = c.rejection {
            let k = serde_json::to_value(rej)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            *r.rejected.entry(k).or_default() += 1;
        }
        match (c.label, c.final_verdict) {
            (Verdict::Real, Verdict::Fake) => r.real_false_fake.push(c.id.clone()),
            (Verdict::Real, Verdict::Ask) => r.ask_on_real.push(c.id.clone()),
            (Verdict::Fake | Verdict::Ask, Verdict::Real) => r.unsafe_real.push(c.id.clone()),
            _ => {}
        }
    }
    r.fake_recall = r.confusion.fake_recall();
    r
}

/// The three reports of a run: every case it covers, and each part.
#[derive(Debug, Clone, Serialize)]
pub struct Reports {
    pub overall: SliceReport,
    pub tune: Option<SliceReport>,
    pub held_out: Option<SliceReport>,
}

pub fn reports(records: &[CaseRecord], slice: Slice) -> Reports {
    let part = |p: Part| score(records.iter().filter(|c| c.part == p));
    Reports {
        overall: score(records),
        tune: (slice != Slice::HeldOut).then(|| part(Part::Tune)),
        held_out: (slice != Slice::Tune).then(|| part(Part::HeldOut)),
    }
}

// --- the run -----------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TuneOptions {
    pub root: PathBuf,
    pub run_id: String,
    pub slice: Slice,
    pub definitions: PathBuf,
    pub testset: PathBuf,
    pub allowlist: PathBuf,
    /// The per-run guard on the worst case.
    pub max_usd: f64,
    /// Stop sending once prior actual spend plus the next call's worst case
    /// would pass this.
    pub budget_usd: f64,
    pub concurrency: usize,
    /// `generationConfig.thinkingConfig.thinkingLevel`; [`THINKING_LEVEL`]
    /// unless an iteration tries another.
    pub thinking_level: String,
    pub project: String,
    pub max_retries: u32,
    pub retry_base: Duration,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunSummary {
    pub run_id: String,
    pub slice: Slice,
    pub model: String,
    pub location: String,
    pub generation_config: Value,
    pub prompt_hash: String,
    pub definitions: String,
    pub cases: usize,
    pub to_send: usize,
    pub sent: usize,
    pub worst_case_usd: f64,
    pub usage: CallUsage,
    /// What this run was charged at list price: reported usage where an
    /// answer came back, the attempt's worst case where it did not.
    pub cost_usd: f64,
    /// Part of `cost_usd` charged at the worst case because an attempt
    /// reported no usage (a lost response, a retry, an unreadable answer).
    pub unaccounted_usd: f64,
    /// Actual spend of all earlier tune runs.
    pub prior_spend_usd: f64,
    pub total_spend_usd: f64,
    pub budget_usd: f64,
    pub stopped_at_budget: bool,
    pub aborted: Option<String>,
    pub reports: Reports,
}

/// The running spend of one run, durable as it goes: every settled charge is
/// appended to `spend.jsonl`, flushed and synced to the device under the
/// run's directory, so a run that stops before its summary is written (or the
/// machine loses power) still leaves what it spent on disk. `committed` is the
/// reservation ledger: the prior spend plus every attempt's worst case, with
/// finished attempts settled to what they cost.
struct Spend {
    state: Mutex<SpendState>,
    budget_usd: f64,
    prior: f64,
    ledger_path: PathBuf,
}

struct SpendState {
    committed: f64,
    ledger: std::fs::File,
}

impl Spend {
    fn open(ledger_path: PathBuf, prior: f64, budget_usd: f64) -> Result<Self> {
        let ledger = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&ledger_path)
            .with_context(|| format!("cannot open {}", ledger_path.display()))?;
        Ok(Spend {
            state: Mutex::new(SpendState {
                committed: prior,
                ledger,
            }),
            budget_usd,
            prior,
            ledger_path,
        })
    }

    /// Reserve one attempt's worst case. `false` when it would pass the
    /// budget; nothing is reserved then.
    fn try_reserve(&self, worst: f64) -> bool {
        let mut s = self.state.lock().expect("lock");
        if s.committed + worst > self.budget_usd {
            return false;
        }
        s.committed += worst;
        true
    }

    /// Replace a reservation with what the attempt is charged: its reported
    /// cost, or the reservation itself when the outcome is unknown. The line
    /// is flushed and synced to the device before the lock is released, so it
    /// survives a power loss as well as a stopped process.
    fn settle(
        &self,
        reserved: f64,
        charge: f64,
        case: &str,
        attempt: u32,
        usage_known: bool,
    ) -> Result<()> {
        let mut s = self.state.lock().expect("lock");
        s.committed += charge - reserved;
        let line = json!({
            "case": case,
            "attempt": attempt,
            "cost_usd": charge,
            "usage_known": usage_known,
        });
        writeln!(s.ledger, "{}", serde_json::to_string(&line)?)
            .with_context(|| format!("cannot append to {}", self.ledger_path.display()))?;
        s.ledger
            .flush()
            .with_context(|| format!("cannot flush {}", self.ledger_path.display()))?;
        s.ledger
            .sync_data()
            .with_context(|| format!("cannot sync {}", self.ledger_path.display()))?;
        Ok(())
    }

    /// What this run has been charged so far (its prior spend excluded).
    fn charged_usd(&self) -> f64 {
        self.state.lock().expect("lock").committed - self.prior
    }
}

/// A finished run's `cost_usd` from `run.json`, when the summary parses and
/// carries one. A torn or incomplete summary is treated as absent: the
/// ledger is the recovery record.
fn summary_cost(run: &Path) -> Option<f64> {
    let text = std::fs::read_to_string(run.join("run.json")).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    v.get("cost_usd").and_then(Value::as_f64)
}

/// The sum of a run's spend ledger. Every complete line must parse; a torn
/// final line (no trailing newline, so its append was cut off) is ignored so
/// the complete charges before it are not lost.
fn ledger_cost(ledger: &Path) -> Result<f64> {
    let text = std::fs::read_to_string(ledger)
        .with_context(|| format!("cannot read {}", ledger.display()))?;
    let ends_with_newline = text.ends_with('\n');
    let lines: Vec<&str> = text.split('\n').collect();
    let mut total = 0.0;
    for (i, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if i + 1 == lines.len() && !ends_with_newline {
            // The last append was torn. Count it only if it still parses, and
            // never let it take the complete lines before it with it.
            if let Some(cost) = serde_json::from_str::<Value>(line)
                .ok()
                .and_then(|v| v.get("cost_usd").and_then(Value::as_f64))
            {
                total += cost;
            }
            continue;
        }
        let v: Value = serde_json::from_str(line)
            .with_context(|| format!("{} line {} is not JSON", ledger.display(), i + 1))?;
        total += v
            .get("cost_usd")
            .and_then(Value::as_f64)
            .with_context(|| format!("{} line {} has no cost_usd", ledger.display(), i + 1))?;
    }
    Ok(total)
}

/// Actual spend recorded by every run under `lab/runs/tune/`: a finished
/// run's `cost_usd` from `run.json`, or, for a run that never finished (or
/// whose summary is torn), the sum of its `spend.jsonl` ledger. A finished
/// run's ledger describes the same money, so it is not counted twice.
pub fn prior_spend(root: &Path) -> Result<f64> {
    let dir = tune_dir(root);
    let mut total = 0.0;
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Ok(0.0);
    };
    for e in entries {
        let run = e?.path();
        if let Some(cost) = summary_cost(&run) {
            total += cost;
            continue;
        }
        let ledger = run.join("spend.jsonl");
        if ledger.exists() {
            total += ledger_cost(&ledger)?;
        }
    }
    Ok(total)
}

fn load(opts: &TuneOptions) -> Result<(Compiled, Allowlist, Vec<Case>)> {
    let defs = Definitions::load(&opts.definitions).map_err(|e| {
        anyhow::anyhow!(
            "the definitions {} do not load: {e}",
            opts.definitions.display()
        )
    })?;
    let allow = load_allowlist(&opts.allowlist).map_err(anyhow::Error::msg)?;
    let cases = load_cases(&opts.testset).map_err(anyhow::Error::msg)?;
    Ok((defs, allow, cases))
}

/// What one sent call came back with.
#[derive(Debug, Default)]
struct CallResult {
    status: Option<u16>,
    finish_reason: Option<String>,
    model_version: Option<String>,
    answer: Option<String>,
    usage: Option<CallUsage>,
    note: Option<String>,
    sent: bool,
    /// Attempts actually posted; a lost response still counts.
    attempts: u32,
    /// What those attempts are charged at list price.
    charged_usd: f64,
    /// The part of `charged_usd` charged at the worst case because the
    /// attempt reported no usage.
    unaccounted_usd: f64,
    /// The budget refused another attempt.
    budget_refused: bool,
}

fn answer_text(resp: &Value) -> (Option<String>, Option<String>) {
    let finish = resp
        .pointer("/candidates/0/finishReason")
        .and_then(Value::as_str)
        .map(str::to_string);
    let text: Option<String> = resp
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .map(|ps| {
            ps.iter()
                .filter(|p| p.get("thought").and_then(Value::as_bool) != Some(true))
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<String>()
        })
        .filter(|t| !t.is_empty());
    (text, finish)
}

fn retryable(status: u16) -> bool {
    matches!(status, 429 | 500 | 502 | 503 | 504)
}

/// The wire request of one case: every attempt posts the same bytes.
struct Wire<'a> {
    url: &'a str,
    headers: &'a [(String, String)],
    body: &'a [u8],
    secrets: &'a [&'a str],
}

/// Where one case's attempts are charged.
struct Charge<'a> {
    spend: &'a Spend,
    case: &'a str,
}

/// One case's attempts. Every posted attempt reserves its worst case against
/// the budget first and is settled after it returns: reported usage where an
/// answer came back, the reservation itself where the outcome is unknown (a
/// lost response, a retryable error, an unreadable answer). A retry therefore
/// costs budget, and no attempt can leave the recorded spend below what it
/// may have been billed.
fn call(
    http: &(dyn Http + Sync),
    wire: &Wire<'_>,
    opts: &TuneOptions,
    charge: &Charge<'_>,
) -> Result<CallResult> {
    let worst = worst_case_usd(wire.body.len());
    let mut out = CallResult::default();
    let mut last_note = None;
    for attempt in 0..=opts.max_retries {
        if attempt > 0 {
            std::thread::sleep(opts.retry_base * 2u32.pow(attempt - 1));
        }
        if !charge.spend.try_reserve(worst) {
            out.budget_refused = true;
            out.note = Some(match &last_note {
                Some(n) if out.sent => format!(
                    "gave up after retries: the task budget would be passed; last error: {n}"
                ),
                _ => "not sent: the task budget would be passed".into(),
            });
            return Ok(out);
        }
        out.sent = true;
        out.attempts += 1;
        let n = out.attempts;
        let resp = match http.post(&HttpRequest {
            url: wire.url.to_string(),
            headers: wire.headers.to_vec(),
            body: wire.body.to_vec(),
        }) {
            Ok(r) => r,
            Err(e) => {
                last_note = Some(scrub_remote(&e.to_string(), wire.secrets));
                out.charged_usd += worst;
                out.unaccounted_usd += worst;
                charge.spend.settle(worst, worst, charge.case, n, false)?;
                continue;
            }
        };
        let text = scrub_remote(&String::from_utf8_lossy(&resp.body), wire.secrets);
        if resp.status != 200 {
            let v: Option<Value> = serde_json::from_str(&text).ok();
            let msg = v
                .as_ref()
                .and_then(|j| j.pointer("/error/message"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(600)
                .collect::<String>();
            last_note = Some(format!("HTTP {}: {msg}", resp.status));
            out.charged_usd += worst;
            out.unaccounted_usd += worst;
            charge.spend.settle(worst, worst, charge.case, n, false)?;
            if retryable(resp.status) {
                continue;
            }
            out.status = Some(resp.status);
            out.note = last_note;
            return Ok(out);
        }
        let v: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => {
                out.charged_usd += worst;
                out.unaccounted_usd += worst;
                charge.spend.settle(worst, worst, charge.case, n, false)?;
                out.status = Some(200);
                out.note = Some("the response is not JSON".into());
                return Ok(out);
            }
        };
        // A metadata object without a prompt count is not a usage report;
        // charge the worst case rather than zero (T2.1f's rule).
        let usage = v.get("usageMetadata").and_then(|m| {
            m.get("promptTokenCount")
                .and_then(Value::as_u64)
                .map(|_| CallUsage::from_metadata(m))
        });
        let amount = usage.map_or(worst, |u| u.cost_usd);
        out.charged_usd += amount;
        if usage.is_none() {
            out.unaccounted_usd += amount;
        }
        charge
            .spend
            .settle(worst, amount, charge.case, n, usage.is_some())?;
        let (answer, finish) = answer_text(&v);
        let block = v
            .pointer("/promptFeedback/blockReason")
            .and_then(Value::as_str)
            .map(|b| format!("blocked: {b}"));
        out.status = Some(200);
        out.finish_reason = finish;
        out.model_version = v
            .get("modelVersion")
            .and_then(Value::as_str)
            .map(str::to_string);
        out.answer = answer;
        out.usage = usage;
        out.note = block;
        return Ok(out);
    }
    out.note = last_note.map(|n| format!("gave up after retries: {n}"));
    Ok(out)
}

fn record(p: &Planned, res: Option<&CallResult>, defs: &Compiled) -> CaseRecord {
    let a = &p.assessment;
    let raw = res.and_then(|r| r.answer.as_deref());
    let f = model_verdict::finalize(a, raw, Some(defs), p.prompt_lang);
    CaseRecord {
        id: p.case.id.clone(),
        part: p.part,
        label: p.case.label,
        floor: a.floor,
        reason: a.reason,
        stage: a.stage,
        request_sha256: p.body.as_deref().map(sha256_hex),
        sent: res.is_some_and(|r| r.sent),
        attempts: res.map_or(0, |r| r.attempts),
        charged_usd: res.map_or(0.0, |r| r.charged_usd),
        status: res.and_then(|r| r.status),
        finish_reason: res.and_then(|r| r.finish_reason.clone()),
        model_version: res.and_then(|r| r.model_version.clone()),
        raw_answer: raw.map(str::to_string),
        rejection: f.rejection,
        model_verdict: f.answer.as_ref().map(|m| m.verdict),
        model_family: f.answer.as_ref().and_then(|m| m.family.clone()),
        final_verdict: f.verdict,
        engine_only: a.finalize(None),
        usage: res.and_then(|r| r.usage),
        note: res.and_then(|r| r.note.clone()),
    }
}

/// The offline view: what the run would send and cost, and the engine-only
/// numbers. No token, no network, nothing written.
#[derive(Debug, Serialize)]
pub struct DryRun {
    pub prompt_hash: Option<String>,
    pub cases: usize,
    pub to_send: usize,
    pub worst_case_usd: f64,
    pub largest_body_bytes: usize,
    pub reports: Reports,
}

pub fn dry_run(opts: &TuneOptions) -> Result<DryRun> {
    check_thinking_level(&opts.thinking_level)?;
    let (defs, allow, cases) = load(opts)?;
    let (planned, instruction) = plan(&defs, &allow, &cases, opts.slice, &opts.thinking_level)?;
    let records: Vec<CaseRecord> = planned.iter().map(|p| record(p, None, &defs)).collect();
    let bodies: Vec<usize> = planned
        .iter()
        .filter_map(|p| p.body.as_ref().map(Vec::len))
        .collect();
    Ok(DryRun {
        prompt_hash: instruction
            .as_deref()
            .map(|i| prompt_hash_with(i, &opts.thinking_level)),
        cases: planned.len(),
        to_send: bodies.len(),
        worst_case_usd: bodies.iter().map(|&b| worst_case_usd(b)).sum(),
        largest_body_bytes: bodies.iter().copied().max().unwrap_or(0),
        reports: reports(&records, opts.slice),
    })
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let p = dir.join(name);
    std::fs::write(&p, bytes).with_context(|| format!("cannot write {}", p.display()))
}

/// Write `dir/name` through a temporary file in the same directory and a
/// rename, so a reader sees the previous file or the whole new one, never a
/// torn one. A process stopped mid-write leaves the temporary behind and
/// `prior_spend` falls back to the synced spend ledger.
fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let path = dir.join(name);
    let temp = dir.join(format!(".{name}.tmp"));
    std::fs::write(&temp, bytes).with_context(|| format!("cannot write {}", temp.display()))?;
    std::fs::rename(&temp, &path).with_context(|| format!("cannot replace {}", path.display()))?;
    Ok(())
}

/// One tune run. Refuses a run id already on disk (never re-sends), a worst
/// case over `max_usd`, and any run once the task budget is spent.
pub fn run(
    opts: &TuneOptions,
    http: &(dyn Http + Sync),
    tokens: &dyn TokenSource,
) -> Result<RunSummary> {
    // The same check `distill`, `repair` and `send` apply: a project that is
    // not a plain path segment is refused before a token is fetched or
    // anything is sent.
    for (what, value) in [
        ("project", opts.project.as_str()),
        ("location", LOCATION),
        ("model", MODEL),
    ] {
        if !is_path_segment(value) {
            bail!(
                "refusing to send: the {what} is empty or has characters an endpoint path cannot hold"
            );
        }
    }
    if opts.run_id.is_empty()
        || !opts
            .run_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        bail!("--run-id must be letters, digits, '-' or '_'");
    }
    if !opts.max_usd.is_finite() || opts.max_usd <= 0.0 {
        bail!("--max-usd must be a positive number");
    }
    check_thinking_level(&opts.thinking_level)?;
    let dir = tune_dir(&opts.root).join(&opts.run_id);
    if dir.exists() {
        bail!(
            "{} already exists: a run is never re-sent; pick a new --run-id",
            dir.display()
        );
    }
    let (defs, allow, cases) = load(opts)?;
    let (planned, instruction) = plan(&defs, &allow, &cases, opts.slice, &opts.thinking_level)?;
    let instruction = instruction.context("no case in the slice goes to the model")?;
    let worst: f64 = planned
        .iter()
        .filter_map(|p| p.body.as_ref())
        .map(|b| worst_case_usd(b.len()))
        .sum();
    let to_send = planned.iter().filter(|p| p.body.is_some()).count();
    if worst > opts.max_usd {
        bail!(
            "refusing to send: worst-case cost ${worst:.4} for {to_send} calls (each body at \
             {BYTES_PER_INPUT_TOKEN_FLOOR} bytes a token plus {MAX_OUTPUT_TOKENS} output tokens, \
             list price) is over --max-usd ${:.4}",
            opts.max_usd
        );
    }
    let prior = prior_spend(&opts.root)?;
    if prior >= opts.budget_usd {
        bail!(
            "the task budget is spent: ${prior:.4} of ${:.2} already recorded under {}",
            opts.budget_usd,
            tune_dir(&opts.root).display()
        );
    }

    let token = tokens.token()?;
    let credential_values = tokens.scrub_values();
    let mut secrets: Vec<&str> = vec![token.expose(), opts.project.as_str()];
    secrets.extend(credential_values.iter().map(String::as_str));
    let url = endpoint(&opts.project);
    let headers = vec![
        (
            "Authorization".to_string(),
            format!("Bearer {}", token.expose()),
        ),
        ("x-goog-user-project".to_string(), opts.project.clone()),
        (
            "Content-Type".to_string(),
            "application/json; charset=utf-8".to_string(),
        ),
    ];

    // The run id is taken and the spend ledger opened before the first call:
    // anything billed from here on has a durable record, and the same id can
    // never be sent again even if the process stops mid-run.
    let tune_root = tune_dir(&opts.root);
    std::fs::create_dir_all(&tune_root)
        .with_context(|| format!("cannot create {}", tune_root.display()))?;
    match std::fs::create_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => bail!(
            "{} already exists: a run is never re-sent; pick a new --run-id",
            dir.display()
        ),
        Err(e) => return Err(e).with_context(|| format!("cannot create {}", dir.display())),
    }
    let spend = Spend::open(dir.join("spend.jsonl"), prior, opts.budget_usd)?;

    let jobs: Vec<usize> = (0..planned.len())
        .filter(|&i| planned[i].body.is_some())
        .collect();
    let results: Mutex<Vec<Option<CallResult>>> =
        Mutex::new((0..planned.len()).map(|_| None).collect());
    let next = AtomicUsize::new(0);
    let stopped = AtomicBool::new(false);
    let aborted: Mutex<Option<String>> = Mutex::new(None);
    let workers = opts.concurrency.clamp(1, 16);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    if aborted.lock().expect("lock").is_some() {
                        return;
                    }
                    let k = next.fetch_add(1, Ordering::SeqCst);
                    let Some(&i) = jobs.get(k) else { return };
                    let body = planned[i].body.as_ref().expect("a job has a body");
                    let wire = Wire {
                        url: &url,
                        headers: &headers,
                        body,
                        secrets: &secrets,
                    };
                    let charge = Charge {
                        spend: &spend,
                        case: &planned[i].case.id,
                    };
                    let res = match call(http, &wire, opts, &charge) {
                        Ok(r) => r,
                        Err(e) => {
                            let msg = scrub_remote(&format!("{e:#}"), &secrets);
                            let mut a = aborted.lock().expect("lock");
                            if a.is_none() {
                                *a = Some(format!("cannot record spend: {msg}"));
                            }
                            CallResult {
                                note: Some(
                                    "the run was aborted: the spend ledger could not be written"
                                        .into(),
                                ),
                                sent: true,
                                ..Default::default()
                            }
                        }
                    };
                    if res.budget_refused {
                        stopped.store(true, Ordering::SeqCst);
                    }
                    if let Some(st) = res.status
                        && matches!(st, 400 | 401 | 403 | 404)
                    {
                        let mut a = aborted.lock().expect("lock");
                        if a.is_none() {
                            *a = Some(res.note.clone().unwrap_or_else(|| format!("HTTP {st}")));
                        }
                    }
                    results.lock().expect("lock")[i] = Some(res);
                }
            });
        }
    });
    let mut results = results.into_inner().expect("lock");
    let aborted = aborted.into_inner().expect("lock");
    for &i in &jobs {
        if results[i].is_none() {
            results[i] = Some(CallResult {
                note: Some("not sent: the run was aborted".into()),
                ..Default::default()
            });
        }
    }

    let records: Vec<CaseRecord> = planned
        .iter()
        .zip(&results)
        .map(|(p, r)| record(p, r.as_ref(), &defs))
        .collect();
    let mut usage = CallUsage::default();
    for r in records.iter().filter_map(|r| r.usage.as_ref()) {
        usage.add(r);
    }
    let charged = spend.charged_usd();
    let unaccounted: f64 = results.iter().flatten().map(|r| r.unaccounted_usd).sum();
    let summary = RunSummary {
        run_id: opts.run_id.clone(),
        slice: opts.slice,
        model: MODEL.to_string(),
        location: LOCATION.to_string(),
        generation_config: generation_config_with(&opts.thinking_level),
        prompt_hash: prompt_hash_with(&instruction, &opts.thinking_level),
        definitions: opts
            .definitions
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default(),
        cases: records.len(),
        to_send,
        sent: records.iter().filter(|r| r.sent).count(),
        worst_case_usd: worst,
        usage,
        cost_usd: charged,
        unaccounted_usd: unaccounted,
        prior_spend_usd: prior,
        total_spend_usd: prior + charged,
        budget_usd: opts.budget_usd,
        stopped_at_budget: stopped.load(Ordering::SeqCst),
        aborted,
        reports: reports(&records, opts.slice),
    };

    let mut lines = Vec::new();
    for r in &records {
        lines.extend(serde_json::to_vec(r)?);
        lines.push(b'\n');
    }
    let scrub = |b: &[u8]| scrub_remote(&String::from_utf8_lossy(b), &secrets).into_bytes();
    write(&dir, "cases.jsonl", &scrub(&lines))?;
    write(&dir, "instruction.txt", instruction.as_bytes())?;
    let mut s = serde_json::to_vec_pretty(&summary)?;
    s.push(b'\n');
    write_atomic(&dir, "run.json", &scrub(&s))?;
    Ok(summary)
}

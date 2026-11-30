//! `prompt`, `distill`, `repair`, `send` and `gate`: the lab's commands, as
//! functions over an [`Http`] and a [`TokenSource`] so tests replay recordings
//! and never touch the network.
//!
//! Layout under `--root` (the repository root by default):
//!
//! ```text
//! lab/runs/vN/request.json        the exact body that was sent
//! lab/runs/vN/request.sha256      its hash, for the user's approval record
//! lab/runs/vN/previous.json       a copy of the previous definitions the
//!                                 call was rendered against, so `repair`
//!                                 gates the same way without --previous
//! lab/runs/vN/error.json          a non-200 answer, scrubbed, kept in full
//! lab/runs/vN/response.sse        the raw event stream (project id replaced),
//!                                 saved before anything is parsed
//! lab/runs/vN/response.json       the stream merged into one generateContent
//!                                 response
//! lab/runs/vN/usage.json          usageMetadata, estimate and the actual cost
//! lab/runs/vN/gate.json           the gate report
//! lab/runs/vN/repair.*            the same files for the one repair call
//! lab/runs/vN/attempt-k/…         earlier attempts, archived (not overwritten)
//!                                 when a rerun the user approved is sent
//! lab/runs/vN/removed.json        family ids a user decided to drop, written
//!                                 beside the run by hand (T2.3b's precedent);
//!                                 the gate reads it, it writes nothing
//! definitions/vN.json             written only when the gate passes
//! ```

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clarity_core::Allowlist;
use clarity_core::definitions::{Definitions, Family, SCHEMA};
use clarity_core::gate::{GateResult, gate};
use clarity_core::testset::{Case, load_allowlist, load_cases};
use serde::Serialize;
use serde_json::{Value, json};

use crate::auth::TokenSource;
use crate::cost::{Estimate, Prices, Usage, check_budget, estimate_with, guard, prices_for};
use crate::http::{Http, HttpRequest};
use crate::ids::{dropped_unrecorded, missing_required, removed_ids, required_ids};
use crate::request::{
    LOCATION, MODEL, endpoint_for, extract_output, is_path_segment, load_prompt_files,
    parse_families, render_body, render_repair_body, sha256_hex,
};
use crate::secret::scrub_remote;
use crate::stream::{field_violations, merge_stream};

/// What goes into the request body.
#[derive(Debug, Clone)]
pub struct RequestSpec {
    pub prompts: PathBuf,
    pub version: u32,
    pub previous: Option<PathBuf>,
    pub max_output_tokens: u32,
}

#[derive(Debug, Clone)]
pub struct RunOptions {
    pub spec: RequestSpec,
    pub root: PathBuf,
    pub max_usd: f64,
    pub testset: PathBuf,
    pub allowlist: PathBuf,
    pub project: String,
    /// ISO date written into `generated_at`.
    pub generated_at: String,
    /// The rerun lock (T2.1b), strict since T2.1c: whenever this sha256 is
    /// given, the newly rendered body must hash to it or nothing is sent —
    /// first run or rerun. When the version's run directory also holds an
    /// earlier attempt, it is the only way to send again, and the attempt is
    /// archived first.
    pub rerun_approved: Option<String>,
}

/// The `send` command's inputs: one prepared body, one output directory, and
/// the model and location it goes to (the CLI passes [`MODEL`] at
/// [`LOCATION`]).
#[derive(Debug, Clone)]
pub struct SendOptions {
    pub body_path: PathBuf,
    pub out_dir: PathBuf,
    pub max_usd: f64,
    pub project: String,
    pub location: String,
    pub model: String,
}

#[derive(Debug, Serialize)]
pub struct Outcome {
    pub version: u32,
    pub passed: bool,
    pub definitions_path: Option<PathBuf>,
    pub run_dir: PathBuf,
    pub request_sha256: String,
    pub estimate: Estimate,
    pub usage: Usage,
    pub gate: GateResult,
}

#[derive(Debug, Serialize)]
pub struct SendOutcome {
    pub run_dir: PathBuf,
    pub request_sha256: String,
    pub estimate: Estimate,
    pub usage: Usage,
}

pub fn definitions_path(root: &Path, version: u32) -> PathBuf {
    root.join("definitions").join(format!("v{version}.json"))
}

pub fn run_dir(root: &Path, version: u32) -> PathBuf {
    root.join("lab").join("runs").join(format!("v{version}"))
}

fn read_json(path: &Path) -> Result<Value> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("{} is not valid JSON", path.display()))
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let p = dir.join(name);
    std::fs::write(&p, bytes).with_context(|| format!("cannot write {}", p.display()))
}

fn write_json(dir: &Path, name: &str, v: &impl Serialize) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(v)?;
    bytes.push(b'\n');
    write(dir, name, &bytes)
}

/// The exact request body `distill` sends. `prompt` prints these bytes.
pub fn render_request(spec: &RequestSpec) -> Result<Vec<u8>> {
    let files = load_prompt_files(&spec.prompts)?;
    let previous = spec.previous.as_deref().map(read_json).transpose()?;
    render_body(
        &files,
        spec.version,
        previous.as_ref(),
        spec.max_output_tokens,
    )
}

/// The id checks the lab adds around the core's gate (T2.1e), as data: what
/// the caller knows and the gate does not read from disk.
#[derive(Debug, Clone, Copy)]
pub struct IdRules<'a> {
    /// The required ids of the distill prompt ([`required_ids`]).
    pub required: &'a [String],
    /// The family ids a user decided may be dropped from the previous
    /// version. Empty means none: with a previous version, any id it holds
    /// that the candidate does not cover then fails the gate, so a caller
    /// with no removal record is fail-safe.
    pub removed: &'a [String],
}

/// Wrap the model's families into the candidate's definitions file text, or
/// say why they do not make one: a family the core's types do not accept.
/// The one wrapper of the lab and the brain.
pub fn wrap(
    version: u32,
    generated_by: &str,
    generated_at: &str,
    families: Vec<Value>,
) -> Result<String, String> {
    let mut parsed: Vec<Family> = Vec::with_capacity(families.len());
    for (i, f) in families.into_iter().enumerate() {
        // Never interpolate the model-chosen id or serde's message: a type
        // mismatch quotes the offending value, which is text the model wrote
        // (issue #34). The position says which family failed; the answer
        // itself is kept in the run's response files.
        let fam: Family = serde_json::from_value(f).map_err(|e| {
            format!(
                "family #{} does not match the definitions schema ({:?})",
                i + 1,
                e.classify()
            )
        })?;
        parsed.push(fam);
    }
    let defs = Definitions {
        schema: SCHEMA,
        version,
        generated_by: generated_by.to_string(),
        generated_at: generated_at.to_string(),
        families: parsed,
    };
    let mut text = serde_json::to_string_pretty(&defs).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

/// A gate result for a candidate that never reached the gate.
pub fn not_gated(why: String) -> GateResult {
    GateResult {
        passed: false,
        failures: vec![why],
        warnings: Vec::new(),
        report: None,
        baseline_recall: None,
    }
}

/// The gate over definitions JSON text, from data: the one gate of the lab
/// and the brain. A text that does not parse is a gate failure with a report,
/// not an error.
///
/// Around the core's gate, two lab checks over the family ids (T2.1e; the
/// core enforces the schema, the prompt token budget and the per-family
/// limits, not what the prompt demands):
///
/// * every id in `rules.required` is present — a variant id that starts with
///   a required id covers it, per the prompt's variant rule;
/// * with `previous`, every family id the previous version holds is still
///   covered, unless `rules.removed` excuses it.
pub fn gate_defs(
    defs_text: &str,
    previous: Option<&Definitions>,
    rules: &IdRules<'_>,
    allowlist: &Allowlist,
    cases: &[Case],
) -> GateResult {
    let defs = match Definitions::from_json(defs_text) {
        Ok(defs) => defs,
        Err(e) => return not_gated(e.to_string()),
    };
    let ids: Vec<String> = defs.families.iter().map(|f| f.id.clone()).collect();
    let mut result = gate(defs, previous.cloned(), allowlist, cases);
    let missing = missing_required(rules.required, &ids);
    if !missing.is_empty() {
        result.failures.push(format!(
            "{} required family id(s) missing: {} (an id that starts with a \
             required id counts as it)",
            missing.len(),
            missing.join(", ")
        ));
    }
    if let Some(prev) = previous {
        let prev_ids: Vec<String> = prev.families.iter().map(|f| f.id.clone()).collect();
        let dropped = dropped_unrecorded(&prev_ids, &ids, rules.removed);
        if !dropped.is_empty() {
            result.failures.push(format!(
                "{} previous family id(s) dropped with no removal record: {} \
                 (record the removal beside the version's run)",
                dropped.len(),
                dropped.join(", ")
            ));
        }
    }
    result.passed = result.failures.is_empty();
    result
}

/// [`gate_defs`] from the lab's files. The required ids are read from
/// `distill.md` in `prompts` at gate time; the removal record at `removed`
/// (the shape of `lab/runs/v1/removed.json`, beside the version's run) is read
/// only when there is a `previous`, so v1's own record does not weigh in.
pub fn gate_text(
    defs_text: &str,
    previous: Option<&Path>,
    prompts: &Path,
    removed: Option<&Path>,
    testset: &Path,
    allowlist: &Path,
) -> Result<GateResult> {
    let required = required_ids(prompts)?;
    let cases = load_cases(testset).map_err(anyhow::Error::msg)?;
    let allow = load_allowlist(allowlist).map_err(anyhow::Error::msg)?;
    let prev = match previous {
        Some(p) => {
            let text = std::fs::read_to_string(p)
                .with_context(|| format!("cannot read {}", p.display()))?;
            Some(Definitions::from_json(&text).map_err(|e| {
                anyhow::anyhow!("the previous definitions {} do not load: {e}", p.display())
            })?)
        }
        None => None,
    };
    let removals = if previous.is_some() {
        removed_ids(removed)?
    } else {
        Vec::new()
    };
    Ok(gate_defs(
        defs_text,
        prev.as_ref(),
        &IdRules {
            required: &required,
            removed: &removals,
        },
        &allow,
        &cases,
    ))
}

/// The `gate` command: a definitions file, JSON report.
pub fn gate_file(
    path: &Path,
    previous: Option<&Path>,
    prompts: &Path,
    removed: Option<&Path>,
    testset: &Path,
    allowlist: &Path,
) -> Result<GateResult> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    gate_text(&text, previous, prompts, removed, testset, allowlist)
}

/// Where a call's run files go: a directory (`send`, `distill`, `repair`) or
/// memory ([`call_in_memory`]). The files and their bytes are the same.
trait Sink {
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<()>;
    /// How an error message names a file it kept.
    fn kept_as(&self, name: &str) -> String;
    /// Called right before the HTTP request is made, after the token is in
    /// hand: from here the request may be billed.
    fn posting(&mut self) {}
}

struct DirSink<'a>(&'a Path);

impl Sink for DirSink<'_> {
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        write(self.0, name, bytes)
    }
    fn kept_as(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }
}

#[derive(Default)]
struct MemSink {
    files: Vec<(String, Vec<u8>)>,
    posted: bool,
}

impl Sink for MemSink {
    fn posting(&mut self) {
        self.posted = true;
    }

    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        self.files.push((name.to_string(), bytes.to_vec()));
        Ok(())
    }
    fn kept_as(&self, name: &str) -> String {
        name.to_string()
    }
}

fn put_json(sink: &mut dyn Sink, name: &str, v: &impl Serialize) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(v)?;
    bytes.push(b'\n');
    sink.put(name, &bytes)
}

/// Which model, where, for which project.
#[derive(Debug, Clone, Copy)]
struct Target<'a> {
    project: &'a str,
    location: &'a str,
    model: &'a str,
}

/// One `streamGenerateContent` call. On success the raw response text comes
/// back scrubbed; the caller saves it before parsing anything. On a non-200
/// answer the scrubbed body is saved as `{prefix}error.json` in `sink`
/// **before** the error is returned, and the error carries `error.status`,
/// the message and every `details[].fieldViolations` (field and description)
/// in full — T2.3's 400 was diagnosable from none of these because nothing
/// was kept and the message was cut to 300 characters.
fn call_model(
    http: &dyn Http,
    tokens: &dyn TokenSource,
    target: &Target<'_>,
    body: &[u8],
    sink: &mut dyn Sink,
    prefix: &str,
) -> Result<String> {
    let project = target.project;
    let token = tokens.token()?;
    let mut secrets: Vec<&str> = vec![token.expose(), project];
    let credential_values = tokens.scrub_values();
    secrets.extend(credential_values.iter().map(String::as_str));
    sink.posting();
    let resp = http
        .post(&HttpRequest {
            url: endpoint_for(project, target.location, target.model),
            headers: vec![
                ("Authorization".into(), format!("Bearer {}", token.expose())),
                ("x-goog-user-project".into(), project.to_string()),
                (
                    "Content-Type".into(),
                    "application/json; charset=utf-8".into(),
                ),
            ],
            body: body.to_vec(),
        })
        .map_err(|e| anyhow::anyhow!("{}", scrub_remote(&e.to_string(), &secrets)))?;
    let text = String::from_utf8_lossy(&resp.body).into_owned();
    if resp.status != 200 {
        let scrubbed = scrub_remote(&text, &secrets);
        let name = format!("{prefix}error.json");
        sink.put(&name, scrubbed.as_bytes())?;
        let parsed = error_value(&scrubbed);
        let error = |pointer: &str| {
            parsed
                .as_ref()
                .and_then(|j| j.pointer(pointer))
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        let status = error("/error/status");
        let mut msg = format!(
            "{} answered HTTP {} ({status}): {}",
            target.model,
            resp.status,
            error("/error/message")
        );
        for (field, description) in field_violations(parsed.as_ref()) {
            msg.push_str(&format!("\n  {field}: {description}"));
        }
        msg.push_str(&format!(
            "\n(the whole scrubbed answer is kept as {})",
            sink.kept_as(&name)
        ));
        bail!("{msg}");
    }
    Ok(scrub_remote(&text, &secrets))
}

/// The `error` object of a non-200 body, which may also arrive as an array of
/// chunks.
fn error_value(text: &str) -> Option<Value> {
    match serde_json::from_str::<Value>(text).ok() {
        Some(Value::Array(a)) => a.into_iter().find(|v| v.get("error").is_some()),
        other => other,
    }
}

/// The files one distill round can leave at the top of its run directory: the
/// distill attempt's own record, and the one repair call that may follow it.
const ROUND_FILES: [&str; 15] = [
    "request.json",
    "request.sha256",
    "previous.json",
    "error.json",
    "response.sse",
    "response.json",
    "usage.json",
    "gate.json",
    "repair.request.json",
    "repair.request.sha256",
    "repair.error.json",
    "repair.response.sse",
    "repair.response.json",
    "repair.usage.json",
    "repair.gate.json",
];
/// The repair half of [`ROUND_FILES`].
const REPAIR_FILES: [&str; 7] = [
    "repair.request.json",
    "repair.request.sha256",
    "repair.error.json",
    "repair.response.sse",
    "repair.response.json",
    "repair.usage.json",
    "repair.gate.json",
];
/// Any of these on disk means an earlier attempt of the prefixed call exists,
/// which is what locks the version against a rerun. `request.json` and
/// `error.json` count (T2.1b): a rejected call is an attempt too.
const ATTEMPT_MARKERS: [&str; 4] = [
    "request.json",
    "error.json",
    "response.sse",
    "response.json",
];

fn attempt_marker(dir: &Path, prefix: &str) -> Option<String> {
    ATTEMPT_MARKERS
        .iter()
        .map(|m| format!("{prefix}{m}"))
        .find(|name| dir.join(name).exists())
}

/// Move an earlier attempt's files into `attempt-<k>/`, so a rerun the user
/// approved overwrites no record. A distill rerun archives the whole round
/// (its repair included); a repair rerun archives only the repair files, which
/// are not the inputs it reads.
fn archive_attempt(dir: &Path, prefix: &str) -> Result<PathBuf> {
    let files: &[&str] = if prefix.is_empty() {
        &ROUND_FILES
    } else {
        &REPAIR_FILES
    };
    let mut k = 1usize;
    while dir.join(format!("attempt-{k}")).exists() {
        k += 1;
    }
    let archive = dir.join(format!("attempt-{k}"));
    std::fs::create_dir_all(&archive)
        .with_context(|| format!("cannot create {}", archive.display()))?;
    for name in files {
        let from = dir.join(name);
        if from.exists() {
            std::fs::rename(&from, archive.join(name)).with_context(|| {
                format!("cannot move {} into {}", from.display(), archive.display())
            })?;
        }
    }
    Ok(archive)
}

/// The T2.1b rerun lock, strict since T2.1c. Whenever `approved` is given,
/// the sha256 of the newly rendered body must equal it or nothing is sent and
/// nothing is archived — even on a first run with nothing on disk, where a
/// wrong hash used to be ignored. `dir` holding any earlier attempt of this
/// call additionally means one was already sent: refuse without the flag, and
/// with it archive the earlier attempt first, so no record is overwritten.
fn lock_rerun(
    dir: &Path,
    prefix: &str,
    body: &[u8],
    approved: Option<&str>,
    what: &str,
) -> Result<()> {
    if let Some(approved) = approved {
        let sha = sha256_hex(body);
        if !sha.eq_ignore_ascii_case(approved.trim()) {
            bail!(
                "refusing to send: the rendered body's sha256 is {sha}, not the \
                 approved {}; nothing was sent and nothing was archived",
                approved.trim()
            );
        }
    }
    if let Some(marker) = attempt_marker(dir, prefix) {
        if approved.is_none() {
            bail!(
                "{} already holds an earlier {} attempt ({}): one {} call per \
                 version; rerun only with --rerun-approved <sha256>",
                dir.display(),
                what,
                marker,
                what
            );
        }
        archive_attempt(dir, prefix)?;
    }
    Ok(())
}

fn preflight(opts: &RunOptions) -> Result<(PathBuf, PathBuf)> {
    let v = opts.spec.version;
    if v == 0 {
        bail!("--version must be 1 or more");
    }
    let defs = definitions_path(&opts.root, v);
    let dir = run_dir(&opts.root, v);
    if defs.exists() {
        bail!("{} already exists; not overwriting", defs.display());
    }
    Ok((defs, dir))
}

/// Wrap, gate, save the report, and write the definitions only on a pass.
fn finish(
    opts: &RunOptions,
    families: Vec<Value>,
    dir: &Path,
    prefix: &str,
) -> Result<(GateResult, Option<PathBuf>)> {
    let text = match wrap(opts.spec.version, MODEL, &opts.generated_at, families) {
        Ok(text) => text,
        Err(why) => {
            let result = not_gated(why);
            write_json(dir, &format!("{prefix}gate.json"), &result)?;
            return Ok((result, None));
        }
    };
    // The removal record beside this version's run, usually absent: it exists
    // only when a user decided a previous version's family may be dropped.
    // Without a previous version the gate does not read it.
    let record = dir.join("removed.json");
    let result = gate_text(
        &text,
        opts.spec.previous.as_deref(),
        &opts.spec.prompts,
        Some(&record),
        &opts.testset,
        &opts.allowlist,
    )?;
    write_json(dir, &format!("{prefix}gate.json"), &result)?;
    let written = if result.passed {
        let path = definitions_path(&opts.root, opts.spec.version);
        write(
            path.parent().context("definitions path has no parent")?,
            &format!("v{}.json", opts.spec.version),
            text.as_bytes(),
        )?;
        Some(path)
    } else {
        None
    };
    Ok((result, written))
}

/// What a completed call reports.
type Transmitted = (Estimate, String, Value, Usage);

/// One call's inputs.
struct Outgoing<'a> {
    target: Target<'a>,
    max_usd: f64,
    /// The guard's wording: the CLI's or the neutral one.
    budget: fn(&Estimate, f64) -> Result<()>,
    http: &'a dyn Http,
    tokens: &'a dyn TokenSource,
    body: &'a [u8],
}

/// Guard, record the request, send it, and save the stream files under
/// `prefix`: everything `distill`, `repair`, `send` and [`call_in_memory`]
/// share. A model with no price in [`prices_for`], or a project, location or
/// model that is not a plain path segment, is refused first, before anything
/// is recorded or sent. A non-200 answer saves `{prefix}error.json` (in
/// [`call_model`]) and is an error.
fn transmit(out: &Outgoing<'_>, sink: &mut dyn Sink, prefix: &str) -> Result<Transmitted> {
    let Outgoing { target, body, .. } = out;
    let (est, prices) = precheck(target, body, out.max_usd, out.budget)?;
    let sha = sha256_hex(body);
    sink.put(&format!("{prefix}request.json"), body)?;
    sink.put(
        &format!("{prefix}request.sha256"),
        format!("{sha}\n").as_bytes(),
    )?;

    let raw = call_model(out.http, out.tokens, target, body, sink, prefix)?;
    // The raw stream first: whatever happens next, the billed answer is kept.
    sink.put(&format!("{prefix}response.sse"), raw.as_bytes())?;
    let response = merge_stream(&raw)
        .map_err(|e| anyhow::anyhow!("{e} (the stream is saved as {prefix}response.sse)"))?;
    put_json(sink, &format!("{prefix}response.json"), &response)?;
    let usage = Usage::from_metadata_with(
        &prices,
        response.get("usageMetadata").unwrap_or(&Value::Null),
    );
    put_json(
        sink,
        &format!("{prefix}usage.json"),
        &json!({
            "usageMetadata": response.get("usageMetadata"),
            "estimate": est,
            "actual": usage,
        }),
    )?;
    Ok((est, sha, response, usage))
}

/// Send one body, save the run files under `prefix`, gate the answer.
fn run_call(
    opts: &RunOptions,
    http: &dyn Http,
    tokens: &dyn TokenSource,
    body: &[u8],
    dir: &Path,
    prefix: &str,
) -> Result<Outcome> {
    let (est, sha, response, usage) = transmit(
        &Outgoing {
            target: target_for(opts),
            max_usd: opts.max_usd,
            budget: guard,
            http,
            tokens,
            body,
        },
        &mut DirSink(dir),
        prefix,
    )?;
    let text = extract_output(&response)?;
    let families = parse_families(&text)?;
    let (result, written) = finish(opts, families, dir, prefix)?;
    Ok(Outcome {
        version: opts.spec.version,
        passed: result.passed,
        definitions_path: written,
        run_dir: dir.to_path_buf(),
        request_sha256: sha,
        estimate: est,
        usage,
        gate: result,
    })
}

fn max_output_tokens_of(body: &[u8]) -> Result<u32> {
    let v: Value = serde_json::from_slice(body)?;
    v.pointer("/generationConfig/maxOutputTokens")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .context("the request has no maxOutputTokens")
}

/// Everything a call settles before it records or sends anything: the path
/// segments, the model's prices, the worst-case estimate and the budget. A
/// refusal here leaves the filesystem alone — in particular, a rerun's
/// earlier attempt is not archived and still locks the version (issue #7).
fn precheck(
    target: &Target<'_>,
    body: &[u8],
    max_usd: f64,
    budget: fn(&Estimate, f64) -> Result<()>,
) -> Result<(Estimate, Prices)> {
    for (what, value) in [
        ("project", target.project),
        ("location", target.location),
        ("model", target.model),
    ] {
        if !is_path_segment(value) {
            bail!(
                "refusing to send: the {what} is empty or has characters an endpoint path cannot hold"
            );
        }
    }
    let prices = prices_for(target.model)?;
    let est = estimate_with(&prices, body.len(), max_output_tokens_of(body)?);
    budget(&est, max_usd)?;
    Ok((est, prices))
}

/// Where a distill or repair call goes: [`MODEL`] at [`LOCATION`] for the
/// configured project.
fn target_for(opts: &RunOptions) -> Target<'_> {
    Target {
        project: &opts.project,
        location: LOCATION,
        model: MODEL,
    }
}

/// Keep the previous definitions the call was rendered against beside its
/// request (issue #14), or remove a stale copy when this call used none.
fn record_previous(dir: &Path, previous: Option<&[u8]>) -> Result<()> {
    let path = dir.join("previous.json");
    match previous {
        Some(bytes) => write(dir, "previous.json", bytes),
        None => match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e).with_context(|| format!("cannot remove {}", path.display())),
        },
    }
}

/// The previous version's bytes and parsed form, read once: the body is
/// rendered from exactly the bytes `record_previous` keeps, so a file replaced
/// while the call runs cannot leave a repair gating against a predecessor the
/// model never saw.
fn read_previous(path: Option<&Path>) -> Result<Option<(Vec<u8>, Value)>> {
    match path {
        Some(p) => {
            let bytes = std::fs::read(p).with_context(|| format!("cannot read {}", p.display()))?;
            let value = serde_json::from_slice(&bytes)
                .with_context(|| format!("{} is not valid JSON", p.display()))?;
            Ok(Some((bytes, value)))
        }
        None => Ok(None),
    }
}

/// [`render_request`] against an already-read previous version, so a distill
/// call reads that file only once.
fn render_against(spec: &RequestSpec, previous: Option<&Value>) -> Result<Vec<u8>> {
    let files = load_prompt_files(&spec.prompts)?;
    render_body(&files, spec.version, previous, spec.max_output_tokens)
}

/// The previous version a repair gates against: `given` when the flag is
/// repeated, else the copy its distill recorded in `dir` (issue #14). The
/// returned path is loaded here so a missing or unreadable previous version
/// refuses before the repair is sent, never as a gate with no predecessor.
fn resolve_previous(given: Option<&Path>, dir: &Path) -> Result<Option<PathBuf>> {
    let recorded = dir.join("previous.json");
    let path = match given {
        Some(given) => {
            if recorded.exists() {
                let a = std::fs::read(given)
                    .with_context(|| format!("cannot read {}", given.display()))?;
                let b = std::fs::read(&recorded)
                    .with_context(|| format!("cannot read {}", recorded.display()))?;
                if sha256_hex(&a) != sha256_hex(&b) {
                    bail!(
                        "--previous {} is not the previous definitions this run was \
                         distilled with ({}); repair gates against the recorded version",
                        given.display(),
                        recorded.display()
                    );
                }
            }
            given.to_path_buf()
        }
        None if recorded.exists() => recorded,
        None => {
            // The saved body says whether the failed distill appended a
            // previous section (the heading `build_body` adds). If it did
            // and the copy is gone, refusing is the only safe gate.
            let saved = std::fs::read_to_string(dir.join("request.json"))
                .with_context(|| format!("cannot read {}", dir.join("request.json").display()))?;
            if saved.contains("## Previous definitions (version ") {
                bail!(
                    "the distill run in {} sent previous definitions, but {} is \
                     missing: the same previous-version checks cannot run; pass \
                     --previous or restore the record",
                    dir.display(),
                    recorded.display()
                );
            }
            return Ok(None);
        }
    };
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    Definitions::from_json(&text).map_err(|e| {
        anyhow::anyhow!(
            "the previous definitions {} do not load: {e}",
            path.display()
        )
    })?;
    Ok(Some(path))
}

/// The `distill` command: one call, the gate, and `definitions/vN.json` only
/// on a pass. A second call needs `--rerun-approved <sha256>` (the rerun
/// lock) and archives the earlier attempt first; whenever the flag is given,
/// the rendered body's hash must equal it, first run or rerun.
pub fn distill(opts: &RunOptions, http: &dyn Http, tokens: &dyn TokenSource) -> Result<Outcome> {
    let (_defs, dir) = preflight(opts)?;
    // One read of the previous version: the body the model sees and the copy
    // recorded beside the request are the same bytes.
    let previous = read_previous(opts.spec.previous.as_deref())?;
    let body = render_against(&opts.spec, previous.as_ref().map(|(_, value)| value))?;
    // The pre-send checks run before the lock, so a refusal does not archive
    // the earlier attempt and the next run still needs its approval (#7).
    precheck(&target_for(opts), &body, opts.max_usd, guard)?;
    lock_rerun(&dir, "", &body, opts.rerun_approved.as_deref(), "distill")?;
    record_previous(&dir, previous.as_ref().map(|(bytes, _)| bytes.as_slice()))?;
    run_call(opts, http, tokens, &body, &dir, "")
}

/// The `repair` command: at most one follow-up call per version, sending the
/// gate's failures back with the previous output — with the same rerun lock.
/// It gates against the same previous version its distill sent with, recovered
/// from the run directory (issue #14) unless `--previous` repeats it.
pub fn repair(opts: &RunOptions, http: &dyn Http, tokens: &dyn TokenSource) -> Result<Outcome> {
    let (_defs, dir) = preflight_repair(opts)?;
    let mut opts = opts.clone();
    let previous = resolve_previous(opts.spec.previous.as_deref(), &dir)?;
    opts.spec.previous = previous;
    let original = read_json(&dir.join("request.json"))?;
    let response = read_json(&dir.join("response.json"))?;
    let output = extract_output(&response)?;
    let gate_report = read_json(&dir.join("gate.json"))?;
    if gate_report.get("passed").and_then(Value::as_bool) != Some(false) {
        bail!("the gate for this version did not fail; there is nothing to repair");
    }
    let failures: Vec<String> = gate_report
        .get("failures")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let body = render_repair_body(&original, &output, &failures)?;
    precheck(&target_for(&opts), &body, opts.max_usd, guard)?;
    lock_rerun(
        &dir,
        "repair.",
        &body,
        opts.rerun_approved.as_deref(),
        "repair",
    )?;
    run_call(&opts, http, tokens, &body, &dir, "repair.")
}

fn preflight_repair(opts: &RunOptions) -> Result<(PathBuf, PathBuf)> {
    let v = opts.spec.version;
    let defs = definitions_path(&opts.root, v);
    let dir = run_dir(&opts.root, v);
    if defs.exists() {
        bail!("{} already exists; nothing to repair", defs.display());
    }
    for need in ["request.json", "response.json", "gate.json"] {
        if !dir.join(need).exists() {
            bail!("{} is missing {need}: run `distill` first", dir.display());
        }
    }
    Ok((defs, dir))
}

/// The `send` command (T2.1b): stream one prepared body — a probe — to the
/// same endpoint with the same guard, token handling and scrubbing as
/// `distill`, and save the run files. No gate runs, and a directory that
/// already holds a request is refused, so each probe answer keeps its own
/// record.
pub fn send(opts: &SendOptions, http: &dyn Http, tokens: &dyn TokenSource) -> Result<SendOutcome> {
    let body = std::fs::read(&opts.body_path)
        .with_context(|| format!("cannot read {}", opts.body_path.display()))?;
    for name in ["request.json", "request.sha256"] {
        if opts.out_dir.join(name).exists() {
            bail!(
                "{} already holds a request ({name}); choose an empty output \
                 directory for each probe",
                opts.out_dir.display()
            );
        }
    }
    let (est, sha, _response, usage) = transmit(
        &Outgoing {
            target: Target {
                project: &opts.project,
                location: &opts.location,
                model: &opts.model,
            },
            max_usd: opts.max_usd,
            budget: guard,
            http,
            tokens,
            body: &body,
        },
        &mut DirSink(&opts.out_dir),
        "",
    )?;
    Ok(SendOutcome {
        run_dir: opts.out_dir.clone(),
        request_sha256: sha,
        estimate: est,
        usage,
    })
}

/// The HTTP status a failed call's message reports, when the service answered
/// with a non-200 status. [`call_model`] writes `<model> answered HTTP
/// <status>` as the first line; a transport error has no such line.
pub fn answered_status(error: &str) -> Option<u16> {
    let rest = error.split(" answered HTTP ").nth(1)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Whether a failed call may succeed if the same body is sent again: nothing
/// came back, the service is over quota (429), or it is overloaded (503).
/// Every other answer is one a retry would repeat, so its batch is settled
/// rather than paid for again (issue #32).
pub fn retryable_call_failure(error: &str) -> bool {
    // A 200 whose stream could not be merged was answered: it was generated
    // (and may be billed), so it is settled, not sent again. `transmit`
    // appends this phrase after saving the raw stream.
    if error.contains("(the stream is saved as ") {
        return false;
    }
    matches!(answered_status(error), None | Some(429 | 503))
}

/// One call for a caller that keeps no directory: the brain.
#[derive(Debug, Clone, Copy)]
pub struct CallOptions<'a> {
    pub body: &'a [u8],
    pub project: &'a str,
    pub location: &'a str,
    pub model: &'a str,
    pub max_usd: f64,
}

/// What a completed call reports, beside its files.
#[derive(Debug)]
pub struct CallSuccess {
    pub request_sha256: String,
    pub estimate: Estimate,
    pub usage: Usage,
    /// The merged `generateContent` response (also in the files).
    pub response: Value,
}

/// A call's run files, in the lab's names (`request.json`, `request.sha256`,
/// `error.json`, `response.sse`, `response.json`, `usage.json`; whichever the
/// call got to), and its result. The files are what [`send`] writes to its
/// directory, byte for byte.
#[derive(Debug)]
pub struct CallFiles {
    pub files: Vec<(String, Vec<u8>)>,
    pub result: Result<CallSuccess>,
    attempted: bool,
}

impl CallFiles {
    /// Whether an HTTP send was attempted, so the request may have left the
    /// machine and may be billed, whatever came back. `request.json` is
    /// recorded before the token is fetched, so its presence does not say
    /// this: a refused guard, a missing price or a failed token fetch
    /// attempt no send and leave this false.
    pub fn sent(&self) -> bool {
        self.attempted
    }
}

/// [`send`] without a directory: the same guard (with the neutral wording of
/// [`check_budget`], no CLI flag), price lookup, token handling and scrubbing,
/// the files returned in memory — kept even when the call fails.
pub fn call_in_memory(
    opts: &CallOptions<'_>,
    http: &dyn Http,
    tokens: &dyn TokenSource,
) -> CallFiles {
    let mut sink = MemSink::default();
    let sent = transmit(
        &Outgoing {
            target: Target {
                project: opts.project,
                location: opts.location,
                model: opts.model,
            },
            max_usd: opts.max_usd,
            budget: check_budget,
            http,
            tokens,
            body: opts.body,
        },
        &mut sink,
        "",
    );
    CallFiles {
        files: sink.files,
        attempted: sink.posted,
        result: sent.map(|(estimate, request_sha256, response, usage)| CallSuccess {
            request_sha256,
            estimate,
            usage,
            response,
        }),
    }
}

/// Today's UTC date as `YYYY-MM-DD`.
pub fn today_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    civil_date((secs / 86_400) as i64)
}

/// Days since 1970-01-01 to `YYYY-MM-DD` (proleptic Gregorian).
pub fn civil_date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_failure_is_retryable_only_when_a_retry_could_succeed() {
        // The exact first line `call_model` builds for a non-200 answer.
        let answer = |status: u16| {
            format!(
                "some-model answered HTTP {status} (SOMETHING): a message\n(the answer is kept)"
            )
        };
        assert_eq!(answered_status(&answer(429)), Some(429));
        assert_eq!(answered_status(&answer(503)), Some(503));
        assert!(retryable_call_failure(&answer(429)));
        assert!(retryable_call_failure(&answer(503)));

        // A deterministic refusal and a generated-but-unusable answer are
        // not retried with the same body.
        assert!(!retryable_call_failure(&answer(400)));
        assert!(!retryable_call_failure(&answer(403)));
        assert_eq!(answered_status("connection reset by peer"), None);
        // Nothing came back: the batch may be sent again.
        assert!(retryable_call_failure("connection reset by peer"));
        // A 200 whose stream is unusable was answered: settle it.
        assert!(!retryable_call_failure(
            "a stream chunk is not JSON (the stream is saved as response.sse)"
        ));
    }
}

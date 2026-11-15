//! `prompt`, `distill`, `repair`, `send` and `gate`: the lab's commands, as
//! functions over an [`Http`] and a [`TokenSource`] so tests replay recordings
//! and never touch the network.
//!
//! Layout under `--root` (the repository root by default):
//!
//! ```text
//! lab/runs/vN/request.json        the exact body that was sent
//! lab/runs/vN/request.sha256      its hash, for the user's approval record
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
use clarity_core::definitions::{Definitions, SCHEMA};
use clarity_core::gate::{GateResult, gate};
use clarity_core::testset::{load_allowlist, load_cases};
use serde::Serialize;
use serde_json::{Value, json};

use crate::auth::TokenSource;
use crate::cost::{Estimate, Usage, estimate, guard};
use crate::http::{Http, HttpRequest};
use crate::ids::{dropped_unrecorded, missing_required, removed_ids, required_ids};
use crate::request::{
    MODEL, endpoint, extract_output, load_prompt_files, parse_families, render_body,
    render_repair_body, sha256_hex,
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

/// The `send` command's inputs: one prepared body, one output directory.
#[derive(Debug, Clone)]
pub struct SendOptions {
    pub body_path: PathBuf,
    pub out_dir: PathBuf,
    pub max_usd: f64,
    pub project: String,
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

/// The gate over definitions JSON text. A file that does not parse is a gate
/// failure with a report, not an error: the caller still gets the report.
///
/// Around the core's gate, two lab checks over the family ids (T2.1e; the
/// core enforces only 1 to 48 families, not what the prompt demands):
///
/// * every required id of the distill prompt is present — the ids are read
///   from `distill.md` in `prompts` at gate time, and a variant id that
///   starts with a required id covers it, per the prompt's variant rule;
/// * with `previous`, every family id the previous version holds is still
///   covered, unless it is excused by the removal record at `removed` (the
///   shape of `lab/runs/v1/removed.json`, beside the version's run). Without
///   a previous the record is not read, so v1's own record does not weigh in.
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
    let prev_ids: Option<Vec<String>> = prev.as_ref().map(|defs| {
        defs.families
            .iter()
            .map(|family| family.id.clone())
            .collect()
    });
    let removals = if previous.is_some() {
        removed_ids(removed)?
    } else {
        Vec::new()
    };
    match Definitions::from_json(defs_text) {
        Ok(defs) => {
            let ids: Vec<String> = defs.families.iter().map(|f| f.id.clone()).collect();
            let mut result = gate(defs, prev, &allow, &cases);
            let missing = missing_required(&required, &ids);
            if !missing.is_empty() {
                result.failures.push(format!(
                    "{} required family id(s) missing: {} (an id that starts with a \
                     required id counts as it)",
                    missing.len(),
                    missing.join(", ")
                ));
            }
            if let Some(prev_ids) = prev_ids {
                let dropped = dropped_unrecorded(&prev_ids, &ids, &removals);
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
            Ok(result)
        }
        Err(e) => Ok(GateResult {
            passed: false,
            failures: vec![e.to_string()],
            warnings: Vec::new(),
            report: None,
            baseline_recall: None,
        }),
    }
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

/// One `streamGenerateContent` call. On success the raw response text comes
/// back scrubbed; the caller saves it before parsing anything. On a non-200
/// answer the scrubbed body is saved as `{prefix}error.json` under `dir`
/// **before** the error is returned, and the error carries `error.status`,
/// the message and every `details[].fieldViolations` (field and description)
/// in full — T2.3's 400 was diagnosable from none of these because nothing
/// was kept and the message was cut to 300 characters.
fn call_carbon(
    http: &dyn Http,
    tokens: &dyn TokenSource,
    project: &str,
    body: &[u8],
    dir: &Path,
    prefix: &str,
) -> Result<String> {
    let token = tokens.token()?;
    let mut secrets: Vec<&str> = vec![token.expose(), project];
    let credential_values = tokens.scrub_values();
    secrets.extend(credential_values.iter().map(String::as_str));
    let resp = http
        .post(&HttpRequest {
            url: endpoint(project),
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
        write(dir, &name, scrubbed.as_bytes())?;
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
            "Carbon answered HTTP {} ({status}): {}",
            resp.status,
            error("/error/message")
        );
        for (field, description) in field_violations(parsed.as_ref()) {
            msg.push_str(&format!("\n  {field}: {description}"));
        }
        msg.push_str(&format!(
            "\n(the whole scrubbed answer is kept as {})",
            dir.join(&name).display()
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
const ROUND_FILES: [&str; 14] = [
    "request.json",
    "request.sha256",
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
    let wrapped = json!({
        "schema": SCHEMA,
        "version": opts.spec.version,
        "generated_by": MODEL,
        "generated_at": opts.generated_at,
        "families": families,
    });
    let mut text = serde_json::to_string_pretty(&wrapped)?;
    text.push('\n');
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

/// Guard, record the request, send it, and save the stream files under
/// `prefix`: everything `distill`, `repair` and `send` share. A non-200
/// answer saves `{prefix}error.json` (in [`call_carbon`]) and is an error.
fn transmit(
    project: &str,
    max_usd: f64,
    http: &dyn Http,
    tokens: &dyn TokenSource,
    body: &[u8],
    dir: &Path,
    prefix: &str,
) -> Result<(Estimate, String, Value, Usage)> {
    let est = estimate(body.len(), max_output_tokens_of(body)?);
    guard(&est, max_usd)?;
    let sha = sha256_hex(body);
    write(dir, &format!("{prefix}request.json"), body)?;
    write(
        dir,
        &format!("{prefix}request.sha256"),
        format!("{sha}\n").as_bytes(),
    )?;

    let raw = call_carbon(http, tokens, project, body, dir, prefix)?;
    // The raw stream first: whatever happens next, the billed answer is kept.
    write(dir, &format!("{prefix}response.sse"), raw.as_bytes())?;
    let response = merge_stream(&raw)
        .map_err(|e| anyhow::anyhow!("{e} (the stream is saved as {prefix}response.sse)"))?;
    write_json(dir, &format!("{prefix}response.json"), &response)?;
    let usage = Usage::from_metadata(response.get("usageMetadata").unwrap_or(&Value::Null));
    write_json(
        dir,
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
    let (est, sha, response, usage) =
        transmit(&opts.project, opts.max_usd, http, tokens, body, dir, prefix)?;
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

/// The `distill` command: one call, the gate, and `definitions/vN.json` only
/// on a pass. A second call needs `--rerun-approved <sha256>` (the rerun
/// lock) and archives the earlier attempt first; whenever the flag is given,
/// the rendered body's hash must equal it, first run or rerun.
pub fn distill(opts: &RunOptions, http: &dyn Http, tokens: &dyn TokenSource) -> Result<Outcome> {
    let (_defs, dir) = preflight(opts)?;
    let body = render_request(&opts.spec)?;
    lock_rerun(&dir, "", &body, opts.rerun_approved.as_deref(), "distill")?;
    run_call(opts, http, tokens, &body, &dir, "")
}

/// The `repair` command: at most one follow-up call per version, sending the
/// gate's failures back with the previous output — with the same rerun lock.
pub fn repair(opts: &RunOptions, http: &dyn Http, tokens: &dyn TokenSource) -> Result<Outcome> {
    let (_defs, dir) = preflight_repair(opts)?;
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
    lock_rerun(
        &dir,
        "repair.",
        &body,
        opts.rerun_approved.as_deref(),
        "repair",
    )?;
    run_call(opts, http, tokens, &body, &dir, "repair.")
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
        &opts.project,
        opts.max_usd,
        http,
        tokens,
        &body,
        &opts.out_dir,
        "",
    )?;
    Ok(SendOutcome {
        run_dir: opts.out_dir.clone(),
        request_sha256: sha,
        estimate: est,
        usage,
    })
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

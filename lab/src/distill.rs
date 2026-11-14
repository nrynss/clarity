//! `prompt`, `distill`, `repair` and `gate`: the lab's commands, as functions
//! over an [`Http`] and a [`TokenSource`] so tests replay recordings and never
//! touch the network.
//!
//! Layout under `--root` (the repository root by default):
//!
//! ```text
//! lab/runs/vN/request.json        the exact body that was sent
//! lab/runs/vN/request.sha256      its hash, for the user's approval record
//! lab/runs/vN/response.sse        the raw event stream (project id replaced),
//!                                 saved before anything is parsed
//! lab/runs/vN/response.json       the stream merged into one generateContent
//!                                 response
//! lab/runs/vN/usage.json          usageMetadata, estimate and the actual cost
//! lab/runs/vN/gate.json           the gate report
//! lab/runs/vN/repair.*            the same files for the one repair call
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
use crate::request::{
    MODEL, endpoint, extract_output, load_prompt_files, parse_families, render_body,
    render_repair_body, sha256_hex,
};
use crate::secret::scrub;
use crate::stream::merge_stream;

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
pub fn gate_text(
    defs_text: &str,
    previous: Option<&Path>,
    testset: &Path,
    allowlist: &Path,
) -> Result<GateResult> {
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
    match Definitions::from_json(defs_text) {
        Ok(defs) => Ok(gate(defs, prev, &allow, &cases)),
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
    testset: &Path,
    allowlist: &Path,
) -> Result<GateResult> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    gate_text(&text, previous, testset, allowlist)
}

/// One `streamGenerateContent` call. Returns the raw response text with the project
/// id replaced; the caller saves it before parsing anything.
fn call_carbon(
    http: &dyn Http,
    tokens: &dyn TokenSource,
    project: &str,
    body: &[u8],
) -> Result<String> {
    let token = tokens.token()?;
    let secrets = [token.expose(), project];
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
        .map_err(|e| anyhow::anyhow!("{}", scrub(&e.to_string(), &secrets)))?;
    let text = String::from_utf8_lossy(&resp.body).into_owned();
    if resp.status != 200 {
        // An error can also arrive as an array of chunks.
        let parsed: Option<Value> = match serde_json::from_str::<Value>(&text).ok() {
            Some(Value::Array(a)) => a.into_iter().find(|v| v.get("error").is_some()),
            other => other,
        };
        let status = parsed
            .as_ref()
            .and_then(|j| j.pointer("/error/status"))
            .and_then(Value::as_str)
            .unwrap_or("no status");
        let message = parsed
            .as_ref()
            .and_then(|j| j.pointer("/error/message"))
            .and_then(Value::as_str)
            .map(|m| scrub(m, &secrets).chars().take(300).collect::<String>())
            .unwrap_or_default();
        bail!("Carbon answered HTTP {} ({status}): {message}", resp.status);
    }
    Ok(scrub(&text, &[project]).replace(token.expose(), "[redacted]"))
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
    if dir.join("response.sse").exists() || dir.join("response.json").exists() {
        bail!(
            "{} already holds a response: one distill call per version",
            dir.display()
        );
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
    let result = gate_text(
        &text,
        opts.spec.previous.as_deref(),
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

/// Send one body, save the run files under `prefix`, gate the answer.
fn run_call(
    opts: &RunOptions,
    http: &dyn Http,
    tokens: &dyn TokenSource,
    body: &[u8],
    dir: &Path,
    prefix: &str,
) -> Result<Outcome> {
    let est = estimate(body.len(), max_output_tokens_of(body)?);
    guard(&est, opts.max_usd)?;
    let sha = sha256_hex(body);
    write(dir, &format!("{prefix}request.json"), body)?;
    write(
        dir,
        &format!("{prefix}request.sha256"),
        format!("{sha}\n").as_bytes(),
    )?;

    let raw = call_carbon(http, tokens, &opts.project, body)?;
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
/// on a pass.
pub fn distill(opts: &RunOptions, http: &dyn Http, tokens: &dyn TokenSource) -> Result<Outcome> {
    let (_defs, dir) = preflight(opts)?;
    let body = render_request(&opts.spec)?;
    run_call(opts, http, tokens, &body, &dir, "")
}

/// The `repair` command: at most one follow-up call per version, sending the
/// gate's failures back with the previous output.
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
    run_call(opts, http, tokens, &body, &dir, "repair.")
}

fn preflight_repair(opts: &RunOptions) -> Result<(PathBuf, PathBuf)> {
    let v = opts.spec.version;
    let defs = definitions_path(&opts.root, v);
    let dir = run_dir(&opts.root, v);
    if defs.exists() {
        bail!("{} already exists; nothing to repair", defs.display());
    }
    if dir.join("repair.response.sse").exists() || dir.join("repair.response.json").exists() {
        bail!(
            "{} already holds a repair response: at most one repair call",
            dir.display()
        );
    }
    for need in ["request.json", "response.json", "gate.json"] {
        if !dir.join(need).exists() {
            bail!("{} is missing {need}: run `distill` first", dir.display());
        }
    }
    Ok((defs, dir))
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

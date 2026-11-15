//! The distiller: the run's new clusters and the published definitions in,
//! the model's families out. [`LabDistiller`] is built on the lab's library
//! end to end: the lab's prompt files and request renderer (thinking level
//! included), its worst-case estimate, and its `send` path, which streams over
//! the lab's [`Http`] trait with the lab's token handling, scrubbing and
//! run-file layout. The brain adds only the submissions section of the user
//! turn, from a template file (`CLARITY_BRAIN_SUBMISSIONS_PROMPT`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clarity_lab::auth::TokenSource;
use clarity_lab::cost::{Estimate, Usage, estimate};
use clarity_lab::distill::{SendOptions, send};
use clarity_lab::http::Http;
use clarity_lab::request::{
    self, PromptFiles, extract_output, load_prompt_files, parse_families, render_body,
};
use serde::Serialize;
use serde_json::Value;

use crate::config::Config;
use crate::spend::SpendGuard;
use crate::submission::Submission;
use crate::triage::Cluster;

/// The placeholder the submissions template must hold.
pub const SUBMISSIONS_PLACEHOLDER: &str = "{{submissions}}";

/// The files `send` leaves in its directory, in the lab's names
/// (`lab/runs/vN/`). The record keeps whichever exist.
pub const CALL_FILES: [&str; 6] = [
    "request.json",
    "request.sha256",
    "error.json",
    "response.sse",
    "response.json",
    "usage.json",
];

/// One model call, as the run record keeps it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CallRecord {
    /// `distil`, or a triage call's label (T6.3).
    pub label: String,
    /// The prefix of this call's files in the record (`""` for the distil
    /// call, so its files carry the lab's own names).
    pub prefix: String,
    pub model: String,
    /// Whether the request left the machine.
    pub sent: bool,
    pub request_sha256: Option<String>,
    pub estimate: Estimate,
    /// What the call reported; `None` when it was not sent or did not answer.
    pub usage: Option<Usage>,
    /// What the guard was charged: the actual list cost, or the worst case
    /// when a sent call reported no usage.
    pub charged_usd: f64,
    /// The call's files, scrubbed by the lab, keyed by their lab name.
    #[serde(skip)]
    pub files: Vec<(String, Vec<u8>)>,
}

pub struct DistilRequest<'a> {
    /// The version being written.
    pub version: u32,
    /// The published definitions, extended rather than restarted.
    pub current: Option<&'a Value>,
    pub clusters: &'a [Cluster],
    pub submissions: &'a [Submission],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "reason", rename_all = "snake_case")]
pub enum DistilFailure {
    /// The guard refused the call; nothing was sent.
    OverBudget(String),
    /// The call could not be made or was answered with an error.
    Call(String),
    /// The call was answered, but not with usable families.
    Answer(String),
}

pub struct Distillation {
    pub call: Option<CallRecord>,
    pub result: Result<Vec<Value>, DistilFailure>,
}

pub trait Distiller {
    /// The model id, as `generated_by` and the record name it.
    fn model(&self) -> &str;
    fn distil(&self, req: &DistilRequest<'_>, guard: &mut SpendGuard) -> Distillation;
}

/// The distiller on the lab's request path.
pub struct LabDistiller<'a> {
    http: &'a dyn Http,
    tokens: &'a dyn TokenSource,
    project: String,
    model: String,
    prompts: PromptFiles,
    submissions_template: String,
    max_output_tokens: u32,
    work_dir: PathBuf,
}

impl<'a> LabDistiller<'a> {
    /// `work_dir` is scratch space for the lab's `send`, which writes its run
    /// files to a directory; the run collects them into the record.
    ///
    /// The lab's endpoint and price table are fixed to one model at one
    /// location (`clarity_lab::request::{MODEL, LOCATION}`, Carbon at
    /// `global`). Until the lab takes both as parameters (handoff in
    /// `docs/brain.md`), a configuration that names another model or location
    /// is refused here rather than silently sent to the lab's.
    pub fn new(
        cfg: &Config,
        http: &'a dyn Http,
        tokens: &'a dyn TokenSource,
        work_dir: &Path,
    ) -> Result<Self> {
        if cfg.distiller_model != request::MODEL || cfg.location != request::LOCATION {
            bail!(
                "the configured distiller model or location is not the one the lab's \
                 request path calls (clarity_lab::request::MODEL at LOCATION); the lab's \
                 endpoint and price table are fixed until it takes them as parameters \
                 (docs/brain.md, Handoffs)"
            );
        }
        let prompts = load_prompt_files(&cfg.prompts)?;
        let submissions_template =
            std::fs::read_to_string(&cfg.submissions_prompt).with_context(|| {
                format!(
                    "cannot read the submissions prompt {}",
                    cfg.submissions_prompt.display()
                )
            })?;
        if !submissions_template.contains(SUBMISSIONS_PLACEHOLDER) {
            bail!(
                "the submissions prompt {} has no {SUBMISSIONS_PLACEHOLDER} placeholder",
                cfg.submissions_prompt.display()
            );
        }
        Ok(LabDistiller {
            http,
            tokens,
            project: cfg.project.clone(),
            model: cfg.distiller_model.clone(),
            prompts,
            submissions_template,
            max_output_tokens: cfg.max_output_tokens,
            work_dir: work_dir.to_path_buf(),
        })
    }

    /// The exact body the distil call sends for `req`.
    pub fn render(&self, req: &DistilRequest<'_>) -> Result<Vec<u8>> {
        let section = self.submissions_template.replace(
            SUBMISSIONS_PLACEHOLDER,
            &render_submissions(req.clusters, req.submissions)?,
        );
        let files = PromptFiles {
            system: self.prompts.system.clone(),
            user_template: format!("{}\n\n{}", self.prompts.user_template.trim_end(), section),
            schema: self.prompts.schema.clone(),
        };
        render_body(&files, req.version, req.current, self.max_output_tokens)
    }
}

/// The clusters as the model reads them: per submission, its language,
/// channel and the verdict the phone reached, then the redacted text as a
/// JSON string, so nothing in it can pass for prompt structure.
pub fn render_submissions(clusters: &[Cluster], submissions: &[Submission]) -> Result<String> {
    let mut out = String::new();
    for c in clusters {
        out.push_str(&format!(
            "### Cluster `{}` ({} submission{})\n\n",
            c.id,
            c.submission_ids.len(),
            if c.submission_ids.len() == 1 { "" } else { "s" }
        ));
        for (n, id) in c.submission_ids.iter().enumerate() {
            let s = submissions
                .iter()
                .find(|s| &s.id == id)
                .with_context(|| format!("cluster {} names an unknown submission", c.id))?;
            out.push_str(&format!(
                "{}. {} · {} · the phone said {}\n   {}\n",
                n + 1,
                s.lang.code(),
                label(&s.channel)?,
                label(&s.verdict)?,
                serde_json::to_string(&s.text)?
            ));
        }
        out.push('\n');
    }
    Ok(out.trim_end().to_string())
}

/// A unit enum's serde name (`sms`, `ASK`).
fn label(v: &impl Serialize) -> Result<String> {
    Ok(serde_json::to_value(v)?
        .as_str()
        .unwrap_or_default()
        .to_string())
}

fn collect_files(dir: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let mut files = Vec::new();
    for name in CALL_FILES {
        let p = dir.join(name);
        if p.exists() {
            let bytes =
                std::fs::read(&p).with_context(|| format!("cannot read {}", p.display()))?;
            files.push((name.to_string(), bytes));
        }
    }
    Ok(files)
}

impl Distiller for LabDistiller<'_> {
    fn model(&self) -> &str {
        &self.model
    }

    fn distil(&self, req: &DistilRequest<'_>, guard: &mut SpendGuard) -> Distillation {
        let fail = |f| Distillation {
            call: None,
            result: Err(f),
        };
        let body = match self.render(req) {
            Ok(b) => b,
            Err(e) => {
                return fail(DistilFailure::Call(format!(
                    "cannot render the body: {e:#}"
                )));
            }
        };
        let est = estimate(body.len(), self.max_output_tokens);
        let mut call = CallRecord {
            label: "distil".to_string(),
            prefix: String::new(),
            model: self.model.clone(),
            sent: false,
            request_sha256: Some(request::sha256_hex(&body)),
            estimate: est,
            usage: None,
            charged_usd: 0.0,
            files: Vec::new(),
        };
        if let Err(why) = guard.check(&est) {
            return Distillation {
                call: Some(call),
                result: Err(DistilFailure::OverBudget(why)),
            };
        }

        let out_dir = self.work_dir.join("distil");
        let body_path = self.work_dir.join("distil.body.json");
        if let Err(e) =
            std::fs::create_dir_all(&self.work_dir).and_then(|()| std::fs::write(&body_path, &body))
        {
            return fail(DistilFailure::Call(format!(
                "cannot write the body to the work directory: {e}"
            )));
        }
        let sent = send(
            &SendOptions {
                body_path,
                out_dir: out_dir.clone(),
                max_usd: guard.remaining_usd(),
                project: self.project.clone(),
            },
            self.http,
            self.tokens,
        );
        call.files = collect_files(&out_dir).unwrap_or_default();
        call.sent = out_dir.join("request.json").exists();
        let outcome = match sent {
            Ok(o) => o,
            Err(e) => {
                if call.sent {
                    guard.charge_worst_case(&est);
                    call.charged_usd = est.worst_case_usd;
                }
                return Distillation {
                    call: Some(call),
                    result: Err(DistilFailure::Call(format!("{e:#}"))),
                };
            }
        };
        guard.charge(&outcome.usage);
        call.charged_usd = outcome.usage.cost_usd_list;
        call.usage = Some(outcome.usage);
        call.request_sha256 = Some(outcome.request_sha256);
        let result = read_families(&out_dir.join("response.json")).map_err(DistilFailure::Answer);
        Distillation {
            call: Some(call),
            result,
        }
    }
}

/// The families of a merged response the lab saved, through the lab's own
/// output extraction (a clean `STOP` only) and parser.
fn read_families(path: &Path) -> Result<Vec<Value>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read the answer: {e}"))?;
    let response: Value =
        serde_json::from_str(&text).map_err(|e| format!("the saved answer is not JSON: {e}"))?;
    let output = extract_output(&response).map_err(|e| format!("{e:#}"))?;
    parse_families(&output).map_err(|e| format!("{e:#}"))
}

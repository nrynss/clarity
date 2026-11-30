//! The distiller comparison (T6.6 step 3): one submission set, the same
//! approved prompt files and the same published version, sent once per model
//! through the brain's own run ([`run_once`]) with only
//! `CLARITY_BRAIN_DISTILLER_MODEL` changed, and a side-by-side table of what
//! each answer would have done.
//!
//! Nothing here can reach a phone:
//!
//! * the published version is read from a directory (`definitions/`) and a
//!   passing candidate is written beside the run's record under `--out`
//!   (a [`DirPublisher`]), never to Remote Config;
//! * the submission set is read only ([`ReadOnlyStore`]), so every model
//!   sees the same documents and nothing is marked consumed;
//! * triage is [`StageOneTriage`]: the deterministic stage alone (what the
//!   published version already settles FAKE is set aside) and one cluster of
//!   the rest, so both models get the same clusters and no triage model is
//!   called.
//!
//! Each run keeps its own spend guard at `CLARITY_BRAIN_MAX_USD_PER_RUN`, so
//! the comparison's worst case is that ceiling times the number of models.
//! The live form is `clarity-brain compare`; its offline form (`--dry-run`,
//! a recorded answer per model) is what the tests run.

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clarity_core::definitions::Severity;
use clarity_core::testset::{Report, evaluate, load_allowlist, load_cases};
use clarity_core::{Compiled, Definitions, Message, Verdict, assess};
use clarity_lab::auth::TokenSource;
use clarity_lab::distill::wrap;
use clarity_lab::http::Http;
use clarity_lab::ids::required_ids;
use clarity_lab::request::{extract_output, parse_families};
use serde::Serialize;
use serde_json::Value;

use crate::config::Config;
use crate::distiller::LabDistiller;
use crate::merge::merge_over_published;
use crate::publish::DirPublisher;
use crate::record::{DirRecorder, Outcome, RunRecord};
use crate::removed::{Removal, block, load_removals};
use crate::run::{RunSettings, Services, run_once};
use crate::spend::SpendGuard;
use crate::submission::{ReadOnlyStore, Submission, SubmissionStore, accept, dir_store};
use crate::triage::{Cluster, DropReason, Dropped, Triage, TriageOutcome, caught_by};

/// Triage's deterministic stage alone: what the published version already
/// settles FAKE is set aside, the rest is one cluster. No model call, so
/// every model in a comparison distils the same clusters.
pub struct StageOneTriage;

impl Triage for StageOneTriage {
    fn name(&self) -> &str {
        "stage-one"
    }

    fn triage(
        &self,
        submissions: &[Submission],
        current: Option<&Compiled>,
        _guard: &mut SpendGuard,
    ) -> Result<TriageOutcome> {
        let mut out = TriageOutcome::default();
        let mut rest = Vec::new();
        for s in submissions {
            if current.is_some_and(|c| caught_by(c, &s.text)) {
                out.dropped.push(Dropped {
                    id: s.id.clone(),
                    reason: DropReason::AlreadyCaught,
                });
            } else {
                rest.push(s.id.clone());
            }
        }
        if !rest.is_empty() {
            out.clusters.push(Cluster {
                id: "all".to_string(),
                submission_ids: rest,
            });
        }
        Ok(out)
    }
}

/// One model's column of the table.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub model: String,
    /// `passed`, or the outcome's kind when the run did not pass.
    pub verdict: String,
    /// The gate's failures (or the run's reason), verbatim.
    pub failures: Vec<String>,
    /// Required ids the merged candidate covers, of how many.
    pub required_present: Option<(usize, usize)>,
    /// Scored on the merged candidate when it compiles.
    pub real_false_fake: Option<usize>,
    pub en_fake_recall: Option<f64>,
    pub held_out_recall: Option<f64>,
    pub ask_called_fake: Option<usize>,
    /// Submissions the phone left at ASK that the merged candidate settles
    /// FAKE, of how many (the learning loop's own measure).
    pub ask_submissions_now_fake: Option<(usize, usize)>,
    /// Families in the answer, and in the merged candidate.
    pub families_answered: Option<usize>,
    pub families_merged: Option<usize>,
    /// Low, medium, high in the merged candidate.
    pub severity_mix: Option<(usize, usize, usize)>,
    pub prompt_tokens: Option<u64>,
    pub candidate_tokens: Option<u64>,
    pub thought_tokens: Option<u64>,
    pub list_usd: f64,
    pub net_usd: Option<f64>,
    pub wall_secs: f64,
    /// Where the run's record is.
    pub record: String,
}

/// The published version's own scores, the column every model is read
/// against.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Baseline {
    pub version: u32,
    pub families: usize,
    pub real_false_fake: usize,
    pub en_fake_recall: f64,
    pub held_out_recall: Option<f64>,
    pub ask_called_fake: usize,
    pub ask_submissions_now_fake: (usize, usize),
}

/// The whole comparison, as `compare.json` keeps it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comparison {
    pub baseline: Baseline,
    pub rows: Vec<Row>,
}

/// What every row is scored with.
struct Scoring {
    removals: Vec<Removal>,
    published: Value,
    published_version: u32,
    required: Vec<String>,
    allowlist: clarity_core::Allowlist,
    cases: Vec<clarity_core::testset::Case>,
    /// The texts of the accepted ASK submissions.
    ask_texts: Vec<String>,
}

fn en_recall(r: &Report) -> Option<f64> {
    r.by_language.get("en").map(|en| en.fake_recall())
}

fn now_fake(defs: &Compiled, allowlist: &clarity_core::Allowlist, texts: &[String]) -> usize {
    texts
        .iter()
        .filter(|t| {
            assess(
                Some(defs),
                allowlist,
                Message {
                    text: t,
                    sender: None,
                },
            )
            .floor
                == Verdict::Fake
        })
        .count()
}

impl Scoring {
    fn baseline(&self) -> Result<Baseline> {
        let defs = Definitions::from_json(&self.published.to_string())
            .map_err(|e| anyhow::anyhow!("the published version does not load: {e}"))?;
        let families = defs.families.len();
        let compiled = defs
            .compile()
            .map_err(|e| anyhow::anyhow!("the published version does not compile: {e}"))?;
        let r = evaluate(Some(&compiled), &self.allowlist, &self.cases);
        Ok(Baseline {
            version: self.published_version,
            families,
            real_false_fake: r.real_false_fake.len(),
            en_fake_recall: en_recall(&r).unwrap_or(0.0),
            held_out_recall: r.held_out.as_ref().map(|h| h.fake_recall()),
            ask_called_fake: r.ask_called_fake,
            ask_submissions_now_fake: (
                now_fake(&compiled, &self.allowlist, &self.ask_texts),
                self.ask_texts.len(),
            ),
        })
    }

    fn row(&self, model: &str, rec: &RunRecord, record_dir: &Path, wall_secs: f64) -> Row {
        let call = rec.calls.iter().find(|c| c.label == "distil");
        let usage = call.and_then(|c| c.usage);
        let (verdict, failures) = match &rec.outcome {
            Outcome::Published { .. } => ("passed".to_string(), Vec::new()),
            Outcome::GateFailed { failures, .. } => ("gate_failed".to_string(), failures.clone()),
            Outcome::NothingNew { reason } => ("nothing_new".to_string(), vec![reason.clone()]),
            Outcome::OverBudget { reason } => ("over_budget".to_string(), vec![reason.clone()]),
            Outcome::Failed { stage, reason } => (format!("failed({stage})"), vec![reason.clone()]),
        };
        let mut row = Row {
            model: model.to_string(),
            verdict,
            failures,
            required_present: None,
            real_false_fake: None,
            en_fake_recall: None,
            held_out_recall: None,
            ask_called_fake: None,
            ask_submissions_now_fake: None,
            families_answered: None,
            families_merged: None,
            severity_mix: None,
            prompt_tokens: usage.map(|u| u.prompt_tokens),
            candidate_tokens: usage.map(|u| u.candidate_tokens),
            thought_tokens: usage.map(|u| u.thought_tokens),
            list_usd: call.map_or(0.0, |c| c.charged_usd),
            net_usd: usage.map(|u| u.cost_usd_net_of_promo),
            wall_secs,
            record: record_dir.display().to_string(),
        };
        // The answer, from the record, merged exactly as the run merged it.
        let Some(answer) = std::fs::read(record_dir.join("response.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|r| extract_output(&r).ok())
            .and_then(|t| parse_families(&t).ok())
        else {
            return row;
        };
        row.families_answered = Some(answer.len());
        // Blocked and merged exactly as the run does it.
        let (answer, _) = block(answer, &self.removals, "answer");
        let (merged, _) = merge_over_published(Some(&self.published), answer);
        let (merged, _) = block(merged, &self.removals, "published");
        row.families_merged = Some(merged.len());
        let ids: Vec<&str> = merged
            .iter()
            .filter_map(|f| f.get("id").and_then(Value::as_str))
            .collect();
        let covered = self
            .required
            .iter()
            .filter(|r| {
                ids.iter()
                    .any(|id| id == r || id.starts_with(&format!("{r}-")))
            })
            .count();
        row.required_present = Some((covered, self.required.len()));
        // Wrapped as the run wraps it, so it loads exactly as the gate
        // loaded it.
        let Ok(text) = wrap(self.published_version + 1, model, &rec.started_at, merged) else {
            return row;
        };
        let Ok(defs) = Definitions::from_json(&text) else {
            return row;
        };
        let mut mix = (0, 0, 0);
        for f in &defs.families {
            match f.severity {
                Severity::Low => mix.0 += 1,
                Severity::Medium => mix.1 += 1,
                Severity::High => mix.2 += 1,
            }
        }
        row.severity_mix = Some(mix);
        let Ok(compiled) = defs.compile() else {
            return row;
        };
        let r = evaluate(Some(&compiled), &self.allowlist, &self.cases);
        row.real_false_fake = Some(r.real_false_fake.len());
        row.en_fake_recall = en_recall(&r);
        row.held_out_recall = r.held_out.as_ref().map(|h| h.fake_recall());
        row.ask_called_fake = Some(r.ask_called_fake);
        row.ask_submissions_now_fake = Some((
            now_fake(&compiled, &self.allowlist, &self.ask_texts),
            self.ask_texts.len(),
        ));
        row
    }
}

/// The published version in `dir`: its highest `vN.json`.
fn published_in(dir: &Path) -> Result<(u32, Value)> {
    let mut best: Option<(u32, PathBuf)> = None;
    for e in std::fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let p = e?.path();
        let v = p.file_name().and_then(|n| n.to_str()).and_then(|n| {
            n.strip_prefix('v')?
                .strip_suffix(".json")?
                .parse::<u32>()
                .ok()
        });
        if let Some(v) = v
            && best.as_ref().is_none_or(|(b, _)| v > *b)
        {
            best = Some((v, p));
        }
    }
    let (v, p) = best.with_context(|| format!("{} holds no vN.json", dir.display()))?;
    let text = std::fs::read_to_string(&p)?;
    Ok((v, serde_json::from_str(&text)?))
}

/// A file or directory name for a model id.
fn slug(model: &str) -> String {
    model
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// What one comparison runs over.
pub struct CompareSet<'a> {
    /// The models, in the order they are called.
    pub models: &'a [String],
    /// A directory of submission documents, read only.
    pub submissions: &'a Path,
    /// A directory of published versions; the highest `vN.json` is extended.
    pub published: &'a Path,
    /// Where each model's record and held candidate, `compare.json` and
    /// `compare.md` go.
    pub out: &'a Path,
    /// Every run's start time and `generated_at`.
    pub started_at: &'a str,
    /// The answers are recorded replays, not model calls: the records say
    /// so (`dry_run: true`).
    pub dry_run: bool,
}

/// Run the comparison: once per model, in order, each over the same
/// read-only submissions, against the highest published version, recording
/// under `out/<model>/`. `http` and `tokens` are shared by every run (the
/// live transport and ADC, or the dry-run replay).
pub fn compare(
    cfg: &Config,
    set: &CompareSet<'_>,
    http: &dyn Http,
    tokens: &dyn TokenSource,
) -> Result<Comparison> {
    let CompareSet {
        models,
        submissions,
        published,
        out,
        started_at,
        dry_run,
    } = *set;
    if models.is_empty() {
        bail!("name at least one model to compare");
    }
    let (published_version, published_json) = published_in(published)?;
    let accepted: Vec<Submission> = dir_store(submissions)?
        .pending()?
        .iter()
        .filter_map(|raw| accept(raw).ok())
        .collect();
    let scoring = Scoring {
        removals: load_removals(&cfg.removals)?,
        published: published_json,
        published_version,
        required: required_ids(&cfg.prompts)?,
        allowlist: load_allowlist(&cfg.allowlist).map_err(anyhow::Error::msg)?,
        cases: load_cases(&cfg.testset).map_err(anyhow::Error::msg)?,
        ask_texts: accepted
            .iter()
            .filter(|s| s.verdict == Verdict::Ask)
            .map(|s| s.text.clone())
            .collect(),
    };
    let baseline = scoring.baseline()?;
    // Build every model's distiller before the first call (issue #27). A
    // missing list price or an unapproved prompt file is knowable without
    // spending, so the whole comparison is refused up front instead of
    // failing after an earlier model was paid for.
    let prepared: Vec<(Config, LabDistiller<'_>)> = models
        .iter()
        .map(|model| {
            let mut mcfg = cfg.clone();
            mcfg.distiller_model = model.clone();
            LabDistiller::new(&mcfg, http, tokens).map(|distiller| (mcfg, distiller))
        })
        .collect::<Result<_>>()?;
    let mut rows = Vec::new();
    for (model, (mcfg, distiller)) in models.iter().zip(prepared) {
        let dir = out.join(slug(model));
        let store = ReadOnlyStore(dir_store(submissions)?);
        let publisher = DirPublisher {
            seed: Some(published.to_path_buf()),
            dir: dir.join("held"),
        };
        let recorder = DirRecorder {
            root: dir.join("runs"),
        };
        let services = Services {
            store: &store,
            triage: &StageOneTriage,
            distiller: &distiller,
            publisher: &publisher,
            recorder: &recorder,
        };
        let run_id = format!("compare-{}", slug(model));
        let t0 = Instant::now();
        let report = match run_once(
            &mcfg,
            &services,
            &RunSettings {
                run_id: run_id.clone(),
                started_at: started_at.to_string(),
                dry_run,
            },
        ) {
            Ok(report) => report,
            Err(e) => {
                // Keep the rows already paid for. A record that failed after
                // the steps ran still holds the call and its spend, so its row
                // is kept with a status that says the record is missing. The
                // rows go to a distinct partial pair: a failed comparison must
                // never replace an earlier one's complete compare.json and
                // compare.md (issue #27 review).
                if let Some(record) = e.record.as_deref() {
                    let mut row = scoring.row(
                        model,
                        record,
                        &dir.join("runs").join(&run_id),
                        t0.elapsed().as_secs_f64(),
                    );
                    row.verdict = "failed(record)".to_string();
                    row.failures = vec![format!("{e:#}")];
                    rows.push(row);
                }
                if rows.is_empty() {
                    return Err(e).with_context(|| {
                        format!("the comparison stopped at {model} before any row was recorded")
                    });
                }
                let comparison = Comparison { baseline, rows };
                return match write_partial(out, &comparison) {
                    Ok(()) => Err(e).with_context(|| {
                        format!(
                            "the comparison stopped at {model}; the rows already paid for are in {}",
                            out.join("compare.partial.json").display()
                        )
                    }),
                    Err(write_err) => Err(e).context(format!(
                        "the comparison stopped at {model} and its paid rows could not be \
                         written: {write_err:#}"
                    )),
                };
            }
        };
        let wall = t0.elapsed().as_secs_f64();
        rows.push(scoring.row(model, &report.record, &dir.join("runs").join(&run_id), wall));
        // A call that failed or was refused stops the comparison: no later
        // model is called, so a failure never turns into an unapproved
        // extra call. A gate failure is a result, not a failed call.
        if matches!(
            report.record.outcome,
            Outcome::Failed { .. } | Outcome::OverBudget { .. }
        ) {
            break;
        }
    }
    let comparison = Comparison { baseline, rows };
    write_comparison(out, &comparison)?;
    Ok(comparison)
}

/// Write `compare.json` and `compare.md`, the complete pair for a comparison
/// that finished.
fn write_comparison(out: &Path, comparison: &Comparison) -> Result<()> {
    write_pair(out, comparison, "compare.json", "compare.md")
}

/// Write the rows a failed comparison already paid for, beside the complete
/// pair. A failed run never replaces an existing complete comparison.
fn write_partial(out: &Path, comparison: &Comparison) -> Result<()> {
    write_pair(
        out,
        comparison,
        "compare.partial.json",
        "compare.partial.md",
    )
}

fn write_pair(out: &Path, comparison: &Comparison, json_name: &str, md_name: &str) -> Result<()> {
    std::fs::create_dir_all(out)?;
    std::fs::write(
        out.join(json_name),
        serde_json::to_string_pretty(comparison)? + "\n",
    )?;
    std::fs::write(out.join(md_name), table(comparison))?;
    Ok(())
}

fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map_or_else(|| "n/a".to_string(), |v| v.to_string())
}

fn pct(v: Option<f64>) -> String {
    v.map_or_else(|| "n/a".to_string(), |v| format!("{:.1}%", v * 100.0))
}

fn of((a, b): (usize, usize)) -> String {
    format!("{a}/{b}")
}

/// The side-by-side table, Markdown, one column per model after the
/// published version's own.
pub fn table(c: &Comparison) -> String {
    let b = &c.baseline;
    let mut head = format!("| | published v{} |", b.version);
    let mut rule = "|---|---|".to_string();
    for r in &c.rows {
        head.push_str(&format!(" {} |", r.model));
        rule.push_str("---|");
    }
    let mut lines = vec![head, rule];
    let mut line = |label: &str, base: String, f: &dyn Fn(&Row) -> String| {
        let mut l = format!("| {label} | {base} |");
        for r in &c.rows {
            l.push_str(&format!(" {} |", f(r)));
        }
        lines.push(l);
    };
    line("gate", "published".to_string(), &|r| {
        if r.failures.is_empty() {
            r.verdict.clone()
        } else {
            format!(
                "{}: {}",
                r.verdict,
                r.failures.join("; ").replace('|', "\\|").replace('\n', " ")
            )
        }
    });
    line("required ids present", "n/a".to_string(), &|r| {
        opt(r.required_present.map(of))
    });
    line(
        "REAL false FAKEs (must be 0)",
        b.real_false_fake.to_string(),
        &|r| opt(r.real_false_fake),
    );
    line("English FAKE recall", pct(Some(b.en_fake_recall)), &|r| {
        pct(r.en_fake_recall)
    });
    line("held-out FAKE recall", pct(b.held_out_recall), &|r| {
        pct(r.held_out_recall)
    });
    line(
        "ASK cases called FAKE",
        b.ask_called_fake.to_string(),
        &|r| opt(r.ask_called_fake),
    );
    line(
        "ASK submissions now FAKE",
        of(b.ask_submissions_now_fake),
        &|r| opt(r.ask_submissions_now_fake.map(of)),
    );
    line(
        "families (answered / merged)",
        b.families.to_string(),
        &|r| format!("{} / {}", opt(r.families_answered), opt(r.families_merged)),
    );
    line("severity low / medium / high", "".to_string(), &|r| {
        opt(r.severity_mix.map(|(l, m, h)| format!("{l} / {m} / {h}")))
    });
    line(
        "tokens prompt / candidate / thought",
        "".to_string(),
        &|r| {
            format!(
                "{} / {} / {}",
                opt(r.prompt_tokens),
                opt(r.candidate_tokens),
                opt(r.thought_tokens)
            )
        },
    );
    line("list cost (net)", "".to_string(), &|r| {
        format!(
            "US${:.6} ({})",
            r.list_usd,
            r.net_usd
                .map_or("n/a".to_string(), |n| format!("US${n:.6}"))
        )
    });
    line("wall time", "".to_string(), &|r| {
        format!("{:.1} s", r.wall_secs)
    });
    lines.join("\n") + "\n"
}

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};

use clarity_brain::compare::{CompareSet, compare, table};
use clarity_brain::config::{Config, LiveBackends, RollbackConfig, live_backends_from_env};
use clarity_brain::distiller::LabDistiller;
use clarity_brain::dry::{NoCredential, ReplayHttp};
use clarity_brain::identity;
use clarity_brain::publish::{DirPublisher, RemoteConfigPublisher, RollbackRecord, rollback_id};
use clarity_brain::record::{CloudStorageRecorder, DirRecorder, Outcome, RunRecorder};
use clarity_brain::run::{RunSettings, Services, now_unix, rfc3339, run_id, run_once};
use clarity_brain::submission::{FirestoreSubmissionStore, ReadOnlyStore, dir_store};
use clarity_brain::triage::LabTriage;
use clarity_lab::http::ReqwestHttp;

/// Clarity's brain: one run turns new submissions into the next definitions
/// version, gated by clarity-core, and publishes it to Remote Config; a
/// rollback puts the previous version back. Configuration comes from the
/// environment (docs/brain.md, Configuration).
#[derive(Parser)]
#[command(name = "clarity-brain", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// One run, then exit (a Cloud Run job or a scheduler's call).
    ///
    /// Without --dry-run this calls the configured distiller, spends up to
    /// CLARITY_BRAIN_MAX_USD_PER_RUN and publishes to Remote Config.
    Run {
        /// Offline: local fixture files and a recorded model answer. No
        /// network, no credential, nothing outside --out is written.
        #[arg(long)]
        dry_run: bool,
        /// --dry-run: a directory of submission documents (<id>.json).
        #[arg(long, requires = "dry_run")]
        submissions: Option<PathBuf>,
        /// --dry-run: the published versions (vN.json), read only.
        #[arg(long, requires = "dry_run")]
        published: Option<PathBuf>,
        /// --dry-run: the recorded answer the triage call receives (an SSE
        /// stream or a generateContent JSON body).
        #[arg(long, requires = "dry_run")]
        triage_response: Option<PathBuf>,
        /// --dry-run: the recorded model answer every distil call receives
        /// (an SSE stream or a generateContent JSON body).
        #[arg(long, requires = "dry_run")]
        response: Option<PathBuf>,
        /// --dry-run: where the published version and the record go.
        #[arg(long, requires = "dry_run")]
        out: Option<PathBuf>,
    },
    /// The distiller comparison (T6.6): the same submissions, prompt files
    /// and published version, once per --model, through the brain's own
    /// run. Nothing is published: a passing candidate is held under --out.
    /// Without --dry-run each model is called live, each run under
    /// CLARITY_BRAIN_MAX_USD_PER_RUN.
    Compare {
        /// A distiller model to compare; repeat it, in calling order.
        #[arg(long = "model", required = true)]
        models: Vec<String>,
        /// A directory of submission documents (<id>.json), read only.
        #[arg(long)]
        submissions: PathBuf,
        /// The published versions (vN.json): the highest is extended.
        #[arg(long)]
        published: PathBuf,
        /// Where the records, the held candidates and compare.md go.
        #[arg(long)]
        out: PathBuf,
        /// Offline: each model answered by its recorded --response.
        #[arg(long)]
        dry_run: bool,
        /// --dry-run: MODEL=PATH, the recorded answer for one model (an SSE
        /// stream or a generateContent JSON body); one per --model.
        #[arg(long = "response", requires = "dry_run")]
        responses: Vec<String>,
    },
    /// Put the previous Remote Config version back, in one step, and record
    /// who did it and why.
    Rollback {
        /// Who is rolling back: an account or role, never an e-mail.
        #[arg(long)]
        by: String,
        /// Why the rollback is happening; kept in the record.
        #[arg(long)]
        why: String,
    },
}

fn need(flag: &str, v: Option<PathBuf>) -> Result<PathBuf> {
    v.with_context(|| format!("--dry-run needs --{flag}"))
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Run {
            dry_run,
            submissions,
            published,
            triage_response,
            response,
            out,
        } => {
            let cfg = Config::from_env()?;
            run_command(
                &cfg,
                dry_run,
                submissions,
                published,
                triage_response,
                response,
                out,
            )
        }
        Command::Compare {
            models,
            submissions,
            published,
            out,
            dry_run,
            responses,
        } => {
            let cfg = Config::from_env()?;
            let started_at = rfc3339(now_unix());
            let set = CompareSet {
                models: &models,
                submissions: &submissions,
                published: &published,
                out: &out,
                started_at: &started_at,
                dry_run,
            };
            let comparison = if dry_run {
                let mut answers = Vec::new();
                for m in &models {
                    let path = responses
                        .iter()
                        .find_map(|r| r.strip_prefix(m.as_str())?.strip_prefix('='))
                        .with_context(|| format!("--dry-run needs --response {m}=PATH"))?;
                    let body =
                        std::fs::read(path).with_context(|| format!("cannot read {path}"))?;
                    answers.push((m.as_str(), 200, body));
                }
                let http = ReplayHttp::by_model(answers);
                compare(&cfg, &set, &http, &NoCredential)?
            } else {
                if !responses.is_empty() {
                    bail!("--response is a --dry-run flag");
                }
                let http = ReqwestHttp::new()?;
                let tokens = identity::adc(&http)?;
                compare(&cfg, &set, &http, tokens.as_ref())?
            };
            print!("{}", table(&comparison));
            Ok(ExitCode::SUCCESS)
        }
        Command::Rollback { by, why } => rollback_command(&by, &why),
    }
}

fn run_command(
    cfg: &Config,
    dry_run: bool,
    submissions: Option<PathBuf>,
    published: Option<PathBuf>,
    triage_response: Option<PathBuf>,
    response: Option<PathBuf>,
    out: Option<PathBuf>,
) -> Result<ExitCode> {
    let started_at = rfc3339(now_unix());
    let settings = RunSettings {
        run_id: run_id(&started_at),
        started_at,
        dry_run,
    };

    let report = if dry_run {
        let submissions = need("submissions", submissions)?;
        let published = need("published", published)?;
        let triage_answer = need("triage-response", triage_response)?;
        let response = need("response", response)?;
        let out = need("out", out)?;
        let body = std::fs::read(&response)
            .with_context(|| format!("cannot read {}", response.display()))?;
        let triage_body = std::fs::read(&triage_answer)
            .with_context(|| format!("cannot read {}", triage_answer.display()))?;
        // The dry run makes two model calls, the triage's and the distiller's,
        // each answered by its own recorded response. The replay routes by
        // stage as well as model, so one model in both roles still gets
        // --triage-response for triage and --response for distil (#37).
        let http = ReplayHttp::by_stage(
            cfg.triage_model.as_str(),
            triage_body,
            cfg.distiller_model.as_str(),
            body,
        );
        let tokens = NoCredential;
        let triage = LabTriage::new(cfg, &http, &tokens)?;
        let distiller = LabDistiller::new(cfg, &http, &tokens)?;
        let store = ReadOnlyStore(dir_store(&submissions)?);
        let publisher = DirPublisher {
            seed: Some(published),
            dir: out.join("published"),
        };
        let recorder = DirRecorder {
            root: out.join("runs"),
        };
        let services = Services {
            store: &store,
            triage: &triage,
            distiller: &distiller,
            publisher: &publisher,
            recorder: &recorder,
        };
        run_once(cfg, &services, &settings)?
    } else {
        if submissions.is_some()
            || published.is_some()
            || triage_response.is_some()
            || response.is_some()
            || out.is_some()
        {
            bail!(
                "--submissions, --published, --triage-response, --response and --out are --dry-run flags"
            );
        }
        // The live run's backends, selected before any network or credential
        // is touched: the cloud pair (Firestore submissions, Cloud Storage
        // records) when the cloud configuration is complete, else the
        // directory pair. Cloud takes precedence when both are complete —
        // the deployed job sets the cloud variables — so a live run that
        // can reach the real queue never quietly reads a directory instead;
        // neither being complete is a refusal naming both.
        let backends = live_backends_from_env()?;
        let http = ReqwestHttp::new()?;
        let tokens = identity::adc(&http)?;
        let triage = LabTriage::new(cfg, &http, tokens.as_ref())?;
        let distiller = LabDistiller::new(cfg, &http, tokens.as_ref())?;
        let publisher =
            RemoteConfigPublisher::new(&cfg.project, &cfg.remote_config, &http, tokens.as_ref());
        match backends {
            LiveBackends::Cloud(cloud) => {
                let store = FirestoreSubmissionStore::new(
                    &cloud.project,
                    &cloud.firestore_collection,
                    &cloud.consumed_collection,
                    &http,
                    tokens.as_ref(),
                );
                let recorder = CloudStorageRecorder::new(
                    &cloud.storage_bucket,
                    &cloud.record_prefix,
                    &http,
                    tokens.as_ref(),
                );
                let services = Services {
                    store: &store,
                    triage: &triage,
                    distiller: &distiller,
                    publisher: &publisher,
                    recorder: &recorder,
                };
                run_once(cfg, &services, &settings)?
            }
            LiveBackends::Local(local) => {
                let store = dir_store(&local.submissions_dir)?;
                let recorder = DirRecorder {
                    root: local.record_dir,
                };
                let services = Services {
                    store: &store,
                    triage: &triage,
                    distiller: &distiller,
                    publisher: &publisher,
                    recorder: &recorder,
                };
                run_once(cfg, &services, &settings)?
            }
        }
    };

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "run_id": report.record.run_id,
            "record": report.location,
            "outcome": printed(&report.record.outcome),
            "spend": report.record.spend,
        }))?
    );
    Ok(match report.record.outcome {
        Outcome::Published { .. } | Outcome::NothingNew { .. } => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    })
}

/// What a run prints: the outcome's kind, and the version or stage, never its
/// free-text reason. A reason can name a family id or quote text the model
/// wrote; the record holds it, and the record's location is printed here so a
/// diagnosis can read it there (issue #34).
fn printed(outcome: &Outcome) -> serde_json::Value {
    use serde_json::json;
    match outcome {
        Outcome::Published { version, target } => {
            json!({"kind": "published", "version": version, "target": target})
        }
        Outcome::GateFailed { version, .. } => json!({"kind": "gate_failed", "version": version}),
        Outcome::NothingNew { .. } => json!({"kind": "nothing_new"}),
        Outcome::OverBudget { .. } => json!({"kind": "over_budget"}),
        Outcome::Failed { stage, .. } => json!({"kind": "failed", "stage": stage}),
    }
}

/// Who rolled back: a name or role, never an e-mail. A record is committed to
/// the repository.
fn checked_by(by: &str) -> Result<&str> {
    let by = by.trim();
    if by.is_empty() {
        bail!("--by must name who is rolling back (an account or role)");
    }
    if by.contains('@') {
        bail!("--by must name an account or role, not an e-mail address");
    }
    if by.chars().any(char::is_control) {
        bail!("--by must not hold control characters");
    }
    Ok(by)
}

fn checked_why(why: &str) -> Result<&str> {
    let why = why.trim();
    if why.is_empty() {
        bail!("--why must say why the rollback is happening");
    }
    if why.chars().any(char::is_control) {
        bail!("--why must not hold control characters");
    }
    Ok(why)
}

fn rollback_command(by: &str, why: &str) -> Result<ExitCode> {
    let by = checked_by(by)?;
    let why = checked_why(why)?;
    // A rollback needs no model, prompt, test set or budget: only the project,
    // the two parameters and where the record goes.
    let cfg = RollbackConfig::from_env()?;
    let http = ReqwestHttp::new()?;
    let tokens = identity::adc(&http)?;
    let publisher =
        RemoteConfigPublisher::new(&cfg.project, &cfg.remote_config, &http, tokens.as_ref());
    let receipt = publisher.rollback()?;

    // The write is done; the record is written only now, so a record never
    // claims a rollback that did not happen.
    let at = rfc3339(now_unix());
    let record = RollbackRecord::new(&at, by, why, &receipt);
    let id = rollback_id(&at);
    let recorder = DirRecorder {
        root: cfg.record_dir,
    };
    let files = record
        .files(&receipt.text)
        .context("cannot render the rollback record")?;
    let location = recorder.record(&id, &files).with_context(|| {
        format!(
            "the rollback from v{} to v{} was applied, but its record could not be written",
            receipt.from, receipt.to
        )
    })?;

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "rollback_id": id,
            "record": location,
            "target": receipt.target,
            "from": receipt.from,
            "to": receipt.to,
            "restored_bytes": receipt.restored_bytes,
        }))?
    );
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rollback_needs_a_name_and_a_reason_and_no_email() {
        assert_eq!(checked_by(" release-owner ").unwrap(), "release-owner");
        assert_eq!(
            checked_by("the on-call engineer").unwrap(),
            "the on-call engineer"
        );
        assert!(checked_by("   ").is_err(), "an empty --by is refused");
        assert!(
            checked_by("someone@mail.example").is_err(),
            "an e-mail is refused: records are committed"
        );
        assert!(checked_by("line\nbreak").is_err());

        assert_eq!(
            checked_why("a family fired on genuine messages").unwrap(),
            "a family fired on genuine messages"
        );
        assert!(checked_why("  ").is_err(), "an empty --why is refused");
        assert!(checked_why("tab\there").is_err());
    }
}

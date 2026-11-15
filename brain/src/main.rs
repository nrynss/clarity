use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};

use clarity_brain::config::{Config, LocalBackends};
use clarity_brain::distiller::LabDistiller;
use clarity_brain::dry::{NoCredential, ReplayHttp};
use clarity_brain::identity;
use clarity_brain::publish::DirPublisher;
use clarity_brain::record::{DirRecorder, Outcome};
use clarity_brain::run::{RunReport, RunSettings, Services, now_unix, rfc3339, run_id, run_once};
use clarity_brain::submission::{ReadOnlyStore, dir_store};
use clarity_brain::triage::PassThroughTriage;
use clarity_lab::http::ReqwestHttp;

/// Clarity's brain: one run turns new submissions into the next definitions
/// version, gated by clarity-core. Configuration comes from the environment
/// (docs/brain.md, Configuration).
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
    /// Without --dry-run this calls the configured distiller and spends up to
    /// CLARITY_BRAIN_MAX_USD_PER_RUN.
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
        /// --dry-run: the recorded model answer every call receives (an SSE
        /// stream or a generateContent JSON body).
        #[arg(long, requires = "dry_run")]
        response: Option<PathBuf>,
        /// --dry-run: where the published version and the record go.
        #[arg(long, requires = "dry_run")]
        out: Option<PathBuf>,
    },
}

fn need(flag: &str, v: Option<PathBuf>) -> Result<PathBuf> {
    v.with_context(|| format!("--dry-run needs --{flag}"))
}

fn run_with(
    cfg: &Config,
    services: &Services<'_>,
    settings: &RunSettings,
    work: &Path,
) -> Result<RunReport> {
    let report = run_once(cfg, services, settings);
    // Scratch for the lab's send; its files are in the record now.
    let _ = std::fs::remove_dir_all(work);
    report
}

fn run(cli: Cli) -> Result<ExitCode> {
    let Command::Run {
        dry_run,
        submissions,
        published,
        response,
        out,
    } = cli.command;
    let cfg = Config::from_env()?;
    let started_at = rfc3339(now_unix());
    let settings = RunSettings {
        run_id: run_id(&started_at),
        started_at,
        dry_run,
    };

    let report = if dry_run {
        let submissions = need("submissions", submissions)?;
        let published = need("published", published)?;
        let response = need("response", response)?;
        let out = need("out", out)?;
        let body = std::fs::read(&response)
            .with_context(|| format!("cannot read {}", response.display()))?;
        let http = ReplayHttp::new(200, body);
        let tokens = NoCredential;
        let work = out.join("work").join(&settings.run_id);
        let distiller = LabDistiller::new(&cfg, &http, &tokens, &work)?;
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
            triage: &PassThroughTriage,
            distiller: &distiller,
            publisher: &publisher,
            recorder: &recorder,
        };
        let r = run_with(&cfg, &services, &settings, &work)?;
        let _ = std::fs::remove_dir(out.join("work"));
        r
    } else {
        if submissions.is_some() || published.is_some() || response.is_some() || out.is_some() {
            bail!("--submissions, --published, --response and --out are --dry-run flags");
        }
        let local = LocalBackends::from_env()?;
        let http = ReqwestHttp::new()?;
        let tokens = identity::adc(&http)?;
        let work = std::env::temp_dir()
            .join("clarity-brain")
            .join(&settings.run_id);
        let distiller = LabDistiller::new(&cfg, &http, tokens.as_ref(), &work)?;
        let store = dir_store(&local.submissions_dir)?;
        let publisher = DirPublisher {
            seed: None,
            dir: local.publish_dir,
        };
        let recorder = DirRecorder {
            root: local.record_dir,
        };
        let services = Services {
            store: &store,
            triage: &PassThroughTriage,
            distiller: &distiller,
            publisher: &publisher,
            recorder: &recorder,
        };
        run_with(&cfg, &services, &settings, &work)?
    };

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "run_id": report.record.run_id,
            "record": report.location,
            "outcome": report.record.outcome,
            "spend": report.record.spend,
        }))?
    );
    Ok(match report.record.outcome {
        Outcome::Published { .. } | Outcome::NothingNew { .. } => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    })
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

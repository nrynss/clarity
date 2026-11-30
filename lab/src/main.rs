use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};

use clarity_lab::auth::{AdcTokens, Credentials};
use clarity_lab::distill::{
    self, Outcome, RequestSpec, RunOptions, gate_file, render_request, run_dir, today_utc,
};
use clarity_lab::http::ReqwestHttp;
use clarity_lab::request::{self, DEFAULT_MAX_OUTPUT_TOKENS, sha256_hex};
use clarity_lab::tune::{self, Slice, TuneOptions};

/// Clarity's lab: writes scam definitions with gemini-4-carbon and gates them.
///
/// Live commands need `source tools/env.sh` first (ADC and the project come
/// from the environment). `prompt` and `gate` are offline.
#[derive(Parser)]
#[command(name = "clarity-lab", version)]
struct Cli {
    /// Repository root: definitions/, lab/runs/ and testset/ live under it.
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,
    /// Directory holding distill.md, families.schema.json and optionally
    /// system.md. Default: <root>/lab/prompts.
    #[arg(long, global = true)]
    prompts: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Request {
    /// Definitions version to write.
    #[arg(long)]
    version: u32,
    /// An earlier definitions file to extend, and to compare recall against.
    #[arg(long)]
    previous: Option<PathBuf>,
    /// Output token cap, thinking included (the streaming ceiling).
    #[arg(long, default_value_t = DEFAULT_MAX_OUTPUT_TOKENS)]
    max_output_tokens: u32,
}

#[derive(Args)]
struct GateInputs {
    /// Test set (JSON lines). Default: <root>/testset/messages.jsonl.
    #[arg(long)]
    testset: Option<PathBuf>,
    /// Allowlist. Default: <root>/testset/allowlist.json.
    #[arg(long)]
    allowlist: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Print the exact request body `distill` would send, for approval.
    /// Its SHA-256 goes to stderr.
    Prompt(Request),
    /// One Carbon call, then the gate; writes definitions/vN.json only if the
    /// gate passes.
    Distill {
        #[command(flatten)]
        request: Request,
        /// Refuse to send if the worst-case cost estimate exceeds this (USD).
        #[arg(long)]
        max_usd: f64,
        /// The rerun lock: send only if the newly rendered body's sha256
        /// equals this (the user's approval) — first run or rerun. An earlier
        /// attempt under lab/runs/vN/ is archived, not overwritten.
        #[arg(long)]
        rerun_approved: Option<String>,
        #[command(flatten)]
        gate: GateInputs,
    },
    /// At most one follow-up call that sends the gate's failures back. Only
    /// on the user's say-so, which --user-approved records.
    Repair {
        #[arg(long)]
        version: u32,
        /// An earlier definitions file to compare against. Optional: by
        /// default the repair reuses the previous version its distill run
        /// recorded, so the same checks run without repeating the flag.
        #[arg(long)]
        previous: Option<PathBuf>,
        #[arg(long)]
        max_usd: f64,
        /// Required: the user has said to spend on a repair call.
        #[arg(long)]
        user_approved: bool,
        /// The same binding as distill: send only if the newly rendered
        /// repair body's sha256 equals this, first run or rerun.
        #[arg(long)]
        rerun_approved: Option<String>,
        #[command(flatten)]
        gate: GateInputs,
    },
    /// Stream one prepared body (a probe) to the same endpoint: same guard,
    /// token handling and scrubbing as distill, run files under --out, no
    /// gate.
    Send {
        /// A prepared request body file.
        #[arg(long)]
        body: PathBuf,
        /// Directory to save request.json, request.sha256 and the answer
        /// into. Must not already hold a request.
        #[arg(long)]
        out: PathBuf,
        /// Refuse to send if the worst-case cost estimate exceeds this (USD).
        #[arg(long)]
        max_usd: f64,
    },
    /// The verdict prompt over the English test set on the app's cloud model
    /// (never Carbon), scored after finalize. Only cases the engine routes to
    /// the model are sent. Run files under lab/runs/tune/<run-id>/.
    Tune {
        /// Name of this run's directory; an existing one is never re-sent.
        #[arg(long)]
        run_id: String,
        /// tune (en-NNN), held-out (en-h-NNN, once, at the end) or all.
        #[arg(long, default_value = "tune")]
        slice: Slice,
        /// Refuse to send if the run's worst-case cost exceeds this (USD).
        #[arg(long)]
        max_usd: Option<f64>,
        /// Stop sending once the recorded spend of all tune runs plus the
        /// next call's worst case would pass this (USD).
        #[arg(long, default_value_t = tune::TASK_BUDGET_USD)]
        budget_usd: f64,
        /// Calls in flight at once.
        #[arg(long, default_value_t = 4)]
        concurrency: usize,
        /// Thinking level sent in generationConfig.thinkingConfig.
        #[arg(long, default_value = tune::THINKING_LEVEL)]
        thinking: String,
        /// Definitions. Default: <root>/definitions/v1.json.
        #[arg(long)]
        definitions: Option<PathBuf>,
        /// Plan and score offline (engine only): no token, no call, no files.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        gate: GateInputs,
    },
    /// The gate alone: a JSON report on stdout; exit 1 if it fails. It also
    /// demands the required ids of the distill prompt (from --prompts) and,
    /// with --previous, the family ids of the previous version — unless
    /// excused by the removal record beside the run:
    /// <root>/lab/runs/vN/removed.json for a file named vN.json.
    Gate {
        /// A definitions file.
        file: PathBuf,
        #[arg(long)]
        previous: Option<PathBuf>,
        #[command(flatten)]
        gate: GateInputs,
    },
}

fn project() -> Result<String> {
    match std::env::var("CLARITY_GCP_PROJECT") {
        Ok(p) if !p.is_empty() => Ok(p),
        _ => bail!("CLARITY_GCP_PROJECT is not set; run `source tools/env.sh` first"),
    }
}

/// The removal record beside the run of a definitions file named `vN.json`:
/// `<root>/lab/runs/vN/removed.json`, the v1 precedent's place. A file with
/// any other name has no record by default, which fails a dropped family id —
/// it never passes one.
fn removed_beside_the_run(root: &Path, file: &Path) -> Option<PathBuf> {
    let stem = file.file_stem()?.to_str()?;
    let version = stem.strip_prefix('v')?.parse::<u32>().ok()?;
    Some(run_dir(root, version).join("removed.json"))
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let root = cli.root;
    let prompts = cli
        .prompts
        .unwrap_or_else(|| root.join("lab").join("prompts"));
    let testset_of = |g: &GateInputs| {
        g.testset
            .clone()
            .unwrap_or_else(|| root.join("testset").join("messages.jsonl"))
    };
    let allowlist_of = |g: &GateInputs| {
        g.allowlist
            .clone()
            .unwrap_or_else(|| root.join("testset").join("allowlist.json"))
    };
    let spec_of = |r: &Request| RequestSpec {
        prompts: prompts.clone(),
        version: r.version,
        previous: r.previous.clone(),
        max_output_tokens: r.max_output_tokens,
    };

    match cli.command {
        Command::Prompt(r) => {
            let body = render_request(&spec_of(&r))?;
            std::io::stdout().write_all(&body)?;
            eprintln!("\nsha256 {}", sha256_hex(&body));
            Ok(ExitCode::SUCCESS)
        }
        Command::Distill {
            request,
            max_usd,
            rerun_approved,
            gate,
        } => {
            let opts = RunOptions {
                spec: spec_of(&request),
                root: root.clone(),
                max_usd,
                testset: testset_of(&gate),
                allowlist: allowlist_of(&gate),
                project: project()?,
                generated_at: today_utc(),
                rerun_approved,
            };
            let http = ReqwestHttp::new()?;
            let tokens = AdcTokens {
                http: &http,
                creds: Credentials::from_env()?,
            };
            report(distill::distill(&opts, &http, &tokens)?)
        }
        Command::Repair {
            version,
            previous,
            max_usd,
            user_approved,
            rerun_approved,
            gate,
        } => {
            if !user_approved {
                bail!(
                    "repair spends on Carbon again: pass --user-approved once the user has said so"
                );
            }
            let opts = RunOptions {
                spec: RequestSpec {
                    prompts: prompts.clone(),
                    version,
                    previous,
                    max_output_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
                },
                root: root.clone(),
                max_usd,
                testset: testset_of(&gate),
                allowlist: allowlist_of(&gate),
                project: project()?,
                generated_at: today_utc(),
                rerun_approved,
            };
            let http = ReqwestHttp::new()?;
            let tokens = AdcTokens {
                http: &http,
                creds: Credentials::from_env()?,
            };
            report(distill::repair(&opts, &http, &tokens)?)
        }
        Command::Send { body, out, max_usd } => {
            let opts = distill::SendOptions {
                body_path: body,
                out_dir: out,
                max_usd,
                project: project()?,
                location: request::LOCATION.to_string(),
                model: request::MODEL.to_string(),
            };
            let http = ReqwestHttp::new()?;
            let tokens = AdcTokens {
                http: &http,
                creds: Credentials::from_env()?,
            };
            let outcome = distill::send(&opts, &http, &tokens)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&outcome).context("cannot render the outcome")?
            );
            eprintln!("saved the run files under {}", outcome.run_dir.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Tune {
            run_id,
            slice,
            max_usd,
            budget_usd,
            concurrency,
            thinking,
            definitions,
            dry_run,
            gate,
        } => {
            let mut opts = TuneOptions {
                root: root.clone(),
                run_id,
                slice,
                definitions: definitions
                    .unwrap_or_else(|| root.join("definitions").join("v1.json")),
                testset: testset_of(&gate),
                allowlist: allowlist_of(&gate),
                max_usd: max_usd.unwrap_or(0.0),
                budget_usd,
                concurrency,
                thinking_level: thinking,
                project: String::new(),
                max_retries: 5,
                retry_base: std::time::Duration::from_secs(2),
            };
            if dry_run {
                let d = tune::dry_run(&opts)?;
                println!("{}", serde_json::to_string_pretty(&d)?);
                return Ok(ExitCode::SUCCESS);
            }
            if max_usd.is_none() {
                bail!("--max-usd is required for a live tune run");
            }
            opts.project = project()?;
            let http = ReqwestHttp::new()?;
            let tokens = AdcTokens {
                http: &http,
                creds: Credentials::from_env()?,
            };
            let summary = tune::run(&opts, &http, &tokens)?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
            eprintln!(
                "run {}: {} sent, ${:.4} this run, ${:.4} of ${:.2} in all",
                summary.run_id,
                summary.sent,
                summary.cost_usd,
                summary.total_spend_usd,
                summary.budget_usd
            );
            Ok(if summary.aborted.is_some() {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            })
        }
        Command::Gate {
            file,
            previous,
            gate,
        } => {
            let result = gate_file(
                &file,
                previous.as_deref(),
                &prompts,
                removed_beside_the_run(&root, &file).as_deref(),
                &testset_of(&gate),
                &allowlist_of(&gate),
            )?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(if result.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
    }
}

/// Print the outcome (no credential is in it) and map pass/fail to the exit
/// code.
fn report(outcome: Outcome) -> Result<ExitCode> {
    println!(
        "{}",
        serde_json::to_string_pretty(&outcome).context("cannot render the outcome")?
    );
    if outcome.passed {
        if let Some(p) = &outcome.definitions_path {
            eprintln!("wrote {}", p.display());
        }
        Ok(ExitCode::SUCCESS)
    } else {
        eprintln!(
            "the gate failed: definitions/v{}.json not written; report in {}",
            outcome.version,
            outcome.run_dir.display()
        );
        Ok(ExitCode::FAILURE)
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

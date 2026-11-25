//! The brain's one typed configuration, read from the environment once at
//! start. Nothing here has a default that names a project, a model, a
//! location or a credential: every such value comes from the deployment
//! (AGENTS.md, Credentials and guideline 7), and a missing or malformed one
//! fails the start with the variable's name and what it is for. Values are
//! never echoed in an error: a project id is configuration, not output.
//!
//! Credentials are not configuration. The brain uses Application Default
//! Credentials: the runtime's service identity on Cloud Run, or the file
//! `GOOGLE_APPLICATION_CREDENTIALS` names on a desktop (see
//! [`crate::identity`]).

use std::fmt;
use std::path::PathBuf;

use clarity_lab::request::{PROMPT_FILE, SCHEMA_FILE, SYSTEM_FILE, sha256_hex};

/// Every variable [`Config`] reads, with what it is for. `docs/brain.md`
/// lists the same set.
pub const VARS: [(&str, &str); 14] = [
    (
        PROJECT,
        "the GCP project the models are billed to (from the active gcloud configuration)",
    ),
    (LOCATION, "the Vertex AI location of the models"),
    (DISTILLER_MODEL, "the model id that writes families"),
    (
        TRIAGE_MODEL,
        "the model id that triages and clusters submissions",
    ),
    (
        RC_PACK_PARAMETER,
        "the Remote Config parameter that holds the definitions pack",
    ),
    (
        RC_VERSION_PARAMETER,
        "the Remote Config parameter that holds the pack's version number",
    ),
    (MAX_USD_PER_RUN, "the run's cost ceiling in US dollars"),
    (
        MAX_OUTPUT_TOKENS,
        "the output cap of one model call, thinking included",
    ),
    (
        MAX_SUBMISSIONS_PER_RUN,
        "how many pending submissions one run takes, oldest first",
    ),
    (
        PROMPTS,
        "the directory holding distill.md, families.schema.json and system.md",
    ),
    (
        SUBMISSIONS_PROMPT,
        "the brain's submissions section, with a {{submissions}} placeholder",
    ),
    (TESTSET, "the gate's labelled test set (JSON lines)"),
    (ALLOWLIST, "the gate's allowlist"),
    (
        REMOVALS,
        "the runs directory whose */removed.json are the user's removal records",
    ),
];

pub const PROJECT: &str = "CLARITY_GCP_PROJECT";
pub const LOCATION: &str = "CLARITY_BRAIN_LOCATION";
pub const DISTILLER_MODEL: &str = "CLARITY_BRAIN_DISTILLER_MODEL";
pub const TRIAGE_MODEL: &str = "CLARITY_BRAIN_TRIAGE_MODEL";
pub const RC_PACK_PARAMETER: &str = "CLARITY_BRAIN_RC_PACK_PARAMETER";
pub const RC_VERSION_PARAMETER: &str = "CLARITY_BRAIN_RC_VERSION_PARAMETER";
pub const MAX_USD_PER_RUN: &str = "CLARITY_BRAIN_MAX_USD_PER_RUN";
pub const MAX_OUTPUT_TOKENS: &str = "CLARITY_BRAIN_MAX_OUTPUT_TOKENS";
pub const MAX_SUBMISSIONS_PER_RUN: &str = "CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN";
pub const PROMPTS: &str = "CLARITY_BRAIN_PROMPTS";
pub const SUBMISSIONS_PROMPT: &str = "CLARITY_BRAIN_SUBMISSIONS_PROMPT";
pub const TESTSET: &str = "CLARITY_BRAIN_TESTSET";
pub const ALLOWLIST: &str = "CLARITY_BRAIN_ALLOWLIST";
pub const REMOVALS: &str = "CLARITY_BRAIN_REMOVALS";

/// The directory backends a live `run` falls back to when the cloud
/// configuration is not complete; the cloud pair below takes precedence when
/// it is. The publisher is Remote Config, so there is no publish directory
/// here. `--dry-run` takes its directories from flags instead, and the
/// `rollback` command keeps reading `RECORD_DIR` for its record on every
/// configuration.
pub const LOCAL_VARS: [(&str, &str); 2] = [
    (
        SUBMISSIONS_DIR,
        "a directory of submission documents, one <id>.json each",
    ),
    (
        RECORD_DIR,
        "the directory run and rollback records are written under, one per run",
    ),
];

pub const SUBMISSIONS_DIR: &str = "CLARITY_BRAIN_SUBMISSIONS_DIR";
pub const RECORD_DIR: &str = "CLARITY_BRAIN_RECORD_DIR";

/// The cloud backends a live `run` selects when their configuration is
/// complete: T6.2a's `FirestoreSubmissionStore` and `CloudStorageRecorder`.
/// Backend-scoped like `LOCAL_VARS`, not part of `VARS`: `--dry-run` needs
/// none of them. `RECORD_PREFIX` alone is optional (empty by default); with
/// the other three, and the project, the cloud configuration is complete.
pub const CLOUD_VARS: [(&str, &str); 4] = [
    (
        FIRESTORE_COLLECTION,
        "the Firestore collection the phones' submissions are written to",
    ),
    (
        CONSUMED_COLLECTION,
        "the Firestore collection holding one consumed marker per submission id",
    ),
    (
        STORAGE_BUCKET,
        "the Cloud Storage bucket run records are written to",
    ),
    (
        RECORD_PREFIX,
        "an optional object-name prefix in front of each run record, empty by default",
    ),
];

// The cloud backends' own variables (T6.2a's constants), named here so the
// selection and the configuration table can list them; the backends keep
// their definitions, so each name is spelled once in the crate.
pub const FIRESTORE_COLLECTION: &str = crate::submission::FIRESTORE_COLLECTION;
pub const CONSUMED_COLLECTION: &str = crate::submission::CONSUMED_COLLECTION;
pub const STORAGE_BUCKET: &str = crate::record::STORAGE_BUCKET;
pub const RECORD_PREFIX: &str = crate::record::RECORD_PREFIX;

/// Model calls never ask for more than the streaming ceiling (research/carbon.md,
/// question 4): a larger cap would only inflate the worst case.
pub const MAX_OUTPUT_TOKENS_CEILING: u32 = clarity_lab::request::DEFAULT_MAX_OUTPUT_TOKENS;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub project: String,
    pub location: String,
    pub distiller_model: String,
    pub triage_model: String,
    pub remote_config: RemoteConfigTarget,
    pub max_usd_per_run: f64,
    pub max_output_tokens: u32,
    pub max_submissions_per_run: usize,
    pub prompts: PathBuf,
    pub submissions_prompt: PathBuf,
    pub testset: PathBuf,
    pub allowlist: PathBuf,
    /// The runs directory whose `*/removed.json` are the user's removal
    /// records (`lab/runs`; T6.6, removed.rs).
    pub removals: PathBuf,
}

/// Where T6.4's publisher writes in Remote Config: the app reads the pack
/// and its version from these two parameters (T5.1's `RemoteConfigKeys`).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RemoteConfigTarget {
    pub pack_parameter: String,
    pub version_parameter: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalBackends {
    pub submissions_dir: PathBuf,
    pub record_dir: PathBuf,
}

/// The rollback command's configuration. A rollback touches Remote Config and
/// the record directory only, so it needs no model, prompt, test set or
/// budget: it still works when the model configuration is broken.
#[derive(Debug, Clone, PartialEq)]
pub struct RollbackConfig {
    pub project: String,
    pub remote_config: RemoteConfigTarget,
    pub record_dir: PathBuf,
}

/// Every problem found, so one start reports them all.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigError {
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub var: &'static str,
    pub what: &'static str,
    pub kind: ProblemKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProblemKind {
    Missing,
    /// The value is set but malformed; the reason never quotes the value.
    Invalid(&'static str),
    /// A path that does not exist.
    NotFound,
}

/// One problem's line, as every configuration error prints it: the
/// variable's name and what it is for, never its value. The caller indents
/// the line.
fn write_problem(f: &mut fmt::Formatter<'_>, p: &Problem) -> fmt::Result {
    match &p.kind {
        ProblemKind::Missing => writeln!(f, "{} is not set ({})", p.var, p.what),
        ProblemKind::Invalid(why) => writeln!(f, "{} {why} ({})", p.var, p.what),
        ProblemKind::NotFound => {
            writeln!(f, "{} names a path that does not exist ({})", p.var, p.what)
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "the brain's configuration is incomplete:")?;
        for p in &self.problems {
            write!(f, "  ")?;
            write_problem(f, p)?;
        }
        write!(f, "see docs/brain.md, Configuration")
    }
}

impl std::error::Error for ConfigError {}

struct Reader<'a> {
    lookup: &'a dyn Fn(&str) -> Option<String>,
    problems: Vec<Problem>,
}

fn what_of(var: &str) -> &'static str {
    VARS.iter()
        .chain(LOCAL_VARS.iter())
        .chain(CLOUD_VARS.iter())
        .find(|(v, _)| *v == var)
        .map_or("", |(_, w)| w)
}

impl Reader<'_> {
    fn problem(&mut self, var: &'static str, kind: ProblemKind) {
        self.problems.push(Problem {
            var,
            what: what_of(var),
            kind,
        });
    }

    fn text(&mut self, var: &'static str) -> String {
        match (self.lookup)(var) {
            Some(v) if !v.trim().is_empty() => {
                if v.trim() != v || v.chars().any(char::is_control) {
                    self.problem(
                        var,
                        ProblemKind::Invalid("has surrounding whitespace or control characters"),
                    );
                }
                v
            }
            _ => {
                self.problem(var, ProblemKind::Missing);
                String::new()
            }
        }
    }

    /// An id that goes into a URL path segment.
    fn id(&mut self, var: &'static str) -> String {
        let v = self.text(var);
        if !v.is_empty()
            && !v
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c))
        {
            self.problem(
                var,
                ProblemKind::Invalid("may hold only ASCII letters, digits and - _ . :"),
            );
        }
        v
    }

    fn path(&mut self, var: &'static str) -> PathBuf {
        let v = self.text(var);
        if v.is_empty() {
            return PathBuf::new();
        }
        let p = PathBuf::from(v);
        if !p.exists() {
            self.problem(var, ProblemKind::NotFound);
        }
        p
    }

    fn usd(&mut self, var: &'static str) -> f64 {
        let v = self.text(var);
        if v.is_empty() {
            return 0.0;
        }
        match v.parse::<f64>() {
            Ok(n) if n.is_finite() && n > 0.0 => n,
            _ => {
                self.problem(var, ProblemKind::Invalid("must be a positive number"));
                0.0
            }
        }
    }

    fn count(&mut self, var: &'static str, max: u64, why: &'static str) -> u64 {
        let v = self.text(var);
        if v.is_empty() {
            return 0;
        }
        match v.parse::<u64>() {
            Ok(n) if n >= 1 && n <= max => n,
            _ => {
                self.problem(var, ProblemKind::Invalid(why));
                0
            }
        }
    }

    fn finish<T>(self, value: T) -> Result<T, ConfigError> {
        if self.problems.is_empty() {
            Ok(value)
        } else {
            Err(ConfigError {
                problems: self.problems,
            })
        }
    }
}

fn env_lookup(var: &str) -> Option<String> {
    std::env::var(var).ok()
}

impl Config {
    pub fn from_env() -> Result<Config, ConfigError> {
        Config::from_lookup(&env_lookup)
    }

    /// The same as [`Config::from_env`] over any lookup, for tests.
    pub fn from_lookup(lookup: &dyn Fn(&str) -> Option<String>) -> Result<Config, ConfigError> {
        let mut r = Reader {
            lookup,
            problems: Vec::new(),
        };
        let cfg = Config {
            project: r.id(PROJECT),
            location: r.id(LOCATION),
            distiller_model: r.id(DISTILLER_MODEL),
            triage_model: r.id(TRIAGE_MODEL),
            remote_config: RemoteConfigTarget {
                pack_parameter: r.id(RC_PACK_PARAMETER),
                version_parameter: r.id(RC_VERSION_PARAMETER),
            },
            max_usd_per_run: r.usd(MAX_USD_PER_RUN),
            max_output_tokens: r.count(
                MAX_OUTPUT_TOKENS,
                u64::from(MAX_OUTPUT_TOKENS_CEILING),
                "must be a whole number from 1 to the streaming ceiling, 65536",
            ) as u32,
            max_submissions_per_run: r.count(
                MAX_SUBMISSIONS_PER_RUN,
                10_000,
                "must be a whole number from 1 to 10000",
            ) as usize,
            prompts: r.path(PROMPTS),
            submissions_prompt: r.path(SUBMISSIONS_PROMPT),
            testset: r.path(TESTSET),
            allowlist: r.path(ALLOWLIST),
            removals: r.path(REMOVALS),
        };
        r.finish(cfg)
    }
}

/// One fixed prompt file the user approved, by hash.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ApprovedPrompt {
    /// The file as the approval table names it (its path in the repository).
    pub approved_as: &'static str,
    /// The variable its deployed copy is resolved from.
    pub var: &'static str,
    /// Its name under that variable's directory; `None` when the variable
    /// names the file itself.
    pub file: Option<&'static str>,
    pub sha256: &'static str,
}

/// The triage prompt's name under `CLARITY_BRAIN_PROMPTS`. The lab names its
/// own three; this one is the brain's, so its name lives here.
pub const TRIAGE_FILE: &str = "triage.md";

/// The five fixed prompt files and the sha256 the user approved for each,
/// once (dev-diary/ORCHESTRATOR.md, Secrets and spend; a test below reads
/// that table, so the two cannot drift). Four are the distiller's, sent to
/// Carbon; the fifth is the triage's, sent to `CLARITY_BRAIN_TRIAGE_MODEL`
/// (the user set hydrogen). They are constants on purpose:
/// `CLARITY_BRAIN_PROMPTS` and `CLARITY_BRAIN_SUBMISSIONS_PROMPT` can point
/// anywhere, and an approval read from configuration would approve whatever
/// it was pointed at. A change to a fixed file needs the user's fresh
/// approval, the table's new hash, and the same hash here.
pub const APPROVED_PROMPTS: [ApprovedPrompt; 5] = [
    ApprovedPrompt {
        approved_as: "brain/prompts/submissions.md",
        var: SUBMISSIONS_PROMPT,
        file: None,
        sha256: "02d14837b7d10d1bd2d7676ebcbfdbe8b78774988459c9d87222e7ae8f4c58e6",
    },
    ApprovedPrompt {
        approved_as: "lab/prompts/system.md",
        var: PROMPTS,
        file: Some(SYSTEM_FILE),
        sha256: "16180718f80a6291d6821168a6ddc742737acf3e2f2b9c6ec7f59939e31037e5",
    },
    ApprovedPrompt {
        approved_as: "lab/prompts/distill.md",
        var: PROMPTS,
        file: Some(PROMPT_FILE),
        sha256: "138057a51be255a880f03fa15d7609f43b22a1e29a1796eef4aae968ca7512fd",
    },
    ApprovedPrompt {
        approved_as: "lab/prompts/families.schema.json",
        var: PROMPTS,
        file: Some(SCHEMA_FILE),
        sha256: "c5d7655826f787d7d4d9e5387cfaf2898b69ee6cb5e707f09a450bf4d35a1eb0",
    },
    ApprovedPrompt {
        approved_as: "lab/prompts/triage.md",
        var: PROMPTS,
        file: Some(TRIAGE_FILE),
        sha256: "a18cc79c08980520e441381778d2bbe675b1661e071f440dc6413c7ef5009802",
    },
];

/// The five fixed prompt files exactly as they were hashed. The distiller
/// builds its request from the first four and reads no prompt file again;
/// the triage builds its call from `triage`. What is sent is what was
/// checked.
#[derive(Debug, Clone, PartialEq)]
pub struct VerifiedPrompts {
    pub submissions: String,
    pub system: String,
    pub distill: String,
    pub schema: String,
    /// The triage prompt (`lab/prompts/triage.md`), sent to
    /// `CLARITY_BRAIN_TRIAGE_MODEL`.
    pub triage: String,
}

/// Why the distiller may not be called: every fixed prompt file that is
/// missing or differs from its approved hash, named as the approval table
/// names it. No path and no content is echoed.
#[derive(Debug, Clone, PartialEq)]
pub struct PromptRefusal {
    pub problems: Vec<PromptProblem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PromptProblem {
    pub prompt: ApprovedPrompt,
    pub kind: PromptProblemKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PromptProblemKind {
    /// The resolved file is missing or cannot be read.
    Unreadable,
    /// The resolved file's sha256 is not the approved one.
    Differs,
}

impl fmt::Display for PromptRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "the distiller is not called: the prompt files are not the ones the user approved:"
        )?;
        for p in &self.problems {
            let resolved = match p.prompt.file {
                Some(name) => format!("{name} under {}", p.prompt.var),
                None => format!("the file {} names", p.prompt.var),
            };
            let what = match p.kind {
                PromptProblemKind::Unreadable => "cannot be read",
                PromptProblemKind::Differs => "differs from its approved sha256",
            };
            writeln!(f, "  {} {what} ({resolved})", p.prompt.approved_as)?;
        }
        write!(
            f,
            "a changed prompt file needs the user's fresh approval (dev-diary/ORCHESTRATOR.md, Secrets and spend)"
        )
    }
}

impl std::error::Error for PromptRefusal {}

impl Config {
    /// Read the five fixed prompt files this configuration resolves to and
    /// check each against its approved hash. The files hashed are the ones
    /// the variables name, wherever they point, never the repository's
    /// copies. Every problem is reported at once.
    pub fn approved_prompts(&self) -> Result<VerifiedPrompts, PromptRefusal> {
        let mut problems = Vec::new();
        let mut texts = Vec::with_capacity(APPROVED_PROMPTS.len());
        for prompt in APPROVED_PROMPTS {
            let path = match prompt.file {
                Some(name) => self.prompts.join(name),
                None => self.submissions_prompt.clone(),
            };
            let kind = match std::fs::read(&path) {
                Err(_) => Some(PromptProblemKind::Unreadable),
                Ok(bytes) if sha256_hex(&bytes) != prompt.sha256 => {
                    Some(PromptProblemKind::Differs)
                }
                // The approved files are text: bytes that are not UTF-8
                // cannot be what was approved.
                Ok(bytes) => match String::from_utf8(bytes) {
                    Ok(text) => {
                        texts.push(text);
                        None
                    }
                    Err(_) => Some(PromptProblemKind::Differs),
                },
            };
            if let Some(kind) = kind {
                problems.push(PromptProblem { prompt, kind });
            }
        }
        // In APPROVED_PROMPTS' order.
        match <[String; 5]>::try_from(texts) {
            Ok([submissions, system, distill, schema, triage]) if problems.is_empty() => {
                Ok(VerifiedPrompts {
                    submissions,
                    system,
                    distill,
                    schema,
                    triage,
                })
            }
            _ => Err(PromptRefusal { problems }),
        }
    }
}

impl LocalBackends {
    pub fn from_env() -> Result<LocalBackends, ConfigError> {
        LocalBackends::from_lookup(&env_lookup)
    }

    /// Directories need not exist yet, except the submissions one.
    pub fn from_lookup(
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> Result<LocalBackends, ConfigError> {
        let mut r = Reader {
            lookup,
            problems: Vec::new(),
        };
        let b = LocalBackends {
            submissions_dir: r.path(SUBMISSIONS_DIR),
            record_dir: PathBuf::from(r.text(RECORD_DIR)),
        };
        r.finish(b)
    }
}

/// The cloud backends' configuration values, exactly what
/// `FirestoreSubmissionStore::new` and `CloudStorageRecorder::new` take
/// (T6.2a's backends). The project is the loader's existing variable; the
/// other four are `CLOUD_VARS`.
#[derive(Debug, Clone, PartialEq)]
pub struct CloudBackends {
    pub project: String,
    pub firestore_collection: String,
    pub consumed_collection: String,
    pub storage_bucket: String,
    pub record_prefix: String,
}

impl CloudBackends {
    pub fn from_env() -> Result<CloudBackends, ConfigError> {
        CloudBackends::from_lookup(&env_lookup)
    }

    /// The record prefix is optional (empty by default); the project and
    /// the other three are required, every problem named at once.
    pub fn from_lookup(
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> Result<CloudBackends, ConfigError> {
        let mut r = Reader {
            lookup,
            problems: Vec::new(),
        };
        let b = CloudBackends {
            project: r.id(PROJECT),
            firestore_collection: r.id(FIRESTORE_COLLECTION),
            consumed_collection: r.id(CONSUMED_COLLECTION),
            storage_bucket: r.id(STORAGE_BUCKET),
            // Read exactly as the recorder reads it: unset is the empty
            // prefix, never a problem.
            record_prefix: lookup(RECORD_PREFIX).unwrap_or_default(),
        };
        r.finish(b)
    }
}

/// A live run's input and record backends. `--dry-run` builds its own from
/// flags and reads none of these variables.
#[derive(Debug, Clone, PartialEq)]
pub enum LiveBackends {
    /// Firestore submissions and Cloud Storage records: the deployed
    /// configuration.
    Cloud(CloudBackends),
    /// Directory submissions and records: a local run or a rehearsal.
    Local(LocalBackends),
}

/// Why a live run cannot start: what is missing or wrong in the cloud
/// configuration and in the directory one. A live run never guesses a
/// backend, so neither being complete is a refusal, not a fallback.
#[derive(Debug, Clone, PartialEq)]
pub struct BackendsRefusal {
    pub cloud: Vec<Problem>,
    pub local: Vec<Problem>,
}

impl fmt::Display for BackendsRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "the brain's configuration is incomplete:")?;
        writeln!(
            f,
            "  a live run reads submissions and writes its record through either the cloud backends or the directory backends; neither is complete:"
        )?;
        writeln!(f, "  the cloud backends need:")?;
        for p in &self.cloud {
            write!(f, "    ")?;
            write_problem(f, p)?;
        }
        writeln!(f, "  the directory backends need:")?;
        for p in &self.local {
            write!(f, "    ")?;
            write_problem(f, p)?;
        }
        write!(f, "see docs/brain.md, Configuration")
    }
}

impl std::error::Error for BackendsRefusal {}

/// Which backends a live run uses. Cloud takes precedence when both
/// configurations are complete: the deployed job sets the cloud variables,
/// so a live run that can reach the real queue never quietly reads a
/// directory instead. When neither is complete, the start fails naming
/// what is missing from both.
pub fn live_backends_from_env() -> Result<LiveBackends, BackendsRefusal> {
    live_backends_from_lookup(&env_lookup)
}

/// [`live_backends_from_env`] over any lookup, for tests.
pub fn live_backends_from_lookup(
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<LiveBackends, BackendsRefusal> {
    match (
        CloudBackends::from_lookup(lookup),
        LocalBackends::from_lookup(lookup),
    ) {
        (Ok(cloud), _) => Ok(LiveBackends::Cloud(cloud)),
        (Err(_), Ok(local)) => Ok(LiveBackends::Local(local)),
        (Err(cloud), Err(local)) => Err(BackendsRefusal {
            cloud: cloud.problems,
            local: local.problems,
        }),
    }
}

impl RollbackConfig {
    pub fn from_env() -> Result<RollbackConfig, ConfigError> {
        RollbackConfig::from_lookup(&env_lookup)
    }

    /// Exactly the four variables a rollback needs; `record_dir` need not
    /// exist yet, the recorder creates it.
    pub fn from_lookup(
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> Result<RollbackConfig, ConfigError> {
        let mut r = Reader {
            lookup,
            problems: Vec::new(),
        };
        let c = RollbackConfig {
            project: r.id(PROJECT),
            remote_config: RemoteConfigTarget {
                pack_parameter: r.id(RC_PACK_PARAMETER),
                version_parameter: r.id(RC_VERSION_PARAMETER),
            },
            record_dir: PathBuf::from(r.text(RECORD_DIR)),
        };
        r.finish(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn rollback_env() -> HashMap<&'static str, String> {
        HashMap::from([
            (PROJECT, "rollback-test-project".to_string()),
            (RC_PACK_PARAMETER, "definitions_pack".to_string()),
            (RC_VERSION_PARAMETER, "definitions_version".to_string()),
            (RECORD_DIR, "records".to_string()),
        ])
    }

    #[test]
    fn a_rollback_needs_only_the_four_variables_it_reads() {
        let env = rollback_env();
        let cfg = RollbackConfig::from_lookup(&|k| env.get(k).cloned()).expect("loads");
        assert_eq!(cfg.project, "rollback-test-project");
        assert_eq!(cfg.remote_config.pack_parameter, "definitions_pack");
        assert_eq!(cfg.remote_config.version_parameter, "definitions_version");
        assert_eq!(cfg.record_dir, PathBuf::from("records"));

        for var in [PROJECT, RC_PACK_PARAMETER, RC_VERSION_PARAMETER, RECORD_DIR] {
            let mut env = rollback_env();
            env.remove(var);
            let err = RollbackConfig::from_lookup(&|k| env.get(k).cloned())
                .expect_err("one missing variable fails");
            assert_eq!(err.problems.len(), 1, "{var}");
            assert_eq!(err.problems[0].var, var);
        }
    }

    #[test]
    fn a_rollback_does_not_read_the_models_prompts_or_budget() {
        // Broken model configuration in the same environment must not matter:
        // a rollback reads only the four variables above.
        let mut env = rollback_env();
        env.insert(MAX_USD_PER_RUN, "not-a-number".to_string());
        env.insert(MAX_OUTPUT_TOKENS, "999999".to_string());
        env.insert(DISTILLER_MODEL, " ".to_string());
        env.insert(PROMPTS, "/nonexistent/prompts".to_string());
        env.insert(TESTSET, "/nonexistent/testset.jsonl".to_string());
        assert!(RollbackConfig::from_lookup(&|k| env.get(k).cloned()).is_ok());
    }

    /// The `| path | sha256 |` rows of the approval table in
    /// dev-diary/ORCHESTRATOR.md, Secrets and spend.
    fn approval_table() -> Vec<(String, String)> {
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the brain sits in the workspace")
            .to_path_buf();
        let text = std::fs::read_to_string(repo.join("dev-diary/ORCHESTRATOR.md"))
            .expect("ORCHESTRATOR.md is readable");
        let section = text
            .split("## Secrets and spend")
            .nth(1)
            .expect("ORCHESTRATOR.md has a Secrets and spend section");
        let mut rows = Vec::new();
        for line in section.lines() {
            let cells: Vec<&str> = line
                .trim()
                .trim_matches('|')
                .split('|')
                .map(|c| c.trim().trim_matches('`'))
                .collect();
            if let [path, hash] = cells.as_slice()
                && hash.len() == 64
                && hash.chars().all(|c| c.is_ascii_hexdigit())
            {
                rows.push((path.to_string(), hash.to_string()));
            }
        }
        rows
    }

    #[test]
    fn the_approved_hashes_are_the_approval_tables() {
        let mut table = approval_table();
        table.sort();
        let mut compiled: Vec<(String, String)> = APPROVED_PROMPTS
            .iter()
            .map(|p| (p.approved_as.to_string(), p.sha256.to_string()))
            .collect();
        compiled.sort();
        assert_eq!(compiled.len(), 5);
        assert_eq!(
            compiled, table,
            "APPROVED_PROMPTS and ORCHESTRATOR.md's approval table name the same files and hashes"
        );
    }
}

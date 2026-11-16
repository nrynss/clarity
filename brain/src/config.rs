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

/// Every variable [`Config`] reads, with what it is for. `docs/brain.md`
/// lists the same set.
pub const VARS: [(&str, &str); 13] = [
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

/// The directory backends a live `run` uses until T6.2a adds the Firestore
/// and Cloud Storage ones. The publisher is Remote Config, so there is no
/// publish directory here. `--dry-run` takes its directories from flags
/// instead.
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

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "the brain's configuration is incomplete:")?;
        for p in &self.problems {
            match &p.kind {
                ProblemKind::Missing => writeln!(f, "  {} is not set ({})", p.var, p.what)?,
                ProblemKind::Invalid(why) => writeln!(f, "  {} {why} ({})", p.var, p.what)?,
                ProblemKind::NotFound => writeln!(
                    f,
                    "  {} names a path that does not exist ({})",
                    p.var, p.what
                )?,
            }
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
        };
        r.finish(cfg)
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
}

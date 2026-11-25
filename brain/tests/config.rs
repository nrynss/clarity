//! The configuration is all from the environment and fails clearly: every
//! missing or malformed variable is named, with what it is for, and no value
//! is ever echoed.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

use clarity_brain::config::{
    CLOUD_VARS, Config, LOCAL_VARS, LocalBackends, MAX_OUTPUT_TOKENS, MAX_USD_PER_RUN, PROJECT,
    ProblemKind, TESTSET, VARS,
};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// A complete environment, with every value invented and every path real.
fn full() -> HashMap<&'static str, String> {
    let r = repo();
    let p = |rel: &str| r.join(rel).display().to_string();
    HashMap::from([
        ("CLARITY_GCP_PROJECT", "config-test-project".to_string()),
        ("CLARITY_BRAIN_LOCATION", "test-location".to_string()),
        (
            "CLARITY_BRAIN_DISTILLER_MODEL",
            "test-distiller".to_string(),
        ),
        ("CLARITY_BRAIN_TRIAGE_MODEL", "test-triage".to_string()),
        (
            "CLARITY_BRAIN_RC_PACK_PARAMETER",
            "definitions_pack".to_string(),
        ),
        (
            "CLARITY_BRAIN_RC_VERSION_PARAMETER",
            "definitions_version".to_string(),
        ),
        ("CLARITY_BRAIN_MAX_USD_PER_RUN", "2.5".to_string()),
        ("CLARITY_BRAIN_MAX_OUTPUT_TOKENS", "65536".to_string()),
        ("CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN", "100".to_string()),
        ("CLARITY_BRAIN_PROMPTS", p("lab/prompts")),
        (
            "CLARITY_BRAIN_SUBMISSIONS_PROMPT",
            p("brain/prompts/submissions.md"),
        ),
        ("CLARITY_BRAIN_TESTSET", p("testset/messages.jsonl")),
        ("CLARITY_BRAIN_ALLOWLIST", p("testset/allowlist.json")),
        ("CLARITY_BRAIN_REMOVALS", p("lab/runs")),
    ])
}

fn load(env: &HashMap<&'static str, String>) -> Result<Config, clarity_brain::config::ConfigError> {
    Config::from_lookup(&|k| env.get(k).cloned())
}

#[test]
fn a_complete_environment_loads() {
    let cfg = load(&full()).expect("loads");
    assert_eq!(cfg.project, "config-test-project");
    assert_eq!(cfg.distiller_model, "test-distiller");
    assert_eq!(cfg.max_usd_per_run, 2.5);
    assert_eq!(cfg.max_output_tokens, 65_536);
    assert_eq!(cfg.max_submissions_per_run, 100);
}

#[test]
fn every_variable_is_required_and_named_when_missing() {
    let err = load(&HashMap::new()).expect_err("an empty environment fails");
    assert_eq!(err.problems.len(), VARS.len());
    let text = err.to_string();
    for (var, what) in VARS {
        assert!(text.contains(var), "{var} is named");
        assert!(text.contains(what), "{var} says what it is for");
    }
    for p in &err.problems {
        assert_eq!(p.kind, ProblemKind::Missing);
    }
    // One at a time, too: dropping any single variable fails on exactly it.
    for (var, _) in VARS {
        let mut env = full();
        env.remove(var);
        let err = load(&env).expect_err("one missing variable fails");
        assert_eq!(err.problems.len(), 1, "{var}");
        assert_eq!(err.problems[0].var, var);
    }
}

#[test]
fn an_empty_value_counts_as_missing() {
    let mut env = full();
    env.insert(PROJECT, "  ".to_string());
    let err = load(&env).unwrap_err();
    assert_eq!(err.problems[0].kind, ProblemKind::Missing);
}

#[test]
fn malformed_values_fail_without_echoing_them() {
    let mut env = full();
    env.insert(PROJECT, "not a project/id".to_string());
    env.insert(MAX_USD_PER_RUN, "-3-not-a-number".to_string());
    env.insert(MAX_OUTPUT_TOKENS, "999999".to_string());
    env.insert(TESTSET, "/nonexistent/clarity/testset.jsonl".to_string());
    let err = load(&env).unwrap_err();
    let text = err.to_string();
    assert_eq!(err.problems.len(), 4, "{text}");
    for value in [
        "not a project/id",
        "-3-not-a-number",
        "999999",
        "/nonexistent/clarity",
    ] {
        assert!(!text.contains(value), "the error echoes {value:?}");
    }
    assert!(text.contains(PROJECT) && text.contains(MAX_USD_PER_RUN));
    assert!(text.contains("does not exist"));
}

#[test]
fn a_zero_ceiling_is_refused() {
    for bad in ["0", "0.0", "NaN", "inf"] {
        let mut env = full();
        env.insert(MAX_USD_PER_RUN, bad.to_string());
        assert!(load(&env).is_err(), "{bad} is not a ceiling");
    }
}

#[test]
fn the_local_backends_are_named_when_missing() {
    let err = LocalBackends::from_lookup(&|_| None).unwrap_err();
    let text = err.to_string();
    for (var, _) in LOCAL_VARS {
        assert!(text.contains(var), "{var} is named");
    }
}

#[test]
fn the_binary_stops_at_start_on_a_missing_configuration() {
    let out = Command::new(env!("CARGO_BIN_EXE_clarity-brain"))
        .args(["run", "--dry-run"])
        .env_clear()
        .output()
        .expect("the binary runs");
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    for (var, _) in VARS {
        assert!(stderr.contains(var), "{var} is named on stderr");
    }
    assert!(out.stdout.is_empty());
}

/// The variables `docs/brain.md` names in its tables and in the dry-run
/// example, against the loader's own lists, so the reference cannot drift.
#[test]
fn docs_brain_md_lists_exactly_the_variables_the_loader_reads() {
    let md = std::fs::read_to_string(repo().join("docs/brain.md")).unwrap();
    let mut tables: Vec<&str> = md
        .lines()
        .filter_map(|l| l.strip_prefix("| `"))
        .filter_map(|l| l.split('`').next())
        .filter(|v| v.starts_with("CLARITY_"))
        .collect();
    tables.sort();
    let mut expected: Vec<&str> = VARS
        .iter()
        .chain(LOCAL_VARS.iter())
        .chain(CLOUD_VARS.iter())
        .map(|(v, _)| *v)
        .collect();
    expected.sort();
    assert_eq!(tables, expected, "the Configuration tables");

    let mut exported: Vec<&str> = md
        .lines()
        .filter_map(|l| l.strip_prefix("export "))
        .filter_map(|l| l.split('=').next())
        .collect();
    exported.sort();
    let mut required: Vec<&str> = VARS.iter().map(|(v, _)| *v).collect();
    required.sort();
    assert_eq!(
        exported, required,
        "the dry-run example sets every variable"
    );
}

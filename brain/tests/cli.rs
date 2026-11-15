//! `clarity-brain run --dry-run` end to end, as a process: fixture
//! submissions, `definitions/` as the published version, a recorded answer,
//! everything written under --out and nothing elsewhere.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn brain_command(repo: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_clarity-brain"));
    let p = |rel: &str| repo.join(rel);
    c.env_clear()
        .env("CLARITY_GCP_PROJECT", "dry-run-project")
        .env("CLARITY_BRAIN_LOCATION", clarity_lab::request::LOCATION)
        .env("CLARITY_BRAIN_DISTILLER_MODEL", clarity_lab::request::MODEL)
        .env("CLARITY_BRAIN_TRIAGE_MODEL", "dry-run-triage")
        .env("CLARITY_BRAIN_RC_PACK_PARAMETER", "definitions_pack")
        .env("CLARITY_BRAIN_RC_VERSION_PARAMETER", "definitions_version")
        .env("CLARITY_BRAIN_MAX_USD_PER_RUN", "5")
        .env("CLARITY_BRAIN_MAX_OUTPUT_TOKENS", "65536")
        .env("CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN", "50")
        .env("CLARITY_BRAIN_PROMPTS", p("lab/prompts"))
        .env(
            "CLARITY_BRAIN_SUBMISSIONS_PROMPT",
            p("brain/prompts/submissions.md"),
        )
        .env("CLARITY_BRAIN_TESTSET", p("testset/messages.jsonl"))
        .env("CLARITY_BRAIN_ALLOWLIST", p("testset/allowlist.json"));
    c
}

#[test]
fn dry_run_writes_only_under_out() {
    let repo = repo();
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    // A real recording: the gate fails it, so the dry run exits 1 having
    // published nothing and recorded why.
    let run = brain_command(&repo)
        .args(["run", "--dry-run", "--submissions"])
        .arg(repo.join("brain/tests/fixtures/submissions"))
        .arg("--published")
        .arg(repo.join("definitions"))
        .arg("--response")
        .arg(repo.join("lab/runs/v1/response.sse"))
        .arg("--out")
        .arg(&out)
        .output()
        .expect("the binary runs");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert_eq!(
        run.status.code(),
        Some(1),
        "{stdout}\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let summary: serde_json::Value = serde_json::from_str(&stdout).expect("a JSON summary");
    assert_eq!(summary["outcome"]["kind"], "gate_failed");
    let record = PathBuf::from(summary["record"].as_str().unwrap());
    assert!(record.starts_with(out.join("runs")));
    assert!(record.join("run.json").exists());
    assert!(record.join("gate.json").exists());
    assert!(!out.join("published").exists(), "nothing published");
    assert!(!out.join("work").exists(), "the scratch space is removed");
    // Read only: the fixtures are not marked consumed.
    assert!(
        !repo
            .join("brain/tests/fixtures/submissions/consumed.jsonl")
            .exists()
    );
}

#[test]
fn dry_run_publishes_a_passing_version_under_out() {
    let repo = repo();
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let run = brain_command(&repo)
        .args(["run", "--dry-run", "--submissions"])
        .arg(repo.join("brain/tests/fixtures/submissions"))
        .arg("--published")
        .arg(repo.join("definitions"))
        .arg("--response")
        .arg(repo.join("brain/tests/fixtures/answer-v2.sse"))
        .arg("--out")
        .arg(&out)
        .output()
        .expect("the binary runs");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        run.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let summary: serde_json::Value = serde_json::from_str(&stdout).expect("a JSON summary");
    assert_eq!(summary["outcome"]["kind"], "published");
    assert_eq!(summary["outcome"]["version"], 2);
    let record = PathBuf::from(summary["record"].as_str().unwrap());
    let published = std::fs::read(out.join("published/v2.json")).unwrap();
    assert_eq!(std::fs::read(record.join("v2.json")).unwrap(), published);
    assert!(
        !repo.join("definitions/v2.json").exists(),
        "definitions/ is read only"
    );
}

#[test]
fn live_only_flags_are_refused_without_dry_run() {
    let out = brain_command(&repo())
        .args(["run", "--out", "anywhere"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "clap refuses the flag");
}

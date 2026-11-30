//! `clarity-brain run --dry-run` end to end, as a process: fixture
//! submissions, `definitions/` as the published version, a recorded answer
//! for each of the run's two model calls (the triage's and the distiller's),
//! everything written under --out and nothing elsewhere.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// The published version these tests extend: v1 alone, copied into `dir`.
/// `definitions/` itself now also holds v2 (T6.6's loop), and a seed of the
/// whole directory would make every run extend v2 instead.
fn seed_v1(dir: &std::path::Path) -> std::path::PathBuf {
    let seed = dir.join("seed-v1");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::copy(repo().join("definitions/v1.json"), seed.join("v1.json")).unwrap();
    seed
}

fn brain_command(repo: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_clarity-brain"));
    let p = |rel: &str| repo.join(rel);
    c.env_clear()
        .env("CLARITY_GCP_PROJECT", "dry-run-project")
        .env("CLARITY_BRAIN_LOCATION", clarity_lab::request::LOCATION)
        .env("CLARITY_BRAIN_DISTILLER_MODEL", clarity_lab::request::MODEL)
        // The triage model must have a price entry: the guard fails closed
        // on a model it cannot bound.
        .env("CLARITY_BRAIN_TRIAGE_MODEL", clarity_lab::tune::MODEL)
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
        .env("CLARITY_BRAIN_ALLOWLIST", p("testset/allowlist.json"))
        .env("CLARITY_BRAIN_REMOVALS", p("lab/runs"));
    c
}

/// The recorded triage answer for the fixture queue: sub-0001 the current
/// definitions already catch (`gas-water-cut`), so the call sees sub-0002 and
/// sub-0003 and clusters them as one new scam each.
fn triage_answer() -> Vec<u8> {
    let answer = serde_json::json!({
        "clusters": [
            {"id": "c1", "submission_ids": ["sub-0002"]},
            {"id": "c2", "submission_ids": ["sub-0003"]},
        ],
        "dropped": [],
    });
    let chunk = serde_json::json!({
        "candidates": [{"content": {"role": "model", "parts": [{"text": answer.to_string()}]}, "finishReason": "STOP"}],
        "usageMetadata": {"promptTokenCount": 500, "candidatesTokenCount": 100, "totalTokenCount": 600},
    });
    format!("data: {chunk}\n\n").into_bytes()
}

/// One clean SSE answer carrying `answer` as the model's text.
fn answer_sse(answer: &serde_json::Value) -> Vec<u8> {
    let chunk = serde_json::json!({
        "candidates": [{"content": {"role": "model", "parts": [{"text": answer.to_string()}]}, "finishReason": "STOP"}],
        "usageMetadata": {"promptTokenCount": 500, "candidatesTokenCount": 100, "totalTokenCount": 600},
    });
    format!("data: {chunk}\n\n").into_bytes()
}

/// A dry run against the fixture queue with `distil` as the recorded distil
/// answer. The tempdir is returned: it holds the recorded answer and
/// everything the run wrote.
fn dry_run(distil: &Path) -> (std::process::Output, PathBuf, tempfile::TempDir) {
    let repo = repo();
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let triage = tmp.path().join("triage-answer.sse");
    std::fs::write(&triage, triage_answer()).unwrap();
    let run = brain_command(&repo)
        .args(["run", "--dry-run", "--submissions"])
        .arg(repo.join("brain/tests/fixtures/submissions"))
        .arg("--published")
        .arg(seed_v1(tmp.path()))
        .arg("--triage-response")
        .arg(&triage)
        .arg("--response")
        .arg(distil)
        .arg("--out")
        .arg(&out)
        .output()
        .expect("the binary runs");
    (run, out, tmp)
}

#[test]
fn dry_run_writes_only_under_out() {
    // A real recording as the distil answer: the gate fails it, so the dry
    // run exits 1 having published nothing and recorded why. The triage call
    // happened first: sub-0001 is dropped as already caught.
    let (run, out, _tmp) = dry_run(&repo().join("lab/runs/v1/response.sse"));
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
    assert!(record.join("triage.request.json").exists());
    assert!(!out.join("published").exists(), "nothing published");
    assert!(!out.join("work").exists(), "the scratch space is removed");
    // The real triage ran: its call is in the record, and sub-0001, which
    // the current definitions catch, is set aside before it.
    let run_json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(record.join("run.json")).unwrap()).unwrap();
    assert_eq!(run_json["config"]["triage"], "model");
    assert_eq!(run_json["calls"][0]["label"], "triage");
    assert_eq!(run_json["calls"][1]["label"], "distil");
    assert_eq!(
        run_json["triage"]["dropped"],
        serde_json::json!([{"id": "sub-0001", "reason": "already_caught"}])
    );
    // Read only: the fixtures are not marked consumed.
    assert!(
        !repo()
            .join("brain/tests/fixtures/submissions/consumed.jsonl")
            .exists()
    );
}

#[test]
fn a_model_echoed_parse_error_is_not_printed_or_recorded() {
    // #34: the run's summary used to print the outcome's free-text reason,
    // and the triage parser's serde message can quote the model's own text.
    // The marker must be absent from stdout and run.json; the answer itself
    // stays in the record's triage.response.sse, where a diagnosis reads it.
    let repo = repo();
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let marker = "ZEPHSTDOUTMARKER";
    let triage = tmp.path().join("triage-answer.sse");
    let answer = serde_json::json!({"clusters": format!("{marker} is not a list"), "dropped": []});
    std::fs::write(&triage, answer_sse(&answer)).unwrap();
    let run = brain_command(&repo)
        .args(["run", "--dry-run", "--submissions"])
        .arg(repo.join("brain/tests/fixtures/submissions"))
        .arg("--published")
        .arg(seed_v1(tmp.path()))
        .arg("--triage-response")
        .arg(&triage)
        .arg("--response")
        .arg(repo.join("brain/tests/fixtures/answer-v2.sse"))
        .arg("--out")
        .arg(&out)
        .output()
        .expect("the binary runs");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert_eq!(run.status.code(), Some(1), "{stdout}");
    assert!(!stdout.contains(marker), "{stdout}");
    let summary: serde_json::Value = serde_json::from_str(&stdout).expect("a JSON summary");
    assert_eq!(summary["outcome"]["kind"], "failed");
    assert_eq!(summary["outcome"]["stage"], "triage");
    let record = PathBuf::from(summary["record"].as_str().unwrap());
    let run_json = std::fs::read_to_string(record.join("run.json")).unwrap();
    assert!(!run_json.contains(marker), "{run_json}");
}

#[test]
fn dry_run_publishes_a_passing_version_under_out() {
    let (run, out, _tmp) = dry_run(&repo().join("brain/tests/fixtures/answer-v2.sse"));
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
    // --published is read only: the seed still holds v1 alone.
    let seed: Vec<_> = std::fs::read_dir(_tmp.path().join("seed-v1"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(seed, ["v1.json"], "--published is read only");
}

#[test]
fn one_model_for_both_stages_gets_each_its_own_recorded_answer() {
    // #37: when the triage and distiller share a model id, the replay must
    // still route by stage: the distil call gets --response, not the triage
    // answer recorded for the same model.
    let repo = repo();
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let triage = tmp.path().join("triage-answer.sse");
    let distil = repo.join("brain/tests/fixtures/answer-v2.sse");
    std::fs::write(&triage, triage_answer()).unwrap();
    let run = brain_command(&repo)
        .env("CLARITY_BRAIN_TRIAGE_MODEL", clarity_lab::request::MODEL)
        .env("CLARITY_BRAIN_DISTILLER_MODEL", clarity_lab::request::MODEL)
        .args(["run", "--dry-run", "--submissions"])
        .arg(repo.join("brain/tests/fixtures/submissions"))
        .arg("--published")
        .arg(seed_v1(tmp.path()))
        .arg("--triage-response")
        .arg(&triage)
        .arg("--response")
        .arg(&distil)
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
    assert_eq!(
        std::fs::read(record.join("triage.response.sse")).unwrap(),
        std::fs::read(&triage).unwrap(),
        "the triage call received --triage-response"
    );
    assert_eq!(
        std::fs::read(record.join("response.sse")).unwrap(),
        std::fs::read(&distil).unwrap(),
        "the distil call received --response"
    );
}

#[test]
fn a_dry_run_refuses_a_triage_model_with_no_price() {
    // Fail closed at start: a triage model the price table does not hold
    // cannot be bounded, so no run happens and nothing is written.
    let repo = repo();
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let triage = tmp.path().join("triage-answer.sse");
    std::fs::write(&triage, triage_answer()).unwrap();
    let run = brain_command(&repo)
        .env("CLARITY_BRAIN_TRIAGE_MODEL", "dry-run-triage")
        .args(["run", "--dry-run", "--submissions"])
        .arg(repo.join("brain/tests/fixtures/submissions"))
        .arg("--published")
        .arg(seed_v1(tmp.path()))
        .arg("--triage-response")
        .arg(&triage)
        .arg("--response")
        .arg(repo.join("brain/tests/fixtures/answer-v2.sse"))
        .arg("--out")
        .arg(&out)
        .output()
        .expect("the binary runs");
    assert_eq!(run.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("no list price"), "{stderr}");
    assert!(!out.exists(), "no run was made");
}

#[test]
fn live_only_flags_are_refused_without_dry_run() {
    let out = brain_command(&repo())
        .args(["run", "--out", "anywhere"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "clap refuses the flag");
}

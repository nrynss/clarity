//! What counts as sent, and what a sent call is charged (offline, fakes only).
//!
//! * A token fetch that fails before any HTTP send is not a send: nothing is
//!   charged, and the run leaves the accepted submissions pending.
//! * A sent call whose answer reports no usage is charged its worst case.

use std::path::PathBuf;

use anyhow::Result;
use clarity_lab::auth::TokenSource;
use clarity_lab::secret::Secret;
use serde_json::json;

use crate::config::{Config, RemoteConfigTarget};
use crate::distiller::{DistilFailure, DistilRequest, Distiller, LabDistiller};
use crate::dry::{NoCredential, ReplayHttp};
use crate::publish::DirPublisher;
use crate::record::DirRecorder;
use crate::run::{RunSettings, Services, run_once};
use crate::spend::SpendGuard;
use crate::submission::DirSubmissionStore;
use crate::triage::PassThroughTriage;

/// The published version these tests extend: v1 alone, copied into `dir`.
/// `definitions/` itself now also holds v2 (T6.6's loop), and a seed of the
/// whole directory would make every run extend v2 instead.
fn seed_v1(dir: &std::path::Path) -> std::path::PathBuf {
    let seed = dir.join("seed-v1");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::copy(repo().join("definitions/v1.json"), seed.join("v1.json")).unwrap();
    seed
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the brain sits in the workspace")
        .to_path_buf()
}

fn config(max_usd: f64) -> Config {
    let repo = repo();
    Config {
        project: "sent-test-project".to_string(),
        location: clarity_lab::request::LOCATION.to_string(),
        distiller_model: clarity_lab::request::MODEL.to_string(),
        triage_model: "test-triage-model".to_string(),
        remote_config: RemoteConfigTarget {
            pack_parameter: "definitions_pack".to_string(),
            version_parameter: "definitions_version".to_string(),
        },
        max_usd_per_run: max_usd,
        max_output_tokens: clarity_lab::request::DEFAULT_MAX_OUTPUT_TOKENS,
        max_submissions_per_run: 50,
        prompts: repo.join("lab/prompts"),
        submissions_prompt: repo.join("brain/prompts/submissions.md"),
        testset: repo.join("testset/messages.jsonl"),
        allowlist: repo.join("testset/allowlist.json"),
        removals: repo.join("lab/runs"),
    }
}

/// A credential source whose fetch fails: no request can be sent.
struct FailingToken;

impl TokenSource for FailingToken {
    fn token(&self) -> Result<Secret> {
        anyhow::bail!("no credential here")
    }
}

/// One clean answer with no `usageMetadata`.
fn answer_without_usage() -> Vec<u8> {
    let text = json!({"families": []}).to_string();
    let chunk = json!({
        "candidates": [{"content": {"role": "model", "parts": [{"text": text}]}, "finishReason": "STOP"}],
    });
    format!("data: {chunk}\n\n").into_bytes()
}

fn request() -> DistilRequest<'static> {
    DistilRequest {
        version: 2,
        current: None,
        clusters: &[],
        submissions: &[],
    }
}

#[test]
fn a_token_fetch_that_fails_before_any_send_charges_nothing() {
    let http = ReplayHttp::new(200, answer_without_usage());
    let distiller = LabDistiller::new(&config(5.0), &http, &FailingToken).unwrap();
    let mut guard = SpendGuard::new(5.0);
    let d = distiller.distil(&request(), &mut guard);
    let call = d.call.expect("the call is recorded");
    assert!(matches!(d.result, Err(DistilFailure::Call(_))));
    assert!(!call.sent);
    assert_eq!(call.charged_usd, 0.0);
    assert_eq!(guard.spent_usd, 0.0);
    assert_eq!(http.calls(), 0);
}

#[test]
fn a_token_failure_leaves_the_accepted_submissions_pending() {
    let tmp = tempfile::tempdir().unwrap();
    let subs = tmp.path().join("submissions");
    std::fs::create_dir_all(&subs).unwrap();
    for e in std::fs::read_dir(repo().join("brain/tests/fixtures/submissions")).unwrap() {
        let p = e.unwrap().path();
        std::fs::copy(&p, subs.join(p.file_name().unwrap())).unwrap();
    }
    let cfg = config(5.0);
    let http = ReplayHttp::new(200, answer_without_usage());
    let distiller = LabDistiller::new(&cfg, &http, &FailingToken).unwrap();
    let store = DirSubmissionStore::new(subs.clone());
    let publisher = DirPublisher {
        seed: Some(seed_v1(tmp.path())),
        dir: tmp.path().join("published"),
    };
    let recorder = DirRecorder {
        root: tmp.path().join("records"),
    };
    let report = run_once(
        &cfg,
        &Services {
            store: &store,
            triage: &PassThroughTriage,
            distiller: &distiller,
            publisher: &publisher,
            recorder: &recorder,
        },
        &RunSettings {
            run_id: "run-sent-test".to_string(),
            started_at: "2026-11-15T09:00:00Z".to_string(),
            dry_run: false,
        },
    )
    .expect("the run records");
    assert_eq!(report.record.spend.spent_usd, 0.0);
    assert_eq!(http.calls(), 0);
    // sub-0001 to sub-0003 are the accepted ones: still pending.
    let consumed = std::fs::read_to_string(subs.join("consumed.jsonl")).unwrap_or_default();
    for id in ["sub-0001", "sub-0002", "sub-0003"] {
        assert!(!consumed.contains(id), "{id} was consumed:\n{consumed}");
    }
}

#[test]
fn a_sent_answer_with_no_usage_is_charged_its_worst_case() {
    let http = ReplayHttp::new(200, answer_without_usage());
    let distiller = LabDistiller::new(&config(5.0), &http, &NoCredential).unwrap();
    let mut guard = SpendGuard::new(5.0);
    let d = distiller.distil(&request(), &mut guard);
    let call = d.call.expect("the call is recorded");
    assert!(call.sent);
    assert_eq!(http.calls(), 1);
    assert!(call.usage.is_none(), "no usage was reported");
    assert!(call.estimate.worst_case_usd > 1.0);
    assert_eq!(call.charged_usd, call.estimate.worst_case_usd);
    assert_eq!(guard.spent_usd, call.estimate.worst_case_usd);
}

#[test]
fn a_sent_answer_with_usage_is_charged_what_it_reported() {
    let text = json!({"families": []}).to_string();
    let chunk = json!({
        "candidates": [{"content": {"role": "model", "parts": [{"text": text}]}, "finishReason": "STOP"}],
        "usageMetadata": {"promptTokenCount": 1000, "candidatesTokenCount": 500, "totalTokenCount": 1500},
    });
    let http = ReplayHttp::new(200, format!("data: {chunk}\n\n").into_bytes());
    let distiller = LabDistiller::new(&config(5.0), &http, &NoCredential).unwrap();
    let mut guard = SpendGuard::new(5.0);
    let d = distiller.distil(&request(), &mut guard);
    let call = d.call.unwrap();
    assert!(call.usage.is_some());
    assert!(call.charged_usd > 0.0 && call.charged_usd < 0.1);
    assert_eq!(guard.spent_usd, call.charged_usd);
}

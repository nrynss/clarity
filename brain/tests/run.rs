//! Whole runs, offline: the repository's own gate inputs and prompts, the
//! fixture submissions copied into a scratch directory, `definitions/` as the
//! published version, and the dry-run fakes (a recorded model answer from
//! `lab/runs/v1/`, no credential, no network).

use std::path::{Path, PathBuf};

use clarity_brain::config::Config;
use clarity_brain::distiller::LabDistiller;
use clarity_brain::dry::{NoCredential, ReplayHttp};
use clarity_brain::publish::{DirPublisher, Published, Publisher, Receipt};
use clarity_brain::record::DirRecorder;
use clarity_brain::run::{RunReport, RunSettings, Services, run_once};
use clarity_brain::submission::{DirSubmissionStore, SubmissionStore};
use clarity_brain::triage::{PassThroughTriage, Triage};
use tempfile::TempDir;

pub const PROJECT: &str = "brain-test-project";
pub const RUN_ID: &str = "run-test";
pub const STARTED_AT: &str = "2026-11-15T09:00:00Z";

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the brain sits in the workspace")
        .to_path_buf()
}

/// The published version these tests extend: v1 alone, copied into `dir`.
/// `definitions/` itself now also holds v2 (T6.6's loop), and a seed of the
/// whole directory would make every run extend v2 instead.
pub fn seed_v1(dir: &std::path::Path) -> std::path::PathBuf {
    let seed = dir.join("seed-v1");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::copy(repo().join("definitions/v1.json"), seed.join("v1.json")).unwrap();
    seed
}

pub fn brain_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A real recording: T2.3's v1 answers under `lab/runs/v1/`.
pub fn recording(name: &str) -> Vec<u8> {
    std::fs::read(repo().join("lab/runs/v1").join(name)).expect("the v1 recording is committed")
}

pub fn config(max_usd: f64) -> Config {
    let repo = repo();
    Config {
        project: PROJECT.to_string(),
        location: clarity_lab::request::LOCATION.to_string(),
        distiller_model: clarity_lab::request::MODEL.to_string(),
        triage_model: "test-triage-model".to_string(),
        remote_config: clarity_brain::config::RemoteConfigTarget {
            pack_parameter: "definitions_pack".to_string(),
            version_parameter: "definitions_version".to_string(),
        },
        max_usd_per_run: max_usd,
        max_output_tokens: clarity_lab::request::DEFAULT_MAX_OUTPUT_TOKENS,
        max_submissions_per_run: 50,
        prompts: repo.join("lab/prompts"),
        submissions_prompt: brain_dir().join("prompts/submissions.md"),
        testset: repo.join("testset/messages.jsonl"),
        allowlist: repo.join("testset/allowlist.json"),
        removals: repo.join("lab/runs"),
    }
}

pub struct Scratch {
    pub tmp: TempDir,
}

impl Scratch {
    /// The fixture submissions, copied so a run can mark them consumed.
    pub fn fixtures() -> Scratch {
        let tmp = tempfile::tempdir().expect("a scratch directory");
        let subs = tmp.path().join("submissions");
        std::fs::create_dir_all(&subs).unwrap();
        for e in std::fs::read_dir(brain_dir().join("tests/fixtures/submissions")).unwrap() {
            let p = e.unwrap().path();
            std::fs::copy(&p, subs.join(p.file_name().unwrap())).unwrap();
        }
        Scratch { tmp }
    }

    pub fn submissions(&self) -> PathBuf {
        self.tmp.path().join("submissions")
    }
    pub fn published(&self) -> PathBuf {
        self.tmp.path().join("published")
    }
    pub fn records(&self) -> PathBuf {
        self.tmp.path().join("records")
    }
    pub fn record(&self) -> PathBuf {
        self.records().join(RUN_ID)
    }

    pub fn file(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.record().join(name))
            .unwrap_or_else(|_| panic!("the record holds {name}"))
    }

    pub fn run_json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.file("run.json")).expect("run.json is JSON")
    }

    /// Every file of the record and of the published directory, as text.
    pub fn everything_written(&self) -> Vec<(PathBuf, String)> {
        let mut out = Vec::new();
        for dir in [self.record(), self.published()] {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries {
                let p = e.unwrap().path();
                let text = String::from_utf8_lossy(&std::fs::read(&p).unwrap()).into_owned();
                out.push((p, text));
            }
        }
        out
    }

    /// One run against `definitions/` as the published version, the scratch
    /// submissions, and `answer` as every model call's response.
    pub fn run(&self, cfg: &Config, answer: Vec<u8>) -> (RunReport, ReplayHttp) {
        self.run_with(cfg, answer, &PassThroughTriage)
    }

    pub fn run_with(
        &self,
        cfg: &Config,
        answer: Vec<u8>,
        triage: &dyn Triage,
    ) -> (RunReport, ReplayHttp) {
        let http = ReplayHttp::new(200, answer);
        let report = self.run_http(cfg, &http, triage, RUN_ID);
        (report, http)
    }

    /// One run as [`Scratch::run_with`], over any replayed answer (a non-200
    /// status included) and under any run id, so a store can be run twice.
    pub fn run_http(
        &self,
        cfg: &Config,
        http: &ReplayHttp,
        triage: &dyn Triage,
        run_id: &str,
    ) -> RunReport {
        let publisher = DirPublisher {
            seed: Some(seed_v1(self.tmp.path())),
            dir: self.published(),
        };
        self.run_publisher(cfg, http, &publisher, triage, run_id)
    }

    /// One run over any publisher, so a publish failure and its retry can be
    /// two runs of the same store.
    pub fn run_publisher(
        &self,
        cfg: &Config,
        http: &dyn clarity_lab::http::Http,
        publisher: &dyn Publisher,
        triage: &dyn Triage,
        run_id: &str,
    ) -> RunReport {
        let tokens = NoCredential;
        {
            let distiller = LabDistiller::new(cfg, http, &tokens).expect("the distiller builds");
            let store = DirSubmissionStore::new(self.submissions());
            let recorder = DirRecorder {
                root: self.records(),
            };
            let services = Services {
                store: &store,
                triage,
                distiller: &distiller,
                publisher,
                recorder: &recorder,
            };
            run_once(
                cfg,
                &services,
                &RunSettings {
                    run_id: run_id.to_string(),
                    started_at: STARTED_AT.to_string(),
                    dry_run: false,
                },
            )
            .expect("the run records")
        }
    }
}

/// An SSE stream with one chunk answering `families`, closed cleanly.
pub fn answer_with(families: &serde_json::Value) -> Vec<u8> {
    let text = serde_json::json!({"families": families}).to_string();
    let chunk = serde_json::json!({
        "candidates": [{"content": {"role": "model", "parts": [{"text": text}]}, "finishReason": "STOP"}],
        "usageMetadata": {"promptTokenCount": 1000, "candidatesTokenCount": 500, "totalTokenCount": 1500},
    });
    format!("data: {chunk}\n\n").into_bytes()
}

/// The new family the fixture submissions call for.
pub fn water_family() -> serde_json::Value {
    serde_json::json!({
        "id": "water-reconnection-fee",
        "name": {"en": "Fake water cut-off notice"},
        "impersonates": "water board",
        "severity": "medium",
        "asks_for": ["money", "link_click"],
        "phrases": [
            "water connection will be cut",
            "reconnection charge",
            "water supply stops",
            "supply to your house stops",
            "clear the pending dues"
        ],
        "regex": [],
        "sender_patterns": [],
        "min_hits": 2,
        "explanation": {"en": "Water boards do not cut supply over a text that asks for payment by link."},
        "action": {"en": "Do not pay through the link. Check with the water board's own office."}
    })
}

/// `tests/fixtures/answer-v2.sse`: a two-chunk stream built from v1's
/// families (as T2.3b left them) plus [`water_family`], what a distil call
/// on the fixture submissions should return.
pub fn v2_answer() -> Vec<u8> {
    std::fs::read(brain_dir().join("tests/fixtures/answer-v2.sse")).expect("the fixture answer")
}

#[test]
fn the_v2_fixture_answer_is_v1_plus_the_water_family() {
    let merged = clarity_lab::stream::merge_stream(&String::from_utf8(v2_answer()).unwrap())
        .expect("a valid stream");
    let text = clarity_lab::request::extract_output(&merged).expect("a clean STOP");
    let families = clarity_lab::request::parse_families(&text).unwrap();
    let mut expected = v1()["families"].as_array().unwrap().clone();
    expected.push(water_family());
    assert_eq!(families, expected);
}

pub fn v1() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(repo().join("definitions/v1.json")).unwrap())
        .unwrap()
}

use clarity_brain::candidate::gate_candidate;
use clarity_brain::record::Outcome;
use clarity_core::Definitions;
use clarity_core::testset::{load_allowlist, load_cases};
use clarity_lab::cost::Usage;
use clarity_lab::ids::required_ids;
use clarity_lab::stream::merge_stream;
use serde_json::Value;

/// The accepted fixtures (sub-0001 to sub-0003) and the two that break the
/// contract (sub-0004 carries a device id, sub-0005 has no consent).
const ACCEPTED: [&str; 3] = ["sub-0001", "sub-0002", "sub-0003"];
const REJECTED: [&str; 2] = ["sub-0004", "sub-0005"];

fn consumed(s: &Scratch) -> Vec<String> {
    let text = std::fs::read_to_string(s.submissions().join("consumed.jsonl")).unwrap_or_default();
    let mut ids: Vec<String> = text
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    ids.sort();
    ids
}

fn ids(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_full_run_on_a_recorded_answer_publishes_a_gated_version_and_records_it() {
    let s = Scratch::fixtures();
    let cfg = config(5.0);
    let answer = v2_answer();
    let (report, http) = s.run(&cfg, answer.clone());

    // Published: v2, above definitions/v1.json, gated.
    assert_eq!(
        report.record.outcome,
        Outcome::Published {
            version: 2,
            target: "directory".to_string(),
        }
    );
    assert_eq!(http.calls(), 1, "one distil call");
    let published = std::fs::read_to_string(s.published().join("v2.json")).unwrap();
    let defs = Definitions::from_json(&published).expect("the published version loads");
    assert_eq!(defs.version, 2);
    assert_eq!(defs.generated_by, clarity_lab::request::MODEL);
    assert_eq!(defs.generated_at, STARTED_AT);
    defs.clone()
        .compile()
        .expect("the published version compiles");
    let v1 = Definitions::from_json(&v1().to_string()).unwrap();
    for f in &v1.families {
        assert!(
            defs.families.iter().any(|g| g.id == f.id),
            "v2 keeps {}",
            f.id
        );
    }
    assert!(
        defs.families
            .iter()
            .any(|f| f.id == "water-reconnection-fee")
    );

    // The record: the lab's run files, the gate report, run.json and the
    // version itself, byte for byte what was published.
    for name in [
        "request.json",
        "request.sha256",
        "response.sse",
        "response.json",
        "usage.json",
        "gate.json",
        "run.json",
        "v2.json",
    ] {
        assert!(s.record().join(name).exists(), "the record holds {name}");
    }
    assert_eq!(s.file("v2.json"), published.as_bytes());
    assert_eq!(
        s.file("response.sse"),
        answer,
        "the answer is kept as received"
    );
    let gate: Value = serde_json::from_slice(&s.file("gate.json")).unwrap();
    assert_eq!(gate["passed"], true);
    assert!(
        gate["report"]["real_false_fake"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(gate["baseline_recall"].is_number(), "recall compared to v1");

    // The request carried the new submissions (redacted) and v1's families.
    let request = String::from_utf8(s.file("request.json")).unwrap();
    assert!(request.contains("## New submissions"));
    assert!(request.contains("water-desk.example/[PATH]"));
    assert!(request.contains("Previous definitions (version 1)"));
    assert!(
        !request.contains("parcel-hold.example"),
        "rejected documents are not sent"
    );

    // run.json: inputs by id, model, usage, cost, gate and outcome.
    let run = s.run_json();
    assert_eq!(run["outcome"]["kind"], "published");
    assert_eq!(run["published_before"], 1);
    assert_eq!(run["candidate_version"], 2);
    assert_eq!(
        run["config"]["distiller_model"],
        clarity_lab::request::MODEL
    );
    assert_eq!(ids(&run["inputs"]["accepted"]), ACCEPTED);
    assert_eq!(ids(&run["inputs"]["rejected"]), REJECTED);
    let merged = merge_stream(std::str::from_utf8(&answer).unwrap()).unwrap();
    let expected = Usage::from_metadata(&merged["usageMetadata"]);
    assert!(expected.cost_usd_list > 0.0);
    let call = &run["calls"][0];
    assert_eq!(call["label"], "distil");
    assert_eq!(call["sent"], true);
    assert_eq!(call["usage"]["cost_usd_list"], expected.cost_usd_list);
    assert_eq!(run["spend"]["spent_usd"], expected.cost_usd_list);
    assert_eq!(run["gate"]["passed"], true);
    for (path, content) in s.everything_written() {
        assert!(
            !content.contains(PROJECT),
            "{} holds the project id",
            path.display()
        );
    }

    // Every document the run settled is consumed, after the record.
    let mut all: Vec<String> = ACCEPTED
        .iter()
        .chain(&REJECTED)
        .map(|s| s.to_string())
        .collect();
    all.sort();
    assert_eq!(consumed(&s), all);
}

#[test]
fn a_gate_failure_publishes_nothing_and_records_why() {
    // T2.3's third answer, a real recording: the gate failed it on
    // third-party marks then, and fails it on more now (T1.1b).
    let s = Scratch::fixtures();
    let (report, http) = s.run(&config(5.0), recording("response.sse"));
    assert_eq!(http.calls(), 1);
    let Outcome::GateFailed { version, failures } = &report.record.outcome else {
        panic!("expected a gate failure, got {:?}", report.record.outcome);
    };
    assert_eq!(*version, 2);
    assert!(
        failures.iter().any(|f| f.contains("third-party mark")),
        "{failures:?}"
    );
    assert!(!s.published().join("v2.json").exists(), "nothing published");
    assert!(
        !s.record().join("v2.json").exists(),
        "no version in the record"
    );
    let gate: Value = serde_json::from_slice(&s.file("gate.json")).unwrap();
    assert_eq!(gate["passed"], false);
    let run = s.run_json();
    assert_eq!(run["outcome"]["kind"], "gate_failed");
    assert!(!run["outcome"]["failures"].as_array().unwrap().is_empty());
    // Answered and billed: the batch is not sent again.
    assert_eq!(consumed(&s).len(), ACCEPTED.len() + REJECTED.len());
}

/// A publisher whose live version is v2 while its previous slot holds v3: a
/// rollback from v3 to v2. It records every version it is asked to publish.
struct RolledBackPublisher {
    base: Published,
    dir: PathBuf,
    published: std::cell::RefCell<Vec<u32>>,
}

impl Publisher for RolledBackPublisher {
    fn current(&self) -> anyhow::Result<Option<Published>> {
        Ok(Some(self.base.clone()))
    }

    fn highest_known(&self) -> anyhow::Result<Option<u32>> {
        // v3 is kept for rollback; a new pack must not reuse its number.
        Ok(Some(3))
    }

    fn publish(
        &self,
        base: Option<&Published>,
        version: u32,
        text: &str,
    ) -> anyhow::Result<Receipt> {
        assert_eq!(base.map(|b| b.version), Some(self.base.version));
        std::fs::create_dir_all(&self.dir).unwrap();
        std::fs::write(self.dir.join(format!("v{version}.json")), text).unwrap();
        self.published.borrow_mut().push(version);
        Ok(Receipt {
            target: "directory".to_string(),
            version,
        })
    }
}

#[test]
fn after_a_rollback_the_next_run_does_not_reuse_the_rolled_back_number() {
    // #25: current is v2, previous is the bad v3. The next candidate is v4,
    // so a phone that already fetched v3 does not skip a different pack that
    // carries the same number.
    let s = Scratch::fixtures();
    let base = Published {
        version: 2,
        text: std::fs::read_to_string(repo().join("definitions/v2.json")).unwrap(),
    };
    let publisher = RolledBackPublisher {
        base,
        dir: s.published(),
        published: std::cell::RefCell::new(Vec::new()),
    };
    let http = ReplayHttp::new(200, v2_answer());
    let report = s.run_publisher(&config(5.0), &http, &publisher, &PassThroughTriage, RUN_ID);
    assert!(
        report.record.outcome.published(),
        "{:?}",
        report.record.outcome
    );
    assert_eq!(report.record.published_before, Some(2));
    assert_eq!(report.record.candidate_version, Some(4));
    assert_eq!(*publisher.published.borrow(), [4]);
    assert!(s.published().join("v4.json").exists());
    assert!(!s.published().join("v3.json").exists());
}

#[test]
fn a_version_that_loses_recall_fails_the_gate() {
    // Ten of v1's families replaced under their own ids by a family that only
    // fires on water notices: valid, every id kept (so the merge carries
    // nothing in their place), but FAKE recall falls below v1. Before T6.6's
    // merge this test sent v1's first three families alone; the merge now
    // keeps the other 31, so a weaker answer has to replace families to lose
    // recall, and the gate still refuses it.
    let s = Scratch::fixtures();
    let weaker: Vec<Value> = v1()["families"]
        .as_array()
        .unwrap()
        .iter()
        .take(10)
        .map(|f| {
            let mut w = water_family();
            w["id"] = f["id"].clone();
            w
        })
        .collect();
    let (report, _) = s.run(&config(5.0), answer_with(&Value::Array(weaker)));
    let Outcome::GateFailed { failures, .. } = &report.record.outcome else {
        panic!("expected a gate failure, got {:?}", report.record.outcome);
    };
    assert!(
        failures.iter().any(|f| f.contains("FAKE recall fell")),
        "{failures:?}"
    );
    assert!(!s.published().join("v2.json").exists());
    let run = s.run_json();
    assert_eq!(run["merge"]["replaced"].as_array().unwrap().len(), 10);
}

#[test]
fn an_answer_that_is_not_families_publishes_nothing() {
    let s = Scratch::fixtures();
    let bad = serde_json::json!([{"id": "only-an-id"}]);
    let (report, _) = s.run(&config(5.0), answer_with(&bad));
    assert!(matches!(report.record.outcome, Outcome::GateFailed { .. }));
    assert!(!s.published().join("v2.json").exists());
    let run = s.run_json();
    assert!(
        run["outcome"]["failures"][0]
            .as_str()
            .unwrap()
            .contains("does not match the definitions schema")
    );
}

#[test]
fn a_wrap_failure_does_not_carry_the_model_text_into_run_or_gate_json() {
    // #34: serde quotes the offending value and the model-chosen family id.
    // Neither may reach run.json or gate.json, which are described as free of
    // submission and model text; the raw answer is kept in response.sse.
    let s = Scratch::fixtures();
    let marker = "ZEPHWRAP";
    let mut family = water_family();
    family["id"] = serde_json::json!("zephwrap-family");
    family["name"] = serde_json::json!(format!("{marker} name"));
    let (report, _) = s.run(&config(5.0), answer_with(&serde_json::json!([family])));
    assert!(
        matches!(report.record.outcome, Outcome::GateFailed { .. }),
        "{:?}",
        report.record.outcome
    );
    let run = String::from_utf8(s.file("run.json")).unwrap();
    let gate = String::from_utf8(s.file("gate.json")).unwrap();
    for text in [&run, &gate] {
        assert!(!text.contains(marker), "{text}");
    }
    assert!(
        run.contains("does not match the definitions schema"),
        "the failure still says what went wrong: {run}"
    );
}

#[test]
fn the_spend_guard_stops_the_run_before_a_call_over_the_ceiling() {
    // The distil body's worst case (the full 65,536-token output cap at list
    // price alone is about $1.31) is far over a $0.50 ceiling.
    let s = Scratch::fixtures();
    let (report, http) = s.run(&config(0.50), recording("repair.response.sse"));
    assert_eq!(http.calls(), 0, "nothing was sent");
    let Outcome::OverBudget { reason } = &report.record.outcome else {
        panic!(
            "expected the guard to stop the run, got {:?}",
            report.record.outcome
        );
    };
    assert!(reason.contains("refusing to send"), "{reason}");
    assert!(!s.published().join("v2.json").exists());
    let run = s.run_json();
    assert_eq!(run["outcome"]["kind"], "over_budget");
    assert_eq!(run["calls"][0]["sent"], false);
    assert!(
        run["calls"][0]["estimate"]["worst_case_usd"]
            .as_f64()
            .unwrap()
            > 0.50
    );
    assert_eq!(run["spend"]["spent_usd"], 0.0);
    assert!(
        !s.record().join("request.json").exists(),
        "no request was written"
    );
    // Nothing spent on them: the accepted submissions wait for the next run.
    let mut rejected: Vec<String> = REJECTED.iter().map(|s| s.to_string()).collect();
    rejected.sort();
    assert_eq!(consumed(&s), rejected);
}

#[test]
fn a_run_with_nothing_new_calls_no_model() {
    let s = Scratch::fixtures();
    for id in ACCEPTED {
        std::fs::remove_file(s.submissions().join(format!("{id}.json"))).unwrap();
    }
    let (report, http) = s.run(&config(5.0), v2_answer());
    assert_eq!(http.calls(), 0);
    assert!(matches!(report.record.outcome, Outcome::NothingNew { .. }));
    assert!(!s.published().join("v2.json").exists());
    assert_eq!(s.run_json()["outcome"]["kind"], "nothing_new");
}

#[test]
fn no_raw_unredacted_text_reaches_a_run_record() {
    // A document that breaks the contract by sending raw text: an
    // undiallable number, an e-mail, an OTP and a per-victim link.
    let s = Scratch::fixtures();
    let raw = [
        "0123456789",
        "helpdesk@mail.example",
        "482913",
        "verify?id=AB12CD34",
    ];
    let text = format!(
        "Your water supply stops today. Call {} or mail {}, share OTP {} and pay at https://pay.example/{}",
        raw[0], raw[1], raw[2], raw[3]
    );
    let doc = serde_json::json!({
        "schema": 1, "text": text, "verdict": "ASK", "stage": "settled",
        "definitions_version": 1, "lang": "en", "channel": "sms",
        "consent": {"accepted": true, "screen": 1}, "created_at": "2026-11-15T08:30:00Z",
    });
    std::fs::write(s.submissions().join("sub-raw.json"), doc.to_string()).unwrap();

    let (report, _) = s.run(&config(5.0), v2_answer());
    assert!(report.record.outcome.published());
    let written = s.everything_written();
    assert!(written.len() > 5);
    for (path, content) in &written {
        for r in raw {
            assert!(
                !content.contains(r),
                "{} holds raw text the redaction removes",
                path.display()
            );
        }
    }
    // The model was sent the brain's redaction of it, flagged in run.json.
    let request = String::from_utf8(s.file("request.json")).unwrap();
    assert!(request.contains("Call [NUMBER] or mail [EMAIL]"));
    let run = s.run_json();
    let entry = run["inputs"]["accepted"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "sub-raw")
        .cloned()
        .expect("sub-raw is accepted");
    assert_eq!(entry["redaction_changed"], true);
    // run.json names submissions by id: no text at all, redacted or not.
    let run_text = String::from_utf8(s.file("run.json")).unwrap();
    assert!(!run_text.contains("water supply stops today"));
    assert!(!run_text.contains("water connection will be cut"));
}

#[test]
fn a_distiller_for_another_model_or_location_is_refused() {
    // A model with no price entry is refused; another location is a
    // parameter now and is accepted.
    let http = ReplayHttp::new(200, Vec::new());
    let mut cfg = config(5.0);
    cfg.distiller_model = "some-other-model".to_string();
    let err = LabDistiller::new(&cfg, &http, &NoCredential)
        .err()
        .expect("refused");
    assert!(err.to_string().contains("no list price"), "{err}");
    let mut cfg = config(5.0);
    cfg.location = "elsewhere".to_string();
    assert!(LabDistiller::new(&cfg, &http, &NoCredential).is_ok());
}

#[test]
fn a_version_that_calls_a_real_message_fake_fails_the_gate() {
    // A family whose two phrases sit in the test set's genuine OTP message
    // (en-001) calls it FAKE: one such case fails the whole version.
    let s = Scratch::fixtures();
    let mut families = v1()["families"].as_array().unwrap().clone();
    let mut fam = water_family();
    fam["id"] = Value::from("otp-lookalike");
    fam["phrases"] = serde_json::json!(["valid for 5 mins", "do not share it with anyone"]);
    families.push(fam);
    let (report, _) = s.run(&config(5.0), answer_with(&Value::Array(families)));
    let Outcome::GateFailed { failures, .. } = &report.record.outcome else {
        panic!("expected a gate failure, got {:?}", report.record.outcome);
    };
    assert!(
        failures
            .iter()
            .any(|f| f.contains("REAL message(s) called FAKE") && f.contains("en-001")),
        "{failures:?}"
    );
    assert!(!s.published().join("v2.json").exists());
}

/// The brain's gate on a candidate as it stands, without the run's merge:
/// v1 as the published version, the repository's gate inputs.
fn gate_unmerged(families: Vec<Value>) -> clarity_core::gate::GateResult {
    let cfg = config(5.0);
    let text = clarity_lab::distill::wrap(2, clarity_lab::request::MODEL, STARTED_AT, families)
        .expect("the candidate wraps");
    let published = Definitions::from_json(&v1().to_string()).unwrap();
    gate_candidate(
        &text,
        Some(&published),
        &required_ids(&cfg.prompts).unwrap(),
        &clarity_brain::removed::removed_id_list(
            &clarity_brain::removed::load_removals(&cfg.removals).unwrap(),
        ),
        &load_allowlist(&cfg.allowlist).unwrap(),
        &load_cases(&cfg.testset).unwrap(),
    )
}

fn v1_without(id: &str) -> Vec<Value> {
    v1()["families"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["id"] != serde_json::json!(id))
        .cloned()
        .collect()
}

#[test]
fn the_brains_gate_still_fails_a_candidate_that_drops_a_published_family_id() {
    // The cross-check finding T2.1f closes: the brain's gate is the lab's, so
    // a candidate that drops a family id the published version holds cannot
    // pass. Only the user's removal records excuse a drop, and they do not
    // name `gas-water-cut`, so the drop fails. `gas-water-cut` fires nowhere on the test set and is not
    // one of the prompt's required ids, so the drop is the only failure.
    // T6.6's merge means a run never hands the gate such a candidate (the
    // next test); the gate itself is unchanged and still refuses one.
    let r = gate_unmerged(v1_without("gas-water-cut"));
    assert!(!r.passed);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    assert!(
        r.failures[0].contains("gas-water-cut") && r.failures[0].contains("dropped"),
        "{}",
        r.failures[0]
    );
}

#[test]
fn an_answer_that_leaves_out_a_published_family_carries_it_unchanged() {
    // The same drop through a whole run, with the new family the
    // submissions call for: the merge keeps `gas-water-cut` byte for byte as
    // published, so nothing is dropped and the version publishes, with the
    // carried id in the record.
    let s = Scratch::fixtures();
    let mut answer = v1_without("gas-water-cut");
    answer.push(water_family());
    let (report, _) = s.run(&config(5.0), answer_with(&Value::Array(answer)));
    assert!(
        report.record.outcome.published(),
        "{:?}",
        report.record.outcome
    );
    let v2: Value =
        serde_json::from_str(&std::fs::read_to_string(s.published().join("v2.json")).unwrap())
            .unwrap();
    let carried = v2["families"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == serde_json::json!("gas-water-cut"))
        .expect("v2 keeps gas-water-cut");
    let published = v1()["families"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == serde_json::json!("gas-water-cut"))
        .cloned()
        .unwrap();
    assert_eq!(carried, &published);
    let run = s.run_json();
    assert_eq!(
        run["merge"]["carried"],
        serde_json::json!(["gas-water-cut"])
    );
    // Answered and billed: the batch is not paid for again.
    assert_eq!(consumed(&s), all_fixture_ids());
}

#[test]
fn the_brains_gate_still_fails_a_candidate_missing_a_required_id() {
    // The required-id half of the lab's gate: `pension` is one of the distill
    // prompt's 22 required ids and fires nowhere, so dropping it adds the
    // required failure (and, against the published version as previous, the
    // dropped failure too). Unchanged by T6.6.
    let r = gate_unmerged(v1_without("pension"));
    assert!(!r.passed);
    assert_eq!(r.failures.len(), 2, "{:?}", r.failures);
    assert!(
        r.failures
            .iter()
            .any(|f| f.contains("pension") && f.contains("required")),
        "{:?}",
        r.failures
    );
    assert!(
        r.failures
            .iter()
            .any(|f| f.contains("pension") && f.contains("dropped")),
        "{:?}",
        r.failures
    );
}

#[test]
fn a_required_id_the_published_version_lacks_still_fails_a_run() {
    // The merge can only carry what is published. A published version
    // without `pension` (seeded here as v1 less that family, version 1) and
    // an answer that does not supply it: the run's merged candidate still
    // misses a required id, and the gate refuses it.
    let s = Scratch::fixtures();
    let seed = s.tmp.path().join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    let mut published = v1();
    published["families"] = Value::Array(v1_without("pension"));
    std::fs::write(seed.join("v1.json"), published.to_string()).unwrap();
    let publisher = DirPublisher {
        seed: Some(seed),
        dir: s.published(),
    };
    let http = ReplayHttp::new(200, answer_with(&serde_json::json!([water_family()])));
    let report = s.run_publisher(&config(5.0), &http, &publisher, &PassThroughTriage, RUN_ID);
    let Outcome::GateFailed { failures, .. } = &report.record.outcome else {
        panic!("expected a gate failure, got {:?}", report.record.outcome);
    };
    assert!(
        failures
            .iter()
            .any(|f| f.contains("pension") && f.contains("required")),
        "{failures:?}"
    );
    assert!(!s.published().join("v2.json").exists(), "nothing published");
}

#[test]
fn a_changes_only_answer_publishes_after_the_merge() {
    // The T6.5 failure in its fixed form: an answer holding only the family
    // the submissions call for. Before T6.6's merge the gate saw that one
    // family alone and refused it on 33 dropped ids and 21 missing required
    // ids; merged over v1 it is v1 plus the new family, the same version the
    // whole-set fixture answer publishes.
    let s = Scratch::fixtures();
    let (report, _) = s.run(
        &config(5.0),
        answer_with(&serde_json::json!([water_family()])),
    );
    assert!(
        report.record.outcome.published(),
        "{:?}",
        report.record.outcome
    );
    let changes_only = std::fs::read(s.published().join("v2.json")).unwrap();

    let whole = Scratch::fixtures();
    let (report, _) = whole.run(&config(5.0), v2_answer());
    assert!(report.record.outcome.published());
    assert_eq!(
        changes_only,
        std::fs::read(whole.published().join("v2.json")).unwrap(),
        "a changes-only answer and the whole set publish the same bytes"
    );
    let run = s.run_json();
    assert_eq!(run["merge"]["answered"], 1);
    assert_eq!(
        run["merge"]["added"],
        serde_json::json!(["water-reconnection-fee"])
    );
    assert_eq!(
        run["merge"]["carried"].as_array().unwrap().len(),
        v1()["families"].as_array().unwrap().len()
    );
}

/// T6.5's two paid answers, kept under `lab/runs/t6.5/`.
fn t65_answer(run: &str) -> Vec<u8> {
    std::fs::read(repo().join("lab/runs/t6.5").join(run).join("response.sse"))
        .expect("the T6.5 record is committed")
}

#[test]
fn t65_first_answer_still_fails_on_its_hygiene_over_v1() {
    // `clarity-brain-rr8j2`: a whole from-scratch set of 38 families. Its
    // invented `tax-refund` (common-word patterns, replacing v1's) still
    // fails the gate. Its `army-buyer-advance`, which failed T6.5's gate on a
    // third-party mark, is a removed id since T6.6's block: it is dropped
    // before the merge and never reaches the gate at all.
    let s = Scratch::fixtures();
    let (report, _) = s.run(&config(5.0), t65_answer("run-20261117T070955Z"));
    let Outcome::GateFailed { failures, .. } = &report.record.outcome else {
        panic!("expected a gate failure, got {:?}", report.record.outcome);
    };
    assert!(
        failures.iter().any(|f| f.contains("[tax-refund]")),
        "{failures:?}"
    );
    assert!(
        !failures.iter().any(|f| f.contains("army-buyer-advance")),
        "{failures:?}"
    );
    let blocked = &s.run_json()["blocked"];
    assert!(
        blocked
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["id"] == "army-buyer-advance" && b["from"] == "answer"),
        "{blocked}"
    );
    assert!(!s.published().join("v2.json").exists());
}

#[test]
fn a_run_with_nothing_published_refuses_before_any_call() {
    // Both T6.5 runs were made against an empty parameter pair: the brain
    // wrote "version 1" from nothing, with no previous definitions in the
    // request. It now refuses that before reading the queue or spending; the
    // submissions stay pending.
    let s = Scratch::fixtures();
    let publisher = DirPublisher {
        seed: None,
        dir: s.published(),
    };
    let http = ReplayHttp::new(200, v2_answer());
    let report = s.run_publisher(&config(5.0), &http, &publisher, &PassThroughTriage, RUN_ID);
    assert_eq!(http.calls(), 0, "nothing was sent");
    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a refusal, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "published version");
    assert!(reason.contains("nothing is published"), "{reason}");
    assert_eq!(report.record.spend.spent_usd, 0.0);
    assert!(consumed(&s).is_empty(), "every submission stays pending");
    assert!(!s.published().join("v1.json").exists(), "nothing published");
}

/// A triage that spends, as T6.3's model calls will: it charges the guard
/// before handing every submission on in one cluster.
struct SpendingTriage {
    usd: f64,
}

impl Triage for SpendingTriage {
    fn name(&self) -> &str {
        "spending-test-triage"
    }

    fn triage(
        &self,
        submissions: &[clarity_brain::submission::Submission],
        current: Option<&clarity_core::Compiled>,
        guard: &mut clarity_brain::spend::SpendGuard,
    ) -> anyhow::Result<clarity_brain::triage::TriageOutcome> {
        guard.charge(&Usage {
            cost_usd_list: self.usd,
            ..Usage::default()
        });
        PassThroughTriage.triage(submissions, current, guard)
    }
}

#[test]
fn the_spend_guard_counts_what_the_run_already_spent() {
    // $5 covers the distil call's worst case on its own, but not after the
    // triage stage has spent $4 of it.
    let s = Scratch::fixtures();
    let (report, http) = s.run_with(&config(5.0), v2_answer(), &SpendingTriage { usd: 4.0 });
    assert_eq!(http.calls(), 0, "the distil call was not sent");
    assert!(matches!(report.record.outcome, Outcome::OverBudget { .. }));
    let run = s.run_json();
    assert_eq!(run["spend"]["spent_usd"], 4.0);
    assert_eq!(run["config"]["triage"], "spending-test-triage");
    assert!(!s.published().join("v2.json").exists());

    // With less spent first, the same run goes ahead.
    let s = Scratch::fixtures();
    let (report, http) = s.run_with(&config(5.0), v2_answer(), &SpendingTriage { usd: 0.5 });
    assert_eq!(http.calls(), 1);
    assert!(report.record.outcome.published());
    assert!(report.record.spend.spent_usd > 0.5);
    assert!(report.record.spend.spent_usd <= 5.0);
}

fn all_fixture_ids() -> Vec<String> {
    let mut all: Vec<String> = ACCEPTED
        .iter()
        .chain(&REJECTED)
        .map(|s| s.to_string())
        .collect();
    all.sort();
    all
}

#[test]
fn a_call_answered_with_an_error_is_failed_consumed_and_charged_its_worst_case() {
    // The request left and was answered with a 400: it may be billed, so the
    // batch is not sent again, and the guard is charged the call's worst case.
    let s = Scratch::fixtures();
    let error = br#"{"error":{"code":400,"message":"Request contains an invalid argument.","status":"INVALID_ARGUMENT"}}"#;
    let http = ReplayHttp::new(400, error.to_vec());
    let report = s.run_http(&config(5.0), &http, &PassThroughTriage, RUN_ID);
    assert_eq!(http.calls(), 1);
    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a failed call, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "distil call");
    assert!(reason.contains("INVALID_ARGUMENT"), "{reason}");
    let run = s.run_json();
    assert_eq!(run["outcome"]["kind"], "failed");
    let call = &run["calls"][0];
    assert_eq!(call["sent"], true);
    assert!(call["usage"].is_null());
    let worst = call["estimate"]["worst_case_usd"].as_f64().unwrap();
    assert!(worst > 0.0);
    assert_eq!(call["charged_usd"].as_f64().unwrap(), worst);
    assert_eq!(run["spend"]["spent_usd"].as_f64().unwrap(), worst);
    assert!(s.record().join("error.json").exists(), "the error is kept");
    assert!(s.record().join("request.json").exists());
    assert!(!s.record().join("response.sse").exists());
    assert!(run["gate"].is_null(), "the run never reached the gate");
    assert!(!s.published().join("v2.json").exists(), "nothing published");
    assert_eq!(consumed(&s), all_fixture_ids());
}

#[test]
fn a_retryable_distil_answer_keeps_the_batch_pending_and_charges_the_worst_case() {
    // #32: a quota refusal or an overloaded service is not an answer, so the
    // same batch may be tried again; the call is kept as evidence and the
    // guard still keeps its conservative charge.
    for status in [429u16, 503] {
        let s = Scratch::fixtures();
        let http = ReplayHttp::new(
            status,
            format!(
                r#"{{"error":{{"code":{status},"message":"try later","status":"UNAVAILABLE"}}}}"#
            ),
        );
        let report = s.run_http(&config(5.0), &http, &PassThroughTriage, RUN_ID);
        assert_eq!(http.calls(), 1);
        let Outcome::Failed { stage, reason } = &report.record.outcome else {
            panic!("expected a failed call, got {:?}", report.record.outcome);
        };
        assert_eq!(stage, "distil call");
        assert!(reason.contains(&status.to_string()), "{reason}");
        let run = s.run_json();
        assert_eq!(run["calls"].as_array().unwrap().len(), 1);
        assert_eq!(run["calls"][0]["sent"], true);
        assert!(s.record().join("error.json").exists(), "the error is kept");
        let worst = run["calls"][0]["estimate"]["worst_case_usd"]
            .as_f64()
            .unwrap();
        assert!(worst > 0.0);
        assert_eq!(run["calls"][0]["charged_usd"].as_f64().unwrap(), worst);
        assert_eq!(run["spend"]["spent_usd"].as_f64().unwrap(), worst);
        // Nothing was answered, so nothing is settled but the rejected
        // documents; the accepted batch waits for the next run.
        let mut rejected: Vec<String> = REJECTED.iter().map(|s| s.to_string()).collect();
        rejected.sort();
        assert_eq!(consumed(&s), rejected);
        let store = DirSubmissionStore::new(s.submissions());
        let pending: Vec<String> = store.pending().unwrap().into_iter().map(|p| p.id).collect();
        assert_eq!(pending, ACCEPTED);
    }
}

/// An HTTP slot that never answers: the POST fails at the transport level.
struct NoAnswerHttp {
    posts: std::cell::Cell<usize>,
}

impl clarity_lab::http::Http for NoAnswerHttp {
    fn post(
        &self,
        _req: &clarity_lab::http::HttpRequest,
    ) -> anyhow::Result<clarity_lab::http::HttpResponse> {
        self.posts.set(self.posts.get() + 1);
        anyhow::bail!("connection reset by peer")
    }
}

#[test]
fn a_connection_failure_keeps_the_batch_pending() {
    // #32: no response at all may equally succeed on the next run.
    let s = Scratch::fixtures();
    let http = NoAnswerHttp {
        posts: std::cell::Cell::new(0),
    };
    let publisher = DirPublisher {
        seed: Some(seed_v1(s.tmp.path())),
        dir: s.published(),
    };
    let report = s.run_publisher(&config(5.0), &http, &publisher, &PassThroughTriage, RUN_ID);
    assert_eq!(http.posts.get(), 1, "the request was attempted");
    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a failed call, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "distil call");
    assert!(reason.contains("connection reset"), "{reason}");
    let run = s.run_json();
    assert_eq!(run["calls"][0]["sent"], true);
    let mut rejected: Vec<String> = REJECTED.iter().map(|s| s.to_string()).collect();
    rejected.sort();
    assert_eq!(consumed(&s), rejected);
    let store = DirSubmissionStore::new(s.submissions());
    let pending: Vec<String> = store.pending().unwrap().into_iter().map(|p| p.id).collect();
    assert_eq!(pending, ACCEPTED);
}

#[test]
fn a_200_answer_with_an_unusable_stream_is_settled_not_retried() {
    // #32: the service answered (HTTP 200) but the stream is not usable. It
    // was generated and may be billed, so the batch is settled; the raw
    // stream is kept for diagnosis.
    let s = Scratch::fixtures();
    let stream = b"data: this is not the recorded event stream\n\n".to_vec();
    let http = ReplayHttp::new(200, stream.clone());
    let report = s.run_http(&config(5.0), &http, &PassThroughTriage, RUN_ID);
    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a failed call, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "distil call");
    assert!(reason.contains("the stream is saved"), "{reason}");
    assert_eq!(s.file("response.sse"), stream, "the answer is kept");
    assert_eq!(consumed(&s), all_fixture_ids());
}

#[test]
fn an_answer_cut_off_before_stop_is_failed_charged_and_consumed() {
    // Answered and billed, but not a clean STOP: the families are not used,
    // the actual usage is charged and the batch is not paid for again.
    let s = Scratch::fixtures();
    let answer = String::from_utf8(answer_with(&v1()["families"]))
        .unwrap()
        .replace(r#""finishReason":"STOP""#, r#""finishReason":"MAX_TOKENS""#);
    assert!(answer.contains("MAX_TOKENS"), "the fixture is cut off");
    let (report, http) = s.run(&config(5.0), answer.clone().into_bytes());
    assert_eq!(http.calls(), 1);
    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a failed answer, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "distil answer");
    assert!(reason.contains("MAX_TOKENS"), "{reason}");
    let merged = merge_stream(&answer).unwrap();
    let usage = Usage::from_metadata(&merged["usageMetadata"]);
    assert!(usage.cost_usd_list > 0.0);
    assert_eq!(report.record.calls[0].charged_usd, usage.cost_usd_list);
    assert_eq!(report.record.spend.spent_usd, usage.cost_usd_list);
    assert_eq!(
        s.file("response.sse"),
        answer.as_bytes(),
        "the answer is kept"
    );
    assert!(!s.published().join("v2.json").exists(), "nothing published");
    assert!(!s.record().join("v2.json").exists());
    assert_eq!(consumed(&s), all_fixture_ids());
}

#[test]
fn a_settled_batch_is_never_sent_again_and_a_stopped_one_is() {
    let s = Scratch::fixtures();

    // The guard stops the first run: nothing sent, the batch stays pending.
    let http = ReplayHttp::new(200, v2_answer());
    let first = s.run_http(&config(0.50), &http, &PassThroughTriage, "run-1");
    assert!(matches!(first.record.outcome, Outcome::OverBudget { .. }));
    assert_eq!(http.calls(), 0);

    // The next run, with room, sends that same batch and publishes.
    let http = ReplayHttp::new(200, v2_answer());
    let second = s.run_http(&config(5.0), &http, &PassThroughTriage, "run-2");
    assert!(
        second.record.outcome.published(),
        "{:?}",
        second.record.outcome
    );
    assert_eq!(http.calls(), 1);
    let sent: Vec<&str> = second
        .record
        .inputs
        .accepted
        .iter()
        .map(|a| a.id.as_str())
        .collect();
    assert_eq!(sent, ACCEPTED);
    assert_eq!(consumed(&s), all_fixture_ids());

    // A third run finds nothing pending: no call, nothing published, and the
    // version the second run published is the one phones still have.
    let http = ReplayHttp::new(200, v2_answer());
    let third = s.run_http(&config(5.0), &http, &PassThroughTriage, "run-3");
    assert_eq!(http.calls(), 0, "a settled batch is not paid for twice");
    assert!(matches!(third.record.outcome, Outcome::NothingNew { .. }));
    assert_eq!(third.record.inputs.pending, 0);
    assert_eq!(third.record.published_before, Some(2));
    assert!(!s.published().join("v3.json").exists());
}

#[test]
fn the_per_run_cap_takes_the_oldest_and_leaves_the_rest_pending() {
    // Oldest first by created_at: sub-0001 to sub-0004 fit under a cap of
    // four (sub-0004 is rejected); sub-0005 is deferred, not consumed.
    let s = Scratch::fixtures();
    let mut cfg = config(5.0);
    cfg.max_submissions_per_run = 4;
    let (report, _) = s.run(&cfg, v2_answer());
    assert!(report.record.outcome.published());
    let inputs = &report.record.inputs;
    assert_eq!(inputs.pending, 5);
    assert_eq!(inputs.deferred, 1);
    let rejected: Vec<&str> = inputs.rejected.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(rejected, ["sub-0004"]);
    assert_eq!(
        consumed(&s),
        ["sub-0001", "sub-0002", "sub-0003", "sub-0004"]
    );
    let run = s.run_json();
    assert_eq!(run["inputs"]["deferred"], 1);
}

#[test]
fn the_published_version_also_passes_the_labs_gate() {
    // The brain's gate is the lab's (T2.1f). The version the fixture run
    // publishes must also pass the lab's file-based gate, required and
    // dropped ids included, so the two agree here.
    let s = Scratch::fixtures();
    let cfg = config(5.0);
    let (report, _) = s.run(&cfg, v2_answer());
    assert!(report.record.outcome.published());
    let r = clarity_lab::distill::gate_file(
        &s.published().join("v2.json"),
        Some(&repo().join("definitions/v1.json")),
        &cfg.prompts,
        None,
        &cfg.testset,
        &cfg.allowlist,
    )
    .expect("the lab's gate runs");
    assert!(r.passed, "{:?}", r.failures);
}

/// A publisher whose write fails, as a Remote Config outage does. Its
/// `current` is the repository's published version, as the directory seed's.
struct FailingPublisher {
    current: Option<Published>,
}

impl Publisher for FailingPublisher {
    fn current(&self) -> anyhow::Result<Option<Published>> {
        Ok(self.current.clone())
    }

    fn highest_known(&self) -> anyhow::Result<Option<u32>> {
        Ok(self.current.as_ref().map(|p| p.version))
    }

    fn publish(
        &self,
        _base: Option<&Published>,
        _version: u32,
        _text: &str,
    ) -> anyhow::Result<Receipt> {
        anyhow::bail!("the Remote Config API answered HTTP 503")
    }
}

#[test]
fn a_failed_publish_keeps_the_candidate_and_leaves_the_batch_pending() {
    let s = Scratch::fixtures();
    let cfg = config(5.0);
    let failing = FailingPublisher {
        current: Some(Published {
            version: 1,
            text: std::fs::read_to_string(repo().join("definitions/v1.json")).unwrap(),
        }),
    };
    let http = ReplayHttp::new(200, v2_answer());
    let report = s.run_publisher(&cfg, &http, &failing, &PassThroughTriage, RUN_ID);
    assert_eq!(http.calls(), 1);

    // The outcome names the stage and the failure, and nothing was published.
    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a failed publish, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "publish");
    assert!(reason.contains("503"), "{reason}");
    assert!(!s.published().join("v2.json").exists(), "nothing published");
    assert_eq!(s.run_json()["outcome"]["kind"], "failed");
    assert_eq!(s.run_json()["outcome"]["stage"], "publish");

    // The gated candidate is kept byte for byte, beside the gate report that
    // passed it, and it is a version the lab's own gate accepts.
    assert!(s.record().join("gate.json").exists());
    let gate: Value = serde_json::from_slice(&s.file("gate.json")).unwrap();
    assert_eq!(gate["passed"], true);
    let candidate = s.file("v2.json");
    let defs = Definitions::from_json(std::str::from_utf8(&candidate).unwrap())
        .expect("the kept candidate loads");
    assert_eq!(defs.version, 2);
    let r = clarity_lab::distill::gate_file(
        &s.record().join("v2.json"),
        Some(&repo().join("definitions/v1.json")),
        &cfg.prompts,
        None,
        &cfg.testset,
        &cfg.allowlist,
    )
    .expect("the lab's gate runs");
    assert!(r.passed, "{:?}", r.failures);

    // Rejected documents stay consumed; the accepted batch is retryable, so
    // the store still lists it and run.json does not claim it consumed.
    let rejected: Vec<String> = {
        let mut v: Vec<String> = REJECTED.iter().map(|s| s.to_string()).collect();
        v.sort();
        v
    };
    assert_eq!(consumed(&s), rejected);
    let store = DirSubmissionStore::new(s.submissions());
    let pending: Vec<String> = store.pending().unwrap().into_iter().map(|p| p.id).collect();
    assert_eq!(pending, ACCEPTED);
    let run = s.run_json();
    assert_eq!(run["consumed"], serde_json::json!(rejected));
    assert_eq!(ids(&run["inputs"]["accepted"]), ACCEPTED);

    // A later run with a working publisher publishes the same version.
    let http = ReplayHttp::new(200, v2_answer());
    let second = s.run_http(&cfg, &http, &PassThroughTriage, "run-2");
    assert_eq!(http.calls(), 1, "the same batch was sent again");
    assert_eq!(
        second.record.outcome,
        Outcome::Published {
            version: 2,
            target: "directory".to_string(),
        }
    );
    assert!(s.published().join("v2.json").exists());
    assert_eq!(
        std::fs::read(s.records().join("run-2/v2.json")).unwrap(),
        std::fs::read(s.published().join("v2.json")).unwrap(),
        "the retry publishes the kept candidate"
    );
    assert_eq!(consumed(&s), all_fixture_ids());
}

/// A record store whose write always fails, whatever the backend.
struct FailingRecorder;

impl clarity_brain::record::RunRecorder for FailingRecorder {
    fn preflight(&self, _run_id: &str) -> anyhow::Result<()> {
        // The destination looks writable; the store fails only at the write,
        // which is the failure this fake exists to exercise.
        Ok(())
    }

    fn record(
        &self,
        _run_id: &str,
        _files: &[clarity_brain::record::RecordFile],
    ) -> anyhow::Result<String> {
        anyhow::bail!("the record store is unavailable")
    }
}

#[test]
fn an_existing_record_destination_is_refused_before_any_call() {
    // #26: the record destination is now checked before the model calls, so
    // a run that cannot keep its record spends nothing and settles nothing.
    let s = Scratch::fixtures();
    let cfg = config(5.0);
    std::fs::create_dir_all(s.records().join(RUN_ID)).unwrap();
    let http = ReplayHttp::new(200, v2_answer());
    let distiller = LabDistiller::new(&cfg, &http, &NoCredential).expect("the distiller builds");
    let store = DirSubmissionStore::new(s.submissions());
    let publisher = DirPublisher {
        seed: Some(seed_v1(s.tmp.path())),
        dir: s.published(),
    };
    let recorder = DirRecorder { root: s.records() };
    let err = run_once(
        &cfg,
        &Services {
            store: &store,
            triage: &PassThroughTriage,
            distiller: &distiller,
            publisher: &publisher,
            recorder: &recorder,
        },
        &RunSettings {
            run_id: RUN_ID.to_string(),
            started_at: STARTED_AT.to_string(),
            dry_run: false,
        },
    )
    .expect_err("the existing record is refused");
    assert!(
        format!("{err:#}").contains("already exists"),
        "the existing record is named: {err:#}"
    );
    assert_eq!(http.calls(), 0, "nothing was sent");
    assert!(
        consumed(&s).is_empty(),
        "nothing was settled: every submission waits"
    );
    assert_eq!(store.pending().unwrap().len(), 5);
    assert!(!s.published().join("v2.json").exists());
}

#[test]
fn a_failed_record_write_after_a_publish_still_consumes_the_batch() {
    // review-p6: a version is live once publish succeeded. If the record write
    // then fails, the batch must not stay pending — the next run would pay for
    // it again and publish v(N+1) from the same submissions.
    let s = Scratch::fixtures();
    let cfg = config(5.0);
    let http = ReplayHttp::new(200, v2_answer());
    let distiller = LabDistiller::new(&cfg, &http, &NoCredential).expect("the distiller builds");
    let store = DirSubmissionStore::new(s.submissions());
    let publisher = DirPublisher {
        seed: Some(seed_v1(s.tmp.path())),
        dir: s.published(),
    };
    let result = run_once(
        &cfg,
        &Services {
            store: &store,
            triage: &PassThroughTriage,
            distiller: &distiller,
            publisher: &publisher,
            recorder: &FailingRecorder,
        },
        &RunSettings {
            run_id: RUN_ID.to_string(),
            started_at: STARTED_AT.to_string(),
            dry_run: false,
        },
    )
    .expect_err("the record write failed");
    assert!(result.to_string().contains("run record"), "{result}");
    assert_eq!(
        consumed(&s),
        all_fixture_ids(),
        "the live batch was consumed"
    );

    // A later run finds nothing pending: no call, no spend, no v3.
    let http = ReplayHttp::new(200, v2_answer());
    let next = s.run_http(&cfg, &http, &PassThroughTriage, "run-2");
    assert_eq!(http.calls(), 0);
    assert!(matches!(next.record.outcome, Outcome::NothingNew { .. }));
    assert!(!s.published().join("v3.json").exists());
}

#[test]
fn an_invalid_document_id_is_consumed_by_its_real_id_but_recorded_safely() {
    // review-p6: a Firestore document id is caller-chosen. The record shows
    // `<invalid id>`, as `inputs.rejected` does, while the store still marks
    // the real id consumed so the document is never paid for twice.
    let s = Scratch::fixtures();
    let raw_id = "bad.id~x";
    let mut doc: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(brain_dir().join("tests/fixtures/submissions/sub-0001.json"))
            .unwrap(),
    )
    .unwrap();
    doc["consent"]["accepted"] = serde_json::Value::Bool(false);
    std::fs::write(
        s.submissions().join(format!("{raw_id}.json")),
        doc.to_string(),
    )
    .unwrap();

    let (report, _) = s.run(&config(5.0), v2_answer());
    assert!(report.record.outcome.published());
    let run = s.run_json();
    assert!(
        run["inputs"]["rejected"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "<invalid id>")
    );
    assert!(
        run["consumed"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("<invalid id>"))
    );
    let text = String::from_utf8(s.file("run.json")).unwrap();
    assert!(!text.contains(raw_id), "the raw id never reaches run.json");
    assert!(
        consumed(&s).contains(&raw_id.to_string()),
        "the store consumed the real id"
    );
}

#[test]
fn t65_second_answer_fails_because_it_does_not_address_the_run() {
    // `clarity-brain-qrp7f`: 380 tokens, one family, `kyc-block`, with two
    // garbled regex entries and nothing for the water-cut submissions.
    // Merged over v1 the lab's gate alone would pass it (recall no worse, no
    // false FAKE); the brain's relevance check refuses it, and it is the
    // only failure.
    let s = Scratch::fixtures();
    let (report, _) = s.run(&config(5.0), t65_answer("run-20261117T072458Z"));
    let Outcome::GateFailed { failures, .. } = &report.record.outcome else {
        panic!("expected a gate failure, got {:?}", report.record.outcome);
    };
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        failures[0].contains("does not address the run"),
        "{failures:?}"
    );
    assert!(!s.published().join("v2.json").exists(), "nothing published");
    let run = s.run_json();
    assert_eq!(run["merge"]["replaced"], serde_json::json!(["kyc-block"]));
    assert_eq!(run["merge"]["carried"].as_array().unwrap().len(), 33);
    let gate: Value = serde_json::from_slice(&s.file("gate.json")).unwrap();
    assert_eq!(gate["passed"], false, "gate.json carries the refusal too");
}

#[test]
fn an_answer_that_changes_nothing_is_not_published() {
    // v1 returned unchanged: valid and no worse, but no family was added or
    // changed for the water-cut submissions, so nothing is published.
    let s = Scratch::fixtures();
    let (report, _) = s.run(&config(5.0), answer_with(&v1()["families"]));
    let Outcome::GateFailed { failures, .. } = &report.record.outcome else {
        panic!("expected a gate failure, got {:?}", report.record.outcome);
    };
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        failures[0].contains("does not address the run"),
        "{failures:?}"
    );
}

#[test]
fn neon_goes_through_the_carbon_path_at_low_thinking_and_its_own_price() {
    // T6.6 step 2: `CLARITY_BRAIN_DISTILLER_MODEL` set to Neon changes the
    // model and nothing else. One call to Neon's endpoint at `global`, the
    // same body Carbon gets (thinking level LOW set explicitly, not Neon's
    // HIGH default), bounded and charged at Neon's list price, and the
    // published version names Neon as its writer.
    let s = Scratch::fixtures();
    let mut cfg = config(5.0);
    let neon_model = clarity_lab::cost::NEON_MODEL;
    cfg.distiller_model = neon_model.to_string();
    let (report, http) = s.run(&cfg, v2_answer());
    assert!(
        report.record.outcome.published(),
        "{:?}",
        report.record.outcome
    );
    assert_eq!(http.calls(), 1);
    let url = &http.urls()[0];
    assert!(
        url.contains(&format!(
            "/locations/global/publishers/google/models/{neon_model}:streamGenerateContent"
        )),
        "{url}"
    );
    let body: Value = serde_json::from_slice(&s.file("request.json")).unwrap();
    assert_eq!(
        body["generationConfig"]["thinkingConfig"],
        serde_json::json!({"thinkingLevel": "LOW"})
    );
    let call = &report.record.calls[0];
    assert_eq!(call.model, neon_model);
    let neon = clarity_lab::cost::NEON_PRICES;
    let expected = clarity_lab::cost::estimate_with(
        &neon,
        s.file("request.json").len(),
        cfg.max_output_tokens,
    );
    assert_eq!(call.estimate, expected, "the worst case is at Neon's price");
    let usage = call.usage.expect("the fixture reports usage");
    let list = (usage.prompt_tokens as f64 * 3.0
        + (usage.candidate_tokens + usage.thought_tokens) as f64 * 15.0)
        / 1e6;
    assert!((usage.cost_usd_list - list).abs() < 1e-12, "{usage:?}");
    assert_eq!(
        usage.cost_usd_net_of_promo, usage.cost_usd_list,
        "no promotion"
    );
    assert_eq!(call.charged_usd, usage.cost_usd_list);
    let v2 =
        Definitions::from_json(&std::fs::read_to_string(s.published().join("v2.json")).unwrap())
            .unwrap();
    assert_eq!(v2.generated_by, neon_model);

    // The same body, byte for byte, as Carbon's but for nothing: the model
    // is in the URL, not the body.
    let carbon = Scratch::fixtures();
    let (_, carbon_http) = carbon.run(&config(5.0), v2_answer());
    assert_eq!(carbon.file("request.json"), s.file("request.json"));
    assert!(carbon_http.urls()[0].contains(&format!("/models/{}:", clarity_lab::request::MODEL)));
}

// --- removed ids are blocked (T6.6, the user's decision) -------------------

/// Carbon's answer from T6.6 step 3, kept under `lab/runs/t6.6/compare/`.
fn carbon_step3_answer() -> Vec<u8> {
    let model = clarity_lab::request::MODEL;
    std::fs::read(repo().join(format!(
        "lab/runs/t6.6/compare/{model}/runs/compare-{model}/response.sse"
    )))
    .expect("the step-3 record is committed")
}

fn published_ids(s: &Scratch) -> Vec<String> {
    let v2: Value =
        serde_json::from_str(&std::fs::read_to_string(s.published().join("v2.json")).unwrap())
            .unwrap();
    ids(&v2["families"])
}

#[test]
fn carbons_step3_answer_loses_exactly_the_two_removed_families() {
    let s = Scratch::fixtures();
    let (report, _) = s.run(&config(5.0), carbon_step3_answer());
    assert!(
        report.record.outcome.published(),
        "{:?}",
        report.record.outcome
    );
    let got = published_ids(&s);
    for gone in ["army-buyer-advance", "insurance-bonus-lapse"] {
        assert!(!got.contains(&gone.to_string()), "{gone} was published");
    }
    for kept in ["govt-subsidy-fee", "fake-court-summons"] {
        assert!(got.contains(&kept.to_string()), "{kept} was dropped");
    }
    let run = s.run_json();
    assert_eq!(
        run["blocked"],
        serde_json::json!([
            {"id": "insurance-bonus-lapse", "removed": "insurance-bonus", "record": "v1/removed.json", "from": "answer"},
            {"id": "army-buyer-advance", "removed": "army-buyer-advance", "record": "v1/removed.json", "from": "answer"}
        ]),
        "in the answer's order"
    );
    assert_eq!(run["merge"]["answered"], 36, "38 answered, 2 blocked first");
}

#[test]
fn a_removed_id_never_reaches_the_gate_or_a_publish() {
    // A removed id in the answer, under its own name: it is gone before the
    // gate scores anything, so its hits are nowhere in the gate's report.
    let s = Scratch::fixtures();
    let mut removed = water_family();
    removed["id"] = serde_json::json!("crypto-doubling");
    let mut answer = v1()["families"].as_array().unwrap().clone();
    answer.push(water_family());
    answer.push(removed);
    let (report, _) = s.run(&config(5.0), answer_with(&Value::Array(answer)));
    assert!(report.record.outcome.published());
    assert!(!published_ids(&s).contains(&"crypto-doubling".to_string()));
    let gate = String::from_utf8(s.file("gate.json")).unwrap();
    assert!(!gate.contains("crypto-doubling"), "the gate never saw it");
    assert_eq!(s.run_json()["blocked"][0]["id"], "crypto-doubling");
}

#[test]
fn with_no_removal_records_nothing_is_blocked() {
    // The same Carbon answer with an empty removals directory: nothing is
    // blocked, so both families reach the gate. Step 3's gate passed them;
    // since T1.1c the brand tripwire catches the misspelt mark in
    // `army-buyer-advance` ("cisef personnel buying", one letter from
    // `cisf`), so the gate fails the run on that one issue and nothing is
    // published. The removal block is no longer the only thing between this
    // family and a publish.
    let s = Scratch::fixtures();
    let empty = s.tmp.path().join("no-removals");
    std::fs::create_dir_all(&empty).unwrap();
    let mut cfg = config(5.0);
    cfg.removals = empty;
    let (report, _) = s.run(&cfg, carbon_step3_answer());
    let Outcome::GateFailed { failures, .. } = &report.record.outcome else {
        panic!("expected a gate failure, got {:?}", report.record.outcome);
    };
    let brand: Vec<&String> = failures
        .iter()
        .filter(|f| f.contains("third-party mark"))
        .collect();
    assert_eq!(brand.len(), 1, "{failures:?}");
    assert!(brand[0].contains("army-buyer-advance"), "{}", brand[0]);
    assert!(brand[0].contains("cisef (near cisf)"), "{}", brand[0]);
    assert!(!s.published().join("v2.json").exists(), "nothing published");
    assert_eq!(s.run_json()["blocked"], serde_json::json!([]));
}

#[test]
fn with_an_empty_removals_directory_a_passing_answer_publishes() {
    // review-p1d finding 8, the other half of the empty-removals story: the
    // answer that passes the gate is the fixture `answer-v2.sse` (v1's
    // families as T2.3b left them plus the water family; the triage fixture
    // is not a distil answer at all). With no removal record anywhere,
    // nothing is blocked and nothing fails, so the run publishes v2 end to
    // end: the written version, the record's byte-identical copy, the gate's
    // pass, an empty `blocked` and the consumed batch.
    let s = Scratch::fixtures();
    let empty = s.tmp.path().join("no-removals");
    std::fs::create_dir_all(&empty).unwrap();
    let mut cfg = config(5.0);
    cfg.removals = empty;
    let (report, http) = s.run(&cfg, v2_answer());
    assert_eq!(http.calls(), 1, "one distil call");
    assert_eq!(
        report.record.outcome,
        Outcome::Published {
            version: 2,
            target: "directory".to_string(),
        }
    );
    let published = std::fs::read_to_string(s.published().join("v2.json")).unwrap();
    let defs = Definitions::from_json(&published).expect("the published version loads");
    assert_eq!(defs.version, 2);
    defs.clone()
        .compile()
        .expect("the published version compiles");
    assert!(
        defs.families
            .iter()
            .any(|f| f.id == "water-reconnection-fee")
    );
    assert_eq!(s.file("v2.json"), published.as_bytes());
    let gate: Value = serde_json::from_slice(&s.file("gate.json")).unwrap();
    assert_eq!(gate["passed"], true);
    let run = s.run_json();
    assert_eq!(run["blocked"], serde_json::json!([]));
    assert_eq!(run["outcome"]["kind"], "published");
    assert_eq!(run["published_before"], 1);
    assert_eq!(run["candidate_version"], 2);
    assert_eq!(consumed(&s), all_fixture_ids());
}

#[test]
fn a_removed_id_the_published_version_holds_is_not_carried_back() {
    // v1 holds no removed id; this published version does (`insurance-bonus`,
    // removed by T2.3b). An answer that leaves it out would have it carried
    // by the merge: the block drops it there too, and the gate, given the
    // user's removal record, does not count it as dropped.
    let s = Scratch::fixtures();
    let seed = s.tmp.path().join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    let mut published = v1();
    let mut removed = water_family();
    removed["id"] = serde_json::json!("insurance-bonus");
    removed["phrases"] = serde_json::json!(["policy bonus pending", "bonus release charge"]);
    published["families"].as_array_mut().unwrap().push(removed);
    std::fs::write(seed.join("v1.json"), published.to_string()).unwrap();
    let publisher = DirPublisher {
        seed: Some(seed),
        dir: s.published(),
    };
    let http = ReplayHttp::new(200, answer_with(&serde_json::json!([water_family()])));
    let report = s.run_publisher(&config(5.0), &http, &publisher, &PassThroughTriage, RUN_ID);
    assert!(
        report.record.outcome.published(),
        "{:?}",
        report.record.outcome
    );
    assert!(!published_ids(&s).contains(&"insurance-bonus".to_string()));
    assert_eq!(
        s.run_json()["blocked"],
        serde_json::json!([
            {"id": "insurance-bonus", "removed": "insurance-bonus", "record": "v1/removed.json", "from": "published"}
        ])
    );
}

#[test]
fn a_published_variant_of_a_removed_id_is_blocked_and_excused_by_the_gate() {
    // #29: the block drops a published variant as well as the removed id
    // itself. The gate excuses only an id in the removal record exactly, so
    // the variant it never saw had to be named to the gate as well, or every
    // run failed after paying for the answer.
    let s = Scratch::fixtures();
    let seed = s.tmp.path().join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    let mut published = v1();
    for (id, phrase) in [
        ("insurance-bonus", "policy bonus pending"),
        ("insurance-bonus-lapse", "lapsed policy bonus fee"),
    ] {
        let mut family = water_family();
        family["id"] = serde_json::json!(id);
        family["phrases"] = serde_json::json!([phrase, format!("{phrase} notice")]);
        published["families"].as_array_mut().unwrap().push(family);
    }
    std::fs::write(seed.join("v1.json"), published.to_string()).unwrap();

    let removals = s.tmp.path().join("removals");
    std::fs::create_dir_all(removals.join("v1")).unwrap();
    std::fs::write(
        removals.join("v1/removed.json"),
        serde_json::json!({
            "removed": [{"id": "insurance-bonus", "reason": "the user removed it"}],
            "decided_by": "user",
        })
        .to_string(),
    )
    .unwrap();
    let mut cfg = config(5.0);
    cfg.removals = removals;

    let publisher = DirPublisher {
        seed: Some(seed),
        dir: s.published(),
    };
    let http = ReplayHttp::new(200, answer_with(&serde_json::json!([water_family()])));
    let report = s.run_publisher(&cfg, &http, &publisher, &PassThroughTriage, RUN_ID);
    assert!(
        report.record.outcome.published(),
        "{:?}",
        report.record.outcome
    );

    // Both families were blocked from the published version, in its order.
    assert_eq!(
        s.run_json()["blocked"],
        serde_json::json!([
            {"id": "insurance-bonus", "removed": "insurance-bonus", "record": "v1/removed.json", "from": "published"},
            {"id": "insurance-bonus-lapse", "removed": "insurance-bonus", "record": "v1/removed.json", "from": "published"}
        ])
    );
    // The gate excused both, so its report holds no dropped-id failure.
    let gate: Value = serde_json::from_slice(&s.file("gate.json")).unwrap();
    assert_eq!(gate["passed"], true);
    assert_eq!(gate["failures"], serde_json::json!([]));
    // Neither is in the published version.
    let got = published_ids(&s);
    assert!(!got.contains(&"insurance-bonus".to_string()), "{got:?}");
    assert!(
        !got.contains(&"insurance-bonus-lapse".to_string()),
        "{got:?}"
    );
}

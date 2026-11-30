//! T6.3's triage, offline: the deterministic drop of what the current
//! definitions already catch, one model call over what is left, the strict
//! answer contract, and the run-level outcomes (a triage error, a guard stop,
//! a settled distil render failure against a transient one). Everything
//! runs on invented documents and recorded answers through the lab's `Http`
//! fake; the triage model is the priced hydrogen entry.

use std::path::{Path, PathBuf};

use clarity_brain::config::{Config, RemoteConfigTarget, TRIAGE_FILE};
use clarity_brain::distiller::LabDistiller;
use clarity_brain::dry::{NoCredential, ReplayHttp};
use clarity_brain::publish::DirPublisher;
use clarity_brain::record::{DirRecorder, Outcome};
use clarity_brain::run::{RunReport, RunSettings, Services, run_once};
use clarity_brain::spend::SpendGuard;
use clarity_brain::submission::{DirSubmissionStore, Stage, Submission, SubmissionStore};
use clarity_brain::triage::{
    Cluster, DropReason, Dropped, LabTriage, PassThroughTriage, Triage, TriageOutcome,
};
use clarity_core::testset::Channel;
use clarity_core::{Compiled, Definitions, Lang, Verdict};
use clarity_lab::auth::TokenSource;
use clarity_lab::cost::{HYDROGEN_PRICES, Usage};
use clarity_lab::request::{PROMPT_FILE, SCHEMA_FILE, SYSTEM_FILE};
use clarity_lab::secret::Secret;
use serde_json::{Value, json};
use tempfile::TempDir;

const STARTED_AT: &str = "2026-11-15T09:00:00Z";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the brain sits in the workspace")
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

fn brain_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The published version the run extends, compiled for the deterministic
/// stage.
fn v1() -> Compiled {
    let text = std::fs::read_to_string(repo().join("definitions/v1.json")).unwrap();
    Definitions::from_json(&text).unwrap().compile().unwrap()
}

fn config(max_usd: f64) -> Config {
    let repo = repo();
    Config {
        project: "triage-test-project".to_string(),
        location: clarity_lab::request::LOCATION.to_string(),
        distiller_model: clarity_lab::request::MODEL.to_string(),
        triage_model: clarity_lab::tune::MODEL.to_string(),
        remote_config: RemoteConfigTarget {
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

// --- the batch ------------------------------------------------------------

/// Caught by the published v1 (`gas-water-cut`, medium): the fixture's own
/// text.
const CAUGHT_WATER: &str = "Dear customer, your water connection will be cut tonight due to an unpaid bill. Pay the reconnection charge of Rs 1450 at https://water-desk.example/[PATH] before 9 pm to avoid disconnection.";
/// Caught by the published v1 (`power-disconnection`, medium).
const CAUGHT_POWER: &str = "Dear consumer, your electricity connection is listed for disconnection tonight because the previous bill was not updated in our system. Contact the electricity officer immediately.";
/// One new scam, worded two ways (the water-board dues the fixtures carry).
const WATER_A: &str = "Water board notice: supply to your house stops today. Clear the pending dues now at water-desk.example/[PATH] and send a screenshot to this number.";
const WATER_B: &str = "The water office's records show pending dues against your meter. Settle the arrears at water-desk.example/[PATH] today or a field team will visit for disconnecting.";
/// A second new scam, worded two ways (a fake tanker-water charge).
const TANKER_A: &str = "Block committee notice: your flat is on the defaulters list for the tanker water charge. Pay Rs 300 at tanker-pay.example/[PATH] before evening or the tanker supply to the building stops.";
const TANKER_B: &str = "Society office: the tanker water charge for your flat is still unpaid. Clear it at tanker-pay.example/[PATH] today, otherwise the building's name goes to the recovery desk.";
/// No scam in it: the recorded answer drops it.
const NOT_A_SCAM: &str = "Reminder from the city library: the book you borrowed is due back this Friday. Please return it at the front desk.";

/// The batch, oldest first: two submissions the current definitions already
/// catch, two wordings of one new scam, two wordings of a second new scam,
/// and one message with no scam in it.
const BATCH: [(&str, &str); 7] = [
    ("sub-0001", CAUGHT_WATER),
    ("sub-power-1", CAUGHT_POWER),
    ("sub-0002", WATER_A),
    ("sub-water-b", WATER_B),
    ("sub-tanker-1", TANKER_A),
    ("sub-tanker-2", TANKER_B),
    ("sub-library-1", NOT_A_SCAM),
];

fn submissions() -> Vec<Submission> {
    BATCH
        .iter()
        .map(|(id, text)| submission(id, text))
        .collect()
}

fn submission(id: &str, text: &str) -> Submission {
    Submission {
        id: id.to_string(),
        text: text.to_string(),
        verdict: Verdict::Ask,
        stage: Stage::Settled,
        definitions_version: 1,
        lang: Lang::En,
        channel: Channel::Sms,
        created_at: "2026-11-15T08:00:00Z".to_string(),
        redaction_changed: false,
    }
}

/// One contract document, `minute` ordering it in the queue.
fn doc(text: &str, minute: u32) -> Value {
    json!({
        "schema": 1,
        "text": text,
        "verdict": "ASK",
        "stage": "settled",
        "definitions_version": 1,
        "lang": "en",
        "channel": "sms",
        "consent": {"accepted": true, "screen": 1},
        "created_at": format!("2026-11-15T08:{minute:02}:00Z"),
    })
}

fn docs() -> Vec<(String, Value)> {
    BATCH
        .iter()
        .enumerate()
        .map(|(i, (id, text))| (id.to_string(), doc(text, i as u32)))
        .collect()
}

// --- recorded answers -----------------------------------------------------

/// The recorded triage answer for [`BATCH`]: the two new scams as one
/// cluster each, their duplicates together, the library message dropped.
fn triage_answer() -> Value {
    json!({
        "clusters": [
            {"id": "c1", "submission_ids": ["sub-0002", "sub-water-b"]},
            {"id": "c2", "submission_ids": ["sub-tanker-1", "sub-tanker-2"]},
        ],
        "dropped": ["sub-library-1"],
    })
}

/// The recorded distil answer: `tests/fixtures/answer-v2.sse`, which passes
/// the gate against the published v1.
fn distil_answer() -> Vec<u8> {
    std::fs::read(brain_dir().join("tests/fixtures/answer-v2.sse")).expect("the fixture answer")
}

/// A clean one-chunk SSE stream answering `text`, with the usage a real
/// answer reports (priced at hydrogen's list rates below).
fn sse(text: &str, finish: &str) -> Vec<u8> {
    let chunk = json!({
        "candidates": [{"content": {"role": "model", "parts": [{"text": text}]}, "finishReason": finish}],
        "usageMetadata": {"promptTokenCount": 800, "candidatesTokenCount": 200, "totalTokenCount": 1000},
    });
    format!("data: {chunk}\n\n").into_bytes()
}

fn answer_sse(answer: &Value) -> Vec<u8> {
    sse(&answer.to_string(), "STOP")
}

/// What the recorded answer's usage costs at hydrogen's list price.
fn hydrogen_usage() -> Usage {
    Usage::from_metadata_with(
        &HYDROGEN_PRICES,
        &json!({"promptTokenCount": 800, "candidatesTokenCount": 200, "totalTokenCount": 1000}),
    )
}

// --- one run over a scratch queue ------------------------------------------

struct Scratch {
    tmp: TempDir,
}

impl Scratch {
    fn with_docs() -> Scratch {
        let tmp = tempfile::tempdir().expect("a scratch directory");
        let subs = tmp.path().join("submissions");
        std::fs::create_dir_all(&subs).unwrap();
        for (id, doc) in docs() {
            std::fs::write(subs.join(format!("{id}.json")), doc.to_string()).unwrap();
        }
        Scratch { tmp }
    }

    fn submissions(&self) -> PathBuf {
        self.tmp.path().join("submissions")
    }

    fn published(&self) -> PathBuf {
        self.tmp.path().join("published")
    }

    fn records(&self) -> PathBuf {
        self.tmp.path().join("records")
    }

    fn file(&self, run_id: &str, name: &str) -> Vec<u8> {
        let p = self.records().join(run_id).join(name);
        std::fs::read(&p).unwrap_or_else(|_| panic!("the record holds {name}"))
    }

    fn run_json(&self, run_id: &str) -> Value {
        serde_json::from_slice(&self.file(run_id, "run.json")).expect("run.json is JSON")
    }

    fn consumed(&self) -> Vec<String> {
        let text =
            std::fs::read_to_string(self.submissions().join("consumed.jsonl")).unwrap_or_default();
        let mut ids: Vec<String> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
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

    fn pending(&self) -> Vec<String> {
        DirSubmissionStore::new(self.submissions())
            .pending()
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect()
    }
}

/// The dry-run shape: one recorded answer per model, the triage's and the
/// distiller's, served to whichever call names which.
fn model_http(triage: Vec<u8>, distil: Vec<u8>) -> ReplayHttp {
    ReplayHttp::by_model(vec![
        (clarity_lab::tune::MODEL, 200, triage),
        (clarity_lab::request::MODEL, 200, distil),
    ])
}

fn run(
    cfg: &Config,
    http: &ReplayHttp,
    s: &Scratch,
    triage: &dyn Triage,
    tokens: &dyn TokenSource,
    run_id: &str,
) -> RunReport {
    let store = DirSubmissionStore::new(s.submissions());
    let recorder = DirRecorder { root: s.records() };
    let distiller = LabDistiller::new(cfg, http, tokens).expect("the distiller builds");
    let publisher = DirPublisher {
        seed: Some(seed_v1(s.tmp.path())),
        dir: s.published(),
    };
    run_once(
        cfg,
        &Services {
            store: &store,
            triage,
            distiller: &distiller,
            publisher: &publisher,
            recorder: &recorder,
        },
        &RunSettings {
            run_id: run_id.to_string(),
            started_at: STARTED_AT.to_string(),
            dry_run: false,
        },
    )
    .expect("the run records")
}

fn batch_ids() -> Vec<String> {
    BATCH.iter().map(|(id, _)| id.to_string()).collect()
}

/// The batch's ids as `consumed.jsonl` holds them: sorted.
fn sorted_ids() -> Vec<String> {
    let mut ids = batch_ids();
    ids.sort();
    ids
}

// --- the deterministic stage ------------------------------------------------

#[test]
fn the_deterministic_stage_drops_what_the_current_definitions_catch_before_any_call() {
    let http = ReplayHttp::new(
        200,
        answer_sse(&json!({
            "clusters": [{"id": "c1", "submission_ids": ["sub-0002"]}],
            "dropped": [],
        })),
    );
    let triage = LabTriage::new(&config(5.0), &http, &NoCredential).expect("the triage builds");
    let mut guard = SpendGuard::new(5.0);
    let batch = vec![
        submission("sub-0001", CAUGHT_WATER),
        submission("sub-0002", WATER_A),
    ];
    let out = triage
        .triage(&batch, Some(&v1()), &mut guard)
        .expect("the triage answers");

    // The caught submission never reaches the model: the request holds only
    // the other text.
    let request = out
        .calls
        .iter()
        .flat_map(|c| &c.files)
        .find(|(name, _)| name == "request.json")
        .map(|(_, bytes)| String::from_utf8(bytes.clone()).unwrap())
        .expect("the call kept its request");
    assert!(request.contains(WATER_A));
    assert!(!request.contains(CAUGHT_WATER), "already caught, not sent");
    assert_eq!(http.calls(), 1, "one call, for what is left");
    assert_eq!(
        out.dropped,
        vec![Dropped {
            id: "sub-0001".to_string(),
            reason: DropReason::AlreadyCaught,
        }]
    );
    assert_eq!(
        out.clusters,
        vec![Cluster {
            id: "c1".to_string(),
            submission_ids: vec!["sub-0002".to_string()],
        }]
    );
}

#[test]
fn a_batch_with_duplicates_and_two_new_scams_yields_exactly_the_two_new_clusters() {
    // The task's clause: some submissions are already caught (dropped,
    // `already_caught`), the duplicates land in one cluster each, and
    // exactly the two genuinely new clusters come out, in one batch.
    let http = ReplayHttp::new(200, answer_sse(&triage_answer()));
    let triage = LabTriage::new(&config(5.0), &http, &NoCredential).expect("the triage builds");
    let mut guard = SpendGuard::new(5.0);
    let out = triage
        .triage(&submissions(), Some(&v1()), &mut guard)
        .expect("the triage answers");

    assert_eq!(
        out.clusters,
        vec![
            Cluster {
                id: "c1".to_string(),
                submission_ids: vec!["sub-0002".to_string(), "sub-water-b".to_string()],
            },
            Cluster {
                id: "c2".to_string(),
                submission_ids: vec!["sub-tanker-1".to_string(), "sub-tanker-2".to_string()],
            },
        ],
        "exactly the two new clusters, duplicates together"
    );
    assert_eq!(
        out.dropped,
        vec![
            Dropped {
                id: "sub-0001".to_string(),
                reason: DropReason::AlreadyCaught,
            },
            Dropped {
                id: "sub-power-1".to_string(),
                reason: DropReason::AlreadyCaught,
            },
            Dropped {
                id: "sub-library-1".to_string(),
                reason: DropReason::NoScam,
            },
        ]
    );
    assert_eq!(http.calls(), 1, "one model call");

    // The call is kept as a CallRecord: the triage label, the file prefix,
    // the configured model, and the actual hydrogen-priced charge.
    let expected = hydrogen_usage();
    assert!(expected.cost_usd_list > 0.0);
    let call = &out.calls[0];
    assert_eq!(call.label, "triage");
    assert_eq!(call.prefix, "triage.");
    assert_eq!(call.model, clarity_lab::tune::MODEL);
    assert!(call.sent);
    assert_eq!(call.usage.as_ref().unwrap().prompt_tokens, 800);
    assert_eq!(call.charged_usd, expected.cost_usd_list);
    assert_eq!(guard.spent_usd, expected.cost_usd_list);

    // The request carries the five uncaught texts and neither caught one.
    let request = call
        .files
        .iter()
        .find(|(name, _)| name == "request.json")
        .map(|(_, bytes)| String::from_utf8(bytes.clone()).unwrap())
        .expect("the call kept its request");
    for text in [WATER_A, WATER_B, TANKER_A, TANKER_B, NOT_A_SCAM] {
        assert!(request.contains(text));
    }
    for text in [CAUGHT_WATER, CAUGHT_POWER] {
        assert!(!request.contains(text), "already caught, not sent");
    }
}

#[test]
fn a_batch_the_definitions_settle_entirely_makes_no_call() {
    // Nothing new to ask about: no call, nothing charged, everything
    // dropped as already caught.
    let http = ReplayHttp::new(200, Vec::new());
    let triage = LabTriage::new(&config(5.0), &http, &NoCredential).unwrap();
    let mut guard = SpendGuard::new(5.0);
    let caught: Vec<Submission> = [CAUGHT_WATER, CAUGHT_POWER]
        .iter()
        .enumerate()
        .map(|(i, text)| submission(&format!("sub-caught-{i}"), text))
        .collect();
    let out = triage.triage(&caught, Some(&v1()), &mut guard).unwrap();
    assert_eq!(http.calls(), 0);
    assert_eq!(guard.spent_usd, 0.0);
    assert!(out.clusters.is_empty());
    assert_eq!(out.calls.len(), 0);
    assert!(
        out.dropped
            .iter()
            .all(|d| d.reason == DropReason::AlreadyCaught)
    );
    assert_eq!(out.dropped.len(), 2);
}

// --- the answer contract -----------------------------------------------------

#[test]
fn a_violating_answer_is_an_error_never_a_repaired_one() {
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "an id the run does not hold",
            json!({"clusters": [{"id": "c1", "submission_ids": ["sub-0002", "sub-not-given"]}],
                   "dropped": ["sub-library-1"]}),
            "names an id that is not one of its inputs",
        ),
        (
            "an id dropped that the run does not hold",
            json!({"clusters": [{"id": "c1", "submission_ids": ["sub-0002"]}],
                   "dropped": ["sub-not-given"]}),
            "drops an id that is not one of its inputs",
        ),
        (
            "a submission named twice",
            json!({"clusters": [{"id": "c1", "submission_ids": ["sub-0002", "sub-water-b"]}],
                   "dropped": ["sub-0002"]}),
            "names a submission more than once",
        ),
        (
            "a submission left out entirely",
            json!({"clusters": [{"id": "c1", "submission_ids": ["sub-0002"]}],
                   "dropped": ["sub-library-1"]}),
            "does not name every submission it was given",
        ),
        (
            "the numbering does not start at c1",
            json!({"clusters": [{"id": "c2", "submission_ids": ["sub-0002"]}], "dropped": []}),
            "not id c1",
        ),
        (
            "a cluster id that is not c and a number",
            json!({"clusters": [{"id": "one", "submission_ids": ["sub-0002"]}], "dropped": []}),
            "not id c1",
        ),
        (
            "a cluster with a gap in it",
            json!({"clusters": [
                {"id": "c1", "submission_ids": ["sub-0002"]},
                {"id": "c3", "submission_ids": ["sub-water-b"]},
            ], "dropped": []}),
            "not id c2",
        ),
        (
            "an empty cluster",
            json!({"clusters": [{"id": "c1", "submission_ids": []}], "dropped": []}),
            "holds no submission",
        ),
        (
            "an unknown field",
            json!({"clusters": [{"id": "c1", "submission_ids": ["sub-0002"]}],
                   "dropped": [], "note": "extra"}),
            "not the JSON the prompt fixes",
        ),
        (
            "prose, not JSON",
            json!("I cannot cluster these messages."),
            "not the JSON the prompt fixes",
        ),
    ];
    for (what, answer, because) in cases {
        let http = ReplayHttp::new(200, answer_sse(&answer));
        let triage = LabTriage::new(&config(5.0), &http, &NoCredential).unwrap();
        let mut guard = SpendGuard::new(5.0);
        let err = triage
            .triage(&submissions(), Some(&v1()), &mut guard)
            .err()
            .unwrap_or_else(|| panic!("{what} was accepted"));
        let text = format!("{err:#}");
        assert!(text.contains(because), "{what}: {text}");
        // The call was answered and billed: the guard keeps its charge even
        // though a failing triage drops its calls.
        assert_eq!(guard.spent_usd, hydrogen_usage().cost_usd_list, "{what}");
    }

    // The good answer still parses, over the same ids: the two new scams as
    // clusters, everything else dropped.
    let http = ReplayHttp::new(200, answer_sse(&triage_answer()));
    let triage = LabTriage::new(&config(5.0), &http, &NoCredential).unwrap();
    let mut guard = SpendGuard::new(5.0);
    let out = triage
        .triage(&submissions(), Some(&v1()), &mut guard)
        .unwrap();
    assert_eq!(out.clusters.len(), 2);
    assert_eq!(out.dropped.len(), 3);
}

#[test]
fn a_cut_off_triage_answer_is_an_error() {
    // Not a clean STOP: the answer is incomplete, so it is never used.
    let http = ReplayHttp::new(200, sse(&triage_answer().to_string(), "MAX_TOKENS"));
    let triage = LabTriage::new(&config(5.0), &http, &NoCredential).unwrap();
    let mut guard = SpendGuard::new(5.0);
    let err = triage
        .triage(&submissions(), Some(&v1()), &mut guard)
        .expect_err("a cut-off answer is refused");
    let text = format!("{err:#}");
    assert!(text.contains("the triage answer is unusable"), "{text}");
    assert!(text.contains("MAX_TOKENS"), "{text}");
}

#[test]
fn a_triage_parse_error_never_carries_the_model_text_into_run_json() {
    // #34: serde's type-mismatch message quotes the offending string. Here
    // the model puts the marker in `clusters` instead of a list, and the
    // run's outcome must say where it went wrong without repeating it.
    let s = Scratch::with_docs();
    let cfg = config(5.0);
    let marker = "ZEPHTRIAGEMARKER";
    let violating = json!({"clusters": format!("{marker} is not a list"), "dropped": []});
    let http = ReplayHttp::new(200, answer_sse(&violating));
    let report = run(
        &cfg,
        &http,
        &s,
        &LabTriage::new(&cfg, &http, &NoCredential).unwrap(),
        &NoCredential,
        "run-triage-marker",
    );
    let Outcome::Failed { stage, .. } = &report.record.outcome else {
        panic!("expected a triage failure, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "triage");
    let run = String::from_utf8(s.file("run-triage-marker", "run.json")).unwrap();
    assert!(!run.contains(marker), "{run}");
    assert!(
        run.contains("not the JSON the prompt fixes"),
        "the failure still says what went wrong: {run}"
    );
    assert!(!run.contains("invalid type"), "{run}");
}

#[test]
fn no_scam_and_already_caught_are_the_only_dropped_reasons() {
    // The record's words are fixed, not free-form strings.
    for (reason, word) in [
        (DropReason::AlreadyCaught, "already_caught"),
        (DropReason::NoScam, "no_scam"),
    ] {
        let v = serde_json::to_value(Dropped {
            id: "sub-0001".to_string(),
            reason,
        })
        .unwrap();
        assert_eq!(v["reason"], word);
    }
}

// --- construction ------------------------------------------------------------

#[test]
fn an_unpriced_triage_model_is_refused_at_start_and_hydrogen_is_priced() {
    let http = ReplayHttp::new(200, Vec::new());
    let mut cfg = config(5.0);
    cfg.triage_model = "test-triage-model".to_string();
    let err = LabTriage::new(&cfg, &http, &NoCredential)
        .err()
        .expect("an unpriced model is refused");
    assert!(err.to_string().contains("no list price"), "{err}");
    assert_eq!(http.calls(), 0, "nothing was sent");

    // The user's hydrogen entry is priced, so the triage builds.
    let cfg = config(5.0);
    assert_eq!(cfg.triage_model, clarity_lab::tune::MODEL);
    assert!(LabTriage::new(&cfg, &http, &NoCredential).is_ok());
}

#[test]
fn a_triage_whose_prompt_files_are_not_the_approved_ones_is_refused() {
    // The fifth approved file is the triage's: a changed copy refuses before
    // any call, named as the approval table names it.
    let dir = tempfile::tempdir().unwrap();
    let prompts = dir.path().join("prompts");
    std::fs::create_dir_all(&prompts).unwrap();
    for (from, to) in [
        (SYSTEM_FILE, SYSTEM_FILE),
        (PROMPT_FILE, PROMPT_FILE),
        (SCHEMA_FILE, SCHEMA_FILE),
        (TRIAGE_FILE, TRIAGE_FILE),
    ] {
        std::fs::copy(repo().join("lab/prompts").join(from), prompts.join(to)).unwrap();
    }
    std::fs::copy(
        repo().join("brain/prompts/submissions.md"),
        dir.path().join("submissions.md"),
    )
    .unwrap();
    let mut cfg = config(5.0);
    cfg.prompts = prompts.clone();
    cfg.submissions_prompt = dir.path().join("submissions.md");
    {
        // Unchanged copies pass: the check is on content, not location.
        let http = ReplayHttp::new(200, Vec::new());
        assert!(LabTriage::new(&cfg, &http, &NoCredential).is_ok());
        assert_eq!(http.calls(), 0);
    }
    let mut bytes = std::fs::read(prompts.join(TRIAGE_FILE)).unwrap();
    bytes.push(b'\n');
    std::fs::write(prompts.join(TRIAGE_FILE), bytes).unwrap();

    let http = ReplayHttp::new(200, Vec::new());
    let err = LabTriage::new(&cfg, &http, &NoCredential)
        .err()
        .expect("a changed prompt file refuses");
    assert_eq!(http.calls(), 0, "no model call is made on refusal");
    let refusal = err
        .downcast::<clarity_brain::config::PromptRefusal>()
        .expect("the refusal is the prompt check's");
    assert_eq!(refusal.problems.len(), 1);
    assert_eq!(
        refusal.problems[0].prompt.approved_as,
        "lab/prompts/triage.md"
    );
}

// --- run-level outcomes ------------------------------------------------------

#[test]
fn a_full_run_with_the_real_triage_publishes_from_exactly_the_two_new_clusters() {
    let s = Scratch::with_docs();
    let cfg = config(5.0);
    let http = model_http(answer_sse(&triage_answer()), distil_answer());
    let report = run(
        &cfg,
        &http,
        &s,
        &LabTriage::new(&cfg, &http, &NoCredential).unwrap(),
        &NoCredential,
        "run-triage",
    );

    assert_eq!(
        report.record.outcome,
        Outcome::Published {
            version: 2,
            target: "directory".to_string(),
        }
    );
    assert_eq!(http.calls(), 2, "one triage call, then one distil call");

    // The two new clusters reached the distiller, in one batch: the distil
    // request holds both clusters and their four texts, and nothing the
    // triage set aside.
    let distil_request = String::from_utf8(s.file("run-triage", "request.json")).unwrap();
    assert!(distil_request.contains("### Cluster `c1`"));
    assert!(distil_request.contains("### Cluster `c2`"));
    for text in [WATER_A, WATER_B, TANKER_A, TANKER_B] {
        assert!(distil_request.contains(text));
    }
    for text in [CAUGHT_WATER, CAUGHT_POWER, NOT_A_SCAM] {
        assert!(!distil_request.contains(text), "dropped, not distilled");
    }

    // The triage call's own files sit in the record under its prefix.
    for name in [
        "triage.request.json",
        "triage.response.sse",
        "triage.response.json",
        "triage.usage.json",
    ] {
        assert!(s.records().join("run-triage").join(name).exists(), "{name}");
    }

    let run = s.run_json("run-triage");
    assert_eq!(run["outcome"]["kind"], "published");
    assert_eq!(run["config"]["triage"], "model");
    assert_eq!(run["config"]["triage_model"], clarity_lab::tune::MODEL);
    assert_eq!(
        run["triage"]["clusters"],
        json!([
            {"id": "c1", "submission_ids": ["sub-0002", "sub-water-b"]},
            {"id": "c2", "submission_ids": ["sub-tanker-1", "sub-tanker-2"]},
        ])
    );
    assert_eq!(
        run["triage"]["dropped"],
        json!([
            {"id": "sub-0001", "reason": "already_caught"},
            {"id": "sub-power-1", "reason": "already_caught"},
            {"id": "sub-library-1", "reason": "no_scam"},
        ])
    );
    // Both calls, the triage's first, under one ceiling.
    assert_eq!(run["calls"][0]["label"], "triage");
    assert_eq!(run["calls"][0]["model"], clarity_lab::tune::MODEL);
    assert_eq!(
        run["calls"][0]["charged_usd"],
        hydrogen_usage().cost_usd_list
    );
    assert_eq!(run["calls"][1]["label"], "distil");
    assert!(run["calls"][1]["charged_usd"].as_f64().unwrap() > 0.0);
    assert!(run["spend"]["spent_usd"].as_f64().unwrap() > 0.0);
    // The batch's texts were already redacted: the brain's second redaction
    // changed nothing.
    for a in run["inputs"]["accepted"].as_array().unwrap() {
        assert_eq!(a["redaction_changed"], false);
    }
    // Everything the run settled is consumed, after the record.
    assert_eq!(s.consumed(), sorted_ids());
}

#[test]
fn a_sent_triage_error_keeps_its_evidence_settles_the_batch_and_keeps_the_charge() {
    // #31, replacing the test that pinned the old behaviour: a sent answer
    // that breaks the contract is billed, so its request and answer are kept
    // for a diagnosis and the batch is settled instead of being sent to the
    // same deterministic failure, and paid for, every run.
    let s = Scratch::with_docs();
    let cfg = config(5.0);
    let violating = json!({
        "clusters": [{"id": "c1", "submission_ids": ["sub-not-given"]}],
        "dropped": [],
    });
    let answer = answer_sse(&violating);
    let http = ReplayHttp::new(200, answer.clone());
    let report = run(
        &cfg,
        &http,
        &s,
        &LabTriage::new(&cfg, &http, &NoCredential).unwrap(),
        &NoCredential,
        "run-bad-triage",
    );

    assert_eq!(http.calls(), 1, "the triage call was made");
    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a triage failure, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "triage");
    assert!(
        reason.contains("names an id that is not one of its inputs"),
        "{reason}"
    );

    let run = s.run_json("run-bad-triage");
    assert_eq!(run["outcome"]["kind"], "failed");
    assert_eq!(run["outcome"]["stage"], "triage");
    // The guard was charged for the answered call, and the call is in the
    // record with the same charge: the answer was paid for once.
    assert_eq!(run["spend"]["spent_usd"], hydrogen_usage().cost_usd_list);
    assert_eq!(run["calls"].as_array().unwrap().len(), 1);
    assert_eq!(run["calls"][0]["label"], "triage");
    assert_eq!(run["calls"][0]["sent"], true);
    assert_eq!(
        run["calls"][0]["charged_usd"],
        hydrogen_usage().cost_usd_list
    );
    // The request and the answer are kept as evidence, the answer byte for
    // byte as it arrived.
    assert!(
        s.records()
            .join("run-bad-triage")
            .join("triage.request.json")
            .exists()
    );
    assert_eq!(s.file("run-bad-triage", "triage.response.sse"), answer);
    // Answered and unusable: the same batch is not sent again.
    let mut all = batch_ids();
    all.sort();
    assert_eq!(s.consumed(), all);
    assert!(s.pending().is_empty());
}

#[test]
fn a_retryable_triage_outage_keeps_the_call_and_leaves_the_batch_pending() {
    // #31: an HTTP 503 is not an answer, so the call (and its error) is kept
    // for the record but the submissions stay pending for the next run.
    let s = Scratch::with_docs();
    let cfg = config(5.0);
    let error =
        br#"{"error":{"code":503,"message":"The service is overloaded.","status":"UNAVAILABLE"}}"#;
    let http = ReplayHttp::by_model(vec![
        (clarity_lab::tune::MODEL, 503, error.to_vec()),
        (clarity_lab::request::MODEL, 200, distil_answer()),
    ]);
    let report = run(
        &cfg,
        &http,
        &s,
        &LabTriage::new(&cfg, &http, &NoCredential).unwrap(),
        &NoCredential,
        "run-triage-503",
    );
    assert_eq!(http.calls(), 1, "only the triage call was made");
    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a triage failure, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "triage");
    assert!(reason.contains("503"), "{reason}");
    let run = s.run_json("run-triage-503");
    assert_eq!(run["calls"].as_array().unwrap().len(), 1);
    assert_eq!(run["calls"][0]["label"], "triage");
    assert_eq!(run["calls"][0]["sent"], true);
    // The guard charged this sent call its worst case, and the kept call
    // says the same: the record's spend and its call cannot disagree.
    let worst = run["calls"][0]["estimate"]["worst_case_usd"]
        .as_f64()
        .unwrap();
    assert!(worst > 0.0);
    assert_eq!(run["calls"][0]["charged_usd"].as_f64().unwrap(), worst);
    assert_eq!(run["spend"]["spent_usd"].as_f64().unwrap(), worst);
    assert_eq!(
        run["spend"]["spent_usd"], run["calls"][0]["charged_usd"],
        "the recorded spend is the recorded call's charge"
    );
    assert!(
        s.records()
            .join("run-triage-503")
            .join("triage.error.json")
            .exists(),
        "the error is kept as evidence"
    );
    assert!(s.consumed().is_empty(), "nothing was settled");
    assert_eq!(s.pending(), batch_ids());
}

#[test]
fn a_guard_stop_at_the_triage_call_is_failed_triage_never_over_budget() {
    // The triage call's worst case (the whole output cap at hydrogen's list
    // price, about $0.49) is over a $0.10 ceiling: nothing is sent, the run
    // fails at the triage stage, and the batch stays pending.
    let s = Scratch::with_docs();
    let cfg = config(0.10);
    let http = model_http(answer_sse(&triage_answer()), distil_answer());
    let report = run(
        &cfg,
        &http,
        &s,
        &LabTriage::new(&cfg, &http, &NoCredential).unwrap(),
        &NoCredential,
        "run-stopped",
    );

    assert_eq!(http.calls(), 0, "nothing was sent");
    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a triage failure, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "triage");
    assert!(reason.contains("refusing to send"), "{reason}");

    let run = s.run_json("run-stopped");
    assert_eq!(run["outcome"]["kind"], "failed");
    assert_ne!(run["outcome"]["kind"], "over_budget");
    assert_eq!(run["spend"]["spent_usd"], 0.0);
    assert_eq!(run["calls"].as_array().unwrap().len(), 0);
    assert!(s.consumed().is_empty(), "the batch stays pending");
    assert_eq!(s.pending(), batch_ids());
}

#[test]
fn the_triage_call_is_bounded_under_the_same_ceiling_as_the_distiller() {
    // One $5 ceiling covers both calls' worst cases, the triage's first:
    // hydrogen's whole-cap bound plus the distiller's full-prompt bound.
    let s = Scratch::with_docs();
    let cfg = config(5.0);
    let http = model_http(answer_sse(&triage_answer()), distil_answer());
    let report = run(
        &cfg,
        &http,
        &s,
        &LabTriage::new(&cfg, &http, &NoCredential).unwrap(),
        &NoCredential,
        "run-bounded",
    );
    assert!(report.record.outcome.published());

    let run = s.run_json("run-bounded");
    let triage = &run["calls"][0];
    assert_eq!(triage["estimate"]["output_tokens"], cfg.max_output_tokens);
    let worst = triage["estimate"]["worst_case_usd"].as_f64().unwrap();
    assert!(
        worst > 0.4 && worst < 0.6,
        "hydrogen's whole-cap bound: {worst}"
    );
    let distil = &run["calls"][1];
    let distil_worst = distil["estimate"]["worst_case_usd"].as_f64().unwrap();
    assert!(distil_worst > 1.0, "the distiller's bound: {distil_worst}");
    let spent = run["spend"]["spent_usd"].as_f64().unwrap();
    assert!(spent < run["spend"]["ceiling_usd"].as_f64().unwrap());
    assert!(spent > 0.0);
}

/// A triage whose cluster names a submission the run does not hold: the
/// distil call's render can never succeed, whatever a retry does.
struct BrokenTriage;

impl Triage for BrokenTriage {
    fn name(&self) -> &str {
        "broken-test-triage"
    }

    fn triage(
        &self,
        _submissions: &[Submission],
        _current: Option<&Compiled>,
        _guard: &mut SpendGuard,
    ) -> anyhow::Result<TriageOutcome> {
        Ok(TriageOutcome {
            clusters: vec![Cluster {
                id: "c1".to_string(),
                submission_ids: vec!["sub-not-there".to_string()],
            }],
            dropped: Vec::new(),
            calls: Vec::new(),
        })
    }
}

#[test]
fn a_deterministic_render_failure_settles_the_batch_and_does_not_repeat() {
    // review-p6's finding: a render that can never succeed on retry used to
    // leave the batch pending, so every run repeated it. It settles the
    // batch now, and the record says why.
    let s = Scratch::with_docs();
    let cfg = config(5.0);
    let http = ReplayHttp::new(200, distil_answer());
    let report = run(&cfg, &http, &s, &BrokenTriage, &NoCredential, "run-render");

    assert_eq!(http.calls(), 0, "the render failed before any send");
    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a render failure, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "distil render");
    assert!(
        reason.contains("cannot render the body") && reason.contains("names an unknown submission"),
        "{reason}"
    );
    // Settled: consumed, and a later run does not repeat it.
    assert_eq!(s.consumed(), sorted_ids());
    let run_json = s.run_json("run-render");
    assert_eq!(run_json["outcome"]["kind"], "failed");
    assert_eq!(run_json["outcome"]["stage"], "distil render");

    let http = ReplayHttp::new(200, distil_answer());
    let next = run(
        &cfg,
        &http,
        &s,
        &BrokenTriage,
        &NoCredential,
        "run-render-2",
    );
    assert_eq!(http.calls(), 0, "the settled batch is not rendered again");
    assert!(matches!(next.record.outcome, Outcome::NothingNew { .. }));
    assert_eq!(next.record.inputs.pending, 0);
}

#[test]
fn a_transient_failure_before_the_distil_call_leaves_the_batch_pending() {
    // The other half of the rule: nothing was sent (a failed token fetch),
    // so the batch is still pending and a later run sends it.
    let s = Scratch::with_docs();
    let cfg = config(5.0);
    let http = ReplayHttp::new(200, distil_answer());
    let report = run(
        &cfg,
        &http,
        &s,
        &PassThroughTriage,
        &FailingToken,
        "run-transient",
    );

    let Outcome::Failed { stage, reason } = &report.record.outcome else {
        panic!("expected a call failure, got {:?}", report.record.outcome);
    };
    assert_eq!(stage, "distil call");
    assert!(reason.contains("no credential here"), "{reason}");
    assert_eq!(http.calls(), 0, "nothing left the machine");
    assert!(s.consumed().is_empty(), "the batch stays pending");
    assert_eq!(s.pending(), batch_ids());

    // A later run, with a token, sends the same batch and publishes.
    let http = ReplayHttp::new(200, distil_answer());
    let next = run(
        &cfg,
        &http,
        &s,
        &PassThroughTriage,
        &NoCredential,
        "run-transient-2",
    );
    assert_eq!(http.calls(), 1, "a transient failure is retried");
    assert!(next.record.outcome.published());
    assert_eq!(s.consumed(), sorted_ids());
}

/// A credential source whose fetch fails: no request can be sent.
struct FailingToken;

impl TokenSource for FailingToken {
    fn token(&self) -> anyhow::Result<Secret> {
        anyhow::bail!("no credential here")
    }
}

// --- the dry run's two recorded answers --------------------------------------

#[test]
fn the_replay_answers_each_model_with_its_own_recorded_answer() {
    let http = ReplayHttp::by_model(vec![
        ("model-a", 200, b"answer-a".to_vec()),
        ("model-b", 500, b"answer-b".to_vec()),
    ]);
    let url = |m: &str| clarity_lab::request::endpoint_for("p", clarity_lab::request::LOCATION, m);
    let post = |http: &ReplayHttp, url: &str| {
        use clarity_lab::http::{Http, HttpRequest};
        http.post(&HttpRequest {
            url: url.to_string(),
            headers: Vec::new(),
            body: Vec::new(),
        })
        .unwrap()
    };
    // Whichever call is made first, each model gets its own answer.
    let second = post(&http, &url("model-b"));
    assert_eq!((second.status, second.body), (500, b"answer-b".to_vec()));
    let first = post(&http, &url("model-a"));
    assert_eq!((first.status, first.body), (200, b"answer-a".to_vec()));
    assert_eq!(http.calls(), 2);
    assert_eq!(http.urls(), vec![url("model-b"), url("model-a")]);

    // The single-answer replay still answers every call the same way.
    let one = ReplayHttp::new(201, b"same".to_vec());
    for _ in 0..2 {
        let r = post(&one, "https://anywhere.example/v1/x:streamGenerateContent");
        assert_eq!((r.status, r.body), (201, b"same".to_vec()));
    }
    assert_eq!(one.calls(), 2);
}

#[test]
#[should_panic(expected = "the replay has no recorded answer")]
fn a_call_to_a_model_the_replay_holds_no_answer_for_is_refused() {
    let http = ReplayHttp::by_model(vec![("model-a", 200, b"answer-a".to_vec())]);
    let url = clarity_lab::request::endpoint_for("p", clarity_lab::request::LOCATION, "model-c");
    use clarity_lab::http::{Http, HttpRequest};
    http.post(&HttpRequest {
        url,
        headers: Vec::new(),
        body: Vec::new(),
    })
    .unwrap();
}

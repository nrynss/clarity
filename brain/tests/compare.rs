//! The distiller comparison (T6.6 step 3), offline: the comparison's own
//! submission set (`lab/runs/t6.6/submissions/`, the T6.3 fixtures and one
//! new invented scam), `definitions/` as the published version, and a
//! recorded answer per model. No network, no credential, nothing outside a
//! scratch directory is written.

use std::path::{Path, PathBuf};

use clarity_brain::compare::{CompareSet, compare, table};
use clarity_brain::config::Config;
use clarity_brain::dry::{NoCredential, ReplayHttp};
use clarity_core::testset::load_allowlist;
use clarity_core::{Definitions, Message, Verdict, assess, redact};
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use serde_json::{Value, json};

/// The lab's own model ids: nothing under `brain/` spells one.
const CARBON: &str = clarity_lab::request::MODEL;
const NEON: &str = clarity_lab::cost::NEON_MODEL;
const STARTED_AT: &str = "2026-11-25T09:00:00Z";

fn repo() -> PathBuf {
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

fn set_dir() -> PathBuf {
    repo().join("lab/runs/t6.6/submissions")
}

fn config() -> Config {
    let repo = repo();
    Config {
        project: "compare-test-project".to_string(),
        location: "global".to_string(),
        distiller_model: CARBON.to_string(),
        triage_model: "test-triage-model".to_string(),
        remote_config: clarity_brain::config::RemoteConfigTarget {
            pack_parameter: "rehearsal_pack".to_string(),
            version_parameter: "rehearsal_version".to_string(),
        },
        max_usd_per_run: 2.0,
        max_output_tokens: clarity_lab::request::DEFAULT_MAX_OUTPUT_TOKENS,
        max_submissions_per_run: 50,
        prompts: repo.join("lab/prompts"),
        submissions_prompt: repo.join("brain/prompts/submissions.md"),
        testset: repo.join("testset/messages.jsonl"),
        allowlist: repo.join("testset/allowlist.json"),
        removals: repo.join("lab/runs"),
    }
}

fn answer_with(families: &Value) -> Vec<u8> {
    let text = json!({"families": families}).to_string();
    let chunk = json!({
        "candidates": [{"content": {"role": "model", "parts": [{"text": text}]}, "finishReason": "STOP"}],
        "usageMetadata": {"promptTokenCount": 34000, "candidatesTokenCount": 900, "thoughtsTokenCount": 300, "totalTokenCount": 35200},
    });
    format!("data: {chunk}\n\n").into_bytes()
}

/// The whole-set fixture answer: v1 plus the water-dues family.
fn whole_set() -> Vec<u8> {
    std::fs::read(repo().join("brain/tests/fixtures/answer-v2.sse")).unwrap()
}

fn water() -> Value {
    let text = String::from_utf8(whole_set()).unwrap();
    let merged = clarity_lab::stream::merge_stream(&text).unwrap();
    let out = clarity_lab::request::extract_output(&merged).unwrap();
    clarity_lab::request::parse_families(&out)
        .unwrap()
        .into_iter()
        .find(|f| f["id"] == json!("water-reconnection-fee"))
        .unwrap()
}

fn solar() -> Value {
    json!({
        "id": "solar-subsidy-fee",
        "name": {"en": "Fake solar subsidy registration fee"},
        "impersonates": "government scheme",
        "severity": "medium",
        "asks_for": ["money", "link_click"],
        "phrases": ["solar rooftop subsidy", "registration charge", "release the subsidy"],
        "regex": [],
        "sender_patterns": [],
        "min_hits": 2,
        "explanation": {"en": "A subsidy is never released for a fee paid through a link."},
        "action": {"en": "Do not pay. Apply only through the scheme's own office."}
    })
}

/// The new invented scam of the set: an ASK phone gets it wrong today.
fn new_scam() -> String {
    let doc: Value = serde_json::from_slice(
        &std::fs::read(set_dir().join("sub-0006.json")).expect("the new scam is in the set"),
    )
    .unwrap();
    assert_eq!(doc["verdict"], "ASK");
    doc["text"].as_str().unwrap().to_string()
}

#[test]
fn the_new_scam_is_ask_under_v1_and_already_redacted() {
    let text = new_scam();
    assert_eq!(redact(&text), text, "the document holds redacted text");
    let v1 = Definitions::from_json(
        &std::fs::read_to_string(repo().join("definitions/v1.json")).unwrap(),
    )
    .unwrap()
    .compile()
    .unwrap();
    let allowlist = load_allowlist(repo().join("testset/allowlist.json")).unwrap();
    let a = assess(
        Some(&v1),
        &allowlist,
        Message {
            text: &text,
            sender: None,
        },
    );
    assert_eq!(a.floor, Verdict::Ask, "{a:?}");
    assert!(a.hits.is_empty(), "no v1 family touches it: {:?}", a.hits);
}

#[test]
fn the_comparison_runs_each_model_on_the_same_set_and_publishes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let models = vec![CARBON.to_string(), NEON.to_string()];
    // Carbon answers with the whole set, Neon with only what it adds.
    let http = ReplayHttp::by_model(vec![
        (CARBON, 200, whole_set()),
        (NEON, 200, answer_with(&json!([water(), solar()]))),
    ]);
    let published = seed_v1(tmp.path());
    let c = compare(
        &config(),
        &CompareSet {
            models: &models,
            submissions: &set_dir(),
            published: &published,
            out: &out,
            started_at: STARTED_AT,
            dry_run: true,
        },
        &http,
        &NoCredential,
    )
    .expect("the comparison runs");

    // One call per model, to that model's endpoint, at `global`.
    assert_eq!(http.calls(), 2);
    let urls = http.urls();
    assert!(urls[0].contains(&format!(
        "/locations/global/publishers/google/models/{CARBON}:"
    )));
    assert!(urls[1].contains(&format!(
        "/locations/global/publishers/google/models/{NEON}:"
    )));

    // The same request for both: the model is only in the URL.
    let req = |m: &str| {
        std::fs::read(
            out.join(m)
                .join("runs")
                .join(format!("compare-{m}"))
                .join("request.json"),
        )
        .unwrap()
    };
    assert_eq!(req(CARBON), req(NEON));
    let body: Value = serde_json::from_slice(&req(NEON)).unwrap();
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "LOW"
    );
    let user = body["contents"][0]["parts"][0]["text"].as_str().unwrap();
    assert!(user.contains("## Previous definitions (version 1)"));
    assert!(user.contains(&serde_json::to_string(&new_scam()).unwrap()));

    // The baseline: v1 settles one of the four ASK submissions FAKE.
    assert_eq!(c.baseline.version, 1);
    assert_eq!(c.baseline.real_false_fake, 0);
    assert_eq!(c.baseline.ask_submissions_now_fake, (1, 4));

    let carbon = &c.rows[0];
    let neon = &c.rows[1];
    assert_eq!(carbon.model, CARBON);
    assert_eq!(carbon.verdict, "passed", "{:?}", carbon.failures);
    assert_eq!(neon.verdict, "passed", "{:?}", neon.failures);
    for r in [carbon, neon] {
        assert_eq!(r.required_present, Some((22, 22)));
        assert_eq!(r.real_false_fake, Some(0));
        assert!(r.en_fake_recall.unwrap() >= c.baseline.en_fake_recall);
    }
    assert_eq!(carbon.families_answered, Some(35));
    assert_eq!(carbon.families_merged, Some(35));
    assert_eq!(carbon.ask_submissions_now_fake, Some((2, 4)));
    assert_eq!(neon.families_answered, Some(2));
    assert_eq!(neon.families_merged, Some(36));
    assert_eq!(
        neon.ask_submissions_now_fake,
        Some((3, 4)),
        "the new scam is FAKE now"
    );
    // Neon's fake usage, at Neon's list price and no promotion.
    let list = (34_000.0 * 3.0 + (900.0 + 300.0) * 15.0) / 1e6;
    assert!((neon.list_usd - list).abs() < 1e-12, "{}", neon.list_usd);
    assert_eq!(neon.net_usd, Some(neon.list_usd));
    assert_eq!(neon.prompt_tokens, Some(34_000));

    // Nothing is published and nothing consumed: the candidates are held
    // under --out, and the set is untouched.
    assert!(out.join(CARBON).join("held/v2.json").exists());
    assert!(out.join(NEON).join("held/v2.json").exists());
    assert!(!set_dir().join("consumed.jsonl").exists());

    // The table, as compare.md keeps it.
    let md = std::fs::read_to_string(out.join("compare.md")).unwrap();
    assert_eq!(md, table(&c));
    let head = format!("| | published v1 | {CARBON} | {NEON} |");
    for label in [
        head.as_str(),
        "| gate | published | passed | passed |",
        "| required ids present | n/a | 22/22 | 22/22 |",
        "| REAL false FAKEs (must be 0) | 0 | 0 | 0 |",
        "| ASK submissions now FAKE | 1/4 | 2/4 | 3/4 |",
        "| families (answered / merged) | 34 | 35 / 35 | 2 / 36 |",
        "English FAKE recall",
        "held-out FAKE recall",
        "ASK cases called FAKE",
        "severity low / medium / high",
        "tokens prompt / candidate / thought",
        "list cost (net)",
        "wall time",
    ] {
        assert!(md.contains(label), "{label} missing from\n{md}");
    }
    let json: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("compare.json")).unwrap()).unwrap();
    assert_eq!(json["rows"].as_array().unwrap().len(), 2);
}

#[test]
fn a_second_comparison_into_the_same_out_makes_no_call() {
    // #26: the run id is fixed per model, so a repeated command used to pay
    // for the first model's answer and only then find its record directory.
    // The record destination is checked before the call now.
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let models = vec![CARBON.to_string()];
    let published = seed_v1(tmp.path());
    let submissions = set_dir();
    let set = || CompareSet {
        models: &models,
        submissions: &submissions,
        published: &published,
        out: &out,
        started_at: STARTED_AT,
        dry_run: true,
    };
    let first_http = ReplayHttp::by_model(vec![(CARBON, 200, whole_set())]);
    compare(&config(), &set(), &first_http, &NoCredential).expect("the first comparison runs");
    assert_eq!(first_http.calls(), 1);
    let complete_json = std::fs::read(out.join("compare.json")).unwrap();
    let complete_md = std::fs::read(out.join("compare.md")).unwrap();

    let second_http = ReplayHttp::by_model(vec![(CARBON, 200, whole_set())]);
    let err = compare(&config(), &set(), &second_http, &NoCredential)
        .expect_err("the existing record is refused");
    assert!(
        format!("{err:#}").contains("already exists"),
        "the existing record is named: {err:#}"
    );
    assert_eq!(
        second_http.calls(),
        0,
        "the existing record was found before the model was called"
    );
    // #27 review: a refused second comparison has no rows, so it must not
    // replace the first comparison's complete pair with an empty one.
    assert_eq!(
        std::fs::read(out.join("compare.json")).unwrap(),
        complete_json,
        "the first compare.json is untouched"
    );
    assert_eq!(
        std::fs::read(out.join("compare.md")).unwrap(),
        complete_md,
        "the first compare.md is untouched"
    );
    assert!(
        !out.join("compare.partial.json").exists(),
        "nothing was paid for, so there is no partial comparison"
    );
}

#[test]
fn a_bad_answer_is_a_failed_column_not_a_published_one() {
    // T6.5's second answer, replayed as Neon's: the run fails on relevance,
    // nothing is held, and the row says why.
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let models = vec![NEON.to_string()];
    let bad =
        std::fs::read(repo().join("lab/runs/t6.5/run-20261117T072458Z/response.sse")).unwrap();
    let http = ReplayHttp::by_model(vec![(NEON, 200, bad)]);
    let published = seed_v1(tmp.path());
    let c = compare(
        &config(),
        &CompareSet {
            models: &models,
            submissions: &set_dir(),
            published: &published,
            out: &out,
            started_at: STARTED_AT,
            dry_run: true,
        },
        &http,
        &NoCredential,
    )
    .unwrap();
    let r = &c.rows[0];
    assert_eq!(r.verdict, "gate_failed");
    assert!(
        r.failures
            .iter()
            .any(|f| f.contains("does not address the run")),
        "{:?}",
        r.failures
    );
    assert_eq!(r.families_answered, Some(1));
    assert_eq!(r.ask_submissions_now_fake, Some((1, 4)));
    assert!(!out.join(NEON).join("held/v2.json").exists());
}

#[test]
fn a_model_with_no_price_stops_the_comparison_before_any_call() {
    // #27: every model's distiller is built before the first call. A model
    // whose price is missing is knowable up front, so no model is paid for
    // before the comparison is refused.
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let models = vec![CARBON.to_string(), "model-with-no-price".to_string()];
    let http = ReplayHttp::by_model(vec![
        (CARBON, 200, whole_set()),
        ("model-with-no-price", 200, whole_set()),
    ]);
    let published = seed_v1(tmp.path());
    let err = compare(
        &config(),
        &CompareSet {
            models: &models,
            submissions: &set_dir(),
            published: &published,
            out: &out,
            started_at: STARTED_AT,
            dry_run: true,
        },
        &http,
        &NoCredential,
    )
    .expect_err("the unpriceable model refuses the comparison");
    assert!(
        format!("{err:#}").contains("no list price"),
        "the missing price is named: {err:#}"
    );
    assert_eq!(http.calls(), 0, "no model was called before the refusal");
    assert!(
        !out.join("compare.json").exists(),
        "no comparison is written when nothing ran"
    );
}

#[test]
fn a_later_record_failure_keeps_the_rows_already_paid_for() {
    // #27: the first model ran and was paid for; the second's record
    // destination is already taken, so its run fails before a call. The
    // comparison is still written with the first model's row, so a re-run
    // does not have to pay for it again.
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let models = vec![CARBON.to_string(), NEON.to_string()];
    let taken = out.join(NEON).join("runs").join(format!("compare-{NEON}"));
    std::fs::create_dir_all(&taken).unwrap();
    let http = ReplayHttp::by_model(vec![
        (CARBON, 200, whole_set()),
        (NEON, 200, answer_with(&json!([water(), solar()]))),
    ]);
    let published = seed_v1(tmp.path());
    let err = compare(
        &config(),
        &CompareSet {
            models: &models,
            submissions: &set_dir(),
            published: &published,
            out: &out,
            started_at: STARTED_AT,
            dry_run: true,
        },
        &http,
        &NoCredential,
    )
    .expect_err("the taken record destination stops the comparison");
    assert_eq!(http.calls(), 1, "only Carbon was called");
    assert!(
        format!("{err:#}").contains("already exists"),
        "the taken destination is named: {err:#}"
    );
    let kept: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("compare.partial.json")).unwrap())
            .expect("the rows already paid for are kept");
    let rows = kept["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{kept}");
    assert_eq!(rows[0]["model"], json!(CARBON));
    assert!(
        out.join("compare.partial.md").exists(),
        "the table is kept beside the rows"
    );
    assert!(
        !out.join("compare.json").exists(),
        "no complete comparison is written when a model failed"
    );
}

#[test]
fn a_paid_call_whose_record_fails_keeps_its_row_in_the_partial_comparison() {
    // #27 review: the call is paid for, then the record write finds its
    // destination taken. The row is not lost with the record: the partial
    // comparison keeps the model, its failed status and its spend.
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let models = vec![CARBON.to_string()];
    let http = OccupiesRecord {
        http: ReplayHttp::by_model(vec![(CARBON, 200, whole_set())]),
        path: out
            .join(CARBON)
            .join("runs")
            .join(format!("compare-{CARBON}")),
    };
    let published = seed_v1(tmp.path());
    let err = compare(
        &config(),
        &CompareSet {
            models: &models,
            submissions: &set_dir(),
            published: &published,
            out: &out,
            started_at: STARTED_AT,
            dry_run: true,
        },
        &http,
        &NoCredential,
    )
    .expect_err("the record write fails after the call");
    assert_eq!(http.http.calls(), 1, "the model was called and paid for");
    assert!(
        format!("{err:#}").contains("already exists"),
        "the record failure is named: {err:#}"
    );
    assert!(
        !out.join("compare.json").exists(),
        "no complete comparison is written when the only run has no record"
    );
    let partial: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("compare.partial.json")).unwrap())
            .expect("the paid row is kept in the partial comparison");
    let rows = partial["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{partial}");
    assert_eq!(rows[0]["model"], json!(CARBON));
    assert_eq!(rows[0]["verdict"], json!("failed(record)"));
    assert!(
        rows[0]["list_usd"].as_f64().unwrap() > 0.0,
        "the paid call's spend is kept: {}",
        rows[0]["list_usd"]
    );
    assert!(out.join("compare.partial.md").exists());
}

/// A replay that occupies the model's record directory on its first call, so
/// the call completes and is paid for before the recorder finds the
/// destination taken.
struct OccupiesRecord {
    http: ReplayHttp,
    path: PathBuf,
}

impl Http for OccupiesRecord {
    fn post(&self, req: &HttpRequest) -> anyhow::Result<HttpResponse> {
        if self.http.calls() == 0 {
            std::fs::create_dir_all(&self.path).expect("the record directory is made");
        }
        self.http.post(req)
    }
}

#[test]
fn a_failed_call_stops_the_comparison_before_the_next_model() {
    // Carbon's call is answered with an error: it is recorded, and Neon is
    // never called.
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let models = vec![CARBON.to_string(), NEON.to_string()];
    let http = ReplayHttp::by_model(vec![
        (CARBON, 500, b"{}".to_vec()),
        (NEON, 200, whole_set()),
    ]);
    let published = seed_v1(tmp.path());
    let c = compare(
        &config(),
        &CompareSet {
            models: &models,
            submissions: &set_dir(),
            published: &published,
            out: &out,
            started_at: STARTED_AT,
            dry_run: true,
        },
        &http,
        &NoCredential,
    )
    .unwrap();
    assert_eq!(http.calls(), 1, "only Carbon was called");
    assert_eq!(c.rows.len(), 1);
    assert!(
        c.rows[0].verdict.starts_with("failed"),
        "{}",
        c.rows[0].verdict
    );
}

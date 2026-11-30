//! T3.2's tests for `clarity-lab tune`. All offline: a fake `Http` answers
//! every call, against the real definitions v1 and the real English test set.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::Result;
use clarity_core::definitions::Definitions;
use clarity_core::engine::Stage;
use clarity_core::model_verdict::JSON_SCHEMA;
use clarity_core::prompt::{self, InferencePath, budget};
use clarity_core::testset::{load_allowlist, load_cases};
use clarity_core::{Lang, Message, Verdict, assess};
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use clarity_lab::request::sha256_hex;
use clarity_lab::secret::Secret;
use clarity_lab::tune::{
    self, MAX_OUTPUT_TOKENS, MODEL, Part, Slice, TuneOptions, endpoint, generation_config,
    instruction_text, plan, prompt_hash, render_body, worst_case_usd,
};
use serde_json::{Value, json};

const PROJECT: &str = "test-project-fixture";
const TOKEN: &str = "ya29.FAKE-ACCESS-TOKEN-VALUE";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

struct FakeTokens(AtomicUsize);

impl TokenSource for FakeTokens {
    fn token(&self) -> Result<Secret> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Secret::new(TOKEN))
    }
}

fn tokens() -> FakeTokens {
    FakeTokens(AtomicUsize::new(0))
}

/// URL, headers and body of one request the fake saw.
type Seen = (String, Vec<(String, String)>, Vec<u8>);

type Answer = Box<dyn Fn(&str, usize) -> (u16, String) + Send + Sync>;

/// Answers each call from the prompt text it carries and the call's index.
struct FakeHttp {
    answer: Answer,
    seen: Mutex<Vec<Seen>>,
}

impl FakeHttp {
    fn new(f: impl Fn(&str, usize) -> (u16, String) + Send + Sync + 'static) -> Self {
        FakeHttp {
            answer: Box::new(f),
            seen: Mutex::new(Vec::new()),
        }
    }
    fn calls(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
    fn body_hashes(&self) -> HashSet<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|(_, _, b)| sha256_hex(b))
            .collect()
    }
}

impl Http for FakeHttp {
    fn post(&self, req: &HttpRequest) -> Result<HttpResponse> {
        let n = {
            let mut s = self.seen.lock().unwrap();
            s.push((req.url.clone(), req.headers.clone(), req.body.clone()));
            s.len() - 1
        };
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        let text = body["contents"][0]["parts"][0]["text"].as_str().unwrap();
        let (status, b) = (self.answer)(text, n);
        Ok(HttpResponse {
            status,
            body: b.into_bytes(),
        })
    }
}

/// Answers with a fixed good answer, but loses the response of chosen
/// attempts (1-based), the way a dropped connection does after the request
/// was sent. Every attempt's body is recorded.
struct DroppingHttp {
    drop: HashSet<usize>,
    calls: AtomicUsize,
    seen: Mutex<Vec<Vec<u8>>>,
}

impl DroppingHttp {
    fn new(drop: impl IntoIterator<Item = usize>) -> Self {
        DroppingHttp {
            drop: drop.into_iter().collect(),
            calls: AtomicUsize::new(0),
            seen: Mutex::new(Vec::new()),
        }
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Http for DroppingHttp {
    fn post(&self, req: &HttpRequest) -> Result<HttpResponse> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        self.seen.lock().unwrap().push(req.body.clone());
        if self.drop.contains(&n) {
            return Err(anyhow::anyhow!(
                "the connection dropped after the request was sent"
            ));
        }
        let (status, body) = ok(&verdict("ASK"));
        Ok(HttpResponse {
            status,
            body: body.into_bytes(),
        })
    }
}

/// A `generateContent` answer carrying `text`, with usage.
fn ok(text: &str) -> (u16, String) {
    (
        200,
        json!({
            "candidates": [{"content": {"role": "model", "parts": [{"text": text}]}, "finishReason": "STOP"}],
            "usageMetadata": {"promptTokenCount": 2000, "candidatesTokenCount": 40, "totalTokenCount": 2040},
            "modelVersion": MODEL,
        })
        .to_string(),
    )
}

fn verdict(v: &str) -> String {
    json!({"verdict": v, "family": "none", "reason": "A test answer.", "lang": "en"}).to_string()
}

fn opts(root: &Path, run_id: &str, slice: Slice) -> TuneOptions {
    TuneOptions {
        root: root.to_path_buf(),
        run_id: run_id.to_string(),
        slice,
        definitions: repo().join("definitions/v1.json"),
        testset: repo().join("testset/messages.jsonl"),
        allowlist: repo().join("testset/allowlist.json"),
        // Above the worst case of a full run at the current prices and cap:
        // these tests exercise run behaviour; the guard has its own tests.
        max_usd: 10.0,
        budget_usd: 10.0,
        concurrency: 4,
        thinking_level: tune::THINKING_LEVEL.to_string(),
        project: PROJECT.to_string(),
        max_retries: 2,
        retry_base: Duration::ZERO,
    }
}

fn case_lines(root: &Path, run_id: &str) -> Vec<Value> {
    std::fs::read_to_string(tune::tune_dir(root).join(run_id).join("cases.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// Every English case of a part, with its assessment and (for the model's
/// cases) the exact body the run must send.
fn expected(part: Part) -> Vec<(String, Verdict, clarity_core::Assessment, Option<Vec<u8>>)> {
    let defs = Definitions::load(repo().join("definitions/v1.json")).unwrap();
    let allow = load_allowlist(repo().join("testset/allowlist.json")).unwrap();
    let cases = load_cases(repo().join("testset/messages.jsonl")).unwrap();
    cases
        .iter()
        .filter(|c| tune::part_of(c) == Some(part))
        .map(|c| {
            let a = assess(
                Some(&defs),
                &allow,
                Message {
                    text: &c.text,
                    sender: c.sender.as_deref(),
                },
            );
            let body = (a.stage == Stage::NeedsModel).then(|| {
                let p = prompt::assemble(Some(&defs), &a, &c.text, InferencePath::Cloud).unwrap();
                render_body(&p.text)
            });
            (c.id.clone(), c.label, a, body)
        })
        .collect()
}

// --- the request ---------------------------------------------------------------

#[test]
fn the_generation_config_is_the_contract_schema_with_the_cloud_cap_and_low_thinking() {
    let g = generation_config();
    // The cloud cap is core's cloud reserve: the answer plus the thinking
    // the model may spend against `maxOutputTokens`.
    assert_eq!(
        g["maxOutputTokens"],
        serde_json::to_value(budget::CLOUD_OUTPUT_RESERVE).unwrap()
    );
    assert_eq!(g["maxOutputTokens"], MAX_OUTPUT_TOKENS);
    assert_eq!(g["responseMimeType"], "application/json");
    let schema: Value = serde_json::from_str(JSON_SCHEMA).unwrap();
    assert_eq!(g["responseJsonSchema"], schema);
    assert_eq!(g["thinkingConfig"], json!({"thinkingLevel": "LOW"}));
    assert_eq!(g.as_object().unwrap().len(), 4, "nothing else is sent");
}

#[test]
fn the_prices_are_hydrogen_on_vertex_global() {
    assert_eq!(tune::INPUT_USD_PER_MTOK, 1.50);
    assert_eq!(tune::OUTPUT_USD_PER_MTOK, 7.50);
    // Never Carbon, whatever the model is.
    assert!(!MODEL.contains("carbon"));
}

#[test]
fn the_endpoint_is_the_app_model_on_vertex_global_never_carbon() {
    let url = endpoint(PROJECT);
    assert_eq!(
        url,
        format!(
            "https://aiplatform.googleapis.com/v1/projects/{PROJECT}/locations/global/publishers/google/models/gemini-4-hydrogen:generateContent"
        )
    );
    assert!(!url.contains("carbon"));
}

#[test]
fn the_body_is_one_user_turn_with_the_assembled_prompt() {
    let body: Value = serde_json::from_slice(&render_body("hello")).unwrap();
    assert_eq!(
        body,
        json!({
            "contents": [{"role": "user", "parts": [{"text": "hello"}]}],
            "generationConfig": generation_config(),
        })
    );
}

#[test]
fn the_prompt_hash_covers_the_instruction_the_model_and_the_config() {
    let exp = expected(Part::Tune);
    let (_, _, _, body) = exp.iter().find(|e| e.3.is_some()).unwrap();
    let body: Value = serde_json::from_slice(body.as_ref().unwrap()).unwrap();
    let text = body["contents"][0]["parts"][0]["text"].as_str().unwrap();
    let ins = instruction_text(text).unwrap();
    assert!(ins.starts_with("You check one message"), "{ins}");
    assert!(!ins.contains("Known scam families"));
    assert!(!ins.contains("<message>\n"));
    assert!(ins.ends_with(&format!("lang must be \"{}\".", Lang::En.code())));
    let config = serde_json::to_string(&generation_config()).unwrap();
    assert_eq!(
        prompt_hash(&ins),
        sha256_hex(format!("{ins}\n{MODEL}\n{config}").as_bytes())
    );
    assert_ne!(prompt_hash(&ins), prompt_hash(&format!("{ins} ")));
}

// --- planning: slices ----------------------------------------------------------

#[test]
fn the_tuning_slice_holds_no_held_out_hindi_or_malayalam_case() {
    let defs = Definitions::load(repo().join("definitions/v1.json")).unwrap();
    let allow = load_allowlist(repo().join("testset/allowlist.json")).unwrap();
    let cases = load_cases(repo().join("testset/messages.jsonl")).unwrap();
    let (planned, ins) = plan(&defs, &allow, &cases, Slice::Tune, tune::THINKING_LEVEL).unwrap();
    assert!(ins.is_some());
    assert!(!planned.is_empty());
    for p in &planned {
        assert!(p.case.id.starts_with("en-") && !p.case.id.starts_with("en-h-"));
        assert_eq!(p.case.lang, Lang::En);
        assert_eq!(p.part, Part::Tune);
        assert_eq!(p.body.is_some(), p.assessment.stage == Stage::NeedsModel);
    }
    let (held, _) = plan(&defs, &allow, &cases, Slice::HeldOut, tune::THINKING_LEVEL).unwrap();
    assert!(!held.is_empty());
    assert!(held.iter().all(|p| p.case.id.starts_with("en-h-")));
    let (all, _) = plan(&defs, &allow, &cases, Slice::All, tune::THINKING_LEVEL).unwrap();
    assert_eq!(all.len(), planned.len() + held.len());
    assert!(all.iter().all(|p| p.case.lang == Lang::En));
}

#[test]
fn the_bodies_are_the_cloud_path_prompts_and_redacted() {
    let defs = Definitions::load(repo().join("definitions/v1.json")).unwrap();
    let allow = load_allowlist(repo().join("testset/allowlist.json")).unwrap();
    let cases = load_cases(repo().join("testset/messages.jsonl")).unwrap();
    let (planned, _) = plan(&defs, &allow, &cases, Slice::Tune, tune::THINKING_LEVEL).unwrap();
    let mut redacted_differs = 0;
    for p in planned.iter().filter(|p| p.body.is_some()) {
        let cloud = prompt::assemble(
            Some(&defs),
            &p.assessment,
            &p.case.text,
            InferencePath::Cloud,
        )
        .unwrap();
        assert_eq!(p.body.as_deref(), Some(render_body(&cloud.text).as_slice()));
        let device = prompt::assemble(
            Some(&defs),
            &p.assessment,
            &p.case.text,
            InferencePath::OnDevice,
        )
        .unwrap();
        if device.text != cloud.text {
            redacted_differs += 1;
        }
    }
    assert!(
        redacted_differs > 0,
        "some test messages carry redactable data"
    );
}

// --- a run: parse, finalize, scoring ---------------------------------------------

#[test]
fn a_run_sends_only_the_model_cases_and_finalizes_every_answer() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| ok(&verdict("FAKE")));
    let t = tokens();
    let s = tune::run(&opts(dir.path(), "r1", Slice::Tune), &http, &t).unwrap();
    let exp = expected(Part::Tune);
    let to_send: HashSet<String> = exp
        .iter()
        .filter_map(|e| e.3.as_deref().map(sha256_hex))
        .collect();
    assert_eq!(http.calls(), to_send.len());
    assert_eq!(
        http.body_hashes(),
        to_send,
        "exactly the model cases' bodies"
    );
    assert_eq!(t.0.load(Ordering::SeqCst), 1, "one token per run");
    assert_eq!(s.sent, to_send.len());
    assert!(s.reports.held_out.is_none());

    let lines = case_lines(dir.path(), "r1");
    assert_eq!(lines.len(), exp.len());
    for ((id, label, a, body), l) in exp.iter().zip(&lines) {
        assert_eq!(l["id"], id.as_str());
        assert_eq!(l["label"], serde_json::to_value(label).unwrap());
        let want = if body.is_some() {
            a.finalize(Some(Verdict::Fake))
        } else {
            a.finalize(None)
        };
        assert_eq!(
            l["final_verdict"],
            serde_json::to_value(want).unwrap(),
            "{id}"
        );
        assert_eq!(
            l["request_sha256"],
            body.as_deref()
                .map(sha256_hex)
                .map_or(Value::Null, Value::from)
        );
        // No message text in the record.
        assert!(l.get("text").is_none());
    }
    // Scoring matches the records.
    let o = &s.reports.overall;
    let fakes = exp.iter().filter(|e| e.1 == Verdict::Fake).count();
    let fake_caught = exp
        .iter()
        .filter(|e| e.1 == Verdict::Fake)
        .filter(|e| {
            let v = if e.3.is_some() {
                e.2.finalize(Some(Verdict::Fake))
            } else {
                e.2.finalize(None)
            };
            v == Verdict::Fake
        })
        .count();
    assert_eq!(o.confusion.label_total(Verdict::Fake), fakes);
    assert_eq!(o.confusion.get(Verdict::Fake, Verdict::Fake), fake_caught);
    assert!((o.fake_recall - fake_caught as f64 / fakes as f64).abs() < 1e-12);
    assert_eq!(o.accepted, to_send.len());
    // An all-FAKE model turns every model-stage REAL case into a false FAKE.
    let rff = exp
        .iter()
        .filter(|e| e.1 == Verdict::Real && e.3.is_some())
        .count();
    assert_eq!(o.real_false_fake.len(), rff);
    // The files.
    let run: Value = serde_json::from_str(
        &std::fs::read_to_string(tune::tune_dir(dir.path()).join("r1/run.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(run["model"], MODEL);
    assert_eq!(run["prompt_hash"], s.prompt_hash.as_str());
    let per_call = 2000.0 * tune::INPUT_USD_PER_MTOK / 1e6 + 40.0 * tune::OUTPUT_USD_PER_MTOK / 1e6;
    assert!((s.cost_usd - per_call * to_send.len() as f64).abs() < 1e-9);
    assert!(
        tune::tune_dir(dir.path())
            .join("r1/instruction.txt")
            .exists()
    );
}

#[test]
fn a_real_answer_never_clears_a_risky_message() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| ok(&verdict("REAL")));
    let s = tune::run(&opts(dir.path(), "r", Slice::Tune), &http, &tokens()).unwrap();
    let exp = expected(Part::Tune);
    let lines = case_lines(dir.path(), "r");
    for ((id, _, a, _), l) in exp.iter().zip(&lines) {
        if a.signals.any_risk() || a.floor != Verdict::Real {
            assert_ne!(l["final_verdict"], "REAL", "{id}");
        }
    }
    assert!(s.reports.overall.real_false_fake.is_empty());
}

#[test]
fn rejected_answers_are_no_answer_and_counted_by_kind() {
    let dir = tempfile::tempdir().unwrap();
    // A fence around a valid object is accepted (T5.3c, T5.3e).
    let http = FakeHttp::new(|_, _| ok(&format!("```json\n{}\n```", verdict("FAKE"))));
    let s = tune::run(&opts(dir.path(), "f", Slice::Tune), &http, &tokens()).unwrap();
    assert_eq!(s.reports.overall.accepted, s.reports.overall.sent);
    assert!(s.reports.overall.rejected.is_empty());
    // Text after the fence: the contract rejects it.
    let http = FakeHttp::new(|_, _| {
        ok(&format!(
            "```json\n{}\n```\nHope this helps!",
            verdict("FAKE")
        ))
    });
    let s = tune::run(&opts(dir.path(), "r", Slice::Tune), &http, &tokens()).unwrap();
    let o = &s.reports.overall;
    assert_eq!(o.accepted, 0);
    assert_eq!(o.rejected.get("malformed"), Some(&o.sent));
    assert_eq!(
        o.confusion, o.confusion_engine_only,
        "a rejection is finalize(None)"
    );
    for l in case_lines(dir.path(), "r") {
        assert_eq!(l["final_verdict"], l["engine_only"]);
    }
}

#[test]
fn an_unknown_family_and_a_cut_off_answer_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, n| {
        if n % 2 == 0 {
            ok(
                &json!({"verdict": "FAKE", "family": "made-up", "reason": "x", "lang": "en"})
                    .to_string(),
            )
        } else {
            let mut a = verdict("FAKE");
            a.truncate(20);
            let (s, b) = ok(&a);
            (s, b.replace("\"STOP\"", "\"MAX_TOKENS\""))
        }
    });
    let mut o = opts(dir.path(), "r", Slice::Tune);
    o.concurrency = 1;
    let s = tune::run(&o, &http, &tokens()).unwrap();
    let r = &s.reports.overall.rejected;
    assert!(r.get("unknown_family").copied().unwrap_or(0) > 0);
    assert!(r.get("malformed").copied().unwrap_or(0) > 0);
    assert_eq!(s.reports.overall.accepted, 0);
    let lines = case_lines(dir.path(), "r");
    assert!(lines.iter().any(|l| l["finish_reason"] == "MAX_TOKENS"));
}

// --- held-out separation -------------------------------------------------------

#[test]
fn the_held_out_slice_is_sent_and_reported_on_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| ok(&verdict("ASK")));
    let s = tune::run(&opts(dir.path(), "h", Slice::HeldOut), &http, &tokens()).unwrap();
    let held: HashSet<String> = expected(Part::HeldOut)
        .iter()
        .filter_map(|e| e.3.as_deref().map(sha256_hex))
        .collect();
    assert_eq!(http.body_hashes(), held);
    assert!(s.reports.tune.is_none());
    let h = s.reports.held_out.as_ref().unwrap();
    assert_eq!(h.cases, s.reports.overall.cases);
    assert!(
        case_lines(dir.path(), "h")
            .iter()
            .all(|l| l["id"].as_str().unwrap().starts_with("en-h-"))
    );
}

#[test]
fn the_final_run_reports_overall_tune_and_held_out_separately() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| ok(&verdict("ASK")));
    let s = tune::run(&opts(dir.path(), "f", Slice::All), &http, &tokens()).unwrap();
    let t = s.reports.tune.as_ref().unwrap();
    let h = s.reports.held_out.as_ref().unwrap();
    assert_eq!(t.cases, expected(Part::Tune).len());
    assert_eq!(h.cases, expected(Part::HeldOut).len());
    assert_eq!(s.reports.overall.cases, t.cases + h.cases);
    assert_eq!(
        s.reports.overall.confusion.total(),
        t.confusion.total() + h.confusion.total()
    );
}

// --- the guard and the budget -----------------------------------------------------

#[test]
fn the_guard_refuses_before_any_token_or_call() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| panic!("nothing may be sent"));
    let t = tokens();
    let mut o = opts(dir.path(), "g", Slice::Tune);
    o.max_usd = 0.01;
    let err = tune::run(&o, &http, &t).unwrap_err().to_string();
    assert!(err.contains("refusing to send"), "{err}");
    assert_eq!(http.calls(), 0);
    assert_eq!(t.0.load(Ordering::SeqCst), 0);
    assert!(!tune::tune_dir(dir.path()).join("g").exists());
    // The worst case is the floor input plus the full output cap at list
    // price: the thinking counts against the cap, so it is all billed.
    assert!(
        (worst_case_usd(8000)
            - (4000.0 * tune::INPUT_USD_PER_MTOK
                + f64::from(MAX_OUTPUT_TOKENS) * tune::OUTPUT_USD_PER_MTOK)
                / 1e6)
            .abs()
            < 1e-12
    );
}

#[test]
fn a_project_that_is_not_a_path_segment_is_refused_before_a_token_or_call() {
    // `.` and `..` are path steps a URL parser resolves, and `/` or `?`
    // can move or end the path. The same check distill and send apply.
    for project in [".", "..", "a/b", "a?b", ""] {
        let dir = tempfile::tempdir().unwrap();
        let http = FakeHttp::new(|_, _| panic!("nothing may be sent"));
        let t = tokens();
        let mut o = opts(dir.path(), "p", Slice::Tune);
        o.project = project.to_string();
        let err = tune::run(&o, &http, &t).unwrap_err().to_string();
        assert!(err.contains("project"), "{project:?}: {err}");
        assert_eq!(http.calls(), 0, "{project:?}: something was sent");
        assert_eq!(
            t.0.load(Ordering::SeqCst),
            0,
            "{project:?}: a token was fetched"
        );
        assert!(!tune::tune_dir(dir.path()).join("p").exists());
    }
}

#[test]
fn the_run_stops_sending_at_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    let prior = tune::tune_dir(dir.path()).join("earlier");
    std::fs::create_dir_all(&prior).unwrap();
    // Leave room for about three calls' worst case.
    let room = 3.5 * worst_case_usd(8300);
    std::fs::write(
        prior.join("run.json"),
        json!({"cost_usd": 10.0 - room}).to_string(),
    )
    .unwrap();
    let http = FakeHttp::new(|_, _| ok(&verdict("ASK")));
    let mut o = opts(dir.path(), "b", Slice::Tune);
    o.concurrency = 1;
    let s = tune::run(&o, &http, &tokens()).unwrap();
    assert!(s.stopped_at_budget);
    assert!(
        http.calls() >= 3 && http.calls() < s.to_send,
        "{}",
        http.calls()
    );
    assert!(s.total_spend_usd <= 10.0);
    let lines = case_lines(dir.path(), "b");
    let unsent = lines
        .iter()
        .filter(|l| l["request_sha256"].is_string() && l["sent"] == false)
        .count();
    assert_eq!(unsent, s.to_send - http.calls());
    // An unsent case is finalize(None).
    for l in lines.iter().filter(|l| l["sent"] == false) {
        assert_eq!(l["final_verdict"], l["engine_only"]);
    }
    // Once the budget is spent, nothing more runs.
    std::fs::write(
        prior.join("run.json"),
        json!({"cost_usd": 10.0}).to_string(),
    )
    .unwrap();
    let http2 = FakeHttp::new(|_, _| panic!("nothing may be sent"));
    let err = tune::run(&opts(dir.path(), "c", Slice::Tune), &http2, &tokens())
        .unwrap_err()
        .to_string();
    assert!(err.contains("budget is spent"), "{err}");
}

#[test]
fn prior_spend_sums_every_recorded_run() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| ok(&verdict("ASK")));
    let a = tune::run(&opts(dir.path(), "a", Slice::Tune), &http, &tokens()).unwrap();
    let b = tune::run(&opts(dir.path(), "b", Slice::Tune), &http, &tokens()).unwrap();
    assert!((b.prior_spend_usd - a.cost_usd).abs() < 1e-12);
    assert!((tune::prior_spend(dir.path()).unwrap() - a.cost_usd - b.cost_usd).abs() < 1e-12);
}

#[test]
fn a_run_id_on_disk_is_never_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tune::tune_dir(dir.path()).join("same")).unwrap();
    let http = FakeHttp::new(|_, _| panic!("nothing may be sent"));
    let err = tune::run(&opts(dir.path(), "same", Slice::Tune), &http, &tokens())
        .unwrap_err()
        .to_string();
    assert!(err.contains("never re-sent"), "{err}");
}

/// The sum of the run's spend ledger.
fn ledger_cost(dir: &Path, run_id: &str) -> f64 {
    std::fs::read_to_string(tune::tune_dir(dir).join(run_id).join("spend.jsonl"))
        .unwrap()
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["cost_usd"]
                .as_f64()
                .unwrap()
        })
        .sum()
}

#[test]
fn every_charge_is_on_disk_before_the_next_call_is_made() {
    let dir = tempfile::tempdir().unwrap();
    // With one worker the nth call is the (n+1)th attempt: everything billed
    // before it must already be recorded, so an interrupt cannot lose it.
    let run_dir = tune::tune_dir(dir.path()).join("live");
    let http = FakeHttp::new(move |_, n| {
        let ledger = std::fs::read_to_string(run_dir.join("spend.jsonl")).unwrap();
        assert_eq!(
            ledger.lines().count(),
            n,
            "call {n}: earlier spend is on disk"
        );
        assert!(run_dir.join("spend.jsonl").exists());
        ok(&verdict("ASK"))
    });
    let mut o = opts(dir.path(), "live", Slice::Tune);
    o.concurrency = 1;
    let s = tune::run(&o, &http, &tokens()).unwrap();
    assert!(s.sent > 1);
    assert!((ledger_cost(dir.path(), "live") - s.cost_usd).abs() < 1e-12);
}

#[test]
fn an_unfinished_run_counts_its_spend_and_never_sends_its_id_again() {
    let dir = tempfile::tempdir().unwrap();
    let stopped = tune::tune_dir(dir.path()).join("stopped");
    std::fs::create_dir_all(&stopped).unwrap();
    std::fs::write(
        stopped.join("spend.jsonl"),
        concat!(
            "{\"case\":\"en-001\",\"attempt\":1,\"cost_usd\":0.25,\"usage_known\":false}\n",
            "{\"case\":\"en-002\",\"attempt\":1,\"cost_usd\":0.5,\"usage_known\":true}\n",
        ),
    )
    .unwrap();
    // The money it spent is counted even with no run.json.
    assert!((tune::prior_spend(dir.path()).unwrap() - 0.75).abs() < 1e-12);
    // Its id is taken: nothing is sent or fetched again.
    let http = FakeHttp::new(|_, _| panic!("nothing may be sent"));
    let t = tokens();
    let err = tune::run(&opts(dir.path(), "stopped", Slice::Tune), &http, &t)
        .unwrap_err()
        .to_string();
    assert!(err.contains("never re-sent"), "{err}");
    assert_eq!(http.calls(), 0);
    assert_eq!(t.0.load(Ordering::SeqCst), 0);
    // That spend counts against the task budget for every later run.
    let mut o = opts(dir.path(), "next", Slice::Tune);
    o.budget_usd = 0.5;
    let err = tune::run(&o, &http, &t).unwrap_err().to_string();
    assert!(err.contains("budget is spent"), "{err}");
    assert_eq!(http.calls(), 0);
    assert_eq!(t.0.load(Ordering::SeqCst), 0);
}

#[test]
fn a_finished_run_is_counted_once_from_its_summary() {
    let dir = tempfile::tempdir().unwrap();
    let run = tune::tune_dir(dir.path()).join("done");
    std::fs::create_dir_all(&run).unwrap();
    std::fs::write(run.join("run.json"), json!({"cost_usd": 1.0}).to_string()).unwrap();
    std::fs::write(
        run.join("spend.jsonl"),
        "{\"case\":\"en-001\",\"attempt\":1,\"cost_usd\":2.0,\"usage_known\":true}\n",
    )
    .unwrap();
    // The summary and its ledger describe the same money; counting both
    // would double it.
    assert!((tune::prior_spend(dir.path()).unwrap() - 1.0).abs() < 1e-12);
}

#[test]
fn a_torn_run_json_falls_back_to_the_ledger() {
    let dir = tempfile::tempdir().unwrap();
    let run = tune::tune_dir(dir.path()).join("torn-summary");
    std::fs::create_dir_all(&run).unwrap();
    // An interrupt during the final run.json write leaves it unparsable (the
    // atomic write makes this a stale previous file or a torn temporary in
    // older runs, but recovery must not depend on that).
    std::fs::write(run.join("run.json"), "{\"cost_usd\": 9.0, \"run_id\":").unwrap();
    std::fs::write(
        run.join("spend.jsonl"),
        concat!(
            "{\"case\":\"en-001\",\"attempt\":1,\"cost_usd\":0.25,\"usage_known\":true}\n",
            "{\"case\":\"en-002\",\"attempt\":1,\"cost_usd\":0.5,\"usage_known\":true}\n",
        ),
    )
    .unwrap();
    assert!((tune::prior_spend(dir.path()).unwrap() - 0.75).abs() < 1e-12);
    // A readable summary without a usable cost is treated the same way.
    let run = tune::tune_dir(dir.path()).join("no-cost");
    std::fs::create_dir_all(&run).unwrap();
    std::fs::write(run.join("run.json"), "{}").unwrap();
    std::fs::write(
        run.join("spend.jsonl"),
        "{\"case\":\"en-001\",\"attempt\":1,\"cost_usd\":0.25,\"usage_known\":true}\n",
    )
    .unwrap();
    assert!((tune::prior_spend(dir.path()).unwrap() - 1.0).abs() < 1e-12);
}

#[test]
fn a_torn_ledger_tail_keeps_the_complete_lines_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let run = tune::tune_dir(dir.path()).join("torn-ledger");
    std::fs::create_dir_all(&run).unwrap();
    // The last append was cut off mid-line: no trailing newline.
    std::fs::write(
        run.join("spend.jsonl"),
        concat!(
            "{\"case\":\"en-001\",\"attempt\":1,\"cost_usd\":0.25,\"usage_known\":true}\n",
            "{\"case\":\"en-002\",\"attempt\":1,\"cost_usd\":0.5,\"usage_known\":true}\n",
            "{\"case\":\"en-003\",\"attempt\":1,\"cost",
        ),
    )
    .unwrap();
    assert!((tune::prior_spend(dir.path()).unwrap() - 0.75).abs() < 1e-12);
    // A broken line followed by a complete one is corruption, not a torn
    // append, and is still refused.
    let bad = tune::tune_dir(dir.path()).join("corrupt");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("spend.jsonl"), "not json\n{\"cost_usd\":1.0}\n").unwrap();
    assert!(tune::prior_spend(dir.path()).is_err());
}

// --- errors, retries, scrubbing ---------------------------------------------------

#[test]
fn a_rate_limit_is_retried() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, n| {
        if n == 0 {
            (
                429,
                json!({"error": {"code": 429, "message": "slow down"}}).to_string(),
            )
        } else {
            ok(&verdict("ASK"))
        }
    });
    let mut o = opts(dir.path(), "r", Slice::Tune);
    o.concurrency = 1;
    let s = tune::run(&o, &http, &tokens()).unwrap();
    assert_eq!(http.calls(), s.to_send + 1);
    assert_eq!(s.reports.overall.no_answer, 0);
    // The 429 attempt may have been billed, so it is charged its worst case
    // and the answered retry is charged its usage.
    let first_body = expected(Part::Tune)
        .iter()
        .find_map(|e| e.3.clone())
        .unwrap();
    assert!((s.unaccounted_usd - worst_case_usd(first_body.len())).abs() < 1e-9);
    let first = case_lines(dir.path(), "r")
        .into_iter()
        .find(|l| l["request_sha256"].is_string())
        .unwrap();
    assert_eq!(first["attempts"], 2);
}

/// The cost of the fake's answer: 2,000 prompt and 40 output tokens.
fn answered_cost() -> f64 {
    2000.0 * tune::INPUT_USD_PER_MTOK / 1e6 + 40.0 * tune::OUTPUT_USD_PER_MTOK / 1e6
}

#[test]
fn a_lost_response_is_charged_at_its_worst_case_and_the_retry_too() {
    let dir = tempfile::tempdir().unwrap();
    // The first attempt's response is lost after the request was sent; the
    // retry answers.
    let http = DroppingHttp::new([1]);
    let mut o = opts(dir.path(), "lost", Slice::Tune);
    o.concurrency = 1;
    o.max_retries = 1;
    let s = tune::run(&o, &http, &tokens()).unwrap();
    assert_eq!(http.calls(), s.to_send + 1);
    let first_body = expected(Part::Tune)
        .iter()
        .find_map(|e| e.3.clone())
        .unwrap();
    let lost = worst_case_usd(first_body.len());
    // Every answered call is charged its usage; the lost attempt is charged
    // its worst case, because it may have been generated and billed.
    assert!(
        (s.cost_usd - (answered_cost() * s.sent as f64 + lost)).abs() < 1e-9,
        "charged ${} for {} answers plus a lost attempt",
        s.cost_usd,
        s.sent
    );
    // One ledger line per attempt, not per case.
    let ledger =
        std::fs::read_to_string(tune::tune_dir(dir.path()).join("lost/spend.jsonl")).unwrap();
    assert_eq!(ledger.lines().count(), s.sent + 1);
    assert!((ledger_cost(dir.path(), "lost") - s.cost_usd).abs() < 1e-12);
    assert!((s.unaccounted_usd - lost).abs() < 1e-9);
    // The case record shows the extra attempt.
    let retried: Vec<Value> = case_lines(dir.path(), "lost")
        .into_iter()
        .filter(|l| l["attempts"] == 2)
        .collect();
    assert_eq!(retried.len(), 1);
    assert_eq!(retried[0]["sent"], true);
    assert!((retried[0]["charged_usd"].as_f64().unwrap() - (lost + answered_cost())).abs() < 1e-9);
    assert!(s.total_spend_usd <= o.budget_usd);
}

#[test]
fn an_answer_with_no_usage_is_charged_its_worst_case() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| {
        (
            200,
            json!({
                "candidates": [{"content": {"role": "model", "parts": [{"text": verdict("ASK")}]}, "finishReason": "STOP"}],
            })
            .to_string(),
        )
    });
    let mut o = opts(dir.path(), "no-usage", Slice::Tune);
    o.concurrency = 1;
    let s = tune::run(&o, &http, &tokens()).unwrap();
    assert_eq!(s.sent, s.to_send);
    let worst: f64 = expected(Part::Tune)
        .iter()
        .filter_map(|e| e.3.as_ref())
        .map(|b| worst_case_usd(b.len()))
        .sum();
    assert!(
        (s.cost_usd - worst).abs() < 1e-9,
        "charged ${}, worst case ${worst}",
        s.cost_usd
    );
    assert!((s.total_spend_usd - worst).abs() < 1e-9);
    assert!((s.unaccounted_usd - worst).abs() < 1e-9);
    for l in case_lines(dir.path(), "no-usage")
        .iter()
        .filter(|l| l["request_sha256"].is_string())
    {
        assert_eq!(l["attempts"], 1);
        assert!(l["charged_usd"].as_f64().unwrap() > 0.0);
    }
}

#[test]
fn a_non_json_answer_is_charged_its_worst_case() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| (200, "this is not JSON".to_string()));
    let mut o = opts(dir.path(), "non-json", Slice::Tune);
    o.concurrency = 1;
    let s = tune::run(&o, &http, &tokens()).unwrap();
    assert_eq!(s.sent, s.to_send);
    let worst: f64 = expected(Part::Tune)
        .iter()
        .filter_map(|e| e.3.as_ref())
        .map(|b| worst_case_usd(b.len()))
        .sum();
    // A 200 whose body cannot be read is an answered attempt with unknown
    // usage: it is charged the worst case, not zero.
    assert!(
        (s.cost_usd - worst).abs() < 1e-9,
        "charged ${}, worst case ${worst}",
        s.cost_usd
    );
    assert!((s.unaccounted_usd - worst).abs() < 1e-9);
    assert!((ledger_cost(dir.path(), "non-json") - s.cost_usd).abs() < 1e-12);
    for l in case_lines(dir.path(), "non-json")
        .iter()
        .filter(|l| l["request_sha256"].is_string())
    {
        assert_eq!(l["attempts"], 1);
        assert!(l["charged_usd"].as_f64().unwrap() > 0.0);
        assert_eq!(l["note"], "the response is not JSON");
    }
}

#[test]
fn retries_stop_at_the_budget_and_every_attempt_is_charged() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| {
        (
            429,
            json!({"error": {"code": 429, "message": "slow down"}}).to_string(),
        )
    });
    let first_body = expected(Part::Tune)
        .iter()
        .find_map(|e| e.3.clone())
        .unwrap();
    let worst = worst_case_usd(first_body.len());
    let mut o = opts(dir.path(), "retry-budget", Slice::Tune);
    o.concurrency = 1;
    o.max_retries = 10;
    // Room for two attempts, and no more.
    o.budget_usd = 2.5 * worst;
    let s = tune::run(&o, &http, &tokens()).unwrap();
    assert_eq!(http.calls(), 2, "the third attempt would pass the budget");
    assert!(s.stopped_at_budget);
    assert!((s.cost_usd - 2.0 * worst).abs() < 1e-9, "${}", s.cost_usd);
    assert!(s.total_spend_usd <= o.budget_usd);
    assert_eq!(ledger_cost(dir.path(), "retry-budget"), s.cost_usd);
    assert!((s.unaccounted_usd - s.cost_usd).abs() < 1e-9);
    let first = case_lines(dir.path(), "retry-budget")
        .into_iter()
        .find(|l| l["request_sha256"].is_string())
        .unwrap();
    assert_eq!(first["attempts"], 2);
    assert_eq!(first["sent"], true);
    assert_eq!(first["status"], Value::Null);
}

#[test]
fn a_client_error_aborts_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| {
        (
            400,
            json!({"error": {"code": 400, "status": "INVALID_ARGUMENT", "message": format!("bad field in projects/{PROJECT}")}}).to_string(),
        )
    });
    let mut o = opts(dir.path(), "e", Slice::Tune);
    o.concurrency = 1;
    let s = tune::run(&o, &http, &tokens()).unwrap();
    assert_eq!(http.calls(), 1);
    let msg = s.aborted.as_deref().unwrap();
    assert!(msg.contains("HTTP 400"));
    assert!(!msg.contains(PROJECT));
    assert_eq!(
        s.reports.overall.confusion,
        s.reports.overall.confusion_engine_only
    );
    // The rejected call is still an attempt the client cannot prove was
    // free, so it is charged its worst case and shown in the record.
    let first_body = expected(Part::Tune)
        .iter()
        .find_map(|e| e.3.clone())
        .unwrap();
    let worst = worst_case_usd(first_body.len());
    assert!((s.cost_usd - worst).abs() < 1e-9, "${}", s.cost_usd);
    assert!((s.unaccounted_usd - worst).abs() < 1e-9);
    let first = case_lines(dir.path(), "e")
        .into_iter()
        .find(|l| l["request_sha256"].is_string())
        .unwrap();
    assert_eq!(first["attempts"], 1);
    assert!((first["charged_usd"].as_f64().unwrap() - worst).abs() < 1e-9);
    assert_eq!(first["status"], 400);
}

#[test]
fn saved_files_carry_no_token_or_project_id() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| {
        ok(&json!({"verdict": "ASK", "family": "none", "reason": format!("{PROJECT} {TOKEN} projects/123456789"), "lang": "en"}).to_string())
    });
    tune::run(&opts(dir.path(), "s", Slice::Tune), &http, &tokens()).unwrap();
    for f in ["run.json", "cases.jsonl", "instruction.txt"] {
        let text = std::fs::read_to_string(tune::tune_dir(dir.path()).join("s").join(f)).unwrap();
        assert!(!text.contains(PROJECT), "{f}");
        assert!(!text.contains(TOKEN), "{f}");
        assert!(!text.contains("123456789"), "{f}");
    }
    // The request itself carries the project only in the URL and header.
    let seen = http.seen.lock().unwrap();
    let (url, headers, body) = &seen[0];
    assert!(url.contains(PROJECT));
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "x-goog-user-project" && v == PROJECT)
    );
    assert!(!String::from_utf8_lossy(body).contains(PROJECT));
}

#[test]
fn a_dry_run_sends_nothing_and_matches_the_engine() {
    let dir = tempfile::tempdir().unwrap();
    let d = tune::dry_run(&opts(dir.path(), "d", Slice::Tune)).unwrap();
    let exp = expected(Part::Tune);
    assert_eq!(d.cases, exp.len());
    assert_eq!(d.to_send, exp.iter().filter(|e| e.3.is_some()).count());
    assert_eq!(
        d.reports.overall.confusion,
        d.reports.overall.confusion_engine_only
    );
    assert!(!tune::tune_dir(dir.path()).exists());
}

#[test]
fn another_thinking_level_reaches_the_body_the_hash_and_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| ok(&verdict("ASK")));
    let mut o = opts(dir.path(), "t", Slice::Tune);
    o.thinking_level = "HIGH".into();
    let s = tune::run(&o, &http, &tokens()).unwrap();
    let seen = http.seen.lock().unwrap();
    let body: Value = serde_json::from_slice(&seen[0].2).unwrap();
    assert_eq!(
        body["generationConfig"]["thinkingConfig"],
        json!({"thinkingLevel": "HIGH"})
    );
    assert_eq!(s.generation_config, tune::generation_config_with("HIGH"));
    let ins =
        std::fs::read_to_string(tune::tune_dir(dir.path()).join("t/instruction.txt")).unwrap();
    assert_eq!(s.prompt_hash, tune::prompt_hash_with(&ins, "HIGH"));
    assert_ne!(s.prompt_hash, prompt_hash(&ins));
}

#[test]
fn minimal_thinking_is_refused_before_anything_is_sent() {
    assert!(tune::check_thinking_level(tune::THINKING_LEVEL).is_ok());
    assert!(tune::check_thinking_level("LOW").is_ok());
    let err = tune::check_thinking_level("MINIMAL")
        .unwrap_err()
        .to_string();
    assert!(err.contains("MINIMAL"), "{err}");
    // A run and a dry-run at MINIMAL refuse before any token or call.
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::new(|_, _| panic!("nothing may be sent"));
    let t = tokens();
    let mut o = opts(dir.path(), "m", Slice::Tune);
    o.thinking_level = "MINIMAL".into();
    let err = tune::run(&o, &http, &t).unwrap_err().to_string();
    assert!(err.contains("MINIMAL"), "{err}");
    assert_eq!(http.calls(), 0);
    assert_eq!(t.0.load(Ordering::SeqCst), 0);
    assert!(!tune::tune_dir(dir.path()).join("m").exists());
    let err = tune::dry_run(&o).unwrap_err().to_string();
    assert!(err.contains("MINIMAL"), "{err}");
}

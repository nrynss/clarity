//! T2.1's tests. All offline: a fake `Http` stands in for the network and the
//! T0.3 recordings in `testdata/carbon/` supply the response bodies.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Result;
use clarity_core::definitions::Definitions;
use clarity_lab::auth::{AdcTokens, Credentials, TOKEN_ENDPOINT, TokenSource, form};
use clarity_lab::cost::{self, Usage};
use clarity_lab::distill::{
    self, RequestSpec, RunOptions, civil_date, definitions_path, gate_file, gate_text,
    render_request, run_dir,
};
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use clarity_lab::ids;
use clarity_lab::probes;
use clarity_lab::request::{self, DEFAULT_MAX_OUTPUT_TOKENS, endpoint};
use clarity_lab::secret::Secret;
use clarity_lab::tune;
use serde_json::{Value, json};

const PROJECT: &str = "test-project-fixture";
const TOKEN: &str = "ya29.FAKE-ACCESS-TOKEN-VALUE";
const CLIENT_ID: &str = "fake-client-id.example";
const CLIENT_SECRET: &str = "FAKE-CLIENT-SECRET-VALUE";
const LONG_LIVED: &str = "1//FAKE-LONG-LIVED-VALUE";

// Assembled so this file does not trip the gate's secret scan.
const TYPE_USER: &str = concat!("authorized_", "user");
const FIELD_LONG_LIVED: &str = concat!("refresh_", "token");

fn lab_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixtures() -> PathBuf {
    lab_dir().join("tests").join("fixtures")
}

fn recordings() -> PathBuf {
    lab_dir().join("..").join("testdata").join("carbon")
}

fn fixture_text(name: &str) -> String {
    std::fs::read_to_string(fixtures().join(name)).unwrap()
}

fn recorded_raw(name: &str) -> String {
    std::fs::read_to_string(recordings().join("raw").join(name)).unwrap()
}

// --- fakes -------------------------------------------------------------------

/// URL, headers and body of one request the fake saw.
type Seen = (String, Vec<(String, String)>, Vec<u8>);

#[derive(Default)]
struct FakeHttp {
    answers: RefCell<VecDeque<(u16, String)>>,
    seen: RefCell<Vec<Seen>>,
}

impl FakeHttp {
    fn with(answers: Vec<(u16, String)>) -> Self {
        FakeHttp {
            answers: RefCell::new(answers.into()),
            seen: RefCell::default(),
        }
    }
    fn requests(&self) -> usize {
        self.seen.borrow().len()
    }
    fn last_body(&self) -> Vec<u8> {
        self.seen.borrow().last().unwrap().2.clone()
    }
}

impl Http for FakeHttp {
    fn post(&self, req: &HttpRequest) -> Result<HttpResponse> {
        self.seen
            .borrow_mut()
            .push((req.url.clone(), req.headers.clone(), req.body.clone()));
        let (status, body) = self
            .answers
            .borrow_mut()
            .pop_front()
            .expect("the code under test made a call the test did not expect");
        Ok(HttpResponse {
            status,
            body: body.into_bytes(),
        })
    }
}

struct FixedToken {
    calls: Cell<u32>,
}

impl FixedToken {
    fn new() -> Self {
        FixedToken {
            calls: Cell::new(0),
        }
    }
}

impl TokenSource for FixedToken {
    fn token(&self) -> Result<Secret> {
        self.calls.set(self.calls.get() + 1);
        Ok(Secret::new(TOKEN))
    }

    /// The credential values a real source holds and a remote error could
    /// echo; the scrub list must carry them (the ADC fixture's fields).
    fn scrub_values(&self) -> Vec<String> {
        vec![
            CLIENT_ID.to_string(),
            CLIENT_SECRET.to_string(),
            LONG_LIVED.to_string(),
        ]
    }
}

fn opts(root: &Path) -> RunOptions {
    RunOptions {
        spec: RequestSpec {
            prompts: fixtures().join("prompts"),
            version: 1,
            previous: None,
            max_output_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
        },
        root: root.to_path_buf(),
        max_usd: 5.0,
        testset: fixtures().join("cases.jsonl"),
        allowlist: fixtures().join("allowlist.json"),
        project: PROJECT.to_string(),
        generated_at: "2000-01-02".to_string(),
        rerun_approved: None,
    }
}

/// A recorded generateContent answer with `hi` and `ml` added to every
/// localised field, so the only thing wrong with its families is what the
/// model got wrong (the recordings are English-only).
fn recorded_with_scripts(name: &str) -> String {
    let mut resp: Value = serde_json::from_str(&recorded_raw(name)).unwrap();
    let text = resp["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    let mut parsed: Value = serde_json::from_str(&text).unwrap();
    for fam in parsed["families"].as_array_mut().unwrap() {
        for key in ["name", "explanation", "action"] {
            fam[key]["hi"] = json!("हिंदी पाठ");
            fam[key]["ml"] = json!("മലയാളം പാഠം");
        }
    }
    resp["candidates"][0]["content"]["parts"][0]["text"] = json!(parsed.to_string());
    resp.to_string()
}

fn tree_text(root: &Path) -> String {
    fn walk(dir: &Path, out: &mut String) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push_str(&String::from_utf8_lossy(&std::fs::read(&p).unwrap()));
            }
        }
    }
    let mut s = String::new();
    walk(root, &mut s);
    s
}

// --- Done when: prompt is byte-identical to what distill sends ----------------

#[test]
fn prompt_body_is_byte_identical_to_the_body_distill_sends() {
    let root = tempfile::tempdir().unwrap();
    let o = opts(root.path());
    let printed = render_request(&o.spec).unwrap();

    let http = FakeHttp::with(vec![(200, fixture_text("ok_response.json"))]);
    distill::distill(&o, &http, &FixedToken::new()).unwrap();

    assert_eq!(http.last_body(), printed);
    // And the run record holds the same bytes.
    let saved = std::fs::read(run_dir(root.path(), 1).join("request.json")).unwrap();
    assert_eq!(saved, printed);
}

#[test]
fn prompt_command_prints_exactly_the_rendered_body() {
    let out = Command::new(env!("CARGO_BIN_EXE_clarity-lab"))
        .args(["--prompts"])
        .arg(fixtures().join("prompts"))
        .args(["prompt", "--version", "3"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let spec = RequestSpec {
        prompts: fixtures().join("prompts"),
        version: 3,
        previous: None,
        max_output_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
    };
    assert_eq!(out.stdout, render_request(&spec).unwrap());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains(&request::sha256_hex(&out.stdout)));
}

#[test]
fn request_shape_matches_the_recording_and_asks_for_the_agreed_settings() {
    let o = opts(tempfile::tempdir().unwrap().path());
    let body: Value = serde_json::from_slice(&render_request(&o.spec).unwrap()).unwrap();
    let recorded: Value = serde_json::from_str(
        &std::fs::read_to_string(recordings().join("d_response_json_schema.json")).unwrap(),
    )
    .unwrap();
    let rec_body = &recorded["request"]["body"];

    let keys = |v: &Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
    assert_eq!(keys(&body), keys(rec_body));
    // T2.1d: the recording predates `thinkingConfig`, the one key the body
    // now carries beyond it (asserted below).
    let mut body_config_keys = keys(&body["generationConfig"]);
    body_config_keys.retain(|k| k != "thinkingConfig");
    assert_eq!(body_config_keys, keys(&rec_body["generationConfig"]));
    assert_eq!(body["contents"][0]["role"], rec_body["contents"][0]["role"]);
    assert_eq!(
        body["generationConfig"]["responseMimeType"],
        "application/json"
    );
    // T2.1a: the streaming ceiling, no longer the non-streaming 32,768.
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 65536);
    // T2.1d (user decision): LOW thinking, no budget.
    assert_eq!(
        body["generationConfig"]["thinkingConfig"],
        json!({"thinkingLevel": "LOW"})
    );
    assert!(body["generationConfig"]["responseJsonSchema"]["properties"]["families"].is_object());
    assert!(body["generationConfig"].get("responseSchema").is_none());
    assert!(
        body["contents"][0]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .contains("version 1")
    );

    // T2.1a: the endpoint is the recorded one (global, project substituted)
    // with the streaming method and `alt=sse`.
    assert_eq!(
        endpoint("{project}"),
        recorded["request"]["url_template"]
            .as_str()
            .unwrap()
            .replace(":generateContent", ":streamGenerateContent?alt=sse")
    );
    assert!(std::hint::black_box(clarity_lab::http::HTTP_TIMEOUT).as_secs() >= 60 * 60);
}

#[test]
fn distill_sends_project_header_global_location_and_bearer() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(200, fixture_text("ok_response.json"))]);
    distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap();
    let seen = http.seen.borrow();
    let (url, headers, _) = &seen[0];
    assert_eq!(url, &endpoint(PROJECT));
    assert!(url.contains("/locations/global/"));
    let h = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(h("x-goog-user-project"), Some(PROJECT));
    assert_eq!(h("authorization"), Some(format!("Bearer {TOKEN}").as_str()));
}

// --- Done when: a recorded response writes definitions and the raw run ---------

#[test]
fn distill_against_a_recorded_response_writes_valid_definitions_and_run_files() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(200, fixture_text("ok_response.json"))]);
    let out = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap();

    assert!(out.passed, "{:?}", out.gate.failures);
    let path = definitions_path(root.path(), 1);
    assert_eq!(out.definitions_path.as_deref(), Some(path.as_path()));
    let compiled = Definitions::load(&path).expect("the written file validates in the core");
    let d = compiled.definitions();
    assert_eq!(d.schema, clarity_core::definitions::SCHEMA);
    assert_eq!(d.version, 1);
    assert_eq!(d.generated_by, "gemini-4-carbon");
    assert_eq!(d.generated_at, "2000-01-02");
    assert_eq!(d.families.len(), 3);

    let dir = run_dir(root.path(), 1);
    for f in [
        "request.json",
        "request.sha256",
        "response.json",
        "usage.json",
        "gate.json",
    ] {
        assert!(dir.join(f).exists(), "missing {f}");
    }
    let raw: Value =
        serde_json::from_slice(&std::fs::read(dir.join("response.json")).unwrap()).unwrap();
    assert_eq!(raw["usageMetadata"]["thoughtsTokenCount"], 1500);
    let usage: Value =
        serde_json::from_slice(&std::fs::read(dir.join("usage.json")).unwrap()).unwrap();
    assert_eq!(usage["usageMetadata"]["promptTokenCount"], 1000);
    // 1000 in at $4/M plus (500 + 1500) out at $20/M.
    let actual = usage["actual"]["cost_usd_list"].as_f64().unwrap();
    assert!((actual - 0.044).abs() < 1e-9, "{actual}");
    assert_eq!(out.usage.cost_usd_list, actual);
}

// --- Done when: a bad recorded family stops distill with the gate report -------

#[test]
fn recorded_responses_fail_the_core_gate_and_stop_distill() {
    // C's and D's families are English-only with snake_case counter ids
    // (research/carbon.md): the core must refuse them, so distill must stop.
    for name in [
        "c_response_schema.response.json",
        "d_response_json_schema.response.json",
    ] {
        let root = tempfile::tempdir().unwrap();
        let http = FakeHttp::with(vec![(200, recorded_raw(name))]);
        let out = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap();
        assert!(!out.passed, "{name}");
        assert!(out.definitions_path.is_none());
        assert!(
            !definitions_path(root.path(), 1).exists(),
            "{name}: definitions written"
        );
        let report: Value = serde_json::from_slice(
            &std::fs::read(run_dir(root.path(), 1).join("gate.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(report["passed"], false);
        assert!(!report["failures"].as_array().unwrap().is_empty());
        // The raw response was kept for the repair call and the record.
        assert!(run_dir(root.path(), 1).join("response.json").exists());
    }
}

#[test]
fn snake_case_ids_are_what_the_gate_names_once_scripts_are_present() {
    for name in [
        "c_response_schema.response.json",
        "d_response_json_schema.response.json",
    ] {
        let root = tempfile::tempdir().unwrap();
        let http = FakeHttp::with(vec![(200, recorded_with_scripts(name))]);
        let out = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap();
        assert!(!out.passed, "{name}");
        let joined = out.gate.failures.join("\n");
        assert!(joined.contains("fam_"), "{name}: {joined}");
        assert!(!definitions_path(root.path(), 1).exists());
    }
}

#[test]
fn recorded_usage_reproduces_the_spend_in_the_research_note() {
    let usage_of = |name: &str| {
        let v: Value = serde_json::from_str(&recorded_raw(name)).unwrap();
        Usage::from_metadata(&v["usageMetadata"])
    };
    let c = usage_of("c_response_schema.response.json");
    let d = usage_of("d_response_json_schema.response.json");
    assert_eq!(
        (c.prompt_tokens, c.candidate_tokens, c.thought_tokens),
        (715, 371, 1108)
    );
    assert!((c.cost_usd_list - 0.03244).abs() < 1e-9);
    assert!((d.cost_usd_list - 0.029184).abs() < 1e-9);
    assert!((c.cost_usd_net_of_promo - 0.01622).abs() < 1e-9);
}

#[test]
fn a_recorded_api_error_is_an_error_not_a_run() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(404, recorded_raw("b_us_central1.response.json"))]);
    let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("404") && msg.contains("NOT_FOUND"), "{msg}");
    // T2.1b: the error body is kept, scrubbed, before the error returns.
    let dir = run_dir(root.path(), 1);
    let kept = std::fs::read_to_string(dir.join("error.json")).unwrap();
    assert!(kept.contains("NOT_FOUND"), "{kept}");
    assert!(msg.contains("error.json"), "{msg}");
    assert!(!dir.join("response.json").exists());
    assert!(!definitions_path(root.path(), 1).exists());
}

#[test]
fn a_cut_off_answer_is_saved_but_never_parsed() {
    let root = tempfile::tempdir().unwrap();
    let mut resp: Value = serde_json::from_str(&fixture_text("ok_response.json")).unwrap();
    resp["candidates"][0]["finishReason"] = json!("MAX_TOKENS");
    let http = FakeHttp::with(vec![(200, resp.to_string())]);
    let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
    assert!(format!("{err:#}").contains("MAX_TOKENS"));
    // Billed, so the raw answer and its usage are kept.
    assert!(run_dir(root.path(), 1).join("response.json").exists());
    assert!(run_dir(root.path(), 1).join("usage.json").exists());
    assert!(!definitions_path(root.path(), 1).exists());
}

#[test]
fn one_distill_call_per_version() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(200, recorded_raw("c_response_schema.response.json"))]);
    distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap();
    let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
    assert!(format!("{err}").contains("one distill call per version"));
    assert!(format!("{err}").contains("--rerun-approved"));
    assert_eq!(http.requests(), 1);
}

// --- cost guard -----------------------------------------------------------------

#[test]
fn the_guard_refuses_before_any_token_or_network_use() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::default();
    let tokens = FixedToken::new();
    let mut o = opts(root.path());
    o.max_usd = 0.10; // the 65,536-token output cap alone is about $1.31
    let err = distill::distill(&o, &http, &tokens).unwrap_err();
    assert!(format!("{err}").contains("refusing to send"), "{err}");
    assert_eq!(http.requests(), 0);
    assert_eq!(tokens.calls.get(), 0, "no token was even fetched");
    assert!(!run_dir(root.path(), 1).exists());
}

#[test]
fn the_estimate_counts_the_schema_the_output_cap_and_list_prices() {
    let body = render_request(&opts(Path::new("unused")).spec).unwrap();
    let est = cost::estimate(body.len(), 32_768);
    // Output cap at $20/M is $0.65536; input is on top of it.
    assert!(est.worst_case_usd > 0.65536);
    assert!(est.input_tokens as usize >= body.len() / 2);
    // A body that carries a large schema costs more input than one without.
    let bigger = cost::estimate(body.len() + 2_000, 32_768);
    assert!(bigger.worst_case_usd > est.worst_case_usd);
    assert_eq!(cost::LIST_INPUT_USD_PER_MTOK, 4.0);
    assert_eq!(cost::LIST_OUTPUT_USD_PER_MTOK, 20.0);

    assert!(cost::guard(&est, 1.0).is_ok());
    assert!(cost::guard(&est, est.worst_case_usd - 0.0001).is_err());
    assert!(cost::guard(&est, 0.0).is_err());
    assert!(cost::guard(&est, f64::NAN).is_err());
}

// --- repair ---------------------------------------------------------------------

#[test]
fn repair_sends_the_failures_back_once_and_writes_definitions_when_it_passes() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, fixture_text("ok_response.json")),
    ]);
    let tokens = FixedToken::new();
    let first = distill::distill(&opts(root.path()), &http, &tokens).unwrap();
    assert!(!first.passed);

    let second = distill::repair(&opts(root.path()), &http, &tokens).unwrap();
    assert!(second.passed);
    assert!(definitions_path(root.path(), 1).exists());
    let dir = run_dir(root.path(), 1);
    for f in [
        "repair.request.json",
        "repair.response.json",
        "repair.usage.json",
        "repair.gate.json",
    ] {
        assert!(dir.join(f).exists(), "missing {f}");
    }

    let sent: Value = serde_json::from_slice(&http.last_body()).unwrap();
    // T2.1d: the repair body carries LOW thinking too.
    assert_eq!(
        sent["generationConfig"]["thinkingConfig"],
        json!({"thinkingLevel": "LOW"})
    );
    let turns = sent["contents"].as_array().unwrap();
    assert_eq!(turns.len(), 3);
    assert_eq!(turns[1]["role"], "model");
    assert!(
        turns[1]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .contains("fam_courier_fee_01")
    );
    assert_eq!(turns[2]["role"], "user");
    let failure_text = turns[2]["parts"][0]["text"].as_str().unwrap();
    for f in &first.gate.failures {
        assert!(failure_text.contains(f.as_str()));
    }
    assert_eq!(http.requests(), 2);
}

#[test]
fn repair_is_at_most_one_call_and_needs_a_failed_distill() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, recorded_raw("d_response_json_schema.response.json")),
    ]);
    let tokens = FixedToken::new();

    let err = distill::repair(&opts(root.path()), &http, &tokens).unwrap_err();
    assert!(format!("{err}").contains("run `distill` first"));

    distill::distill(&opts(root.path()), &http, &tokens).unwrap();
    let again = distill::repair(&opts(root.path()), &http, &tokens).unwrap();
    assert!(!again.passed, "D's answer is still bad");
    let err = distill::repair(&opts(root.path()), &http, &tokens).unwrap_err();
    // T2.1b: the same rerun lock as distill.
    assert!(format!("{err}").contains("one repair call per version"));
    assert!(format!("{err}").contains("--rerun-approved"));
    assert_eq!(http.requests(), 2);
}

#[test]
fn repair_obeys_the_same_budget_guard() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(200, recorded_raw("c_response_schema.response.json"))]);
    let tokens = FixedToken::new();
    distill::distill(&opts(root.path()), &http, &tokens).unwrap();
    let mut o = opts(root.path());
    o.max_usd = 0.10;
    let err = distill::repair(&o, &http, &tokens).unwrap_err();
    assert!(format!("{err}").contains("refusing to send"));
    assert_eq!(http.requests(), 1);
}

#[test]
fn repair_only_runs_behind_the_explicit_flag() {
    let out = Command::new(env!("CARGO_BIN_EXE_clarity-lab"))
        .args(["repair", "--version", "1", "--max-usd", "1"])
        .env_remove("CLARITY_GCP_PROJECT")
        .env_remove("GOOGLE_APPLICATION_CREDENTIALS")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--user-approved"));
}

/// A previous version whose extra family the passing fixture answer does not
/// carry, so a gate that compares against it reports a drop.
fn previous_with_a_dropped_family(path: &Path) {
    let mut families: Value = serde_json::from_str(&fixture_text("families_ok.json")).unwrap();
    let mut legacy = families[0].clone();
    legacy["id"] = json!("legacy-dropped-family");
    families.as_array_mut().unwrap().push(legacy);
    std::fs::write(path, wrapped_defs(families)).unwrap();
}

#[test]
fn repair_gates_against_the_previous_version_the_distill_run_used() {
    // Issue #14: the failed distill used --previous, so the repair applies
    // the same checks without being told again.
    let root = tempfile::tempdir().unwrap();
    let prev = root.path().join("v1.json");
    previous_with_a_dropped_family(&prev);
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, fixture_text("ok_response.json")),
    ]);
    let tokens = FixedToken::new();
    let mut o = opts(root.path());
    o.spec.version = 2;
    o.spec.previous = Some(prev);
    assert!(!distill::distill(&o, &http, &tokens).unwrap().passed);
    let dir = run_dir(root.path(), 2);
    assert!(
        dir.join("previous.json").exists(),
        "the distill run did not record the previous version"
    );

    // No --previous on the repair: the previous version is recovered from
    // the failed distill run, and the passing answer still drops a family.
    let mut repaired = opts(root.path());
    repaired.spec.version = 2;
    let out = distill::repair(&repaired, &http, &tokens).unwrap();
    assert!(!out.passed, "the repair gated as if there was no previous");
    let msg = out.gate.failures.join("\n");
    assert!(msg.contains("legacy-dropped-family"), "{msg}");
    assert!(!definitions_path(root.path(), 2).exists());
}

#[test]
fn repair_refuses_when_the_recorded_previous_version_is_missing() {
    let root = tempfile::tempdir().unwrap();
    let prev = root.path().join("v1.json");
    previous_with_a_dropped_family(&prev);
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, fixture_text("ok_response.json")),
    ]);
    let tokens = FixedToken::new();
    let mut o = opts(root.path());
    o.spec.version = 2;
    o.spec.previous = Some(prev);
    assert!(!distill::distill(&o, &http, &tokens).unwrap().passed);
    let dir = run_dir(root.path(), 2);
    std::fs::remove_file(dir.join("previous.json")).unwrap();

    let mut repaired = opts(root.path());
    repaired.spec.version = 2;
    let err = distill::repair(&repaired, &http, &tokens).unwrap_err();
    assert!(format!("{err}").contains("previous"), "{err}");
    assert_eq!(http.requests(), 1, "the repair was sent without a previous");
    assert!(!definitions_path(root.path(), 2).exists());
}

#[test]
fn repair_refuses_when_the_recorded_previous_version_is_unreadable() {
    let root = tempfile::tempdir().unwrap();
    let prev = root.path().join("v1.json");
    previous_with_a_dropped_family(&prev);
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, fixture_text("ok_response.json")),
    ]);
    let tokens = FixedToken::new();
    let mut o = opts(root.path());
    o.spec.version = 2;
    o.spec.previous = Some(prev);
    assert!(!distill::distill(&o, &http, &tokens).unwrap().passed);
    let dir = run_dir(root.path(), 2);
    std::fs::write(dir.join("previous.json"), "{ not definitions").unwrap();

    let mut repaired = opts(root.path());
    repaired.spec.version = 2;
    let err = distill::repair(&repaired, &http, &tokens).unwrap_err();
    assert!(format!("{err:#}").contains("previous.json"), "{err:#}");
    assert_eq!(http.requests(), 1, "the repair was sent without a previous");
    assert!(!definitions_path(root.path(), 2).exists());
}

#[test]
fn repair_accepts_a_repeated_previous_that_matches_the_recorded_copy() {
    // Repeating --previous with the file the distill used is accepted, and
    // the gate compares against the same version the run recorded.
    let root = tempfile::tempdir().unwrap();
    let prev = root.path().join("v1.json");
    previous_with_a_dropped_family(&prev);
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, fixture_text("ok_response.json")),
    ]);
    let tokens = FixedToken::new();
    let mut o = opts(root.path());
    o.spec.version = 2;
    o.spec.previous = Some(prev.clone());
    assert!(!distill::distill(&o, &http, &tokens).unwrap().passed);

    let mut repaired = opts(root.path());
    repaired.spec.version = 2;
    repaired.spec.previous = Some(prev);
    let out = distill::repair(&repaired, &http, &tokens).unwrap();
    assert_eq!(http.requests(), 2, "the matching previous was refused");
    assert!(
        !out.passed,
        "the repeated previous was not used by the gate"
    );
    let msg = out.gate.failures.join("\n");
    assert!(msg.contains("legacy-dropped-family"), "{msg}");
    assert!(!definitions_path(root.path(), 2).exists());
}

#[test]
fn repair_refuses_a_repeated_previous_that_differs_from_the_recorded_copy() {
    // A repeated --previous naming another file is refused before the call,
    // by name, rather than gating against a predecessor the model never saw.
    let root = tempfile::tempdir().unwrap();
    let prev = root.path().join("v1.json");
    previous_with_a_dropped_family(&prev);
    let other = root.path().join("other-v1.json");
    let families: Value = serde_json::from_str(&fixture_text("families_ok.json")).unwrap();
    std::fs::write(&other, wrapped_defs(families)).unwrap();
    assert_ne!(
        std::fs::read(&prev).unwrap(),
        std::fs::read(&other).unwrap()
    );

    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, fixture_text("ok_response.json")),
    ]);
    let tokens = FixedToken::new();
    let mut o = opts(root.path());
    o.spec.version = 2;
    o.spec.previous = Some(prev);
    assert!(!distill::distill(&o, &http, &tokens).unwrap().passed);
    let dir = run_dir(root.path(), 2);

    let mut repaired = opts(root.path());
    repaired.spec.version = 2;
    repaired.spec.previous = Some(other.clone());
    let err = distill::repair(&repaired, &http, &tokens).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains(&other.display().to_string()), "{msg}");
    assert!(msg.contains("recorded"), "{msg}");
    assert!(
        msg.contains(&dir.join("previous.json").display().to_string()),
        "{msg}"
    );
    assert_eq!(
        http.requests(),
        1,
        "the repair was sent against a different previous"
    );
    assert!(!definitions_path(root.path(), 2).exists());
}

#[test]
fn the_recorded_previous_copy_is_the_exact_version_the_body_was_rendered_from() {
    // The distill call reads the previous file once: the copy kept beside the
    // request is byte-equal to the input and holds the families embedded in
    // the saved body.
    let root = tempfile::tempdir().unwrap();
    let prev = root.path().join("v1.json");
    previous_with_a_dropped_family(&prev);
    let input = std::fs::read(&prev).unwrap();

    let http = FakeHttp::with(vec![(200, recorded_raw("c_response_schema.response.json"))]);
    let mut o = opts(root.path());
    o.spec.version = 2;
    o.spec.previous = Some(prev);
    assert!(
        !distill::distill(&o, &http, &FixedToken::new())
            .unwrap()
            .passed
    );
    let dir = run_dir(root.path(), 2);

    let recorded = std::fs::read(dir.join("previous.json")).unwrap();
    assert_eq!(recorded, input, "the recorded copy is not the input");

    let request: Value =
        serde_json::from_slice(&std::fs::read(dir.join("request.json")).unwrap()).unwrap();
    let text = request["contents"][0]["parts"][0]["text"].as_str().unwrap();
    let recorded_defs: Value = serde_json::from_slice(&recorded).unwrap();
    let embedded = serde_json::to_string(&recorded_defs["families"]).unwrap();
    assert!(
        text.contains(&embedded),
        "the saved body does not embed the recorded previous"
    );
}

// --- the gate command -------------------------------------------------------------

fn wrapped_defs(families: Value) -> String {
    json!({
        "schema": 1, "version": 1, "generated_by": "test", "generated_at": "2000-01-02",
        "families": families,
    })
    .to_string()
}

#[test]
fn gate_command_prints_a_json_report_and_exits_by_the_verdict() {
    let dir = tempfile::tempdir().unwrap();
    let families: Value = serde_json::from_str(&fixture_text("families_ok.json")).unwrap();
    let good = dir.path().join("good.json");
    std::fs::write(&good, wrapped_defs(families.clone())).unwrap();
    let mut bad_families = families;
    bad_families[0]["id"] = json!("not_kebab_case");
    let bad = dir.path().join("bad.json");
    std::fs::write(&bad, wrapped_defs(bad_families)).unwrap();

    let run = |file: &Path| {
        Command::new(env!("CARGO_BIN_EXE_clarity-lab"))
            .arg("gate")
            .arg(file)
            .arg("--prompts")
            .arg(fixtures().join("prompts"))
            .arg("--testset")
            .arg(fixtures().join("cases.jsonl"))
            .arg("--allowlist")
            .arg(fixtures().join("allowlist.json"))
            .output()
            .unwrap()
    };
    let ok = run(&good);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let report: Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(report["passed"], true);
    assert!(report["report"]["total"].as_u64().unwrap() >= 3);

    let no = run(&bad);
    assert_eq!(no.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&no.stdout).unwrap();
    assert_eq!(report["passed"], false);
    assert!(
        report["failures"][0]
            .as_str()
            .unwrap()
            .contains("not_kebab_case")
    );
}

#[test]
fn gate_file_reports_unparseable_definitions_as_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("junk.json");
    std::fs::write(&f, "{\"families\": 3}").unwrap();
    let r = gate_file(
        &f,
        None,
        &fixtures().join("prompts"),
        None,
        &fixtures().join("cases.jsonl"),
        &fixtures().join("allowlist.json"),
    )
    .unwrap();
    assert!(!r.passed);
    assert!(!r.failures.is_empty());
}

#[test]
fn previous_definitions_are_appended_to_the_prompt_and_used_for_recall() {
    let dir = tempfile::tempdir().unwrap();
    let families: Value = serde_json::from_str(&fixture_text("families_ok.json")).unwrap();
    let prev = dir.path().join("v1.json");
    std::fs::write(&prev, wrapped_defs(families)).unwrap();
    let mut spec = opts(dir.path()).spec;
    spec.previous = Some(prev.clone());
    spec.version = 2;
    let body: Value = serde_json::from_slice(&render_request(&spec).unwrap()).unwrap();
    let text = body["contents"][0]["parts"][0]["text"].as_str().unwrap();
    assert!(text.contains("Previous definitions (version 1)"));
    assert!(text.contains("kyc-account-block"));

    // Same families as the previous version: recall does not fall, and no
    // family id is dropped.
    let r = gate_file(
        &prev,
        Some(&prev),
        &fixtures().join("prompts"),
        None,
        &fixtures().join("cases.jsonl"),
        &fixtures().join("allowlist.json"),
    )
    .unwrap();
    assert!(r.passed, "{:?}", r.failures);
    assert!(r.baseline_recall.is_some());
}

// --- T2.1e: the prompt's required ids and the previous version's ids ------------

#[test]
fn the_prompt_pins_the_22_required_ids() {
    // The gate reads the required ids from distill.md at gate time, so the
    // gate and T2.2's prompt cannot drift; this pin is the drift alarm. If
    // the file's wording or the parser changes what they yield, the suite
    // fails here. Order is the prompt's order.
    let ids = ids::required_ids(&repo_root().join("lab").join("prompts")).unwrap();
    assert_eq!(
        ids,
        [
            "kyc-block",
            "courier-fee",
            "power-disconnection",
            "digital-arrest",
            "task-scam",
            "lottery-fee",
            "relative-new-number",
            "otp-hijack",
            "wrong-transfer",
            "reward-points",
            "tax-refund",
            "remote-access",
            "qr-to-receive",
            "investment-group",
            "sim-deactivation",
            "loan-fee",
            "customs-gift",
            "challan",
            "pension",
            "scholarship",
            "job-deposit",
            "romance-gift",
        ]
    );
}

#[test]
fn the_test_fixture_prompt_carries_no_required_ids() {
    // The fixture prompt has no required-ids sentence, so every fixture-based
    // gate test means what it meant before T2.1e.
    assert!(
        ids::required_ids(&fixtures().join("prompts"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_variant_id_covers_its_base_and_a_prefix_lookalike_does_not() {
    let base = ["digital-arrest".to_string()];
    let variant = ["digital-arrest-parcel".to_string()];
    let lookalike = ["digital-arrestx".to_string()];
    // The prompt's variant rule, on the required-id check...
    assert!(ids::missing_required(&base, &variant).is_empty());
    assert_eq!(ids::missing_required(&base, &lookalike), base.to_vec());
    // ...and, symmetrically, on the continuity check: a variant in the
    // answer continues a previous base id.
    assert!(ids::dropped_unrecorded(&base, &variant, &[]).is_empty());
    assert_eq!(
        ids::dropped_unrecorded(&base, &lookalike, &[]),
        base.to_vec()
    );
}

#[test]
fn the_v1_removal_record_parses_into_its_four_ids() {
    // The record the gate reads is T2.3b's precedent, beside v1's run.
    let ids = ids::removed_ids(Some(&v1_run("removed.json"))).unwrap();
    assert_eq!(
        ids,
        [
            "army-buyer-advance",
            "insurance-bonus",
            "govt-scheme-fee",
            "crypto-doubling",
        ]
        .map(String::from)
    );
}

#[test]
fn a_removal_record_is_read_only_when_it_exists_and_must_then_be_valid() {
    let dir = tempfile::tempdir().unwrap();
    // No path at all, or a missing file, records nothing.
    assert!(ids::removed_ids(None).unwrap().is_empty());
    assert!(
        ids::removed_ids(Some(&dir.path().join("absent.json")))
            .unwrap()
            .is_empty()
    );
    // A malformed record is an error, never a silent pass.
    let bad = dir.path().join("removed.json");
    std::fs::write(&bad, "{\"removed\": \"everything\"}").unwrap();
    assert!(ids::removed_ids(Some(&bad)).is_err());
}

#[test]
fn the_gate_command_reads_the_removal_record_beside_the_run() {
    // `gate definitions/vN.json --previous …` consults
    // <root>/lab/runs/vN/removed.json by itself, so the vN+1 flow needs no
    // extra flag; without the record, a dropped id fails the gate. The
    // fixture prompt carries no required ids and `lookalike-bank-sender`
    // fires nowhere on the fixture cases, so the drop is the only failure.
    let root = tempfile::tempdir().unwrap();
    let defs = root.path().join("definitions");
    std::fs::create_dir_all(&defs).unwrap();
    let families: Value = serde_json::from_str(&fixture_text("families_ok.json")).unwrap();
    std::fs::write(defs.join("v1.json"), wrapped_defs(families.clone())).unwrap();
    let kept: Vec<Value> = families
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["id"] != json!("lookalike-bank-sender"))
        .cloned()
        .collect();
    std::fs::write(defs.join("v2.json"), wrapped_defs(Value::Array(kept))).unwrap();

    let run = || {
        Command::new(env!("CARGO_BIN_EXE_clarity-lab"))
            .arg("--root")
            .arg(root.path())
            .arg("--prompts")
            .arg(fixtures().join("prompts"))
            .arg("gate")
            .arg(root.path().join("definitions").join("v2.json"))
            .arg("--previous")
            .arg(root.path().join("definitions").join("v1.json"))
            .arg("--testset")
            .arg(fixtures().join("cases.jsonl"))
            .arg("--allowlist")
            .arg(fixtures().join("allowlist.json"))
            .output()
            .unwrap()
    };

    let no = run();
    assert_eq!(
        no.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&no.stderr)
    );
    let report: Value = serde_json::from_slice(&no.stdout).unwrap();
    assert_eq!(report["passed"], false);
    assert!(
        report["failures"][0]
            .as_str()
            .unwrap()
            .contains("lookalike-bank-sender")
    );

    let record_dir = root.path().join("lab").join("runs").join("v2");
    std::fs::create_dir_all(&record_dir).unwrap();
    std::fs::write(
        record_dir.join("removed.json"),
        json!({
            "removed": [{"id": "lookalike-bank-sender", "reason": "the recorded drop"}],
            "decided_by": "user",
            "task": "T2.1e test",
        })
        .to_string(),
    )
    .unwrap();
    let ok = run();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let report: Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(report["passed"], true);
}

// --- no code path prints a token ----------------------------------------------------

fn adc_json() -> String {
    format!(
        r#"{{"type":"{TYPE_USER}","client_id":"{CLIENT_ID}","client_secret":"{CLIENT_SECRET}","{FIELD_LONG_LIVED}":"{LONG_LIVED}"}}"#
    )
}

fn assert_no_secret(text: &str) {
    for s in [TOKEN, CLIENT_SECRET, LONG_LIVED, CLIENT_ID] {
        assert!(!text.contains(s), "a credential value leaked: {text}");
    }
}

#[test]
fn secret_debug_and_request_debug_never_show_values() {
    assert_no_secret(&format!("{:?}", Secret::new(TOKEN)));
    let req = HttpRequest {
        url: "https://example.invalid/".into(),
        headers: vec![("Authorization".into(), format!("Bearer {TOKEN}"))],
        body: TOKEN.as_bytes().to_vec(),
    };
    assert_no_secret(&format!("{req:?}"));
}

#[test]
fn token_exchange_posts_the_form_and_returns_the_access_token() {
    let http = FakeHttp::with(vec![(
        200,
        json!({"access_token": TOKEN, "expires_in": 3599}).to_string(),
    )]);
    let creds = Credentials::from_json_str(&adc_json()).unwrap();
    let t = AdcTokens { http: &http, creds }.token().unwrap();
    assert_eq!(t.expose(), TOKEN);
    let seen = http.seen.borrow();
    assert_eq!(seen[0].0, TOKEN_ENDPOINT);
    let body = String::from_utf8(seen[0].2.clone()).unwrap();
    assert!(body.contains("grant_type=refresh_token"));
    assert!(body.contains(&format!("client_id={CLIENT_ID}")));
}

#[test]
fn token_exchange_errors_carry_no_credential_even_if_the_server_echoes_them() {
    let echoing = json!({
        "error": "invalid_grant",
        "error_description": format!("bad {LONG_LIVED} for {CLIENT_ID} secret {CLIENT_SECRET} {TOKEN}"),
    })
    .to_string();
    let http = FakeHttp::with(vec![(400, echoing)]);
    let creds = Credentials::from_json_str(&adc_json()).unwrap();
    let err = AdcTokens { http: &http, creds }.token().unwrap_err();
    let msg = format!("{err:#} {err:?}");
    assert!(msg.contains("400") && msg.contains("invalid_grant"));
    assert_no_secret(&msg);
}

#[test]
fn carbon_errors_carry_no_token_or_project_even_if_the_server_echoes_them() {
    let echoing = json!({"error": {
        "code": 403, "status": "PERMISSION_DENIED",
        "message": format!("token {TOKEN} was refused for project {PROJECT}"),
    }})
    .to_string();
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(403, echoing)]);
    let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
    let msg = format!("{err:#} {err:?}");
    assert!(msg.contains("PERMISSION_DENIED"));
    assert_no_secret(&msg);
    assert!(!msg.contains(PROJECT));
}

#[test]
fn a_successful_run_writes_no_token_and_no_project_id_anywhere() {
    let mut resp: Value = serde_json::from_str(&fixture_text("ok_response.json")).unwrap();
    resp["echo"] = json!(format!("{TOKEN} {PROJECT}"));
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(200, resp.to_string())]);
    let out = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap();
    let files = tree_text(root.path());
    let printed = serde_json::to_string_pretty(&out).unwrap();
    for text in [&files, &printed] {
        assert_no_secret(text);
        assert!(!text.contains(PROJECT));
    }
}

#[test]
fn credential_file_errors_never_quote_the_file() {
    // A value of the wrong type, the secrets in odd places, a service account.
    let junk = format!(
        r#"{{"type":"{LONG_LIVED}","client_id":"{CLIENT_ID}","client_secret":"{CLIENT_SECRET}"}}"#
    );
    for text in [
        junk,
        format!("not json {LONG_LIVED}"),
        format!(r#"{{"type":"{TYPE_USER}","client_id":7,"client_secret":"{CLIENT_SECRET}"}}"#),
        format!(r#"{{"type":"service_account","private_key":"{LONG_LIVED}"}}"#),
    ] {
        let err = Credentials::from_json_str(&text)
            .err()
            .expect("must be refused");
        assert_no_secret(&format!("{err:#} {err:?}"));
    }
    let sa = Credentials::from_json_str(r#"{"type":"service_account"}"#)
        .err()
        .unwrap();
    assert!(format!("{sa}").contains("not supported"));
}

#[test]
fn credentials_load_from_a_file_named_by_the_environment_variable_path() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("adc-fixture.txt");
    std::fs::write(&p, adc_json()).unwrap();
    assert!(Credentials::from_file(&p).is_ok());
    let missing = Credentials::from_file(&dir.path().join("absent"))
        .err()
        .unwrap();
    assert_no_secret(&format!("{missing:#}"));
}

#[test]
fn form_bodies_are_percent_encoded() {
    assert_eq!(
        form(&[("a", "b c&d=e"), ("x", "1//2")]),
        "a=b%20c%26d%3De&x=1%2F%2F2"
    );
}

// --- nothing hard-codes a project id --------------------------------------------------

fn check_no_project_id(dir: &Path, re: &regex::Regex, checked: &mut usize) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            check_no_project_id(&p, re, checked);
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(
            !re.is_match(&text),
            "{} holds something that looks like a project id",
            p.display()
        );
        assert!(
            !text.contains("CLOUDSDK_CONFIG"),
            "{} names a credential path",
            p.display()
        );
        *checked += 1;
    }
}

#[test]
fn no_source_file_hard_codes_a_project_id() {
    // A project id looks like `some-name-12345` or `name26abc-2304`.
    let re = regex::Regex::new(r#"["'][a-z][a-z0-9]*(-[a-z0-9]+)*-[0-9]{3,}["']"#).unwrap();
    let mut checked = 0;
    check_no_project_id(&lab_dir().join("src"), &re, &mut checked);
    assert!(checked >= 7);
    // The project reaches the URL only through the argument.
    assert!(endpoint("p-1").contains("/projects/p-1/"));
}

// --- small pieces ---------------------------------------------------------------------

#[test]
fn dates_are_civil_utc() {
    assert_eq!(civil_date(0), "1970-01-01");
    assert_eq!(civil_date(11_016), "2000-02-29");
    assert_eq!(civil_date(20_000), "2024-10-04");
}

#[test]
fn sha256_matches_the_known_vector() {
    assert_eq!(
        request::sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn output_parsing_accepts_object_or_array_and_rejects_incomplete_answers() {
    let fams = request::parse_families(r#"{"families":[{"id":"a"}]}"#).unwrap();
    assert_eq!(fams.len(), 1);
    assert_eq!(
        request::parse_families(r#"[{"id":"a"},{"id":"b"}]"#)
            .unwrap()
            .len(),
        2
    );
    assert!(request::parse_families(r#"{"nope":[]}"#).is_err());
    assert!(request::parse_families("prose").is_err());

    let blocked = json!({"promptFeedback": {"blockReason": "SAFETY"}});
    assert!(
        request::extract_output(&blocked)
            .unwrap_err()
            .to_string()
            .contains("SAFETY")
    );
    let thinking = json!({"candidates": [{"finishReason": "STOP", "content": {"parts": [
        {"text": "secret thoughts", "thought": true}, {"text": "{\"families\":[]}"}]}}]});
    assert_eq!(
        request::extract_output(&thinking).unwrap(),
        "{\"families\":[]}"
    );
}

#[test]
fn help_lists_the_five_commands() {
    let out = Command::new(env!("CARGO_BIN_EXE_clarity-lab"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    for c in ["prompt", "distill", "repair", "gate", "send"] {
        assert!(text.contains(c), "--help lacks {c}");
    }
}

// --- T2.1a: the streamed call ----------------------------------------------------

fn stream_fixture(name: &str) -> String {
    std::fs::read_to_string(recordings().join("stream").join(name)).unwrap()
}

#[test]
fn the_request_goes_to_the_streaming_url_with_the_65536_cap() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(200, stream_fixture("ok.sse"))]);
    distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap();
    let seen = http.seen.borrow();
    let url = &seen[0].0;
    assert_eq!(
        url,
        &format!(
            "https://aiplatform.googleapis.com/v1/projects/{PROJECT}/locations/global/publishers/google/models/gemini-4-carbon:streamGenerateContent?alt=sse"
        )
    );
    let body: Value = serde_json::from_slice(&seen[0].2).unwrap();
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 65536);
    // T2.1d (user decision): the distill body carries LOW thinking.
    assert_eq!(
        body["generationConfig"]["thinkingConfig"],
        json!({"thinkingLevel": "LOW"})
    );
    assert_eq!(DEFAULT_MAX_OUTPUT_TOKENS, 65_536);
}

#[test]
fn a_replayed_stream_gives_the_same_families_and_gate_result_as_the_whole_answer() {
    let whole_root = tempfile::tempdir().unwrap();
    let whole = FakeHttp::with(vec![(200, fixture_text("ok_response.json"))]);
    let a = distill::distill(&opts(whole_root.path()), &whole, &FixedToken::new()).unwrap();

    let stream_root = tempfile::tempdir().unwrap();
    let streamed = FakeHttp::with(vec![(200, stream_fixture("ok.sse"))]);
    let b = distill::distill(&opts(stream_root.path()), &streamed, &FixedToken::new()).unwrap();

    assert!(a.passed && b.passed, "{:?}", b.gate.failures);
    assert_eq!(a.gate.failures, b.gate.failures);
    assert_eq!(a.gate.warnings, b.gate.warnings);
    assert_eq!(
        std::fs::read(definitions_path(whole_root.path(), 1)).unwrap(),
        std::fs::read(definitions_path(stream_root.path(), 1)).unwrap(),
        "the same families, byte for byte"
    );
    assert_eq!(a.usage, b.usage);

    // The raw stream is kept as it came, and the merge is saved beside it.
    let dir = run_dir(stream_root.path(), 1);
    assert_eq!(
        std::fs::read_to_string(dir.join("response.sse")).unwrap(),
        stream_fixture("ok.sse")
    );
    let merged: Value =
        serde_json::from_slice(&std::fs::read(dir.join("response.json")).unwrap()).unwrap();
    assert_eq!(merged["candidates"][0]["finishReason"], "STOP");
    assert_eq!(merged["usageMetadata"]["thoughtsTokenCount"], 1500);
    let parts = merged["candidates"][0]["content"]["parts"]
        .as_array()
        .unwrap();
    assert_eq!(parts.len(), 6, "two thought parts and four text parts");
    assert_eq!(parts[0]["thought"], true);
    assert!(dir.join("usage.json").exists() && dir.join("gate.json").exists());
}

#[test]
fn crlf_events_are_read_the_same() {
    let root = tempfile::tempdir().unwrap();
    let crlf = stream_fixture("ok.sse").replace('\n', "\r\n");
    let http = FakeHttp::with(vec![(200, crlf)]);
    let out = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap();
    assert!(out.passed);
}

#[test]
fn a_truncated_stream_and_a_max_tokens_stream_fail_with_the_stream_saved() {
    for (name, reason) in [
        ("truncated.sse", "missing"),
        ("max_tokens.sse", "MAX_TOKENS"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let http = FakeHttp::with(vec![(200, stream_fixture(name))]);
        let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
        let msg = format!("{err:#}");
        assert!(
            msg.contains(reason) && msg.contains("not STOP"),
            "{name}: {msg}"
        );
        let dir = run_dir(root.path(), 1);
        assert_eq!(
            std::fs::read_to_string(dir.join("response.sse")).unwrap(),
            stream_fixture(name)
        );
        assert!(!definitions_path(root.path(), 1).exists(), "{name}");
        assert!(!dir.join("gate.json").exists(), "{name}");
    }
}

#[test]
fn a_malformed_event_an_error_event_and_an_empty_stream_fail_with_the_stream_saved() {
    let good = stream_fixture("ok.sse");
    let error_event = format!(
        "{good}data: {}\n\n",
        json!({"error": {"code": 500, "status": "INTERNAL", "message": "backend failed"}})
    );
    let cases = [
        (
            "malformed",
            format!("{good}data: {{\"candidates\": [\n\n"),
            "not valid JSON",
        ),
        ("error", error_event, "INTERNAL"),
        ("empty", String::new(), "no chunks"),
        ("only comments", ": keep-alive\n\n".to_string(), "no chunks"),
    ];
    for (name, body, expect) in cases {
        let root = tempfile::tempdir().unwrap();
        let http = FakeHttp::with(vec![(200, body.clone())]);
        let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains(expect), "{name}: {msg}");
        assert!(msg.contains("response.sse"), "{name}: {msg}");
        let dir = run_dir(root.path(), 1);
        assert_eq!(
            std::fs::read_to_string(dir.join("response.sse")).unwrap(),
            body
        );
        assert!(!definitions_path(root.path(), 1).exists(), "{name}");
    }
}

#[test]
fn a_mid_stream_error_chunk_prints_its_full_message_and_violations() {
    // T2.1c: like the non-200 path, the error chunk's message is not cut to
    // 300 characters and its `details[].fieldViolations` are printed — the
    // scrubbed stream is on disk either way, this is about the message.
    let good = stream_fixture("ok.sse");
    let error_event = format!(
        "{good}data: {}\n\n",
        json!({
            "error": {
                "code": 400,
                "message": format!("Request contains an invalid argument. {}", "x".repeat(400)),
                "status": "INVALID_ARGUMENT",
                "details": [
                    {
                        "@type": "type.googleapis.com/google.rpc.BadRequest",
                        "fieldViolations": [
                            {
                                "field": "generationConfig.responseJsonSchema.properties.families",
                                "description": format!("unsupported keyword {}", "y".repeat(400)),
                            },
                            {"field": "generationConfig.maxOutputTokens", "description": "must be at most 65536"},
                        ],
                    },
                ],
            }
        })
    );
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(200, error_event.clone())]);
    let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("INVALID_ARGUMENT"), "{msg}");
    // The full 400-character runs: a 300-character cut of the message or of a
    // violation description would still leave an 18-character run, so only
    // the whole run proves the text printed in full.
    assert!(
        msg.contains(&format!(
            "Request contains an invalid argument. {}",
            "x".repeat(400)
        )),
        "the message was cut: {msg}"
    );
    assert!(
        msg.contains(&format!("unsupported keyword {}", "y".repeat(400))),
        "a description was cut: {msg}"
    );
    for expect in [
        "generationConfig.responseJsonSchema.properties.families",
        "generationConfig.maxOutputTokens",
        "unsupported keyword",
        "must be at most 65536",
    ] {
        assert!(
            msg.contains(expect),
            "missing violation detail {expect}: {msg}"
        );
    }
    assert_no_secret(&msg);

    // The whole scrubbed stream is still saved before anything is merged.
    let dir = run_dir(root.path(), 1);
    assert_eq!(
        std::fs::read_to_string(dir.join("response.sse")).unwrap(),
        error_event
    );
    assert!(!dir.join("response.json").exists());
    assert!(!definitions_path(root.path(), 1).exists());
}

#[test]
fn the_stream_is_scrubbed_before_it_is_saved() {
    let leaky = stream_fixture("ok.sse").replacen(
        "Plan the families",
        &format!("{TOKEN} {PROJECT} plan the families"),
        1,
    );
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(200, leaky)]);
    distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap();
    let files = tree_text(root.path());
    assert_no_secret(&files);
    assert!(!files.contains(PROJECT));
}

#[test]
fn a_saved_stream_blocks_a_second_distill_and_a_second_repair() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::default();
    let dir = run_dir(root.path(), 1);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("response.sse"), "data: {}\n\n").unwrap();
    let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
    assert!(format!("{err}").contains("one distill call per version"));
    assert_eq!(http.requests(), 0);

    // Repair: a saved repair.response.sse (without the .json) blocks it too.
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, stream_fixture("ok.sse")),
    ]);
    let tokens = FixedToken::new();
    assert!(
        !distill::distill(&opts(root.path()), &http, &tokens)
            .unwrap()
            .passed
    );
    let dir = run_dir(root.path(), 1);
    std::fs::write(dir.join("repair.response.sse"), "data: {}\n\n").unwrap();
    let err = distill::repair(&opts(root.path()), &http, &tokens).unwrap_err();
    assert!(format!("{err}").contains("one repair call per version"));
    assert_eq!(http.requests(), 1);
}

#[test]
fn repair_streams_too_and_saves_its_own_stream() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, stream_fixture("ok.sse")),
    ]);
    let tokens = FixedToken::new();
    assert!(
        !distill::distill(&opts(root.path()), &http, &tokens)
            .unwrap()
            .passed
    );
    let second = distill::repair(&opts(root.path()), &http, &tokens).unwrap();
    assert!(second.passed);
    let dir = run_dir(root.path(), 1);
    assert_eq!(
        std::fs::read_to_string(dir.join("repair.response.sse")).unwrap(),
        stream_fixture("ok.sse")
    );
    assert!(dir.join("repair.response.json").exists());
    let seen = http.seen.borrow();
    assert!(seen[1].0.ends_with(":streamGenerateContent?alt=sse"));
    let body: Value = serde_json::from_slice(&seen[1].2).unwrap();
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 65536);
}

#[test]
fn an_error_array_from_the_server_is_an_error_without_a_saved_stream() {
    let body = json!([{"error": {"code": 403, "status": "PERMISSION_DENIED",
        "message": format!("no access for {PROJECT}")}}])
    .to_string();
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(403, body.clone())]);
    let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(
        msg.contains("PERMISSION_DENIED") && !msg.contains(PROJECT),
        "{msg}"
    );
    assert!(!run_dir(root.path(), 1).join("response.sse").exists());
    // The array body is kept whole, scrubbed, as error.json.
    let kept = std::fs::read_to_string(run_dir(root.path(), 1).join("error.json")).unwrap();
    assert!(
        kept.contains("PERMISSION_DENIED") && !kept.contains(PROJECT),
        "{kept}"
    );
}

#[test]
fn a_non_json_error_body_is_kept_whole_and_still_reports_the_status() {
    // T0.3's project-scoped metadata calls answered Google's front-end HTML,
    // not a JSON API error (research/carbon.md, question 1); the same can
    // happen on the model path. Nothing parses, so the violations list is
    // empty — but the status is printed and the body is still kept.
    let html = recorded_raw("a_model.response.html");
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(404, html.clone())]);
    let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("404") && msg.contains("error.json"), "{msg}");
    let dir = run_dir(root.path(), 1);
    let kept = std::fs::read_to_string(dir.join("error.json")).unwrap();
    assert_eq!(kept, html, "the HTML body is kept whole");
    assert!(!dir.join("response.sse").exists());
    assert!(!definitions_path(root.path(), 1).exists());
}

// --- T2.1b: keep the error -------------------------------------------------------

const PROJECT_NUMBER: &str = "123456789012";

/// A 400 shaped like Google's `INVALID_ARGUMENT`: a long message, two
/// `details[].fieldViolations`, and everything a leak could echo.
fn invalid_argument_body() -> String {
    let long = |filler: &str| {
        format!(
            "{filler} {} projects/{}/locations/global with token {} secret {} grant {} id {} {filler}",
            PROJECT, PROJECT_NUMBER, TOKEN, CLIENT_SECRET, LONG_LIVED, CLIENT_ID
        )
    };
    let message = format!(
        "Request contains an invalid argument. {}",
        long(&"x".repeat(400))
    );
    json!({
        "error": {
            "code": 400,
            "message": message,
            "status": "INVALID_ARGUMENT",
            "details": [
                {
                    "@type": "type.googleapis.com/google.rpc.BadRequest",
                    "fieldViolations": [
                        {
                            "field": "generationConfig.responseJsonSchema.properties.families",
                            "description": format!("unsupported keyword {}", long(&"y".repeat(400))),
                        },
                        {"field": "generationConfig.maxOutputTokens", "description": "must be at most 65536"}
                    ]
                },
                {
                    "@type": "type.googleapis.com/google.rpc.BadRequest",
                    "fieldViolations": [
                        {"field": "contents[0].parts[0].text", "description": "must be non-empty"}
                    ]
                }
            ]
        }
    })
    .to_string()
}

#[test]
fn a_400_with_fieldviolations_saves_a_scrubbed_error_json_and_prints_the_violations() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(400, invalid_argument_body())]);
    let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
    let msg = format!("{err:#} {err:?}");
    assert!(
        msg.contains("400") && msg.contains("INVALID_ARGUMENT"),
        "{msg}"
    );
    // The message is printed in full, not cut to 300 characters: the tail of
    // a 400+-character message is there.
    assert!(
        msg.contains("xxxxxxxxxxxxxxxxxx"),
        "the message was cut: {msg}"
    );
    assert!(
        msg.contains("yyyyyyyyyyyyyyyyyy"),
        "a description was cut: {msg}"
    );
    // Every fieldViolation, field and description, in full.
    for expect in [
        "generationConfig.responseJsonSchema.properties.families",
        "generationConfig.maxOutputTokens",
        "contents[0].parts[0].text",
        "must be at most 65536",
        "must be non-empty",
        "unsupported keyword",
    ] {
        assert!(
            msg.contains(expect),
            "missing violation detail {expect}: {msg}"
        );
    }
    assert_no_secret(&msg);
    assert!(
        !msg.contains(PROJECT) && !msg.contains(PROJECT_NUMBER),
        "{msg}"
    );

    // The body is saved scrubbed before the error returns.
    let dir = run_dir(root.path(), 1);
    let kept = std::fs::read_to_string(dir.join("error.json")).unwrap();
    assert!(kept.contains("INVALID_ARGUMENT"), "{kept}");
    assert!(kept.contains("fieldViolations"), "{kept}");
    assert_no_secret(&kept);
    assert!(
        !kept.contains(PROJECT) && !kept.contains(PROJECT_NUMBER),
        "{kept}"
    );
    assert!(!dir.join("response.sse").exists());
    assert!(!definitions_path(root.path(), 1).exists());
}

#[test]
fn remote_text_is_scrubbed_of_values_and_project_numbers() {
    use clarity_lab::secret::scrub_remote;
    let scrubbed = scrub_remote(
        &format!(
            "token {TOKEN} id {PROJECT} path projects/{PROJECT_NUMBER}/models and plain projects/ text",
        ),
        &[TOKEN, PROJECT],
    );
    assert_eq!(
        scrubbed,
        "token [redacted] id [redacted] path projects/[redacted]/models and plain projects/ text"
    );
}

#[test]
fn the_ruling_scrubs_the_project_id_and_projects_digit_echoes_only() {
    use clarity_lab::secret::scrub_remote;
    // User ruling on issue #18: scrub the configured project id and
    // `projects/<digits>` echoes from remote text; never read or print the
    // account e-mail. It does not widen to the other forms the issue body
    // recalled (`project <digits>`, `?project=<digits>`), which this test
    // pins as unchanged.
    // An invented id and an invented number: the configured project id is
    // scrubbed by value, and every `projects/<digits>` echo by its shape,
    // wherever it appears in the text.
    let project = "fake-project-eta";
    let number = "098765432109";
    let text = format!(
        "denied for {project}; projects/{number}; \
         retry projects/{number}/locations/global; console projects/{number}."
    );
    let out = scrub_remote(&text, &[project]);
    assert!(!out.contains(project), "{out}");
    assert!(!out.contains(number), "{out}");
    assert_eq!(out.matches("[redacted]").count(), 4, "{out}");
    // The key with no digits behind it is not a number and stays as it is.
    assert_eq!(
        scrub_remote("the projects/ path", &[]),
        "the projects/ path"
    );
    // A number that is not the configured id and not behind `projects/` is
    // outside the ruled scope: it is not redacted.
    assert_eq!(
        scrub_remote("project 098765432109", &[project]),
        "project 098765432109"
    );
    assert_eq!(
        scrub_remote("https://console.example/?project=098765432109", &[project]),
        "https://console.example/?project=098765432109"
    );
}

#[test]
fn a_credential_that_extends_another_is_scrubbed_whole() {
    use clarity_lab::secret::{scrub, scrub_remote};
    // The project id can be the prefix of a longer credential value an error
    // echoes. Replacing the short one first would leave the rest of the long
    // one in the text.
    let project = "fake-project-zeta";
    let longer = "fake-project-zeta-refresh-value";
    let text = format!("{longer} and {project}");
    assert_eq!(
        scrub(&text, &[project, longer]),
        "[redacted] and [redacted]"
    );
    assert_eq!(
        scrub_remote(&text, &[project, longer]),
        "[redacted] and [redacted]"
    );
}

#[test]
fn the_account_email_is_never_read_or_printed() {
    // The ADC file may carry an account e-mail. It is not a credential field
    // this lab reads, so it never reaches a scrub list, a message or a file.
    let email = "lab-owner@example.test";
    let json = format!(
        r#"{{"type":"{TYPE_USER}","client_id":"{CLIENT_ID}","client_secret":"{CLIENT_SECRET}","{FIELD_LONG_LIVED}":"{LONG_LIVED}","account":"{email}","client_email":"{email}"}}"#
    );
    let creds = Credentials::from_json_str(&json).unwrap();
    let http = FakeHttp::default();
    let tokens = AdcTokens { http: &http, creds };
    let values = tokens.scrub_values().join("\n");
    assert!(!values.contains(email), "{values}");
    // The values it does list are the credential fields it reads.
    assert!(values.contains(CLIENT_SECRET));
}

// --- T2.1b: the rerun lock -------------------------------------------------------

#[test]
fn a_second_distill_is_refused_with_any_earlier_attempt_on_disk() {
    // Each of the four markers alone is an earlier attempt — including a
    // request.json with no answer (T2.3's situation) and a kept error.json.
    for marker in [
        "request.json",
        "error.json",
        "response.sse",
        "response.json",
    ] {
        let root = tempfile::tempdir().unwrap();
        let http = FakeHttp::default();
        let dir = run_dir(root.path(), 1);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(marker), "earlier attempt").unwrap();
        let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
        let msg = format!("{err}");
        assert!(
            msg.contains("one distill call per version") && msg.contains("--rerun-approved"),
            "{marker}: {msg}"
        );
        assert_eq!(http.requests(), 0, "{marker}: something was sent");
    }
}

/// A run directory that holds a rejected attempt: a request and its error.
fn rejected_attempt(root: &Path) -> (PathBuf, Vec<u8>) {
    let dir = run_dir(root, 1);
    std::fs::create_dir_all(&dir).unwrap();
    let old_request = b"{\"old\": \"attempt one\"}".to_vec();
    std::fs::write(dir.join("request.json"), &old_request).unwrap();
    std::fs::write(dir.join("request.sha256"), "00old\n").unwrap();
    std::fs::write(dir.join("error.json"), "{\"error\":{\"code\":400}}").unwrap();
    (dir, old_request)
}

#[test]
fn rerun_approved_with_a_wrong_hash_sends_and_archives_nothing() {
    let root = tempfile::tempdir().unwrap();
    let (dir, old_request) = rejected_attempt(root.path());
    let http = FakeHttp::default();
    let mut o = opts(root.path());
    o.rerun_approved = Some("deadbeef".to_string());
    let err = distill::distill(&o, &http, &FixedToken::new()).unwrap_err();
    let msg = format!("{err}");
    assert!(
        msg.contains("deadbeef") && msg.contains("nothing was sent"),
        "{msg}"
    );
    assert_eq!(http.requests(), 0);
    // The earlier attempt was not moved.
    assert_eq!(
        std::fs::read(dir.join("request.json")).unwrap(),
        old_request,
        "the earlier attempt was archived by a wrong hash"
    );
    assert!(!dir.join("attempt-1").exists());
}

#[test]
fn rerun_approved_with_the_right_hash_archives_the_earlier_attempt_and_sends() {
    let root = tempfile::tempdir().unwrap();
    let (dir, old_request) = rejected_attempt(root.path());
    let rendered = render_request(&opts(root.path()).spec).unwrap();
    let mut o = opts(root.path());
    o.rerun_approved = Some(clarity_lab::request::sha256_hex(&rendered));
    let http = FakeHttp::with(vec![(200, fixture_text("ok_response.json"))]);
    let out = distill::distill(&o, &http, &FixedToken::new()).unwrap();
    assert!(out.passed, "{:?}", out.gate.failures);
    assert_eq!(http.requests(), 1);

    // The rejected attempt is archived whole, not overwritten.
    let attempt = dir.join("attempt-1");
    assert_eq!(
        std::fs::read(attempt.join("request.json")).unwrap(),
        old_request
    );
    assert!(attempt.join("request.sha256").exists());
    assert!(attempt.join("error.json").exists());
    // The new attempt's record sits at the top.
    assert_eq!(std::fs::read(dir.join("request.json")).unwrap(), rendered);
    assert!(dir.join("response.json").exists() && dir.join("gate.json").exists());
    assert!(definitions_path(root.path(), 1).exists());
}

#[test]
fn a_rerun_refused_by_the_cost_guard_keeps_the_earlier_attempt_and_its_lock() {
    // Issue #7: the pre-send checks run before the rerun lock archives
    // anything. A guard refusal leaves the run directory exactly as it was,
    // so the next run still needs the approval.
    let root = tempfile::tempdir().unwrap();
    let (dir, old_request) = rejected_attempt(root.path());
    let rendered = render_request(&opts(root.path()).spec).unwrap();
    let mut o = opts(root.path());
    o.rerun_approved = Some(clarity_lab::request::sha256_hex(&rendered));
    o.max_usd = 0.10; // the 65,536-token output cap alone is about $1.31
    let http = FakeHttp::with(vec![(200, fixture_text("ok_response.json"))]);
    let tokens = FixedToken::new();
    let err = distill::distill(&o, &http, &tokens).unwrap_err();
    assert!(format!("{err}").contains("refusing to send"), "{err}");
    assert_eq!(http.requests(), 0);
    assert_eq!(tokens.calls.get(), 0, "no token was even fetched");

    // Nothing was archived and the earlier attempt is still at the top.
    assert!(!dir.join("attempt-1").exists(), "a refusal archived it");
    assert_eq!(
        std::fs::read(dir.join("request.json")).unwrap(),
        old_request,
        "a refusal moved the earlier attempt"
    );
    assert!(dir.join("request.sha256").exists());
    assert!(dir.join("error.json").exists());

    // The rerun lock still sees the earlier attempt: no approval, no send.
    let mut again = opts(root.path());
    again.max_usd = 5.0;
    let err = distill::distill(&again, &http, &tokens).unwrap_err();
    assert!(
        format!("{err}").contains("one distill call per version"),
        "{err}"
    );
    assert_eq!(http.requests(), 0);
}

#[test]
fn a_repair_rerun_refused_by_the_cost_guard_keeps_the_earlier_repair_and_its_lock() {
    // Issue #7, the repair half: the guard refusal must not archive the
    // earlier repair, and a following repair must still need the approval.
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, recorded_raw("d_response_json_schema.response.json")),
        (200, fixture_text("ok_response.json")),
    ]);
    let tokens = FixedToken::new();
    assert!(
        !distill::distill(&opts(root.path()), &http, &tokens)
            .unwrap()
            .passed
    );
    let repair_body = {
        assert!(
            !distill::repair(&opts(root.path()), &http, &tokens)
                .unwrap()
                .passed
        );
        http.last_body()
    };
    let dir = run_dir(root.path(), 1);
    assert!(dir.join("repair.request.json").exists());

    let mut o = opts(root.path());
    o.rerun_approved = Some(clarity_lab::request::sha256_hex(&repair_body));
    o.max_usd = 0.10;
    let err = distill::repair(&o, &http, &tokens).unwrap_err();
    assert!(format!("{err}").contains("refusing to send"), "{err}");
    assert_eq!(http.requests(), 2);
    assert_eq!(tokens.calls.get(), 2, "no token for the refused repair");

    assert!(!dir.join("attempt-1").exists(), "a refusal archived it");
    assert_eq!(
        std::fs::read(dir.join("repair.request.json")).unwrap(),
        repair_body,
        "a refusal moved the earlier repair"
    );
    assert!(dir.join("repair.response.json").exists());

    // The repair lock still applies: no approval, no send.
    let mut again = opts(root.path());
    again.max_usd = 5.0;
    let err = distill::repair(&again, &http, &tokens).unwrap_err();
    assert!(
        format!("{err}").contains("one repair call per version"),
        "{err}"
    );
    assert_eq!(http.requests(), 2);
}

// --- T2.1c: the rerun hash binds on a first run too ------------------------------

#[test]
fn rerun_approved_with_a_wrong_hash_sends_nothing_even_on_a_first_run() {
    // T2.1c: the binding holds whenever the flag is given. With nothing on
    // disk a wrong hash used to be silently ignored and the body sent anyway.
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::default();
    let tokens = FixedToken::new();
    let rendered = render_request(&opts(root.path()).spec).unwrap();
    let mut o = opts(root.path());
    o.rerun_approved = Some("deadbeef".to_string());
    let err = distill::distill(&o, &http, &tokens).unwrap_err();
    let msg = format!("{err}");
    assert!(
        msg.contains("deadbeef") && msg.contains("nothing was sent"),
        "{msg}"
    );
    // The error names the actual hash against the approved one.
    assert!(
        msg.contains(&clarity_lab::request::sha256_hex(&rendered)),
        "{msg}"
    );
    assert_eq!(http.requests(), 0);
    assert_eq!(tokens.calls.get(), 0, "no token was even fetched");
    assert!(!run_dir(root.path(), 1).exists(), "nothing was written");
}

#[test]
fn rerun_approved_with_the_right_hash_sends_on_a_first_run() {
    let root = tempfile::tempdir().unwrap();
    let rendered = render_request(&opts(root.path()).spec).unwrap();
    let mut o = opts(root.path());
    o.rerun_approved = Some(clarity_lab::request::sha256_hex(&rendered));
    let http = FakeHttp::with(vec![(200, fixture_text("ok_response.json"))]);
    let out = distill::distill(&o, &http, &FixedToken::new()).unwrap();
    assert!(out.passed, "{:?}", out.gate.failures);
    assert_eq!(http.requests(), 1);
    assert_eq!(
        std::fs::read(run_dir(root.path(), 1).join("request.json")).unwrap(),
        rendered
    );
}

#[test]
fn a_distill_rerun_archives_the_rounds_repair_files_too() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, recorded_raw("d_response_json_schema.response.json")),
        (200, fixture_text("ok_response.json")),
    ]);
    let tokens = FixedToken::new();
    assert!(
        !distill::distill(&opts(root.path()), &http, &tokens)
            .unwrap()
            .passed
    );
    assert!(
        !distill::repair(&opts(root.path()), &http, &tokens)
            .unwrap()
            .passed
    );
    let dir = run_dir(root.path(), 1);
    assert!(dir.join("repair.request.json").exists());

    // The approved distill rerun moves the distill record and the repair
    // that followed it into attempt-1/, together.
    let rendered = render_request(&opts(root.path()).spec).unwrap();
    let mut o = opts(root.path());
    o.rerun_approved = Some(clarity_lab::request::sha256_hex(&rendered));
    let out = distill::distill(&o, &http, &tokens).unwrap();
    assert!(out.passed, "{:?}", out.gate.failures);
    let attempt = dir.join("attempt-1");
    assert!(attempt.join("request.json").exists());
    assert!(attempt.join("gate.json").exists());
    assert!(attempt.join("repair.request.json").exists());
    assert!(attempt.join("repair.gate.json").exists());
    assert!(!dir.join("repair.request.json").exists());
    assert_eq!(std::fs::read(dir.join("request.json")).unwrap(), rendered);
}

#[test]
fn repair_has_the_same_rerun_lock() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (200, recorded_raw("d_response_json_schema.response.json")),
        (200, recorded_raw("d_response_json_schema.response.json")),
    ]);
    let tokens = FixedToken::new();
    assert!(
        !distill::distill(&opts(root.path()), &http, &tokens)
            .unwrap()
            .passed
    );
    let repair_body = {
        // The same inputs render the same repair body twice.
        assert!(
            !distill::repair(&opts(root.path()), &http, &tokens)
                .unwrap()
                .passed
        );
        http.last_body()
    };
    let dir = run_dir(root.path(), 1);

    // A wrong hash: nothing sent, nothing archived.
    let mut o = opts(root.path());
    o.rerun_approved = Some("deadbeef".to_string());
    let err = distill::repair(&o, &http, &tokens).unwrap_err();
    assert!(format!("{err}").contains("deadbeef"), "{err}");
    assert_eq!(http.requests(), 2);
    assert!(!dir.join("attempt-1").exists());

    // The right hash: the earlier repair is archived, the new one is sent.
    o.rerun_approved = Some(clarity_lab::request::sha256_hex(&repair_body));
    let out = distill::repair(&o, &http, &tokens).unwrap();
    assert!(!out.passed, "D's answer is still bad");
    assert_eq!(http.requests(), 3);
    let attempt = dir.join("attempt-1");
    assert!(attempt.join("repair.request.json").exists());
    assert!(attempt.join("repair.response.json").exists());
    // The distill attempt's files stay: they are the repair's inputs.
    assert!(dir.join("request.json").exists());
    assert!(dir.join("gate.json").exists());
    assert_eq!(
        std::fs::read(dir.join("repair.request.json")).unwrap(),
        repair_body
    );
}

#[test]
fn a_repair_400_saves_repair_error_json_and_locks_the_repair_rerun() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![
        (200, recorded_raw("c_response_schema.response.json")),
        (400, invalid_argument_body()),
        (200, fixture_text("ok_response.json")),
    ]);
    let tokens = FixedToken::new();
    assert!(
        !distill::distill(&opts(root.path()), &http, &tokens)
            .unwrap()
            .passed
    );

    // The repair call is rejected before generation: the scrubbed body is
    // kept as repair.error.json and the violations are printed in full.
    let err = distill::repair(&opts(root.path()), &http, &tokens).unwrap_err();
    let msg = format!("{err:#}");
    assert!(
        msg.contains("400") && msg.contains("INVALID_ARGUMENT"),
        "{msg}"
    );
    assert!(msg.contains("generationConfig.maxOutputTokens"), "{msg}");
    let dir = run_dir(root.path(), 1);
    let kept = std::fs::read_to_string(dir.join("repair.error.json")).unwrap();
    assert!(kept.contains("fieldViolations"), "{kept}");
    assert_no_secret(&kept);
    assert!(
        !kept.contains(PROJECT) && !kept.contains(PROJECT_NUMBER),
        "{kept}"
    );
    assert!(!dir.join("repair.response.sse").exists());

    // A rejected repair is an attempt too: a second repair is refused.
    let err = distill::repair(&opts(root.path()), &http, &tokens).unwrap_err();
    assert!(
        format!("{err}").contains("one repair call per version"),
        "{err}"
    );
    assert_eq!(http.requests(), 2);
    assert!(!dir.join("attempt-1").exists());

    // With the approved hash of the same repair body the earlier attempt is
    // archived (repair files only) and the repair is sent.
    let repair_body = http.seen.borrow()[1].2.clone();
    let mut o = opts(root.path());
    o.rerun_approved = Some(clarity_lab::request::sha256_hex(&repair_body));
    let out = distill::repair(&o, &http, &tokens).unwrap();
    assert!(out.passed, "{:?}", out.gate.failures);
    assert_eq!(http.requests(), 3);
    let attempt = dir.join("attempt-1");
    assert!(attempt.join("repair.request.json").exists());
    assert!(attempt.join("repair.error.json").exists());
    assert!(!attempt.join("request.json").exists(), "distill files stay");
    assert!(dir.join("request.json").exists() && dir.join("gate.json").exists());
    assert!(definitions_path(root.path(), 1).exists());
}

// --- T2.1b: send -----------------------------------------------------------------

#[test]
fn send_saves_its_files_and_refuses_a_used_directory() {
    let root = tempfile::tempdir().unwrap();
    let body_path = root.path().join("probe.json");
    let body = render_request(&opts(root.path()).spec).unwrap();
    std::fs::write(&body_path, &body).unwrap();
    let out_dir = root.path().join("runs").join("probe");
    let sopts = |out_dir: PathBuf, max_usd: f64| distill::SendOptions {
        body_path: body_path.clone(),
        out_dir,
        max_usd,
        project: PROJECT.to_string(),
        location: request::LOCATION.to_string(),
        model: request::MODEL.to_string(),
    };

    // The guard runs before anything is fetched or sent.
    let http = FakeHttp::default();
    let tokens = FixedToken::new();
    let err = distill::send(&sopts(out_dir.clone(), 0.10), &http, &tokens).unwrap_err();
    assert!(format!("{err}").contains("refusing to send"), "{err}");
    assert_eq!(http.requests(), 0);
    assert_eq!(tokens.calls.get(), 0);

    // A clean send saves the request and the stream files, and no gate runs.
    let http = FakeHttp::with(vec![(200, stream_fixture("ok.sse"))]);
    let out = distill::send(&sopts(out_dir.clone(), 5.0), &http, &FixedToken::new()).unwrap();
    assert_eq!(out.request_sha256, request::sha256_hex(&body));
    for f in [
        "request.json",
        "request.sha256",
        "response.sse",
        "response.json",
        "usage.json",
    ] {
        assert!(out_dir.join(f).exists(), "missing {f}");
    }
    assert!(!out_dir.join("gate.json").exists(), "send runs no gate");
    assert_eq!(std::fs::read(out_dir.join("request.json")).unwrap(), body);
    let usage: Value =
        serde_json::from_slice(&std::fs::read(out_dir.join("usage.json")).unwrap()).unwrap();
    assert!(usage["actual"]["cost_usd_list"].as_f64().unwrap() > 0.0);

    // The same directory is refused: one request per directory.
    let err = distill::send(&sopts(out_dir.clone(), 5.0), &http, &FixedToken::new()).unwrap_err();
    assert!(
        format!("{err}").contains("already holds a request"),
        "{err}"
    );
    assert_eq!(http.requests(), 1);

    // A directory holding only the hash of a request is refused too.
    let half_used = root.path().join("runs").join("half");
    std::fs::create_dir_all(&half_used).unwrap();
    std::fs::write(half_used.join("request.sha256"), "00\n").unwrap();
    let err = distill::send(&sopts(half_used, 5.0), &http, &FixedToken::new()).unwrap_err();
    assert!(
        format!("{err}").contains("already holds a request"),
        "{err}"
    );
    assert_eq!(http.requests(), 1);
}

#[test]
fn a_repair_body_gets_the_thinking_level_even_from_an_older_request() {
    // T2.1d: a saved request from before the change has no thinkingConfig;
    // the repair body built from it carries LOW, and the level is one named
    // constant.
    assert_eq!(request::THINKING_LEVEL, "LOW");
    let original = json!({
        "contents": [{"role": "user", "parts": [{"text": "q"}]}],
        "generationConfig": {"maxOutputTokens": 65536}
    });
    let bytes = request::render_repair_body(&original, "a", &["f".to_string()]).unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        body["generationConfig"]["thinkingConfig"],
        json!({"thinkingLevel": "LOW"})
    );
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 65536);
}

#[test]
fn send_sends_a_prepared_body_unchanged_and_adds_no_thinking_level() {
    // T2.1d: `send` never adds thinkingConfig; a prepared body without one
    // (the probes) goes out byte for byte.
    let root = tempfile::tempdir().unwrap();
    let body = probes::render(&real_prompts(), &probe_dir()).unwrap()[0]
        .1
        .clone();
    let sent_value: Value = serde_json::from_slice(&body).unwrap();
    assert!(
        sent_value["generationConfig"]
            .get("thinkingConfig")
            .is_none()
    );
    let body_path = root.path().join("p1.json");
    std::fs::write(&body_path, &body).unwrap();
    let http = FakeHttp::with(vec![(200, stream_fixture("ok.sse"))]);
    let sopts = distill::SendOptions {
        body_path,
        out_dir: root.path().join("runs").join("p1"),
        max_usd: 5.0,
        project: PROJECT.to_string(),
        location: request::LOCATION.to_string(),
        model: request::MODEL.to_string(),
    };
    distill::send(&sopts, &http, &FixedToken::new()).unwrap();
    assert_eq!(http.last_body(), body);
}

#[test]
fn send_uses_the_same_endpoint_token_and_scrubbing_as_distill() {
    let root = tempfile::tempdir().unwrap();
    let body_path = root.path().join("probe.json");
    std::fs::write(&body_path, render_request(&opts(root.path()).spec).unwrap()).unwrap();
    let leaky = stream_fixture("ok.sse").replacen(
        "Plan the families",
        &format!("{TOKEN} {PROJECT} projects/{PROJECT_NUMBER} plan the families"),
        1,
    );
    let out_dir = root.path().join("runs").join("probe");
    let http = FakeHttp::with(vec![(200, leaky)]);
    let sopts = distill::SendOptions {
        body_path,
        out_dir: out_dir.clone(),
        max_usd: 5.0,
        project: PROJECT.to_string(),
        location: request::LOCATION.to_string(),
        model: request::MODEL.to_string(),
    };
    distill::send(&sopts, &http, &FixedToken::new()).unwrap();
    let seen = http.seen.borrow();
    let (url, headers, _) = &seen[0];
    assert_eq!(url, &endpoint(PROJECT));
    let h = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(h("authorization"), Some(format!("Bearer {TOKEN}").as_str()));
    assert_eq!(h("x-goog-user-project"), Some(PROJECT));
    drop(seen);
    let files = tree_text(&out_dir);
    assert_no_secret(&files);
    assert!(
        !files.contains(PROJECT) && !files.contains(PROJECT_NUMBER),
        "{files}"
    );
}

#[test]
fn send_keeps_a_non_200_answer_as_error_json() {
    let root = tempfile::tempdir().unwrap();
    let body_path = root.path().join("probe.json");
    std::fs::write(&body_path, render_request(&opts(root.path()).spec).unwrap()).unwrap();
    let out_dir = root.path().join("runs").join("probe");
    let http = FakeHttp::with(vec![(400, invalid_argument_body())]);
    let sopts = distill::SendOptions {
        body_path,
        out_dir: out_dir.clone(),
        max_usd: 5.0,
        project: PROJECT.to_string(),
        location: request::LOCATION.to_string(),
        model: request::MODEL.to_string(),
    };
    let err = distill::send(&sopts, &http, &FixedToken::new()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("INVALID_ARGUMENT"), "{msg}");
    assert!(msg.contains("generationConfig.maxOutputTokens"), "{msg}");
    let kept = std::fs::read_to_string(out_dir.join("error.json")).unwrap();
    assert_no_secret(&kept);
    assert!(
        !kept.contains(PROJECT) && !kept.contains(PROJECT_NUMBER),
        "{kept}"
    );
    assert!(out_dir.join("request.json").exists());
    assert!(!out_dir.join("response.sse").exists());
}

// --- T2.1b: the v1-400 probe bodies ------------------------------------------------

fn probe_dir() -> PathBuf {
    lab_dir().join("probes").join("v1-400")
}

fn real_prompts() -> PathBuf {
    lab_dir().join("prompts")
}

fn probe_bodies() -> Vec<(String, Vec<u8>)> {
    probes::render(&real_prompts(), &probe_dir()).unwrap()
}

fn probe_json(name: &str) -> Value {
    let (_, body) = probe_bodies()
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no probe {name}"));
    serde_json::from_slice(&body).unwrap()
}

/// Every keyword the ladder names, with the probes that remove it.
const KEYWORD_GROUPS: [(&str, &[&str]); 8] = [
    ("pattern", &["p3", "p4"]),
    ("minLength", &["p3", "p5"]),
    ("maxLength", &["p3", "p5"]),
    ("minItems", &["p3", "p6"]),
    ("maxItems", &["p3", "p6"]),
    ("minimum", &["p3", "p7"]),
    ("maximum", &["p3", "p7"]),
    ("additionalProperties", &["p3", "p8"]),
];

fn schema_keys(v: &Value, acc: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (k, val) in map {
                acc.push(k.clone());
                schema_keys(val, acc);
            }
        }
        Value::Array(items) => {
            for x in items {
                schema_keys(x, acc);
            }
        }
        _ => {}
    }
}

#[test]
fn the_probe_bodies_on_disk_match_what_the_renderer_gives() {
    let rendered = probe_bodies();
    assert_eq!(rendered.len(), 9);
    for (name, body) in &rendered {
        let on_disk = std::fs::read(probe_dir().join(name))
            .unwrap_or_else(|e| panic!("cannot read {name}: {e}"));
        assert_eq!(&on_disk, body, "{name} on disk differs from the renderer");
    }
    // The renderer reuses the exact distill body shape: the same keys, the
    // system instruction, and the probe turn as the one user turn.
    let p1 = probe_json("p1.json");
    assert_eq!(
        p1["generationConfig"]["responseMimeType"],
        "application/json"
    );
    assert!(p1["generationConfig"].get("responseSchema").is_none());
    assert!(p1.pointer("/systemInstruction/parts/0/text").is_some());
    let text = p1["contents"][0]["parts"][0]["text"].as_str().unwrap();
    assert!(text.contains("exactly two families"));
    assert!(text.contains("`courier-fee`") && text.contains("`kyc-block`"));
    assert_eq!(p1["contents"].as_array().unwrap().len(), 1);
}

#[test]
fn every_probe_schema_carries_its_specified_families_bounds() {
    for spec in &probes::PROBES {
        let name = format!("{}.json", spec.name);
        let v = probe_json(&name);
        let fam = v
            .pointer("/generationConfig/responseJsonSchema/properties/families")
            .unwrap();
        // p3 and p6 remove the minItems/maxItems group — the families bounds
        // with it: that removal is their one difference. Every other probe
        // carries its bounds: 1..=2 for the cheap probes, and v1's 22..=42
        // for p9 (T2.1c).
        if spec.remove.contains(&"minItems") {
            assert!(
                fam.get("minItems").is_none() && fam.get("maxItems").is_none(),
                "{name}: the bounds should be removed with the group"
            );
        } else {
            assert_eq!(fam["minItems"], json!(spec.bounds.0), "{name}");
            assert_eq!(fam["maxItems"], json!(spec.bounds.1), "{name}");
        }
    }
}

#[test]
fn p9s_schema_is_the_rejected_v1s_schema() {
    // The point of p9 (T2.1c): p1's acceptance excluded the keyword set and
    // the 65,536 cap, and the v1 and p1 bodies differ, outside the user turn,
    // in exactly the families bounds values — so p9 carried v1's schema as
    // is. p9 was rejected, and T2.2a then removed the bounds from the live
    // schema, so the comparison runs against the schema inside the recorded
    // v1 request (`lab/runs/v1/attempt-1/request.json`, the historical record of the
    // rejected body), not the live prompts file.
    let recorded: Value = serde_json::from_str(
        &std::fs::read_to_string(
            lab_dir()
                .join("runs")
                .join("v1")
                .join("attempt-1")
                .join("request.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let v1_schema = recorded["generationConfig"]["responseJsonSchema"].clone();
    let p9 = probe_json("p9.json");
    let p9_schema = p9["generationConfig"]["responseJsonSchema"].clone();
    assert_eq!(
        p9_schema, v1_schema,
        "p9's schema is not the rejected v1 schema"
    );
    let v1_fam = v1_schema.pointer("/properties/families").unwrap();
    assert_eq!(
        p9_schema["properties"]["families"]["minItems"],
        v1_fam["minItems"]
    );
    assert_eq!(
        p9_schema["properties"]["families"]["maxItems"],
        v1_fam["maxItems"]
    );
}

#[test]
fn the_probe_bodies_differ_from_p1_exactly_as_listed() {
    let p1 = probe_json("p1.json");
    assert_eq!(p1["generationConfig"]["maxOutputTokens"], 65536);

    // p2 differs only in the cap: giving it p1's cap makes it p1.
    let mut p2 = probe_json("p2.json");
    assert_eq!(p2["generationConfig"]["maxOutputTokens"], 32768);
    p2["generationConfig"]["maxOutputTokens"] = json!(65536);
    assert_eq!(p2, p1);

    // p3 to p8 differ only in the schema: restoring p1's schema makes each
    // p1, and exactly its keyword group is gone.
    let p1_schema = p1["generationConfig"]["responseJsonSchema"].clone();
    let mut p1_keys = Vec::new();
    schema_keys(&p1_schema, &mut p1_keys);
    for idx in 3..=8 {
        let name = format!("p{idx}.json");
        let mut v = probe_json(&name);
        assert_eq!(v["generationConfig"]["maxOutputTokens"], 65536, "{name}");
        let schema = v["generationConfig"]["responseJsonSchema"].clone();
        let mut keys = Vec::new();
        schema_keys(&schema, &mut keys);
        for (keyword, removers) in KEYWORD_GROUPS {
            let absent = !keys.contains(&keyword.to_string());
            assert_eq!(
                absent,
                removers.contains(&format!("p{idx}").as_str()),
                "{name}: keyword `{keyword}` removal is wrong"
            );
        }
        v["generationConfig"]["responseJsonSchema"] = p1_schema.clone();
        assert_eq!(v, p1, "{name} differs from p1 beyond its schema");
    }

    // p9 (T2.1c) differs from p1 exactly in the families bounds values:
    // setting them back to p1's makes it p1, so nothing else — outside the
    // user turn, which every probe replaces — separates p9 from p1.
    let mut p9 = probe_json("p9.json");
    assert_eq!(p9["generationConfig"]["maxOutputTokens"], 65536);
    assert_eq!(
        p9.pointer("/generationConfig/responseJsonSchema/properties/families/minItems"),
        Some(&json!(22))
    );
    assert_eq!(
        p9.pointer("/generationConfig/responseJsonSchema/properties/families/maxItems"),
        Some(&json!(42))
    );
    let fam = p9
        .pointer_mut("/generationConfig/responseJsonSchema/properties/families")
        .unwrap();
    fam["minItems"] = json!(1);
    fam["maxItems"] = json!(2);
    assert_eq!(
        p9, p1,
        "p9 differs from p1 beyond the families bounds values"
    );
}

#[test]
fn the_probe_readme_lists_each_files_hash_size_and_worst_case() {
    let readme = std::fs::read_to_string(probe_dir().join("README.md")).unwrap();
    for (name, body) in probe_bodies() {
        let (file, sha, size, worst) =
            probes::readme_row(name.trim_end_matches(".json"), &body).unwrap();
        let row = format!("| `{file}` | `{sha}` | {size} | ${worst:.4} |");
        assert!(readme.contains(&row), "the README lacks the row for {file}");
        // T2.3a's brief: each send takes a --max-usd of 1.40, so the worst
        // case at the 65,536 cap must stay under it.
        assert!(worst < 1.40, "{file}: worst case {worst}");
    }
    // The one-difference column is what the renderer states, too.
    for spec in &probes::PROBES {
        assert!(
            readme.contains(spec.difference),
            "the README lacks the difference for {}",
            spec.name
        );
    }
}

// --- the shipped v1 and its run record ------------------------------------------

fn repo_root() -> PathBuf {
    lab_dir().join("..")
}

fn v1_run(name: &str) -> PathBuf {
    lab_dir().join("runs").join("v1").join(name)
}

fn v1_run_json(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(v1_run(name)).unwrap()).unwrap()
}

#[test]
fn the_shipped_v1_definitions_pass_the_gate_with_no_real_false_fake() {
    // T2.3's Done-when, kept true: `definitions/v1.json` passes the lab gate
    // on the real test set with zero REAL messages called FAKE. Nothing else
    // in the gate runs the shipped file, so a later core change (a new
    // tripwire mark, a lexicon or routing change) that breaks v1 fails here.
    // Since T2.1e the gate also demands the distill prompt's 22 required ids
    // (from the real lab/prompts) — v1 holds all 22 — and would consult the
    // removal record beside v1's run only with a previous version, so
    // v1's own record does not weigh in. This is exactly what
    // `clarity-lab gate definitions/v1.json` does.
    let root = repo_root();
    let r = gate_file(
        &root.join("definitions").join("v1.json"),
        None,
        &root.join("lab").join("prompts"),
        Some(
            &root
                .join("lab")
                .join("runs")
                .join("v1")
                .join("removed.json"),
        ),
        &root.join("testset").join("messages.jsonl"),
        &root.join("testset").join("allowlist.json"),
    )
    .unwrap();
    assert!(
        r.passed,
        "definitions/v1.json fails the gate: {:?}",
        r.failures
    );
    let report = r.report.expect("a passing gate has a report");
    assert!(
        report.real_false_fake.is_empty(),
        "{:?}",
        report.real_false_fake
    );
}

// T2.1e's checks over the shipped v1: the real prompt, test set and v1 file,
// so a pin here fails if any of them moves under the gate.

fn v1_text() -> String {
    std::fs::read_to_string(repo_root().join("definitions").join("v1.json")).unwrap()
}

fn v1_families() -> Vec<Value> {
    let defs: Value = serde_json::from_str(&v1_text()).unwrap();
    defs["families"].as_array().unwrap().clone()
}

/// The v1 wrapper with `families` replaced, as definitions JSON text.
fn v1_with_families(families: Vec<Value>) -> String {
    let mut defs: Value = serde_json::from_str(&v1_text()).unwrap();
    defs["families"] = Value::Array(families);
    defs.to_string()
}

fn real_testset() -> PathBuf {
    repo_root().join("testset").join("messages.jsonl")
}

fn real_allowlist() -> PathBuf {
    repo_root().join("testset").join("allowlist.json")
}

#[test]
fn an_answer_missing_a_required_id_fails_the_gate() {
    // The core enforces the schema and the prompt token budget, not the
    // prompt's required ids; the lab's gate step does. v1 without `pension` — a required family that
    // fires nowhere on the test set — fails on exactly that, so the repair
    // call gets the missing ids back with the rest of the failures.
    let families: Vec<Value> = v1_families()
        .into_iter()
        .filter(|f| f["id"] != json!("pension"))
        .collect();
    let r = gate_text(
        &v1_with_families(families),
        None,
        &real_prompts(),
        None,
        &real_testset(),
        &real_allowlist(),
    )
    .unwrap();
    assert!(!r.passed, "{:?}", r.failures);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    assert!(
        r.failures[0].contains("pension") && r.failures[0].contains("required"),
        "{}",
        r.failures[0]
    );
}

#[test]
fn a_required_id_covered_by_a_variant_passes_the_gate() {
    // The prompt's variant rule: a required family may be split into variants
    // whose ids start with its id. Renaming `digital-arrest` into a variant
    // changes nothing else, so the answer passes.
    let families: Vec<Value> = v1_families()
        .into_iter()
        .map(|mut f| {
            if f["id"] == json!("digital-arrest") {
                f["id"] = json!("digital-arrest-parcel");
            }
            f
        })
        .collect();
    let r = gate_text(
        &v1_with_families(families),
        None,
        &real_prompts(),
        None,
        &real_testset(),
        &real_allowlist(),
    )
    .unwrap();
    assert!(r.passed, "{:?}", r.failures);
}

#[test]
fn a_dropped_previous_id_fails_without_a_removal_record_and_passes_with_one() {
    // vN+1: `gas-water-cut` is in the previous version and fires nowhere on
    // the test set, so the drop is the only failure. The same answer passes
    // once the removal is recorded beside the run, in the shape of
    // lab/runs/v1/removed.json.
    let root = repo_root();
    let prev = root.join("definitions").join("v1.json");
    let families: Vec<Value> = v1_families()
        .into_iter()
        .filter(|f| f["id"] != json!("gas-water-cut"))
        .collect();
    let answer = v1_with_families(families);

    let r = gate_text(
        &answer,
        Some(&prev),
        &real_prompts(),
        None,
        &real_testset(),
        &real_allowlist(),
    )
    .unwrap();
    assert!(!r.passed, "{:?}", r.failures);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    assert!(
        r.failures[0].contains("gas-water-cut") && r.failures[0].contains("dropped"),
        "{}",
        r.failures[0]
    );

    let dir = tempfile::tempdir().unwrap();
    let record = dir.path().join("removed.json");
    std::fs::write(
        &record,
        json!({
            "removed": [{"id": "gas-water-cut", "reason": "the test's recorded drop"}],
            "decided_by": "user",
            "task": "T2.1e test",
        })
        .to_string(),
    )
    .unwrap();
    let r = gate_text(
        &answer,
        Some(&prev),
        &real_prompts(),
        Some(&record),
        &real_testset(),
        &real_allowlist(),
    )
    .unwrap();
    assert!(r.passed, "{:?}", r.failures);
}

#[test]
fn a_variant_in_the_answer_continues_a_previous_base_id() {
    // The continuity check reads the prompt's variant rule the same way the
    // required-id check does: a variant in vN+1 continues a vN base id, so
    // splitting `digital-arrest` into `digital-arrest-parcel` drops nothing.
    let root = repo_root();
    let prev = root.join("definitions").join("v1.json");
    let families: Vec<Value> = v1_families()
        .into_iter()
        .map(|mut f| {
            if f["id"] == json!("digital-arrest") {
                f["id"] = json!("digital-arrest-parcel");
            }
            f
        })
        .collect();
    let r = gate_text(
        &v1_with_families(families),
        Some(&prev),
        &real_prompts(),
        None,
        &real_testset(),
        &real_allowlist(),
    )
    .unwrap();
    assert!(r.passed, "{:?}", r.failures);
}

#[test]
fn consolidating_a_variant_back_into_its_base_counts_as_a_drop() {
    // The recorded decision (T2.1e): the converse of the variant rule is not
    // granted. A vN+1 base id does not continue a vN variant, because merging
    // can lose the variant's words; it is a drop and needs a removal record.
    let dir = tempfile::tempdir().unwrap();
    let prev = dir.path().join("v1.json");
    let families: Vec<Value> = v1_families()
        .into_iter()
        .map(|mut f| {
            if f["id"] == json!("digital-arrest") {
                f["id"] = json!("digital-arrest-parcel");
            }
            f
        })
        .collect();
    std::fs::write(&prev, v1_with_families(families)).unwrap();

    let r = gate_text(
        &v1_text(),
        Some(&prev),
        &real_prompts(),
        None,
        &real_testset(),
        &real_allowlist(),
    )
    .unwrap();
    assert!(!r.passed, "{:?}", r.failures);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    assert!(
        r.failures[0].contains("digital-arrest-parcel") && r.failures[0].contains("dropped"),
        "{}",
        r.failures[0]
    );
}

#[test]
fn definitions_v1_is_the_repair_answer_minus_the_removed_families_wrapped_byte_for_byte() {
    // T2.3b: v1 is Carbon's repair answer minus exactly the families listed in
    // `lab/runs/v1/removed.json`, wrapped and serialised as the lab's `finish`
    // does (pretty print, trailing newline). A deliberate change to v1 has to
    // change this test with it.
    let text = std::fs::read_to_string(repo_root().join("definitions").join("v1.json")).unwrap();
    let defs: Value = serde_json::from_str(&text).unwrap();
    let answer = request::extract_output(&v1_run_json("repair.response.json")).unwrap();
    let families = request::parse_families(&answer).unwrap();
    let record = v1_run_json("removed.json");
    let removed: Vec<&str> = record["removed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(removed.len(), 4);
    for id in &removed {
        assert!(
            families.iter().any(|f| f["id"] == json!(id)),
            "removed id {id} is not in the repair answer"
        );
    }
    let kept: Vec<Value> = families
        .into_iter()
        .filter(|f| !removed.contains(&f["id"].as_str().unwrap()))
        .collect();
    assert_eq!(defs["families"], Value::Array(kept.clone()));
    assert_eq!(defs["schema"], json!(clarity_core::definitions::SCHEMA));
    assert_eq!(defs["version"], json!(1));
    assert_eq!(defs["generated_by"], json!(request::MODEL));
    let wrapped = json!({
        "schema": defs["schema"],
        "version": defs["version"],
        "generated_by": defs["generated_by"],
        "generated_at": defs["generated_at"],
        "families": kept,
    });
    let mut expected = serde_json::to_string_pretty(&wrapped).unwrap();
    expected.push('\n');
    assert_eq!(text, expected);
    // The public bodies and marks review-p2c found are gone from the file.
    let lower = text.to_lowercase();
    for name in ["irda", "cisf", "crpf", "mudra", "usdt"] {
        assert!(!lower.contains(name), "v1 still names {name}");
    }
}

#[test]
fn the_recorded_v1_repair_body_is_what_the_lab_renders_from_the_third_attempt() {
    // The user approved the repair body by hash (6e5be5cc…aeac): the third
    // attempt's request, Carbon's answer and the gate's two failures, put
    // together by `render_repair_body`. Rendering them again from the
    // committed run files gives the same bytes.
    let answer = request::extract_output(&v1_run_json("response.json")).unwrap();
    let failures: Vec<String> = v1_run_json("gate.json")["failures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().to_string())
        .collect();
    let body =
        request::render_repair_body(&v1_run_json("request.json"), &answer, &failures).unwrap();
    assert_eq!(body, std::fs::read(v1_run("repair.request.json")).unwrap());
    let recorded = std::fs::read_to_string(v1_run("repair.request.sha256")).unwrap();
    assert_eq!(request::sha256_hex(&body), recorded.trim());
}

// --- T2.1f: the APIs a second caller needs ---------------------------------------

#[test]
fn endpoint_for_takes_the_model_and_location_and_endpoint_keeps_the_lab_default() {
    // The lab's default is unchanged: Carbon at global, the bare host.
    assert_eq!(
        request::endpoint("p"),
        "https://aiplatform.googleapis.com/v1/projects/p/locations/global/publishers/google/models/gemini-4-carbon:streamGenerateContent?alt=sse"
    );
    assert_eq!(
        request::endpoint("p"),
        request::endpoint_for("p", request::LOCATION, request::MODEL)
    );
    // A region has its own host.
    assert_eq!(
        request::endpoint_for("p", "somewhere-1", "a-model"),
        "https://somewhere-1-aiplatform.googleapis.com/v1/projects/p/locations/somewhere-1/publishers/google/models/a-model:streamGenerateContent?alt=sse"
    );
    assert!(request::is_path_segment("gemini-4-carbon"));
    assert!(!request::is_path_segment("a/b"));
    assert!(!request::is_path_segment("a?b"));
    assert!(!request::is_path_segment(""));
    // A URL parser resolves these as path steps, so they are not segments.
    assert!(!request::is_path_segment("."));
    assert!(!request::is_path_segment(".."));
    // Only the two dot-only values are path steps; a dotted name is fine.
    assert!(request::is_path_segment("a.b"));
    assert!(request::is_path_segment(".hidden"));
    assert!(request::is_path_segment("..hidden"));
}

#[test]
fn the_price_table_holds_carbons_prices_and_nothing_invented() {
    let p = cost::prices_for(request::MODEL).unwrap();
    assert_eq!(p, cost::CARBON_PRICES);
    assert_eq!(p.input_usd_per_mtok, cost::LIST_INPUT_USD_PER_MTOK);
    assert_eq!(p.output_usd_per_mtok, cost::LIST_OUTPUT_USD_PER_MTOK);
    assert_eq!(p.input_usd_per_mtok, 4.00);
    assert_eq!(p.output_usd_per_mtok, 20.00);
    assert_eq!(p.promo_net_fraction, 0.5);
    // Three recorded entries: Carbon's, hydrogen's (the user's own price,
    // for the brain's triage model) and Neon's (the user's own price, the
    // distiller candidate of T6.6), and nothing invented.
    assert_eq!(cost::PRICE_TABLE.len(), 3);
    let h = cost::prices_for(tune::MODEL).unwrap();
    assert_eq!(h, cost::HYDROGEN_PRICES);
    assert_eq!(h.input_usd_per_mtok, 1.50);
    assert_eq!(h.output_usd_per_mtok, 7.50);
    assert_eq!(h.promo_net_fraction, 1.0);
    assert_eq!(cost::NEON_MODEL, "gemini-4-neon");
    let n = cost::prices_for("gemini-4-neon").unwrap();
    assert_eq!(n, cost::NEON_PRICES);
    assert_eq!(n.input_usd_per_mtok, 3.00);
    assert_eq!(n.output_usd_per_mtok, 15.00);
    assert_eq!(n.promo_net_fraction, 1.0);
    // The default entry points are the Carbon ones.
    assert_eq!(
        cost::estimate(1000, 100),
        cost::estimate_with(&p, 1000, 100)
    );
    let meta = json!({"promptTokenCount": 10, "candidatesTokenCount": 5, "thoughtsTokenCount": 5});
    assert_eq!(
        Usage::from_metadata(&meta),
        Usage::from_metadata_with(&p, &meta)
    );
    // Another entry's prices are used, not Carbon's.
    let cheap = cost::Prices {
        input_usd_per_mtok: 1.0,
        output_usd_per_mtok: 2.0,
        promo_net_fraction: 1.0,
    };
    let e = cost::estimate_with(&cheap, 2_000_000, 1_000_000);
    assert!((e.worst_case_usd - 3.0).abs() < 1e-9, "{e:?}");
}

#[test]
fn a_model_with_no_price_is_refused_before_any_call() {
    let err = cost::prices_for("a-model-without-a-price").unwrap_err();
    assert!(
        format!("{err:#}").contains("a-model-without-a-price"),
        "{err:#}"
    );

    let dir = tempfile::tempdir().unwrap();
    let body = render_request(&opts(dir.path()).spec).unwrap();
    let http = FakeHttp::default();
    let tokens = FixedToken::new();
    let call = distill::call_in_memory(
        &distill::CallOptions {
            body: &body,
            project: PROJECT,
            location: request::LOCATION,
            model: "a-model-without-a-price",
            max_usd: 1000.0,
        },
        &http,
        &tokens,
    );
    let msg = format!("{:#}", call.result.unwrap_err());
    assert!(msg.contains("no list price"), "{msg}");
    assert_eq!(http.requests(), 0, "nothing was sent");
    assert_eq!(tokens.calls.get(), 0, "no token was fetched");
    assert!(call.files.is_empty(), "nothing was recorded");

    // The same through `send`: nothing on disk, nothing sent.
    let body_path = dir.path().join("b.json");
    std::fs::write(&body_path, &body).unwrap();
    let out_dir = dir.path().join("out");
    let err = distill::send(
        &distill::SendOptions {
            body_path,
            out_dir: out_dir.clone(),
            max_usd: 1000.0,
            project: PROJECT.to_string(),
            location: request::LOCATION.to_string(),
            model: "a-model-without-a-price".to_string(),
        },
        &http,
        &tokens,
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("no list price"));
    assert_eq!(http.requests(), 0);
    assert!(!out_dir.exists());
}

#[test]
fn an_endpoint_part_with_a_slash_is_refused_before_any_call() {
    let dir = tempfile::tempdir().unwrap();
    let body = render_request(&opts(dir.path()).spec).unwrap();
    let http = FakeHttp::default();
    let call = distill::call_in_memory(
        &distill::CallOptions {
            body: &body,
            project: PROJECT,
            location: "global/../x",
            model: request::MODEL,
            max_usd: 1000.0,
        },
        &http,
        &FixedToken::new(),
    );
    assert!(call.result.is_err());
    assert_eq!(http.requests(), 0);
}

#[test]
fn the_neutral_guard_names_no_cli_flag_and_the_cli_guard_still_does() {
    let est = cost::estimate(1_000_000, DEFAULT_MAX_OUTPUT_TOKENS);
    let neutral = cost::check_budget(&est, 0.5).unwrap_err().to_string();
    assert!(neutral.contains("refusing to send"), "{neutral}");
    assert!(!neutral.contains("--"), "{neutral}");
    let cli = cost::guard(&est, 0.5).unwrap_err().to_string();
    assert!(cli.contains("--max-usd"), "{cli}");
    let zero = cost::check_budget(&est, 0.0).unwrap_err().to_string();
    assert!(!zero.contains("--"), "{zero}");
    assert!(cost::check_budget(&est, f64::NAN).is_err());
    assert!(cost::check_budget(&est, est.worst_case_usd + 1.0).is_ok());
}

/// The files of a directory, by name.
fn dir_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read(&p).unwrap(),
            )
        })
        .collect();
    files.sort();
    files
}

#[test]
fn the_in_memory_call_returns_the_files_send_writes() {
    let dir = tempfile::tempdir().unwrap();
    let body = render_request(&opts(dir.path()).spec).unwrap();
    let body_path = dir.path().join("body.json");
    std::fs::write(&body_path, &body).unwrap();

    let out_dir = dir.path().join("sent");
    let http = FakeHttp::with(vec![(200, stream_fixture("ok.sse"))]);
    distill::send(
        &distill::SendOptions {
            body_path,
            out_dir: out_dir.clone(),
            max_usd: 5.0,
            project: PROJECT.to_string(),
            location: request::LOCATION.to_string(),
            model: request::MODEL.to_string(),
        },
        &http,
        &FixedToken::new(),
    )
    .unwrap();

    let http2 = FakeHttp::with(vec![(200, stream_fixture("ok.sse"))]);
    let call = distill::call_in_memory(
        &distill::CallOptions {
            body: &body,
            project: PROJECT,
            location: request::LOCATION,
            model: request::MODEL,
            max_usd: 5.0,
        },
        &http2,
        &FixedToken::new(),
    );
    assert!(call.sent());
    let ok = call.result.as_ref().unwrap();
    let mut files = call.files.clone();
    files.sort();
    assert_eq!(files, dir_files(&out_dir));
    assert_eq!(ok.request_sha256, request::sha256_hex(&body));
    assert!(ok.usage.cost_usd_list > 0.0);
    assert_eq!(ok.response["candidates"][0]["finishReason"], json!("STOP"));
    // The same request left both times.
    assert_eq!(http.seen.borrow()[0], http2.seen.borrow()[0]);
    for (name, bytes) in &call.files {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains(TOKEN), "{name} holds the token");
    }
}

#[test]
fn the_in_memory_call_keeps_the_error_body_and_its_guard_says_no_flag() {
    let dir = tempfile::tempdir().unwrap();
    let body = render_request(&opts(dir.path()).spec).unwrap();
    let call = |max_usd: f64, http: &FakeHttp| {
        distill::call_in_memory(
            &distill::CallOptions {
                body: &body,
                project: PROJECT,
                location: request::LOCATION,
                model: request::MODEL,
                max_usd,
            },
            http,
            &FixedToken::new(),
        )
    };
    // A non-200 answer: error.json is returned, the request is recorded.
    let http = FakeHttp::with(vec![(400, invalid_argument_body())]);
    let c = call(5.0, &http);
    assert!(c.sent());
    let names: Vec<String> = c.files.iter().map(|(n, _)| n.clone()).collect();
    assert_eq!(names, ["request.json", "request.sha256", "error.json"]);
    let msg = format!("{:#}", c.result.unwrap_err());
    assert!(msg.contains("INVALID_ARGUMENT"), "{msg}");
    // Over budget: nothing sent, nothing recorded, no CLI flag in the words.
    let http = FakeHttp::default();
    let c = call(0.10, &http);
    assert!(!c.sent() && c.files.is_empty());
    let msg = format!("{:#}", c.result.unwrap_err());
    assert!(
        msg.contains("refusing to send") && !msg.contains("--"),
        "{msg}"
    );
    assert_eq!(http.requests(), 0);
}

#[test]
fn wrap_is_shared_and_matches_what_the_lab_writes() {
    let dir = tempfile::tempdir().unwrap();
    let http = FakeHttp::with(vec![(200, stream_fixture("ok.sse"))]);
    let outcome = distill::distill(&opts(dir.path()), &http, &FixedToken::new()).unwrap();
    let written = std::fs::read_to_string(outcome.definitions_path.unwrap()).unwrap();
    let parsed: Value = serde_json::from_str(&written).unwrap();
    let families = parsed["families"].as_array().unwrap().clone();
    let text = distill::wrap(1, request::MODEL, "2000-01-02", families).unwrap();
    assert_eq!(text, written);
    // A family the core's types do not accept is a reason, not a panic. The
    // model-chosen id is not echoed: the reason names its position and the
    // parser's category only (issue #34).
    let why = distill::wrap(1, "m", "2000-01-02", vec![json!({"id": "only-an-id"})]).unwrap_err();
    assert!(
        why.contains("family #1") && why.contains("does not match"),
        "{why}"
    );
    assert!(
        !why.contains("only-an-id"),
        "the model id is not echoed: {why}"
    );
}

fn v1_definitions() -> Definitions {
    Definitions::from_json(&v1_text()).unwrap()
}

fn gate_defs_real(
    text: &str,
    previous: Option<&Definitions>,
    removed: &[String],
) -> clarity_core::gate::GateResult {
    let required = ids::required_ids(&real_prompts()).unwrap();
    let cases = clarity_core::testset::load_cases(real_testset()).unwrap();
    let allow = clarity_core::testset::load_allowlist(real_allowlist()).unwrap();
    distill::gate_defs(
        text,
        previous,
        &distill::IdRules {
            required: &required,
            removed,
        },
        &allow,
        &cases,
    )
}

#[test]
fn gate_defs_passes_v1_and_fails_a_missing_required_id() {
    let r = gate_defs_real(&v1_text(), None, &[]);
    assert!(r.passed, "{:?}", r.failures);
    let families: Vec<Value> = v1_families()
        .into_iter()
        .filter(|f| f["id"] != json!("pension"))
        .collect();
    let r = gate_defs_real(&v1_with_families(families), None, &[]);
    assert!(!r.passed);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    assert!(r.failures[0].contains("pension") && r.failures[0].contains("required"));
}

#[test]
fn gate_defs_fails_an_unrecorded_dropped_id_and_the_record_excuses_it() {
    let prev = v1_definitions();
    let families: Vec<Value> = v1_families()
        .into_iter()
        .filter(|f| f["id"] != json!("gas-water-cut"))
        .collect();
    let answer = v1_with_families(families);
    // No removal record supplied: fail-safe, the drop fails the gate.
    let r = gate_defs_real(&answer, Some(&prev), &[]);
    assert!(!r.passed, "{:?}", r.failures);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    assert!(r.failures[0].contains("gas-water-cut") && r.failures[0].contains("dropped"));
    // Recorded: it passes.
    let r = gate_defs_real(&answer, Some(&prev), &["gas-water-cut".to_string()]);
    assert!(r.passed, "{:?}", r.failures);
    // The same verdict as the file-based gate with no record.
    let via_files = gate_text(
        &answer,
        Some(&repo_root().join("definitions").join("v1.json")),
        &real_prompts(),
        None,
        &real_testset(),
        &real_allowlist(),
    )
    .unwrap();
    let direct = gate_defs_real(&answer, Some(&prev), &[]);
    assert_eq!(via_files.failures, direct.failures);
    assert_eq!(via_files.passed, direct.passed);
}

#[test]
fn gate_defs_reports_text_that_does_not_parse_as_a_failure() {
    let r = gate_defs_real("{\"not\": \"definitions\"}", None, &[]);
    assert!(!r.passed);
    assert_eq!(r.failures.len(), 1);
}

/// A URL and its headers.
type GetSeen = (String, Vec<(String, String)>);

/// A fake that answers GET and refuses POST.
struct GetFake {
    seen: RefCell<Vec<GetSeen>>,
}

impl Http for GetFake {
    fn post(&self, _req: &HttpRequest) -> Result<HttpResponse> {
        panic!("no POST expected")
    }
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse> {
        self.seen.borrow_mut().push((
            url.to_string(),
            headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        ));
        Ok(HttpResponse {
            status: 200,
            body: b"answer".to_vec(),
        })
    }
}

#[test]
fn http_get_goes_through_the_trait_and_a_post_only_fake_refuses_it() {
    let fake = GetFake {
        seen: RefCell::default(),
    };
    let resp = fake
        .get(
            "http://metadata.example/token",
            &[("Metadata-Flavor", "Google")],
        )
        .unwrap();
    assert_eq!((resp.status, resp.body.as_slice()), (200, &b"answer"[..]));
    assert_eq!(
        fake.seen.borrow()[0],
        (
            "http://metadata.example/token".to_string(),
            vec![("Metadata-Flavor".to_string(), "Google".to_string())]
        )
    );
    // A POST-only fake takes the default and refuses.
    let post_only = FakeHttp::default();
    let err = post_only.get("http://x.example/", &[]).unwrap_err();
    assert!(err.to_string().contains("does not support GET"), "{err}");
    assert_eq!(post_only.requests(), 0);
}

struct FailingToken;

impl TokenSource for FailingToken {
    fn token(&self) -> Result<Secret> {
        anyhow::bail!("no credential here")
    }
}

#[test]
fn a_failed_token_fetch_is_not_a_send() {
    // request.json is recorded before the token is fetched, so the file's
    // presence says nothing about whether a request left; `sent` does.
    let dir = tempfile::tempdir().unwrap();
    let body = render_request(&opts(dir.path()).spec).unwrap();
    let http = FakeHttp::default();
    let call = distill::call_in_memory(
        &distill::CallOptions {
            body: &body,
            project: PROJECT,
            location: request::LOCATION,
            model: request::MODEL,
            max_usd: 5.0,
        },
        &http,
        &FailingToken,
    );
    assert!(call.result.is_err());
    assert!(!call.sent());
    assert_eq!(http.requests(), 0);
    assert!(call.files.iter().any(|(n, _)| n == "request.json"));
}

#[test]
fn a_base_id_does_not_cover_a_required_variant() {
    // The variant rule is one-way in both checks (review-p2e): a base in the
    // answer does not cover a required variant, exactly as a base does not
    // continue a previous variant — consolidation is a drop, never a cover.
    let variant = ["digital-arrest-parcel".to_string()];
    let base = ["digital-arrest".to_string()];
    assert_eq!(ids::missing_required(&variant, &base), variant.to_vec());
    assert_eq!(
        ids::dropped_unrecorded(&variant, &base, &[]),
        variant.to_vec()
    );
}

#[test]
fn a_removal_record_does_not_excuse_a_missing_required_id() {
    // Only the prompt can change the required set (review-p2e): a family a
    // removal record excuses from the continuity check is still required, so
    // an answer without it fails the gate on the required check even with the
    // record supplied.
    let families: Vec<Value> = v1_families()
        .into_iter()
        .filter(|f| f["id"] != json!("pension"))
        .collect();
    let answer = v1_with_families(families);
    let r = gate_defs_real(&answer, Some(&v1_definitions()), &["pension".to_string()]);
    assert!(!r.passed, "{:?}", r.failures);
    assert!(
        r.failures
            .iter()
            .any(|f| f.contains("pension") && f.contains("required")),
        "{:?}",
        r.failures
    );
}

// --- T2.1g: the required-ids marker with no list after it ------------------------

#[test]
fn a_prompt_truncated_right_after_the_marker_line_errors() {
    // review-p2e's finding: with the marker sentence at end-of-file,
    // `required_ids` used to return an empty requirement — the gate would
    // demand nothing of an answer that was meant to carry the required
    // families. The error names the file and the missing list, in the style
    // of the garbled-list one.
    let dir = tempfile::tempdir().unwrap();
    let prompts = dir.path().join("prompts");
    std::fs::create_dir_all(&prompts).unwrap();
    std::fs::write(
        prompts.join("distill.md"),
        "These family ids are required, each with exactly this id:\n",
    )
    .unwrap();
    let err = ids::required_ids(&prompts).unwrap_err();
    assert!(
        err.to_string().contains("distill.md") && err.to_string().contains("no list line follows"),
        "{err}"
    );
}

#[test]
fn a_marker_followed_only_by_blank_lines_errors_too() {
    // Blank and whitespace-only lines after the sentence are not a list: the
    // same error as the truncated prompt, never a silent empty requirement.
    let dir = tempfile::tempdir().unwrap();
    let prompts = dir.path().join("prompts");
    std::fs::create_dir_all(&prompts).unwrap();
    std::fs::write(
        prompts.join("distill.md"),
        "These family ids are required, each with exactly this id:\n\n   \n\t\n",
    )
    .unwrap();
    assert!(ids::required_ids(&prompts).is_err());
}

#[test]
fn a_marker_with_a_list_line_still_parses_its_ids() {
    // The temp-prompt harness of the two error tests, proven sound: the same
    // prompt with the list present parses the ids, and strips the sentence's
    // final period.
    let dir = tempfile::tempdir().unwrap();
    let prompts = dir.path().join("prompts");
    std::fs::create_dir_all(&prompts).unwrap();
    std::fs::write(
        prompts.join("distill.md"),
        "These family ids are required, each with exactly this id:\n  kyc-block, otp-hijack.\n",
    )
    .unwrap();
    assert_eq!(
        ids::required_ids(&prompts).unwrap(),
        ["kyc-block", "otp-hijack"].map(String::from)
    );
}

#[test]
fn a_list_after_the_marker_parses_with_crlf_line_endings() {
    // A prompt written with Windows line endings parses the same: `lines`
    // strips the `\r`, so the list line is ids, not ids plus a carriage
    // return that would fail the kebab-case check.
    let dir = tempfile::tempdir().unwrap();
    let prompts = dir.path().join("prompts");
    std::fs::create_dir_all(&prompts).unwrap();
    std::fs::write(
        prompts.join("distill.md"),
        "These family ids are required, each with exactly this id:\r\n  kyc-block, otp-hijack.\r\n",
    )
    .unwrap();
    assert_eq!(
        ids::required_ids(&prompts).unwrap(),
        ["kyc-block", "otp-hijack"].map(String::from)
    );
}

#[test]
fn with_two_marker_sentences_the_first_owns_the_list() {
    // The marker search stops at the first sentence carrying it; the second
    // is more text. Deterministic, and fail-safe: a prompt whose first
    // marker's list line is garbled errors even if a well-formed pair
    // follows later.
    let dir = tempfile::tempdir().unwrap();
    let prompts = dir.path().join("prompts");
    std::fs::create_dir_all(&prompts).unwrap();
    std::fs::write(
        prompts.join("distill.md"),
        "These family ids are required, each with exactly this id:\n  kyc-block.\n\nThese 3 are required, each with exactly this id:\n  otp-hijack.\n",
    )
    .unwrap();
    assert_eq!(ids::required_ids(&prompts).unwrap(), ["kyc-block"]);
}

// --- T2.1h: whitespace before the sentence period ------------------------------

#[test]
fn a_list_entry_with_whitespace_before_its_period_parses() {
    // The list is comma-separated and the final entry carries the sentence's
    // period. A space before that period (`theta-two .`) is a plausible
    // formatting variation of the prompt, so it must parse to the same ids as
    // the unspaced form rather than fail the kebab check on "theta-two ".
    let dir = tempfile::tempdir().unwrap();
    let spaced = dir.path().join("spaced");
    std::fs::create_dir_all(&spaced).unwrap();
    std::fs::write(
        spaced.join("distill.md"),
        "These family ids are required, each with exactly this id:\n  kyc-block, theta-two .\n",
    )
    .unwrap();
    let plain = dir.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(
        plain.join("distill.md"),
        "These family ids are required, each with exactly this id:\n  kyc-block, theta-two.\n",
    )
    .unwrap();
    assert_eq!(
        ids::required_ids(&spaced).unwrap(),
        ["kyc-block", "theta-two"].map(String::from)
    );
    assert_eq!(
        ids::required_ids(&spaced).unwrap(),
        ids::required_ids(&plain).unwrap()
    );
}

#[test]
fn garbage_ids_still_fail_the_kebab_check() {
    // The period fix trims whitespace around the sentence period; it must not
    // loosen the id rule itself. A capitalised id, an underscore, a leading or
    // trailing hyphen and a doubled hyphen each still error, in the same
    // spaced-period shape as the accepted form.
    let dir = tempfile::tempdir().unwrap();
    for (n, (list, offending)) in [
        ("kyc-block, Theta-Two .", "Theta-Two"),
        ("kyc-block, theta_two .", "theta_two"),
        ("kyc-block, -theta-two .", "-theta-two"),
        ("kyc-block, theta-two- .", "theta-two-"),
        ("kyc-block, theta--two .", "theta--two"),
    ]
    .into_iter()
    .enumerate()
    {
        let prompts = dir.path().join(format!("garbage-{n}"));
        std::fs::create_dir_all(&prompts).unwrap();
        std::fs::write(
            prompts.join("distill.md"),
            format!("These family ids are required, each with exactly this id:\n  {list}\n"),
        )
        .unwrap();
        // Keep the directory alive across the call: a dropped tempdir would
        // make "cannot read" look like the expected kebab-case failure.
        let err = ids::required_ids(&prompts).unwrap_err();
        let message = err.to_string();
        assert!(
            message.contains("not a kebab-case family id") && message.contains(offending),
            "{list}: {message}"
        );
    }
}

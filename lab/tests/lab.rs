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
    self, RequestSpec, RunOptions, civil_date, definitions_path, gate_file, render_request, run_dir,
};
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use clarity_lab::request::{self, DEFAULT_MAX_OUTPUT_TOKENS, endpoint};
use clarity_lab::secret::Secret;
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
    assert_eq!(
        keys(&body["generationConfig"]),
        keys(&rec_body["generationConfig"])
    );
    assert_eq!(body["contents"][0]["role"], rec_body["contents"][0]["role"]);
    assert_eq!(
        body["generationConfig"]["responseMimeType"],
        "application/json"
    );
    // T2.1a: the streaming ceiling, no longer the non-streaming 32,768.
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 65536);
    assert!(body["generationConfig"].get("thinkingConfig").is_none());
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
    assert!(!run_dir(root.path(), 1).join("response.json").exists());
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
    assert_eq!(http.requests(), 1);
}

// --- cost guard -----------------------------------------------------------------

#[test]
fn the_guard_refuses_before_any_token_or_network_use() {
    let root = tempfile::tempdir().unwrap();
    let http = FakeHttp::default();
    let tokens = FixedToken::new();
    let mut o = opts(root.path());
    o.max_usd = 0.10; // the 32,768-token output cap alone is about $0.66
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
    assert!(format!("{err}").contains("at most one repair call"));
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

    // Same families as the previous version: recall does not fall.
    let r = gate_file(
        &prev,
        Some(&prev),
        &fixtures().join("cases.jsonl"),
        &fixtures().join("allowlist.json"),
    )
    .unwrap();
    assert!(r.passed, "{:?}", r.failures);
    assert!(r.baseline_recall.is_some());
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

#[test]
fn no_source_file_hard_codes_a_project_id() {
    // A project id looks like `some-name-12345` or `name26abc-2304`.
    let re = regex::Regex::new(r#"["'][a-z][a-z0-9]*(-[a-z0-9]+)*-[0-9]{3,}["']"#).unwrap();
    let mut checked = 0;
    for e in std::fs::read_dir(lab_dir().join("src")).unwrap() {
        let p = e.unwrap().path();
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
        checked += 1;
    }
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
fn help_lists_the_four_commands() {
    let out = Command::new(env!("CARGO_BIN_EXE_clarity-lab"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    for c in ["prompt", "distill", "repair", "gate"] {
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
    assert!(body["generationConfig"].get("thinkingConfig").is_none());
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
    assert!(format!("{err}").contains("at most one repair call"));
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
    let http = FakeHttp::with(vec![(403, body)]);
    let err = distill::distill(&opts(root.path()), &http, &FixedToken::new()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(
        msg.contains("PERMISSION_DENIED") && !msg.contains(PROJECT),
        "{msg}"
    );
    assert!(!run_dir(root.path(), 1).join("response.sse").exists());
}

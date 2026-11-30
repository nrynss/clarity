//! T2.2's tests: the real distillation prompt in `lab/prompts/` renders, its
//! response schema agrees with the core's `Family` type, and the rendered
//! body carries no test-set text. All offline.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use clarity_core::definitions::{
    Ask, BENIGN_PROBES, COMMON_WORDS, Definitions, Family, Localized, Rule, Severity,
    estimate_tokens, limits,
};
use clarity_core::normalize;
use clarity_lab::cost;
use clarity_lab::distill::{RequestSpec, render_request};
use clarity_lab::request::{DEFAULT_MAX_OUTPUT_TOKENS, sha256_hex};
use serde_json::{Value, json};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn prompts_dir() -> PathBuf {
    repo_root().join("lab").join("prompts")
}

fn spec() -> RequestSpec {
    RequestSpec {
        prompts: prompts_dir(),
        version: 1,
        previous: None,
        max_output_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
    }
}

fn body() -> Value {
    serde_json::from_slice(&render_request(&spec()).unwrap()).unwrap()
}

/// The text Carbon reads: the system instruction and the user turn.
fn prompt_text(body: &Value) -> String {
    let user = body
        .pointer("/contents/0/parts/0/text")
        .and_then(Value::as_str)
        .unwrap();
    let system = body
        .pointer("/systemInstruction/parts/0/text")
        .and_then(Value::as_str)
        .unwrap_or("");
    format!("{system}\n{user}")
}

fn schema() -> Value {
    let text = std::fs::read_to_string(prompts_dir().join("families.schema.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

// --- a small JSON Schema validator ---------------------------------------------

/// The keywords the schema may use. An unknown keyword fails the test, so
/// this validator can never silently skip a constraint the schema states.
const KEYWORDS: &[&str] = &[
    "type",
    "description",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "enum",
    "pattern",
    "minLength",
    "maxLength",
    "minItems",
    "maxItems",
    "minimum",
    "maximum",
];

fn validate(schema: &Value, v: &Value, path: &str, errs: &mut Vec<String>) {
    let s = schema.as_object().expect("a schema is an object");
    for k in s.keys() {
        assert!(
            KEYWORDS.contains(&k.as_str()),
            "schema keyword {k:?} at {path} is not checked by this test"
        );
    }
    let mut err = |m: String| errs.push(format!("{path}: {m}"));
    if let Some(t) = s.get("type").and_then(Value::as_str) {
        let ok = match t {
            "object" => v.is_object(),
            "array" => v.is_array(),
            "string" => v.is_string(),
            "integer" => v.is_u64() || v.is_i64(),
            "boolean" => v.is_boolean(),
            other => panic!("type {other:?} not handled"),
        };
        if !ok {
            err(format!("expected {t}"));
            return;
        }
    }
    if let Some(e) = s.get("enum").and_then(Value::as_array)
        && !e.contains(v)
    {
        err(format!("{v} is not one of {e:?}"));
    }
    if let Some(text) = v.as_str() {
        let n = text.chars().count() as u64;
        if let Some(min) = s.get("minLength").and_then(Value::as_u64)
            && n < min
        {
            err(format!("shorter than {min}"));
        }
        if let Some(max) = s.get("maxLength").and_then(Value::as_u64)
            && n > max
        {
            err(format!("longer than {max}"));
        }
        if let Some(p) = s.get("pattern").and_then(Value::as_str)
            && !regex::Regex::new(p).unwrap().is_match(text)
        {
            err(format!("{text:?} does not match {p}"));
        }
    }
    if let Some(n) = v.as_i64() {
        if let Some(min) = s.get("minimum").and_then(Value::as_i64)
            && n < min
        {
            err(format!("below {min}"));
        }
        if let Some(max) = s.get("maximum").and_then(Value::as_i64)
            && n > max
        {
            err(format!("above {max}"));
        }
    }
    if let Some(a) = v.as_array() {
        let n = a.len() as u64;
        if let Some(min) = s.get("minItems").and_then(Value::as_u64)
            && n < min
        {
            err(format!("fewer than {min} items"));
        }
        if let Some(max) = s.get("maxItems").and_then(Value::as_u64)
            && n > max
        {
            err(format!("more than {max} items"));
        }
        if let Some(items) = s.get("items") {
            for (i, item) in a.iter().enumerate() {
                validate(items, item, &format!("{path}[{i}]"), errs);
            }
        }
    }
    if let Some(o) = v.as_object() {
        let props = s.get("properties").and_then(Value::as_object);
        if let Some(req) = s.get("required").and_then(Value::as_array) {
            for r in req {
                let r = r.as_str().unwrap();
                if !o.contains_key(r) {
                    errs.push(format!("{path}: missing {r}"));
                }
            }
        }
        for (k, val) in o {
            match props.and_then(|p| p.get(k)) {
                Some(sub) => validate(sub, val, &format!("{path}.{k}"), errs),
                None => {
                    if s.get("additionalProperties") == Some(&Value::Bool(false)) {
                        errs.push(format!("{path}: unknown field {k}"));
                    }
                }
            }
        }
    }
}

fn schema_errors(v: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    validate(&schema(), v, "$", &mut errs);
    errs
}

fn wrap(families: &Value) -> Definitions {
    let file = json!({
        "schema": 1,
        "version": 1,
        "generated_by": "hand-written test",
        "generated_at": "2026-11-14",
        "families": families,
    });
    serde_json::from_value(file).expect("deserialises into the core's types")
}

fn family(id: &str) -> Value {
    json!({
        "id": id,
        "name": { "en": "Parcel held for a customs fee" },
        "impersonates": "courier",
        "severity": "medium",
        "asks_for": ["money", "link_click"],
        "phrases": ["held at customs", "customs clearance fee", "release your parcel"],
        "regex": ["parcel[^.]{0,40}(held|stuck|seized)[^.]{0,40}(fee|duty|charges)"],
        "sender_patterns": [],
        "min_hits": 2,
        "explanation": { "en": "Couriers never hold a parcel until you pay a fee by link." },
        "action": { "en": "Do not pay. Track the parcel on the courier's own app." }
    })
}

const REQUIRED: [&str; 22] = [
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
];

/// A response as Carbon should write it, valid under the schema: one family
/// per required id, the courier family's shape reused for all but one.
fn valid_response() -> Value {
    let mut families: Vec<Value> = REQUIRED
        .iter()
        .filter(|id| **id != "relative-new-number")
        .map(|id| family(id))
        .collect();
    families.push(json!(
            {
                "id": "relative-new-number",
                "name": { "en": "Relative on a new number" },
                "impersonates": "relative",
                "severity": "low",
                "asks_for": ["money"],
                "phrases": ["this is my new number", "save this number", "my phone fell"],
                "regex": ["new number[^.]{0,60}(send|transfer|need)[^.]{0,20}(rs|money|urgently)"],
                "sender_patterns": ["^\\+?[0-9][0-9 -]{9,15}$"],
                "min_hits": 2,
                "explanation": { "en": "A new number asking for money may not be your relative." },
                "action": { "en": "Call your relative on the number you already have." }
            }
    ));
    json!({ "families": families })
}

// --- (a) the real prompt renders ----------------------------------------------

#[test]
fn prompt_command_renders_the_real_prompts_for_version_1() {
    let out = Command::new(env!("CARGO_BIN_EXE_clarity-lab"))
        .arg("--root")
        .arg(repo_root())
        .args(["prompt", "--version", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "prompt failed");
    assert_eq!(out.stdout, render_request(&spec()).unwrap());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains(&sha256_hex(&out.stdout)));

    let body: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        body.pointer("/generationConfig/responseJsonSchema"),
        Some(&schema())
    );
    assert!(body.pointer("/systemInstruction/parts/0/text").is_some());
    let text = prompt_text(&body);
    assert!(text.contains("definitions, version 1"));
    assert!(!text.contains("{{"), "an unreplaced placeholder is left");
}

#[test]
fn the_rendered_body_is_well_inside_the_input_and_cost_limits() {
    let bytes = render_request(&spec()).unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(estimate_tokens(&text) < 100_000);
    let est = cost::estimate(bytes.len(), DEFAULT_MAX_OUTPUT_TOKENS);
    // The bound covers the streamed 65,536-token output cap (T2.1a, user decision).
    assert!(est.worst_case_usd < 2.0, "{est:?}");
}

// --- (b) the schema and the core agree ----------------------------------------

#[test]
fn a_response_valid_under_the_schema_passes_the_core() {
    let resp = valid_response();
    assert_eq!(schema_errors(&resp), Vec::<String>::new());
    let defs = wrap(&resp["families"]);
    assert_eq!(defs.validate(), vec![]);
}

#[test]
fn the_example_family_in_the_prompt_passes_the_schema_and_the_core() {
    let text = std::fs::read_to_string(prompts_dir().join("distill.md")).unwrap();
    let block = text
        .split("```json\n")
        .nth(1)
        .and_then(|rest| rest.split("\n```").next())
        .expect("distill.md carries one example family");
    let example: Value = serde_json::from_str(block).unwrap();
    let mut errs = Vec::new();
    validate(
        &schema()["properties"]["families"]["items"],
        &example,
        "$.families[0]",
        &mut errs,
    );
    assert_eq!(errs, Vec::<String>::new());
    assert_eq!(wrap(&json!([example])).validate(), vec![]);
}

#[test]
fn the_schema_rejects_shapes_the_core_rejects() {
    let bad = |edit: &dyn Fn(&mut Value)| {
        let mut r = valid_response();
        edit(&mut r["families"][0]);
        assert!(
            !schema_errors(&r).is_empty(),
            "accepted {}",
            r["families"][0]
        );
    };
    bad(&|f| f["id"] = json!("fam_courier_fee_01"));
    bad(&|f| f["id"] = json!("Courier-Fee"));
    bad(&|f| f["severity"] = json!("critical"));
    bad(&|f| f["asks_for"] = json!(["bank_details"]));
    bad(&|f| f["asks_for"] = json!([]));
    bad(&|f| f["min_hits"] = json!(0));
    bad(&|f| f["typo"] = json!(1));
    bad(&|f| f["name"]["fr"] = json!("Colis"));
    bad(&|f| {
        f.as_object_mut().unwrap().remove("action");
    });
    bad(&|f| f["explanation"]["en"] = json!("x".repeat(91)));
    bad(&|f| f["phrases"] = json!(vec!["held at customs"; 13]));
}

#[test]
fn the_schema_names_every_family_field_and_nothing_else() {
    let s = schema();
    let item = &s["properties"]["families"]["items"];
    let props: BTreeSet<&str> = item["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let required: BTreeSet<&str> = item["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let fam: Family = serde_json::from_value(family("courier-fee")).unwrap();
    let core_fields: BTreeSet<String> = serde_json::to_value(&fam)
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let core_fields: BTreeSet<&str> = core_fields.iter().map(String::as_str).collect();
    assert_eq!(props, core_fields);
    assert_eq!(required, core_fields);

    // Localized text: English only under schema 1, and only keys the core knows.
    for f in ["name", "explanation", "action"] {
        let loc = &item["properties"][f];
        assert_eq!(loc["required"], json!(["en"]));
        assert_eq!(loc["additionalProperties"], json!(false));
        let keys: Vec<&String> = loc["properties"].as_object().unwrap().keys().collect();
        assert_eq!(keys, vec!["en"]);
        let _: Localized = serde_json::from_value(json!({"en": "x"})).unwrap();
    }
}

fn every_severity() -> Vec<Severity> {
    // A new variant fails to compile here until the schema is updated.
    let all = vec![Severity::Low, Severity::Medium, Severity::High];
    for s in &all {
        match s {
            Severity::Low | Severity::Medium | Severity::High => {}
        }
    }
    all
}

fn every_ask() -> Vec<Ask> {
    let all = vec![
        Ask::Money,
        Ask::Otp,
        Ask::Credentials,
        Ask::PersonalInfo,
        Ask::RemoteAccess,
        Ask::LinkClick,
        Ask::CallBack,
    ];
    for a in &all {
        match a {
            Ask::Money
            | Ask::Otp
            | Ask::Credentials
            | Ask::PersonalInfo
            | Ask::RemoteAccess
            | Ask::LinkClick
            | Ask::CallBack => {}
        }
    }
    all
}

#[test]
fn the_schema_enums_are_exactly_the_core_enums() {
    let s = schema();
    let item = &s["properties"]["families"]["items"]["properties"];
    let sev: Vec<Value> = every_severity()
        .iter()
        .map(|v| serde_json::to_value(v).unwrap())
        .collect();
    assert_eq!(item["severity"]["enum"], Value::Array(sev));
    let asks: Vec<Value> = every_ask()
        .iter()
        .map(|v| serde_json::to_value(v).unwrap())
        .collect();
    assert_eq!(item["asks_for"]["items"]["enum"], Value::Array(asks));
}

#[test]
fn the_schema_limits_sit_inside_the_core_limits() {
    let s = schema();
    let p = &s["properties"]["families"]["items"]["properties"];
    let n = |v: &Value| v.as_u64().unwrap() as usize;
    // No families count upper bound here: the array carries `minItems` 1 and
    // no `maxItems` (T2.2a removed the bounds, the verified cause of the v1
    // 400; T2.1d put back `minItems` 1, which p1 proved accepted). What
    // bounds the answer's size is the prompt's prose demand and the streamed
    // output cap, pinned by `the_families_array_is_at_least_one_with_no_upper_bound`.
    // Offline, the core only rejects an empty file or a prompt projection
    // over the token budget; it does not check the 36-to-42 demand or
    // the 22 required ids.
    assert!(n(&p["id"]["maxLength"]) <= limits::MAX_ID_CHARS);
    assert!(n(&p["name"]["properties"]["en"]["maxLength"]) <= limits::MAX_NAME_CHARS);
    assert!(n(&p["impersonates"]["maxLength"]) <= limits::MAX_IMPERSONATES_CHARS);
    assert!(n(&p["explanation"]["properties"]["en"]["maxLength"]) <= limits::MAX_EXPLANATION_CHARS);
    assert!(n(&p["action"]["properties"]["en"]["maxLength"]) <= limits::MAX_ACTION_CHARS);
    assert!(n(&p["phrases"]["maxItems"]) <= limits::MAX_PHRASES);
    assert!(n(&p["phrases"]["items"]["minLength"]) >= *limits::PHRASE_CHARS.start());
    assert!(n(&p["phrases"]["items"]["maxLength"]) <= *limits::PHRASE_CHARS.end());
    assert!(n(&p["regex"]["maxItems"]) <= limits::MAX_REGEX);
    assert!(n(&p["regex"]["items"]["maxLength"]) <= limits::MAX_PATTERN_CHARS);
    assert!(n(&p["sender_patterns"]["maxItems"]) <= limits::MAX_SENDER_PATTERNS);
    assert!(n(&p["sender_patterns"]["items"]["maxLength"]) <= limits::MAX_PATTERN_CHARS);
    assert!(n(&p["min_hits"]["minimum"]) >= 1);

    // The id pattern is the core's kebab-case rule.
    let id = regex::Regex::new(p["id"]["pattern"].as_str().unwrap()).unwrap();
    for ok in ["courier-fee", "kyc-block", "sim-deactivation-2"] {
        assert!(id.is_match(ok), "{ok}");
    }
    for bad in ["fam_kyc_01", "Kyc-Block", "kyc--block", "-kyc", "kyc-", ""] {
        assert!(!id.is_match(bad), "{bad}");
    }
}

#[test]
fn the_families_array_is_at_least_one_with_no_upper_bound() {
    // T2.2a: the bounds values 22/42 were the verified cause of the v1 400 —
    // the ladder sent p1 (families bounds 1/2, accepted) and p9 (v1's 22/42,
    // rejected). T2.1d (user decision, after T2.3's empty answer): the array
    // carries `minItems` 1, which p1 proved accepted, so Carbon cannot close
    // with `[]`, and still no `maxItems`. The count beyond one rests on the
    // prompt's prose demand and the streamed output cap; offline, the core
    // rejects only an empty file or a prompt projection over the token
    // budget. The item's own
    // `asks_for` bounds stay: accepted p1 carried them.
    let s = schema();
    let fams = &s["properties"]["families"];
    assert_eq!(fams.get("minItems"), Some(&json!(1)), "{fams}");
    assert!(
        fams.get("maxItems").is_none(),
        "the families array has an upper bound again: {fams}"
    );
    let sent = body()
        .pointer("/generationConfig/responseJsonSchema/properties/families")
        .unwrap()
        .clone();
    assert_eq!(sent.get("minItems"), Some(&json!(1)), "{sent}");
    assert!(
        sent.get("maxItems").is_none(),
        "the sent schema has an upper bound on the families array again: {sent}"
    );
    assert!(
        prompt_text(&body()).contains("Write between 36 and 42 families"),
        "the prompt's prose demand for the count is gone"
    );
    assert_eq!(
        body().pointer("/generationConfig/maxOutputTokens"),
        Some(&json!(DEFAULT_MAX_OUTPUT_TOKENS)),
        "the streamed output cap is not what bounds the answer's size"
    );
}

fn recorded_answer(run: &str) -> Value {
    let path = repo_root().join("lab").join("runs").join("v1").join(run);
    let response: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let text = clarity_lab::request::extract_output(&response).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn the_schema_rejects_the_empty_answer_and_takes_the_38_family_one() {
    // T2.1d's `minItems: 1` against what Carbon really sent: the second
    // attempt's `{"families": []}` (the bound-free schema allowed it) now
    // fails the schema, and the third attempt's 38 families pass it, so no
    // upper bound was needed for an answer of that size.
    let empty = recorded_answer("attempt-2/response.json");
    assert_eq!(empty, json!({"families": []}));
    let errs = schema_errors(&empty);
    assert!(
        errs.iter().any(|e| e.contains("fewer than 1 items")),
        "{errs:?}"
    );
    let full = recorded_answer("response.json");
    assert_eq!(full["families"].as_array().unwrap().len(), 38);
    assert_eq!(schema_errors(&full), Vec::<String>::new());
}

// --- (c) no test-set text -----------------------------------------------------

#[test]
fn the_rendered_body_carries_no_test_set_text() {
    let raw = String::from_utf8(render_request(&spec()).unwrap()).unwrap();
    let text = prompt_text(&body());
    let norm = normalize(&text);
    let cases =
        std::fs::read_to_string(repo_root().join("testset").join("messages.jsonl")).unwrap();
    let mut checked = 0;
    for line in cases.lines().filter(|l| !l.trim().is_empty()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let t = case["text"].as_str().unwrap();
        let id = case["id"].as_str().unwrap();
        assert!(!text.contains(t), "test case {id} is in the prompt");
        assert!(!raw.contains(t), "test case {id} is in the body");
        assert!(
            !norm.contains(&normalize(t)),
            "test case {id} is in the prompt"
        );
        checked += 1;
    }
    assert!(checked >= 300, "only {checked} test cases read");

    // Nor the test set's fictional world: its senders and contacts.
    let allow: Value = serde_json::from_str(
        &std::fs::read_to_string(repo_root().join("testset").join("allowlist.json")).unwrap(),
    )
    .unwrap();
    let lower = raw.to_lowercase();
    for s in allow["senders"].as_array().unwrap() {
        let s = s.as_str().unwrap().to_lowercase();
        assert!(!lower.contains(&s), "test-set sender {s} is in the body");
    }
    for c in allow["contacts"].as_array().unwrap() {
        let c = c.as_str().unwrap();
        assert!(!raw.contains(c), "a test-set contact is in the body");
    }
}

// --- the prompt states the core's rules as the core has them ------------------

fn line_after<'a>(text: &'a str, marker: &str) -> &'a str {
    let start = text
        .find(marker)
        .unwrap_or_else(|| panic!("{marker:?} missing"))
        + marker.len();
    let rest = &text[start..];
    &rest[..rest.find('\n').unwrap_or(rest.len())]
}

#[test]
fn the_prompt_lists_the_core_common_words_and_everyday_sentences() {
    let text = prompt_text(&body());

    let listed = line_after(&text, "The common words are: ");
    let listed = &listed[..listed.find(". So ").unwrap()];
    let listed: BTreeSet<&str> = listed.split(", ").collect();
    let core: BTreeSet<&str> = COMMON_WORDS
        .iter()
        .copied()
        .filter(|w| w.is_ascii())
        .collect();
    assert_eq!(listed, core);

    let probes = line_after(
        &text,
        "any of these everyday sentences (`regex_too_broad`): ",
    );
    for p in BENIGN_PROBES {
        assert!(probes.contains(&format!("\"{p}\"")), "probe {p:?} missing");
    }
    assert_eq!(probes.matches('"').count(), BENIGN_PROBES.len() * 2);
}

#[test]
fn the_prompt_names_every_family_rule_code() {
    let text = prompt_text(&body());
    // The lab writes the top-level fields itself; every other rule is the
    // model's to meet.
    let lab_owned = [
        Rule::Schema,
        Rule::Version,
        Rule::GeneratedBy,
        Rule::GeneratedAt,
        Rule::NoFamilies,
    ];
    for rule in Rule::ALL.iter().filter(|r| !lab_owned.contains(r)) {
        let code = serde_json::to_value(rule).unwrap();
        let code = code.as_str().unwrap();
        assert!(
            text.contains(&format!("`{code}`")),
            "rule {code} not in the prompt"
        );
    }
}

#[test]
fn the_prompt_carries_evidence_and_requires_every_corpus_family() {
    let text = prompt_text(&body());
    let coverage = line_after(&text, "the evidence below has a section for each):\n\n");
    let required: BTreeSet<&str> = coverage.trim_end_matches('.').split(", ").collect();

    let corpus = repo_root().join("corpus");
    let mut families = BTreeSet::new();
    for entry in std::fs::read_dir(&corpus).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let stem = path
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .replace('_', "-");
        let lines = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<Value> = lines
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(
            text.contains(&format!("\n### {stem}: ")),
            "no evidence for {stem}"
        );
        if stem == "genuine" {
            // Every genuine look-alike is shown: they are what no family may match.
            for l in &lines {
                assert!(text.contains(l["text"].as_str().unwrap()));
            }
        } else {
            let shown = lines
                .iter()
                .filter(|l| text.contains(l["text"].as_str().unwrap()))
                .count();
            assert!(shown >= 12, "{stem}: only {shown} lines shown");
            families.insert(stem);
        }
    }
    let families: BTreeSet<&str> = families.iter().map(String::as_str).collect();
    assert_eq!(required, families);
    assert_eq!(families, REQUIRED.into_iter().collect());
}

/// The v1 body of 5c189cdc (the second T2.3 attempt): the body this one must
/// equal once T2.1d's two additions are taken out.
const T2_3_BODY_SHA256: &str = "5c189cdcd11815f11e7ebace7b3f72985890699ce9fec15f27d89f3d20257f61";
const T2_3_BODY_BYTES: usize = 112_067;

#[test]
fn the_body_differs_from_the_t2_3_body_only_by_thinking_low_and_min_items_1() {
    // T2.1d: two user-decided additions, nothing else. Take them out of the
    // rendered body and what is left must be the bytes T2.3's second attempt
    // sent (same pretty-printing, same key order).
    let mut v = body();
    let config = v["generationConfig"].as_object_mut().unwrap();
    assert_eq!(
        config.remove("thinkingConfig"),
        Some(json!({"thinkingLevel": "LOW"}))
    );
    let families = v
        .pointer_mut("/generationConfig/responseJsonSchema/properties/families")
        .unwrap()
        .as_object_mut()
        .unwrap();
    assert_eq!(families.remove("minItems"), Some(json!(1)));
    let old = serde_json::to_vec_pretty(&v).unwrap();
    assert_eq!(old.len(), T2_3_BODY_BYTES);
    assert_eq!(sha256_hex(&old), T2_3_BODY_SHA256);
}

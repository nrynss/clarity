//! The input contract (`docs/brain.md`) and the service identity, offline.

use std::cell::RefCell;
use std::path::PathBuf;

use clarity_brain::identity::{METADATA_TOKEN_URL, MetadataTokens};
use clarity_brain::submission::{RawSubmission, Stage, accept};
use clarity_core::redact;
use clarity_lab::auth::TokenSource;
use clarity_lab::http::{Http, HttpRequest, HttpResponse};
use serde_json::{Value, json};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn doc() -> Value {
    json!({
        "schema": 1,
        "text": "Your water connection will be cut tonight. Pay at water-desk.example/[PATH].",
        "verdict": "ASK",
        "stage": "settled",
        "definitions_version": 1,
        "lang": "en",
        "channel": "sms",
        "consent": {"accepted": true, "screen": 1},
        "created_at": "2026-11-15T08:00:00Z",
    })
}

fn raw(id: &str, doc: Value) -> RawSubmission {
    RawSubmission {
        id: id.to_string(),
        doc,
    }
}

#[test]
fn the_fixture_submissions_are_already_redacted() {
    let dir = repo().join("brain/tests/fixtures/submissions");
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let text = v["text"].as_str().unwrap();
        assert_eq!(
            redact(text),
            text,
            "{} is a redaction fixed point",
            p.display()
        );
        n += 1;
    }
    assert!(n >= 5);
}

#[test]
fn the_documented_example_is_accepted() {
    let md = std::fs::read_to_string(repo().join("docs/brain.md")).unwrap();
    let section = md
        .split("## Input contract")
        .nth(1)
        .expect("docs/brain.md has an Input contract section");
    let block = section
        .split("```json")
        .nth(1)
        .and_then(|b| b.split("```").next())
        .expect("the section has a JSON example");
    let v: Value = serde_json::from_str(block).expect("the example is JSON");
    let s = accept(&raw("Xq3vT9bLm2Pz8kWd1RfA", v)).expect("the example is accepted");
    assert!(!s.redaction_changed);
}

#[test]
fn a_conforming_document_is_accepted_unchanged() {
    let s = accept(&raw("abc-123_X", doc())).unwrap();
    assert_eq!(s.text, doc()["text"]);
    assert!(!s.redaction_changed);
    assert_eq!(s.stage, Stage::Settled);
}

#[test]
fn the_stage_is_spelt_as_the_core_spells_it() {
    use clarity_core::engine::Stage as Core;
    for (core, ours) in [
        (Core::Settled, Stage::Settled),
        (Core::NeedsModel, Stage::NeedsModel),
    ] {
        assert_eq!(
            serde_json::to_value(core).unwrap(),
            serde_json::to_value(ours).unwrap()
        );
    }
}

#[test]
fn identity_and_extra_fields_are_rejected_without_quoting_them() {
    let secretish = "0123456789-device";
    for field in ["device_id", "sender", "uid", "account"] {
        let mut d = doc();
        d[field] = Value::from(secretish);
        let r = accept(&raw("a1", d)).unwrap_err();
        assert_eq!(
            r.reason,
            "the document does not match the submission contract"
        );
        assert!(!format!("{r:?}").contains(secretish));
    }
}

#[test]
fn every_contract_rule_rejects() {
    let cases: Vec<(&str, Value)> = vec![
        ("schema", json!({"schema": 2})),
        (
            "consent",
            json!({"consent": {"accepted": false, "screen": 1}}),
        ),
        (
            "screen",
            json!({"consent": {"accepted": true, "screen": 99}}),
        ),
        ("empty", json!({"text": "   "})),
        ("long", json!({"text": "a".repeat(4001)})),
        ("real", json!({"verdict": "REAL"})),
        ("lang", json!({"lang": "fr"})),
        ("channel", json!({"channel": "email"})),
        ("stage", json!({"stage": "unknown"})),
    ];
    for (what, patch) in cases {
        let mut d = doc();
        for (k, v) in patch.as_object().unwrap() {
            d[k] = v.clone();
        }
        assert!(accept(&raw("a1", d)).is_err(), "{what} is rejected");
    }
    let mut d = doc();
    d.as_object_mut().unwrap().remove("consent");
    assert!(
        accept(&raw("a1", d)).is_err(),
        "a missing consent is rejected"
    );
    for bad_id in ["", "has space", "../up", &"x".repeat(65)] {
        let r = accept(&raw(bad_id, doc())).unwrap_err();
        assert_eq!(r.id, "<invalid id>");
    }
}

/// A URL and its headers.
type Seen = (String, Vec<(String, String)>);

struct FakeMetadata {
    answer: (u16, Vec<u8>),
    seen: RefCell<Vec<Seen>>,
}

impl Http for FakeMetadata {
    fn post(&self, _req: &HttpRequest) -> anyhow::Result<HttpResponse> {
        panic!("the metadata server is only ever read")
    }

    fn get(&self, url: &str, headers: &[(&str, &str)]) -> anyhow::Result<HttpResponse> {
        self.seen.borrow_mut().push((
            url.to_string(),
            headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        ));
        Ok(HttpResponse {
            status: self.answer.0,
            body: self.answer.1.clone(),
        })
    }
}

#[test]
fn the_service_identity_comes_from_the_metadata_server() {
    let src = MetadataTokens {
        http: FakeMetadata {
            answer: (
                200,
                br#"{"access_token":"fake-access","expires_in":3599,"token_type":"Bearer"}"#
                    .to_vec(),
            ),
            seen: RefCell::new(Vec::new()),
        },
    };
    assert_eq!(src.token().unwrap().expose(), "fake-access");
    let seen = src.http.seen.borrow();
    assert_eq!(seen[0].0, METADATA_TOKEN_URL);
    assert!(
        seen[0]
            .1
            .contains(&("Metadata-Flavor".to_string(), "Google".to_string()))
    );
}

#[test]
fn a_metadata_error_says_the_status_and_nothing_from_the_body() {
    let src = MetadataTokens {
        http: FakeMetadata {
            answer: (403, b"forbidden: echo-of-something-private".to_vec()),
            seen: RefCell::new(Vec::new()),
        },
    };
    let e = src.token().unwrap_err().to_string();
    assert!(e.contains("403"));
    assert!(!e.contains("echo-of-something-private"));
    let empty = MetadataTokens {
        http: FakeMetadata {
            answer: (200, b"{}".to_vec()),
            seen: RefCell::new(Vec::new()),
        },
    };
    assert!(empty.token().is_err());
}

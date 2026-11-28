//! The exported `scan` gives what `clarity-core` gives.
//!
//! `scan` is a plain Rust function on a native target, so these tests call
//! exactly what the browser calls, parse its JSON, and compare it with
//! `clarity_core::assess` run directly on the same message, with the same
//! definitions (`definitions/v2.json`) and the same empty allowlist, for every
//! English case in the test set.

use clarity_core::testset::load_cases;
use clarity_core::{Allowlist, Definitions, Lang, Message, Verdict};
use clarity_wasm::{definitions_version, scan};
use serde_json::Value;

fn repo(relative: &str) -> String {
    format!("{}/../{relative}", env!("CARGO_MANIFEST_DIR"))
}

fn json_str(v: &Value, key: &str) -> String {
    v[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is a string"))
        .to_string()
}

fn code<T: serde::Serialize>(x: T) -> String {
    serde_json::to_value(x)
        .expect("serialises")
        .as_str()
        .expect("a string")
        .to_string()
}

#[test]
fn scan_matches_core_on_the_whole_english_test_set() {
    let defs = Definitions::load(repo("definitions/v2.json")).expect("v2 loads");
    let allowlist = Allowlist::default();
    let cases = load_cases(repo("testset/messages.jsonl")).expect("test set loads");
    let english: Vec<_> = cases.iter().filter(|c| c.lang == Lang::En).collect();
    assert!(english.len() > 300, "the English test set is all here");

    let mut same = 0;
    for c in &english {
        let core = clarity_core::assess(
            Some(&defs),
            &allowlist,
            Message {
                text: &c.text,
                sender: c.sender.as_deref(),
            },
        );
        let out: Value = serde_json::from_str(&scan(&c.text, c.sender.clone())).expect("JSON");

        assert_eq!(json_str(&out, "floor"), code(core.floor), "{} floor", c.id);
        assert_eq!(json_str(&out, "stage"), code(core.stage), "{} stage", c.id);
        assert_eq!(
            json_str(&out, "reason"),
            code(core.reason),
            "{} reason",
            c.id
        );
        assert_eq!(
            json_str(&out, "without_model"),
            code(core.finalize(None)),
            "{} verdict without a model",
            c.id
        );

        let family = out["family"]["id"].as_str().map(str::to_string);
        assert_eq!(
            family,
            core.hits.first().map(|h| h.family.clone()),
            "{} family",
            c.id
        );
        let hit_ids: Vec<&str> = out["hits"]
            .as_array()
            .expect("hits")
            .iter()
            .map(|h| h["id"].as_str().expect("id"))
            .collect();
        let core_ids: Vec<&str> = core.hits.iter().map(|h| h.family.as_str()).collect();
        assert_eq!(hit_ids, core_ids, "{} hits", c.id);
        if let Some(h) = core.hits.first() {
            let words: Vec<&str> = out["family"]["words"]
                .as_array()
                .expect("words")
                .iter()
                .map(|w| w.as_str().expect("word"))
                .collect();
            assert_eq!(words, h.evidence, "{} words", c.id);
        }

        let signals: Vec<&str> = out["signals"]
            .as_array()
            .expect("signals")
            .iter()
            .map(|s| s.as_str().expect("signal"))
            .collect();
        assert_eq!(signals, core.signals.names(), "{} signals", c.id);
        assert_eq!(
            out["risk"].as_bool(),
            Some(core.signals.any_risk()),
            "{} risk",
            c.id
        );
        same += 1;
    }
    assert_eq!(same, english.len());
    println!("scan matches clarity-core on {same} English test-set cases");
}

#[test]
fn bundled_definitions_are_v2() {
    let defs = Definitions::load(repo("definitions/v2.json")).expect("v2 loads");
    assert_eq!(definitions_version(), defs.definitions().version);
    assert_eq!(definitions_version(), 2);
}

/// The three examples the page offers, by test-set id.
fn case_text(id: &str) -> (String, Option<String>) {
    let cases = load_cases(repo("testset/messages.jsonl")).expect("test set loads");
    let c = cases.into_iter().find(|c| c.id == id).expect("case exists");
    (c.text, c.sender)
}

#[test]
fn page_examples_answer_as_the_page_says() {
    let (text, sender) = case_text("en-016");
    let out: Value = serde_json::from_str(&scan(&text, sender)).expect("JSON");
    assert_eq!(out["floor"], "FAKE");
    assert_eq!(out["stage"], "settled");
    assert_eq!(out["family"]["id"], "courier-fee");

    let (text, sender) = case_text("en-054");
    let out: Value = serde_json::from_str(&scan(&text, sender)).expect("JSON");
    assert_eq!(out["floor"], "ASK");
    assert_eq!(out["stage"], "needs_model");
}

#[test]
fn a_message_asking_for_money_is_never_real() {
    for text in [
        "Hi, it is me. Please send Rs 5000 to this account today, I will return it tomorrow.",
        "Pay the fee now to keep your number active.",
    ] {
        let out: Value = serde_json::from_str(&scan(text, None)).expect("JSON");
        assert_eq!(out["risk"], true, "{text}");
        assert_ne!(out["floor"], code(Verdict::Real), "{text}");
        assert_ne!(out["without_model"], code(Verdict::Real), "{text}");
    }
}

#[test]
fn a_blank_sender_counts_as_none() {
    let text = "Your parcel could not be delivered. Pay Rs 25 redelivery fee.";
    assert_eq!(scan(text, Some("   ".into())), scan(text, None));
}

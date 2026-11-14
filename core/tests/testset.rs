//! Checks on the synthetic test set itself, plus a no-definitions baseline.

use std::path::PathBuf;

use clarity_core::brands;
use clarity_core::definitions::Definitions;
use clarity_core::gate::gate;
use clarity_core::signals::detect;
use clarity_core::testset::{Case, Channel, evaluate, load_allowlist, load_cases};
use clarity_core::{Lang, Verdict};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn cases() -> Vec<Case> {
    load_cases(root().join("testset/messages.jsonl")).expect("test set loads")
}

#[test]
fn covers_every_label_and_language() {
    let cs = cases();
    for lang in Lang::ALL {
        for label in [Verdict::Real, Verdict::Fake, Verdict::Ask] {
            let n = cs
                .iter()
                .filter(|c| c.lang == lang && c.label == label)
                .count();
            assert!(n >= 5, "only {n} {label:?} cases in {lang:?}");
        }
    }
}

#[test]
fn ids_match_language() {
    for c in cases() {
        assert!(c.id.starts_with(&format!("{}-", c.lang.code())), "{}", c.id);
    }
}

/// The invariant applied to the labels: a message the core lexicon sees
/// asking for money / OTP / credentials / urgency must not be labelled REAL.
#[test]
fn real_labels_carry_no_risk_signal() {
    let bad: Vec<String> = cases()
        .into_iter()
        .filter(|c| c.label == Verdict::Real)
        .filter_map(|c| {
            let s = detect(&c.text);
            s.any_risk()
                .then(|| format!("{} {:?}: {}", c.id, s.names(), c.text))
        })
        .collect();
    assert!(
        bad.is_empty(),
        "REAL cases with risk signals:\n{}",
        bad.join("\n")
    );
}

#[test]
fn no_brands() {
    for c in cases() {
        assert_eq!(brands::find(&c.text), None, "{}", c.id);
        if let Some(s) = &c.sender {
            assert_eq!(brands::find(s), None, "{} sender", c.id);
        }
    }
}

#[test]
fn urls_use_reserved_tlds() {
    let url = regex::Regex::new(r"https?://([^/\s]+)").unwrap();
    for c in cases() {
        for m in url.captures_iter(&c.text) {
            assert!(m[1].ends_with(".example"), "{}: {}", c.id, &m[1]);
        }
    }
}

/// Every run of 10+ digits must be undiallable: after an optional 91 the
/// first digit is 0, which no Indian mobile number starts with.
#[test]
fn numbers_are_undiallable() {
    let num = regex::Regex::new(r"\+?\d(?:[\s-]?\d){9,}").unwrap();
    let all = cases();
    let allow = load_allowlist(root().join("testset/allowlist.json")).unwrap();
    let texts = all
        .iter()
        .flat_map(|c| [Some(c.text.as_str()), c.sender.as_deref()])
        .flatten()
        .chain(allow.contacts.iter().map(String::as_str));
    for t in texts {
        for m in num.find_iter(t) {
            let d: String = m.as_str().chars().filter(|c| c.is_ascii_digit()).collect();
            let local = if d.len() > 10 {
                &d[d.len() - 10..]
            } else {
                &d[..]
            };
            assert!(
                local.starts_with('0'),
                "diallable-looking number {:?} in {t:?}",
                m.as_str()
            );
        }
    }
}

/// With no definitions at all the engine must already never call a REAL
/// message FAKE, and the floor must never be REAL for a message whose
/// lexicon signals carry risk.
#[test]
fn baseline_without_definitions() {
    let allow = load_allowlist(root().join("testset/allowlist.json")).unwrap();
    let cs = cases();
    let r = evaluate(None, &allow, &cs);
    assert!(r.real_false_fake.is_empty());
    assert_eq!(r.fake_caught.len(), 0);
    eprintln!("baseline confusion (label -> floor): {:?}", r.confusion);
    eprintln!(
        "FAKE left at REAL floor without definitions: {:?}",
        r.fake_floor_real
    );
}

/// Allowlisted, clean REAL messages settle as REAL with no model call.
#[test]
fn allowlisted_real_messages_settle_real() {
    let allow = load_allowlist(root().join("testset/allowlist.json")).unwrap();
    for c in cases().into_iter().filter(|c| c.label == Verdict::Real) {
        let Some(sender) = c.sender.as_deref() else {
            continue;
        };
        if allow.matches(sender).is_none() {
            continue;
        }
        let a = clarity_core::assess(
            None,
            &allow,
            clarity_core::Message {
                text: &c.text,
                sender: Some(sender),
            },
        );
        assert_eq!(a.floor, Verdict::Real, "{} {:?}", c.id, a.signals);
    }
}

#[test]
fn fixture_definitions_pass_the_gate() {
    let allow = load_allowlist(root().join("testset/allowlist.json")).unwrap();
    let defs = Definitions::from_json(include_str!("fixtures/defs_small.json")).unwrap();
    let g = gate(defs, None, &allow, &cases());
    assert!(g.passed, "{:#?}", g.failures);
    let r = g.report.unwrap();
    assert!(r.fake_recall() > 0.0);
    eprintln!(
        "fixture recall {:.3}; warnings {:?}",
        r.fake_recall(),
        g.warnings
    );
}

#[test]
fn gate_fails_on_a_real_false_fake_and_on_recall_drop() {
    let allow = load_allowlist(root().join("testset/allowlist.json")).unwrap();
    let good = Definitions::from_json(include_str!("fixtures/defs_small.json")).unwrap();

    let mut greedy = good.clone();
    greedy.families[1].phrases.push("debited".into());
    let g = gate(greedy, None, &allow, &cases());
    assert!(!g.passed);
    assert!(
        g.failures
            .iter()
            .any(|f| f.contains("REAL message(s) called FAKE")),
        "{:?}",
        g.failures
    );

    let mut weaker = good.clone();
    weaker.families.remove(1);
    let g = gate(weaker, Some(good), &allow, &cases());
    assert!(!g.passed);
    assert!(
        g.failures.iter().any(|f| f.contains("recall fell")),
        "{:?}",
        g.failures
    );
}

#[test]
fn gate_fails_on_invalid_schema() {
    let allow = load_allowlist(root().join("testset/allowlist.json")).unwrap();
    let mut defs = Definitions::from_json(include_str!("fixtures/defs_small.json")).unwrap();
    defs.schema = 999;
    let g = gate(defs, None, &allow, &cases());
    assert!(!g.passed);
    assert!(
        g.failures.iter().any(|f| f.contains("schema")),
        "{:?}",
        g.failures
    );
}

#[test]
fn gate_passes_when_recall_not_dropped() {
    let allow = load_allowlist(root().join("testset/allowlist.json")).unwrap();
    let good = Definitions::from_json(include_str!("fixtures/defs_small.json")).unwrap();
    let same = good.clone();
    let g = gate(same, Some(good), &allow, &cases());
    assert!(g.passed, "{:?}", g.failures);
}

#[test]
fn ask_called_fake_is_counted() {
    let allow = load_allowlist(root().join("testset/allowlist.json")).unwrap();
    let defs = Definitions::from_json(include_str!("fixtures/defs_small.json"))
        .unwrap()
        .compile()
        .unwrap();
    let case = Case {
        id: "en-ask-fake".to_string(),
        lang: Lang::En,
        label: Verdict::Ask,
        channel: Channel::Sms,
        sender: None,
        text: "update your kyc now".to_string(),
        note: None,
    };
    let r = evaluate(Some(&defs), &allow, &[case]);
    assert_eq!(r.ask_total, 1);
    assert_eq!(r.ask_called_fake, 1);
}

#[test]
fn report_serializes_to_json() {
    let allow = load_allowlist(root().join("testset/allowlist.json")).unwrap();
    let defs = Definitions::from_json(include_str!("fixtures/defs_small.json"))
        .unwrap()
        .compile()
        .unwrap();
    let mut cs = cases();
    if let Some(first) = cs.first().cloned() {
        let mut h = first;
        h.id = "en-h-999".to_string();
        cs.push(h);
    }
    let r = evaluate(Some(&defs), &allow, &cs);
    let json = serde_json::to_string(&r).unwrap();
    assert!(json.contains("by_language"));
    assert!(r.by_language.contains_key("en"));
    assert!(r.by_language.contains_key("hi"));
    assert!(r.by_language.contains_key("ml"));
    assert!(r.held_out.is_some());
}

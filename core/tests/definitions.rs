use clarity_core::definitions::{Definitions, LoadError, Severity};
use clarity_core::engine::{Reason, Stage};
use clarity_core::{Allowlist, Message, Verdict, assess, normalize};

const FIXTURE: &str = include_str!("fixtures/defs_small.json");

fn defs() -> Definitions {
    Definitions::from_json(FIXTURE).expect("fixture parses")
}

fn issues_after(edit: impl FnOnce(&mut Definitions)) -> Vec<String> {
    let mut d = defs();
    edit(&mut d);
    d.validate().into_iter().map(|i| i.to_string()).collect()
}

fn assert_rejects(edit: impl FnOnce(&mut Definitions), needle: &str) {
    let issues = issues_after(edit);
    assert!(
        issues.iter().any(|i| i.contains(needle)),
        "expected an issue containing {needle:?}, got {issues:#?}"
    );
}

#[test]
fn fixture_is_valid() {
    assert_eq!(defs().validate(), vec![]);
    defs().compile().expect("compiles");
}

#[test]
fn rejects_unknown_fields() {
    let bad = FIXTURE.replacen(
        "\"min_hits\": 1,",
        "\"min_hits\": 1, \"trust_me\": true,",
        1,
    );
    assert!(matches!(
        Definitions::from_json(&bad),
        Err(LoadError::Json(_))
    ));
}

#[test]
fn rejects_bad_and_empty_matching_regex() {
    assert_rejects(|d| d.families[0].regex.push("(unclosed".into()), "regex");
    assert_rejects(
        |d| d.families[0].regex.push("a*".into()),
        "matches empty text",
    );
}

#[test]
fn rejects_duplicate_and_malformed_ids() {
    assert_rejects(
        |d| d.families[1].id = d.families[0].id.clone(),
        "duplicate id",
    );
    assert_rejects(|d| d.families[0].id = "KYC Block".into(), "kebab-case");
}

#[test]
fn rejects_brands_pii_and_real_urls() {
    assert_rejects(
        |d| d.families[0].phrases.push("your sbi account".into()),
        "third-party mark",
    );
    assert_rejects(
        |d| d.families[0].explanation.en = "Call 9876543210 to verify.".into(),
        "5+ digits",
    );
    assert_rejects(
        |d| d.families[0].action.en = "See https://bank.co.in/help".into(),
        "URL host",
    );
    assert_rejects(
        |d| d.families[0].action.en = "Write to help@bank.in".into(),
        "e-mail",
    );
    // Reserved TLDs are fine.
    assert!(
        issues_after(|d| d.families[0].action.en = "See http://help.example".into()).is_empty()
    );
}

#[test]
fn rejects_wrong_script_and_empty_text() {
    assert_rejects(
        |d| d.families[0].explanation.hi = "Banks never do this.".into(),
        "Devanagari",
    );
    assert_rejects(|d| d.families[0].name.ml = "KYC".into(), "Malayalam");
    assert_rejects(
        |d| d.families[0].action.en = " ".into(),
        "action.en is empty",
    );
}

#[test]
fn rejects_impossible_min_hits_and_no_patterns() {
    assert_rejects(|d| d.families[0].min_hits = 0, "min_hits");
    assert_rejects(|d| d.families[2].min_hits = 9, "min_hits");
    assert_rejects(
        |d| {
            d.families[1].phrases.clear();
            d.families[1].regex.clear();
        },
        "at least one phrase or regex",
    );
}

#[test]
fn rejects_over_budget() {
    assert_rejects(
        |d| {
            let f = d.families[0].clone();
            d.families = (0..60)
                .map(|i| {
                    let mut g = f.clone();
                    g.id = format!("family-{i}");
                    g
                })
                .collect();
        },
        "families (max",
    );
    assert_rejects(
        |d| {
            let long = "ബാങ്ക് ".repeat(39);
            for f in &mut d.families {
                f.explanation.ml = long.clone();
            }
            let f = d.families[0].clone();
            d.families.extend((0..40).map(|i| {
                let mut g = f.clone();
                g.id = format!("pad-{i}");
                g
            }));
        },
        "prompt projection",
    );
}

#[test]
fn scan_matches_phrases_regex_and_sender_across_scripts() {
    let c = defs().compile().unwrap();
    let hits = c.scan(&normalize("Dear Customer, UPDATE your KYC now"), None);
    assert_eq!(hits[0].family, "kyc-account-block");

    let hits = c.scan(&normalize("₹12,500 प्रोसेसिंग फीस जमा करें"), None);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].family, "fee-to-receive");

    // Low-severity family needs both the phrase and the look-alike sender.
    assert!(
        c.scan(&normalize("dear customer, hello"), Some("AX-ZEPHBK"))
            .is_empty()
    );
    let hits = c.scan(&normalize("dear customer, hello"), Some("AX-ZEPHBNK"));
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].severity, Severity::Low);
}

#[test]
fn scan_survives_zero_width_tricks() {
    let c = defs().compile().unwrap();
    let hits = c.scan(&normalize("update your K\u{200B}Y\u{200D}C"), None);
    assert_eq!(hits.len(), 1);
}

fn allow() -> Allowlist {
    Allowlist {
        senders: vec!["ZEPHBK".into()],
        contacts: vec!["+91 01234 56789".into()],
    }
}

#[test]
fn engine_routes_each_situation() {
    let c = defs().compile().unwrap();
    let a = |text: &str, sender: Option<&str>| assess(Some(&c), &allow(), Message { text, sender });

    let x = a(
        "Your account will be blocked. Update your KYC.",
        Some("AX-ZEPHBNK"),
    );
    assert_eq!(
        (x.floor, x.stage, x.reason),
        (Verdict::Fake, Stage::Settled, Reason::DefinitionMatch)
    );

    let x = a("Dear customer, hello", Some("AX-ZEPHBNK"));
    assert_eq!(
        (x.floor, x.stage, x.reason),
        (Verdict::Ask, Stage::NeedsModel, Reason::WeakDefinitionMatch)
    );

    let x = a("Please send 2000 till Monday", Some("+91 01234 56789"));
    assert_eq!(
        (x.floor, x.stage, x.reason),
        (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals)
    );

    let x = a("Rs 500 debited from A/c XX4521.", Some("VM-ZEPHBK-T"));
    assert_eq!(
        (x.floor, x.stage, x.reason),
        (Verdict::Real, Stage::Settled, Reason::Allowlisted)
    );

    let x = a("Mega sale! http://sale.example", Some("VK-OFFERS"));
    assert_eq!(
        (x.floor, x.stage, x.reason),
        (Verdict::Ask, Stage::NeedsModel, Reason::Caution)
    );

    let x = a("See you at the meeting on Friday", None);
    assert_eq!(
        (x.floor, x.stage, x.reason),
        (Verdict::Real, Stage::NeedsModel, Reason::Benign)
    );
}

#[test]
fn fake_hit_beats_allowlist() {
    let c = defs().compile().unwrap();
    let x = assess(
        Some(&c),
        &allow(),
        Message {
            text: "Pay the processing fee to get your prize",
            sender: Some("+91 01234 56789"),
        },
    );
    assert_eq!(x.floor, Verdict::Fake);
    assert!(x.allowlisted.is_some());
}

#[test]
fn model_cannot_rescue_a_risky_message() {
    let x = assess(
        None,
        &allow(),
        Message {
            text: "Share the OTP you received, urgent",
            sender: Some("+91 01234 56789"),
        },
    );
    assert_eq!(x.finalize(Some(Verdict::Real)), Verdict::Ask);
    assert_eq!(x.finalize(None), Verdict::Ask);
    assert_eq!(x.finalize(Some(Verdict::Fake)), Verdict::Fake);
}

#[test]
fn model_can_flag_a_benign_looking_message() {
    let x = assess(
        None,
        &Allowlist::default(),
        Message {
            text: "Hi, is this Priya?",
            sender: None,
        },
    );
    assert_eq!(x.floor, Verdict::Real);
    assert_eq!(x.finalize(Some(Verdict::Ask)), Verdict::Ask);
}

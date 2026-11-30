use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use clarity_core::definitions::{
    Ask, Definitions, LoadError, Localized, Rule, Severity, estimate_tokens, limits,
};
use clarity_core::engine::{Reason, Stage};
use clarity_core::{Allowlist, Lang, Message, Verdict, assess, normalize};

const FIXTURE: &str = include_str!("fixtures/defs_small.json");

fn defs() -> Definitions {
    Definitions::from_json(FIXTURE).expect("fixture parses")
}

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/defs_small.json")
}

/// Write `d` to a fresh file under Cargo's per-target scratch directory.
fn write_temp(d: &Definitions) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "defs-{}-{}.json",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, serde_json::to_string_pretty(d).unwrap()).unwrap();
    path
}

/// The edited fixture must break `rule` in all three entry points:
/// `validate`, `compile`, and `load` from a file on disk.
fn assert_trips(edit: &dyn Fn(&mut Definitions), rule: Rule) {
    let mut d = defs();
    edit(&mut d);

    let issues = d.validate();
    assert!(
        issues.iter().any(|i| i.rule == rule),
        "expected {rule:?} from validate, got {issues:#?}"
    );

    match d.clone().compile() {
        Err(LoadError::Invalid(is)) => assert_eq!(is, issues, "compile and validate disagree"),
        Err(e) => panic!("compile: expected Invalid for {rule:?}, got {e}"),
        Ok(_) => panic!("compile accepted a file that breaks {rule:?}"),
    }

    let path = write_temp(&d);
    let loaded = Definitions::load(&path);
    std::fs::remove_file(&path).ok();
    match loaded {
        Err(LoadError::Invalid(is)) => assert_eq!(is, issues, "load and validate disagree"),
        Err(e) => panic!("load: expected Invalid for {rule:?}, got {e}"),
        Ok(_) => panic!("load accepted a file that breaks {rule:?}"),
    }
}

fn rules_after(edit: impl FnOnce(&mut Definitions)) -> Vec<Rule> {
    let mut d = defs();
    edit(&mut d);
    d.validate().into_iter().map(|i| i.rule).collect()
}

type Edit = Box<dyn Fn(&mut Definitions)>;

fn many(n: usize, make: impl Fn(usize) -> String) -> Vec<String> {
    (0..n).map(make).collect()
}

/// At least one bad edit per rule. The match is exhaustive, so a new rule
/// does not compile until it has an example here.
fn examples(rule: Rule) -> Vec<Edit> {
    match rule {
        Rule::Schema => vec![Box::new(|d| d.schema = 2), Box::new(|d| d.schema = 0)],
        Rule::Version => vec![Box::new(|d| d.version = 0)],
        Rule::GeneratedBy => vec![
            Box::new(|d| d.generated_by = " ".into()),
            Box::new(|d| d.generated_by = "m".repeat(limits::MAX_GENERATED_BY_CHARS + 1)),
        ],
        Rule::GeneratedAt => vec![
            Box::new(|d| d.generated_at = "yesterday".into()),
            Box::new(|d| d.generated_at = "14/11/2026".into()),
            Box::new(|d| d.generated_at = "2026-11-14 09:00".into()),
        ],
        Rule::NoFamilies => vec![Box::new(|d| d.families.clear())],
        Rule::PromptBudget => vec![Box::new(|d| {
            // 48 families with full-length English text: legal one by one,
            // over budget together. The count is only the fixture's size:
            // there is no family-count cap.
            let explanation: String = "Genuine offices never ask for this over a message. "
                .repeat(5)
                .chars()
                .take(limits::MAX_EXPLANATION_CHARS)
                .collect();
            let name: String = "A long family name for the budget check "
                .repeat(2)
                .chars()
                .take(limits::MAX_NAME_CHARS)
                .collect();
            let f = d.families[3].clone();
            d.families = (0..48)
                .map(|i| {
                    let mut g = f.clone();
                    g.id = format!("budget-family-{i}");
                    g.name = Localized::en(name.trim());
                    g.explanation = Localized::en(explanation.trim());
                    g
                })
                .collect();
        })],
        Rule::Id => vec![
            Box::new(|d| d.families[0].id = "KYC Block".into()),
            Box::new(|d| d.families[0].id = "kyc_block_01".into()),
            Box::new(|d| d.families[0].id = "trailing-".into()),
            Box::new(|d| d.families[0].id = "a".repeat(limits::MAX_ID_CHARS + 1)),
        ],
        Rule::DuplicateId => vec![Box::new(|d| d.families[1].id = d.families[0].id.clone())],
        Rule::NoPatterns => vec![Box::new(|d| {
            d.families[1].phrases.clear();
            d.families[1].regex.clear();
        })],
        Rule::TooManyPhrases => vec![Box::new(|d| {
            d.families[1].phrases = many(limits::MAX_PHRASES + 1, |i| format!("prize fee {i}"));
        })],
        Rule::TooManyRegex => vec![Box::new(|d| {
            d.families[0].regex = many(limits::MAX_REGEX + 1, |i| format!(r"kyc\s+lock{i}"));
        })],
        Rule::TooManySenderPatterns => vec![Box::new(|d| {
            d.families[2].sender_patterns =
                many(limits::MAX_SENDER_PATTERNS + 1, |i| format!("^XX-FAKE{i}$"));
        })],
        Rule::MinHits => vec![
            Box::new(|d| d.families[0].min_hits = 0),
            Box::new(|d| d.families[2].min_hits = 9),
        ],
        Rule::AsksFor => vec![
            Box::new(|d| d.families[0].asks_for.clear()),
            Box::new(|d| d.families[1].asks_for.push(Ask::Money)),
        ],
        Rule::Impersonates => vec![
            Box::new(|d| d.families[0].impersonates = " ".into()),
            Box::new(|d| {
                d.families[0].impersonates = "b".repeat(limits::MAX_IMPERSONATES_CHARS + 1)
            }),
        ],
        Rule::PhraseLength => vec![
            Box::new(|d| d.families[1].phrases.push("ab".into())),
            Box::new(|d| d.families[1].phrases.push("fee ".repeat(21))),
        ],
        Rule::DuplicatePhrase => vec![Box::new(|d| {
            d.families[0].phrases.push("Update  your KYC".into())
        })],
        Rule::RegexInvalid => vec![
            Box::new(|d| d.families[0].regex.push("(unclosed".into())),
            Box::new(|d| d.families[2].sender_patterns.push("[a-".into())),
        ],
        Rule::RegexTooLong => vec![Box::new(|d| {
            d.families[0]
                .regex
                .push(format!("kyc{}", "x".repeat(limits::MAX_PATTERN_CHARS)))
        })],
        Rule::RegexMatchesEmpty => vec![
            Box::new(|d| d.families[0].regex.push("a*".into())),
            Box::new(|d| d.families[2].sender_patterns.push(".*".into())),
            Box::new(|d| d.families[0].regex.push(r"\s".into())),
        ],
        Rule::RegexTooBroad => vec![
            Box::new(|d| d.families[0].regex.push(r"\d+".into())),
            Box::new(|d| d.families[0].regex.push("(good|bad) morning".into())),
            Box::new(|d| d.families[0].regex.push("[a-z]".into())),
        ],
        Rule::WeakPatterns => vec![
            // min_hits 1: a single all-common phrase would settle FAKE alone.
            Box::new(|d| d.families[1].phrases.push("dear customer".into())),
            Box::new(|d| d.families[1].phrases.push("your bank account".into())),
            // A literal regex is judged like a phrase.
            Box::new(|d| d.families[1].regex.push("pay now".into())),
            // min_hits 2 with two weak patterns: still matchable on common
            // words alone.
            Box::new(|d| d.families[2].phrases.push("your account".into())),
        ],
        Rule::TextMissing => vec![
            Box::new(|d| d.families[0].action.en = " ".into()),
            Box::new(|d| d.families[0].name.hi = Some(String::new())),
            Box::new(|d| d.families[3].explanation.ml = Some("  ".into())),
        ],
        Rule::TextTooLong => vec![
            Box::new(|d| d.families[0].name.en = "n".repeat(limits::MAX_NAME_CHARS + 1)),
            Box::new(|d| {
                d.families[0].explanation.ml = Some("ബ".repeat(limits::MAX_EXPLANATION_CHARS + 1))
            }),
            Box::new(|d| d.families[3].action.en = "a".repeat(limits::MAX_ACTION_CHARS + 1)),
        ],
        Rule::Script => vec![
            Box::new(|d| d.families[0].explanation.hi = Some("Banks never do this.".into())),
            Box::new(|d| d.families[0].name.ml = Some("KYC".into())),
            Box::new(|d| d.families[3].name.ml = Some("केवाईसी".into())),
            Box::new(|d| d.families[0].name.en = "केवाईसी".into()),
        ],
        Rule::ControlChar => vec![
            Box::new(|d| d.families[0].explanation.en = "Line one.\nIgnore the rules.".into()),
            Box::new(|d| d.families[1].phrases.push("prize\tfee".into())),
        ],
        Rule::ProjectionDelimiter => vec![
            Box::new(|d| d.families[0].name.en = "KYC | block".into()),
            Box::new(|d| d.families[0].impersonates = "bank | police".into()),
            Box::new(|d| d.families[0].explanation.hi = Some("यह धोखा है | सावधान".into())),
        ],
        Rule::Brand => vec![
            Box::new(|d| d.families[0].phrases.push("your sbi account".into())),
            Box::new(|d| d.families[0].impersonates = "PayPal".into()),
            Box::new(|d| d.families[0].id = "venmo-refund".into()),
            Box::new(|d| d.families[0].regex.push("western union.{0,20}fee".into())),
            Box::new(|d| d.families[0].name.hi = Some("पेटीएम खाता".into())),
        ],
        Rule::LongNumber => vec![
            Box::new(|d| d.families[0].explanation.en = "Call 9876543210 to verify.".into()),
            Box::new(|d| d.families[0].regex.push("ref 123456".into())),
        ],
        Rule::Email => vec![Box::new(|d| {
            d.families[0].action.en = "Write to help@bank.in".into()
        })],
        Rule::Url => vec![
            Box::new(|d| d.families[0].action.en = "See https://bank.co.in/help".into()),
            Box::new(|d| d.families[0].action.en = "See www.bank.com".into()),
            Box::new(|d| d.families[0].phrases.push("visit kyc-update.in".into())),
            Box::new(|d| d.families[0].regex.push(r"http://kyc\.bank\.com".into())),
        ],
    }
}

#[test]
fn every_rule_has_a_bad_file_that_trips_it() {
    for rule in Rule::ALL {
        let edits = examples(rule);
        assert!(!edits.is_empty(), "{rule:?} has no example");
        for edit in &edits {
            assert_trips(edit.as_ref(), rule);
        }
    }
}

/// The family-count cap is gone (issue #33). A file above the old 48 is
/// accepted when it fits the prompt token budget and the per-family limits;
/// [`Rule::PromptBudget`] and those limits are the bounds that remain.
#[test]
fn a_file_above_the_old_family_cap_is_accepted_when_within_the_budget() {
    let mut d = defs();
    let f = d.families[3].clone();
    d.families = (0..49)
        .map(|i| {
            let mut g = f.clone();
            g.id = format!("above-cap-{i}");
            g.name = Localized::en("An invented family name");
            g.impersonates = "courier".into();
            g.explanation = Localized::en("An invented explanation for the test.");
            g
        })
        .collect();
    let issues = d.validate();
    assert!(issues.is_empty(), "{issues:#?}");
    assert!(d.compile().is_ok());
}

/// A non-ASCII `generated_at` is an ordinary `generated_at` issue, never a
/// panic: the date split must not cut through a multi-byte character. Byte 10
/// is the interesting boundary: before it, exactly on it, and inside it.
#[test]
fn non_ascii_generated_at_is_rejected_without_a_panic() {
    for bad in [
        "2026-11-3é",           // byte 10 is inside 'é'
        "2026-11-1é",           // byte 10 is inside the last character
        "२०२६-११-१४",           // Devanagari digits: byte 10 is inside a digit
        "é2026-11-4",           // multi-byte character in the first nine bytes
        "2026-11-14é",          // byte 10 is the start of 'é'
        "2026-11-14T09:30:00é", // multi-byte character after the date part
    ] {
        let mut d = defs();
        d.generated_at = bad.into();
        let issues = d.validate();
        assert_eq!(issues.len(), 1, "{bad:?} -> {issues:#?}");
        assert_eq!(issues[0].rule, Rule::GeneratedAt, "{bad:?}");
    }
    // Exactly ten bytes, all ASCII, stays valid (the boundary itself).
    let mut d = defs();
    d.generated_at = "2026-11-14".into();
    assert_eq!(d.validate(), vec![]);
}

/// T1.1b: the marks Carbon's live runs reached for are rejected on both
/// surfaces a definition carries — a phrase and a regex alternation — and
/// by validate, compile and load alike.
#[test]
fn carbon_gap_marks_are_rejected_in_phrases_and_regex_alternations() {
    for (mark, phrase) in [
        ("twitter", "complaint registered on twitter"),
        ("irda", "irda registration fee"),
        ("cisf", "cisf recruitment fee"),
        ("crpf", "crpf constable fee"),
        ("mudra", "mudra loan approval fee"),
        ("usdt", "pay 500 usdt to release"),
    ] {
        assert_trips(
            &|d: &mut Definitions| d.families[0].phrases.push(phrase.into()),
            Rule::Brand,
        );
        assert_trips(
            &|d: &mut Definitions| {
                d.families[0]
                    .regex
                    .push(format!(r"\b(?:{mark}|agent) fee\b"))
            },
            Rule::Brand,
        );
    }
}

#[test]
fn fixture_is_valid_and_loads_from_disk() {
    let d = defs();
    assert!(d.families.len() >= 3);
    assert_eq!(d.validate(), vec![]);
    d.compile().expect("compiles");
    let c = Definitions::load(fixture_path()).expect("loads");
    assert_eq!(c.definitions(), &defs());
}

#[test]
fn fixture_covers_english_only_and_three_language_families() {
    let d = defs();
    let english_only = |l: &Localized| l.hi.is_none() && l.ml.is_none();
    let all_three = |l: &Localized| l.hi.is_some() && l.ml.is_some();
    assert!(d.families.iter().any(|f| {
        [&f.name, &f.explanation, &f.action]
            .into_iter()
            .all(english_only)
    }));
    assert!(d.families.iter().any(|f| {
        [&f.name, &f.explanation, &f.action]
            .into_iter()
            .all(all_three)
    }));
}

#[test]
fn load_reports_io_json_and_invalid_separately() {
    assert!(matches!(
        Definitions::load(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-such-file.json")),
        Err(LoadError::Io(_))
    ));

    let mut bad = defs();
    bad.version = 0;
    let path = write_temp(&bad);
    let res = Definitions::load(&path);
    std::fs::remove_file(&path).ok();
    match res {
        Err(LoadError::Invalid(is)) => assert_eq!(is, bad.validate()),
        Err(e) => panic!("expected Invalid, got {e}"),
        Ok(_) => panic!("loaded an invalid file"),
    }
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
    let bad = FIXTURE.replacen("\"en\": \"KYC", "\"ta\": \"x\", \"en\": \"KYC", 1);
    assert!(matches!(
        Definitions::from_json(&bad),
        Err(LoadError::Json(_))
    ));
}

#[test]
fn hindi_and_malayalam_are_optional_under_schema_one() {
    let mut d = defs();
    for f in &mut d.families {
        for l in [&mut f.name, &mut f.explanation, &mut f.action] {
            l.hi = None;
            l.ml = None;
        }
    }
    assert_eq!(d.validate(), vec![]);

    // Absent languages are left out of the JSON, and read back as absent.
    let json = serde_json::to_string(&d).unwrap();
    assert!(!json.contains("\"hi\"") && !json.contains("\"ml\""));
    assert_eq!(Definitions::from_json(&json).unwrap(), d);
}

#[test]
fn schema_two_will_require_hindi_and_malayalam() {
    // What P9's bump does: the same English-only family, read under schema 2,
    // misses its Hindi and Malayalam text.
    let mut d = defs();
    d.schema = 2;
    let missing: Vec<String> = d
        .validate()
        .into_iter()
        .filter(|i| i.rule == Rule::TextMissing)
        .map(|i| i.message)
        .collect();
    for field in ["name", "explanation", "action"] {
        for lang in ["hi", "ml"] {
            let want = format!("{field}.{lang} is missing");
            assert!(missing.contains(&want), "{want} not in {missing:?}");
        }
    }
    assert!(!missing.iter().any(|m| m.contains(".en ")));
}

#[test]
fn reserved_hosts_and_domains_are_allowed() {
    for text in [
        "See http://help.example",
        "See https://kyc.test/page",
        "Visit help.example or example.com",
        "e.g. call the number on your card",
    ] {
        assert_eq!(
            rules_after(|d| d.families[0].action.en = text.into()),
            vec![],
            "{text}"
        );
    }
}

#[test]
fn specific_single_words_and_guarded_weak_patterns_pass() {
    // A specific single word is allowed; the gate's REAL set judges it
    // (core/tests/testset.rs relies on "debited" passing validation).
    assert_eq!(
        rules_after(|d| d.families[1].phrases.push("debited".into())),
        vec![]
    );
    // One weak pattern next to min_hits 2 cannot match alone (the fixture's
    // look-alike sender family uses "dear customer" this way).
    assert!(defs().families[2].min_hits == 2);
    assert_eq!(defs().validate(), vec![]);
}

/// `min_hits` is bounded by the evidence `scan` can actually collect: each
/// phrase and regex counts one, and the sender counts once however many of its
/// patterns match. A family whose bound is above that can never hit.
#[test]
fn min_hits_counts_the_sender_once_like_scan() {
    // One phrase, no regex, three sender patterns: at most one phrase hit plus
    // one sender hit are obtainable, so 3 and above are dead bounds.
    let build = |min_hits: u8| {
        let mut d = defs();
        let f = &mut d.families[2];
        f.regex.clear();
        f.phrases = vec!["parcel held".into()];
        f.sender_patterns = vec!["^AX-".into(), "NK$".into(), "^AX-ZEPHBNK$".into()];
        f.min_hits = min_hits;
        d
    };

    for min_hits in [3, 4, u8::MAX] {
        let issues = build(min_hits).validate();
        assert!(
            issues.iter().any(|i| i.rule == Rule::MinHits),
            "min_hits {min_hits} -> {issues:#?}"
        );
    }

    // 2 is the real maximum, and all three sender patterns matching still add
    // one piece of sender evidence.
    let d = build(2);
    assert_eq!(d.validate(), vec![]);
    let c = d.compile().expect("min_hits 2 is matchable");
    let hits = c.scan(&normalize("parcel held at the depot"), Some("AX-ZEPHBNK"));
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].evidence.len(), 2, "{:?}", hits[0].evidence);
}

#[test]
fn issues_serialize_with_their_rule_code() {
    let mut d = defs();
    d.version = 0;
    let v = serde_json::to_value(d.validate()).unwrap();
    assert_eq!(v[0]["rule"], "version");
    assert_eq!(v[0]["family"], serde_json::Value::Null);
}

#[test]
fn projection_falls_back_to_english_for_absent_languages() {
    let d = defs();
    let ml = d.prompt_projection(Lang::Ml);
    let line = ml
        .lines()
        .find(|l| l.starts_with("remote-access-helpdesk |"))
        .unwrap();
    assert!(line.contains(&d.families[3].explanation.en));
    assert_eq!(d.families[3].name.or_en(Lang::Hi), d.families[3].name.en);
    assert_eq!(d.families[3].name.get(Lang::Hi), None);
    assert_eq!(
        d.families[0].name.get(Lang::Hi),
        d.families[0].name.hi.as_deref()
    );
}

/// `estimate_tokens` never undercounts a recorded real count, and stays
/// within twice it so the budget still means something.
#[test]
fn token_estimate_is_conservative_against_real_counts() {
    use serde_json::Value;
    let parse = |s: &str| -> Value { serde_json::from_str(s).unwrap() };
    let mut samples: Vec<(String, String, u64)> = Vec::new();

    // gemini-4-carbon's own countTokens on the T0.3 prompt.
    let a = parse(include_str!("../../testdata/carbon/a_count_tokens.json"));
    let body = &a["request"]["body"];
    let prompt = format!(
        "{}\n{}",
        body["systemInstruction"]["parts"][0]["text"]
            .as_str()
            .unwrap(),
        body["contents"][0]["parts"][0]["text"].as_str().unwrap()
    );
    samples.push((
        "carbon countTokens prompt".into(),
        prompt,
        a["response"]["body"]["totalTokens"].as_u64().unwrap(),
    ));
    // Carbon's billed answer tokens for its two JSON answers.
    for (name, rec) in [
        (
            "carbon answer C",
            parse(include_str!("../../testdata/carbon/c_response_schema.json")),
        ),
        (
            "carbon answer D",
            parse(include_str!(
                "../../testdata/carbon/d_response_json_schema.json"
            )),
        ),
    ] {
        let body = &rec["response"]["body"];
        let text: String = body["candidates"][0]["content"]["parts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect();
        let n = body["usageMetadata"]["candidatesTokenCount"]
            .as_u64()
            .unwrap();
        samples.push((name.into(), text, n));
    }
    // Gemma 4 tokenizer counts, per language.
    let cal = parse(include_str!("fixtures/token_calibration.json"));
    for s in cal["samples"].as_array().unwrap() {
        samples.push((
            s["what"].as_str().unwrap().into(),
            s["text"].as_str().unwrap().into(),
            s["tokens"].as_u64().unwrap(),
        ));
    }

    assert!(samples.len() >= 9);
    for (what, text, real) in samples {
        let est = estimate_tokens(&text) as u64;
        assert!(est >= real, "{what}: estimate {est} < real {real}");
        assert!(est <= real * 2, "{what}: estimate {est} > 2 x real {real}");
    }
}

#[test]
fn severity_orders_low_below_medium_below_high() {
    assert!(Severity::Low < Severity::Medium && Severity::Medium < Severity::High);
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
        (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted)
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

/// The budget's design point (docs/definitions.md): 40 typical English
/// families fit with ~80-character explanations and do not with 160.
#[test]
fn forty_families_fit_the_budget_only_with_short_explanations() {
    let pack = |expl_chars: usize| {
        let mut d = defs();
        let f = d.families[1].clone();
        let expl: String = "Claims a parcel is held until you pay a small fee through a link. "
            .repeat(4)
            .chars()
            .take(expl_chars)
            .collect();
        d.families = (0..40)
            .map(|i| {
                let mut g = f.clone();
                g.id = format!("courier-redelivery-fee-{i}");
                g.name = Localized::en("Unpaid parcel redelivery fee");
                g.impersonates = "courier".into();
                g.asks_for = vec![Ask::Money, Ask::LinkClick];
                g.explanation = Localized::en(expl.trim());
                g
            })
            .collect();
        d.validate().into_iter().map(|i| i.rule).collect::<Vec<_>>()
    };
    assert_eq!(pack(75), vec![]);
    assert!(pack(160).contains(&Rule::PromptBudget));
}

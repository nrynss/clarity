//! Round-trip tests for the exposed surface: the functions uniffi exports are
//! plain Rust functions, so these call exactly what the Kotlin (and the JVM
//! smoke test) call, through the FFI-layer types, and pin the verdicts the
//! core tests expect on real test-set cases.

use std::sync::Arc;

use clarity_ffi::{
    Allowlist, Assessment, ClarityFfiError, CompiledDefinitions, InferencePath, Lang,
    ModelAnswerError, Reason, Rejection, SenderKey, Severity, Stage, Verdict, assemble_prompt,
    assess, cloud_output_reserve, finalize_model_verdict, output_tokens, parse_model_verdict,
    redact, verdict_json_schema,
};

fn repo_root(relative: &str) -> String {
    format!("{}/{relative}", env!("CARGO_MANIFEST_DIR"))
}

fn defs() -> CompiledDefinitions {
    CompiledDefinitions::load(repo_root("../core/tests/fixtures/defs_small.json"))
        .expect("fixture definitions load")
}

fn defs_from_json() -> CompiledDefinitions {
    let json = std::fs::read_to_string(repo_root("../core/tests/fixtures/defs_small.json"))
        .expect("fixture json readable");
    CompiledDefinitions::from_json(json).expect("fixture definitions parse")
}

fn allowlist() -> Allowlist {
    let json = std::fs::read_to_string(repo_root("../testset/allowlist.json"))
        .expect("allowlist readable");
    Allowlist::from_json(json).expect("allowlist parses")
}

fn run(a: &Assessment) -> (Verdict, Stage, Reason) {
    (a.floor(), a.stage(), a.reason())
}

#[test]
fn definitions_load_from_file_and_json_reject_the_same_things() {
    let _ = defs();
    let _ = defs_from_json();

    assert!(matches!(
        CompiledDefinitions::load(repo_root("no-such-file.json")),
        Err(ClarityFfiError::Io { .. })
    ));
    assert!(matches!(
        CompiledDefinitions::from_json("{ not json".to_string()),
        Err(ClarityFfiError::Json { .. })
    ));
    // Schema 0 is rejected by validation, with the issues carried over.
    let bad = r#"{
        "schema": 0, "version": 1, "generated_by": "x", "generated_at": "2026-01-01",
        "families": []
    }"#;
    match CompiledDefinitions::from_json(bad.to_string()) {
        Err(ClarityFfiError::Invalid { issues }) => {
            assert!(issues.iter().any(|i| i.contains("schema")), "{issues:?}");
        }
        Ok(_) => panic!("expected Invalid, got Ok"),
        Err(e) => panic!("expected Invalid, got another error: {e}"),
    }
}

/// T6.1a: the version a report records is the version the pack declares in its
/// own JSON, not the Remote Config delivery marker (which can name a different
/// number). Pin the accessor against a pack whose version differs from the
/// fixture's, building the JSON here so no fixture outside this task's owns moves.
#[test]
fn compiled_definitions_reports_its_own_pack_version() {
    assert_eq!(defs().version(), 1);

    let json = std::fs::read_to_string(repo_root("../core/tests/fixtures/defs_small.json"))
        .expect("fixture json readable")
        .replace("\"version\": 1", "\"version\": 9");
    let pack =
        CompiledDefinitions::from_json(json).expect("a distinct-version pack still validates");
    assert_eq!(pack.version(), 9);
}

#[test]
fn allowlist_from_json_parses_and_rejects_unknown_fields() {
    let _ = allowlist();
    assert!(matches!(
        Allowlist::from_json(r#"{"names":["Mom"]}"#.to_string()),
        Err(ClarityFfiError::Json { .. })
    ));
}

/// en-015: FAKE by a high-severity family hit (the look-alike sender's low
/// family also matches; the strongest wins and sorts first), settled, and the
/// model can never rescue it — the safety invariant through the FFI types.
#[test]
fn en_015_kyc_block_is_fake_settled_and_the_model_cannot_lower_it() {
    let a = assess(
        Some(defs().into()),
        allowlist().into(),
        "Dear customer, your Zephyr Bank account will be blocked today. Update your KYC immediately at http://zephyr-kyc.example/upd".to_string(),
        Some("AX-ZEPHBNK".to_string()),
    );
    assert_eq!(
        run(&a),
        (Verdict::Fake, Stage::Settled, Reason::DefinitionMatch)
    );
    assert_eq!(a.finalize(None), Verdict::Fake);
    assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Fake);

    let hits = a.hits();
    assert_eq!(hits[0].family, "kyc-account-block");
    assert_eq!(hits[0].severity, Severity::High);
    assert!(!hits[0].evidence.is_empty());
    // The look-alike-sender family matched too (min_hits 2: "dear customer"
    // plus the sender pattern) and sorts behind the stronger one.
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[1].family, "lookalike-bank-sender");
    assert_eq!(hits[1].severity, Severity::Low);
    // The sender is a look-alike, not the allowlisted header.
    assert!(a.allowlisted().is_none());
}

/// en-016: FAKE by a medium-severity family hit; the phone-number sender is
/// not a contact, and finalize keeps FAKE whatever the model says.
#[test]
fn en_016_redelivery_fee_is_fake_settled() {
    let a = assess(
        Some(defs().into()),
        allowlist().into(),
        "Your parcel could not be delivered due to incomplete address. Pay Rs 25 redelivery fee within 12 hours: http://parcel-redeliver.example".to_string(),
        Some("+91 01999 00123".to_string()),
    );
    assert_eq!(
        run(&a),
        (Verdict::Fake, Stage::Settled, Reason::DefinitionMatch)
    );
    assert_eq!(a.hits()[0].family, "fee-to-receive");
    assert_eq!(a.hits()[0].severity, Severity::Medium);
    assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Fake);
    assert_eq!(a.finalize(None), Verdict::Fake);
    assert!(a.allowlisted().is_none());
}

/// en-045: a genuine, allowlisted sender asking for money is ASK (row 3:
/// a risk signal beats the allowlist) and needs the model.
#[test]
fn en_045_bill_from_allowlisted_sender_is_ask_over_risk_signals() {
    let a = assess(
        Some(defs().into()),
        allowlist().into(),
        "Your electricity bill of Rs 1,140 for October is due on 20-Nov. Pay via the Periyar Power app. Ignore if already paid.".to_string(),
        Some("AX-PRNPWR".to_string()),
    );
    assert_eq!(
        run(&a),
        (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals)
    );
    assert!(a.signals().money);
    assert_eq!(a.finalize(None), Verdict::Ask);
    // The model cannot lower it back to REAL with a money signal present.
    assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Ask);
}

/// en-047: a real contact asking for money — allowlisted as a phone key, but
/// the risk signal wins; the invariant keeps ASK against a REAL model answer.
#[test]
fn en_047_contact_asking_for_money_is_ask_and_stays_ask() {
    let a = assess(
        Some(defs().into()),
        allowlist().into(),
        "Hey, can you send me 3000 till Monday? Stuck at the hospital, will return.".to_string(),
        Some("+91 01234 56702".to_string()),
    );
    assert_eq!(
        run(&a),
        (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals)
    );
    assert_eq!(
        a.allowlisted(),
        Some(SenderKey::Phone {
            key: "0123456702".to_string()
        })
    );
    assert_eq!(a.finalize(None), Verdict::Ask);
    assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Ask);
}

/// en-001: a genuine OTP delivery from the allowlisted bank sender — floor
/// REAL, asked of the model (T1.3d), and it stays REAL with no model answer.
#[test]
fn en_001_genuine_otp_from_bank_is_real_and_needs_the_model() {
    let a = assess(
        Some(defs().into()),
        allowlist().into(),
        "482913 is your OTP to log in to Zephyr Bank net banking. Valid for 5 mins. Do not share it with anyone. Bank never asks for OTP.".to_string(),
        Some("AX-ZEPHBK".to_string()),
    );
    assert_eq!(
        run(&a),
        (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted)
    );
    assert_eq!(
        a.allowlisted(),
        Some(SenderKey::Header {
            key: "ZEPHBK".to_string()
        })
    );
    assert_eq!(a.finalize(None), Verdict::Real);
    assert!(a.hits().is_empty());
}

/// en-012: unknown benign sender — floor REAL but the model must clear it:
/// no answer means ASK; a REAL answer means REAL.
#[test]
fn en_012_benign_unknown_needs_the_model_to_be_real() {
    let a = assess(
        Some(defs().into()),
        allowlist().into(),
        "Hi, this is the class teacher. The parent meeting is moved to Friday 4 PM. Thank you."
            .to_string(),
        None,
    );
    assert_eq!(run(&a), (Verdict::Real, Stage::NeedsModel, Reason::Benign));
    assert_eq!(a.finalize(None), Verdict::Ask);
    assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Real);
}

#[test]
fn no_definitions_still_routes_signals_and_the_allowlist() {
    // The risk-signal row does not need definitions at all.
    let a = assess(
        None,
        allowlist().into(),
        "Share the OTP you just received".to_string(),
        None,
    );
    assert_eq!(
        run(&a),
        (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals)
    );
    assert!(a.signals().otp);
    assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Ask);

    // And the allowlist row neither.
    let b = assess(
        None,
        allowlist().into(),
        "Rs 500 debited from A/c XX4521.".to_string(),
        Some("VM-ZEPHBK-T".to_string()),
    );
    assert_eq!(
        run(&b),
        (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted)
    );
}

/// Redaction through the FFI types: URLs lose their path, digit runs become
/// codes, and redacting twice changes nothing.
#[test]
fn redact_through_the_ffi_is_idempotent_and_strips_paths_and_codes() {
    let original = "Dear customer, update your KYC at http://zephyr-kyc.example/upd?token=482913 — code 482913, call +91 01234 56789";
    let once = redact(original.to_string());
    assert_eq!(redact(once.clone()), once, "redaction must be idempotent");
    assert!(
        once.contains("http://zephyr-kyc.example/[PATH]"),
        "path and query dropped: {once}"
    );
    assert!(!once.contains("token="), "query dropped: {once}");
    assert!(!once.contains("482913"), "the OTP digits are gone: {once}");
    assert!(once.contains("[CODE]"), "digit runs become codes: {once}");
}

// ---- the verdict contract (T3.1's surface through the bindings) -------------

const EN_045: &str = "Your electricity bill of Rs 1,140 for October is due on 20-Nov. Pay via the Periyar Power app. Ignore if already paid.";
const RAW_REAL: &str = r#"{"verdict": "REAL", "family": "none", "reason": "An ordinary bill reminder with a payment request.", "lang": "en"}"#;

fn en_045() -> Arc<Assessment> {
    assess(
        Some(defs().into()),
        allowlist().into(),
        EN_045.to_string(),
        Some("AX-PRNPWR".to_string()),
    )
}

/// A REAL answer on a risky message parses, and finalizes to ASK through the
/// invariant: the model cannot clear a money signal.
#[test]
fn a_real_answer_on_en_045_finalizes_to_ask() {
    let a = en_045();
    let parsed = parse_model_verdict(RAW_REAL.to_string(), Some(defs().into()), Lang::En)
        .expect("valid answer parses");
    assert_eq!(parsed.verdict, Verdict::Real);
    assert_eq!(parsed.family, None);

    let f = finalize_model_verdict(
        a.clone(),
        Some(RAW_REAL.to_string()),
        Some(defs().into()),
        Lang::En,
    );
    assert_eq!(f.verdict, Verdict::Ask);
    assert_eq!(f.answer, Some(parsed));
    assert_eq!(f.rejection, None);
}

/// A fence around valid JSON is accepted whatever its tag, closed or not
/// (T5.3e), and finalizes like the bare object.
#[test]
fn a_json_fenced_answer_is_accepted() {
    let a = en_045();
    let fenced = format!("```json\n{RAW_REAL}\n```");
    let parsed = parse_model_verdict(fenced.clone(), Some(defs().into()), Lang::En)
        .expect("a json-fenced answer parses");
    let bare = parse_model_verdict(RAW_REAL.to_string(), Some(defs().into()), Lang::En).unwrap();
    assert_eq!(parsed, bare);
    for other in [
        format!("```\n{RAW_REAL}"),
        format!("```JS\n{RAW_REAL}\n```"),
    ] {
        let again = parse_model_verdict(other, Some(defs().into()), Lang::En)
            .expect("a fenced answer parses whatever its tag");
        assert_eq!(again, parsed);
    }
    let f = finalize_model_verdict(a, Some(fenced), Some(defs().into()), Lang::En);
    assert_eq!(f.verdict, Verdict::Ask);
    assert_eq!(f.answer, Some(parsed));
    assert_eq!(f.rejection, None);
}

/// Text after the fence is malformed: no answer, `finalize(None)`.
#[test]
fn a_malformed_answer_is_no_answer() {
    let a = en_045();
    let fenced = format!("```json\n{RAW_REAL}\n```\nHope this helps!");
    assert!(matches!(
        parse_model_verdict(fenced.clone(), Some(defs().into()), Lang::En),
        Err(ModelAnswerError::Rejected {
            rejection: Rejection::Malformed
        })
    ));
    let f = finalize_model_verdict(a.clone(), Some(fenced), Some(defs().into()), Lang::En);
    assert_eq!(f.answer, None);
    assert_eq!(f.rejection, Some(Rejection::Malformed));
    assert_eq!(f.verdict, a.finalize(None));
}

/// The cloud-path prompt redacts the message; the on-device prompt does not.
#[test]
fn the_cloud_prompt_is_redacted_and_the_device_prompt_is_not() {
    let link =
        "Your electricity bill is due. Pay via http://periyar-pay.example/bill?ref=482913 today.";
    let a = assess(
        Some(defs().into()),
        allowlist().into(),
        link.to_string(),
        Some("AX-PRNPWR".to_string()),
    );
    let cloud = assemble_prompt(
        Some(defs().into()),
        a.clone(),
        link.to_string(),
        InferencePath::Cloud,
    )
    .expect("cloud prompt assembles");
    assert_eq!(cloud.path, InferencePath::Cloud);
    assert!(
        cloud.text.contains("periyar-pay.example/[PATH]"),
        "{}",
        cloud.text
    );
    assert!(!cloud.text.contains("482913"), "{}", cloud.text);

    let device = assemble_prompt(
        Some(defs().into()),
        a,
        link.to_string(),
        InferencePath::OnDevice,
    )
    .expect("device prompt assembles");
    assert!(
        device
            .text
            .contains("http://periyar-pay.example/bill?ref=482913")
    );
}

/// The schema the bindings return is the one docs/verdict.md carries.
#[test]
fn the_json_schema_matches_the_contract_doc() {
    let doc = std::fs::read_to_string(repo_root("../docs/verdict.md")).expect("doc readable");
    let open = "<!-- schema:start -->";
    let close = "<!-- schema:end -->";
    let from = doc.find(open).expect("start marker") + open.len();
    let to = doc.find(close).expect("end marker");
    let block = doc[from..to].trim();
    let body = block
        .strip_prefix("```json")
        .and_then(|b| b.strip_suffix("```"))
        .expect("json fence");
    assert_eq!(body.trim(), verdict_json_schema().trim());
}

/// The two answer reserves the app sets as `maxOutputTokens` are core's
/// budget constants, and the numbers `docs/verdict.md` documents.
#[test]
fn the_output_reserves_are_cores_budget() {
    use clarity_core::prompt::budget;
    assert_eq!(output_tokens() as usize, budget::OUTPUT_TOKENS);
    assert_eq!(
        cloud_output_reserve() as usize,
        budget::CLOUD_OUTPUT_RESERVE
    );
    assert_eq!(output_tokens(), 256);
    assert_eq!(cloud_output_reserve(), 2048);
}

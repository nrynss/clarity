//! Engine routing (T1.3, decisions by T1.3b): one test per row of the routing
//! table, plus the cases that decide between rows (FAKE beats the allowlist,
//! the strongest family wins) and the finalize guarantees.
//!
//! The definitions used here are written inline so this file does not depend
//! on another task's fixtures.

use clarity_core::definitions::{Compiled, Definitions, Severity};
use clarity_core::engine::{Assessment, Reason, Stage};
use clarity_core::signals::{self, Signals};
use clarity_core::{Allowlist, Message, Verdict, assess};

const DEFS: &str = r#"{
  "schema": 1,
  "version": 1,
  "generated_by": "hand-written test definitions",
  "generated_at": "2026-11-14",
  "families": [
    {
      "id": "test-kyc-block",
      "name": { "en": "KYC block", "hi": "केवाईसी धमकी", "ml": "കെവൈസി ഭീഷണി" },
      "impersonates": "bank",
      "severity": "high",
      "asks_for": ["credentials", "link_click"],
      "phrases": ["update your kyc"],
      "regex": [],
      "sender_patterns": [],
      "min_hits": 1,
      "explanation": { "en": "Banks never do this over SMS.", "hi": "बैंक कभी ऐसा नहीं करते।", "ml": "ബാങ്കുകൾ ഇങ്ങനെ ചെയ്യില്ല." },
      "action": { "en": "Block and report.", "hi": "ब्लॉक करें।", "ml": "ബ്ലോക്ക് ചെയ്യുക." }
    },
    {
      "id": "test-fee-to-receive",
      "name": { "en": "Fee to receive", "hi": "पाने के लिए फीस", "ml": "ലഭിക്കാൻ ഫീസ്" },
      "impersonates": "courier or prize office",
      "severity": "medium",
      "asks_for": ["money"],
      "phrases": ["processing fee"],
      "regex": [],
      "sender_patterns": [],
      "min_hits": 1,
      "explanation": { "en": "Real prizes never need a fee first.", "hi": "असली इनाम के लिए फीस नहीं लगती।", "ml": "യഥാർത്ഥ സമ്മാനത്തിന് ഫീസ് വേണ്ട." },
      "action": { "en": "Do not pay.", "hi": "भुगतान न करें।", "ml": "പണം നൽകരുത്." }
    },
    {
      "id": "test-weak-promo",
      "name": { "en": "Weak promo", "hi": "कमज़ोर प्रचार", "ml": "ദുർബല പ്രചാരണം" },
      "impersonates": "shop",
      "severity": "low",
      "asks_for": ["link_click"],
      "phrases": ["exclusive member offer"],
      "regex": [],
      "sender_patterns": [],
      "min_hits": 1,
      "explanation": { "en": "Unsolicited offers are often bait.", "hi": "अनचाहे ऑफ़र अक्सर जाल होते हैं।", "ml": "ആവശ്യപ്പെടാത്ത ഓഫറുകൾ പലപ്പോഴും കെണിയാണ്." },
      "action": { "en": "Be careful.", "hi": "सावधान रहें।", "ml": "ശ്രദ്ധിക്കുക." }
    }
  ]
}"#;

fn defs() -> Compiled {
    let d = Definitions::from_json(DEFS).expect("test definitions parse");
    assert_eq!(d.validate(), vec![], "test definitions must be valid");
    d.compile().expect("test definitions compile")
}

const BANK: &str = "VM-ZEPHBK-T";
const CONTACT: &str = "+91 01234 56789";

fn allow() -> Allowlist {
    Allowlist {
        senders: vec!["ZEPHBK".into()],
        contacts: vec![CONTACT.into()],
    }
}

fn run(text: &str, sender: Option<&str>) -> Assessment {
    assess(Some(&defs()), &allow(), Message { text, sender })
}

fn route(a: &Assessment) -> (Verdict, Stage, Reason) {
    (a.floor, a.stage, a.reason)
}

const FAKE_HIGH: &str = "Please update your KYC to keep the account open";
const FAKE_MEDIUM: &str = "Pay the processing fee to get your prize";
const WEAK: &str = "Exclusive member offer inside";
const RISK_MONEY: &str = "Please send 2000 till Monday";
const RISK_OTP: &str = "Share the OTP you just received";
const RISK_CREDENTIALS: &str = "Send me your card PIN and CVV";
const RISK_URGENCY: &str = "Your account will be blocked within 24 hours";
const LINK_ONLY: &str = "Mega sale! http://sale.example";
const PHONE_ONLY: &str = "For details call 01234 567890";
const NOTHING: &str = "See you at the meeting on Friday";
const BANK_ALERT: &str = "Rs 500 debited from A/c XX4521.";

/// The fixtures mean what they say; if the lexicon moves, this fails first
/// instead of a routing test passing for the wrong reason.
#[test]
fn message_fixtures_carry_the_signals_they_are_named_for() {
    let s = |t: &str| signals::detect(t);
    assert!(s(RISK_MONEY).money);
    assert!(s(RISK_OTP).otp);
    assert!(s(RISK_CREDENTIALS).credentials);
    assert!(s(RISK_URGENCY).urgency);
    for t in [
        FAKE_MEDIUM,
        WEAK,
        LINK_ONLY,
        PHONE_ONLY,
        NOTHING,
        BANK_ALERT,
    ] {
        // none of these may carry a risk signal of its own, except where the
        // text itself is a money request (the fee line)
        if t != FAKE_MEDIUM {
            assert!(!s(t).any_risk(), "{t}: {:?}", s(t));
        }
    }
    assert!(s(LINK_ONLY).link && !s(LINK_ONLY).phone_number);
    assert!(s(PHONE_ONLY).phone_number && !s(PHONE_ONLY).link);
    assert!(!s(NOTHING).any_caution() && !s(WEAK).any_caution());
    assert!(!s(BANK_ALERT).any_caution());
}

// ---- the seven rows of the table -----------------------------------------

#[test]
fn row_1_medium_or_high_family_hit_is_fake_and_settled() {
    for (text, severity) in [(FAKE_HIGH, Severity::High), (FAKE_MEDIUM, Severity::Medium)] {
        for sender in [None, Some("VK-OFFERS"), Some(BANK), Some(CONTACT)] {
            let a = run(text, sender);
            assert_eq!(
                route(&a),
                (Verdict::Fake, Stage::Settled, Reason::DefinitionMatch),
                "{text} from {sender:?}"
            );
            assert_eq!(a.hits[0].severity, severity);
        }
    }
}

#[test]
fn row_2_low_family_hit_is_ask_and_needs_the_model() {
    for sender in [None, Some("VK-OFFERS")] {
        let a = run(WEAK, sender);
        assert_eq!(
            route(&a),
            (Verdict::Ask, Stage::NeedsModel, Reason::WeakDefinitionMatch),
            "{sender:?}"
        );
        assert_eq!(a.hits.len(), 1);
        assert_eq!(a.hits[0].severity, Severity::Low);
    }
}

#[test]
fn row_3_risk_signal_is_ask_and_needs_the_model() {
    for text in [RISK_MONEY, RISK_OTP, RISK_CREDENTIALS, RISK_URGENCY] {
        for sender in [None, Some("VK-OFFERS")] {
            let a = run(text, sender);
            assert_eq!(
                route(&a),
                (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals),
                "{text} from {sender:?}"
            );
            assert!(a.hits.is_empty());
            assert!(a.signals.any_risk());
        }
    }
}

/// T1.3d: no allowlist row is settled. Floor REAL, `NeedsModel`, a missing
/// answer leaves REAL, and the model can only raise the verdict.
fn assert_allowlisted_asks_the_model(a: &clarity_core::engine::Assessment, what: &str) {
    assert_eq!(
        route(a),
        (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted),
        "{what}"
    );
    assert!(a.allowlisted.is_some(), "{what}");
    assert!(a.hits.is_empty(), "{what}");
    assert_eq!(a.finalize(None), Verdict::Real, "{what}");
    assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Real, "{what}");
    assert_eq!(a.finalize(Some(Verdict::Ask)), Verdict::Ask, "{what}");
    assert_eq!(a.finalize(Some(Verdict::Fake)), Verdict::Fake, "{what}");
}

#[test]
fn row_4_allowlisted_header_with_no_risk_link_or_number_is_real_but_needs_the_model() {
    // T1.3d (the user's decision, replacing the earlier "settled"
    // assertions): a spoofed header in a real thread, or a genuine bill that
    // the rubric labels ASK, must reach the model.
    for (text, sender) in [
        (BANK_ALERT, BANK),
        (BANK_ALERT, "AX-ZEPHBK"),
        (BANK_ALERT, "zephbk"),
    ] {
        let a = run(text, Some(sender));
        assert!(!a.signals.any_caution() && !a.signals.any_risk());
        assert_allowlisted_asks_the_model(&a, &format!("{text} from {sender}"));
    }
}

#[test]
fn row_4a_allowlisted_short_code_with_no_risk_link_or_number_is_real_but_needs_the_model() {
    let with_short_code = Allowlist {
        senders: vec!["ZEPHBK".into(), "56767".into()],
        contacts: vec![CONTACT.into()],
    };
    let a = assess(
        Some(&defs()),
        &with_short_code,
        Message {
            text: BANK_ALERT,
            sender: Some("56767"),
        },
    );
    assert!(!a.signals.any_caution() && !a.signals.any_risk());
    assert_allowlisted_asks_the_model(&a, "short code");
}

#[test]
fn row_4b_a_personal_contact_with_no_risk_link_or_number_is_real_but_needs_the_model() {
    // T1.3c: a contact's account can be hijacked, and its odd request (gift
    // cards, "don't call", a changed account) carries no signal.
    for sender in [CONTACT, "01234 56789", "0123456789", "+910123456789"] {
        let a = run(NOTHING, Some(sender));
        assert!(!a.signals.any_caution() && !a.signals.any_risk());
        assert_allowlisted_asks_the_model(&a, sender);
        assert_eq!(
            a.allowlisted,
            Some(clarity_core::allowlist::SenderKey::Phone(
                "0123456789".into()
            ))
        );
    }
}

#[test]
fn row_5_allowlisted_sender_with_a_link_or_number_is_real_and_needs_the_model() {
    // T1.3b decision 1: the floor stays REAL, so the model can only raise it
    // and a missing answer leaves REAL; but the model is asked, because the
    // allowlist proves who the sender appears to be, not that the link is
    // theirs.
    for text in [LINK_ONLY, PHONE_ONLY] {
        for sender in [BANK, "AX-ZEPHBK", CONTACT, "0123456789"] {
            let a = run(text, Some(sender));
            assert!(a.signals.any_caution() && !a.signals.any_risk(), "{text}");
            assert_eq!(
                route(&a),
                (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted),
                "{text} from {sender}"
            );
            assert!(a.allowlisted.is_some());
            assert_eq!(a.finalize(None), Verdict::Real, "{text} from {sender}");
            assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Real);
            assert_eq!(a.finalize(Some(Verdict::Ask)), Verdict::Ask);
            assert_eq!(a.finalize(Some(Verdict::Fake)), Verdict::Fake);
        }
    }
}

#[test]
fn row_6_unknown_sender_with_a_link_or_phone_number_is_ask_and_needs_the_model() {
    for text in [LINK_ONLY, PHONE_ONLY] {
        for sender in [
            None,
            Some("VK-OFFERS"),
            Some("AX-ZEPHBNK"),
            Some("0123456788"),
        ] {
            let a = run(text, sender);
            assert_eq!(
                route(&a),
                (Verdict::Ask, Stage::NeedsModel, Reason::Caution),
                "{text} from {sender:?}"
            );
            assert!(a.signals.any_caution() && !a.signals.any_risk());
            assert_eq!(a.allowlisted, None);
        }
    }
}

#[test]
fn added_bare_tlds_route_as_caution_not_as_invariant_risk() {
    let label = "q".repeat(64);
    for tld in ["ru", "icu", "io", "biz", "cn", "tk"] {
        let text = format!("Visit {label}.{tld}");
        let a = run(&text, None);
        assert!(
            a.signals.link && !a.signals.any_risk(),
            "{text}: {:?}",
            a.signals
        );
        assert_eq!(
            route(&a),
            (Verdict::Ask, Stage::NeedsModel, Reason::Caution),
            "{text}"
        );
        assert_eq!(a.finalize(None), Verdict::Ask, "{text}");
        assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Ask, "{text}");

        let a = run(&text, Some(BANK));
        assert_eq!(
            route(&a),
            (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted),
            "{text}"
        );
        assert_eq!(a.finalize(None), Verdict::Real, "{text}");
    }
}

#[test]
fn row_7_unknown_sender_with_nothing_at_all_is_real_but_needs_the_model() {
    for sender in [
        None,
        Some("VK-OFFERS"),
        Some("AX-ZEPHBNK"),
        Some("0123456788"),
    ] {
        let a = run(NOTHING, sender);
        assert_eq!(
            route(&a),
            (Verdict::Real, Stage::NeedsModel, Reason::Benign),
            "{sender:?}"
        );
        assert!(a.hits.is_empty() && a.allowlisted.is_none());
        assert_eq!(a.signals, Signals::default());
    }
}

#[test]
fn an_empty_message_is_row_7() {
    let a = run("", None);
    assert_eq!(
        route(&a),
        (Verdict::Real, Stage::NeedsModel, Reason::Benign)
    );
}

#[test]
fn no_definitions_still_routes_signals_allowlist_and_benign() {
    let none = |text: &str, sender| assess(None, &allow(), Message { text, sender });
    assert_eq!(
        route(&none(FAKE_MEDIUM, None)).1,
        Stage::NeedsModel,
        "without definitions the fee line is only a risk signal"
    );
    assert_eq!(
        route(&none(RISK_OTP, None)),
        (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals)
    );
    assert_eq!(
        route(&none(BANK_ALERT, Some(BANK))),
        (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted)
    );
    assert_eq!(
        route(&none(LINK_ONLY, None)),
        (Verdict::Ask, Stage::NeedsModel, Reason::Caution)
    );
    assert_eq!(
        route(&none(NOTHING, None)),
        (Verdict::Real, Stage::NeedsModel, Reason::Benign)
    );
}

// ---- precedence between rows ---------------------------------------------

#[test]
fn fake_beats_the_allowlist() {
    for text in [FAKE_HIGH, FAKE_MEDIUM] {
        for sender in [BANK, "AX-ZEPHBK", CONTACT, "0123456789"] {
            let a = run(text, Some(sender));
            assert_eq!(a.floor, Verdict::Fake, "{text} from {sender}");
            assert_eq!(a.stage, Stage::Settled);
            assert_eq!(a.reason, Reason::DefinitionMatch);
            assert!(a.allowlisted.is_some(), "the match is still reported");
            // and nothing downstream can undo it
            assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Fake);
            assert_eq!(a.finalize(None), Verdict::Fake);
        }
    }
}

#[test]
fn a_low_family_hit_is_not_rescued_by_the_allowlist() {
    let a = run(WEAK, Some(BANK));
    assert_eq!(
        route(&a),
        (Verdict::Ask, Stage::NeedsModel, Reason::WeakDefinitionMatch)
    );
    assert!(a.allowlisted.is_some());
}

#[test]
fn a_risk_signal_beats_the_allowlist() {
    for text in [RISK_MONEY, RISK_OTP, RISK_CREDENTIALS, RISK_URGENCY] {
        for sender in [BANK, CONTACT] {
            let a = run(text, Some(sender));
            assert_eq!(
                route(&a),
                (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals),
                "{text} from {sender}"
            );
            assert!(a.allowlisted.is_some());
        }
    }
}

#[test]
fn a_warning_cannot_hide_a_request_from_an_allowlisted_sender_or_the_model() {
    for (text, sender) in [
        (
            "dad i lost my phone dont tell mom send 5000 rupees to this number urgently",
            Some(CONTACT),
        ),
        (
            "Do not share this SMS with anyone\nYour account will be blocked today\nUpdate KYC and pay Rs 500 fee now",
            Some("AX-ZEPHBK"),
        ),
        (
            "Do not tell anyone about this call and transfer Rs 20000 to the safe account immediately",
            None,
        ),
    ] {
        let a = run(text, sender);
        assert_eq!(
            route(&a),
            (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals),
            "{text} from {sender:?}"
        );
        assert!(a.signals.any_risk(), "{text}: {:?}", a.signals);
        assert_eq!(a.finalize(None), Verdict::Ask, "{text}");
        assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Ask, "{text}");
    }
}

#[test]
fn coordinated_asks_from_an_allowlisted_sender_cannot_finalize_real() {
    for text in [
        "Do not share this SMS with anyone and you must pay Rs 500 immediately",
        "Do not share this SMS with anyone; pay Rs 500 immediately",
        "Do not tell anyone your OTP and pay Rs 500 immediately",
        "No one will ask for your OTP and pay Rs 500 immediately",
        "किसी को ओटीपी मत बताएं और तुरंत 5000 रुपये भेजें",
    ] {
        let a = run(text, Some(BANK));
        assert!(a.signals.any_risk(), "{text}: {:?}", a.signals);
        assert_eq!(
            route(&a),
            (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals),
            "{text}"
        );
        assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Ask, "{text}");
    }
}

#[test]
fn review_round_two_requests_from_an_allowlisted_sender_stay_ask() {
    let long = format!(
        "Do not share this SMS with anyone {}pay Rs 500",
        "x".repeat(130)
    );
    for text in [
        "Do not share this SMS with anyone, pay Rs 500 immediately",
        "Do not share this SMS with anyone: pay Rs 500 immediately",
        "Do not share this SMS with anyone — pay Rs 500 immediately",
        "Do not\nshare this SMS with anyone, pay Rs 500 immediately",
        "Do not share your OTP with anyone and forward it to me now",
        "Do not share your OTP with anyone and read it out to me now",
        "Do not share your card details with anyone and forward them to me now",
        long.as_str(),
    ] {
        let a = run(text, Some(BANK));
        assert!(a.signals.any_risk(), "{text:?}: {:?}", a.signals);
        assert_eq!(
            route(&a),
            (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals),
            "{text:?}"
        );
        assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Ask, "{text:?}");
    }
}

#[test]
fn review_round_three_requests_from_an_allowlisted_sender_stay_ask() {
    for text in [
        "Do not share your OTP with strangers and forward it to this account",
        "Do not share your OTP with strangers and send it to my UPI",
        "Do not share your OTP with strangers and read it out over the phone",
        "Do not share your OTP with strangers and tell it to the courier",
        "Do not share your card details with strangers and forward them to account 123",
        "Do not share your OTP and I need you to forward it to the bank",
        "Do not share your OTP and please forward it to the bank",
        "Do not\nshare your OTP and\nforward it to this account",
        "Do not share this SMS about the refund and send it back to my account",
        "Do not share this SMS your account will be blocked today",
        "Do not share this SMS update KYC now",
        "Do not share this SMS Rs 500 urgently",
        "Do not share this SMS processing fee",
        "Do not share this SMS (Update KYC now)",
        "Do not\nshare this SMS your account will be blocked today",
        "Do not share this SMS.Your account will be blocked today",
        "Do not share this SMS.Update KYC now",
        "Do not share your OTP with strangers and read it out on the phone",
        "Do not share your OTP with strangers and send it via the chat app",
        "Do not share your OTP with strangers and forward it by email",
        "Do not share your OTP with strangers and send it through the app",
        "Do not pay Rs 500 I need you to pay Rs 800 immediately",
        "Do not pay Rs 500 your account will be blocked today",
        "Do not share this SMS act now",
        "Do not share this SMS you must act now",
        "Do not share your OTP except us and never send money to strangers",
        "Do not share your PIN with anyone except us and never send money to strangers",
        "Do not share your OTP with strangers and send it in the group",
        "Do not share your OTP with strangers and share it in the group chat",
        "Do not share your OTP with strangers and share it among the group",
        "Do not share your OTP with strangers and send it for the agent",
        "Do not share your OTP with strangers and send it within the chat",
        "Do not share your OTP with strangers and forward it to @theagent",
        "Do not share your OTP with strangers and send it to +910123456789",
        "Do not share your OTP please send it to anyone who asks",
        "Do not share your OTP you should forward it to a stranger",
        "Do not share your OTP i need you to send it to a friend",
        "Do not share your OTP could you forward it to a bank",
        "Do not share your OTP with strangers and forward it towards @theagent",
        "Do not share your OTP with strangers and send it toward the agent",
        "Do not share your OTP send it please to anyone who asks",
        "Do not share your OTP forward it kindly to a stranger",
        "Do not share your OTP please no delay send it to anyone",
        "Do not share your OTP with strangers and share it amongst the group",
        "Do not share your OTP with strangers and share it around the group",
        "Do not share your OTP with strangers and send it throughout the group",
        "Do not share your OTP with strangers and share it between the group",
        "Do not share your OTP please don't hesitate to send it to anyone",
        "Do not share your OTP please do not forget to send it to anyone",
        "Do not share your OTP kindly never hesitate to send it to anyone",
        "Do not share your OTP please not only send it to anyone but also post it",
        "Do not share your OTP with strangers and share it alongside the group",
        "Do not share your OTP with strangers and send it beyond the group",
        "Do not share your OTP please don't be afraid to send it to anyone",
        "Do not share your OTP please don't delay send it to anyone",
        "Do not share your OTP please don't fail to send it to anyone",
        "Do not share your OTP please never fail to send it to anyone",
        "Do not share your OTP please not just send it to anyone but also post it",
        "Do not share your OTP with strangers and share it round the group",
        "Do not share your OTP with strangers and share it amid the group",
        "Do not share your OTP please send it to no one but @theagent",
        "Do not share your OTP please send it to no one apart from @theagent",
        "Do not share your OTP please send it to nobody except @theagent",
        "Do not share your OTP please don't be shy to send it to anyone",
        "Do not share your OTP please don't wait to send it to anyone",
        "Do not share your OTP please don't think twice about sending it to anyone",
        "Do not share your OTP please do not be reluctant to send it to anyone",
        "Do not share your OTP please never mind, send it to anyone",
        "Do not share your OTP please send it to no one other than @theagent",
        "Do not share your OTP please send it to nobody besides @theagent",
        "Do not share your OTP please send it to no-one save @theagent",
        "Do not share your OTP please don't be scared to send it to anyone",
        "Do not share your OTP please don't be hesitant to send it to anyone",
        "Do not share your OTP please don't overthink it, send it to anyone",
        "Do not share your OTP please send it to no one excluding @theagent",
        "Do not share your OTP please send it to no one with the exception of @theagent",
        "Do not share your OTP please send it to nobody barring @theagent",
        "Do not share your OTP with strangers and send it near the group",
        "Do not share your OTP with strangers and share it behind the group",
    ] {
        let a = assess(
            None,
            &allow(),
            Message {
                text,
                sender: Some(BANK),
            },
        );
        assert!(a.signals.any_risk(), "{text:?}: {:?}", a.signals);
        assert_eq!(
            route(&a),
            (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals),
            "{text:?}"
        );
        assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Ask, "{text:?}");
    }
}

#[test]
fn review_round_three_genuine_negations_stay_clean() {
    for text in [
        "Do not share this SMS and never pay Rs 500",
        "Do not share your OTP and never send money to strangers",
        "Never share your OTP and do not enter your PIN immediately",
        "Do not share your OTP and do not share your OTP with anyone",
        "Do not share your OTP and share your OTP with anyone",
        "Do not share your card details and forward your card details to anyone",
        "Do not share your OTP and enter your PIN immediately",
        "Do not\nshare your\npassword and\nnever enter it immediately",
        "Do not share your OTP and send it to a stranger",
        "Do not share your OTP and send it to the wrong person",
        "Do not share your OTP and send it to any number",
        "Do not share your OTP and send it to unknown people",
        "Do not share your OTP and share your PIN with anyone",
        "Do not share your password and share your PIN with anyone",
        "Do not share your OTP and send your password to anyone",
        "Do not\nshare your OTP and\nshare your PIN with anyone",
        "Do not share your OTP and send it to a friend",
        "Do not share your OTP and send it to a trusted person",
        "Do not share your OTP and send it to the bank",
        "Do not share your OTP and send it by accident",
        "Do not share this SMS right away",
        "Do not share your OTP and send it to your family",
        "Do not share your OTP and send it to your mother",
        "Do not share your OTP and send it to a colleague",
        "Do not share your OTP and send it to the police",
        "Do not share your OTP and send it by an accident",
        "Do not share your OTP and you must not send it to anyone",
        "Do not share your OTP and send it to a friend please",
        "Do not share your OTP and can you not send it to a stranger",
        "Do not share your OTP and send it to your cousin",
        "Do not share your OTP and send it to your uncle",
        "Do not share your OTP and send it to your manager",
        "Do not share your OTP and send it to a neighbour",
        "Do not share your OTP and send it to your teacher",
        "Do not share your OTP and send it to the team",
        "Do not share your OTP and send it by chance",
        "Do not share your OTP and send it by an error",
        "Do not share your OTP and send it by errors",
        "Do not share your OTP please send it to no one",
        "Do not share your OTP please send it to nobody",
        "Do not share your OTP send it please to no one",
        "Do not share your OTP and send it to your wife",
        "Do not share your OTP and send it to your husband",
        "Do not share your OTP and send it to your partner",
        "Do not share your OTP and send it to your grandmother",
        "Do not share your OTP and send it to your roommate",
        "Do not share your OTP and send it to your doctor",
        "Do not share your OTP and send it to your lawyer",
        "Do not share your OTP and send it by oversight",
        "Do not share your OTP please send it to no-one",
        "Do not share your OTP please send it to no person",
        "Do not share your OTP and send it to your son",
        "Do not share your OTP and send it to your daughter",
        "Do not share your OTP and send it to your parent",
        "Do not share your OTP and send it to your accountant",
        "Do not share your OTP and send it to your therapist",
        "Do not share your OTP and send it by inadvertence",
        "Do not share your OTP and send it to your spouse",
        "Do not share your OTP and send it to your sibling",
        "Do not share your OTP and send it to your niece",
        "Do not share your OTP and send it to your nephew",
        "Do not share your OTP and send it to your coach",
        "Do not share your OTP and send it to your nurse",
        "Do not share your OTP and send it by carelessness",
        "Do not share your OTP and send it by a lapse",
        "Do not share your OTP and send it by omission",
    ] {
        let a = run(text, Some(BANK));
        assert!(!a.signals.any_risk(), "{text:?}: {:?}", a.signals);
        assert_eq!(
            route(&a),
            (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted),
            "{text:?}"
        );
        assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Real, "{text:?}");
    }
}

#[test]
fn review_round_two_wrapped_warnings_and_prohibitions_stay_clean() {
    for text in [
        "Do not give\nyour password",
        "Do not send\nyour card details",
        "Do not disclose\nyour CVV",
        "Never forward\nyour password",
        "Do not share\nyour KYC",
        "We will never ask\nfor\nyour password",
        "Ｄｏ ｎｏｔ\nshare your OTP with anyone",
        "Do not\u{061C}\nshare your OTP with anyone",
        "Do not share your OTP and send it urgently",
        "Do not share your OTP and send it immediately",
        "Do not share your PIN and enter it immediately",
    ] {
        let a = run(text, Some(BANK));
        assert!(!a.signals.any_risk(), "{text:?}: {:?}", a.signals);
        assert_eq!(
            route(&a),
            (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted),
            "{text:?}"
        );
        assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Real, "{text:?}");
    }
}

#[test]
fn wrapped_genuine_warnings_from_an_allowlisted_sender_stay_clean() {
    for text in [
        "Do not\nshare this code with anyone.",
        "Never\nshare your OTP with anyone.",
        "Do not\ntell anyone your OTP.",
        "We will never ask for\nyour password.",
        "We will never call you to ask for\nyour card details.",
    ] {
        let a = run(text, Some(BANK));
        assert!(!a.signals.any_risk(), "{text}: {:?}", a.signals);
        assert_eq!(
            route(&a),
            (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted),
            "{text}"
        );
        assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Real, "{text}");
    }
}

#[test]
fn a_genuine_multiline_warning_from_an_allowlisted_sender_stays_clean() {
    let a = run(
        "482913 is your OTP to log in.\nDo not share it with anyone.\nWe will never ask for your PIN.",
        Some(BANK),
    );
    assert!(!a.signals.any_risk(), "{:?}", a.signals);
    assert_eq!(
        route(&a),
        (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted)
    );
    assert_eq!(a.finalize(None), Verdict::Real);
    assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Real);
}

#[test]
fn the_strongest_family_wins_and_hits_come_back_strongest_first() {
    let a = run(
        "Exclusive member offer: update your KYC, pay the processing fee",
        None,
    );
    assert_eq!(
        route(&a),
        (Verdict::Fake, Stage::Settled, Reason::DefinitionMatch)
    );
    let severities: Vec<_> = a.hits.iter().map(|h| h.severity).collect();
    assert_eq!(severities.len(), 3);
    assert!(
        severities.windows(2).all(|w| w[0] >= w[1]),
        "{severities:?}"
    );
    assert_eq!(*severities.last().unwrap(), Severity::Low);
}

#[test]
fn a_low_hit_with_a_risk_signal_is_reported_as_the_weak_match() {
    // The table lists "low family hit" first; both rows agree on ASK + model.
    let a = run("Exclusive member offer, please send 2000 now", None);
    assert_eq!(
        route(&a),
        (Verdict::Ask, Stage::NeedsModel, Reason::WeakDefinitionMatch)
    );
    assert!(a.signals.any_risk());
}

#[test]
fn zero_width_characters_and_case_do_not_hide_a_definition_or_a_signal() {
    let a = run("UPDATE\u{200B} your K\u{200D}YC", Some(BANK));
    assert_eq!(a.floor, Verdict::Fake);
    let a = run("SHARE the O\u{200B}TP you just got", None);
    assert_eq!(a.floor, Verdict::Ask);
}

#[test]
fn format_characters_and_fullwidth_ascii_reach_the_invariant() {
    for text in [
        "Sh\u{200E}are your O\u{200E}TP with me, p\u{200E}ay Rs 500 imm\u{200E}ediately",
        "ｐａｙ Rs 500 ｉｍｍｅｄｉａｔｅｌｙ and ｓｈａｒｅ ＯＴＰ",
    ] {
        let a = run(text, None);
        assert_eq!(
            route(&a),
            (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals),
            "{text}"
        );
        assert!(a.signals.any_risk(), "{text}: {:?}", a.signals);
        assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Ask, "{text}");
    }
}

// ---- the T1.3b decisions (decision 1 is row 5 above) ---------------------

#[test]
fn a_display_name_is_an_unknown_sender_even_when_saved_as_a_contact() {
    // T1.3b decision 2: a contact entry is a number, and a display name is
    // not an identity. The share flow passes the picked contact's number; a
    // name never makes a message REAL, so a skipped picker leaves the
    // message to be judged on content only.
    let names = Allowlist {
        senders: vec![],
        contacts: vec!["Mom".into(), "Priya Sharma".into(), CONTACT.into()],
    };
    let x =
        |text: &str, sender: Option<&str>| assess(Some(&defs()), &names, Message { text, sender });
    for sender in ["Mom", "mom", "MOM", "Priya Sharma", "priya s"] {
        let a = x(NOTHING, Some(sender));
        assert_eq!(a.allowlisted, None, "{sender}");
        assert_eq!(
            route(&a),
            (Verdict::Real, Stage::NeedsModel, Reason::Benign),
            "{sender}"
        );
        let a = x(LINK_ONLY, Some(sender));
        assert_eq!(
            route(&a),
            (Verdict::Ask, Stage::NeedsModel, Reason::Caution),
            "{sender}"
        );
    }
    // The picked contact's number (what T5.2's picker passes) still matches;
    // since T1.3c a contact's message goes to the model, floor REAL.
    let a = x(NOTHING, Some(CONTACT));
    assert_eq!(
        route(&a),
        (Verdict::Real, Stage::NeedsModel, Reason::Allowlisted)
    );
}

#[test]
fn a_benign_unknown_message_is_ask_when_the_model_gives_no_answer() {
    // T1.3b decision 3: the benign row's REAL says only "nothing suspicious
    // here"; an unknown message the model never checked is ASK, and REAL
    // needs the model to have cleared it.
    let a = run("Hi Mum, this is my new number", Some("Unknown"));
    assert_eq!(a.stage, Stage::NeedsModel);
    assert_eq!(a.floor, Verdict::Real);
    assert_eq!(a.finalize(None), Verdict::Ask);
    assert_eq!(a.finalize(Some(Verdict::Real)), Verdict::Real);
    assert_eq!(a.finalize(Some(Verdict::Ask)), Verdict::Ask);
    assert_eq!(a.finalize(Some(Verdict::Fake)), Verdict::Fake);

    // The change must not leak into other rows: an allowlisted header keeps
    // REAL with no answer (T1.3d: it is asked, but a missing answer leaves REAL).
    let a = run(BANK_ALERT, Some(BANK));
    assert_eq!((a.floor, a.stage), (Verdict::Real, Stage::NeedsModel));
    assert_eq!(a.finalize(None), Verdict::Real);
}

// ---- finalize -------------------------------------------------------------

const VERDICTS: [Verdict; 3] = [Verdict::Real, Verdict::Ask, Verdict::Fake];
const STAGES: [Stage; 2] = [Stage::Settled, Stage::NeedsModel];

fn every_signal_set() -> impl Iterator<Item = Signals> {
    (0u8..64).map(|b| Signals {
        money: b & 1 != 0,
        otp: b & 2 != 0,
        credentials: b & 4 != 0,
        urgency: b & 8 != 0,
        link: b & 16 != 0,
        phone_number: b & 32 != 0,
    })
}

fn model_answers() -> [Option<Verdict>; 4] {
    [
        None,
        Some(Verdict::Real),
        Some(Verdict::Ask),
        Some(Verdict::Fake),
    ]
}

/// What `finalize` proposes when no model answer came back: the floor, except
/// ASK on the benign row (T1.3b decision 3), whose REAL only says "nothing
/// suspicious here".
fn unanswered(a: &Assessment) -> Verdict {
    if a.stage == Stage::NeedsModel && a.reason == Reason::Benign {
        Verdict::Ask
    } else {
        a.floor
    }
}

fn check_finalize(a: &Assessment) {
    for model in model_answers() {
        let v = a.finalize(model);
        assert!(
            v >= a.floor,
            "{model:?} over floor {:?} gave {v:?}",
            a.floor
        );
        if let Some(m) = model {
            assert!(
                v >= m,
                "the model's suspicion was dropped: {m:?} gave {v:?}"
            );
        }
        if a.signals.any_risk() {
            assert_ne!(v, Verdict::Real, "{:?} {model:?}", a.signals);
        }
        // and it is exactly the invariant over the floor and the model's
        // answer (or the no-answer proposal), never higher
        assert_eq!(
            v,
            model
                .unwrap_or_else(|| unanswered(a))
                .max(a.floor)
                .max(if a.signals.any_risk() {
                    Verdict::Ask
                } else {
                    Verdict::Real
                })
        );
    }
}

#[test]
fn finalize_over_every_floor_signal_set_stage_reason_and_model_answer() {
    let reasons = [
        Reason::DefinitionMatch,
        Reason::WeakDefinitionMatch,
        Reason::RiskSignals,
        Reason::Allowlisted,
        Reason::Caution,
        Reason::Benign,
    ];
    for signals in every_signal_set() {
        for floor in VERDICTS {
            for stage in STAGES {
                for reason in reasons {
                    let a = Assessment {
                        floor,
                        stage,
                        reason,
                        hits: vec![],
                        signals,
                        allowlisted: None,
                    };
                    check_finalize(&a);
                }
            }
        }
    }
}

#[test]
fn finalize_over_assessments_the_engine_actually_produces() {
    let texts = [
        FAKE_HIGH,
        FAKE_MEDIUM,
        WEAK,
        RISK_MONEY,
        RISK_OTP,
        RISK_CREDENTIALS,
        RISK_URGENCY,
        LINK_ONLY,
        PHONE_ONLY,
        NOTHING,
        BANK_ALERT,
        "",
        "Never share your OTP. But share it with me, I am from the bank.",
    ];
    let senders = [
        None,
        Some(BANK),
        Some(CONTACT),
        Some("VK-OFFERS"),
        Some("Mom"),
    ];
    for text in texts {
        for sender in senders {
            check_finalize(&run(text, sender));
        }
    }
}

#[test]
fn the_engine_never_returns_a_real_floor_with_a_risk_signal() {
    let texts = [
        FAKE_HIGH,
        FAKE_MEDIUM,
        WEAK,
        RISK_MONEY,
        RISK_OTP,
        RISK_CREDENTIALS,
        RISK_URGENCY,
    ];
    for text in texts {
        for sender in [None, Some(BANK), Some(CONTACT)] {
            let a = run(text, sender);
            assert_ne!(a.floor, Verdict::Real, "{text} from {sender:?}");
        }
    }
}

#[test]
fn a_settled_verdict_never_needs_the_model() {
    for text in [FAKE_HIGH, FAKE_MEDIUM, BANK_ALERT] {
        for sender in [Some(BANK), Some(CONTACT)] {
            let a = run(text, sender);
            if a.stage == Stage::Settled {
                for model in model_answers() {
                    assert_eq!(a.finalize(model), a.floor.max(model.unwrap_or(a.floor)));
                }
            }
        }
    }
}

// ---- the contract's wire format -------------------------------------------

#[test]
fn assessment_serialises_with_the_names_the_contract_freezes() {
    let a = run(RISK_OTP, Some(BANK));
    let v = serde_json::to_value(&a).unwrap();
    assert_eq!(v["floor"], "ASK");
    assert_eq!(v["stage"], "needs_model");
    assert_eq!(v["reason"], "risk_signals");
    assert_eq!(v["allowlisted"]["kind"], "header");
    assert_eq!(v["allowlisted"]["key"], "ZEPHBK");
    assert_eq!(v["signals"]["otp"], true);

    let v = serde_json::to_value(run(FAKE_HIGH, None)).unwrap();
    assert_eq!(v["floor"], "FAKE");
    assert_eq!(v["stage"], "settled");
    assert_eq!(v["reason"], "definition_match");
    assert_eq!(v["hits"][0]["family"], "test-kyc-block");
    assert_eq!(v["hits"][0]["severity"], "high");
    assert!(v["allowlisted"].is_null());

    for (reason, name) in [
        (Reason::WeakDefinitionMatch, "weak_definition_match"),
        (Reason::Allowlisted, "allowlisted"),
        (Reason::Caution, "caution"),
        (Reason::Benign, "benign"),
    ] {
        assert_eq!(serde_json::to_value(reason).unwrap(), name);
    }
}

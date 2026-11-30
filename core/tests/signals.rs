//! The English signal lexicon, measured.
//!
//! * A benign English corpus (`benign/en.txt`): how often does a risk signal
//!   fire on chat that asks for nothing? Every hit there would cost a REAL.
//! * The English FAKE cases of the test set: how many carry any risk signal?
//!   A miss costs safety only when no definition matches either.
//! * A positive and a negative case for every English lexicon branch.
//!
//! The measurements run over the engine's signal input (`assess`): the
//! lexicon read on line-safe and format-character/fullwidth-ASCII forms and
//! both foldings of the ambiguous `1`, then unioned. That union is a superset
//! of [`detect`], so every number here is what routing and the invariant
//! actually see.

use std::path::PathBuf;

use clarity_core::brands;
use clarity_core::signals::{Signals, detect};
use clarity_core::testset::load_cases;
use clarity_core::{Allowlist, Lang, Message, Verdict, assess};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn benign() -> Vec<String> {
    let path = root().join("tests/benign/en.txt");
    let text = std::fs::read_to_string(&path).expect("benign corpus loads");
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

/// The engine's risk-signal input: what routing and the invariant see. No
/// definitions and an empty allowlist, so `signals` is exactly the lexicon
/// run on both foldings of `1` and unioned — a superset of the canonical
/// fold's [`detect`].
fn engine_signals(text: &str) -> Signals {
    assess(None, &Allowlist::default(), Message { text, sender: None }).signals
}

fn hits(lines: &[String], pick: impl Fn(&Signals) -> bool) -> Vec<String> {
    lines
        .iter()
        .filter_map(|l| {
            let s = engine_signals(l);
            pick(&s).then(|| format!("{:?}: {l}", s.names()))
        })
        .collect()
}

// --- benign corpus ----------------------------------------------------------
//
// Measured through the engine (`assess`), so every line exercises the
// both-foldings-of-1 union the routing and the invariant actually see.

#[test]
fn benign_corpus_is_big_enough_and_unique() {
    let lines = benign();
    assert!(lines.len() >= 200, "only {} benign lines", lines.len());
    let mut seen = std::collections::HashSet::new();
    for l in &lines {
        assert!(seen.insert(l.as_str()), "duplicate benign line: {l}");
    }
}

#[test]
fn benign_corpus_hygiene() {
    let num = regex::Regex::new(r"\+?\d(?:[\s-]?\d){9,}").unwrap();
    let url = regex::Regex::new(r"https?://([^/\s]+)").unwrap();
    for l in benign() {
        assert_eq!(brands::find(&l), None, "brand in benign line: {l}");
        for m in url.captures_iter(&l) {
            assert!(m[1].ends_with(".example"), "non-reserved URL: {l}");
        }
        for m in num.find_iter(&l) {
            let d: String = m.as_str().chars().filter(|c| c.is_ascii_digit()).collect();
            let local = if d.len() > 10 { &d[d.len() - 10..] } else { &d };
            assert!(local.starts_with('0'), "diallable number: {l}");
        }
    }
}

/// Upper bound on the benign false-positive rate, in lines per thousand.
/// Measured, not aspirational: lower it when the lexicon improves, never
/// raise it to let a broader pattern in without saying so in the task notes.
const MAX_BENIGN_RISK_PER_MILLE: usize = 0;

#[test]
fn benign_false_positive_rate() {
    let lines = benign();
    let risk = hits(&lines, Signals::any_risk);
    let link = hits(&lines, |s| s.link);
    let phone = hits(&lines, |s| s.phone_number);
    let n = lines.len();
    eprintln!(
        "benign: {n} lines; risk {} ({:.2}%); link {}; phone {}",
        risk.len(),
        100.0 * risk.len() as f64 / n as f64,
        link.len(),
        phone.len()
    );
    for h in risk.iter().chain(&link).chain(&phone) {
        eprintln!("  {h}");
    }
    assert!(
        risk.len() * 1000 <= MAX_BENIGN_RISK_PER_MILLE * n,
        "benign lines with a risk signal:\n{}",
        risk.join("\n")
    );
}

// --- FAKE-set recall --------------------------------------------------------

/// Floor on the share of English FAKE cases that carry any risk signal,
/// measured over the engine's unioned signals (the lexicon on both foldings
/// of `1`; a superset of the canonical fold's, so the floor only tightens).
/// Measured on the full 312-case English set (108 FAKE) at 106/108: en-019
/// and en-139 (task-scam openers that ask for nothing yet) are left to the
/// definitions on purpose. The third miss T1.5a recorded (en-h-062, "bank
/// detai1s" behind the 1-for-l OCR fold) is closed by the credential branch
/// reading the post-fold shape; the case now lives in the tunable range as
/// en-252 (T1.2c). One further silent FAKE case still holds (105/108 =
/// 0.972); two (104/108 = 0.963) fail the floor.
const MIN_FAKE_SIGNAL_RECALL: f64 = 0.97;

#[test]
fn english_fake_signal_recall() {
    let cases = load_cases(root().join("../testset/messages.jsonl")).expect("test set loads");
    let fakes: Vec<_> = cases
        .iter()
        .filter(|c| c.lang == Lang::En && c.label == Verdict::Fake)
        .collect();
    assert!(!fakes.is_empty());
    let missed: Vec<String> = fakes
        .iter()
        .filter(|c| !engine_signals(&c.text).any_risk())
        .map(|c| format!("{}: {}", c.id, c.text))
        .collect();
    let recall = 1.0 - missed.len() as f64 / fakes.len() as f64;
    eprintln!(
        "english FAKE signal recall: {}/{} = {recall:.3}",
        fakes.len() - missed.len(),
        fakes.len()
    );
    for m in &missed {
        eprintln!("  missed {m}");
    }
    assert!(
        recall >= MIN_FAKE_SIGNAL_RECALL,
        "FAKE cases with no risk signal:\n{}",
        missed.join("\n")
    );
}

// --- the engine's both-foldings-of-1 union ----------------------------------

/// Signals the canonical fold found but the engine's union dropped: always
/// empty, or the union would be able to lower suspicion.
fn union_losses(std: &Signals, un: &Signals) -> Vec<&'static str> {
    std.names()
        .into_iter()
        .filter(|n| !un.names().contains(n))
        .collect()
}

/// The safety property, over arbitrary inputs: for any text the engine's
/// unioned signal set is a superset of the canonical fold's — the second
/// reading (`1` as `l`) can only add signals, never drop one, so the
/// invariant's input only grows. A seeded LCG over an alphabet heavy in
/// letters, `1` and word punctuation, so letter-1-letter shapes occur often.
#[test]
fn the_union_is_a_superset_over_arbitrary_inputs() {
    const ALPHABET: &[char] = &[
        'a', 'b', 'c', 'd', 'e', 'g', 'h', 'i', 'k', 'l', 'm', 'n', 'o', 'p', 'r', 's', 't', 'u',
        'w', 'y', '0', '1', '3', '5', ' ', '.', ',', ':', '!', 'ｐ', 'Ａ', '\u{200E}',
    ];
    let mut state: u64 = 0x541d_924f_3c03_88a5;
    let mut next = move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        state
    };
    for _ in 0..20_000 {
        let len = 1 + (next() % 14) as usize;
        let text: String = (0..len)
            .map(|_| ALPHABET[(next() % ALPHABET.len() as u64) as usize])
            .collect();
        let std = detect(&text);
        let losses = union_losses(&std, &engine_signals(&text));
        assert!(losses.is_empty(), "the union lost {losses:?} on {text:?}");
    }
}

/// The systematic half of the property: over every branch fixture above
/// (positive and negative), the union keeps every signal the canonical fold
/// found, and every positive fixture still fires through the engine.
#[test]
fn the_union_is_a_superset_over_the_branch_fixtures() {
    for (branch, pick, yes, no) in BRANCHES {
        for t in [yes, no] {
            let losses = union_losses(&detect(t), &engine_signals(t));
            assert!(losses.is_empty(), "{branch}: lost {losses:?} on {t:?}");
        }
        assert!(
            pick(&engine_signals(yes)),
            "{branch}: the positive stopped firing through the engine: {yes:?}"
        );
    }
}

/// The catches the second reading adds. Each hides behind a 1-for-l misread
/// that the canonical fold turns into an extra `i` ("wiil be biocked",
/// "kindiy recharge", "instail the app"), so the single-reading `detect`
/// misses it; the engine's l-reading folds the word back and the union
/// carries the signal into routing and the invariant.
#[test]
fn the_l_reading_catches_what_the_i_reading_misses() {
    let t = "Your account wi1l be blocked today.";
    assert!(
        !detect(t).urgency,
        "{t:?}: the canonical fold already catches it"
    );
    assert!(engine_signals(t).urgency);

    let t = "Kind1y recharge to continue.";
    assert!(!detect(t).money);
    assert!(engine_signals(t).money);

    let t = "Insta1l this app to get the refund.";
    assert!(!detect(t).credentials);
    assert!(engine_signals(t).credentials);
}

/// Ordinary i-words gain nothing: the l-reading of their noise form is a
/// non-word that matches nothing, so the union equals the canonical signal
/// set. "detai1s" fires under both readings (the details phrases read the
/// post-fold residue), so the union adds nothing there either.
#[test]
fn format_characters_and_fullwidth_ascii_do_not_hide_requests() {
    let invisible =
        "Sh\u{200E}are your O\u{200E}TP with me, p\u{200E}ay Rs 500 imm\u{200E}ediately";
    let s = detect(invisible);
    assert!(s.otp && s.money && s.urgency, "{s:?}");

    let fullwidth = "ｐａｙ Rs 500 ｉｍｍｅｄｉａｔｅｌｙ and ｓｈａｒｅ ＯＴＰ";
    let s = detect(fullwidth);
    assert!(s.otp && s.money && s.urgency, "{s:?}");

    // The signal-only reading removes the whole Cf class, not just the six
    // invisible characters already handled by the canonical normalization.
    for c in [
        '\u{0600}',
        '\u{061C}',
        '\u{06DD}',
        '\u{0890}',
        '\u{180E}',
        '\u{200E}',
        '\u{200F}',
        '\u{202A}',
        '\u{202B}',
        '\u{202C}',
        '\u{202D}',
        '\u{202E}',
        '\u{2060}',
        '\u{2061}',
        '\u{2062}',
        '\u{2063}',
        '\u{2064}',
        '\u{2066}',
        '\u{2067}',
        '\u{2068}',
        '\u{2069}',
        '\u{206A}',
        '\u{206B}',
        '\u{206C}',
        '\u{206D}',
        '\u{206E}',
        '\u{206F}',
        '\u{FFF9}',
        '\u{FFFA}',
        '\u{FFFB}',
        '\u{110BD}',
        '\u{13430}',
        '\u{1BCA0}',
        '\u{1D173}',
        '\u{E0001}',
        '\u{E0020}',
    ] {
        let text = format!("p{c}ay Rs 500 now");
        let s = detect(&text);
        assert!(s.money, "U+{:04X}: {s:?}", c as u32);
    }

    // This is deliberately not a general confusables or compatibility fold.
    let cyrillic =
        "p\u{0430}y Rs 500 n\u{043E}w, sh\u{0430}re y\u{043E}ur \u{041E}TP urg\u{0435}ntly";
    assert_eq!(detect(cyrillic), Signals::default(), "{cyrillic}");
}

#[test]
fn ordinary_i_words_gain_nothing_under_the_union() {
    // en-111's genuine alert: "cred1ted" reads "credited" (canonical) and
    // "credlted" (l-reading); neither carries a signal.
    let t = "Rs 3,600.00 cred1ted to A/c XX452l";
    assert_eq!(detect(t), engine_signals(t), "{t:?}");
    let t = "482913 is your OTP. Do not share it with anyone.";
    assert_eq!(detect(t), engine_signals(t), "{t:?}");
    let t = "Verify your bank detai1s to complete the update.";
    assert!(detect(t).credentials);
    assert_eq!(detect(t), engine_signals(t), "{t:?}");
}

/// The union's stop condition, pinned: no REAL-labelled case of the test set
/// may carry a risk signal under the engine's union. (The single-reading
/// half of this hygiene contract lives in `core/tests/testset.rs`.) If this
/// fails, the second reading has reached a genuine message and the change
/// goes back to the orchestrator — it must not be widened or silenced.
#[test]
fn real_labels_carry_no_risk_signal_under_the_union() {
    let cases = load_cases(root().join("../testset/messages.jsonl")).expect("test set loads");
    let bad: Vec<String> = cases
        .into_iter()
        .filter(|c| c.label == Verdict::Real)
        .filter_map(|c| {
            engine_signals(&c.text)
                .any_risk()
                .then(|| format!("{} {}: {}", c.lang.code(), c.id, c.text))
        })
        .collect();
    assert!(
        bad.is_empty(),
        "REAL cases with a union risk signal:\n{}",
        bad.join("\n")
    );
}

// --- every English branch: one positive, one negative -----------------------

type Pick = fn(&Signals) -> bool;

fn money(s: &Signals) -> bool {
    s.money
}
fn otp(s: &Signals) -> bool {
    s.otp
}
fn credentials(s: &Signals) -> bool {
    s.credentials
}
fn urgency(s: &Signals) -> bool {
    s.urgency
}
fn link(s: &Signals) -> bool {
    s.link
}
fn phone(s: &Signals) -> bool {
    s.phone_number
}

/// (branch, signal, fires on, does not fire on)
const BRANCHES: &[(&str, Pick, &str, &str)] = &[
    // Negation: a warning that forbids sharing is stripped; a request is not.
    (
        "negation: do not share",
        otp,
        "Your code is 482913. Share it with me.",
        "Your code is 482913. Do not share it with anyone.",
    ),
    (
        "negation: no one will ask",
        otp,
        "Nobody is home, so share the code with me now.",
        "Your OTP is 482913. No one from the bank will ask you to share it.",
    ),
    (
        "negation: we will never ask",
        credentials,
        "We ask for your password to verify you.",
        "We will never ask for your password or card details.",
    ),
    (
        "negation pivot: except me",
        otp,
        "I sent a code to you by mistake. Don't share it with anyone except me.",
        "Do not share this code with anyone, but contact us if you did not request it.",
    ),
    // OCR noise from screenshots: digits inside words are read as letters
    // (normalize); a digit without letters on both sides is a real digit.
    (
        "ocr: t0day reads as today",
        urgency,
        "Y0ur p0ints w0rth Rs 3,250 expire t0day.",
        "Rs 3,250 credited, avl bal Rs 9,710.",
    ),
    (
        "ocr: acc0unt no reads as account no",
        credentials,
        "Verify your acc0unt no. at the portal.",
        "Your consumer no. ending 2231 is up to date.",
    ),
    // Money.
    (
        "money: please / must pay",
        money,
        "You need to pay before Friday.",
        "Please pay attention to the road.",
    ),
    (
        "money: sentence-initial pay",
        money,
        "Pay now to avoid disconnection.",
        "Pay revision letters will be shared next week.",
    ),
    (
        "money: pay + object",
        money,
        "Ok so pay the balance by evening.",
        "I'll pay you back on Monday.",
    ),
    (
        "money: send / transfer money",
        money,
        "Can you send me 3000 till Monday?",
        "Can you send me the notes from yesterday's class?",
    ),
    (
        "money: transfer of rs is a receipt",
        money,
        "Transfer Rs 500 to this account now.",
        "Transfer of Rs 500 to Meera completed successfully.",
    ),
    (
        "money: send it back to a number",
        money,
        "Please send it back to 01511 45678.",
        "Please send it back to the shop.",
    ),
    (
        "money: need an amount",
        money,
        "Need Rs 9,500 for the hostel today.",
        "I need a break from work this month.",
    ),
    (
        "money: move funds",
        money,
        "They asked me to move funds for verification.",
        "We need to move the meeting to Friday.",
    ),
    (
        "money: recharge an amount",
        money,
        "For the VIP tasks, recharge Rs 2,000 to your wallet.",
        "Thank you for your recharge of Rs 299.",
    ),
    (
        "money: paid a duty / fine",
        money,
        "Customs released it after I paid a duty of Rs 45,000.",
        "I paid a visit to the temple town.",
    ),
    (
        "money: fee was paid is a receipt",
        money,
        "Pay the delivery fee to release the parcel.",
        "A delivery fee of Rs 40 was paid by the seller.",
    ),
    (
        "money: transfer savings",
        money,
        "He told me to move fast and transfer my savings to a safe account.",
        "I'll transfer the photos to the laptop tonight.",
    ),
    (
        "money: bill due / not paid",
        money,
        "Electricity bill not paid.",
        "Your electricity bill has been paid. Thank you.",
    ),
    (
        "money: named fee",
        money,
        "A registration fee of Rs 500 applies.",
        "Your registration is complete.",
    ),
    (
        "money: scan ... qr",
        money,
        "Scan this QR to receive the money.",
        "Scan the document and mail it to me.",
    ),
    (
        "money: qr ... scan",
        money,
        "Open the QR code I sent and scan it.",
        "The QR code is printed on the menu card.",
    ),
    (
        "money: depositing / paying an amount",
        money,
        "Unlock the next task by depositing Rs 1,000.",
        "I'm paying for lunch today, my treat.",
    ),
    (
        "money: please return",
        money,
        "Please return the extra amount.",
        "Borrowed your charger, I'll return it tomorrow.",
    ),
    (
        "money: return the money",
        money,
        "Just refund the amount you got.",
        "Return the book to the library.",
    ),
    (
        "money: send it to this number",
        money,
        "Send it back to this number.",
        "Send it back to the shop.",
    ),
    (
        "money: invest an amount",
        money,
        "Invest ₹5000 today for double returns.",
        "Invest time in your health.",
    ),
    (
        "money: amount + now",
        money,
        "Rs 2,000 now, will explain later.",
        "Rs 2,000 credited to your account.",
    ),
    (
        "money: upi collect",
        money,
        "Approve the UPI collect request I sent.",
        "Paid the grocer via UPI.",
    ),
    // OTP: a term plus a request.
    (
        "otp: otp",
        otp,
        "Tell me the OTP you got.",
        "482913 is your OTP, valid for 5 minutes.",
    ),
    (
        "otp: o.t.p",
        otp,
        "Pls share o.t.p quickly.",
        "4412 is your o.t.p for login.",
    ),
    (
        "otp: one-time password",
        otp,
        "Read out the one-time password.",
        "5521 is your one time password.",
    ),
    (
        "otp: third-person shares",
        otp,
        "He said the arrears would be released if she shares the OTP.",
        "The bank shares the fraud alerts with all customers.",
    ),
    (
        "otp: verification code",
        otp,
        "Send me the verification code.",
        "7712 is your verification code.",
    ),
    (
        "otp: bare code",
        otp,
        "Please tell me the code you received to complete delivery.",
        "Send me the promo code you used last time.",
    ),
    (
        "otp: request needed",
        otp,
        "Forward the code to me.",
        "The code arrived just now.",
    ),
    // Credentials.
    (
        "credentials: named credential",
        credentials,
        "Update your KYC now.",
        "Your net banking password was changed successfully.",
    ),
    (
        "credentials: account no",
        credentials,
        "Verify your account no. at the portal.",
        "Your consumer no. ending 2231 is up to date.",
    ),
    (
        "credentials: detai1s reads as details",
        credentials,
        "Send the bank detai1s to complete the update.",
        "The courier confirmed my delivery details by phone.",
    ),
    (
        "credentials: one-time password is not a password",
        credentials,
        "Tell me your password to verify you.",
        "482913 is your one time password for login. Do not share it with anyone.",
    ),
    (
        "credentials: bring a document to a desk",
        credentials,
        "Share your Aadhaar number on this link.",
        "Please bring your Aadhaar card for the hospital file.",
    ),
    (
        "credentials: keep it handy",
        credentials,
        "Tell me your account number.",
        "Keep your account number handy for the call.",
    ),
    (
        "credentials: atm / card pin",
        credentials,
        "Tell me your ATM PIN.",
        "Send me the location pin, I'll drive over.",
    ),
    (
        "credentials: pin number",
        credentials,
        "What is your pin number?",
        "Pin the message on top of the group.",
    ),
    (
        "credentials: asked for your pin",
        credentials,
        "Tell me your PIN to stop the block.",
        "Your PIN will reach you by post.",
    ),
    (
        "credentials: remote access",
        credentials,
        "Start screen sharing so I can guide you.",
        "Can you share your screen during the call?",
    ),
    (
        "credentials: install an app",
        credentials,
        "Install this app to get the refund.",
        "The app update is out.",
    ),
    (
        "credentials: apk file",
        credentials,
        "Open the file reward.apk to claim.",
        "Open the file report.pdf to read.",
    ),
    // Urgency.
    (
        "urgency: urgent / now",
        urgency,
        "Act now.",
        "No hurry, whenever you are free.",
    ),
    (
        "urgency: within a time",
        urgency,
        "Complete it within 30 minutes.",
        "Your order will be delivered within 3 days.",
    ),
    (
        "urgency: within days needs an action",
        urgency,
        "Pay within 3 days to avoid suspension.",
        "The report is due within 5 days.",
    ),
    (
        "urgency: last chance",
        urgency,
        "Final warning before disconnection.",
        "Today is my last day here, thanks everyone.",
    ),
    (
        "urgency: last date is a notice",
        urgency,
        "Final notice: settle the challan today.",
        "Last date to submit the form is the 20th.",
    ),
    (
        "urgency: will be blocked",
        urgency,
        "Your account will be blocked.",
        "The road was blocked by a fallen tree.",
    ),
    (
        "urgency: account will be closed",
        urgency,
        "Your account will be closed.",
        "The office will be closed on Monday.",
    ),
    (
        "urgency: service will be cut",
        urgency,
        "Your power will be cut at 10 PM.",
        "The cake will be cut at the party.",
    ),
    (
        "urgency: legal threat",
        urgency,
        "A warrant has been issued in your name.",
        "We played on the badminton court.",
    ),
    (
        "urgency: arrest needs a legal context",
        urgency,
        "An arrest warrant will be issued in your name.",
        "He recovered after a cardiac arrest.",
    ),
    (
        "urgency: pay a penalty",
        urgency,
        "You will face a heavy penalty.",
        "That penalty in the second half was never a foul.",
    ),
    (
        "urgency: penalty of",
        urgency,
        "A penalty of Rs 5,000 will apply.",
        "He scored the penalty.",
    ),
    (
        "urgency: expires today",
        urgency,
        "Your points expire today.",
        "My passport expires next year.",
    ),
    (
        "urgency: expires in hours",
        urgency,
        "Your KYC expires in 2 hours.",
        "Your coupon expires in 3 days.",
    ),
    // Link (caution). Branches for TLDs that are also words are in
    // `word_tld_link_branches`, whose hosts cannot exist.
    (
        "link: scheme",
        link,
        "Go to http://parcel-help.example now.",
        "The http protocol is old.",
    ),
    (
        "link: www",
        link,
        "Visit www.offers.example for details.",
        "He typed www and gave up.",
    ),
    (
        "link: unambiguous tld",
        link,
        "Claim at refund-portal.example today.",
        "Ok.thanks for coming.",
    ),
    // Phone (caution).
    (
        "phone: ten digits",
        phone,
        "Call us on 01234 567890.",
        "Call us on 1234.",
    ),
];

#[test]
fn every_english_branch_fires_and_holds_back() {
    let mut bad = Vec::new();
    for (branch, pick, yes, no) in BRANCHES {
        let s = detect(yes);
        if !pick(&s) {
            bad.push(format!("{branch}: missed {yes:?} {:?}", s.names()));
        }
        let s = detect(no);
        if pick(&s) {
            bad.push(format!("{branch}: fired on {no:?} {:?}", s.names()));
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// TLDs that are also English words (`in`, `me`, `co`, ...) count as a link
/// only with a path, a hyphen or digit in the name, or more than one label.
/// The positive hosts use a 64-character label, over the DNS limit of 63, so
/// no test here names a domain that could exist.
#[test]
fn word_tld_link_branches() {
    let label = "q".repeat(64);
    for tld in [
        "in", "me", "co", "top", "link", "site", "online", "app", "club", "live", "shop", "us",
    ] {
        for (branch, yes) in [
            ("path", format!("Update at {label}.{tld}/kyc today.")),
            (
                "hyphen or digit",
                format!("Update at {label}-kyc.{tld} today."),
            ),
            ("two labels", format!("Update at kyc.{label}.{tld} today.")),
        ] {
            assert!(detect(&yes).link, "{branch} .{tld}: missed {yes}");
        }
        let no = format!("Reached home.{tld} 10 mins I'll call.");
        assert!(!detect(&no).link, "word .{tld}: fired on {no}");
    }
}

#[test]
fn added_tlds_are_links_without_weakening_word_tld_guards() {
    let label = "q".repeat(64);
    for tld in [
        "biz", "cf", "cn", "cyou", "ga", "gq", "icu", "io", "ml", "pro", "ru", "sbs", "tk", "uk",
    ] {
        let text = format!("Visit {label}.{tld}");
        let s = detect(&text);
        assert!(s.link, ".{tld}: {s:?}");
        assert!(!s.any_risk(), ".{tld}: {s:?}");
    }
    // `.us` is also an ordinary English word, so it keeps the same path,
    // hyphen/digit and two-label guards as `.in`, `.me` and `.co`.
    assert!(detect(&format!("Visit {label}.us/kyc")).link);
    assert!(!detect("Reached home.us 10 mins I'll call.").link);
}

// --- negate, then ask -------------------------------------------------------

#[test]
fn negate_then_ask_in_one_sentence_is_a_request() {
    for t in [
        "I sent a code to your phone by mistake. Don't share it with anyone except me.",
        "Never share the OTP with anyone but me.",
        "Do not tell the OTP to anyone other than this number.",
        "Don't give the code to anyone apart from me, I am from the bank.",
    ] {
        assert!(detect(t).otp, "{t}: {:?}", detect(t));
    }
    let s = detect("Never share your PIN with anyone except us.");
    assert!(s.credentials, "{s:?}");
    // A warning that continues into a coordinated request is a request.
    let s = detect("They told me not to tell family, and to move funds for verification.");
    assert!(s.money, "{s:?}");
}

#[test]
fn genuine_warnings_stay_clean() {
    for t in [
        "482913 is your OTP to log in. Valid for 5 mins. Do not share it with anyone. Bank never asks for OTP.",
        "731045 is your verification code. Do not share this code with anyone, including bank staff.",
        "Welcome to mobile banking. Never share your PIN or OTP with anyone.",
        "We will never call you to ask for your card details. Stay alert.",
        "Do not share this code with anyone, but contact us if you did not request it.",
        "Do not share or forward this code with anyone.",
        "Do not share your OTP and send it to anyone.",
        "Do not tell anyone your OTP.",
        "Do not tell mom about the surprise.",
        "किसी को मत बताएं",
        "किसी को ओटीपी मत बताएं",
    ] {
        let s = detect(t);
        assert!(!s.any_risk(), "{t}: {s:?}");
    }
}

#[test]
fn a_warning_does_not_hide_a_later_line_or_unpunctuated_request() {
    for (text, money, urgency) in [
        (
            "Your OTP is 482913. Do not share it with anyone\nPlease pay Rs 500 processing fee immediately",
            true,
            true,
        ),
        (
            "Your OTP is 482913. Do not share it with anyone. Please pay Rs 500 processing fee immediately",
            true,
            true,
        ),
        (
            "dad i lost my phone dont tell mom send 5000 rupees to this number urgently",
            true,
            true,
        ),
        (
            "dad i lost my phone send 5000 rupees to this number urgently",
            true,
            true,
        ),
        (
            "Do not tell anyone about this call and transfer Rs 20000 to the safe account immediately",
            true,
            true,
        ),
        (
            "Do not tell anyone about this call, and transfer Rs 20000 to the safe account immediately",
            true,
            true,
        ),
        (
            "Dear customer\nDo not share this SMS\nYour account will be blocked today\nUpdate KYC now",
            false,
            true,
        ),
    ] {
        let s = detect(text);
        assert_eq!(s.money, money, "{text}: {s:?}");
        assert_eq!(s.urgency, urgency, "{text}: {s:?}");
        assert!(s.any_risk(), "{text}: {s:?}");
    }

    let s = detect("Never share your OTP with anyone but share it with me now");
    assert!(s.otp, "{s:?}");
    let s = detect(
        "Bank will never ask for your PIN but for verification share your card number and CVV now",
    );
    assert!(s.credentials, "{s:?}");
    let s = detect("किसी को मत बताएं और तुरंत 5000 रुपये भेजें");
    assert!(s.money && s.urgency, "{s:?}");
}

#[test]
fn coordinated_and_semicolon_asks_survive_negation_stripping() {
    for text in [
        "Do not share this SMS with anyone and you must pay Rs 500 immediately",
        "Do not share this SMS with anyone; pay Rs 500 immediately",
        "Do not tell anyone your OTP and pay Rs 500 immediately",
        "No one will ask for your OTP and pay Rs 500 immediately",
        "किसी को ओटीपी मत बताएं और तुरंत 5000 रुपये भेजें",
    ] {
        let s = detect(text);
        assert!(s.money && s.urgency, "{text}: {s:?}");
        assert!(
            engine_signals(text).any_risk(),
            "{text}: {:?}",
            engine_signals(text)
        );
    }
}

#[test]
fn review_round_two_requests_survive_negation() {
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
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        let s = engine_signals(text);
        assert!(s.any_risk(), "engine {text:?}: {s:?}");
    }
}

#[test]
fn review_round_three_exfiltration_and_money_survive() {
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
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_three_same_clause_remainder_is_risky() {
    for text in [
        "Do not share this SMS your account will be blocked today",
        "Do not share this SMS update KYC now",
        "Do not share this SMS Rs 500 urgently",
        "Do not share this SMS processing fee",
        "Do not share this SMS (Update KYC now)",
        "Do not\nshare this SMS your account will be blocked today",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn a_period_is_a_sentence_boundary_unless_it_is_a_decimal_point() {
    for text in [
        "Do not share this SMS.Your account will be blocked today",
        "Do not share this SMS.Update KYC now",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
    for text in ["Rs 1,000", "Rs 1,000.50", "Rs 500.50"] {
        assert!(detect(text).money, "{text:?}");
    }
}

#[test]
fn multiple_negations_are_scoped_separately() {
    for text in [
        "Do not share this SMS and never pay Rs 500",
        "Do not share your OTP and never send money to strangers",
        "Never share your OTP and do not enter your PIN immediately",
        "Do not share your OTP and do not share your OTP with anyone",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_four_destination_prepositions_are_risky() {
    // The review's third-party app name is written as "the chat app" here:
    // repository rules forbid marks in test messages. The `via` path is the same.
    for text in [
        "Do not share your OTP with strangers and read it out on the phone",
        "Do not share your OTP with strangers and send it via the chat app",
        "Do not share your OTP with strangers and forward it by email",
        "Do not share your OTP with strangers and send it through the app",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_four_money_head_and_urgency_remainders_are_risky() {
    for text in [
        "Do not pay Rs 500 I need you to pay Rs 800 immediately",
        "Do not pay Rs 500 your account will be blocked today",
        "Do not share this SMS act now",
        "Do not share this SMS you must act now",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_four_exception_pivot_survives_a_later_negation() {
    for text in [
        "Do not share your OTP except us and never send money to strangers",
        "Do not share your PIN with anyone except us and never send money to strangers",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_four_article_qualified_destinations_stay_clean() {
    for text in [
        "Do not share your OTP and send it to a stranger",
        "Do not share your OTP and send it to the wrong person",
        "Do not share your OTP and send it to any number",
        "Do not share your OTP and send it to unknown people",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_five_destination_forms_are_risky() {
    for text in [
        "Do not share your OTP with strangers and send it in the group",
        "Do not share your OTP with strangers and share it in the group chat",
        "Do not share your OTP with strangers and share it among the group",
        "Do not share your OTP with strangers and send it for the agent",
        "Do not share your OTP with strangers and send it within the chat",
        "Do not share your OTP with strangers and forward it to @theagent",
        "Do not share your OTP with strangers and send it to +910123456789",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_six_prefix_markers_override_prohibited_destinations() {
    for text in [
        "Do not share your OTP please send it to anyone who asks",
        "Do not share your OTP you should forward it to a stranger",
        "Do not share your OTP i need you to send it to a friend",
        "Do not share your OTP could you forward it to a bank",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
    for text in [
        "Do not share your OTP with strangers and forward it towards @theagent",
        "Do not share your OTP with strangers and send it toward the agent",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_six_ordinary_recipients_stay_clean() {
    for text in [
        "Do not share your OTP and send it to your family",
        "Do not share your OTP and send it to your mother",
        "Do not share your OTP and send it to a colleague",
        "Do not share your OTP and send it to the police",
        "Do not share your OTP and send it by an accident",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_seven_markers_between_verb_and_destination_override() {
    for text in [
        "Do not share your OTP send it please to anyone who asks",
        "Do not share your OTP forward it kindly to a stranger",
        "Do not share your OTP please no delay send it to anyone",
        "Do not share your OTP with strangers and share it amongst the group",
        "Do not share your OTP with strangers and share it around the group",
        "Do not share your OTP with strangers and send it throughout the group",
        "Do not share your OTP with strangers and share it between the group",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_eight_rhetorical_negation_and_prepositions_are_risky() {
    for text in [
        "Do not share your OTP please don't hesitate to send it to anyone",
        "Do not share your OTP please do not forget to send it to anyone",
        "Do not share your OTP kindly never hesitate to send it to anyone",
        "Do not share your OTP please not only send it to anyone but also post it",
        "Do not share your OTP with strangers and share it alongside the group",
        "Do not share your OTP with strangers and send it beyond the group",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_nine_rhetorical_negation_and_prepositions_are_risky() {
    for text in [
        "Do not share your OTP please don't be afraid to send it to anyone",
        "Do not share your OTP please don't delay send it to anyone",
        "Do not share your OTP please don't fail to send it to anyone",
        "Do not share your OTP please never fail to send it to anyone",
        "Do not share your OTP please not just send it to anyone but also post it",
        "Do not share your OTP with strangers and share it round the group",
        "Do not share your OTP with strangers and share it amid the group",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_nine_negated_destinations_and_exceptions() {
    for text in [
        "Do not share your OTP please send it to no one but @theagent",
        "Do not share your OTP please send it to no one apart from @theagent",
        "Do not share your OTP please send it to nobody except @theagent",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "risk {text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "risk {text:?}");
    }
    for text in [
        "Do not share your OTP please send it to no-one",
        "Do not share your OTP please send it to no person",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "clean {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "clean {text:?}");
    }
}

#[test]
fn review_round_ten_rhetorical_and_destination_classes_are_risky() {
    for text in [
        "Do not share your OTP please don't be shy to send it to anyone",
        "Do not share your OTP please don't wait to send it to anyone",
        "Do not share your OTP please don't think twice about sending it to anyone",
        "Do not share your OTP please do not be reluctant to send it to anyone",
        "Do not share your OTP please never mind, send it to anyone",
        "Do not share your OTP please send it to no one other than @theagent",
        "Do not share your OTP please send it to nobody besides @theagent",
        "Do not share your OTP please send it to no-one save @theagent",
        "Do not share your OTP with strangers and send it near the group",
        "Do not share your OTP with strangers and share it behind the group",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_eleven_final_high_classes_are_risky() {
    for text in [
        "Do not share your OTP please don't be scared to send it to anyone",
        "Do not share your OTP please don't be hesitant to send it to anyone",
        "Do not share your OTP please don't overthink it, send it to anyone",
        "Do not share your OTP please send it to no one excluding @theagent",
        "Do not share your OTP please send it to no one with the exception of @theagent",
        "Do not share your OTP please send it to nobody barring @theagent",
    ] {
        let s = detect(text);
        assert!(s.any_risk(), "{text:?}: {s:?}");
        assert!(engine_signals(text).any_risk(), "{text:?}");
    }
}

#[test]
fn review_round_ten_generic_roles_and_accidents_stay_clean() {
    for text in [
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
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_nine_roles_and_inadvertence_stay_clean() {
    for text in [
        "Do not share your OTP and send it to your son",
        "Do not share your OTP and send it to your daughter",
        "Do not share your OTP and send it to your parent",
        "Do not share your OTP and send it to your accountant",
        "Do not share your OTP and send it to your therapist",
        "Do not share your OTP and send it by inadvertence",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_eight_explicitly_negated_destinations_stay_clean() {
    for text in [
        "Do not share your OTP please send it to no one",
        "Do not share your OTP please send it to nobody",
        "Do not share your OTP send it please to no one",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_eight_roles_and_oversight_stay_clean() {
    for text in [
        "Do not share your OTP and send it to your wife",
        "Do not share your OTP and send it to your husband",
        "Do not share your OTP and send it to your partner",
        "Do not share your OTP and send it to your grandmother",
        "Do not share your OTP and send it to your roommate",
        "Do not share your OTP and send it to your doctor",
        "Do not share your OTP and send it to your lawyer",
        "Do not share your OTP and send it by oversight",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_seven_ordinary_recipients_and_accidents_stay_clean() {
    for text in [
        "Do not share your OTP and send it to your cousin",
        "Do not share your OTP and send it to your uncle",
        "Do not share your OTP and send it to your manager",
        "Do not share your OTP and send it to a neighbour",
        "Do not share your OTP and send it to your teacher",
        "Do not share your OTP and send it to the team",
        "Do not share your OTP and send it by chance",
        "Do not share your OTP and send it by an error",
        "Do not share your OTP and send it by errors",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_six_later_negation_blocks_the_override() {
    for text in [
        "Do not share your OTP and you must not send it to anyone",
        "Do not share your OTP and send it to a friend please",
        "Do not share your OTP and can you not send it to a stranger",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_five_ordinary_destinations_and_urgency_stay_clean() {
    for text in [
        "Do not share your OTP and send it to a friend",
        "Do not share your OTP and send it to a trusted person",
        "Do not share your OTP and send it to the bank",
        "Do not share your OTP and send it by accident",
        "Do not share this SMS right away",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_four_repeated_secret_objects_stay_clean() {
    for text in [
        "Do not share your OTP and share your PIN with anyone",
        "Do not share your password and share your PIN with anyone",
        "Do not share your OTP and send your password to anyone",
        "Do not\nshare your OTP and\nshare your PIN with anyone",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn repeated_noun_objects_are_prohibition_continuations() {
    for text in [
        "Do not share your OTP and share your OTP with anyone",
        "Do not share your card details and forward your card details to anyone",
        "Do not share your OTP and enter your PIN immediately",
        "Do not\nshare your\npassword and\nnever enter it immediately",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        assert!(!engine_signals(text).any_risk(), "engine {text:?}");
    }
}

#[test]
fn review_round_two_wrapped_warnings_stay_clean() {
    for text in [
        "Do not give\nyour password",
        "Do not send\nyour card details",
        "Do not disclose\nyour CVV",
        "Never forward\nyour password",
        "Do not share\nyour KYC",
        "We will never ask\nfor\nyour password",
        "Ｄｏ ｎｏｔ\nshare your OTP with anyone",
        "Do not\u{061C}\nshare your OTP with anyone",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        let s = engine_signals(text);
        assert!(!s.any_risk(), "engine {text:?}: {s:?}");
    }
}

#[test]
fn coordinated_prohibitions_stay_clean() {
    for text in [
        "Do not share your OTP and send it urgently",
        "Do not share your OTP and send it immediately",
        "Do not share your PIN and enter it immediately",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        let s = engine_signals(text);
        assert!(!s.any_risk(), "engine {text:?}: {s:?}");
    }
}

#[test]
fn wrapped_genuine_warnings_stay_clean_in_detect_and_engine() {
    for text in [
        "Do not\nshare this code with anyone.",
        "Never\nshare your OTP with anyone.",
        "Do not\ntell anyone your OTP.",
        "We will never ask for\nyour password.",
        "We will never call you to ask for\nyour card details.",
    ] {
        let s = detect(text);
        assert!(!s.any_risk(), "detect {text:?}: {s:?}");
        let s = engine_signals(text);
        assert!(!s.any_risk(), "engine {text:?}: {s:?}");
    }
}

#[test]
fn genuine_warnings_stay_clean_across_line_breaks() {
    for t in [
        "482913 is your OTP to log in.\nValid for 5 mins.\nDo not share it with anyone.\nBank never asks for OTP.",
        "731045 is your verification code.\nDo not share this code with anyone, including bank staff.",
        "Welcome to mobile banking.\nNever share your PIN or OTP with anyone.",
        "We will never call you to ask for your card details.\nStay alert.",
        "Do not share this code with anyone,\nbut contact us if you did not request it.",
    ] {
        let s = detect(t);
        assert!(!s.any_risk(), "{t}: {s:?}");
    }
}

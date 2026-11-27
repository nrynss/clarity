//! Third-party marks that must never appear in definitions or the test set.
//!
//! The hackathon rules forbid third-party trademarks and PII, so definitions
//! describe *who is impersonated* generically ("a bank", "a courier") rather
//! than by name. This list is a tripwire, not an exhaustive register: it
//! catches the names a model is most likely to reach for in Indian scam
//! examples. Matching is whole-word, case-insensitive, after normalization.
//!
//! False positives are tolerated where the mark is the likelier reading: a
//! hit only rejects a definition or a test case, which can be reworded, while
//! a miss puts a mark in a shipped file. Known ambiguous entries: `tcs` (also
//! "tax collected at source"), `bhim` (also a given name), `lic`, `telegram`,
//! `amazon` and `google`; `twitter` (an ordinary, if rare, verb) and `mudra`
//! (a yoga and dance term) joined them for the same reason. Words that are
//! mainly ordinary English (`wise`,
//! `visa`, `square`, `chase`) are not listed; a mark that is also an
//! everyday word is caught only through an unambiguous variant
//! (`transferwise`). `apple` is listed (as a device mark) despite being a
//! common noun, because the corpus generator reached for it.
//!
//! # Near-misses (T1.1c)
//!
//! Exact matching misses a mark spelt one letter off: Carbon wrote "cisef
//! personnel buying" for `cisf` and the tripwire passed it. [`find`]
//! therefore also reports a word one edit away from a mark, under a rule
//! narrow enough not to flag ordinary words:
//!
//! 1. **Opt-in marks only.** Only the marks in [`BLOCKED_FUZZY`] are matched
//!    loosely; every other mark stays exact. A plain edit-distance rule over
//!    the whole list over-fires on everyday words (canada/canara,
//!    delivery/delhivery, apply/apple, via/nia, old/ola, upi/ups, phone/iphone,
//!    email/gmail, repay/rupay, finance/binance, user/uber, room/zoom,
//!    data/tata, train/trai, buses/bses), so a mark joins the list only after
//!    its one-edit neighbours have been searched for ordinary words and
//!    names, and any that matter are in [`NEAR_MISS_ORDINARY`]. That search
//!    does not find everything; the ordinary words known to have been
//!    missed are listed on [`BLOCKED_FUZZY`]. The list is the public bodies
//!    a scam impersonates (the `cisef` case) and the most distinctive
//!    commercial marks.
//! 2. **Word tokens.** The normalized text is split into words on any
//!    non-alphanumeric character; each ASCII word is compared with each fuzzy
//!    mark. Multi-word and Indic-script marks stay exact.
//! 3. **Length decides the edit.** A mark of four letters or fewer (`cisf`,
//!    `sebi`, `hdfc`) is matched only by a word that is the mark with one
//!    letter *inserted*: an acronym spelt out with a vowel ("cisef", "sebbi").
//!    A deletion or substitution there yields another acronym or a real word
//!    (`csf`, `cis`, `semi` for `sebi`). A mark of five letters or more is
//!    matched by any single edit: one letter inserted, deleted or substituted,
//!    or two adjacent letters swapped ("paytym", "flipcart", "icicl").
//! 4. **Exceptions.** [`NEAR_MISS_ORDINARY`] lists the ordinary words that
//!    still sit one edit from a fuzzy mark; they are never near-miss hits.
//!    The list holds five words: `tomato` (one edit from `zomato`), `papal`,
//!    `payal` and `jaypal` (`paypal`) and `kota` (`kotak`), each with its
//!    reason on the list.
//! 5. **Digits fold first.** Both passes read the normalized text, so a
//!    digit between two letters is already a letter when the rule runs:
//!    `C1SEF` reads `cisef`, an ordinary insertion. A digit the fold leaves
//!    alone is an ordinary character, and inserted into a mark it counts as
//!    an inserted letter (`cisf9`, `cis9f`).
//! 6. **Two readings.** Each pass reads the raw text first and then, when
//!    the text holds a backslash escape of a letter, the text with every such
//!    escape read as a space. In a phrase or a path a backslash is an
//!    ordinary character, so `C:\sbi\kyc.exe` names `sbi` and
//!    `C:\paytym\kyc.exe` names `paytym (near paytm)`. In a regex it is an
//!    escape, so `\bsebi` names `sebi` and `\bcisef` names
//!    `cisef (near cisf)`. The near-miss pass reads both readings for the
//!    same reason as the exact pass: a misspelt mark after a backslash in
//!    plain text is visible on the raw text alone. The exact pass covers both
//!    readings before the near-miss pass starts on either, so an exact mark
//!    is reported ahead of a near-miss word wherever each of them sits.
//!    Reading both keeps every hit and has two known false hits, accepted
//!    because a hit only rejects a text that can be reworded. On plain text,
//!    a backslash and the letters after it can spell a mark only once the
//!    escape goes (`C:\vsbi\letter.pdf` names `sbi`). On a regex, the raw
//!    reading gives back a hit that the stripped text alone has not (`\bhim\b`
//!    names `bhim`). Neither was in a definitions file, a test message or a
//!    corpus line at review-p1e. Stripping escapes only where the caller
//!    knows the text is a regex would remove both; that needs the call in
//!    `definitions.rs` and is not done.
//!
//! Left exact on purpose: every mark of three letters (`rbi`, `cbi`, `nia`,
//! `ncb`, `lic`), where one edit is nearly always another word; `trai`
//! (train, trait, trail, tray); `bses` (buses); `umang` (also an ordinary
//! Hindi word and a given name); `bandhan` (an ordinary Hindi word);
//! `delhivery`, `canara`, `apple`, `iphone`, `gmail`, `rupay`, `binance`,
//! `uber`, `zoom`, `tata`, `groww`, `dmart`, `rolex`, `rapido` and the rest,
//! whose one-edit neighbours include ordinary words. A new fuzzy mark is
//! checked the same way before it joins: no ordinary word one edit away, or
//! the word joins [`NEAR_MISS_ORDINARY`] with its reason.

use std::sync::OnceLock;

use regex::Regex;

use crate::normalize::normalize;

pub const BLOCKED: &[&str] = &[
    // Banks
    "sbi",
    "state bank",
    "hdfc",
    "icici",
    "axis bank",
    "kotak",
    "yes bank",
    "pnb",
    "punjab national",
    "bank of baroda",
    "canara",
    "union bank",
    "indusind",
    "idfc",
    "federal bank",
    "south indian bank",
    "bandhan",
    "yono",
    // Payments / wallets / cards
    "paytm",
    "phonepe",
    "google pay",
    "gpay",
    "bhim",
    "mobikwik",
    "amazon pay",
    "rupay",
    "mastercard",
    "npci",
    "razorpay",
    // International payment and remittance marks (T0.6 found generators
    // writing these unprompted). Bare "wise" is left out on purpose: it is an
    // everyday English word, and matching is whole-word; its old name is in.
    "paypal",
    "venmo",
    "cash app",
    "cashapp",
    "zelle",
    "revolut",
    "western union",
    "moneygram",
    "transferwise",
    "skrill",
    "payoneer",
    // Crypto exchanges (investment-group scams). `usdt` is the Tether
    // ticker; scam text also glues it to amounts ("500USDT"), so it is in
    // BLOCKED_EMBEDDED too, where a whole word cannot match.
    "binance",
    "coinbase",
    "wazirx",
    "usdt",
    // Telecom / utilities
    "jio",
    "airtel",
    "vodafone",
    "vi sim",
    "bsnl",
    "kseb",
    "tata power",
    "adani",
    // Commerce / delivery / apps
    "amazon",
    "flipkart",
    "myntra",
    "meesho",
    "swiggy",
    "zomato",
    "olx",
    "blinkit",
    "fedex",
    "dhl",
    "blue dart",
    "bluedart",
    "delhivery",
    "india post",
    "speed post",
    "whatsapp",
    "telegram",
    // Carbon's v1 attempt wrote "complaint registered on twitter" (T2.3).
    "twitter",
    "instagram",
    "facebook",
    "youtube",
    "netflix",
    "hotstar",
    "google",
    "microsoft",
    "anydesk",
    "teamviewer",
    "quicksupport",
    "truecaller",
    "irctc",
    // Insurers / employers commonly impersonated
    "lic",
    "naukri",
    "linkedin",
    "tcs",
    "infosys",
    "wipro",
    // Script variants of the most common ones
    "एसबीआई",
    "पेटीएम",
    "फोनपे",
    "अमेज़न",
    "जियो",
    "एयरटेल",
    "व्हाट्सएप",
    "എസ്ബിഐ",
    "പേടിഎം",
    "ഫോൺപേ",
    "ആമസോൺ",
    "ജിയോ",
    "എയർടെൽ",
    "വാട്സ്ആപ്പ്",
    "കെഎസ്ഇബി",
    // Absorbed from corpus/tests corpus.rs EXTRA_MARKS (T1.1a): real banks,
    // couriers, public bodies, apps and device marks the generator reached
    // for. Whole-word matching; ordinary words stay whole-word only so they do
    // not trip inside other words.
    "bank of india",
    "indian overseas bank",
    "uco bank",
    "bank of maharashtra",
    "punjab & sind",
    "rbl",
    "dbs",
    "hsbc",
    "citibank",
    "citi bank",
    "standard chartered",
    "au small finance",
    "au bank",
    "jana small finance",
    "equitas",
    "ujjivan",
    "dcb bank",
    "karnataka bank",
    "karur vysya",
    "city union bank",
    "j&k bank",
    "csb bank",
    "dhanlaxmi",
    "saraswat",
    "ippb",
    "bajaj finserv",
    "bajaj finance",
    "muthoot",
    "manappuram",
    "tata capital",
    "aditya birla",
    "groww",
    "zerodha",
    "upstox",
    "angel one",
    "dtdc",
    "ekart",
    "xpressbees",
    "ecom express",
    "shadowfax",
    "aramex",
    "ups",
    "usps",
    "royal mail",
    "rbi",
    "cbi",
    "trai",
    "uidai",
    "sebi",
    // IRDA is the insurance regulator's older short name.
    "irda",
    "irdai",
    "epfo",
    "ncb",
    "nia",
    // Paramilitary forces, impersonated in fake-recruitment scams.
    "cisf",
    "crpf",
    "kbc",
    "kaun banega crorepati",
    "digilocker",
    "umang",
    "parivahan",
    "mparivahan",
    "jeevan pramaan",
    "pm kisan",
    // The MUDRA loan scheme; the yoga term yields, as with `bhim`.
    "mudra",
    "bescom",
    "msedcl",
    "mahadiscom",
    "tneb",
    "tangedco",
    "bses",
    "mtnl",
    "tata",
    "reliance",
    "jiomart",
    "ola",
    "uber",
    "rapido",
    "nykaa",
    "ajio",
    "bigbasket",
    "zepto",
    "dunzo",
    "dmart",
    "snapdeal",
    "makemytrip",
    "policybazaar",
    "bookmyshow",
    "byjus",
    "byju's",
    "zoom",
    "skype",
    "gmail",
    "rustdesk",
    "ultraviewer",
    "airdroid",
    "axis",
    "apple",
    "iphone",
    "samsung",
    "oneplus",
    "rolex",
    "gucci",
    "louis vuitton",
    "accenture",
    "cognizant",
    "hcl",
    "tech mahindra",
    "capgemini",
    "deloitte",
    "ibm",
    "freecharge",
    "airtel money",
    "american express",
    "amex",
    "monzo",
];

/// Distinctive marks caught even inside a longer word ("CityKotak"), in text
/// and in sender strings. Only strings that occur in no English word belong
/// here; ordinary words stay in [`BLOCKED`] with whole-word matching.
pub const BLOCKED_EMBEDDED: &[&str] = &[
    "hdfc",
    "icici",
    "kotak",
    "paytm",
    "phonepe",
    "gpay",
    "mobikwik",
    "airtel",
    "flipkart",
    "amazon",
    "indusind",
    "bandhan",
    "yono",
    "bluedart",
    "delhivery",
    "swiggy",
    "zomato",
    "paypal",
    "whatsapp",
    // Crypto amounts are written glued ("500USDT"); in no English word.
    "usdt",
];

/// Short marks caught inside an SMS sender header ("AX-SBIINB"), where a
/// substring match is safe because a header is a code, not words.
pub const BLOCKED_HEADER: &[&str] = &[
    "sbi", "pnb", "axis", "canara", "bob", "jio", "lic", "boi", "uco",
];

/// Marks also caught one edit off, as a whole word (see the module doc,
/// "Near-misses"). Each is in [`BLOCKED`] and is one ASCII word of four
/// letters or more.
///
/// Not every ordinary word one edit from these marks is in
/// [`NEAR_MISS_ORDINARY`]. Still flagged: `phoneme` (`phonepe`), `besom`
/// (`bescom`) and `twiggy` (`swiggy`), which are English dictionary words;
/// `udai` (`uidai`) and `sebin` (`sebi`), which are given names; `pomato`,
/// `somato` (`zomato`), `wiggy`, `swaggy` (`swiggy`) and `artel` (`airtel`),
/// rarer English words; `cici` (`icici`), a nickname; and `vidai`, `bidai`
/// (`uidai`), `irada` (`irda`) and `paribahan` (`parivahan`), words of
/// Hindi, Urdu and Bengali in Latin letters.
/// A false hit rejects a definition or a test case, which can be reworded.
/// To stop one, add the word to [`NEAR_MISS_ORDINARY`] with its reason or
/// take the mark off this list, changing the copy of the list that the test
/// `every_fuzzy_mark_is_caught_one_edit_off` holds; do not loosen the rule
/// for one case.
pub const BLOCKED_FUZZY: &[&str] = &[
    // Public bodies, schemes and services impersonated in scams. `cisef`
    // (T6.6) is the case that opened this list.
    "cisf",
    "crpf",
    "sebi",
    "irda",
    "irdai",
    "epfo",
    "npci",
    "uidai",
    "irctc",
    "ippb",
    "bsnl",
    "mtnl",
    "kseb",
    "tneb",
    "bescom",
    "msedcl",
    "mahadiscom",
    "tangedco",
    "parivahan",
    "mparivahan",
    "digilocker",
    // Distinctive commercial marks a scam reaches for first.
    "hdfc",
    "icici",
    "kotak",
    "paytm",
    "phonepe",
    "mobikwik",
    "razorpay",
    "flipkart",
    "swiggy",
    "zomato",
    "whatsapp",
    "indusind",
    "airtel",
    "paypal",
    "truecaller",
    "anydesk",
    "teamviewer",
];

/// Ordinary words one edit from a [`BLOCKED_FUZZY`] mark. They are never a
/// near-miss hit (an exact mark is still caught).
pub const NEAR_MISS_ORDINARY: &[&str] = &[
    "tomato", // One substitution from `zomato`; a food-scam text names it honestly.
    "papal",  // One deletion from `paypal`; an English word.
    "payal",  // One deletion from `paypal`; a given name.
    "jaypal", // One substitution from `paypal`; a given name.
    "kota",   // One deletion from `kotak`; a place.
];

/// `word` is one edit from `mark` under the near-miss rule: for a mark of
/// four letters or fewer, one inserted letter; for a longer mark, one
/// insertion, deletion, substitution or swap of adjacent letters. Equal
/// strings are not a near-miss (the exact matcher owns them).
fn one_edit(mark: &[u8], word: &[u8]) -> bool {
    // `long` is `short` with one byte inserted.
    let inserted = |short: &[u8], long: &[u8]| {
        long.len() == short.len() + 1 && {
            let i = short.iter().zip(long).take_while(|(a, b)| a == b).count();
            short[i..] == long[i + 1..]
        }
    };
    if mark.len() <= 4 {
        return inserted(mark, word);
    }
    if inserted(mark, word) || inserted(word, mark) {
        return true;
    }
    if mark.len() != word.len() {
        return false;
    }
    let diff: Vec<usize> = (0..mark.len()).filter(|&i| mark[i] != word[i]).collect();
    match diff[..] {
        [_] => true,
        [i, j] => j == i + 1 && mark[i] == word[j] && mark[j] == word[i],
        _ => false,
    }
}

/// `text` with every backslash escape of an ASCII letter (`\b`, `\B`, `\s`,
/// `\S`, `\d`, `\D`, `\w`, `\W`, `\A`, `\z`, `\p`, `\n` and the like) read as
/// a space, so a definitions regex such as `\bsebi` or `\brbi\b` cannot hide
/// a mark inside the token "bsebi". An escaped backslash (`\\`) is kept as
/// it is and never starts an escape.
///
/// Only a regex needs the reading, and [`find`] cannot tell a regex from other
/// text: in a phrase or a path a backslash is an ordinary character, and
/// there the reading alone loses the mark (`C:\sbi\kyc.exe` would read
/// `C: bi kyc.exe`). So [`find`] and [`find_near`] read the escape-stripped
/// text beside the raw text, never instead of it.
fn strip_escapes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\\', Some('\\')) => {
                out.push_str("\\\\");
                chars.next();
            }
            ('\\', Some(n)) if n.is_ascii_alphabetic() => {
                out.push(' ');
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// The first exact whole-word mark of [`BLOCKED`] found in `text`, if any,
/// returned as matched. This is [`find`]'s exact pass on one reading of the
/// text.
fn exact_in(text: &str) -> Option<String> {
    matcher()
        .find(&normalize(text))
        .map(|m| m.as_str().to_string())
}

/// The first word of `text` one edit from a [`BLOCKED_FUZZY`] mark, as
/// `"<word> (near <mark>)"`, if any. This is the near-miss pass on one
/// reading of the text.
fn nearest_in(text: &str) -> Option<String> {
    normalize(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.is_ascii() && !w.is_empty() && !NEAR_MISS_ORDINARY.contains(w))
        .find_map(|w| {
            BLOCKED_FUZZY
                .iter()
                .find(|m| one_edit(m.as_bytes(), w.as_bytes()))
                .map(|m| format!("{w} (near {m})"))
        })
}

/// `pass` on the raw `text` and then, when an escape makes it a different
/// text, on its escape-stripped reading ([`strip_escapes`]). The raw text
/// comes first: it is what a phrase or a path says, and an input the exact
/// pass has always flagged is reported as it was. Without an escape the two
/// readings are the same text, which is read once.
fn each_reading(text: &str, pass: fn(&str) -> Option<String>) -> Option<String> {
    if let Some(hit) = pass(text) {
        return Some(hit);
    }
    let stripped = strip_escapes(text);
    if stripped == text {
        return None;
    }
    pass(&stripped)
}

/// The first word of `text` one edit from a [`BLOCKED_FUZZY`] mark, as
/// `"<word> (near <mark>)"`, if any. Exact marks are [`find`]'s first pass;
/// this is its second. It reads the raw text and then the escape-stripped
/// text (the module doc's "Two readings").
pub fn find_near(text: &str) -> Option<String> {
    each_reading(text, nearest_in)
}

/// The first embedded mark found as a substring of `text`, if any. Exact
/// only: a misspelt mark glued inside a word is not caught.
pub fn find_embedded(text: &str) -> Option<String> {
    let n = normalize(text);
    for m in BLOCKED_EMBEDDED {
        if n.contains(&normalize(m)) {
            return Some((*m).to_string());
        }
    }
    None
}

/// The first header mark found as a substring of `text`, if any. Exact
/// only: a misspelt mark in a sender header is caught when a separator
/// makes it a whole word, by [`find`]'s near-miss pass, and not otherwise.
pub fn find_header(text: &str) -> Option<String> {
    let n = normalize(text);
    for m in BLOCKED_HEADER {
        if n.contains(&normalize(m)) {
            return Some((*m).to_string());
        }
    }
    None
}

fn matcher() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let alts = BLOCKED
            .iter()
            .map(|b| regex::escape(&normalize(b)))
            .collect::<Vec<_>>()
            .join("|");
        // Word boundaries work for Indic scripts too: the regex crate's \w
        // includes combining marks.
        Regex::new(&format!(r"\b(?:{alts})\b")).expect("brand list compiles")
    })
}

/// The first blocked mark found in `text`, if any: an exact whole-word mark
/// from [`BLOCKED`] (returned as matched), else a near-miss of a
/// [`BLOCKED_FUZZY`] mark ([`find_near`]). Each pass reads the raw text and
/// then its escape-stripped reading (the module doc's "Two readings"), so a
/// regex's `\bsebi` names `sebi` and a path's `C:\sbi\kyc.exe` names `sbi`.
/// An exact mark on either reading is reported ahead of a near-miss word.
pub fn find(text: &str) -> Option<String> {
    each_reading(text, exact_in).or_else(|| find_near(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_marks_case_insensitively() {
        assert_eq!(find("Your SBI account").as_deref(), Some("sbi"));
        assert_eq!(
            find("pay via Google Pay now").as_deref(),
            Some("google pay")
        );
        assert_eq!(find("आपका पेटीएम खाता").as_deref(), Some("पेटीएम"));
    }

    #[test]
    fn finds_payment_and_remittance_marks() {
        for (text, mark) in [
            ("Send it by PayPal today", "paypal"),
            ("my venmo is open", "venmo"),
            ("pay me on Cash App", "cash app"),
            ("CashApp only", "cashapp"),
            ("use Zelle", "zelle"),
            ("a Revolut card", "revolut"),
            ("collect at Western Union", "western union"),
            ("via MoneyGram", "moneygram"),
            ("my Monzo account", "monzo"),
            ("TransferWise fee", "transferwise"),
            ("deposit to Binance", "binance"),
        ] {
            assert_eq!(find(text).as_deref(), Some(mark), "{text}");
        }
    }

    #[test]
    fn finds_the_marks_carbon_reached_for() {
        for (text, mark) in [
            ("complaint registered on Twitter", "twitter"),
            ("irda registration fee", "irda"),
            ("cisf recruitment fee", "cisf"),
            ("crpf constable fee", "crpf"),
            ("mudra loan approval fee", "mudra"),
            ("pay 500 usdt to release", "usdt"),
        ] {
            assert_eq!(find(text).as_deref(), Some(mark), "{text}");
        }
        // Glued to an amount: whole-word matching misses, embedded catches.
        assert_eq!(find("pay 500USDT now"), None);
        assert_eq!(find_embedded("pay 500USDT now").as_deref(), Some("usdt"));
    }

    #[test]
    fn everyday_words_that_are_also_marks_are_not_flagged() {
        for text in [
            "a wise choice",
            "be wise, check first",
            "otherwise it will expire",
            "likewise for the second parcel",
            "your visa interview",
            "union of two accounts",
            "western region office",
            "cash application form",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
    }

    #[test]
    fn whole_words_only() {
        assert_eq!(find("airtelling"), None); // mark inside a word
        assert_eq!(find("a public notice"), None); // "lic" inside a word
        assert_eq!(find("your bank account"), None);
    }

    #[test]
    fn near_misses_of_fuzzy_marks_are_caught() {
        for (text, hit) in [
            // T6.6: Carbon's phrase, a vowel inserted into an acronym.
            ("cisef personnel buying", "cisef (near cisf)"),
            ("crepf constable posting", "crepf (near crpf)"),
            ("sebbi registered adviser", "sebbi (near sebi)"),
            ("irdaa licence renewal", "irdaa (near irda)"),
            ("epfos claim settled", "epfos (near epfo)"),
            ("uidaii update centre", "uidaii (near uidai)"),
            ("uidi biometric lock", "uidi (near uidai)"),
            ("irtcc ticket refund", "irtcc (near irctc)"),
            ("bsnel sim upgrade", "bsnel (near bsnl)"),
            ("parivahn challan", "parivahn (near parivahan)"),
            ("digilocer document", "digilocer (near digilocker)"),
            ("hdfcc netbanking", "hdfcc (near hdfc)"),
            ("icicl card blocked", "icicl (near icici)"),
            ("paytym wallet", "paytym (near paytm)"),
            ("flipcart order", "flipcart (near flipkart)"),
            ("whatsap group", "whatsap (near whatsapp)"),
            ("airtle recharge", "airtle (near airtel)"),
            ("anydesc support", "anydesc (near anydesk)"),
            // Digits inside words fold first: "c1sef" reads "cisef".
            ("C1SEF personnel", "cisef (near cisf)"),
        ] {
            assert_eq!(find(text).as_deref(), Some(hit), "{text}");
        }
    }

    #[test]
    fn every_fuzzy_mark_is_caught_one_edit_off() {
        // BLOCKED_FUZZY written out, in its order, so a mark leaves it only by
        // an edit that shows up here too. Walking the list itself pinned
        // nothing: a mark deleted from it was no longer checked and no test
        // failed (kotak, paypal, tneb, teamviewer and razorpay were tried).
        // Then every mark is proved caught by every edit its length allows,
        // not only by the seventeen the examples above spell wrong. A
        // misspelling one edit from two marks ("idai" from `irdai` and `uidai`)
        // proves nothing about either, so each one used is one edit from its
        // own mark alone, and the hit names that mark.
        let listed = [
            // Public bodies, schemes and services.
            "cisf",
            "crpf",
            "sebi",
            "irda",
            "irdai",
            "epfo",
            "npci",
            "uidai",
            "irctc",
            "ippb",
            "bsnl",
            "mtnl",
            "kseb",
            "tneb",
            "bescom",
            "msedcl",
            "mahadiscom",
            "tangedco",
            "parivahan",
            "mparivahan",
            "digilocker",
            // Commercial marks.
            "hdfc",
            "icici",
            "kotak",
            "paytm",
            "phonepe",
            "mobikwik",
            "razorpay",
            "flipkart",
            "swiggy",
            "zomato",
            "whatsapp",
            "indusind",
            "airtel",
            "paypal",
            "truecaller",
            "anydesk",
            "teamviewer",
        ];
        assert_eq!(
            BLOCKED_FUZZY,
            &listed[..],
            "BLOCKED_FUZZY changed: change this copy with it, on purpose"
        );
        let near = |w: &str| -> Vec<&str> {
            BLOCKED_FUZZY
                .iter()
                .copied()
                .filter(|x| one_edit(x.as_bytes(), w.as_bytes()))
                .collect()
        };
        // An exception word is one edit from a fuzzy mark on purpose, so this
        // walk meets some of them (`papal` and `payal` are deletions of
        // `paypal`, `kota` of `kotak`). Only a word on the exception list is
        // skipped below, and every exception must still sit one edit from a
        // fuzzy mark: one that is near no mark excepts nothing and fails here.
        for w in NEAR_MISS_ORDINARY {
            assert!(
                !near(w).is_empty(),
                "{w} is an exception but is near no fuzzy mark"
            );
        }
        for m in listed {
            let long = m.len() >= 5;
            let edits = [
                (
                    "an insertion",
                    (0..=m.len())
                        .map(|i| format!("{}q{}", &m[..i], &m[i..]))
                        .collect::<Vec<_>>(),
                ),
                (
                    "a deletion",
                    if long {
                        (0..m.len())
                            .map(|i| format!("{}{}", &m[..i], &m[i + 1..]))
                            .collect()
                    } else {
                        Vec::new()
                    },
                ),
                (
                    "a substitution",
                    if long {
                        (0..m.len())
                            .map(|i| format!("{}q{}", &m[..i], &m[i + 1..]))
                            .collect()
                    } else {
                        Vec::new()
                    },
                ),
                (
                    "a swap",
                    if long {
                        (0..m.len() - 1)
                            .map(|i| {
                                format!(
                                    "{}{}{}{}",
                                    &m[..i],
                                    &m[i + 1..i + 2],
                                    &m[i..i + 1],
                                    &m[i + 2..]
                                )
                            })
                            .collect()
                    } else {
                        Vec::new()
                    },
                ),
            ];
            for (edit, candidates) in edits {
                if candidates.is_empty() {
                    continue; // a short mark takes insertions only
                }
                // A word the exception list holds is never a near-miss hit,
                // so it is the one kind of word this walk skips.
                let own: Vec<String> = candidates
                    .into_iter()
                    .filter(|w| near(w) == vec![m] && !NEAR_MISS_ORDINARY.contains(&w.as_str()))
                    .collect();
                assert!(
                    !own.is_empty(),
                    "{m}: no {edit} of it is one edit from that mark alone"
                );
                for w in own {
                    assert_eq!(
                        find_near(&w).as_deref(),
                        Some(format!("{w} (near {m})").as_str()),
                        "{m}: {w:?}, by {edit}"
                    );
                }
            }
        }
    }

    #[test]
    fn ordinary_words_near_marks_are_not_flagged() {
        // T6.6's distance-1 neighbours, and others one edit from a mark,
        // whether the mark is exact-only or fuzzy.
        for text in [
            "a parcel from canada",
            "delivery is pending",
            "apply for the loan",
            "pay via the link",
            "an old number",
            "pay by upi now",
            "a new phone",
            "the role of the agent",
            "a trap to train you",
            "a semi-urban branch",
            "buses are late",
            "tomato prices fell",
            // The review-p1d exceptions: ordinary words one edit from a fuzzy
            // mark (papal, payal and jaypal from `paypal`, kota from `kotak`).
            "the papal visit",
            "payal filed the complaint",
            "jaypal filed the complaint",
            "a train to kota",
            "finance company",
            "send an email",
            "repay the loan",
            "your data is safe",
            "the user account",
            "a hotel room",
            "a smart card",
            "grow your savings",
            "the job is a bot",
            "your kyc is due",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
    }

    #[test]
    fn the_exception_list_is_the_five_decided_words() {
        // The user's decision on review-p1d finding 2: `papal`, `payal`,
        // `jaypal` and `kota` are exceptions, and no other word is. The list
        // is written out here as BLOCKED_FUZZY is above. Without this copy a
        // word could join it and no test failed.
        let decided = ["tomato", "papal", "payal", "jaypal", "kota"];
        assert_eq!(
            NEAR_MISS_ORDINARY,
            &decided[..],
            "NEAR_MISS_ORDINARY changed: change this copy with it, on purpose"
        );
    }

    #[test]
    fn ordinary_words_that_stay_flagged_are_flagged() {
        // The other half of that decision: every other ordinary word one edit
        // from a fuzzy mark stays flagged, with the mark it is near. These are
        // the words BLOCKED_FUZZY's note names. No test held them: with
        // `phoneme` on the list, none failed.
        for (word, hit) in [
            ("phoneme", "phoneme (near phonepe)"),
            ("besom", "besom (near bescom)"),
            ("twiggy", "twiggy (near swiggy)"),
            ("udai", "udai (near uidai)"),
            ("sebin", "sebin (near sebi)"),
            ("pomato", "pomato (near zomato)"),
            ("somato", "somato (near zomato)"),
            ("wiggy", "wiggy (near swiggy)"),
            ("swaggy", "swaggy (near swiggy)"),
            ("artel", "artel (near airtel)"),
            ("cici", "cici (near icici)"),
            ("vidai", "vidai (near uidai)"),
            ("bidai", "bidai (near uidai)"),
            ("irada", "irada (near irda)"),
            ("paribahan", "paribahan (near parivahan)"),
        ] {
            assert_eq!(find(word).as_deref(), Some(hit), "{word}");
        }
    }

    #[test]
    fn fuzzy_marks_are_listed_single_ascii_words_of_four_letters_or_more() {
        for m in BLOCKED_FUZZY {
            assert!(BLOCKED.contains(m), "{m} not in BLOCKED");
            assert!(m.len() >= 4, "{m} shorter than four letters");
            assert!(m.bytes().all(|b| b.is_ascii_lowercase()), "{m}");
        }
        for w in NEAR_MISS_ORDINARY {
            assert!(
                BLOCKED_FUZZY
                    .iter()
                    .any(|m| one_edit(m.as_bytes(), w.as_bytes())),
                "{w} is near no fuzzy mark: drop it"
            );
        }
    }

    #[test]
    fn short_fuzzy_marks_take_insertions_only() {
        // Four letters or fewer: deletion, substitution and swap are not
        // near-misses ("cis", "csf", "semi", "icsf").
        for text in ["cis gender", "csf sample", "cicf", "icsf", "semi"] {
            assert_eq!(find(text), None, "{text}");
        }
        // Five or more: all four edits.
        assert!(one_edit(b"paytm", b"paytym")); // insertion
        assert!(one_edit(b"paytm", b"patm")); // deletion
        assert!(one_edit(b"paytm", b"paydm")); // substitution
        assert!(one_edit(b"paytm", b"pyatm")); // adjacent swap
        assert!(!one_edit(b"paytm", b"paytm")); // equal: exact's job
        assert!(!one_edit(b"paytm", b"ptyam")); // two edits
        assert!(one_edit(b"cisf", b"cisfs"));
        assert!(!one_edit(b"cisf", b"cif"));
    }

    #[test]
    fn regex_escapes_do_not_hide_a_mark() {
        // Before T1.1c these read as the tokens "bsebi", "brbi", "bpaytm".
        assert_eq!(find(r"\bsebi").as_deref(), Some("sebi"));
        assert_eq!(find(r"\brbi\b").as_deref(), Some("rbi"));
        assert_eq!(find(r"(?i)\bpaytm").as_deref(), Some("paytm"));
        assert_eq!(find(r"\scisf\d+").as_deref(), Some("cisf"));
        // Short fuzzy marks behind an escape: insertion still matches.
        assert_eq!(
            find(r"\bcisef\s+personnel").as_deref(),
            Some("cisef (near cisf)")
        );
        assert_eq!(find(r"\Wsebbi\b").as_deref(), Some("sebbi (near sebi)"));
        // Ordinary words behind escapes stay clean, and an escaped
        // backslash does not start an escape.
        assert_eq!(find(r"\b(apply|delivery)\s+now\b"), None);
        assert_eq!(find(r"\\bapply"), None);
        assert_eq!(strip_escapes(r"a\bb\\c"), r"a b\\c");
    }

    #[test]
    fn a_backslash_before_a_mark_does_not_hide_it() {
        // In a phrase or a path a backslash is an ordinary character, so the
        // exact pass reads the raw text. On the escape-stripped text alone the
        // backslash took the mark's first letter with it: the path named no
        // mark, and `C:\paytm\kyc.exe` was reported as "aytm (near paytm)".
        // These are flagged as before T1.1c.
        for (text, mark) in [
            (r"C:\sbi\kyc.exe", "sbi"),
            (r"C:\paytm\kyc.exe", "paytm"),
            (r"pay \kotak bank today", "kotak"),
        ] {
            assert_eq!(find(text).as_deref(), Some(mark), "{text}");
        }
        // In a regex the same backslash is an escape, and the mark is still
        // named, through the escape-stripped text.
        for (text, mark) in [(r"\bsebi", "sebi"), (r"\brbi\b", "rbi")] {
            assert_eq!(find(text).as_deref(), Some(mark), "{text}");
        }
        // The raw text is read first. Where the two readings name different
        // exact marks, the mark before T1.1c reported is kept: "union bank"
        // on the raw text, "city union bank" once the escape goes.
        assert_eq!(find(r"\bcity union bank").as_deref(), Some("union bank"));
    }

    #[test]
    fn both_passes_read_the_raw_text_and_the_escape_stripped_text() {
        // The near-miss pass reads both readings too. Only the raw text keeps
        // a misspelt mark after a backslash in plain text (the stripped text
        // reads "aytym", two edits away), and only the stripped text keeps one
        // after a regex escape (the raw text reads "bcisef").
        assert_eq!(
            find_near(r"C:\paytym\kyc.exe").as_deref(),
            Some("paytym (near paytm)")
        );
        assert_eq!(find_near(r"\bcisef").as_deref(), Some("cisef (near cisf)"));
        // An exact mark is reported ahead of a near-miss word, whichever
        // reading each of them is visible on: the exact pass covers both
        // readings before the near-miss pass starts.
        for (text, mark) in [
            (r"C:\sbi\kyc.exe cisef", "sbi"),
            (r"\bcisef C:\sbi\kyc.exe", "sbi"),
            (r"C:\paytym\kyc.exe \brbi\b", "rbi"),
            (r"\brbi\b C:\paytym\kyc.exe", "rbi"),
        ] {
            assert_eq!(find(text).as_deref(), Some(mark), "{text}");
        }
    }

    #[test]
    fn exact_marks_are_reported_as_before() {
        // The exact pass runs first and returns the matched mark unchanged.
        assert_eq!(find("cisf recruitment fee").as_deref(), Some("cisf"));
        assert_eq!(find("Your SBI account").as_deref(), Some("sbi"));
        assert_eq!(find("zomato order").as_deref(), Some("zomato"));
        assert_eq!(find("canara bank").as_deref(), Some("canara"));
        // Exact-only marks are not loosened.
        assert_eq!(find("canaara bank"), None);
        assert_eq!(find("tri the rbii"), None);
        // The exact pass covers the whole text before the near-miss pass
        // starts, so an exact mark is reported wherever it sits, even after a
        // near-miss word; with no exact mark, the first near-miss word is.
        assert_eq!(find("cisef and paytm").as_deref(), Some("paytm"));
        assert_eq!(find("cisef sbi").as_deref(), Some("sbi"));
        assert_eq!(
            find("crepf then cisef").as_deref(),
            Some("crepf (near crpf)")
        );
    }
}

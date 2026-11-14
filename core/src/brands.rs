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
//! `amazon` and `google`. Words that are mainly ordinary English (`wise`,
//! `visa`, `apple`, `square`, `chase`) are not listed; a mark that is also an
//! everyday word is caught only through an unambiguous variant
//! (`transferwise`).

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
    "monzo",
    "western union",
    "moneygram",
    "transferwise",
    "skrill",
    "payoneer",
    // Crypto exchanges (investment-group scams)
    "binance",
    "coinbase",
    "wazirx",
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
];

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

/// The first blocked mark found in `text`, if any.
pub fn find(text: &str) -> Option<String> {
    matcher()
        .find(&normalize(text))
        .map(|m| m.as_str().to_string())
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
}

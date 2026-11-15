//! Personal allowlist: your bank's sender IDs and your real contacts.
//!
//! Indian SMS sender IDs look like `AX-ZEPHBK`, `VM-ZEPHBK-S`: a two-letter
//! operator/circle prefix that varies per delivery, the six-ish character
//! header that identifies the sender, and an optional category suffix
//! (`-S` service, `-T` transactional, `-P` promotional, `-G` government).
//! Only the header is matched. Phone numbers are matched on their last ten
//! digits so `+91 …`, `0…` and bare forms agree.
//!
//! A `contacts` entry is a number, never a name: headers are matched against
//! `senders` only, so a contact saved as `Mom` cannot make a sender calling
//! itself `mom` REAL. A display name is not an identity (anyone can set one),
//! so the share flow on the phone passes the picked contact's *number* and a
//! skipped picker leaves the message to be judged on its content.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Allowlist {
    /// SMS sender headers, e.g. `ZEPHBK` (prefix/suffix forms accepted).
    /// Matched as headers only; a numeric entry still matches a number.
    #[serde(default)]
    pub senders: Vec<String>,
    /// Phone numbers of real contacts, any common format. Matched as numbers
    /// only: a name stored here never matches a sender.
    #[serde(default)]
    pub contacts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "kind", content = "key", rename_all = "snake_case")]
pub enum SenderKey {
    /// Last ten digits of a phone number.
    Phone(String),
    /// Uppercase SMS header without operator prefix or category suffix.
    Header(String),
}

/// Canonical key for a sender string, or `None` if it is empty.
pub fn sender_key(raw: &str) -> Option<SenderKey> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let phone_like = s
        .chars()
        .all(|c| c.is_numeric() || matches!(c, '+' | ' ' | '-' | '(' | ')' | '.'));
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if phone_like && digits.len() >= 10 {
        return Some(SenderKey::Phone(digits[digits.len() - 10..].to_string()));
    }
    if phone_like && !digits.is_empty() {
        // Short codes and partial numbers: match exactly.
        return Some(SenderKey::Phone(digits));
    }

    let upper = s.to_uppercase();
    let mut parts: Vec<&str> = upper
        .split(['-', ' ', '_'])
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() >= 2 && parts[0].len() == 2 && parts[0].chars().all(|c| c.is_ascii_alphabetic())
    {
        parts.remove(0);
    }
    if parts.len() >= 2 && matches!(*parts.last().unwrap(), "S" | "T" | "P" | "G") {
        parts.pop();
    }
    let header = parts.join("");
    (!header.is_empty()).then_some(SenderKey::Header(header))
}

/// Which list an allowlist match came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowSource {
    /// A personal contact: a number matched in `contacts`.
    Contact,
    /// A sender: a header, or a number stored under `senders` (a short code).
    Sender,
}

impl Allowlist {
    /// The allowlist entry this sender matches, if any.
    ///
    /// A header sender is matched against `senders` only and a number against
    /// `contacts` (then `senders`, so a numeric entry such as a short code
    /// still matches): a `contacts` entry is a number, and a display name is
    /// not an identity, so it can never make a message REAL.
    pub fn matches(&self, sender: &str) -> Option<SenderKey> {
        self.matches_with_source(sender).map(|(key, _)| key)
    }

    /// Like [`Allowlist::matches`], and says which list matched. A number in
    /// both lists counts as a contact, the more cautious reading (T1.3c).
    pub fn matches_with_source(&self, sender: &str) -> Option<(SenderKey, AllowSource)> {
        let key = sender_key(sender)?;
        let found = |list: &[String]| {
            list.iter()
                .any(|entry| sender_key(entry).as_ref() == Some(&key))
        };
        let source = match &key {
            SenderKey::Phone(_) if found(&self.contacts) => AllowSource::Contact,
            SenderKey::Phone(_) | SenderKey::Header(_) if found(&self.senders) => {
                AllowSource::Sender
            }
            _ => return None,
        };
        Some((key, source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Allowlist {
        Allowlist {
            senders: vec!["ZEPHBK".into(), "VM-PRNPWR-S".into()],
            contacts: vec!["+91 01234 56789".into()],
        }
    }

    #[test]
    fn header_matches_across_operator_prefixes_and_suffixes() {
        let a = list();
        for s in ["AX-ZEPHBK", "VM-ZEPHBK-T", "zephbk", "JD-ZEPHBK-S"] {
            assert_eq!(
                a.matches(s),
                Some(SenderKey::Header("ZEPHBK".into())),
                "{s}"
            );
        }
        assert!(a.matches("AD-PRNPWR").is_some());
    }

    #[test]
    fn lookalike_headers_do_not_match() {
        let a = list();
        for s in ["AX-ZEPHBNK", "AX-ZEPH8K", "ZEPHBK1", "AX-ZEPHBK-X1"] {
            assert_eq!(a.matches(s), None, "{s}");
        }
    }

    #[test]
    fn phone_formats_agree() {
        let a = list();
        for s in [
            "0123456789",
            "+910123456789",
            "91-01234-56789",
            "(012) 3456 789",
        ] {
            assert!(a.matches(s).is_some(), "{s}");
        }
        assert!(a.matches("+91 01234 56788").is_none());
    }

    #[test]
    fn empty_sender_never_matches() {
        assert_eq!(list().matches("  "), None);
        assert_eq!(Allowlist::default().matches("AX-ZEPHBK"), None);
    }

    fn header(h: &str) -> Option<SenderKey> {
        Some(SenderKey::Header(h.into()))
    }

    fn phone(p: &str) -> Option<SenderKey> {
        Some(SenderKey::Phone(p.into()))
    }

    #[test]
    fn every_category_suffix_is_dropped_with_and_without_a_prefix() {
        for suffix in ["S", "T", "P", "G", "s", "t", "p", "g"] {
            for s in [
                format!("ZEPHBK-{suffix}"),
                format!("AX-ZEPHBK-{suffix}"),
                format!("vk-zephbk-{suffix}"),
            ] {
                assert_eq!(sender_key(&s), header("ZEPHBK"), "{s}");
            }
        }
    }

    #[test]
    fn only_the_four_suffix_letters_are_dropped() {
        for s in [
            "AX-ZEPHBK-X",
            "AX-ZEPHBK-SS",
            "AX-ZEPHBK-ST",
            "AX-ZEPHBK-1",
            "AX-ZEPHBK-GOV",
        ] {
            assert_ne!(sender_key(s), header("ZEPHBK"), "{s}");
        }
    }

    #[test]
    fn operator_prefix_is_exactly_two_letters() {
        // One letter, three letters and digit prefixes are not operator
        // prefixes, so they stay part of the header and never match.
        let a = list();
        for s in ["A-ZEPHBK", "AXE-ZEPHBK", "A1-ZEPHBK", "1X-ZEPHBK"] {
            assert_eq!(a.matches(s), None, "{s}");
        }
        // Any two-letter prefix is accepted: the circle code varies per delivery.
        for p in ["AX", "VM", "JD", "BZ", "ax", "Vk"] {
            assert!(a.matches(&format!("{p}-ZEPHBK")).is_some(), "{p}");
        }
    }

    #[test]
    fn separators_and_case_are_forgiven_in_front_of_the_header() {
        for s in [
            "AX ZEPHBK",
            "ax_zephbk",
            "  AX-ZEPHBK  ",
            "Ax-Zephbk-t",
            "AX - ZEPHBK",
        ] {
            assert_eq!(sender_key(s), header("ZEPHBK"), "{s}");
        }
    }

    #[test]
    fn header_entries_may_be_stored_in_any_of_their_forms() {
        for entry in ["ZEPHBK", "AX-ZEPHBK", "VM-ZEPHBK-S", "zephbk-t"] {
            let a = Allowlist {
                senders: vec![entry.into()],
                contacts: vec![],
            };
            assert_eq!(a.matches("JD-ZEPHBK-P"), header("ZEPHBK"), "{entry}");
        }
    }

    #[test]
    fn lookalike_headers_with_other_scripts_or_hidden_characters_do_not_match() {
        let a = list();
        for s in [
            "AX-ZEPHBK\u{200B}", // zero-width space appended
            "AX-ZEPH\u{200B}BK", // zero-width space inside
            "AX-Z\u{0415}PHBK",  // Cyrillic capital Ie for E
            "AX-\u{FF3A}EPHBK",  // fullwidth Z
            "AX-ZEPHBK.",        // trailing dot
            "AX-ZEPHBKK",        // doubled letter
            "AX-ZEPHB",          // truncated
            "AX-ZEPHBK@example", // address-like
            "\u{202E}AX-ZEPHBK", // right-to-left override
            "ZEPHBK:AX",         // wrong separator, wrong order
        ] {
            assert_eq!(a.matches(s), None, "{s:?}");
        }
    }

    #[test]
    fn a_header_split_by_a_separator_is_collapsed_today() {
        // Characterisation, not endorsement: the parts are joined, so a
        // header with an inner separator equals the unsplit one. SMS headers
        // cannot contain separators, so this only matters for display names.
        assert_eq!(sender_key("ZEPH-BK"), header("ZEPHBK"));
        assert_eq!(sender_key("ZEPH BK"), header("ZEPHBK"));
    }

    #[test]
    fn phone_numbers_agree_across_country_code_trunk_zero_and_punctuation() {
        let a = list();
        for s in [
            "0123456789",
            "+91 0123456789",
            "+91-01234-56789",
            "91 01234 56789",
            "00 91 01234 56789",
            "(+91) 01234.56789",
            "  +91 01234 56789\n",
            "01234 56789",
        ] {
            assert_eq!(a.matches(s), phone("0123456789"), "{s:?}");
        }
    }

    #[test]
    fn phone_numbers_that_differ_anywhere_in_the_last_ten_digits_do_not_match() {
        let a = list();
        for s in [
            "+91 11234 56789",  // first of ten
            "+91 01234 56788",  // last
            "+91 01234 5678",   // nine digits
            "+91 01234 567890", // eleven digits whose last ten differ
        ] {
            assert_eq!(a.matches(s), None, "{s}");
        }
    }

    #[test]
    fn letters_in_a_number_make_it_a_header_not_a_phone() {
        let a = list();
        assert_eq!(a.matches("+91 01234 5678O"), None);
        assert_eq!(sender_key("1800-BANK"), header("1800BANK"));
    }

    #[test]
    fn only_the_last_ten_digits_count_so_other_country_codes_collide_today() {
        // Characterisation of the "last ten digits" rule: a foreign number
        // whose last ten digits equal a contact's matches that contact.
        let a = list();
        assert_eq!(a.matches("+1 012 345 6789"), phone("0123456789"));
        assert_eq!(a.matches("+44 0123456789"), phone("0123456789"));
    }

    #[test]
    fn short_codes_match_exactly_and_only_themselves() {
        let a = Allowlist {
            senders: vec!["56767".into()],
            contacts: vec!["1860 123".into(), "100".into()],
        };
        assert_eq!(a.matches("56767"), phone("56767"));
        assert_eq!(a.matches(" 5-6767 "), phone("56767"));
        assert_eq!(a.matches("1860123"), phone("1860123"));
        assert_eq!(a.matches("100"), phone("100"));
        for s in [
            "567670",          // longer
            "5676",            // shorter
            "156767",          // short code inside a longer one
            "0123456767",      // a ten-digit number ending in the short code
            "+91 0123 456767", // same, with a country code
            "AX-56767",        // short code behind an operator prefix is a header
            "1000",
        ] {
            assert_eq!(a.matches(s), None, "{s}");
        }
    }

    #[test]
    fn empty_and_punctuation_only_senders_and_entries_never_match() {
        let a = Allowlist {
            senders: vec!["".into(), " ".into(), "--".into()],
            contacts: vec!["".into(), "\t".into()],
        };
        for s in ["", " ", "--", "-", "\t", "AX-ZEPHBK", "0123456789"] {
            assert_eq!(a.matches(s), None, "{s:?}");
        }
        assert_eq!(sender_key("--"), None);
        assert_eq!(sender_key("\n"), None);
    }

    #[test]
    fn numbers_stored_under_senders_still_match_but_contact_headers_do_not() {
        // A numeric `senders` entry (a short code, a bank's number) is still
        // tried against a number sender; a `contacts` entry is never tried
        // against a header sender (T1.3b decision 2).
        let a = Allowlist {
            senders: vec!["+91 01234 56789".into()],
            contacts: vec!["AX-ZEPHBK".into()],
        };
        assert_eq!(a.matches("0123456789"), phone("0123456789"));
        assert_eq!(a.matches("VM-ZEPHBK-S"), None);
    }

    #[test]
    fn the_match_says_whether_it_came_from_contacts_or_senders() {
        let a = Allowlist {
            senders: vec!["ZEPHBK".into(), "56767".into(), "+91 01234 99999".into()],
            contacts: vec!["+91 01234 56789".into(), "+91 01234 99999".into()],
        };
        let src = |s: &str| a.matches_with_source(s).map(|(_, src)| src);
        assert_eq!(src("0123456789"), Some(AllowSource::Contact));
        assert_eq!(src("AX-ZEPHBK"), Some(AllowSource::Sender));
        assert_eq!(src("56767"), Some(AllowSource::Sender));
        // in both lists: the cautious reading
        assert_eq!(src("0123499999"), Some(AllowSource::Contact));
        assert_eq!(src("0123400000"), None);
        assert_eq!(src("Mom"), None);
    }

    #[test]
    fn contact_names_never_match_a_sender() {
        // T1.3b decision 2: a `contacts` entry is a number, and a display
        // name is not an identity, so a name saved as a contact can never
        // make a sender allowlisted — not even the sender using that exact
        // name, nor the header-path collisions T1.3 pinned (a trailing
        // single S/T/P/G or a leading two-letter word dropped, spaces
        // vanished).
        let a = Allowlist {
            senders: vec![],
            contacts: vec!["Priya".into(), "Mom".into(), "+91 01234 56789".into()],
        };
        for s in [
            "Mom",
            "mom",
            "MOM",
            "Priya",
            "Priya G",
            "Priya T",
            "Priya Sharma",
            "Jo Smith",
        ] {
            assert_eq!(a.matches(s), None, "{s}");
        }
        // The numbers in the same list keep matching on the last ten digits.
        assert_eq!(a.matches("01234 56789"), phone("0123456789"));
        // A name still parses as a header key, so it equals a header the user
        // deliberately stored in `senders`; only `contacts` names are dead.
        assert_eq!(sender_key("Priya Sharma"), header("PRIYASHARMA"));
        let b = Allowlist {
            senders: vec!["PRIYASHARMA".into()],
            contacts: vec![],
        };
        assert_eq!(b.matches("priya sharma"), header("PRIYASHARMA"));
    }

    #[test]
    fn serde_round_trips_and_rejects_unknown_fields() {
        let a = list();
        let json = serde_json::to_string(&a).unwrap();
        assert_eq!(serde_json::from_str::<Allowlist>(&json).unwrap(), a);
        assert_eq!(
            serde_json::from_str::<Allowlist>("{}").unwrap(),
            Allowlist::default()
        );
        assert!(serde_json::from_str::<Allowlist>(r#"{"names":["Mom"]}"#).is_err());
    }
}

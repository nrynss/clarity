//! Personal allowlist: your bank's sender IDs and your real contacts.
//!
//! Indian SMS sender IDs look like `AX-ZEPHBK`, `VM-ZEPHBK-S`: a two-letter
//! operator/circle prefix that varies per delivery, the six-ish character
//! header that identifies the sender, and an optional category suffix
//! (`-S` service, `-T` transactional, `-P` promotional, `-G` government).
//! Only the header is matched. Phone numbers are matched on their last ten
//! digits so `+91 …`, `0…` and bare forms agree.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Allowlist {
    /// SMS sender headers, e.g. `ZEPHBK` (prefix/suffix forms accepted).
    #[serde(default)]
    pub senders: Vec<String>,
    /// Phone numbers of real contacts, any common format.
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

impl Allowlist {
    /// The allowlist entry this sender matches, if any.
    pub fn matches(&self, sender: &str) -> Option<SenderKey> {
        let key = sender_key(sender)?;
        let hit = match &key {
            SenderKey::Phone(_) => self.contacts.iter().chain(self.senders.iter()),
            SenderKey::Header(_) => self.senders.iter().chain(self.contacts.iter()),
        }
        .any(|entry| sender_key(entry).as_ref() == Some(&key));
        hit.then_some(key)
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
}

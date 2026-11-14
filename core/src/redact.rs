//! Deterministic on-device redaction, run before any submission leaves the
//! phone. Strips OTP-like codes, account / card / Aadhaar-like numbers, phone
//! numbers, masked account numbers, e-mail addresses and UPI IDs. Currency
//! amounts are kept: they are part of the scam's shape, not the victim's
//! identity.

use std::sync::OnceLock;

use regex::Regex;

struct Patterns {
    email_or_upi: Regex,
    masked_account: Regex,
    long_number: Regex,
    code: Regex,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| Patterns {
        email_or_upi: Regex::new(r"[\w.\-+]+@[\w\-]+(\.[\w\-]+)*").unwrap(),
        masked_account: Regex::new(r"(?i)(?:[x*•]{2,}[\s-]?)+\d{2,6}\b").unwrap(),
        // 9+ digits, optionally split by single spaces or dashes; optional +.
        long_number: Regex::new(r"\+?\d(?:[\s-]?\d){8,}").unwrap(),
        // Standalone 4-8 digit run, with an optional currency marker in front
        // that, when present, means "keep it".
        code: Regex::new(r"(?i)(₹\s?|\brs\.?\s?|\binr\s?|रु\.?\s?)?\b(\d{4,8})\b").unwrap(),
    })
}

pub fn redact(text: &str) -> String {
    let p = patterns();
    let s = p.email_or_upi.replace_all(text, |c: &regex::Captures<'_>| {
        if c.get(1).is_some() {
            "[EMAIL]"
        } else {
            "[UPI-ID]"
        }
        .to_string()
    });
    let s = p.masked_account.replace_all(&s, "[ACCOUNT]");
    let s = p.long_number.replace_all(&s, "[NUMBER]");
    let s = p
        .code
        .replace_all(&s, |c: &regex::Captures<'_>| match c.get(1) {
            Some(_) => c[0].to_string(),
            None => "[CODE]".to_string(),
        });
    s.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_otp_and_keeps_amount() {
        assert_eq!(
            redact("Your OTP is 482913 for payment of Rs 4999 to merchant"),
            "Your OTP is [CODE] for payment of Rs 4999 to merchant"
        );
        assert_eq!(
            redact("₹15000 देने होंगे, ओटीपी 1234 बताएं"),
            "₹15000 देने होंगे, ओटीपी [CODE] बताएं"
        );
    }

    #[test]
    fn strips_long_numbers_in_any_grouping() {
        for (input, want) in [
            ("call 01234 567890 now", "call [NUMBER] now"),
            ("call +91-01234-56789", "call [NUMBER]"),
            ("card 4111 1111 1111 1111 exp", "card [NUMBER] exp"),
            ("id 1234 5678 9012", "id [NUMBER]"),
            ("a/c 001234567890123", "a/c [NUMBER]"),
        ] {
            assert_eq!(redact(input), want, "{input}");
        }
    }

    #[test]
    fn strips_masked_accounts_emails_and_upi() {
        assert_eq!(
            redact("debited from A/c XX4521."),
            "debited from A/c [ACCOUNT]."
        );
        assert_eq!(redact("a/c **** 9087 credited"), "a/c [ACCOUNT] credited");
        assert_eq!(redact("send to someone@okdemo now"), "send to [UPI-ID] now");
        assert_eq!(redact("mail help.desk@corp.example"), "mail [EMAIL]");
    }

    #[test]
    fn devanagari_digits_are_digits() {
        assert_eq!(redact("ओटीपी ४८२९१३ है"), "ओटीपी [CODE] है");
    }

    #[test]
    fn leaves_no_identifying_digit_runs() {
        let msgs = [
            "OTP 0042 and 774411, a/c XX1234, ph 9-8-7-6-5-4-3-2-1-0, upi a.b@x",
            "Ref 20261114 card 5500 0000 0000 0004 call (012) 3456 7890",
        ];
        for m in msgs {
            let r = redact(m);
            let mut run = 0;
            for c in r.chars() {
                run = if c.is_numeric() { run + 1 } else { 0 };
                assert!(run < 4, "digit run left in {r:?}");
            }
        }
    }

    #[test]
    fn idempotent() {
        let m = "OTP 482913, a/c XX4521, call 01234 567890, pay ₹500 to a@b";
        assert_eq!(redact(&redact(m)), redact(m));
    }
}

//! Deterministic on-device redaction, run before any submission leaves the
//! phone.
//!
//! What it does, in the order it does it:
//!
//! 1. **Links.** Every URL (with a scheme, with `www.`, or a bare
//!    `host/path`) is cut down to scheme and host. User info, port, path,
//!    query string and fragment are dropped; a path longer than `/` becomes
//!    `/[PATH]`. The host stays because it is the scam's shape; the path and
//!    query are where a per-victim id lives.
//! 2. E-mail addresses and UPI ids, masked account numbers (`XX4521`), phone,
//!    card and Aadhaar-like numbers (9 or more digits, in any grouping).
//! 3. Digits spelled one at a time (`4 8 2 9 1 3`).
//! 4. Every remaining run of four or more digits, in any script, becomes
//!    `[CODE]`, **unless it is marked as a currency amount** (`₹`, `Rs`,
//!    `INR`, `$`, `€`, `£`, `rupees` before it, or `/-`, `rs`, `rupees` after
//!    it), in which case it stays: the amount is the scam's shape, not the
//!    victim's identity.
//!
//! Trade-off, chosen on purpose: a bare number is never kept. A four-digit
//! year, a bare amount and an OTP look identical to a pattern, and keeping
//! the wrong one leaks a code, while dropping the wrong one only costs the
//! lab a detail. So `Pay 4999` becomes `Pay [CODE]` and `Pay Rs 4999` stays.
//!
//! What it cannot do: find personal names or street addresses in running
//! text. That needs language understanding, which is not deterministic. Only
//! the digits inside an address (house number, PIN code) are removed, and
//! only when they run to four or more. See the notes on T1.4 in
//! `dev-diary/PHASE-1-core-contracts.md` for the full list a consent screen
//! can quote.

use std::sync::OnceLock;

use regex::Regex;

struct Patterns {
    url: Regex,
    port: Regex,
    email_or_upi: Regex,
    masked_account: Regex,
    long_number: Regex,
    spelled_digits: Regex,
    code: Regex,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    // `\p{N}` (not `\d`) so that every numeric character a person could type,
    // in any script, counts as a digit.
    P.get_or_init(|| Patterns {
        // `scheme://...`, `www....`, or a bare `host.tld/...` (the last label
        // must start with a letter so `1.5/2` and `Rs.5000/-` are not links).
        url: Regex::new(
            r"(?i)[a-z][a-z0-9+.\-]*://\S+|www\.\S+|(?:[\p{L}\p{N}\-]+\.)+\p{L}[\p{L}\p{N}\-]*[/?#]\S*",
        )
        .unwrap(),
        port: Regex::new(r":\p{N}*$").unwrap(),
        email_or_upi: Regex::new(r"[\w.\-+]+@[\w\-]+(\.[\w\-]+)*").unwrap(),
        masked_account: Regex::new(r"(?i)(?:[x*•]{2,}[\s-]?)+\p{N}{2,}").unwrap(),
        // 9+ digits, optionally split by single spaces or dashes; optional +.
        long_number: Regex::new(r"\+?\p{N}(?:[\s-]?\p{N}){8,}").unwrap(),
        // Four or more single digits split by single spaces or dashes.
        spelled_digits: Regex::new(r"\p{N}(?:[ \-]\p{N}){3,}").unwrap(),
        // A run of 4 or more digits, with an optional currency marker before
        // or after it that, when present, means "keep it".
        code: Regex::new(
            r"(?i)(₹[ 	]?|\$[ 	]?|€[ 	]?|£[ 	]?|\brs\.?[ 	]?|\binr[ 	]?|रु\.?[ 	]?|\brupees?[ 	]?)?\p{N}{4,}([ 	]?(?:/-|\brs\b|\brupees?\b|\binr\b|रुपये|रुपए|രൂപ))?",
        )
        .unwrap(),
    })
}

/// Punctuation that ends a sentence rather than a link.
const LINK_TAIL: &[char] = &['.', ',', ';', ':', '!', '?', ')', '\'', '"', '>'];

/// Cut one URL down to scheme and host.
fn redact_url(url: &str) -> String {
    let trimmed = url.trim_end_matches(LINK_TAIL);
    let tail_punct = &url[trimmed.len()..];

    // Only a real leading scheme counts: an `://` further in belongs to a
    // second link glued on without a space and is dropped with the path.
    let (scheme, rest) = match trimmed.find("://") {
        Some(i)
            if trimmed[..i].starts_with(|c: char| c.is_ascii_alphabetic())
                && trimmed[..i]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)) =>
        {
            trimmed.split_at(i + 3)
        }
        _ => ("", trimmed),
    };
    let (authority, after) = match rest.find(['/', '?', '#']) {
        Some(i) => rest.split_at(i),
        None => (rest, ""),
    };
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = patterns().port.replace(host, "");
    let path = after.split(['?', '#']).next().unwrap_or("");
    let path = if path.len() > 1 { "/[PATH]" } else { path };
    format!("{scheme}{host}{path}{tail_punct}")
}

/// Redact `text` for submission. Idempotent: `redact(&redact(t)) == redact(t)`.
pub fn redact(text: &str) -> String {
    let p = patterns();
    let s = p
        .url
        .replace_all(text, |c: &regex::Captures<'_>| redact_url(&c[0]));
    let s = p.email_or_upi.replace_all(&s, |c: &regex::Captures<'_>| {
        if c.get(1).is_some() {
            "[EMAIL]"
        } else {
            "[UPI-ID]"
        }
        .to_string()
    });
    let s = p.masked_account.replace_all(&s, "[ACCOUNT]");
    let s = p.long_number.replace_all(&s, "[NUMBER]");
    let s = p.spelled_digits.replace_all(&s, "[CODE]");
    let s = p.code.replace_all(&s, |c: &regex::Captures<'_>| {
        if c.get(1).is_some() || c.get(2).is_some() {
            c[0].to_string()
        } else {
            "[CODE]".to_string()
        }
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
    fn amounts_are_kept_only_with_a_currency_mark() {
        for (input, want) in [
            ("pay Rs.4999 now", "pay Rs.4999 now"),
            ("pay INR 25000 now", "pay INR 25000 now"),
            ("pay $1500 now", "pay $1500 now"),
            ("pay 4999/- now", "pay 4999/- now"),
            ("pay 5000 rupees now", "pay 5000 rupees now"),
            ("pay rupees 5000 now", "pay rupees 5000 now"),
            // Bare numbers are never kept: amount, year and OTP look alike.
            ("pay 4999 now", "pay [CODE] now"),
            ("since 2019 only", "since [CODE] only"),
            ("code 5821", "code [CODE]"),
            ("Mrs 5821", "Mrs [CODE]"),
        ] {
            assert_eq!(redact(input), want, "{input}");
        }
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
    fn strips_spelled_out_digits_and_glued_codes() {
        assert_eq!(redact("OTP 4 8 2 9 1 3 ok"), "OTP [CODE] ok");
        assert_eq!(redact("OTP 4-8-2-9 ok"), "OTP [CODE] ok");
        assert_eq!(redact("ref AB12345678"), "ref AB[CODE]");
        assert_eq!(redact("G-482913 is your code"), "G-[CODE] is your code");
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
    fn malayalam_digits_are_digits() {
        assert_eq!(redact("ഒടിപി ൪൮൨൯൧൩ ആണ്"), "ഒടിപി [CODE] ആണ്");
    }

    #[test]
    fn links_keep_scheme_and_host_only() {
        for (input, want) in [
            (
                "open https://kyc-update.example/verify/Zq8LmPx?id=998877&t=abc#top now",
                "open https://kyc-update.example/[PATH] now",
            ),
            (
                "go www.pay-now.example/a/b?x=1.",
                "go www.pay-now.example/[PATH].",
            ),
            ("tap bit.ly/Xk3j9Q (fast)", "tap bit.ly/[PATH] (fast)"),
            (
                "https://user:secret@host.example:8443/",
                "https://host.example/",
            ),
            ("https://host.example?token=abcdef", "https://host.example"),
            ("https://host.example/", "https://host.example/"),
            ("see upi://pay?pa=a@b&am=500", "see upi://pay"),
            ("rate 1.5/2 and Rs.5000/-", "rate 1.5/2 and Rs.5000/-"),
            (
                "https://a.example/x, https://b.example/y!",
                "https://a.example/[PATH], https://b.example/[PATH]!",
            ),
        ] {
            assert_eq!(redact(input), want, "{input}");
        }
    }

    #[test]
    fn names_and_addresses_are_not_promised() {
        // Pinned so nobody reads the module as doing more than it does: a
        // name and the words of an address pass through; only digit runs go.
        assert_eq!(
            redact("Dear Asha Menon, 14 Lake Road, Kochi 682001"),
            "Dear Asha Menon, 14 Lake Road, Kochi [CODE]"
        );
    }

    // --- property-style tests -------------------------------------------

    /// Tiny seeded generator (xorshift64*), so the tests are deterministic
    /// and need no dependency.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
        fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
            items[self.below(items.len())]
        }
        fn digits(&mut self, len: usize) -> String {
            // ASCII, Devanagari, Malayalam, fullwidth, Arabic-Indic.
            let zeros = ['0', '०', '൦', '０', '٠'];
            let zero = zeros[self.below(zeros.len())] as u32;
            (0..len)
                .map(|_| char::from_u32(zero + self.below(10) as u32).unwrap())
                .collect()
        }
        /// 1..=n digits.
        fn digits_1_to(&mut self, n: usize) -> String {
            let len = 1 + self.below(n);
            self.digits(len)
        }
        /// 0..n digits.
        fn digits_0_to(&mut self, n: usize) -> String {
            let len = self.below(n);
            self.digits(len)
        }
        fn token(&mut self, prefix: &str) -> String {
            let letters = b"abcdefghjkmnpqrstuvwxyz";
            let tail: String = (0..8)
                .map(|_| letters[self.below(letters.len())] as char)
                .collect();
            format!("{prefix}{tail}")
        }
    }

    const WORDS: &[&str] = &[
        "your",
        "account",
        "is",
        "blocked",
        "pay",
        "now",
        "OTP",
        "code",
        "call",
        "verify",
        "ओटीपी",
        "भेजें",
        "ഒടിപി",
        "അയയ്ക്കുക",
        "a/c",
        "ref",
        "Mr",
        "(",
        ")",
        "-",
        "/",
    ];
    const MARKS_BEFORE: &[&str] = &[
        "₹", "₹ ", "Rs ", "Rs.", "INR ", "$", "€", "£", "रु ", "rupees ",
    ];
    const MARKS_AFTER: &[&str] = &["/-", " rs", " rupees", " INR", " रुपये", " രൂപ"];
    const MASKS: &[&str] = &["XX", "xx", "****", "**", "••", "XXXX "];
    const SEPS: &[&str] = &[" ", " ", " ", "\n", ", ", "", "-", " - "];

    /// One random message built from words, numbers in every shape, links,
    /// e-mail and UPI ids. Returns the message and the secret tokens that were
    /// placed in link paths and queries.
    fn message(rng: &mut Rng) -> (String, Vec<String>) {
        let mut secrets = Vec::new();
        let mut out = String::new();
        for _ in 0..(3 + rng.below(9)) {
            let piece = match rng.below(9) {
                0 | 1 => rng.pick(WORDS).to_string(),
                2 => rng.digits_1_to(16),
                3 => format!("{}{}", rng.pick(MARKS_BEFORE), rng.digits_1_to(9)),
                4 => format!("{}{}", rng.digits_1_to(9), rng.pick(MARKS_AFTER)),
                5 => format!("{}{}", rng.pick(MASKS), rng.digits_1_to(8)),
                6 => {
                    // Grouped like a phone or card number.
                    let groups = 1 + rng.below(5);
                    let sep = rng.pick(&[" ", "-", "  ", " - "]);
                    (0..groups)
                        .map(|_| rng.digits_1_to(5))
                        .collect::<Vec<_>>()
                        .join(sep)
                }
                7 => {
                    let path = rng.token("p");
                    let query = rng.token("q");
                    let scheme = rng.pick(&["https://", "http://", "www.", "", "upi://"]);
                    let host =
                        format!("{}.example", rng.pick(&["pay", "kyc-help", "a1b2", "bank"]));
                    let url = format!(
                        "{scheme}{host}/{path}/{}?id={query}{}#{}",
                        rng.digits_0_to(12),
                        rng.digits_0_to(7),
                        rng.token("f")
                    );
                    secrets.extend([path, query]);
                    url
                }
                _ => {
                    let local = format!("{}{}", rng.token("u"), rng.digits_0_to(7));
                    let domain = rng.pick(&["okdemo", "corp.example", "bank.example"]);
                    format!("{local}@{domain}")
                }
            };
            out.push_str(&piece);
            out.push_str(rng.pick(SEPS));
        }
        (out, secrets)
    }

    fn is_marked_amount(before: &str, after: &str) -> bool {
        let before = before.to_lowercase();
        let before = before.strip_suffix([' ', '\t']).unwrap_or(&before);
        let after = after.to_lowercase();
        let after = after.strip_prefix([' ', '\t']).unwrap_or(&after);
        [
            "₹", "$", "€", "£", "rs", "rs.", "inr", "रु", "रु.", "rupee", "rupees",
        ]
        .iter()
        .any(|m| before.ends_with(m))
            || ["/-", "rs", "rupee", "inr", "रुपये", "रुपए", "രൂപ"]
                .iter()
                .any(|m| after.starts_with(m))
    }

    #[test]
    fn no_digit_run_of_four_survives_except_a_currency_amount() {
        let mut rng = Rng(0x00C0_FFEE_1234_5678);
        for _ in 0..10_000 {
            let (input, _) = message(&mut rng);
            let out = redact(&input);
            let chars: Vec<char> = out.chars().collect();
            let mut i = 0;
            while i < chars.len() {
                if !chars[i].is_numeric() {
                    i += 1;
                    continue;
                }
                let start = i;
                while i < chars.len() && chars[i].is_numeric() {
                    i += 1;
                }
                if i - start >= 4 {
                    let before: String = chars[..start].iter().collect();
                    let after: String = chars[i..].iter().collect();
                    assert!(
                        is_marked_amount(&before, &after),
                        "bare digit run survived.\n in:  {input:?}\n out: {out:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn link_paths_and_queries_never_survive() {
        let mut rng = Rng(0xBAD5_EED5_0000_0001);
        for _ in 0..10_000 {
            let (input, secrets) = message(&mut rng);
            let out = redact(&input);
            for s in secrets {
                assert!(
                    !out.contains(&s),
                    "link secret {s} in {out:?} (from {input:?})"
                );
            }
            assert!(!out.contains("?id="), "query survived in {out:?}");
        }
    }

    #[test]
    fn redaction_is_idempotent_on_random_messages() {
        let mut rng = Rng(0x1D3A_9071_77AA_0042);
        for _ in 0..10_000 {
            let (input, _) = message(&mut rng);
            let once = redact(&input);
            assert_eq!(redact(&once), once, "not idempotent for {input:?}");
        }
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
        let m = "OTP 482913, a/c XX4521, call 01234 567890, pay ₹500 to a@b \
                 via https://x.example/p/9f8e?u=7 or bit.ly/Ab3";
        assert_eq!(redact(&redact(m)), redact(m));
    }
}

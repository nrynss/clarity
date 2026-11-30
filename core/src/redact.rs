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
//! 2. E-mail addresses and UPI ids, and masked account numbers (`XX4521`).
//! 3. Numeric sequences: four or more digits in any script, whether joined
//!    directly or by spaces, dashes, dots, commas, slashes, brackets or
//!    invisible characters, become `[CODE]`; nine or more become `[NUMBER]`.
//!    This covers single digits (`4 8 2 9 1 3`), grouped codes (`482 913`),
//!    dotted codes (`4.8.2.9.1.3`) and bracketed phone numbers
//!    (`(012) 345 678`). A sequence **marked as a currency amount** (`₹`,
//!    `Rs`, `INR`, `$`, `€`, `£`, `rupees` before it, or `/-`, `rs`, `rupees`
//!    after it) stays: the amount is the scam's shape, not the victim's
//!    identity. A trailing word such as `Rs` does not mark the number before
//!    it when that word introduces the next amount (`482913 Rs.4999`).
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
    number: Regex,
    currency_before: Regex,
    currency_after: Regex,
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
        // A maximal numeric sequence. Separators may include brackets and
        // invisible characters, but a letter always ends the sequence. The
        // named brackets let the replacement keep an unmatched sentence ')'.
        number: Regex::new(
            r"\+?(?P<open>[\(\[\{])?\p{N}(?:[\s.,/()\[\]{}\-\x{200B}-\x{200F}\x{202A}-\x{202E}\x{2060}-\x{2064}\x{2066}-\x{2069}\x{FEFF}\x{00AD}]*\p{N})*(?P<close>[\)\]\}])?",
        )
        .unwrap(),
        // Anchored at the end of the text before a number / start of the text
        // after it, so matching never accepts a marker inside a word.
        currency_before: Regex::new(
            r"(?i)(?:₹[ \t]?|\$[ \t]?|€[ \t]?|£[ \t]?|\brs\.?[ \t]?|\binr[ \t]?|रु\.?[ \t]?|\brupees?[ \t]?)\z",
        )
        .unwrap(),
        currency_after: Regex::new(
            r"(?i)\A[ \t]?(?:/-|\brs\b|\brupees?\b|\binr\b|रुपये|रुपए|രൂപ)",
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

/// Whether a marker before this sequence really introduces it. In
/// `194 rs(065,259,3079)`, `rs` belongs to `194`; it does not introduce the
/// bracketed number glued immediately after it.
fn prefix_marks_amount(p: &Patterns, before: &str, raw: &str) -> bool {
    let Some(marker) = p.currency_before.find(before) else {
        return false;
    };
    let prior = before[..marker.start()].trim_end_matches([' ', '\t']);
    if prior.chars().next_back().is_some_and(char::is_numeric)
        && (!is_amount_grouping(raw) || matches!(raw.chars().next(), Some('(' | '[' | '{')))
    {
        return false;
    }
    true
}

/// Whether a marker after this sequence really belongs to it. A marker that
/// introduces another amount does not: `482913 Rs.4999` marks only `4999`.
fn suffix_marks_amount(p: &Patterns, after: &str) -> bool {
    let Some(marker) = p.currency_after.find(after) else {
        return false;
    };
    let word = marker.as_str().trim_start_matches([' ', '\t']);
    if word.eq_ignore_ascii_case("rs")
        || word.eq_ignore_ascii_case("rupee")
        || word.eq_ignore_ascii_case("rupees")
        || word.eq_ignore_ascii_case("inr")
    {
        let rest = after[marker.end()..].trim_start_matches([' ', '\t']);
        let rest = rest.strip_prefix('.').unwrap_or(rest);
        let rest = rest.trim_start_matches([' ', '\t']);
        if rest.chars().next().is_some_and(char::is_numeric) {
            return false;
        }
    }
    true
}

fn is_number_separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(c, '-' | '.' | ',' | '/' | '(' | ')' | '[' | ']' | '{' | '}')
        || matches!(
            c,
            '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
                | '\u{00AD}'
        )
}

/// Whether a multi-group sequence has the shape of one amount. Commas are
/// strong amount grouping; a single decimal point is too. Spaces, dashes and
/// other separators can also join independent codes, so a currency marker
/// scopes over only the adjacent group in those cases.
fn is_amount_grouping(raw: &str) -> bool {
    let mut groups = Vec::new();
    let mut separators = Vec::new();
    let mut group_start = None;
    let mut separator_start = 0;
    for (index, c) in raw.char_indices() {
        if c.is_numeric() {
            if group_start.is_none() {
                if !groups.is_empty() {
                    separators.push(&raw[separator_start..index]);
                }
                group_start = Some(index);
            }
        } else if let Some(start) = group_start.take() {
            groups.push(&raw[start..index]);
            separator_start = index;
        }
    }
    if let Some(start) = group_start {
        groups.push(&raw[start..]);
    }
    if groups.len() <= 1 {
        return true;
    }
    if separators.len() == 1 && separators[0] == "." {
        return (1..=2).contains(&groups[1].chars().count());
    }
    if !separators.iter().all(|separator| *separator == ",") {
        return false;
    }
    let western = groups[0].chars().count() <= 3
        && groups[1..].iter().all(|group| group.chars().count() == 3);
    let indian = groups.len() >= 3
        && (1..=2).contains(&groups[0].chars().count())
        && groups[1].chars().count() == 2
        && groups[2..].iter().all(|group| group.chars().count() == 3);
    western || indian
}

fn first_numeric_run(raw: &str) -> Option<(usize, usize)> {
    let start = raw.char_indices().find(|(_, c)| c.is_numeric())?.0;
    let len: usize = raw[start..]
        .chars()
        .take_while(|c| c.is_numeric())
        .map(char::len_utf8)
        .sum();
    Some((start, start + len))
}

fn last_numeric_run(raw: &str) -> Option<(usize, usize)> {
    let (mut start, last) = raw.char_indices().rev().find(|(_, c)| c.is_numeric())?;
    let end = start + last.len_utf8();
    while let Some(previous) = raw[..start].chars().next_back() {
        if !previous.is_numeric() {
            break;
        }
        start -= previous.len_utf8();
    }
    Some((start, end))
}

/// Preserve the final group of an ambiguously joined suffix-marked amount and
/// redact the code or phone number before it: `482913 4999 Rs` becomes
/// `[CODE] 4999 Rs`.
fn redact_before_suffix_amount(raw: &str) -> String {
    let Some((last_start, _)) = last_numeric_run(raw) else {
        return raw.to_string();
    };
    let prefix = &raw[..last_start];
    let digits = prefix.chars().filter(|c| c.is_numeric()).count();
    if digits < 4 {
        return raw.to_string();
    }
    let separator_start = prefix.trim_end_matches(is_number_separator).len();
    let separator = &prefix[separator_start..];
    format!(
        "{}{separator}{}",
        if digits >= 9 { "[NUMBER]" } else { "[CODE]" },
        &raw[last_start..]
    )
}

/// The prefix-marked counterpart: `Rs 4999 482913` keeps `Rs 4999` and
/// redacts the code joined after it. When both ends carry markers, the first
/// and last groups are the two amounts and the middle is redacted.
fn redact_after_prefix_amount(raw: &str, preserve_suffix_amount: bool) -> String {
    let Some((first_start, first_end)) = first_numeric_run(raw) else {
        return raw.to_string();
    };
    let leading = &raw[..first_start];
    let first = &raw[first_start..first_end];
    let tail = &raw[first_end..];
    let trimmed = tail.trim_start_matches(is_number_separator);
    let separator = &tail[..tail.len() - trimmed.len()];
    let digits = trimmed.chars().filter(|c| c.is_numeric()).count();
    if digits == 0 || (digits < 4 && !preserve_suffix_amount) {
        return raw.to_string();
    }
    if preserve_suffix_amount {
        return format!(
            "{leading}{first}{separator}{}",
            redact_before_suffix_amount(trimmed)
        );
    }
    let close = if leading.chars().any(|c| matches!(c, '(' | '[' | '{'))
        && trimmed.ends_with([')', ']', '}'])
    {
        trimmed.chars().next_back()
    } else {
        None
    };
    let mut out = format!(
        "{leading}{first}{separator}{}",
        if digits >= 9 { "[NUMBER]" } else { "[CODE]" }
    );
    if let Some(close) = close {
        out.push(close);
    }
    out
}

/// Replace every unmarked numeric sequence, preserving punctuation and any
/// genuinely marked amount. Counting the whole sequence is what makes grouped
/// codes and dates follow the same fail-safe trade-off as a bare digit run.
fn redact_numbers(text: &str) -> String {
    let p = patterns();
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    for c in p.number.captures_iter(text) {
        let m = c.get(0).expect("the whole match is always present");
        let raw = m.as_str();
        let digits = raw.chars().filter(|c| c.is_numeric()).count();
        let before = &text[..m.start()];
        let after = &text[m.end()..];
        let before_marked = prefix_marks_amount(p, before, raw);
        let after_marked = suffix_marks_amount(p, after);
        let amount_grouping = is_amount_grouping(raw);
        out.push_str(&text[copied_to..m.start()]);
        if digits < 4 || (before_marked && amount_grouping) || (after_marked && amount_grouping) {
            out.push_str(raw);
        } else if before_marked {
            out.push_str(&redact_after_prefix_amount(raw, after_marked));
        } else if after_marked {
            out.push_str(&redact_before_suffix_amount(raw));
        } else {
            out.push_str(if digits >= 9 { "[NUMBER]" } else { "[CODE]" });
            // `482913)` is a code followed by sentence punctuation, not a
            // bracketed code. Keep a closing bracket when no opening one was
            // part of the match.
            if c.name("open").is_none()
                && let Some(close) = c.name("close")
            {
                out.push_str(close.as_str());
            }
        }
        copied_to = m.end();
    }
    out.push_str(&text[copied_to..]);
    out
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
    redact_numbers(&s)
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

    fn assert_redacts_to(input: &str, want: &str) {
        let once = redact(input);
        assert_eq!(once, want, "redaction of {input:?}");
        assert_eq!(
            redact(&once),
            once,
            "redaction is not idempotent for {input:?}"
        );
    }

    #[test]
    fn grouped_dotted_and_bracketed_codes_do_not_survive() {
        for (input, want) in [
            ("Your chat app code: 123-456", "Your chat app code: [CODE]"),
            (
                "Use 482 913 to verify your account",
                "Use [CODE] to verify your account",
            ),
            ("OTP 4.8.2.9.1.3", "OTP [CODE]"),
            ("call (012) 345 678 now", "call [NUMBER] now"),
            ("call 012.345.6789 now", "call [NUMBER] now"),
            ("OTP [482] [913] ok", "OTP [CODE] ok"),
            ("ref 48,2913 now", "ref [CODE] now"),
            ("ref 48/2913 now", "ref [CODE] now"),
            ("ref 48  2913 now", "ref [CODE] now"),
            // A date is lost rather than risking a code, the documented trade-off.
            ("date 12-11-2026", "date [CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn invisible_splits_cannot_hide_a_code() {
        for invisible in [
            '\u{200B}', '\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}', '\u{2060}', '\u{FEFF}',
            '\u{00AD}',
        ] {
            let input = format!("OTP 48{invisible}2913");
            assert_redacts_to(&input, "OTP [CODE]");
        }
    }

    #[test]
    fn a_trailing_currency_word_cannot_claim_the_preceding_otp() {
        for (input, want) in [
            (
                "OTP is 482913 Rs.4999 will be debited",
                "OTP is [CODE] Rs.4999 will be debited",
            ),
            (
                "OTP is 482913 Rs 4999 will be debited",
                "OTP is [CODE] Rs 4999 will be debited",
            ),
            (
                "OTP is 482913 Rs4999 will be debited",
                "OTP is [CODE] Rs4999 will be debited",
            ),
            (
                "OTP is 482913 INR 4999 will be debited",
                "OTP is [CODE] INR 4999 will be debited",
            ),
            (
                "OTP is 482913 rupees 4999 will be debited",
                "OTP is [CODE] rupees 4999 will be debited",
            ),
            (
                "OTP is 482913 4999 Rs will be debited",
                "OTP is [CODE] 4999 Rs will be debited",
            ),
            ("code 194 rs (065,259,3079)", "code 194 rs [NUMBER]"),
            ("pay Rs 4999 482913", "pay Rs 4999 [CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn genuinely_marked_amounts_remain_in_every_grouping() {
        for input in [
            "pay Rs 1,499 now",
            "pay ₹1,50,000 now",
            "pay 1,499 rupees now",
            "pay 4999 Rs now",
            "pay 4999 Rs. now",
            "pay 4999/- now",
        ] {
            assert_redacts_to(input, input);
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
    const SEPS: &[&str] = &[" ", " ", " ", "\n", ", ", ".", ",", "", "-", " - "];
    const CODE_SEPS: &[&str] = &[" ", "-", ".", ",", "/", "\u{200B}"];

    /// One random message built from words, numbers in every shape, links,
    /// e-mail and UPI ids. Returns the message and the secret tokens that were
    /// placed in link paths and queries.
    fn message(rng: &mut Rng) -> (String, Vec<String>) {
        let mut secrets = Vec::new();
        let mut out = String::new();
        for _ in 0..(3 + rng.below(9)) {
            let piece = match rng.below(10) {
                0 | 1 => rng.pick(WORDS).to_string(),
                2 => rng.digits_1_to(16),
                3 => format!("{}{}", rng.pick(MARKS_BEFORE), rng.digits_1_to(9)),
                4 => format!("{}{}", rng.digits_1_to(9), rng.pick(MARKS_AFTER)),
                5 => format!("{}{}", rng.pick(MASKS), rng.digits_1_to(8)),
                6 => {
                    // Grouped like a phone or card number.
                    let groups = 1 + rng.below(5);
                    let sep = rng.pick(&[" ", "-", ".", ",", "  ", " - "]);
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
                8 => {
                    let local = format!("{}{}", rng.token("u"), rng.digits_0_to(7));
                    let domain = rng.pick(&["okdemo", "corp.example", "bank.example"]);
                    format!("{local}@{domain}")
                }
                _ => {
                    // Standard 3-3 and 3-3-4 code layouts, including a
                    // zero-width separator and an occasionally bracketed form.
                    let lengths: &[usize] = if rng.below(2) == 0 {
                        &[3, 3]
                    } else {
                        &[3, 3, 4]
                    };
                    let sep = rng.pick(CODE_SEPS);
                    let grouped = lengths
                        .iter()
                        .map(|&len| rng.digits(len))
                        .collect::<Vec<_>>()
                        .join(sep);
                    if rng.below(3) == 0 {
                        format!("({grouped})")
                    } else {
                        grouped
                    }
                }
            };
            out.push_str(&piece);
            out.push_str(rng.pick(SEPS));
        }
        (out, secrets)
    }

    fn is_marked_amount(before: &str, after: &str) -> bool {
        let before = before
            .trim_end_matches([' ', '\t', '(', '[', '{'])
            .to_lowercase();
        let before_marked = [
            "₹", "$", "€", "£", "rs", "rs.", "inr", "रु", "रु.", "rupee", "rupees",
        ]
        .iter()
        .any(|marker| {
            if !before.ends_with(marker) {
                return false;
            }
            let start = before.len() - marker.len();
            !marker.starts_with(|c: char| c.is_ascii_alphabetic())
                || before[..start]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_alphanumeric() && c != '_')
        });

        let after = after
            .trim_start_matches([' ', '\t', ')', ']', '}'])
            .to_lowercase();
        let after_marked = ["/-", "rs", "rupee", "rupees", "inr", "रुपये", "रुपए", "രൂപ"]
            .iter()
            .any(|marker| {
                if !after.starts_with(marker) {
                    return false;
                }
                let rest = &after[marker.len()..];
                if marker.starts_with(|c: char| c.is_ascii_alphabetic())
                    && rest
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_')
                {
                    return false;
                }
                if matches!(*marker, "rs" | "rupee" | "rupees" | "inr") {
                    let rest = rest.trim_start_matches([' ', '\t']);
                    let rest = rest.strip_prefix('.').unwrap_or(rest);
                    let rest = rest.trim_start_matches([' ', '\t']);
                    if rest.chars().next().is_some_and(char::is_numeric) {
                        // `482913 Rs.4999`: Rs marks the amount after the OTP,
                        // not the number before it.
                        return false;
                    }
                }
                true
            });
        before_marked || after_marked
    }

    fn is_number_separator(c: char) -> bool {
        c.is_whitespace()
            || matches!(c, '-' | '.' | ',' | '/' | '(' | ')' | '[' | ']' | '{' | '}')
            || matches!(
                c,
                '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{2064}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{FEFF}'
                    | '\u{00AD}'
            )
    }

    fn assert_no_unmarked_digit_sequences(input: &str, out: &str, minimum: usize) {
        let chars: Vec<char> = out.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if !chars[i].is_numeric() {
                i += 1;
                continue;
            }
            let start = i;
            let mut digits = 1;
            i += 1;
            loop {
                if i < chars.len() && chars[i].is_numeric() {
                    digits += 1;
                    i += 1;
                    continue;
                }
                let separator_start = i;
                while i < chars.len() && is_number_separator(chars[i]) {
                    i += 1;
                }
                if i > separator_start && i < chars.len() && chars[i].is_numeric() {
                    digits += 1;
                    i += 1;
                } else {
                    i = separator_start;
                    break;
                }
            }
            if digits >= minimum {
                let before: String = chars[..start].iter().collect();
                let after: String = chars[i..].iter().collect();
                assert!(
                    is_marked_amount(&before, &after),
                    "unmarked digit sequence survived.\n in:  {input:?}\n out: {out:?}"
                );
            }
        }
    }

    #[test]
    fn no_grouped_six_digit_sequence_survives_except_a_currency_amount() {
        let mut rng = Rng(0x6A1B_2C3D_4E5F_6071);
        for _ in 0..10_000 {
            let (input, _) = message(&mut rng);
            let out = redact(&input);
            assert_no_unmarked_digit_sequences(&input, &out, 6);
        }
    }

    #[test]
    fn no_digit_run_of_four_survives_except_a_currency_amount() {
        let mut rng = Rng(0x00C0_FFEE_1234_5678);
        for _ in 0..10_000 {
            let (input, _) = message(&mut rng);
            let out = redact(&input);
            assert_no_unmarked_digit_sequences(&input, &out, 4);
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

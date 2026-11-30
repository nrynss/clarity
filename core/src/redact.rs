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
//!    directly or by spaces, dashes, dots, commas, slashes, underscores,
//!    colons, equals signs, brackets or Unicode format characters, become
//!    `[CODE]`; nine or more become `[NUMBER]`.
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

/// One definition of what may join digits. `\p{Cf}` covers every Unicode
/// format character, so runtime matching and the property scanner cannot drift
/// through another hand-maintained invisible-character list.
const NUMBER_SEPARATORS: &str = r"\p{Cf}\s.,/()\x28\x29\x5B\x5D\x7B\x7D\-:_=";

struct Patterns {
    url: Regex,
    port: Regex,
    email_or_upi: Regex,
    masked_account: Regex,
    number: Regex,
    separator_prefix: Regex,
    separator_suffix: Regex,
    separator_char: Regex,
    currency_gap: Regex,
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
        // A maximal numeric sequence. A letter always ends it; the shared
        // separator class supplies punctuation, whitespace and every Cf.
        number: Regex::new(&format!(
            r"\+?[\x28\x5B\x7B]?\p{{N}}(?:[{NUMBER_SEPARATORS}]*\p{{N}})*[\x29\x5D\x7D]?"
        ))
        .unwrap(),
        separator_prefix: Regex::new(&format!(r"\A[{NUMBER_SEPARATORS}]+")).unwrap(),
        separator_suffix: Regex::new(&format!(r"[{NUMBER_SEPARATORS}]+\z")).unwrap(),
        separator_char: Regex::new(&format!(r"\A[{NUMBER_SEPARATORS}]\z")).unwrap(),
        currency_gap: Regex::new(r"\A[\s\p{Cf}]*\z").unwrap(),
        // Anchored at the end of the text before a number / start of the text
        // after it, so matching never accepts a marker inside a word. A
        // prefix marker may be followed by whitespace, Cf or a dash.
        currency_before: Regex::new(
            r"(?:₹|\$|€|£|(?i:\brs\.?|\binr\.?|\brupees?)|रुपये|रुपए|രൂപ|रु\.?)[\s\p{Cf}\-]*\z",
        )
        .unwrap(),
        currency_after: Regex::new(
            r"\A[\s\p{Cf}]*(?:/-|(?i:\brs\b|\brupees?\b|\binr\b)|रुपये|रुपए|രൂപ)",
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

fn is_separator(p: &Patterns, c: char) -> bool {
    let mut encoded = [0; 4];
    p.separator_char.is_match(c.encode_utf8(&mut encoded))
}

fn separator_suffix_start(p: &Patterns, text: &str) -> usize {
    p.separator_suffix
        .find(text)
        .map_or(text.len(), |m| m.start())
}

/// Whether a marker before this sequence really introduces it. A marker that
/// follows another number belongs to that number unless it has an explicit
/// gap before a bracketed amount (`482913 Rs (4999)`).
fn prefix_marks_amount(p: &Patterns, before: &str, sequence: &NumericSequence<'_>) -> bool {
    let Some(marker) = p.currency_before.find(before) else {
        return false;
    };
    let prior = &before[..marker.start()];
    let prior = &prior[..separator_suffix_start(p, prior)];
    let follows_number = prior.chars().next_back().is_some_and(char::is_numeric);
    let bracketed = matches!(sequence.raw.chars().next(), Some('(' | '[' | '{'));
    let marker_has_gap = marker
        .as_str()
        .chars()
        .next_back()
        .is_some_and(|c| is_separator(p, c));
    !follows_number || (sequence.amount_grouping() && (!bracketed || marker_has_gap))
}

/// Whether a marker after this sequence really belongs to it. A word marker
/// that introduces another amount does not: `482913 Rs.4999` marks only
/// `4999`. `/-` is suffix-only and always belongs to the number before it.
fn suffix_marks_amount(p: &Patterns, after: &str) -> bool {
    let Some(marker) = p.currency_after.find(after) else {
        return false;
    };
    if marker.as_str().contains("/-") {
        return true;
    }
    let rest = &after[marker.end()..];
    let skipped = p.separator_prefix.find(rest).map_or(0, |m| m.end());
    !rest[skipped..].chars().next().is_some_and(char::is_numeric)
}

struct NumericSequence<'a> {
    raw: &'a str,
    leading: &'a str,
    groups: Vec<&'a str>,
    separators: Vec<&'a str>,
    trailing: &'a str,
}

impl<'a> NumericSequence<'a> {
    fn parse(raw: &'a str) -> Option<Self> {
        let start = raw.char_indices().find(|(_, c)| c.is_numeric())?.0;
        let first_len: usize = raw[start..]
            .chars()
            .take_while(|c| c.is_numeric())
            .map(char::len_utf8)
            .sum();
        let first_end = start + first_len;
        let mut groups = vec![&raw[start..first_end]];
        let mut separators = Vec::new();
        let mut group_start = None;
        let mut separator_start = first_end;
        for (relative, c) in raw[first_end..].char_indices() {
            let index = first_end + relative;
            if c.is_numeric() {
                if group_start.is_none() {
                    separators.push(&raw[separator_start..index]);
                    group_start = Some(index);
                }
            } else if let Some(start) = group_start.take() {
                groups.push(&raw[start..index]);
                separator_start = index;
            }
        }
        let trailing = if let Some(start) = group_start {
            groups.push(&raw[start..]);
            ""
        } else {
            &raw[separator_start..]
        };
        Some(Self {
            raw,
            leading: &raw[..start],
            groups,
            separators,
            trailing,
        })
    }

    fn digits(&self) -> usize {
        self.groups
            .iter()
            .map(|group| group.chars().filter(|c| c.is_numeric()).count())
            .sum()
    }

    /// Only comma grouping and a single decimal point are plausible amount
    /// grouping. Spaces, dashes and code punctuation can join independent
    /// secrets, so a marker scopes over only the adjacent group there.
    fn amount_grouping(&self) -> bool {
        if self.groups.len() <= 1 {
            return true;
        }
        if self.separators.len() == 1 && self.separators[0] == "." {
            return (1..=2).contains(&self.groups[1].chars().count());
        }
        if !self.separators.iter().all(|separator| *separator == ",") {
            return false;
        }
        let western = self.groups[0].chars().count() <= 3
            && self.groups[1..]
                .iter()
                .all(|group| group.chars().count() == 3);
        let indian = self.groups.len() >= 3
            && (1..=2).contains(&self.groups[0].chars().count())
            && self.groups[1].chars().count() == 2
            && self.groups[2..]
                .iter()
                .all(|group| group.chars().count() == 3);
        western || indian
    }

    fn placeholder(digits: usize) -> &'static str {
        if digits >= 9 { "[NUMBER]" } else { "[CODE]" }
    }

    /// Closing brackets that were not part of a balanced bracketed number are
    /// sentence punctuation and survive replacement (`012) 345 678`).
    fn unmatched_closers(&self) -> String {
        let mut open = Vec::new();
        let mut unmatched = String::new();
        for c in self.raw.chars() {
            match c {
                '(' => open.push(')'),
                '[' => open.push(']'),
                '{' => open.push('}'),
                ')' | ']' | '}' if open.pop().as_ref() != Some(&c) => {
                    unmatched.push(c);
                }
                ')' | ']' | '}' => {}
                _ => {}
            }
        }
        unmatched
    }
}

fn render_unmarked(sequence: &NumericSequence<'_>, preserve_leading: bool) -> String {
    if preserve_leading {
        return format!(
            "{}{}{}",
            sequence.leading,
            NumericSequence::placeholder(sequence.digits()),
            sequence.trailing
        );
    }
    format!(
        "{}{}",
        NumericSequence::placeholder(sequence.digits()),
        sequence.unmatched_closers()
    )
}

fn render_first_and_last(sequence: &NumericSequence<'_>) -> String {
    let last = sequence.groups.len() - 1;
    let mut out = format!("{}{}", sequence.leading, sequence.groups[0]);
    if last == 1 {
        out.push_str(sequence.separators[0]);
        if sequence.groups[0]
            .chars()
            .filter(|c| c.is_numeric())
            .count()
            >= 4
            && sequence.groups[1]
                .chars()
                .filter(|c| c.is_numeric())
                .count()
                >= 4
        {
            out.push_str(sequence.groups[1]);
        } else {
            out.push_str(NumericSequence::placeholder(
                sequence.groups[1]
                    .chars()
                    .filter(|c| c.is_numeric())
                    .count(),
            ));
        }
    } else {
        let middle: usize = sequence.groups[1..last]
            .iter()
            .map(|group| group.chars().filter(|c| c.is_numeric()).count())
            .sum();
        out.push_str(sequence.separators[0]);
        out.push_str(NumericSequence::placeholder(middle));
        out.push_str(sequence.separators[last - 1]);
        out.push_str(sequence.groups[last]);
    }
    out.push_str(sequence.trailing);
    out
}

/// Keep the amount next to a prefix marker and redact every later group, even
/// when a group itself has fewer than four digits (`Rs 482 913`).
fn render_prefix_amount(sequence: &NumericSequence<'_>, preserve_suffix: bool) -> String {
    if preserve_suffix {
        return render_first_and_last(sequence);
    }
    let tail: usize = sequence.groups[1..]
        .iter()
        .map(|group| group.chars().filter(|c| c.is_numeric()).count())
        .sum();
    format!(
        "{}{}{}{}{}",
        sequence.leading,
        sequence.groups[0],
        sequence.separators[0],
        NumericSequence::placeholder(tail),
        sequence.trailing
    )
}

/// Keep the amount next to a suffix marker and redact every earlier group,
/// including short fragments (`482 913 Rs`).
fn render_suffix_amount(sequence: &NumericSequence<'_>, preserve_prefix: bool) -> String {
    if preserve_prefix {
        return render_first_and_last(sequence);
    }
    let last = sequence.groups.len() - 1;
    let prefix: usize = sequence.groups[..last]
        .iter()
        .map(|group| group.chars().filter(|c| c.is_numeric()).count())
        .sum();
    format!(
        "{}{}{}{}{}",
        sequence.leading,
        NumericSequence::placeholder(prefix),
        sequence.separators[last - 1],
        sequence.groups[last],
        sequence.trailing
    )
}

fn slash_dash_marker(p: &Patterns, raw: &str) -> Option<usize> {
    raw.match_indices("/-").find_map(|(index, _)| {
        let left = NumericSequence::parse(&raw[..index])?;
        p.currency_gap.is_match(left.trailing).then_some(index)
    })
}

/// `/-` is a suffix-only amount marker. If the regex swallowed a following
/// number into the same candidate, split there so `4999/- 482913` keeps the
/// amount and redacts the code. A detached `, /-` is not this marker.
fn redact_slash_dash(sequence: &NumericSequence<'_>, marker: usize, after_marked: bool) -> String {
    let left = NumericSequence::parse(&sequence.raw[..marker]).expect("amount precedes /-");
    let right_raw = &sequence.raw[marker + 2..];
    let left = if left.amount_grouping() {
        left.raw.to_string()
    } else {
        render_suffix_amount(&left, false)
    };
    let mut out = format!("{left}/-");
    if let Some(right) = NumericSequence::parse(right_raw) {
        if right.digits() < 4 || (after_marked && right.amount_grouping()) {
            out.push_str(right.raw);
        } else if after_marked {
            out.push_str(&render_suffix_amount(&right, false));
        } else {
            out.push_str(&render_unmarked(&right, true));
        }
    } else {
        out.push_str(right_raw);
    }
    out
}

/// Replace every unmarked numeric sequence, preserving punctuation and any
/// genuinely marked amount. Grouped secrets follow the same fail-safe
/// trade-off as a bare digit run.
fn redact_numbers(text: &str) -> String {
    let p = patterns();
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    for m in p.number.find_iter(text) {
        let raw = m.as_str();
        let sequence = NumericSequence::parse(raw).expect("number regex matches digits");
        let before = &text[..m.start()];
        let after = &text[m.end()..];
        let before_marked = prefix_marks_amount(p, before, &sequence);
        let after_marked = suffix_marks_amount(p, after);
        out.push_str(&text[copied_to..m.start()]);
        if sequence.digits() < 4 {
            out.push_str(raw);
        } else if let Some(marker) = slash_dash_marker(p, raw) {
            out.push_str(&redact_slash_dash(&sequence, marker, after_marked));
        } else if sequence.amount_grouping() && (before_marked || after_marked) {
            out.push_str(raw);
        } else if before_marked {
            out.push_str(&render_prefix_amount(&sequence, after_marked));
        } else if after_marked {
            out.push_str(&render_suffix_amount(&sequence, false));
        } else {
            out.push_str(&render_unmarked(&sequence, false));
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
            '\u{00AD}', '\u{180E}', '\u{061C}', '\u{206A}',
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
    fn reviewed_currency_markers_scope_to_the_following_amount() {
        for (input, want) in [
            ("OTP 482913 Rs (4999)", "OTP [CODE] Rs (4999)"),
            ("OTP 482913 Rs\n4999", "OTP [CODE] Rs\n4999"),
            ("OTP 482913 Rs-4999", "OTP [CODE] Rs-4999"),
            ("OTP 482913 Rs\u{00A0}4999", "OTP [CODE] Rs\u{00A0}4999"),
            ("OTP 482913 Rs\u{200B}4999", "OTP [CODE] Rs\u{200B}4999"),
            ("ओटीपी 482913 रुपये 4999", "ओटीपी [CODE] रुपये 4999"),
            ("ഒടിപി 482913 രൂപ 4999", "ഒടിപി [CODE] രൂപ 4999"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn ambiguous_marked_groups_are_partially_redacted() {
        for (input, want) in [
            ("OTP 482 913 Rs", "OTP [CODE] 913 Rs"),
            ("OTP 482-913 Rs", "OTP [CODE]-913 Rs"),
            ("OTP 482.913 Rs", "OTP [CODE].913 Rs"),
            ("OTP 48 2913 Rs", "OTP [CODE] 2913 Rs"),
            ("Rs 482 913", "Rs 482 [CODE]"),
            ("Rs 482-913", "Rs 482-[CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn every_unicode_format_character_can_split_a_code() {
        let format_char = Regex::new(r"\A\p{Cf}\z").unwrap();
        let mut covered = 0;
        let mut encoded = [0; 4];
        for value in 0..=0x10_FFFF {
            let Some(c) = char::from_u32(value) else {
                continue;
            };
            if format_char.is_match(c.encode_utf8(&mut encoded)) {
                covered += 1;
                let input = format!("OTP 482{c}913");
                assert_redacts_to(&input, "OTP [CODE]");
            }
        }
        assert!(
            covered > 100,
            "expected the full Cf category, got {covered}"
        );
    }

    #[test]
    fn a_suffix_amount_marker_keeps_the_amount_and_redacts_the_next_code() {
        assert_redacts_to("pay 4999/- 482913", "pay 4999/- [CODE]");
        assert_redacts_to(
            "pay 573000012401307, /-4999/- 582491",
            "pay [NUMBER], /-4999/- [CODE]",
        );
        for gap in ["", " ", "\n", "\u{00A0}", "\u{200B}", "-", "("] {
            let input = format!("pay 4999/-{gap}482913");
            let out = redact(&input);
            assert!(
                out.contains("4999/-"),
                "amount lost for gap {gap:?}: {out:?}"
            );
            assert!(
                !out.contains("482913"),
                "code survived for gap {gap:?}: {out:?}"
            );
            assert_eq!(redact(&out), out, "not idempotent for gap {gap:?}");
        }
    }

    #[test]
    fn partial_paths_preserve_brackets_and_extra_code_separators() {
        for (input, want) in [
            ("pay Rs 4999 (482913)", "pay Rs 4999 ([CODE])"),
            ("call 012) 345 678 now", "call [NUMBER]) now"),
            ("OTP 482_913", "OTP [CODE]"),
            ("OTP 482:913", "OTP [CODE]"),
            ("OTP 482=913", "OTP [CODE]"),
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
            "pay 4999.50 Rs",
            "pay Rs 482913",
            "pay Rs-4999",
            "pay Rs\n4999",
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
    const SEPS: &[&str] = &[
        " ", " ", " ", "\n", ", ", ".", ",", "", "-", " - ", "\u{00A0}", "\u{200B}",
    ];
    const CODE_SEPS: &[&str] = &[
        " ", "-", ".", ",", "/", "_", ":", "=", "\u{200B}", "\u{180E}", "\u{061C}", "\u{206A}",
    ];

    /// One random message built from words, numbers in every shape, links,
    /// e-mail and UPI ids. Returns the message and the secret tokens that were
    /// placed in link paths and queries.
    fn message(rng: &mut Rng) -> (String, Vec<String>) {
        let mut secrets = Vec::new();
        let mut out = String::new();
        for _ in 0..(3 + rng.below(9)) {
            let piece = match rng.below(12) {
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
                9 => format!("4999/- {}", rng.digits(6)),
                10 => {
                    let grouped =
                        format!("{}{}{}", rng.digits(3), rng.pick(CODE_SEPS), rng.digits(3));
                    let marker = rng.pick(&["Rs", "रुपये", "രൂപ"]);
                    if rng.below(2) == 0 {
                        format!("{marker} {grouped}")
                    } else {
                        format!("{grouped} {marker}")
                    }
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

    fn test_currency_before() -> &'static Regex {
        static R: OnceLock<Regex> = OnceLock::new();
        R.get_or_init(|| {
            Regex::new(
                r"(?:₹|\$|€|£|(?i:\brs\.?|\binr\.?|\brupees?)|रुपये|रुपए|രൂപ|रु\.?)[\s\p{Cf}\-]*\z",
            )
            .unwrap()
        })
    }

    fn test_currency_after() -> &'static Regex {
        static R: OnceLock<Regex> = OnceLock::new();
        R.get_or_init(|| {
            Regex::new(r"\A[\s\p{Cf}]*(?:/-|(?i:\brs\b|\brupees?\b|\binr\b)|रुपये|रुपए|രൂപ)").unwrap()
        })
    }

    fn output_number_sequence() -> &'static Regex {
        static R: OnceLock<Regex> = OnceLock::new();
        R.get_or_init(|| {
            Regex::new(&format!(r"\p{{N}}(?:[{NUMBER_SEPARATORS}]*\p{{N}})*")).unwrap()
        })
    }

    fn single_group_is_genuine_amount(before: &str, raw: &str, after: &str) -> bool {
        let Some(sequence) = NumericSequence::parse(raw) else {
            return false;
        };
        if !sequence.amount_grouping() {
            return false;
        }
        let p = patterns();
        let original_before = before;
        let before = before.trim_end_matches(['(', '[', '{']);
        let bracketed = original_before.len() != before.len();
        let prefix = test_currency_before().find(before).is_some_and(|marker| {
            let prior = &before[..marker.start()];
            let prior = &prior[..separator_suffix_start(p, prior)];
            let follows_number = prior.chars().next_back().is_some_and(char::is_numeric);
            let marker_has_gap = marker
                .as_str()
                .chars()
                .next_back()
                .is_some_and(|c| is_separator(p, c));
            !follows_number || (!bracketed || marker_has_gap)
        });
        let after = after.trim_start_matches([' ', '\t', ')', ']', '}']);
        let suffix = test_currency_after().find(after).is_some_and(|marker| {
            if marker.as_str().contains("/-") {
                return true;
            }
            let rest = &after[marker.end()..];
            let skipped = p.separator_prefix.find(rest).map_or(0, |m| m.end());
            !rest[skipped..].chars().next().is_some_and(char::is_numeric)
        });
        prefix || suffix
    }

    /// A plausible amount grouping needs one marker over the whole sequence.
    /// A non-amount grouping survives only if every group is independently
    /// marked; `482 913 Rs` fails because `482` has no marker, while two real
    /// amounts such as `₹526969 4999/-` may both remain.
    fn surviving_sequence_is_genuine_amount(before: &str, raw: &str, after: &str) -> bool {
        let Some(sequence) = NumericSequence::parse(raw) else {
            return false;
        };
        if sequence.amount_grouping() {
            return single_group_is_genuine_amount(before, raw, after);
        }
        let mut offset = 0;
        for group in &sequence.groups {
            let start = raw[offset..]
                .find(group)
                .expect("group belongs to sequence")
                + offset;
            let end = start + group.len();
            let group_before = format!("{before}{}", &raw[..start]);
            let group_after = format!("{}{after}", &raw[end..]);
            if !single_group_is_genuine_amount(&group_before, group, &group_after) {
                return false;
            }
            offset = end;
        }
        true
    }

    fn assert_no_unmarked_digit_sequences(input: &str, out: &str, minimum: usize) {
        for m in output_number_sequence().find_iter(out) {
            let raw = m.as_str();
            let before = &out[..m.start()];
            let after = &out[m.end()..];
            if let Some((left, right)) = raw.split_once("/-") {
                let left_after = format!("/-{right}{after}");
                let left_digits = left.chars().filter(|c| c.is_numeric()).count();
                if left_digits >= minimum {
                    assert!(
                        surviving_sequence_is_genuine_amount(before, left, &left_after),
                        "unmarked digit sequence survived.\n in:  {input:?}\n out: {out:?}\nsequence: {left:?}"
                    );
                }
                let right_before = format!("{before}{left}/-");
                let right_digits = right.chars().filter(|c| c.is_numeric()).count();
                if right_digits >= minimum {
                    assert!(
                        surviving_sequence_is_genuine_amount(&right_before, right, after),
                        "unmarked digit sequence survived.\n in:  {input:?}\n out: {out:?}\nsequence: {right:?}"
                    );
                }
                continue;
            }
            let digits = raw.chars().filter(|c| c.is_numeric()).count();
            if digits >= minimum {
                assert!(
                    surviving_sequence_is_genuine_amount(before, raw, after),
                    "unmarked digit sequence survived.\n in:  {input:?}\n out: {out:?}\nsequence: {raw:?}"
                );
            }
        }
    }

    #[test]
    fn property_scope_rejects_the_reviewed_false_exemptions() {
        for (before, raw, after) in [
            ("OTP ", "482913", " Rs (4999)"),
            ("OTP ", "482 913", " Rs"),
            ("OTP ", "482-913", " Rs"),
            ("OTP ", "482.913", " Rs"),
            ("Rs ", "482 913", ""),
            ("", "482\u{180E}913", ""),
            ("", "482\u{061C}913", ""),
            ("", "482\u{206A}913", ""),
        ] {
            assert!(
                !surviving_sequence_is_genuine_amount(before, raw, after),
                "property accepted {raw:?} between {before:?} and {after:?}"
            );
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
            let twice = redact(&once);
            assert_eq!(
                twice, once,
                "not idempotent for {input:?}\n once: {once:?}\n twice: {twice:?}"
            );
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

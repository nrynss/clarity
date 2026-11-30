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
//!    directly or by spaces, punctuation, brackets, signs, Unicode format
//!    controls, combining marks or dash/symbol characters, become `[CODE]`;
//!    nine or more become `[NUMBER]`.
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

/// Longest markers first so `rs.` wins over `rs`, and `rupees` over `rupee`.
const PREFIX_MARKS: &[&str] = &[
    "₹",
    "$",
    "€",
    "£",
    "rs.",
    "rs",
    "inr.",
    "inr",
    "rupees",
    "rupee",
    "रुपये",
    "रुपए",
    "രൂപ",
    "रु.",
    "रु",
];
const SUFFIX_MARKS: &[&str] = &["/-", "rs", "rupees", "rupee", "inr", "रुपये", "रुपए", "രൂപ"];
const SIGNS: &[char] = &['+', '-', '−', '–', '—', '＋'];

struct Patterns {
    url: Regex,
    port: Regex,
    email_or_upi: Regex,
    masked_account: Regex,
    unicode_separator: Regex,
    unicode_format: Regex,
    unicode_mark: Regex,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| Patterns {
        url: Regex::new(
            r"(?i)[a-z][a-z0-9+.\-]*://\S+|www\.\S+|(?:[\p{L}\p{N}\-]+\.)+\p{L}[\p{L}\p{N}\-]*[/?#]\S*",
        )
        .unwrap(),
        port: Regex::new(r":\p{N}*$").unwrap(),
        email_or_upi: Regex::new(r"[\w.\-+]+@[\w\-]+(\.[\w\-]+)*").unwrap(),
        masked_account: Regex::new(r"(?i)(?:[x*•]{2,}[\s-]?)+\p{N}{2,}").unwrap(),
        // Unicode categories cover invisible, combining, punctuation and
        // symbol boundaries without a stale hand-maintained list.
        unicode_separator: Regex::new(r"\A[\p{C}\p{M}\p{P}\p{S}]\z").unwrap(),
        unicode_format: Regex::new(r"\A\p{Cf}\z").unwrap(),
        unicode_mark: Regex::new(r"\A\p{M}\z").unwrap(),
    })
}

/// Punctuation that ends a sentence rather than a link.
const LINK_TAIL: &[char] = &['.', ',', ';', ':', '!', '?', ')', '\'', '"', '>'];

/// Cut one URL down to scheme and host.
fn redact_url(url: &str) -> String {
    let trimmed = url.trim_end_matches(LINK_TAIL);
    let tail_punct = &url[trimmed.len()..];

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

fn is_unicode(c: char, regex: &Regex) -> bool {
    let mut encoded = [0; 4];
    regex.is_match(c.encode_utf8(&mut encoded))
}

fn is_separator(p: &Patterns, c: char) -> bool {
    c.is_whitespace()
        || c.is_ascii_punctuation()
        || SIGNS.contains(&c)
        || is_unicode(c, &p.unicode_separator)
}

fn is_marker_gap(p: &Patterns, c: char) -> bool {
    c.is_whitespace() || is_unicode(c, &p.unicode_format) || is_unicode(c, &p.unicode_mark)
}

fn is_marker_base_gap(p: &Patterns, c: char) -> bool {
    c.is_whitespace() || is_unicode(c, &p.unicode_format)
}

fn is_sign(c: char) -> bool {
    SIGNS.contains(&c)
}

fn is_leading_sign(c: char) -> bool {
    is_sign(c) && !matches!(c, '-' | '–' | '—')
}

fn is_open_bracket(c: char) -> bool {
    matches!(
        c,
        '(' | '[' | '{' | '（' | '【' | '〔' | '《' | '〈' | '「' | '『' | '［'
    )
}

fn is_close_bracket(c: char) -> bool {
    matches!(
        c,
        ')' | ']' | '}' | '）' | '】' | '〕' | '》' | '〉' | '」' | '』' | '］'
    )
}

fn trim_separator_end(p: &Patterns, mut end: usize, text: &str) -> usize {
    while let Some(c) = text[..end].chars().next_back() {
        if !is_separator(p, c) {
            break;
        }
        end -= c.len_utf8();
    }
    end
}

struct MarkerMatch<'a> {
    marker: &'a str,
    start: usize,
    end: usize,
    gap: bool,
}

fn marker_eq(actual: &str, expected: &str) -> bool {
    actual.eq_ignore_ascii_case(expected)
}

fn marker_has_word_boundary(text: &str, start: usize, end: usize, marker: &str) -> bool {
    if !marker.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return true;
    }
    let left = text[..start].chars().next_back();
    let right = text[end..].chars().next();
    !left.is_some_and(|c| c.is_alphanumeric() || c == '_')
        && !right.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

fn prefix_marker(before: &str) -> Option<MarkerMatch<'_>> {
    let p = patterns();
    let mut end = before.len();
    while let Some(c) = before[..end].chars().next_back() {
        if !(is_marker_base_gap(p, c) || is_sign(c)) {
            break;
        }
        end -= c.len_utf8();
    }
    loop {
        let trimmed = &before[..end];
        for marker in PREFIX_MARKS {
            if trimmed.len() < marker.len() {
                continue;
            }
            let start = trimmed.len() - marker.len();
            let Some(candidate) = trimmed.get(start..) else {
                continue;
            };
            if marker_eq(candidate, marker) && marker_has_word_boundary(before, start, end, marker)
            {
                return Some(MarkerMatch {
                    marker,
                    start,
                    end,
                    gap: end < before.len(),
                });
            }
        }
        let Some(c) = before[..end].chars().next_back() else {
            break;
        };
        if !is_unicode(c, &p.unicode_mark) {
            break;
        }
        end -= c.len_utf8();
    }
    None
}

fn prefix_marker_at_start(text: &str) -> bool {
    for marker in PREFIX_MARKS {
        let Some(candidate) = text.get(..marker.len()) else {
            continue;
        };
        if !marker_eq(candidate, marker) {
            continue;
        }
        let right = text[marker.len()..].chars().next();
        if marker.starts_with(|c: char| c.is_ascii_alphabetic())
            && right.is_some_and(|c| c.is_alphabetic() || c == '_')
        {
            continue;
        }
        return true;
    }
    false
}

fn suffix_marker(after: &str) -> Option<MarkerMatch<'_>> {
    let p = patterns();
    let mut start = 0;
    while let Some(c) = after[start..].chars().next() {
        if !is_marker_gap(p, c) {
            break;
        }
        start += c.len_utf8();
    }
    for marker in SUFFIX_MARKS {
        if after[start..].len() < marker.len() {
            continue;
        }
        let Some(candidate) = after.get(start..start + marker.len()) else {
            continue;
        };
        if marker_eq(candidate, marker) {
            let end = start + marker.len();
            if marker_has_word_boundary(after, start, end, marker) {
                return Some(MarkerMatch {
                    marker,
                    start,
                    end,
                    gap: start > 0,
                });
            }
        }
    }
    None
}

fn comma_grouping(groups: &[&str], separators: &[&str]) -> bool {
    if groups.is_empty() || !separators.iter().all(|separator| *separator == ",") {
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

/// Comma grouping, a single decimal point, or comma-grouped thousands with a
/// 1-2 digit decimal suffix are plausible amount grouping. Other separators
/// can join independent secrets.
/// Earliest suffix start (at least `min`) that is a valid comma grouping.
/// Suffix validity is precomputed once, so the selection is linear.
fn earliest_comma_grouping_start(
    groups: &[&str],
    separators: &[&str],
    min: usize,
) -> Option<usize> {
    let len = groups.len();
    if len < 2 {
        return None;
    }
    let mut all_three = vec![true; len + 1];
    for index in (0..len).rev() {
        all_three[index] = groups[index].chars().count() == 3 && all_three[index + 1];
    }
    let mut comma_suffix = vec![true; len];
    for index in (0..len - 1).rev() {
        comma_suffix[index] = separators[index] == "," && comma_suffix[index + 1];
    }
    for start in min.max(1)..len {
        if !comma_suffix[start] {
            continue;
        }
        let first = groups[start].chars().count();
        if first <= 3 && all_three[start + 1] {
            return Some(start);
        }
        if (1..=2).contains(&first)
            && start + 2 < len
            && groups[start + 1].chars().count() == 2
            && all_three[start + 2]
        {
            return Some(start);
        }
    }
    None
}

fn groups_amount_grouping(groups: &[&str], separators: &[&str]) -> bool {
    if groups.len() <= 1 {
        return true;
    }
    if separators.last() == Some(&".")
        && (1..=2).contains(&groups[groups.len() - 1].chars().count())
    {
        let integer_groups = &groups[..groups.len() - 1];
        if integer_groups.len() == 1 {
            return true;
        }
        return comma_grouping(integer_groups, &separators[..separators.len() - 1]);
    }
    comma_grouping(groups, separators)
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

    fn amount_grouping(&self) -> bool {
        groups_amount_grouping(&self.groups, &self.separators)
    }

    fn placeholder(digits: usize) -> &'static str {
        if digits >= 9 { "[NUMBER]" } else { "[CODE]" }
    }

    fn trailing_amount_start(&self) -> Option<usize> {
        let len = self.groups.len();
        let last = self.groups[len - 1].chars().count();
        if self.separators.last() == Some(&".") && (1..=2).contains(&last) {
            let integer_groups = &self.groups[..len - 1];
            let integer_separators = &self.separators[..len - 2];
            return earliest_comma_grouping_start(integer_groups, integer_separators, 1)
                .or(Some(len - 2));
        }
        earliest_comma_grouping_start(&self.groups, &self.separators, 1)
            .or_else(|| (last <= 4).then_some(len - 1))
    }

    fn render_span(&self, start: usize) -> String {
        let mut out = self.groups[start].to_string();
        for index in start..self.groups.len() - 1 {
            out.push_str(self.separators[index]);
            out.push_str(self.groups[index + 1]);
        }
        out
    }

    /// Balanced number brackets disappear with the number. Unmatched opening
    /// brackets stay before the placeholder; unmatched or mismatched closing
    /// brackets stay after it.
    fn bracket_punctuation(&self) -> (String, String) {
        let mut open = Vec::new();
        let mut opening = String::new();
        let mut closing = String::new();
        for c in self.raw.chars() {
            let expected = match c {
                '(' => Some(')'),
                '[' => Some(']'),
                '{' => Some('}'),
                '（' => Some('）'),
                '【' => Some('】'),
                '〔' => Some('〕'),
                '《' => Some('》'),
                '〈' => Some('〉'),
                '「' => Some('」'),
                '『' => Some('』'),
                '［' => Some('］'),
                _ => None,
            };
            if let Some(expected) = expected {
                open.push(expected);
                opening.push(c);
            } else if is_close_bracket(c) {
                if open.last() != Some(&c) {
                    closing.push(c);
                } else {
                    open.pop();
                    opening.pop();
                }
            }
        }
        (opening, closing)
    }
}

fn render_unmarked(sequence: &NumericSequence<'_>) -> String {
    let (open, close) = sequence.bracket_punctuation();
    format!(
        "{open}{}{close}",
        NumericSequence::placeholder(sequence.digits())
    )
}

fn render_first_and_last(sequence: &NumericSequence<'_>) -> String {
    let last = sequence.groups.len() - 1;
    let mut out = format!("{}{}", sequence.leading, sequence.groups[0]);
    if last == 1 {
        out.push_str(sequence.separators[0]);
        out.push_str(sequence.groups[1]);
    } else {
        out.push_str(sequence.separators[0]);
        if let Some(start) = sequence.trailing_amount_start() {
            if start > 1 {
                let middle: usize = sequence.groups[1..start]
                    .iter()
                    .map(|group| group.chars().filter(|c| c.is_numeric()).count())
                    .sum();
                out.push_str(NumericSequence::placeholder(middle));
                out.push_str(sequence.separators[start - 1]);
            }
            out.push_str(&sequence.render_span(start));
        } else {
            let tail: usize = sequence.groups[1..]
                .iter()
                .map(|group| group.chars().filter(|c| c.is_numeric()).count())
                .sum();
            out.push_str(NumericSequence::placeholder(tail));
        }
    }
    out.push_str(sequence.trailing);
    out
}

fn render_prefix_amount(sequence: &NumericSequence<'_>) -> String {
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

fn render_suffix_amount(sequence: &NumericSequence<'_>) -> String {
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

fn prefix_marks_amount(p: &Patterns, before: &str, sequence: &NumericSequence<'_>) -> bool {
    let Some(marker) = prefix_marker(before) else {
        return false;
    };
    let prior_end = trim_separator_end(p, marker.start, before);
    let follows_number = before[..prior_end]
        .chars()
        .next_back()
        .is_some_and(char::is_numeric);
    if !follows_number {
        return true;
    }
    if !sequence.amount_grouping() {
        return false;
    }
    let bracketed = sequence.leading.chars().any(is_open_bracket);
    let signed = sequence.leading.chars().any(is_sign);
    !(bracketed && !marker.gap && !signed)
}

fn next_run_and_marker(p: &Patterns, text: &str, from: usize) -> (usize, bool) {
    let mut cursor = from;
    while let Some(c) = text[cursor..].chars().next() {
        if !is_separator(p, c) {
            break;
        }
        cursor += c.len_utf8();
    }
    let mut digits = 0;
    let mut at_digit_end = false;
    loop {
        if text[cursor..].starts_with("/-") {
            return (digits, at_digit_end);
        }
        let Some(c) = text[cursor..].chars().next() else {
            return (digits, false);
        };
        if c.is_numeric() {
            digits += 1;
            at_digit_end = true;
            cursor += c.len_utf8();
        } else if is_separator(p, c) {
            at_digit_end = false;
            cursor += c.len_utf8();
        } else {
            return (digits, false);
        }
    }
}

fn slash_amount_valid(
    groups: &[&str],
    separators: &[&str],
    prefixed: bool,
    before_gap: bool,
    next_gap: bool,
    next_run: usize,
    next_marker: bool,
) -> bool {
    let last = groups
        .last()
        .map(|group| group.chars().filter(|c| c.is_numeric()).count())
        .unwrap_or(0);
    let grouping = groups.len() > 1 && groups_amount_grouping(groups, separators);
    let explicit_both = prefixed && groups.len() > 1 && last <= 9;
    let shape = grouping || (1..=4).contains(&last) || explicit_both;
    let next_ok = next_run == 0 || next_run >= 4 || next_marker;
    next_ok && shape
        || (next_gap && !before_gap && (grouping || (explicit_both && groups.len() == 2)))
}

fn suffix_marks_amount(
    p: &Patterns,
    after: &str,
    sequence: &NumericSequence<'_>,
    before_marked: bool,
) -> bool {
    let Some(marker) = suffix_marker(after) else {
        return false;
    };
    if marker.marker == "/-" {
        let next_gap = after[marker.end..]
            .chars()
            .next()
            .is_some_and(|c| is_marker_gap(p, c));
        let (next_run, next_marker) = next_run_and_marker(p, after, marker.end);
        return slash_amount_valid(
            &sequence.groups,
            &sequence.separators,
            before_marked,
            marker.gap,
            next_gap,
            next_run,
            next_marker,
        );
    }
    let mut rest = marker.end;
    while let Some(c) = after[rest..].chars().next() {
        if !is_separator(p, c) {
            break;
        }
        rest += c.len_utf8();
    }
    if prefix_marker_at_start(&after[rest..]) {
        return false;
    }
    !after[rest..].chars().next().is_some_and(char::is_numeric)
}

/// A numeric expression starts at a digit, sign or opening bracket only when
/// that prefix is immediately followed by a digit. On failure it returns the
/// first character past the failed prefix, so the caller never rescans the
/// same long run of signs or brackets.
fn numeric_start(text: &str, from: usize) -> Result<usize, usize> {
    let start = from;
    let mut cursor = from;
    while let Some(c) = text[cursor..].chars().next() {
        if is_leading_sign(c) || is_open_bracket(c) {
            cursor += c.len_utf8();
        } else if c.is_numeric() {
            return Ok(start);
        } else {
            return Err(cursor + c.len_utf8());
        }
    }
    Err(cursor)
}

fn closing_brackets_end(text: &str, mut cursor: usize) -> usize {
    while let Some(c) = text[cursor..].chars().next() {
        if !is_close_bracket(c) {
            break;
        }
        cursor += c.len_utf8();
    }
    cursor
}

fn slash_dash_is_marker(
    p: &Patterns,
    text: &str,
    start: usize,
    index: usize,
    groups: &[&str],
    separators: &[&str],
) -> bool {
    let prefixed = prefix_marker(&text[..start]).is_some();
    let before_gap = text[..index]
        .chars()
        .next_back()
        .is_some_and(|c| is_marker_gap(p, c));
    let next_gap = text[index + 2..]
        .chars()
        .next()
        .is_some_and(|c| is_marker_gap(p, c));
    let (next_run, next_marker) = next_run_and_marker(p, text, index + 2);
    slash_amount_valid(
        groups,
        separators,
        prefixed,
        before_gap,
        next_gap,
        next_run,
        next_marker,
    )
}

/// Scan one maximal numeric expression. `/-` is a marker only when it
/// unambiguously follows an amount and is followed by an end, gap or a real
/// code-sized run. Otherwise it is an ordinary separator.
fn scan_numeric_sequence(text: &str, start: usize) -> NumericSequence<'_> {
    let p = patterns();
    let mut cursor = start;
    while let Some(c) = text[cursor..].chars().next() {
        if !(is_sign(c) || is_open_bracket(c)) {
            break;
        }
        cursor += c.len_utf8();
    }
    let mut groups = Vec::new();
    let mut separators = Vec::new();
    loop {
        let group_start = cursor;
        while let Some(c) = text[cursor..].chars().next() {
            if !c.is_numeric() {
                break;
            }
            cursor += c.len_utf8();
        }
        groups.push(&text[group_start..cursor]);
        let marker_here = text[cursor..].starts_with("/-")
            && slash_dash_is_marker(p, text, start, cursor, &groups, &separators);
        if marker_here {
            break;
        }
        let separator_start = cursor;
        while let Some(c) = text[cursor..].chars().next() {
            let marker = text[cursor..].starts_with("/-")
                && slash_dash_is_marker(p, text, start, cursor, &groups, &separators);
            if marker || !is_separator(p, c) {
                break;
            }
            cursor += c.len_utf8();
        }
        let marker_here = text[cursor..].starts_with("/-")
            && slash_dash_is_marker(p, text, start, cursor, &groups, &separators);
        if marker_here {
            cursor = closing_brackets_end(text, separator_start);
            break;
        }
        if text[cursor..].chars().next().is_some_and(char::is_numeric) {
            separators.push(&text[separator_start..cursor]);
            continue;
        }
        cursor = closing_brackets_end(text, separator_start);
        break;
    }
    NumericSequence::parse(&text[start..cursor]).expect("scanner starts at digits")
}

/// Replace unmarked numeric expressions. Two explicit markers take priority:
/// `Rs 48 2913 Rs` is two amounts, while one marker scopes over only the
/// adjacent group of an otherwise ambiguous sequence.
fn redact_numbers(text: &str) -> String {
    let p = patterns();
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    let mut cursor = 0;
    while cursor < text.len() {
        let start = match numeric_start(text, cursor) {
            Ok(start) => start,
            Err(next) => {
                cursor = next;
                continue;
            }
        };
        let sequence = scan_numeric_sequence(text, start);
        let end = start + sequence.raw.len();
        let before = &text[..start];
        let after = &text[end..];
        let before_marked = prefix_marks_amount(p, before, &sequence);
        let after_marked = suffix_marks_amount(p, after, &sequence, before_marked);
        out.push_str(&text[copied_to..start]);
        if sequence.digits() < 4 {
            let follows_suffix_marker = before
                .trim_end_matches(|c: char| is_marker_gap(p, c))
                .ends_with("/-");
            if follows_suffix_marker && !before_marked && !after_marked {
                out.push_str("[CODE]");
            } else {
                out.push_str(sequence.raw);
            }
        } else if before_marked && after_marked {
            if sequence.amount_grouping() {
                out.push_str(sequence.raw);
            } else {
                out.push_str(&render_first_and_last(&sequence));
            }
        } else if sequence.amount_grouping() && (before_marked || after_marked) {
            out.push_str(sequence.raw);
        } else if before_marked {
            out.push_str(&render_prefix_amount(&sequence));
        } else if after_marked {
            out.push_str(&render_suffix_amount(&sequence));
        } else {
            out.push_str(&render_unmarked(&sequence));
        }
        copied_to = end;
        cursor = end;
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
    fn reviewed_sign_gaps_scope_to_the_following_amount() {
        for (input, want) in [
            ("OTP 482913 Rs +4999", "OTP [CODE] Rs +4999"),
            ("OTP 482913 Rs+4999", "OTP [CODE] Rs+4999"),
            ("OTP 482913 Rs−4999", "OTP [CODE] Rs−4999"),
            ("OTP 482913 Rs–4999", "OTP [CODE] Rs–4999"),
            ("OTP 482913 Rs—4999", "OTP [CODE] Rs—4999"),
            ("OTP 482913 Rs＋4999", "OTP [CODE] Rs＋4999"),
            ("OTP 482913 Rs(+4999)", "OTP [CODE] Rs(+4999)"),
            ("ओटीपी 482913 रुपये+4999", "ओटीपी [CODE] रुपये+4999"),
            ("ഒടിപി 482913 രൂപ+4999", "ഒടിപി [CODE] രൂപ+4999"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_stacked_markers_scope_to_the_final_amount() {
        for (input, want) in [
            ("OTP 482913 Rs INR 4999", "OTP [CODE] Rs INR 4999"),
            ("OTP 482913 Rs ₹4999", "OTP [CODE] Rs ₹4999"),
            ("OTP 482913 Rs €4999", "OTP [CODE] Rs €4999"),
            ("OTP 482913 Rs £4999", "OTP [CODE] Rs £4999"),
            ("OTP 482913 Rs रुपये 4999", "OTP [CODE] Rs रुपये 4999"),
            ("OTP 482913 Rs Rs.4999", "OTP [CODE] Rs Rs.4999"),
            ("OTP 482913 INR Rs 4999", "OTP [CODE] INR Rs 4999"),
            ("ഒടിപി 482913 രൂപ Rs4999", "ഒടിപി [CODE] രൂപ Rs4999"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_slash_dash_grouped_codes_do_not_survive() {
        for (input, want) in [
            ("OTP 482/-913", "OTP [CODE]"),
            ("OTP 123/-456", "OTP [CODE]"),
            ("OTP 4829/-13", "OTP [CODE]"),
            ("OTP 12345/-6", "OTP [CODE]"),
            ("OTP 482 /- 913", "OTP [CODE]"),
            ("OTP (482/-913)", "OTP [CODE]"),
            ("OTP [482/-913]", "OTP [CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_unicode_punctuation_and_symbols_do_not_survive() {
        for (input, want) in [
            ("OTP 482。913", "OTP [CODE]"),
            ("OTP 482，913", "OTP [CODE]"),
            ("OTP 482；913", "OTP [CODE]"),
            ("OTP 482\u{203F}913", "OTP [CODE]"),
            ("OTP 【482】【913】", "OTP [CODE]"),
            ("OTP （482） 913", "OTP [CODE]"),
            ("OTP 482）913", "OTP [CODE]）"),
            ("OTP 482₹913", "OTP [CODE]"),
            ("OTP 482€913", "OTP [CODE]"),
            ("OTP 482£913", "OTP [CODE]"),
            ("OTP 482¥913", "OTP [CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn restored_prefix_markers_and_combining_gaps_remain() {
        for input in [
            "pay INR.4999 now",
            "pay INR.-4999 now",
            "pay रु4999 now",
            "pay रु 4999 now",
            "pay Rs\u{FE0F}4999 now",
            "pay 4999\u{FE0F}Rs now",
        ] {
            assert_redacts_to(input, input);
        }
    }

    #[test]
    fn leading_en_and_em_dash_punctuation_survives() {
        for (input, want) in [
            ("OTP —482913", "OTP —[CODE]"),
            ("OTP –482913", "OTP –[CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn long_comma_grouped_trailing_amount_is_processed_once() {
        let input = format!("Rs {}12 Rs", "123,".repeat(15_000));
        let once = redact(&input);
        assert_eq!(once, "Rs 123,[NUMBER],12 Rs");
        assert_eq!(redact(&once), once);
    }

    #[test]
    fn long_failed_sign_and_bracket_prefixes_do_not_rescan() {
        let signs = format!("{}x", "+".repeat(32_000));
        assert_eq!(redact(&signs), signs);
        let brackets = format!("{}x", "(".repeat(32_000));
        assert_eq!(redact(&brackets), brackets);
    }

    #[test]
    fn independent_property_rejects_round_three_bypasses() {
        for input in [
            "OTP 482913 Rs INR 4999",
            "OTP 482913 Rs ₹4999",
            "OTP 482913 Rs €4999",
            "OTP 482913 Rs £4999",
            "OTP 482913 Rs रुपये 4999",
            "OTP 482913 Rs Rs.4999",
            "OTP 482913 INR Rs 4999",
            "ഒടിപി 482913 രൂപ Rs4999",
            "OTP 482/-913",
            "OTP 123/-456",
            "OTP 4829/-13",
            "OTP 12345/-6",
            "OTP 482 /- 913",
            "OTP (482/-913)",
            "OTP [482/-913]",
            "OTP 482。913",
            "OTP 482，913",
            "OTP 482；913",
            "OTP 482\u{203F}913",
            "OTP 【482】【913】",
            "OTP （482） 913",
            "OTP 482）913",
            "OTP 482₹913",
            "OTP 482€913",
            "OTP 482£913",
            "OTP 482¥913",
        ] {
            let out = redact(input);
            assert_no_independent_digit_sequences(input, &out, 6);
        }
    }

    #[test]
    fn reviewed_comma_plus_decimal_amounts_are_atomic() {
        for (input, want) in [
            ("pay ₹1,234.56 now", "pay ₹1,234.56 now"),
            ("pay Rs 1,234.56 now", "pay Rs 1,234.56 now"),
            ("pay 1,234.56 Rs now", "pay 1,234.56 Rs now"),
            ("pay 1,234.56 rupees now", "pay 1,234.56 rupees now"),
            ("pay 1,234.56/- now", "pay 1,234.56/- now"),
            ("pay ₹1,50,000.00 now", "pay ₹1,50,000.00 now"),
            ("pay 1,50,000.00 Rs now", "pay 1,50,000.00 Rs now"),
            ("₹52 4999 1,234.56/-", "₹52 [CODE] 1,234.56/-"),
            ("₹52 4999 1,50,000.50/-", "₹52 [CODE] 1,50,000.50/-"),
            ("Rs 4999 482 1,234.56 Rs", "Rs 4999 [CODE] 1,234.56 Rs"),
            ("pay ₹१,२३४.५६ now", "pay ₹१,२३४.५६ now"),
            ("pay ١,٢٣٤.٥٦ Rs now", "pay ١,٢٣٤.٥٦ Rs now"),
            ("₹52 4999 १,२३४.५६/-", "₹52 [CODE] १,२३४.५६/-"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_detached_slash_dash_does_not_validate_a_previous_marker() {
        for (input, want) in [
            ("OTP 4829/- 13, /-", "OTP [CODE], /-"),
            ("OTP 482/- 913, /-", "OTP [CODE], /-"),
            ("OTP 4829/- 13,/-", "OTP [CODE],/-"),
            ("OTP 4829/- 13; /-", "OTP [CODE]; /-"),
            ("OTP 4829/- 13 , /-", "OTP [CODE] , /-"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_three_group_trailing_amounts_are_atomic() {
        for (input, want) in [
            ("₹52 4999 1,499/-", "₹52 [CODE] 1,499/-"),
            ("₹52 4999 1,50,000/-", "₹52 [CODE] 1,50,000/-"),
            ("₹52 4999 1234.56/-", "₹52 [CODE] 1234.56/-"),
            ("Rs 4999 482 1,234 Rs", "Rs 4999 [CODE] 1,234 Rs"),
            ("Rs 48 2913 12,345 Rs", "Rs 48 [CODE] 12,345 Rs"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_marked_amount_followed_by_short_run_is_atomic() {
        for (input, want) in [
            ("pay ₹1,499/- 13 now", "pay ₹1,499/- [CODE] now"),
            ("pay 1,499/- 13 now", "pay 1,499/- [CODE] now"),
            ("pay ₹52 499/- 13 now", "pay ₹52 499/- [CODE] now"),
            ("pay 499/- 13 now", "pay [CODE] now"),
            ("pay 499/- 599 now", "pay [CODE] now"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_control_unassigned_and_private_use_do_not_survive() {
        for (input, want) in [
            ("OTP 482\u{0000}913", "OTP [CODE]"),
            ("OTP 482\u{0001}913", "OTP [CODE]"),
            ("OTP 482\u{001B}913", "OTP [CODE]"),
            ("OTP 482\u{007F}913", "OTP [CODE]"),
            ("OTP 482\u{0378}913", "OTP [CODE]"),
            ("OTP 482\u{E000}913", "OTP [CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_slash_dash_four_plus_short_fragment_do_not_survive() {
        for (input, want) in [
            ("OTP 4829/- 13", "OTP [CODE]"),
            ("OTP 4829/-(13)", "OTP [CODE]"),
            ("OTP 4829/-+13", "OTP [CODE]"),
            ("OTP 4829/--13", "OTP [CODE]"),
            ("OTP 4829/-[13]", "OTP [CODE]"),
            ("OTP 4829/-\n13", "OTP [CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_valid_marked_slash_dash_amounts_remain() {
        for (input, want) in [
            ("₹52 499/-", "₹52 499/-"),
            ("₹52 913/-", "₹52 913/-"),
            ("pay 499/- 599/- now", "pay 499/- 599/- now"),
            ("pay 499/- 482913 now", "pay 499/- [CODE] now"),
            ("pay 4999 /- 482913", "pay 4999 /- [CODE]"),
            ("pay (4999) /- 482913", "pay (4999) /- [CODE]"),
            ("pay 1,499 /- 482913", "pay 1,499 /- [CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_three_marked_groups_preserve_first_and_last() {
        for (input, want) in [
            ("Rs 4999 482 913 Rs", "Rs 4999 [CODE] 913 Rs"),
            ("Rs 48 2913 499 Rs", "Rs 48 [CODE] 499 Rs"),
            ("₹52 4999 499/-", "₹52 [CODE] 499/-"),
            ("₹52 499 913/-", "₹52 [CODE] 913/-"),
            ("Rs 4999 482 (913) Rs", "Rs 4999 [CODE] (913) Rs"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_unmatched_unicode_brackets_survive() {
        for (input, want) in [
            ("OTP 【482913", "OTP 【[CODE]"),
            ("OTP （482913", "OTP （[CODE]"),
            ("OTP 482】913", "OTP [CODE]】"),
            ("OTP 482）913", "OTP [CODE]）"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_separator_shapes_do_not_survive() {
        for (input, want) in [
            ("OTP 482\u{FE0F}913", "OTP [CODE]"),
            ("OTP 482\u{034F}913", "OTP [CODE]"),
            ("OTP 482—913", "OTP [CODE]"),
            ("OTP 482;913", "OTP [CODE]"),
            ("OTP 482+913", "OTP [CODE]"),
            (r"OTP 482\913", "OTP [CODE]"),
            (r"OTP 482\|913", "OTP [CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn reviewed_sign_gaps_with_short_amounts_still_redact_the_otp() {
        for (input, want) in [
            ("OTP 482913 Rs +499", "OTP [CODE] Rs +499"),
            ("OTP 482913 Rs−499", "OTP [CODE] Rs−499"),
            ("OTP 482913 Rs＋499", "OTP [CODE] Rs＋499"),
            ("OTP 482913 Rs(+499)", "OTP [CODE] Rs(+499)"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn two_explicitly_marked_short_amounts_remain() {
        for input in [
            "Rs 48 2913 Rs",
            "Rs 482 913 Rs",
            "₹52 4999/-",
            "₹5269 499/-",
            "Rs 4999 (482) Rs",
        ] {
            assert_redacts_to(input, input);
        }
    }

    #[test]
    fn multiple_and_bracketed_suffix_amounts_remain() {
        for (input, want) in [
            ("4999/- 4999/- 482913", "4999/- 4999/- [CODE]"),
            ("4999/- 1,499/- 482913", "4999/- 1,499/- [CODE]"),
            ("(4999)/- 482913", "(4999)/- [CODE]"),
            ("[4999]/- 482913", "[4999]/- [CODE]"),
        ] {
            assert_redacts_to(input, want);
        }
    }

    #[test]
    fn unmatched_and_mismatched_brackets_survive() {
        for (input, want) in [
            ("OTP (482913", "OTP ([CODE]"),
            ("OTP [482913", "OTP [[CODE]"),
            ("OTP {482913", "OTP {[CODE]"),
            ("OTP ([482913)]", "OTP ([CODE])"),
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
    fn every_unicode_separator_category_can_split_a_code() {
        let separator = Regex::new(r"\A[\p{C}\p{M}\p{P}\p{S}]\z").unwrap();
        let mut covered = 0;
        let mut encoded = [0; 4];
        for value in 0..=0x10_FFFF {
            let Some(c) = char::from_u32(value) else {
                continue;
            };
            if separator.is_match(c.encode_utf8(&mut encoded)) {
                if is_open_bracket(c) || is_close_bracket(c) || c == '@' {
                    continue;
                }
                covered += 1;
                let input = format!("OTP 482{c}913");
                assert_redacts_to(&input, "OTP [CODE]");
            }
        }
        assert!(
            covered > 100,
            "expected the full separator categories, got {covered}"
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
        " ", "-", ".", ",", "/", "_", ":", "=", ";", "+", "\\", "|", "—", "。", "，", "；",
        "\u{203F}", "【", "】", "（", "）", "₹", "€", "£", "¥", "\u{200B}", "\u{180E}", "\u{061C}",
        "\u{206A}", "\u{FE0F}", "\u{034F}",
    ];
    const SIGN_GAPS: &[&str] = &[" +", "+", "−", "–", "—", "＋", "(+"];

    /// One random message built from words, numbers in every shape, links,
    /// e-mail and UPI ids. Returns the message and the secret tokens that were
    /// placed in link paths and queries.
    fn message(rng: &mut Rng) -> (String, Vec<String>) {
        let mut secrets = Vec::new();
        let mut out = String::new();
        for _ in 0..(3 + rng.below(9)) {
            let piece = match rng.below(15) {
                0 | 1 => rng.pick(WORDS).to_string(),
                2 => rng.digits_1_to(16),
                3 => format!("{}{}", rng.pick(MARKS_BEFORE), rng.digits_1_to(9)),
                4 => format!("{}{}", rng.digits_1_to(9), rng.pick(MARKS_AFTER)),
                5 => format!("{}{}", rng.pick(MASKS), rng.digits_1_to(8)),
                6 => {
                    // Grouped like a phone or card number.
                    let groups = 1 + rng.below(5);
                    let sep = rng.pick(CODE_SEPS);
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
                11 => {
                    let marker = rng.pick(&["Rs", "रुपये", "രൂപ"]);
                    let gap = rng.pick(SIGN_GAPS);
                    let close = if gap == "(+" { ")" } else { "" };
                    format!("482913 {marker}{gap}499{close}")
                }
                12 => match rng.below(3) {
                    0 => format!("Rs {} {} Rs", rng.digits(2), rng.digits(4)),
                    1 => format!("₹{} {}/-", rng.digits(2), rng.digits(4)),
                    _ => format!("Rs {} ({}) Rs", rng.digits(4), rng.digits(3)),
                },
                13 => format!(
                    "4999/- {}/- {}",
                    if rng.below(2) == 0 { "1,499" } else { "4999" },
                    rng.digits(6)
                ),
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

    fn independent_number_sequence() -> &'static Regex {
        static R: OnceLock<Regex> = OnceLock::new();
        R.get_or_init(|| Regex::new(r"\p{N}(?:[\p{C}\p{M}\p{P}\p{S}\s]*\p{N})*").unwrap())
    }

    fn assert_no_independent_digit_sequences(input: &str, out: &str, minimum: usize) {
        for m in independent_number_sequence().find_iter(out) {
            let digits = m.as_str().chars().filter(|c| c.is_numeric()).count();
            assert!(
                digits < minimum,
                "independent scanner found {digits} joined digits in {out:?} from {input:?}"
            );
        }
    }

    fn unmarked_code_sep(rng: &mut Rng) -> &'static str {
        loop {
            let separator = rng.pick(CODE_SEPS);
            if separator != "/" {
                return separator;
            }
        }
    }

    fn unmarked_message(rng: &mut Rng) -> String {
        let mut out = String::new();
        for _ in 0..(4 + rng.below(8)) {
            let piece = match rng.below(5) {
                0 | 1 => rng.pick(WORDS).to_string(),
                2 => rng.digits_1_to(16),
                3 => {
                    let lengths: &[usize] = if rng.below(2) == 0 {
                        &[3, 3]
                    } else {
                        &[3, 3, 4]
                    };
                    lengths
                        .iter()
                        .map(|&len| rng.digits(len))
                        .collect::<Vec<_>>()
                        .join(unmarked_code_sep(rng))
                }
                _ => {
                    let groups = 2 + rng.below(3);
                    (0..groups)
                        .map(|_| rng.digits_1_to(5))
                        .collect::<Vec<_>>()
                        .join(unmarked_code_sep(rng))
                }
            };
            out.push_str(&piece);
            out.push_str(rng.pick(SEPS));
        }
        // Keep generated inputs free of accidental currency markers; exact
        // `/ -` bypass cases are pinned separately.
        out.replace("/-", "/ - ")
    }

    #[test]
    fn no_grouped_six_digit_sequence_survives_except_a_currency_amount() {
        let mut rng = Rng(0x6A1B_2C3D_4E5F_6071);
        for _ in 0..10_000 {
            let input = unmarked_message(&mut rng);
            let out = redact(&input);
            assert_no_independent_digit_sequences(&input, &out, 6);
        }
    }

    #[test]
    fn no_digit_run_of_four_survives_except_a_currency_amount() {
        let mut rng = Rng(0x00C0_FFEE_1234_5678);
        for _ in 0..10_000 {
            let input = unmarked_message(&mut rng);
            let out = redact(&input);
            assert_no_independent_digit_sequences(&input, &out, 4);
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

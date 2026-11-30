//! Definitions: the scam signatures the lab writes and the phone applies.
//!
//! One [`Family`] per scam pattern family. A definitions file is validated
//! ([`Definitions::validate`]) and compiled ([`Definitions::compile`]) before
//! use. The same checks run in the lab gate and on the phone, so a pack that
//! the lab would reject can never be loaded on a device.
//!
//! The format is documented field by field in `docs/definitions.md`; every
//! validation rule is a [`Rule`] and is listed there with its limit.
//!
//! # Languages and the schema version
//!
//! Localized text ([`Localized`]) always carries English. Hindi and Malayalam
//! are optional under schema 1: absent is allowed, and their script checks
//! run only when they are present. Which languages are required is decided by
//! one function, [`required_langs`], keyed on the file's `schema`. Phase 9
//! makes Hindi and Malayalam required by raising [`SCHEMA`] to 2 (whose entry
//! in [`required_langs`] already lists all three) and updating the fixtures;
//! the types do not change.

use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::brands;
use crate::normalize::{normalize, prep};
use crate::verdict::Lang;

/// Current schema version of the definitions file. A file with any other
/// value is rejected ([`Rule::Schema`]).
pub const SCHEMA: u32 = 1;

/// The languages every localized field must carry under a schema version.
///
/// Schema 1 (P1 to P8) requires English only. Schema 2 is reserved for P9,
/// which requires all three; it takes effect when P9 raises [`SCHEMA`].
pub fn required_langs(schema: u32) -> &'static [Lang] {
    match schema {
        0 | 1 => &[Lang::En],
        _ => &Lang::ALL,
    }
}

/// Hard limits. The family budget in product.md is ~40; the cap leaves room.
pub mod limits {
    pub const MAX_FAMILIES: usize = 48;
    pub const MAX_PHRASES: usize = 24;
    pub const MAX_REGEX: usize = 6;
    pub const MAX_SENDER_PATTERNS: usize = 6;
    /// Length of a phrase after normalization, in characters.
    pub const PHRASE_CHARS: std::ops::RangeInclusive<usize> = 3..=80;
    pub const MAX_PATTERN_CHARS: usize = 300;
    pub const MAX_NAME_CHARS: usize = 60;
    pub const MAX_EXPLANATION_CHARS: usize = 240;
    pub const MAX_ACTION_CHARS: usize = 120;
    pub const MAX_ID_CHARS: usize = 48;
    pub const MAX_IMPERSONATES_CHARS: usize = 60;
    pub const MAX_GENERATED_BY_CHARS: usize = 64;
    /// Estimated tokens ([`super::estimate_tokens`]) of the per-language
    /// prompt projection (what the on-device model sees). The whole
    /// on-device Nano request is capped at 4,000 tokens; T0.4's split
    /// (`dev-diary/research/firebase.md`, section 3) leaves the projection
    /// 2,000 beside the instruction, schema, message and headroom. The
    /// estimate runs about 10% over real English counts, so a projection at
    /// the budget is nearer 1,800 real tokens.
    pub const PROMPT_TOKEN_BUDGET: usize = 2000;
    pub const REGEX_SIZE_LIMIT: usize = 1 << 20;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definitions {
    /// File format version; must equal [`SCHEMA`].
    pub schema: u32,
    /// Definitions version, 1 and up. The lab bumps it for every release.
    pub version: u32,
    /// Model (or process) that wrote the families, e.g. `gemini-4-carbon`.
    pub generated_by: String,
    /// When the lab produced this version: `YYYY-MM-DD`, optionally followed
    /// by an RFC 3339 time (`YYYY-MM-DDThh:mm:ssZ`).
    pub generated_at: String,
    pub families: Vec<Family>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Family {
    /// Stable kebab-case id, e.g. `courier-redelivery-fee`.
    pub id: String,
    /// Human name shown on the verdict screen.
    pub name: Localized,
    /// Generic category impersonated ("bank", "courier", "police"). Never a brand.
    pub impersonates: String,
    /// What a hit does to the verdict; see [`Severity`].
    pub severity: Severity,
    /// What the scam tries to get from the victim.
    pub asks_for: Vec<Ask>,
    /// Literal phrases, matched as substrings of normalized text.
    #[serde(default)]
    pub phrases: Vec<String>,
    /// Regexes (Rust `regex` syntax), case-insensitive, over normalized text.
    #[serde(default)]
    pub regex: Vec<String>,
    /// Regexes over the sender string (e.g. a personal mobile number claiming
    /// to be a bank).
    #[serde(default)]
    pub sender_patterns: Vec<String>,
    /// Distinct phrase/regex/sender hits needed before the family matches.
    /// The sender counts once, however many [`Family::sender_patterns`] match.
    pub min_hits: u8,
    /// One-line why-this-is-a-scam, per language.
    pub explanation: Localized,
    /// One-line what-to-do, per language.
    pub action: Localized,
}

/// Text in each language Clarity explains itself in.
///
/// `en` is always present. `hi` and `ml` are optional until the schema
/// requires them ([`required_langs`]); an absent language falls back to
/// English for display ([`Localized::or_en`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Localized {
    pub en: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ml: Option<String>,
}

impl Localized {
    /// English-only text.
    pub fn en(text: impl Into<String>) -> Localized {
        Localized {
            en: text.into(),
            hi: None,
            ml: None,
        }
    }

    /// The text in `lang`, if this field carries that language.
    pub fn get(&self, lang: Lang) -> Option<&str> {
        match lang {
            Lang::En => Some(&self.en),
            Lang::Hi => self.hi.as_deref(),
            Lang::Ml => self.ml.as_deref(),
        }
    }

    /// The text in `lang`, or the English text when that language is absent.
    pub fn or_en(&self, lang: Lang) -> &str {
        self.get(lang).unwrap_or(&self.en)
    }
}

/// How much a match of the family counts. The engine (`engine::assess`)
/// applies it; the routing is part of the frozen contract:
///
/// | Severity | Floor verdict on a hit | Model stage |
/// |---|---|---|
/// | `low` | ASK | asked; it can only raise the verdict to FAKE |
/// | `medium` | FAKE | not asked (settled) |
/// | `high` | FAKE | not asked (settled) |
///
/// A FAKE floor beats the personal allowlist. `medium` and `high` route the
/// same way today; `high` sorts first when several families match, so the
/// verdict screen names the most serious one. Use `low` for a family whose
/// patterns also appear in genuine messages (a look-alike sender, a generic
/// greeting) and that needs the model to decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// A hit raises the floor to ASK; the model decides the rest.
    Low,
    /// A hit is FAKE.
    Medium,
    /// A hit is FAKE, and is named first.
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    Money,
    Otp,
    Credentials,
    PersonalInfo,
    RemoteAccess,
    LinkClick,
    CallBack,
}

impl Ask {
    pub fn code(self) -> &'static str {
        match self {
            Ask::Money => "money",
            Ask::Otp => "otp",
            Ask::Credentials => "credentials",
            Ask::PersonalInfo => "personal_info",
            Ask::RemoteAccess => "remote_access",
            Ask::LinkClick => "link_click",
            Ask::CallBack => "call_back",
        }
    }
}

/// Every validation rule. Each [`Issue`] names the rule it broke, so the lab
/// can act on the code rather than the message. `docs/definitions.md` lists
/// them with their limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// `schema` is not [`SCHEMA`].
    Schema,
    /// `version` is 0.
    Version,
    /// `generated_by` is empty or too long.
    GeneratedBy,
    /// `generated_at` is not `YYYY-MM-DD[Thh:mm:ss…]`.
    GeneratedAt,
    /// `families` is empty.
    NoFamilies,
    /// More than [`limits::MAX_FAMILIES`] families.
    TooManyFamilies,
    /// A prompt projection is over [`limits::PROMPT_TOKEN_BUDGET`].
    PromptBudget,
    /// `id` is not kebab-case or is too long.
    Id,
    /// Two families share an `id`.
    DuplicateId,
    /// A family has neither a phrase nor a regex.
    NoPatterns,
    /// More than [`limits::MAX_PHRASES`] phrases.
    TooManyPhrases,
    /// More than [`limits::MAX_REGEX`] regexes.
    TooManyRegex,
    /// More than [`limits::MAX_SENDER_PATTERNS`] sender patterns.
    TooManySenderPatterns,
    /// `min_hits` is 0 or more than the family's patterns (the sender counts
    /// once, as in [`Compiled::scan`]).
    MinHits,
    /// `asks_for` is empty or repeats a value.
    AsksFor,
    /// `impersonates` is empty or too long.
    Impersonates,
    /// A phrase is outside [`limits::PHRASE_CHARS`] after normalization.
    PhraseLength,
    /// Two phrases normalize to the same text.
    DuplicatePhrase,
    /// A regex or sender pattern does not compile.
    RegexInvalid,
    /// A regex or sender pattern is over [`limits::MAX_PATTERN_CHARS`].
    RegexTooLong,
    /// A regex or sender pattern matches empty text.
    RegexMatchesEmpty,
    /// A text regex matches one of the built-in everyday sentences
    /// ([`BENIGN_PROBES`]).
    RegexTooBroad,
    /// The family could match on common words alone (min specificity).
    WeakPatterns,
    /// A required language is missing, or a present one is blank.
    TextMissing,
    /// A localized string is over its length limit.
    TextTooLong,
    /// A localized string is not in its language's script.
    Script,
    /// A string carries a control character (a newline included).
    ControlChar,
    /// A field projected into the model prompt carries the `|` separator.
    ProjectionDelimiter,
    /// A string names a third-party mark ([`brands::find`]).
    Brand,
    /// A string carries a literal number of 5 or more digits.
    LongNumber,
    /// A string carries an e-mail address.
    Email,
    /// A string carries a URL or domain outside the reserved TLDs.
    Url,
}

impl Rule {
    /// Every rule, in declaration order.
    pub const ALL: [Rule; 32] = [
        Rule::Schema,
        Rule::Version,
        Rule::GeneratedBy,
        Rule::GeneratedAt,
        Rule::NoFamilies,
        Rule::TooManyFamilies,
        Rule::PromptBudget,
        Rule::Id,
        Rule::DuplicateId,
        Rule::NoPatterns,
        Rule::TooManyPhrases,
        Rule::TooManyRegex,
        Rule::TooManySenderPatterns,
        Rule::MinHits,
        Rule::AsksFor,
        Rule::Impersonates,
        Rule::PhraseLength,
        Rule::DuplicatePhrase,
        Rule::RegexInvalid,
        Rule::RegexTooLong,
        Rule::RegexMatchesEmpty,
        Rule::RegexTooBroad,
        Rule::WeakPatterns,
        Rule::TextMissing,
        Rule::TextTooLong,
        Rule::Script,
        Rule::ControlChar,
        Rule::ProjectionDelimiter,
        Rule::Brand,
        Rule::LongNumber,
        Rule::Email,
        Rule::Url,
    ];
}

/// One validation problem, attributed to a family where possible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub rule: Rule,
    pub family: Option<String>,
    pub message: String,
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.family {
            Some(id) => write!(f, "[{id}] {}", self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Invalid(Vec<Issue>),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "read failed: {e}"),
            LoadError::Json(e) => write!(f, "not valid definitions JSON: {e}"),
            LoadError::Invalid(issues) => {
                writeln!(f, "{} validation issue(s):", issues.len())?;
                for i in issues {
                    writeln!(f, "  - {i}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for LoadError {}

/// A matched family with the evidence that matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub family: String,
    pub severity: Severity,
    pub evidence: Vec<String>,
}

struct CompiledFamily {
    index: usize,
    phrases: Vec<String>,
    regex: Vec<Regex>,
    sender: Vec<Regex>,
}

/// Validated, compiled definitions ready to scan with.
pub struct Compiled {
    defs: Definitions,
    families: Vec<CompiledFamily>,
}

/// Words so common in genuine messages that a pattern made only of them
/// identifies nothing: function words, greetings and the generic nouns of
/// every bank, shop and telecom message. Deliberately short: it catches the
/// obviously generic (`"dear customer"`, `"your account"`), and the gate's
/// REAL set remains the real test of a pattern. English only until P9.
pub const COMMON_WORDS: &[&str] = &[
    "a",
    "about",
    "account",
    "a/c",
    "ac",
    "alert",
    "all",
    "am",
    "amount",
    "an",
    "and",
    "any",
    "are",
    "as",
    "at",
    "bank",
    "be",
    "been",
    "by",
    "call",
    "can",
    "card",
    "check",
    "click",
    "code",
    "customer",
    "customers",
    "dear",
    "details",
    "do",
    "for",
    "from",
    "get",
    "good",
    "has",
    "have",
    "hello",
    "here",
    "hi",
    "i",
    "in",
    "info",
    "inr",
    "is",
    "it",
    "kindly",
    "link",
    "madam",
    "me",
    "member",
    "message",
    "mobile",
    "money",
    "my",
    "no",
    "not",
    "now",
    "number",
    "of",
    "ok",
    "on",
    "or",
    "otp",
    "our",
    "pay",
    "payment",
    "phone",
    "please",
    "pls",
    "regards",
    "rs",
    "rupees",
    "service",
    "sir",
    "sms",
    "team",
    "thank",
    "thanks",
    "that",
    "the",
    "this",
    "to",
    "today",
    "update",
    "user",
    "us",
    "valued",
    "verify",
    "was",
    "we",
    "will",
    "with",
    "you",
    "your",
];

/// Everyday sentences no text regex may match ([`Rule::RegexTooBroad`]).
/// They carry no scam content, so a regex that matches one (`.`, `\d+`,
/// `you`) would fire on ordinary chat.
pub const BENIGN_PROBES: &[&str] = &[
    "ok",
    "yes",
    "thanks",
    "good morning",
    "hello, how are you?",
    "where are you?",
    "happy birthday!",
    "see you tomorrow at 5",
    "call me when you are free",
    "i will be late today",
    "the meeting is moved to friday",
];

/// Top-level domains a bare domain is recognised by ([`Rule::Url`]). Only
/// the reserved names (`.example`, `.test`, `.invalid`, `.localhost`, and
/// `example.com`/`.net`/`.org`) may appear in definitions.
const COMMON_TLDS: &[&str] = &[
    "app", "biz", "cc", "cf", "club", "cn", "co", "com", "cyou", "ga", "gq", "icu", "in", "info",
    "io", "link", "live", "ly", "me", "ml", "net", "online", "org", "pro", "ru", "sbs", "shop",
    "site", "tk", "top", "uk", "us", "vip", "xyz",
];

fn is_reserved_host(host: &str) -> bool {
    let host = host.trim_end_matches('.');
    [".example", ".test", ".invalid", ".localhost"]
        .iter()
        .any(|t| host.ends_with(t))
        || ["example.com", "example.net", "example.org"]
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

fn has_script(s: &str, range: std::ops::RangeInclusive<char>) -> bool {
    s.chars().any(|c| range.contains(&c))
}

fn script_ok(lang: Lang, s: &str) -> Result<(), &'static str> {
    match lang {
        Lang::En if !s.chars().any(|c| c.is_ascii_alphabetic()) => Err("has no Latin letters"),
        Lang::Hi if !has_script(s, '\u{0900}'..='\u{097F}') => Err("is not in Devanagari"),
        Lang::Ml if !has_script(s, '\u{0D00}'..='\u{0D7F}') => Err("is not in Malayalam script"),
        _ => Ok(()),
    }
}

fn compile_regex(src: &str) -> Result<Regex, (Rule, String)> {
    if src.chars().count() > limits::MAX_PATTERN_CHARS {
        return Err((
            Rule::RegexTooLong,
            format!("longer than {} chars", limits::MAX_PATTERN_CHARS),
        ));
    }
    let re = RegexBuilder::new(&prep(src))
        .case_insensitive(true)
        .size_limit(limits::REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| {
            (
                Rule::RegexInvalid,
                e.to_string()
                    .lines()
                    .last()
                    .unwrap_or("bad regex")
                    .to_string(),
            )
        })?;
    if re.is_match("") || re.is_match(" ") {
        return Err((Rule::RegexMatchesEmpty, "matches empty text".into()));
    }
    Ok(re)
}

fn is_kebab(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= limits::MAX_ID_CHARS
        && id.split('-').all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// `YYYY-MM-DD`, optionally followed by `T` and a time.
fn is_iso_date(s: &str) -> bool {
    // A date is ASCII. Any multi-byte character (at byte 10 or anywhere else)
    // makes this not a date, and byte 10 may fall inside one: reject before
    // the `split_at`, which would panic on that boundary.
    if !s.is_ascii() {
        return false;
    }
    let (date, rest) = s.split_at(s.len().min(10));
    let parts: Vec<&str> = date.split('-').collect();
    let num = |p: &str, len: usize| p.len() == len && p.chars().all(|c| c.is_ascii_digit());
    if parts.len() != 3 || !num(parts[0], 4) || !num(parts[1], 2) || !num(parts[2], 2) {
        return false;
    }
    let month: u32 = parts[1].parse().unwrap_or(0);
    let day: u32 = parts[2].parse().unwrap_or(0);
    (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && (rest.is_empty() || rest.starts_with('T'))
}

/// A regex with no metacharacter matches its own text literally, so it is
/// judged like a phrase by the specificity rule.
fn is_literal_regex(src: &str) -> bool {
    !src.chars().any(|c| "\\.+*?()|[]{}^$".contains(c))
}

/// True when every word of `pattern` is in [`COMMON_WORDS`] or is a number:
/// the pattern identifies nothing on its own.
pub fn is_weak_pattern(pattern: &str) -> bool {
    normalize(pattern)
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| c.is_ascii_punctuation() && c != '/'))
        .filter(|w| !w.is_empty())
        .all(|w| {
            COMMON_WORDS.contains(&w)
                || w.chars()
                    .all(|c| c.is_ascii_digit() || c.is_ascii_punctuation())
        })
}

/// A bare domain such as `kyc-update.in` (no scheme), outside the reserved
/// names.
fn bare_domain(lower: &str) -> Option<String> {
    lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .map(|t| t.trim_matches(|c| c == '.' || c == '-'))
        .find(|t| {
            let labels: Vec<&str> = t.split('.').collect();
            labels.len() >= 2
                && labels.iter().all(|l| !l.is_empty())
                && labels.last().is_some_and(|tld| COMMON_TLDS.contains(tld))
                && !is_reserved_host(t)
        })
        .map(str::to_string)
}

/// Hygiene for any human-readable or literal string: no control characters,
/// no brands, no PII-like numbers, no real URLs or e-mail addresses. Regex
/// sources skip the bare-domain check, where `\.` and `.` mean other things.
fn hygiene(s: &str, is_regex: bool) -> Option<(Rule, String)> {
    if s.chars().any(char::is_control) {
        return Some((
            Rule::ControlChar,
            "contains a control character or line break".into(),
        ));
    }
    if let Some(b) = brands::find(s) {
        return Some((Rule::Brand, format!("names a third-party mark ({b:?})")));
    }
    let mut run = 0;
    for c in s.chars() {
        run = if c.is_numeric() { run + 1 } else { 0 };
        if run >= 5 {
            return Some((
                Rule::LongNumber,
                "contains a literal number of 5+ digits (PII risk)".into(),
            ));
        }
    }
    let lower = s.to_lowercase();
    if lower.contains('@') && lower.split('@').nth(1).is_some_and(|d| d.contains('.')) {
        return Some((Rule::Email, "contains an e-mail address".into()));
    }
    for marker in ["http://", "https://", "www."] {
        if let Some(pos) = lower.find(marker) {
            let host: String = lower[pos + marker.len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '.' || *c == '-')
                .collect();
            if !is_reserved_host(&host) {
                return Some((
                    Rule::Url,
                    format!("contains a real-looking URL host {host:?}"),
                ));
            }
        }
    }
    if !is_regex && let Some(domain) = bare_domain(&lower) {
        return Some((
            Rule::Url,
            format!("contains a real-looking domain {domain:?}"),
        ));
    }
    None
}

impl Definitions {
    pub fn from_json(json: &str) -> Result<Definitions, LoadError> {
        serde_json::from_str(json).map_err(LoadError::Json)
    }

    /// Read, parse, validate and compile a definitions file. Rejects exactly
    /// what [`Definitions::validate`] rejects.
    pub fn load(path: impl AsRef<Path>) -> Result<Compiled, LoadError> {
        let json = std::fs::read_to_string(path).map_err(LoadError::Io)?;
        Definitions::from_json(&json)?.compile()
    }

    /// All structural, hygiene and budget checks. Empty means valid.
    pub fn validate(&self) -> Vec<Issue> {
        let mut issues = Vec::new();
        let top = |rule: Rule, message: String| Issue {
            rule,
            family: None,
            message,
        };

        if self.schema != SCHEMA {
            issues.push(top(
                Rule::Schema,
                format!("schema {} (expected {SCHEMA})", self.schema),
            ));
        }
        if self.version == 0 {
            issues.push(top(Rule::Version, "version must be >= 1".into()));
        }
        let by = self.generated_by.trim();
        if by.is_empty() || by.chars().count() > limits::MAX_GENERATED_BY_CHARS {
            issues.push(top(
                Rule::GeneratedBy,
                format!(
                    "generated_by must be 1..={} chars",
                    limits::MAX_GENERATED_BY_CHARS
                ),
            ));
        }
        if !is_iso_date(&self.generated_at) {
            issues.push(top(
                Rule::GeneratedAt,
                format!(
                    "generated_at {:?} is not YYYY-MM-DD[Thh:mm:ss]",
                    self.generated_at
                ),
            ));
        }
        if self.families.is_empty() {
            issues.push(top(Rule::NoFamilies, "no families".into()));
        }
        if self.families.len() > limits::MAX_FAMILIES {
            issues.push(top(
                Rule::TooManyFamilies,
                format!(
                    "{} families (max {})",
                    self.families.len(),
                    limits::MAX_FAMILIES
                ),
            ));
        }

        let required = required_langs(self.schema);
        let mut seen = HashSet::new();
        for f in &self.families {
            let mut bad = |rule: Rule, message: String| {
                issues.push(Issue {
                    rule,
                    family: Some(f.id.clone()),
                    message,
                })
            };

            if !is_kebab(&f.id) {
                bad(
                    Rule::Id,
                    format!(
                        "id must be kebab-case [a-z0-9-], <= {} chars",
                        limits::MAX_ID_CHARS
                    ),
                );
            }
            if !seen.insert(f.id.as_str()) {
                bad(Rule::DuplicateId, "duplicate id".into());
            }
            if f.phrases.is_empty() && f.regex.is_empty() {
                bad(
                    Rule::NoPatterns,
                    "needs at least one phrase or regex".into(),
                );
            }
            if f.phrases.len() > limits::MAX_PHRASES {
                bad(
                    Rule::TooManyPhrases,
                    format!("{} phrases (max {})", f.phrases.len(), limits::MAX_PHRASES),
                );
            }
            if f.regex.len() > limits::MAX_REGEX {
                bad(
                    Rule::TooManyRegex,
                    format!("{} regexes (max {})", f.regex.len(), limits::MAX_REGEX),
                );
            }
            if f.sender_patterns.len() > limits::MAX_SENDER_PATTERNS {
                bad(
                    Rule::TooManySenderPatterns,
                    format!(
                        "{} sender patterns (max {})",
                        f.sender_patterns.len(),
                        limits::MAX_SENDER_PATTERNS
                    ),
                );
            }
            // The scan adds at most one piece of sender evidence, however
            // many sender patterns match, so the sender counts once here too.
            let patterns = f.phrases.len() + f.regex.len() + f.sender_patterns.len().min(1);
            if f.min_hits == 0 || f.min_hits as usize > patterns.max(1) {
                bad(
                    Rule::MinHits,
                    format!("min_hits {} must be 1..={patterns}", f.min_hits),
                );
            }
            if f.asks_for.is_empty() {
                bad(Rule::AsksFor, "asks_for is empty".into());
            } else if f.asks_for.iter().collect::<HashSet<_>>().len() != f.asks_for.len() {
                bad(Rule::AsksFor, "asks_for repeats a value".into());
            }
            let imp = f.impersonates.trim();
            if imp.is_empty() || imp.chars().count() > limits::MAX_IMPERSONATES_CHARS {
                bad(
                    Rule::Impersonates,
                    format!(
                        "impersonates must be 1..={} chars",
                        limits::MAX_IMPERSONATES_CHARS
                    ),
                );
            }

            let mut phrase_set = HashSet::new();
            for p in &f.phrases {
                let n = normalize(p);
                let len = n.chars().count();
                if !limits::PHRASE_CHARS.contains(&len) {
                    bad(
                        Rule::PhraseLength,
                        format!(
                            "phrase {p:?} is {len} chars (allowed {:?})",
                            limits::PHRASE_CHARS
                        ),
                    );
                }
                if !phrase_set.insert(n) {
                    bad(Rule::DuplicatePhrase, format!("duplicate phrase {p:?}"));
                }
            }
            for r in f.regex.iter().chain(&f.sender_patterns) {
                if let Err((rule, e)) = compile_regex(r) {
                    bad(rule, format!("regex {r:?}: {e}"));
                }
            }
            for r in &f.regex {
                if let Ok(re) = compile_regex(r)
                    && let Some(probe) = BENIGN_PROBES.iter().find(|p| re.is_match(&normalize(p)))
                {
                    bad(
                        Rule::RegexTooBroad,
                        format!("regex {r:?} matches the everyday text {probe:?}"),
                    );
                }
            }

            // Minimum specificity: the family must never match on common
            // words alone, so fewer than `min_hits` of its patterns may be
            // weak. Non-literal regexes and sender patterns count as specific;
            // the probes above and the gate's REAL set judge those.
            let weak: Vec<&String> = f
                .phrases
                .iter()
                .chain(f.regex.iter().filter(|r| is_literal_regex(r)))
                .filter(|p| is_weak_pattern(p))
                .collect();
            if f.min_hits > 0 && weak.len() >= f.min_hits as usize {
                bad(
                    Rule::WeakPatterns,
                    format!(
                        "{weak:?} are made only of common words; with min_hits {} at most {} such pattern(s) are allowed",
                        f.min_hits,
                        f.min_hits - 1
                    ),
                );
            }

            for (label, loc, max) in [
                ("name", &f.name, limits::MAX_NAME_CHARS),
                ("explanation", &f.explanation, limits::MAX_EXPLANATION_CHARS),
                ("action", &f.action, limits::MAX_ACTION_CHARS),
            ] {
                for lang in Lang::ALL {
                    let code = lang.code();
                    let Some(s) = loc.get(lang) else {
                        if required.contains(&lang) {
                            bad(Rule::TextMissing, format!("{label}.{code} is missing"));
                        }
                        continue;
                    };
                    let n = s.chars().count();
                    if s.trim().is_empty() {
                        bad(Rule::TextMissing, format!("{label}.{code} is empty"));
                        continue;
                    }
                    if n > max {
                        bad(
                            Rule::TextTooLong,
                            format!("{label}.{code} is {n} chars (max {max})"),
                        );
                    }
                    if let Err(e) = script_ok(lang, s) {
                        bad(Rule::Script, format!("{label}.{code} {e}"));
                    }
                }
            }

            // Fields the prompt projection joins with " | ".
            let projected = [f.id.as_str(), f.impersonates.as_str()]
                .into_iter()
                .chain(
                    [&f.name, &f.explanation]
                        .into_iter()
                        .flat_map(|l| Lang::ALL.into_iter().filter_map(|lang| l.get(lang))),
                )
                .collect::<Vec<_>>();
            if let Some(t) = projected.iter().find(|t| t.contains('|')) {
                bad(
                    Rule::ProjectionDelimiter,
                    format!("contains the prompt separator '|': {t:?}"),
                );
            }

            let literals = [f.id.as_str(), f.impersonates.as_str()]
                .into_iter()
                .chain(f.phrases.iter().map(String::as_str))
                .chain(
                    [&f.name, &f.explanation, &f.action]
                        .into_iter()
                        .flat_map(|l| Lang::ALL.into_iter().filter_map(|lang| l.get(lang))),
                )
                .map(|t| (t, false));
            let regexes = f
                .regex
                .iter()
                .chain(&f.sender_patterns)
                .map(|t| (t.as_str(), true));
            for (t, is_regex) in literals.chain(regexes) {
                if let Some((rule, problem)) = hygiene(t, is_regex) {
                    bad(rule, format!("{problem}: {t:?}"));
                }
            }
        }

        for lang in Lang::ALL {
            let tokens = estimate_tokens(&self.prompt_projection(lang));
            if tokens > limits::PROMPT_TOKEN_BUDGET {
                issues.push(top(
                    Rule::PromptBudget,
                    format!(
                        "{} prompt projection is ~{tokens} tokens (budget {})",
                        lang.code(),
                        limits::PROMPT_TOKEN_BUDGET
                    ),
                ));
            }
        }
        issues
    }

    /// Validate, then compile every pattern.
    pub fn compile(self) -> Result<Compiled, LoadError> {
        let issues = self.validate();
        if !issues.is_empty() {
            return Err(LoadError::Invalid(issues));
        }
        let families = self
            .families
            .iter()
            .enumerate()
            .map(|(index, f)| CompiledFamily {
                index,
                phrases: f.phrases.iter().map(|p| normalize(p)).collect(),
                // Already checked by validate().
                regex: f
                    .regex
                    .iter()
                    .map(|r| compile_regex(r).expect("validated"))
                    .collect(),
                sender: f
                    .sender_patterns
                    .iter()
                    .map(|r| compile_regex(r).expect("validated"))
                    .collect(),
            })
            .collect();
        Ok(Compiled {
            defs: self,
            families,
        })
    }

    /// What the on-device model sees for one language: a compact line per
    /// family. Phrases and regexes stay in the deterministic scan. A language
    /// a field does not carry falls back to English.
    pub fn prompt_projection(&self, lang: Lang) -> String {
        let mut out = String::new();
        for f in &self.families {
            let asks: Vec<&str> = f.asks_for.iter().map(|a| a.code()).collect();
            out.push_str(&format!(
                "{} | {} | {} | asks: {} | {}\n",
                f.id,
                f.name.or_en(lang),
                f.impersonates,
                asks.join(","),
                f.explanation.or_en(lang)
            ));
        }
        out
    }
}

/// Conservative estimate of the tokens a Gemini-family model counts for `s`.
///
/// Calibrated against real counts (method and numbers in
/// `docs/definitions.md`): `gemini-4-carbon`'s `countTokens` recording from
/// T0.3 and the Gemma 4 tokenizer, which gave the same 85 tokens for that
/// prompt. Per character class:
///
/// * ASCII letters, spaces and punctuation: 3.5 characters per token
///   (measured 3.7 to 4.5 on English prose and JSON);
/// * ASCII digits: one token each (the tokenizer splits numbers by digit);
/// * Devanagari: 2.5 characters per token (measured about 3.2);
/// * Malayalam: 2 characters per token (measured about 2.7);
/// * any other character (`₹`, other scripts): one token each.
///
/// On every calibration sample the estimate is at or above the real count;
/// `core/tests/definitions.rs` checks that against the recorded samples.
pub fn estimate_tokens(s: &str) -> usize {
    let (mut ascii, mut digits, mut deva, mut mal, mut other) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    for c in s.chars() {
        match c {
            '0'..='9' => digits += 1,
            c if c.is_ascii() => ascii += 1,
            '\u{0900}'..='\u{097F}' => deva += 1,
            '\u{0D00}'..='\u{0D7F}' => mal += 1,
            _ => other += 1,
        }
    }
    (ascii * 2).div_ceil(7) + digits + (deva * 2).div_ceil(5) + mal.div_ceil(2) + other
}

impl Compiled {
    pub fn definitions(&self) -> &Definitions {
        &self.defs
    }

    pub fn family(&self, id: &str) -> Option<&Family> {
        self.defs.families.iter().find(|f| f.id == id)
    }

    /// Signature scan over normalized text (see [`normalize`]) and an
    /// optional raw sender string.
    pub fn scan(&self, norm_text: &str, sender: Option<&str>) -> Vec<Hit> {
        let mut hits = Vec::new();
        for cf in &self.families {
            let fam = &self.defs.families[cf.index];
            let mut evidence = Vec::new();
            for p in &cf.phrases {
                if norm_text.contains(p.as_str()) {
                    evidence.push(p.clone());
                }
            }
            for re in &cf.regex {
                if let Some(m) = re.find(norm_text) {
                    evidence.push(m.as_str().to_string());
                }
            }
            if let Some(s) = sender
                && cf.sender.iter().any(|re| re.is_match(s.trim()))
            {
                evidence.push(format!("sender:{}", s.trim()));
            }
            if evidence.len() >= fam.min_hits as usize {
                hits.push(Hit {
                    family: fam.id.clone(),
                    severity: fam.severity,
                    evidence,
                });
            }
        }
        hits.sort_by(|a, b| {
            b.severity
                .cmp(&a.severity)
                .then(b.evidence.len().cmp(&a.evidence.len()))
        });
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_all_lists_every_variant_once() {
        // The match is exhaustive, so a new variant fails to compile here
        // until it is given a position; ALL must then list it there.
        fn position(r: Rule) -> usize {
            match r {
                Rule::Schema => 0,
                Rule::Version => 1,
                Rule::GeneratedBy => 2,
                Rule::GeneratedAt => 3,
                Rule::NoFamilies => 4,
                Rule::TooManyFamilies => 5,
                Rule::PromptBudget => 6,
                Rule::Id => 7,
                Rule::DuplicateId => 8,
                Rule::NoPatterns => 9,
                Rule::TooManyPhrases => 10,
                Rule::TooManyRegex => 11,
                Rule::TooManySenderPatterns => 12,
                Rule::MinHits => 13,
                Rule::AsksFor => 14,
                Rule::Impersonates => 15,
                Rule::PhraseLength => 16,
                Rule::DuplicatePhrase => 17,
                Rule::RegexInvalid => 18,
                Rule::RegexTooLong => 19,
                Rule::RegexMatchesEmpty => 20,
                Rule::RegexTooBroad => 21,
                Rule::WeakPatterns => 22,
                Rule::TextMissing => 23,
                Rule::TextTooLong => 24,
                Rule::Script => 25,
                Rule::ControlChar => 26,
                Rule::ProjectionDelimiter => 27,
                Rule::Brand => 28,
                Rule::LongNumber => 29,
                Rule::Email => 30,
                Rule::Url => 31,
            }
        }
        for (i, r) in Rule::ALL.iter().enumerate() {
            assert_eq!(position(*r), i, "{r:?}");
        }
    }

    #[test]
    fn schema_one_requires_english_only_and_p9_requires_all() {
        assert_eq!(required_langs(SCHEMA), &[Lang::En]);
        assert_eq!(required_langs(2), &Lang::ALL);
    }

    #[test]
    fn iso_dates() {
        for ok in [
            "2026-11-14",
            "2026-11-14T09:30:00Z",
            "2026-01-31T00:00:00+05:30",
        ] {
            assert!(is_iso_date(ok), "{ok}");
        }
        for bad in [
            "",
            "today",
            "14-11-2026",
            "2026-13-01",
            "2026-11-00",
            "2026-11-14 09:30",
            "2026/11/14",
        ] {
            assert!(!is_iso_date(bad), "{bad}");
        }
    }

    #[test]
    fn iso_dates_never_cut_a_multibyte_character() {
        // Byte 10 is inside a character in each of these; none is a date, and
        // none may panic.
        for bad in [
            "2026-11-3é",
            "2026-11-1é",
            "२०२६-११-१४",
            "2026-11-14é",
            "2026-11-14T09:30:00é",
        ] {
            assert!(!is_iso_date(bad), "{bad}");
        }
        // The boundary itself: shorter than ten bytes, exactly ten, longer.
        assert!(!is_iso_date("2026-11-1"));
        assert!(is_iso_date("2026-11-14"));
        assert!(is_iso_date("2026-11-14T"));
    }

    #[test]
    fn weak_patterns_are_common_words_only() {
        for weak in [
            "dear customer",
            "Your Account",
            "update your bank details",
            "pay rs 500",
            "hi!",
        ] {
            assert!(is_weak_pattern(weak), "{weak}");
        }
        for strong in [
            "update your kyc",
            "processing fee",
            "debited",
            "केवाईसी अपडेट",
            "parcel held at depot",
        ] {
            assert!(!is_weak_pattern(strong), "{strong}");
        }
    }

    #[test]
    fn bare_domains_outside_reserved_names() {
        assert_eq!(
            bare_domain("visit kyc-update.in now").as_deref(),
            Some("kyc-update.in")
        );
        assert_eq!(
            bare_domain("see help.bank.com.").as_deref(),
            Some("help.bank.com")
        );
        for clean in [
            "visit kyc.example now",
            "example.com",
            "e.g. this",
            "rs.500 due",
            "a/c no.",
            "ok. in an hour",
        ] {
            assert_eq!(bare_domain(clean), None, "{clean}");
        }
    }

    #[test]
    fn literal_regexes() {
        assert!(is_literal_regex("dear customer"));
        assert!(!is_literal_regex("dear (customer|user)"));
        assert!(!is_literal_regex(r"kyc\b"));
    }
}

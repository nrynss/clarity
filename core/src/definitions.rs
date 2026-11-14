//! Definitions: the scam signatures the lab writes and the phone applies.
//!
//! One [`Family`] per scam pattern family. A definitions file is validated
//! ([`Definitions::validate`]) and compiled ([`Definitions::compile`]) before
//! use. The same checks run in the lab gate and on the phone, so a pack that
//! the lab would reject can never be loaded on a device.

use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::brands;
use crate::normalize::{normalize, prep};
use crate::verdict::Lang;

/// Current schema version of the definitions file.
pub const SCHEMA: u32 = 1;

/// Hard limits. The family budget in product.md is ~40; the cap leaves room.
pub mod limits {
    pub const MAX_FAMILIES: usize = 48;
    pub const MAX_PHRASES: usize = 24;
    pub const MAX_REGEX: usize = 6;
    pub const MAX_SENDER_PATTERNS: usize = 6;
    pub const PHRASE_CHARS: std::ops::RangeInclusive<usize> = 3..=80;
    pub const MAX_PATTERN_CHARS: usize = 300;
    pub const MAX_NAME_CHARS: usize = 60;
    pub const MAX_EXPLANATION_CHARS: usize = 240;
    pub const MAX_ACTION_CHARS: usize = 120;
    pub const MAX_ID_CHARS: usize = 48;
    /// Estimated tokens of the per-language prompt projection (what the
    /// on-device model sees). "A few thousand tokens" in product.md.
    pub const PROMPT_TOKEN_BUDGET: usize = 4000;
    pub const REGEX_SIZE_LIMIT: usize = 1 << 20;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definitions {
    pub schema: u32,
    pub version: u32,
    /// Model that wrote the families, e.g. `gemini-4-carbon`.
    pub generated_by: String,
    /// ISO date the lab produced this version.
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
    pub min_hits: u8,
    /// One-line why-this-is-a-scam, per language.
    pub explanation: Localized,
    /// One-line what-to-do, per language.
    pub action: Localized,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Localized {
    pub en: String,
    pub hi: String,
    pub ml: String,
}

impl Localized {
    pub fn get(&self, lang: Lang) -> &str {
        match lang {
            Lang::En => &self.en,
            Lang::Hi => &self.hi,
            Lang::Ml => &self.ml,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// A hit raises the floor to ASK; the model decides the rest.
    Low,
    /// A hit is FAKE.
    Medium,
    /// A hit is FAKE.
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

/// One validation problem, attributed to a family where possible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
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

fn has_script(s: &str, range: std::ops::RangeInclusive<char>) -> bool {
    s.chars().any(|c| range.contains(&c))
}

fn compile_regex(src: &str) -> Result<Regex, String> {
    if src.chars().count() > limits::MAX_PATTERN_CHARS {
        return Err(format!("longer than {} chars", limits::MAX_PATTERN_CHARS));
    }
    let re = RegexBuilder::new(&prep(src))
        .case_insensitive(true)
        .size_limit(limits::REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| {
            e.to_string()
                .lines()
                .last()
                .unwrap_or("bad regex")
                .to_string()
        })?;
    if re.is_match("") || re.is_match(" ") {
        return Err("matches empty text".into());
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

/// Hygiene for any human-readable or literal string: no brands, no PII-like
/// numbers, no real URLs or e-mail addresses.
fn hygiene(s: &str) -> Option<String> {
    if let Some(b) = brands::find(s) {
        return Some(format!("names a third-party mark ({b:?})"));
    }
    let mut run = 0;
    for c in s.chars() {
        run = if c.is_numeric() { run + 1 } else { 0 };
        if run >= 5 {
            return Some("contains a literal number of 5+ digits (PII risk)".into());
        }
    }
    let lower = s.to_lowercase();
    if lower.contains('@') && lower.split('@').nth(1).is_some_and(|d| d.contains('.')) {
        return Some("contains an e-mail address".into());
    }
    for marker in ["http://", "https://", "www."] {
        if let Some(pos) = lower.find(marker) {
            let host: String = lower[pos + marker.len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '.' || *c == '-')
                .collect();
            if !(host.ends_with(".example")
                || host.ends_with(".test")
                || host.ends_with(".invalid"))
            {
                return Some(format!("contains a real-looking URL host {host:?}"));
            }
        }
    }
    None
}

impl Definitions {
    pub fn from_json(json: &str) -> Result<Definitions, LoadError> {
        serde_json::from_str(json).map_err(LoadError::Json)
    }

    /// Read, parse, validate and compile a definitions file.
    pub fn load(path: impl AsRef<Path>) -> Result<Compiled, LoadError> {
        let json = std::fs::read_to_string(path).map_err(LoadError::Io)?;
        Definitions::from_json(&json)?.compile()
    }

    /// All structural, hygiene and budget checks. Empty means valid.
    pub fn validate(&self) -> Vec<Issue> {
        let mut issues = Vec::new();
        let top = |m: String| Issue {
            family: None,
            message: m,
        };

        if self.schema != SCHEMA {
            issues.push(top(format!("schema {} (expected {SCHEMA})", self.schema)));
        }
        if self.version == 0 {
            issues.push(top("version must be >= 1".into()));
        }
        if self.families.is_empty() {
            issues.push(top("no families".into()));
        }
        if self.families.len() > limits::MAX_FAMILIES {
            issues.push(top(format!(
                "{} families (max {})",
                self.families.len(),
                limits::MAX_FAMILIES
            )));
        }

        let mut seen = HashSet::new();
        for f in &self.families {
            let mut bad = |m: String| {
                issues.push(Issue {
                    family: Some(f.id.clone()),
                    message: m,
                })
            };

            if !is_kebab(&f.id) {
                bad("id must be kebab-case [a-z0-9-], <= 48 chars".into());
            }
            if !seen.insert(f.id.as_str()) {
                bad("duplicate id".into());
            }
            if f.phrases.is_empty() && f.regex.is_empty() {
                bad("needs at least one phrase or regex".into());
            }
            if f.phrases.len() > limits::MAX_PHRASES {
                bad(format!(
                    "{} phrases (max {})",
                    f.phrases.len(),
                    limits::MAX_PHRASES
                ));
            }
            if f.regex.len() > limits::MAX_REGEX {
                bad(format!(
                    "{} regexes (max {})",
                    f.regex.len(),
                    limits::MAX_REGEX
                ));
            }
            if f.sender_patterns.len() > limits::MAX_SENDER_PATTERNS {
                bad(format!(
                    "{} sender patterns (max {})",
                    f.sender_patterns.len(),
                    limits::MAX_SENDER_PATTERNS
                ));
            }
            let signals = f.phrases.len() + f.regex.len() + f.sender_patterns.len();
            if f.min_hits == 0 || f.min_hits as usize > signals.max(1) {
                bad(format!("min_hits {} must be 1..={signals}", f.min_hits));
            }
            if f.asks_for.is_empty() {
                bad("asks_for is empty".into());
            }
            if f.impersonates.trim().is_empty() {
                bad("impersonates is empty".into());
            }

            let mut phrase_set = HashSet::new();
            for p in &f.phrases {
                let n = normalize(p);
                let len = n.chars().count();
                if !limits::PHRASE_CHARS.contains(&len) {
                    bad(format!(
                        "phrase {p:?} is {len} chars (allowed {:?})",
                        limits::PHRASE_CHARS
                    ));
                }
                if !phrase_set.insert(n) {
                    bad(format!("duplicate phrase {p:?}"));
                }
            }
            for r in f.regex.iter().chain(&f.sender_patterns) {
                if let Err(e) = compile_regex(r) {
                    bad(format!("regex {r:?}: {e}"));
                }
            }

            for (label, loc, max) in [
                ("name", &f.name, limits::MAX_NAME_CHARS),
                ("explanation", &f.explanation, limits::MAX_EXPLANATION_CHARS),
                ("action", &f.action, limits::MAX_ACTION_CHARS),
            ] {
                for lang in Lang::ALL {
                    let s = loc.get(lang);
                    let n = s.chars().count();
                    if s.trim().is_empty() {
                        bad(format!("{label}.{} is empty", lang.code()));
                    } else if n > max {
                        bad(format!("{label}.{} is {n} chars (max {max})", lang.code()));
                    }
                }
                if !has_script(&loc.hi, '\u{0900}'..='\u{097F}') {
                    bad(format!("{label}.hi is not in Devanagari"));
                }
                if !has_script(&loc.ml, '\u{0D00}'..='\u{0D7F}') {
                    bad(format!("{label}.ml is not in Malayalam script"));
                }
            }

            let texts = std::iter::once(&f.impersonates)
                .chain(&f.phrases)
                .chain(&f.regex)
                .chain(&f.sender_patterns)
                .chain(
                    [&f.name, &f.explanation, &f.action]
                        .into_iter()
                        .flat_map(|l| [&l.en, &l.hi, &l.ml]),
                );
            for t in texts {
                if let Some(problem) = hygiene(t) {
                    bad(format!("{problem}: {t:?}"));
                }
            }
        }

        for lang in Lang::ALL {
            let tokens = estimate_tokens(&self.prompt_projection(lang));
            if tokens > limits::PROMPT_TOKEN_BUDGET {
                issues.push(top(format!(
                    "{} prompt projection is ~{tokens} tokens (budget {})",
                    lang.code(),
                    limits::PROMPT_TOKEN_BUDGET
                )));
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
    /// family. Phrases and regexes stay in the deterministic scan.
    pub fn prompt_projection(&self, lang: Lang) -> String {
        let mut out = String::new();
        for f in &self.families {
            let asks: Vec<&str> = f.asks_for.iter().map(|a| a.code()).collect();
            out.push_str(&format!(
                "{} | {} | {} | asks: {} | {}\n",
                f.id,
                f.name.get(lang),
                f.impersonates,
                asks.join(","),
                f.explanation.get(lang)
            ));
        }
        out
    }
}

/// Conservative token estimate: ~4 chars/token for ASCII, ~2 for Indic
/// scripts (which tokenize much worse).
pub fn estimate_tokens(s: &str) -> usize {
    let (ascii, other): (usize, usize) =
        s.chars().fold(
            (0, 0),
            |(a, o), c| if c.is_ascii() { (a + 1, o) } else { (a, o + 1) },
        );
    ascii.div_ceil(4) + other.div_ceil(2)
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

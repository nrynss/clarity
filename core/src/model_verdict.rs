//! The verdict contract: what the model answers, and whether to trust it.
//!
//! The model answers one JSON object (documented, with its JSON Schema, in
//! `docs/verdict.md`):
//!
//! ```json
//! {"verdict": "ASK", "family": "kyc-block", "reason": "Asks to update KYC through a link.", "lang": "en"}
//! ```
//!
//! * `verdict`: `FAKE`, `ASK` or `REAL`.
//! * `family`: a family id from the loaded definitions, or the string
//!   [`NO_FAMILY`] (`"none"`). Never a family with `REAL`.
//! * `reason`: one line, 1 to [`MAX_REASON_CHARS`] characters, no control
//!   characters.
//! * `lang`: the language the prompt asked for (`en` until P9).
//!
//! Every field is required and no other field is allowed. The object may
//! come bare or inside a Markdown code fence, opened or closed or both (see
//! [`parse`]), the form the on-device model answers in; the fence is
//! presentation and never a reason to reject. [`parse`] is strict about
//! everything else: anything else is a [`Rejection`], and a rejected answer is treated
//! as no answer at all ([`finalize`] calls `Assessment::finalize(None)`),
//! never as REAL. An accepted answer goes through the same
//! `Assessment::finalize`, so the safety invariant ([`crate::invariant::enforce`])
//! always has the last word: the model can only move a verdict towards
//! suspicion.

use serde::{Deserialize, Serialize};

use crate::definitions::Compiled;
use crate::engine::Assessment;
use crate::verdict::{Lang, Verdict};

/// The `family` value that means "no family".
///
/// A string rather than `null`: a required string is expressed the same way
/// by a Kotlin `@Generable` class on the device path and by a JSON Schema on
/// the cloud path, where nullable fields are not. Family ids are kebab-case
/// names of scams, so `none` is never one.
pub const NO_FAMILY: &str = "none";

/// Longest accepted `reason`, in characters (Unicode scalar values). One line
/// on the verdict screen; about 46 estimated tokens in English, so a whole
/// answer stays far under the output reserve
/// ([`crate::prompt::budget::OUTPUT_TOKENS`]).
pub const MAX_REASON_CHARS: usize = 160;

/// Longest raw answer [`parse`] will look at, in bytes. A valid answer is
/// under 400 bytes even with a Malayalam reason; anything far longer is not
/// an answer to this prompt.
pub const MAX_ANSWER_BYTES: usize = 2048;

/// The answer's JSON Schema (draft 2020-12). `docs/verdict.md` carries the
/// same object; a test keeps them equal.
///
/// The device path cannot take this schema (T0.4: on-device structured
/// output needs a Kotlin `@Generable` class) and ignores string lengths; the
/// cloud path may. Either way [`parse`] enforces every rule itself.
pub const JSON_SCHEMA: &str = r#"{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "ModelVerdict",
  "type": "object",
  "properties": {
    "verdict": { "type": "string", "enum": ["FAKE", "ASK", "REAL"] },
    "family": { "type": "string", "minLength": 1, "maxLength": 48 },
    "reason": { "type": "string", "minLength": 1, "maxLength": 160 },
    "lang": { "type": "string", "enum": ["en", "hi", "ml"] }
  },
  "required": ["verdict", "family", "reason", "lang"],
  "additionalProperties": false
}"#;

/// The answer exactly as it travels: every field required, nothing else.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    verdict: Verdict,
    family: String,
    reason: String,
    lang: Lang,
}

/// A model answer that passed every check in [`parse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelVerdict {
    pub verdict: Verdict,
    /// A family id present in the loaded definitions; `None` for
    /// [`NO_FAMILY`]. Always `None` when `verdict` is REAL.
    pub family: Option<String>,
    pub reason: String,
    pub lang: Lang,
}

/// Why an answer was rejected. Carries no text from the answer: the answer
/// may echo the message, which must not reach a log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    /// Longer than [`MAX_ANSWER_BYTES`].
    TooLong,
    /// Not exactly one JSON object of the contract's shape, bare or in a
    /// Markdown fence: bad JSON (a missing `}` included, which is never
    /// repaired), leading or trailing non-JSON text (text outside the fence
    /// included), two objects, two fences, a fence marker inside the object,
    /// a missing, extra or duplicate field, a wrong type, or a verdict or language outside its
    /// enum.
    Malformed,
    /// `family` is neither [`NO_FAMILY`] nor an id in the loaded definitions.
    UnknownFamily,
    /// `lang` is not the language the prompt asked for.
    WrongLang,
    /// `reason` is empty or only whitespace.
    EmptyReason,
    /// `reason` is over [`MAX_REASON_CHARS`].
    ReasonTooLong,
    /// `reason` contains a line break or another control character.
    ReasonNotOneLine,
    /// A family id given with REAL: a scam family and "safe" contradict.
    FamilyWithReal,
}

/// The Markdown code fence marker.
const FENCE: &str = "```";

/// The JSON text of an answer, with any Markdown fence around it taken off.
///
/// The fence is presentation, not content (T5.3e). An opening fence line
/// (```` ``` ```` with any tag or none, any case, optionally spaced from it,
/// and nothing else on the line) and a closing fence line (```` ``` ```` on a
/// line of its own) are each optional, and whitespace around everything is
/// fine. Anything else is left in place for `serde_json` to reject: text
/// before or after the object, text on a fence line, a second fence. Returns
/// `None` when what is left still holds a fence marker (two fences, a
/// fence inside the object) or an opening fence has no line after it.
///
/// Nothing about the object is checked here, and nothing is repaired: that
/// is `serde_json`'s and [`parse`]'s job.
fn unfenced(raw: &str) -> Option<&str> {
    let mut s = raw.trim();
    if let Some(after) = s.strip_prefix(FENCE) {
        let (tag, rest) = after.split_once('\n')?;
        let tag = tag.trim();
        if !tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '.' | '#'))
        {
            return None;
        }
        s = rest;
    }
    if let Some(before) = s.trim_end().strip_suffix(FENCE)
        && before.trim_end_matches([' ', '\t']).ends_with('\n')
    {
        s = before;
    }
    if s.contains(FENCE) {
        return None;
    }
    Some(s)
}

/// Parse and check a raw model answer.
///
/// The answer is one JSON object, with or without a Markdown fence around
/// it (see [`unfenced`]; whitespace around everything is fine); every check
/// below applies to the object either way. The [`MAX_ANSWER_BYTES`] cap counts the
/// raw text as received, fence included.
///
/// `defs` are the definitions the prompt was built from (`None` when none
/// are loaded: then only [`NO_FAMILY`] is accepted). `lang` is the
/// language the prompt asked for ([`crate::prompt::Prompt::lang`]).
pub fn parse(raw: &str, defs: Option<&Compiled>, lang: Lang) -> Result<ModelVerdict, Rejection> {
    if raw.len() > MAX_ANSWER_BYTES {
        return Err(Rejection::TooLong);
    }
    let json = unfenced(raw).ok_or(Rejection::Malformed)?;
    let w: Wire = serde_json::from_str(json).map_err(|_| Rejection::Malformed)?;
    if w.lang != lang {
        return Err(Rejection::WrongLang);
    }
    let family = if w.family == NO_FAMILY {
        None
    } else if defs.is_some_and(|d| d.family(&w.family).is_some()) {
        Some(w.family)
    } else {
        return Err(Rejection::UnknownFamily);
    };
    if w.verdict == Verdict::Real && family.is_some() {
        return Err(Rejection::FamilyWithReal);
    }
    if w.reason.trim().is_empty() {
        return Err(Rejection::EmptyReason);
    }
    if w.reason.chars().count() > MAX_REASON_CHARS {
        return Err(Rejection::ReasonTooLong);
    }
    if w.reason.chars().any(char::is_control) {
        return Err(Rejection::ReasonNotOneLine);
    }
    Ok(ModelVerdict {
        verdict: w.verdict,
        family,
        reason: w.reason,
        lang: w.lang,
    })
}

/// The final verdict for a message the model was asked about, and what
/// became of the answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finalized {
    /// Always the output of `Assessment::finalize`, so always through the
    /// safety invariant.
    pub verdict: Verdict,
    /// The accepted answer, if there was one.
    pub answer: Option<ModelVerdict>,
    /// Why the answer was rejected, if it was. `None` with `answer: None`
    /// means no answer came back.
    pub rejection: Option<Rejection>,
}

/// Turn a raw model answer (or `None` when the call failed, was refused or
/// was never made) into the final verdict.
///
/// A rejected answer is no answer: `assessment.finalize(None)`. An accepted
/// one is `assessment.finalize(Some(verdict))`. There is no other path.
pub fn finalize(
    assessment: &Assessment,
    raw: Option<&str>,
    defs: Option<&Compiled>,
    lang: Lang,
) -> Finalized {
    let parsed = raw.map(|r| parse(r, defs, lang));
    match parsed {
        Some(Ok(answer)) => Finalized {
            verdict: assessment.finalize(Some(answer.verdict)),
            answer: Some(answer),
            rejection: None,
        },
        Some(Err(rejection)) => Finalized {
            verdict: assessment.finalize(None),
            answer: None,
            rejection: Some(rejection),
        },
        None => Finalized {
            verdict: assessment.finalize(None),
            answer: None,
            rejection: None,
        },
    }
}

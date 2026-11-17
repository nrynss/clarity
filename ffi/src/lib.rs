//! clarity-ffi — the uniffi surface over [`clarity_core`] for Kotlin.
//!
//! No logic lives here beyond type conversion: every function delegates to
//! clarity-core, and every type mirrors a core type under the name the
//! contract froze (`Verdict`, `Stage`, `Reason`, `Signals`, `Hit`, …). The
//! safety invariant stays inside the core — this layer cannot bypass it
//! because it never computes a verdict itself.
//!
//! The surface is the T1 pipeline: load definitions (from a file or from the
//! JSON string Remote Config delivers), load the personal allowlist, `assess`
//! one message, `finalize` with the model's optional answer, `redact` before
//! anything leaves the device. T4.2 adds T3.1's verdict contract: assemble the
//! prompt (`assemble_prompt`), parse and finalize a raw answer
//! (`parse_model_verdict`, `finalize_model_verdict`), and the answer's JSON
//! Schema (`verdict_json_schema`). Every one of them delegates to the core.
//! T5.3 adds the two answer reserves the app configures as `maxOutputTokens`
//! (`output_tokens` on the device, `cloud_output_reserve` in the cloud), read
//! from `prompt::budget` so Kotlin never carries the numbers itself.
//!
//! Version pins and the build steps for the Android `arm64-v8a` library are
//! in `dev-diary/research/firebase.md` section 8 and `ffi/README.md`.

use std::sync::Arc;

use clarity_core::allowlist::SenderKey as CoreSenderKey;
use clarity_core::definitions::{Hit as CoreHit, LoadError, Severity as CoreSeverity};
use clarity_core::engine::{Reason as CoreReason, Stage as CoreStage};
use clarity_core::model_verdict::{
    Finalized as CoreFinalized, ModelVerdict as CoreModelVerdict, Rejection as CoreRejection,
};
use clarity_core::prompt::{
    InferencePath as CoreInferencePath, Prompt as CorePrompt, PromptError, budget,
};
use clarity_core::verdict::Lang as CoreLang;
use clarity_core::{
    Allowlist as CoreAllowlist, Assessment as CoreAssessment, Compiled as CoreCompiled,
    Definitions, Message, Signals as CoreSignals, Verdict as CoreVerdict,
};

// ---- mirrored enums ---------------------------------------------------------

/// Three-way verdict, in suspicion order. Mirrors `clarity_core::Verdict`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Verdict {
    Real,
    Ask,
    Fake,
}

/// Whether the model stage is still needed. Mirrors `clarity_core::engine::Stage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Stage {
    Settled,
    NeedsModel,
}

/// Why the floor verdict is what it is. Mirrors
/// `clarity_core::engine::Reason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Reason {
    DefinitionMatch,
    WeakDefinitionMatch,
    RiskSignals,
    Allowlisted,
    Caution,
    Benign,
}

/// How much a family match counts. Mirrors
/// `clarity_core::definitions::Severity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Severity {
    Low,
    Medium,
    High,
}

/// The allowlist entry a sender matched. Mirrors
/// `clarity_core::allowlist::SenderKey`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SenderKey {
    /// Last ten digits of a phone number.
    Phone { key: String },
    /// Uppercase SMS header without operator prefix or category suffix.
    Header { key: String },
}

// ---- mirrored records -------------------------------------------------------

/// What the message asks for, as far as the deterministic lexicon can tell.
/// Mirrors `clarity_core::Signals`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct Signals {
    pub money: bool,
    pub otp: bool,
    pub credentials: bool,
    pub urgency: bool,
    pub link: bool,
    pub phone_number: bool,
}

/// A matched family with the evidence that matched. Mirrors
/// `clarity_core::definitions::Hit`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Hit {
    pub family: String,
    pub severity: Severity,
    pub evidence: Vec<String>,
}

// ---- verdict contract (T3.1, mirrored for T4.2) ------------------------------

/// The language a prompt is written in and an answer must carry. Mirrors
/// `clarity_core::verdict::Lang`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Lang {
    En,
    Hi,
    Ml,
}

/// Where the model call may be answered. Mirrors
/// `clarity_core::prompt::InferencePath`. `Cloud` redacts the message;
/// `OnDevice` sends it as received and is only for `ONLY_ON_DEVICE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum InferencePath {
    OnDevice,
    Cloud,
}

/// Why a model answer was rejected. Mirrors `clarity_core::model_verdict::Rejection`.
/// It carries no text from the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Rejection {
    TooLong,
    Malformed,
    UnknownFamily,
    WrongLang,
    EmptyReason,
    ReasonTooLong,
    ReasonNotOneLine,
    FamilyWithReal,
}

/// A model answer that passed every check. Mirrors
/// `clarity_core::model_verdict::ModelVerdict`; `family` is `None` for
/// `"none"`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModelVerdict {
    pub verdict: Verdict,
    pub family: Option<String>,
    pub reason: String,
    pub lang: Lang,
}

/// An assembled prompt. Mirrors `clarity_core::prompt::Prompt`. Token counts
/// are estimates in `estimate_tokens` units.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Prompt {
    pub text: String,
    pub lang: Lang,
    pub path: InferencePath,
    pub estimated_tokens: u64,
    pub truncated: bool,
    pub message_share: u64,
}

/// The result of checking a model answer. Mirrors
/// `clarity_core::model_verdict::Finalized`. `verdict` is always the output
/// of the safety invariant; `answer` and `rejection` are both `None` when no
/// answer came back at all.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Finalized {
    pub verdict: Verdict,
    pub answer: Option<ModelVerdict>,
    pub rejection: Option<Rejection>,
}

// ---- conversions ------------------------------------------------------------

impl From<CoreVerdict> for Verdict {
    fn from(v: CoreVerdict) -> Self {
        match v {
            CoreVerdict::Real => Verdict::Real,
            CoreVerdict::Ask => Verdict::Ask,
            CoreVerdict::Fake => Verdict::Fake,
        }
    }
}

impl From<Verdict> for CoreVerdict {
    fn from(v: Verdict) -> Self {
        match v {
            Verdict::Real => CoreVerdict::Real,
            Verdict::Ask => CoreVerdict::Ask,
            Verdict::Fake => CoreVerdict::Fake,
        }
    }
}

impl From<CoreStage> for Stage {
    fn from(s: CoreStage) -> Self {
        match s {
            CoreStage::Settled => Stage::Settled,
            CoreStage::NeedsModel => Stage::NeedsModel,
        }
    }
}

impl From<CoreReason> for Reason {
    fn from(r: CoreReason) -> Self {
        match r {
            CoreReason::DefinitionMatch => Reason::DefinitionMatch,
            CoreReason::WeakDefinitionMatch => Reason::WeakDefinitionMatch,
            CoreReason::RiskSignals => Reason::RiskSignals,
            CoreReason::Allowlisted => Reason::Allowlisted,
            CoreReason::Caution => Reason::Caution,
            CoreReason::Benign => Reason::Benign,
        }
    }
}

impl From<CoreSeverity> for Severity {
    fn from(s: CoreSeverity) -> Self {
        match s {
            CoreSeverity::Low => Severity::Low,
            CoreSeverity::Medium => Severity::Medium,
            CoreSeverity::High => Severity::High,
        }
    }
}

impl From<CoreSenderKey> for SenderKey {
    fn from(k: CoreSenderKey) -> Self {
        match k {
            CoreSenderKey::Phone(key) => SenderKey::Phone { key },
            CoreSenderKey::Header(key) => SenderKey::Header { key },
        }
    }
}

impl From<CoreSignals> for Signals {
    fn from(s: CoreSignals) -> Self {
        Signals {
            money: s.money,
            otp: s.otp,
            credentials: s.credentials,
            urgency: s.urgency,
            link: s.link,
            phone_number: s.phone_number,
        }
    }
}

impl From<CoreHit> for Hit {
    fn from(h: CoreHit) -> Self {
        Hit {
            family: h.family,
            severity: h.severity.into(),
            evidence: h.evidence,
        }
    }
}

impl From<Lang> for CoreLang {
    fn from(l: Lang) -> Self {
        match l {
            Lang::En => CoreLang::En,
            Lang::Hi => CoreLang::Hi,
            Lang::Ml => CoreLang::Ml,
        }
    }
}

impl From<CoreLang> for Lang {
    fn from(l: CoreLang) -> Self {
        match l {
            CoreLang::En => Lang::En,
            CoreLang::Hi => Lang::Hi,
            CoreLang::Ml => Lang::Ml,
        }
    }
}

impl From<InferencePath> for CoreInferencePath {
    fn from(p: InferencePath) -> Self {
        match p {
            InferencePath::OnDevice => CoreInferencePath::OnDevice,
            InferencePath::Cloud => CoreInferencePath::Cloud,
        }
    }
}

impl From<CoreRejection> for Rejection {
    fn from(r: CoreRejection) -> Self {
        match r {
            CoreRejection::TooLong => Rejection::TooLong,
            CoreRejection::Malformed => Rejection::Malformed,
            CoreRejection::UnknownFamily => Rejection::UnknownFamily,
            CoreRejection::WrongLang => Rejection::WrongLang,
            CoreRejection::EmptyReason => Rejection::EmptyReason,
            CoreRejection::ReasonTooLong => Rejection::ReasonTooLong,
            CoreRejection::ReasonNotOneLine => Rejection::ReasonNotOneLine,
            CoreRejection::FamilyWithReal => Rejection::FamilyWithReal,
        }
    }
}

impl From<CoreModelVerdict> for ModelVerdict {
    fn from(m: CoreModelVerdict) -> Self {
        ModelVerdict {
            verdict: m.verdict.into(),
            family: m.family,
            reason: m.reason,
            lang: m.lang.into(),
        }
    }
}

impl From<CorePrompt> for Prompt {
    fn from(p: CorePrompt) -> Self {
        Prompt {
            text: p.text,
            lang: p.lang.into(),
            path: match p.path {
                CoreInferencePath::OnDevice => InferencePath::OnDevice,
                CoreInferencePath::Cloud => InferencePath::Cloud,
            },
            estimated_tokens: p.estimated_tokens as u64,
            truncated: p.truncated,
            message_share: p.message_share as u64,
        }
    }
}

impl From<CoreFinalized> for Finalized {
    fn from(f: CoreFinalized) -> Self {
        Finalized {
            verdict: f.verdict.into(),
            answer: f.answer.map(Into::into),
            rejection: f.rejection.map(Into::into),
        }
    }
}

// ---- errors -----------------------------------------------------------------

/// Loading definitions or the allowlist failed. Mirrors
/// `clarity_core::definitions::LoadError` (the allowlist reuses `Json`).
#[derive(Debug, uniffi::Error)]
pub enum ClarityFfiError {
    Io { detail: String },
    Json { detail: String },
    Invalid { issues: Vec<String> },
}

impl From<LoadError> for ClarityFfiError {
    fn from(e: LoadError) -> Self {
        match e {
            LoadError::Io(e) => ClarityFfiError::Io {
                detail: e.to_string(),
            },
            LoadError::Json(e) => ClarityFfiError::Json {
                detail: e.to_string(),
            },
            LoadError::Invalid(issues) => ClarityFfiError::Invalid {
                issues: issues.iter().map(|i| i.to_string()).collect(),
            },
        }
    }
}

impl std::fmt::Display for ClarityFfiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClarityFfiError::Io { detail } => write!(f, "read failed: {detail}"),
            ClarityFfiError::Json { detail } => write!(f, "not valid JSON: {detail}"),
            ClarityFfiError::Invalid { issues } => {
                write!(f, "{} validation issue(s):", issues.len())?;
                for i in issues {
                    write!(f, "\n  - {i}")?;
                }
                Ok(())
            }
        }
    }
}

/// The model answer was rejected by `parse_model_verdict`. Carries the kind
/// only, never text from the answer. The kind is `Rejection`.
#[derive(Debug, uniffi::Error)]
pub enum ModelAnswerError {
    Rejected { rejection: Rejection },
}

impl std::fmt::Display for ModelAnswerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ModelAnswerError::Rejected { rejection } => {
                write!(f, "model answer rejected: {rejection:?}")
            }
        }
    }
}

/// The prompt could not be built. Mirrors `clarity_core::prompt::PromptError`:
/// when this happens the caller makes no model call and uses `finalize(None)`.
#[derive(Debug, uniffi::Error)]
pub enum ClarityPromptError {
    OverBudget { fixed_tokens: u64 },
}

impl From<PromptError> for ClarityPromptError {
    fn from(e: PromptError) -> Self {
        match e {
            PromptError::OverBudget { fixed_tokens } => ClarityPromptError::OverBudget {
                fixed_tokens: fixed_tokens as u64,
            },
        }
    }
}

impl std::fmt::Display for ClarityPromptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClarityPromptError::OverBudget { fixed_tokens } => write!(
                f,
                "the prompt without its message is ~{fixed_tokens} tokens; no room is left for the message"
            ),
        }
    }
}

// ---- object handles ---------------------------------------------------------

/// Validated, compiled definitions, ready to scan with. Built once at start-up
/// (or on a Remote Config update) and shared by every `assess` call.
#[derive(uniffi::Object)]
pub struct CompiledDefinitions {
    inner: CoreCompiled,
}

#[uniffi::export]
impl CompiledDefinitions {
    /// Read, parse, validate and compile a definitions JSON file. Rejects
    /// exactly what the lab gate rejects, so a pack the lab would not ship
    /// can never be loaded on a device.
    #[uniffi::constructor]
    pub fn load(path: String) -> Result<Self, ClarityFfiError> {
        Ok(CompiledDefinitions {
            inner: Definitions::load(&path)?,
        })
    }

    /// Same, from the JSON string itself (the Remote Config payload).
    #[uniffi::constructor]
    pub fn from_json(json: String) -> Result<Self, ClarityFfiError> {
        let defs = Definitions::from_json(&json)?;
        Ok(CompiledDefinitions {
            inner: defs.compile()?,
        })
    }

    /// The version this pack declares in its own JSON (`Definitions.version`),
    /// not the Remote Config delivery marker, which can name a different number.
    /// A report records this so the brain gates against the pack that actually
    /// assessed the message.
    pub fn version(&self) -> u32 {
        self.inner.definitions().version
    }
}

/// The personal allowlist: bank sender headers and real contacts' numbers.
#[derive(uniffi::Object)]
pub struct Allowlist {
    inner: CoreAllowlist,
}

#[uniffi::export]
impl Allowlist {
    /// Parse the allowlist from its JSON form (`{"senders": […], "contacts":
    /// […]}`). Rejects unknown fields, like the core loader.
    #[uniffi::constructor]
    pub fn from_json(json: String) -> Result<Self, ClarityFfiError> {
        serde_json::from_str(&json)
            .map(|inner| Allowlist { inner })
            .map_err(|e| ClarityFfiError::Json {
                detail: e.to_string(),
            })
    }
}

/// One message's assessment: the floor verdict, the routing decision, the
/// evidence. Held as a handle so `finalize` can be called once the model has
/// answered (or failed to).
#[derive(uniffi::Object)]
pub struct Assessment {
    inner: CoreAssessment,
}

#[uniffi::export]
impl Assessment {
    /// The floor verdict: what the deterministic engine already knows.
    pub fn floor(&self) -> Verdict {
        self.inner.floor.into()
    }

    /// Whether the model stage is still needed.
    pub fn stage(&self) -> Stage {
        self.inner.stage.into()
    }

    /// Why the floor verdict is what it is.
    pub fn reason(&self) -> Reason {
        self.inner.reason.into()
    }

    /// The families that matched, strongest first, with their evidence.
    pub fn hits(&self) -> Vec<Hit> {
        self.inner.hits.iter().cloned().map(Into::into).collect()
    }

    /// The risk and caution signals the lexicon found.
    pub fn signals(&self) -> Signals {
        self.inner.signals.into()
    }

    /// The allowlist entry the sender matched, if any.
    pub fn allowlisted(&self) -> Option<SenderKey> {
        self.inner.allowlisted.clone().map(Into::into)
    }

    /// Final verdict given the model's opinion (or `None` if it was not asked
    /// or failed). Always goes through the safety invariant inside the core:
    /// the result is never less suspicious than the floor or than the model's
    /// answer, and never REAL with a risk signal.
    pub fn finalize(&self, model: Option<Verdict>) -> Verdict {
        self.inner.finalize(model.map(Into::into)).into()
    }
}

// ---- free functions ---------------------------------------------------------

/// Assess one message: run the whole deterministic pipeline (normalize,
/// signals, allowlist, signature scan, routing). `defs` may be `None` (no
/// definitions loaded yet); `sender` may be `None` (pasted text, a forward
/// with no sender, or a skipped contact picker).
#[uniffi::export]
pub fn assess(
    defs: Option<Arc<CompiledDefinitions>>,
    allowlist: Arc<Allowlist>,
    text: String,
    sender: Option<String>,
) -> Arc<Assessment> {
    let msg = Message {
        text: &text,
        sender: sender.as_deref(),
    };
    let a = clarity_core::assess(defs.as_deref().map(|d| &d.inner), &allowlist.inner, msg);
    Arc::new(Assessment { inner: a })
}

/// Deterministic on-device redaction, run before any text leaves the device
/// (a model call in the cloud, or a consented submission to the brain).
/// Idempotent: redacting twice changes nothing.
#[uniffi::export]
pub fn redact(text: String) -> String {
    clarity_core::redact(&text)
}

/// Build the one prompt the model is asked for a message the engine routed to
/// the model. `text` is the message as received (the text `assess` saw);
/// `assessment` is what `assess` returned for it, and `defs` the definitions
/// it used. On `InferencePath::Cloud` the message is redacted first, so any
/// call that can reach the cloud must pass `Cloud`.
#[uniffi::export]
pub fn assemble_prompt(
    defs: Option<Arc<CompiledDefinitions>>,
    assessment: Arc<Assessment>,
    text: String,
    path: InferencePath,
) -> Result<Prompt, ClarityPromptError> {
    clarity_core::prompt::assemble(
        defs.as_deref().map(|d| &d.inner),
        &assessment.inner,
        &text,
        path.into(),
    )
    .map(Into::into)
    .map_err(Into::into)
}

/// Parse and check one raw model answer. `defs` are the definitions the
/// prompt was built from (`None` when none are loaded); `lang` is the
/// prompt's language (`Prompt.lang`). A rejection carries no text from the
/// answer. Does not finalize: use `finalize_model_verdict` for the verdict.
#[uniffi::export]
pub fn parse_model_verdict(
    raw: String,
    defs: Option<Arc<CompiledDefinitions>>,
    lang: Lang,
) -> Result<ModelVerdict, ModelAnswerError> {
    clarity_core::model_verdict::parse(&raw, defs.as_deref().map(|d| &d.inner), lang.into())
        .map(Into::into)
        .map_err(|r| ModelAnswerError::Rejected {
            rejection: r.into(),
        })
}

/// The final verdict for a message the model was asked about. `raw` is the
/// model's answer text, or `None` when the call failed, was refused or was
/// never made. A rejected answer is treated as no answer; an accepted one is
/// given to the safety invariant, which always has the last word. The
/// returned `Finalized` carries the accepted answer, or the rejection kind.
#[uniffi::export]
pub fn finalize_model_verdict(
    assessment: Arc<Assessment>,
    raw: Option<String>,
    defs: Option<Arc<CompiledDefinitions>>,
    lang: Lang,
) -> Finalized {
    clarity_core::model_verdict::finalize(
        &assessment.inner,
        raw.as_deref(),
        defs.as_deref().map(|d| &d.inner),
        lang.into(),
    )
    .into()
}

/// The verdict answer's JSON Schema (draft 2020-12), as `docs/verdict.md`
/// carries it. Pass it as the structured-output schema on the cloud path.
#[uniffi::export]
pub fn verdict_json_schema() -> String {
    clarity_core::model_verdict::JSON_SCHEMA.to_string()
}

// Both reserves are small constants; the casts below cannot truncate.
const _: () = assert!(budget::OUTPUT_TOKENS <= u32::MAX as usize);
const _: () = assert!(budget::CLOUD_OUTPUT_RESERVE <= u32::MAX as usize);

/// `prompt::budget::OUTPUT_TOKENS`: the answer reserve on the on-device path,
/// and the `maxOutputTokens` to configure there (`docs/verdict.md`, "Budget").
#[uniffi::export]
pub fn output_tokens() -> u32 {
    budget::OUTPUT_TOKENS as u32
}

/// `prompt::budget::CLOUD_OUTPUT_RESERVE`: the answer reserve on the cloud
/// path, thinking included, and the cloud `maxOutputTokens`
/// (`docs/verdict.md`, "On the cloud path").
#[uniffi::export]
pub fn cloud_output_reserve() -> u32 {
    budget::CLOUD_OUTPUT_RESERVE as u32
}

uniffi::setup_scaffolding!();

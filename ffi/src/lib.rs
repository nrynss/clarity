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
//! anything leaves the device. T4.2 adds T3.1's prompt assembly and verdict
//! validation; nothing here should have to change for that.
//!
//! Version pins and the build steps for the Android `arm64-v8a` library are
//! in `dev-diary/research/firebase.md` section 8 and `ffi/README.md`.

use std::sync::Arc;

use clarity_core::allowlist::SenderKey as CoreSenderKey;
use clarity_core::definitions::{Hit as CoreHit, LoadError, Severity as CoreSeverity};
use clarity_core::engine::{Reason as CoreReason, Stage as CoreStage};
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

// ---- errors -----------------------------------------------------------------

/// Loading definitions or the allowlist failed. Mirrors
/// `clarity_core::definitions::LoadError` (the allowlist reuses `Json`).
#[derive(Debug, uniffi::Error)]
pub enum ClarityFfiError {
    Io { message: String },
    Json { message: String },
    Invalid { issues: Vec<String> },
}

impl From<LoadError> for ClarityFfiError {
    fn from(e: LoadError) -> Self {
        match e {
            LoadError::Io(e) => ClarityFfiError::Io {
                message: e.to_string(),
            },
            LoadError::Json(e) => ClarityFfiError::Json {
                message: e.to_string(),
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
            ClarityFfiError::Io { message } => write!(f, "read failed: {message}"),
            ClarityFfiError::Json { message } => write!(f, "not valid JSON: {message}"),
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
                message: e.to_string(),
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

uniffi::setup_scaffolding!();

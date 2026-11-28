//! clarity-wasm — the scan in the browser.
//!
//! [`clarity_core`] compiled to WebAssembly with definitions v2
//! (`definitions/v2.json`) built in, for the docs site's live-scan page. It
//! exposes one function, [`scan`]: a message (and an optional sender) in, the
//! engine's floor result out, as JSON.
//!
//! No logic lives here beyond shaping the output. The verdict, the stage, the
//! families and the signals all come from `clarity_core::assess`, the same
//! entry point the phone reaches through `ffi/`, and the verdict without a
//! model comes from `Assessment::finalize(None)`, which applies the safety
//! invariant (`invariant::enforce`). The browser has no allowlist (nobody's
//! contacts are on a web page), no model and no network: what the page shows
//! is the scan only.
//!
//! Build with `tools/build-wasm.sh`; the output is committed in
//! `site/public/wasm/`.

use std::sync::OnceLock;

use clarity_core::definitions::Severity;
use clarity_core::engine::{Reason, Stage};
use clarity_core::{Allowlist, Compiled, Definitions, Message, Verdict};
use serde::Serialize;
use wasm_bindgen::prelude::wasm_bindgen;

/// Definitions v2, built into the binary.
const DEFINITIONS_V2: &str = include_str!("../../definitions/v2.json");

fn definitions() -> &'static Compiled {
    static DEFS: OnceLock<Compiled> = OnceLock::new();
    DEFS.get_or_init(|| {
        Definitions::from_json(DEFINITIONS_V2)
            .and_then(Definitions::compile)
            .expect("the bundled definitions v2 load (pinned by the crate's tests)")
    })
}

fn no_allowlist() -> &'static Allowlist {
    static EMPTY: OnceLock<Allowlist> = OnceLock::new();
    EMPTY.get_or_init(Allowlist::default)
}

/// One matched family, with the words that matched it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FamilyMatch {
    /// The family id in the definitions (`courier-fee`, …).
    pub id: String,
    /// The family's English name.
    pub name: String,
    pub severity: Severity,
    /// The phrases and patterns that matched, as the engine found them in
    /// the normalised text.
    pub words: Vec<String>,
    /// Why this kind of message is a scam (English).
    pub explanation: String,
    /// What to do (English).
    pub action: String,
}

/// The engine's floor result for one message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScanResult {
    /// The floor verdict: what the deterministic engine already knows.
    pub floor: Verdict,
    /// `settled` (no model needed) or `needs_model`.
    pub stage: Stage,
    /// Why the floor is what it is.
    pub reason: Reason,
    /// The verdict if no model answers: `Assessment::finalize(None)`, through
    /// the safety invariant.
    pub without_model: Verdict,
    /// The strongest matched family, if any (the first of `hits`).
    pub family: Option<FamilyMatch>,
    /// Every matched family, strongest first.
    pub hits: Vec<FamilyMatch>,
    /// The signals the lexicon found: `money`, `otp`, `credentials`,
    /// `urgency`, `link`, `phone_number`.
    pub signals: Vec<&'static str>,
    /// Whether any risk signal (money, OTP, credentials, urgency) is present.
    /// When it is, the safety invariant means the verdict can never be REAL.
    pub risk: bool,
    /// The version of the bundled definitions.
    pub definitions_version: u32,
}

/// Scan one message with the bundled definitions and no allowlist. This is
/// the Rust form of [`scan`]; both call `clarity_core::assess`.
pub fn scan_message(text: &str, sender: Option<&str>) -> ScanResult {
    let defs = definitions();
    let a = clarity_core::assess(Some(defs), no_allowlist(), Message { text, sender });
    let hits: Vec<FamilyMatch> = a
        .hits
        .iter()
        .map(|h| {
            let fam = defs.family(&h.family);
            FamilyMatch {
                id: h.family.clone(),
                name: fam.map(|f| f.name.en.clone()).unwrap_or_default(),
                severity: h.severity,
                words: h.evidence.clone(),
                explanation: fam.map(|f| f.explanation.en.clone()).unwrap_or_default(),
                action: fam.map(|f| f.action.en.clone()).unwrap_or_default(),
            }
        })
        .collect();
    ScanResult {
        floor: a.floor,
        stage: a.stage,
        reason: a.reason,
        without_model: a.finalize(None),
        family: hits.first().cloned(),
        hits,
        signals: a.signals.names(),
        risk: a.signals.any_risk(),
        definitions_version: defs.definitions().version,
    }
}

/// Scan one message in the browser. `text` is the message; `sender` is an
/// optional sender (a number or an SMS header); a blank one counts as none.
/// Returns the [`ScanResult`] as a JSON string.
#[wasm_bindgen]
pub fn scan(text: &str, sender: Option<String>) -> String {
    let sender = sender.as_deref().filter(|s| !s.trim().is_empty());
    serde_json::to_string(&scan_message(text, sender)).expect("a ScanResult always serialises")
}

/// The version of the bundled definitions.
#[wasm_bindgen]
pub fn definitions_version() -> u32 {
    definitions().definitions().version
}

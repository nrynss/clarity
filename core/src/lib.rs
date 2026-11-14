//! clarity-core — Clarity's deterministic engine.
//!
//! Pure Rust, no network, no platform code. Shared by the lab (which writes
//! definitions), the phone (which applies them) and optionally the browser.
//!
//! Pipeline for one message:
//!
//! 1. [`normalize`] the text (NFC, lowercase, zero-width chars stripped).
//! 2. [`signals::detect`] the risk signals (money, OTP, credentials, urgency)
//!    from a built-in lexicon that definitions can never weaken.
//! 3. [`allowlist`] match on the sender.
//! 4. [`definitions`] signature scan.
//! 5. [`engine::assess`] turns that into a floor verdict and says whether the
//!    model stage is needed.
//! 6. [`invariant::enforce`] combines the floor with the model's opinion. The
//!    model can only move a verdict towards suspicion, never towards safe.
//!
//! [`redact`] strips links' paths and queries, OTPs, account and phone
//! numbers, e-mail and UPI ids, masked accounts and spelled-out digits before
//! anything leaves the device. It never promises to remove names or
//! addresses.

pub mod allowlist;
pub mod brands;
pub mod definitions;
pub mod engine;
pub mod gate;
pub mod invariant;
pub mod model_verdict;
pub mod normalize;
pub mod prompt;
pub mod redact;
pub mod signals;
pub mod testset;
pub mod verdict;

pub use allowlist::Allowlist;
pub use definitions::{Compiled, Definitions};
pub use engine::{Assessment, Message, assess};
pub use invariant::enforce;
pub use model_verdict::{ModelVerdict, Rejection};
pub use normalize::normalize;
pub use prompt::{InferencePath, Prompt};
pub use redact::redact;
pub use signals::Signals;
pub use verdict::{Lang, Verdict};

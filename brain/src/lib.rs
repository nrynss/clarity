//! clarity-brain: the hosted service that turns consented, redacted
//! submissions from phones into the next definitions version.
//!
//! One run ([`run::run_once`]):
//!
//! 1. read new submissions through a [`submission::SubmissionStore`], check
//!    each against the input contract and redact it again;
//! 2. triage them into clusters through a [`triage::Triage`] (T6.3);
//! 3. distil the clusters against the published definitions through a
//!    [`distiller::Distiller`], built on `clarity-lab`'s request path;
//! 4. wrap the families and gate them with `clarity-core`;
//! 5. publish a passing version through a [`publish::Publisher`] (T6.4);
//! 6. record everything through a [`record::RunRecorder`].
//!
//! A per-run [`spend::SpendGuard`] checks the lab's worst case before every
//! model call. Configuration is [`config::Config`], from the environment.
//! `docs/brain.md` is the reference.

pub mod candidate;
pub mod compare;
pub mod config;
pub mod distiller;
pub mod dry;
pub mod identity;
pub mod merge;
pub mod publish;
pub mod record;
pub mod removed;
pub mod run;
#[cfg(test)]
mod sent_tests;
pub mod spend;
pub mod submission;
pub mod triage;

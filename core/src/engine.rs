//! The engine: one message in, a floor verdict and a routing decision out.
//!
//! | Situation                                    | Floor | Stage      |
//! |----------------------------------------------|-------|------------|
//! | medium/high family hit                       | FAKE  | settled    |
//! | low family hit                               | ASK   | model      |
//! | risk signal (money/OTP/credentials/urgency)  | ASK   | model      |
//! | allowlisted header or short code, no risk, no link/number | REAL | settled |
//! | allowlisted personal contact, no risk, no link/number     | REAL | model   |
//! | allowlisted sender, link or phone number     | REAL  | model      |
//! | unknown sender, link or phone number         | ASK   | model      |
//! | unknown sender, nothing at all (benign)      | REAL  | model      |
//!
//! A FAKE hit beats the allowlist: a real contact's hijacked account asking
//! for money is still a scam. The model can only raise the floor
//! ([`crate::invariant::enforce`]).
//!
//! Rows are tried in the order of the table, strongest first, and the first
//! that applies wins: a family hit (the strongest severity decides), then a
//! risk signal, then the allowlist, then caution (link or phone number), then
//! benign. So the allowlist rescues only a message with no family hit and no
//! risk signal. It settles REAL only when the message also carries no link
//! or phone number and the match is a header or short code (`senders`): the
//! allowlist proves who the sender appears to be, not that the link is
//! theirs, so a link or number keeps the floor at REAL (the model can only
//! raise it) but still asks the model. A personal contact (a number in
//! `contacts`) is asked even with nothing else in the message: a contact's
//! account can be hijacked and its odd request (gift cards, a changed
//! account) carries no signal (T1.3c). The floor stays REAL and a missing
//! answer leaves it REAL. When the model
//! stage is needed but no answer comes back, [`Assessment::finalize`] returns
//! the floor — except on the benign row, where the floor's REAL says only
//! "nothing suspicious here" and an unchecked unknown message is ASK.

use serde::Serialize;

use crate::allowlist::{AllowSource, Allowlist, SenderKey};
use crate::definitions::{Compiled, Hit, Severity};
use crate::invariant::enforce;
use crate::normalize::normalize;
use crate::signals::{Signals, detect_normalized};
use crate::verdict::Verdict;

#[derive(Debug, Clone, Copy)]
pub struct Message<'a> {
    pub text: &'a str,
    pub sender: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// No model needed.
    Settled,
    /// Ambiguous residue: ask the model, then [`Assessment::finalize`].
    NeedsModel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    DefinitionMatch,
    WeakDefinitionMatch,
    RiskSignals,
    Allowlisted,
    Caution,
    Benign,
}

#[derive(Debug, Clone, Serialize)]
pub struct Assessment {
    pub floor: Verdict,
    pub stage: Stage,
    pub reason: Reason,
    pub hits: Vec<Hit>,
    pub signals: Signals,
    pub allowlisted: Option<SenderKey>,
}

impl Assessment {
    /// Final verdict given the model's opinion (or `None` if it was not asked
    /// or failed). Always goes through the invariant: never less suspicious
    /// than the floor or than the model's answer, and never REAL with a risk
    /// signal.
    ///
    /// With no answer, the floor stands — except on the benign row (unknown
    /// sender, nothing at all): its REAL means only "nothing suspicious", so
    /// an unknown message the model never checked is ASK; REAL needs the
    /// model to have cleared it. An allowlisted sender's REAL is different:
    /// the model is asked only about a link or number and can only raise the
    /// verdict, so a missing answer leaves REAL.
    pub fn finalize(&self, model: Option<Verdict>) -> Verdict {
        let proposed = match model {
            Some(m) => m,
            None if self.stage == Stage::NeedsModel && self.reason == Reason::Benign => {
                Verdict::Ask
            }
            None => self.floor,
        };
        enforce(proposed, self.floor, &self.signals)
    }
}

pub fn assess(defs: Option<&Compiled>, allowlist: &Allowlist, msg: Message<'_>) -> Assessment {
    let norm = normalize(msg.text);
    let signals = detect_normalized(&norm);
    let matched = msg.sender.and_then(|s| allowlist.matches_with_source(s));
    let from_contact = matches!(matched, Some((_, AllowSource::Contact)));
    let allowlisted = matched.map(|(key, _)| key);
    let hits = defs.map(|d| d.scan(&norm, msg.sender)).unwrap_or_default();

    let strongest = hits.iter().map(|h| h.severity).max();
    let (floor, stage, reason) = match strongest {
        Some(Severity::Medium | Severity::High) => {
            (Verdict::Fake, Stage::Settled, Reason::DefinitionMatch)
        }
        Some(Severity::Low) => (Verdict::Ask, Stage::NeedsModel, Reason::WeakDefinitionMatch),
        None if signals.any_risk() => (Verdict::Ask, Stage::NeedsModel, Reason::RiskSignals),
        // The allowlist proves who the sender appears to be, not that a link
        // or number in the message is theirs: the floor stays REAL (the model
        // can only raise it, and a missing answer leaves REAL) but the model
        // is still asked. A personal contact is asked even with nothing in
        // the message (T1.3c); a header or short code settles.
        None if allowlisted.is_some() => (
            Verdict::Real,
            if signals.any_caution() || from_contact {
                Stage::NeedsModel
            } else {
                Stage::Settled
            },
            Reason::Allowlisted,
        ),
        None if signals.any_caution() => (Verdict::Ask, Stage::NeedsModel, Reason::Caution),
        None => (Verdict::Real, Stage::NeedsModel, Reason::Benign),
    };
    let floor = enforce(floor, floor, &signals);

    Assessment {
        floor,
        stage,
        reason,
        hits,
        signals,
        allowlisted,
    }
}

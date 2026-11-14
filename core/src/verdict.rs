use serde::{Deserialize, Serialize};

/// Three-way verdict. Declaration order is the suspicion order:
/// `Real < Ask < Fake`, so `max` always picks the more suspicious one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    /// Allowlist match or benign heuristics — nothing else.
    Real,
    /// Unsure; treated as suspicious. "ASK SOMEONE" in the UI.
    Ask,
    /// A definition matched.
    Fake,
}

/// Languages Clarity explains itself in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    En,
    Hi,
    Ml,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::En, Lang::Hi, Lang::Ml];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Hi => "hi",
            Lang::Ml => "ml",
        }
    }
}

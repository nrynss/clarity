//! Triage: from the run's accepted submissions to the clusters the distiller
//! sees. T6.3 owns this file and replaces the stub with the real triage: drop
//! what the current definitions already catch, cluster the rest with the
//! configured triage model, and pass only genuinely new clusters on, in one
//! batch per run.

use anyhow::Result;
use clarity_core::Compiled;
use serde::Serialize;

use crate::spend::SpendGuard;
use crate::submission::Submission;

/// A group of submissions the distiller treats as one candidate scam.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cluster {
    pub id: String,
    pub submission_ids: Vec<String>,
}

/// A submission triage set aside, with a fixed-string reason.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dropped {
    pub id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TriageOutcome {
    pub clusters: Vec<Cluster>,
    pub dropped: Vec<Dropped>,
    /// Model calls triage made, for the run record (T6.3).
    #[serde(skip)]
    pub calls: Vec<crate::distiller::CallRecord>,
}

pub trait Triage {
    /// What the record calls this triage.
    fn name(&self) -> &str;

    /// `current` is the published version, compiled. A triage that calls a
    /// model checks `guard` before each call and charges it after.
    fn triage(
        &self,
        submissions: &[Submission],
        current: Option<&Compiled>,
        guard: &mut SpendGuard,
    ) -> Result<TriageOutcome>;
}

/// The stand-in until T6.3: every accepted submission goes into one cluster.
pub struct PassThroughTriage;

impl Triage for PassThroughTriage {
    fn name(&self) -> &str {
        "pass-through"
    }

    fn triage(
        &self,
        submissions: &[Submission],
        _current: Option<&Compiled>,
        _guard: &mut SpendGuard,
    ) -> Result<TriageOutcome> {
        let clusters = if submissions.is_empty() {
            Vec::new()
        } else {
            vec![Cluster {
                id: "all".to_string(),
                submission_ids: submissions.iter().map(|s| s.id.clone()).collect(),
            }]
        };
        Ok(TriageOutcome {
            clusters,
            dropped: Vec::new(),
            calls: Vec::new(),
        })
    }
}

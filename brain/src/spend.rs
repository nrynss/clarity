//! The run's spend guard: one cost ceiling for the whole run, checked before
//! every model call with the lab's worst case (the whole body as input at the
//! two-bytes-a-token floor, the full output cap used, list price) and the
//! lab's guard, and charged with the actual cost after it.

use clarity_lab::cost::{Estimate, Usage, check_budget};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpendGuard {
    pub ceiling_usd: f64,
    /// At list price. A call that was sent but reported no usage is charged
    /// its worst case.
    pub spent_usd: f64,
}

impl SpendGuard {
    pub fn new(ceiling_usd: f64) -> Self {
        SpendGuard {
            ceiling_usd,
            spent_usd: 0.0,
        }
    }

    pub fn remaining_usd(&self) -> f64 {
        (self.ceiling_usd - self.spent_usd).max(0.0)
    }

    /// Refuse a call whose worst case does not fit in what is left.
    pub fn check(&self, est: &Estimate) -> Result<(), String> {
        let remaining = self.remaining_usd();
        if remaining <= 0.0 {
            return Err(format!(
                "the run's ceiling of ${:.4} is spent",
                self.ceiling_usd
            ));
        }
        check_budget(est, remaining).map_err(|e| {
            format!(
                "{e} (the run's ceiling is ${:.4}, ${:.4} already spent)",
                self.ceiling_usd, self.spent_usd
            )
        })
    }

    pub fn charge(&mut self, usage: &Usage) {
        self.spent_usd += usage.cost_usd_list;
    }

    pub fn charge_worst_case(&mut self, est: &Estimate) {
        self.spent_usd += est.worst_case_usd;
    }
}

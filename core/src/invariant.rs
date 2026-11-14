//! The safety invariant — the one rule that must never break.
//!
//! Anything asking for money, an OTP, credentials or urgency can never be
//! REAL, whatever the model says. The model can only move a verdict towards
//! suspicion, never towards safe, so small-model mistakes fail safe.

use crate::signals::Signals;
use crate::verdict::Verdict;

/// Combine the deterministic floor with a proposed verdict (usually the
/// model's) and apply the invariant.
///
/// * The result is never less suspicious than `floor` (`Real < Ask < Fake`).
/// * If `signals` carry any risk, the result is never [`Verdict::Real`].
pub fn enforce(proposed: Verdict, floor: Verdict, signals: &Signals) -> Verdict {
    let v = proposed.max(floor);
    if v == Verdict::Real && signals.any_risk() {
        Verdict::Ask
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Verdict::*;

    const ALL: [Verdict; 3] = [Real, Ask, Fake];

    fn every_signal_set() -> impl Iterator<Item = Signals> {
        (0u8..64).map(|b| Signals {
            money: b & 1 != 0,
            otp: b & 2 != 0,
            credentials: b & 4 != 0,
            urgency: b & 8 != 0,
            link: b & 16 != 0,
            phone_number: b & 32 != 0,
        })
    }

    #[test]
    fn exhaustive_never_less_suspicious_than_floor() {
        for s in every_signal_set() {
            for floor in ALL {
                for proposed in ALL {
                    let v = enforce(proposed, floor, &s);
                    assert!(
                        v >= floor,
                        "{proposed:?} over {floor:?} with {s:?} gave {v:?}"
                    );
                    assert!(v >= proposed, "model's suspicion was dropped");
                }
            }
        }
    }

    #[test]
    fn exhaustive_risk_is_never_real() {
        for s in every_signal_set().filter(|s| s.any_risk()) {
            for floor in ALL {
                for proposed in ALL {
                    assert_ne!(enforce(proposed, floor, &s), Real, "{s:?}");
                }
            }
        }
    }

    #[test]
    fn model_cannot_upgrade_to_safe() {
        let clean = Signals::default();
        assert_eq!(enforce(Real, Ask, &clean), Ask);
        assert_eq!(enforce(Real, Fake, &clean), Fake);
        assert_eq!(enforce(Ask, Fake, &clean), Fake);
    }

    #[test]
    fn model_can_push_towards_suspicion() {
        let clean = Signals::default();
        assert_eq!(enforce(Ask, Real, &clean), Ask);
        assert_eq!(enforce(Fake, Real, &clean), Fake);
    }

    #[test]
    fn clean_real_stays_real() {
        assert_eq!(enforce(Real, Real, &Signals::default()), Real);
        // Link / phone alone are caution, not risk: the engine handles them
        // through the floor, not the invariant.
        let caution = Signals {
            link: true,
            phone_number: true,
            ..Default::default()
        };
        assert_eq!(enforce(Real, Real, &caution), Real);
    }
}

//! The cost guard: a conservative worst case before a call, the actual cost
//! after it. Carbon is expensive; nothing is sent over budget.

use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::Value;

/// Price source: Google's Vertex AI generative AI pricing page,
/// <https://cloud.google.com/vertex-ai/generative-ai/pricing>, Gemini 4,
/// Standard tab, "Gemini 4 Carbon", region Global, per 1M tokens, as recorded
/// in `dev-diary/research/carbon.md` (T0.3, question 3). These are the list
/// rates after the time-limited promotion; the promotional rate is half and is
/// deliberately not used, so the guard stays conservative.
pub const LIST_INPUT_USD_PER_MTOK: f64 = 4.00;
/// Output includes the model's thinking ("Text output (response and
/// reasoning)" on the pricing page).
pub const LIST_OUTPUT_USD_PER_MTOK: f64 = 20.00;
/// The promotional credit on net spend (same source): half back.
pub const PROMO_NET_FRACTION: f64 = 0.5;

/// Fewest bytes of request body that can be one input token. Real text runs
/// near four bytes a token; T0.3's JSON schema ran near two. Using two (and
/// counting the whole body, JSON syntax and the schema included) overestimates
/// on purpose.
pub const BYTES_PER_INPUT_TOKEN_FLOOR: usize = 2;

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Estimate {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub worst_case_usd: f64,
}

/// List prices of one model, per 1M tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prices {
    pub input_usd_per_mtok: f64,
    /// Output includes the model's thinking.
    pub output_usd_per_mtok: f64,
    /// The share of net spend left after a promotional credit; `1.0` for
    /// none.
    pub promo_net_fraction: f64,
}

/// Carbon's prices, from the constants above.
pub const CARBON_PRICES: Prices = Prices {
    input_usd_per_mtok: LIST_INPUT_USD_PER_MTOK,
    output_usd_per_mtok: LIST_OUTPUT_USD_PER_MTOK,
    promo_net_fraction: PROMO_NET_FRACTION,
};

/// Hydrogen's list prices: the user supplied them from their own source (the
/// Vertex AI generative AI pricing page, Gemini 4, "Gemini 4 Hydrogen",
/// region Global, per 1M tokens; recorded in the dev-diary handoff log).
/// Input covers text, image, video and audio alike on that page; output is
/// "Text output (response and reasoning)", thinking included. No
/// promotional credit is stated for hydrogen, so the net fraction is 1.0.
/// Cache reads bill less, which only makes real spend cheaper than the
/// guard's bound. The model id lives in [`crate::tune::MODEL`].
pub const HYDROGEN_PRICES: Prices = Prices {
    input_usd_per_mtok: 1.50,
    output_usd_per_mtok: 7.50,
    promo_net_fraction: 1.0,
};

/// Neon's model id (T6.6): the distiller candidate the user asked to compare
/// with Carbon, at `location=global`. The brain reaches it by configuration
/// (`CLARITY_BRAIN_DISTILLER_MODEL`); this constant only keys its price.
pub const NEON_MODEL: &str = "gemini-4-neon";

/// Neon's list prices: supplied by the user from their own source, the
/// Agent Platform pricing page
/// (<https://cloud.google.com/model-garden/pricing#gemini-4>), tab "Standard
/// Model", row "Gemini 4 Neon", region Global, per 1M tokens: input
/// US$3.00; "Text output (response and reasoning)" US$15.00, thinking
/// billed at the output rate; cache read US$0.15 and cache write US$3.75,
/// not used here (a cache read only makes real spend cheaper than the
/// guard's bound). The page's promotional-credit footnote is on Carbon and
/// Argon only, not on Neon, so the net fraction is 1.0. Recorded in T6.6's
/// notes.
pub const NEON_PRICES: Prices = Prices {
    input_usd_per_mtok: 3.00,
    output_usd_per_mtok: 15.00,
    promo_net_fraction: 1.0,
};

/// The price table: every model the guard knows a price for. Carbon's came
/// from the lab's own recording; hydrogen's (the app's cloud model, the id
/// in [`crate::tune::MODEL`]) was supplied by the user from the pricing
/// page, and its entry exists so the guard can bound the brain's triage
/// calls to it. A model absent from the table cannot be called:
/// [`prices_for`] fails and nothing is sent (the guard fails closed).
/// Neon's (T6.6, the distiller candidate compared with Carbon) was supplied
/// by the user the same way. Another model's price is added the same way,
/// from the user's own source, never guessed.
pub const PRICE_TABLE: [(&str, Prices); 3] = [
    (crate::request::MODEL, CARBON_PRICES),
    (crate::tune::MODEL, HYDROGEN_PRICES),
    (NEON_MODEL, NEON_PRICES),
];

/// The prices of `model`, or an error naming it when the table has none.
pub fn prices_for(model: &str) -> Result<Prices> {
    PRICE_TABLE
        .iter()
        .find(|(m, _)| *m == model)
        .map(|(_, p)| *p)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "refusing to send: no list price is recorded for model {model:?}, so the \
                 cost guard cannot bound the call (add its price to clarity_lab::cost::PRICE_TABLE)"
            )
        })
}

fn usd_with(prices: &Prices, input: u64, output: u64) -> f64 {
    (input as f64 * prices.input_usd_per_mtok + output as f64 * prices.output_usd_per_mtok) / 1e6
}

/// Worst case for one call: the whole body as input at the floor ratio, and
/// the output cap `max_output_tokens` (thinking counts against it and is
/// billed as output) fully used. At Carbon's prices.
pub fn estimate(body_len: usize, max_output_tokens: u32) -> Estimate {
    estimate_with(&CARBON_PRICES, body_len, max_output_tokens)
}

/// [`estimate`] at the given model's prices.
pub fn estimate_with(prices: &Prices, body_len: usize, max_output_tokens: u32) -> Estimate {
    let input_tokens = body_len.div_ceil(BYTES_PER_INPUT_TOKEN_FLOOR) as u64;
    let output_tokens = u64::from(max_output_tokens);
    Estimate {
        input_tokens,
        output_tokens,
        worst_case_usd: usd_with(prices, input_tokens, output_tokens),
    }
}

fn over_budget(est: &Estimate, limit: &str) -> String {
    format!(
        "refusing to send: worst-case cost ${:.4} (about {} input and up to {} output tokens, list price) is over {limit}",
        est.worst_case_usd, est.input_tokens, est.output_tokens
    )
}

/// Refuse when the worst case is over `max_usd`. The wording names no CLI
/// flag, so any caller can show it; the lab CLI's [`guard`] adds its own.
pub fn check_budget(est: &Estimate, max_usd: f64) -> Result<()> {
    if !max_usd.is_finite() || max_usd <= 0.0 {
        bail!("the budget must be a positive number");
    }
    if est.worst_case_usd > max_usd {
        bail!("{}", over_budget(est, &format!("the budget ${max_usd:.4}")));
    }
    Ok(())
}

/// [`check_budget`] with the lab CLI's `--max-usd` wording.
pub fn guard(est: &Estimate, max_usd: f64) -> Result<()> {
    if !max_usd.is_finite() || max_usd <= 0.0 {
        bail!("--max-usd must be a positive number");
    }
    if est.worst_case_usd > max_usd {
        bail!("{}", over_budget(est, &format!("--max-usd ${max_usd:.4}")));
    }
    Ok(())
}

/// What `usageMetadata` says a call used.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub candidate_tokens: u64,
    pub thought_tokens: u64,
    pub total_tokens: u64,
    /// At list price, thinking billed as output.
    pub cost_usd_list: f64,
    /// After the promotional credit, if it applies.
    pub cost_usd_net_of_promo: f64,
}

impl Usage {
    pub fn from_metadata(meta: &Value) -> Usage {
        Usage::from_metadata_with(&CARBON_PRICES, meta)
    }

    /// [`Usage::from_metadata`] at the given model's prices.
    pub fn from_metadata_with(prices: &Prices, meta: &Value) -> Usage {
        let n = |k: &str| meta.get(k).and_then(Value::as_u64).unwrap_or(0);
        let prompt = n("promptTokenCount");
        let cand = n("candidatesTokenCount");
        let thought = n("thoughtsTokenCount");
        let cost = usd_with(prices, prompt, cand + thought);
        Usage {
            prompt_tokens: prompt,
            candidate_tokens: cand,
            thought_tokens: thought,
            total_tokens: n("totalTokenCount"),
            cost_usd_list: cost,
            cost_usd_net_of_promo: cost * prices.promo_net_fraction,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neon_is_priced_at_the_users_rates() {
        let p = prices_for("gemini-4-neon").expect("Neon has a price");
        assert_eq!(p, NEON_PRICES);
        assert_eq!(p.input_usd_per_mtok, 3.00);
        assert_eq!(p.output_usd_per_mtok, 15.00);
        assert_eq!(p.promo_net_fraction, 1.0);
        // The guard bounds a Neon call at Neon's prices, thinking as output:
        // 1M input tokens (2M bytes at the floor) and 1M output tokens.
        let e = estimate_with(&p, 2_000_000, 1_000_000);
        assert!((e.worst_case_usd - 18.0).abs() < 1e-9, "{e:?}");
        // And charges what a call used the same way, with no promotion.
        let meta = serde_json::json!({
            "promptTokenCount": 33_791,
            "candidatesTokenCount": 10_236,
            "thoughtsTokenCount": 0,
            "totalTokenCount": 44_027,
        });
        let u = Usage::from_metadata_with(&p, &meta);
        assert!((u.cost_usd_list - 0.254913).abs() < 1e-9, "{u:?}");
        assert_eq!(u.cost_usd_net_of_promo, u.cost_usd_list);
    }

    #[test]
    fn a_model_outside_the_table_is_still_refused() {
        for model in [
            "gemini-4-argon",
            "gemini-4-neon-preview",
            "",
            "GEMINI-4-NEON",
        ] {
            let err = prices_for(model).expect_err("refused");
            assert!(err.to_string().contains("no list price"), "{err}");
        }
    }
}

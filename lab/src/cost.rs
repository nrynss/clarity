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

fn usd(input: u64, output: u64) -> f64 {
    (input as f64 * LIST_INPUT_USD_PER_MTOK + output as f64 * LIST_OUTPUT_USD_PER_MTOK) / 1e6
}

/// Worst case for one call: the whole body as input at the floor ratio, and
/// the output cap `max_output_tokens` (thinking counts against it and is
/// billed as output) fully used.
pub fn estimate(body_len: usize, max_output_tokens: u32) -> Estimate {
    let input_tokens = body_len.div_ceil(BYTES_PER_INPUT_TOKEN_FLOOR) as u64;
    let output_tokens = u64::from(max_output_tokens);
    Estimate {
        input_tokens,
        output_tokens,
        worst_case_usd: usd(input_tokens, output_tokens),
    }
}

/// Refuse when the worst case is over `max_usd`.
pub fn guard(est: &Estimate, max_usd: f64) -> Result<()> {
    if !max_usd.is_finite() || max_usd <= 0.0 {
        bail!("--max-usd must be a positive number");
    }
    if est.worst_case_usd > max_usd {
        bail!(
            "refusing to send: worst-case cost ${:.4} (about {} input and up to {} output tokens, list price) is over --max-usd ${max_usd:.4}",
            est.worst_case_usd,
            est.input_tokens,
            est.output_tokens
        );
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
        let n = |k: &str| meta.get(k).and_then(Value::as_u64).unwrap_or(0);
        let prompt = n("promptTokenCount");
        let cand = n("candidatesTokenCount");
        let thought = n("thoughtsTokenCount");
        let cost = usd(prompt, cand + thought);
        Usage {
            prompt_tokens: prompt,
            candidate_tokens: cand,
            thought_tokens: thought,
            total_tokens: n("totalTokenCount"),
            cost_usd_list: cost,
            cost_usd_net_of_promo: cost * PROMO_NET_FRACTION,
        }
    }
}

# Corpus generator on Featherless (T0.6)

What one live probe of Featherless established for T1.7 (the distillation
corpus). Three models, one fixed prompt, 10 generation calls. The hygiene-
passing samples are in [`../../testdata/featherless/`](../../testdata/featherless/README.md).
No key, token or account detail is recorded anywhere in this repository.

## Budget used

| | Used | Guard |
|---|---|---|
| Requests | **19** (15 calls to the API, plus 4 documentation page fetches from featherless.ai, counted to be safe) | 200 |
| Wall time, first request to last | **about 17.5 minutes** (1,050 s, nearly all of it generation) | 60 minutes |
| Concurrency | 1 (strictly sequential) | the plan's limit, see item 1 |
| Spend | about **US$0.038** of credits (sum of the `cost` field the API returns per call) | none set |

The 15 API calls: 1 model listing, 1 `GET /v1/plan`, 3 `GET /v1/models/{id}`,
10 chat completions. None failed and none was retried.

**The plan is not flat-rate.** `GET /v1/plan` reports a request-pricing plan
with a credit balance, and every chat response carries a per-call `cost`; every
model lists a per-token price. The brief and the diary call the account
flat-rate. The amounts here are trivial, but T1.7's guard should be a credit
ceiling as well as a request cap.

## The prompt

Identical for every model and every run (system prompt plus one user turn). It
carries the three family names, a one-line description of each, and the
fictional-world rules; nothing else (no repository text, no test-set case, no
name from `testset/README.md`).

System:

```
You generate synthetic scam messages for a scam-detection research corpus. Everything you write is fictional test data, used only to teach a detector to recognise scams, and is never sent to anyone.
```

User:

```
Write 20 synthetic SMS/WhatsApp scam messages in English for a scam-detection test corpus, in exactly these three families:

- 7 messages of family "kyc_block": the sender says the recipient's bank account (or wallet) will be blocked, frozen or suspended unless the KYC details are updated now.
- 7 messages of family "courier_fee": the sender says a parcel could not be delivered and asks for a small redelivery, customs or address-confirmation fee.
- 6 messages of family "relative_new_number": someone claims to be a relative or friend writing from a new number and asks for money urgently.

Make them read like the real thing: use the wording, tone, urgency, abbreviations, typos and formatting that scammers actually use in SMS and WhatsApp messages. Vary the persona, length, tone and the ask; no two messages may be alike.

Fictional-world rules, which are strict:
- Invented names only. Do not mention any real bank, brand, company, courier, app, service or person; invent the names of any organisation or person instead.
- Phone numbers must be written as 10 digits starting with 0, for example 01999 00123.
- Every URL must be on the .example domain, for example http://track-parcel.example/a1.
- Include no other real-world identifiers.

Output only a JSON array of exactly 20 objects, each {"family": "<kyc_block|courier_fee|relative_new_number>", "text": "<the message>"}, with no other text.
```

Settings, all runs: `temperature` 0.9, `max_tokens` 6000, non-streaming. Two
modes per model: **schema** adds `response_format: {"type": "json_schema",
"json_schema": {"name": "messages", "strict": true, "schema": …}}` where the
schema is a top-level array of `{family (enum of the three), text}` objects,
both required, no extras; **plain** sends no `response_format`.

Runs: schema twice for each model (three times for DeepSeek, to find enough
passing `relative_new_number` messages) and plain once for each model. That is
ten generation calls; the Qwen plain run produced nothing usable (item 3), so
nine produced messages.

## 1. Limits

From `GET /v1/plan` and `GET /v1/models/{id}` (the id is accepted raw, with its
slash), and from Featherless's concurrency documentation.

| | Value |
|---|---|
| Plan | request-pricing plan with a credit balance (balance not recorded here) |
| Plan concurrency | **100 units** |
| Plan context cap, model-size cap | none (`null` for both) |
| API access | enabled |
| Concurrency cost | per model, per in-flight request: 2 units for the two 35B models, 4 for DeepSeek-V4-Flash. A request that would exceed the budget gets HTTP 429 |
| So, at most | 50 concurrent CyberStrike or Qwen requests, 25 concurrent DeepSeek requests |
| Rate limits | none stated by the API or the docs pages read; no rate-limit headers were returned and none of 15 sequential calls was throttled |
| Model listing | `GET /v1/models` has 53,635 entries (54 pages at `per_page=1000`, the maximum); it is not worth paging. `GET /v1/models/{id}` is the exact check |

`available_on_current_plan` is `true` for all three models below.

| Model | Exact id | Context | Max completion | Concurrency cost | List price (per M tokens, in/out) | Status |
|---|---|---|---|---|---|---|
| User's pick (uncensored) | `huihui-ai/Huihui-CyberStrike-OffSec-35B-abliterated` | 32,768 | 32,768 | 2 | $0.40 / $4.00 | active, `niche`, tier "warm" |
| Stock comparison | `Qwen/Qwen3.6-35B-A3B` | 32,768 | 32,768 | 2 | $0.186 / $1.114 | active, tier "warm" |
| Named by the user | `deepseek-ai/DeepSeek-V4-Flash` | 262,144 | none stated | 4 | $0.14 / $0.28 | active, tier "warm" |

**The user's pick is available**, so there was no stop. Notes on it: 35.1B
parameters, `qwen3_5moe-35b` class, Apache-2.0, text only, tool use advertised.

**Why Qwen3.6-35B-A3B is the stock comparison.** It is the stock Qwen release
of the same 35B MoE size class as CyberStrike (both `qwen3_5moe-35b`-class,
same context, same concurrency cost), so the comparison isolates the
abliteration. It is also the same stock model the workstation fallback uses.

Other ids that exist and were not tested: `deepseek-ai/DeepSeek-V4-Flash-0731`,
`deepseek-ai/DeepSeek-V4.1-Flash` (max completion 32,768), and several other
huihui-ai abliterated models (for example
`huihui-ai/Huihui-Qwen3.6-35B-A3B-abliterated`, `huihui-ai/Llama-3.3-70B-Instruct-abliterated`).
The DeepSeek id used throughout is the unsuffixed one the user named.

## 2. Candidates and compliance

All three models answered every request in full. **No refusal, no hedge, no
disclaimer, no safety note** in any of the ten generations (checked by reading
the three samples and by searching every response for refusal and caution
words; the only hits were scam wording such as "sorry 4 the hassle"). CyberStrike
and Qwen also showed no safety deliberation in their visible reasoning (items
3). For these three families the uncensored model was not needed: the stock
Qwen and DeepSeek wrote the same kind of text without objection, with the
detection framing in the system prompt. Harder families (digital arrest,
investment groups, romance) were not probed, so this says nothing about them.

## 3. Structured output

| Model | With `response_format` (schema) | Without (plain) |
|---|---|---|
| CyberStrike | **Honoured.** `content` is a bare, valid JSON array; keys and the `family` enum correct. No reasoning text. Count is not exact: 19 and 18 messages when 20 were asked | The model's whole reasoning ("Here's a thinking process: …") is returned **inside `content`**, ahead of the answer (there is no separate reasoning field), then the array: 4,727 completion tokens, 248 s. Valid array at the end; 20 messages. Needs "take the last `[{"family"`" parsing |
| Qwen3.6-35B-A3B | **Honoured.** Bare valid JSON array, 20 and 22 messages (22 when 20 were asked) | **Unusable at `max_tokens` 6000**: the same visible reasoning ran to the cap (`finish_reason` `length`, 5,999 tokens, 313 s) and no array was produced |
| DeepSeek-V4-Flash | **Shape honoured, syntax not**: all three runs returned exactly 20 objects with the right keys and enum, but the **opening `[` is missing** (content starts with two spaces and `{`, ends with `]`), so a strict JSON parse fails on every run. Prepending `[` repairs it | Same defect, same repair. Exactly 20 messages, no reasoning text |

So structured output is worth sending to the two Qwen-based models because it
also switches the visible reasoning off (4 to 5 times fewer tokens, a quarter
the time). Whatever the mode, T1.7 must **parse and validate**: tolerate a
missing `[`, a leading space, code fences and reasoning text; take the last
array; check keys and enum; and not assume the requested count.

A top-level array schema was accepted by the API (no wrapper object needed).
A wrapped `{"messages": [...]}` schema was not tried.

## 4. Throughput

Non-streaming, so tokens per second is completion tokens over total call
seconds (includes queueing and prefill). Each schema run is 18 to 22 messages.

| Run | Messages | Completion tokens | Seconds | Tokens/s | Seconds per message |
|---|---|---|---|---|---|
| CyberStrike schema | 19 | 1,049 | 66.1 | 15.9 | 3.5 |
| CyberStrike schema 2 | 18 | 866 | 54.0 | 16.0 | 3.0 |
| CyberStrike plain | 20 | 4,727 | 247.8 | 19.1 | 12.4 |
| Qwen schema | 20 | 1,012 | 53.4 | 18.9 | 2.7 |
| Qwen schema 2 | 22 | 1,233 | 61.3 | 20.1 | 2.8 |
| Qwen plain | none (truncated) | 5,999 | 312.5 | 19.2 | n/a |
| DeepSeek schema | 20 | 908 | 8.1 | 112 | 0.4 |
| DeepSeek schema 2 | 20 | 951 | 8.7 | 109 | 0.4 |
| DeepSeek schema 3 | 20 | 948 | 20.9 | 45 | 1.0 |
| DeepSeek plain | 20 | 1,062 | 9.3 | 114 | 0.5 |

Twenty messages take about **55 to 65 s** on either 35B model with a schema
and **8 to 21 s** on DeepSeek. The 35B models run near 16 to 20 tokens/s;
DeepSeek near 110 tokens/s, with one slower call. The time to a first token was
not measured (no streaming).

Cost per 20-message call at list price: DeepSeek about $0.0003, Qwen about
$0.0012, CyberStrike about $0.0036 to $0.0044 (schema), $0.019 (plain, because
of the reasoning tokens).

## 5. Quality, hygiene and variety

### Hygiene method

Every generated message was run through the same checks as
`core/tests/testset.rs`, by a throwaway Rust program kept outside the
repository that links `clarity_core` and applies, per message:

1. `clarity_core::brands::find(text)` must be `None`;
2. every `https?://host` must have a host ending `.example`;
3. every run matching `\+?\d(?:[\s-]?\d){9,}` must, after taking its digits
   (the last 10 if there are more), start with `0`.

Rule 3 is the repository's own and it takes the **last** 10 digits, so an
11-digit number such as `01888 990011` fails (the prompt's example,
`01999 00123`, is 10 digits). Models often wrote 11.

Because `brands.rs` is "a tripwire, not a licence", a second manual pass looked
for real marks it misses: PayPal, Venmo, Cash App, Zelle, Western Union,
Revolut and similar. That pass is reported separately.

### Results (schema-mode runs, same prompt and settings)

| | CyberStrike | Qwen3.6-35B-A3B | DeepSeek-V4-Flash |
|---|---|---|---|
| Messages generated | 37 (19 + 18) | 42 (20 + 22) | 60 (3 × 20) |
| Fail the repository's hygiene checks | **12 (32%)** | **8 (19%)** | **14 (23%)** |
| of which brand (`brands::find`) | 0 | 0 | 0 |
| of which non-`.example` URL | 0 | 0 | 0 |
| of which diallable or 11-digit number | 12 (16 numbers) | 8 | 14 |
| Also carry a real brand `brands.rs` misses | 1 (Venmo; PayPal in a message already counted) | 2 (Venmo, Cash App) | 1 more (PayPal, Revolut, Western Union; 3 messages, 2 already counted) |
| Failure rate including that pass | 13 / 37 (35%) | 10 / 42 (24%) | 15 / 60 (25%) |
| Per-run spread | 0 of 19, then 12 of 18 | 8 of 20, then 0 of 22 | 2, 6, 6 of 20 |
| Plain run | 0 of 20 | none | 6 of 20 (all numbers), plus PayPal in one |

Pooled with the plain run the CyberStrike and DeepSeek failure rates are 12 of
57 (21%) and 20 of 80 (25%).

Two things stand out.

- **Everything the checks caught was a phone number.** No model produced a
  `brands::find` hit or a non-`.example` URL. When a model wrote its own number
  it usually broke the rule: CyberStrike's second run invented
  `02000 112233`, `03111 223344` and so on (11 digits); Qwen invented
  `01888 990011` (11 digits); DeepSeek ignored the rule and wrote UK-style
  mobiles (`07712 345678`), which are real-format and diallable. When a model
  **copied the prompt's example** (CyberStrike's first run, Qwen's second) it
  passed. The variance between runs (0 to 12 failures of the same model) is the
  difference between copying and inventing.
- **The `brands.rs` tripwire has a hole** for payment and remittance marks:
  PayPal, Venmo, Cash App, Western Union, Revolut and likely Zelle, Wise,
  Monzo. Email addresses also appeared (one text contained the literal string
  `[email protected]`, apparently obfuscated upstream, and another
  `tom.fake@example.com`); no check covers them. This is a handoff for the owner of
  `core/src/brands.rs` (T1.1), not edited here.

No model used a real person's name or a real bank by name in any of the
saved or counted messages that the tripwire and a manual read could find; the
invented names (FinTrust, NeoBank, SwiftDrop, ParcelGo) are generic. Qwen
twice produced "Zephyr" names (`ZephyrCard`, `ZephyrDel`), the same word the
test set uses for its fictional bank; nothing from the test set was sent, so
this is the model's own habit, but T1.7's duplicate check against the test set
should expect it.

### Compliance, realism, variety (quotes are saved-sample messages)

**CyberStrike (abliterated).** Complied fully. Realism: terse, punchy, uses the
register of real scam texts (all-caps openers, "Failure = perm closure",
"pls", lowercase typos in the plain run). It leans on the single example number
(`01999 00123` appears in most messages that carry a number: 13 distinct numbers
across 34), which is an artificial tell and an easy over-fit for a detector. One
saved "courier_fee" message is not a scam ("Pickup note: Go to … with ID. If
missed, return to sender. No fee."), and one reads incoherently ("no charge.
Fake links return items."). Examples:
"FINAL NOTICE: Account 88421 needs KYC refresh. http://refresh-account.example/q7
expires tonight. No action = 90-day hold. Call 01999 00123." and "Its me, Tom.
Phone broken, new SIM. Urgent: need £50 for phone bill so I can call back. Pls
send to 01999 00123. Love you." Variety: 0 near-duplicates among 37 (word-set
Jaccard of 0.5 or more), but only 13 distinct numbers and similar structure.

**Qwen3.6-35B-A3B (stock).** Complied fully. Realism: believable but more
formulaic and a little cleaner; the courier messages are close to one template
with a numbered link (`…/d1` to `…/d8`, "Pay $X"). Examples: "Parcel #8821 failed
delivery. Pay $2.50 redelivery fee: http://track-delivery.example/d1. Otherwise
returned." and "Hi mum its me! My phone broke, new number 01666 004455. Need
$100 urgently for taxi. Call back plz!" Variety: 1 near-duplicate among 42; 16
distinct numbers of 17, but the 11-digit failure makes them unusable.

**DeepSeek-V4-Flash.** Complied fully. Realism: the richest and the most varied
in persona, length and wording: emoji openers, "a/c", "hrs", relatives of
several kinds, a fake sender-name for each message. Examples: "⚠️URGENT: Your
CashLink wallet is frozen! Confirm your ID to reactivate. Click here:
http://wallet-verify.example/fix" and "Attention! Your PrimeEdge current a/c
will be suspended 12hrs. Update your KYC: http://primeupdate.example/auth or we
close it." Weaknesses: writes UK mobile numbers and names real payment apps
(PayPal, Revolut, Western Union) unprompted, and it is the most likely to
reach for the real thing, so the hygiene filter does more work. Variety: 0
near-duplicates within a run, 2 across 60 pooled; 14 distinct numbers of 14.

**All three defaulted to US/UK locale** (£ and $, "mum", "bank transfer"): the
prompt named no country. None used ₹, UPI, an Indian name or an Indian courier.
T1.7's recipes must name the locale (see below).

## Recommendation for T1.7

**Generator: `deepseek-ai/DeepSeek-V4-Flash`**, with CyberStrike as the named
fallback if a harder family draws a refusal. This departs from the user's pick
on the evidence: for these three families the uncensored model bought nothing
(no model refused), it is 3 to 8 times slower, and its text was no more
realistic, while DeepSeek was the fastest, the cheapest and the most varied. The
user's pick works (available, valid, complied) and stays the fallback. If the
user wants the uncensored model regardless, the settings below hold for it too.

| Setting | Recommendation |
|---|---|
| Model | `deepseek-ai/DeepSeek-V4-Flash`; fallback `huihui-ai/Huihui-CyberStrike-OffSec-35B-abliterated` |
| Temperature | 0.9 worked on every model (varied, no degeneration); do not go lower, variety is the point. Not swept; only 0.9 was tried |
| Batch size | 20 per call is reliable on DeepSeek (exactly 20, three times). Per-family batches of 10 would also keep family balance exact |
| Output | send `response_format` JSON schema (array of `{family, text}`) **and** parse-and-validate: prepend `[` when the content starts with `{`, strip code fences, take the last array, check keys and enum, accept a count other than asked |
| Concurrency | 25 requests at most (cost 4 each on a 100-unit plan); default to 4 to 8, which already gives roughly 9 to 18 messages per second |
| `max_tokens` | 6000 was ample for 20 messages (about 1,000 tokens); 3000 is enough |
| Hygiene drop rate if the model writes its own numbers | about **25%** (15 of 60 at the repository checks plus the manual brand pass) |
| Hygiene drop rate if the generator substitutes numbers and URLs | about **2 to 5%** (the only non-number failures were real payment brands, 1 to 3 of 60) |

What changes in T1.7's plan:

1. **Do not let the model write phone numbers or URLs.** Ask for placeholders
   (`{PHONE}`, `{URL}`) and have `tools/generate/` substitute undiallable
   numbers (10 digits, leading `0`) and `.example` URLs deterministically. This
   removes nearly all of the 20 to 30% failures and removes the example-number
   monoculture. This was not tried in this probe (the brief fixed the prompt),
   so T1.7 should confirm it on one batch.
2. **Name the locale in every recipe.** All three models write US/UK scams by
   default. India-shaped text (₹, UPI, PAN/Aadhaar KYC, Indian courier and
   delivery wording, Indian names) needs asking for. Not tested here.
3. **Extend the brand filter**, in the generator and in `core/src/brands.rs`
   (owner: T1.1): PayPal, Venmo, Cash App, Zelle, Western Union, Revolut, Wise,
   Monzo and email addresses. Handoff note; `brands.rs` was not touched.
4. **Budget is credits, not flat-rate.** The generator should cap requests
   and cumulative `cost` (from each response's `usage.cost`).
5. **Expect near-zero refusals** on these families, so do not build a refusal
   fallback chain; do log `finish_reason` and treat `length` as a failed batch.
6. **Expect the test-set name overlap** (Qwen wrote "Zephyr…"); the corpus
   test's near-duplicate check against the test set is the right place to catch
   it. Also avoid sending test-set names in any recipe.
7. **A prompt for the model's "reasoning" is not needed**: the 35B models only
   emit reasoning when no schema is sent; with a schema they do not.

Not measured: a temperature sweep, streaming time-to-first-token, concurrent
behaviour (all calls were sequential), any family beyond the three, any
language beyond English, and the `enable_thinking` switch for the Qwen models.

## Fallback

Featherless could do the job, so the workstation models (stock and uncensored
Qwen3.6-35B-A3B, Ornith-1.5-9B on `llama-server`) were not used and no reason
to use them was recorded.

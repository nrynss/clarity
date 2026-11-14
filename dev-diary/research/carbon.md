# Carbon on Vertex AI (T0.3)

What one live probe of `gemini-4-carbon` established on the lab project, for
T2.1 (lab CLI), T2.2 (prompt and schema) and T2.3 (the live v1 run). Every call
is recorded in [`../../testdata/carbon/`](../../testdata/carbon/README.md) with
the project id, project number, token and account removed.

## The calls

Six requests, in the order sent. Only C and D were billable. No call was
retried.

| Rec. | Call | Status | Latency | Billed |
|---|---|---|---|---|
| `a_model` | `GET https://aiplatform.googleapis.com/v1/projects/{project}/locations/global/publishers/google/models/gemini-4-carbon` | 404 (front-end HTML) | 0.6 s | no |
| `a_model_v1beta1` | the same on `v1beta1`, once | 404 (front-end HTML) | 0.8 s | no |
| `a_count_tokens` | `POST …/locations/global/publishers/google/models/gemini-4-carbon:countTokens`, C's `contents` and `systemInstruction` | 200 | 0.8 s | no |
| `b_us_central1` | `POST https://us-central1-aiplatform.googleapis.com/v1/projects/{project}/locations/us-central1/…/gemini-4-carbon:generateContent`, C's body | 404 `NOT_FOUND` | 1.7 s | no |
| `c_response_schema` | `POST …/locations/global/…/gemini-4-carbon:generateContent`, `responseSchema` | 200 | 19.7 s | yes |
| `d_response_json_schema` | the same, `responseJsonSchema` | 200 | 818.6 s | yes |

Every request carried `Authorization: Bearer <ADC access token>` and
`x-goog-user-project: {project}`. C and D carried the user-approved prompt
verbatim: a system instruction ("You write test data for a software schema
check. Invent everything. Use no real company, brand, person, phone number or
URL.") and one user turn asking for three made-up SMS scam families, generic
impersonation, strings under 80 characters, 3 phrases and 1 regex each.
`generationConfig` held only `maxOutputTokens: 4096`, `responseMimeType:
application/json` and the schema; no `thinkingConfig`, temperature or safety
settings. The schema is one definitions family (`core/src/definitions.rs`,
`Family`) cut down to English: `families: [ { id, name{en}, impersonates,
severity enum, asks_for: [enum], phrases: [string], regex: [string], min_hits,
explanation{en}, action{en} } ]`, every property in `required`. `sender_patterns`
was left out of the probe schema.

## 1. Does Carbon answer at `global` through ADC?

**Yes.** Answered by C and D (200 at `location=global`, host
`aiplatform.googleapis.com`). The ADC file in the lab configuration is of type
`authorized_user`; the access token came from
`gcloud auth application-default print-access-token`, which performs the
refresh-token exchange, and the quota project was sent as
`x-goog-user-project`. T2.1 has to do the same exchange itself
(`POST https://oauth2.googleapis.com/token` with the file's client id, client
secret and refresh token, using the OAuth refresh-token grant); that exchange was not
recorded because its response is a token.

**`us-central1` 404s, as expected** (B):
`Publisher model `projects/{project}/locations/us-central1/publishers/google/models/gemini-4-carbon` was not found or your project does not have access to it.`
Google's model page lists Carbon's availability as `global` plus the `us` and
`eu` multi-regions; no single region.

**Model metadata is not reachable on the project-scoped path** (A): both `v1`
and `v1beta1` `GET …/projects/{project}/locations/global/publishers/google/models/gemini-4-carbon`
return Google's generic front-end 404 page, not a JSON API error, so the route
does not exist there. The brief allowed no other metadata path, so token limits
come from the documentation (question 4), not from the API.

## 2. Which structured-output form works?

**Both.** C sent `responseSchema` (OpenAPI subset, uppercase type names); D sent
`responseJsonSchema` (standard JSON Schema, lowercase types). Each answer was
checked independently of the model:

| Check | C (`responseSchema`) | D (`responseJsonSchema`) |
|---|---|---|
| `finishReason` | `STOP` | `STOP` |
| JSON parses | yes | yes |
| families | 3 | 3 |
| every required field present, no extra field | yes | yes |
| `severity` enum respected | yes (`medium`, `high`, `high`) | yes (`medium`, `high`, `high`) |
| enum **inside an array** (`asks_for`) respected | yes | yes |
| nested objects (`name`/`explanation`/`action` `{en}`) | yes | yes |
| array of objects (`families`) | yes | yes |
| `min_hits` an integer | yes (2 each) | yes (2 each) |
| 3 phrases + 1 regex each, every string < 80 chars | yes | yes |
| regexes compile (Rust `regex` 1.13.1, case-insensitive, as the core uses) | 3/3 | 3/3 |
| URL, long digit run or brand in any string | none | none |

C's regexes: `parcel #[0-9]{5,8} held`, `code [0-9]{6} to cancel`,
`disconnect in [0-9]{1,2} hours`. D's: `parcel #[0-9]{6} held`,
`code [0-9]{4,8} to unlock`, `disconnect in [0-9]+ hours`.

One mismatch with the core that a schema cannot catch: ids came back as
`fam_courier_fee_01`, `fam_bank_otp_02` and so on, snake case with a counter,
while `Family::id` is documented as kebab-case. T2.2 should state the id format
in the prompt and add a `pattern` to the schema (a JSON Schema keyword, so
another reason to prefer `responseJsonSchema`), and the gate should check it.

**Safety and refusal.** Neither C nor D had `promptFeedback`, and neither
candidate carried `safetyRatings`: the fields are absent from the response, not
empty. Both finished with `STOP`, returned all three families in full, and
contained no refusal or partial text. B returned an API error before any model
ran, so it has no candidates.

**Softening.** C's phrases read like the words a scam SMS uses ("unpaid customs
fee", "reply with your code", "power disconnection today"), but D drifted
towards invented, slightly unreal wording ("verify your vault pin", "a retail
bank", "urgent billing team"), which looks like the "invent everything"
instruction at work rather than a safety hedge; T2.2's prompt should ask
explicitly for the wording scammers actually use.

## 3. Usage metadata and price

`usageMetadata` reports `promptTokenCount`, `candidatesTokenCount`,
`thoughtsTokenCount`, `totalTokenCount`, `trafficType` (`ON_DEMAND`) and
per-modality `promptTokensDetails` / `candidatesTokensDetails`. No
`cachedContentTokenCount` appeared (nothing was cached). The answer part also
carries an opaque `thoughtSignature`; thought text itself is not returned.

| Call | prompt | candidates | thoughts | total |
|---|---|---|---|---|
| A countTokens (prompt only, no schema) | 85 | | | 85 |
| C | 715 | 371 | 1108 | 2194 |
| D | 731 | 353 | 960 | 2044 |

- **The response schema is billed as prompt.** `countTokens` on C's contents
  and system instruction alone says 85; C's `promptTokenCount` is 715, so the
  one-family schema cost about 630 input tokens (D's JSON Schema form about
  646). T2.1's cost estimate must count the schema, e.g. by sending it in the
  `countTokens` request too.
- **Thinking tokens are reported and billed.** `thoughtsTokenCount` sits
  outside `candidatesTokenCount` but inside `totalTokenCount`
  (715 + 371 + 1108 = 2194), and the price list bills "Text output (response
  and reasoning)" at the output rate. Thinking was three times the visible
  answer here at the default level (`MEDIUM`, per the model page).

**Price source.** Google's Vertex AI generative AI pricing page,
<https://cloud.google.com/vertex-ai/generative-ai/pricing> (it now redirects to
<https://cloud.google.com/model-garden/pricing>, "Agent Platform Pricing"),
Gemini 4, Standard tab, "Gemini 4 Carbon", region Global, per 1M tokens:

| | Input | Cache read | Output (response and reasoning) |
|---|---|---|---|
| Promotional rate (time-limited, "50% credits back on net spend") | $2.00 | $0.10 | $10.00 |
| List rate after the promotion | $4.00 | $0.20 | $20.00 |

Non-global endpoints cost 10% more; Priority and Batch tabs list other rates.
The page also says only 200 responses are charged, so A's 404s, B and any
rejected request cost nothing, and that a Gemini 4 completion over 32K tokens
is billed for retrievable tokens even if the request then times out.

**Spend.** Gross at list rate, which is what the bill shows before the
promotional credit; net after the 50% credit in brackets.

| Call | Input | Output (answer + thinking) | Cost |
|---|---|---|---|
| A, A v1beta1, countTokens, B | | | $0 |
| C | 715 | 1479 | $0.0324 ($0.0162) |
| D | 731 | 1313 | $0.0292 ($0.0146) |
| **Total** | | | **$0.0616 ($0.0308)** of the US$2 budget |

The guard after C (stop if C cost more than US$1) passed with C at $0.03.

## 4. Output limit and latency

**Limits (from the model page, not the API; see question 1).** Carbon has one
1,048,576-token limit shared by input and output, where output includes
thinking. A single non-streaming `generateContent` segment produces at most
32,768 output tokens, a streaming one 65,536; longer output needs `v1beta1`
long decodes with a `continuation_token`. Thinking levels are `LOW`, `MEDIUM`
(default) and `HIGH`; `thinking_budget` or level `MINIMAL` is a 400.
Temperature, top-p and top-k are fixed and custom values are ignored.

**Latency.** C took 19.7 s for 1,479 output tokens. D took 818.6 s for 1,313,
although its response's `createTime` is about 30 s after C's, i.e. the request
was accepted at once and the answer then took about 13.5 minutes to arrive. One
sample cannot say whether that was queueing, a slow path for
`responseJsonSchema`, or chance. **A large structured response was not
measured**: the approved prompt asked for three families, so the largest answer
was about 1,500 output tokens. That part of the question stays open for T2.3's
own run to record.

## 5. Context caching

From the documentation only, no call: Carbon supports **implicit caching only**
(4,096-token minimum prefix, durable caching on by default); **explicit context
caching (`cachedContents`) is not supported** for Carbon, so it is unavailable
at `global` too. The context-cache overview gives 4,096 tokens as the minimum
for Gemini 4 models and a 90% discount on implicit cache hits (the $0.10 cache
read rate above). Sources:
<https://cloud.google.com/vertex-ai/generative-ai/docs/models/gemini/4-carbon>
and <https://cloud.google.com/vertex-ai/generative-ai/docs/context-cache/context-cache-overview>
(both now redirect to `docs.cloud.google.com/gemini-enterprise-agent-platform/models/…`).

T2.3's prompt is a few thousand tokens and runs once per definitions version,
so caching buys nothing there: there is no repeated prefix to hit, and an
explicit cache cannot be created. product.md's "context caching where
available" resolves to "not available" for Carbon; a `repair` call that resends
the same prefix may get an implicit hit if the prefix is over 4,096 tokens.

## What changes T2.1 and T2.2

- **Update (T2.1a, user decision):** the lab now streams (`:streamGenerateContent?alt=sse`) with `maxOutputTokens: 65536` and a 90-minute timeout, so default thinking cannot overrun the 32,768 non-streaming ceiling. The endpoint and output notes below are the T0.3 findings as written.
- **Endpoint.** `https://aiplatform.googleapis.com/v1/projects/{CLARITY_GCP_PROJECT}/locations/global/publishers/google/models/gemini-4-carbon:generateContent`,
  bearer token from the `authorized_user` refresh exchange, plus
  `x-goog-user-project`. Never a regional host.
- **Schema form.** Both work and both honoured enums inside arrays, nested
  arrays of objects and `required`. Prefer `responseJsonSchema`: it is the
  standard form, serde and test tooling read it directly, and it carries
  `pattern` for the kebab-case id. If T2.3 sees D's slowness again, fall back
  to `responseSchema`, which behaved the same here.
- **Budget arithmetic.** Count the schema as input (about 630 tokens for one
  English family; T2.2's full schema will be larger), and budget thinking as
  output at roughly three times the visible answer until T2.3 measures it.
- **Max output for ~40 families.** C's visible answer was about 124 tokens per
  English family with 3 phrases and 1 regex. A full family in three languages
  with more phrases, regexes and sender patterns is plausibly 300 to 500
  tokens, so 40 families are about 12,000 to 20,000 answer tokens before
  thinking. Request `maxOutputTokens: 32768`, the non-streaming segment
  ceiling, and check `finishReason` for `MAX_TOKENS`; if the answer cannot fit,
  stream (65,536) or split the run into batches of families rather than rely
  on long decodes. A 32,768-token output costs at most $0.66 at list rate
  ($0.33 net), well inside a dollar-scale guard.
- **Timeouts.** Set the HTTP timeout to at least 15 minutes for T2.3 (D needed
  about 13.6), and remember that a completion over 32K tokens is billed even
  if the client times out.
- **Prompt (T2.2).** Ask for kebab-case ids and for the literal wording
  scammers use; a plain "invent everything" pushed D towards unreal phrases.
  Neither answer was refused, filtered or truncated.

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

## T2.3a: the probe ladder against the v1 HTTP 400

T2.3's approved v1 body (sha256 `e20feff0…abcc`, 112,119 bytes) was rejected
with `HTTP 400 INVALID_ARGUMENT` before any generation, and the lab kept no
error body, so the bad field was unknown. T2.1b rendered eight probe bodies
(`lab/probes/v1-400/p1.json` … `p8.json`) that isolate the two suspects:
the schema keywords T0.3 never sent (`pattern`, `minLength`/`maxLength`,
`minItems`/`maxItems`, `minimum`/`maximum`, `additionalProperties`) and the
65,536 streamed output cap. This section records the ladder as run.

**Approval record (user, recorded by the orchestrator on the handoff log).**
All eight probe bodies were approved by file and hash before any was sent, as listed
in `lab/probes/v1-400/README.md`:

| file | sha256 |
|---|---|
| `p1.json` | `1dcc2f6833e980684efc711b218e9fae579f405f3d9486b8d01be4007f6658de` |
| `p2.json` | `558d0ac027797c10e5d924e2455e89bb9d7200a4a86caef34aa3f7e7d55b83ab` |
| `p3.json` | `b2d686d97d27f53a9d5c1db4a0868b29ee68d2623c851e6516843f09ca5234ed` |
| `p4.json` | `4577fc1bf4cc1a6df934c3bdeb11bd7138572df38fde277957fbbb6b67bc22c5` |
| `p5.json` | `d35b489abebe883d201527e5c4245b731685a3ce829952bbdea85b2d8f88ea25` |
| `p6.json` | `1860ccbe90e76baf7c318da2040090cb56fb13c0e403c4c5a8c37ee43849afa5` |
| `p7.json` | `6ee3a035722e403eab3fbaf8c15674dba6f6bfca2346379114fedc6047384f71` |
| `p8.json` | `4cd53c7f17b4a82ba9857fc0eef925ff5a3145886eff189641a5ff820300093a` |

The hashes on disk were re-checked against this table before the first send.
Each send carried `--max-usd 1.40` (the guard's worst case on the full output
cap) and the run stops for good once actual spend totals US$0.25. A first
invocation of the ladder command failed locally — `cargo run -p clarity-lab`
is ambiguous between the `clarity-lab` and `render-probes` binaries — before
anything was sent; the sends use `cargo run -p clarity-lab --bin clarity-lab`.
One send per probe, no retries.

**The ladder as run.** One probe sent, the ladder then stopped by its own
rule: p1 accepted means the schema keywords and the cap are not the cause.

| probe | sent? | status | evidence |
|---|---|---|---|
| `p1` | yes | **200 accepted** | `finishReason: STOP`, 2 families, valid families JSON, no `fieldViolations`, no error body |
| `p2`–`p8` | no | not sent | ladder rule 1: p1 accepted ends the ladder |

**p1's answer.** p1 is the baseline: every suspect keyword present at the v1
values (except the families array bounds, `minItems` 1 / `maxItems` 2 instead
of 22–42, which every probe carries), streamed, cap 65,536. Carbon accepted
it and answered in full: two families, `courier-fee` (severity `medium`,
7 phrases, 3 regexes, `min_hits` 2) and `kyc-block` (severity `high`, 8
phrases, 3 regexes, `min_hits` 2), kebab-case ids, `sender_patterns` empty,
`modelVersion gemini-4-carbon`, `responseId 7Jb4apH6N4GsjMwP4NeRqAM`. The
merged answer text parses as the families JSON. (Cosmetic only: Carbon's own
text put spaces around the commas between regex array elements, which is
valid JSON.)

**p1's usageMetadata and cost** (`lab/probes/v1-400/runs/p1/usage.json`):

| | |
|---|---|
| `promptTokenCount` | 2,040 |
| `candidatesTokenCount` | 530 |
| `thoughtsTokenCount` | 1,745 |
| `totalTokenCount` | 4,315 |
| `trafficType` | `ON_DEMAND` |
| cost at list | **US$0.05366** |
| cost net of the promotion | US$0.02683 |

The guard's worst case for the call was US$1.327796 (input counted at 4,269
tokens, the full 65,536 output cap at list price); the actual cost is about
4% of it. Thinking again ran at about 3.3 times the visible answer.

**Running Carbon spend** (list price; net of the 50% promotional credit in
brackets): T0.3 US$0.0616 (US$0.0308) + T2.3's rejected call US$0.00 +
T2.3a p1 US$0.05366 (US$0.02683) = **US$0.11526 total (US$0.05763 net)**.
The actual-spend stop for T2.3a was US$0.25; US$0.05366 was spent, all on
p1. p2–p8 were never sent and cost nothing.

**What p1 excludes.** The v1 body and p1 differ in exactly three ways, each
verified by diffing `lab/runs/v1/request.json` against
`lab/probes/v1-400/runs/p1/request.json`:

1. the response schema's families array bounds: `minItems` 22 / `maxItems` 42
   in v1, `minItems` 1 / `maxItems` 2 in p1 — the schemas are byte-identical
   apart from those two values;
2. the user turn: 106,448 bytes in v1 (the `distill.md` template is 106,458
   bytes before `{{version}}` is substituted; the substituted turn, which is
   what v1 sends, is 106,448 bytes and 106,322 characters) against 3,592
   bytes of probe turn in p1;
3. the body size that follows from 2: 112,119 bytes against 8,537.

`systemInstruction` is byte-identical, and `generationConfig` apart from the
schema is identical (`maxOutputTokens` 65,536, `responseMimeType`
application/json). So p1's acceptance excludes, as the cause of the v1 400:

- the suspect keyword set as a whole — `pattern`, `minLength`, `maxLength`,
  `minItems`, `maxItems`, `minimum`, `maximum` and `additionalProperties` all
  reached Carbon in p1 at the v1 values and were accepted;
- the 65,536 streamed output cap and the streaming endpoint;
- `responseJsonSchema` itself, the schema's shape, `responseMimeType`, the
  system instruction, and the streaming request path (`:streamGenerateContent?alt=sse`).

**What remains.** The cause lives in exactly one of two places:

- **the families bounds values** `minItems: 22` / `maxItems: 42` — the
  keywords are proven fine, the values are not; or
- **the v1 user turn or the 112 KB body it makes** — the 106 KB of
  `distill.md` text, or the request size itself.

**Recommendation for the v1 body.** Nothing p1 tested is wrong with the v1
body's keyword set or cap: keep both unchanged. The v1 body as approved
cannot be exonerated either, so T2.3 should not resend it as-is; one
one-difference probe names the cause. The exact next step, for the user's
approval (it is outside the approved eight):

- **`p9` = p1 with `minItems: 22, maxItems: 42`** on the families array, the
  only change. If p9 is rejected, the bounds values are the cause and the
  fix is a schema change (T2.2's area): remove the families
  `minItems`/`maxItems` bounds from `lab/prompts/families.schema.json` — the
  prompt already demands at least 22 families and the core rejects an empty
  file offline, so the schema bound is redundant. (Review p2c: the core
  checks only 1 to 48 families, not the 22.) If p9 is accepted,
  the cause is in the user turn or the body size (T2.2's area for the text;
  the two travel together in v1, and bisecting the turn separates them).

Any change to the v1 body is a new hash and needs the user's approval before
T2.3 runs, as before. The T2.3a task is complete: every suspect on the
approved ladder is excluded with p1's answer as evidence, and the remaining
cause space is named above.

**p9, the one-difference probe (user-approved continuation).** p1's answer
left two suspects — the families bounds values and the v1 user turn /
112 KB body — and the closing note above named `p9` as the one probe that
separates them. The user approved p9 at T2.3a's close: the approval is
recorded on the handoff log at 404d65b ("record the p9 approval"), and
7688b6d cleared p9 to send once T2.1c had rendered it through the renderer,
so `lab/probes/v1-400/p9.json` is a renderer product like the other eight
and its README row carries the approved hash in full.

**p9's approval record.** p9 = p1 with the families array bounds set to v1's
values, `minItems: 22` / `maxItems: 42`, and nothing else — one variable
against p1's accepted baseline:

| file | sha256 | bytes | guard worst case |
|---|---|---|---|
| `p9.json` | `0d9cae400e78e7063dcfd7f59b687d9d2475703e62bee640909f1ddd8c6bd524` | 8,539 | US$1.3278 |

The sent body's hash, saved with the run as `runs/p9/request.sha256`,
re-computes to exactly this value.

**The send.** One send, as every send in this ladder: `clarity-lab send`
with `--max-usd 1.40` (the guard's worst case on the full 65,536 output
cap), no retries. The task's actual-spend stop stayed US$0.25.

**The answer: rejected, verbatim.** Carbon returned `HTTP 400
INVALID_ARGUMENT` before any generation. The whole error body
(`lab/probes/v1-400/runs/p9/error.json`) is:

```json
{
  "error": {
    "code": 400,
    "message": "Request contains an invalid argument.",
    "status": "INVALID_ARGUMENT"
  }
}
```

No `details` and no `fieldViolations` came with it: Google's front end
rejected the request before the model ran, so there was no stream, no usage
metadata and no answer to save. The run directory therefore holds exactly
three files — `request.json`, `request.sha256`, `error.json` — and that
saved body is the whole evidence, saved correctly.

**Isolation.** Diffing `runs/p1/request.json` against `runs/p9/request.json`
shows exactly two changed lines, the families bounds (`maxItems` 2 → 42,
`minItems` 1 → 22 — v1's values); everything else is byte-identical. p1 was
accepted, p9 was rejected: one variable changed, the outcome flipped, so the
families bounds values `minItems: 22` / `maxItems: 42` are the cause of the
v1 400. Nothing else remains a candidate: the keyword set, the 65,536 cap
and the streaming path were excluded by p1; `systemInstruction` and the rest
of `generationConfig` are byte-identical throughout; and the v1 user turn /
112 KB body no longer needs invoking, because v1 and p9 carry byte-identical
`responseJsonSchema`, `systemInstruction` and `generationConfig` and differ
only in the user turn (106,448 against 3,592 bytes) — the small probe turn
reproduces the rejection once the bounds sit at the v1 values.

**Cost.** Rejected before generation: **US$0.00**. Running Carbon spend is
unchanged: T0.3 US$0.0616 (US$0.0308) + T2.3's rejected call US$0.00 +
T2.3a p1 US$0.05366 (US$0.02683) + T2.3a p9 US$0.00 = **US$0.11526 total
(US$0.05763 net)**. Spent under T2.3a stays US$0.05366, inside the US$0.25
actual-spend stop.

**Final recommendation.** Remove the families array bounds
(`minItems`/`maxItems`) from `lab/prompts/families.schema.json` — T2.2's
area, opened as **T2.2a**. The bounds are redundant: the prompt already
demands at least 22 families, and the core rejects an empty file offline
(review p2c: the core checks 1 to 48 families only, not the prompt's count
or its 22 required ids; T2.1d later put `minItems: 1` back). The keyword set and the 65,536 cap stay as they are (p1 proved them
fine). Then re-render the v1 body, and the user approves the new v1 hash for
T2.3, as before.

## T2.3: what the live v1 run measured

Recorded by review-p2c from the committed run files (`lab/runs/v1/`); T2.3's
notes in `../PHASE-2-lab.md` have the full account. This answers what
question 4 left open: a large structured answer, and thinking at length.

- **Default `MEDIUM` thinking on the full prompt** (second attempt,
  `5c189cdc…`, no `minItems`): 32,841 prompt, 32,467 thought and 26 answer
  tokens, about 7.5 minutes, `finishReason: STOP` with `{"families": []}`.
  Thought plus answer stopped just under 32,768 although the streamed cap was
  65,536; the thought text is not returned, so the reading that `MEDIUM` has
  its own ceiling near 32k is inferred, not confirmed. US$0.781224 list.
- **`thinkingLevel: LOW`** (third attempt, `c9b57dd8…`, `minItems: 1`):
  32,850 prompt and 11,081 answer tokens for 38 families (about 290 answer
  tokens a family, inside the 300 to 500 estimated above for three languages,
  here English only), 147 s for the command, 392 stream events.
  `usageMetadata` carries no `thoughtsTokenCount` at all under `LOW`; the
  stream has one opaque `thoughtSignature`. US$0.35302 list.
- **Repair** (`6e5be5cc…`, the third attempt's request plus its answer and
  the gate's failures): 44,065 prompt and 11,081 answer tokens, 122 s, again
  no thought count. US$0.39788 list. Carbon changed only what the failures
  named, plus one unlisted mark of the same kind.
- **The guard's two-bytes-a-token floor** held with room: 56,076 estimated
  against 32,850 real input tokens (1.71x), and 76,066 against 44,065 for the
  repair (1.73x).
- **Schema keywords** accepted on the full prompt: everything p1 carried, with
  `minItems: 1` and no `maxItems` on the families array.

Carbon spend to date, list (net): T0.3 US$0.061624 (US$0.030812), p1
US$0.05366, second attempt US$0.781224, third US$0.35302, repair
US$0.39788; the rejected calls (the first attempt and p9) cost nothing.
Total **US$1.647408 (US$0.823704 net)**; the handoff log's US$1.647384
(US$0.823692) carries T0.3 rounded to US$0.0616.

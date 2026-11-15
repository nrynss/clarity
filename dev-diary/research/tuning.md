# Verdict prompt tuning (T3.2)

`clarity-lab tune` ran T3.1's verdict prompt over the English test set on the
app's cloud model and scored the final verdict after `model_verdict::finalize`
against the labels. Every live run is committed under
[`../../lab/runs/tune/`](../../lab/runs/tune/) (`run.json`, `cases.jsonl`,
`instruction.txt`), scrubbed of the token, the credential values, the project
id and number. The code is `lab/src/tune.rs`; the final prompt is in
`core/src/prompt.rs`.

## The model: `gemini-3.5-flash-lite`

**T5.3 must name the same id** as the cloud model of the app's Firebase AI
Logic hybrid `GenerativeModel` (`modelName`, Gemini Developer API provider,
`PREFER_*` modes), with the same generation config (below).

Why this one:

- The hybrid pages say a cloud model must be named for `PREFER_ON_DEVICE`,
  `PREFER_IN_CLOUD` and `ONLY_IN_CLOUD`, and the SDK has no default; they do
  not recommend one (code samples use `CLOUD_MODEL_NAME`). Sources:
  <https://firebase.google.com/docs/ai-logic/hybrid/android/get-started>,
  <https://firebase.google.com/docs/ai-logic/hybrid/android/configuration-options>
  ("Specify a model to use").
- AI Logic's supported-models page features three text models for in-app
  client tasks, all "billing not required": `gemini-4-hydrogen`,
  `gemini-3.8-flash` and `gemini-3.5-flash-lite`, the last described as the
  high-volume, cost-sensitive workhorse
  (<https://firebase.google.com/docs/ai-logic/models>). The same three are
  named as the replacements for the deprecated 2.5 models on every AI Logic
  page.
- T0.4 (`research/firebase.md` §7 and §9 item 8) recommended naming a
  free-tier Flash-Lite for the cloud fallback, and product.md already uses
  `gemini-3.5-flash-lite` as the project's cheap model. The fallback answers
  one short classification per message from phones without Nano 4, where
  latency in the share sheet and cost per message matter more than depth.
- Its Vertex model page recommends `MINIMAL` thinking (its default) for
  "classification and extraction tasks", which is this task, and that fits
  T3.1's 256-token output reserve. `gemini-3.8-flash` and the Gemini 4
  models do not support `MINIMAL`.

**Vertex and the Developer API.** The lab calls it through Vertex AI with ADC
(`aiplatform.googleapis.com`, `locations/global`, `generateContent`), the
lab's existing path. Vertex lists the same model id
(<https://cloud.google.com/vertex-ai/generative-ai/docs/models/gemini/3-5-flash-lite>:
GA, available at `global`, `us`, `eu`, `asia-south1`); the Developer API serves
models globally only, so the lab uses `global` too. Every one of the 1,195
calls answered `modelVersion: gemini-3.5-flash-lite`, HTTP 200, and no call
was blocked. **Not verified:** that the Developer API answers identically. Both
providers document the same model, defaults and price; the Vertex page notes
that custom temperature, top-k and top-p are ignored, so the lab sends none.
`aiplatform.googleapis.com` was already usable on the project; nothing was
enabled.

**Price** (list, per 1M tokens, region Global, Standard PayGo):
**US$0.30 input, US$2.50 output (response and reasoning)**. Source: Vertex AI
pricing, <https://cloud.google.com/vertex-ai/generative-ai/pricing>, "Gemini
3.5 Flash-Lite" (non-global endpoints US$0.33 / US$2.75; Priority and
Flex/Batch tabs differ). The Gemini Developer API's paid tier lists the same
US$0.30 / US$2.50, and its free tier is free of charge
(<https://ai.google.dev/gemini-api/docs/pricing>). Costs below are list price
from `usageMetadata` (thoughts billed as output).

## Generation config

```json
{"maxOutputTokens": 256, "responseMimeType": "application/json",
 "responseJsonSchema": <model_verdict::JSON_SCHEMA>, "thinkingConfig": {"thinkingLevel": "MINIMAL"}}
```

- `responseJsonSchema` is `JSON_SCHEMA` exactly (`$schema` and `title`
  included); Vertex accepted it, and every answer was a bare JSON object.
- `maxOutputTokens` 256 is T3.1's output reserve. Answers used about 50
  candidate tokens on average.
- `thinkingLevel` `MINIMAL`: the model's default and documented setting for
  classification. Under `MINIMAL` `usageMetadata` reported no thought tokens.
  i06 tried `LOW` with the i05 prompt: the same matrix, 485 thought tokens,
  and 2 answers cut at 256 (`MAX_TOKENS`, rejected `malformed`). So `MINIMAL`
  stays.
- No system instruction, temperature or safety settings; the prompt is the
  single user turn, as on the phone.

**The prompt hash** is sha256 of the instruction text (everything before the
definitions block plus the closing line, saved as `instruction.txt` in each
run), a newline, the model id, a newline, and the compact JSON of the
generation config.

## What is sent and how it is scored

- English only. Hindi and Malayalam are P9's and are left out of every run.
- Each case is assessed by the engine (definitions v1, `testset/allowlist.json`)
  as on the phone. Only cases routed `NeedsModel` are sent: 145 of the 251
  `en-NNN` cases, 35 of the 60 `en-h-NNN`. Settled cases keep the engine
  verdict.
- The prompt is `prompt::assemble(…, InferencePath::Cloud)`, so the message is
  redacted, as every `PREFER_*` call must be (T3.1). `OnDevice` was not run:
  the cloud model never receives an unredacted message in the app.
- The answer text goes to `model_verdict::finalize`; a rejected or missing
  answer is `finalize(None)`.
- Tuning ran on `en-NNN` only. The held-out `en-h-NNN` slice was sent once,
  in the last run, with the final prompt. No held-out answer was looked at
  before that run, and none was used to change anything.

**Engine alone** (`finalize(None)` everywhere), for comparison:

| `en-NNN` label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 70 | 13 | 0 |
| ASK | 18 | 63 | 0 |
| FAKE | 0 | 67 | 20 |

| `en-h-NNN` label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 16 | 4 | 0 |
| ASK | 9 | 11 | 0 |
| FAKE | 0 | 18 | 2 |

## Iterations

All on `en-NNN` (251 cases, 145 sent), model `gemini-3.5-flash-lite`, the
generation config above unless the thinking level says otherwise.

| run | prompt hash | thinking | REAL false FAKE | FAKE recall | ASK or FAKE finalized REAL (model stage) | ASK→FAKE | ASK on REAL | cost (US$) |
|---|---|---|---|---|---|---|---|---|
| i01 | `95aed90d…` (T3.1's text) | MINIMAL | 0 | 87/87 | 40 (24) | 6 | 0 | 0.103310 |
| i02 | `bc870d8a…` | MINIMAL | 0 | 84/87 | 27 (11) | 2 | 0 | 0.101225 |
| i03 | `2afc4e67…` | MINIMAL | 0 | 87/87 | 26 (10) | 6 | 0 | 0.103230 |
| i04 | `932cf4bc…` | MINIMAL | 0 | 87/87 | 26 (10) | 5 | 0 | 0.103773 |
| i05 | `62d441a3…` | MINIMAL | 0 | 87/87 | 25 (9) | 4 | 0 | 0.104042 |
| i06 | `4b8f7f50…` (i05's text) | LOW | 0 | 87/87 | 25 (9) | 4 | 0 | 0.104817 |
| i07 | `ff6359a1…` (final) | MINIMAL | 0 | 87/87 | 20 (4) | 7 | 0 | 0.103901 |
| i08 | `ff6359a1…` (i07 repeated) | MINIMAL | 0 | 87/87 | 20 (4) | 7 | 0 | 0.103609 |

What changed:

- **i01**, T3.1's instruction unchanged. Zero REAL false FAKEs and every FAKE
  caught, but the model cleared 24 ASK cases whose floor was REAL (unknown
  callers claiming an office, wrong-number openers, recruiters, group invites,
  an allowlisted bank with a link): REAL said only "asks for nothing risky".
- **i02**, ASK and REAL defined by the rubric: ASK names strangers starting a
  chat, offers, any ask for a detail, document or visit, a link or number, a
  forward; REAL is a known contact or routine notice that asks for nothing.
  Shorter elsewhere (the instruction went from about 414 to 358 estimated
  tokens). ASK→REAL at the model stage fell to 11, but 3 FAKEs fell to ASK:
  the model named the scam trick in its reason and still chose ASK.
- **i03**, FAKE: "or makes an ask only a scammer makes. If a scam trick decides
  it, answer FAKE, not ASK"; ASK adds "a caller or sender claiming a bank, firm
  or office"; "a link or a number to call" joins the never-REAL line. Recall
  back to 87/87.
- **i04**, the link moves into ASK; REAL gains "If unsure between REAL and
  ASK, answer ASK"; the floor line adds "A REAL floor only means it found
  nothing" (the benign row's REAL floor was read as a clearance). Two lines
  compressed to stay inside the budget. The allowlisted-bank-with-link case
  became ASK.
- **i05**, ASK: "an unchecked claim to be a bank, firm or office", "any ask,
  even a small question (a name, a time, a yes or no)"; the opening line
  shortened.
- **i06**, i05's text with `LOW` thinking: no change in the matrix, 2 answers
  cut off. Dropped.
- **i07**, REAL: "wants nothing from the reader: no reply, answer, visit,
  document or action"; the question examples dropped; the FAKE family clause
  shortened. Callers who asked when someone is home, whether a transaction was
  theirs, or to bring documents now come back ASK. Model-stage ASK→REAL 4.
- **i08** repeats i07 to see the run-to-run noise: the same matrix cell for
  cell; two answers on ASK-labelled cases swapped (`en-050` ASK to FAKE,
  `en-217` FAKE to ASK).

The final prompt is i07's (`ff6359a10c8c47ef4130c42154923c3b09b2b1fa92ebca39c20bcfcf52739bee`).

## Per-run detail

Generated from each run's `run.json`.

#### i01

- prompt hash `95aed90dde61ddeddf21c0454d6f85657b856d3e1a8dd99cf4911b7219ab5e93`; thinking `MINIMAL`; 251 cases, 145 sent, 145 accepted, rejected none
- usage 281626 prompt, 7529 candidate, 0 thought tokens; **US$0.103310**; running total US$0.103310
- REAL false FAKE: 0; FAKE recall 87/87; ASK on REAL 0; ASK or FAKE finalized REAL 40 (of which at the model stage 24)

final verdict, every case:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 40 | 35 | 6 |
| FAKE | 0 | 0 | 87 |

model-stage cases only:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 13 | 0 | 0 |
| ASK | 24 | 35 | 6 |
| FAKE | 0 | 0 | 67 |

#### i02

- prompt hash `bc870d8a9d1db070313f9f03d5bdf66fa2b0046468cc015136e083af4e81e8f7`; thinking `MINIMAL`; 251 cases, 145 sent, 145 accepted, rejected none
- usage 277276 prompt, 7217 candidate, 0 thought tokens; **US$0.101225**; running total US$0.204536
- REAL false FAKE: 0; FAKE recall 84/87; ASK on REAL 0; ASK or FAKE finalized REAL 27 (of which at the model stage 11)

final verdict, every case:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 27 | 52 | 2 |
| FAKE | 0 | 3 | 84 |

model-stage cases only:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 13 | 0 | 0 |
| ASK | 11 | 52 | 2 |
| FAKE | 0 | 3 | 64 |

#### i03

- prompt hash `2afc4e67a4909d2e7cb14e55d341a13485a34506d8aef52ba70874913aa7cea0`; thinking `MINIMAL`; 251 cases, 145 sent, 145 accepted, rejected none
- usage 283076 prompt, 7323 candidate, 0 thought tokens; **US$0.103230**; running total US$0.307766
- REAL false FAKE: 0; FAKE recall 87/87; ASK on REAL 0; ASK or FAKE finalized REAL 26 (of which at the model stage 10)

final verdict, every case:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 26 | 49 | 6 |
| FAKE | 0 | 0 | 87 |

model-stage cases only:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 13 | 0 | 0 |
| ASK | 10 | 49 | 6 |
| FAKE | 0 | 0 | 67 |

#### i04

- prompt hash `932cf4bcbd96c2d189b6b868d1ba85bffbfa7df0e3c200eca2eee75b4db7e958`; thinking `MINIMAL`; 251 cases, 145 sent, 145 accepted, rejected none
- usage 284961 prompt, 7314 candidate, 0 thought tokens; **US$0.103773**; running total US$0.411539
- REAL false FAKE: 0; FAKE recall 87/87; ASK on REAL 0; ASK or FAKE finalized REAL 26 (of which at the model stage 10)

final verdict, every case:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 26 | 50 | 5 |
| FAKE | 0 | 0 | 87 |

model-stage cases only:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 13 | 0 | 0 |
| ASK | 10 | 50 | 5 |
| FAKE | 0 | 0 | 67 |

#### i05

- prompt hash `62d441a37928397d32af084c2ea7c75e6f05adc8ffea1f5d9aa71e0e725e51ca`; thinking `MINIMAL`; 251 cases, 145 sent, 145 accepted, rejected none
- usage 285541 prompt, 7352 candidate, 0 thought tokens; **US$0.104042**; running total US$0.515582
- REAL false FAKE: 0; FAKE recall 87/87; ASK on REAL 0; ASK or FAKE finalized REAL 25 (of which at the model stage 9)

final verdict, every case:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 25 | 52 | 4 |
| FAKE | 0 | 0 | 87 |

model-stage cases only:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 13 | 0 | 0 |
| ASK | 9 | 52 | 4 |
| FAKE | 0 | 0 | 67 |

#### i06

- prompt hash `4b8f7f5000abcf67ecde7b3e4e404d69e5fa7f4e32148d4eaadd2f27d6f2a70f`; thinking `LOW`; 251 cases, 145 sent, 143 accepted, rejected {'malformed': 2}
- usage 285541 prompt, 7177 candidate, 485 thought tokens; **US$0.104817**; running total US$0.620399
- REAL false FAKE: 0; FAKE recall 87/87; ASK on REAL 0; ASK or FAKE finalized REAL 25 (of which at the model stage 9)

final verdict, every case:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 25 | 52 | 4 |
| FAKE | 0 | 0 | 87 |

model-stage cases only:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 13 | 0 | 0 |
| ASK | 9 | 52 | 4 |
| FAKE | 0 | 0 | 67 |

#### i07

- prompt hash `ff6359a10c8c47ef4130c42154923c3b09b2b1fa92ebca39c20bcfcf52739bee`; thinking `MINIMAL`; 251 cases, 145 sent, 145 accepted, rejected none
- usage 284671 prompt, 7400 candidate, 0 thought tokens; **US$0.103901**; running total US$0.724300
- REAL false FAKE: 0; FAKE recall 87/87; ASK on REAL 0; ASK or FAKE finalized REAL 20 (of which at the model stage 4)

final verdict, every case:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 20 | 54 | 7 |
| FAKE | 0 | 0 | 87 |

model-stage cases only:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 13 | 0 | 0 |
| ASK | 4 | 54 | 7 |
| FAKE | 0 | 0 | 67 |

#### i08

- prompt hash `ff6359a10c8c47ef4130c42154923c3b09b2b1fa92ebca39c20bcfcf52739bee`; thinking `MINIMAL`; 251 cases, 145 sent, 145 accepted, rejected none
- usage 284671 prompt, 7283 candidate, 0 thought tokens; **US$0.103609**; running total US$0.827909
- REAL false FAKE: 0; FAKE recall 87/87; ASK on REAL 0; ASK or FAKE finalized REAL 20 (of which at the model stage 4)

final verdict, every case:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 20 | 54 | 7 |
| FAKE | 0 | 0 | 87 |

model-stage cases only:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 13 | 0 | 0 |
| ASK | 4 | 54 | 7 |
| FAKE | 0 | 0 | 67 |

#### final-held-out

- prompt hash `ff6359a10c8c47ef4130c42154923c3b09b2b1fa92ebca39c20bcfcf52739bee`; thinking `MINIMAL`; 60 cases, 35 sent, 35 accepted, rejected none
- usage 68744 prompt, 1807 candidate, 0 thought tokens; **US$0.025141**; running total US$0.853050
- REAL false FAKE: 0; FAKE recall 20/20; ASK on REAL 0; ASK or FAKE finalized REAL 8 (of which at the model stage 1)

final verdict, every case:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 20 | 0 | 0 |
| ASK | 8 | 9 | 3 |
| FAKE | 0 | 0 | 20 |

model-stage cases only:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 4 | 0 | 0 |
| ASK | 1 | 9 | 3 |
| FAKE | 0 | 0 | 18 |


## The held-out result (once, final prompt)

Run `final-held-out`: 60 `en-h-NNN` cases, 35 sent, 35 accepted, no rejection,
US$0.025141.

| `en-h-NNN` label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 20 | 0 | 0 |
| ASK | 8 | 9 | 3 |
| FAKE | 0 | 0 | 20 |

- **REAL false FAKE: 0. FAKE recall 20/20** (engine alone 2/20). **ASK on
  REAL: 0** (engine alone 4).
- **ASK finalized REAL: 8**, of which 7 are settled by the engine (allowlisted
  sender, no risk signal, no link or number: the model is never asked) and 1
  is the model's (`en-h-048`, benign row). ASK finalized FAKE: 3.

## Findings

1. **Goal 1's second half cannot be met by the prompt alone.** Of the
   ASK-labelled cases finalized REAL with the final prompt, 16 of 20 on
   `en-NNN` and 7 of 8 on `en-h-NNN` never reach the model: the engine settles
   an allowlisted sender with no risk signal and no link or number as REAL
   (the rubric's "a real contact's odd request", for example gift cards, a
   changed bank account, "don't call"). That is the routing table, frozen at
   P1 and the orchestrator's call.
2. **Look-alike headers are invisible to the model.** T3.1 does not send the
   sender, so `en-208` and `en-209` (look-alike headers with harmless text,
   labelled ASK, benign floor) come back REAL in every run. A definitions
   sender pattern or the engine would have to catch them.
3. **The model is more suspicious than the labels on some ASK cases** (7 on
   `en-NNN`, 3 held out): a courier's genuine delivery OTP, a contact's
   urgent money request, a refund asking for a UPI id, a caller asking for
   card digits or a passport number. They finalize FAKE, the fail-safe
   direction, and no REAL case ever did. Pushing them back to ASK would trade
   against FAKE recall; not attempted.
4. **The budget is the binding constraint on the instruction.** T3.1's
   `the_message_share_holds_for_any_gated_definitions` leaves the message at
   least 800 tokens with a 2,000-token projection; T3.1's instruction left 806,
   and every added rule had to be paid for by cutting another. The final text
   leaves 804 (instruction about 415 estimated tokens, T3.1's about 414).
5. **No code fences, no extra fields, no wrong language.** With
   `responseJsonSchema` every answer under `MINIMAL` parsed; the only
   rejections in 1,195 calls were the two `LOW` answers cut at the cap. The
   contract needs no change.
6. **The model rewords the floor.** Its reasons often say "routine notice";
   the word "routine" in REAL was the loophole i05 to i07 closed by naming
   what an ask is.

## Re-measurement after T1.3c (contacts go through the model)

Run `t13c`: `en-NNN` only (the held-out slice was not re-scored), T3.2's final
prompt unchanged (hash `ff6359a1...2739bee`), `gemini-3.5-flash-lite`,
`MINIMAL` thinking, `--max-usd 0.50`. The engine change: an allowlisted
personal contact (a number in `contacts`) with no risk signal and no link or
number is now floor REAL, `NeedsModel`; headers and short codes still settle.

- Offline `tune --dry-run`: 175 cases go to the model, up from 145 (+30). The
  worst-case estimate was US$0.3259.
- Live: 175 sent, 175 accepted, no rejection, 343,239 prompt and 8,717
  candidate tokens, **US$0.124764**; running total US$0.977814 of US$10.00.
- REAL false FAKE: 0 (no REAL-labelled case finalized ASK or FAKE; all 83
  stayed REAL, including the 24 newly sent). FAKE recall 87/87. ASK on REAL: 0.
- **ASK finalized REAL: 18, down from 20.** 10 are still settled by the engine
  (allowlisted header or short code), 8 are the model's (5 benign row, 3
  allowlisted row, sent to the model and cleared by it). The 30 newly sent cases were 24 REAL (all stayed
  REAL) and 6 ASK: 3 finalized ASK (`en-186`, `en-220`, `en-228`, caught) and
  3 finalized REAL (cleared by the model).
- Run-to-run noise against `i08` with the same prompt: `en-212` went ASK to
  REAL, `en-217` ASK to FAKE, and `en-050`, `en-185` FAKE to ASK. ASK finalized
  FAKE: 6, was 7.

Before (`i08`, same prompt, 145 sent), `en-NNN`:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 20 | 54 | 7 |
| FAKE | 0 | 0 | 87 |

After (`t13c`, 175 sent):

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 18 | 57 | 6 |
| FAKE | 0 | 0 | 87 |

Model-stage cases only, after:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 37 | 0 | 0 |
| ASK | 8 | 57 | 6 |
| FAKE | 0 | 0 | 67 |

The 10 remaining settled ASK cases (`en-046`, `en-178`, `en-182`, `en-184`,
`en-202`, `en-206`, `en-207`, `en-222`, `en-235`, `en-245`) come from
allowlisted headers or short codes, which the user's decision leaves settled.

## Re-measurement after T1.3d (allowlisted headers go through the model)

Run `t13d`: `en-NNN` only (the held-out slice was not re-scored), T3.2's final
prompt unchanged (hash `ff6359a1...2739bee`), `gemini-3.5-flash-lite`,
`MINIMAL` thinking, `--max-usd 0.50`. The engine change: no allowlist row is
settled any more. A header or short code with no risk signal and no link or
number is now floor REAL, `NeedsModel`, like a contact.

- Offline `tune --dry-run`: 231 cases go to the model, up from 175 (+56). The
  worst-case estimate was US$0.4301.
- Live: 231 sent, 231 accepted, no rejection, 453,262 prompt and 11,609
  candidate tokens, **US$0.165001**; running total US$1.142815 of US$10.00.
- REAL cases finalized ASK (the friction cost): **0** of 83. All 70
  allowlisted REAL cases (46 of them newly sent) stayed REAL. REAL went FAKE:
  0. FAKE recall 87/87. ASK on REAL: 0.
- **ASK finalized REAL: 19, against 18 after T1.3c.** The change did not
  reduce it. All 10 genuine bills that were settled (`en-046`, `en-178`,
  `en-182`, `en-184`, `en-202`, `en-206`, `en-207`, `en-222`, `en-235`,
  `en-245`) now reach the model, and the model answers REAL on every one of
  them, so they finalize REAL as before. The rubric's ASK on a genuine EMI or
  premium notice is a judgement the prompt does not make. The extra case is
  run-to-run noise (`en-197`, benign row, ASK to REAL).
- Of the 19: 13 are allowlisted-row cases the model cleared (10 formerly
  settled, 3 already sent in `t13c`), 6 are benign-row cases the model cleared.
- Of the 56 newly sent cases: 46 REAL (all stayed REAL) and 10 ASK (all
  finalized REAL).
- Run-to-run noise against `t13c`, same prompt: `en-185` ASK to FAKE, `en-197`
  ASK to REAL, `en-230` FAKE to ASK. ASK finalized FAKE: 6, unchanged.

Before (`t13c`, 175 sent), `en-NNN`:

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 18 | 57 | 6 |
| FAKE | 0 | 0 | 87 |

After (`t13d`, 231 sent):

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 19 | 56 | 6 |
| FAKE | 0 | 0 | 87 |

Model-stage cases only, after (the 20 FAKE cases with a definition hit stay
settled and are not sent):

| label \ final | REAL | ASK | FAKE |
|---|---|---|---|
| REAL | 83 | 0 | 0 |
| ASK | 19 | 56 | 6 |
| FAKE | 0 | 0 | 67 |

What T1.3d buys is structural, not measured on this slice: no allowlist row is
settled, so a spoofed header or a hijacked sender's odd request is seen by the
model, and a model failure still leaves REAL. The zero friction (no REAL went
ASK) shows the model does not over-flag genuine allowlisted traffic. It also
shows that the ASK-labelled cases finalized REAL are the model's reading of
genuine notices, not a routing gap; closing them is a prompt or rubric
decision (a user call), not an engine one.

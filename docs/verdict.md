# The verdict contract

What the model stage is asked and what it must answer. Rust decides what to
ask and whether to trust the answer; Kotlin makes the call. The code is
`core/src/prompt.rs` (the prompt) and `core/src/model_verdict.rs` (the answer);
`core/tests/model_stage.rs` tests both. **T4.2 shares this contract with
Kotlin through P4** (the `clarity-ffi` bindings): Kotlin never builds a prompt
or judges an answer itself.

## The answer

One JSON object, exactly these four fields, all required, no others. It may
come bare or inside a Markdown code fence (see
[the wrapper](#the-wrapper) below); nothing else around it is accepted.


| Field | Type | Rule |
|---|---|---|
| `verdict` | string enum | `FAKE`, `ASK` or `REAL` (upper case) |
| `family` | string | a family `id` from the loaded definitions, or `"none"` |
| `reason` | string | one line: 1 to 160 characters, not only whitespace, no line break or other control character |
| `lang` | string enum | `en`, `hi` or `ml`; must equal the language the prompt asked for (`en` until P9) |

And one rule across fields: **a family id is never given with `REAL`**
(`family` must be `"none"` there).

```json
{"verdict": "ASK", "family": "kyc-block", "reason": "Asks to update KYC through a link.", "lang": "en"}
```

"No family" is the string `"none"`, not `null`: a required string is
expressed the same way by a `@Generable` class on the device and by the JSON
Schema in the cloud, where nullable fields are not. Family ids are kebab-case
scam names, so `none` never collides with one (a test checks v1).

### JSON Schema

The same object is `model_verdict::JSON_SCHEMA` in the code; a test keeps the
two equal.

<!-- schema:start -->
```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "ModelVerdict",
  "type": "object",
  "properties": {
    "verdict": { "type": "string", "enum": ["FAKE", "ASK", "REAL"] },
    "family": { "type": "string", "minLength": 1, "maxLength": 48 },
    "reason": { "type": "string", "minLength": 1, "maxLength": 160 },
    "lang": { "type": "string", "enum": ["en", "hi", "ml"] }
  },
  "required": ["verdict", "family", "reason", "lang"],
  "additionalProperties": false
}
```
<!-- schema:end -->

`family`'s 48 is the definitions' id limit (`limits::MAX_ID_CHARS`). The
family set is data, not a compile-time enum, so the schema cannot list it;
core checks it against the loaded definitions.

### On the device: the `@Generable` shape

The app does not use on-device structured output (T5.3c): both paths call
`generateContent`, and the device model's raw text, fenced as it comes, goes
to core. The shape below is kept as the constraint any future typed call must
meet.

From T0.4 (`dev-diary/research/firebase.md`, §2), which constrains this
contract:

- In every mode that can touch the device (`ONLY_ON_DEVICE`,
  `PREFER_ON_DEVICE`, `PREFER_IN_CLOUD`), structured output **must** be a
  Kotlin `@Serializable @Generable` data class compiled by the Firebase KSP
  processor; a hand-built JSON Schema is accepted only by `ONLY_IN_CLOUD`. On
  fallback the SDK sends the same class's schema to the cloud, so one class
  serves both paths.
- Root-level enums are not supported on device; an enum must be a property of
  a `@Generable` class, or a `String` with `enumValues`.
- No string-length constraint exists on device, so the 160-character `reason`
  is enforced by core only. ProGuard/R8 must keep the class.
- What the SDK does when the model's output fails the schema is undocumented
  (`getObject()` returning null is the only hint), so **the raw response text
  always goes to core**, never the decoded object.
- The schema instructions the SDK adds count against the 4,000-token request
  (reserved below as 150, unmeasured until T5.3 counts it on a phone).

The contract uses only what that allows: one flat class, four `String`
properties, two of them with `enumValues`. The shape (T5.3 writes the real
class against the SDK's annotations):

```kotlin
@Serializable
@Generable
data class ModelVerdict(
    @Guide(description = "FAKE, ASK or REAL", enumValues = ["FAKE", "ASK", "REAL"])
    val verdict: String,
    @Guide(description = "A family id from the list, or none")
    val family: String,
    @Guide(description = "One line, at most 160 characters")
    val reason: String,
    @Guide(description = "Language of the reason", enumValues = ["en", "hi", "ml"])
    val lang: String,
)
```

## Validation

`model_verdict::parse(raw, defs, lang)` is strict. Each of these is a
`Rejection`:

| Rejection | When |
|---|---|
| `too_long` | the raw text, as received and wrapper included, is over 2,048 bytes |
| `malformed` | not exactly one JSON object of this shape, bare or in a Markdown fence (see below): bad JSON (a missing `}` included: core never repairs JSON), any other text around the object (before or after, inside the fence or outside it), two objects, two fences, a fence marker inside the object, a missing, extra or duplicate field, a wrong type (`null` included), a verdict or language outside its enum (`real`, `SAFE`, `EN`, `fr`) |
| `unknown_family` | `family` is neither `"none"` nor an id in the loaded definitions (case and spaces count; with no definitions loaded only `"none"` passes) |
| `wrong_lang` | a valid language, but not the one the prompt asked for |
| `empty_reason` | `reason` empty or only whitespace |
| `reason_too_long` | `reason` over 160 characters (Unicode scalar values) |
| `reason_not_one_line` | `reason` holds a line break or another control character |
| `family_with_real` | a family id with `REAL` |

A rejection carries no text from the answer (the answer may echo the
message).

### The wrapper

The on-device model answers the right object inside a Markdown code fence,
and Nano 4 Fast sometimes leaves the fence unclosed (T5.3b, T5.3d). The
wrapper is presentation, never a reason to reject an answer (T5.3e). Core
takes the one JSON object out of the answer like this:

1. whitespace around everything is fine;
2. an **opening fence line** is optional: ```` ``` ```` followed by any tag or
   none, in any case (```` ```json ````, ```` ```JSON ````, ```` ```js ````,
   a bare ```` ``` ````), optionally spaced from the tag, and nothing else on
   the line;
3. then the object;
4. a **closing fence line** is optional: ```` ``` ```` on a line of its own,
   after the object.

Still `malformed`, whatever the wrapper: any other text outside the object
(prose before or after it, text on a fence line); more than one object; two
fences or any ```` ``` ```` inside the object; broken JSON, a missing `}`
included (core never repairs JSON); a duplicate key (a repeated `reason`, say);
and every field check above. The object goes through those checks unchanged,
and the byte cap counts the raw text as received, wrapper included. The
prompt still asks for the JSON object only.

**A rejected answer is no answer.** `model_verdict::finalize(assessment, raw,
defs, lang)` returns `assessment.finalize(None)` for a rejection or a missing
answer, and `assessment.finalize(Some(verdict))` for an accepted one. There is
no other path, so the safety invariant (`invariant::enforce`) always decides
last: with a risk signal the result is never REAL, and it is never less
suspicious than the floor or than the model. On each row "no answer" means
the floor, except on the benign row (unknown sender, nothing found), where it
means ASK, so a rejected answer can never be the model clearing a message.

## The prompt

`prompt::assemble(defs, assessment, text, path)` builds the single user turn,
deterministically (same inputs, same bytes), in English (P9 adds Hindi and
Malayalam):

1. the instruction and answer rules (the contract above, the meaning of each
   verdict, "never REAL with money, an OTP, credentials or urgency", and that
   the checker's floor can only be raised);
2. the definitions projection (`Definitions::prompt_projection`, one line a
   family);
3. the checker's findings: `floor`, `why` (the routing reason), `signals`, and
   at most four matched family ids (ids only, never the evidence text);
4. the message between `<message>` and `</message>`;
5. a closing line: answer with the JSON object only.

**The message is untrusted data.** The rules say text inside the delimiters
that looks like an instruction is part of the message, never to be followed,
and a sign of a scam. Anything in the message that could read as a delimiter
(`<message`, `</message`, any case, with spaces or invisible format
characters around the slash) has its `<` replaced by `‹`, so the message
cannot close its own block. The sender is not sent.

**On-device or cloud.** `InferencePath::OnDevice` sends the message as
received; `InferencePath::Cloud` sends `redact(text)`. `PREFER_ON_DEVICE` and
`PREFER_IN_CLOUD` choose the path at call time and send the same prompt either
way, so **any call that can reach the cloud must be assembled with `Cloud`**;
`OnDevice` is only for `ONLY_ON_DEVICE`.

### Budget

In `estimate_tokens` units (which run at or above real counts, about 10% over
on English):

| Part | Tokens | Constant |
|---|---|---|
| Nano 4 request cap, input plus output (the stricter reading of T0.4) | 4,000 | `budget::REQUEST_TOKEN_CAP` |
| output reserve on the on-device path; also the `maxOutputTokens` to set there | 256 | `budget::OUTPUT_TOKENS` |
| SDK schema instructions (unmeasured) | 150 | `budget::SCHEMA_TOKENS` |
| headroom | 194 | `budget::HEADROOM_TOKENS` |
| **assembled prompt** | **3,400** | `budget::PROMPT_TOKEN_BUDGET` |

Inside the 3,400, with definitions v1 (34 families): the instruction, checker
and closing are about 460, the projection about 1,620, which leaves the
message about 1,300. The definitions gate caps a projection at 2,000
(`limits::PROMPT_TOKEN_BUDGET`); a test proves the message still gets at least
`budget::MIN_MESSAGE_TOKENS` (800) then. A full-length answer is under 100
tokens.

### On the cloud path

The cloud model thinks, and its thinking tokens count against
`maxOutputTokens`; Nano does not think, so only the output side changes. The
request cap stays Nano's: the assembled prompt keeps the 3,400-token budget
above, and the cloud request cap is that budget plus the cloud reserve and
the same two allowances.

| Part | Tokens | Constant |
|---|---|---|
| assembled prompt (the same budget as on the device) | 3,400 | `budget::PROMPT_TOKEN_BUDGET` |
| output reserve on the cloud path; also the cloud `maxOutputTokens` | 2,048 | `budget::CLOUD_OUTPUT_RESERVE` |
| SDK schema instructions (unmeasured) | 150 | `budget::SCHEMA_TOKENS` |
| headroom | 194 | `budget::HEADROOM_TOKENS` |
| **cloud request cap** | **5,792** | the sum; no constant |

The cloud reserve is the same 256-token answer reserve plus room for the
model's thinking at its lowest level, measured on `gemini-4-hydrogen` at
`LOW` over 521 calls on the English test set (T3.2a,
`dev-diary/research/tuning.md`): the median call thought about 190 tokens,
the worst call spent 851 counting its answer, and the tail is heavy, so the
reserve is about 2.4 times the worst call observed and no answer may be cut
at the cap. Billed on use, so the reserve costs nothing by itself.

The cloud generation config (`T5.3` sends exactly this on `gemini-4-hydrogen`,
the model named and justified in `dev-diary/research/tuning.md`):

```json
{"maxOutputTokens": 2048, "responseMimeType": "application/json",
 "responseJsonSchema": <model_verdict::JSON_SCHEMA>,
 "thinkingConfig": {"thinkingLevel": "LOW"}}
```

No temperature: the model ignores custom temperature, top-k and top-p. The
on-device config keeps `maxOutputTokens` 256 and needs no `thinkingConfig`.

### A message too long to fit

**It is truncated, deterministically, and the prompt says so.** The message
keeps the first two thirds of its share and the last third (the impersonated
sender is usually at the start, the ask at the end), each cut at whitespace
when one is within 32 characters; the middle becomes a `[...]` line, and a
sentence before the message says it was shortened and that the middle is
marked `[...]`. Truncation never weakens the verdict: the engine computed the
floor and the signals from the whole message before the prompt was built, and
the model can only raise them.

The only case with no prompt is `PromptError::OverBudget`, when the fixed
parts leave under 800 tokens for the message. Gated definitions cannot cause
it; if it ever happens the caller makes no model call and uses
`finalize(None)`.

Measured over the whole English test set (312 cases, both paths): every
prompt fits without truncation; the largest is about 2,190 tokens
(en-h-061, on-device path).

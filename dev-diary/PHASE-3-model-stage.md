# P3: Model stage

What the on-device model is asked, and how its answer is trusted. Rust decides what to ask the model and whether to trust the answer; Kotlin makes the call (product.md).

Read first: [`../product.md`](../product.md) (Verdicts, Architecture); `research/firebase.md` (T0.4: structured output and prompt size on Nano 4); `core/src/engine.rs`, `core/src/invariant.rs`.

---

### T3.1: Verdict prompt and verdict contract ★
```yaml
requires:   [T1.3, T2.3]
fixture-ok: yes
size:       M · frontier
owns:       core/src/prompt.rs, core/src/model_verdict.rs, core/tests/model_stage.rs, docs/verdict.md
status:     in-review
```
- **Prompt assembly** in core (English; P9 adds Hindi and Malayalam): the definitions projection, the message (redacted where the path is cloud), the engine's floor and signals, and the instruction to answer in the verdict schema. Deterministic and within the budget T0.4 measured for Nano 4.
- **The verdict schema:** a small JSON object (verdict, family id or none, one-line reason, with a language field so P9 needs no schema change) usable as structured output on both the on-device and cloud paths.
- **Validation:** parse the model's answer strictly; unknown family ids, wrong language, malformed JSON or an over-long reason are rejected and treated as no answer (`finalize(None)`), never as REAL.

`lib.rs` re-exports go through T1.1's owner or a handoff note (README, Shared files).

**Done when:** a model answer of REAL on a risky message finalizes to ASK (test); malformed or hostile answers finalize to the floor (tests, including prompt-injection text inside the message); the schema is in `docs/verdict.md` and shared with Kotlin through P4.

**Notes (T3.1, in review).** The contract is in `docs/verdict.md`; the code is `core/src/prompt.rs` and `core/src/model_verdict.rs`, tested by `core/tests/model_stage.rs` (20 tests, all against the real v1 and the real English test set; no model call). `lib.rs` gained only `pub mod model_verdict; pub mod prompt;` and the re-exports `ModelVerdict`, `Rejection`, `InferencePath`, `Prompt`. No engine, invariant or definitions change; no new dependency; `Cargo.lock` unchanged.

- *Budget* (in `estimate_tokens` units, `prompt::budget`): request cap 4,000 read as input plus output; 256 output reserve (also the `maxOutputTokens` to set); 150 for the SDK's schema instructions (unmeasured); 194 headroom on top of the estimate's own ~10% margin; **3,400 for the assembled prompt**. Under v1 (34 families): projection ~1,624, instruction plus checker plus closing ~460, message share ~1,300. With the worst checker findings and the largest projection the gate allows (2,000) the message still gets ~806, above `MIN_MESSAGE_TOKENS` = 800 (tested). The whole English test set (311 cases, both paths) fits without truncation; the largest prompt is ~2,189 (en-h-061, on-device). A 92,592-character message truncates to ~3,397.
- *Long-message rule: truncate.* Keep the first two thirds of the message's share and the last third, cut at whitespace within 32 characters, a `[...]` line in the middle, and a sentence before the message saying it was shortened. Safe because the floor and signals come from the whole message before the prompt is built. `PromptError::OverBudget` (no model call, `finalize(None)`) exists only as a guard; gated definitions cannot reach it.
- *Schema:* `{"verdict": FAKE|ASK|REAL, "family": id or "none", "reason": 1-160 chars one line, "lang": en|hi|ml}`, all required, nothing else, no family with REAL. "No family" is the string `"none"`, not `null`, so one flat `@Generable` class of four `String`s (two with `enumValues`) matches the cloud JSON Schema exactly. Rejections (`malformed`, `unknown_family`, `wrong_lang`, `empty_reason`, `reason_too_long`, `reason_not_one_line`, `family_with_real`, `too_long`) all become `finalize(None)`; accepted answers go through `Assessment::finalize`. Code fences and any text around the object are rejected.
- *The message is data:* between `<message>` and `</message>`; any `<message`/`</message` inside it (any case, spaces or format characters around the slash) has its `<` replaced by `‹`. The sender is not sent; hits are listed by family id only.
- *For T3.2:* tune the instruction text in `prompt::instruction`, keeping the field contract; if the cloud stand-in wraps answers in code fences, that is a finding to report (the contract rejects them), not a reason to loosen `parse` silently. `Prompt::message_share` and `Prompt::estimated_tokens` are there for the run log. `model_verdict::finalize` returns the rejection kind for the confusion matrix.
- *For T4.2:* expose `prompt::assemble(defs, assessment, text, path)` (or an `Assessment` method taking the text and path) returning the prompt text, `lang` and `truncated`, and `model_verdict::finalize(assessment, raw?, defs, lang)` returning the verdict plus the rejection kind; `JSON_SCHEMA` for an `ONLY_IN_CLOUD` call. Kotlin passes the raw response text, never the decoded object. The `@Generable` shape is in `docs/verdict.md`.
- *For T5.3 (surprising):* `PREFER_ON_DEVICE` and `PREFER_IN_CLOUD` choose the path at call time with the same prompt, so any call that can reach the cloud must be assembled with `InferencePath::Cloud` (redacted); `OnDevice` is only safe with `ONLY_ON_DEVICE`. Also measure the SDK's schema-instruction cost on a phone against the 150 reserved.

---

### T3.2: Verdict prompt tuning ★
```yaml
requires:   [T3.1, T1.5]
fixture-ok: no
size:       M · frontier · b
owns:       lab/src/tune.rs, lab/src/main.rs and lab/src/lib.rs (the tune wiring only), lab/tests/tune.rs, lab/runs/tune/, dev-diary/research/tuning.md, core/src/prompt.rs (the instruction text only) and core/tests/model_stage.rs (only where it pins that text)
status:     claimed:claude-opus-t3.2@opus-a
```
A `clarity-lab tune` command that runs the verdict prompt over the test set on a cheap cloud model (the closest available stand-in for Nano 4; record which and why), and reports the final verdict after `finalize` against the labels. Iterate on the prompt and schema at volume here, so on the phone they are only checked, not developed. Never Carbon. The held-out slice (T1.5) is scored only once, at the end.

**Done when:** `research/tuning.md` holds each iteration's prompt hash, model and confusion matrix, and the held-out result; the final prompt is in T3.1's code; spend is in the handoff log.

---

## Exit criteria

- [ ] The verdict contract is frozen and documented.
- [ ] The tuned prompt's numbers on the held-out slice are recorded; any accuracy claim in the video cites them.

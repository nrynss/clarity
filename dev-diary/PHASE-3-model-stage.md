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
status:     done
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
status:     done
```
A `clarity-lab tune` command that runs the verdict prompt over the test set on a cheap cloud model (the closest available stand-in for Nano 4; record which and why), and reports the final verdict after `finalize` against the labels. Iterate on the prompt and schema at volume here, so on the phone they are only checked, not developed. Never Carbon. The held-out slice (T1.5) is scored only once, at the end.

**Done when:** `research/tuning.md` holds each iteration's prompt hash, model and confusion matrix, and the held-out result; the final prompt is in T3.1's code; spend is in the handoff log.

**Notes (T3.2, in review).** `clarity-lab tune` (`lab/src/tune.rs`, 21 offline tests in `lab/tests/tune.rs`) assesses every English case, sends only the `NeedsModel` ones as T3.1's cloud-path (redacted) prompt with `JSON_SCHEMA` as `responseJsonSchema`, and scores the verdict after `model_verdict::finalize` overall, on `en-NNN` and on `en-h-NNN` separately; Hindi and Malayalam are left out. Every run passes a `--max-usd` guard on its worst case (each body at two bytes a token plus the 256-token cap, list price) before a token is fetched, and stops sending once the spend recorded under `lab/runs/tune/` plus the next call's worst case would pass the US$10.00 budget; a run id on disk is never re-sent.

- *Model:* **`gemini-3.5-flash-lite`**, called through Vertex AI (`global`, ADC). It is one of the three text models AI Logic features for in-app tasks (no billing needed), the cost-sensitive one, and T0.4's recommendation for the cloud fallback. Its documented setting for classification is `MINIMAL` thinking, which fits the 256-token reserve. **T5.3 must name the same id** and send the same generation config: `maxOutputTokens` 256, `responseMimeType` JSON, the contract schema, `thinkingLevel` `MINIMAL`, and no temperature (the model ignores it). Price: US$0.30 in / US$2.50 out per 1M at list (Vertex pricing, Gemini 3.5 Flash-Lite, Global; the Developer API's paid tier lists the same). All 1,195 calls answered HTTP 200 with `modelVersion` `gemini-3.5-flash-lite`. Identical behaviour on the Developer API was not tested.
- *Iterations* (en-NNN, 145 of 251 sent; research/tuning.md has every hash and matrix): i01 (T3.1's text) already had 0 REAL false FAKEs and FAKE recall 87/87, but cleared 24 ASK cases at the model stage (40 with the engine's). i02 to i07 rewrote ASK and REAL from the test-set rubric and named what counts as an ask. They also stopped the model reading the benign REAL floor as a clearance, and moved a scam trick to FAKE rather than ASK. The final prompt is i07, `ff6359a1…`: 0 REAL false FAKEs, 87/87 FAKE recall, 0 ASK on REAL, and ASK finalized REAL 20, of which 4 are at the model stage. i06 tried `LOW` thinking with no gain and two answers cut at the cap. i08 repeated i07 with the same matrix.
- *Held-out, once, final prompt:* 60 cases, 35 sent. REAL 20/20 REAL, FAKE 20/20 FAKE (engine alone 2/20), ASK 9 ASK, 3 FAKE and 8 REAL (7 of the 8 are settled by the engine, 1 is the model's). REAL false FAKEs 0, ASK on REAL 0.
- *Spend:* **US$0.853050 at list** over 9 runs and 1,195 calls (US$0.10 to US$0.105 per tuning run, US$0.025141 held out). Nothing was enabled on the project.
- *Findings:* (1) most remaining ASK-finalized-REAL cases are never sent: the engine settles an allowlisted sender with no risk signal and no link as REAL (routing table, the orchestrator's call); (2) look-alike headers are invisible to the model because the sender is not in the prompt; (3) the model finalizes some ASK cases FAKE (a genuine courier OTP, a contact's money request), the fail-safe direction; (4) the instruction is bound by T3.1's 800-token message minimum: the final leaves 804 against T3.1's 806, so every new rule was paid for by cutting another; (5) no code fence, extra field or wrong language in any answer: the contract needs no change. `core/tests/model_stage.rs` needed no edit, because its needles still hold.

---

### T3.2a: Re-tune the verdict prompt on gemini-4-hydrogen ★
```yaml
requires:   [T3.2]
fixture-ok: no
size:       M · frontier · b
owns:       lab/src/tune.rs, lab/tests/tune.rs, lab/runs/tune/ (new runs only), dev-diary/research/tuning.md, core/src/prompt.rs (the instruction text and a new cloud output-reserve constant only), core/tests/model_stage.rs (only where it pins that text), docs/verdict.md (the cloud generation config and budget rows only)
status:     done
```
The user chose `gemini-4-hydrogen` (GA, featured by Firebase AI Logic for in-app use) as the app's cloud model instead of `gemini-3.5-flash-lite`. T3.2's results hold for flash-lite only, so the prompt is re-tuned and re-measured on Hydrogen.
- **What differs.** Hydrogen's lowest thinking level is `LOW`; `MINIMAL` returns HTTP 400. Thinking tokens count against `maxOutputTokens`, so the cloud path needs its own output reserve: measure `thoughtsTokenCount` at `LOW` and set a cloud constant that leaves no answer cut at the cap. Nano's 256-token reserve and the 3,400-token prompt budget stay as they are, because the on-device path does not think. Custom temperature, top-k and top-p are ignored, as before.
- **Price** (Vertex, global, Standard, per 1M tokens): US$1.50 input, US$7.50 output (response and reasoning), from <https://cloud.google.com/vertex-ai/generative-ai/pricing>. Keep it in `tune.rs`, as flash-lite's was. Do not add Hydrogen to `cost::PRICE_TABLE`: that table gates the brain's distiller model, and a Hydrogen distiller is not a decision anyone has made.
- **Method.** As T3.2: one baseline pass on the `en-NNN` range with T3.2's final prompt (hash `ff6359a1`) under the new config; iterate on the instruction only where Hydrogen's confusion matrix needs it, within the budget; then the held-out slice once, at the end. No REAL false FAKE, and no REAL from a case with a risk signal (the invariant).
- **Where it runs (user decision): the lab account.** `source tools/env.sh` (the default `lab` configuration), ADC, Vertex at `global`, paid from the hackathon credit, not the personal project. Before the first pass: check T0.1's current lab account is live and has its budget alert, and that `gemini-4-hydrogen` answers on the lab project with one case. If it does not, stop and report; do not move to the personal project without the user's say. Nothing may roll a lab project into paid usage. If the lab account is about to lapse, finish at a safe point (every pass is its own run record) and report.
- **Spend.** The brief carries the budget and the `--max-usd` guard. A full `en-NNN` pass was about 285k prompt tokens on flash-lite, so roughly US$0.75 on Hydrogen with `LOW` thinking. Check the first pass's cost from `usageMetadata` before any second pass.
- **T5.3 names** `gemini-4-hydrogen` and the measured cloud generation config.

**Done when:** `research/tuning.md` holds Hydrogen's baseline and each iteration's prompt hash, config and confusion matrix, and the held-out result; the cloud output reserve is a constant in core and in `docs/verdict.md`, with no answer cut at the cap on the final runs; the final prompt is in T3.1's code; the gate passes; spend is in the handoff log.

**Notes (T3.2a, in review).** 9 runs, 521 calls, US$2.769878 at list; recorded spend under `lab/runs/tune/` including earlier tasks US$3.912692 of the US$5.00 budget; the cumulative stop and the US$1.50 per-run guard never fired, no run aborted, no run re-sent, and no `en-h-` case was sent before the held-out run (checked across the records). The lab account was live: the probe answered HTTP 200 (`modelVersion gemini-4-hydrogen`) with US$0.0042615 spent; the project's budget alert could not be listed through the API (`billingbudgets.googleapis.com` is not enabled on the lab project, and T3.2's discipline of enabling nothing there was kept) — the standing T0.1 record that every hackathon-issued project has billing alerts is the evidence that stands, reported, not assumed.

- *Config and reserve.* `thinkingLevel` `LOW` (this model's lowest; `MINIMAL` answers HTTP 400 and the lab refuses it before any call — tested), `responseMimeType` JSON with the contract schema as `responseJsonSchema`, no temperature. Hydrogen thinks on every call and thinking counts against `maxOutputTokens`: over the 521 calls the median call thought 191 tokens, p95 448, worst 851 counting its answer, tail heavy (one call in eight at least twice the median). `budget::CLOUD_OUTPUT_RESERVE` is **2,048** (about 2.4x the worst observed call); the probe and baseline ran at an interim 1,024 (nothing cut there either, worst 824). Nano's 256-token reserve and the 3,400-token prompt budget stand; the cloud request cap is 3,400 + 2,048 + 150 + 194 = **5,792** (`docs/verdict.md`, "On the cloud path", with the cloud generation config T5.3 sends). Prices US$1.50 in / US$7.50 out per 1M (Vertex, global, Standard) live in `tune.rs`; `cost::PRICE_TABLE` untouched.
- *Matrix.* T3.2's i07 instruction transferred byte-identical (hash recomputed: `2c5adb93…` at the interim cap, `6f512fed…` at the final cap) and **no instruction iteration was needed**: baseline (interim cap; the three chunks, 250 cases, 230 sent; with the probe's `en-208`: 231 sent) REAL false FAKE 0, FAKE recall 87/87, ASK on REAL 3, ASK finalized REAL 9 (10 with the probe — all model stage); final pass (2,048; 231 of 252 sent, `en-252` engine-settled) 0, 88/88, 2, 11; held-out (once, final) 0, 20/20, 0, 2 (`en-h-042`, `en-h-048` — T3.2's genuine-notice class). Hydrogen clears fewer asks than flash-lite's final (t13d had 19) and reads the "an OTP or code … never REAL" line broadly (allowlisted OTP *notices* go ASK: fail-safe friction, recorded as a finding).
- *Chunking.* With the new prices and cap a full pass's worst case is US$4.96, over the US$1.50 per-run guard, so each pass went out as consecutive run records over contiguous id ranges (`--testset`), dry-run first, each worst case ≤ US$1.2665: probe, `hydrogen-b1..b3`, `hydrogen-f1..f4`, `hydrogen-held-out`. Run-to-run noise between the two passes (same instruction): 4 verdicts changed, each in the direction its cell's story already told.
- *For T5.3:* name `gemini-4-hydrogen`, send the cloud generation config exactly as written in `docs/verdict.md` (`maxOutputTokens` `budget::CLOUD_OUTPUT_RESERVE`, JSON mime + `responseJsonSchema`, `thinkingLevel` `LOW`, no temperature), and note the cloud request cap arithmetic above; the on-device config keeps 256 and no `thinkingConfig`.

---

## Exit criteria

- [x] The verdict contract is frozen and documented.
- [x] The tuned prompt's numbers on the held-out slice are recorded; any accuracy claim in the video cites them.

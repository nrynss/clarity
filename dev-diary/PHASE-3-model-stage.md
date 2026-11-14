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
status:     claimed:claude-opus-t3.1@opus-a
```
- **Prompt assembly** in core (English; P9 adds Hindi and Malayalam): the definitions projection, the message (redacted where the path is cloud), the engine's floor and signals, and the instruction to answer in the verdict schema. Deterministic and within the budget T0.4 measured for Nano 4.
- **The verdict schema:** a small JSON object (verdict, family id or none, one-line reason, with a language field so P9 needs no schema change) usable as structured output on both the on-device and cloud paths.
- **Validation:** parse the model's answer strictly; unknown family ids, wrong language, malformed JSON or an over-long reason are rejected and treated as no answer (`finalize(None)`), never as REAL.

`lib.rs` re-exports go through T1.1's owner or a handoff note (README, Shared files).

**Done when:** a model answer of REAL on a risky message finalizes to ASK (test); malformed or hostile answers finalize to the floor (tests, including prompt-injection text inside the message); the schema is in `docs/verdict.md` and shared with Kotlin through P4.

---

### T3.2: Verdict prompt tuning ★
```yaml
requires:   [T3.1, T1.5]
fixture-ok: no
size:       M · frontier · b
owns:       lab/src/tune.rs, lab/runs/tune/, dev-diary/research/tuning.md
status:     not-started
```
A `clarity-lab tune` command that runs the verdict prompt over the test set on a cheap cloud model (the closest available stand-in for Nano 4; record which and why), and reports the final verdict after `finalize` against the labels. Iterate on the prompt and schema at volume here, so on the phone they are only checked, not developed. Never Carbon. The held-out slice (T1.5) is scored only once, at the end.

**Done when:** `research/tuning.md` holds each iteration's prompt hash, model and confusion matrix, and the held-out result; the final prompt is in T3.1's code; spend is in the handoff log.

---

## Exit criteria

- [ ] The verdict contract is frozen and documented.
- [ ] The tuned prompt's numbers on the held-out slice are recorded; any accuracy claim in the video cites them.

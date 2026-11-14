# P2: Lab, definitions v1

`clarity-lab`, the desktop CLI that calls Carbon on Vertex through ADC, asks for families against a response schema, validates and regresses the result with clarity-core, and writes `definitions/vN.json`. Then the one live run that writes v1.

**English only:** v1's families carry English text and English phrases; Hindi and Malayalam come in P9 (T9.3).

Read first: [`../product.md`](../product.md) (Definitions; Carbon: cost discipline; Accounts); `research/carbon.md` (T0.3); `core/src/definitions.rs`, `core/src/gate.rs`.

**Why this phase is pressed:** Carbon is reached only through a lab account, and each lab account lasts about four days (T0.1). T2.3 must run while one is live. Everything it produces is committed here.

---

### T2.1: Lab CLI, offline
```yaml
requires:   [T0.3]
fixture-ok: yes
size:       M · mid
owns:       lab/src/, lab/Cargo.toml, lab/tests/
status:     done
```
A Rust CLI on the current core:

- **Auth:** reads `GOOGLE_APPLICATION_CREDENTIALS` (set by `tools/env.sh`); supports `authorized_user` (refresh-token exchange) and, if cheap, `service_account`. The project comes from `CLARITY_GCP_PROJECT`; the location is fixed at `global` for Carbon. Sends `x-goog-user-project`. Never logs a token.
- **`clarity-lab prompt --version N`:** prints the exact request body that `distill` would send (prompt and response schema), for the user's approval.
- **`clarity-lab distill --version N [--previous definitions/vM.json] [--max-usd X]`:** one `generateContent` call with the response schema from T2.2; saves the raw response and `usageMetadata` under `lab/runs/vN/`; wraps the families with `schema`, `version`, `generated_by`, `generated_at`; runs the gate; writes `definitions/vN.json` only if the gate passes, otherwise writes the gate report and stops. Refuses to send if the estimated cost exceeds `--max-usd`.
- **`clarity-lab repair --version N`:** at most one follow-up call that sends the gate's failures back with the previous output, under the same budget guard. Only on the user's say-so.
- **`clarity-lab gate definitions/vN.json [--previous …]`:** the gate alone, JSON report to stdout.

Request shape and response parsing are tested offline against T0.3's recordings. The prompt and schema files are T2.2's; this task reads them from `lab/prompts/`.

**Done when:** `prompt` prints a body byte-identical to what `distill` sends (test); `distill` against a recorded response writes a valid `definitions/vN.json` and the raw run files (test, offline); a recorded response with a bad family makes `distill` stop with the gate report (test); no code path prints a token; nothing hard-codes a project id.


**Notes.** Built as `clarity-lab` (lib plus thin CLI); every network touch sits behind an `Http` trait and a `TokenSource` trait, so the 33 tests in `lab/tests/lab.rs` replay `testdata/carbon/` and make no network call. Auth is the `authorized_user` refresh exchange only; `service_account` is refused with a plain message (it needs RSA signing). Credential fields are read by name, wrapped in a `Secret` whose `Debug` is redacted, and remote error text is scrubbed of the token, the credential values and the project id before it reaches a message or a file. Request: `responseJsonSchema`, `maxOutputTokens` 32768, HTTP timeout 20 minutes, endpoint at `global`, `x-goog-user-project` sent. Choices beyond the brief: `--max-usd` is required on `distill` and `repair` (AGENTS.md rule 5: never without a budget); the guard runs before any token is fetched, counts the whole body at 2 bytes per token plus the full output cap at list price, and the actual cost (list and net of the promotion) is printed and saved from `usageMetadata`. One `distill` call per version (a saved response blocks a second); `repair` needs `--user-approved`, a failed gate on disk, and runs at most once. Run files under `lab/runs/vN/`: `request.json` (the exact body, plus `request.sha256` for the approval record), `response.json`, `usage.json`, `gate.json`, and `repair.*` equivalents. The C and D recordings fail the core (English-only, snake_case ids), which the tests use as the negative case. The prompt directory is `--prompts`, default `<root>/lab/prompts`. Handoff to T2.2: see the handoff-log text in the report.
---

### T2.2: Distillation prompt and response schema
```yaml
requires:   [T1.1, T1.7]
fixture-ok: yes
size:       M · frontier
owns:       lab/prompts/, lab/tests/prompts.rs
status:     claimed:claude-opus-t2.2@opus-a
```
The prompt that makes Carbon write ~40 families, and the response schema it answers in. **The user approves both before any call (T2.3).**

**Detection framing.** The prompt states the real purpose: Clarity is a scam *detector*; each family exists so a phone can recognise the pattern and warn the person receiving it, explaining why it is a scam and what to do. It asks for detection signatures (short trigger fragments, regexes, sender patterns) plus the warning and the advice, never complete messages a scammer could send. Generating scam text is T1.7's job, locally.

The prompt carries:
- the job: ruthless compression of the scam landscape, as shown by the evidence below and what Carbon knows of current Indian scam waves (no claim of live crawling), into a stable instruction set a small on-device model can apply;
- the evidence: a sample of `corpus/` (T1.7), per family, sized to the token budget T0.3 measured, with the genuine look-alikes marked as what a family must not match;
- the family shape, field by field, from `docs/definitions.md` (T1.1), and every validation rule the core will apply (limits, scripts, hygiene, the projection budget), so the first answer can pass;
- the required coverage (the families T1.5 lists) and freedom to add others;
- normalization reads digits inside words as letters ("acc0unt" becomes "account", and also "A1B2C3" becomes "aib2c3"): regexes must not rely on digits inside alphanumeric tokens;
- the size rule from T1.1 and T0.4: the on-device budget leaves room for 40 families only with explanations of about 80 characters or fewer (`docs/definitions.md`, `prompt_budget`); ids are kebab-case;
- the rules: no brand or institution names in phrases (describe the impersonated party generically), no real numbers, URLs only on `.example`; phrases are the words scammers actually use, in English; precision over recall (a REAL message called FAKE fails the gate);
- the built-in risk signals (T1.2), so families add knowledge rather than repeat the lexicon.

It does **not** carry the test set: the gate must measure generalisation. The corpus sample is not the test set (T1.7 keeps them apart).

The response schema is the `families` array only, in the form T0.3 found Carbon accepts. A lab test (T2.1) checks the schema and the core's `Family` type agree.

**Done when:** `lab/prompts/distill.md` and `lab/prompts/families.schema.json` exist; `clarity-lab prompt --version 1` renders them; the user has approved the rendered body, recorded in the handoff log with its hash.

---

### T2.3: Live v1 run ★
```yaml
requires:   [T0.1, T0.3, T1.1, T1.2, T1.5, T1.6, T1.7, T2.1, T2.2]
fixture-ok: no
size:       M · frontier · b
owns:       definitions/, lab/runs/
status:     not-started
```
**The gate on the whole product.** On a live lab account, with the approved request body and a budget the user sets in the brief:

1. `clarity-lab distill --version 1 --max-usd <budget>`.
2. If the gate fails, report to the orchestrator; a `repair` call only on the user's say-so, within the remaining budget.
3. Commit `definitions/v1.json`, the raw response, `usageMetadata` and the gate report.

Record in the task notes: tokens in and out, the cost, the gate report on the English cases (REAL false FAKEs, FAKE recall overall and on the held-out slice), families that never fired, and anything Carbon refused or ignored.

**Done when:** `definitions/v1.json` passes `clarity-lab gate` with zero REAL false FAKEs; the raw run is committed under `lab/runs/v1/` with no token, e-mail or project number; the spend is in the handoff log.

---

## Exit criteria

- [ ] Definitions v1 is committed and passes the gate (T2.3).
- [ ] The lab can write vN+1 from the same commands on a later account (P6).
- [ ] Every Carbon call made in this phase was approved and its spend recorded.

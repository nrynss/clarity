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
- **`clarity-lab distill --version N [--previous definitions/vM.json] [--max-usd X]`:** one `generateContent` call (streamed since T2.1a) with the response schema from T2.2; saves the raw response and `usageMetadata` under `lab/runs/vN/`; wraps the families with `schema`, `version`, `generated_by`, `generated_at`; runs the gate; writes `definitions/vN.json` only if the gate passes, otherwise writes the gate report and stops. Refuses to send if the estimated cost exceeds `--max-usd`.
- **`clarity-lab repair --version N`:** at most one follow-up call that sends the gate's failures back with the previous output, under the same budget guard. Only on the user's say-so.
- **`clarity-lab gate definitions/vN.json [--previous …]`:** the gate alone, JSON report to stdout.

Request shape and response parsing are tested offline against T0.3's recordings. The prompt and schema files are T2.2's; this task reads them from `lab/prompts/`.

**Done when:** `prompt` prints a body byte-identical to what `distill` sends (test); `distill` against a recorded response writes a valid `definitions/vN.json` and the raw run files (test, offline); a recorded response with a bad family makes `distill` stop with the gate report (test); no code path prints a token; nothing hard-codes a project id.


**Notes.** Built as `clarity-lab` (lib plus thin CLI); every network touch sits behind an `Http` trait and a `TokenSource` trait, so the 33 tests in `lab/tests/lab.rs` replay `testdata/carbon/` and make no network call. Auth is the `authorized_user` refresh exchange only; `service_account` is refused with a plain message (it needs RSA signing). Credential fields are read by name, wrapped in a `Secret` whose `Debug` is redacted, and remote error text is scrubbed of the token, the credential values and the project id before it reaches a message or a file. Request: `responseJsonSchema`, `maxOutputTokens` 32768, HTTP timeout 20 minutes (superseded by T2.1a: streamed, 65,536, 90 minutes), endpoint at `global`, `x-goog-user-project` sent. Choices beyond the brief: `--max-usd` is required on `distill` and `repair` (AGENTS.md rule 5: never without a budget); the guard runs before any token is fetched, counts the whole body at 2 bytes per token plus the full output cap at list price, and the actual cost (list and net of the promotion) is printed and saved from `usageMetadata`. One `distill` call per version (a saved response blocks a second); `repair` needs `--user-approved`, a failed gate on disk, and runs at most once. Run files under `lab/runs/vN/`: `request.json` (the exact body, plus `request.sha256` for the approval record), `response.json`, `usage.json`, `gate.json`, and `repair.*` equivalents. The C and D recordings fail the core (English-only, snake_case ids), which the tests use as the negative case. The prompt directory is `--prompts`, default `<root>/lab/prompts`. Handoff to T2.2: see the handoff-log text in the report.
---

### T2.1a: Streamed distill call, 65,536-token cap
```yaml
requires:   [T2.1, T2.2]
fixture-ok: yes
size:       S · mid
owns:       lab/src/, lab/tests/lab.rs, testdata/carbon/stream/, lab/tests/prompts.rs (the cost bound only)
status:     done
```
**User decision (after T2.2):** stream the distill and repair calls with a 65,536-token output cap. T0.3 measured Carbon's default (`MEDIUM`) thinking at about three times the visible answer, so ~40 families could overrun the 32,768 non-streaming ceiling and end in `MAX_TOKENS`; streaming doubles the ceiling (research/carbon.md, question 4) without lowering thinking. No `thinkingConfig` is sent.

- Endpoint `…/models/gemini-4-carbon:streamGenerateContent?alt=sse` at `global`; `DEFAULT_MAX_OUTPUT_TOKENS` becomes 65,536 (the guard's worst case follows from it).
- The raw event stream is saved as `response.sse` (project id and token scrubbed) **before** anything is parsed, as `response.json` is today. It is then merged into one `generateContent`-shaped `response.json`: non-thought text parts concatenated in order, `finishReason` and `usageMetadata` from the last chunk that carries them, `promptFeedback` kept. Everything after that (extract, parse, gate, usage) is unchanged.
- A stream that ends without `finishReason: STOP`, with a malformed event, or with an error event is an error with the raw stream already on disk. A saved `response.sse` or `response.json` blocks a second distill call for the version.
- The HTTP timeout covers a full 65,536-token generation: at least 60 minutes in total.
- `repair` uses the same path.

**Done when:** offline tests replay a synthetic SSE fixture in `testdata/carbon/stream/` (several chunks, thought parts, usage on the last chunk) to the same families and gate result as the equivalent non-streamed answer; a truncated stream and a `MAX_TOKENS` stream each fail with `response.sse` saved and no definitions written; the request goes to the streaming URL with `maxOutputTokens` 65,536; `clarity-lab prompt --version 1` prints the new hash; the gate passes. No live call.

**Notes.** `distill` and `repair` now call `…:streamGenerateContent?alt=sse` with `maxOutputTokens` 65,536 and no `thinkingConfig` (T2.1d later added `thinkingLevel` `LOW`); the guard's worst case follows (about $1.53 at list price for the version 1 body). The whole body is still returned by the `Http` trait; `lab/src/stream.rs` splits the events, parses each `data:` payload as a chunk and merges them (all parts of candidate 0 in order, `finishReason` and `usageMetadata` from the last chunk that has one, `promptFeedback`, `modelVersion` and `responseId` kept). The raw text, scrubbed of the project id and token, is written as `response.sse` (`repair.response.sse`) before any parsing; the merged value is `response.json` and everything after it is as before. A malformed event, an `error` chunk, an empty stream, or a final `finishReason` other than `STOP` is an error with `response.sse` on disk and no definitions; a saved `response.sse` or `response.json` blocks a second distill, and the repair pair likewise. A body that is plain JSON (one response, or the array the endpoint returns without `alt=sse`) is read as the chunks it holds, which keeps every non-streamed fixture test valid. HTTP timeout is 90 minutes in total. Contract changes decided by the user, not weakened tests: the `maxOutputTokens` 32768 assertion became 65536, the endpoint assertion now expects the streaming URL, and the timeout assertion went from 15 to 60 minutes. Fixtures are synthetic, in `testdata/carbon/stream/`. T2.2's `the_rendered_body_is_well_inside_the_input_and_cost_limits` (`lab/tests/prompts.rs`) asserted a worst case under $1.00, which the 65,536 cap exceeds; its bound is now $2.00 (the only change to that file), by the orchestrator's extension of `owns`.

---

### T2.1b: Keep Carbon's error, lock reruns, render the 400 probes
```yaml
requires:   [T2.1a]
fixture-ok: yes
size:       S · mid
owns:       lab/src/, lab/tests/lab.rs, lab/probes/
status:     done
```
T2.3's approved call was rejected with `HTTP 400 INVALID_ARGUMENT` before generation, and the lab kept nothing that names the bad field. **User decision:** fix the logging, then probe (T2.3a), then approve one final body. No live call in this task.

- **Keep the error.** On any non-200 answer, save the body, scrubbed of the token and project id, as `error.json` (`repair.error.json` for repair) before returning the error. Print `error.status`, the message and any `details[].fieldViolations` (field and description) in full, not cut to 300 characters.
- **Lock reruns to an approved hash.** `distill --version N` refuses when `lab/runs/vN/` holds any earlier attempt (`request.json`, `error.json`, `response.sse` or `response.json`), unless `--rerun-approved <sha256>` is given. That flag sends only if the newly rendered body's hash equals it. It first moves the earlier attempt's files into `lab/runs/vN/attempt-<k>/`, so no record is overwritten.
- **`send` subcommand for probes.** `clarity-lab send --body <file> --out <dir> --max-usd X` streams one prepared body to the same endpoint, with the same guard, token handling and scrubbing. It saves `request.json`, `request.sha256` and either `error.json` or `response.sse`, `response.json` and `usage.json` under `<dir>`. It runs no gate and refuses if `<dir>` already holds a request.
- **Probe bodies in `lab/probes/v1-400/`.** These are rendered by a test or a small binary in `lab/` from `lab/prompts/system.md`, `lab/prompts/families.schema.json` and one short probe user turn (`probe.md`). The probe turn asks for exactly **two** families (courier fee, KYC block) from at most six corpus lines, using the T2.2 rules in brief. In every probe schema the families array is `minItems` 1, `maxItems` 2 instead of 22–42, so a probe costs cents; nothing else changes. Each probe changes one thing:
  - `p1`: the full keyword set, stream, cap 65,536;
  - `p2`: as p1 with cap 32,768;
  - `p3`: as p1 with `pattern`, `minLength`, `maxLength`, `minItems`, `maxItems`, `minimum`, `maximum` and `additionalProperties` all removed;
  - `p4` to `p8`: as p1 with one group removed each: `pattern`; `minLength`/`maxLength`; `minItems`/`maxItems`; `minimum`/`maximum`; `additionalProperties`.

  The README lists each file, its sha256, its size, the guard's worst case and the one difference. A test checks that the files on disk match what the renderer gives.

**Done when:** offline tests show that a 400 with `fieldViolations` saves a scrubbed `error.json` and prints the violations; that a second `distill` is refused with any earlier attempt on disk; that `--rerun-approved` with a wrong hash sends nothing, and with the right hash archives the earlier attempt and sends; that `send` saves its files and refuses a used directory; and that the probe bodies match their renderer and differ from p1 only as listed. The gate passes; no live call.

**Notes.** A non-200 answer is saved scrubbed as `error.json` (`repair.error.json` for repair) under the run directory **before** the error returns, and the error prints `error.status`, the message and every `details[].fieldViolations` (field and description) in full — the 300-character cut is gone. The scrub list now also carries the long-lived credential values (new `TokenSource::scrub_values`) and redacts the `projects/<digits>` form a Google error echoes the project number in; token, credential values and project id are replaced as before. **The rerun lock:** `distill --version N` and `repair` refuse whenever the run directory holds any earlier attempt (`request.json`, `error.json`, `response.sse` or `response.json` — a rejected call counts, closing T2.3's finding 3), unless `--rerun-approved <sha256>` equals the newly rendered body's hash. A wrong hash sends and archives nothing; the right hash first moves the earlier attempt into `lab/runs/vN/attempt-<k>/` — a distill rerun archives the round's repair files with it, a repair rerun only the repair files — and then sends. **`send`:** `clarity-lab send --body <file> --out <dir> --max-usd X` streams one prepared body to the same endpoint with the same guard (run before any token is fetched), token handling and scrubbing, saves `request.json`, `request.sha256` and either `error.json` or (`response.sse`, `response.json`, `usage.json`) under `<dir>`, runs no gate, and refuses a directory that already holds a `request.json`/`request.sha256`. 14 new offline tests, 56 in `lab/tests/lab.rs`; the whole suite runs against fakes, no live call.

**The probes** (`lab/probes/v1-400/`, rendered by `probes.rs` and the `render-probes` binary from `lab/prompts/system.md`, `lab/prompts/families.schema.json` and the probe turn `probe.md` — exactly two families, `courier-fee` and `kyc-block`, from three corpus lines of each, under the T2.2 rules in brief; every probe schema bounds `families` at `minItems` 1, `maxItems` 2 instead of 22–42):

| file | sha256 | bytes | guard worst case | difference from p1 |
|---|---|---|---|---|
| `p1.json` | `1dcc2f6833e980684efc711b218e9fae579f405f3d9486b8d01be4007f6658de` | 8537 | $1.3278 | none: the full keyword set, streamed, cap 65,536 |
| `p2.json` | `558d0ac027797c10e5d924e2455e89bb9d7200a4a86caef34aa3f7e7d55b83ab` | 8537 | $0.6724 | cap 32,768 |
| `p3.json` | `b2d686d97d27f53a9d5c1db4a0868b29ee68d2623c851e6516843f09ca5234ed` | 7435 | $1.3256 | `pattern`, `minLength`, `maxLength`, `minItems`, `maxItems`, `minimum`, `maximum`, `additionalProperties` all removed |
| `p4.json` | `4577fc1bf4cc1a6df934c3bdeb11bd7138572df38fde277957fbbb6b67bc22c5` | 8482 | $1.3277 | `pattern` removed |
| `p5.json` | `d35b489abebe883d201527e5c4245b731685a3ce829952bbdea85b2d8f88ea25` | 7977 | $1.3267 | `minLength`/`maxLength` removed |
| `p6.json` | `1860ccbe90e76baf7c318da2040090cb56fb13c0e403c4c5a8c37ee43849afa5` | 8331 | $1.3274 | `minItems`/`maxItems` removed |
| `p7.json` | `6ee3a035722e403eab3fbaf8c15674dba6f6bfca2346379114fedc6047384f71` | 8477 | $1.3277 | `minimum`/`maximum` removed |
| `p8.json` | `4cd53c7f17b4a82ba9857fc0eef925ff5a3145886eff189641a5ff820300093a` | 8316 | $1.3274 | `additionalProperties` removed |

A test checks the files on disk match the renderer byte for byte, that p2–p8 differ from p1 exactly as listed, and that the README rows carry these hashes. Nothing is sent from here: each probe needs the user's approval by file and hash, and T2.3a sends them with `clarity-lab send` into `lab/probes/v1-400/runs/<probe>/`. Surprises worth knowing: removal runs at every schema depth, so p3 and p6 also lose the `families` bounds of their own group — those two probes carry no families bound at all, and the prompt's "exactly two families" is what keeps their answer small. The probe bodies are 7.4–8.5 KB against the 112 KB v1 body, so the guard's worst case (~$1.33) is almost entirely the 65,536 output cap; the input is about 4,300 tokens at the guard's 2-bytes-per-token floor. All eight share byte-identical `contents` and `systemInstruction`, and each named keyword is absent from exactly the probes that should lack it.

---

### T2.1c: p9 through the renderer; stream-error violations; strict rerun-hash binding
```yaml
requires:   [T2.1b]
fixture-ok: yes
size:       S · mid
owns:       lab/src/, lab/tests/lab.rs, lab/probes/
status:     done
```
Opened by review-p2 (findings 3 and 4, both LOW, both behaviour changes) plus the p9 diagnostic the user approved during T2.3a's close.

1. **p9.** Add `p9` to the probe renderer: as p1 with the `families` array bounds `minItems: 22, maxItems: 42` — the only difference, isolating the last suspect of the v1 400 (p1's acceptance excluded the keyword set and the 65,536 cap; the v1 and p1 bodies differ, outside the user turn, in exactly these bounds values). README row, worst case, and the on-disk/difference tests follow the pattern of p1–p8. Nothing is sent here: the body's hash goes to the user's recorded p9 approval, and T2.3a's continuation sends it.
2. **Stream-error violations in full.** `merge_chunks` (`lab/src/stream.rs`) still cuts a mid-stream error chunk's message to 300 characters and drops `details[].fieldViolations`, unlike the non-200 path where T2.1b removed the cut. Print them in full (the whole scrubbed stream is already on disk as `response.sse`, so nothing is lost — this is about the printed message).
3. **Strict rerun-hash binding.** `--rerun-approved <sha256>` is consulted only when an earlier attempt exists; on a first run with nothing on disk a wrong hash is silently ignored and the body sends anyway. Enforce the binding whenever the flag is given: the rendered body's hash must equal it, or nothing is sent.

**Done when:** `p9.json` on disk matches the renderer, its README row carries hash, size and worst case, and the difference tests cover it; a mid-stream error chunk's violations print in full (test); `--rerun-approved` with a wrong hash sends nothing even with no earlier attempt on disk (test); the gate passes; no live call.

**Notes.** All three items landed offline, gate green, nothing sent. **p9:** `ProbeSpec` now carries the families bounds each probe keeps (`bounds`), so the renderer's one schema rule is `probe_schema(schema, bounds, remove)`; p9 is p1 with `bounds (22, 42)` and no keyword removed, which made its schema byte-identical to `lab/prompts/families.schema.json` then — one test pinned that equality, another pins that setting p1's bounds values back into p9 gives p1 (the only difference from p1); T2.2a then removed the bounds from the live file and re-pointed the equality test to the recorded rejected v1 request, so the live-file equality holds only as of this task's landing. `lab/probes/v1-400/` holds nine bodies; p1–p8 re-rendered byte-identical, so their README hashes are unchanged. **p9's approval record: sha256 `0d9cae40…bd524`, 8,539 bytes, guard worst case US$1.3278 at list; the README row carries the hash in full**, and T2.3a's continuation sends it (`--bin clarity-lab`). **Stream errors:** the `fieldViolations` walker moved from `distill.rs` to `stream::field_violations`, shared with the non-200 path so the two cannot drift, and `merge_chunks` now prints `error.status`, the uncut message and every `details[].fieldViolations` (field and description); the error still fires only after `response.sse` is on disk. **Strict rerun-hash binding:** `lock_rerun` checks the approved hash before the attempt-marker check, so with `--rerun-approved` given a wrong hash sends and writes nothing even on a first run, with the error naming the actual against the approved hash; with an earlier attempt on disk the T2.1b behaviour is unchanged (refuse without the flag; archive into `attempt-<k>/`, then send, with it). The `--rerun-approved` help in the CLI says the same. Four new offline tests (62 in `lab/tests/lab.rs`, 12 in `lab/tests/prompts.rs`), all against fakes; closes review-p2 findings 3 and 4.

---
### T2.3a: Find what Carbon rejected (probe ladder) ★
```yaml
requires:   [T2.1b]
fixture-ok: no
size:       S · frontier · b
owns:       lab/probes/v1-400/runs/, dev-diary/research/carbon.md (a T2.3a section)
status:     done
```
**User decision:** probe before re-approving. Each probe body is shown to the user by its file and hash, and approved before any is sent. Budget: about US$0.25 of actual spend in total. A 400 is rejected before generation and is expected to be free. The guard's per-call worst case is still computed on the full output cap (about $1.33 at 65,536), so each `send` takes a `--max-usd` of 1.40, and the run stops once the actual cost in `usage.json` totals $0.25.

Order, sending only what the previous answer leaves open, each with `clarity-lab send` into `lab/probes/v1-400/runs/<probe>/`:
1. `p1`. If it is accepted, the schema keywords and the cap are not the cause: stop and report, with p1's answer as evidence.
2. `p2`. If p2 is accepted and p1 was not, the 65,536 cap is the cause.
3. `p3`. If p3 is accepted, the keywords are the cause: send `p4`…`p8` to find which group.

Record every probe's status, `fieldViolations` and usage in research/carbon.md. Recommend the change to the v1 body (a schema change is T2.2's area, a cap change T2.1's). The user then approves the new v1 hash for T2.3.

**Done when:** the cause is named with the probe answers as evidence; every sent probe has its files committed (scanned for the token, the project id and number, and e-mail); the spend is in the handoff log.

**Notes.** One probe sent, then the ladder stopped by its own rule: **p1 was accepted (HTTP 200, `finishReason: STOP`)** — the schema keywords (`pattern`, `minLength`/`maxLength`, `minItems`/`maxItems`, `minimum`/`maximum`, `additionalProperties`, all present at the v1 values except the families bounds, which every probe carries as 1/2) and the 65,536 streamed cap are **not** the cause of T2.3's 400. p2–p8 were never sent. p1's answer: 2 families (`courier-fee`, `kyc-block`), kebab-case ids, valid families JSON; usage 2,040 prompt / 530 candidate / 1,745 thought tokens; **US$0.05366 at list (US$0.02683 net)** — the whole ladder's spend, well inside the US$0.25 actual-spend stop. Diffing the rejected v1 body against p1 shows the schemas byte-identical apart from the families bounds values (22/42 vs 1/2), `systemInstruction` and the rest of `generationConfig` byte-identical, and only the user turn different (106,448 vs 3,592 bytes): the cause lives in exactly one of the families bounds **values** (`minItems: 22` / `maxItems: 42`) or the v1 user turn / 112 KB body size. Recommendation, recorded in research/carbon.md: keep the v1 keyword set and cap unchanged; do not resend the v1 body as-is; next, one approved one-difference probe, `p9` = p1 with families bounds 22/42 — rejected means the bounds are the cause and `lab/prompts/families.schema.json` drops them (T2.2's area; the prompt already demands at least 22 families and the gate enforces the count offline — review p2c: the core checks only 1 to 48 families); accepted means the cause is the user turn or body size (T2.2's area). Any v1 body change is a new hash for the user's approval. Runs files: `lab/probes/v1-400/runs/p1/` (request, sha256, response.sse, response.json, usage), scanned clean and gate green. A first ladder invocation failed locally before anything was sent (`cargo run -p clarity-lab` is ambiguous between two binaries); the sends use `--bin clarity-lab`. Full record: the T2.3a section of `research/carbon.md`.

**p9 addendum.** p9 (p1 with the families bounds at v1's `minItems: 22` / `maxItems: 42`, rendered by T2.1c and sent after the user's recorded approval) came back `HTTP 400 INVALID_ARGUMENT` before any generation, with no `details` or `fieldViolations`, so there was no stream to save and `runs/p9/` holds request, sha256 and error only; the call cost US$0.00 and the running total stays US$0.11526 list / US$0.05763 net. p1 accepted against p9 rejected with that one difference — the bodies byte-identical apart from the two bounds values — names the cause of the v1 400: the families bounds **values**; the keyword set, the 65,536 cap, streaming and the v1 user turn / body size are all out of the picture. Recommendation, recorded in research/carbon.md: `lab/prompts/families.schema.json` drops the families bounds (T2.2's area, opened as T2.2a) — the prompt already demands at least 22 families and the core's gate enforces the count offline (review p2c: only 1 to 48 families; not the 22) — then re-render and the user approves the new v1 hash for T2.3.

---

### T2.1d: LOW thinking and at least one family
```yaml
requires:   [T2.3]
fixture-ok: yes
size:       S · mid
owns:       lab/src/, lab/tests/lab.rs, lab/tests/prompts.rs, lab/prompts/families.schema.json
status:     done
```
**User decision (after T2.3's empty answer):** T2.3's second attempt was accepted but answered `{"families": []}` after 32,467 thought tokens. Default `MEDIUM` thinking appears to stop near 32k, and the bound-free schema let Carbon close with an empty array. The v1 body changes in two ways:
- `generationConfig.thinkingConfig` with level `LOW` (research/carbon.md, question 4: `LOW`, `MEDIUM`, `HIGH`; a budget or `MINIMAL` is a 400). It goes on distill and repair bodies; `send` sends prepared bodies unchanged.
- The `families` array in `families.schema.json` gets `minItems: 1` and no `maxItems`. p1 proved `minItems: 1` accepted; 22/42 was the 400.

Everything else in the body stays byte-identical. The probe files in `lab/probes/v1-400/` and the run records in `lab/runs/` are history: they do not change. If the probe renderer derives from the live schema, it is pinned to the schema as it was, so the probe-files-match-renderer test still passes on the unchanged files.

**Done when:**
- `clarity-lab prompt --version 1` differs from `5c189cdc…` only by the `thinkingConfig` object and `minItems: 1`, and prints its new hash.
- The tests that asserted "no `thinkingConfig`" and "no families bounds" now assert the new contract. These are user-decided contract changes, not weakened tests.
- The probe files and their hashes are unchanged.
- The gate passes. No live call.

**Notes.** All offline, nothing sent. `request::THINKING_LEVEL` (`"LOW"`, doc comment citing T2.1d and research/carbon.md question 4) is set as `generationConfig.thinkingConfig.thinkingLevel` by `render_body` (distill, `prompt`) and by `render_repair_body` (so a repair of an older saved request gets it too); `send` sends prepared bodies unchanged and adds nothing. `families.schema.json` gained `"minItems": 1` on the `families` array and nothing else. **New body: sha256 `c9b57dd828d7b07847370ca3d62c19329655d09a1495cabbbc2cb501b4ee2bdd`, 112,152 bytes** (T2.3's `5c189cdc…7f61` was 112,067; the 85 bytes are exactly the two additions). A structural diff of the two rendered bodies shows only `generationConfig.thinkingConfig = {"thinkingLevel": "LOW"}` and `responseJsonSchema.properties.families.minItems = 1`. Guard worst case **US$1.5350 at list** (56,076 input tokens at the two-bytes-per-token floor plus the 65,536 output cap), so `--max-usd` of at least 1.54 still stands. **Probes:** the probe renderer already sets each probe's families bounds itself, so the live `minItems` does not reach it; but `render_body` now adds the thinking level, so the renderer calls a new `render_body_plain` (same body, no thinking level) instead. Pinning a schema copy was not needed, and `lab/probes/` and `lab/runs/` are byte-identical to the base (`git diff --stat` empty). **Tests (user-decided contract changes, not weakened):** the two `no thinkingConfig` assertions in `lab/tests/lab.rs` now assert `{"thinkingLevel": "LOW"}`; the recording key-set comparison there ignores `thinkingConfig`, the one key beyond T0.3's recording; `the_families_array_carries_no_count_bounds` became `the_families_array_is_at_least_one_with_no_upper_bound` (minItems 1, no maxItems, in the file and in the sent body). New: repair body carries LOW (also from an older request), `send` sends a probe body byte for byte with no thinking level, and `the_body_differs_from_the_t2_3_body_only_by_thinking_low_and_min_items_1` removes the two additions from the rendered body and requires `5c189cdc…` and 112,067 bytes. The prompts.rs cost bound (< 2.0) is untouched.

---

### T2.3b: Public-body and mark names in v1
```yaml
requires:   [T2.3]
fixture-ok: no
size:       XS · light
owns:       definitions/, lab/runs/v1/ (a new removal record only), lab/tests/lab.rs (the v1 pin tests only)
status:     done
```
review-p2c found five names in v1 that the tripwire misses but guideline 6 and the prompt forbid: `irda` (`insurance-bonus`), `cisf` and `crpf` (`army-buyer-advance`), `mudra` (`govt-scheme-fee`) and `usdt` (`crypto-doubling`). None of those four families fires on the test set. **The user decides** between:
- a recorded edit of those strings, to a generic category, re-gated and committed with the edit noted in the run record;
- dropping the four families;
- leaving v1 as is until vN+1 (P6).

**User decision: drop the four families.** Carbon's other 34 families stay byte-identical, and the removal is recorded beside the run.

**Done when:** the user's decision is recorded and, if v1 changes, the new file passes the gate and the v1 pin tests are updated in the same commit.

**Notes.** `army-buyer-advance`, `insurance-bonus`, `govt-scheme-fee` and `crypto-doubling` are removed from `definitions/v1.json`; the file is Carbon's repair answer minus those four, wrapped and serialised as the lab's `finish` does (checked first: wrapping the whole answer reproduces the old file byte for byte), so the other 34 families, their order and the wrapper fields are unchanged. The record is `lab/runs/v1/removed.json`; nothing else under `lab/runs/` changed. The pin test now derives the expected file from the repair answer and that record, compares it byte for byte, and asserts `irda`, `cisf`, `crpf`, `mudra` and `usdt` appear nowhere in v1; the gate test is unchanged. The gate report is identical before and after (0 REAL false FAKE, English FAKE 22/107, held-out 2/20, 0 ASK called FAKE); the 22 required ids are all present.

---

### T2.1e: The lab checks the answer's ids
```yaml
requires:   [T2.3]
fixture-ok: yes
size:       S · mid
owns:       lab/src/, lab/tests/lab.rs
status:     done
```
From review-p2c: the core enforces only 1 to 48 families, not the prompt's 36 to 42 or its 22 required ids. The lab's gate step should also fail an answer that misses a required id, and for vN+1 one that drops a vN id unless the removal is recorded.

**Done when:** an offline test fails an answer that is missing a required id or drops a previous id; v1 still passes; the gate passes.

**Notes.** All offline, nothing sent, no live call. `gate_text`/`gate_file` gain two inputs — the prompts directory and a removal-record path — and the lab's gate step itself now runs two id checks around the core's, in a new `lab/src/ids.rs`, so no call path can gate an answer without them. **Where the list lives:** the required ids are parsed from `lab/prompts/distill.md` at gate time (the gate enforces the prompt it reads, so the two cannot drift): the sentence containing "are required, each with exactly this id" marks the section and the next non-empty line is the comma-separated list (a sentence-final period is stripped; a garbled list is an error, never a silent empty requirement). A prompt without that sentence — the test fixtures — requires nothing, so every fixture-based gate test keeps its meaning, and `the_prompt_pins_the_22_required_ids` pins the live parse against the 22 ids hard-coded in the test, in the prompt's order: if T2.2's file or the parser drifts, the suite fails there. **The variant rule**, one function used by both checks: an id covers a base when it equals it or starts with `{base}-` at a hyphen boundary (`digital-arrest-parcel` covers `digital-arrest`; `digital-arrestx` covers nothing but itself). A variant in the answer covers a required base id, and symmetrically a variant in vN+1 continues a vN base id. The converse is deliberately not granted: a vN+1 base id does not continue a vN variant, because merging can lose the variant's words — it is a drop and needs a removal record (`consolidating_a_variant_back_into_its_base_counts_as_a_drop` pins this). A required-id miss cannot be excused by a removal record; only the prompt can change the required set. The 36–42 count stays out of scope: the core's 1–48 bound remains the enforced count (review-p2c's finding and this task's Done-when name the ids). **The removal record** follows the v1 precedent's shape (`{"removed":[{"id","reason"}…],"decided_by","task"}`); the gate reads the ids only and treats `reason`/`decided_by`/`task` as the record's committed provenance, not something it judges. A missing file records nothing — fail-safe, since a drop then fails — and a malformed record is an error. It is consulted only when a previous version is given, so v1's own `lab/runs/v1/removed.json` does not weigh in. `distill`/`repair` consult `lab/runs/vN/removed.json` for the version being written; the CLI `gate` command derives `<root>/lab/runs/vN/removed.json` from the gated file's stem (`vN.json`), so the vN+1 flow needs no new flag; a file with any other name has no record, which fails a drop and never passes one. The repair loop sends the missing and dropped ids back with the gate's other failures. **Tests** (78 in `lab/tests/lab.rs`, eleven new): `the_prompt_pins_the_22_required_ids`, `the_test_fixture_prompt_carries_no_required_ids`, `a_variant_id_covers_its_base_and_a_prefix_lookalike_does_not`, `the_v1_removal_record_parses_into_its_four_ids`, `a_removal_record_is_read_only_when_it_exists_and_must_then_be_valid`, `the_gate_command_reads_the_removal_record_beside_the_run` (CLI, fixture families: drop fails without the record, passes with it beside `lab/runs/v2/`), `an_answer_missing_a_required_id_fails_the_gate` (v1 without `pension`, a required family that fires nowhere, fails on exactly that one failure), `a_required_id_covered_by_a_variant_passes_the_gate` (v1 with `digital-arrest` renamed `digital-arrest-parcel`), `a_dropped_previous_id_fails_without_a_removal_record_and_passes_with_one` (v1 without `gas-water-cut` against previous v1: the drop is the only failure, and the same answer passes with the record), `a_variant_in_the_answer_continues_a_previous_base_id`, `consolidating_a_variant_back_into_its_base_counts_as_a_drop`. The three existing `gate_file` call sites gained the two arguments, and the CLI gate test passes `--prompts` now that the gate reads the prompt; no assertion was weakened. **Evidence:** `./tools/check.sh` exit 0 in the worktree (fmt, clippy `-D warnings`, the whole workspace suite, secret scan); `clarity-lab gate definitions/v1.json` exit 0 — passed, zero REAL false FAKEs, with the required-ids check live.

---

### T2.1f: Lab APIs the brain needs
```yaml
requires:   [T6.2]
fixture-ok: yes
size:       S · mid
owns:       lab/src/, lab/tests/lab.rs, brain/src/ (switching to the new APIs only), brain/tests/contract.rs and brain/tests/run.rs (following the new APIs only), brain/Cargo.toml (dropping the unused reqwest)
status:     done
```
From T6.2's handoffs (docs/brain.md, Handoffs). Make the lab library serve a second caller without copying:
1. model and location as parameters (`request::endpoint_for(project, location, model)`, `SendOptions { location, model }`);
2. a per-model price table in `cost`;
3. a public call that returns the run files in memory, and a guard message that does not name a CLI flag;
4. one shared public `wrap` and `gate_defs`, which must include T2.1e's required-id and dropped-id checks, so the brain's gate equals the lab's (today `brain/src/candidate.rs` calls `clarity-core`'s `gate` only);
5. `Http::get`.

Then switch the brain to them and delete its adapters. The first item unblocks a non-Carbon distiller (Argon at the cutover).

**Done when:** the lab's existing tests and every recorded run still pass unchanged; the brain uses each new API and its own duplicates are gone; the brain accepts a configured model and location; the gate passes.

**Notes.** All offline; no model call, no network, no credential read.
1. `request::endpoint_for(project, location, model)` (`endpoint` calls it with `MODEL` at `LOCATION`; `global` is the bare host, a region is `{location}-aiplatform.googleapis.com`) and `SendOptions { location, model, .. }`. The CLI's `send` passes `MODEL` at `LOCATION`, so its behaviour is unchanged. Project, location and model must be plain path segments (`request::is_path_segment`) or the call is refused before anything is sent.
2. `cost::Prices`, `PRICE_TABLE`, `prices_for(model)`, `estimate_with`, `Usage::from_metadata_with`. The table holds Carbon's prices only (the constants that were already there). A model with no entry is refused by `prices_for`, and so by `send` and `call_in_memory`, before anything is recorded, fetched or sent. **Argon's price is not in the table and was not looked up or guessed: add it when the user decides the cutover.** `estimate` and `Usage::from_metadata` keep their signatures at Carbon's prices.
3. `distill::call_in_memory(&CallOptions, http, tokens) -> CallFiles { files, result }` returns the run files in the lab's names, kept even when the call fails (error body, saved stream); a test pins them equal to what `send` writes. `send`, `distill` and `repair` share the one `transmit` over a directory or a memory sink. `cost::check_budget` is the guard's neutral wording (no flag); `cost::guard` keeps the CLI's `--max-usd` wording for the CLI paths. An error from a non-200 answer now names the model (`{model} answered HTTP ..`) instead of the word Carbon.
4. `distill::wrap` (the brain's Definitions-based wrapper, now the lab's too; `distill` writes byte-identical files, the recorded runs and tests pass unchanged), `distill::not_gated` and `distill::gate_defs(text, previous: Option<&Definitions>, &IdRules { required, removed }, allowlist, cases)`. `gate_defs` runs the core's gate plus T2.1e's required-id and dropped-id checks; `gate_text` reads the files and calls it. The brain's `gate_candidate` calls `gate_defs` after its own version-above-published check. **Removal record in the brain:** the brain has no mechanism that records a user's decision to drop a family, so it passes `IdRules.removed = &[]` (`candidate::NO_REMOVALS`): any previous id the candidate does not cover fails the gate (fail-safe). Required ids are the configured prompt directory's (`required_ids`), read in the run's gate-inputs step, before it spends. Excusing a drop in the brain needs a recorded user decision and a mechanism to carry it, a new task.
5. `Http::get(url, headers)` has a default that refuses ("does not support GET"), so existing POST-only fakes compile and cannot reach anything by accident; `ReqwestHttp` overrides it (and gains `with_timeout`). The brain's `MetadataGet`/`ReqwestMetadata` are gone: `identity::MetadataTokens<H: Http>` takes the lab's `Http`, and `adc` builds a `ReqwestHttp` with a 30 second timeout for it.

**Review fixes (P6).** `CallFiles::sent()` now means an HTTP send was attempted (the sink is told right before the POST, after the token is in hand), not that `request.json` exists: the lab records the request before fetching the token, so a failed token fetch used to read as sent. The brain uses it, so a token or auth failure before any send charges nothing and leaves the accepted submissions pending. A sent answer whose `usageMetadata` carries no `promptTokenCount` is charged its worst case (and the call record's `usage` is `None`), as the code comment and docs/brain.md promise. Tests: `a_failed_token_fetch_is_not_a_send` in `lab/tests/lab.rs`, and `brain/src/sent_tests.rs` (a `#[cfg(test)]` module, since `brain/tests/` is not this task's): token failure charges $0 and leaves sub-0001 to sub-0003 unconsumed in a whole run, a sent answer with no usage is charged `estimate.worst_case_usd`, and one with usage is charged what it reported.

Brain: `LabDistiller::new(cfg, http, tokens)` takes the configured model and location, refuses a model with no price (`prices_for`) and calls `call_in_memory`; the scratch `work_dir`, `collect_files`, `CALL_FILES`, `candidate::wrap`/`not_gated`, `MetadataGet` and `ReqwestMetadata` are deleted, and `SpendGuard` uses `check_budget`. Tests in `lab/tests/lab.rs`: `endpoint_for`, the price table and the unpriced model refusal (call and `send`), the neutral guard, in-memory files equal to `send`'s, `wrap`, `gate_defs` on a missing required id and on an unrecorded dropped id, `Http::get`. The four existing `SendOptions { .. }` literals in `lab/tests/lab.rs` gained the two new fields; no assertion changed. **Open for the orchestrator:** `brain/tests/contract.rs` (uses `MetadataGet` and `MetadataTokens { get }`) and `brain/tests/run.rs` (`LabDistiller::new` takes three arguments; the "another model or location is refused" test now holds only for a model with no price) need the small edits in the report; they are outside this task's owns.

---

### T2.1g: The required-ids marker with no list after it errors
```yaml
requires:   [T2.1e]
fixture-ok: yes
size:       XS · light
owns:       lab/src/ids.rs, lab/tests/lab.rs
status:     done
```
Finding from review-p2e (low): `ids::required_ids` promises "a garbled list is an error, never a silent empty requirement", but a marker sentence at end-of-file — no following non-empty line — returns `Ok(vec![])`, a silent empty requirement, the fail-unsafe direction. A merely deleted list line normally leaves a heading that fails the kebab-case check; the silent case needs truncation exactly after the marker.

**Done when:** a prompt whose marker sentence has no following list fails with an error (test); every existing ids test passes unchanged; the gate passes.

**Notes.** All offline, gate green, nothing sent. `required_ids` now reads the marker line first: no marker in the prompt still returns an empty list (the lab's fixture prompts require nothing, so `the_test_fixture_prompt_carries_no_required_ids` passes unchanged), but a marker whose following non-empty line never comes — the file ending at the marker line, or only blank and whitespace-only lines after it — is the same kind of error as the garbled list: `<prompts>/distill.md announces required family ids but no list line follows the sentence`, naming the file. The garbled-list handling itself is untouched (a non-list line still fails the kebab-case check; a period-only line still fails the empty check), and the doc comment now states the behaviour exactly: a prompt without the sentence requires nothing; a sentence with no non-empty line after it, or a garbled list line, is an error, never a silent empty list. Three tests appended to `lab/tests/lab.rs` (93 before, 96 after — the brief's 91 predates review-p2e's two pinned variant tests; `git diff --numstat` on the file shows 58 added, 0 deleted, additions only): `a_prompt_truncated_right_after_the_marker_line_errors` (the error names the file and the missing list), `a_marker_followed_only_by_blank_lines_errors_too`, and `a_marker_with_a_list_line_still_parses_its_ids` (the temp-prompt harness of the two error tests proven sound: marker + list line parses the ids and strips the final period). **Evidence:** `./tools/check.sh` exit 0 in the worktree (fmt, clippy `-D warnings`, the whole workspace suite incl. the Android section, secret scan); `cargo run -q -p clarity-lab --bin clarity-lab -- gate definitions/v1.json` exit 0, `passed: true`, zero REAL false FAKEs, with the required-ids check live.

---

### T2.2: Distillation prompt and response schema
```yaml
requires:   [T1.1, T1.7]
fixture-ok: yes
size:       M · frontier
owns:       lab/prompts/, lab/tests/prompts.rs
status:     done
```

---

### T2.2a: Remove the families bounds from the response schema
```yaml
requires:   [T2.2]
fixture-ok: yes
size:       S · mid
owns:       lab/prompts/, lab/tests/prompts.rs, lab/tests/lab.rs (the p9-schema test only)
status:     done
```
T2.3a's ladder named the cause of the v1 400: p1 (families bounds `minItems: 1, maxItems: 2`) was **accepted** and p9 (byte-identical to the v1 request's schema and generationConfig, bounds `minItems: 22, maxItems: 42`) was **rejected** with the same `INVALID_ARGUMENT` — the bounds values are the only variable. The user approved this path when approving p9: the bounds go, the prompt's "at least 22 families" demand stays, and the core's gate enforces the count offline (review p2c: the core checks only 1 to 48 families, not the 22).

- Remove `minItems`/`maxItems` from the `families` array in `lab/prompts/families.schema.json`. Nothing else in the schema or the prompt text changes.
- Update every pin of the bounds: `lab/tests/prompts.rs` (the schema-shape and limits tests that assert 22/42) and the T2.2 notes' design-choice sentence here.
- Re-point T2.1c's `p9s_schema_is_v1s_schema…` (lab/tests/lab.rs): p9's schema can no longer equal the live prompts file, so compare it against the recorded v1 request's schema (`lab/runs/v1/request.json`, the historical record of what was rejected) — the test keeps its meaning, now as history instead of live agreement.
- Render `clarity-lab prompt --version 1`; the new body differs from the rejected one only by the bounds' absence.

**Done when:** the schema carries no `minItems`/`maxItems` on the families array (a test asserts the keywords are gone); the rendered body's only difference from `lab/runs/v1/request.json` (since T2.3's second attempt archived it: `lab/runs/v1/attempt-1/request.json`) is the bounds' absence (documented diff or test); the gate passes; no live call; the new body's hash, size and guard worst case are in the report for the user's T2.3 approval.

**Notes.** All offline, gate green, nothing sent. `families.schema.json` lost exactly the two lines on the `families` array (`minItems: 22`, `maxItems: 42`); no other schema text and no prompt text changed. **The new body for the user's T2.3 approval: sha256 `5c189cdcd11815f11e7ebace7b3f72985890699ce9fec15f27d89f3d20257f61`, 112,067 bytes** (the rejected body was `e20feff0…abcc` at 112,119; the 52-byte difference is exactly the two bound lines), guard worst case **US$1.5349 at list** (56,034 input tokens at the guard's two-bytes-per-token floor plus the full 65,536 output cap), so a `--max-usd` of at least 1.54 stands. Verified against `lab/runs/v1/request.json` (now `attempt-1/request.json`): `jq -S 'del(.contents)'` of both differs only by the two deleted lines, and the user turn and `systemInstruction` are byte-identical. Tests: a new `the_families_array_carries_no_count_bounds` pins that the array carries neither keyword in the file and in the rendered body, and that the prose demand ("Write between 36 and 42 families") and the 65,536 cap are what bound the answer now (13 tests in `lab/tests/prompts.rs`); the limits test dropped its `maxItems`-versus-`MAX_FAMILIES` line with the bound; T2.1c's p9 schema test is re-pointed and renamed `p9s_schema_is_the_rejected_v1s_schema` — p9's schema now compares against the schema inside the recorded rejected request, since the live file moved. The probe bodies p1–p9 re-render byte-identical (the renderer sets each probe's bounds itself), so the probe files, README and hashes are untouched, as are every other probe test. `asks_for`'s own bounds stay: accepted p1 carried them.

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

**Notes.** `lab/prompts/` holds `system.md` (role: the lab of a scam detector; signatures and warnings, never scam messages), `distill.md` (the user turn) and `families.schema.json` (the `families` object form, sent as `responseJsonSchema`). The user turn gives the detection purpose, how the phone normalizes and matches (including the digit-between-letters fold), the routing by severity, the built-in risk lexicon in summary so families add the pretext and the name rather than repeat it, the family table, every per-family rule by its core code (the common-word list and the eleven everyday sentences quoted in full), the size rule, the 22 required ids, a list of themes Carbon may add, one worked example family, a checklist, then the evidence. **Evidence:** all 60 `genuine` lines, marked as what no family may match, and 16 lines from each of the 22 scam families (352 of 811), chosen deterministically: in file order, round-robin over the channels sms, whatsapp, call. Format: `- [sms from <sender>] text`, `- [call note] text`. The evidence block was generated from `corpus/` by a scratch script with that rule and pasted in; regenerating it after a corpus change means re-running the same rule. No test-set text or test-set world (its senders, contacts) is in the prompt. **Size:** the rendered body for version 1 is 112,119 bytes, about 35,800 tokens by the core's `estimate_tokens` (about 27,000 at four characters a token); the lab's guard counts it as 56,060 input tokens, so its worst case was US$0.88 at list price (US$0.22 input, US$0.66 for 32,768 output tokens); after T2.1a's 65,536 cap it is US$1.53 and the body's hash is `e20feff0…abcc`. **Design choices:** the schema is drawn tighter than the core so the answer fits both the projection budget and the output cap: 42 families at most, 22 required — **T2.2a removed the two array bounds (user-approved): the ladder proved their values were the verified cause of the v1 400 (p1, bounds 1/2, accepted; p9, bounds 22/42, rejected), so the count now rests on the prompt's demand of 36 to 42 families and the streamed output cap; offline the core checks only 1 to 48 families, not the 36 to 42 or the 22 required ids (review p2c); the new body's sha256 is `5c189cdc…7f61`** — id at most 32 characters with a kebab-case `pattern`, name 40, impersonates 32, explanation 90, phrases 12, regexes 4, sender patterns 3, `min_hits` 1 to 6; `hi`/`ml` are left out of the schema (optional under schema 1). The prompt asks for projected lines of about 160 characters so 40 families stay under 2,000 estimated tokens, `min_hits: 2` by default, `low` for families with no corpus evidence, and sender patterns only as an extra hit. Brands are described by category rather than listed, except a few ordinary-looking words on the tripwire (apple, axis, lic, ola, reliance, tata, tcs, ups, zoom). `uniqueItems` is not used (the prompt states "no repeats"), since which JSON Schema keywords Carbon honours beyond those T0.3 saw is unverified. `lab/tests/prompts.rs` (12 tests): the real prompt renders through the CLI; a full 22-family response and the prompt's own example pass a small in-test JSON Schema validator (which fails on any keyword it does not check) and `Definitions::validate`; the schema rejects snake_case ids, unknown fields, bad enums, missing fields and over-long text; its fields, enums and limits match the core's `Family`, `Severity`, `Ask` and `limits`; no test-set text, sender or contact is in the body; the quoted common words, everyday sentences and rule codes match the core; every corpus family has evidence and is required.

---

### T2.3: Live v1 run ★
```yaml
requires:   [T0.1, T0.3, T1.1, T1.2, T1.5, T1.6, T1.7, T2.1, T2.1a, T2.1b, T2.2, T2.3a, T2.1d]
fixture-ok: no
size:       M · frontier · b
owns:       definitions/, lab/runs/, lab/tests/lab.rs (the p9 record path only)
status:     done
```
**The gate on the whole product.** On a live lab account, with the approved request body and a budget the user sets in the brief:

1. `clarity-lab distill --version 1 --max-usd <budget>`.
2. If the gate fails, report to the orchestrator; a `repair` call only on the user's say-so, within the remaining budget.
3. Commit `definitions/v1.json`, the raw response, `usageMetadata` and the gate report.

Record in the task notes: tokens in and out, the cost, the gate report on the English cases (REAL false FAKEs, FAKE recall overall and on the held-out slice), families that never fired, and anything Carbon refused or ignored.

**Done when:** `definitions/v1.json` passes `clarity-lab gate` with zero REAL false FAKEs; the raw run is committed under `lab/runs/v1/` with no token, e-mail or project number; the spend is in the handoff log.

**Notes.** **The live call was rejected: no definitions.** The rendered body hashed to the approved `e20feff0…abcc` (112,119 bytes) before sending, and `lab/runs/v1/request.sha256` records the same hash. `source tools/env.sh && cargo run -q -p clarity-lab -- distill --version 1 --max-usd 2.00` passed the guard, minted a token and sent the one request; Carbon answered within about 3 seconds with `HTTP 400 (INVALID_ARGUMENT): Request contains an invalid argument.` and the command exited 2. No stream began, so there are no tokens in, candidates or thoughts, no `finishReason`, no `usage.json`, no `response.sse`/`response.json` and no `gate.json`; a 400 rejected before generation processes no tokens, so the spend is expected to be US$0.00 (not confirmed against the billing console). Only `request.json` and `request.sha256` are committed. No retry, probe or repair was made. **Findings for the orchestrator:** (1) the cause is not identifiable from the message; the plausible suspects are untested parts of the body: the schema keywords T0.3 never sent (`pattern`, `minLength`, `maxLength`, `minItems`, `maxItems`, `minimum`, `maximum`, `additionalProperties`; T0.3's accepted schema used types, enums, arrays of objects and `required`), and `maxOutputTokens` 65,536 on the streaming endpoint, which research/carbon.md documents but no live call has used. Finding out costs a call the user must approve. (2) `call_carbon` does not save a non-200 body, so the full error (which may carry a `fieldViolations` detail naming the field) was not kept; only its first 300 characters of `message` were printed. (3) `preflight` blocks a second distill only when `response.sse` or `response.json` exists, so with only `request.json` on disk a rerun of `distill --version 1` would send again; any rerun needs a new approval and a change to the body means a new hash anyway.

**Second attempt (body `5c189cdc…7f61`): accepted, but Carbon answered `{"families": []}`. The gate failed; no definitions.** Before sending, the rendered body hashed to the approved `5c189cdcd11815f11e7ebace7b3f72985890699ce9fec15f27d89f3d20257f61` (112,067 bytes). The call was `distill --version 1 --max-usd 1.54 --rerun-approved 5c189cdc…7f61`, with credentials from `tools/env.sh`. It archived the rejected `e20feff0…abcc` request into `lab/runs/v1/attempt-1/`, passed the guard (worst case US$1.5349) and sent one request. HTTP 200, `finishReason: STOP`, model `gemini-4-carbon`, no `promptFeedback` and no safety block. **Usage:** 32,841 prompt tokens, 26 candidate tokens, 32,467 thought tokens, 65,334 in total. **Cost: US$0.781224 at list, US$0.390612 net of the promotion.** Wall time was about 7.5 minutes (449 s for the whole command). The whole visible answer is `{"families": []}`. It arrived in the first of two stream events; the second carried only an empty text part with an opaque 157 KB `thoughtSignature`. The gate's report is `failures: ["no families"]` with `report: null`. There is no confusion matrix, so there are no figures for REAL false FAKEs, FAKE recall (overall or on `en-h-*`), ASK handling, family count, severities, families that never fired or the projection's tokens (0 of 2,000).

**What happened.** Carbon accepted the request and thought at length, then emitted the smallest answer the schema allows. T2.2a removed `minItems`, so an empty `families` array is schema-valid, and constrained decoding let Carbon stop there. Thought plus candidate tokens total 32,493, just under 32,768, the per-segment ceiling research/carbon.md gives for non-streaming. Carbon was far from the 65,536 `maxOutputTokens` cap, so this was not `MAX_TOKENS`. The likely reading is that default (`MEDIUM`) thinking has its own ceiling of about 32k tokens on this endpoint and Carbon ran into it. After that, the schema let it close with `[]` instead of writing about 40 families. It is not a refusal: there is no block, no message, and the answer is valid JSON. The thought text is not returned, so the cause cannot be confirmed from the files. **What a repair or rerun would need (the user's decision; nothing was sent):** an answer that cannot be empty and less thinking per answer. Options: put back a small `minItems` (p1 proved 1 is accepted, and 22 is a 400), ask for fewer families per call (batches), or set `thinkingConfig` level `LOW`. Each of these is a new body and a new hash for approval. A `repair` resending the same body would hit the same ceiling. Run files committed: `request.json`, `request.sha256`, `response.sse`, `response.json`, `usage.json`, `gate.json` and `attempt-1/`. Scans of `lab/runs` (token, project id, `projects/<digits>`, e-mail) found nothing. **The archive step broke the gate.** `--rerun-approved` moved the rejected body into `attempt-1/request.json`, but `lab/tests/lab.rs::p9s_schema_is_the_rejected_v1s_schema` (T2.2a) still reads `lab/runs/v1/request.json` as the record of the rejected body. That path now holds the accepted `5c189cdc…` body, which has no bounds, so the test fails (61 of 62 pass). It is the only failure across the workspace; `cargo test --no-fail-fast` was checked. The fix is to re-point the test at `runs/v1/attempt-1/request.json`, which was outside T2.3's `owns`. The orchestrator extended `owns` to that one path. The test now reads `attempt-1/request.json`, the only change being that path and rustfmt's wrap of it. The gate is green, and the run files are committed with the fix.

**Third attempt (body `c9b57dd8…2bdd`, T2.1d: `thinkingLevel` LOW, families `minItems: 1`): Carbon wrote 38 families, but the gate failed on two brand-tripwire hits. No definitions.** Before sending, the rendered body hashed to the approved `c9b57dd828d7b07847370ca3d62c19329655d09a1495cabbbc2cb501b4ee2bdd` (112,152 bytes). The call was `distill --version 1 --max-usd 1.54 --rerun-approved c9b57dd8…2bdd`, with credentials from `tools/env.sh` sourced in a two-line wrapper outside the repository. It archived the second attempt (`5c189cdc…7f61` request, response, usage and gate) into `lab/runs/v1/attempt-2/`, passed the guard (worst case US$1.535024) and sent one request. HTTP 200, `finishReason: STOP`, model `gemini-4-carbon`, no `promptFeedback` and no safety block. **Usage:** 32,850 prompt tokens, 11,081 candidate tokens, 0 thought tokens (`usageMetadata` carries no `thoughtsTokenCount` at all under LOW; the stream has one opaque `thoughtSignature`), 43,931 in total. **Cost: US$0.35302 at list, US$0.17651 net.** Project total: US$1.249504 list / US$0.624752 net. Wall time was 147 s for the whole command (392 stream events). The answer is valid families JSON: **38 families** (28 `medium`, 7 `high`, 3 `low`), 267 phrases, 67 regexes, no sender patterns, `min_hits` 2 on 26 families and 1 on 12. **The gate's report** is `passed: false` with two failures and `report: null`, because a validation issue stops the gate before scoring: (1) `[fake-helpline-call] names a third-party mark ("google")` in the regex `\b(complaint|refund desk|customer care)[^.]{0,40}\b(google form|fill this form|upi pin|cvv)\b`; (2) `[video-call-extortion] names a third-party mark ("youtube")` in the regex `\b(nude|obscene|private) video\b[^.]{0,45}\b(upload|contacts|youtube|pay|delete)\b`. Validation collects every issue, so nothing else failed it: every regex compiles, there is no PII or long number, and the English prompt projection is about 1,821 of the 2,000-token budget (6,371 bytes, estimated offline with `clarity_core`'s `estimate_tokens` from a scratch crate outside the repository; the other languages fall back to English, so they are the same). With no scoring, there are no figures for REAL false FAKEs, FAKE recall (overall or on `en-h-*`), ASK handling or families that never fired. **What Carbon ignored:** the prompt's "no brands" rule names social and video apps explicitly, and Carbon still put two marks into regex alternations as literal scammer wording ("google form", "youtube"). A third mark, "twitter", is in `fake-helpline-call`'s phrase `complaint registered on twitter`; the tripwire in `core/src/brands.rs` does not list it, so the gate let it through, but it breaks guideline 6. Nothing was refused. `fake-helpline-call` is `low` although it asks for remote access, credentials and an OTP. The invariant does not depend on severity, so this is a quality note, not a safety one. **What a repair would need (the user's decision; nothing was sent):** in `fake-helpline-call`, drop `google form` from the second group (for example `online form`) and reword the twitter phrase (for example `complaint registered online`); in `video-call-extortion`, drop `youtube` from the alternation (for example `social media`), leaving the family's second regex and its phrases as they are. Then the gate can score. A `repair` resends the saved request plus this answer (about 44k input tokens) under the same 65,536 cap. Its guard worst case is about US$1.6 at list (about 152 KB of body at the guard's two bytes per token, plus the full cap), above the US$1.19 left of the US$1.54 approval, so a repair needs its own budget approval. Its likely cost is about US$0.40 list at this answer's size. Run files committed: `request.json`, `request.sha256`, `response.sse`, `response.json`, `usage.json`, `gate.json`, `attempt-1/` and `attempt-2/`. Scans of `lab/runs` (token, project id, `projects/<digits>`, e-mail regex) found nothing. `./tools/check.sh` exits 0; the archive step broke no test this time (the p9 test reads `attempt-1/`, which stayed in place).

**Repair (body `6e5be5cc…aeac`): the gate passed and `definitions/v1.json` is written.** The call was `repair --version 1 --max-usd 1.70 --user-approved --rerun-approved 6e5be5cc9166855111d9ad37141f399b2fca2d68908a8819d3a9ceb4e5e7aeac`, with credentials from `tools/env.sh` sourced in a two-line wrapper outside the repository. The hash was pinned by the lab itself: since T2.1c, `lock_rerun` checks the rendered body against `--rerun-approved` before anything is sent, first repair included, and `repair.request.sha256` and the sha256 of `repair.request.json` (152,131 bytes) both equal the approved hash. There was nothing to archive (no earlier repair files). The guard's worst case was US$1.614984 (76,066 input tokens estimated plus the 65,536 cap), under the US$1.70 approval. One request was sent. HTTP 200, `finishReason: STOP`, model `gemini-4-carbon`, no `promptFeedback` and no safety block. **Usage:** 44,065 prompt tokens, 11,081 candidate tokens, 0 thought tokens (no `thoughtsTokenCount` again under LOW), 55,146 in total. **Cost: US$0.39788 at list, US$0.19894 net.** Project total: US$1.647384 list / US$0.823692 net. Wall time was 122 s for the whole command (408 stream events). **The gate report, English (311 cases):** zero REAL false FAKEs (103 of 103 REAL stay REAL). FAKE recall is 22 of 107 (0.206): 84 FAKE are ASK and one, en-139, is at the REAL floor (the lexicon gap the orchestrator's preview found). On the held-out slice FAKE recall is 2 of 20 (en-h-032, en-h-062), with 18 ASK and none at REAL. The 101 ASK cases: 36 ASK, 65 REAL, none called FAKE. Hindi and Malayalam (P9) get no FAKE from the English-only families; hi-014 and ml-014 are at the REAL floor, and neither language has a REAL false FAKE. `clarity-lab gate definitions/v1.json` run on its own exits 0 and gives the same report as `repair.gate.json`. **Families:** 38 (28 `medium`, 7 `high`, 3 `low`), 267 phrases, 67 regexes, no sender patterns. 13 fired on the test set (apk-install-trap, challan, courier-fee, customs-gift, digital-arrest, loan-fee, power-disconnection, qr-to-receive, remote-access, reward-points, task-scam, tax-refund, wrong-transfer). 25 never fired, and the gate lists them as warnings: kyc-block, lottery-fee, relative-new-number, otp-hijack, investment-group, sim-deactivation, pension, scholarship, job-deposit, romance-gift, card-limit-upgrade, fake-helpline-call, video-call-extortion, army-buyer-advance, gas-water-cut, toll-tag-kyc, insurance-bonus, govt-scheme-fee, hospital-friend-emergency, call-forwarding-code, franchise-dealership-fee, work-at-home-kit, pan-aadhaar-penalty, rental-visit-token, crypto-doubling. **Projection:** about 1,821 of the 2,000-token budget (6,371 bytes, estimated offline with `clarity_core`'s `estimate_tokens` from a scratch crate outside the repository; Hindi and Malayalam fall back to English and give the same figure). **The diff against the third attempt:** the same 38 ids in the same order, none added or removed. Exactly two families changed, in exactly three strings. In `fake-helpline-call`, the regex alternation `google form` became `online form`, and the phrase `complaint registered on twitter` became `complaint registered online`. In `video-call-extortion`, the alternation `youtube` became `social media`. Every other field of every family is byte-identical, including severities and `fake-helpline-call`'s `low`. **"complaint registered on twitter" is gone**, although the repair message did not mention it, and `twitter`, `google` and `youtube` no longer appear anywhere in the file. The three replacements are word for word the orchestrator's preview. `definitions/v1.json`'s families equal the families in `repair.response.json` exactly; nothing was hand-edited. Run files committed: `repair.request.json`, `repair.request.sha256`, `repair.response.sse`, `repair.response.json`, `repair.usage.json`, `repair.gate.json`, and `definitions/v1.json`. Scans of `lab/runs` and `definitions`, file names only, found nothing. They covered the project id from `CLARITY_GCP_PROJECT`, `projects/<digits>`, the e-mail regex, the `ya29.` token shape, `bearer`, the ADC refresh token and client secret (loaded into a variable, never echoed) and a freshly minted access token held in a variable. The same scans over the command's own output found nothing either.

---

### T2.1h: A list entry with whitespace before its period parses
```yaml
requires:   [T2.1g]
fixture-ok: yes
size:       XS · light
owns:       lab/src/ids.rs, lab/tests/lab.rs
status:     done
```
Finding from review-p2f (LOW, pre-existing, fail-safe — it errors, never silently passes; the live prompt is unaffected): in `required_ids`, a list entry with whitespace before its sentence-final period (`theta-two .`) fails the kebab-case check as `"theta-two "`, because the per-id `trim()` runs before `trim_end_matches('.')`. Decide soundly: fix the order (strip the period first, or trim after the strip) with a test pinning the spaced-period form, or record why the strict reading stays. Either way the kebab check must still reject real garbage.

**Done when:** the decision is recorded in the task notes; if fixed, a test pins the spaced-period form; every existing ids test passes unchanged; the gate passes.

**Notes.** Fixed, not kept strict. **Decision.** The prompt's list is comma-separated and the final entry carries the sentence period, so `theta-two .` is a formatting variation of the same list, not malformed content: the id is `theta-two`, and the only thing out of place is the space the sentence put before its full stop. Rejecting it made a cosmetic edit to `distill.md` fail the gate — fail-safe, but the kebab check is meant to catch wrong ids, not wrong punctuation. The fix strips the period first and trims what it exposed, rather than relaxing the id rule. **Fix.** `required_ids` now maps each entry through `.trim().trim_end_matches('.').trim()`: the first trim removes surrounding whitespace, the strip removes the sentence period, and the second trim removes any whitespace the strip exposed. `is_family_id` is untouched, and the marker-with-no-list and empty-list errors are unchanged (T2.1g). **Tests.** Two appended to `lab/tests/lab.rs` (100 tests in the file, 98 before): `a_list_entry_with_whitespace_before_its_period_parses` writes a spaced-period prompt and its unspaced twin and asserts both parse to `["kyc-block", "theta-two"]`; it failed before the fix with `"theta-two " is not a kebab-case family id` and passes after. `garbage_ids_still_fail_the_kebab_check` feeds a capitalised id, an underscore, a leading hyphen, a trailing hyphen and a doubled hyphen (each with the spaced period) and asserts each still errors with the offending id named. The T2.1g tests, the CRLF and two-marker tests and `the_prompt_pins_the_22_required_ids` (the live 22 ids) all pass unchanged. **Evidence:** `cargo test -p clarity-lab --test lab` → 100 passed, 0 failed; the seven ids tests by name → 7 passed; `./tools/check.sh` exit 0 (fmt, clippy `-D warnings`, workspace tests including the Android section, secret scan).

---

## Exit criteria

- [x] Definitions v1 is committed and passes the gate (T2.3). Review p2c: `clarity-lab gate definitions/v1.json` exits 0, zero REAL false FAKEs, the report byte-identical to `repair.gate.json` at that snapshot (later landings — T1.2c's swap, T1.3c/T1.3d's routing, T2.3b's removals — changed the report; review-p2e re-verified the substance); `lab/tests/lab.rs` now runs the gate on the shipped file.
- [ ] The lab can write vN+1 from the same commands on a later account (P6). Offline only so far: `prompt --version 2 --previous definitions/v1.json` renders; no later account has been used.
- [x] Every Carbon call made in this phase was approved and its spend recorded. Review p2c: six calls (T2.3's four, T2.3a's p1 and p9), each approval on the handoff log, by hash, in a commit before the one that records its send; each cost recomputed from its `usageMetadata` at `cost.rs`'s rates (totals in `research/carbon.md`).

---

### T2.1i: The gzip PUT test stops resetting its own connection
```yaml
requires:   [T6.4a]
fixture-ok: yes
size:       XS · mid
owns:       lab/src/http.rs (the test module only)
status:     in-review
```
From T6.6 (and T6.4a/T5.3f before it): `a_put_asks_for_gzip_and_its_answer_is_decoded` fails intermittently with "error decoding response body" (2 of 3 isolated runs in one session; also under concurrent gates). The test server in `serve_once` answers without reading the request body, so closing the socket can reset the connection before the client reads the reply. Read the request's `Content-Length` bytes of body before responding (and keep returning the request text to the test). No production code changes; no assertion weakened.

**Done when:** the test passes 50 times in a row in isolation (`cargo test -p clarity-lab --lib a_put_asks_for_gzip -- --test-threads=1`, looped), and once more under the full gate; the fix is in the test helper only; the gate passes.

**Notes (sonnet-flake):** `read_head` in the `http.rs` test module now also reads `Content-Length` bytes of body after the head, before `serve_once` answers, and returns head plus body as the request text. Before: 6 of 30 isolated runs failed. After: 0 of 50. Test module only; no assertion changed.


**Review (review-p2g).** Every Done-when clause was re-run from `zcode/review-p1d-p2g` off `main 7a240eb`, offline; the only traffic was on the loopback interface.

- **Clause 1, fifty times in isolation, then the gate: holds.** `cargo test -p clarity-lab --lib a_put_asks_for_gzip -- --test-threads=1`, the task's own command, run fifty times on the landed helper: 50 passed, 0 failed, with every result line kept in my scratch log. Under load, 24 parallel loops of 25 runs of the same test binary: 600 passed, 0 failed. The full gate is below.
- **The diagnosis is the one the task names.** The lab's real client, captured by a raw listener, sends the test's PUT with `content-length: 2` and the body in the same read as the head (200 of 200 PUTs). The helper reads the head a byte at a time. Before the fix it then answered and dropped the socket with those two bytes unread, and Linux answers a close with unread data by resetting the connection. At the TCP level, with no HTTP client, a server that behaves as the old helper did reset the connection on 300 of 300 requests (299 after the full reply had arrived, 1 with the reply lost); one that reads the body first ended cleanly on 300 of 300. The reset is a race the client loses under load. The old helper passed 30 of 30 quiet runs here, and failed 237 of 600 under the parallel load, every failure with "reading the response failed: error decoding response body". `read_head` now reads exactly `Content-Length` bytes: the first `content-length:` line, trimmed and parsed as `usize`, then `read_exact`.
- **Edge cases of the new helper**, each run from a verbatim copy under a watchdog. With no `Content-Length`, with `Transfer-Encoding: chunked`, or with a head that never ends, the head is returned and the body left unread, as before the fix. With a `Content-Length` larger than what the peer sends, `read_exact` waits until the peer closes, and the server thread then panics. Nothing can hang the test: its client has a 20 second total timeout and closes then, and the client's own `unwrap` fails first. A malformed or an enormous `Content-Length` panics the server thread; this test's client sends neither.
- **Every caller of `serve_once`**, five, all in this file, reads the returned text. The two GETs send no body, so nothing changes for them. The PUT and the POST send `{}`. Their assertions look at the start of the text, count `accept-encoding:` and look for two headers, none of which `{}` contains, so the body's presence changes no assertion. A body that itself held `accept-encoding` would now fail the POST's negative assertion: a false failure, never a false pass. No other test server exists in the repository; `TcpListener` and `TcpStream` appear only in this test module.
- **Clause 2, test helper only, nothing weakened: holds.** `3e11dcc` touches `lab/src/http.rs` (12 lines added, 2 removed) and the task's lines in the phase file. Both hunks sit at lines 194 to 214, inside `#[cfg(test)]`, which runs from line 174 to the end of the file. Lines 1 to 173, the production part, have the same blob id before and after. The 19 assertion lines are identical in text and order (9 `assert!`, 10 `assert_eq!`): none removed, loosened or made conditional, and no sleep, retry or `#[ignore]` came in. The one line matching "ignore" is `eq_ignore_ascii_case`, there before. The three tests keep their names.
- **Finding 1, low, fixed: `serve_once`'s doc still said it returns the request head** (8554a70). The names `read_head`, and its local `head`, now hold head plus body. I left them, because the task's text and notes use them.
- **Finding 2, low, accepted unless the helper is rewritten: the helper has no read timeout and trusts `Content-Length`.** A client other than this one could keep the server thread waiting. Not changed: a timeout would be new behaviour in a test helper, and the fix the task asks for is the body read. Owner: T2.1i's implementer, if the helper is ever generalised.
- **Surprising.** The reported before-rate, 6 of 30 in isolation, did not reproduce in a quiet loop (0 of 30). It took the parallel load to show the failure, which fits "also under concurrent gates". In this shell a bare `cargo` fails with "unknown proxy name" and works through `bash -c`.
- **Gate.** `./tools/check.sh` on the review branch at `8554a70`, the last code commit: exit 0, 35 test-result lines, 483 passed, 0 failed, 0 ignored; the deploy dry run and the Android section ran; the secret scan found nothing. The gzip PUT test passed once more inside it, with the lab's 5 unit tests.
- **T2.1i can close.**

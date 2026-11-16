# P0: Ground

What every later phase codes against: the accounts, the scaffold and gate, and the measured stack (Carbon on Vertex, Firebase AI Logic on Android), with recordings so most tasks run offline. Product.md's open questions are closed here.

Read first: [`../product.md`](../product.md), and the hackathon brief at `~/work/hackathons/firebase-hybrid-ai.md` (read only).

---

### T0.1: Accounts and keys
```yaml
requires:   []
fixture-ok: no
size:       S · user
owns:       none (gcloud configurations and the keyring)
status:     ongoing
```
**Ongoing until the cutover to the user's personal Google account.**

The hackathon work starts on a **lab account**: an ADC-only Google Cloud account (its org disallows API keys) with a project, billing and Vertex AI, issued by the hackathon's quota sprints. Each lab account lasts about four days. Until the cutover, the user refreshes it every four days:

1. Receive the new account and its project.
2. Re-authenticate ADC in the separate gcloud configuration directory, `CLOUDSDK_CONFIG=~/.config/gcloud-clarity`: `gcloud auth login`, `gcloud config set project <new project>`, `gcloud auth application-default login`, `gcloud auth application-default set-quota-project <new project>`. The ADC file is `~/.config/gcloud-clarity/application_default_credentials.json`.
3. Set a **budget alert** on the new project. Turn billing off or close the old project before it lapses, so nothing rolls into paid usage.
4. Confirm `gemini-4-carbon` answers at `location=global` on the new project (T0.3's probe, replayed with one tiny call), and record the refresh in the handoff log: the new project id, that Carbon answered, and spend so far. Record no account e-mail.

Because the project id changes with every refresh, no code or doc may hard-code it (T0.2 reads it from the active configuration).

**Cutover.** When the lab accounts stop, the work moves to the user's personal Google account: its own gcloud configuration, its own ADC, and the Firebase project from T0.5. At cutover, the user records which models the personal account can call (Carbon may not be available there; product.md keeps Carbon to the lab accounts), and the orchestrator re-runs T0.3 against it. At the cutover the brain service moves to the personal project (T6.5), and its distiller stays Carbon there (the user's decision; not Argon), once T6.5 has confirmed the personal account can call it and recorded the price. This task closes when the cutover is recorded.

Keyring entries (`service <x> account clarity`), created when the task that needs them starts: `featherless` (T0.6: the user stores their existing Featherless key under this name), `firebase-appcheck-debug` (T5.1), `android-keystore` (T8.2).

**Done when:** the cutover to the personal account is recorded in the handoff log, `tools/env.sh` selects it, and T0.3 has been replayed against it. Until then: each refresh is logged, every live project has a budget alert, and no expired project carries billing.

---

### T0.2: Scaffold and gate
```yaml
requires:   []
fixture-ok: yes
size:       S · light
owns:       AGENTS.md, tools/check.sh, tools/env.sh, .github/, rust-toolchain.toml, rustfmt.toml, Cargo.toml, .gitignore
status:     done
```
Drafts exist for `Cargo.toml` and `.gitignore` (at `ba817fb`). Review them; add the rest. No licence for now, by the user's decision: T8.6 adds it before the repository goes public.

- `tools/check.sh`, the gate: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and a secret scan that fails if a tracked file looks like an ADC file, a `google-services.json`, a keystore or an App Check debug token. Android checks join it in T5.1. CI runs it.
- `tools/env.sh`, sourced before any live run: `CLARITY_GCP=lab` (default) or `CLARITY_GCP=personal` selects the gcloud configuration directory; it exports `CLOUDSDK_CONFIG` and `GOOGLE_APPLICATION_CREDENTIALS` and reads `CLARITY_GCP_PROJECT` from that configuration's active project. It also exports keyring values (none yet) by name. It leaves a variable already set alone, names a missing one, holds no value and prints none. Works under bash and zsh, from any worktree.
- `AGENTS.md`: the rules every agent follows, drawn from README's Developer Guidelines, plus how to run the gate and how credentials are reached.
- Pin the Rust toolchain. Keep the workspace `resolver = "3"`, edition 2024.
- Draft gap: `Cargo.toml` names no `rust-version`; `.gitignore` covers Android paths only by guess (T5.1 confirms them).

**Done when:** the gate passes on a clean clone; CI is green; sourcing `tools/env.sh` under both selections sets the variables and the project id and prints no secret; a planted `application_default_credentials.json` makes the gate fail.

**Notes (T0.2, `t0.2-scaffold`).** All eight owned paths are in place. `tools/check.sh` resolves the repository root from its own location, so it runs from any worktree or clone, and runs formatting, clippy under `-D warnings`, the workspace tests and the secret scan in that order, stopping at the first failure. The scan walks the working tree, not the git index, so a gitignored file that is present still fails it; it prunes `.git`, `target` and other build output, matches names (ADC, `google-services.json`, keystore, App Check debug token) and falls back to content markers for a renamed file, and prints file names and a category only. Planted ADC, Firebase client config and keystore files each fail the gate and are named. Content markers are assembled from fragments so the gate does not match its own source; the one deliberate narrowing is that ADC content detection needs both the `authorized_user` type and a refresh token, so prose that quotes one field name alone does not trip it.

`tools/env.sh` selects `lab` (default) or `personal`, exports `CLOUDSDK_CONFIG` unless already set, derives `CLARITY_GCP_PROJECT` by reading `active_config` and `configurations/config_<name>[.ini]` as text (no gcloud call, no hard-coded id), and points `GOOGLE_APPLICATION_CREDENTIALS` at that configuration's ADC file. The `CLARITY_GCP` label describes the configuration directory actually selected, not the selector that was asked for: a pre-set `CLOUDSDK_CONFIG` naming the personal directory yields `personal` even when the selector defaulted to `lab`, and a custom directory is left unlabelled (the caller's value, unset included, is untouched and nothing is warned about). An already-set variable is left alone, a missing directory, configuration file or project is named on stderr, and the caller's shell survives. It refuses to run when executed, makes no `secret-tool` call while the keyring list is empty, and never reads or exports the account e-mail. Checked under bash and zsh, four working directories, another worktree, each variable pre-set, both label/directory disagreements, and a custom configuration directory; sourcing prints no ADC content.

`rust-toolchain.toml` pins 1.99.1 with rustfmt and clippy; `Cargo.toml` gains `rust-version = "1.99.1"` in `[workspace.package]` and nothing else. Members pick that up only when their own `Cargo.toml` adds `rust-version.workspace = true`, which is T1.1's (`core/`) and T2.1's (`lab/`) to do; the toolchain pin already enforces the version for the whole workspace. `rustfmt.toml` sets only `edition = "2024"`, which is what rustfmt already inferred: `cargo fmt --check` exits 0 with the file present and no file is reformatted. `.gitignore` keeps every secret pattern and `lab/out/`; only a comment was added, recording that the Android paths are draft guesses for T5.1 to confirm.

The gate passes here and in a fresh clone of the branch. CI is proven too: on the first push to the new private remote the workflow ran the gate green — formatting, lints, all 52 tests and the secret scan — so `.github/workflows/ci.yml` is exercised, not just valid.

---

### T0.2a: Normalise the drafts for the gate
```yaml
requires:   []
fixture-ok: yes
size:       XS · light
owns:       core/src/, core/tests/
status:     done
```
Split out of T0.2: the gate T0.2 adds fails on the drafts from `ba817fb`. `cargo fmt --check` reports 61 diffs and `cargo clippy --workspace --all-targets -- -D warnings` reports three errors (`manual_pattern_char_comparison` in `allowlist.rs`, collapsible `if` in `definitions.rs` and in `gate.rs`). T0.2 cannot own those files, and their P1 owners have not started.

Mechanical only: `cargo fmt`, then the three lint fixes without changing behaviour. Land it before T0.2 so the gate goes green on `main`, and before the P1 tasks so their diffs stay about substance.

**Done when:** `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings` pass; `cargo test --workspace` still passes with the same tests; no assertion, fixture or test-set case changed.

**Notes (T0.2a, `t0.2a-fmt` at `05c6232`).** `cargo fmt` over the workspace touched 12 files, all under `core/src/` and `core/tests/`: both test files are formatting only, nine source files are formatting only, and three carry the lint fix as well. `allowlist.rs` uses the array-of-char `split(['-', ' ', '_'])`; `definitions.rs` and `gate.rs` use edition 2024 let-chains. Nothing else was fixed: no new `#[allow]`, no lint config, no assertion, fixture or test-set case edited, and `core/tests/fixtures/` and `testset/` are untouched. Test counts are unchanged at 28 lib unit, 14 in `definitions.rs`, 10 in `testset.rs` (52 total; `clarity-lab` has none). Both gates exit 0.

To keep the formatting honest, each pre-change file was extracted from `HEAD`, run through `rustfmt --edition 2024`, and diffed against its result: the nine source files and both test files come out byte-identical to formatting alone, and the only residue in the other three is the three lint edits themselves. That is the record that no assertion moved.

---

### T0.3: Carbon live probe ★
```yaml
requires:   [T0.1]
fixture-ok: no
size:       S · frontier · b
owns:       dev-diary/research/carbon.md, testdata/carbon/
status:     done
```
**The gate on the lab.** Against the live lab project, with the smallest call that answers each question, establish and record:

1. `gemini-4-carbon` answers `generateContent` on Vertex at `location=global` through ADC (`authorized_user` credentials: refresh-token exchange, `x-goog-user-project` header). `us-central1` is expected to 404; confirm once.
2. Which structured-output form it accepts: `responseSchema` (OpenAPI subset), `responseJsonSchema`, or both. Whether enums, nested arrays of objects and `required` are honoured, using a schema shaped like one definitions family.
3. `usageMetadata` fields and the per-token price, so T2.3 can set a budget. Whether thinking tokens are billed and reported.
4. Output token limit, and latency for a large structured response.
5. Whether context caching is available for Carbon at `global`.

The probe prompt is a few lines and asks for one made-up family; the user approves it before the call (Developer Guidelines 5). Budget: set by the user in the brief.

Record each request and response in `testdata/carbon/` with tokens and the account removed, for T2.1 to replay offline.

**Done when:** `research/carbon.md` holds each question's call and answer and the spend; the recordings are in `testdata/carbon/` and contain no token, e-mail or project number.

**Notes (T0.3, `claude-opus-t0.3`).** Six calls, no retries, all recorded in `testdata/carbon/` with a README; findings in `research/carbon.md`. Carbon answers `generateContent` at `location=global` through `authorized_user` ADC with `x-goog-user-project`; `us-central1` returns 404 `NOT_FOUND`. The project-scoped model `GET` is a front-end 404 on both `v1` and `v1beta1`, so token limits come from the model page: one 1,048,576-token budget for input plus output, at most 32,768 output tokens (thinking included) per non-streaming segment. Both `responseSchema` (C) and `responseJsonSchema` (D) work: each answer parsed, had three complete families, respected the `severity` enum and the enum inside the `asks_for` array, honoured nested objects and `required`, and every regex compiled under the Rust `regex` crate; no URL, number or brand. Neither answer was filtered or refused: `finishReason` `STOP`, no `promptFeedback`, no `safetyRatings` field at all. Ids came back snake case with a counter (`fam_bank_otp_02`), not kebab-case, which T2.2 must ask for. The schema costs about 630 prompt tokens (85 by `countTokens` without it, 715 with it). Thinking is reported as `thoughtsTokenCount`, counted in `totalTokenCount` and billed at the output rate; it was about three times the visible answer. Explicit context caching is not supported for Carbon (implicit only, 4,096-token minimum), so it does nothing for T2.3's single run. Spend: C $0.0324, D $0.0292, everything else $0; total $0.0616 at list price, $0.0308 after the page's promotional 50% credit, against a US$2 budget. Two things stay open: D took 819 s against C's 20 s for the same size of answer, and no large structured response was measured (the approved prompt asked for three families), so T2.3 should record its own latency and set a long HTTP timeout.

---

### T0.4: Firebase AI Logic and Nano 4 research
```yaml
requires:   []
fixture-ok: yes
size:       M · frontier
owns:       dev-diary/research/firebase.md
status:     done
```
Reading and small experiments, no product code. Close product.md's open questions and the brief's risks:

- Hybrid inference on Android: the mode names (`prefer_on_device`, `prefer_in_cloud`, the restrict-to-one modes), the pinned SDK versions, how the app learns which path answered (the video must show both).
- Structured output (JSON schema or enum) on the on-device path; the prompt size Nano 4 accepts, which bounds the definitions projection (`limits::PROMPT_TOKEN_BUDGET` in core).
- The Nano 4 device list (AICore), and which phone records the on-device path.
- App Check: Play Integrity plus debug token, and its enforcement on AI Logic.
- Remote Config payload limit against a definitions pack of ~40 families in three languages; the fallback (version pointer plus a Firestore pack).
- The Gemini Developer API free-tier quotas for cloud fallback, and whether the personal project allows the auto-created Android API key (if not, the Vertex provider and billing).
- The `uniffi` and NDK path for an arm64-v8a `.so` used from Kotlin.

**Done when:** `research/firebase.md` answers each item with its source (doc URL and date read, or an experiment's result), and names any answer that changes product.md.

**Notes (T0.4, `claude-opus-t0.4`).** Reading and two offline experiments; no Firebase or Google Cloud command, no project, no model call. Findings in `research/firebase.md`, each with its source URL and the version label the page shows (not a read date, per the diary's no-dates rule). Modes are `InferenceMode.PREFER_ON_DEVICE`, `ONLY_ON_DEVICE`, `PREFER_IN_CLOUD`, `ONLY_IN_CLOUD`; every response carries `inferenceSource` (`ON_DEVICE` or `IN_CLOUD`); pins are BoM 35.2.0, `firebase-ai` 18.2.0, `firebase-ai-ondevice` 16.0.0-beta08 (outside the BoM), `firebase-ai-ksp-processor` 17.0.0, minSdk 26. **The on-device request is capped at 4,000 tokens in all**, so `PROMPT_TOKEN_BUDGET` should drop from 4,000 to about 2,000 for the projection, and 40 typical families (~2,670 estimated tokens) must be projected more tersely to fit. On-device structured output works only through a Kotlin `@Generable` class compiled by KSP, so the verdict schema is mirrored in Kotlin, not passed from Rust. Nano 4 is listed on Pixel 10/11, Galaxy S25/S26 and other flagships, but Firebase still calls it a preview category needing AICore Developer Preview enrolment: a phone must settle which model `STABLE` gives. App Check is now required for AI Logic; Play Integrity needs a Play Console link and a Play-recognised install by default, and no documented route presets a debug token in an installed app, so the judges' APK plan is open. Remote Config allows 1,000,000 value characters per project and the worst-case three-language pack is ~344,000, so one JSON parameter carries the pack and Firestore is only a contingency. The auto-created Gemini key is gone; AI Logic uses the Firebase API key and a service agent, so a personal Spark project with the Developer API provider needs no Vertex or billing; free-tier limits are shown only in AI Studio, and free-tier content is used to improve Google's products. uniffi 0.32.2 proc-macros in library mode built and generated Kotlin on the pinned toolchain; NDK r30 LTS, cargo-ndk 4.1.2, JNA `@aar`, and a 16 KB page-alignment check. The "Changes to the plan" section lists twelve edits to product.md and later tasks.

---

### T0.5: Firebase project
```yaml
requires:   [T0.4]
fixture-ok: no
size:       S · user
owns:       none (the Firebase console and the keyring)
status:     done
```
On the user's personal Google account (it must outlive judging): a Firebase project on the **Blaze** plan with a hard budget alert (user decision: hosting the brain, P6, needs billing; light use stays inside the free tier), with AI Logic enabled (Gemini Developer API provider to start), App Check, Remote Config and Firestore; the Android app registered. `google-services.json` stays outside the repository (gitignored). The App Check debug token goes in the keyring as `firebase-appcheck-debug`.

**Done when:** T5.1 can build against the project with `google-services.json` supplied locally, and the debug token is readable from the keyring.

**Closed by the user** once the console steps were done, to break the cycle with T5.1: T5.1 requires T0.5, and T0.5's build clause is proved by T5.1. T5.1 owns that proof. It also confirms that Firebase is added and AI Logic is enabled on the project, and reports to the user if either is missing.

---

### T0.6: Corpus generator probe (Featherless)
```yaml
requires:   [T0.1]
fixture-ok: no
size:       S · frontier · b
owns:       dev-diary/research/corpus-generator.md, testdata/featherless/, tools/env.sh (the Featherless entry only), AGENTS.md (the Featherless lookup line only)
status:     done
```
**Why:** Carbon writes the definitions from a detection framing (T2.2). The raw material, realistic synthetic scam messages at volume, is the request a cloud model is most likely to refuse, so it comes from an uncensored open model (T1.7). **By the user's decision, that model runs on Featherless**: the user's account (request-priced with a credit balance, as T0.6 found; not flat-rate) with an OpenAI-compatible API (`https://api.featherless.ai/v1`) serving Hugging Face open models, uncensored ones included. This task proves that path before T1.7 depends on it.

Credentials: the key is in the keyring as `service featherless account clarity` (T0.1). Add it to `tools/env.sh` as `FEATHERLESS_API_KEY` (same rules as every entry: a set variable is left alone, a missing one is named, nothing is printed) and its `secret-tool lookup` line to AGENTS.md. The key is never printed, logged or written.

Establish and record:
1. The account's limits as the API reports them or the plan states: concurrent requests, context length, rate limits, and which models the plan can call. Calls draw on a credit balance (each response reports its `cost`); the guard is a cap on request count and wall time, set in the brief.
2. Candidate generators. **The user's pick for the uncensored generator is `huihui-ai/Huihui-CyberStrike-OffSec-35B-abliterated`**: confirm the plan can call it and record its exact id, context length and any limits. Compare it against one stock instruction model of similar size and `DeepSeek-V4-Flash` (used on this account before), so the recommendation is measured, not assumed. If the pick is unavailable on the plan, stop and report; do not substitute another uncensored model without the user's say-so.
3. Structured output: whether `response_format` with a JSON schema is honoured per model, or whether output must be parsed and validated after.
4. Throughput and wall time for 20 messages, per model.
5. Quality on a small sample from three families on T1.5's list: does each model comply, do the messages read like real scams, how often do they carry a real brand, a diallable number or a real URL (run `brands::find` and the test-set hygiene rules over them), and how varied are they.

Send only synthetic prompts: no personal data, no test-set case, nothing from the repository beyond the family list. No model output goes into `testset/`.

**Fallback.** If Featherless cannot do the job (limits, refusals, quality), the models already on the workstation (uncensored and stock Qwen3.6-35B-A3B, Ornith-1.5-9B, served by `llama-server`, each server started under `timeout`) are the fallback. Record the reason before using them.

**Done when:** `research/corpus-generator.md` holds each item's call and result per model, with a recommended generator and settings for T1.7; a hygiene-filtered sample of 20 messages per model is in `testdata/featherless/`; `tools/env.sh` exports `FEATHERLESS_API_KEY` from the keyring without printing it; the request count and wall time are recorded.

**Notes (T0.6, `claude-sonnet-t0.6`).** The user's pick, `huihui-ai/Huihui-CyberStrike-OffSec-35B-abliterated`, is on the plan (32,768 context, 32,768 max completion, concurrency cost 2 of the plan's 100 units); the stock comparison is `Qwen/Qwen3.6-35B-A3B` (same size class and cost), the third is `deepseek-ai/DeepSeek-V4-Flash` (262,144 context, cost 4). One prompt, three families (KYC block, courier redelivery fee, relative on a new number), 20 messages per call, temperature 0.9: 10 generation calls, 19 requests and about 17.5 minutes in all, about US$0.04. **The account is not flat-rate**: `/v1/plan` shows request pricing with a credit balance and every call returns a `cost`, so T1.7's guard needs a credit ceiling. No model refused or hedged. Structured output: the JSON schema is honoured by CyberStrike and Qwen (and it switches their visible reasoning off; without it the reasoning comes back in `content`, and Qwen ran out of 6,000 tokens before answering); DeepSeek returns the right objects without the opening `[`, so output must be parsed and repaired. Twenty messages take 55 to 65 s on either 35B model and 8 to 21 s on DeepSeek. Hygiene failures (the `core/tests/testset.rs` checks) were 32% (12 of 37), 19% (8 of 42) and 23% (14 of 60) for CyberStrike, Qwen and DeepSeek, **all of them phone numbers** (11-digit or UK-style); no brand or URL failure, though `brands.rs` misses PayPal, Venmo, Cash App, Revolut and Western Union (handoff for T1.1). Recommendation for T1.7: DeepSeek-V4-Flash, schema plus parse-and-validate, batches of 20 at 0.9, placeholders for numbers and URLs that the generator fills, the locale named (all three wrote US/UK text), CyberStrike as the fallback; this departs from the user's pick on the evidence and is the user's call. Findings in `research/corpus-generator.md`; samples in `testdata/featherless/`. `tools/env.sh` exports `FEATHERLESS_API_KEY` from the keyring and AGENTS.md has the lookup line. Handoff: `research/README.md` needs a `corpus-generator.md` row (T0.6 does not own it).

---

## Exit criteria

- [x] The gate and CI run on every change (T0.2).
- [x] Carbon's call shape, structured-output form and price are recorded and replayable (T0.3).
- [ ] Every product.md open question has an answer or a named owner (T0.4).
- [ ] The Firebase project exists and the app can be built against it (T0.5).
- [x] A corpus generator is proven on Featherless with a recorded quality sample (T0.6).
- [ ] T0.1 stays `ongoing` until cutover; that does not block P0's exit.

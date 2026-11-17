# P6: Brain service and learning loop

**The cloud is the brain** (user decision). A hosted service turns what phones report into new definitions and pushes them to every phone; the phone applies what it receives. Unknown message → "I don't recognise this; treating it as suspicious" → consented, redacted submission → the brain triages it, distils new families, gates them and auto-publishes vN+1 → Remote Config → every phone. *When one person meets a new scam, everyone is protected by dinner.*

It is not set-and-forget: the brain auto-publishes a version that passes the gate, keeps the previous one, and is watched, so a misbehaving version is rolled back with one command. It is built and proven on the lab account (Carbon), then redeployed to the user's personal account at the cutover (T0.1), where it keeps using Carbon (the user's decision; not Argon) at minimal cost through judging.

Read first: [`../product.md`](../product.md) (Architecture, Learning loop, Carbon: cost discipline, Accounts); `research/carbon.md`; `research/firebase.md` (Remote Config limits, AI Logic); T1.4's notes on what redaction removes; `lab/src/` (T2.1: the library the brain reuses).

---

### T6.1: Consented submission
```yaml
requires:   [T1.4, T5.4]
fixture-ok: yes
size:       M · mid
owns:       android/app/src/main/java/**/submit/, firestore.rules, android/app/build.gradle.kts (the Firestore dependency line only), android/gradle/libs.versions.toml (the firebase-firestore catalog entry), android/app/src/main/java/app/clarity/android/verdict/VerdictActivity.kt and VerdictPresentation.kt (the submit-with-consent action only, not FamilyCatalog.kt), android/app/src/main/java/app/clarity/android/ClarityApp.kt (the Firestore init hook), android/app/src/main/res/values/strings.xml (the consent strings only), and the tests these need under android/app/src/test/
status:     done
```
From an ASK or unrecognised verdict: a consent screen that shows the redacted text exactly as it will be sent, then a Firestore write. Firestore rules allow create-only from App Check-verified clients. The document shape is the brain's input contract: write it down in `docs/brain.md` with T6.2's owner (handoff note).

**Done when:** what is sent equals what was shown; nothing is sent without consent; the rules reject an unverified client.

**From T5.2.** `IntakeResult.text` is normalised plain text, not redacted: apply the core's `redact` before anything leaves the phone.

**Landed (orchestrator `flash`).** `flash/t61` at `571d4f7` after two clean rebases onto the moving `main`, ff-only; 13 files, all inside the owns extended at claim time (recorded in the handoff log). New `submit/` package: `ConsentContent.from(record)` derives `displayedText` and the document map from one `ReportRecord.submission(1)` call, so the shown text is byte-for-byte the `text` written; `Submission.send` is the only write path and refuses anything but `Consent.Accepted`; `FirestoreSubmission` takes Firestore from the same App Check-initialised `FirebaseApp` and uses a transaction for create-only, translating the `ServerTimestamp` sentinel to `FieldValue.serverTimestamp()`. `firestore.rules` allows `create` only for `request.appcheck != null` with the exact nine-field contract, pins `created_at` to `request.time`, and denies `read`/`update`/`delete` and all other paths. The consent button is wired into `VerdictActivity`/`VerdictPresentation` for ASK and model-raised FAKE alongside forward/block-and-report; the dialog is hosted in-activity (no new exported Activity or manifest change), and all words are in `strings.xml`. `docs/brain.md`'s input contract was verified field by field with no drift and left untouched (T6.5 owns its deploy sections). Orchestrator validation: gate green in the worktree, after both rebases and on main; forced offline JVM rerun **19 suites, 142 tests, 0 skipped, 0 failures, 0 errors** (baseline 17/132 after T6.1b landed: +2 suites/+10 tests; review-p6c corrected the earlier "139" figure, which used the pre-T6.1b 129 baseline and omitted T6.1b's 3 already-landed tests). The rules' App Check gate is pinned by offline structural assertions (`FirestoreRulesTest`, 5 tests); **no Firestore emulator was run** — stated plainly, not claimed as a rules evaluation. The gate's first Gradle run hit the warm-cache message, retried online and fetched `firebase-firestore` from Google Maven; later runs passed from cache. No handoff findings. Ready for the review pass to close.

**Review (review-p6c).** All offline: no Firestore write or emulator, no model call, no phone, no console/project mutation, no secret. Re-verified every Done-when clause with fresh evidence.
- **(a) sent == shown.** `ConsentContent.from` builds `document` from a single `record.submission(CONSENT_SCREEN_VERSION)` call and takes `displayedText` from `document["text"]` of that same map; `showConsent` sets the preview TextView to `content.displayedText` verbatim, and `Submission.send` passes `content.document` unchanged to the sink. `SubmissionTest.theShownTextIsExactlyTheTextThatIsWritten` pins shown == `document["text"]` == the sink's map/text. `ReportRecord.submission` (unchanged) writes `"text" to text` (already-redacted) and refuses REAL.
- **(b) no consent, no write.** `Submission.send` returns false before touching the sink for any non-`Consent.Accepted`; `nothingIsWrittenUntilConsentIsAccepted` pins two NotGiven attempts writing nothing, then one Accepted writing once. The only production `Consent.Accepted` is in `VerdictActivity.submit`, called only from the accept button (`setPositiveButton(R.string.submit_accept)`); opening the dialog sends nothing.
- **(c) rules reject an unverified client.** `firestore.rules` gates `create` on `verifiedClient()` = `request.appcheck != null` plus `validId` and the exact nine-field `validSubmission()`; `get/list`, `update/delete` and all other paths are `if false`. `FirestoreRulesTest` (5 tests) pins these by offline structural assertions. **Honest limit:** this is a text-level check, not an emulator evaluation of the rules; no emulator or live App Check-verified write was run. The `request.appcheck` construct is the documented gate and is correct by inspection, so the offline clause is met; stronger runtime proof (an emulator or live verified create) belongs naturally with T6.5's deploy/cutover and is not needed to close this fixture-ok task.
- **Gate & counts.** `./tools/check.sh` exited 0 with the Android section running: rebuilt the arm64 core, bindgen-freshness clean, `:app:assembleDebug` + `:app:testDebugUnitTest` BUILD SUCCESSFUL, secret scan clean; no online Gradle fallback (warm cache). Forced offline `:app:testDebugUnitTest --rerun-tasks`: **19 suites, 142 tests, 0 skipped, 0 failures, 0 errors**. New suites by name all pass: `submit.SubmissionTest` 4, `submit.FirestoreRulesTest` 5, `verdict.FamilyCatalogTest` 6, `verdict.VerdictPresentationTest` 15.
- **Scope/safety.** 13 files, all inside the extended owns; no `FamilyCatalog.kt`, core/ffi/Cargo.lock, manifest, MainActivity, `docs/brain.md`, fixture or `testset/` change. No `#[allow]`, `#[ignore]`, `@Suppress`, `@Ignore`, skipped or weakened test (all T6.1 diffs are additions). No safety-invariant change; REAL is refused at `ReportRecord.submission`, in the brain's `accept()` and by the rules' `verdict in ['ASK','FAKE']`. Test messages use invented names, undiallable leading-0 numbers and `.example` URLs only; no hard-coded project id, account, region or credential path.

---

### T6.1a: The report record carries the pack's own version (review-p5b F3)
```yaml
requires:   [T5.4, T5.6]
fixture-ok: yes
size:       S · light
owns:       ffi/src/lib.rs, ffi/kotlin/, android/app/src/main/java/**/report/ReportRecord.kt, android/app/src/main/java/**/intake/IntakeEngine.kt, their unit tests
status:     done
```
`ReportRecord.definitions_version` is T5.6's Remote Config marker, or the bundled constant `1`, because `CompiledDefinitions` exposes no `version()`. The brain's input contract expects the pack's own version. Expose `version()` on the FFI object (regenerate the bindings), take the report's version from it, and pin the field with a test. T5.4 handoff #2; coordinate with T6.1, which reads the report.

**Done when:** the report's version is the loaded pack's version, a test pins it, and the gate passes.

**Landed (orchestrator `flash`).** `flash/t61a` at `434df4c` after a clean rebase onto the moved `main`, ff-only; diff only in the five owned paths. `CompiledDefinitions::version()` reads `self.inner.definitions().version` — core already exposes `Compiled::definitions()` and the public `Definitions.version: u32`, so no core change was needed. The Kotlin bindings were regenerated with uniffi (`cargo build --release -p clarity-ffi`, then `cargo run --release -p clarity-ffi --bin uniffi-bindgen … --out-dir ffi/kotlin`) and the gate's bindgen-freshness check confirms they are current. In `IntakeEngine.kt`, `check` and `withAssessment` now snapshot `Definitions.current` and pass it to `packVersion(defs) = defs?.version()?.toLong() ?: BUNDLED_DEFINITIONS_VERSION`; `activeVersion()` and its `DefinitionsProvider` import are gone. The bundled constant `1` remains only for the real no-pack-loaded case. `ReportRecord.kt` needed no change (it already copies `IntakeResult.definitionsVersion`). Orchestrator validation: `./tools/check.sh` green in the worktree before and after the rebase and on `main`; `cargo test --offline -p clarity-ffi --test surface` **17 passed** (new `compiled_definitions_reports_its_own_pack_version` asserts `version() == 1` on the fixture and `version() == 9` on an in-test JSON edit — the fixture has one `"version"` key, so the replacement is unambiguous); forced offline JVM rerun **17 suites, 129 tests, 0 skipped, 0 failures, 0 errors** (new `IntakeDefinitionsVersionTest`, 3 tests). No weakened test, no secret, no frozen-contract change; ready for the review pass to close.

**Handoff findings from the implementer, both owned by the new T6.1b:** (1) `android/app/src/main/java/app/clarity/android/verdict/FamilyCatalog.kt:78` still uses `Definitions.activeVersion` as its cache key and re-fetch trigger. That is a display/caching consumer, not the report's version, and outside this task's owns; if the marker and the pack's own version diverge the catalog can be stale. (2) `ffi/smoke/Smoke.java` asserts the 18 pre-existing API checksums but not the new `version()` checksum (40493); adding the method does not change any existing checksum, so the smoke assertions stay valid, and the smoke test is not part of the gate. The generated Kotlin does assert 40493.

**Review (review-p6b).** All offline: no Carbon or model call, no phone or emulator, no console or project mutation, no secret. Every T6.1a Done-when clause re-verified with fresh evidence; no close-blocking finding, so no code fix was needed.
- **Version flow traced at both entry points.** `judge` goes through `withAssessment(text) { defs, assessment -> … packVersion(defs) }`, and `withAssessment` snapshots `val defs = Definitions.current` and passes that same `defs` to `assess` and to the block. `judgeWithModel` delegates to `check`, which snapshots `val defs = Definitions.current`, computes `packVersion(defs)` and hands `defs` to both `assess` and `FfiMessageCore`. `packVersion(defs) = defs?.version()?.toLong() ?: BUNDLED_DEFINITIONS_VERSION`, so the bundled constant `1` is used only when `defs` is null (no pack loaded); a loaded pack's own `version()` wins. `Definitions.activeVersion`, `activeVersion()` and the `DefinitionsProvider` import are gone from `IntakeEngine.kt` (grep clean). `ReportRecord.kt` is unchanged and still copies `IntakeResult.definitionsVersion` into `create`, `toJson()` (`definitions_version`) and `submission()`.
- **FFI and bindings.** `CompiledDefinitions::version()` reads `self.inner.definitions().version`; core already exposes public `Compiled::definitions()` (`core/src/definitions.rs:1031`) and `pub version: u32` (line 79), so no core change was needed and the T6.1a commit touches no `core/`, invariant, fixture or `testset/` path. The committed `ffi/kotlin/app/clarity/ffi/clarity_ffi.kt` carries checksum `40493` and the `compileddefinitions_version` interface/method; the gate's bindgen-freshness check (`build-android-lib.sh` regenerating into a temp dir and `diff -ru`) passed with no diff. `cargo test --offline -p clarity-ffi --test surface`: **17 passed**; `compiled_definitions_reports_its_own_pack_version` pins `version() == 1` on the fixture and `version() == 9` after editing `"version": 1` to `9`, and the fixture has exactly one `"version"` key (line 3), so the replacement is unambiguous. Its two handoff assertions are additions; no existing assertion was weakened.
- **Gate and JVM evidence.** `./tools/check.sh` from this worktree exited 0 with the Android section running: rebuild of the arm64 core library, bindgen-freshness check, `:app:assembleDebug` and `:app:testDebugUnitTest` (`BUILD SUCCESSFUL`), and a clean secret scan. Forced offline rerun `cd android && ./gradlew --offline :app:testDebugUnitTest --rerun-tasks`: **17 suites, 129 tests, 0 skipped, 0 failures, 0 errors** (from the `test-results/testDebugUnitTest` XML). Targeted: `IntakeDefinitionsVersionTest` **3 tests** (the new JVM pin), `LiveDefinitionsTest` **1 test** (`judgeWithModelPassesTheLiveDefinitionsToTheModelCore`), all passing.
- **Handoff findings stay owned, outside this task.** `Families.current` still keys on `Definitions.activeVersion` in `verdict/FamilyCatalog.kt` (outside T6.1a's owns: `intake/`, `report/` and their tests) and `ffi/smoke/Smoke.java` declares and asserts the 18 pre-existing checksums but not `compileddefinitions_version`/40493 (outside T6.1a's owns: `ffi/src/lib.rs`, `ffi/kotlin/`, `ffi/tests/`). Both are spelled out under **T6.1b** (`owns: verdict/FamilyCatalog.kt, ffi/smoke/Smoke.java`, `requires: [T6.1a]`, `not-started`), so the close is not blocked.
- **Rules.** Diff limited to the five owned paths (`IntakeEngine.kt`, `IntakeDefinitionsVersionTest.kt`, `ffi/src/lib.rs`, `ffi/tests/surface.rs`, `ffi/kotlin/`). No `#[allow]`, `#[ignore]`, `@Suppress` or `@Ignore`; no safety-invariant edit, no frozen P1 contract change (an added FFI accessor is not one); invented names, undiallable numbers and `.example` URLs only, no project id or account hard-coded.

---

### T6.1b: Align the remaining pack-version and FFI checksum consumers (T6.1a handoff)
```yaml
requires:   [T6.1a]
fixture-ok: yes
size:       XS · light
owns:       android/app/src/main/java/**/verdict/FamilyCatalog.kt, ffi/smoke/Smoke.java
status:     done
```
Two low consumers left behind by T6.1a. (1) `FamilyCatalog.kt` keys its cache and decides when to re-fetch from `Definitions.activeVersion` (the Remote Config marker); have it use the loaded pack's own version the way `IntakeEngine.kt` now does, so a marker/pack divergence cannot show a stale catalog. (2) `ffi/smoke/Smoke.java` transcribes the UniFFI checksums by hand; add the `compileddefinitions_version` checksum (40493) so the smoke harness covers the whole surface. Neither affects the report record.

**Done when:** the catalog's cache key comes from the loaded pack, the smoke harness asserts the new checksum, and the gate passes.

**Landed (orchestrator `flash`).** `flash/t61b` at `9f4f379` after rebasing onto the moved `main`, ff-only; diff only in `FamilyCatalog.kt`, its unit test and `ffi/smoke/Smoke.java`. `Families.current` now takes its cache key from `packVersion() = Definitions.current?.version()?.toLong() ?: BUNDLED_DEFINITIONS_VERSION` (the bundled constant imported from `intake`, not duplicated; `IntakeEngine.kt` untouched). Only the cache key changed: `fetched` still uses `Definitions.activeVersion` as the "does Remote Config still hold the adopted pack" guard — deliberately kept, since that is not a cache key. Three new source-level JVM tests pin the key, that the RC marker is not it, and the no-pack fallback (the runtime accessor is pinned by `ffi/tests/surface.rs`; the JVM cannot load the arm64 core). `Smoke.java` declares and asserts checksum 40493 in the generated-Kotlin style and its count message now says 19. Orchestrator validation: gate green in the worktree, after the rebase and on main; `FamilyCatalogTest` 6 tests; full JVM 17 suites / 132 tests / 0 skipped / 0 failures / 0 errors. No finding. The agent's only handoff was stale "18 checksums" wording in `ffi/README.md` (outside owns), fixed by the orchestrator in the landing. Ready for the review pass to close.

**Review (review-p6c).** All offline; no emulator, model call, phone, console/project mutation or secret. Re-verified all three Done-when clauses.
- **Cache key from the loaded pack.** `Families.current` takes `packVersion() = Definitions.current?.version()?.toLong() ?: BUNDLED_DEFINITIONS_VERSION` for both the cache-hit compare and the cache write; `BUNDLED_DEFINITIONS_VERSION` is imported from `intake`, not duplicated. `Definitions.activeVersion` remains only in `fetched()` as the "does Remote Config still hold the adopted pack" re-fetch guard, never as a key (`theRemoteConfigMarkerIsNotTheCacheKey` pins this). `IntakeEngine.kt` is untouched by this wave. Three source-level JVM tests pin the key, the marker not being it, and the no-pack fallback (the runtime accessor is pinned in `ffi/tests/surface.rs`, 17 passed in the gate).
- **Smoke checksum 40493.** `ffi/smoke/Smoke.java` declares `uniffi_clarity_ffi_checksum_method_compileddefinitions_version()` and asserts `40493`, matching the committed generated Kotlin (`ffi/kotlin/.../clarity_ffi.kt:950`) and the gate's bindgen-freshness check; its message now says 19 checksums. The smoke harness is not part of `check.sh` and was not executed (it needs the arm64 JNI library); the assertion is verified statically and matches the generated binding, same limit the landing recorded.
- **Gate.** `./tools/check.sh` exited 0 with the Android section running (same run as T6.1 above); forced offline JVM rerun 19 suites / 142 tests / 0 skipped / 0 failures / 0 errors, with `verdict.FamilyCatalogTest` 6 tests passing. `ffi/README.md` now says 19 checksums (orchestrator's landing fix).
- **Scope/safety.** 3 files only (FamilyCatalog.kt, its test, Smoke.java), all inside owns. The 7 deleted lines in FamilyCatalog.kt are the old cache-key wiring, replaced not weakened; no suppression markers, no frozen-contract or invariant change, no hard-coded config.

---

### T6.2: Brain service ★
```yaml
requires:   [T2.1, T2.3, T1.6]
fixture-ok: yes
size:       L · frontier
owns:       brain/, Cargo.toml (the workspace member line only), docs/brain.md
status:     done
```
A Rust service (a new workspace member) that reuses `clarity-lab`'s library and `clarity-core`'s gate; no logic is copied. It runs on Cloud Run (or Cloud Functions if T0.4's notes show that is simpler), scales to zero, and is woken by a schedule or by new submissions.
- **Configuration, never constants:** GCP project, model ids (distiller and triage), location, Remote Config target and budget limits come from the environment. Credentials are the runtime's service identity (ADC); no key in code, image or repository.
- **One run:** read new submissions → triage (T6.3) → distil new clusters with the configured model against the current definitions → wrap and gate with `clarity-core` (zero REAL-set false FAKEs, recall no worse than the published version) → publish (T6.4). A run that fails the gate publishes nothing and records why.
- **Spend guard:** each run has a cost ceiling from configuration, checked before a model call as T2.1 does; a run stops at it.
- **Record:** every run's inputs, model, usage, cost, gate report and outcome are kept (Firestore or Cloud Storage), and each published version is retrievable for committing to `definitions/` (the repository stays the record).
- `docs/brain.md`: inputs, outputs, configuration, how to run, how to read a run record.

Offline tests with fakes for every outside call, like T2.1's.

**Done when:** a full run against recorded submissions and a recorded model response produces a gated version and a run record (offline test); a failing gate publishes nothing (test); no project id, model id or credential is hard-coded (test); the gate passes.

**Notes (T6.2, in review).** The reference is `docs/brain.md`.
- **Design.** `clarity-brain run` is one run, then exit (a Cloud Run job or a scheduler's call); `--dry-run` runs on local fixtures and a recorded answer with no network and no credential. `run::run_once` reads `SubmissionStore.pending()` (oldest first, up to the per-run cap), checks each document against the input contract and runs `clarity_core::redact` on it again, triages (`Triage`), distils (`Distiller`, one call), wraps the families as clarity-core's `Definitions` and gates them with `clarity_core::gate::gate` against the published version (`Publisher.current()`), publishes only on a pass (`Publisher.publish()`), and always records (`RunRecorder.record()`) before marking submissions consumed. Outcomes: `published`, `gate_failed`, `nothing_new`, `over_budget`, `failed` (with its stage). A `SpendGuard` holds the run's ceiling; every model call is checked first with the lab's worst case and `cost::guard`, and charged its actual list cost after (its worst case if it was sent and reported no usage). Submissions are consumed once a call was sent or the batch was settled, so no batch is paid for twice; a run the guard stopped leaves them pending.
- **Traits and local implementations.** `SubmissionStore` (`DirSubmissionStore`, `ReadOnlyStore`), `Triage` (`PassThroughTriage`: one cluster), `Distiller` (`LabDistiller`), `Publisher` (`DirPublisher`), `RunRecorder` (`DirRecorder`, the lab's file names plus `gate.json`, `run.json` and the published `vN.json`). Service identity: `identity::adc` picks the lab's `AdcTokens` when `GOOGLE_APPLICATION_CREDENTIALS` is set, else the metadata server's token (`MetadataTokens`, a GET behind its own trait).
- **Configuration** (all required, no defaults, every problem named at once, no value echoed): `CLARITY_GCP_PROJECT`, `CLARITY_BRAIN_LOCATION`, `CLARITY_BRAIN_DISTILLER_MODEL`, `CLARITY_BRAIN_TRIAGE_MODEL`, `CLARITY_BRAIN_RC_PACK_PARAMETER`, `CLARITY_BRAIN_RC_VERSION_PARAMETER`, `CLARITY_BRAIN_MAX_USD_PER_RUN`, `CLARITY_BRAIN_MAX_OUTPUT_TOKENS`, `CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN`, `CLARITY_BRAIN_PROMPTS`, `CLARITY_BRAIN_SUBMISSIONS_PROMPT`, `CLARITY_BRAIN_TESTSET`, `CLARITY_BRAIN_ALLOWLIST`; for a live `run` on directory backends, also `CLARITY_BRAIN_SUBMISSIONS_DIR`, `CLARITY_BRAIN_PUBLISH_DIR`, `CLARITY_BRAIN_RECORD_DIR`.
- **Reused, not copied.** From the lab: `request::{load_prompt_files, PromptFiles, render_body, extract_output, parse_families, sha256_hex, MODEL, LOCATION, DEFAULT_MAX_OUTPUT_TOKENS}`, `cost::{estimate, guard, Estimate, Usage}`, `distill::{send, SendOptions, civil_date}` (streaming, token handling, scrubbing and run files), `http::{Http, ReqwestHttp}`, `auth::{TokenSource, AdcTokens, Credentials}`, `secret::{Secret, scrub}`. From the core: `redact`, `definitions::{Definitions, Family, SCHEMA}`, `gate::gate`, `testset::{load_cases, load_allowlist, Channel}`, `Verdict`, `Lang`. The brain's own text is the submissions section of the user turn, `brain/prompts/submissions.md`: it becomes part of the Carbon prompt, so it needs the user's approval before any live run (rule 5).
- **Lab API handoffs** (lab/src is outside these owns; `docs/brain.md`, Handoffs): (1) model and location as parameters of the endpoint and `SendOptions`; until then the brain refuses any distiller model or location other than `request::MODEL` at `request::LOCATION`, which blocks Argon at the cutover; (2) a price table per model for `cost` (T6.3's triage calls need it); (3) a public call that returns its files in memory instead of `send`'s directory, with a guard message that does not name `--max-usd`; (4) a shared public `wrap` and `gate_defs`, so the lab's JSON wrapper and the brain's serde wrapper become one; (5) `Http::get`, so the metadata token needs no trait of its own.
- **For the other tasks.** T6.1 writes the document in `docs/brain.md`, Input contract (only those fields; rules pin `created_at` to `request.time`). T6.3 replaces `PassThroughTriage` in `triage.rs`, checks and charges the `SpendGuard` per call and returns its calls as `CallRecord`s. T6.4 adds the Remote Config `Publisher` (two parameters from configuration) and `rollback` in `publish.rs`. T6.5 deploys `run` as a job with every variable set and a least-privilege service identity, wires the schedule or Firestore trigger, and sets the budget alert. A Firestore `SubmissionStore` and a Cloud Storage `RunRecorder` live in `brain/src/` and have no owner yet (outside T6.5's owns).
- **Recorded answers.** T2.3's real v1 answers under `lab/runs/v1/` no longer pass today's gate (T1.1b's marks catch the four families T2.3b removed, and the first answer named two marks); the gate-failure tests use them as they are. The passing run uses `brain/tests/fixtures/answer-v2.sse`, built from v1's families plus one family for the fixtures' water-board scam, with a test that it equals exactly that.

**Review (review-p6).** All offline: no model call, no network, no credential read. Every Done-when clause re-verified with the reviewer's own runs. (1) A full run on recorded submissions and a recorded answer publishes a gated v2 and a complete record: `a_full_run_on_a_recorded_answer_publishes_a_gated_version_and_records_it`, and the documented `--dry-run` command exits 0 with v2 and the record under `--out`. The lab's own gate (`--bin clarity-lab gate`, with T2.1e's id checks) also passes that v2. (2) A failing gate publishes nothing: four gate-failure tests (third-party marks, lost recall, a REAL message called FAKE, an answer that is not families), each asserting no `v2.json` in the publish directory or the record. (3) Nothing is hard-coded: `constants.rs` greps every file under `brain/` for model ids, `projects/<literal>` and credential paths, and its patterns are self-tested. The model is still fixed through `clarity_lab::request::MODEL` (T2.1f, known). (4) The gate exits 0.
- **Tests added** (`brain/tests/`): an error-status call is `failed`, consumed and charged its worst case, with `error.json` kept; an answer cut off before `STOP` is `failed`, charged its actual usage and consumed; an over-budget batch stays pending, is sent by the next run, and a third run sends nothing (no batch paid for twice); the per-run cap takes the oldest and leaves the deferred one pending; the published fixture version passes the lab's gate; `prompts.rs` checks the four fixed prompt files against ORCHESTRATOR.md's approved hashes (the table is read, not copied); `config.rs` checks that docs/brain.md's tables and dry-run example name exactly the loader's variables.
- **Findings**, each confirmed by an offline probe run (not committed):
  - medium, T2.1f: `sent` is inferred from `request.json`, which the lab writes before the token fetch. A failed token fetch (zero HTTP calls) is recorded as sent, charged the $1.59 worst case, and consumes the whole accepted batch, so a metadata-server hiccup silently loses consented submissions. The in-memory call (item 3) should report whether the request left.
  - medium, T2.1f: a 200 answer without `usageMetadata` is charged $0 (`Usage::from_metadata` on null). The code comment and docs promised the worst case. This matters once T6.3's triage calls share the ceiling.
  - medium, T6.4 (needs `brain/src/run.rs` in its owns): a failed publish consumes the batch, and the record keeps `gate.json` but not the gated candidate, so a passing version is lost and never retried.
  - medium, T6.5 (known, now with a test on the repository copies): the brain does not check the four prompt hashes before a call. `CLARITY_BRAIN_PROMPTS` and `CLARITY_BRAIN_SUBMISSIONS_PROMPT` can point anywhere.
  - low, T6.3: a triage error or over-budget is `failed("triage")`, never `over_budget`, and a failing triage's calls are dropped from the record, though the guard was charged. `Dropped.reason` is a free `String`, though the docs say it is fixed.
  - low, T6.2a (with `run.rs`): `run.json`'s `consumed` lists raw ids, so an invalid id that `rejected` shows as `<invalid id>` appears verbatim there. A Firestore document id is caller-chosen.
  - low, T6.2a: a record write that fails after a publish leaves the submissions pending, so the next run pays again and publishes v(N+1) from the same batch. The Cloud Storage recorder needs a retry or an idempotent run id. Run ids are per second, and `DirRecorder` refuses a second run in the same second.
  - low, T6.4: `Outcome::Published.target` holds the publish directory's absolute path, which would enter a committed record from a desktop run.
  - low, T6.2a: `record.rs`'s doc comment says "T6.5 adds a Cloud Storage recorder"; the owner is T6.2a.
  - low, T6.3: a deterministic render failure (a cluster naming an unknown submission) is `failed("distil call")` with the batch pending, so it repeats every run.
- **docs/brain.md drift fixed:** the lab gate command needs `--bin clarity-lab` and is stricter than the brain's (id checks). The prompt approval is now once, by hash, with the check owed by T6.5. The no-usage, token-fetch and publish-failure rules are now stated as the code behaves. Exit code 2 now covers a failed consume mark. A dry run needs an empty `--out`. T6.2a now owns the cloud backends. T2.1f now owns the handoffs.
- **Can close:** yes, as far as T6.2's own Done-when goes. Every clause holds with evidence, and every finding has an owner. The live path stays blocked on T2.1f (id checks, model parameter, `sent` and usage) and on T6.5 (hash check), as T6.5's `requires` already says.

---

### T6.2a: Firestore submissions and Cloud Storage run records
```yaml
requires:   [T6.2, T6.1]
fixture-ok: yes
size:       S · mid
owns:       brain/src/submission.rs, brain/src/record.rs, brain/src/run.rs (the consumed list and record-failure handling only), brain/tests/
status:     not-started
```
T6.2 left the cloud backends unowned. Add a Firestore `SubmissionStore` (reads T6.1's documents, marks them consumed as `DirSubmissionStore` does) and a Cloud Storage `RunRecorder` (same files as `DirRecorder`), both behind the existing traits, with configuration from the environment and the runtime's service identity.

**Done when:** offline tests against faked Firestore and Cloud Storage APIs show the same run behaviour as the directory backends; no project id or bucket is hard-coded; the gate passes.

**From review-p6.** (1) `run.json`'s `consumed` lists raw submission ids, so an invalid id that `rejected` shows as `<invalid id>` appears verbatim; a Firestore document id is caller-chosen, so list only validated ids. (2) A record write that fails after a publish leaves the batch pending, so the next run pays again and publishes v(N+1) from the same batch: the Cloud Storage recorder needs a retry, or the run must mark the batch consumed once a version is published. (3) Run ids are per second and `DirRecorder` refuses a second run in the same second. (4) `record.rs`'s doc comment names T6.5 as the Cloud Storage recorder's owner; it is this task. `run.rs` is shared with T6.3 and T6.4, so these three run one at a time.

---

### T6.3: Triage and clustering
```yaml
requires:   [T6.2, T6.1]
fixture-ok: yes
size:       M · mid
owns:       brain/src/triage.rs, brain/src/run.rs (triage outcomes and the render-failure rule only), brain/tests/triage.rs
status:     not-started
```
Drop submissions the current definitions already catch; cluster the rest with the configured triage model; pass only genuinely new clusters to the distiller, in one batch per run.

**Done when:** a recorded batch with known duplicates and two new scams yields exactly the two new clusters (offline test).

**From review-p6.** A triage error or over-budget becomes `failed("triage")`, never `over_budget`; a failing triage's calls are dropped from the record though the guard was charged for them; `Dropped.reason` is a free `String` where docs/brain.md promises a fixed set. A deterministic render failure (a cluster naming an unknown submission) is `failed("distil call")` with the batch pending, so it repeats every run: treat it as a settled failure.

---

### T6.4: Auto-publish and rollback
```yaml
requires:   [T6.2, T5.6]
fixture-ok: yes
size:       M · mid
owns:       brain/src/publish.rs, brain/src/run.rs (the publish-failure path only), brain/src/main.rs, brain/src/config.rs (the publisher selection and the rollback configuration only), brain/tests/publish.rs, brain/tests/run.rs (publish assertions only), docs/brain.md (the publish, rollback and configuration sections), lab/src/http.rs (a PUT and a header-returning GET only)
status:     done
```
**User decision: auto-publish, with rollback.** A version that passes the gate is published to Remote Config (and the Firestore pack if T5.6 uses one) with its version number; the previous published version is kept. A `rollback` command republishes the previous version in one step and records who rolled back and why. The phone side (T5.6) already rejects a pack that fails core validation, so a broken publish cannot reach users.

**Done when:** publish and rollback each have an offline test against a faked Remote Config API; rollback restores the previous version exactly; every publish and rollback leaves a record.

**From review-p6.** A publish that fails consumes the batch, and the record keeps `gate.json` but not the gated candidate, so a version that passed is lost and never retried: keep the candidate in the record and leave the batch retryable. `Outcome::Published.target` holds the publish directory's absolute path, which would enter a committed record from a desktop run: record a target name, not a path.

**Notes (T6.4, in review).** The reference is `docs/brain.md`, Publishing and rollback.
- **What landed.** `RemoteConfigPublisher` in `brain/src/publish.rs`: `current` reads the two configured parameters from the template, `publish` writes the pack and its version in one `PUT` guarded by the `ETag` the `GET` returned, moving the replaced pair to the configured names with `_previous` (`definitions_pack_previous`, `definitions_version_previous`), and `rollback` puts that pair back in one request, returning `from`, `to` and the restored bytes. `parameters`, `conditions` and `parameterGroups` are preserved; the read-only template fields are not written back. A missing or half-written pair (pack without version, version without pack, non-numeric version) is an error, never `None`; a missing `ETag`, a 409/412 etag conflict and any non-200 are errors, and every API error is scrubbed of the project id, the token and the ADC credential values before it can enter a record. The two calls go through `Http::get_with_headers` and `Http::put`, new default-refusing methods on the lab's trait, implemented by `ReqwestHttp`.
- **Wiring.** The live `run` uses `RemoteConfigPublisher` with `CLARITY_GCP_PROJECT` and the two parameter variables; `--dry-run` keeps `DirPublisher`. `CLARITY_BRAIN_PUBLISH_DIR` is gone from `LocalBackends`, the loader and the configuration table. `clarity-brain rollback --by <account-or-role> --why <text>` uses a `RollbackConfig` that reads exactly the project, the two parameters and `CLARITY_BRAIN_RECORD_DIR` (no model, prompt, test set or budget, so it works when the model configuration is broken); it refuses an empty or e-mail `--by` and an empty `--why`, writes `rollback-YYYYMMDDThhmmssZ/rollback.json` plus the restored `v<N>.json` only after the `PUT` succeeded, prints a JSON summary, and exits 2 saying plainly that the rollback was applied but not recorded when the record write fails.
- **Review-p6 findings closed.** A failed publish keeps the gated candidate as `vN.json` beside the passed `gate.json` and leaves the accepted submissions pending (rejected ids stay consumed), so a version that passed is never lost. The next run re-reads that batch and calls the distiller again at the model call's cost; the kept bytes are evidence and what a manual recovery would publish. `Outcome::Published.target` is a name: `remote-config` for the live publisher, `directory` for `DirPublisher`; no path can enter a committed record.
- **Tests.** 12 in `brain/tests/publish.rs` against a fake Remote Config API (a template, an ETag, an `If-Match` check and every request recorded, offline): publish writes the pack and version and keeps the previous pair, a first publish removes a stale pair, custom parameter names, rollback restores the previous pack byte for byte and swaps the pair, a version not above the current one is refused, a missing ETag is refused, an etag conflict writes nothing, rollback without a previous version sends no `PUT`, half-written templates are errors, an API error carries neither token nor project id, the target is a name not a path, and a rollback leaves `rollback.json` plus the restored `vN.json` through `DirRecorder`. `brain/tests/run.rs` gains the failed-publish-then-retry test (candidate and gate report kept, accepted batch pending, the retry publishes v2); its published-target assertion is now `directory`. Unit tests in `config.rs` and `main.rs` cover the four-variable rollback configuration and the `--by`/`--why` rules.
- **Gate.** `./tools/check.sh` exits 0, the Android section included (debug build and unit tests pass).
- **Surprising, not blocking.** (1) A `PUT` the API applied whose answer was lost cannot be told from one it did not: the run records the failure and stays retryable, and the next run publishes the next number over a version that may already be live. The phone rejects a pack that fails core validation (T5.6), and rollback stays available; an idempotency key or a version-list read would close it, and is not needed now. (2) The publisher drops top-level template fields other than the three writable ones deliberately, so a future read-only field is not echoed back blind. (3) The rollback command's write path shares the publisher's offline tests but has no process-level test: a CLI test would need a network seam in `main.rs`.

---

### T6.4a: The publisher asks for gzip, so the live API returns its ETag (T6.5 finding)
```yaml
requires:   [T6.4]
fixture-ok: yes
size:       XS · mid
owns:       brain/src/publish.rs, brain/tests/publish.rs, lab/Cargo.toml (the reqwest feature list only), lab/src/http.rs, Cargo.lock (the crates that feature adds only)
status:     in-review
```
T6.5's first execution on the deployed job (US$0, no model call) failed at the Remote Config read: "the Remote Config API answered without an ETag header; refusing to write". The live API returns the `ETag` only to a request that sends `Accept-Encoding: gzip`. Orchestrator probe, read-only, same template: no header, `identity`, `deflate` and `br` all answer 200 with no ETag; `gzip` (alone or with a q-value) answers 200 with the ETag and a gzip body; `HEAD` returns none. `RemoteConfigPublisher` sends only `Authorization` through the lab's `ReqwestHttp`, whose reqwest is built without `gzip`, so on the real API every read fails, and with it every live run and every rollback. T6.4's tests pass because the fake always returns an ETag.

Make the template read (and the write) ask for gzip and decode the answer; the smallest way is reqwest's `gzip` feature, which sends the header and decompresses transparently. Add a test whose fake returns no ETag unless the request asked for gzip, so this cannot regress. Refusing to write without an ETag stays as it is.

**Done when:** the publisher's read gets an ETag from a fake that behaves like the live API, and the test fails without the fix; `cargo test -p clarity-brain` and the gate pass; the `Cargo.lock` diff holds only the crates the feature adds; the rebuilt job's US$0 execution on the live project records `nothing_new` (evidence in T6.5's notes).

**Landed (orchestrator `flash`).** `flash/t64a` at `29a0998` (two commits, clean rebase onto the moved `main`), ff-only; diff only in the five owns. `lab/Cargo.toml` adds reqwest's `gzip` feature; `lab/src/http.rs` keeps the old client for `post`/plain `get` and adds a gzip client for `get_with_headers`/`put`, with three loopback tests pinning the wire header, the decoded body and that POST/plain GET send no `Accept-Encoding`; `brain/src/publish.rs` sends `Accept-Encoding: gzip` on the template read and the write; `brain/tests/publish.rs`'s fake now returns an ETag only to a request that asks for gzip, with a new test driving read/publish/rollback. The honest negative control the implementer ran: removing only the read's header made the new test fail with the deployed job's exact error ("answered without an ETag header; refusing to write"), then the restore passed. Orchestrator validation: `cargo test --offline -p clarity-brain --test publish` **13 passed**, `cargo test --offline -p clarity-lab --lib` **3 passed**, `cargo test --offline -p clarity-brain` 62 passed, `cargo test --offline -p clarity-lab` 141 passed; `Cargo.lock` adds exactly the ten gzip packages (`adler2`, `async-compression`, `compression-codecs`, `compression-core`, `crc32fast`, `flate2`, `miniz_oxide`, `simd-adler32`, `tokio-util`, `zlib-rs`) and removes none; gate green in the worktree, after the rebase and on `main`. **The live clause is not met and not claimed:** `brain/deploy/` is T6.5's unlanded work, so the rebuilt job's US$0 execution recording `nothing_new` is T6.5's step after this fix is in the image. T6.4a stays `in-review` until that run closes it. No model call, deploy, credentials or Remote Config access was used.

---

### T6.5: Deploy and cutover ★
```yaml
requires:   [T6.2, T6.4, T0.5, T2.1f]
fixture-ok: no
size:       M · frontier · b
owns:       brain/deploy/, brain/src/config.rs and brain/src/distiller.rs (the prompt-hash check only), docs/brain.md (the deploy and cutover sections)
status:     claimed:flash-t65@flash
```
Deploy the brain on the lab project first and prove one live run end to end with Carbon, inside a budget the user sets. Write the cutover runbook and, at the cutover (T0.1), redeploy to the user's personal project: Blaze plan with a hard budget alert (user decision), the service at zero instances between runs, credentials as the service identity.

**At the cutover, the distiller model stays Carbon (the user's decision; Argon is not used).** Before switching, confirm the personal account can call Carbon at `location=global`, record its price there, and stop for the user if it cannot. Re-run one live run on the personal project.

**Done when:** one live run has passed on the lab project and, after the cutover, on the personal project; the runbook redeploys from a clean checkout; the budget alert exists; the spend is in the handoff log.

**From review-p6.** The brain does not check the four fixed prompt files against ORCHESTRATOR.md's approved hashes before a Carbon call; `CLARITY_BRAIN_PROMPTS` and `CLARITY_BRAIN_SUBMISSIONS_PROMPT` can point anywhere. Add the check (refuse the call on any mismatch) with an offline test. `brain/tests/prompts.rs` already pins the repository copies.

---

### T6.6: Definitions vN+1 end to end ★
```yaml
requires:   [T6.1, T6.3, T6.4, T6.5]
fixture-ok: no
size:       M · frontier · b
owns:       definitions/, lab/runs/
status:     not-started
```
A new scam submitted from a phone reaches the brain, which writes vN+1, gates it and auto-publishes it; a phone that called that scam ASK now calls it FAKE after the update. The published version is committed to `definitions/` with its run record.

**Done when:** the phone-to-phone loop is shown working (it is the demo's learning-loop moment); vN+1 and its run record are committed; spend is in the handoff log.

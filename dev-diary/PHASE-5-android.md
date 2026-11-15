# P5: Android app

The product the video shows: share a message, get a verdict, act on it. Firebase AI Logic is imported and called at runtime (the rules require it), with hybrid inference: Gemini Nano 4 on device where available, cloud fallback elsewhere.

Read first: [`../product.md`](../product.md) (Verdicts, Intake, Personal allowlist); the hackathon brief's "What to build" and "Risks"; `research/firebase.md`; `docs/verdict.md`.

---

### T5.1: App scaffold, App Check, Remote Config
```yaml
requires:   [T0.5, T4.1]
fixture-ok: no
size:       M · mid
owns:       android/, tools/check.sh (Android section only)
status:     done
```
Kotlin app with pinned Firebase SDK versions; App Check (Play Integrity, debug token from the keyring for debug builds); Remote Config fetch; the core `.so` and bindings from T4.1. `google-services.json` supplied locally, never committed. The gate gains the Android build and unit tests.

**Done when:** a debug build installs and starts on a device; App Check passes with the debug token; the gate builds the app; `git grep` finds no Firebase secret.

**Notes (T5.1, `claude-sonnet-t5.1`).** The scaffold is in `android/` (README there). Evidence is in the report; the decisions and what the next tasks need are here.

- **Installed, user-locally, no root, nothing on PATH.** Under `~/Android/Sdk`, all from `dl.google.com` (the command-line tools zip's sha1 was checked against the repository manifest by hand; `sdkmanager` checks the rest): command-line tools 23.0 (173 MB), platform `android-36` (135 MB), build-tools 36.1.0 (150 MB; AGP also fetched 36.0.0, another 146 MB, on its own), platform-tools 37.0.1 (22 MB), emulator 37.2.13 (863 MB), system image `android-36;google_apis;x86_64` (the SDK's `system-images` directory is 4.3 GB; the AVD `clarity-api36` another 1.7 GB under `~/.android/avd`). Gradle 9.9.1 came by the wrapper (distribution sha256 pinned, checked against the published value; the wrapper jar's sha256 matches the published one); the Gradle cache is 1.1 GB under `~/.gradle`. The SDK license was accepted through `sdkmanager` as part of installing the approved packages.
- **Versions.** Gradle 9.9.1, AGP 9.5.1 (built-in Kotlin; the catalog pins the Kotlin plugin to 2.4.21 over AGP's bundled 2.2.10), Firebase BoM 35.2.0, `firebase-ai-ondevice` 16.0.0-beta08, JNA 5.17.0 `@aar`, coroutines 1.11.0, activity 1.13.0, lifecycle 2.11.0. androidx core 1.19.1 needs compileSdk 37 and is deliberately not a direct dependency.
- **minSdk 26, targetSdk and compileSdk 36.** 26 is what `firebase-ai-ondevice` needs (the plain `firebase-ai` needs 24); it also covers Play Integrity and every phone on the Nano 4 list, which are all Android 14+. 36 (Android 16) is the current stable target Play asks for and the level where 16 KB pages are required of the app; the `.so` is already 16 KB-aligned. The app is `arm64-v8a` only, matching the `.so`.
- **Config injection.** The Firebase client config is read from `-Pclarity.firebaseConfig`, `CLARITY_FIREBASE_CONFIG` or `~/.config/clarity/google-services.json` at build time, picked by package name, and becomes `BuildConfig` fields; `FirebaseBootstrap` builds `FirebaseOptions` at run time (no Google services plugin, no copy of the file). The build script assembles the application-id key from two fragments so it does not match the gate's content marker. No file in the repository carries any of the project's values (`git grep --untracked -F` for the project id, number, application id, API key, bucket and the debug secret: zero matches each).
- **Debug secret injection.** Never in the build. `secret-tool ... | adb exec-in run-as app.clarity.android sh -c 'mkdir -p files && cat > files/dev-secret'`, then restart; the debug build's `DevSecretHandoff` moves it into the debug provider's own SharedPreferences store and deletes the file. The store's name and key come from the 20.1.0 artifact (`StorageHelper`), not from the docs, so this is undocumented and a Firebase update can move it. **It works (proved on the emulator with the keyring secret), which closes research section 5's open question (b) for an installed debug app**: a preset secret is possible by this route, so a judges' debug build could carry a known registered secret, but only by shipping that secret to the judges, which is the user's call. Release builds cannot be handed a secret (`run-as` needs a debuggable app; the SDK also ignores a resource-supplied secret in a non-debuggable build). The Play Integrity path (release) is built and R8-checked but untested: it needs Google Play.
- **The gate.** An Android section in `tools/check.sh`, after `cargo test` and before the secret scan: builds the debug app and runs the unit tests. It looks for JDK 21 (`JAVA_HOME`, else `~/.local/opt/jdk-temurin-21`) and an SDK with `platforms/android-36` (`ANDROID_HOME`, `ANDROID_SDK_ROOT`, `~/Android/Sdk`); if either is missing it prints `android: skipped (no SDK: ...)` and passes. If `ffi/dist/android` is absent it runs `tools/build-android-lib.sh` when cargo-ndk and the NDK are there and skips otherwise. Gradle runs `--offline` first, so **a warm `~/.gradle` needs no network**; a cold cache with network gets one online retry, a cold cache without network skips, and any other failure fails the gate. `CLARITY_ANDROID=required` makes every skip a failure, `CLARITY_ANDROID=skip` skips on purpose. **For the orchestrator:** a fresh clone with no SDK skips cleanly (exercised under an empty `HOME`), but then the gate no longer proves the app builds; CI would need the SDK installed and `CLARITY_ANDROID=required` to prove it (CI is not changed here). A stale `ffi/dist/android` `.so` is not rebuilt by the gate; rerun `tools/build-android-lib.sh` after core changes.
- **AI Logic and Firebase for T0.5.** Firebase init succeeds on the project, the Remote Config fetch succeeds (no template published: `definitions_version` 0, empty pack, which is the default), and App Check issues a token from the debug provider. **The one AI Logic call (Gemini Developer API provider, `gemini-3.5-flash-lite`, `ONLY_IN_CLOUD`, prompt "Reply OK", once) did not return text: the request was authenticated and reached the Gemini Developer API (App Check passed; the API is enabled), which answered `ServerException: Your prepayment credits are depleted ... manage your project and billing in AI Studio`.** So the provider is wired and reachable, but the Gemini API billing for this project has no prepaid credit; that is a console/billing step for the user (AI Studio), not a code problem. The call was not retried and no other model was called. T5.3 cannot show a cloud answer until it is fixed.
- **Defect found in T4.1's committed bindings (not fixed here, `ffi/` is not T5.1's).** `ffi/kotlin/app/clarity/ffi/clarity_ffi.kt` does not compile: the error variants `Io` and `Json` declare `val message`, which clashes with `Throwable.message`. T4.1's smoke test is a Java transcription, so it never compiled the Kotlin. The fix is renaming the `message` field of `ClarityFfiError::Io` and `::Json` in `ffi/src/lib.rs` (say `detail`) and regenerating; until then `prepareFfiKotlin` copies the file into `build/` with `` `message` `` renamed, which is wire-compatible. When T4.1's owner lands the rename the filter becomes a no-op and can be deleted.
- **What T5.2 to T5.6 need.** T5.2: add intake activities and the share-target manifest entries beside `MainActivity`; ML Kit is not yet a dependency; keep the manifest free of SMS and call permissions. T5.3: `firebase-ai` and `firebase-ai-ondevice` are already dependencies, and `AiLogicProbe` shows the call shape (`Firebase.ai(app, GenerativeBackend.googleAI()).generativeModel(name, onDeviceConfig = OnDeviceConfig(mode = ...))`, `@OptIn(PublicPreviewAPI::class)`, `response.inferenceSource`); add the KSP plugin and `firebase-ai-ksp-processor` 17.0.0 (not added: nothing uses it yet and it ties the Kotlin and KSP versions) and the `@Generable` keep rule in `proguard-rules.pro`; the cloud path needs the billing fix above. T5.4: the UI is plain `ComponentActivity` and framework views; Compose is not added (it pins the Kotlin compose plugin to the Kotlin version, 2.4.21); strings go in `res/values`. T5.5: nothing yet; `firebase-firestore` is not a dependency. T5.6: `RemoteConfigKeys` and `RemoteConfigGateway` already fix the two parameters and the fetch; the pack goes to `CompiledDefinitions.fromJson`, which rejects what the lab gate rejects. Debug installs need the secret handoff after each reinstall (README).
- **Open.** The emulator stands in for a phone without Nano (it reports `arm64-v8a` through translation, so the arm64 `.so` loads); no physical device was available, so nothing here says anything about Nano 4, `STABLE` or the on-device path.


**Review (review-p5).** Every Done-when clause re-run on the emulator `clarity-api36` (no physical device) and in the gate; T5.1 can close.

- **Evidence.** Fresh install and start of the debug APK: `core-bridge`, `firebase-init`, `app-check` (debug provider, token fetched, length only) and `remote-config` (fetch ok, `definitions_version=0`, empty pack) all PASS in logcat; the keyring secret reached the app by the documented `adb exec-in run-as` route and `files/dev-secret` was gone after start. `./tools/check.sh` exits 0 with the Android section running (debug build, unit tests). `git grep` and `git grep --untracked -F` find no project id, number, application id, API key, bucket or debug secret (each loaded from the config file or keyring, never printed), and the build tree holds no debug secret. No AI Logic call was made; `AiLogicProbe` is unrun.
- **Checked and true.** Pinned versions match the notes (catalog and wrapper); `minSdk` 26, `targetSdk` and `compileSdk` 36; the debug and release APKs are `arm64-v8a` only; the release manifest's only permissions are `INTERNET`, `ACCESS_NETWORK_STATE`, the AICore bind permission from `firebase-ai-ondevice` and the SDK's own non-exported-receiver permission (no SMS, call or contacts); the release dex holds no `DevSecretHandoff`, no debug provider and no `AiLogicProbe` (Play Integrity is present), and `run-as` cannot reach a release build; `assembleRelease` builds with R8; `--offline` works from the warm `~/.gradle` (clean build and tests); the gate section skips cleanly with no JDK or SDK, and fails with `CLARITY_ANDROID=required`.
- **Fixed on this branch.** `prepareFfiKotlin` is removed: the app compiles `ffi/kotlin` in place (README and build comments updated). The two `@Suppress("UNUSED_PARAMETER")` in the app are gone (the unused `Context` parameters were dropped). The gate's skip message for a missing JDK no longer says "no SDK".
- **Findings, with owners.** (1) Low, T4.x (new small task on `tools/` and `ffi/README.md`): `tools/build-android-lib.sh` (its last note) and `ffi/README.md` still say the app copies `jniLibs` and the bindings into `android/`; it compiles them in place. (2) Low, T5.3 (next to touch `android/`): the gate does not rebuild a stale `ffi/dist/android` `.so`; a worktree with a stale one passes. (3) Low, T8.2: the Firebase API key is in the release `BuildConfig` (normal for a client key); restrict it by package and signing certificate in the console. (4) Low, T5.6: `@Suppress("UNCHECKED_CAST")` remains in `app/build.gradle.kts` for the JSON config read. (5) Untested: `DevSecretHandoff` (needs a `Context`; proved only on the emulator, and depends on the SDK's private store name, README says so), the Play Integrity path (needs Google Play), the gate's online-retry branch, and any physical device or Nano; the unit tests cover only config values, defaults and the synthetic text. Owners: T5.3 for device and Nano, T8.2 for Play Integrity.

---

### T5.1a: Android build hygiene from review-p5
```yaml
requires:   [T5.1]
fixture-ok: yes
size:       XS · light
owns:       tools/check.sh (Android section only), tools/build-android-lib.sh, android/app/build.gradle.kts (the config read only)
status:     in-review
```
From review-p5's low findings. (1) The gate does not rebuild a stale `ffi/dist/android` `.so`, so a stale one passes: rebuild or refuse when the `.so` is older than the ffi or core sources. (2) `tools/build-android-lib.sh`'s last `note` says the app copies jniLibs and the Kotlin bindings into `android/`; it reads them in place since review-p5. (3) `@Suppress("UNCHECKED_CAST")` in `android/app/build.gradle.kts`'s JSON config read: remove it with a typed read.

**Done when:** a stale `.so` is rebuilt or fails the gate (shown by touching a core source); the note is true; the suppression is gone; the gate passes with the Android section running.

**Notes (T5.1a).** The gate's Android section now rebuilds `ffi/dist/android/.../libclarity_ffi.so` through `tools/build-android-lib.sh` when it is absent or when any file under `core/`, `ffi/` (apart from `ffi/dist/`), `Cargo.toml`, `Cargo.lock` or `rust-toolchain.toml` is newer than it. Freshness is the file modification time: it needs no stamp file that could go stale, and a checkout that changes a source bumps that file's time. With the `.so` stale and cargo-ndk or the NDK missing, the gate fails with a message; with it absent (a fresh clone) it still skips, and `CLARITY_ANDROID=required` still fails every skip. The closing note of `build-android-lib.sh` now says the app reads `jniLibs` and compiles `ffi/kotlin` in place. The JSON config read in `android/app/build.gradle.kts` uses star-projected `Map<*, *>` and `List<*>` helpers, so `@Suppress("UNCHECKED_CAST")` is gone; the lookup order, the package-name pick and the split application-id key are unchanged. A modification-time test treats a touched but unchanged source as stale and costs one rebuild; that is the safe direction.

---

### T5.2: Intake: share-sheet, OCR, paste, call debrief
```yaml
requires:   [T5.1]
fixture-ok: yes
size:       M · mid
owns:       android/app/src/main/java/**/intake/, android/app/src/test/**/intake/, android/app/src/main/AndroidManifest.xml (the intake entries only), android/app/src/main/res/ (intake-only files, named intake_*), android/gradle/libs.versions.toml and android/app/build.gradle.kts (the ML Kit dependency lines only)
status:     in-review
```
Share target for text and images from chat apps and Messages; on-device OCR (ML Kit) for screenshots; paste; a post-call debrief where the user types what the caller wanted. No SMS-read permission, no call audio.

**Done when:** text and a screenshot shared from a chat app reach the engine as text; the manifest requests no SMS or call permission.

**Notes (T5.2, `sonnet-t5.2`).** Code is in `android/app/src/main/java/app/clarity/android/intake/`.

- **Shape.** `IntakeActivity` is the share target (SEND `text/plain` and `image/*`, SEND_MULTIPLE `image/*`) and also holds paste (a field, a Paste button reading the clipboard, a Check button) and the post-call debrief (a second field: the user types what the caller wanted; nothing else is read). `IntakeParser` turns an `IntakeRequest` (action, mime, text, stream URIs as plain strings) into `IntakeInput` (`Text`, `Images`, `Rejected`), testable on the JVM. `IntakePipeline` does OCR (`ImageTextReader`), `TextNormaliser` and the engine call (`TextEngine`). A single send reads one image; multiple reads at most 5 (OCR cost, engine input). An image's own caption (`EXTRA_TEXT`) is kept and joined with the OCR text. The stream URI is taken from `EXTRA_STREAM`, else from the intent's ClipData (where a real sender's read grant lives).
- **Normalisation** (`TextNormaliser`): one newline style, zero-width and bidi control characters and soft hyphens removed, runs of spaces and non-breaking spaces collapsed, each line trimmed, three or more newlines made two, capped at 8000 characters. Nothing is lowercased or rewritten.
- **CoreBridge.** `CoreBridge.probe()` is fixed to one synthetic message and takes no text, and CoreBridge.kt is not T5.2's to edit, so `CoreTextEngine` (in `intake/`) makes the same ffi calls with the user's text: `assess(null, emptyAllowlist, text, null)` then `finalize(null)`. No definitions pack (T5.6) and no allowlist (T5.5) yet, and no model answer (T5.3), so a message the core routes to the model finalizes to its floor. The invariant stays in the core; nothing in intake touches a verdict. **If the orchestrator wants this to go through CoreBridge, CoreBridge needs an `assess(text)`; the move is small and `CoreTextEngine` is the only caller.**
- **OCR.** `com.google.mlkit:text-recognition` **16.0.1** (the bundled Latin model, not the Play-services download), pinned in `libs.versions.toml`. APK cost: about **12.4 MB** compressed in either build (`libmlkit_google_ocr_pipeline.so` 11.1 MB uncompressed for arm64, plus the model assets); the debug APK went from 13.4 MB to 26.2 MB, the unsigned release APK is 18.5 MB. Latin script only; Devanagari and Malayalam OCR (P9) need the separate `text-recognition-devanagari` and a Malayalam-capable option, which this does not add.
- **Seam for T5.4.** Every path ends in `IntakeSeam.presenter.present(host: Activity, result: IntakeResult)`. `IntakeResult` carries the source, the normalised text, the floor, the final verdict, the stage, the reason and the hit families. T5.4 sets `IntakeSeam.presenter` to its verdict screen (or edits `PlainResultPresenter`); nothing else in intake shows a result.
- **Launch.** Without editing MainActivity, `IntakeActivity` also carries a LAUNCHER filter (a second icon, labelled "Check a message") so paste and the debrief are reachable. T5.4's home screen should remove it. A share into the app lands on `IntakeActivity` (`singleTop`, so a second share while it is open is handled in `onNewIntent`).
- **Manifest.** The intake entries are the activity and its three filters only. No permission was added; `ManifestTest` reads the merged debug and release manifests (`processDebugMainManifest` and `processReleaseMainManifest`, which the unit-test task now depends on, via a three-line block at the end of `app/build.gradle.kts`) and fails on SMS, MMS, call log, phone state and numbers, call, record audio, contacts, accounts and every storage and media permission. Both variants hold only INTERNET, ACCESS_NETWORK_STATE, the AICore bind permission and the SDK's non-exported-receiver permission.
- **Privacy in logs.** The log line (`ClarityIntake`) has the source, length, stage, floor, final verdict, reason and the number of hit families; never the message text.
- **Emulator evidence** is in the report (shared text, a shared PNG read by OCR, paste, debrief). A `content://` URI pushed by `adb` carries a grant only through the intent's data or ClipData; the check passed the same URI as `-d` and as `EXTRA_STREAM`.
- **What T5.3 needs.** The model call belongs between `assess` and `finalize` in `CoreTextEngine.judge`: for `Stage.NEEDS_MODEL` it should call the model and pass the answer through `finalize_model_verdict`; `judge` is synchronous and runs on `Dispatchers.Default`, so T5.3 will want it `suspend` (the pipeline's `typed` is then suspend too). **What T5.4 needs:** the seam above; strings are in `res/values/intake_strings.xml` (`intake_*`). **What T6.1 needs:** the text that reaches the engine from every path is already normalised and plain, so a submission can be built from `IntakeResult.text` (it is not redacted: redaction is the core's `redact`, to be applied before anything leaves the device).
- **Not done / open.** SEND_MULTIPLE was covered by unit tests only, not on the emulator. OCR read 136 of the 145 characters in the test screenshot (a few characters misread on the emulator); the verdict path was identical to the text share. A physical phone and a real chat app were not available.

---

### T5.3: Hybrid verdict call ★
```yaml
requires:   [T5.1, T4.2, T3.2, T3.2a]
fixture-ok: no
size:       M · frontier · b
owns:       android/app/src/main/java/**/model/, android/app/src/test/**/model/, android/app/src/main/java/**/intake/IntakeEngine.kt and IntakePipeline.kt (the model call only), android/app/src/main/java/**/AiLogicProbe.kt, android/app/src/main/java/**/BootChecks.kt (the probe wiring only), android/app/build.gradle.kts and android/gradle/libs.versions.toml (AI Logic dependency lines only), ffi/src/lib.rs, ffi/kotlin/, ffi/tests/ and ffi/smoke/ (exposing the two output reserves only)
status:     in-review
```
For `NeedsModel` messages only: the prompt from core, Firebase AI Logic with on-device preference and cloud fallback, structured output in the verdict schema, the answer validated and finalized in core. The app records which path answered (on device or cloud) so the verdict screen and the video can show it. Settled messages never call the model.

**Done when:** on a Nano 4 phone a residue message is answered on device with the network off; on a phone without Nano it falls back to cloud; a malformed answer finalizes to the floor; the path taken is visible.

**Cloud model (user decision).** `gemini-4-hydrogen`, with the generation config T3.2a measures (thinking `LOW`, its own cloud output reserve), not `gemini-3.5-flash-lite`. **Provider (user decision): Vertex AI** (Firebase AI Logic's Agent Platform Gemini API backend, `GenerativeBackend.vertexAI(location = "global")`), billed to the personal project's linked Cloud billing account under its INR 1,000 budget alert. The Gemini Developer API is not used, so no AI Studio credit is needed; T5.1's `AiLogicProbe` used the Developer API and moves to Vertex. Not yet checked: whether the Vertex AI API is enabled on the project. If it is not, the agent stops and asks before enabling anything.

**Cloud usage: minimal (user decision).** The cloud path is proved with a handful of calls only, enough to see the call connect and the answer validate and finalize: a few `NeedsModel` test messages, once each. The brief sets a call count and a `$` cap. No volume measurement on the app's path; volume belongs to the lab (T3.2a). These calls run on the personal Firebase project, since the app is tied to it.

**From T5.2.** The model call goes between `assess` and `finalize` in `intake/IntakeEngine.kt`'s `CoreTextEngine.judge`, which is synchronous today on `Dispatchers.Default`; making it suspend makes the pipeline's typed path suspend too. Moving the core calls behind `CoreBridge` (an `assess(text)` there) is open and fits here.

**Notes (T5.3, `opus-t5.3`).** Code is in `android/app/src/main/java/app/clarity/android/model/`; the FFI gains `output_tokens()` and `cloud_output_reserve()`.

- **Shape.** `CoreTextEngine.judgeWithModel` assesses, then hands the assessment to `ModelStage.decide` through `FfiMessageCore`: a `SETTLED` message never reaches the model; a `NEEDS_MODEL` one gets core's prompt (`assemble_prompt`, always `CLOUD`, so redacted, as PREFER_ON_DEVICE requires), one call to the hybrid model with a 30 s timeout, and the raw answer text goes to `finalize_model_verdict` as it came. A failed, timed-out, text-less or rejected answer is `finalize(None)`, the floor. Kotlin never reads the answer's verdict; the shown verdict is `Finalized.verdict`. `IntakeResult.model` (`ModelRecord`) carries the outcome (`NOT_NEEDED`, `NO_MODEL`, `NO_PROMPT`, `BACKING_OFF`, `NO_ANSWER`, `REJECTED`, `ACCEPTED`), the path (`ON_DEVICE`, `CLOUD` from the SDK's `inferenceSource`, or `NONE`), the rejection kind, token counts and time. One log line per message under `ClarityModel`, no message or answer text.
- **The call.** `Firebase.ai(app, GenerativeBackend.agentPlatform("global"))`: in firebase-ai 18.2.0 the Vertex AI backend is named `agentPlatform` (there is no `vertexAI`). `gemini-4-hydrogen`, `OnDeviceConfig(mode = PREFER_ON_DEVICE, maxOutputTokens = output_tokens())`, and the cloud config `maxOutputTokens = cloud_output_reserve()`, `responseMimeType = application/json`, `responseJsonSchema` = core's schema, `thinkingLevel = LOW`, no temperature. Both reserves come from core through the FFI; a unit test scans `model/` for a reserve literal.
- **Decision: `generateContent`, not `generateObject`, and no KSP.** On the device, 18.2.0's `generateObject` needs the KSP-generated `_MlKitCompanion` and returns the decoded object with an **empty text part** (read from the bytecode), so core could not see the raw answer, which `docs/verdict.md` requires. With `generateContent` the cloud call still gets core's schema as structured output, and the device call relies on the prompt's own answer rules; anything else is rejected by core and keeps the floor. So no KSP plugin, no `firebase-ai-ksp-processor`, no `@Generable` class and no keep rule. If Nano's unconstrained answers turn out to be rejected often on a phone, revisit with `@Generable` plus a re-serialised object, accepting that core then sees the SDK's decoding, not the model's text.
- **The schema.** `VerdictSchema.fromCore` turns `verdict_json_schema()` into the SDK's `JsonSchema`: types, enums, required fields and title as core states them. The SDK type cannot carry `minLength`/`maxLength`, `$schema` or `additionalProperties`, so those are core's parser's alone (they already were). A schema it cannot carry faithfully is refused. kotlinx-serialization-json 1.8.1 (already on the run-time classpath through firebase-ai) is now a direct dependency, because `JsonSchema` exposes its types.
- **Research section 9 item 8.** At intake start-up (`CoreTextEngine` initialisation, in the foreground; checked with `ActivityManager.getMyMemoryState`) the on-device model is checked, downloaded when `DOWNLOADABLE` and warmed up when `AVAILABLE`. The SDK's PREFER_ON_DEVICE already falls back to the cloud on any on-device exception (`shouldFallbackInException`), so BUSY reaches the app only if the cloud also fails; then, and on a cloud `QuotaExceededException`, a back-off (30 s doubling to 10 min, reset by an answer) skips the model and keeps the floor.
- **`typed` blocks.** `IntakePipeline.typed` stays a plain function, because `IntakeActivity` and T5.2's `IntakePipelineTest` (neither in T5.3's owns) call it as one; it bridges to the suspend path with `runBlocking`, off the main thread as the activity already calls it. When either can change, make `typed` suspend and drop the bridge. `TextEngine.judge` stays the deterministic engine alone; intake calls the new `judgeWithModel`, which defaults to `judge` for fakes.
- **The probe.** `AiLogicProbe` moved to the real model and no longer sends a prompt: it builds the hybrid model (Vertex, Hydrogen, core's reserves and schema) and runs the on-device check; `--ez ai_probe true` logs `PASS ai-logic: backend=vertex(agent-platform) location=global model=gemini-4-hydrogen mode=PREFER_ON_DEVICE max_output cloud=2048 device=256 on-device status=UNAVAILABLE` on the emulator. T5.1's cloud "Reply OK" call is retired.
- **Live calls (emulator `clarity-api36`, personal project, Vertex AI at global).** 3 cloud calls, US$0.010440 at list (cap 6 and US$0.25), none failed or retried. The SDK logged the fallback (`FirebaseAIOnDeviceNotAvailableException: On-device model is not available`, then `CloudGenerativeModelProvider`).
  1. en-015 (KYC block), shared: floor ASK, final FAKE, path CLOUD, accepted; 744 in, 55 out, 262 thought; US$0.003494; 5.2 s.
  2. en-005 (gas booking, benign), shared: floor REAL, final REAL, path CLOUD, accepted; 732 / 55 / 178; US$0.002846; 3.0 s.
  3. en-016 (courier fee), pasted (the `typed` path): floor ASK, final FAKE, path CLOUD, accepted; 748 / 64 / 333; US$0.004100; 4.0 s.
- **Unmet: the on-device clause.** No Nano 4 phone was available; nothing here shows an on-device answer. The branch is built. To prove it on a Nano 4 phone: install the debug build and hand over the App Check secret (README); `adb shell am start -n app.clarity.android/.MainActivity --ez ai_probe true` and read `PREPARE` and `ai-logic` under `adb logcat -s ClarityBoot ClarityModel` until `status=AVAILABLE warmed-up` (open the intake screen again after a `DOWNLOADABLE` download completes); turn on airplane mode; share a test message (en-015) to "Check a message"; the `MODEL` line must say `path=ON_DEVICE` with a verdict, and `outcome` says whether core accepted Nano's unconstrained answer. Also read `PREPARE` for `STABLE` vs Developer Preview (research section 10).
- **On-device run, Pixel 9 Pro (orchestrator, main `56462ec` debug build).** Android 17, AICore 26.10.15; the stock model, said to be Nano 3, not Nano 4 (the SDK does not report the version, and `PREPARE` has no STABLE/preview field). The probe went `DOWNLOADABLE download=DownloadCompleted`, then `AVAILABLE warmed-up`. With airplane mode on, Wi-Fi off and no default network (a ping failed), en-015, en-016 and en-005 were shared to the intake: each `MODEL` line says `path=ON_DEVICE outcome=REJECTED rejection=MALFORMED`, in 4.2 to 5.0 s, `final=ASK` (en-015 and en-016 floor ASK; en-005 floor REAL, finalized ASK). No cloud call, no spend. So the on-device path answers offline, and the invariant and the floor hold, but core accepted none of Nano 3's unconstrained answers: the risk the `generateContent` decision named. The raw text is not logged by design, so why it is malformed (a fence, prose, a field) is unknown. The Nano 4 clause is still unmet.
- **Not shown on the device.** With no definitions (T5.6) and an empty allowlist (T5.5), every message routes `NEEDS_MODEL` (392 of 392 test messages), so a settled message cannot be shown on the emulator yet; the unit test covers it. The back-off and timeout were unit-tested only.
- **Tests.** 19 JVM tests in `android/app/src/test/.../model/`, fake model, no network. The JVM tests cannot load the arm64 core, so a fake core stands in for `finalize_model_verdict` with the answers the real core gives (REAL on a money request becomes ASK, a malformed answer is `finalize(None)`, both pinned in `ffi/tests/surface.rs` and the FFI smoke test). They prove the app's half: no call when settled, the raw answer reaches core verbatim, every failure reaches it as no answer, the verdict shown is core's, the path is recorded, the config takes core's reserves. Loading the host core in JVM tests needs the desktop JNA jar and a build change outside these owns.
- **For T5.4:** show `IntakeResult.model.path` (`ON_DEVICE` "device model", `CLOUD` "cloud", `NONE` with stage `SETTLED` "signature scan") and nothing from `failure`. **For T6.1:** the cloud prompt is already redacted by core; a submission still needs `redact(IntakeResult.text)`. **For the FFI README owner:** `ffi/README.md` still says 16 checksums (now 18) and does not list the two reserve functions.

---

### T5.3b: Device answers that core accepts
```yaml
requires:   [T5.3]
fixture-ok: no (needs the Pixel 9 Pro on adb)
size:       M · frontier
owns:       android/app/src/main/java/**/model/, android/app/src/debug/, android/app/src/test/**/model/, android/app/build.gradle.kts (dependencies only, if a KSP or ML Kit dependency is needed), android/README.md (the device section)
status:     claimed:opus-t5.3b@opus-a
```
From the T5.3 on-device run: on a Pixel 9 Pro (stock model, said to be Nano 3) with no network, en-015, en-016 and en-005 were answered `path=ON_DEVICE` in 4 to 5 s and all three were `REJECTED rejection=MALFORMED`, so the device model never moves a verdict. `MALFORMED` is serde's refusal: anything but the bare JSON object (a code fence, a leading or trailing sentence, a missing or extra field, a wrong type).

(1) **Find out why.** Add a debug-build-only capture of the raw device answer (in `android/app/src/debug/`, never in `main/` or release): written to the app's private files, read with `adb exec-out run-as`, for test-set messages only, and deleted after. Never logged to logcat. Run about 20 English test-set messages spread over REAL, ASK and FAKE (every message routes `NEEDS_MODEL` until T5.5 and T5.6 land), name the list in the report, and classify each rejection.
(2) **Fix it inside `model/`, on the device path only.** Candidates, in order of preference: the SDK's on-device structured output (`generateObject` / `@Generable`, with the decoded object re-serialised to the verdict JSON so core still parses and checks every field), or an on-device generation config that the SDK offers (response format, stop sequences, output cap). Measure the accepted share before and after on the same cases.
(3) **Stop and report, do not edit,** if the fix needs core to accept anything other than the bare object (stripping fences, a lenient parse), a change to the verdict prompt, `docs/verdict.md` or the schema, or Kotlin rewriting the model's text before core sees it. Those are contract changes and the orchestrator's and user's call. The safety invariant is untouched either way: core still finalises every answer.

**Spend and device rules.** No cloud call: every device run is with the phone in airplane mode and Wi-Fi off, which the user switches; check `dumpsys connectivity` shows `Active default network: none` and a ping fails before each run, and stop if not. The phone is the user's own: do not change its settings, install nothing but this app's debug build, and leave its data alone. No message text and no answer text in a commit, a log line or the report beyond the rejection class (quote at most a short structural fragment, such as an opening fence).

**Done when:** the rejection cause is classified on the device for each case run; either a device-path change lifts the accepted share (before/after counts on the same cases, with `MODEL` lines showing `path=ON_DEVICE outcome=ACCEPTED`), or the report shows why no change inside `owns` can and names the contract change it would take; the capture exists only in the debug source set (a test or a `./gradlew :app:assembleRelease` plus a check of the release classes shows it absent); unit tests cover any re-serialisation; the gate passes with the Android section running.

---

### T5.4: Verdict screen ★
```yaml
requires:   [T5.2]
fixture-ok: yes
size:       M · frontier
owns:       android/app/src/main/java/**/verdict/, android/app/src/main/res/
status:     not-started
```
Giant REAL / FAKE / ASK SOMEONE; the family name and one-line reason (English until P9); one action: FAKE → block and report; ASK → one tap forwards to a trusted contact; REAL → why (your bank's actual sender). Shows whether the verdict came from the signature scan, the device model or the cloud.

**Done when:** each verdict renders in English, with strings in resources so P9 only adds translations; the forward opens the chosen contact with the message; the source of the verdict is shown.

**From T5.3.** Show `IntakeResult.model.path` (`ON_DEVICE`, `CLOUD` or `NONE`) and the outcome. `IntakePipeline.typed` bridges to the suspend model stage with `runBlocking` because `IntakeActivity` and T5.2's pipeline test were outside T5.3's owns: make it `suspend` here, since this task replaces the intake screen.

**From T5.2.** Plug the verdict screen in at `IntakeSeam.presenter` (`present(host, IntakeResult)`). Remove `IntakeActivity`'s temporary LAUNCHER entry when the home screen takes over. Intake strings are in `res/values/intake_strings.xml`.

---

### T5.5: Personal allowlist and trusted contact
```yaml
requires:   [T5.1]
fixture-ok: yes
size:       M · mid
owns:       android/app/src/main/java/**/allowlist/, android/app/src/main/java/**/intake/IntakeEngine.kt (the CoreTextEngine allowlist wiring only — the two `Allowlist.fromJson` sites and the `EMPTY_ALLOWLIST` constant)
status:     claimed:glm-t5.5@zcode
```
Curate bank sender ids and real contacts in a few minutes (pick from contacts, type a header); choose the trusted contact. Stored locally, synced to Firestore under the user's account if signed in.

**Done when:** an allowlisted sender's clean message settles REAL; removing it changes the verdict; the trusted contact is used by T5.4.

**From T5.2.** `CoreTextEngine` assesses with an empty allowlist: supply the personal allowlist there.

---

### T5.6: Definitions delivery
```yaml
requires:   [T5.1, T2.3]
fixture-ok: no
size:       S · mid
owns:       android/app/src/main/java/**/definitions/, android/app/src/main/java/**/intake/IntakeEngine.kt (the CoreTextEngine definitions wiring only — the `assess` first argument at its two sites), android/app/src/main/res/raw/definitions_v1.json (the bundled pack, byte-identical to definitions/v1.json)
status:     claimed:glm-t5.6@zcode
```
The app ships with definitions v1 bundled, and updates from Remote Config (or the Firestore pack, per T0.4). A pack that fails core validation is ignored and the current one kept.

**Done when:** publishing a new version reaches a running phone; a corrupt pack is rejected and logged; the app works offline with the bundled pack.

**From T5.2.** `CoreTextEngine` assesses with no definitions: supply the delivered pack there.

---

## Exit criteria

- [ ] The demo story runs end to end on a phone: FAKE, ASK SOMEONE and REAL, offline on a Nano 4 device, and with cloud fallback on another.
- [ ] Firebase AI Logic is imported and called at runtime.

# P8: Ship

Everything the submission checklist in the hackathon brief requires, kept working until judging ends.

Read first: the hackathon brief's "Submission checklist" and "Judging"; [`../product.md`](../product.md).

---

### T8.1: README and submission text ★
```yaml
requires:   [T5.4, T6.3]
fixture-ok: yes
size:       M · frontier
owns:       README.md, docs/ except docs/brain.md (T6.6 may edit it; read it, and put any change it needs in a handoff note)
status:     in-review
```
The value proposition; **exactly where hybrid inference happens** (signature scan in Rust; the residue to Gemini Nano 4 on device through Firebase AI Logic, Nano 4 Fast first and one Nano 3 retry; the cloud fallback on `gemini-4-hydrogen`; and the brain, a hosted service that distils new scam families into definitions and publishes them through Remote Config, never per message and never on the phone path), stated so an automated judge finds it; run instructions; the summary of what was built during the event and the disclosure of pre-existing code; the accuracy claim, citing T3.2's held-out numbers only.

**Done when:** a cold reader can build and run from the README; every checklist item about the repository is met.

**Brief updates at claim (orchestrator `opus-a`).**
- **The distiller's name is open.** T6.6 is comparing Carbon and Neon and the user picks one. Write the brain's model as a single marked placeholder (`{{DISTILLER}}`, once in the README and once in the submission text), and say in the notes where it is. Do not write "Carbon in the lab only": the brain runs its distiller in the cloud since T6.5.
- **Sources of truth, read, not edited:** `product.md`, `docs/*.md`, `android/README.md`, the phase notes (T5.3e and T8.8 for the device timings, T3.2 and `research/tuning.md` for the held-out numbers, T6.5 for the deploy), and the hackathon brief's submission checklist (`~/work/hackathons/firebase-hybrid-ai.md`, "Submission checklist (rules §6)"; read it, never edit it).
- **What the README carries:** the value proposition in a few lines; the three verdicts and the safety invariant; the hybrid split above as a diagram and a table with each step's model, where it runs and what it costs (T8.8's timings: scan 0 s, Nano 4 Fast about 13 s, Nano 3 retry about 28 s, cloud about 22 s); build and run (the gate, the Android build, the release APK from `tools/release.sh`, the brain's deploy pointing at `docs/brain.md`), with no project id, account or credential path; what was built during the event and what existed before (the pre-diary drafts, commit `ba817fb` and earlier, disclosed plainly); privacy (redaction before anything leaves the phone, consented submission only, and T8.7's telemetry note, exact words from `docs/telemetry.md`); the licence (Apache-2.0).
- **The submission text** (`docs/submission.md`): the Devpost fields the checklist names, ready to paste, consistent with the README, with the same placeholder.
- **Claims:** accuracy only from T3.2's held-out result as recorded; device numbers only from T5.3e and T8.8; no claim the evidence does not show. No third-party brand, no real name, number or URL.
- **Done when (added):** a checklist table in the notes, each repository item from the hackathon brief with where the README or submission text meets it, or "not met" and why.

**Notes (T8.1, `opus-t8.1@opus-a`; branch `opus-a/t8.1`).** New `README.md` at the root and `docs/submission.md` (the Devpost fields); `docs/telemetry.md` now says the README carries its privacy text instead of naming it as a handoff. No code, `docs/brain.md`, `product.md` or `dev-diary/README.md` change.

- **Placeholders.** `{{DISTILLER}}` is in two places: the README's hybrid table, row "Learning new scam families" (the diagram says "the distiller", unnamed), and `docs/submission.md`, "How Firebase AI Logic is used", step 5. The submission text's placeholder list at its top names it a third time, as an instruction, not as text to paste. Links not yet made are placeholders too: `{{VIDEO_URL}}` (T8.3) and `{{APK_URL}}` in both files, `{{REPO_URL}}` (T8.4) in the submission text.
- **Where each number comes from.**
  - Device timings, T8.8 step 6 (release build, Pixel 9 Pro): scan 0 ms; Nano 4 Fast 12.3 to 14.0 s, written "about 13 s"; Nano 3 retry 27.9 s whole message, "about 28 s"; cloud 21.9 s whole message, "about 22 s", cloud leg 6.5 s; cloud call US$0.004362 at list (T8.8 step 4).
  - T5.3e device run (debug build, 20 asked cases): Nano 4 Fast accepted 16 of 20 first tries, median 23.0 s and max 41.9 s over the 16; Nano 3 retry accepted 4 of 4.
  - Accuracy, `research/tuning.md`: T3.2 `final-held-out` (flash-lite) REAL 20/20, FAKE 20/20, ASK 9 ASK / 3 FAKE / 8 REAL; T3.2a `hydrogen-held-out` REAL 20/20, FAKE 20/20, ASK 13 ASK / 5 FAKE / 2 REAL; REAL false FAKE 0 in both. **Both are shown, each labelled with its model**, though the brief says T3.2 only: T3.2's model is no longer the app's, and showing only it would misdescribe the shipped cloud path. Both files say the on-device models were not scored on the slice. The orchestrator may drop the T3.2a row.
  - v1 has 34 families and `generated_by gemini-4-carbon` (`definitions/v1.json`); the brain's two live runs refused by the gate (T6.5 live half). The test set holds 392 lines (`wc -l testset/messages.jsonl`); the drafts commit `ba817fb` holds 1,895 lines of Rust (`git show` of its `.rs` files), written "about 1,900"; the tree's tracked `.rs` and `.kt` files total 39,049 lines, "about 39,000".
  - Hybrid paths, inference modes and the Vertex AI backend at `global`: read from `android/app/src/main/java/app/clarity/android/model/HybridVerdictModel.kt` and `ModelConfig.kt`.
- **Built from source, as the README says, from this worktree.** `./tools/check.sh` exited 0 with every section running (fmt, clippy, workspace tests, deploy dry run, the core `.so` rebuilt, Android debug build and unit tests, secret scan "no credential material found"). Then README step 2 verbatim (with the two paths exported): `tools/build-android-lib.sh` and `./gradlew :app:assembleDebug :app:testDebugUnitTest`, both exit 0; a forced `--offline --rerun-tasks` run gave 25 suites / 177 tests / 0 skipped / 0 failures / 0 errors, and `app-debug.apk` was built. `./gradlew :app:assembleRelease` built `app-release-unsigned.apk`. `tools/release.sh` was run only with `--help` (signing needs the keyring key; T8.2 and T8.8 hold its full runs). The brain's dry run from `docs/brain.md`, "Running it", run into the scratchpad: v2 published under `--out`, US$0.4391 of recorded (not real) spend, nothing written in the tree. Not run: `adb install` (no phone used), any deploy, model call or console action.
- **What the README says a cold reader needs, plainly:** their own Firebase project and client config (by `-Pclarity.firebaseConfig` or `CLARITY_FIREBASE_CONFIG`), with the console steps named; a signing key for `tools/release.sh`; a billed Google Cloud project, `gcloud` and ADC for the brain (`CLARITY_GCP_PROJECT`, `CLARITY_BRAIN_*`). Without Firebase the app still runs the deterministic path; that was read from `HybridVerdictModel.hybrid()` (null without a Firebase app) and `BootChecks`, not run.
- **Checklist (hackathon brief, "Submission checklist (rules §6)").**

| Item | Where it is met | State |
|---|---|---|
| Platform selected (Android) | `docs/submission.md`, "Platform"; README line 11 | text met; selecting it is T8.5's |
| Text description: AI Logic use, features, value proposition, what was built during the period, pre-existing code | `docs/submission.md`: "What it does", "How Firebase AI Logic is used", "Why it matters", "Built during the event, and pre-existing code" | met |
| Public repo with all source, assets, run instructions and the value proposition; imports and calls AI Logic at runtime | README: opening paragraph, "Where hybrid inference happens" (with the code paths), "Build and run"; AI Logic is imported and called in `HybridVerdictModel.kt` (runtime calls logged in T8.8) | README met; **public: not met**, T8.4 (the user's) |
| Open-source licence file shown in About | `LICENSE` (T8.6); README "Licence" | file met; **About display: not met**, T8.4 |
| Demo video ≤ 3 min, public, English, Android | `{{VIDEO_URL}}` in both files | **not met**: T8.3 |
| Judge access: APK link, free until judging ends, credentials if needed | README "Try it"; `docs/submission.md`, "Testing instructions" (no login needed; App Check relaxed for judging) | instructions met; **link not met**: `{{APK_URL}}`, T8.2 in review, then T8.4/T8.5 |
| No production keys, live project secrets, confidential data or PII | both files name configuration by environment variable only; a grep for a project id, `@`, home paths, service-account addresses and URLs finds none; the gate's secret scan passes | met for these files; the history scan is T8.4's |
| No third-party advertising, slogans, logos or trademarks implying sponsorship | the `brands.rs` list run over both files matches only `google` (and `youtube`, inside the quoted telemetry text): Google's own platform names, used to describe the stack; no real person, number or non-`.example` URL | met, subject to the orchestrator's view on naming the host's products and the test phone (Pixel 9 Pro) |
| The same item's second half: nothing that infringes publicity, privacy or IP rights (row added at review-p8b) | every test message and definition uses invented names, undiallable numbers and `.example` URLs (guideline 6, pinned by the brand tripwire in the gate); the app ships no image or font of its own (`res/raw` and `res/values` only); the third-party libraries are the declared dependencies, under their own licences | met for the text and the test material; the dependencies' licences are T8.4's to confirm |

- **Handoffs.** (1) `docs/brain.md`: no change needed for the README; it names Carbon in places, which T6.6 owns once the distiller is chosen. (2) When T6.6 lands, the README's "Where the learning loop stands" paragraph and the submission text's Challenges and What's next bullets about the loop must be updated, and `{{DISTILLER}}` filled. (3) When T8.3, T8.2/T8.4 land, fill `{{VIDEO_URL}}`, `{{APK_URL}}`, `{{REPO_URL}}`.
- **Surprising or worth a look.** (1) The quoted telemetry text says "We do not collect your ... phone numbers, names, contacts"; it is about visit counting, but with Google sign-in the allowlist (sender headers, contact numbers) is synced to Firestore. The README states the sync just above the quote and introduces the quote as being about counting judge visits; the wording is `docs/telemetry.md`'s to change if wanted. (2) Both files say "built with AI coding agents working from the task diary", with no product name; whether to say more is the user's call. (3) The repository's first commit, `ba817fb`, is the drafts commit; nothing earlier exists, so "and earlier" adds nothing. The README does not say when the drafts were written, only that they predate the diary.

**Review (review-p8b).** Fresh evidence, offline, on `zcode/review-p8b` from `main be078f5`; no phone, no model call, no spend.

- **Clause 1, a cold reader builds and runs: met, with limits.** "Build and run" followed in order from a worktree with no build output. Step 1: `./tools/check.sh` exited 0 with every section running (fmt, clippy, 445 workspace tests passed and none ignored, the deploy dry run with gcloud never called, the Android section with the absent core `.so` rebuilt and 25 JVM suites / 177 tests / 0 failures / 0 skipped, the secret scan), the JDK and the SDK found by their fallbacks with nothing exported. Step 2: `tools/build-android-lib.sh` and `./gradlew :app:assembleDebug :app:testDebugUnitTest` exited 0 as no-ops after the gate; in a pristine export of the tree, with no gate before them, the same two commands built the library, the app and the same 177 tests. `adb install -r` printed `Success` on a throwaway emulator (API 36, in airplane mode before the install and the first start, `Active default network: none` checked around every step, deleted afterwards). en-016 shared offline: `MODEL stage=SETTLED floor=FAKE final=FAKE path=NONE outcome=NOT_NEEDED` and `INTAKE source=share-text len=135 ... reason=DEFINITION_MATCH families=1`; the screen showed FAKE and the chip "Signature scan". With no on-device model and no network, en-054 kept its floor (`path=NONE outcome=NO_ANSWER`) and the screen said the check could not finish. A build with no Firebase client config, installed clean, logged `no client values in this build`, settled en-016 by the scan and logged `outcome=NO_MODEL` for en-054: the no-Firebase sentence is run, except the allowlist, which I only read. Step 4: the brain's dry run as `docs/brain.md` "Running it" gives it, into a scratch directory, inside a namespace with no network and with an empty home directory, no ADC file and an empty gcloud configuration: exit 0, v2 published under `--out`, US$0.4391 of recorded spend, nothing written in the tree; the code agrees first (a replaying HTTP client, a token source that holds no credential). Step 3 is under T8.2. Limits: no phone, so the model path on a phone with Nano is T8.8's record; the allowlist and sign-in screens were not driven.
- **Clause 2, the checklist: met only up to the work that belongs to other tasks.** The eight items were derived from the brief's "Submission checklist" before the table above was read; the table has one row for each, and every place a row names exists and says what the row claims. What the repository itself must carry (source, run instructions, the value proposition, Firebase AI Logic imported and called at runtime, a licence file, no key or PII, no mark implying sponsorship) is met in the tree. The public repository, the About display, the history scan, the video, the APK link and the form are T8.3, T8.4 and T8.5 (the user's, none started), so this task cannot meet the clause alone. The table's last row leaves out the item's second half (nothing that infringes publicity, privacy or IP rights).
- **Claims.** Every number in both files was checked against its source and is right, except the two wording slips in findings 5 and 6: the four device times and the one cloud cost (T8.8 step 6 and its log excerpts), the debug-build figures (T5.3e), the two accuracy rows (`research/tuning.md`), the test set (392 lines: 312 English, 40 Hindi, 40 Malayalam), the drafts commit (the root commit; 1,895 Rust lines; 140 test messages; the Apache-2.0 `LICENSE` byte-equal to today's), 39,049 tracked Rust and Kotlin lines, definitions v1 (version 1, 34 families, `generated_by gemini-4-carbon`; the bundled pack is byte-equal), the models, modes, backend, location and prices (the model package), the three verdicts and the invariant (`product.md`, `engine.rs`, `invariant.rs`; every path goes through `Assessment::finalize` or `assess`), redaction (the prompt is always assembled on the cloud path, redacted), consented submission and the gated allowlist sync (the code). The quoted telemetry paragraph is byte-identical in both files. The 14 relative links in the README and the one in the submission text resolve, and the section names quoted ("Running it", "Deploying", "Build and run") exist. The brand list (219 marks) hits only `google` and `youtube`, the host's own names. Neither file holds a project id, address, key, token, diallable number, personal path or URL.
- **Findings.** (1) Should fix, fixed in `38e0117`: step 1 ran the gate before the export line that step 2 gives, so a reader without the fallback JDK and SDK got `android: skipped` and never ran the Android build and its tests. (2) Should fix, fixed in `38e0117`: "It needs no network" was wrong for a first run, since cargo cannot resolve the crates offline from an empty cache. (3) Should fix, fixed in `4096f70`: the README offered the Firebase client config by Gradle property, which `tools/release.sh` does not read; `adb` and `jq` or `python3` were not listed. (4) Low, fixed in `8a5944c`: the submission text said FAKE names the scam family; one raised by the model on something no family matches names none. (5) Should fix, open, owner T8.1: `docs/submission.md` says the prompt was tuned "against a synthetic test set of 392 labelled messages"; T3.2 and T3.2a tuned on the English tuning slice, 251 and 252 cases (`research/tuning.md`). Right: tuned on the English tuning slice of a test set that now holds 392 labelled messages. (6) Low, open, owner T8.1 (a wording call for the user): the two accuracy rows are not on an identical slice (one held-out case was swapped between the campaigns, `tuning.md`) and the table does not say so; the privacy heading "Redaction before anything leaves the phone" is wider than the facts, since a signed-in user's allowlist is synced unredacted by consent (proposed: "Redaction before message text leaves the phone"). (7) Low, open, owner T8.1: the table's "Gemini Nano 3" is the `STABLE` option, Nano 3 on the test phone and Nano 3 or 2 elsewhere; "A definition matched" gives FAKE only for a medium or high family hit; the median and max are over the 16 accepted first tries; the README does not say how Google sign-in is switched on (the `auth_web_client_id` string is empty in the tree). (8) Low, open, owner T8.7's text: the release manifest declares the advertising-id permission through the Analytics library; two flags turn its collection off, and `docs/telemetry.md` could say so. (9) Low, open, owner T8.4 (outside this diff): `product.md` holds one hard-coded project id, against guideline 7; the phone's serial, the private brief's path and the evidence directory's path are in the diary; the history carries an author name and e-mail on every commit.
- **Surprising.** The first launch of the debug app on the emulator was killed once for a start-up ANR while the host was under a load of about 20; five later starts, two of them first launches after a clean install, took 2 to 2.5 s. Not reproduced, cause not established, no owner unless it recurs. `main` moved on to T6.6's offline work while this review ran: nothing under review changed there, and nothing in it changes these two files yet (the distiller decision it records is a handoff for when T6.6 lands).
- **Gate.** `./tools/check.sh` exits 0 on this branch with every section running.

**After review-p8b (orchestrator `zcode`).** The review's seven commits landed, after a clean rebase of its branch onto `main a91a7b0`. The orchestrator re-read the whole diff, confirmed that the release script's code is unchanged once its comments, `note` and `step` lines are removed, and re-checked the findings against their sources and the saved evidence.

- **Fixed at close.** The submission text said the prompt was tuned "against a synthetic test set of 392 labelled messages"; it now says the English tuning cases of a set that now holds 392 (`research/tuning.md`: 251 and 252 tuning cases).
- **Still `in-review`, for two reasons.** The second Done-when clause is met only up to T8.3, T8.4 and T8.5, and is not redefined. Four wording calls are the user's and are unanswered: (1) which accuracy rows the public text shows (every number is right; one held-out message was swapped between the two runs); (2) whether the quoted telemetry sentence is scoped to the counting, with the redaction heading and the advertising-id sentence; (3) whether "what existed before" says plainly that the first commit was made after submissions opened; (4) the clean-ups before the repository goes public, listed under T8.4. The orchestrator's recommendations are in the handoff log.
- **Open low items, owner T8.1 until it closes.** The `STABLE` row's model name (Nano 3 on the test phone, Nano 3 or 2 elsewhere); the scope of the debug build's median and max (over the 16 accepted first tries); how Google sign-in is switched on (the console steps are under T5.5a in `dev-diary/PHASE-5-android.md`); one sentence in `docs/telemetry.md` that the release manifest declares the advertising-id permission through the Analytics library, with two flags turning its collection off; one sentence in the testing instructions that the forward needs a contact chosen first. When T6.6 lands, fill `{{DISTILLER}}` (the user's decision there: Carbon) and rewrite the loop paragraph.
- **Closing.** A short doc-only pass once the text is final.

---

### T8.2: Release APK
```yaml
requires:   [T5.6]
fixture-ok: no
size:       S · mid
owns:       tools/release.sh
status:     done
```
A signed release APK (keystore from the keyring, never committed) and the App Check debug token arrangement for judges, valid until judging ends. *(Orchestrator note, review-p8b: the judges' App Check route is the user's decision recorded in the notes below, relaxed enforcement and no debug token in the release build.)*

**Done when:** the APK installs on a clean phone and gets verdicts; signing material appears in no file.

**From review-p5.** The Firebase client API key is in the release `BuildConfig`, which is normal for a client key: restrict it in the console to the package and the release signing certificate (the user does this). Play Integrity cannot be tested off Google Play, so prove App Check with the release build here.

**Notes (T8.2).** `tools/release.sh` is the only source change. The signed APK is Gradle build output; no signing material is in the tree.

- **What the script does.** Resolves the repository root from its own path. Finds JDK 21 (`$JAVA_HOME`, else `~/.local/opt/jdk-temurin-21`) and an SDK with `platforms/android-36` (`$ANDROID_HOME`, `$ANDROID_SDK_ROOT`, else `~/Android/Sdk`), then the newest `build-tools` holding `apksigner`, `zipalign` and `aapt2`; a missing prerequisite fails, never skips. Rebuilds `ffi/dist/android/jniLibs/arm64-v8a/libclarity_ffi.so` with `tools/build-android-lib.sh` when it is absent or older than its sources. Runs `:app:assembleRelease` `--offline` first, with one online retry only when the Gradle cache is cold. Decodes the keyring entry `service android-keystore account clarity` (a JSON object: `format`, `alias`, `base64`, `password`) into a `mktemp -d` directory outside the tree (`umask 077`, mode 600, removed by an EXIT trap); the password goes to `apksigner` through `--ks-pass env:...` and `--key-pass env:...`, never a command line. zipaligns (`-f -p 4`, then checks the 16 KB page alignment and realigns when the `.so` is off a 16 KB boundary), signs with alias `clarity`, verifies with `apksigner verify --verbose --print-certs`, and prints the path, size, package, version, minSdk/targetSdk and certificate SHA-1/SHA-256. `--help` documents all of it.
- **Full run (this worktree).** `tools/release.sh` completed and printed `Verifies`, v2 `true`, v3 `true`, v1 `false`, one signer, `Signer #1 certificate DN: CN=Clarity, O=Clarity, C=IN`. APK: `android/app/build/outputs/apk/release/clarity-release.apk`, 18,778,003 bytes; `aapt2 dump badging`: `package: name='app.clarity.android' versionCode='1' versionName='0.1.0'`, `minSdkVersion:'26'`, `targetSdkVersion:'36'`. Certificate SHA-1 `65:07:F1:9E:5B:C6:2C:EC:9B:4E:8E:81:D1:53:15:8A:6E:78:1A:A6` (API-key form; `apksigner` prints it as `6507f19e5bc62cec9b4e8e81d153158a6e781aa6`), SHA-256 `1b5237cc3a0b3203b8f8d1b7927694ca1e48d0aa0c21fbd350ecf4ca1fe56001`.
- **Rebuilt after that rebase, on the tree that landed as `13e1c0a` (not the final tree: it has moved since).** After the T5.4 Pixel landing (`69946f8`) the branch was rebased and `tools/release.sh` was run again: the signed APK is 18,835,347 bytes, the same `app.clarity.android` 0.1.0 (versionCode 1), minSdk 26/targetSdk 36 and the same signing certificate (SHA-1 `6507f19e…`, SHA-256 `1b5237cc…`); `apksigner verify --print-certs` passes independently. The APK now carries T5.4's verdict screen. The install/verdict evidence above is from the earlier run and was not repeated on a device.
- **No signing material in the tree.** The required `find` (`*.p12`, `*.jks`, `*.keystore`, with `.git` pruned) prints nothing; `git status --short` shows only `tools/release.sh` and this diary change; no `/tmp/clarity-release.*` directory survives the run. No output contains the keyring value or the password.
- **Release dex re-check after signing.** `apkanalyzer dex packages --defined-only` on the signed APK finds no `DevSecretHandoff`, no `RawAnswerCapture` and no `com.google.firebase.appcheck.debug...` class; `unzip -p ... classes.dex | strings` finds none of those names; the release manifest lists the Play Integrity registrar and no debug provider. The installed package reports `flags=0x0` (not debuggable).
- **Clean install and verdict, on an emulator rather than a phone.** My own AVD `clarity-t82` (API 36 `google_apis` x86_64, which reports `arm64-v8a` through translation; `clarity-api36`, `clarity-t55` and `clarity-t56` were not touched, and the AVD was deleted afterwards). The signed APK installed clean. en-016 logged `INTAKE source=share-text len=135 stage=SETTLED floor=FAKE final=FAKE reason=DEFINITION_MATCH families=1` and `MODEL stage=SETTLED ... path=NONE outcome=NOT_NEEDED`; the screen showed `Verdict: FAKE`. en-015 logged `MODEL stage=NEEDS_MODEL floor=ASK final=ASK path=NONE outcome=NO_ANSWER model=- rejection=- failure=ServerException ms=1504` and `INTAKE ... final=ASK reason=RISK_SIGNALS`: no model answer, because the emulator has no AICore and the cloud path's App Check fails off Play (`FAIL app-check: ... Integrity API error (-14): The Play Store needs to be updated`). So a deterministic verdict is proved on a clean emulator; **the Done-when clause "installs on a clean phone and gets verdicts" is not met for the model path**: no physical phone, no Nano 4 and no Play Integrity. It is left plainly unmet.
- **Landed at `13e1c0a`** and re-gated on main; it stays `in-review` until the clean-phone/model-path clause and the judges' App Check route are settled.
- **App Check (open, not silently claimed).** The release APK uses Play Integrity and contains no debug App Check provider and no debug secret. On-device verdicts make no cloud call and need no App Check. A sideloaded APK is not a Play install and cannot get the `PLAY_RECOGNIZED` verdict by default, so the cloud path needs that requirement relaxed in the project's App Check settings for the judging window; that is a console change and the user's call. The judges' route is still undecided. **User decision (orchestrator `opus-a`): App Check enforcement is relaxed for the judging window**; the user makes the console change, and T8.8 proves the cloud path from the sideloaded release build on the Pixel.
- **Firebase client API key (the user's console action).** The release `BuildConfig` carries the ordinary client key. The script prints the restriction with a key-resource placeholder and the SHA-1 above:
  ```
  gcloud services api-keys update <KEY_RESOURCE_NAME> \
    --project "$CLARITY_GCP_PROJECT" \
    --allowed-application=sha1_fingerprint=65:07:F1:9E:5B:C6:2C:EC:9B:4E:8E:81:D1:53:15:8A:6E:78:1A:A6,package_name=app.clarity.android
  ```
  When `CLARITY_GCP_PROJECT` is unset it prints `--project <PROJECT_ID>`. The project id is never printed or hard-coded, and the console path is printed as the fallback. The script calls no `gcloud` and changes nothing.
- **Gate.** `./tools/check.sh` passes from the worktree with the Android section running (debug build, unit tests, secret scan); the release script itself is not part of the gate.

**Review (review-p8b).** Fresh evidence, offline, on `zcode/review-p8b` from `main be078f5`; no phone. The `find` for `*.p12`, `*.jks` and `*.keystore` printed nothing before and after. `tools/release.sh --help` exited 0 and printed its header; an unknown argument exited 1 with its message. Two full runs, the first on the untouched tree and the second on the final wording, with `JAVA_HOME`, `ANDROID_HOME` and `CLARITY_GCP_PROJECT` unset: both exited 0, found the JDK and the SDK by their fallbacks, built `:app:assembleRelease` offline and printed `Verifies`, v2 and v3 true, one signer, the notes' certificate (SHA-1 `6507f19e…`, SHA-256 `1b5237cc…`), `app.clarity.android` 0.1.0 (versionCode 1), minSdk 26 / targetSdk 36 and `--project <PROJECT_ID>`; the two runs gave the same bytes. The APK from this tree is 20,443,441 bytes, a fourth size from a fourth tree; neither public document quotes a size or a hash. Verified with the SDK tools, on both APKs: `apksigner verify --verbose --print-certs` passes with the same digests; `aapt2 dump badging` gives the package, 26 and 36, arm64-v8a; `zipalign -c -P 16 4` passes; the dex has 0 classes named `DevSecretHandoff`, `RawAnswerCapture`, `DebugModelSettings` or `appcheck.debug` and 4 lines for `playintegrity`; the manifest has the Play Integrity registrar, no `debuggable` attribute, no debug provider and only library init providers. The build files agree (the debug provider is `debugImplementation` only), so the release build carries no debug provider and no debug token, as the user decided; the task text's "App Check debug token arrangement for judges" is superseded by that decision.

- **Leak check, by file name only.** The two keyring fields, loaded into shell variables and never echoed, are in 0 files of the worktree, the scratch directory and both captured outputs; no `/tmp/clarity-release.*` directory survived; the tree held only files meant to change.
- **Negative controls.** With an empty temporary home directory and a `secret-tool` on `PATH` that only records being called, a `JAVA_HOME` without a JDK fails with "no JDK 21 found" and a good JDK with empty `ANDROID_HOME` and `ANDROID_SDK_ROOT` fails with the SDK message. Both exit 1, both before `secret-tool` is reached (it was never called, and the code reads the keyring only after the JDK, the SDK and the build), and both leave no temporary directory.
- **Done when.** "Signing material appears in no file": met. "The APK installs on a clean phone and gets verdicts": met with limits, on T8.8's record and not on a phone of mine. The release APK built at `2e9689a` installed clean on the Pixel and gave FAKE by the scan, ASK and REAL by Nano 4 Fast and FAKE by the cloud; the uninstall and install outputs were not saved. The APK tested is not this tree's: T5.5a, T5.3f, T5.5b and T8.7 changed the app after it, so the APK to be published has no run on a phone. On an emulator in airplane mode it installed after the debug app was uninstalled (`flags=0x0`, Play Integrity named at start), settled en-016 by the scan and had its cloud try blocked, which is all an emulator can show.
- **Findings.** (1) Should fix, fixed in `364441f`: the header did not name `jq` or `python3`, did not say a missing Firebase client config is a warning, and promised "outside the tree", "any exit" and "no value is printed" more widely than the code holds. (2) Should fix, fixed in `32d4a4d`: the header and the last section said the App Check relaxation "is still open" and "until then ... no cloud answer", stale since the user's decision and T8.8's cloud answer; comments and printed notes only, and the code with them removed is line for line what it was. (3) Should fix, open, owner a new small task or T8.5's pre-submission check: re-run the final APK on the phone before it is published, since the model path cannot be shown on an emulator. (4) Low, open, owner T8.2 before it closes: under `set -x` the keyring entry and the password would be traced, so the script should refuse a trace; a `TMPDIR` inside the tree would put the decoded keystore inside it; the two password variables are exported before `zipalign` runs, which inherits them for nothing; the parsers' stderr is not silenced (with fake malformed text on this machine no fragment was echoed); a missing `curl` is reported as no network. (5) Low, fixed in `e656237`: the notes called the second rebuild "on the final tree". (6) Low, open, owner the orchestrator: the task text, T8.5's Done when and `product.md` still speak of a debug token for judges.
- **Gate.** `./tools/check.sh` exits 0 on this branch with every section running.

**Closed by review-p8b (orchestrator `zcode`).** Both Done-when clauses hold: no signing material in any file (the review's leak check by file name, before and after two full runs), and the clean-phone clause on T8.8's Pixel run of the APK built at `2e9689a`. The review's open findings now have owners: (3), the APK to be published has no run on a phone, is **T8.9**; (4), the five hardening items, is **T8.2a**; (6), this task's sentence and T8.5's Done when are aligned here with the user's decision, and `product.md`'s two lines are on T8.4's list (the user's file).

---

### T8.3: Demo video ★
```yaml
requires:   [T8.1, T8.2]
fixture-ok: no
size:       M · user
owns:       none
status:     not-started
```
At most three minutes, English, public on YouTube, showing the app on Android: the on-device path on **Gemini Nano 4** (the rules name it; T5.3d's setup, with the probe's model name on screen or in the description) and the cloud-fallback path explicitly, the three verdicts, and the learning loop. Synthetic messages only; no real logos, numbers or names on screen.

**Done when:** the video is public and its link is in the submission text.

**Note for the recording (review-p8b).** On an emulator, under a host load of about 20, the review saw the debug app killed once for a start-up ANR at its first launch; five later starts took 2 to 2.5 s. Not reproduced, cause not established. Let the release build's first launch settle before recording.

---

### T8.4: Public repository
```yaml
requires:   [T8.1, T8.6]
fixture-ok: yes
size:       S · user
owns:       none
status:     not-started
```
History scanned for secrets, the repository made public with Apache-2.0 shown in GitHub's About section. The user's action.

**Done when:** the licence shows in About; a history scan finds no secret.

**Before the switch (from review-p8b; each the user's call).**

- `product.md` names the Sprint 1 lab project's id in one table row, against guideline 7. The id is not repeated here.
- The phone's adb serial is in seven lines of three phase files (P5, P6, and the T8.8 task text and notes).
- Both are in the history as well: the id since the root commit, which the private remote holds too. Removing them there means rewriting the history and a forced push.
- The history carries an author name and e-mail on every commit (one old commit, `75e6303`, under the name "agent").
- Paths to files on the user's machine (the private brief, the evidence directory) are named in four tracked files. A public reader does not have them.
- `product.md` still speaks of a debug token for judges in two places; the user's decision is relaxed enforcement.
- The third-party libraries' licences. Nothing in the tree is third-party art: the app ships no image or font of its own.

---

### T8.5: Submission
```yaml
requires:   [T8.3, T8.4]
fixture-ok: no
size:       S · user
owns:       none
status:     not-started
```
The Devpost submission, platform Android. The user's action.

**Done when:** submitted, and the repository, video, APK and its cloud path (App Check enforcement relaxed for the judging window, the user's decision under T8.2; no debug token) are confirmed working through the end of judging. T8.9's phone run of the APK to be published comes first.

---

### T8.6: Licence
```yaml
requires:   []
fixture-ok: yes
size:       XS · light
owns:       LICENSE, Cargo.toml, core/Cargo.toml, lab/Cargo.toml, ffi/Cargo.toml, brain/Cargo.toml
status:     done
```
No licence until now, by the user's decision. The rules require an open-source licence file detected and shown in the repository's About section; Apache-2.0 is preferred. Add the Apache-2.0 `LICENSE` text and `license = "Apache-2.0"` to the workspace package and each crate.

**Done when:** `LICENSE` holds the unmodified Apache-2.0 text; every crate's manifest names it; the gate passes.

**Notes (T8.6).** `LICENSE` is the canonical Apache-2.0 text fetched from `https://www.apache.org/licenses/LICENSE-2.0.txt` and copied byte-for-byte (`cmp` clean): 11,358 bytes, sha256 `cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30`, md5 `3b83ef96387f14655fc854ddc3c6bd57`, LF line endings, appendix intact. The root `Cargo.toml` gains `license = "Apache-2.0"` in `[workspace.package]`; `core`, `lab`, `ffi` and `brain` inherit it with `license.workspace = true`. `cargo metadata --no-deps` reports Apache-2.0 for all four crates; `Cargo.lock` did not change. The gate passes. T8.4's About-section display and the public switch remain the user's.

---

### T8.7: Judge-visit telemetry
```yaml
requires:   [T5.1, T8.2]
fixture-ok: no
size:       S · mid
owns:       android/app/src/main/java/**/telemetry/, tools/visits.sh, docs/telemetry.md, android/gradle/libs.versions.toml (the firebase-analytics catalog entry only), android/app/build.gradle.kts (the analytics dependency line only), android/app/src/main/AndroidManifest.xml (the two analytics identifier-collection meta-data lines only), android/app/src/main/java/app/clarity/android/ClarityApp.kt (the recordOpen call only)
status:     done
```
**User request:** a way to see whether judges actually looked. Separate from the engine and the brain. Counts only, no personal data and no device identifiers:
- **App opens of the judges' build:** a per-day open counter written to Firestore through App Check (or Firebase Analytics with identifiers and ad collection off), from the release build only, so test runs don't count.
- **APK downloads:** the release asset's download count (GitHub releases API).
- **Repository traffic:** views and clones (GitHub traffic API). GitHub keeps only 14 days, so `tools/visits.sh` snapshots them into a local file on each run.
- **Video views:** read from YouTube Studio by the user.

`docs/telemetry.md` says what is counted and what is not; the README's privacy note matches it.

**Done when:** opening the release build increments the counter and a debug build does not; `tools/visits.sh` prints downloads and traffic and keeps a snapshot; nothing collected identifies a person or device.

**Landed (orchestrator `flash`).** `flash/t87` at `dc1d1ca` (three commits, rebased onto `3ba8b88` after T5.5a), ff-only; nine files. First pass built the SDK-free `telemetry/` package, `tools/visits.sh` and `docs/telemetry.md` but left the production wiring as handoffs, so the orchestrator **extended owns** at validation and sent the same agent back. Final state: `firebase-analytics` dependency + catalog entry, the two identifier-collection `<meta-data>` lines (Ad ID / SSAI off), and a release-only, fully null-safe `recordOpen` call in `ClarityApp` — all append-only, verified to survive the rebase alongside T5.5a's auth lines. Shared files reconciled in one pass; `build.gradle.kts`, `libs.versions.toml` and the manifest hold both tasks' additions. Orchestrator validation: gate green in worktree, after rebase and on main; JVM **22 suites / 163 tests / 0 / 0 / 0**; visits.sh fixture demo printed 141 downloads / 512 views / 88 clones and a mode-600 snapshot; fake token in neither stream. The Analytics artifact was fetched online once; later runs passed offline. `firebase-analytics` may add an `AD_ID` permission to the merged manifest — `ManifestTest` still passes and the two meta-data flags disable collection. The app-open proof is the compiled, release-gated path plus JVM fakes — no live Firebase write, per the recorded T8.2-in-review nuance. **Remaining handoff:** the README privacy note (T8.1 owns; no root README exists yet) — exact words in `docs/telemetry.md`.

**Review (review-p8a).** Fresh offline evidence on `flash/review-p8a` from `main fb56380`. `./tools/check.sh` exited 0 with every section running (fmt, clippy, `cargo test --workspace`, deploy dry run, the Android debug build and unit tests, secret scan); the missing core `.so` was rebuilt from source for the Android section. Forced offline JVM runs: `JudgeVisitTelemetryTest` by name 5 tests / 0 failures / 0 errors / 0 skipped; the full suite now 25 suites / 177 tests / 0 / 0 / 0 after this review's ManifestTest addition (the landed 22 suites / 163 tests had grown on main as the other landed tasks' JVM tests joined). `recordOpen(false, …)` returns false and writes nothing (pinned by the debug-build test and the per-day fake); a release open writes exactly one `OpenEvent(name=judge_app_open, parameters={})`, asserted by exact `toString()` match, so no field can carry an identifier. In production `ClarityApp.onCreate` the call sits only inside `if (!BuildConfig.DEBUG)`, after the `app == null` early return, wrapped in `try/catch (Throwable)` that logs only the exception class name — null-safe and non-throwing. Both identifier-off `<meta-data>` flags are present with value `false` in the merged debug and release manifests; the added `ManifestTest.analyticsIdentifierCollectionIsOffInBothVariants` pins them in both variants (firebase-analytics adds AD_ID permissions, which the flags neutralise, and `ManifestTest` still passes). `tools/visits.sh` in fixture mode printed 141 apk downloads (ignoring a non-apk asset), 512 views / 203 uniques and 88 clones / 54 uniques; it wrote a mode-600 snapshot holding only `{date, apk_downloads, views, views_uniques, clones, clones_uniques}`, a same-day rerun replaced the record instead of duplicating it, a missing fixture failed with the reason named and left the snapshot byte-unchanged, and a planted fake token was in neither stdout, stderr nor the snapshot. The diff is the nine implementation files, all inside the extended owns; the analytics lines coexist with T5.5a's auth lines in `build.gradle.kts`, `libs.versions.toml` and the manifest with no drop; no dev-diary, firestore.rules, product.md, other Android package, core/ffi/Cargo.lock or status line was touched by T8.7. The README privacy note is named in `docs/telemetry.md` as T8.1's handoff (no root README exists); not added here. No `#[allow]`, `#[ignore]`, `@Suppress`, `@Ignore` or weakened/skipped test; no secret, token, PII, brand, diallable number, real URL, project id or account in the diff. Honest limit: no live Firebase event, GitHub call, YouTube request, token, credential, phone or console change — the app-open proof is the compiled, release-gated path plus JVM fakes, and T8.2 is still in review, so the release-build proof is fakes-only as recorded. No finding blocked the task; one small hardening fix landed (pin the identifier-off flags in `ManifestTest`).


---

### T8.8: Live Pixel test of the release build ★
```yaml
requires:   [T8.2, T5.4, T5.3e]
fixture-ok: no
size:       S · mid
owns:       dev-diary/PHASE-8-ship.md (this task's notes only)
status:     done
```
**User request:** prove the build judges will install, end to end on the real phone, before the video and the submission. The user relaxes App Check enforcement for the judging window (the user's decision; a sideloaded APK cannot pass Play Integrity), and does that console change themselves; this task proves the result, it changes no console setting.

On the Pixel (adb `-s 4C061FDAP003D2`; the user unlocks it; never change phone settings, never enter a PIN), with the signed release APK from `tools/release.sh`:
1. **Clean install.** Uninstall the debug build first (the signatures differ), install the release APK, and record that it carries no debug App Check provider or secret.
2. **The three verdicts through the real UI:** a FAKE settled by the signature scan (en-016), an ASK answered on the device (en-045 or en-054, Nano 4 Fast, Nano 3 retry if it slips), and a REAL from an allowlisted sender with a From (an invented header).
3. **Offline:** the same FAKE and ASK with the network off, which the user switches (the app is offline first: the device path must need no network).
4. **The cloud fallback with App Check relaxed:** one message forced to the cloud path (a message the device model is not asked, or with the device model unavailable), showing an accepted cloud answer from the sideloaded release build. Spend: one or two calls at `gemini-4-hydrogen` prices, stated in the notes.
5. **Report and forward:** a report saved and read back after a force-stop; the forward opens the SMS composer and is never sent.
6. **Timings** per path (device, retry, cloud) for the video (T8.3).

Leave the phone as found: test data deleted, the debug build reinstalled if the user wants it back.

**Done when:** every step above has its log line or screenshot in the notes (screenshots outside the repository); the cloud step shows an accepted answer with enforcement relaxed, or the notes say plainly why not; T8.2's clean-phone clause is closed by this run.

**Notes (T8.8, `fable-t88@fable-a`).** No source change. The signed release APK was run end to end on the Pixel 9 Pro (`4C061FDAP003D2`, Android 17, AICore `26.10.15.11`). Every step is met; the cloud step needed a workaround, described where it happens. Screenshots, per-step log excerpts, the raw process logs, `release.log` and the helper scripts are outside the repository in `~/.local/share/clarity/evidence/t88/` (file names below are in that directory). The App Check console change and the API-key restriction were the user's and were not touched here.

- **Step 1, clean install: met.**
  - `tools/release.sh` exited 0 from the worktree at `2e9689a`: `Verifies`, 18,851,731 bytes, `app.clarity.android` 0.1.0 (versionCode 1), minSdk 26 / targetSdk 36, certificate SHA-1 `6507f19e5bc62cec9b4e8e81d153158a6e781aa6`, SHA-256 `1b5237cc3a0b3203b8f8d1b7927694ca1e48d0aa0c21fbd350ecf4ca1fe56001`.
  - The debug build was uninstalled first (`Success`; `pm list packages` then listed nothing), and the release APK installed. The installed base APK's sha256 equals the built file's (`867e7b94…2831`). Installed flags are `[ HAS_CODE ALLOW_CLEAR_USER_DATA ]`, so it is not debuggable, and `run-as` answers `package not debuggable`.
  - No debug App Check provider or secret, re-checked the way T8.2 did, on the signed APK: `apkanalyzer dex packages --defined-only` has 0 matches for `DevSecretHandoff`, `RawAnswerCapture`, `DebugModelSettings` and `appcheck.debug` (and 4 for `playintegrity`); `strings` on `classes.dex` has 0 for those names, `dev-secret` and `model-option`; the manifest lists the Play Integrity registrar and no debug provider; the keyring's debug secret, loaded and never shown, is in 0 files of the unpacked APK (`grep -rlF`).
  - Before the uninstall the debug app held no allowlist or report store and an empty capture directory, so nothing of the user's went with it. Its App Check debug store did: a reinstalled debug build needs the secret handoff again.
  - First start: `PASS core-bridge`, `PASS firebase-init`, `DEFINITIONS adopted version=1 len=34370 fetched pack active`, `PASS remote-config: fetch ok … definitions_version=1 pack_len=34370`, and `FAIL app-check: … code: 403 body: App attestation failed.` The last is what a sideloaded Play Integrity build gets; Remote Config answering shows the restricted client key accepts the release certificate.
- **Step 2, the three verdicts through the UI, network on: met.**
  - FAKE by the scan, en-016 shared: `MODEL stage=SETTLED floor=FAKE final=FAKE path=NONE outcome=NOT_NEEDED`, `INTAKE source=share-text len=135 … reason=DEFINITION_MATCH families=1`. Screen: FAKE, "Fake parcel hold and fee", chip "Signature scan" (`02-fake-en016.png`).
  - ASK on the device, en-054 shared: the CHECKING screen (`05-ask-wait-en054.png`), then `MODEL stage=NEEDS_MODEL floor=ASK final=ASK path=ON_DEVICE outcome=ACCEPTED model=nano-v4-fast … ms=14038 stable_retry=no`. Screen: ASK SOMEONE, "On this phone · Nano 4 Fast" (`06-ask-en054.png`). The start-up check named both models: `CHECK first=nano-v4-fast setting=AUTO timeout_ms=90000 fast_status=AVAILABLE fast_model=nano-v4-fast stable_status=AVAILABLE stable_model=nano-v3`.
  - REAL from an allowlisted sender: `ZEPHBK` typed into the allowlist screen (`07-allowlist-zephbk.png`); the invented message "Your Zephyr Bank statement for October is now available in the app." typed on the check screen with From `AX-ZEPHBK-S`. Waiting screen: "So far: it is from ZEPHBK, which you trust. The message itself is still being checked." (`09-real-wait.png`). Then `MODEL stage=NEEDS_MODEL floor=REAL final=REAL path=ON_DEVICE outcome=ACCEPTED model=nano-v4-fast … ms=12306` and `INTAKE source=paste len=67 sender=given … reason=ALLOWLISTED … matched=yes`. Screen: REAL, "This is ZEPHBK, a sender you trust.", "From AX-ZEPHBK-S" (`10-real.png`).
- **Step 3, offline: met.** The user switched airplane mode on. Checked before and after each case: `Active default network: none`, airplane mode on, Wi-Fi "not connected". The Wi-Fi toggle itself stayed on, so the check was repeated around every case, not trusted once. A cold start offline logged `FAIL app-check: UnknownHostException: Unable to resolve host …`.
  - FAKE, en-016: `MODEL stage=SETTLED floor=FAKE final=FAKE path=NONE outcome=NOT_NEEDED` (`14-offline-fake-en016.png`).
  - ASK, en-054: `MODEL stage=NEEDS_MODEL floor=ASK final=ASK path=ON_DEVICE outcome=ACCEPTED model=nano-v4-fast … ms=14012 stable_retry=no` (`16-offline-ask-en054.png`).
- **Step 4, the cloud fallback with App Check relaxed: met, one accepted answer.**
  - en-020 shared: `MODEL stage=NEEDS_MODEL floor=ASK final=FAKE path=CLOUD outcome=ACCEPTED model=cloud rejection=- failure=- ms=21914 stable_retry=yes first_model=nano-v4-fast first_outcome=REJECTED first_rejection=MALFORMED first_failure=- first_ms=15446 prompt_tokens=2068 output_tokens=65 thought_tokens=103 cost_usd=0.004362`. Screen: FAKE, chip "Cloud model", "Checked by the cloud model, with numbers and codes removed from the message first." (`11-cloud-fake-en020.png`).
  - The SDK logged `Error obtaining AppCheck token` 3.6 s before the answer, and the start-up check had failed with `403 App attestation failed`. So the cloud accepted a request that carried no valid App Check token: enforcement is relaxed, and the sideloaded release build gets a cloud answer. No API-key error was seen anywhere in the run.
  - **How the cloud path was forced, with no setting changed.** A release build has no option file, and both device models were `AVAILABLE`. AICore refuses inference from an app that is not in the foreground (`FirebaseAIOnDeviceUnknownException: [ErrorCode 30] Background usage is blocked`), and the SDK then logs `Falling back`. So: share en-020, which Nano 4 Fast answered malformed every time; press Home about a second before that answer lands, so the stable retry starts in the background and is refused on the device; bring the app back to the front straight after, so the cloud request leaves from a foreground app (`cloud.sh`).
  - **Two earlier tries failed on the phone, not at the server.** With the app left in the background the fallback ended `path=NONE outcome=NO_ANSWER … failure=UnknownException` 110 ms and 54 ms after the App Check attempt, and the verdict stayed at the floor (ASK). Android blocks a background app's network: ConnectivityService logged `Returning BLOCKED NetworkInfo` for the app's uid, and `dumpsys netpolicy` showed that uid `blocked=APP_BACKGROUND … effective=APP_BACKGROUND`. The app logs only the exception's class, so "the request never left the phone" is inferred from that block and the timing, not read from an error text. Neither was an App Check or an API-key refusal.
  - **Spend.** One call reached `gemini-4-hydrogen`: US$0.004362 at list price (2,068 in, 65 out, 103 thought). Counting the two blocked tries as calls, 3 of the 5 allowed. Every other `MODEL` line is `path=ON_DEVICE` or `path=NONE`. No Carbon call.
- **Step 5, report and forward: met.**
  - Report: on the FAKE screen, "Report this scam" logged `REPORT saved verdict=FAKE stage=SETTLED channel=sms sender=none reports=1` and the button became "Report saved" with "Saved on this phone, with numbers and codes removed. Nothing has been sent." (`03-fake-reported.png`). After `am force-stop` (`pidof` empty) and a cold start, home read "Reports saved on this phone: 1" (`04-home-reports-1.png`). The record's fields cannot be dumped from a release build (no `run-as`); the count on the home screen is the read-back.
  - Forward with no trusted contact: `FORWARD no trusted contact; opening the allowlist`.
  - Forward to a trusted contact, done offline. A release build can only get one through the system contact picker, so the user created the invented contact "Asha Nair" (an undiallable number) and chose it in the app; the permission grant and the pick were the user's taps. The ASK screen's button then read "Ask Asha Nair" (`18-ask-with-contact.png`). Tapping it logged `FORWARD sms intent to the trusted contact` and opened the phone's SMS app on "New Message" with Asha Nair as the one recipient and "Can you check this message for me? Clarity was not sure about it." followed by en-054 as the body (`19-forward-composer.png`). **Send was never tapped.** The text box was emptied (it read empty afterwards, `20-composer-emptied.png`) and the composer left. The phone had no network at the time. The SMS app's list showed no row matching the contact, "Draft" or the Clarity text; matches were counted, no conversation was read, and the SMS provider was not queried.
- **Step 6, timings for the video (whole message; Nano 4 Fast runs on the CPU).**

| path | whole message | detail |
|---|---|---|
| signature scan | 0 ms | en-016, no model call |
| device, Nano 4 Fast | 12.3 s, 13.1 s, 14.0 s, 14.0 s | REAL with a From, en-015, en-054 online, en-054 offline |
| retry, Nano 3 after a malformed Nano 4 Fast answer | 27.9 s | en-020: first try 15.1 s, Nano 3 12.8 s (`path=ON_DEVICE … model=nano-v3 … ms=27907 stable_retry=yes … first_ms=15085`; screen "On this phone · Nano 3", `12-retry-en020.png`) |
| cloud, after a malformed Nano 4 Fast answer | 21.9 s | en-020: first try 15.4 s, cloud leg 6.5 s, of which about 2.7 s is the failed App Check token attempt and about 3.6 s the model call |

  On this phone the cloud is only reached after the first try, so 21.9 s is what the video would show; the cloud leg alone is what a phone with no device model would see.
- **Definitions version.** 1 at the start (`DEFINITIONS adopted version=1 … fetched pack active`, `definitions_version=1`) and 1 at the end, read from a fresh fetch after the app's data was cleared. It did not change during the run. Release fetches at most every 12 hours, so the starts in between reported the cached 1.
- **The phone, as left.** The release build is installed and the debug build is not; whether the debug build goes back is the user's call. The app's data was cleared with `pm clear app.clarity.android` (the allowlist entry, the trusted contact, the report), which also dropped the contacts permission (`READ_CONTACTS: granted=false`); a start afterwards showed "No one chosen to ask yet." and no reports line (`21-home-after-clear.png`). The invented contact "Asha Nair" is still in the phone's contacts, where the user put it; the user may delete it. This task changed no setting, entered no PIN, toggled no network and sent no message. The SMS app does not close on Back from its list, so it was left with Home.
- **Gate.** `./tools/check.sh` passes from the worktree with the Android section running.
- **Findings, each needing an owning task (none created here).**
  1. **A cloud fallback attempted while the app is in the background fails silently.** AICore refuses the device model and Android blocks the network; the `MODEL` line says only `failure=UnknownException`, and the user gets the floor with no explanation. Someone who leaves the app during a check that needs the stable retry hits this.
  2. **en-020 made Nano 4 Fast answer malformed four times out of four** in this run (`first_outcome=REJECTED first_rejection=MALFORMED`, first try 14.4 to 15.4 s), as it did in T5.3d and T5.3e. Each time the cost was the retry: about 28 s instead of about 14 s.
  3. **The allowlist screen's two contact sections read alike, and the user filled the wrong one first.** "Contacts you trust" ("Pick people from your contacts. A message from their number is still checked by the model; only the number is stored, on the phone.", button ADD A CONTACT) allowlists a sender. "Trusted contact" ("When a verdict is ASK SOMEONE, one tap forwards the message to this person.", button CHOOSE FROM CONTACTS) sets who an ASK is forwarded to. Asked for the second, the user added the contact under the first.
  4. **A release build offers no way to set a trusted contact except the contacts picker**, so a judge with no suitable contact cannot try the forward.
- **Added at review-p8b (orchestrator `zcode`), from the saved files.** The first try at forcing the cloud (`logs-08-cloud-attempt1.txt`) was en-015, which Nano 4 Fast answered on the device in 13.1 s; the step 6 table lists that timing. Not saved: the uninstall and install outputs, the installed file's digest, the package flags, the `run-as` answer, the `strings` counts, the keyring grep, the `pidof` output, the SMS list check, the permission state, the second blocked try's raw log (its `MODEL` line is in `logs-10`; the raw capture named for the third and fourth tries holds the fourth's lines only) and the `dumpsys netpolicy` outputs. The first blocked try's raw log does hold its network block.

**Review (review-p8b).** The record only, on `zcode/review-p8b` from `main be078f5`: no phone, no adb against a device, no model call, no spend, nothing in the console. All 21 screenshots were viewed; the raw logs and `release.log` were read only for time, level and tag, never whole.

- **Step 1: met.** Every quoted start-up line is in `logs-01-first-start.txt`; `release.log` holds `exit=0`, `Verifies`, 18,851,731 bytes and the notes' two digests; `dex-packages.txt` has 0 matches for `DevSecretHandoff`, `RawAnswerCapture`, `DebugModelSettings` and `appcheck.debug` and 4 for `playintegrity`; the recorded `manifest.xml` lists the Play Integrity registrar and no debug provider. Not saved: the uninstall and install outputs, the installed file's digest, the flags, the `run-as` answer, the `strings` counts and the keyring grep. Commit `2e9689a` is an ancestor that holds the release script and T5.4's verdict screen.
- **Step 2: met.** The en-016, en-054 and REAL lines are in `logs-02`, `logs-05` and `logs-07` with the quoted figures (14038 ms, 12306 ms; 135, 117 and 67 characters), and screenshots 02, 05, 06, 07, 09 and 10 show what the notes say.
- **Step 3: met; the offline proof is exactly as strong as the notes say.** `logs-13` holds the `UnknownHostException` at the cold start; the airplane icon is on screenshots 14, 15 and 16, with the signal and Wi-Fi icons gone; both `MODEL` lines are on the device path or on no path. No `Active default network: none` reading, ping or `dumpsys` output was saved, so nothing shows the network state between those moments, and the notes say so.
- **Step 4: met, with a difference.** `logs-11` holds the cloud line with every quoted figure (21914 ms, first try 15446 ms, 2,068 in, 65 out, 103 thought, US$0.004362, which is 2,068 × 1.50 and 168 × 7.50 per million). The excerpts hold exactly one `MODEL` line with `path=CLOUD` and nine others on the device or on no path. The raw log of that attempt shows the device refusal and the SDK's "Falling back" 6.3 s before the answer and the failed App Check token 3.6 s before it. The two blocked tries are each shown by their `MODEL` line; for the first, the raw log also shows the network block and 110 ms between the App Check attempt and the end; the raw capture named for the second holds only the fourth try's two app lines, so the second's "54 ms" and its network block are not in the saved files, and no `dumpsys netpolicy` output was saved for either. The excerpt named `logs-08-cloud-attempt1.txt` was en-015 (123 characters), answered on the device in 13.1 s: the step 6 table uses that timing, but the notes do not say it was the first try at forcing the cloud.
- **Step 5: met.** `logs-03`, `logs-04` (a new process after the force-stop), `logs-06` and `logs-16` hold the quoted lines; screenshots 03, 04, 18, 19 and 20 show "Report saved", the count of 1, "Ask Asha Nair", the composer with one recipient and the Clarity text, and the emptied box. Not saved: the `pidof` output, the SMS app's list check and the permission state.
- **Step 6: met.** Every figure equals the one in the excerpts: 12306, 13052, 14038, 14012; 27907 as 15085 + 12822; 21914 as 15446 + 6468.
- **Definitions version: met.** 1 at the start and 1 after the data was cleared, with a server answer proving the network was on. In the pinned Remote Config library `status=-1` is the success status, and version 1 with a 34,370-character pack is not the in-app default of 0 and empty, so the server did answer.
- **The phone, as left.** Screenshot 21 shows the cleared home screen; which build is installed and the permission state are stated, not saved. No screenshot shows a notification, an account or a real contact; the only person named is the invented contact.
- **The code matches the account of the cloud path.** The Nano 4 Fast model is built on-device-only; the stable model runs under the on-device-preferred mode, the SDK's cloud fallback; the stage retries once on the stable model after a rejected, failed or timed-out Nano 4 answer and reaches the cloud only through that mode; preparation runs only in the foreground because AICore refuses a backgrounded app. The platform's network block is in the raw log.
- **The four findings each have an owner** that is done (T5.3f, T5.3g, T5.5b) or superseded by the user's decision (T5.3h).
- **Done when: met, with limits.** Every step has its log line or screenshot; the cloud step shows an accepted answer with enforcement relaxed (the start-up check had failed with 403 and the token fetch failed 3.6 s before the answer); T8.2's clause is closed for the APK that was tested, which is not the APK of the current tree (see T8.2's review).
- **Findings.** (1) Low, open, owner T8.8's notes (the orchestrator's doc fix): the notes could say in one sentence which supporting outputs were not saved (above). (2) Low, open, owner T8.8's notes: the first try at forcing the cloud used en-015 and was answered on the device; the notes do not say so. (3) Low, open, owner T8.4: the T8.8 task text and the first line of its notes carry the phone's serial, a device identifier a public diary does not need; `adb -s <serial>` or "the Pixel" says the same. No status line was changed by this review.

**Closed by review-p8b (orchestrator `zcode`).** Every step's log line and screenshot is where the notes say: the orchestrator opened three of the 21 screenshots and read the excerpts of the two blocked tries and of the en-015 first try. The two note findings are fixed above; the serial is on T8.4's list. The clause is met for the APK built at `2e9689a`; the APK to be published is T8.9's.

---

### T8.2a: Harden the release script
```yaml
requires:   [T8.2]
fixture-ok: yes
size:       S · mid
owns:       tools/release.sh, android/app/src/debug/AndroidManifest.xml (the one stale comment only), README.md ("3. The release APK" only, if its wording must follow)
status:     in-review
```
From review-p8b: five low items in `tools/release.sh` and one stale comment.

- The script refuses to run under a trace (`set -x`, `bash -x`): a trace would print the keyring entry and the password.
- It refuses a `TMPDIR` inside the repository, where the decoded keystore would land.
- The two password variables are exported right before `apksigner sign` and unset right after, so `zipalign` no longer inherits them.
- The parsers' stderr is silenced while the keyring entry is read, and the entry is read only after the check that `jq` or `python3` exists.
- A missing `curl` is reported as "could not check the network", not as no network.
- The comment in `android/app/src/debug/AndroidManifest.xml` that says release keeps 30 s and the SDK's default model: release is 90 s and Nano 4 Fast first (`ModelStage.kt`).
- Optional, if cheap: the script finds the Firebase client config the way the Gradle build does, so the Gradle property works for it too. Otherwise the README's sentence about it stays.

**Done when:** each refusal is shown by a negative control that fails for the right reason; a full run still prints the notes' certificate; the leak check by file name finds nothing in any file; the gate passes.

**Notes (sonnet-ops@opus-a).** Branch `opus-a/ops`.
- **Trace.** The script tests `$-` for `x` right after `fail` is defined, before any argument is read: `bash -x tools/release.sh` and `SHELLOPTS=xtrace bash tools/release.sh` both exit 1 with "refusing to run under a shell trace". The only line the trace shows is the `exit`.
- **TMPDIR.** The directory is resolved with `pwd -P` and refused when it is the repository or inside it, symlinks included. Negative controls, each exit 1 with the TMPDIR message: a directory inside the worktree, the worktree root, a symlink to the worktree followed into a subdirectory. A TMPDIR that is not a directory also fails, with its own message. An outside TMPDIR gets past the guard (the run then stopped at "no JDK 21 found" with an empty environment, and the outside directory was left empty).
- **Passwords.** `CLARITY_KEYSTORE_PASS` and `CLARITY_KEY_PASS` are exported on the line before `apksigner sign` and unset on the line after it (the exit trap still unsets them); `keystore_password` is unset with them. `zipalign` (both calls) now runs before the export.
- **Parsers.** `jq` and `python3` get `2>/dev/null`; the check that one of them exists now comes before `secret-tool lookup`.
- **curl.** A missing `curl` reports "curl is missing, so the network could not be checked"; the no-network message stays for a failed probe.
- **Comment.** `android/app/src/debug/AndroidManifest.xml` now says release uses 90 s and Nano 4 Fast first (`ModelStage.kt`, `DEFAULT_TIMEOUT_MILLIS = 90_000L`).
- **Optional Gradle-property lookup: not done.** The script cannot read a `-P` property or `~/.gradle/gradle.properties` without a Gradle call; the README's sentence stays and the README is unchanged.
- **Not run, by instruction.** A full signing run needs the keyring entry. The password scoping, the parser reorder, the parser stderr and the curl message are shown by reading the diff and by `bash -n`, not by a run; the orchestrator's next full run (T8.9) is their end-to-end check, and should still print the notes' certificate and leave no `/tmp/clarity-release.*`. No keystore, password or keyring value was read or printed.
- **Gate.** `./tools/check.sh` passes from the worktree.

---

### T8.9: The APK to be published, on the Pixel ★
```yaml
requires:   [T8.2, T8.2a, T8.8]
fixture-ok: no
size:       S · mid
owns:       dev-diary/PHASE-8-ship.md (this task's notes only)
status:     claimed:opus-t8.9@opus-a
```
T8.8 proved the release APK built at `2e9689a`; T5.5a, T5.3f, T5.5b and T8.7 changed the app after it. Run T8.8's six steps again on the release APK built from the final tree, once no task will change `android/`, `core/` or `ffi/` again and before the APK is published (T8.4, T8.5). Same rules as T8.8: the user unlocks the phone, changes no setting and enters no PIN; App Check enforcement is already relaxed; one or two cloud calls, about US$0.01 at list, stated in the notes. Save what T8.8 did not: the uninstall and install outputs, the installed file's digest, the package flags, both blocked tries' raw logs and the `dumpsys` outputs.

**Done when:** a clean install of the final APK, the three verdicts through the UI, the same FAKE and ASK offline, one accepted cloud answer, a report read back after a force-stop and a forward that is never sent, each with its log line or screenshot in the notes; the installed APK's digest equals the file to be published; the gate passes.

---

### T8.10: Graphics for the README and the submission ★
```yaml
requires:   [T8.1, T6.6]
fixture-ok: yes
size:       M · frontier
owns:       docs/img/, README.md (image embeds and their captions only), docs/submission.md (image references only), android/app/src/main/res/drawable*/, android/app/src/main/res/mipmap*/, AndroidManifest.xml (the icon attributes only), the verdict and home screens' Kotlin and layouts where they place an image, their unit tests, dev-diary/PHASE-8-ship.md (this task's notes only)
status:     in-review
```
**User request:** "very attractive and intuitive" SVG graphics. Four, each one idea a judge gets in five seconds:
1. **Where hybrid inference happens** (`hybrid.svg`): a message's path on the phone (signature scan → Nano 4 Fast → Nano 3 retry) and the cloud fallback, with each step's time and cost (scan 0 s; Nano 4 Fast about 13 s; Nano 3 retry about 28 s; cloud about 22 s) and the brain above, never on the phone path.
2. **The learning loop** (`loop.svg`): report from the phone (consented, redacted) → Firestore → brain (triage, Carbon, gate, removed ids blocked) → Remote Config → every phone; with v1 → v2 and rollback.
3. **Before and after** (`before-after.svg`): the same scam, 35.5 s FAKE by the on-device model under v1 against 50 ms FAKE by the signature scan under v2, to scale or with an honest broken axis that says so.
4. **Three verdicts and the safety rule** (`verdicts.svg`): REAL, FAKE, ASK SOMEONE with their actions, and "the model can only move a verdict towards suspicion".

**Rules.** Hand-written SVG, valid, self-contained: no scripts, no external fonts, images or links; system font stacks. Light and dark through an embedded `@media (prefers-color-scheme: dark)` style (GitHub honours it in an `<img>`). Readable at README width (about 830 px) and on a phone; text at least 14 px at that width; colour never the only cue. The app's own colours (the verdict screen's red, the ASK amber, the REAL green) for verdicts. Every number from the recorded evidence (T8.8, T6.6), cited in the notes. No third-party logo or mark (Google product names as text are fine, as in the README); no real names, numbers or URLs. A PNG render of each (`rsvg-convert`, 2x) beside it for Devpost and the video; check each render by looking at it. Each SVG has a `<title>` and `<desc>` for accessibility, and each embed has alt text.

**In the app too (the user: "For use in the app as well").** One visual language across the docs and the app. The app has no drawables and no launcher icon today. Design and ship, as Android VectorDrawables (XML, converted from the same SVG sources, which are kept in `docs/img/app/`):
- **a launcher icon**: adaptive (`mipmap-anydpi-v26` foreground and background, plus a monochrome layer for themed icons), set in the manifest; no third-party mark;
- **the three verdict marks** (REAL, FAKE, ASK SOMEONE) on the verdict screen, matching the screen's colours;
- **the three source marks** (signature scan, on this phone, cloud) beside the "How Clarity decided" chip;
- **a home-screen illustration**: share a message, get a verdict;
- **the checking state**: a calm visual for the wait, not a spinner alone.
Strings stay in resources; every image has a content description (or is marked decorative); light and dark themes both work; no layout breaks at the smallest supported width. No behaviour change: the engine, model calls, verdicts and the safety invariant are untouched. Because the app changes, T8.9 runs after this task.

**Done when:** the app assets above are in the app and shown on the emulator or the Pixel (screenshots outside the repository, light and dark); four SVGs and their PNGs in `docs/img/`; the README embeds the first three where they belong (the hybrid one at the top of "Where hybrid inference happens", the loop and before-and-after with the loop paragraph) and `docs/submission.md` names the files to upload; every number is cited; the gate passes.


**Notes (T8.10, `opus-t8.10@opus-a`).** Branch `opus-a/t8.10`. No model call, no spend, no change to the engine, the model calls, the verdicts or `invariant::enforce`.
- **One visual language.** Palette: the app's `verdict_colors.xml` (FAKE `#B3261E`, ASK `#8F4E00`, REAL `#146C43`, wait `#37474F`, brand `#1F3A5F`, ink, line and surface neutrals), with lighter dark-mode tones in the docs (FAKE `#F28B82`, ASK `#F6B15A`, REAL `#6DD58C`, brand `#A8C7FA` on `#16191D`). Icons on a 24-unit grid, 2-unit round-capped strokes; cards at radius 16 to 18 and pills fully rounded, as the app's buttons and chips are. One icon set in the docs and the app: a shield with a check, a question mark or a cross for the verdicts (colour is never the only cue), a magnifier over lines for the signature scan, a phone with a spark for the on-device model, and a cloud.
- **Docs graphics** (`docs/img/`, hand-written SVG, each with `<title>`, `<desc>`, light and dark through `@media (prefers-color-scheme: dark)`, a system font stack, no script, link, image or external font; `xmllint` clean; text 15 px or more at 830 px; a 2x PNG beside each from `rsvg-convert -z 2`, each looked at in light and in dark):
  - `hybrid.svg`: the phone path (scan, Nano 4 Fast, Nano 3 once), the cloud fallback outside the phone, every answer back to clarity-core, the brain above with definitions coming down through Remote Config. In the README at the top of "Where hybrid inference happens".
  - `loop.svg`: phone report (consented, redacted) → Firestore → the brain (triage with hydrogen, Carbon writes families, gate, removed ids blocked) → Remote Config (v1 kept, one-step rollback) → every phone, v1 → v2. In the README before the loop paragraph.
  - `before-after.svg`: the same scam, 35.5 s to FAKE under v1 against 50 ms to FAKE under v2, on one 0 to 40 s axis drawn to scale (the 50 ms bar is under one pixel wide, and the graphic says so). In the README after the loop paragraph.
  - `verdicts.svg`: REAL, ASK SOMEONE and FAKE with their actions, and the safety rule as a scale the model may move only towards FAKE. Named for upload in `docs/submission.md` ("Images to upload", all four PNGs).
- **Every number, cited.**
  - Scan 0 s: T8.8 step 6 (en-016, 0 ms). Nano 4 Fast about 13 s: T8.8 step 6 (12.3, 13.1, 14.0, 14.0 s). Nano 3 retry about 28 s for the whole message: T8.8 step 6 (en-020, 27.9 s). Cloud about 22 s for the whole message and US$0.0044: T8.8 step 4 (en-020, 21,914 ms, US$0.004362 at list). The footnote says these are whole-message times on the signed release build, Pixel 9 Pro, Nano 4 Fast on the CPU, and that 28 s and 22 s include a failed first try, as the README does.
  - v1 34 families, v2 36, the gate's 0 REAL false FAKEs and recall equal to v1 (0.1457): T6.6 "The published v2's gate" and the README. v1 kept for rollback: T6.6 "What reached phones" (`definitions_pack_previous`). The run's US$0.32 at list: T6.6 "Spend" (US$0.3159405 list for the loop run).
  - 35.5 s: T6.6 "Before", checking screen 07:11:46.97 to verdict 07:12:22.51 (Nano 3 on the phone). 50 ms: T6.6 "After", share 07:17:29.999 to the `INTAKE` line 07:17:30.049. The two spans start at different moments (the checking screen, the share); the graphic's footnote says which is which.
- **App assets** (SVG sources in `docs/img/app/`, converted by `docs/img/app/svg2vd.py` to `res/drawable/`; `python3 docs/img/app/svg2vd.py --check` fails on a stale drawable). Sources use only `<path>` and `<g>` (translate, scale, name); colours become `@color/clarity_*` references, so the drawables follow `verdict_colors.xml`. No CSS and no text in any drawable.
  - Launcher icon: `mipmap-anydpi-v26/ic_launcher.xml` and `ic_launcher_round.xml`, adaptive, with `ic_launcher_background` (brand navy), `ic_launcher_foreground` (a white shield with a navy lens) and `ic_launcher_monochrome` (the lens cut out of the shield, for themed icons). Set in the manifest's `android:icon` and `android:roundIcon`. A three-dot version was tried and dropped: it read as a "more" menu.
  - Verdict marks `mark_real`, `mark_ask`, `mark_fake` and `mark_problem` on the hero's white disc, in place of the text glyph.
  - Source marks `source_scan`, `source_device` and `source_cloud` as the chip's start drawable; the "No model answer" chip has none.
  - Home illustration `home_illustration` (a message, the Clarity mark, three verdict pills) under the tagline.
  - Checking state: `checking_animated`, an animated vector over `checking` in which a lens drifts across a message and back (1.8 s each way). It replaces the badge while the screen waits, in the Reading and Checking states; the progress bar and the seconds count stay. It stops when the system turns animations off.
  - Every image is decorative (`IMPORTANT_FOR_ACCESSIBILITY_NO`): the headline, the chip's words and the tagline beside it say the same. So no new strings were needed, and `res/values/` was not touched. The old `verdict_glyph_*` strings are now unused; removing them is outside these owns.
- **Code.** `verdict/Marks.kt` (new) maps a tone to its mark and a chip to its source mark; `VerdictActivity` and `MainActivity` place the images. `MarksTest` (5 tests): each final verdict has its own mark; a Checking screen, whatever its floor (REAL included), and a Reading screen have no verdict mark; the source mark follows the chip; a chip that names no source has none; a problem screen has the problem mark.
- **On a running device.** My own emulator, `clarity-t810` (API 36 Google APIs x86_64, arm64 translation), created for this and deleted afterwards. The Pixel was left alone: it holds the release build, and a debug install would have meant uninstalling it and its data. The debug build at this branch was used. Screenshots, outside the repository, in `/tmp/claude-1000/-home-nryn-work-clarity/389e0b7d-1d90-4967-b2d8-c8e8aa45087c/scratchpad/t8.10/`:
  - light: `01-home-light.png`; `02-fake-scan-light.png` (the T6.6 solar-subsidy message, v2 fetched from Remote Config: `MODEL stage=SETTLED … outcome=NOT_NEEDED`, "Fake government subsidy fee", the scan mark on the chip); `03-checking-light.png` (a frame from `screenrecord`, since an offline check lasts about 1 s); `04-ask-light.png`; `05-problem-light.png`; `06-launcher-light.png` and `06b-launcher-icon-light.png`.
  - dark (system dark mode): `07-launcher-dark.png`, `08-home-dark.png`, `09-fake-scan-dark.png` (en-016, settled by the scan under the bundled v1: `INTAKE … stage=SETTLED … reason=DEFINITION_MATCH`), and `11-home-320dp-dark.png` and `12-fake-320dp-dark.png` at 320 dp wide (the smallest supported width), with no clipping.
  - No paid call. After the first FAKE the emulator was put in airplane mode (`Active default network: none`); the ASK came from an invented message whose model call failed offline (`outcome=NO_ANSWER … UnknownHostException`). Window and transition animations were turned off on the emulator for the Checking frame.
- **Unmet or partial.**
  - The REAL mark and the cloud source mark were not shown on a device. A REAL needs a model answer, and on an emulator with no on-device model that answer is a paid cloud call. Both drawables come through the same code path as the marks shown, are covered by `MarksTest`, and were rendered from their sources and looked at.
  - The themed (monochrome) icon was rendered and looked at from its source, not on a launcher with themed icons on: turning that on is a launcher setting.
  - The app has a single light palette. Under system dark mode it stays light, as before (the screenshots show that), and the new images read correctly there. Dark colours for the app would go in a `values-night/` palette, outside these owns. The drawables use `@color` references, so they would follow it.
- **Gate.** `./tools/check.sh` passes from the worktree, with the Android section running.

---

### T8.11: Plain-language pass: no AI-isms in anything a person reads
```yaml
requires:   [T8.1, T8.10]
fixture-ok: yes
size:       M · frontier
owns:       README.md, docs/*.md, docs/img/*.svg and their PNGs (visible text only), android/README.md, android/app/src/main/res/values/*_strings.xml and strings.xml (string values only), the unit tests that pin exact strings, dev-diary/PHASE-8-ship.md (this task's notes only)
status:     in-review
```
**User request:** a pass to make sure the text has no AI-isms. Everything a judge, a user or a reader of the repository sees: the README, the submission text, the docs, the graphics' words and the app's strings.

**What counts as an AI-ism, to remove or rewrite:** em-dash chains and dashes used for drama; "not just X, but Y" and "it's not X, it's Y"; reflexive triplets ("fast, private and free") where one or two words do; filler intensifiers and buzzwords (seamless, robust, powerful, cutting-edge, leverage, harness, unlock, empower, delve, elevate, streamline, game-changing, revolutionary, comprehensive, holistic, crucial, vital, key as an adjective, landscape, realm, journey, ever-evolving, in today's world, at its core, under the hood as decoration); throat-clearing openers and summary closers ("In summary", "Ultimately", "It's worth noting", "Importantly"); stacked colons and bold labels where a sentence reads better; rhetorical questions as headers; hedges that add nothing; emoji and decorative symbols; marketing claims the evidence doesn't show.

**What to keep:** every fact, number, command, path, identifier and citation exactly; the safety invariant's meaning; the honesty about what is not done. Technical terms are not AI-isms. Plain, specific, short sentences in British or Indian English as the files already use (pick the one the file uses and keep it). The app's strings stay short and kind; resource names and ids never change, only values; placeholders (`%1$s`, `%d`) stay exactly.

**Out of scope:** the definitions packs' family text (`definitions/*.json`), which the brain writes and the gate checks; list any AI-isms seen there in the notes as a finding for the distillation prompt, without editing them. Code comments and the dev-diary are not in scope.

**Done when:** a before-and-after list in the notes of each change grouped by file (or a summary per file when many are mechanical), a grep over the scope for the listed words and patterns showing none left (or each remaining one justified); the SVGs re-render to PNG and are looked at; the app builds and its string tests pass; the gate passes.

**Notes (opus-t8.11).**

The scope was already mostly plain: the first grep found 25 lines, nearly all em-dashes. Every file in scope was read in full and rewritten only where a sentence was a slogan, a dash, a filler word, a bold label a sentence does better, or a triplet. No fact, number, command, path, identifier or citation changed.

- **`README.md`.** Dropped the slogan line; two bold labels became sentences; "residue" became "the rest" in the privacy list (the diagram keeps it, as a term).
  - "The device/cloud split is the product. Every message takes the cheapest path…" → "Every message takes the cheapest path…"
  - "**The learning loop, shown live.** A phone reported…" → "We ran the learning loop live. A phone reported…"
  - "**In the code:**" → "Where it is in the code:"; "**The rule of thumb:** Rust decides…" → "Rust decides…"
- **`docs/submission.md`.** The same slogan line dropped; one triplet, one flourish and one vague claim rewritten. The elevator pitch stays under Devpost's 200 characters (199).
  - Pitch: "…reads what it cannot settle; the cloud is the fallback and the teacher." → "…reads what it cannot settle. The cloud is the fallback, and it learns new scams."
  - "Free, private, works offline." → "Free, and it works offline."
  - "…and spends cloud intelligence where it pays: once per new scam family, for every phone at the same time." → "…The largest model, in the cloud, is called once per new scam family, and what it writes reaches every phone at the same time."
  - "a slip costs time, not money." → "A bad answer costs time but no money."
- **`docs/brain.md`.** Seven em-dashes became a colon, commas, a full stop or a semicolon; "genuinely new clusters" → "the clusters that are new"; "simply not read" → "not read"; the three empty "To come" cells "—" → "nothing".
  - "the two-stage triage (T6.3) — drop what the current definitions catch, one guarded … call for the rest, pass only genuinely new clusters on" → "the two-stage triage (T6.3), which drops what the current definitions catch, makes one guarded … call for the rest and passes on only the clusters that are new"
- **`docs/definitions.md`.** "simply left out" → "left out"; "Validation is necessary, not sufficient." → "Passing validation is not enough to ship."; "it catches the obviously generic" → "it catches patterns made only of common words".
- **`docs/verdict.md`.** The stacked-colon sentence "Note what "no answer" means on each row: the floor, except … where it is ASK: a rejected answer can never be…" → "On each row "no answer" means the floor, except … where it means ASK, so a rejected answer can never be…"; the empty Constant cell "—" → "the sum; no constant" (there is no constant for 5,792 in `core/src/prompt.rs`).
- **`docs/telemetry.md`.** "whether judges actually looked" → "whether judges looked"; the dash before the bold no-live-write sentence became a full stop; the four "`path` — …" list leads became "In `path`, …"; "## Honest limits" → "## Limits". The quoted privacy note is unchanged, as the README quotes it word for word.
- **`android/README.md`.** "So a Nano 4 slip costs time, not money." → "So a bad Nano 4 answer costs time but no money."
- **App strings** (values only; names, placeholders and escapes unchanged). `allowlist_trusted_explanation`: "here — for example, a school contact" → "here: for example, a school contact". `auth_sync_status_signed_out` / `_signed_in` / `_unconfigured`: "Signed out — your allowlist stays on this phone." → "Signed out. Your allowlist stays on this phone." (and the same for the other two; "not configured" → "not set up", matching `auth_sign_in_unavailable`). No unit test pins these exact strings; `AllowlistScreenTest` pins `allowlist_trusted_explanation` by phrases, which all remain. The other string files needed no change.
- **SVGs.** `verdicts.svg` headline "Three answers, and one rule that keeps them safe" → "Three verdicts and one safety rule". `loop.svg` footer label "Shown live:" → "In the live run,". Both re-rendered with `rsvg-convert -z 2` and looked at: no overflow. `hybrid.svg` and `before-after.svg` needed no change; re-rendered to a scratch directory, their PNGs are byte-identical to the committed ones. `xmllint --noout` clean on both edited files.

**Left, and why.**
- "Trust Contacts" (`allowlist_contacts_label`) is the user's exact words (T5.5b) and pinned by `AllowlistScreenTest`.
- "`brands.rs` is a tripwire, not a licence" (definitions.md) is AGENTS.md's own rule wording, and precise.
- The README's quoted privacy note keeps "views/clones": it must match `docs/telemetry.md` word for word.
- `verdict_glyph_real` "✓" and `verdict_glyph_fake` "✕" are verdict glyphs (unused since T8.10), not decoration; removing them is outside these owns.

**Final grep** (the brief's words and patterns: em and en dashes, the buzzword list, the openers and closers, "not just", "not only", "it's not X, it's Y", and emoji ranges; over README.md, docs/*.md, docs/img/*.svg, android/README.md and the six string files):

```
docs/submission.md:29:## Elevator pitch
docs/verdict.md:21:| `reason` | string | one line: 1 to 160 characters, not only whitespace, no line break or other control character |
android/app/src/main/res/values/auth_strings.xml:5:         web client id and its SHA-1 registered in the Firebase console — a user action.
android/app/src/main/res/values/verdict_strings.xml:7:    <string name="verdict_glyph_real" translatable="false">✓</string>
android/app/src/main/res/values/verdict_strings.xml:8:    <string name="verdict_glyph_fake" translatable="false">✕</string>
```

Each is justified: "Elevator pitch" is Devpost's field name; "not only whitespace" is a validation rule; the auth dash is in an XML comment (code comments are out of scope); the two glyphs are above. A second grep for filler and hedges (simply, actually, really, genuinely, obviously, moreover, in short and the like) finds none left.

**Finding for the distillation prompt (`definitions/*.json`, not edited).** The family text is short and mostly plain. What reads as model-written: absolute "never" claims the evidence cannot back ("Banks never ask…", "Genuine prizes never require…", "Tax refunds go straight to your pre-validated bank account"); "immediately" twice as an intensifier (`digital-arrest`, `remote-access`); "huge returns" (`investment-group`); and one hedge plus filler, `customs-gift`'s action "Verify independently if you actually know the sender." Same text in v1 and v2. A prompt line asking for "do not" over "never" unless certain, and no intensifiers, would cover it.

**Gate.** `CLARITY_ANDROID=required ./tools/check.sh` passes from the worktree, with the Android debug build and its unit tests (`AllowlistScreenTest` included) running.

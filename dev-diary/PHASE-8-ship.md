# P8: Ship

Everything the submission checklist in the hackathon brief requires, kept working until judging ends.

Read first: the hackathon brief's "Submission checklist" and "Judging"; [`../product.md`](../product.md).

---

### T8.1: README and submission text ★
```yaml
requires:   [T5.4, T6.3]
fixture-ok: yes
size:       M · frontier
owns:       README.md, docs/
status:     not-started
```
The value proposition; **exactly where hybrid inference happens** (signature scan in Rust, residue to Nano 4 on device, cloud fallback, Carbon in the lab only), stated so an automated judge finds it; run instructions; the summary of what was built during the event and the disclosure of pre-existing code; the accuracy claim, citing T3.2's held-out numbers only.

**Done when:** a cold reader can build and run from the README; every checklist item about the repository is met.

---

### T8.2: Release APK
```yaml
requires:   [T5.6]
fixture-ok: no
size:       S · mid
owns:       tools/release.sh
status:     in-review
```
A signed release APK (keystore from the keyring, never committed) and the App Check debug token arrangement for judges, valid until judging ends.

**Done when:** the APK installs on a clean phone and gets verdicts; signing material appears in no file.

**From review-p5.** The Firebase client API key is in the release `BuildConfig`, which is normal for a client key: restrict it in the console to the package and the release signing certificate (the user does this). Play Integrity cannot be tested off Google Play, so prove App Check with the release build here.

**Notes (T8.2).** `tools/release.sh` is the only source change. The signed APK is Gradle build output; no signing material is in the tree.

- **What the script does.** Resolves the repository root from its own path. Finds JDK 21 (`$JAVA_HOME`, else `~/.local/opt/jdk-temurin-21`) and an SDK with `platforms/android-36` (`$ANDROID_HOME`, `$ANDROID_SDK_ROOT`, else `~/Android/Sdk`), then the newest `build-tools` holding `apksigner`, `zipalign` and `aapt2`; a missing prerequisite fails, never skips. Rebuilds `ffi/dist/android/jniLibs/arm64-v8a/libclarity_ffi.so` with `tools/build-android-lib.sh` when it is absent or older than its sources. Runs `:app:assembleRelease` `--offline` first, with one online retry only when the Gradle cache is cold. Decodes the keyring entry `service android-keystore account clarity` (a JSON object: `format`, `alias`, `base64`, `password`) into a `mktemp -d` directory outside the tree (`umask 077`, mode 600, removed by an EXIT trap); the password goes to `apksigner` through `--ks-pass env:...` and `--key-pass env:...`, never a command line. zipaligns (`-f -p 4`, then checks the 16 KB page alignment and realigns when the `.so` is off a 16 KB boundary), signs with alias `clarity`, verifies with `apksigner verify --verbose --print-certs`, and prints the path, size, package, version, minSdk/targetSdk and certificate SHA-1/SHA-256. `--help` documents all of it.
- **Full run (this worktree).** `tools/release.sh` completed and printed `Verifies`, v2 `true`, v3 `true`, v1 `false`, one signer, `Signer #1 certificate DN: CN=Clarity, O=Clarity, C=IN`. APK: `android/app/build/outputs/apk/release/clarity-release.apk`, 18,778,003 bytes; `aapt2 dump badging`: `package: name='app.clarity.android' versionCode='1' versionName='0.1.0'`, `minSdkVersion:'26'`, `targetSdkVersion:'36'`. Certificate SHA-1 `65:07:F1:9E:5B:C6:2C:EC:9B:4E:8E:81:D1:53:15:8A:6E:78:1A:A6` (API-key form; `apksigner` prints it as `6507f19e5bc62cec9b4e8e81d153158a6e781aa6`), SHA-256 `1b5237cc3a0b3203b8f8d1b7927694ca1e48d0aa0c21fbd350ecf4ca1fe56001`.
- **Rebuilt on the final tree.** After the T5.4 Pixel landing (`69946f8`) the branch was rebased and `tools/release.sh` was run again: the signed APK is 18,835,347 bytes, the same `app.clarity.android` 0.1.0 (versionCode 1), minSdk 26/targetSdk 36 and the same signing certificate (SHA-1 `6507f19e…`, SHA-256 `1b5237cc…`); `apksigner verify --print-certs` passes independently. The APK now carries T5.4's verdict screen. The install/verdict evidence above is from the earlier run and was not repeated on a device.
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

**Done when:** submitted, and the repository, video, APK and debug token are confirmed working through the end of judging.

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
owns:       android/app/src/main/java/**/telemetry/, tools/visits.sh, docs/telemetry.md
status:     not-started
```
**User request:** a way to see whether judges actually looked. Separate from the engine and the brain. Counts only, no personal data and no device identifiers:
- **App opens of the judges' build:** a per-day open counter written to Firestore through App Check (or Firebase Analytics with identifiers and ad collection off), from the release build only, so test runs don't count.
- **APK downloads:** the release asset's download count (GitHub releases API).
- **Repository traffic:** views and clones (GitHub traffic API). GitHub keeps only 14 days, so `tools/visits.sh` snapshots them into a local file on each run.
- **Video views:** read from YouTube Studio by the user.

`docs/telemetry.md` says what is counted and what is not; the README's privacy note matches it.

**Done when:** opening the release build increments the counter and a debug build does not; `tools/visits.sh` prints downloads and traffic and keeps a snapshot; nothing collected identifies a person or device.

---

### T8.8: Live Pixel test of the release build ★
```yaml
requires:   [T8.2, T5.4, T5.3e]
fixture-ok: no
size:       S · mid
owns:       dev-diary/PHASE-8-ship.md (this task's notes only)
status:     claimed:fable-t88@fable-a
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


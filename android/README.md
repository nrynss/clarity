# Clarity Android app

Kotlin, package `app.clarity.android`, Gradle Kotlin DSL with a version catalog
(`gradle/libs.versions.toml`, every version exact). Started as the T5.1 scaffold (the core
bridge, Firebase, App Check and Remote Config); T5.2 to T5.6 built it into the full app:
share-sheet, OCR, paste and post-call intake, the hybrid on-device + cloud model call, the
verdict screen, the personal allowlist, Remote Config definitions delivery and a durable local
report store. The start-up checks still run on the home screen (review-p5b).

## What you need

| Thing | Where it is looked for |
|---|---|
| JDK 21 | `$JAVA_HOME`, else `~/.local/opt/jdk-temurin-21` (not on PATH on this machine) |
| Android SDK with `platforms/android-36` and build-tools | `$ANDROID_HOME` / `$ANDROID_SDK_ROOT`, else `~/Android/Sdk` |
| The core library | `ffi/dist/android/jniLibs/arm64-v8a/libclarity_ffi.so`, built by `tools/build-android-lib.sh` (needs cargo-ndk 4.1.2, NDK r30 and the `aarch64-linux-android` target; see `ffi/README.md`) |
| The Firebase client config | outside the repository, see below |
| The App Check debug secret | the keyring, see below |

Gradle itself is the pinned wrapper (`gradlew`, Gradle 9.9.1, distribution sha256 in
`gradle/wrapper/gradle-wrapper.properties`). AGP 9.5.1, Kotlin 2.4.21, Firebase BoM 35.2.0,
`firebase-ai-ondevice` 16.0.0-beta08 (outside the BoM), JNA 5.17.0 as `@aar`.
`minSdk` 26, `targetSdk` and `compileSdk` 36.

## Build and test

```sh
tools/build-android-lib.sh        # once, and after any change to core/ or ffi/
export JAVA_HOME=~/.local/opt/jdk-temurin-21 ANDROID_HOME=~/Android/Sdk
cd android
./gradlew :app:assembleDebug :app:testDebugUnitTest
```

`./tools/check.sh` runs the same two Gradle tasks (see "The gate" below). The APK lands in
`app/build/outputs/apk/debug/`. `:app:assembleRelease` builds too (unsigned; R8 on, with the
keep rules in `app/proguard-rules.pro`).

The app compiles the committed bindings in `ffi/kotlin/` in place (a source directory in
`app/build.gradle.kts`) and takes its `.so` from `ffi/dist/android/`; neither is copied into
`android/`. (An earlier scaffold copied the bindings with one identifier renamed, to work
around uniffi's `val message` clash with `Throwable.message`; T4.2 renamed the field to
`detail` in `ffi/src/lib.rs`, and that step is gone.)

## The Firebase client config stays outside the repository

The Firebase client config file (the one the Google services plugin reads) is never copied
into the tree; the gate fails on its name and on its content. `app/build.gradle.kts` reads it at
build time from, first match wins:

1. `-Pclarity.firebaseConfig=/path`
2. `CLARITY_FIREBASE_CONFIG=/path`
3. `~/.config/clarity/google-services.json`

and turns the five values the app needs (API key, application id, project id, project number,
storage bucket) into `BuildConfig` fields. At run time `FirebaseBootstrap` builds
`FirebaseOptions` from them and initialises the default app by hand. The Google services Gradle
plugin is not used. Without the file the fields are empty, the app builds and starts, and says
"no client values in this build" instead of initialising Firebase. The application id is
selected by package name from the file; no project id is written anywhere in this repository.

## App Check

- **Release:** Play Integrity (`firebase-appcheck-playintegrity`). Needs the project linked in
  the Play Console and, by default, a Play-recognised install
  (`dev-diary/research/firebase.md` section 5). Not testable off Google Play.
- **Debug:** the debug provider (`debugImplementation` only, so it is not in a release build).
  The secret registered in the console is in the keyring
  (`service firebase-appcheck-debug account clarity`). It is never in the build: not in
  BuildConfig, resources, `local.properties` or any file in the tree. Hand it to the installed
  debug app from the keyring over adb stdin (nothing on a command line, nothing logged):

```sh
adb install -r app/build/outputs/apk/debug/app-debug.apk
secret-tool lookup service firebase-appcheck-debug account clarity |
  adb exec-in run-as app.clarity.android sh -c 'mkdir -p files && cat > files/dev-secret'
adb shell am force-stop app.clarity.android
adb shell am start -n app.clarity.android/.MainActivity
```

On start the debug build's `DevSecretHandoff` moves `files/dev-secret` into the provider's own
SharedPreferences store and deletes the file. That store is the SDK's persistence layer; its
name and key were read from the 20.1.0 artifact, not from the documentation, so a Firebase
update can move them (the symptom is `FAIL app-check ... 403` in logcat). The handoff is
needed once per install (the store survives app restarts, not an uninstall or clearing the
app's data).

`run-as` works only on debuggable builds, so this cannot be done to a release build.

## Checking it on a device

```sh
adb logcat -s ClarityBoot:V
```

The app writes one line per check, statuses and lengths only, never a token or a key:

```
PASS core-bridge: floor=ASK final=ASK redacted_len=143
PASS firebase-init: default app initialised
PASS app-check: token fetched provider=debug length=...
PASS remote-config: fetch ok activated=... status=-1 definitions_version=0 pack_len=0
```

(`status=-1` is `LAST_FETCH_STATUS_SUCCESS`.) The AI Logic probe, only when asked:
`adb shell am start -n app.clarity.android/.MainActivity --ez ai_probe true` builds the hybrid
model and checks the on-device model without sending a prompt (T5.3), and logs
`PASS/FAIL ai-logic` plus a `PREPARE` line under `ClarityModel` (`status=AVAILABLE warmed-up`
when Gemini Nano is ready). Both name the on-device option asked for, the model timeout and the
base model AICore reports (`getBaseModelName()`), so a run names the model it used:

```
CHECK option=PREVIEW_FAST status=AVAILABLE model=nano-v4-fast
CHECK option=STABLE status=AVAILABLE model=nano-v3
CHECK first=nano-v4-fast setting=AUTO timeout_ms=300000 fast_status=AVAILABLE fast_model=nano-v4-fast stable_status=AVAILABLE stable_model=nano-v3
PREPARE on-device first=nano-v4-fast ... first_state=warmed-up stable=available
```

`CHECK` is logged before the warm-up or download, which offline may never end. On the Pixel 9
Pro enrolled in the preview (T5.3d), `STABLE` named `nano-v3`, `PREVIEW` named `nano-v4-full`
with `status=DOWNLOADING`, and `PREVIEW_FAST` named `nano-v4-fast`, `AVAILABLE`.

### Nano 4, Nano 3 and the debug build's model settings (T5.3d, T5.3e)

Gemini Nano 4 is a preview model: a phone gets it only when its owner enrols in the AICore
Developer Preview (`dev-diary/research/firebase.md` section 4), and the app gets it only by
asking for the `PREVIEW` (Nano 4 "Full") or `PREVIEW_FAST` option; the SDK's stable option gives
Nano 3 or 2. The app uses both (T5.3e). At start-up (`prepare`) it checks Nano 4 Fast and the
stable model and, per phone, asks Nano 4 Fast first when it is `AVAILABLE`, else the stable
model. Nano 4's first try is `ONLY_ON_DEVICE`: if core rejects its answer, or it fails or times
out on the device, the message is asked once more of the stable model, and only if that fails
on the device does the SDK fall back to the cloud. So a bad Nano 4 answer costs time but no money. The
whole message shares one timeout, with a share kept back for the retry
(`ModelStage.RETRY_RESERVE_MILLIS`). The two builds differ only in the timeout:

| | release | debug |
|---|---|---|
| whole-message timeout | 90 s (`ModelStage.DEFAULT_TIMEOUT_MILLIS`, measured: see the T5.3e notes) | 300 s |
| first on-device model | `AUTO` | `AUTO` |

The debug values are in `src/debug/.../model/DebugModelSettings.kt`, installed at process start
and logged as `SETTINGS option=... timeout_ms=...` under `ClarityModel`. The 300 s lets a phone
that runs the preview model on its CPU (the Pixel 9 is not on the Nano 4 accelerator list)
finish an answer, so its `ms` can be measured; a case that still times out logs
`outcome=NO_ANSWER failure=Timeout`. For a same-phone comparison, a debug install can pick the
first model (`AUTO`, `STABLE` for the stable model alone, `PREVIEW`, `PREVIEW_FAST`) without a
rebuild; the choice lasts until the file is removed:

```sh
printf STABLE | adb exec-in run-as app.clarity.android sh -c 'mkdir -p files && cat > files/model-option'
adb shell am force-stop app.clarity.android
adb shell am start -n app.clarity.android/.MainActivity --ez ai_probe true
adb exec-out run-as app.clarity.android rm -f files/model-option   # back to AUTO
```

### The verdict call on a phone with Gemini Nano

Each message the engine routes to the model logs one `MODEL` line under `ClarityModel`, with
no message or answer text:

```
MODEL stage=NEEDS_MODEL floor=ASK final=FAKE path=ON_DEVICE outcome=ACCEPTED model=nano-v4-fast rejection=- failure=- ms=4924 stable_retry=no tokens=-
```

`model=` names the model that answered (`nano-v4-fast`, `nano-v4-full`, `nano-v3`, `cloud`, or `-`
when none did). After a stable retry the line adds what the first try came to:
`stable_retry=yes first_model=nano-v4-fast first_outcome=REJECTED first_rejection=MALFORMED
first_failure=- first_ms=18000`. Cloud calls are the lines with `path=CLOUD`, each with its
`cost_usd`.

Every path calls `generateContent`, and the model's raw text goes to core as it came (T5.3c).
Nano's text wraps the verdict object in a Markdown fence, closed or not, which core accepts
(`docs/verdict.md`, "The wrapper"); prose around the object, two objects and broken JSON are
`MALFORMED`. The prompt and
the answer check use the live definitions pack (`Definitions.current`), so an answer naming a
family that pack does not hold is `UNKNOWN_FAMILY`.

With several devices attached, give every `adb` command `-s <serial>`. On CPU-only Nano 4 an
answer can take a while: wait for the `MODEL` line up to the 300 s timeout plus a margin, and
share one message at a time.

To try it offline: the phone's owner turns on airplane mode with Wi-Fi off; check
`adb shell dumpsys connectivity | grep 'Active default network'` says `none` and
`adb shell ping -c1 -W2 8.8.8.8` fails (online, an on-device failure falls back to the paid cloud model); then share
a test message:

```sh
adb logcat -c
adb shell "am start -a android.intent.action.SEND -t text/plain \
  -n app.clarity.android/.intake.IntakeActivity --es android.intent.extra.TEXT '<text>'"
adb logcat -d -s ClarityModel:V
```

### A check the app leaves mid-call (T5.10)

Android blocks a backgrounded app's network, AICore refuses its inference and the cached-app
freezer can stop the process mid-call, so a check only calls the model while the screen
showing it (the verdict screen or the helper's bubble) is in the foreground:

- When that screen leaves the foreground (HOME, another app, a collapsed bubble; a rotation does
  not count), a check that is checking has its model call cancelled. A check still reading
  finishes only if it needs no model: the signature scan's answer stands as it is, and the model
  stage starts no call while the app is away.
- When the screen is back, the check runs again from the start under the same run number, so it
  shows "Checking…" again and then its verdict, never a stale timeout.
- A timeout or failure that happened while the app was away is not a model failure: no `MODEL`
  line, no failure recorded, no back-off.
- For the helper's daily cap, a cancelled call that may have reached the cloud counts once; the
  re-run counts its own call.

The `ClarityVerdict` log shows it:

```
VERDICT run=3 paused reason=background model_call=cancelled
VERDICT run=3 rerun reason=returned
```

Other `paused`/`rerun` reasons are `before-first` and `before-retry` (the stage refused to call
while away), `timeout-while-away` and `failure-while-away`.

### The raw-answer capture (debug builds only)

A debug build can write the next model reply, exactly as core receives it, to the app's private
files, never to logcat (`src/debug/.../model/RawAnswerCapture.kt`). It is armed per message with
a test-set id, and only test-set messages may be captured:

```sh
printf en-015 | adb exec-in run-as app.clarity.android sh -c 'mkdir -p files/capture && cat > files/capture/arm'
# share en-015's text as above, then:
adb exec-out run-as app.clarity.android cat files/capture/en-015.txt    # the reply
adb exec-out run-as app.clarity.android cat files/capture/en-015.meta   # path, length, tokens
adb exec-out run-as app.clarity.android rm -rf files/capture            # always, afterwards
```

One reply disarms it; an unarmed reply is never written. Keep captured text out of commits,
logs and reports: the reply can echo the message.

An emulator works: an API 36 `google_apis` x86_64 image reports `arm64-v8a` in
`ro.product.cpu.abilist` (ARM translation), so the arm64-only `.so` loads on it. It has no
AICore, so it stands in for a phone without Gemini Nano (cloud path), not for one with it.

## The helper: warnings from message notifications (T5.7)

With the user's notification access, `helper/HelperListener` (a `NotificationListenerService`)
checks each new message notification and warns when the message looks like a scam. It never
reads the SMS store and asks for no SMS permission.

- **Turning it on.** The home screen's "Warn me about scam messages" section explains it in plain
  words. Its switch opens Android's notification access page at Clarity's own entry, then, on
  Android 13+, asks to post notifications. Off is one tap: the listener reads nothing more (it
  returns before touching a notification and asks the system to unbind it), the check in
  progress is cancelled and warnings held in memory are dropped. A sideloaded APK may meet
  Android's "Restricted setting" on the access page; then App info, the three-dot menu, "Allow
  restricted settings".
- **What it reads.** A notification of category `MESSAGE` or with a `MessagingStyle`, not a group
  summary, not Clarity's own, from an app left on in the section's list (every messaging app is
  on by default: the phone's SMS apps from the start, a chat app from its first message
  notification). It takes the newest message someone else sent and its sender, and checks it
  with `IntakePipeline.typed` to `TextEngine.check`, the sender as the From: the path a shared
  message takes, so the allowlist, the safety invariant and the verdict contract are unchanged.
  One check per message: a SHA-256 of the app, sender and text, in memory only.
- **Scan only, automatically; the model on the user's tap.** The listener runs the scan and
  never asks the model on its own. A settled FAKE posts a high-priority warning naming the
  family (no bubble). A settled ASK posts a normal notification. A message with warning signs
  that needs the model (floor ASK) is offered as an Android bubble, "Check this message for
  scams?" (a conversation notification on a long-lived dynamic shortcut with `BubbleMetadata`,
  Android 11+, no permission). Expanding it opens `HelperBubbleActivity` inside the bubble, a
  foreground activity, which runs the same `VerdictSession` check and shows the verdict there,
  with "Open in Clarity" for the full screen. Dismissing the bubble runs nothing. A message with
  no warning signs (floor REAL, including a trusted sender's plain message) gets nothing.
- **Where bubbles are off.** Bubbles count as on only with "All conversations can bubble" for
  Clarity and phone-wide bubbles on (a new app starts at "Nothing can bubble" on the API 36
  emulator; on the Pixel 9 Pro, phone-wide bubbles were off too); otherwise the same
  message gets the quiet "Tap to check this message", whose tap runs the check in the
  foreground. The home screen then says so, with "Let Clarity ask in a bubble", which opens
  Clarity's bubble setting.
- **Cost.** Only a check the user starts can reach the paid cloud model (about US$0.004 a call
  at list). `CloudCap.MAX_BUBBLE_CLOUD_CHECKS_PER_DAY` is 10 a day, counted on the safe side
  (any asked model that did not answer on the phone counts, and a call cancelled because the
  bubble was collapsed counts once); past it, an expanded bubble waits
  for "Check anyway" before it checks.
- **Privacy.** No warning shows the message; the lock screen shows only "Unlock to see which
  message". The message and its verdict are held in memory for the tap or the bubble (the last
  20) and never written; a bubble's shortcut has a generic label and carries only an id. The settings file holds the switch, the apps turned off, the messaging apps seen
  (package names) and the cap's day and count. The `ClarityHelper` log line has stages,
  verdicts, the warning and timings; never text, a sender or an app.

```sh
adb logcat -s ClarityHelper ClarityModel
# a test notification from the shell, in messaging style, invented sender and text:
adb shell "cmd notification post -S messaging --conversation 'Mira Example' \
  --message 'Mira Example:Your parcel is held. Pay the fee at http://parcel.example' t57 'New message'"
```

## Remote Config

Two parameters, defaults in `RemoteConfigKeys`: `definitions_pack` (the whole definitions pack
as one JSON string; empty means keep the bundled pack) and `definitions_version` (a number). The
minimum fetch interval is 0 in debug and 12 hours in release. `RemoteConfigGateway.fetch` does
`fetchAndActivate`; T5.6 reads the pack through the core and decides whether to use it.

## The gate

`tools/check.sh` has an Android section (after `cargo test`, before the secret scan). It builds
the debug app and runs the unit tests when a JDK 21 and an SDK with `platforms/android-36` are
found, and otherwise prints `android: skipped (...)` and passes. `CLARITY_ANDROID=required`
turns a skip into a failure (for a CI machine that has the SDK); `CLARITY_ANDROID=skip` skips on
purpose. It runs Gradle `--offline` first, so a warm `~/.gradle` needs no network; a cold cache
with network gets one online retry, and a cold cache without network skips. The skip rules and
the lookup order are in the comment above `android_section`.

## Layout

```
app/src/main    ClarityApp (Firebase + App Check + definitions), MainActivity (home screen),
                BootChecks, CoreBridge, FirebaseBootstrap, RemoteConfigGateway/Keys, AiLogicProbe,
                intake/ (share target, OCR, paste, debrief), model/ (Firebase AI Logic hybrid call),
                verdict/ (verdict screen), report/ (local report store),
                helper/ (notification warnings: listener, rules, home screen section),
                allowlist/ (personal senders, contacts, trusted contact),
                definitions/ (bundled pack + Remote Config delivery)
app/src/debug   AppAttestation (debug provider), DevSecretHandoff,
                model/DebugModelSettings, model/RawAnswerCapture
app/src/release AppAttestation (Play Integrity)
app/src/test    JVM unit tests
```

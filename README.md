# Clarity

**A scam check for your phone.** Share a suspicious message with Clarity and it
answers **REAL**, **FAKE** or **ASK SOMEONE**. A deterministic Rust engine on
the phone checks every message first and settles what it can. Only the rest
goes to **Gemini Nano on the device** through **Firebase AI Logic**, with a
cloud model as the fallback. New scam families are learnt in the cloud, by a hosted
service we call the brain, and reach every phone as small definition files
through Remote Config.

Our entry for #BuildHybridAI 2026. Platform: Android. Licence: Apache-2.0.

## Where hybrid inference happens

![A message's path: on the phone, the signature scan (0 s, free), then Gemini Nano 4 Fast (about 15 s, free), then one Nano 3 retry (about 30 s, free); the cloud model gemini-4-hydrogen only when the phone cannot answer (about 4.7 s on a phone with no on-device model, US$0.0047). clarity-core checks every answer. The brain, above, sends definitions through Remote Config and is never on the phone path.](docs/img/hybrid.svg)

Every message takes the cheapest path that can answer it: a message the
engine settles never reaches a model, and the cloud model is asked only when
the phone's own model cannot answer.

```text
 PHONE, every message                                            CLOUD
 ┌──────────────────────────────────────────────────────┐
 │ 1. Intake: share sheet, paste, screenshot (on-device │
 │    OCR) or a typed post-call note                    │
 │ 2. clarity-core (Rust, offline): signature scan      │
 │    against the definitions, allowlist, risk signals  │
 │      settled? ── yes ──► verdict, no model call      │
 │      no: the residue goes to the model               │
 │ 3. Firebase AI Logic, ON THE DEVICE (AICore):        │
 │      Gemini Nano 4 Fast                              │
 │        └ answer rejected or failed ──► Nano 3, once  │
 │ 4. Firebase AI Logic, CLOUD FALLBACK, only when the  │
 │    device has no model or the retry fails on it ─────┼──► gemini-4-hydrogen
 │ 5. clarity-core checks the answer and applies the    │     (redacted prompt)
 │    safety invariant ──► final verdict                │
 └──────────────────────────────────────────────────────┘
              ▲ definitions vN, through Remote Config
              │
 BRAIN, a hosted Cloud Run job, per batch, never per message:
   consented, redacted reports (Firestore) ──► triage (gemini-4-hydrogen)
   ──► the distiller writes new families ──► clarity-core gate ──► Remote Config
```

| Step | Model | Where it runs | Cost | Time on our test phone |
|---|---|---|---|---|
| Signature scan, allowlist, invariant | none (Rust, `clarity-core`) | phone, offline | free | 0 s |
| First model try | Gemini Nano 4 Fast (`PREVIEW_FAST`, `ONLY_ON_DEVICE`) | phone, through Firebase AI Logic | free | about 15 s |
| Retry after a rejected or failed Nano 4 answer | the stable Nano model (`STABLE`, `PREFER_ON_DEVICE`): Gemini Nano 3 on our test phone, Nano 3 or 2 elsewhere | phone, through Firebase AI Logic | free | about 30 s for the whole message |
| Cloud fallback | `gemini-4-hydrogen`, thinking `LOW` | cloud, through Firebase AI Logic (Vertex AI backend, `global`) | US$0.004688 for the one measured call, at list price | about 4.7 s for the whole message, on a phone with no on-device model |
| Learning new scam families | triage: `gemini-4-hydrogen`; distil: `gemini-4-carbon` | cloud, the brain (Cloud Run job) | one guarded call each per run, under `CLARITY_BRAIN_MAX_USD_PER_RUN` | per batch, never on the phone path |

The times are from the signed release build on a Pixel 9 Pro, where Nano 4
Fast runs on the CPU. The 30 s includes a first Nano 4 try that failed. The
cloud time is from the same build on a Pixel 7 Pro, which has no on-device
model, so the message went straight to the cloud. Across 20 test messages on
the Pixel 9 Pro, a debug build saw Nano 4 Fast accepted on 16 first tries (median 23.0 s
and max 41.9 s over those 16), and Nano 3 accepted all 4 retries. Nano 4 is a preview model: a
phone gets it only when its owner enrols in the AICore Developer Preview.
Without it the app asks the phone's stable Nano model first; without any
on-device model it goes to the cloud.

![The learning loop: a phone reports a scam it did not know, consented and redacted; Firestore holds it; the brain triages it, gemini-4-carbon writes families, the gate checks them and removed families are blocked; Remote Config publishes v2 with v1 kept for rollback; every phone scans with v2.](docs/img/loop.svg)

We ran the learning loop live. A phone reported a scam its definitions
did not know; the brain triaged it, had `gemini-4-carbon` write the families,
gated them and published **definitions v2** (36 families) through Remote
Config, with v1 kept for one-step rollback. On the test phone the same
message went from **FAKE by the on-device model in 35.5 s** (v1) to **FAKE by
the signature scan in 50 ms, no model asked** (v2). v2 passed the gate with
every required family present, no REAL message called FAKE and recall no
lower than v1. The brain's two earlier live runs, before its merge fix, were
refused by the gate and published nothing. Evidence: `lab/runs/t6.6/loop/`.

![The same scam on one phone: 35.5 s to FAKE by the on-device model under definitions v1, 50 ms to FAKE by the signature scan under v2, with no model asked, drawn to scale.](docs/img/before-after.svg)

Where it is in the code:

- The hybrid call: `android/app/src/main/java/app/clarity/android/model/`.
  `HybridVerdictModel.kt` builds the Firebase AI Logic models
  (`Firebase.ai(...).generativeModel(..., onDeviceConfig = ...)`) and calls
  `generateContent`; `ModelConfig.kt` holds the inference modes and the cloud
  model; `ModelStage.kt` runs first try, retry and timeout.
- The decision before and after the model: `core/src/engine.rs` (routing),
  `core/src/invariant.rs` (the safety invariant), `core/src/prompt.rs` (the
  prompt, built from the definitions), `core/src/model_verdict.rs` (the answer
  check). Kotlin reaches the core through `ffi/` (uniffi).
- The brain: `brain/`, documented in [`docs/brain.md`](docs/brain.md).

Rust decides what to ask the model and whether to trust the answer; Kotlin
makes the call.

## The three verdicts

| Verdict | When | What the app offers |
|---|---|---|
| **REAL** | An allowlisted sender (a bank or utility header, or one of your contacts) whose message the model does not raise; or an unknown message the model checked and did not flag. Nothing else. | nothing to do |
| **FAKE** | A definition matched with a medium- or high-severity family (a low-severity match goes to the model), or the model found a scam. A matched family is named and explained. | report it |
| **ASK SOMEONE** | Unsure. Treated as suspicious. | forward it in one tap to the person you chose to ask |

**The safety invariant.** Anything asking for money, an OTP, credentials or
urgency can never be REAL, whatever the model says. The model can only move a
verdict towards suspicion, never towards safe, so a small model's mistake
fails safe. This lives in one tested function, `invariant::enforce` in
`core/src/invariant.rs`, used by the lab, the brain and the phone.

## How accurate it is

Measured on a held-out slice of 60 synthetic English messages (20 REAL, 20
FAKE, 20 ASK), scored once, at the end, with the final verdict prompt, on the
app's cloud model. The prompt was tuned on the English tuning slice of the
test set, which does not include these 60. The on-device models were not
scored on this slice.

| Held-out run | Model | REAL kept REAL | FAKE caught | ASK messages |
|---|---|---|---|---|
| T3.2a (the app's cloud model) | `gemini-4-hydrogen` | 20 of 20 | 20 of 20 | 13 ASK, 5 FAKE, 2 REAL |

No REAL message was called FAKE. Every message is invented: no
real numbers, names or brands. The full record, with each prompt hash and
confusion matrix, is in
[`dev-diary/research/tuning.md`](dev-diary/research/tuning.md).

## Try it

- **Demo video:** https://www.youtube.com/watch?v=2hPpMazed9M
- **Release APK:** https://github.com/nrynss/clarity/releases/latest/download/clarity-release.apk (the latest release)
- **Website:** https://clarity.nryn.dev

Install the APK on an Android phone (Android 8.0 or later; the native library
is `arm64-v8a`). No login is needed. Share a message to Clarity from any
messaging app, or open the app and paste one. The signature scan works
offline on any phone. The model path needs Gemini Nano on the phone, or a
network connection for the cloud fallback. App Check enforcement is relaxed
for the judging window, so a sideloaded build can reach the cloud fallback.

The website runs the same Rust engine's signature scan in your browser,
compiled to WebAssembly, with no install and no model: a quick way to try
the first stage before installing the app.

### Where Firebase AI Logic and App Check are in the code

- **The hybrid call:**
  [`android/app/src/main/java/app/clarity/android/model/HybridVerdictModel.kt`](android/app/src/main/java/app/clarity/android/model/HybridVerdictModel.kt)
  builds the model with `Firebase.ai(...).generativeModel(...)` and an
  `InferenceMode` (`ONLY_ON_DEVICE` for Gemini Nano 4 Fast,
  `PREFER_ON_DEVICE` for the retry and the cloud fallback), and calls
  `generateContent` at run time. The model names and location are in
  [`ModelConfig.kt`](android/app/src/main/java/app/clarity/android/model/ModelConfig.kt);
  on-device availability and preparation are in
  [`OnDeviceCheck.kt`](android/app/src/main/java/app/clarity/android/model/OnDeviceCheck.kt).
- **App Check:** installed at start-up in
  [`ClarityApp.kt`](android/app/src/main/java/app/clarity/android/ClarityApp.kt)
  through `AppAttestation.install`: Play Integrity in the release build
  ([`src/release/.../AppAttestation.kt`](android/app/src/release/java/app/clarity/android/AppAttestation.kt)),
  the debug provider in the debug build
  ([`src/debug/.../AppAttestation.kt`](android/app/src/debug/java/app/clarity/android/AppAttestation.kt)).
- **The SDKs:** `firebase-ai`, `firebase-ai-ondevice` and the App Check
  libraries are declared in
  [`android/gradle/libs.versions.toml`](android/gradle/libs.versions.toml).

## Build and run

Everything runs from the repository root. Nothing here spends money, deploys
or calls a model.

### What you need

| Tool | Version | Used for |
|---|---|---|
| Rust | pinned by `rust-toolchain.toml` (rustup installs it) | the core, lab, brain and FFI |
| JDK | 21, found at `$JAVA_HOME` | the Android build |
| Android SDK | `platforms/android-36` and build-tools, found at `$ANDROID_HOME` | the Android build |
| Android NDK | r30 (`30.0.16248370`) | the core library for the phone |
| cargo-ndk | 4.1.2 (`cargo install cargo-ndk --version 4.1.2`) | the core library for the phone |
| Rust target | `rustup target add aarch64-linux-android` | the core library for the phone |
| adb | the SDK's `platform-tools`, on `PATH` | installing the app on a device |

Gradle is the pinned wrapper in `android/`; it downloads its dependencies on
the first build. So does cargo for the Rust crates: the first build on a new
machine needs a network, and later builds do not.

### 1. The gate

```sh
export JAVA_HOME=/path/to/jdk-21 ANDROID_HOME=/path/to/android-sdk
./tools/check.sh
```

It runs `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test
--workspace`, the brain's deploy dry run, the Android debug build with its
unit tests, and a secret scan. It needs no credential. Export the two paths
first, as above: without a JDK 21 or an Android SDK it prints
`android: skipped (...)` and still passes, so the Android build and its unit
tests do not run; `CLARITY_ANDROID=required ./tools/check.sh` makes that a
failure.

### 2. The Android app

```sh
export JAVA_HOME=/path/to/jdk-21 ANDROID_HOME=/path/to/android-sdk
tools/build-android-lib.sh       # the core as libclarity_ffi.so, for arm64-v8a
cd android
./gradlew :app:assembleDebug :app:testDebugUnitTest
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

**Firebase needs your own project.** The app reads a Firebase client config
file at build time from `-Pclarity.firebaseConfig=/path` or
`CLARITY_FIREBASE_CONFIG=/path`. It is never copied into the repository.
Without it the app still builds and runs: the signature scan, the allowlist
and the invariant work, the start-up log says `no client values in this
build`, and no model is called. With it you also need, in the Firebase
console: Firebase AI Logic on the Vertex AI backend, App Check (a debug
token for a debug build, kept in your keyring; see
[`android/README.md`](android/README.md)), Remote Config, and Firestore with
`firestore.rules`. Google sign-in for allowlist sync is optional and off when
it is not configured. To switch it on: enable Google as a sign-in provider in
Firebase Authentication, register the app's SHA-1 certificate fingerprint,
use a client config that includes the OAuth client, and set the
`auth_web_client_id` string (empty in this repository) to your web client id
in a resource overlay you do not commit. The steps are under T5.5a in
[`dev-diary/PHASE-5-android.md`](dev-diary/PHASE-5-android.md).

The device steps (checking which Nano model a phone has, trying it offline,
reading the `MODEL` log line) are in [`android/README.md`](android/README.md).

### 3. The release APK

```sh
tools/release.sh
```

It builds, zipaligns, signs and verifies
`android/app/build/outputs/apk/release/clarity-release.apk`. **It needs a
signing key** in your keyring (`secret-tool`, `service android-keystore
account clarity`); `tools/release.sh --help` gives its format. Reading the
key needs `jq` or `python3`. Without a key, `./gradlew :app:assembleRelease`
in `android/` builds an unsigned APK.

The script takes the Firebase client config from `CLARITY_FIREBASE_CONFIG`
or `~/.config/clarity/google-services.json`, not from the Gradle property.
Without one it warns and builds an APK with no cloud path and no Remote
Config.

### 4. The brain

The brain is a Rust service deployed as a Cloud Run job. Its offline dry run
(recorded model answers, no network, no credential) and its deploy runbook
are in [`docs/brain.md`](docs/brain.md), "Running it" and "Deploying".
A deploy needs a Google Cloud project with billing, `gcloud`, and
Application Default Credentials; the project is read from
`CLARITY_GCP_PROJECT` and every other setting from `CLARITY_BRAIN_*`
variables. A live run calls a paid model under a per-run ceiling.

## Privacy

- **Nothing is read without you.** No SMS permission and no call audio. A
  message reaches Clarity only when you share, paste or type it.
- **The phone decides first.** A message the engine settles, or Nano answers,
  never leaves the phone. Only the rest goes to the cloud model, and only
  when the phone has no on-device model or its model fails.
- **Redaction before message text leaves the phone.** The model prompt is
  built by `clarity-core` from redacted text (OTP digits, account numbers
  and similar removed), on the device path and the cloud path alike.
- **Reports are sent only with consent.** "Report this scam" saves a redacted
  record on the phone and sends nothing. From an ASK verdict, or a FAKE no
  definition named, you can also submit the message to the brain: the
  consent screen shows the redacted text exactly as it will be sent, and
  nothing is written until you accept. The document holds the redacted text
  and a few labels; no sender, device id or account.
- **Allowlist sync is opt-in.** The allowlist lives on the phone. Only if you
  sign in with a Google account is it synced to Firestore under that account;
  signing in is the consent for those sender headers and contact numbers to
  leave the phone.

Counting judge visits, in the words of [`docs/telemetry.md`](docs/telemetry.md):

> **Privacy.** To see whether people looked at the entry, we count only aggregate opens of
> the release build, APK downloads and repository views/clones. For this counting we do not
> collect your messages, phone numbers, names, contacts, device or advertising identifiers,
> or any information about who you are; we never read your SMS. Video views are read by hand
> in YouTube Studio.

That page lists exactly what is counted and what is not.

## Built during the event

Everything in this repository was written during the event. The first
commit, `ba817fb`, holds the first drafts: the Cargo workspace, a first
`clarity-core` (definitions schema, signature scan, risk signals and the
safety invariant, allowlist, redaction, test-set evaluation), 140 synthetic
test messages, the product plan and the Apache-2.0 licence, about 1,900
lines of Rust. The task diary in [`dev-diary/`](dev-diary/) then records the
rest, task by task:

- the core finished and frozen: definitions schema and gate, risk signals,
  routing, redaction, the verdict contract and its answer check;
- the synthetic test set, now 392 labelled messages, with a held-out slice;
- the lab: definitions v1 (34 families) distilled in the cloud with
  `gemini-4-carbon`, and the verdict prompt tuned on cloud models over the
  English tuning slice;
- definitions v2 (36 families), written by the brain from a phone's report
  and published to phones (the learning loop);
- the uniffi bindings and the Android library;
- the Android app: intake (share sheet, OCR, paste, post-call note), the
  hybrid verdict call through Firebase AI Logic, the verdict screen, the
  personal allowlist with optional sync, the one-tap forward, consented
  reports, App Check, Remote Config delivery of definitions, and the release
  build;
- the brain: triage, distillation, the gate, auto-publish to Remote Config
  with one-command rollback, and its deploy as a Cloud Run job;
- judge-visit counting.

The repository now holds about 45,000 lines of Rust and Kotlin. It was built
with AI coding agents working from the task diary. Third-party libraries are
the dependencies declared in the Cargo manifests and in
`android/gradle/libs.versions.toml`.

## Repository layout

```text
core/          clarity-core: the deterministic engine and the safety invariant
ffi/           uniffi bindings and the Android library build
android/       the Kotlin app
brain/         the hosted brain service and its deploy (brain/deploy/)
lab/           the lab library and CLI: distillation, prompt tuning, cost guard
definitions/   the published definitions, vN.json
testset/       synthetic labelled messages
tools/         the gate, the Android library build, the release build
docs/          contracts and runbooks
dev-diary/     every task, its brief and its evidence
```

## Documentation

- [`docs/definitions.md`](docs/definitions.md): the definitions file and its gate
- [`docs/verdict.md`](docs/verdict.md): the model's answer, the prompt and its token budget
- [`docs/brain.md`](docs/brain.md): the brain, its configuration, deploy and rollback
- [`docs/telemetry.md`](docs/telemetry.md): what judge-visit counting records
- [`android/README.md`](android/README.md): the app, on a device
- [`docs/submission.md`](docs/submission.md): the submission text

## Licence

Apache-2.0. See [`LICENSE`](LICENSE).

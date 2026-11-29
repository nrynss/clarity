# Submission text

The Devpost fields for #BuildHybridAI 2026, ready to paste. It says what the
[README](../README.md) says; when one changes, change the other.

Placeholder still to fill before submitting:

- `{{VIDEO_URL}}`: the public demo video.

---

## Images to upload

The Devpost image gallery, in this order. Each PNG is a 2x render of the SVG
beside it in `docs/img/`.

1. `docs/img/hybrid.png`: where hybrid inference happens, with each step's
   time and cost.
2. `docs/img/loop.png`: the learning loop.
3. `docs/img/before-after.png`: the same scam under definitions v1 and v2.
4. `docs/img/verdicts.png`: the three verdicts and the safety rule.

## Project name

Clarity

## Elevator pitch

A scam check for your phone. A Rust engine checks every message on the
device; Gemini Nano, through Firebase AI Logic, reads what it cannot settle.
The cloud is the fallback, and it learns new scams.

## Platform

Android

## Links

- Repository: https://github.com/nrynss/clarity
- Website: https://clarity.nryn.dev
- Demo video: {{VIDEO_URL}}
- Release APK: https://github.com/nrynss/clarity/releases/download/v0.1.0/clarity-release.apk

## About the project

### What it does

Share a suspicious message with Clarity, or paste it, or type what a caller
asked for. It answers **REAL**, **FAKE** or **ASK SOMEONE**:

- **FAKE** names the scam family and explains it when the signature scan
  matched one, or says the model found the signs of a scam. You can report it.
- **ASK SOMEONE** means unsure, and is treated as suspicious. One tap
  forwards the message to the person you chose to ask.
- **REAL** only for a sender on your allowlist, or an unknown message the
  model checked and did not flag.

**The safety invariant.** Anything asking for money, an OTP, credentials or
urgency can never be REAL, whatever the model says. The model can only move
a verdict towards suspicion, never towards safe, so a small model's mistake
fails safe. It is one tested Rust function used on every path.

### How Firebase AI Logic is used: where hybrid inference happens

Each message takes the cheapest path that can answer it.

1. **Signature scan, on the phone, no model.** A deterministic Rust engine
   (`clarity-core`) checks the message against the current definitions, the
   personal allowlist and a risk-signal lexicon. A settled message never
   reaches a model: 0 s, free, offline.
2. **Gemini Nano on the device, through Firebase AI Logic.** The residue goes
   to Gemini Nano 4 Fast (`PREVIEW_FAST`, `ONLY_ON_DEVICE`). If core rejects
   its answer or it fails, the message is asked once more of the stable Nano
   model on the device (Nano 3 on our test phone, Nano 3 or 2 elsewhere). About 15 s, or about 30 s with the retry, on
   our test phone. Free, offline, and the message never leaves the phone.
3. **Cloud fallback, through Firebase AI Logic.** Only when the phone has no
   on-device model, or the retry fails on the device, does the SDK's
   `PREFER_ON_DEVICE` mode send the redacted prompt to `gemini-4-hydrogen`
   (Vertex AI backend, thinking `LOW`). About 4.7 s for the whole message in
   our test, on a phone with no on-device model, US$0.004688 for that call at
   list price.
4. **Core checks every answer.** The model's raw text goes back to
   `clarity-core`, which validates it against the verdict contract and
   applies the safety invariant. Kotlin never reads a verdict itself.
5. **The brain, in the cloud, never per message.** Consented, redacted
   reports go to Firestore. A hosted Cloud Run job triages them with
   `gemini-4-hydrogen`, has `gemini-4-carbon` write new scam families as
   definitions, runs them through the same core gate (no REAL message may
   become FAKE, recall may not drop), and auto-publishes a passing version
   through Remote Config, with one-command rollback.

Rust decides what to ask the model and whether to trust the answer; Kotlin
makes the call. The times are from the signed release build on a Pixel 9 Pro,
where Nano 4 Fast runs on the CPU; the cloud time is from the same build on a
Pixel 7 Pro, which has no on-device model.

Other Firebase products: **App Check** (Play Integrity in the release build),
**Remote Config** (definitions delivery), **Firestore** (consented
submissions; allowlist sync), **Authentication** (optional Google sign-in for
allowlist sync), and Analytics for one parameterless app-open count.

### Why it matters

Scam messages ask for money, codes or haste, and they change faster than a
fixed filter. A big model on every message is slow, costly and sends private
text away. Clarity keeps every message on the phone unless the phone cannot
decide it. The largest model, in the cloud, is called once per new scam
family, and what it writes reaches every phone at the same time.

### How accurate it is

On a held-out slice of 60 synthetic English messages (20 REAL, 20 FAKE, 20
ASK), scored once with the final prompt on the cloud model
`gemini-4-hydrogen`: 20 of 20 REAL kept REAL, 20 of 20 FAKE caught, and the
ASK messages came out 13 ASK, 5 FAKE and 2 REAL. No REAL message was called
FAKE. The prompt was tuned on the English tuning slice, which does not
include these 60. The on-device models were not scored on this slice. All
test messages are invented.

### How we built it

- **`clarity-core`** (Rust): definitions schema and gate, signature scan,
  allowlist and routing, risk signals, the safety invariant, redaction, the
  verdict prompt and the answer check. Pure and deterministic.
- **The lab** (Rust): distilled definitions v1 (34 families) with
  `gemini-4-carbon`, and tuned the verdict prompt on the English tuning
  slice of a synthetic test set that now holds 392 labelled messages.
- **`ffi/`**: uniffi bindings; the core runs on the phone as an `arm64-v8a`
  library.
- **The Android app** (Kotlin): share-sheet, paste, on-device OCR and
  post-call intake; the hybrid verdict call; the verdict screen; the personal
  allowlist; the one-tap forward; consented submission; App Check; Remote
  Config delivery.
- **The brain** (Rust, Cloud Run job): triage, distillation, the gate,
  publish and rollback, with a spend guard on every model call.
- **The learning loop, live**: a phone's consented report became
  definitions v2 (36 families) on every phone. The same scam went from FAKE by
  the on-device model in 35.5 s to FAKE by the signature scan in 50 ms.

### Challenges

- Nano 4 is a preview model and runs on the CPU on our phone. Some answers
  were malformed, so the app retries once on the stable Nano model on the
  device before the cloud is considered. A bad answer costs time but no money.
- A small model must never make a scam look safe. The safety invariant and
  the answer check live in Rust, outside the model, and are tested.
- The distiller's answers must pass the same gate as everything else. In the
  first two live brain runs the gate refused both answers; the brain now
  merges an answer over the published version and blocks families the team
  removed, and the next run passed and published v2.

### What's next

- Hindi and Malayalam: the test set already holds messages in both; the
  lexicon, definitions, prompt and app strings are next.

### Built during the event

Everything in the repository was written during the event. The first
commit, `ba817fb`, holds the first drafts: the Cargo workspace, a first
`clarity-core` (definitions schema, signature scan, risk signals and the
safety invariant, allowlist, redaction, test-set evaluation), 140 synthetic
test messages, the product plan and the Apache-2.0 licence, about 1,900
lines of Rust. The task diary in the repository's `dev-diary/` then records
the rest, task by task: the core finished and frozen, the test set grown
to 392 messages, the lab, the bindings, the whole Android app, the brain and
its deploy, and judge-visit counting, about 45,000 lines of Rust and Kotlin
in all. It was built with AI coding agents working from that diary.
Third-party libraries are the declared dependencies.

## Built with

Rust, Kotlin, Android, Firebase AI Logic, Gemini Nano, Firebase App Check,
Firebase Remote Config, Cloud Firestore, Firebase Authentication, Cloud Run,
Vertex AI, uniffi, ML Kit

## Testing instructions

1. Install the release APK (https://github.com/nrynss/clarity/releases/download/v0.1.0/clarity-release.apk) on an Android phone, Android 8.0 or
   later, `arm64-v8a`. No login is needed.
2. Share a suspicious text message to Clarity from any messaging app, or open
   Clarity and paste one. Use invented messages; do not share real personal
   data.
3. The signature scan works on any phone, offline. The model path needs
   Gemini Nano on the phone (Nano 4 needs the AICore Developer Preview), or a
   network connection for the cloud fallback. App Check enforcement is
   relaxed for the judging window, so the sideloaded build can reach the
   cloud.
4. To try the one-tap forward on an ASK SOMEONE answer, choose a contact
   first: on the home screen, open "Trusted senders and contacts" and tap
   "Choose who to ask". With no one chosen, the forward button opens that
   screen instead.
5. To build from source, follow the README's "Build and run".

# Clarity — product plan

Scam antivirus for your phone. Our entry for **#BuildHybridAI 2026** (Firebase AI Logic hybrid inference, Devpost). Event facts, rules, judging and the submission checklist live in the hackathon brief: `~/work/hackathons/firebase-hybrid-ai.md`. This file is the product and engineering plan.

**Hard dates (IST):** submissions close **Tue 1 Dec, 03:30**. Repo, video, APK and its cloud path must keep working until **17 Dec, 03:30** (end of judging). The published APK carries no App Check debug token: enforcement is relaxed for the judging window instead.

## The idea in one paragraph

The expensive cloud model (**`gemini-4-carbon`**) is the *lab*: it distils the scam landscape into small, versioned, diffable **definitions**. The phone is the *engine*: a deterministic Rust core applies those definitions to every message you share with it, and only the ambiguous residue goes to on-device **Gemini Nano 4** through Firebase AI Logic (cloud fallback where the phone has no Nano). Knowledge flows down; verdicts happen on the phone, offline, free, private. The device/cloud split is the product, not plumbing — that is our answer to judging criterion 4.

## Verdicts

Three-way, never binary:

| Verdict | Comes from | Action |
|---|---|---|
| **REAL** | An allowlisted sender (bank or utility header, short code, or personal contact) whose message the model does not raise, or an unknown message the model checked and did not flag — nothing else. Every allowlisted message is checked by the model; a model failure leaves the allowlist's REAL. An unknown message the model never checked is ASK | none |
| **FAKE** | A definition matched (named, explained in the user's language) | Block & report |
| **ASK SOMEONE** | Unsure; treated as suspicious | One tap forwards to a trusted contact |

**Safety invariant (the one rule that must never break):** anything asking for money, an OTP, credentials or urgency can never be REAL, whatever the model says. The model can only move a verdict *towards* suspicion, never towards safe. Small-model mistakes fail safe. This lives in one tested Rust function used by the lab, the phone and (optionally) the browser.

## Architecture

```
      BRAIN (hosted cloud service, runs per batch)          PHONE (every message, free)
 ┌───────────────────────────────────────────┐   ┌─────────────────────────────────────────┐
 │ scam reports / fleet submissions          │   │ share-sheet text / screenshot (ML Kit)  │
 │   → cheap triage (flash-lite)             │   │   → clarity-core: signature scan        │
 │   → gemini-4-carbon distils families      │   │       allowlist · safety invariant      │
 │   → clarity-core validates + regresses    │   │   → residue? Firebase AI Logic          │
 │   → definitions vN (JSON) ──Remote Config─┼──►│       Nano 4 on device / cloud fallback │
 └───────────────────────────────────────────┘   │   → clarity-core checks the verdict     │
                                                 └─────────────────────────────────────────┘
```

### Split of responsibilities

| Layer | Language | Owns |
|---|---|---|
| `core/` (`clarity-core`) | Rust | Definitions schema + loader, pattern compilation, signature scan, allowlist match, safety invariant, redaction, prompt assembly for the model stage, verdict JSON validation. Pure, deterministic, no network, no platform code. |
| `lab/` (`clarity-lab`) | Rust library + CLI | Calls Carbon on Vertex (ADC), structured output against the schema, validation via `clarity-core`, regression against the test set, versioning. The CLI wrote definitions v1; the library is the brain's engine. |
| `brain/` | Rust service | **The brain: a hosted cloud service** (the cloud is the brain; the phone applies what it sends). Picks up redacted submissions from Firestore, triages and clusters them, distils new families with the configured model, runs the `clarity-core` gate, and **auto-publishes** a passing version to Remote Config, keeping the previous version for one-command rollback. Built and proven on the lab account, redeployed to the personal account at the cutover. Not set-and-forget: it is watched, and rolled back if a version misbehaves. |
| `ffi/` | Rust (uniffi) | Kotlin bindings; Android `arm64-v8a` `.so` via the NDK. |
| `android/` | Kotlin | UI, share-sheet intake, ML Kit OCR, **Firebase AI Logic calls** (the rules require it imported and called at runtime), App Check (Play Integrity in the release build; a debug token for debug builds only, never in the published APK), Remote Config fetch, Firestore, trusted-contact forward. |
| `web/` (optional) | WASM + JS | Thin Chrome-extension surface on the same core and definitions; answers "multi-platform preferred". Decide by ~18 Nov. |

Rule of thumb: **Rust decides what to ask the model and whether to trust the answer; Kotlin makes the call.**

## Definitions

- One JSON object per pattern family: `id`, human `name`, `phrases` / `regex`, `sender_patterns`, `impersonates`, `action`, `severity`, explanations per language (`en`, `hi`, `ml`).
- Budget: **~40 active families, a few thousand tokens total** — small enough to inject into a Nano prompt. Carbon's job is ruthless compression into a stable instruction set.
- Versioned and diffable (`definitions/vN.json` committed to this repo), shipped through **Remote Config** (version pointer + pack in Firestore if the payload limit bites).
- Lab gate before any version ships: schema-valid, every regex compiles, no PII / real numbers / real brand marks, within the token budget, zero REAL-set false FAKEs, and recall on the FAKE set no worse than the previous version.

## Carbon: cost discipline

`gemini-4-carbon` is the expensive model; it is used only to write definitions.

- **Never per message.** Never on the phone path.
- **One distillation run per definitions version**, with a response schema and the current core in context (context caching where available).
- **Fleet submissions for vN+1:** redacted on device first; triaged and deduped by a cheap model (`gemini-3.5-flash-lite`); only genuinely new clusters reach Carbon, in batches.
- **Budget alert** on every project it runs in. Never let a quota account roll into paid usage.
- **Lab accounts first, personal account after.** Carbon distils v1 and the brain is brought to a working, stable state on the lab accounts. At the cutover the brain moves to the personal account and keeps using **Carbon** there (the user's decision; Argon is not used; confirm at the cutover that the personal account can call Carbon at `location=global`, and at what price). Once the definitions have stabilised, and with little or no new traffic during judging, its runs are rare, so the bill stays minimal; the budget alert is the backstop.

### Accounts

| Use | Account / project | Lifetime |
|---|---|---|
| Carbon v1 distillation, test set, prompt tuning | Sprint 1 lab account; the project is read from `CLARITY_GCP_PROJECT`, which `source tools/env.sh` exports from the gcloud configuration, with ADC only (API keys disallowed by its org). Carbon answers only at `location=global`. | expires **~16 Nov** — do v1 first |
| The real Firebase project (app, App Check, Remote Config, Firestore, AI Logic) **and the brain after the cutover** | Own account on the **Blaze** (pay-as-you-go) plan with a hard budget alert; hosting the brain needs billing enabled, and light use stays inside the free tier. AI Logic on the Gemini Developer API + Nano 4 | must outlive judging |
| Carbon vN+1 for the learning-loop demo | Sprint 3 account — request by **25 Nov, 23:30 IST** | 4 days |

Everything Carbon produces is committed here, so nothing lives only in an expiring project.

## Intake

- Share-sheet from WhatsApp / Messages: text or screenshot (on-device OCR); paste; post-call debrief (type what the caller wanted).
- **The helper (user decision, 26 Nov 2026):** with the user's **notification access**, Clarity checks incoming message notifications from SMS and chat apps on the phone and warns when one looks like a scam; it never reads the SMS store and asks for no SMS permission. Automatic checks use the same engine and model path as a shared message, including the redacted cloud fallback (the user allowed it). Also: **"Check with Clarity" in the text-selection menu** of any app, and a **Quick Settings tile** that checks the clipboard; neither needs a permission.
- No live call audio (CallScreening is dialer-only). Say so openly.

## Personal allowlist

Your bank sender IDs and real contacts, curated in a few minutes. Verdicts become personal: "REAL — this is your bank's actual sender ID." The allowlist lives on the phone and works offline; sign in with your **Google account** and Firebase Auth syncs that same document to Firestore under your account, so it follows you to another device. Nothing is written while you are signed out, and sign-in is the only consent for the sender headers and contact numbers that leave the phone. If Google Sign-In is not configured in a build (no web client id registered for the app), sync is off and the local-only allowlist behaves exactly as before.

## Learning loop

Unknown message → "I don't recognise this; treating it as suspicious" → consented submission after deterministic on-device redaction (OTP digits, account numbers) → the brain (cloud service) writes vN+1, gates it and auto-publishes → Remote Config → every phone; the previous version is one command away if vN+1 misbehaves. *When one person meets a new scam, everyone is protected by dinner.*

## Test set

A few hundred **synthetic** messages, labelled REAL / FAKE / ASK, in English, Hindi and Malayalam. No real numbers, names or bank branding (rules forbid PII and third-party trademarks). Drives lab regression, prompt tuning and any accuracy claim in the video.

## Judge-visit telemetry

Separate from the engine and the brain: a way to see whether judges actually looked. Counts only, no personal data: app opens of the judges' build, APK downloads, repository traffic and video views. Built in P8.

## Repo layout

```
clarity/
  product.md          this plan
  Cargo.toml          workspace
  core/               clarity-core
  lab/                clarity-lab library + CLI
  brain/              the hosted brain service
  ffi/                uniffi bindings
  android/            Kotlin app
  definitions/        vN.json, committed
  testset/            synthetic labelled messages
  LICENSE             Apache-2.0 (must show in GitHub's About)
```

Never committed: `google-services.json`, App Check debug tokens, keystores, ADC files. Keyring (`secret-tool`, `service <x> account clarity`): `firebase-appcheck-debug`, `android-keystore`.

## Build order

1. Workspace + `clarity-core`: definitions schema, signature scan, allowlist, safety invariant, redaction — with tests.
2. `testset/` synthetic messages.
3. `clarity-lab`: Carbon distillation → **definitions v1** (on the Sprint 1 account, before it expires), validated and regressed by the core.
4. Verdict prompt + JSON schema for the model stage, tuned against the test set.
5. `ffi/` + Android app: share-sheet → core → Firebase AI Logic (hybrid) → verdict screen; App Check; Remote Config.
6. Learning loop end to end (submission → lab → vN+1 → phone).
7. Optional Chrome extension on WASM.
8. Submission: README with where hybrid inference happens, Apache-2.0, APK, ≤3 min video showing on-device and cloud-fallback paths explicitly.

## Open questions

- Which Rust crate for Vertex + ADC in the lab (`gcp_auth` + `reqwest` is the simple default).
- Remote Config payload limit vs. definitions size — pointer + Firestore pack if needed.
- Nano 4 device list on Android — which phone records the on-device path for the video.
- Does the own-account Firebase project allow the auto-created Android API key? If not, AI Logic must use the Vertex provider (billing).
- Chrome extension: in or out.

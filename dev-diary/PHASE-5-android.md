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
status:     claimed:claude-sonnet-t5.1@opus-a
```
Kotlin app with pinned Firebase SDK versions; App Check (Play Integrity, debug token from the keyring for debug builds); Remote Config fetch; the core `.so` and bindings from T4.1. `google-services.json` supplied locally, never committed. The gate gains the Android build and unit tests.

**Done when:** a debug build installs and starts on a device; App Check passes with the debug token; the gate builds the app; `git grep` finds no Firebase secret.

---

### T5.2: Intake: share-sheet, OCR, paste, call debrief
```yaml
requires:   [T5.1]
fixture-ok: yes
size:       M · mid
owns:       android/app/src/main/java/**/intake/
status:     not-started
```
Share target for text and images from chat apps and Messages; on-device OCR (ML Kit) for screenshots; paste; a post-call debrief where the user types what the caller wanted. No SMS-read permission, no call audio.

**Done when:** text and a screenshot shared from a chat app reach the engine as text; the manifest requests no SMS or call permission.

---

### T5.3: Hybrid verdict call ★
```yaml
requires:   [T5.1, T4.2, T3.2]
fixture-ok: no
size:       M · frontier · b
owns:       android/app/src/main/java/**/model/
status:     not-started
```
For `NeedsModel` messages only: the prompt from core, Firebase AI Logic with on-device preference and cloud fallback, structured output in the verdict schema, the answer validated and finalized in core. The app records which path answered (on device or cloud) so the verdict screen and the video can show it. Settled messages never call the model.

**Done when:** on a Nano 4 phone a residue message is answered on device with the network off; on a phone without Nano it falls back to cloud; a malformed answer finalizes to the floor; the path taken is visible.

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

---

### T5.5: Personal allowlist and trusted contact
```yaml
requires:   [T5.1]
fixture-ok: yes
size:       M · mid
owns:       android/app/src/main/java/**/allowlist/
status:     not-started
```
Curate bank sender ids and real contacts in a few minutes (pick from contacts, type a header); choose the trusted contact. Stored locally, synced to Firestore under the user's account if signed in.

**Done when:** an allowlisted sender's clean message settles REAL; removing it changes the verdict; the trusted contact is used by T5.4.

---

### T5.6: Definitions delivery
```yaml
requires:   [T5.1, T2.3]
fixture-ok: no
size:       S · mid
owns:       android/app/src/main/java/**/definitions/
status:     not-started
```
The app ships with definitions v1 bundled, and updates from Remote Config (or the Firestore pack, per T0.4). A pack that fails core validation is ignored and the current one kept.

**Done when:** publishing a new version reaches a running phone; a corrupt pack is rejected and logged; the app works offline with the bundled pack.

---

## Exit criteria

- [ ] The demo story runs end to end on a phone: FAKE, ASK SOMEONE and REAL, offline on a Nano 4 device, and with cloud fallback on another.
- [ ] Firebase AI Logic is imported and called at runtime.

# P6: Learning loop

Unknown message → "I don't recognise this; treating it as suspicious" → consented, redacted submission → the lab writes vN+1 → Remote Config → every phone. *When one person meets a new scam, everyone is protected by dinner.*

Read first: [`../product.md`](../product.md) (Learning loop; Carbon: cost discipline; Accounts); T1.4's notes on what redaction removes.

---

### T6.1: Consented submission
```yaml
requires:   [T1.4, T5.4]
fixture-ok: yes
size:       M · mid
owns:       android/app/src/main/java/**/submit/, firestore.rules
status:     not-started
```
From an ASK or unrecognised verdict: a consent screen that shows the redacted text exactly as it will be sent, then a Firestore write. Firestore rules allow create-only from App Check-verified clients.

**Done when:** what is sent equals what was shown; nothing is sent without consent; the rules reject an unverified client.

---

### T6.2: Triage and dedupe
```yaml
requires:   [T6.1, T2.1]
fixture-ok: yes
size:       M · mid
owns:       lab/src/triage.rs, lab/tests/triage.rs
status:     not-started
```
`clarity-lab triage`: pull submissions, drop ones the current definitions already catch, cluster the rest with a cheap model (`gemini-3.5-flash-lite`, never Carbon), and emit only genuinely new clusters for Carbon in one batch.

**Done when:** a recorded batch with known duplicates and two new scams yields exactly the two new clusters (offline test).

---

### T6.3: Definitions vN+1 ★
```yaml
requires:   [T6.2, T5.6]
fixture-ok: no
size:       M · frontier · b
owns:       definitions/, lab/runs/
status:     not-started
```
On a live lab account (T0.1), with an approved prompt and budget: one distillation call over the new clusters plus the current definitions, gated against vN (recall no worse, zero REAL false FAKEs), committed, published to Remote Config, and seen on a phone.

**Done when:** vN+1 is committed with its raw run; a phone that called a new scam ASK now calls it FAKE after the update; spend is in the handoff log.

# P6: Brain service and learning loop

**The cloud is the brain** (user decision). A hosted service turns what phones report into new definitions and pushes them to every phone; the phone applies what it receives. Unknown message → "I don't recognise this; treating it as suspicious" → consented, redacted submission → the brain triages it, distils new families, gates them and auto-publishes vN+1 → Remote Config → every phone. *When one person meets a new scam, everyone is protected by dinner.*

It is not set-and-forget: the brain auto-publishes a version that passes the gate, keeps the previous one, and is watched, so a misbehaving version is rolled back with one command. It is built and proven on the lab account (Carbon), then redeployed to the user's personal account at the cutover (T0.1), where it keeps using Carbon or Argon at minimal cost through judging.

Read first: [`../product.md`](../product.md) (Architecture, Learning loop, Carbon: cost discipline, Accounts); `research/carbon.md`; `research/firebase.md` (Remote Config limits, AI Logic); T1.4's notes on what redaction removes; `lab/src/` (T2.1: the library the brain reuses).

---

### T6.1: Consented submission
```yaml
requires:   [T1.4, T5.4]
fixture-ok: yes
size:       M · mid
owns:       android/app/src/main/java/**/submit/, firestore.rules
status:     not-started
```
From an ASK or unrecognised verdict: a consent screen that shows the redacted text exactly as it will be sent, then a Firestore write. Firestore rules allow create-only from App Check-verified clients. The document shape is the brain's input contract: write it down in `docs/brain.md` with T6.2's owner (handoff note).

**Done when:** what is sent equals what was shown; nothing is sent without consent; the rules reject an unverified client.

---

### T6.2: Brain service ★
```yaml
requires:   [T2.1, T2.3, T1.6]
fixture-ok: yes
size:       L · frontier
owns:       brain/, Cargo.toml (the workspace member line only), docs/brain.md
status:     claimed:claude-opus-t6.2@opus-a
```
A Rust service (a new workspace member) that reuses `clarity-lab`'s library and `clarity-core`'s gate; no logic is copied. It runs on Cloud Run (or Cloud Functions if T0.4's notes show that is simpler), scales to zero, and is woken by a schedule or by new submissions.
- **Configuration, never constants:** GCP project, model ids (distiller and triage), location, Remote Config target and budget limits come from the environment. Credentials are the runtime's service identity (ADC); no key in code, image or repository.
- **One run:** read new submissions → triage (T6.3) → distil new clusters with the configured model against the current definitions → wrap and gate with `clarity-core` (zero REAL-set false FAKEs, recall no worse than the published version) → publish (T6.4). A run that fails the gate publishes nothing and records why.
- **Spend guard:** each run has a cost ceiling from configuration, checked before a model call as T2.1 does; a run stops at it.
- **Record:** every run's inputs, model, usage, cost, gate report and outcome are kept (Firestore or Cloud Storage), and each published version is retrievable for committing to `definitions/` (the repository stays the record).
- `docs/brain.md`: inputs, outputs, configuration, how to run, how to read a run record.

Offline tests with fakes for every outside call, like T2.1's.

**Done when:** a full run against recorded submissions and a recorded model response produces a gated version and a run record (offline test); a failing gate publishes nothing (test); no project id, model id or credential is hard-coded (test); the gate passes.

---

### T6.3: Triage and clustering
```yaml
requires:   [T6.2, T6.1]
fixture-ok: yes
size:       M · mid
owns:       brain/src/triage.rs, brain/tests/triage.rs
status:     not-started
```
Drop submissions the current definitions already catch; cluster the rest with the configured triage model; pass only genuinely new clusters to the distiller, in one batch per run.

**Done when:** a recorded batch with known duplicates and two new scams yields exactly the two new clusters (offline test).

---

### T6.4: Auto-publish and rollback
```yaml
requires:   [T6.2, T5.6]
fixture-ok: yes
size:       M · mid
owns:       brain/src/publish.rs, brain/tests/publish.rs
status:     not-started
```
**User decision: auto-publish, with rollback.** A version that passes the gate is published to Remote Config (and the Firestore pack if T5.6 uses one) with its version number; the previous published version is kept. A `rollback` command republishes the previous version in one step and records who rolled back and why. The phone side (T5.6) already rejects a pack that fails core validation, so a broken publish cannot reach users.

**Done when:** publish and rollback each have an offline test against a faked Remote Config API; rollback restores the previous version exactly; every publish and rollback leaves a record.

---

### T6.5: Deploy and cutover ★
```yaml
requires:   [T6.2, T6.4, T0.5]
fixture-ok: no
size:       M · frontier · b
owns:       brain/deploy/, docs/brain.md (the deploy and cutover sections)
status:     not-started
```
Deploy the brain on the lab project first and prove one live run end to end with Carbon, inside a budget the user sets. Write the cutover runbook and, at the cutover (T0.1), redeploy to the user's personal project: Blaze plan with a hard budget alert (user decision), the service at zero instances between runs, credentials as the service identity.

**At the cutover, the distiller model is Carbon or Argon (user decision).** Before switching, confirm which of the two the personal account can call, at which location, and its price, and record it; the user picks between them with those numbers. Re-run one live run on the personal project.

**Done when:** one live run has passed on the lab project and, after the cutover, on the personal project; the runbook redeploys from a clean checkout; the budget alert exists; the spend is in the handoff log.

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

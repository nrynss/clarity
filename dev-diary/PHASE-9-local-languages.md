# P9: Local languages

Hindi and Malayalam, end to end, as a standalone phase after the English product works: the risk-signal lexicon, the test cases, the definitions text, the verdict prompt and the app's strings, each with a native-speaker review. P0 to P8 are English only, by the user's decision.

Read first: [`../product.md`](../product.md) (Definitions, Test set); `testset/README.md`; `docs/definitions.md` (T1.1); `docs/verdict.md` (T3.1).

**Starting input.** The drafts at `ba817fb` already hold Hindi, Malayalam and romanised lexicon entries in `core/src/signals.rs` (with tests) and 80 Hindi and Malayalam test cases in `testset/messages.jsonl`. P1 to P8 leave them untouched; this phase reviews and extends them.

**Safety holds in every language.** A Hindi or Malayalam message that asks for money, an OTP, credentials or urgency is never REAL. The invariant does not change; only its input lexicon grows.

---

### T9.1: Hindi and Malayalam lexicon
```yaml
requires:   [T1.2]
fixture-ok: yes
size:       M · frontier
owns:       core/src/signals.rs
status:     not-started
```
Review and extend the draft's Devanagari, Malayalam-script and romanised (Hinglish, Manglish) entries for money, OTP, credentials, urgency and negation. Known gaps: Manglish request and money words are thin (`ml-031` is caught only by its "urgent"); Malayalam is agglutinative, so suffix forms need prefix matching; short Hindi words (`अभी`, `दें`) fire on ordinary chat.

**Done when:** every new entry has a positive and a negative test; the benign false-positive rate on a Hindi and Malayalam chat corpus is reported; T9.2's notes are fixed or answered; English results are unchanged.

---

### T9.2: Lexicon review
```yaml
requires:   [T9.1]
fixture-ok: yes
size:       S · user
owns:       none (notes go to T9.1's owner)
status:     not-started
```
The user, or a reviewer the user names, reads the Hindi and Malayalam entries and marks wrong spellings, missing common forms, and words that fire on ordinary chat.

**Done when:** the notes are in T9.1's task notes.

---

### T9.3: Hindi and Malayalam test cases
```yaml
requires:   [T1.5, T1.6]
fixture-ok: yes
size:       L · frontier
owns:       testset/
status:     not-started
```
Grow the Hindi and Malayalam cases to match the English set's families, labels and hard cases, plus what only these languages have: mixed script, romanised Hindi and Malayalam, and code-switching with English. Same fictional world, same hygiene. Keep a held-out slice per language.

**Done when:** each language has at least as many cases per label as the English set's minimum; every case passes `core/tests/testset.rs`; T9.4's notes are fixed or answered.

---

### T9.4: Test-case review
```yaml
requires:   [T9.3]
fixture-ok: yes
size:       S · user
owns:       none (notes go to T9.3's owner)
status:     not-started
```
The user, or a reviewer the user names, reads the Hindi and Malayalam cases for naturalness and label correctness.

**Done when:** the notes are in T9.3's task notes.

---

### T9.5: Definitions in Hindi and Malayalam
```yaml
requires:   [T9.1, T9.3, T2.3]
fixture-ok: no
size:       M · frontier · b
owns:       core/src/definitions.rs, docs/definitions.md, lab/prompts/, definitions/, lab/runs/
status:     not-started
```
Make `hi` and `ml` required on localized fields (schema version bump, script checks on), then write the next definitions version with Hindi and Malayalam names, explanations, actions and phrases, gated on all three languages. **Which model writes them is the user's decision**: Carbon needs a live lab account (T0.1); after the cutover, whatever the personal account can call. The prompt is approved before the call, as in T2.2.

**Done when:** the new version passes the gate with zero REAL false FAKEs in every language and recall no worse than v1 on the English cases; the raw run and spend are recorded.

---

### T9.6: Verdict prompt in Hindi and Malayalam
```yaml
requires:   [T9.5, T3.2]
fixture-ok: no
size:       M · frontier · b
owns:       core/src/prompt.rs, lab/runs/tune/, dev-diary/research/tuning.md
status:     not-started
```
The verdict prompt answers with the reason in the message's language (the verdict schema already carries a language field). Tune with T3.2's command on the Hindi and Malayalam cases; score the held-out slices once.

**Done when:** held-out results per language are in `research/tuning.md`; an answer in the wrong language is rejected (test).

---

### T9.7: App strings
```yaml
requires:   [T5.4]
fixture-ok: yes
size:       S · mid
owns:       android/app/src/main/res/values-hi/, android/app/src/main/res/values-ml/
status:     not-started
```
Hindi and Malayalam translations of every app string, reviewed with T9.2 or T9.4's reviewer.

**Done when:** the verdict screen, consent screen and allowlist render in both languages on a phone set to each locale.

---

## Exit criteria

- [ ] Every language passes the gate and the invariant tests.
- [ ] Both native-speaker reviews are answered.

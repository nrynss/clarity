# P1: Core contracts

clarity-core: the pure, deterministic Rust engine shared by the lab, the phone and (optionally) the browser. Definitions schema and loader, signature scan, allowlist match, the safety invariant, redaction, the test set and the gate. Its types are the contracts every later phase codes against; they freeze when this phase exits.

Read first: [`../product.md`](../product.md) (Verdicts, Definitions, Personal allowlist, Learning loop, Test set); `core/src/lib.rs` for the pipeline.

**English only.** Hindi and Malayalam are P9. The drafts' Hindi and Malayalam lexicon entries and test cases stay where they are, untouched: P9 owns them. Nothing here may delete them or make them fail.

**Every task here starts from a draft** landed at `ba817fb`. Read the draft, check it against the Done-when, and fill the gaps. The draft's known gaps are listed under each task; they are a starting list, not the whole list. 52 tests passed on the draft.

---

### T1.1: Definitions schema and validation ★
```yaml
requires:   []
fixture-ok: yes
size:       M · frontier
owns:       core/src/definitions.rs, core/src/brands.rs, core/src/verdict.rs, core/src/lib.rs, core/Cargo.toml, core/tests/definitions.rs, core/tests/fixtures/, docs/definitions.md
status:     done
```
The definitions file: one object per scam family (`id`, localized `name`, `impersonates`, `severity`, `asks_for`, `phrases`, `regex`, `sender_patterns`, `min_hits`, localized `explanation` and `action`), wrapped with `schema`, `version`, `generated_by`, `generated_at`. Validation before compile: structure, limits, every regex compiles and matches no empty text, hygiene (no brands, no 5+ digit literals, no real URLs or e-mail), and the prompt-projection budget. The same checks run in the lab and on the phone.

**Localized text is English-required, Hindi and Malayalam optional** until P9. The draft requires all three and checks their scripts. Change it so `en` is required, `hi` and `ml` may be absent, and the script checks run only when they are present. Design the type so P9 can make them required with a schema version bump, not a rewrite.

Known gaps in the draft:
- The draft requires `hi` and `ml` on every localized field (see above).
- `estimate_tokens` is a heuristic (4 chars/token ASCII, 2 for Indic). Calibrate it against a real tokenizer count from T0.3 or T0.4, or replace the budget check with one the lab feeds real counts into.
- Nothing stops a too-generic phrase (`"bank"`, `"dear"`); only the gate's REAL-set check catches it after the fact. Decide whether validation needs a minimum-specificity rule.
- `brands.rs` is a short tripwire list. Review its coverage and its false positives (generic words that are also marks). T0.6's generators produced PayPal, Venmo, Cash App, Revolut and Western Union, none of which it catches: add payment and remittance marks at least.
- `severity` semantics (low raises to ASK, medium and high are FAKE) live in `engine.rs`; document them on the type.
- The engine tests also live in `core/tests/definitions.rs`; T1.3 adds `core/tests/engine.rs`. Keep both, or move the engine tests here into T1.3's file with T1.3's owner (handoff note).

**Done when:** every validation rule has a test that a bad file trips; a hand-written fixture of at least three families passes; `Definitions::load` rejects a file that `validate` rejects; the schema is documented field by field in `docs/definitions.md`.

**Notes.** Every validation rule is now a `Rule` code carried on each `Issue` (32 rules, listed with their limits in `docs/definitions.md`). `core/tests/definitions.rs` has an exhaustive `examples(rule)` table, so a new rule does not compile without a bad file; each example is checked through `validate`, `compile` and `Definitions::load` from a file on disk, and all three must report the same issues. The fixture has four families: three in all three languages, one English-only.

- *Languages.* `Localized` is `en: String` plus optional `hi`/`ml`, absent from the JSON when unset, with an English fallback for display and the projection. Which languages are required is `required_langs(schema)`: schema 1 needs `en`, schema 2 needs all three. T9.5 raises `SCHEMA` to 2 and updates the fixtures; nothing else changes. Script checks run only on text that is present, and `en` must now contain Latin letters.
- *Minimum specificity (decided: yes, narrow).* A pattern made only of common words (`COMMON_WORDS`: greetings, function words, generic bank/shop nouns) or numbers is weak, and a family may have at most `min_hits - 1` weak patterns, so it can never match on common words alone. Literal regexes are judged like phrases. Single specific words stay allowed, because T1.6's gate test adds `"debited"` and expects the gate, not validation, to reject it; the REAL set stays the real test. A text regex also may not match any built-in everyday sentence (`BENIGN_PROBES`), which closes `.` / `\d+` / `[a-z]`.
- *New hygiene.* Bare domains (`kyc-update.in`) outside reserved names, control characters and line breaks (prompt injection into the model's prompt), `|` in projected fields, brands in the `id`, and `generated_at` / `generated_by` format.
- *Token estimate.* Calibrated offline: the local Gemma 4 tokenizer counts T0.3's Carbon prompt at 85 tokens, exactly `countTokens`, so it stood in for the Gemini tokenizer on the fixture projections and the 140 test-set messages. The old heuristic undercounted English (0.95 of Carbon's answers, 0.97 of the English projection). The new one (ASCII 3.5 chars a token, digits 1 each, Devanagari 2.5, Malayalam 2, other 1) is 1.09 to 1.33 times the real count on every recorded sample; a test keeps Carbon's recordings and the Gemma counts and requires estimate >= real and <= 2 x real.
- *Budget.* `PROMPT_TOKEN_BUDGET` is now 2,000 (was 4,000), from T0.4: the whole on-device Nano request is capped at 4,000 tokens and T0.4's split gives the projection about 2,000; the estimate runs about 10% high, so the real projection stays nearer 1,800. With the current projection 40 typical English families fit only with explanations of about 80 characters or less (160 characters: 2,880 estimated tokens). T1.1 did not redesign the projection: T2.2 must ask Carbon for explanations of at most about 80 characters, or T3.1 must project a shorter cue (or leave the explanation out). A test pins this design point.
- *Brands.* Added PayPal, Venmo, Cash App/CashApp, Zelle, Revolut, Monzo, Western Union, MoneyGram, TransferWise, Skrill, Payoneer, Binance, Coinbase, WazirX, Truecaller and IRCTC. Bare `wise` (and `visa`, `apple`) are left out as everyday words, tested against "a wise choice", "otherwise", "likewise". Known ambiguous entries kept on purpose: `tcs`, `bhim`, `lic`, `telegram`. The list finds nothing in the 140 test-set texts or the 60 saved T0.6 generator samples.
- The engine tests stay in `core/tests/definitions.rs`, unchanged; T1.3 may move them to `core/tests/engine.rs`. `core/Cargo.toml` now inherits the workspace `rust-version` (T0.2's handoff).

---

### T1.1b: Tripwire gaps Carbon found
```yaml
requires:   [T2.3, T2.3b]
fixture-ok: yes
size:       XS · light
owns:       core/src/brands.rs, core/tests/definitions.rs
status:     done
```
T2.3's third attempt used three social and app names in definitions. The tripwire caught "google" and "youtube" but not "twitter", which `brands.rs` does not list. Add the common social, messaging, video-call and remote-access app names the prompt forbids by category that are still missing, such as twitter, plus the names review-p2c found in v1: `irda`, `cisf`, `crpf`, `mudra`, `usdt`. Also decide on `echallan.apk` (review-p2d, in v1's `apk-install-trap`), a government service's name: add it as a mark or record why not, and if added, decide what happens to v1. Before adding each one, check it against ordinary English, the corpus and the test set. Add a test that each new mark is flagged in a phrase and in a regex alternation.

**Done when:** each added mark is rejected in a definitions phrase and a regex; `definitions/v1.json`, the corpus and the test set still pass; the gate passes.

**Notes.** Six marks joined `BLOCKED`, all whole-word: `twitter` (social block; T2.3's third attempt wrote the phrase "complaint registered on twitter" and only the repair call kept it out of v1), `irda` (beside `irdai`: the insurance regulator's older short name), `cisf` and `crpf` (paramilitary forces impersonated in fake-recruitment scams, treated like `ncb` and `nia`), `mudra` (the MUDRA loan scheme, listed despite being a yoga and dance term — the scheme is the likelier reading here, the same tolerance the file already extends to `bhim`) and `usdt` (the Tether ticker, with the crypto marks). `usdt` also joined `BLOCKED_EMBEDDED`: scam text glues it to amounts ("500USDT"), whole-word matching cannot catch that, and "usdt" occurs in no English word, which is the embedded list's own bar for substring marks. `twitter` stays whole-word only, like `telegram`: it is an ordinary (if rare) English verb, so the file's rule — only strings in no English word go in `BLOCKED_EMBEDDED` — keeps it out.

- *Per-mark evidence.* Before adding, each mark was searched for in `corpus/` (every file), `testset/messages.jsonl`, `core/tests/benign/en.txt` and `definitions/v1.json`: none of the six appears in any of them (T2.3b's removal already took the four v1 families out; re-verified against the landed file). None is an everyday English word in the `wise`/`visa` sense, so no new exemption was needed. The two false-positive costs are accepted and recorded, as the file's doc allows for ambiguous entries: a future yoga-class "mudra" or a genuine "I hold some USDT" in a test case or definition would be rejected and reworded; a miss would put a mark in a shipped file.
- *Two-surface test.* `carbon_gap_marks_are_rejected_in_phrases_and_regex_alternations` (core/tests/definitions.rs) drives each mark through `assert_trips` twice: as a definition phrase (twitter uses Carbon's actual "complaint registered on twitter") and as a regex alternation (`\b(?:<mark>|agent) fee\b`), each time requiring `Rule::Brand` from `validate`, `compile` and `Definitions::load` in agreement. `brands.rs` gains `finds_the_marks_carbon_reached_for`: the whole-word hits, plus the glued "500USDT" caught only by `find_embedded`.
- *echallan.apk: decided, not added.* What it is: e-Challan is the government's official traffic-challan payment service (Parivahan); v1's `apk-install-trap` carries the phrase `echallan.apk`, the app name a fake APK borrows. Why the tripwire should not carry it: the word is the generic category term, not a third-party commercial mark, and every landed artifact uses it descriptively rather than as a brand — 6 lines of `corpus/challan.jsonl` contain "echallan" inside invented `.example` URLs (one sender is `UP-ECHALLAN`), 2 test cases (en-032, en-167) inside `.example` URLs, and v1 itself names the family "Fake traffic e-challan notice" with the phrase "e-challan". A whole-word `echallan` mark fails the corpus, the test set and v1 at once; the narrow `echallan.apk` mark fails v1 alone (its phrase is the only such string in the landed artifacts) — so no addable mark keeps the landed, user-approved artifacts green, and this task owns none of the files that would need repairing. What the family already catches: `apk-install-trap`'s regexes catch the shape without the name (`\b(install|download|open)[^.]{0,30}\.apk\b` and `\b\.apk\b[^.]{0,40}\b(kyc|bill|challan|reward|limit|bank|refund)\b`), and `echallan.apk` is one of six phrases at `min_hits` 1, so it carries no unique detection weight. Residual gap, recorded for the T2.3/vN+1 lane: a future definition may name `echallan.apk` and pass hygiene. If the user wants that closed, the mark comes with the v1 consequence: leave v1 as is with the mark not added, a user-approved repair round in the T2.3 lane, or vN+1.
- *Handoff.* docs/definitions.md describes the brand rule's categories as "crypto exchanges"; `usdt` is a token ticker, not an exchange. T1.1's owner may widen the word when the doc is next touched. (Discharged by the review-p1b pass: the `brand` rule's row now reads "crypto exchanges and token tickers", so the handoff is closed.)
- Gate: `./tools/check.sh` green from the worktree (fmt, clippy, the full workspace suite, the secret scan). The lab's `the_shipped_v1_definitions_pass_the_gate_with_no_real_false_fake` and the byte-exact v1 pin pass unchanged.

---

### T1.2: Signal lexicon and safety invariant ★
```yaml
requires:   []
fixture-ok: yes
size:       M · frontier
owns:       core/src/signals.rs, core/src/invariant.rs, core/src/normalize.rs, core/tests/signals.rs, core/tests/benign/
status:     done
```
**The one rule that must never break:** anything asking for money, an OTP, credentials or urgency can never be REAL, whatever the model says; the model can only move a verdict towards suspicion. `invariant::enforce` is that rule. `signals::detect` is its input: a lexicon built into the core, which definitions can never weaken. This task works on the **English** lexicon; the draft's Hindi, Malayalam and romanised entries stay as they are for P9 (T9.1). Signals detect *asking*, not *mentioning*: "share your OTP" is a signal; a genuine "your OTP is …, never share it" is not.

Known gaps in the draft:
- No measured false-positive rate on benign chat. Build a benign corpus (in `core/tests/`, not `testset/`) and report how often a risk signal fires on it. A false positive costs a REAL; a false negative costs safety only when no definition matches.
- `\bcode\b` as an OTP term and the link regex's bare-TLD branch (`home.in`) are broad. Measure before narrowing.
- Negation stripping runs to the sentence end. A scam that negates and then asks in the same sentence ("don't share with anyone except me") is not tested.

**Done when:** the invariant's exhaustive tests pass and no test was weakened; every English lexicon branch has a positive and a negative test; the benign false-positive rate and the FAKE-set signal recall on the English cases are reported in the task notes; the Hindi and Malayalam entries and their tests are unchanged.

**Notes.** Measured with `core/tests/signals.rs` on a 241-line synthetic benign English corpus (`core/tests/benign/en.txt`: family, friends, work, delivery and appointment notices, bank, utility and telecom alerts that ask for nothing). Benign risk-signal rate: 22/241 (9.13%) on the draft, 0/241 after. English FAKE-set signal recall (`en-*` FAKE cases with any risk signal): 32/34 (0.941) on the draft, 33/34 (0.971) after; the one miss, en-019, is a task-scam opener that asks for nothing yet and is left to the definitions. The test fails if the benign rate rises above 0 or recall falls below 0.97. Eleven corpus lines were written to probe branches that looked broad (`code`, the bare-TLD link, `paying`, `return it`, `last day`, `penalty`, `will be closed`, `within N days`, a PIN-change alert); every one fired on the draft. The biggest cost was `send`/`transfer` as bare money verbs ("send me the notes"); they now need money as their object. `\bcode\b` stays, with noun uses (`promo code`, `dress code`, ...) removed first, because en-052 needs it. Bare domains on word TLDs (`in`, `me`, `co`, ...) now need a path, a hyphen or digit, or a second label; on the corpus that took the false link count from 2 to 0, at the cost of missing a bare `kyc.in`-style host with none of those (link is caution only, so recall is unchanged). Negate-then-ask ("don't share it with anyone except me") was not caught; a negation that names an exception (`except`, `but`, `other than`, `apart from`, `only` + me/us/this number) is no longer stripped. Two gaps closed on the way: "share your PIN" was not a credential, and "bill not paid" (en-041) was not money. Across the whole test set only en-022 (loses a spurious money) and en-041 (gains money) changed signals; Hindi, Malayalam and romanised entries and their tests are untouched. `invariant.rs` and `normalize.rs` are unchanged. By design, urgency words in real work chat ("need it asap") still fire; that is the invariant's definition, not a lexicon fault, so the corpus leaves such lines out. Link positives for word TLDs use a 64-character label (over the DNS limit) so no test names a domain that could exist.

---

### T1.2a: Lexicon recall on the full English test set
```yaml
requires:  [T1.2]
fixture-ok: yes
size:       S · frontier
owns:       core/src/signals.rs, core/src/normalize.rs, core/tests/signals.rs, core/tests/benign/
status:     done
```
T1.2's regression floor (English FAKE signal recall at least 0.97) was measured on the 34 English FAKE cases then in the set. T1.5's 104 FAKE cases score 94/104 (0.904) on T1.2's lexicon, so T1.5 cannot land. Starting from T1.5's branch content (its `testset/messages.jsonl`), close the misses T1.5 reported where a pattern can do it soundly (inflected verbs such as "shares the OTP", "move funds", "paid a duty", "needed Rs"; "recharge Rs"; "will be cut"; OCR digit-for-letter swaps such as "acc0unt", "t0day", "BL0CKED", handled in normalization only if it cannot damage numbers), keep the benign false-positive rate at 0, and re-baseline the floor on the full set at the measured value, saying which cases remain for the definitions (as en-019 is). Also answer T1.5's false-positive list where it shows a lexicon bug.

**Done when:** the gate passes with T1.5's test set in place; the benign rate is 0; the new recall floor and the cases left to definitions are recorded; the invariant tests are unchanged.

**Notes.** Measured on T1.5's full set (307 English cases, 104 FAKE, carried uncommitted over the committed 140-case file): recall was 94/104 (0.904) on T1.2's lexicon, 102/104 (0.981) after; the benign rate is 0 on a corpus grown from 241 to 253 lines, each new line probing a new branch. The floor stays 0.97 — the highest value both configurations meet: the full set measures 0.981 and the committed 140-case set 33/34 (0.971) under the same lexicon (verified by stashing `testset/messages.jsonl` and running the signals, testset and corpus tests on the committed file). **Left to the definitions: en-019 and en-139**, task-scam openers that mention earnings but ask for nothing yet (no pay, share, code or deadline in the text).

- *Misses closed.* Third-person request verbs ("shares the OTP", en-170) joined the request list — past participles ("sent", "shared") stay out because they describe delivery. "move funds" (en-h-024), "need/needed + a currency" (en-143, en-173), "recharge + object" (en-140) and "paid a/the duty-fee-fine-penalty" (en-h-037) joined the money branches; recharge keeps the strict-object treatment so "your recharge of Rs 299" (a receipt) stays clean. "account no" joined the credential nouns for en-h-031. A negated warning that continues into a coordinated request ("not to tell family, and to move funds", en-h-024) is no longer stripped: the negation pivot accepts ", and <request verb>" — a warning like "and never send money to strangers" keeps its "never" and is still stripped. "will be cut" fires only on a service subject (power, supply, number, connection, ...), so "the cake will be cut" does not.
- *OCR.* `normalize` now reads a digit with an ASCII letter on both sides as the letter it stands for (0-o, 1-i, 3-e, 4-a, 5-s, 7-t, 8-b): "acc0unt" → "account", "BL0CKED" → "blocked", "cred1ted" → "credited". A digit at a word edge or next to another digit never moves, so amounts, phone numbers, masked accounts (XX4521) and OTP codes are untouched — en-111, the genuine alert with OCR noise, stays clean. This closes en-152 (urgency was hidden behind "t0day") and feeds "account no" for en-h-031. The corpus near-duplicate keys move only for texts that contain such mixed tokens.
- *T1.5's false-positive list, re-measured.* Already fixed by T1.2 and confirmed clean: "Send me the photos", "forgot to send", "Send your CV", "dress code" by "tell", "penalty shootout", "will be closed on Saturday", "Your ATM PIN has been changed", "how can I return it". Fixed here as lexicon bugs: "one time password" in an OTP delivery fired the bare "password" credential term — it is canonicalised to "otp" first, so the branch test "Read out the one-time password" still fires and a delivery does not; "Transfer of Rs 500 ... successful" fired money — send/transfer/move now reach a money object only through function words, so the noun phrase (and en-149's "send it back to 01511 45678") is separated from receipts; "cardiac arrest" fired urgency — "arrest" now needs a legal context (arrest warrant, under arrest, arrested); "within 5 days" on a due date fired urgency — "within N days" now needs an action the reader must take (pay, verify, reply, ...) before it, hours and minutes stay unconditional; "Last date" left the last-chance branch (genuine notices write "last date", pressure writes "last chance"/"final warning"; no test case used it); "expires in 3 days" no longer fires (only "expires today/tonight/soon" or "expires in N hours/minutes" do); "delivery fee of Rs 40 was paid" fired money — a fee that "was/has been/is paid" (or refunded, received, credited, waived) is now removed as a receipt, while "must be paid" and "not paid" stay asks; "Bring your Aadhaar card" and "keep your account number handy" fired credentials — bring/carry a document to a desk and keeping a number handy are preparation in person, not transmission, and are removed (en-h-058, ASK-labelled, gives up its credentials fire by this and becomes a model-routed case, which matches its label). Judged correct-by-design, not bent: a genuine telecom "Recharge to continue" or "recharge your plan" now fires money (a recharge is a payment ask), a "last date" that carries "pay ... within N days" still fires, and "submit the form within 5 days" still fires — deadlines the reader must act on are the invariant's definition of urgency, as T1.2 judged "need it asap" in work chat.
- `invariant.rs` is untouched and its tests pass unchanged; Hindi, Malayalam and romanised entries and their tests are untouched (no Devanagari or Malayalam text in any changed line). New branches carry a positive and a negative each in `core/tests/signals.rs`; `core/tests/benign/en.txt` gains twelve probe lines (cardiac arrest, shares, move the furniture, expires in 3 days, OCR "t0", due within 5 days, last date, transfer-of receipt, fee was paid, one time password delivery, bring Aadhaar, keep handy). One latent false positive accepted and noted: a benign mention of "account no." (as against "account number") now fires credentials, same as "account number" always has; no test or corpus line carries it.

---

### T1.3: Allowlist and engine routing
```yaml
requires:   []
fixture-ok: yes
size:       S · mid
owns:       core/src/allowlist.rs, core/src/engine.rs, core/tests/engine.rs
status:     done
```
The personal allowlist (SMS sender headers matched without operator prefix or category suffix; phone numbers on the last ten digits) and the routing table in `engine.rs`: one message in, a floor verdict and whether the model is needed.

| Situation | Floor | Stage |
|---|---|---|
| medium or high family hit | FAKE | settled |
| low family hit | ASK | model |
| risk signal | ASK | model |
| allowlisted sender (header, short code or contact), no risk, with or without a link or number | REAL | model |
| unknown sender, link or phone number | ASK | model |
| unknown sender, nothing at all | REAL | model |

*T1.3b updated this table: the allowlist row now splits by link or number presence, and `finalize` with no model answer returns ASK on the benign row (see T1.3b's notes). T1.3c split the settled allowlist row again: a personal contact is asked too. T1.3d merged the allowlist rows: every allowlisted sender is floor REAL, `NeedsModel`, and no allowlist row is settled.*

Known gaps in the draft:
- An allowlisted sender with a link settles REAL. Decide whether a link from your own bank needs the model.
- WhatsApp shares often carry a contact *name*, not a number. The allowlist matches only numbers and headers.
- "Unknown, nothing at all" is REAL with a model check; product.md's learning loop says an unknown message is treated as suspicious. Reconcile, and record which rule product.md means (a user decision if unclear).

**Done when:** every table row has a test; FAKE beats the allowlist; `finalize` never returns less than the floor or REAL with a risk signal; the reconciliations above are decided and recorded.

**Notes.** The draft's routing matched the table; no routing behaviour changed. `core/tests/engine.rs` (new, 23 tests, with its own inline definitions so it does not depend on T1.1's fixtures) tests each of the six rows from several senders, precedence between rows (FAKE beats the allowlist; a low hit and a risk signal each beat it; the strongest family wins), the no-definitions path, `finalize` over every floor x 64 signal sets x both stages x every model answer (`None`, REAL, ASK, FAKE: never below the floor, never below the model, never REAL with a risk signal) and over what `assess` really produces, and the serialised names of `Assessment`. `allowlist.rs` gained 16 unit tests: every `-S/-T/-P/-G` suffix, operator prefixes (exactly two letters), look-alike and hidden-character headers (Cyrillic, fullwidth, zero-width, RTL override), `+91`/`0`/bare/punctuated numbers, short codes, empty entries, serde. The two engine tests in `core/tests/definitions.rs` are now duplicated by this file; T1.1's owner can drop them. The three reconciliations are **not decided**; they are the user's call. Tests marked "today" pin current behaviour so a decision changes them on purpose.

*Surprises found while testing (all pinned, none changed):* (1) `contacts` entries that are names match any sender who uses that name, because every entry is tried against the header form too; `"Mom"` in `contacts` makes a sender called `mom` REAL. (2) Names go through the header path: spaces vanish and a trailing single `S/T/P/G` word or a leading two-letter word is dropped, so `Priya S`, `Priya T` and `Priya G` all become `PRIYA`, and `Jo Smith` becomes `SMITH`. (3) Matching is on the last ten digits, so a foreign number such as `+1 012 345 6789` matches a contact `+91 01234 56789`. (4) A short code behind an operator prefix (`AX-56767`) does not match the short code `56767`. (5) `ZEPH-BK` and `ZEPH BK` equal `ZEPHBK`. (6) Non-ASCII digits (Devanagari) are not counted as digits, so such a number never matches.

*Reconciliation 1: an allowlisted sender with a link.* Now: with no family hit and no risk signal, a link or phone number from an allowlisted header or contact settles REAL with no model (`Reason::Allowlisted`). The allowlist proves who the sender appears to be, not that the link is theirs. Options: (a) keep; (b) floor ASK, model needed; (c) floor REAL but model needed, so the model can only raise it and a missing answer leaves REAL. Risk of (a): a spoofed header in a real bank thread, or a hijacked contact, sends a bare link with no risky words and gets a green REAL, the worst failure for a product whose promise is "this is your bank's actual sender". Risk of (b): real bank alerts often carry links, so every one becomes ASK and users learn to ignore ASK. Risk of (c): model cost and latency on every allowlisted link, and a small model may over-flag, but a model failure cannot harm. Recommendation: (c) for any link or number from an allowlisted sender; keep REAL settled when there is no link or number. Revisit with the measured false-ASK rate once the model stage exists (P3).

*Reconciliation 2: WhatsApp shares carry a name, not a number.* Now: the name is treated as an SMS header, so it matches only if the allowlist holds the same text (see surprises 1 and 2); otherwise the sender is unknown and the message is routed by its content. Options: (a) names are never allowlisted: sender-based REAL covers SMS headers and numbers only, and a WhatsApp share is judged on content; (b) match saved display names: anyone can set a profile name to "Mom", and a name in exported chat text cannot be told from the user's saved name, so this makes a spoofable REAL; (c) a name match gives a soft trust only (floor REAL, model needed, never overrides a link or risk signal, shown as "name matches a contact; check the number"); (d) the share flow asks "who is this from?" with a contact picker, so the app passes the picked contact's number and the engine's number matching is unchanged. Recommendation: (d), with (a) as the fallback when the user skips the picker. Not (b). Before any of this, stop `contacts` entries matching as headers (surprise 1); that is a change to `allowlist.rs` that can only turn a REAL into a content-routed verdict, so it should be taken together with this decision. No API was added: a `names` field on `Allowlist` would break the struct literals in `core/tests/definitions.rs`.

*Reconciliation 3: "unknown, nothing at all" is REAL with a model check.* product.md says both that REAL comes from "personal allowlist match, or benign heuristics" (Verdicts) and that an unknown message is "treated as suspicious" (Learning loop). Now: an unknown sender with no family hit, no signal, no link or number gets floor REAL and `NeedsModel`; if the model is absent or fails, `finalize(None)` returns REAL, so an opening message from a novel scam with no ask yet ("Hi Mum, this is my new number") is REAL whenever the model cannot answer. Options: (a) keep, and read the learning loop's "unknown" as "no definition matched and the model flagged it", so submission is triggered by the model's ASK or the user's own report; (b) floor ASK for every non-allowlisted message, so REAL means allowlist only and the Verdicts table loses "benign heuristics" (maximum safety, but nearly every message becomes ASK and the product stops being useful); (c) keep floor REAL, but when the model stage was needed and gave no answer, `finalize` returns ASK ("could not check"); the invariant and every existing test still hold, only `finalize(None)` on a benign row changes. Recommendation: (c), and word product.md as: REAL is an allowlist match, or a message the model cleared; an unchecked unknown message is ASK. That keeps the product usable online and on a Nano device and fails safe offline.

---

### T1.3b: Routing decisions implemented
```yaml
requires:   [T1.3]
fixture-ok: yes
size:       S · mid
owns:       core/src/allowlist.rs, core/src/engine.rs, core/tests/engine.rs
status:     done
```
Split from T1.3, which landed the routing and allowlist tests and recorded three product questions with options and recommendations (see T1.3's notes): an allowlisted sender with a link or phone number; WhatsApp shares that carry a contact name, not a number (and contacts also matching as headers); and a benign unknown message that stays REAL when the model gives no answer. **The user's decisions:**
1. **Allowlisted sender with a link or phone number:** the floor stays REAL, but the stage is `NeedsModel`, so the model can only raise it; a model failure leaves REAL. Without a link or number, allowlisted and clean stays REAL and settled.
2. **WhatsApp shares carrying a contact name:** a name never makes a message REAL. The share flow (T5.2) asks "who is this from?" with a contact picker and passes the picked number; skipped, the message is judged on content only. In core: a `contacts` entry no longer matches as an SMS header, and display names are not matched (fixes the `Mom` hole T1.3 pinned).
3. **Benign unknown message, model gave no answer:** `finalize(None)` returns ASK when the stage was `NeedsModel` and the floor was REAL from the benign row; REAL only when the model actually cleared it. product.md's wording follows (REAL = allowlist match or a message the model cleared): the orchestrator proposes that edit to the user.

Implement exactly these, update the routing table in T1.3 and in `engine.rs`'s docs, and update the tests that pin today's behaviour ("today" in their names).

**Done when:** each decision is implemented and tested; the invariant tests pass unchanged; the routing table here and in the code agree.

**Notes.** All three decisions are in, and nothing else moved: `invariant.rs` and its five tests are untouched, the two engine tests in `core/tests/definitions.rs` pass unchanged, and `core/tests/testset.rs` (whose `allowlisted_real_messages_settle_real` checks floors only) is unaffected — decision 1 changes the stage, never the floor.

- *Decision 1 (allowlisted + link or number).* The allowlist arm in `assess` now picks the stage from `signals.any_caution()`: settled REAL when the message carries no link or phone number, `NeedsModel` with floor REAL when it does. The reason stays `Allowlisted` in both. `core/tests/engine.rs` row 4 pins the clean side (also asserting the fixtures carry no caution) and the new row 5 the link/number side from all four senders: floor REAL, `NeedsModel`, `finalize(None)` REAL, and the model only raising (Ask/Fake) or confirming (REAL).
- *Decision 2 (names).* `Allowlist::matches` consults `senders` only for a header key, so a `contacts` entry can no longer match as an SMS header; a number is still tried against `contacts` and then `senders` (a short code stored as a sender still matches). T1.3's surprises 1 (`Mom`) and 2 (`Priya S`/`Jo Smith` header collisions) are gone as sources of REAL; surprise 3 (last-ten-digits foreign-number match) is untouched and stays pinned, undecided. The engine test saves `Mom` and `Priya Sharma` as contacts and routes their messages on content alone (benign row / caution row), while the picked contact's number still settles REAL — the number T5.2's picker passes.
- *Decision 3 (no answer on the benign row).* `finalize` proposes ASK instead of the floor when `stage == NeedsModel && reason == Benign`; every other no-answer case still proposes the floor, so the settled and caution-split allowlist rows keep REAL and nothing leaks. REAL on the benign row now needs `finalize(Some(Real))`. The exhaustive finalize test sweeps `reason` as well now (64 signal sets x 3 floors x 2 stages x 6 reasons x 4 answers) and checks the three guarantees (never below floor, never below the model, never REAL with a risk signal) plus the exact formula with the new no-answer term.
- *"Today" tests changed on purpose:* `today_an_allowlisted_sender_with_a_link_or_number_settles_real` became row 5 above; `today_an_unrecognised_display_name_is_an_unknown_sender` became `a_display_name_is_an_unknown_sender_even_when_saved_as_a_contact` (the name is now saved in the allowlist and still does not match); `today_a_benign_unknown_message_is_real_when_the_model_is_absent` became `a_benign_unknown_message_is_ask_when_the_model_gives_no_answer`. In `allowlist.rs`, `entries_cross_over_between_senders_and_contacts_today` became `numbers_stored_under_senders_still_match_but_contact_headers_do_not` and `display_names_are_headers_to_this_code_and_collide_easily` became `contact_names_never_match_a_sender`. The remaining "today" tests (`a_header_split_by_a_separator_is_collapsed_today`, `only_the_last_ten_digits_count_so_other_country_codes_collide_today`) pin undecided behaviour and are unchanged. Test counts are unchanged: 20 allowlist unit tests, 23 engine tests.
- *product.md handoff (orchestrator to propose to the user):* the Verdicts table's REAL row ("Personal allowlist match, or benign heuristics — nothing else") should now read as *allowlist match, or a message the model cleared*; an unknown message the model never checked is ASK. Not edited here: product.md is the user's document.
- *T5.2 handoff:* the share flow's contact picker passes the picked contact's number as the sender; a skipped picker passes no sender. The engine needs no new API for this.

---

### T1.3c: Contacts' messages go through the model
```yaml
requires:   [T1.3b, T3.2]
fixture-ok: yes
size:       S · mid
owns:       core/src/engine.rs, core/src/allowlist.rs, core/tests/engine.rs, ffi/smoke/ (expectations only, if a routing check changes), lab/runs/tune/ and dev-diary/research/tuning.md (one re-measurement run)
status:     done
```
**User decision (after T3.2):** an allowlisted *personal contact* (a phone number matched in `contacts`) whose message has no risk signal and no link or number is no longer settled. The floor stays REAL, the stage becomes `NeedsModel`, and `finalize(None)` keeps REAL, so a model failure leaves the allowlist's REAL, as decision 1 already does for the link-or-number row. The model can only raise it. An allowlisted **header** (a bank or utility in `senders`), and a number stored under `senders` (a short code), stay settled REAL as today.

**Why:** T3.2 found that 7 of 8 held-out ASK cases finalized REAL without ever reaching the model. They were a contact's odd request (gift cards, "don't call", a changed account), which could come from a hijacked account. On the phone the model is free.

**Done when:**
- the new row is implemented and tested (contact, no risk, no link: floor REAL, `NeedsModel`, `finalize(None)` REAL, and the model can raise it to ASK or FAKE, never lower);
- header and short-code rows still settle REAL;
- the invariant tests pass unchanged, the exhaustive `finalize` test still passes, and the routing table in T1.3, `engine.rs`'s docs and the tests agree;
- the FFI smoke test passes;
- one `clarity-lab tune` run on en-NNN only, with T3.2's final prompt, measures the change (the held-out slice is not re-scored);
- the gate passes.

**Notes.**
- *Code.* `allowlist.rs` gained `AllowSource { Contact, Sender }` and `Allowlist::matches_with_source`; `matches` now delegates to it and returns the same value, so every existing allowlist test is unchanged (one test added). A number in both lists counts as a contact, the cautious reading. In `assess` the allowlist arm picks `NeedsModel` when `signals.any_caution() || from_contact`. `Reason` is unchanged (`Allowlisted`), `Assessment` has no new field, `invariant.rs` and its tests are untouched, `finalize` is unchanged (`finalize(None)` is the floor, REAL).
- *Tests.* `core/tests/engine.rs`: row 4 now covers headers and a short code only (settled); new row 4b covers contact numbers in four formats (floor REAL, `NeedsModel`, `finalize(None)` REAL, `Some(Ask)` ASK, `Some(Fake)` FAKE, `Some(Real)` REAL); the picked-contact assertion in the display-name test moved from settled to `NeedsModel`. The exhaustive finalize test is unchanged because the reason space did not change. `testset.rs` floors pass unchanged. `ffi/smoke/` pins no contact-stage expectation (en-047 has a risk signal), so it is untouched; the smoke test passes.
- *Measurement.* See "Re-measurement after T1.3c" in `research/tuning.md`: dry run 145 to 175 sent; live run `t13c` US$0.1248; ASK finalized REAL 20 to 18; no REAL case went ASK or FAKE.
- *product.md handoff (orchestrator to propose to the user):* the Verdicts table's REAL row should read: "an allowlisted header or short code, or a message the model cleared. A personal contact's message is REAL only if the model does not raise it (a model failure leaves REAL); an unknown message the model never checked is ASK."

---

### T1.3d: Allowlisted headers go through the model too
```yaml
requires:   [T1.3c]
fixture-ok: yes
size:       S · mid
owns:       core/src/engine.rs, core/src/allowlist.rs, core/tests/engine.rs, ffi/smoke/ (expectations only), lab/runs/tune/ and dev-diary/research/tuning.md (one re-measurement run), core/tests/definitions.rs and ffi/tests/surface.rs (the allowlist stage expectations only)
status:     done
```
**User decision (after T1.3c):** every allowlisted sender's message with no risk signal and no link goes through the model. That now covers bank and utility headers and short codes, not only personal contacts. Floor REAL, `NeedsModel`, and `finalize(None)` keeps REAL, so the model can only raise it. No allowlist row stays settled.

**Why:** after T1.3c, 10 of the 18 ASK cases finalized REAL on en-NNN were genuine bills from allowlisted headers ("EMI due", "premium due"). The test-set rubric labels those ASK, and on the phone the model check is free.

**Done when:**
- every allowlist row is `NeedsModel` with `finalize(None)` REAL, and the model raises it or confirms it, never lowers it (tested for a header, a short code and a contact);
- the invariant tests pass unchanged, and the exhaustive finalize test passes;
- the routing table in T1.3, `engine.rs`'s docs and the tests agree;
- the FFI smoke test passes, with only its stage expectations updated (for example `en-001`);
- one `clarity-lab tune` run on en-NNN only, with T3.2's final prompt, measures the change, and held-out is not re-scored;
- the gate passes.

**Notes.**
- *Code.* `engine.rs`'s allowlist arm is now `(REAL, NeedsModel, Allowlisted)` with no condition; the `from_contact` and `any_caution` branching is gone and the module docs and table agree with the T1.3 table. `Allowlist::matches_with_source` and `AllowSource` stay (`allowlist.rs` untouched): the engine no longer uses them, they are public API and have a unit test, so there is no dead-code warning. `invariant.rs` and its tests are untouched; `finalize` is unchanged.
- *Tests.* `core/tests/engine.rs`: the old "settled" assertions for a header, a short code and the no-definitions bank alert were reworked to the new contract (floor REAL, `NeedsModel`, `finalize(None)` REAL, `Some(Real)` REAL, `Some(Ask)` ASK, `Some(Fake)` FAKE) through one shared helper, with a test each for a header (row 4), a short code (row 4a) and a contact (row 4b). Changing those assertions is the user's decision, not a weakened test. The exhaustive finalize test passes unchanged.
- *FFI.* `ffi/smoke/Smoke.java`: `en-001` and the no-definitions allowlist case now expect `NEEDS_MODEL`; the final verdict with no answer is still REAL. The smoke test passes (`JAVA_HOME=~/.local/opt/jdk-temurin-21 ffi/smoke/run-smoke.sh`).
- *Outside `owns`, found by the gate.* Three tests pin the old settled stage and fail until updated: `engine_routes_each_situation` in `core/tests/definitions.rs` (line 572), and `en_001_genuine_otp_from_bank_is_real_settled` and `no_definitions_still_routes_signals_and_the_allowlist` in `ffi/tests/surface.rs` (lines 183 and 236). Each needs only `Stage::Settled` changed to `Stage::NeedsModel` on the allowlisted row. The user then extended `owns` to these two files (allowlist stage expectations only), and only those three assertions were changed; the surface test was renamed `en_001_genuine_otp_from_bank_is_real_and_needs_the_model`.
- *Measurement.* See "Re-measurement after T1.3d" in `research/tuning.md`: dry run 175 to 231 sent; live run `t13d` US$0.1650. REAL cases finalized ASK: 0 of 83; no REAL went FAKE. ASK finalized REAL: 18 to 19. All 10 settled genuine bills now reach the model and it clears every one, so the count of ASK cases finalized REAL did not fall; the structural gain is that no allowlisted message skips the model.
- *product.md handoff (orchestrator to propose to the user):* the Verdicts table's REAL row should read: "an allowlisted sender (header, short code or personal contact) whose message the model does not raise (a model failure leaves REAL), or a message the model cleared. An unknown message the model never checked is ASK."

---

### T1.4: Redaction
```yaml
requires:   []
fixture-ok: yes
size:       S · mid
owns:       core/src/redact.rs
status:     done
```
Deterministic on-device redaction before any submission leaves the phone: OTP-like codes, account, card and Aadhaar-like numbers, phone numbers, masked accounts, e-mail and UPI ids. Currency amounts stay.

Known gaps in the draft:
- URL query strings and path tokens (which can carry a victim id) are kept.
- Personal names and addresses are not touched. Decide what deterministic redaction can promise, and say it in the consent text's terms (T6.1 uses it).
- Bare amounts without a currency mark and years both become `[CODE]`.

**Done when:** a property-style test shows no digit run of four or more survives except a currency amount; redaction is idempotent; what it does and does not remove is listed in the task notes for T6.1.

**Notes.** `redact(text)` runs in this order: links, e-mail and UPI ids, masked accounts, long numbers, spelled-out digits, then any remaining run of four or more digits. It is idempotent, and every pattern uses `\p{N}`, so digits in Devanagari, Malayalam, Arabic-Indic and fullwidth forms count. Placeholders: `[EMAIL]`, `[UPI-ID]`, `[ACCOUNT]`, `[NUMBER]` (nine or more digits), `[CODE]` (a shorter run), `/[PATH]` (a link's path).

Decisions:
- *Links keep scheme and host and nothing else.* User info, port, path, query and fragment are dropped; a path longer than `/` becomes `/[PATH]`. The host is the scam's shape (a lookalike domain, a shortener); the path and query are where a per-victim id lives. This covers `scheme://...`, `www....` and bare `host.tld/...`, including deep links such as `upi://pay?...`. A subdomain can still carry a name in letters (`asha-menon.example`); only digits in it are removed.
- *Names and addresses are not promised.* Finding them in running text needs language understanding, which is not deterministic, so the code does not try and a test pins that it does not. Only digit runs inside an address (house number, PIN code) go, incidentally.
- *A bare number is never kept.* A four-digit year, a bare amount and an OTP look the same to a pattern. Keeping the wrong one leaks a code; dropping the wrong one costs the lab a detail. So `Pay 4999` becomes `Pay [CODE]` and `Pay Rs 4999` stays. An amount is kept only when marked: `₹`, `$`, `€`, `£`, `Rs`, `INR`, `रु`, `rupees` just before it, or `/-`, `rs`, `rupees`, `INR`, `रुपये`, `रुपए`, `രൂപ` just after it (one space allowed). Amounts under four digits are never touched.
- Reading `Rs`/`INR` as a marker is by position only, so an OTP written right after those words is kept; that is the cost of keeping amounts.

For T6.1's consent screen, what it removes:
- Links: everything after the host.
- Phone, card, Aadhaar-like and account numbers of nine or more digits, in any spacing or dashes.
- Masked account numbers (`XX4521`, `**** 9087`).
- E-mail addresses and UPI ids.
- OTP-like codes and any other run of four or more digits, in any script, unless it is marked as a money amount; digits spelled one at a time (`4 8 2 9 1 3`) too.

What it does not remove (say this on the screen):
- Personal names, including in greetings and signatures.
- Street addresses, place names and organisation names, apart from digit runs of four or more inside them.
- Numbers of three digits or fewer, and codes split into groups of two or three (`482 913`).
- Digits written as words (`four eight two`), and letters-only codes or handles.
- Money amounts that carry a currency mark.
- The words of the message and the host of every link.
- Anything in a picture; redaction runs on text only.

Suggested consent wording: "Numbers, codes, e-mail addresses and links' paths are removed. Names and addresses are not found automatically: read the text below and cancel if it contains anything personal." The screen must show the exact string `redact` returns and send that string, nothing re-derived.

Tests (core/src/redact.rs): property-style checks over 10,000 seeded random messages each (ASCII, Devanagari, Malayalam, Arabic-Indic and fullwidth digits; amounts with marks; masked accounts; grouped numbers; links with secret path and query tokens; e-mail and UPI ids): no run of four or more digits survives unless marked as a currency amount, no link secret survives, and redaction is idempotent. Shape tests pin each rule above. A mutation (raising the code threshold) was confirmed to fail them. Handoff: `core/src/lib.rs`'s module doc still says "strips OTPs, account and phone numbers"; T1.1's owner may add "links' paths" there.

---

### T1.5: Test set ★
```yaml
requires:   [T1.2a]
fixture-ok: yes
size:       L · frontier
owns:       testset/
status:     done
```
"A few hundred synthetic messages, labelled REAL / FAKE / ASK" (product.md). The draft has 140 (60 English, 40 Hindi, 40 Malayalam) and a fictional world in `testset/README.md`. This task grows the **English** cases; the Hindi and Malayalam cases are P9's (T9.3) and stay untouched.

Grow the English cases to at least 250, balanced across the three labels, with:
- every family product.md and the brief name (KYC block, courier fee, power disconnection, digital arrest, task scams, lottery fee, relative on a new number, OTP hijack, wrong transfer, reward points, tax refund, remote access, QR-to-receive, investment groups, SIM deactivation, loan fee, customs gift, challan, pension, scholarship, job deposit, romance gift);
- hard cases: look-alike sender headers, OCR noise from screenshots, a genuine message that mentions an OTP or a fee, and a real contact whose account is hijacked;
- a written label rubric in `testset/README.md` (what makes ASK rather than FAKE).

The set is not shown to Carbon in T2.2's prompt, so the gate measures generalisation. Keep a held-out slice the lab never tunes against, marked by the id prefix `en-h-` (a new field would break the loader T1.6 owns, which denies unknown fields).

**Generated candidates.** Hand-written cases need nothing else. Once T1.7's generator lands, this task may also take generated candidates, but only from a **separate run** with its own prompt and, where possible, a different model from the corpus's, each case checked by hand before it is labelled. The held-out slice stays hand-written. No test-set case may duplicate a corpus line (`core/tests/corpus.rs` checks).

**Done when:** at least 250 English cases pass `core/tests/testset.rs`; the rubric is written; the Hindi and Malayalam cases are unchanged.

**Notes.** 307 English cases, all hand-written (no model call, no corpus line): 103 REAL, 104 FAKE, 100 ASK; 141 sms, 116 whatsapp, 50 call. The held-out slice `en-h-001` to `en-h-060` is 20 / 20 / 20 (28 sms, 22 whatsapp, 10 call); the tunable `en-NNN` range is 247 (83 / 84 / 80). Every FAKE family on the list has at least 3 cases (kyc-block, otp-hijack and power-disconnection 7 each); all but pension and romance-gift appear in the held-out slice. Hard cases are tagged in the note: 13 look-alike headers, 8 OCR, 18 genuine OTP or fee mentions, 14 from a real contact's number. Every English note now starts `family:<slug>` (en-001 to en-060 got tags; their texts are unchanged), so per-family counts need no new field. The world gained four senders (`KNKCOR`, `TMRMRT`, `SHKINS`, `GULSCH`) and four contacts, in `allowlist.json` and the README; the README holds the label rubric. Without definitions the floor puts all 103 REAL at REAL, FAKE at ASK 98 / REAL 6, ASK at ASK 43 / REAL 57; 95 of 104 FAKE carry a lexicon risk signal. Lexicon findings for T1.2 (signals.rs untouched): genuine texts that trip it include "one time password" in an OTP delivery (credentials), "Transfer of Rs 500 … successful", "Send me the photos", "forgot to send", "Send your CV" (money), "dress code" next to "tell" (otp), "penalty shootout", "cardiac arrest", "within 5 days", "will be closed on Saturday", "Last date", "expires in 3 days" (urgency), "Your ATM PIN has been changed", "Bring your Aadhaar card", "keep your account number handy" (credentials), "how can I return it" and "delivery fee of Rs 40 was paid" (money). Missed by it on FAKE cases: inflected verbs ("shares the OTP", "move funds", "paid a duty", "needed Rs 60,000"), "recharge Rs 2,000", "will be cut", and OCR swaps (`acc0unt`, `t0day`). For T1.3: sender `AX-ZEPH-BK` normalises to `ZEPHBK` and matches the allowlist (case tagged `lookalike`, labelled ASK). Native review of hi/ml moved to P9, so T1.5u corrections no longer apply here.

---

### T1.7: Distillation corpus ★
```yaml
requires:   [T0.6]
fixture-ok: no
size:       L · frontier · b
owns:       corpus/, tools/generate/, core/tests/corpus.rs
status:     done
```
The evidence Carbon distils from (T2.2): synthetic messages, generated on Featherless with T0.6's recommended model and settings, labelled by scam family. product.md has Carbon distil "scam reports"; real reports carry PII, so this corpus stands in for them.

**From T0.6 (`research/corpus-generator.md`):** no candidate refused the three families tried; every hygiene failure was a phone number (19 to 32% of messages), and real payment brands slipped past the tripwire. So: have the model write placeholders (`{PHONE}`, `{URL}`) and substitute undiallable numbers and `.example` URLs in the client; name the locale (India: rupees, UPI, KYC, PAN/Aadhaar) in every recipe, since unprompted output is US/UK-shaped; send a JSON schema and parse and validate after (DeepSeek drops the opening `[`). **Generator (user decision): `deepseek-ai/DeepSeek-V4-Flash`**, with `huihui-ai/Huihui-CyberStrike-OffSec-35B-abliterated` as the fallback for any family DeepSeek refuses or softens; the recipe records which model wrote each file, and a fallback is used only with the reason logged. Featherless is request-priced: the brief sets a request cap and a credit ceiling.

- `tools/generate/`: the generator client (Featherless's OpenAI-compatible API, key from `FEATHERLESS_API_KEY` via `tools/env.sh`, never printed), the per-family recipes (prompt, model id, settings, seed), and a README. Re-running a recipe regenerates its file. The client caps concurrency at the plan's limit and stops at the brief's request cap.
- `corpus/`: one JSONL file per family (`family`, `channel`, optional `sender`, `text`, `recipe`), covering every family on T1.5's list, at least 30 messages each, plus genuine look-alikes (real bank alerts, OTP deliveries, bills) labelled `genuine` so Carbon learns what a family must not match.
- `core/tests/corpus.rs`: every corpus line passes the test-set hygiene rules (no brand via `brands::find`, `.example` URLs only, undiallable numbers), and **no corpus line duplicates or nearly duplicates a test-set case** (normalized-text match plus a word n-gram overlap threshold; state the threshold). Failing generations are regenerated or dropped, never hand-edited to pass silently; the recipe records the drop rate.

**Corpus and test set stay apart.** The corpus is what the lab learns from; the test set (T1.5) is what the gate scores. A test-set message never enters the corpus, and the corpus never enters `testset/`. If T1.5 takes generated candidates, they come from a separate run with a different prompt and, where possible, a different model, and the held-out slice is hand-written.

**Done when:** every family on T1.5's list has at least 30 generated messages and the genuine look-alikes exist; `core/tests/corpus.rs` passes in the gate; the recipes regenerate the files; the drop rate and generator are recorded in the task notes.

**Notes.** The generator is `deepseek-ai/DeepSeek-V4-Flash` on Featherless for every family at temperature 0.9, with batches of 20 and a JSON schema followed by parse-and-validate. DeepSeek dropped the opening `[` as T0.6 found, and the parser restores it. No family was refused or softened, and no raw answer carried a refusal or disclaimer, so the CyberStrike fallback was never used. The corpus has 871 lines: 22 family files of 30 to 40 lines each, plus `genuine.jsonl` with 60. There are 313 SMS, 330 WhatsApp and 228 call notes. Spend: 121 Featherless requests (one failed with a transient HTTP 401), US$0.0614 of credits (summed `usage.cost`), and about 20 minutes of active wall time, out of a guard of 600 requests, US$2 and 3 hours. A stop on an account usage limit is excluded from the wall time: the ledger's clock was moved forward by the pause.

- **Placeholders, tried on one batch first.** With `{PHONE}`, `{URL}` and `{UPI}` filled by the client, the probe batch had **no number or URL failures** (T0.6 lost 19 to 32% of lines to those). But the Indian locale made DeepSeek name real Indian banks: 16 of 20 lines were dropped, 14 of them on `brands::find`. A stricter "invent every name" rule still lost 12 of 20, and the leaks included a portmanteau ("CityKotak") and real banks absent from `brands.rs` ("Bank of India", a real small-finance bank). The fix was to have the model write `{BANK}` and `{ORG}` and let the client fill them from invented pools. The probe drop rate then fell to 1 of 20 (5%). Genuine SMS also use a `{HEADER}` sender built from the substituted name, because the model wrote real bank codes as headers (`HDFC-ALRT`, `PNB-ALRT`).
- **Drop rate per family** (generated, dropped, written): challan 40, 12%, 35; courier_fee 40, 2%, 39; customs_gift 40, 10%, 36; digital_arrest 40, 10%, 36; investment_group 60, 25%, 40; job_deposit 60, 22%, 40; kyc_block 40, 25%, 30; loan_fee 40, 18%, 33; lottery_fee 41, 17%, 34; otp_hijack 40, 15%, 34; pension 40, 0%, 40; power_disconnection 40, 25%, 30; qr_to_receive 60, 28%, 40; relative_new_number 40, 0%, 40; remote_access 60, 25%, 40; reward_points 40, 0%, 40; romance_gift 40, 18%, 33; scholarship 60, 22%, 40; sim_deactivation 40, 15%, 34; task_scam 60, 32%, 40; tax_refund 40, 2%, 39; wrong_transfer 40, 5%, 38; genuine 120, 2%, 60. Overall, 164 of 1,121 lines (14.6%) were dropped. The causes: malformed or real-code sender headers 81; `brands::find` 51 (named apps in remote_access, task_scam and qr_to_receive); the local mark lists 17; Hinglish 7; stray placeholders 4; near duplicates within a family 2; a diallable number 1; an `@` handle 1. No line was dropped as close to the test set. Each recipe's counts are in `tools/generate/runs/<recipe>.json`.
- **Near-duplicate rule:** the dedup key is `normalize` with every URL replaced by `url`, every digit run by `0`, and all punctuation removed. Two texts are near duplicates when their keys are equal or the Jaccard similarity of their word 3-gram sets is **at least 0.4**. Against the current test set (60 English cases), the closest corpus line scores 0.26, six lines score 0.2 or more, and the median is 0.04. A test checks that the rule catches copies with changed amounts, links and numbers.
- **Hygiene beyond `brands.rs`:** `core/tests/corpus.rs` keeps three local lists until T1.1 extends `brands.rs`. `EXTRA_MARKS` holds whole words: the brief's payment marks plus Monzo, more Indian banks, couriers, public bodies (RBI, CBI, TRAI, UIDAI and others), apps and device marks. `EMBEDDED_MARKS` matches inside a word ("CityKotak"), and `HEADER_MARKS` matches inside sender headers (`SBIINB`). The generator reads these lists and the threshold from the test file, so the two cannot drift. The corpus is also checked to be English only: no Devanagari or Malayalam script, and Hinglish is dropped by the generator. Every line names an existing recipe.
- **Known weaknesses, left unedited:** call notes sometimes end with the recipient's reaction ("I refused"); a few `{ORG}` fills sit oddly in context ("Jal Seva Board broadband"); and one genuine gas bill says to pay "via UPI … on our app". Lines are regenerated or dropped, never hand-edited, so these stay as written.

---

### T1.1a: Brand tripwire absorbs the corpus lists
```yaml
requires:   [T1.1, T1.7]
fixture-ok: yes
size:       XS · light
owns:       core/src/brands.rs, core/tests/corpus.rs
status:     done
```

**Reopened and resolved.** Closed as `done` without a review pass and reopened pending `review-p1`; the P1 independent validation ("P1 closed", README handoff log) re-verified the implementation (572b5ca). Stays `done`.
T1.7's corpus test keeps local mark lists (`EXTRA_MARKS`, `EMBEDDED_MARKS`, `HEADER_MARKS` in `core/tests/corpus.rs`) for real Indian banks, couriers, public bodies and apps the generator reached for, marks hidden inside words ("CityKotak") and inside sender headers ("SBIINB"). Move what belongs in the shared tripwire into `brands.rs` (substring matching for distinctive marks and for headers, without flagging ordinary words), shrink the local lists to match, and keep every test-set, corpus and validation test green.

**Done when:** `brands.rs` catches every mark the local lists caught, the local lists are gone or justified, and the gate passes.

**Notes.** Moved all whole-word marks from `EXTRA_MARKS` into `BLOCKED` (minus spaced variants that are ordinary phrases: "phone pe", "pay tm", "g pay", which produced a false positive on hi-029). Added `BLOCKED_EMBEDDED` + `find_embedded` and `BLOCKED_HEADER` + `find_header` for substring matching of distinctive marks and sender-header codes. Emptied the three local lists; `extra_marks()` now returns a never-matching regex when empty. `corpus.rs` hygiene now consults `brands::find_embedded` and `brands::find_header`; sender check retains a fallback over the (now empty) local lists. Updated `tools/generate/generate.py` to read the new constants and to handle empty lists. Gate passes (core + workspace).

### T1.5a: Replace held-out cases the lexicon was tuned on
```yaml
requires:   [T1.5, T1.2a]
fixture-ok: yes
size:       XS · light
owns:       testset/
status:     done
```

---

### T1.2b: English lexicon and normalize follow-ups
```yaml
requires:   [T1.2a]
fixture-ok: yes
size:       S · light
owns:       core/src/signals.rs, core/src/normalize.rs, core/tests/signals.rs, core/tests/benign/
status:     done
```
Owner of the English lexicon findings that arrive between T1.2a's close and P9 (T9.1 owns the files but must leave English unchanged until then). Opened with one finding attached from T1.5a's close:

- The 1-for-l OCR fold: "Verify bank detai1s" (en-h-062) hides "bank details" because `normalize`'s digit-as-letter table maps `1 → i` and never `l`. Decide soundly whether `1 → l` can join the table (watch digits, amounts, "A1B2C3"-style codes and the existing tests: `reads_digits_inside_words_as_letters`, `real_digits_are_never_rewritten`) or whether the credential branch should read "detai1s"-shaped tokens some other way. The case stays as written either way (it is held-out and honest).

**Done when:** the en-h-062 finding is fixed or explicitly rejected with the reasoning recorded in the task notes; the benign false-positive rate stays 0; the English FAKE signal-recall floor holds at 0.97 on the current set (104/107 today; the margin tolerates no additional silent FAKE case); the invariant tests are unchanged; Hindi, Malayalam and romanised entries are untouched.
T1.2a tuned the lexicon against four held-out cases: FAKE `en-h-024`, `en-h-031`, `en-h-037` and ASK `en-h-058` (the orchestrator's T1.2a brief said "the full set" without excluding the slice). By the rule in `testset/README.md`, move each into the tunable `en-NNN` range (new ids, same text and label) and hand-write a fresh held-out case in its place: same label, same family or kind, different wording, not seen by any tuning step. Keep the slice at 20/20/20.

**Done when:** none of the four texts carries an `en-h-` id; the slice is still 60 cases at 20/20/20; the gate passes (the lexicon recall floor and corpus near-duplicate check included).

**Notes.** Id mapping: `en-h-024` → `en-248`, `en-h-031` → `en-249`, `en-h-037` → `en-250`, `en-h-058` → `en-251` — ids only; each moved line is byte-identical otherwise (verified by diffing against the previous commit). Fresh hand-written held-out cases: `en-h-061` (FAKE, digital-arrest), `en-h-062` (FAKE, tax-refund, `hard:ocr`), `en-h-063` (FAKE, customs-gift), `en-h-064` (ASK, unverified-caller). The slice stays 60 at 20/20/20; the tunable `en-NNN` range grows to 251 (83 REAL / 87 FAKE / 81 ASK); English totals are now 311 cases (103 / 107 / 101). Hindi and Malayalam untouched. The world gains nothing: the one new header, `JD-ITRFD`, is a scam sender, and scam senders are not allowlisted.

- *Wording.* `en-h-061` swaps the cyber-police SIM-fraud video call for a "police officer" citing a money-laundering case with arrest "by tonight" and a transfer to a "safe government account" (the old case's "move funds for 'verification'" becomes "transfer Rs 2,50,000 … for checking"). `en-h-062` keeps the OCR-noisy tax-refund SMS kind but drops the "INCOME TAX REFUND" opener and the `acc0unt no` credential for a refund-approval shape with stray spacing in the amount and a 1-for-l misread in "detai1s". `en-h-063` replaces gold coins and a duty paid "into an officer's account" with a cousin's gift parcel held at the customs office and a clearance charge over UPI. `en-h-064` replaces the gas-agency subsidy story (bring Aadhaar and passbook) with a telecom-office caller confirming address and date of birth. All four follow the README's world and rubric: invented names, `.example` URLs, no brand, no diallable number.
- *Measured.* English FAKE signal recall on the new set: **104/107 = 0.972** (floor 0.97 holds). The fresh cases: `en-h-061` money + urgency, `en-h-063` money, `en-h-064` no signal (ASK, model-routed — matches its label, like `en-h-050`). **`en-h-062` carries no risk signal** (link only, caution): "Verify bank detai1s" hides "bank details" behind a 1-for-l OCR misread that `normalize`'s fold table (1 → i, never l) does not undo, so the credential branch misses and the case is model-routed. The case was written in one pass and left exactly as written, per the honesty rule; the silent miss is a lexicon finding for the T1.2 line, not a defect in the case. Margin after this: the floor tolerates no further silent FAKE case (103/107 = 0.963 would fail).
- *Outside this task's `owns`, left alone.* The recall test's comment in `core/tests/signals.rs` still says "the full 307-case English set (104 FAKE)"; the set is now 311 (107 FAKE). The file is T1.2a's; its owner may refresh the comment. (The P1 review pass refreshed it.)
- Gate: `./tools/check.sh` green from the worktree — fmt, clippy, the full suite (recall floor, testset hygiene, undiallable numbers, no-REAL-with-risk-signal, and the corpus near-duplicate check against the four new texts) and the secret scan.

**T1.2b notes (the decision).** The en-h-062 finding is **fixed by option (b): the credential branch reads the post-fold shape; `1 → l` does not join the fold table.**

- *Why not `1 → l` in the fold.* `1` is the one genuinely ambiguous digit: a screenshot confuses it with both `i` ("cred1ted", the shape en-111's genuine alert carries and `reads_digits_inside_words_as_letters` pins) and `l` ("detai1s"). A single `l` reading would break that protected test and hide real 1-for-i noise; the single `i` reading is what the table already does. "Extend, never weaken" pins the fold at `1 → i`.
- *Why not both readings at the matcher.* The engine's pipeline is `detect_normalized(&normalize(msg.text))` (`core/src/engine.rs`, outside this task's owns): the matcher sees only the once-folded text, and the l-reading is unrecoverable from "detaiis". Re-reading ordinary i's as l's inside the matcher would invent words ("wili" → "will"); threading both readings through needs an engine change or a normalize output change that breaks the pinned fold tests. A positional heuristic inside the fold (read 1 as l after an i) was also rejected: "mi1d" would fold to "mid", a wrong word, and the fold's output is a contract shared by brands, definitions and the corpus dedup keys.
- *The fix.* After the fold, a 1-for-l misread is an extra `i` where the word has its `l`. The credential branch's five "details" phrases (bank, account, card, net-banking, login) read that letter as either reading: `detai[li]s` matches "details" and the folded noise form "detaiis", and nothing else ("detalis" does not match). A lexicon alternative that literally kept the digit would be dead code — an inside-word digit never survives the fold — so the pattern reads the shape the matcher actually sees. Sound: it can only widen toward suspicion, and it admits no English word beyond "details" itself.
- *Scope.* The same residue can hide urgency words ("b1ocked" → "biocked"), politeness ("p1ease" → "piease") and word-initial forms ("1ogin"); no finding or test-set case carries any of them, and the lexicon widens on evidence, so they stay untouched. The rule is recorded on the fold (`normalize.rs`'s doc comment) and on the credentials branch; T1.2b stays the owner if a finding arrives.
- *`normalize.rs` is unchanged in behaviour.* The decision is recorded in the fold's doc comment and pinned by a new test (`one_is_ambiguous_and_keeps_the_i_reading`: "cred1ted" → "credited", "detai1s" → "detaiis"); `reads_digits_inside_words_as_letters` and `real_digits_are_never_rewritten` pass unedited.
- *Measured* (`cargo test -p clarity-core --test signals -- --nocapture`): English FAKE signal recall **104/107 = 0.972 before, 105/107 = 0.981 after** — en-h-062 now carries credentials; the misses are en-019 and en-139, the task-scam openers left to the definitions. Benign corpus 253 → 255 lines (two probes: the noise form "detaiis" inside a non-credential phrase, and an ask-shaped sentence with unqualified "details"); benign risk rate **0 before and after** (link 1 and phone 0 are caution-only and unchanged). The recall floor's comment in `core/tests/signals.rs` is refreshed: one further silent FAKE case still holds (104/107 = 0.972 ≥ 0.97); two (103/107 = 0.963) fail.
- *Only en-h-062's signals changed.* Every other "details" on the set is a clean spelling that already matched where qualified (the FAKE cases) or is unqualified (en-188, en-222, the benign lines); the only other letter-1-letter token is "cred1ted" (en-111), which the fold already reads correctly. The case text is byte-identical (sha256 checked against main); `testset/`, `invariant.rs` and `lib.rs` are untouched; Hindi, Malayalam and romanised entries are untouched.
- *Why the signal matters more than the verdict.* en-h-062's floor was already ASK through its link caution. The safety value is the invariant's input: the same ask without the link ("Verify bank detai1s to credit") from an unknown sender is today floor REAL on the benign row, where a model answer of REAL settles REAL (`finalize(Some(Real))` — no risk signal, so `enforce` cannot raise it). With the credentials signal the floor is ASK and even a model REAL stays ASK (`exhaustive_risk_is_never_real`).
- *Gate.* `./tools/check.sh` exit 0 from the worktree: fmt, clippy, the full workspace suite (recall floor, benign rate, testset hygiene, corpus near-duplicates, v1 pins) and the secret scan.

---

### T1.2c: Move the tuned held-out case out of the slice
```yaml
requires:   []
fixture-ok: yes
size:       XS · light
owns:       testset/, core/tests/signals.rs (the recall-floor comment only)
status:     done
```
Finding from orchestrator opus-a on T1.2b: the credentials fix (`detai[li]s`) was written to catch en-h-062, a held-out case, so the case is no longer unseen and every future held-out number would include a case the lexicon was fitted to — the same slip T1.2a made and T1.5a undid. The fix itself is judged sound and stays. As T1.5a did:

- Move en-h-062 to en-252: text, label and note byte-identical, only the id changes.
- Hand-write a fresh held-out FAKE case in its place (next free held-out id): tax-refund family or kind, OCR noise, different wording, not seen by any tuning step — written in one pass and left exactly as written, per the honesty rule. If it carries no signal, that is an honest result to record; never reword it to trip the lexicon.
- Keep the slice at 20/20/20; the tunable range grows to 252.
- Re-measure English FAKE signal recall on the new set and report it against the 0.97 floor (105/107 today; the margin tolerates one more silent FAKE case).
- Sweep for active pins of the en-h-062 id: core/tests, lab/tests (tune held-out separation). The T3.2 held-out record in `research/tuning.md` and the diary notes stay as history. The recall-floor comment in `core/tests/signals.rs` is T1.2b's refreshed line — its id reference and margin arithmetic follow the swap (comment only; owns extended for exactly that, no code).
- The safety invariant is untouched; Hindi and Malayalam are untouched.

**Done when:** none of the en-h-062 text carries an `en-h-` id; the moved line is byte-identical apart from the id; the slice is still 60 at 20/20/20; recall is re-measured and reported against the floor; no active test or code pins en-h-062; the gate passes.

**Notes.** Id mapping: `en-h-062` → `en-252` — id only; the moved line is byte-identical otherwise (sha256 of the id-normalised line matches the old line's), and it joins the end of the tunable block after en-251, as T1.5a's four did. Fresh hand-written held-out case: `en-h-065` (FAKE, tax-refund, `hard:ocr`), sender `AD-TAXRFD` — a scam sender, not allowlisted, so the world gains nothing. The case was written in one pass and committed (`bfbf007`, `241271a` after the landing rebase) before any measurement, per the honesty rule, and never reworded:

- *Text.* `TAX REFUND Rs 7,2 50 on h0ld` / `PAN mismatch. Update n0w at` / `http://refund-kyc.example` — the refund-held-for-PAN-verification shape with stray spacing in the amount and 0-for-o OCR noise; `.example` URL, no names, no number, no brand.
- *Slice and totals.* The slice stays 60 at 20/20/20; the tunable `en-NNN` range grows to 252 (83 REAL / 88 FAKE / 81 ASK); English totals are 312 (103 / 108 / 101). Hindi and Malayalam untouched.
- *Measured* (`cargo test -p clarity-core --test signals -- --nocapture`): English FAKE signal recall **106/108 = 0.981** (floor 0.97 holds). The fresh case carries credentials (PAN) and link; the only misses remain en-019 and en-139, the task-scam openers left to the definitions. Benign false-positive rate 0.00% on 255 lines (link 1, phone 0, caution-only). Margin: one further silent FAKE case still holds (105/108 = 0.972); two (104/108 = 0.963) fail. The recall-floor comment in `core/tests/signals.rs` follows the swap — set size, measured numbers, the case's current id and the margin arithmetic (comment only; commit 87e1f69).
- *Sweep* (`grep -rn "en-h-062"` from the worktree root, excluding `.git` and `target`): **no active test or code pins the id.** Mentions found and classified: the `core/tests/signals.rs` floor comment names the T1.5a finding's history and states the case's current id is en-252 (this task's owns, updated); the dev-diary task and handoff records (`PHASE-1-core-contracts.md`, `README.md`, and `PHASE-2-lab.md`'s T2.3 repair note listing en-h-062 in the recorded gate report) are history; the committed run records `lab/runs/tune/final-held-out/cases.jsonl` (T3.2's held-out run) and `lab/runs/v1/repair.gate.json` (v1's gate report) are past measurements left untouched — rewriting a committed run record would falsify evidence.
- Gate: `./tools/check.sh` exit 0 from the worktree.

---

### T1.2d: Read the risk lexicon on both foldings of 1 (optional follow-up)
```yaml
requires:   []
fixture-ok: yes
size:       S · light
owns:       core/src/normalize.rs, core/src/signals.rs, core/src/engine.rs, core/tests/benign/, core/tests/signals.rs
status:     done
```
Optional, low priority; opened from opus-a's review of T1.2b so the finding has an owner. T1.2b's fix covers only the "details" phrases; other 1-for-l OCR misreads ("bi11", "a1ert") are still missed. A more general approach runs the risk lexicon on both foldings of "1" (as i and as l) and takes the union of the signals — fail-safe, since it can only raise suspicion — but it needs a benign-corpus false-positive check. **Decision made at claim time (orchestrator zcode, 2026-11-15, user dispatched the task): the union lives at the engine layer** — normalize's single output is a pinned contract shared with brands matching and the corpus dedup keys, so it gains a second reading rather than changing shape, and the engine unions the risk signals over both readings. `owns` is extended to core/src/engine.rs for exactly that union (the task text pre-authorised this extension).

**Done when:** the decision is recorded; if pursued, the union is proven fail-safe by test and the benign false-positive rate stays 0; if rejected, the reasoning is recorded and the residual stays named in the notes.

**Notes.** Pursued and implemented as decided: `normalize`'s behaviour is unchanged (its single output stays the pinned contract), `normalize.rs` gains a second reading, and the union lives at the engine layer.

- *Code.* `normalize.rs`'s fold is parameterized on what a `1` between two letters reads as: `normalize` keeps `1 → i` (identical output; the protected fold tests pass unedited) and a new crate-private `normalize_l` reads `1 → l` — same table, same both-sides-letters rule. `signals.rs` gains a crate-private `Signals::union` (field-wise OR, documented as a superset that can only raise suspicion); `detect`, `detect_normalized` and every pattern are unchanged. `engine.rs`'s `assess` computes `unioned_signals`: the lexicon on the canonical fold and on the l-reading, unioned. That one call is the whole union — definitions still scan the canonical fold alone (brands matching and the corpus dedup keys share that contract), the routing table, the verdict logic and `invariant.rs` are untouched (zero-diff), and no new verdict path exists.
- *Scope honesty: what the readings can and cannot differ on.* Both passes keep the both-sides-letters rule, so a digit at a word edge, next to another digit or next to punctuation is real in both: amounts ("Rs 100"), masked accounts (XX4521), OTP codes and phone numbers read identically, and word-initial forms ("1ogin") and doubled-digit forms ("bi11", "wi11", "te11") stay out of reach of both readings. The readings differ only on a `1` with a letter on each side — exactly the shapes where a screenshot could have drawn either letter. More is therefore not safely reachable without widening `digit_as_letter`'s adjacency rule, which is out of scope and protects amounts and OTPs; no widening was made, and the residual stays named here.
- *What it catches now.* Inside-word 1-for-l misreads: "wi1l be blocked" folds to "will be blocked" (urgency), "kind1y recharge" to "kindly recharge" (money), "insta1l the app" to "install the app" (credentials), "detai1s" to "details" (credentials — the `detai[li]s` phrases keep covering the canonical fold's residue for single-reading callers). Each has a test showing the canonical `detect` misses it and the engine catches it (`the_l_reading_catches_what_the_i_reading_misses`).
- *Fail-safe, proven by test.* `Signals::union` is a field-wise OR, so the union is a superset of the canonical reading by construction; the property is pinned twice: a seeded sweep of 20,000 arbitrary inputs (letters, digits, word punctuation, heavy in `1`) asserts the engine's signal set keeps every canonical signal (`the_union_is_a_superset_over_arbitrary_inputs`), and the same holds over every positive and negative fixture of the lexicon's branch table, whose positives must still fire through the engine (`the_union_is_a_superset_over_the_branch_fixtures`).
- *The stop condition, pinned.* The test set's only letter-1-letter tokens are en-111's "cred1ted" (REAL) and en-252's "detai1s" (FAKE); neither changes signals under the union, so no REAL case gains one — and that hygiene contract is now pinned for the union in `core/tests/signals.rs` (`real_labels_carry_no_risk_signal_under_the_union`, every language), beside the single-reading half in `core/tests/testset.rs` (untouched, not this task's file).
- *Measured* (`cargo test -p clarity-core --test signals -- --nocapture`): benign false-positive rate **0.00% before and after**, over 255 lines before and 262 after — seven probe lines with 1-for-l noise ("cred1ted", "detai1s", "kind1y", "fi1e", "p1ease", "b1ock", "wi1l") that must stay clean under both readings; link 1 and phone 0 (caution-only) unchanged. English FAKE signal recall **106/108 = 0.981 before and after** — the test set's two noise tokens were already covered (en-252 through the details phrases, en-111 an i-word), so the union changes no case's signal set; the misses stay en-019 and en-139, the task-scam openers left to the definitions. The floor comment in `core/tests/signals.rs` now states the measurement runs over the engine's unioned signals (a superset of the canonical fold's, so the floor only tightens); the margin arithmetic is unchanged (105/108 = 0.972 holds, 104/108 = 0.963 fails).
- *Measurements run through the engine.* `benign_false_positive_rate` and `english_fake_signal_recall` now measure `assess`'s signal set (no definitions, empty allowlist), so both exercise the union the routing and the invariant actually see, not the single-reading `detect`.
- *Untouched.* `invariant.rs` and its tests are zero-diff; the protected fold tests (`reads_digits_inside_words_as_letters`, `real_digits_are_never_rewritten`, `one_is_ambiguous_and_keeps_the_i_reading`) pass unedited; the engine routing tests pass unedited (no routing fixture carries a between-letters `1`); Hindi, Malayalam and romanised entries are untouched, and Devanagari and Malayalam letters are not ASCII, so no digit folds in either reading of those texts.
- Gate: `./tools/check.sh` exit 0 from the worktree (fmt, clippy, the full workspace suite — recall floor, benign rate, testset hygiene, corpus near-duplicates, v1 pins — and the secret scan).

---

### T1.6: Gate and evaluation
```yaml
requires:   [T1.1]
fixture-ok: yes
size:       S · mid
owns:       core/src/gate.rs, core/src/testset.rs, core/tests/testset.rs
status:     done
```
**Reopened and resolved.** Closed as `done` without a review pass and reopened pending `review-p1`; the P1 independent validation ("P1 closed", README handoff log) re-verified the implementation (75e6303). Stays `done`.
The lab gate, run before any definitions version ships: valid (T1.1), zero REAL-set false FAKEs, FAKE recall no worse than the previous version. Plus the test-set loader and its hygiene checks (no brands, reserved URLs, undiallable numbers, no REAL label with a risk signal).

Known gaps in the draft:
- Recall is overall only. Report per language (so English can be gated alone until P9) and per family, and on the held-out slice separately (T1.5).
- No machine-readable report. The lab (T2.1) needs the gate result as JSON.
- ASK-labelled cases are not measured (an ASK called FAKE is not a failure, but count it).
- A family that never fires is a warning only. Keep that, but list them in the report.

**Done when:** the gate's three rules each have a failing and a passing test; the report serialises to JSON with per-language and held-out numbers; the test-set hygiene checks run on every `cargo test`.

**Notes.** `Report` gains `by_language: BTreeMap<String, Box<Report>>` (one entry per `Lang::ALL` code, flat evaluation of that language's cases), `held_out: Option<Box<Report>>` (cases whose id starts with `<lang>-h-`, currently none in the 140-case set), and ASK counters `ask_total`, `ask_called_fake`, `ask_called_ask`, `ask_called_real`. `evaluate` keeps its signature and partitions internally via a `partition` flag so sub-reports do not recurse infinitely. `Box` is required because `Report` is now recursive. `GateResult` unchanged and already serialises. Tests added: `gate_fails_on_invalid_schema`, `gate_passes_when_recall_not_dropped`, `ask_called_fake_is_counted`, `report_serializes_to_json`. All gate checks pass.

---

## Exit criteria

- [x] T1.1 to T1.7 done, with every follow-up closed by its review pass (T1.1a, T1.1b, T1.2a, T1.2b, T1.2c, T1.2d, T1.3b, T1.3c, T1.3d, T1.5a).
- [x] The corpus and the test set share no case (T1.7's check passes against T1.5's full set).
- [x] The contracts freeze: `Definitions`, `Family`, `Verdict`, `Signals`, `Assessment`, `Hit`, the routing table and the test-set case format. A later change is the orchestrator's call and updates fixtures in the same commit.
- [x] The invariant tests are exhaustive and pass; no task weakened one.

---

### T1.1c: The brand tripwire catches misspelt marks
```yaml
requires:   [T1.1a]
fixture-ok: yes
size:       S · frontier
owns:       core/src/brands.rs, core/tests/ (its tests), brain/tests/run.rs (`with_no_removal_records_nothing_is_blocked` only, extended at validation)
status:     in-review
```
From T6.6: Carbon wrote "cisef personnel buying", a one-letter misspelling of a listed public-body mark, and the tripwire passed it; the brain's removed-ids block kept this case out, but a new id would not be caught. Decide and implement a rule that catches near-misses of listed marks (for example edit distance 1 for marks of four or more letters, on word tokens) without flagging ordinary words: T6.6's grep shows distance-1 hits such as canada/canara, delivery/delhivery and apply/apple, so a plain distance rule needs an exception list or a length and context rule. Definitions v1 and the v2 candidate must still pass; the case above must fail.

**Done when:** "cisef" and the other recorded near-misses are caught; v1 and v2 pass unchanged; the rule and its exceptions are documented in the file; the gate passes. Frozen-contract note: this tightens the tripwire only; no schema, verdict or signal change.

**Notes.** `brands::find` keeps its exact whole-word pass unchanged, then adds a near-miss pass (`find_near`) under a rule documented in the `brands.rs` module doc, "Near-misses":

- *Opt-in marks.* Only the 38 marks in `BLOCKED_FUZZY` match loosely: 21 public bodies and services (cisf crpf sebi irda irdai epfo npci uidai irctc ippb bsnl mtnl kseb tneb bescom msedcl mahadiscom tangedco parivahan mparivahan digilocker) and 17 distinctive commercial marks (hdfc icici kotak paytm phonepe mobikwik razorpay flipkart swiggy zomato whatsapp indusind airtel paypal truecaller anydesk teamviewer). A distance rule over the whole list over-fires on ordinary words across the repository (canada, delivery, apply, phone, email/gmail, repay/rupay, finance/binance, user/uber, room/zoom, data/tata, train/trai, buses/bses, smart/dmart, grow/groww), so those marks, every three-letter mark, `umang` and `bandhan` stay exact, each with its reason in the file.
- *Word tokens, length decides the edit.* Normalized text splits into words on non-alphanumerics; ASCII words only. A mark of four letters or fewer matches one inserted letter only (an acronym spelt with a vowel, "cisef"); a deletion or substitution there is another acronym or word (csf, cis, semi). Five letters or more: one insertion, deletion, substitution or adjacent swap. A hit reads `"<word> (near <mark>)"`, so the gate says `names a third-party mark ("cisef (near cisf)")`.
- *Exceptions.* `NEAR_MISS_ORDINARY` holds one word, `tomato` (one substitution from `zomato`). Every fuzzy mark was checked against every word in the repository's text files: no other ordinary word sits one edit away.
- *Regex escapes (found during the task, fixed at the orchestrator's request).* A definitions regex such as `\bsebi` or `\brbi\b` hid the mark inside the token "bsebi", for exact marks too. `find` now reads a backslash escape of an ASCII letter (`\b \B \s \S \d \D \w \W` and the like) as a space before matching; an escaped backslash stays as it is. v1, v2 and the held candidate uncovered no new mark.
- *Evidence.* `brands.rs` unit tests pin the near-misses caught (19, including Carbon's phrase and "C1SEF"), the ordinary words not flagged (22 phrases, T6.6's distance-1 list among them), the insertion-only rule for short marks, the list invariants, the escape cases (`\bsebi`, `\brbi\b`, `(?i)\bpaytm`, `\bcisef`) and the unchanged exact results. `core/tests/brands.rs` loads `definitions/v1.json`, `definitions/v2.json` and `lab/runs/t6.6/v2-candidate/gemini-4-carbon/held/v2.json` (no issues; `load` succeeds) and T6.6's compare answer `lab/runs/t6.6/compare/gemini-4-carbon/held/v2.json`, which now has exactly one brand issue, on `army-buyer-advance`, containing "cisef (near cisf)". The corpus, test-set and benign-line tests stay green under the stricter `find`.
- *Brain test (owns extended at validation).* `brain/tests/run.rs::with_no_removal_records_nothing_is_blocked` pinned the gap: with no removal records it expected Carbon's step-3 answer to publish `army-buyer-advance`. It now asserts the new truth: `blocked` is still empty (the test's point), the gate fails the run with exactly one brand failure, on that family, containing "cisef (near cisf)", and no `v2.json` is published.
- Gate: `./tools/check.sh` green from the worktree.

**Review (review-p1d).** Every Done-when clause was re-run from `zcode/review-p1d-p2g` off `main 7a240eb`, offline: no model call, no cloud, no phone. The old `find` (`core/src/brands.rs` at `1e8383c^`, taken with `git archive`) was compiled beside the landed crate, so each comparison below runs both on the same input.

- **Clause 1, "cisef" and the other recorded near-misses are caught: holds.** `cargo test -p clarity-core --lib brands` passes 11 tests and the brain test by name passes; `cargo test -p clarity-core` passes 181. The filter `brands` does not reach the two tests in `core/tests/brands.rs`, because neither name contains it; they pass under `cargo test -p clarity-core --test brands`. My own inputs: "cisef personnel buying" gives `cisef (near cisf)` in every case form and behind each of `-`, `_`, `.` and `,`. I read "the other recorded near-misses" as T6.6's distance-1 list: all of it is ordinary words and one regex artefact, and none is flagged. The only misspelling the records hold is "cisef" (six places under `lab/runs/`); "C1SEF" is in no record, so its test is the implementer's own addition. Not caught, because the rule is whole-word and one letter: a near-miss glued into a longer word ("cisefwale"), one split by punctuation ("c!sef"), and two letters of change ("ciseef").
- **Clause 2, v1 and v2 pass unchanged: holds.** `Definitions::load` returns no issue for `definitions/v1.json` (34 families), `definitions/v2.json` (36 families) and the held candidate, and refuses T6.6's compare answer with exactly one issue, `Brand` on `army-buyer-advance`: names a third-party mark, "cisef (near cisf)". All four files have the same blob id at `1e8383c^`, at `main` and in the tree, and nothing under `definitions/` changed. The phone's bundled pack is byte-identical to v1 and loads.
- **Clause 3, the rule and its exceptions are documented in the file: holds after this review.** Three sentences said what the code does not do (finding 3); they are fixed on the branch.
- **Tightening only: true on every real text, false in general.** Old and new `find` over the 579 tracked text files, each as a whole file, line by line, and as decoded JSON strings including the recorded model answers: 174,065 inputs. None is flagged by the old code and not the new. Twenty-four distinct inputs are flagged only by the new: Carbon's phrase in the compare answer and its recordings, and comments and notes quoting it or `\bsebi`. On the regex surface the reading only adds: 218 of 219 marks behind `\b` were missed before and are caught now. The exception is finding 1.
- **(a) Finding 1, should fix, owner T1.1c's implementer: the escape reading is given to plain text, and there it loses exact hits.** `find` now reads a backslash followed by an ASCII letter as an escape in every text it is given, regex or not. It reaches the text fields: `hygiene` in `core/src/definitions.rs` calls `brands::find` on `id`, `impersonates`, `phrases` and every language of `name`, `explanation` and `action`, as well as on `regex` and `sender_patterns`; the corpus, test-set and benign-line tests call it on message texts and senders. In a phrase a backslash is an ordinary character, and the letter after it is the mark's first letter: `C:\sbi\kyc.exe` was flagged `sbi` and is now flagged nothing. Over all 219 listed marks behind one backslash, 175 lose their hit, 29 are still caught but reported as a mangled near-miss (`\ajio` as `jio`), and the 15 Indic-script marks are unchanged. No real text is affected: not one of the 174,065 inputs, and v1, v2, the candidate and the bundled pack all load. So this is small in practice, but it is a lost exact hit, and the task's note says the tripwire only tightens. Smallest fix, inside T1.1c's owns: in `find`, run the exact pass on the raw text as well as on the escape-stripped text. That gives back the old false positives on regexes (`\tata` read as `tata`), which the file's own rule tolerates, and loses nothing. A narrower fix, stripping escapes only where `hygiene` has `is_regex`, needs the one call in `core/src/definitions.rs` added to owns. With a test for the plain-text case I would not expect this to need a second review pass.
- **(b) Finding 2, should fix, the user's decision: ordinary words one edit from a fuzzy mark are flagged.** Inside the repository the implementer's check holds: every word of the tracked text files (22,384 distinct words) gives 29 near-miss hits, and each is a mark or a misspelling the tests wrote themselves. Outside it, 103,603 words from the English dictionaries on this machine, and a reading of every mark's full one-edit neighbourhood, give the list below; every word on it was run through the landed `find`.
  - *Dictionary words:* `papal` (paypal), `phoneme` (phonepe), `besom` (bescom), `twiggy` (swiggy). Rarer English not in those dictionaries: `pomato`, `somato` (zomato), `wiggy`, `swaggy` (swiggy), `artel` (airtel).
  - *Given names:* `payal` and `jaypal` (paypal), `udai` (uidai), `sebin` (sebi), and the nickname `cici` (icici).
  - *A place:* `kota` (kotak).
  - *Other companies' names:* three, two near kotak and one near airtel. Rejecting them is right; only the label is wrong.
  - *Words of Hindi, Urdu and Bengali in Latin letters:* `vidai`, `bidai` (uidai), `irada` (irda), `paribahan` (parivahan).
  - *Recommendation:* **paypal and kotak leave `BLOCKED_FUZZY`.** Their exact forms stay in `BLOCKED` and `BLOCKED_EMBEDDED`, so exact and glued are still caught. Paypal has three ordinary neighbours, a model seldom misspells it, and a given name is exactly what a definition written from submissions may contain. Kota is a city an Indian text may name. **Every other hit is accepted as it stands**, because none of those words has a place in a scam definition; nothing joins `NEAR_MISS_ORDINARY`. If the user would rather keep both marks, `papal`, `payal`, `jaypal` and `kota` join the exceptions instead. Either way the implementer changes the lists, and the test that now holds the list changes with them. A handoff for P9's planning: read the list again before writing definitions in Hindi and Malayalam.
- **Finding 3, low, fixed: three doc sentences were untrue.** `BLOCKED_FUZZY`'s doc said no ordinary word is one edit from a listed mark, and the module doc made that the rule for joining (5e834c0). The digits were described only in a test comment, and the code also counts a digit the fold leaves alone as an inserted letter (`cisf9`, `cis9f`) (890de38). `strip_escapes`'s doc said plain text is unchanged (6ebe384), which also states that `find_embedded` and `find_header` have no near-miss pass and removes a rustdoc warning.
- **Finding 4, low, fixed: the fuzzy list's membership was unpinned.** The near-miss examples spell 17 of the 38 marks wrong. Dropping any other mark from `BLOCKED_FUZZY` failed no test (tried with kotak, paypal, tneb, teamviewer and razorpay). `every_fuzzy_mark_is_caught_one_edit_off` now holds the list in its order and proves each mark caught by every edit its length allows (1e354f6, d3b89e7); those five mutations now fail it. My first version of that test walked the list itself and caught nothing; its commit message said otherwise, and the next commit says so.
- **Finding 5, low, fixed: the order of the two passes was pinned by one example only.** Three assertions now hold that an exact mark is reported wherever it sits, ahead of a near-miss word (3eda614). With the passes swapped, that assertion is the one that fails.
- **Finding 6, low, owner a new task, or T1.1c's implementer with `tools/generate/generate.py` in owns: the corpus generator's filter and the corpus test can now disagree.** `generate.py` reads `BLOCKED`, `BLOCKED_EMBEDDED` and `BLOCKED_HEADER` and matches whole words. It has no near-miss pass, no escape reading and no digit fold, while `tools/generate/README.md` says the filter and the test cannot disagree. This fails safe: the corpus test rejects the line and the gate fails. Brief: read `BLOCKED_FUZZY` and `NEAR_MISS_ORDINARY` and apply the same rule.
- **Finding 7, low, owner the orchestrator (docs): `docs/definitions.md`'s `brand` row still describes whole-word matching only.** It needs the near-miss rule and the escape reading.
- **Finding 8, low, owner the brain's test owner (T6.6's follow-up or a new small task): the rewritten brain test no longer shows the other half of its old point.** Its first point stands. The `blocked` is `[]` assertion is kept word for word, and with the near-miss pass removed the test fails, the only failure in `brain/tests/run.rs`. Before, it also proved end to end that with no removal record a family the user removed elsewhere (`insurance-bonus-lapse`) publishes. It was the only test with an empty removals directory, so that path now rests on a unit test of `removed.rs`. Brief: one more test, with an answer that passes the gate and an empty removals directory.
- **Finding 9, low, older than T1.1c, the user's call: the corpus spells two listed acronym bodies out in full, and the tripwire passes them.** `corpus/digital_arrest.jsonl` holds "Narcotics Control Bureau" (lines 6 and 18) and "Central Bureau Investigation" with the sender "CB-ALERT" (line 23); `ncb` and `cbi` are listed marks. It is a name variant, not a misspelling, and no test fails on it. Brief if the user wants it closed: list the full names of the listed acronym bodies.
- **Finding 10, low, owner with finding 2's decision, or accepted: what the rule cannot reach.** There is no near-miss pass for `find_embedded` or `find_header`, so a misspelt mark glued into a word, or unseparated in a sender header, passes (documented now). A regex built from classes or hex escapes (`[s]ebi`, `\x73ebi`) was out of reach before and still is.
- **Marks left exact.** Every reason is in the file, and each holds by a word one edit away: `trai` (train, trait, trail, tray), `bses` (buses), `delhivery` (delivery), `canara` (canada, canard), `apple` (apply, applet), `iphone` (phone), `gmail` (email), `rupay` (repay), `binance` (finance), `uber` (user, umber), `zoom` (room, boom), `tata` (data), `groww` (grow, grown), `dmart` (smart), `rolex` (roles), `rapido` (rapid), `bandhan` (`bandha`, `bandhna`, Hindi words in Latin letters), `umang` (no English neighbour; `utang`, `ulang` and the like). For the three-letter marks the reason is true as written, with one thing worth knowing. Under this file's rule a short mark takes insertions only. By the dictionaries seven of the eighteen have an ordinary word one insertion away (`lice`, `lick`; `debs`, `dibs`; `nina`, `nita`; `cola`, `lola`; also `dahl`, `rabi`, `icbm`); the other eleven have none, so they could take the rule as it stands. Leaving them exact is still defensible, because an inserted letter in a three-letter acronym is the rare case. It belongs with finding 2 if the user wants it.
- **Callers.** `brands::find` is called in `core/src/definitions.rs` (`hygiene`) and in `core/tests/corpus.rs`, `testset.rs` and `signals.rs`; all of them now see near-miss hits. Through `validate`, `compile` and `load` that reaches the lab gate, the brain and the phone. Run through `clarity-ffi`, `CompiledDefinitions::fromJson` loads v1, v2 and the candidate and refuses the compare answer with the same issue. On the phone it runs when a pack is loaded, at start-up and on a Remote Config update, and not per verdict: no verdict-path module uses `brands`, so no verdict changes. `find_near` is public and can be reached by anything that depends on `clarity-core`; nothing outside `core` calls it.
- **Cost and robustness.** In the gate's debug profile the near-miss pass adds about 65 µs to a call on real text (47 µs before, 112 after, 17 words a call). A megabyte of text takes 0.7 to 1.9 seconds. A repeated character, Hindi and Malayalam script, an empty input, and every backslash shape I tried (at the start, at the end, an escaped backslash, a non-ASCII letter after it, a lone one) give a result with no panic and no hang.
- **Tests prove what they say.** Removing, one at a time, the near-miss pass, the escape reading, the length rule, the exception list, the escaped-backslash arm, or any one of the four edits fails at least one test each. So does a dead exception, a three-letter mark in the list, a mark outside `BLOCKED`, and making an exact-only mark fuzzy. Removing the filter for empty tokens, or for non-ASCII tokens, fails nothing: on this list both filters are redundant. The notes' figures are right, counted by script: 19 misspellings caught, 22 phrases not flagged, 38 marks as 21 and 17, one exception.
- **Surprising.** A backslash directly before a mark in a regex (`\tata`) was a false hit before and is not now; that is the same reading that loses the plain-text hit. In this shell a bare `cargo fmt` fails with "unknown proxy name" and works through `bash -c`. One git command in the worktree failed once with "not a git repository" while another session was active, and worked on retry with nothing changed.
- **Gate.** `./tools/check.sh` on the review branch at `8554a70`, the last code commit: exit 0, 35 test-result lines, 483 passed, 0 failed, 0 ignored; the deploy dry run and the Android section ran (the core library rebuilt for arm64, Gradle's debug build and unit tests passed); the secret scan found nothing. The baseline on the untouched tree at `main 7a240eb` passed the same way with 482; the one extra test is mine.
- **T1.1c cannot close:** finding 1 is a lost exact hit, which the task's note says cannot happen, and its fix is a few lines in the task's own file; finding 2 waits on the user's choice of list. Every Done-when clause holds on the review branch.

**After review-p1d (user decisions and handover, orchestrator `zcode`).** The user decided both blocking findings in chat and handed the fixes to this session; T1.1c was landed by `opus-a`. *Finding 2:* paypal and kotak stay in `BLOCKED_FUZZY`, and `papal`, `payal`, `jaypal` and `kota` join `NEAR_MISS_ORDINARY`, each with its reason; every other near word the review listed stays flagged and accepted. *Finding 1:* the review's smallest fix, inside this task's owns: in `find`, the exact pass reads the raw text as well as the escape-stripped text, with a test for the plain-text case. The rule itself does not change otherwise. When the two have landed, a small named pass (review-p1e) closes the task.

**Notes (the review-p1d fixes, `zcode-t1.1c`).** Both blocking findings of review-p1d are fixed on the user's decisions, in two commits on `zcode/t1.1c`. *Finding 1, a backslash before a mark.* In `find` the exact pass reads the raw text first and then, when a backslash escape of a letter makes the escape-stripped text a different text, that text as well; a text with no escape is read once. `C:\sbi\kyc.exe` names `sbi` again, `C:\paytm\kyc.exe` gives `paytm` and no longer "aytm (near paytm)", and a regex's `\bsebi` still names `sebi`. *The near-miss pass reads both readings too, the raw text first.* I chose that over the escape-stripped text alone because the reason for the fix holds for it as well: in plain text a backslash is an ordinary character, and a misspelt mark after one (`C:\paytym\kyc.exe`, whose stripped text reads "aytym", two edits from any mark) is visible on the raw text alone. It can only add hits. The exact pass covers both readings before the near-miss pass starts on either, so an exact mark is still reported ahead of a near-miss word. The module doc says so in a sixth item, "Two readings". *Finding 2, ordinary words one edit from a fuzzy mark.* `papal`, `payal`, `jaypal` and `kota` join `NEAR_MISS_ORDINARY`, each with its reason on the list; paypal and kotak stay in `BLOCKED_FUZZY`, and `phoneme`, `besom`, `twiggy`, `udai` and `sebin` stay flagged. The module doc's fourth item and the "Still flagged" note on `BLOCKED_FUZZY` say so. *What the new tests pin.* `a_backslash_before_a_mark_does_not_hide_it` holds that a plain-text path and a phrase with a backslash right before a mark are flagged as before T1.1c, beside `\bsebi` and `\brbi\b`, which are still caught. `both_passes_read_the_raw_text_and_the_escape_stripped_text` holds that the near-miss pass sees a misspelt mark that only the raw text keeps after a backslash and one that only the stripped text keeps after a regex escape, and that an exact mark is reported ahead of a near-miss word on either reading. Both were red before the fix. `ordinary_words_near_marks_are_not_flagged` gains the four words; it was red on the old list at its first new phrase, and the other three were shown flagged on the code before the list changed. In `every_fuzzy_mark_is_caught_one_edit_off` the walk skips a generated word only because the exception list holds it, and a new check fails any exception that is near no fuzzy mark: with the skip removed the walk fails on `kota`, and with a word near no mark added to the list it fails on that word. *Differential against the code before T1.1c (`1e8383c^`),* over the 582 tracked text files, each as a whole file and line by line (106,210 lines), and over each of the 219 marks behind one backslash and behind `\b`. No input the old code flagged is unflagged, and no mark it reported has changed. The new code flags more: 6 whole files and 29 lines, all near-miss hits or a mark behind a regex escape, in T6.6's compare answer and its recordings and in tests, comments and notes that quote a misspelling or `\bsebi`; none of the marks behind a backslash; 218 of the 219 behind `\b`, the old code having caught only `\bcity union bank`, whose second word is a mark. Run through `find` on its own, `papal`, `payal`, `jaypal` and `kota` now give nothing, and every other near word the review named is still flagged with its mark. *Surprising.* On the tracked files the first fix flags three lines that the landed code did not: a doc line and a test line of `brands.rs`, and this file's note quoting `\tata`, which is flagged again as `tata`, the false hit the review said this fix gives back. On two lines it now reports `cisf`, the mark the old code reported, where the landed code reported `sebi` through a regex escape. The second fix leaves six tracked lines unflagged: the four new test phrases and the comment above them in `brands.rs`, and the status-board row of `dev-diary/README.md`. rustfmt moves a comment that stands alone above an array entry onto the entry before it, so each reason sits on its own word's line and `tomato`'s moved onto its. No unit test pins that the words which stay flagged are flagged, and the exception list has no written-out copy: `phoneme` added to it fails no test. The gate passed on the tree of both fixes before this note was added: 485 passed, 0 failed, 0 ignored. No phone, adb, model call, deploy, console change or spend.

---

### T1.1d: The corpus generator's brand filter matches the tripwire again
```yaml
requires:   [T1.1c]
fixture-ok: yes
size:       XS · mid
owns:       tools/generate/generate.py, tools/generate/README.md, tools/generate/ (its tests)
status:     not-started
```
From review-p1d (finding 6). `tools/generate/generate.py` reads `BLOCKED`, `BLOCKED_EMBEDDED` and `BLOCKED_HEADER` and matches whole words. It has no near-miss pass, no escape reading and no digit fold, while `tools/generate/README.md` says its filter and the corpus test cannot disagree. Since T1.1c they can: a line the generator accepts can fail `core/tests/corpus.rs`. That fails safe, because the gate fails, but the README is untrue.

Make them agree. Preferred: the generator applies the same near-miss rule with the same lists, read from `core/src/brands.rs` and not copied. If that would need a second copy of the rule, the README says plainly where the generator is narrower and names the corpus test as the authority.

**Done when:** both are run on one list of inputs (marks, misspellings, exception words, ordinary words, a path with a backslash) and agree, or the README states the difference and the authority; `core/tests/corpus.rs` passes unchanged; the gate passes.

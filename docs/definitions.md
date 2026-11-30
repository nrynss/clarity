# The definitions file

A definitions file is the scam knowledge Clarity ships: one JSON object per
scam **family**, written by the lab (Carbon, T2.3), validated and regressed by
`clarity-core`, and applied on the phone by a deterministic scan. This page is
the format, field by field, and every rule a file must pass. It is the
reference the lab's distillation prompt (T2.2) cites.

The code is `core/src/definitions.rs`. A file is accepted only if
`Definitions::validate` returns no issue; `Definitions::load` and
`Definitions::compile` run the same checks, so a file the lab rejects can never
load on a phone. The example below is one family of
`core/tests/fixtures/defs_small.json`, with its Hindi and Malayalam text left out.

## Shape

```json
{
  "schema": 1,
  "version": 1,
  "generated_by": "gemini-4-carbon",
  "generated_at": "2026-11-14",
  "families": [
    {
      "id": "fee-to-receive",
      "name": { "en": "Pay a fee to receive" },
      "impersonates": "courier, lender or prize office",
      "severity": "medium",
      "asks_for": ["money"],
      "phrases": ["processing fee", "registration fee", "redelivery fee"],
      "regex": [],
      "sender_patterns": [],
      "min_hits": 1,
      "explanation": { "en": "Real prizes, loans and parcels never need a fee paid first." },
      "action": { "en": "Do not pay. Block and report." }
    }
  ]
}
```

Unknown fields are rejected everywhere, including inside localized text: a
misspelt field is an error, never silently ignored.

## Top level

| Field | Type | Rule |
|---|---|---|
| `schema` | integer | The file format version. Must equal the core's `SCHEMA`, currently **1** (`schema`). |
| `version` | integer | The definitions version, 1 and up (`version`). The lab raises it for every release; the gate compares recall against the previous version. |
| `generated_by` | string | The model or process that wrote the families, e.g. `gemini-4-carbon`. 1 to 64 characters (`generated_by`). |
| `generated_at` | string | When the lab produced the version: `YYYY-MM-DD`, optionally followed by an RFC 3339 time, e.g. `2026-11-14T09:30:00Z` (`generated_at`). |
| `families` | array of families | At least one (`no_families`); no upper bound on the count. The prompt token budget and the per-family limits bound a file; product.md budgets about 40 families. |

## A family

| Field | Type | Meaning and rule |
|---|---|---|
| `id` | string | Stable id, kebab-case: lowercase ASCII letters and digits in parts joined by single `-`, at most 48 characters, e.g. `courier-redelivery-fee` (`id`). Unique in the file (`duplicate_id`). Not `fam_courier_fee_01`: no underscores, and a counter is not an identity. |
| `name` | localized | The family's name on the verdict screen. At most **60** characters per language. |
| `impersonates` | string | Who the scammer pretends to be, as a generic category: `bank`, `courier`, `police`, `electricity board`, `relative`. Never a brand. 1 to 60 characters (`impersonates`). |
| `severity` | `low` \| `medium` \| `high` | What a match does to the verdict; see [Severity](#severity). |
| `asks_for` | array of asks | What the scam tries to get. At least one, no repeats (`asks_for`). Values: `money`, `otp`, `credentials`, `personal_info`, `remote_access`, `link_click`, `call_back`. |
| `phrases` | array of strings | Literal phrases. Matched as substrings of the normalized message (see [Matching](#matching)). At most **24** (`too_many_phrases`); each 3 to 80 characters after normalization (`phrase_length`); no two may normalize to the same text (`duplicate_phrase`). Optional; defaults to empty. |
| `regex` | array of strings | Regular expressions in Rust `regex` syntax, matched case-insensitively against the normalized message. At most **6** (`too_many_regex`). Optional; defaults to empty. |
| `sender_patterns` | array of strings | Regular expressions matched case-insensitively against the sender string as received (trimmed, not lowercased or normalized), e.g. a personal number posing as a bank header. At most **6** (`too_many_sender_patterns`). Optional; defaults to empty. |
| `min_hits` | integer | How many distinct patterns must match before the family matches. Each phrase and each regex counts one, and the sender counts once if any sender pattern matches. From 1 to that obtainable total, which is the number of phrases plus regexes, plus one when the family has any sender pattern (`min_hits`); a higher value could never be reached. |
| `explanation` | localized | One line: why this is a scam. At most **240** characters per language. Shown to the user and fed to the on-device model. |
| `action` | localized | One line: what to do. At most **120** characters per language. Shown to the user. |

A family needs at least one phrase or regex (`no_patterns`); sender patterns
alone are not enough.

### Localized text

`name`, `explanation` and `action` are objects keyed by language code:

| Key | Language | Schema 1 | Script check when present |
|---|---|---|---|
| `en` | English | **required** | contains Latin letters |
| `hi` | Hindi | optional | contains Devanagari (U+0900 to U+097F) |
| `ml` | Malayalam | optional | contains Malayalam script (U+0D00 to U+0D7F) |

A required language that is absent, or any present language that is blank, is
`text_missing`. Over the field's limit is `text_too_long`; the wrong script is
`script`. An absent `hi` or `ml` is left out of the JSON; on the phone
and in the model prompt it falls back to English.

**How P9 makes Hindi and Malayalam required.** Which languages are required is
one function, `required_langs(schema)`: schema 1 requires `en`, schema 2
requires all three. Phase 9 (T9.5) raises `SCHEMA` from 1 to 2, rewrites the
fixtures and the definitions it publishes with `"schema": 2`, and from then a
file missing `hi` or `ml` fails `text_missing`. The types, the JSON shape and
the script checks do not change; a schema 1 file is then rejected by the
`schema` rule, so a phone never loads a pack older than its own format.

### Severity

The engine's routing (`core/src/engine.rs`) is part of the frozen contract:

| Severity | A match sets the floor verdict to | The model stage |
|---|---|---|
| `low` | ASK | is asked; it can only move the verdict towards FAKE |
| `medium` | FAKE | is not asked: the verdict is settled |
| `high` | FAKE | is not asked: the verdict is settled |

A FAKE floor beats the personal allowlist. `medium` and `high` route the same
way; when several families match, `high` is named first. Use `low` for a family
whose patterns also occur in genuine messages (a look-alike sender header, a
generic greeting) and that needs the model's judgement. Whatever the severity,
the safety invariant still applies: a message asking for money, an OTP,
credentials or urgency is never REAL.

## Matching

Before matching, the message is **normalized**: Unicode NFC, invisible
characters (zero-width space, joiners, word joiner, BOM, soft hyphen) removed,
curly quotes made straight, lowercased, and every run of whitespace collapsed
to one space. Phrases and regex sources are prepared the same way, so write
phrases in lowercase plain text and do not try to cover spacing or
zero-width variants yourself.

- A **phrase** matches if it occurs anywhere in the normalized message, even
  inside a longer word. `"otp"` matches `"hotpot"`; prefer phrases of two or
  more words.
- A **regex** matches if it finds a match anywhere in the normalized message.
  It is case-insensitive. It may not match empty text (`regex_matches_empty`),
  may not match any of the everyday sentences built into the core
  (`regex_too_broad`; `"ok"`, `"good morning"`, `"see you tomorrow at 5"` and
  others, listed as `BENIGN_PROBES`), must compile (`regex_invalid`) and must
  be at most **300** characters (`regex_too_long`).
- A **sender pattern** follows the same regex rules except the everyday-sentence
  probe. It is matched against the sender as received, e.g. `AX-ZEPHBNK` or
  `+91 01234 56789`.

### Minimum specificity

A family may never match on common words alone (`weak_patterns`). A pattern is
**weak** when every word in it is a common word (the core's `COMMON_WORDS`:
greetings, function words and the generic nouns of any bank or shop message,
such as `dear`, `customer`, `your`, `account`, `bank`, `pay`, `now`, `otp`,
`update`) or a number. A regex with no metacharacters is judged like a phrase.
**A family may have at most `min_hits - 1` weak patterns**, so at least one
specific pattern must match too:

- `"dear customer"` as the only evidence for a `min_hits: 1` family is
  rejected: it would call every bank's genuine message FAKE.
- `"dear customer"` beside a look-alike sender pattern with `min_hits: 2` is
  accepted (the fixture's `lookalike-bank-sender`).
- `"update your kyc"` and `"processing fee"` are specific (`kyc`, `fee` are not
  common words) and accepted anywhere.

The rule is deliberately narrow: it catches patterns made only of common
words, while a specific-looking pattern that still fires on genuine text
(`"debited"`) is caught by the lab gate's REAL set, which must see zero REAL
messages called FAKE. `COMMON_WORDS` is English; P9 adds Hindi and Malayalam entries.

## Hygiene

Every string a human or the model reads, and every pattern, is checked:

| Rule | Rejects | Applies to |
|---|---|---|
| `brand` | A third-party mark from `core/src/brands.rs` (banks, lenders, wallets, payment and remittance services, crypto exchanges and token tickers, telecoms and utilities, couriers, shops and apps, public bodies and named government schemes, insurers, employers, devices and luxury goods), as a whole word, any case. In a regex, a backslash before a mark (`\bsebi`) does not hide it. Some marks are also caught one letter off (`cisef` for `cisf`), under the rule in the module doc of `core/src/brands.rs`, "Near-misses". | id, impersonates, phrases, regexes, sender patterns, every language of name, explanation and action |
| `long_number` | A run of 5 or more digits: a phone, account or reference number is PII. Use regex classes (`[0-9]{6}`) instead of literal numbers. | the same |
| `email` | An e-mail address. | the same |
| `url` | A URL (`http://`, `https://`, `www.`) whose host is not reserved, and, outside regexes, a bare domain such as `kyc-update.in`. Reserved: `.example`, `.test`, `.invalid`, `.localhost`, and `example.com`, `example.net`, `example.org`. | the same (bare domains: not regexes or sender patterns) |
| `control_char` | Any control character, a line break or tab included. | the same |
| `projection_delimiter` | The `|` character, which separates fields in the model prompt. | id, impersonates, name, explanation |

`brands.rs` is a tripwire, not a licence: passing it does not make a name
safe. Describe who is impersonated generically.

## The prompt projection and its budget

The on-device model never sees phrases or regexes. It sees one line per family:

```
fee-to-receive | Pay a fee to receive | courier, lender or prize office | asks: money | Real prizes, loans and parcels never need a fee paid first.
```

that is `id | name | impersonates | asks: <asks_for, comma-separated> | explanation`,
in the message's language with English fallback. For each of `en`, `hi` and
`ml`, the estimated tokens of the whole projection must be at most **2000**
(`prompt_budget`).

**Why 2,000.** On Android the whole on-device Gemini Nano request is capped at
4,000 tokens: the instruction, the schema instructions the SDK adds, the
message with its floor and signals, and the projection together (T0.4,
`dev-diary/research/firebase.md`, section 3). T0.4's split gives the projection
about 2,000. The budget is counted in `estimate_tokens` units, which run about
10% over real counts on English projections, so a projection at the budget is
nearer 1,800 real tokens and the rest of T0.4's headroom stays intact.

**What fits.** With a typical English line (an id of about 22 characters, a
name of about 28, a one-word `impersonates`, two asks), each family costs:

| Explanation length | Tokens per family | 40 families | Families in 2,000 |
|---|---|---|---|
| none | 27 | 1,080 | 74 |
| 60 characters | 44 | 1,760 | 45 |
| 80 characters | 50 | 2,000 | 40 |
| 100 characters | 55 | 2,200 | 36 |
| 160 characters | 72 | 2,880 | 27 |
| 240 characters (the field limit) | 95 | 3,800 | 21 |

So **40 families fit only with explanations of about 80 characters or less**.
The explanation's own limit stays 240 characters, because it is also the text
the verdict screen shows; the budget, not the field limit, is what binds a
whole pack. Hindi and Malayalam text costs more (the fixture's Hindi and Malayalam
explanations estimate at about 1.2 and 1.8 times
English), which matters once P9 fills them.

### How tokens are estimated

`estimate_tokens` counts, per character class, and rounds each class up:

| Characters | Tokens |
|---|---|
| ASCII letters, spaces, punctuation | 1 per 3.5 characters |
| ASCII digits | 1 each |
| Devanagari | 1 per 2.5 characters |
| Malayalam | 1 per 2 characters |
| anything else (`₹`, other scripts) | 1 each |

It was calibrated offline against real counts:

1. **Carbon's own count.** T0.3's `countTokens` call on `gemini-4-carbon`
   (`testdata/carbon/a_count_tokens.json`) counted **85** tokens for the probe
   prompt (system instruction plus user turn, 384 characters), and the billed
   answer tokens of calls C and D were 371 and 353 for 1,416 and 1,340
   characters of JSON.
2. **A local Gemini-family tokenizer.** The Gemma 4 tokenizer
   (`gemma-4-E4B-it`, counted with llama.cpp's `llama-tokenize --no-bos`) gives
   **85** tokens for the same prompt, exactly Carbon's count, and 363 and 345
   for the two answers (Carbon's answer counts are 8 higher, consistent with
   per-turn overhead). It stands in for the Gemini tokenizer offline, and Nano
   is a Gemini-family model. It was run on the fixture's projections and on the
   140 test-set messages per language.
3. **What it showed.** English prose and JSON ran 3.7 to 4.5 characters per
   token, Hindi about 3.2 and Malayalam about 2.7, and numbers split into one
   token per digit. The old heuristic (4 ASCII characters or 2 other characters
   per token) **under**counted English: 0.95 of Carbon's answer counts and 0.97
   of the English projection.
4. **Result.** The estimate above is at or over the real count on every
   recorded sample: 1.33 on the Carbon prompt, 1.12 to 1.13 on its answers,
   1.11, 1.18 and 1.17 on the English, Hindi and Malayalam projections, and
   1.19, 1.27 and 1.29 over the whole English, Hindi and Malayalam test sets.
   Single short messages can come in under: 3 of 60 English messages (at
   worst 0.80, a digit-heavy bank alert) and 1 of 40 Malayalam (0.92).
   Projections are many lines of prose, where the estimate stays over. `core/tests/definitions.rs` keeps the
   Carbon recordings and the Gemma counts
   (`core/tests/fixtures/token_calibration.json`) as a test: the estimate must
   be at least the real count and at most twice it.

To recalibrate, count new text with a Gemini-family tokenizer (Carbon's
`countTokens`, or a Gemma tokenizer offline), add the sample to
`token_calibration.json`, and adjust the ratios until the test passes.

## Rule index

Each validation issue carries one of these codes (`Issue.rule`, serialized in
snake case), its family id where it has one, and a message.
`core/tests/definitions.rs` writes at least one bad file per rule and checks
that `validate`, `compile` and `load` all reject it.

| Code | Rejects |
|---|---|
| `schema` | `schema` other than the core's `SCHEMA` |
| `version` | `version` 0 |
| `generated_by` | `generated_by` blank or over 64 characters |
| `generated_at` | `generated_at` not `YYYY-MM-DD[T…]` |
| `no_families` | an empty `families` |
| `prompt_budget` | a projection over 2000 estimated tokens |
| `id` | an id that is not kebab-case or is over 48 characters |
| `duplicate_id` | two families with one id |
| `no_patterns` | a family with no phrase and no regex |
| `too_many_phrases` | more than 24 phrases |
| `too_many_regex` | more than 6 regexes |
| `too_many_sender_patterns` | more than 6 sender patterns |
| `min_hits` | `min_hits` 0 or more than the family's obtainable patterns, the sender counting once however many sender patterns match |
| `asks_for` | `asks_for` empty or repeating a value |
| `impersonates` | `impersonates` blank or over 60 characters |
| `phrase_length` | a phrase outside 3 to 80 characters after normalization |
| `duplicate_phrase` | two phrases that normalize to the same text |
| `regex_invalid` | a regex or sender pattern that does not compile |
| `regex_too_long` | a regex or sender pattern over 300 characters |
| `regex_matches_empty` | a regex or sender pattern that matches empty text or a space |
| `regex_too_broad` | a text regex that matches an everyday sentence |
| `weak_patterns` | a family that can match on common words alone |
| `text_missing` | a required language absent, or any language blank |
| `text_too_long` | localized text over its field's limit |
| `script` | localized text not in its language's script |
| `control_char` | a control character or line break in any string |
| `projection_delimiter` | `|` in a field the prompt projection uses |
| `brand` | a third-party mark |
| `long_number` | a literal number of 5 or more digits |
| `email` | an e-mail address |
| `url` | a URL or bare domain outside the reserved names |

## Beyond validation

Passing validation is not enough to ship. Before a version ships, the lab gate
(`core/src/gate.rs`, T1.6) also requires zero REAL test-set messages called
FAKE and FAKE recall no worse than the previous version.

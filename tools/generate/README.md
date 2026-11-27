# Corpus generator (T1.7)

`generate.py` writes the distillation corpus in [`../../corpus/`](../../corpus/):
synthetic Indian scam messages, one file per family, plus genuine look-alikes.
They are generated on Featherless (OpenAI-compatible API) by
`deepseek-ai/DeepSeek-V4-Flash`, as T0.6 recommended and the user chose. The
script uses the Python 3 standard library only.

```sh
source tools/env.sh                        # exports FEATHERLESS_API_KEY from the keyring
python3 -I tools/generate/generate.py --scratch "$SCRATCH" all            # every recipe
python3 -I tools/generate/generate.py --scratch "$SCRATCH" kyc_block      # one family
python3 -I tools/generate/generate.py --dry-run challan                  # print the prompts, send nothing
python3 -I tools/generate/test_generate.py                # the filter's tests, offline
```

`--scratch` must be a directory outside the repository. It holds the raw
responses and the guard ledger. The key is read from the environment and sent
only in the `Authorization` header. It is never printed, logged or written.

## Recipes

`recipes/_common.json` holds the shared parts: the system prompts, the user
prompt templates (scam and genuine), the response JSON schema, the default
settings and the invented bank names. `recipes/<family>.json` holds each
family's description, seed, organisation names, URL words and per-batch
variations. Batch *b* uses variation `b mod n`. A variation can carry its own
organisation names, as the genuine recipe's do. To see the exact prompt a
batch sends, run `--dry-run`.

| Setting | Value |
|---|---|
| Model | `deepseek-ai/DeepSeek-V4-Flash` (every recipe; no fallback was needed) |
| Temperature | 0.9 |
| Seed | per recipe (`seed + batch`), sent as `seed`; the API accepts it, but output is not reproducible byte for byte |
| Batch size | 20 messages per request; `max_tokens` 4000 |
| Batches | 2 per family (6 for genuine), topped up one batch at a time to `max_batches` while fewer than `min_keep` lines pass |
| Kept | at most `keep` lines (40; 60 for genuine), taken round-robin across batches |
| Concurrency | at most 8 requests in flight |

Running a recipe again regenerates its file. The new file has the same shape
and settings but different text, because the model samples at temperature 0.9.

## Placeholders

The model never writes a phone number, link, UPI id or organisation name. It
writes `{PHONE}`, `{URL}`, `{UPI}`, `{BANK}` and `{ORG}`, and for genuine
organisation SMS the sender `{HEADER}`. The client fills each one, seeded per
line:

- `{PHONE}`: 10 digits starting with `0`, never `01234` (the test set's
  contacts), in five formats (`0XXXX XXXXX`, `+91 0XXXX XXXXX`, …);
- `{URL}`: `http(s)://<words>.example/<path>`, always with a path, so a full
  stop after the link cannot become part of the host;
- `{UPI}`: an invented handle, such as `claims@upizen`;
- `{BANK}`, `{ORG}`: a name from the recipe's invented pool;
- `{HEADER}`: an Indian-style header such as `JD-VLRBK`, built from the name the
  text uses.

The client asks for a JSON schema (`response_format`) and then parses and
validates the reply. DeepSeek drops the opening `[`, and the parser restores
it.

## Filtering (lines are dropped, never edited)

Each generated item is dropped, with a reason counted in `runs/<recipe>.json`,
when it:

- is malformed (`malformed`) or a whole batch cannot be parsed (`unparsable_batch`);
- has a stray brace or bracketed placeholder (`bad_placeholder`), a link the
  model wrote itself (`model_wrote_url`), or an `@` handle (`model_wrote_handle`);
- has a sender that is neither `{PHONE}` nor a valid SMS header for an SMS
  (`bad_sender`): the model often writes real bank codes or malformed headers
  there. Genuine `call` lines are also dropped (`genuine_call`);
- fails the hygiene rules of `core/tests/corpus.rs`, which applies them again
  to every committed line: `brands::find` (`brand`); the test's own
  `EXTRA_MARKS` (`extra_mark`); `EMBEDDED_MARKS` inside a word, or
  `HEADER_MARKS` inside a sender header (`embedded_mark`); a non-`.example`
  URL (`non_example_url`); a diallable number (`diallable_number`); Devanagari
  or Malayalam script (`not_english`);
- is romanised Hindi, meaning two or more distinct Hindi function words
  (`hinglish`). The corpus is English only until P9;
- is a near duplicate of a test-set case (`near_testset`) or of a line already
  kept in the family (`near_duplicate`). A near duplicate has an equal dedup
  key, or a word 3-gram Jaccard similarity of at least 0.4. The key and the
  threshold are defined in `core/tests/corpus.rs`.

`generate.py` reads the mark lists and the threshold from `core/tests/corpus.rs`
and the blocked brands from `core/src/brands.rs`, so the lists cannot drift.
The rule is mirrored, and its one known difference is stated under
"The brand rule" below, with the corpus test as the authority.

## The brand rule

The brand stage of the filter is a mirror of `core/src/brands.rs`, whose lists
it reads and never copies. It applies what `core/tests/corpus.rs` applies
again to every committed line, with one known difference stated at the end of
this section:

- `brands::find`: the first exact whole-word mark of `BLOCKED`, then a
  near-miss pass, `"<word> (near <mark>)"` for a whole ASCII word one edit
  from a `BLOCKED_FUZZY` mark. The length decides the edit: a mark of four
  letters or fewer takes one inserted letter only (an acronym spelt with a
  vowel, "cisef"); a longer mark takes an insertion, deletion, substitution
  or adjacent swap ("paytym", "flipcart"). `NEAR_MISS_ORDINARY` holds the
  ordinary words that are never a near-miss hit (`tomato`, `papal`, `payal`,
  `jaypal`, `kota`); other ordinary words one edit from a fuzzy mark
  (`phoneme`, `besom`, `twiggy`, `udai`, `sebin`) stay flagged, as in core.
  An exact mark is reported ahead of a near-miss word wherever each sits.
- The two readings of `brands::find`: every pass reads the raw text and then,
  when a backslash escape of a letter makes a different text, that text too.
  So `C:\sbi\kyc.exe` names `sbi`, `C:\paytym\kyc.exe` names
  `paytym (near paytm)`, and a regex's `\bsebi` still names `sebi`.
- `brands::find_embedded` and `brands::find_header`: `BLOCKED_EMBEDDED`
  inside a word, and `BLOCKED_HEADER` inside a sender header, exact
  substring, no near-miss pass.
- The digit fold of `clarity_core::normalize`: a digit between two ASCII
  letters reads as the letter it stands for (`c1sef` reads `cisef`,
  `acc0unt` reads `account`), so the filter, the corpus test and the dedup
  keys read the same text.

One detail is mirrored by hand rather than borrowed from Python: Python's
`\b` is no word boundary beside a combining mark (a Devanagari vowel sign is
not alphanumeric to it), while the regex crate's `\w` includes them, so
`search_word_bounded` checks the boundary itself with the regex crate's word
characters. That is what keeps the Indic-script marks (`फोनपे`,
`പേടിഎം`) whole-word. A character of category `No` (superscripts, vulgar
fractions, circled numerals) is not a word character to the regex crate's
`\w` either, and `is_word_char` leaves it out, so a mark before one keeps
its end boundary (`sbi²` matches; a Roman numeral, which is alphabetic, does
not end a word). The near-miss pass splits into words the same way
(`word_tokens`) for marks that are themselves alphabetic: a Latin word glued
to one of those is one non-ASCII word, not two ASCII ones.

One known difference is accepted here, with `core/tests/corpus.rs` as the
authority: core's near-miss split (`char::is_alphanumeric`) separates a
combining mark that survives NFC and is not itself alphabetic — a generic
diacritic, a Hebrew accent, an Indic nukta or anusvara — from the word
(`irada` + U+035C is the near-miss `irada (near irda)` there), while the
mirror keeps every surviving mark inside the word, because Python's
`unicodedata` cannot see which marks are alphabetic (the Other_Alphabetic
property) and the property table is not copied into this stdlib-only script.
The direction is safe: the filter passes a line the corpus test rejects, and
the gate fails on it. No committed corpus line, sender, test-set text or
benign line holds the shape.

The rule lives in two places by necessity — Rust in `brands.rs`, this mirror
in `generate.py` — and the lists are the one thing that must never be
copied, so they are read from `brands.rs` every run. The rule logic is
pinned by `tools/generate/test_generate.py`, and `core/tests/corpus.rs` is
the authority: it re-checks every committed line through the compiled
`brands`, so anything the filter lets through fails the gate.

## Guard

The ledger in the scratch directory counts requests (including failures and
retries), the summed `usage.cost` that every response returns, and the wall
time since the first request. The ledger persists across runs. The client stops
sending at 90% of `--max-requests` (600), `--max-cost` (US$2) or `--max-hours`
(3), and 429 and 5xx responses are retried at most twice.

## What goes to Featherless

Only the rendered recipe prompts are sent: family descriptions, the locale and
the fictional-world rules. No test-set text, personal data or other repository
content is sent.

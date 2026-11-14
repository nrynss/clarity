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
and the blocked brands from `core/src/brands.rs`, so the filter and the test
cannot disagree.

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

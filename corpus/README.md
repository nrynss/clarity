# Distillation corpus (T1.7)

Synthetic, English, India-shaped messages: the evidence Carbon distils
definitions from (T2.2). This is **not** the test set. The test set is what
the gate scores, and `core/tests/corpus.rs` rejects any line here that
duplicates or nearly duplicates a test case.

- One file per scam family on T1.5's list, plus `genuine.jsonl`: look-alikes
  such as bank alerts, OTP deliveries, bills, delivery notices and service
  messages that ask for nothing improper. They show what a family must not
  match.
- One JSON object per line: `family`, `channel` (`sms`, `whatsapp` or `call`;
  `call` is the recipient's note of what a caller said), an optional `sender`,
  `text`, and `recipe` (the file in `tools/generate/recipes/` that wrote the
  line).
- Every name, number, link and UPI id is invented. Numbers are undiallable
  (10 digits starting with `0`), and links use `.example`.

How the files are made, filtered and regenerated, and their drop rates:
[`../tools/generate/README.md`](../tools/generate/README.md) and
`../tools/generate/runs/`.

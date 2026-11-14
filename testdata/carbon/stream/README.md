# Synthetic streaming fixtures (T2.1a)

These files are **synthetic**: hand-built from the shape of the recorded T0.3
responses in `../`, not recorded from a live call. `streamGenerateContent?alt=sse`
was never called. Each file is the body of such a response, a series of
`data: <json>` events separated by blank lines, where every event is shaped like
a `generateContent` response. They hold no token, e-mail, project id or project
number.

The answer text is the one in `lab/tests/fixtures/ok_response.json` (three
invented families), so a replay must give the same families and gate result as
that non-streamed response.

| File | What it is |
|---|---|
| `ok.sse` | Five chunks: two thought parts, the answer text split mid-string across four chunks, `finishReason` `STOP` and `usageMetadata` on the last. |
| `truncated.sse` | The first three chunks of `ok.sse`: the stream ends with no `finishReason` and no `usageMetadata`. |
| `max_tokens.sse` | Three chunks of `ok.sse` then a final chunk with `finishReason` `MAX_TOKENS` and `usageMetadata`: the output cap was hit. |

`lab/tests/lab.rs` replays these through `distill` with a fake `Http`.

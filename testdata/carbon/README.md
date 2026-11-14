# Carbon probe recordings (T0.3)

Live calls to `gemini-4-carbon` on Vertex AI, made once by T0.3 and recorded so
T2.1 can build and test request shapes and response parsing offline. What each
call established is in [`../../dev-diary/research/carbon.md`](../../dev-diary/research/carbon.md).

Each `<name>.json` holds one call:

```json
{
  "request":  { "method": "...", "url_template": "...", "headers": { ... }, "body": { ... } | null },
  "response": { "status": 200, "body": { ... } | "<html ...>" },
  "latency_ms": 12345,
  "observations": { "candidates": [{ "finishReason", "safetyRatings" }], "promptFeedback", "answer" }
}
```

- `url_template` and every other string carry `{project}` where the project id
  was, and `{project_number}` where the project number was. Substitute
  `CLARITY_GCP_PROJECT` for `{project}` to replay.
- `headers` lists only what the probe sent besides authentication. The
  `Authorization: Bearer …` header was sent and is not recorded; no token or
  account e-mail appears anywhere here.
- `response.body` is the parsed JSON body, or the raw text when the server
  answered with HTML.
- `raw/<name>.response.json` (or `.html`) is the response body exactly as
  received, with only the project id and number substituted, for a test that
  needs the bytes rather than the parsed value.
- `latency_ms` is wall-clock time around the whole HTTPS call, token fetch
  excluded.
- `observations` (generateContent calls B, C and D only) is derived from the
  response, not part of it: each candidate's `finishReason` and
  `safetyRatings`, the response's `promptFeedback` (`null` means the field was
  absent from the response), and whether the text was schema JSON, a refusal or
  a partial answer.

| File | Call | Billed | Result |
|---|---|---|---|
| `a_model.json` | `GET v1/projects/{project}/locations/global/publishers/google/models/gemini-4-carbon` | no | 404, Google front-end HTML: no such route |
| `a_model_v1beta1.json` | same on `v1beta1` (one try, as briefed) | no | 404, same HTML |
| `a_count_tokens.json` | `POST …:countTokens` with C's `contents` and `systemInstruction` | no | 200, `totalTokens` 85 |
| `b_us_central1.json` | `POST` C's body to `locations/us-central1` on the regional host | no | 404 `NOT_FOUND`: publisher model not found or no access |
| `c_response_schema.json` | `POST …:generateContent` at `global`, `generationConfig.responseSchema` (OpenAPI subset) | yes | 200, three families, schema honoured |
| `d_response_json_schema.json` | same, `generationConfig.responseJsonSchema` (standard JSON Schema) | yes | 200, three families, schema honoured (answered after 819 s; see `carbon.md`) |

The prompt in C and D was approved by the user verbatim before it was sent.
Every family in the answers is invented test data, not a definitions file:
nothing here is loaded by `clarity-core`.

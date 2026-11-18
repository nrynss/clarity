# Triage

The messages below were reported by people who did not recognise them. Each
one is redacted and carries a short id. Group the messages that tell one scam
into a single cluster, however differently they are worded; two messages
telling the same scam belong together, and one message belongs to one cluster
only. A message with no scam in it belongs to no cluster: name it in
`dropped` instead.

Answer with JSON only — no prose, no code fence — in exactly this shape:

{"clusters": [{"id": "c1", "submission_ids": ["<an id from the input>"]}],
 "dropped": ["<an id from the input>"]}

Rules:

- Every id in the answer is one of the input ids; never invent one.
- Every cluster id is `c` followed by a number, `c1` first, no gaps.
- A cluster holds at least one message.
- `dropped` holds the ids of messages with no scam in them, and nothing else.
- A message appears exactly once: in one cluster, or in `dropped`.
- The answer carries no message text and no other keys.

{{submissions}}

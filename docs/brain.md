# The brain

The brain (`brain/`, crate `clarity-brain`) is the hosted service that turns
what phones report into the next definitions version. It runs as one process
per run (a Cloud Run job, or anything that runs a command on a schedule or
when a submission arrives), scales to zero between runs, and exits when the
run is recorded. This page is its contract: what it reads, what it writes,
how it is configured and run, how to read what a run left behind, and what
the other P6 tasks implement.

The code is `brain/src/`; the tests, all offline, are `brain/tests/`.

## One run

```text
SubmissionStore.pending()      new documents, oldest first, up to the per-run cap
  -> accept()                  the input contract, then clarity_core::redact again
  -> Triage.triage()           clusters (T6.3; a pass-through for now)
  -> Distiller.distil()        the clusters and the published definitions, one model call
  -> wrap + clarity_core gate  zero REAL-set false FAKEs, recall no worse than published
  -> Publisher.publish()       only when the gate passed (T6.4: Remote Config)
  -> RunRecorder.record()      always, whatever the outcome
  -> SubmissionStore.mark_consumed()
```

- **The gate is clarity-core's** (`clarity_core::gate::gate`): the schema,
  regexes, hygiene (no brands, PII or real URLs) and the prompt budget
  (`Definitions::validate`), zero REAL-set false FAKEs, and FAKE recall no
  worse than the published version. The candidate's version must be above
  the published one. A run that fails the gate publishes nothing and records
  why. The brain can only add or change families; it never touches the core's
  signals or `invariant::enforce`, so nothing it publishes can make a message
  REAL around the safety invariant.
- **The spend guard.** Each run has one ceiling,
  `CLARITY_BRAIN_MAX_USD_PER_RUN`. Before every model call the lab's worst
  case is checked against what is left of it: the whole request body as input
  at two bytes a token, the full output cap used, at list price
  (`clarity_lab::cost`). A call that does not fit is not sent and the run
  stops with the `over_budget` outcome. After a call, the list cost its
  `usageMetadata` reports is charged. A call that ends in an error after its
  request was written (an error status, a broken stream, a failed token
  fetch) is charged its worst case. An answer that arrives without
  `usageMetadata` is charged nothing today, which undercounts the run
  (review-p6; owner T2.1f).
- **Consuming submissions.** After the record is written, the run marks as
  consumed every document it settled: rejected documents, and the accepted
  ones once a model call was sent (published, gate failed, answer unusable,
  call failed after sending, or publish failed), so no batch is ever paid for
  twice. When the guard stopped the run, or it failed before a request was
  written, the accepted documents stay pending for the next run, and so do
  documents the per-run cap deferred. "Sent" means the lab wrote
  `request.json`, which happens just before the token is fetched, so a failed
  token fetch also consumes the batch (review-p6; owner T2.1f). A failed
  publish consumes it too, and the record keeps the gate report but not the
  candidate file (review-p6; owner T6.4).

## Input contract

T6.1 writes one Firestore document per consented submission, in the
collection `submissions`, with an automatic document id. The document id is
the submission id; it must be 1 to 64 ASCII letters, digits, `-` or `_`, and
must not be derived from the device or the person. The document holds these
fields and no others:

```json
{
  "schema": 1,
  "text": "Dear customer, your water connection will be cut tonight. Pay the reconnection charge of Rs 1450 at https://water-desk.example/[PATH] to avoid disconnection.",
  "verdict": "ASK",
  "stage": "settled",
  "definitions_version": 1,
  "lang": "en",
  "channel": "sms",
  "consent": { "accepted": true, "screen": 1 },
  "created_at": "2026-11-15T08:00:00Z"
}
```

| Field | Type | Meaning |
|---|---|---|
| `schema` | integer | The document format: `1`. |
| `text` | string | Exactly `clarity_core::redact(message)`, the text the consent screen showed. 1 to 4,000 characters. |
| `verdict` | `"ASK"` or `"FAKE"` | The verdict the phone showed. Submission is offered from an ASK or an unrecognised verdict; `"REAL"` is rejected. |
| `stage` | `"settled"` or `"needs_model"` | Where the phone's engine left the message (`clarity_core::engine::Stage`, spelt the same way). |
| `definitions_version` | integer | The definitions version the phone ran. |
| `lang` | `"en"`, `"hi"` or `"ml"` | The message's language. |
| `channel` | `"sms"`, `"whatsapp"` or `"call"` | Where it came from (`clarity_core::testset::Channel`; `call` is a post-call debrief). |
| `consent` | object | `accepted` is `true` and `screen` is the consent screen's version (the brain accepts `1`). |
| `created_at` | timestamp | Set by the server: the Firestore rules pin it to `request.time`. A Firestore store hands it to the brain as RFC 3339 UTC. It orders the queue. |

**Never in a document:** the sender, a phone number, a device or
installation id, an account, an App Check token, an IP address, or any other
identity. The brain rejects a document with any field not in the table
(`deny_unknown_fields`), and records only a fixed reason for it, never its
content.

**What the brain does with a document.** It checks it against the table and
runs `clarity_core::redact` on the text again. Redaction is idempotent, so a
conforming document is unchanged; if it does change, the redacted text is
used and the run record flags `redaction_changed: true` for that id. The
redacted text goes into the model request and nowhere else in the record.
What redaction keeps (and does not promise to remove, such as names) is
T1.4's list in `dev-diary/PHASE-1-core-contracts.md`.

## Outputs

- **A published version**: a definitions file (`docs/definitions.md`), with
  `generated_by` the configured distiller model and `generated_at` the run's
  start time (RFC 3339). It goes to the publisher, and the same bytes go into
  the run record as `vN.json`, so a published version can be committed to
  `definitions/` and its record to `lab/runs/`: the repository stays the
  record.
- **A run record** for every run, below.
- **The process exit code**: `0` when the run published or found nothing
  new, `1` when it recorded any other outcome (gate failed, over budget,
  failed), `2` when it could not start, could not write its record, or wrote
  it but could not mark the submissions consumed (for example a missing
  configuration). On stdout: a JSON summary with the run
  id, where the record is, the outcome and the spend.

## Configuration

Everything is read from the environment once at start, by one typed loader
(`brain/src/config.rs`). Nothing has a default that names a project, a
model, a location or a credential. A missing or malformed variable stops the
start with every problem listed, each by name and purpose; a value is never
echoed.

| Variable | Meaning |
|---|---|
| `CLARITY_GCP_PROJECT` | The GCP project the models are billed to. From the active gcloud configuration (`source tools/env.sh` on a desktop; the job's environment on Cloud Run). Never in a record. |
| `CLARITY_BRAIN_LOCATION` | The Vertex AI location of the models. |
| `CLARITY_BRAIN_DISTILLER_MODEL` | The model that writes families. |
| `CLARITY_BRAIN_TRIAGE_MODEL` | The model that triages and clusters (T6.3). |
| `CLARITY_BRAIN_RC_PACK_PARAMETER` | The Remote Config parameter that holds the pack (the app reads `definitions_pack`). |
| `CLARITY_BRAIN_RC_VERSION_PARAMETER` | The Remote Config parameter that holds its version (the app reads `definitions_version`). |
| `CLARITY_BRAIN_MAX_USD_PER_RUN` | The run's cost ceiling in US dollars, positive. |
| `CLARITY_BRAIN_MAX_OUTPUT_TOKENS` | One call's output cap, thinking included: 1 to 65,536 (the streaming ceiling). The guard's worst case assumes all of it is used. |
| `CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN` | How many pending documents one run takes, oldest first (1 to 10,000); the rest wait. |
| `CLARITY_BRAIN_PROMPTS` | The lab's prompt directory: `distill.md`, `families.schema.json`, `system.md` (`lab/prompts`). |
| `CLARITY_BRAIN_SUBMISSIONS_PROMPT` | The brain's submissions section, appended to the user turn, with a `{{submissions}}` placeholder (`brain/prompts/submissions.md`). |
| `CLARITY_BRAIN_TESTSET` | The gate's test set (`testset/messages.jsonl`). |
| `CLARITY_BRAIN_ALLOWLIST` | The gate's allowlist (`testset/allowlist.json`). |

Until T6.4's Remote Config publisher and T6.2a's Firestore store and Cloud
Storage recorder land, `run` (not `--dry-run`) uses directory backends, which
need three more:

| Variable | Meaning |
|---|---|
| `CLARITY_BRAIN_SUBMISSIONS_DIR` | A directory of documents, `<id>.json` each; consumed ids are appended to `consumed.jsonl` in it. |
| `CLARITY_BRAIN_PUBLISH_DIR` | Published versions are written here as `vN.json`, never overwritten. |
| `CLARITY_BRAIN_RECORD_DIR` | Run records are written under it, one directory per run. |

**Credentials are not configuration.** The brain uses Application Default
Credentials in ADC's order (`brain/src/identity.rs`): when
`GOOGLE_APPLICATION_CREDENTIALS` is set, the lab's user-credential exchange
over the file it names (a desktop run after `source tools/env.sh`);
otherwise the runtime's service identity from the metadata server (Cloud
Run). No key is in the code, the image or the repository.

**The distiller model, for now.** The lab's endpoint and price table are
fixed to one model at one location (`clarity_lab::request::MODEL` and
`LOCATION`, Carbon at `global`). Until the lab takes both as parameters
(Handoffs), the brain refuses at start a configuration that names another
distiller model or location, rather than send to the lab's.

## Running it

Every command below runs from the repository root.

**Dry run** (offline: local fixtures, a recorded model answer, no network,
no credential; nothing is written outside `--out`, and the submissions are
never marked consumed):

```sh
export CLARITY_GCP_PROJECT=dry-run-project
export CLARITY_BRAIN_LOCATION=global
export CLARITY_BRAIN_DISTILLER_MODEL=<the lab's model, clarity_lab::request::MODEL>
export CLARITY_BRAIN_TRIAGE_MODEL=dry-run-triage
export CLARITY_BRAIN_RC_PACK_PARAMETER=definitions_pack
export CLARITY_BRAIN_RC_VERSION_PARAMETER=definitions_version
export CLARITY_BRAIN_MAX_USD_PER_RUN=5
export CLARITY_BRAIN_MAX_OUTPUT_TOKENS=65536
export CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN=50
export CLARITY_BRAIN_PROMPTS=lab/prompts
export CLARITY_BRAIN_SUBMISSIONS_PROMPT=brain/prompts/submissions.md
export CLARITY_BRAIN_TESTSET=testset/messages.jsonl
export CLARITY_BRAIN_ALLOWLIST=testset/allowlist.json

cargo run -p clarity-brain -- run --dry-run \
  --submissions brain/tests/fixtures/submissions \
  --published definitions \
  --response brain/tests/fixtures/answer-v2.sse \
  --out /tmp/brain-dry-run
```

With `answer-v2.sse` (v1's families plus one for the fixtures' water-board
scam) the run publishes `v2` under `/tmp/brain-dry-run/published/` and exits
0. With `--response lab/runs/v1/response.sse` (T2.3's answer that named
third-party marks) the gate fails, nothing is published, and it exits 1.
`--published` is read only. Use an empty `--out` each time: versions already
under `--out/published/` count as published, so a second run into the same
directory writes `v3`.

**A live run** calls the configured distiller and spends up to the ceiling:
`source tools/env.sh`, set the variables above (with real limits) and the
three directory variables, then `cargo run -p clarity-brain -- run`. The
brain's submissions section is part of the Carbon prompt, so AGENTS.md rule 5
applies. The user approved the four fixed prompt files once, by hash:
`brain/prompts/submissions.md` and the lab's `system.md`, `distill.md` and
`families.schema.json` (the table is in `dev-diary/ORCHESTRATOR.md`, Secrets
and spend). A live run may call Carbon only while all four match; any change
needs a fresh approval. `brain/tests/prompts.rs` checks the repository's
copies against that table, but the brain itself does not yet refuse a call
when the configured files differ (owner T6.5). The live run must not start
before T2.1f gives the brain the lab's id checks (see Handoffs).

An HTTP server is not part of the brain: `run` is the whole interface, which
is what a Cloud Run job, Cloud Scheduler or an Eventarc trigger on new
`submissions` documents starts (T6.5).

## Reading a run record

A record is one directory (or prefix) per run, named by its run id
(`run-YYYYMMDDThhmmssZ`). It uses the lab's file names (`lab/runs/vN/`):

| File | When | What |
|---|---|---|
| `request.json`, `request.sha256` | the distil call passed the guard (written just before the token fetch and the send) | The exact body and its hash. The only file that holds submission text (redacted), because it is what the model read. |
| `response.sse` | an answer came | The raw stream, scrubbed of the token and the project. |
| `response.json` | the stream merged | One `generateContent` response. |
| `usage.json` | an answer came | `usageMetadata`, the estimate and the actual cost. |
| `error.json` | the call was answered with a non-200 | The scrubbed error body. |
| `gate.json` | the run reached the gate | `clarity_core::gate::GateResult`: `passed`, `failures`, `warnings`, the report and the baseline recall. |
| `vN.json` | the version was published | The definitions file, byte for byte what was published. |
| `run.json` | always | The summary, below. |

`run.json`:

- `run_id`, `started_at`, `dry_run`, `record_format` (1);
- `config`: location, both model ids, the triage in use, the Remote Config
  parameters and the three limits (no project);
- `published_before`, `candidate_version`;
- `inputs`: `pending` (what the store reported), `deferred` (left by the
  cap), `accepted` (each id with its verdict, stage, definitions version,
  language, channel, `created_at` and `redaction_changed`; never its text)
  and `rejected` (id and a fixed reason);
- `triage`: the clusters (ids of their submissions) and anything dropped;
- `calls`: per model call its label, whether it was `sent`, the request hash,
  the worst-case `estimate`, the reported `usage` and what was `charged_usd`;
- `spend`: `ceiling_usd` and `spent_usd` (list price);
- `gate`: the same report as `gate.json`;
- `outcome`: `kind` is `published` (with `version` and `target`),
  `gate_failed` (with `version` and `failures`), `nothing_new`,
  `over_budget` or `failed` (with `stage` and `reason`);
- `consumed`: the ids marked consumed after the record was written.

To check a run by hand: `outcome.kind` says what happened; for a gate
failure, `gate.json`'s `failures` say why; `spend.spent_usd` is the run's
cost at list price. A published run's `vN.json` can be re-gated with
`cargo run -p clarity-lab --bin clarity-lab -- gate <file> --previous definitions/v<N-1>.json`.
That gate is stricter than the brain's today: it adds T2.1e's required-id
and dropped-id checks, which the brain skips until T2.1f. A pass there agrees
with `gate.json`, but a lab failure on ids does not show in `gate.json`. A
gate failure keeps no candidate file; its families are in `response.json`.

## Traits, and who implements them

| Trait | File | Here | To come |
|---|---|---|---|
| `SubmissionStore` (`pending`, `mark_consumed`) | `submission.rs` | `DirSubmissionStore`, `ReadOnlyStore` | **T6.2a**: a Firestore store: reads `submissions` (typed values converted to the plain JSON above), keeps consumed ids outside the documents (for example a `brain_consumed/{id}` collection written by the service identity), so a document stays exactly what the phone wrote. |
| `Triage` (`triage`) | `triage.rs` | `PassThroughTriage`: every accepted submission in one cluster | **T6.3**: drop what the current definitions catch, cluster the rest with `CLARITY_BRAIN_TRIAGE_MODEL`, pass only new clusters on, one batch per run; check the `SpendGuard` before each model call and return each call as a `CallRecord` (with a file prefix such as `triage.`). |
| `Distiller` (`distil`) | `distiller.rs` | `LabDistiller`, on the lab's request path | (the lab handoffs below) |
| `Publisher` (`current`, `publish`) | `publish.rs` | `DirPublisher` | **T6.4**: Remote Config, writing the pack and its version to the two configured parameters, keeping the previous version, plus `rollback` with its own record. |
| `RunRecorder` (`record`) | `record.rs` | `DirRecorder` | **T6.2a**: a Cloud Storage recorder for the deployed service, same files under the run id. |

- **T6.1** writes documents in the shape above, from a consent screen that
  shows exactly `text`, with Firestore rules that allow create only, from App
  Check-verified clients, with exactly these fields and `created_at ==
  request.time`.
- **T6.3** replaces `PassThroughTriage` in `triage.rs`.
- **T6.4** adds the Remote Config publisher and rollback in `publish.rs`.
- **T6.5** deploys `clarity-brain run` as a Cloud Run job (or the simpler
  option T0.4's notes show), sets every variable above in the job, gives it a
  service identity with only the roles it needs (Vertex AI user, Firestore,
  Remote Config, the record bucket), wires the schedule or the Firestore
  trigger, and sets the budget alert. It also makes the brain refuse a Carbon
  call when a fixed prompt file's hash differs from the approved one.
- **T6.2a** adds the Firestore store and the Cloud Storage recorder.

## Handoffs

What the brain needs from `lab/src/` (outside T6.2's owns), and what it does
until then. **T2.1f** owns all five, and also gives the brain the lab's
required-id and dropped-id checks through the shared `gate_defs` (item 4):

1. **Model and location as parameters.** `request::endpoint(project)` and
   `distill::SendOptions` fix `request::MODEL` at `request::LOCATION`. Wanted:
   `request::endpoint_for(project, location, model)` (with `endpoint` calling
   it) and `SendOptions { location, model, .. }`. Until then the brain
   refuses any other distiller model or location at start, which blocks the
   Argon option at the cutover (T6.5).
2. **A price table per model.** `cost::estimate` and `Usage::from_metadata`
   use Carbon's list prices; `tune.rs` has the flash-lite prices as its own
   constants. Wanted: `cost::Prices { input_usd_per_mtok, output_usd_per_mtok }`
   with `estimate_with` and `Usage::from_metadata_with`, and a lookup by model
   id. T6.3's triage calls need it for an honest guard.
3. **A call that returns its files.** `distill::send` writes the run files to
   a local directory, which the brain reads back into its record. Wanted: the
   private `transmit`/`call_carbon` as a public function that returns the
   files (request, sha, raw stream, merged response, usage, or the error
   body) in memory, so a recorder that is not a directory needs no scratch
   space. Its guard message names `--max-usd` (the CLI's flag); a neutral
   wording would suit both.
4. **One wrapper and gate for both.** The lab's `finish` wraps families with
   a JSON literal and `gate_text` gates from file paths. The brain builds
   clarity-core's `Definitions` with serde and calls `clarity_core::gate::gate`
   directly. Wanted: a public `distill::wrap(version, generated_by,
   generated_at, families)` and `gate_defs(text, previous: Option<Definitions>,
   allowlist, cases)` that the lab and the brain share.
5. **GET on the Http trait.** The metadata server's token is a GET; the
   lab's `Http` is POST-only, so `identity.rs` has its own one-method trait.
   An `Http::get` would let both share one fake.

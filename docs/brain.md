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
  -> wrap + the lab's gate     zero REAL-set false FAKEs, recall no worse than
                              published, and the id checks (T2.1f)
  -> Publisher.publish()       only when the gate passed (T6.4: Remote Config)
  -> RunRecorder.record()      always, whatever the outcome
  -> SubmissionStore.mark_consumed()
```

- **The gate is the lab's** (`clarity_lab::distill::gate_defs`, since T2.1f):
  the core's gate (`clarity_core::gate::gate` — the schema, regexes, hygiene
  (no brands, PII or real URLs) and the prompt budget
  (`Definitions::validate`), zero REAL-set false FAKEs, and FAKE recall no
  worse than the published version) plus the lab's two id checks (T2.1e):
  every required id of the distill prompt, and every family id the published
  version holds still covered (the brain supplies no removal record, so a
  drop always fails). The candidate's version must be above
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
  `usageMetadata` reports is charged, at the configured model's list price
  (`clarity_lab::cost::prices_for`). A call whose request was sent and then
  ended in an error (an error status, a broken stream) is charged its worst
  case, and so is an answer that arrives without `usageMetadata`. A call that
  never left (a failed token fetch) is charged nothing.
- **Consuming submissions.** After the record is written, the run marks as
  consumed every document it settled: rejected documents, and the accepted
  ones once a model call was sent (published, gate failed, answer unusable,
  or call failed after sending), so no batch is ever paid for twice. When the
  guard stopped the run, or it failed before a request was sent, the accepted
  documents stay pending for the next run, and so do documents the per-run cap
  deferred. "Sent" means an HTTP send was attempted
  (`clarity_lab::distill::CallFiles::sent`), after the token is in hand, so a
  failed token fetch leaves the batch pending. A failed publish leaves the
  accepted documents pending too, and keeps the gated candidate in the record
  as `vN.json`, so a version that passed the gate is never lost (T6.4). The
  next run re-reads that batch and calls the distiller again, at the model
  call's cost; the kept bytes are the evidence of what passed and what a
  manual recovery would publish.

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
  start time (RFC 3339). It goes to the publisher (Remote Config on the live
  path), and the same bytes go into the run record as `vN.json`, so a
  published version can be committed to `definitions/` and its record to
  `lab/runs/`: the repository stays the record. A publish that fails still
  keeps the gated candidate there, byte for byte, so a passing version is
  never lost.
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

Until T6.2a's Firestore store and Cloud Storage recorder land, a live `run`
uses directory backends, which need two more. The publisher is Remote Config
on every live run; there is no publish directory.

| Variable | Meaning |
|---|---|
| `CLARITY_BRAIN_SUBMISSIONS_DIR` | A directory of documents, `<id>.json` each; consumed ids are appended to `consumed.jsonl` in it. |
| `CLARITY_BRAIN_RECORD_DIR` | Run and rollback records are written under it, one directory per run. |

**Credentials are not configuration.** The brain uses Application Default
Credentials in ADC's order (`brain/src/identity.rs`): when
`GOOGLE_APPLICATION_CREDENTIALS` is set, the lab's user-credential exchange
over the file it names (a desktop run after `source tools/env.sh`);
otherwise the runtime's service identity from the metadata server (Cloud
Run). No key is in the code, the image or the repository.

**The distiller model.** `CLARITY_BRAIN_DISTILLER_MODEL` and
`CLARITY_BRAIN_LOCATION` are used as given. The brain refuses at start a model
that has no entry in the lab's price table (`clarity_lab::cost::PRICE_TABLE`),
because the cost guard cannot bound a call it has no price for. The table holds
Carbon only; another model's price (Argon's, at the cutover) is added when the
user decides it.

## Publishing and rollback

A version that passes the gate is published to Firebase Remote Config with its
version number. The app reads two parameters, named by
`CLARITY_BRAIN_RC_PACK_PARAMETER` and `CLARITY_BRAIN_RC_VERSION_PARAMETER`
(`definitions_pack` and `definitions_version` for the app): the definitions
file as a string, and its number.

- **The write is one guarded request.** The publisher reads the project's
  template from
  `GET https://firebaseremoteconfig.googleapis.com/v1/projects/{project}/remoteConfig`
  and keeps its `ETag`; it then `PUT`s the full writable template back
  (`parameters`, `conditions`, `parameterGroups`) with that exact
  `If-Match`. Everything it does not own is passed through unchanged. An API
  answer with no `ETag` is refused, and a `409`/`412` etag conflict is an error:
  nothing is silently overwritten.
- **The previous version is kept beside the current one.** The two names the
  publisher owns derive their previous pair from the configured names by
  suffixing `_previous` (`definitions_pack_previous`,
  `definitions_version_previous`). A publish moves the current pair there
  before replacing it; a first publish (no current version) removes the pair.
  The app reads only the two configured keys, so the extra parameters are
  harmless. The Remote Config version list is not used: it does not carry
  parameter values.
- **A missing or half-written pair is an error.** Both configured parameters
  absent or empty is no published version; a pack without its version, a
  version without its pack, or a version that is not a whole number stops the
  run with `failed("published version")` rather than reading as "nothing
  published". A version not above the current one is refused before any write.
- **Rollback is one request.** `rollback` reads the template, refuses before
  any write if there is no previous version, then `PUT`s the previous pack and
  version back as the current pair and the replaced current pair as the new
  previous pair, with the same `If-Match` guard. The restored pack is byte for
  byte the one that was published.

```sh
source tools/env.sh
cargo run -p clarity-brain -- rollback \
  --by release-owner \
  --why "the new family fired on genuine messages"
```

A rollback needs only `CLARITY_GCP_PROJECT`, the two parameter variables and
`CLARITY_BRAIN_RECORD_DIR` (and ADC); no model, prompt, test set or budget, so
it works when the model configuration is broken. `--by` names an account or
role and never an e-mail, and `--why` is required: both are kept. The command
prints a JSON summary with the record's location and the versions it moved
between, and writes the record only after the write succeeded; a failed record
write says plainly that the rollback was applied but not recorded.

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

**A live run** calls the configured distiller, spends up to the ceiling and
publishes a passing version to Remote Config: `source tools/env.sh`, set the
variables above (with real limits) and the two directory variables, then
`cargo run -p clarity-brain -- run`. The
brain's submissions section is part of the Carbon prompt, so AGENTS.md rule 5
applies. The user approved the four fixed prompt files once, by hash:
`brain/prompts/submissions.md` and the lab's `system.md`, `distill.md` and
`families.schema.json` (the table is in `dev-diary/ORCHESTRATOR.md`, Secrets
and spend). A live run may call Carbon only while all four match; any change
needs a fresh approval. `brain/tests/prompts.rs` checks the repository's
copies against that table, but the brain itself does not yet refuse a call
when the configured files differ (owner T6.5). The brain's gate is the lab's,
id checks included (T2.1f, see Handoffs).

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
| `vN.json` | the version was published, or the gated candidate when a publish failed | The definitions file, byte for byte what was (or would have been) published. Keeping it on a publish failure means a version that passed the gate is never lost; the batch stays pending, so the next run retries it at the model call's cost, and the kept bytes are what a manual recovery would publish. |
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
  `over_budget` or `failed` (with `stage` and `reason`). `target` is a name
  (`remote-config`, `directory`), never a filesystem path: a record is
  committed to the repository;
- `consumed`: the ids marked consumed after the record was written.

To check a run by hand: `outcome.kind` says what happened; for a gate
failure, `gate.json`'s `failures` say why; `spend.spent_usd` is the run's
cost at list price. A published run's `vN.json` can be re-gated with
`cargo run -p clarity-lab --bin clarity-lab -- gate <file> --previous definitions/v<N-1>.json`.
The brain's gate is the lab's (T2.1f), id checks included, so a pass there
agrees with `gate.json`. The one difference: the CLI gate also reads a removal
record beside the run (`lab/runs/vN/removed.json`), which the brain never
supplies, so a drop the user recorded there can pass the CLI gate that the
brain's gate refused. A gate failure keeps no candidate file; its families are
in `response.json`.

A rollback record is a sibling directory named by its own id
(`rollback-YYYYMMDDThhmmssZ`, from the time it was applied), written only
after the Remote Config write succeeded. It holds `rollback.json`:

- `record_format` (1), `at` (RFC 3339 UTC), `by` (an account or role, never an
  e-mail) and `why`;
- `from` and `to` (the versions moved between), `target` (`remote-config`) and
  `restored_bytes`;
- beside it, `vN.json`: the restored pack, byte for byte what the rollback put
  back.

A rollback whose record could not be written exits 2 and says on stderr that
the rollback was applied but not recorded.

## Traits, and who implements them

| Trait | File | Here | To come |
|---|---|---|---|
| `SubmissionStore` (`pending`, `mark_consumed`) | `submission.rs` | `DirSubmissionStore`, `ReadOnlyStore` | **T6.2a**: a Firestore store: reads `submissions` (typed values converted to the plain JSON above), keeps consumed ids outside the documents (for example a `brain_consumed/{id}` collection written by the service identity), so a document stays exactly what the phone wrote. |
| `Triage` (`triage`) | `triage.rs` | `PassThroughTriage`: every accepted submission in one cluster | **T6.3**: drop what the current definitions catch, cluster the rest with `CLARITY_BRAIN_TRIAGE_MODEL`, pass only new clusters on, one batch per run; check the `SpendGuard` before each model call and return each call as a `CallRecord` (with a file prefix such as `triage.`). |
| `Distiller` (`distil`) | `distiller.rs` | `LabDistiller`, on the lab's request path | (the lab handoffs below) |
| `Publisher` (`current`, `publish`) | `publish.rs` | `RemoteConfigPublisher` (the live path: the two configured parameters, the `_previous` pair, `rollback`), `DirPublisher` (`--dry-run`: `vN.json` files) | — |
| `RunRecorder` (`record`) | `record.rs` | `DirRecorder` (run and rollback records) | **T6.2a**: a Cloud Storage recorder for the deployed service, same files under the run id. |

- **T6.1** writes documents in the shape above, from a consent screen that
  shows exactly `text`, with Firestore rules that allow create only, from App
  Check-verified clients, with exactly these fields and `created_at ==
  request.time`.
- **T6.3** replaces `PassThroughTriage` in `triage.rs`.
- **T6.4** publishes to Remote Config and adds rollback in `publish.rs`.
- **T6.5** deploys `clarity-brain run` as a Cloud Run job (or the simpler
  option T0.4's notes show), sets every variable above in the job, gives it a
  service identity with only the roles it needs (Vertex AI user, Firestore,
  Remote Config, the record bucket), wires the schedule or the Firestore
  trigger, and sets the budget alert. It also makes the brain refuse a Carbon
  call when a fixed prompt file's hash differs from the approved one.
- **T6.2a** adds the Firestore store and the Cloud Storage recorder.

## Handoffs

Done in T2.1f. What the brain takes from `lab/src/`:

1. **Model and location are parameters:** `request::endpoint_for(project,
   location, model)` and `SendOptions { location, model, .. }`. The brain
   passes `CLARITY_BRAIN_LOCATION` and `CLARITY_BRAIN_DISTILLER_MODEL`.
2. **A price table per model:** `cost::PRICE_TABLE` and `prices_for(model)`,
   Carbon only today. A model with no entry is refused at start (the brain)
   and before any call (the lab): the guard fails closed. `tune.rs` keeps its
   own flash-lite constants.
3. **A call that returns its files:** `distill::call_in_memory` returns the
   run files in memory, and `CallFiles::sent()` says whether an HTTP send was
   attempted. Its guard (`cost::check_budget`) names no CLI flag. The brain
   keeps no scratch directory.
4. **One wrapper and gate for both:** `distill::wrap` and `distill::gate_defs`.
   The brain's gate equals the lab's: the core's gate, the distill prompt's
   required ids, and the previous version's dropped-id check. The brain has no
   removal record, so it supplies none (`candidate::NO_REMOVALS`), and any
   previous family id the candidate does not cover fails the gate. Excusing a
   drop in the brain needs a recorded user decision and a way to carry it (a
   new task, when it is needed).
5. **GET on the Http trait:** `Http::get` (the default refuses; `ReqwestHttp`
   implements it). The metadata token is read through it.

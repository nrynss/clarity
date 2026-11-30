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
  -> Triage.triage()           clusters (two-stage: the current definitions'
                                catches are dropped before any call; one guarded
                                model call clusters the rest)
  -> Distiller.distil()        the clusters and the published definitions, one model call
  -> block removed ids         drop every family the user removed (T6.6)
  -> merge over published      the answer replaces by id; the rest is carried (T6.6)
  -> wrap + the lab's gate     zero REAL-set false FAKEs, recall no worse than
                              published, and the id checks (T2.1f)
  -> relevance check           an added or changed family must catch a submission (T6.6)
  -> Publisher.publish()       only when the gate passed (T6.4: Remote Config)
  -> RunRecorder.record()      always, whatever the outcome
  -> SubmissionStore.mark_consumed()
```

- **The gate is the lab's** (`clarity_lab::distill::gate_defs`, since T2.1f):
  the core's gate (`clarity_core::gate::gate`: the schema, regexes, hygiene
  (no brands, PII or real URLs) and the prompt budget
  (`Definitions::validate`), zero REAL-set false FAKEs, and FAKE recall no
  worse than the published version) plus the lab's two id checks (T2.1e):
  every required id of the distill prompt, and every family id the published
  version holds still covered, unless the user's removal records remove it
  (below). The candidate's version must be above
  the published one. A run that fails the gate publishes nothing and records
  why. The brain can only add or change families; it never touches the core's
  signals or `invariant::enforce`, so nothing it publishes can make a message
  REAL around the safety invariant.
- **Nothing published, nothing run (T6.6).** The brain writes vN+1 over a
  published version. When the configured parameters hold nothing, the run
  stops with `failed("published version")` before it reads the queue or
  spends, and the submissions stay pending. Version 1 is the lab's job: both
  of T6.5's paid runs wrote "version 1" from nothing and failed the gate.
- **The merge (T6.6, `merge.rs`).** The answer's families replace the
  published families with the same id; new ids are appended; a published
  family the answer leaves out is carried unchanged. So a whole-set answer and
  a changes-only answer mean the same thing, and the gate, unchanged, judges
  the whole merged set. A published family cannot be dropped by leaving it
  out. `run.json` keeps `merge`: answered, replaced, carried, added, merged.
- **Removed ids are blocked (T6.6, the user's decision; `removed.rs`).** The
  user removes a family with a removal record, `removed.json` beside a
  version's run in `lab/runs/` (T2.3b's shape: `removed: [{id, reason}]`,
  `decided_by: "user"`). The brain reads every such record under
  `CLARITY_BRAIN_REMOVALS` before it spends; a record that does not parse
  stops the run there, and a record with any other `decided_by` is not a
  removal. A family in the answer whose id is a removed id, or a variant of
  one under the lab's variant rule (`clarity_lab::ids::covers`:
  `insurance-bonus-lapse` is a variant of `insurance-bonus`), is dropped
  before the merge; so is anything the merge would carry back from the
  published version. The removed ids are the gate's removal record, so a
  published family the user removed may leave. Each drop is in `run.json`'s
  `blocked`. Neither the model nor a run's own files can add a removal.
- **The relevance check (T6.6, `candidate.rs`).** One check beyond the lab's
  gate, which only ever adds a failure: at least one family the answer added
  or changed must settle FAKE (a medium or high hit) a submission the run
  distilled. An answer that changes nothing the run asked about is not
  published, even when it is valid and no worse.
- **The spend guard.** Each run has one ceiling,
  `CLARITY_BRAIN_MAX_USD_PER_RUN`. Before every model call the lab's worst
  case is checked against what is left of it: the whole request body as input
  at two bytes a token, the full output cap used, at list price
  (`clarity_lab::cost`). A call that does not fit is not sent and the run
  stops: `over_budget` for the distil call, and `failed("triage")` with the
  batch pending for the triage call (T6.3's rule: the guard stopped before
  anything was sent, so nothing was settled). After a call, the list cost its
  `usageMetadata` reports is charged, at the configured model's list price
  (`clarity_lab::cost::prices_for`). A call whose request was sent and then
  ended in an error (an error status, a broken stream) is charged its worst
  case, and so is an answer that arrives without `usageMetadata`. A call that
  never left (a failed token fetch) is charged nothing.
- **Consuming submissions.** After the record is written, the run marks as
  consumed every document it settled: rejected documents, and the accepted
  ones once a model call was sent and the failure cannot succeed on retry
  (published, gate failed, answer unusable, a non-retryable call failure, or a
  deterministic distil render failure), so no batch is ever paid for twice and
  no failure repeats forever. A sent call that got no answer, or a retryable
  429/503, leaves the batch pending for the next run. When the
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
| `definitions_version` | integer | The definitions version the phone ran; a positive integer (at least `1`). |
| `lang` | `"en"`, `"hi"` or `"ml"` | The message's language. |
| `channel` | `"sms"`, `"whatsapp"` or `"call"` | Where it came from (`clarity_core::testset::Channel`; `call` is a post-call debrief). |
| `consent` | object | Exactly `accepted` and `screen`: `accepted` is `true` and `screen` is the consent screen's version (the brain accepts `1`). |
| `created_at` | timestamp | Set by the server: the Firestore rules pin it to `request.time`. A Firestore store hands it to the brain as RFC 3339 UTC. The queue is ordered by the instant it names, with the id as a tie-break; a missing or unparseable value is placed first, explicitly, and still handed over. |

**The rules enforce this table.** `firestore.rules` checks the document id
shape, the nine required and only keys, `schema`, the 1 to 4,000 character
`text`, the `verdict`, `stage` and `channel` values, a positive
`definitions_version`, `lang` in `en`, `hi` or `ml`, `consent` holding only
`accepted` and `screen` with `accepted` true and screen `1`, and `created_at`
equal to `request.time`. Submissions are anonymous and create-only: no
sign-in is required, App Check is enforced at the service level, and no
client can read, update or delete one. The personal allowlist document under
`allowlists/{uid}` is owner-only (the signed-in uid), create/update only,
never read or deleted from a client, and holds exactly the three fields
`senders`, `contacts` and `trusted`, with each list at most 200 entries and
`trusted` either empty or exactly `name` and `number` strings (at most 200
and 40 characters). Rules cannot iterate a list, so the contents of `senders`
and `contacts` are checked by the phone, the only intended writer, not by the
rules; the rules prove only that an authenticated client with that uid wrote
the document, not that the stock phone binary did. The 200-entry cap and
Firestore's document size limit still bound the document.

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
| `CLARITY_BRAIN_REMOVALS` | The runs directory whose `*/removed.json` are the user's removal records (`lab/runs`; the image carries every one of them). |

A live `run` selects its input and record backends from two configurations,
and never guesses (`brain/src/config.rs`):

- **The cloud backends**, the deployed configuration, when the three
  cloud variables below are complete (`CLARITY_BRAIN_RECORD_PREFIX` is
  optional): the run reads submissions from Firestore and writes its
  record to Cloud Storage, through the runtime's service identity.
- **The directory backends** when the cloud variables are not complete
  and the two directory variables are: a local run or a rehearsal.
- **Cloud takes precedence** when both are complete. When neither is, the
  start fails naming what is missing from both. A half-configured queue
  is never silently run as something else.

The publisher is Remote Config on every live run; there is no publish
directory.

| Variable | Meaning |
|---|---|
| `CLARITY_BRAIN_FIRESTORE_COLLECTION` | The Firestore collection the phones' submissions are written to (T6.1 writes `submissions`). The cloud run lists it and checks each document against the input contract. |
| `CLARITY_BRAIN_CONSUMED_COLLECTION` | The Firestore collection holding one consumed marker per submission id, outside the submissions themselves, so a document stays exactly what the phone wrote. |
| `CLARITY_BRAIN_STORAGE_BUCKET` | The Cloud Storage bucket run records are written to, as objects named `<prefix><run-id>/<file>`. |
| `CLARITY_BRAIN_RECORD_PREFIX` | Optional: a prefix in front of every record's object name, empty by default. |

| Variable | Meaning |
|---|---|
| `CLARITY_BRAIN_SUBMISSIONS_DIR` | A directory of documents, `<id>.json` each; consumed ids are appended to `consumed.jsonl` in it. |
| `CLARITY_BRAIN_RECORD_DIR` | Run and rollback records are written under it, one directory per run. The `rollback` command reads it on every configuration, whatever a run selected. |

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
Carbon's, hydrogen's and Neon's prices. Hydrogen's (the triage model, the
user's choice) and Neon's (`gemini-4-neon`: US$3.00 input and US$15.00 output
per 1M tokens, thinking as output, no promotional credit; T6.6) came from the
user's own source, never guessed. Another model's price is added the same way,
when the user supplies it. Every distil body sets thinking LOW explicitly,
whatever the model. **Carbon is the chosen distiller** (the user's decision
after T6.6's comparison: Carbon's answer passed the gate; Neon was refused
with HTTP 403, the brain project's billing account not being eligible for it).

**The triage model.** `CLARITY_BRAIN_TRIAGE_MODEL` clusters what the current
definitions do not already catch: one guarded call a run, under the same
ceiling as the distiller's. An unpriced triage model refuses the start,
exit 2, exactly like an unpriced distiller.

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
export CLARITY_BRAIN_TRIAGE_MODEL=gemini-4-hydrogen
export CLARITY_BRAIN_RC_PACK_PARAMETER=definitions_pack
export CLARITY_BRAIN_RC_VERSION_PARAMETER=definitions_version
export CLARITY_BRAIN_MAX_USD_PER_RUN=5
export CLARITY_BRAIN_MAX_OUTPUT_TOKENS=65536
export CLARITY_BRAIN_MAX_SUBMISSIONS_PER_RUN=50
export CLARITY_BRAIN_PROMPTS=lab/prompts
export CLARITY_BRAIN_SUBMISSIONS_PROMPT=brain/prompts/submissions.md
export CLARITY_BRAIN_TESTSET=testset/messages.jsonl
export CLARITY_BRAIN_ALLOWLIST=testset/allowlist.json
export CLARITY_BRAIN_REMOVALS=lab/runs

mkdir -p /tmp/brain-seed && cp definitions/v1.json /tmp/brain-seed/   # the fixtures extend v1
cargo run -p clarity-brain -- run --dry-run \
  --submissions brain/tests/fixtures/submissions \
  --published /tmp/brain-seed \
  --triage-response brain/tests/fixtures/answer-triage.sse \
  --response brain/tests/fixtures/answer-v2.sse \
  --out /tmp/brain-dry-run
```

The run makes two recorded model calls: `answer-triage.sse` answers the
triage (sub-0001 the published v1 already catches, so the call sees
sub-0002 and sub-0003, one new scam each), and `answer-v2.sse` (v1's
families plus one for the fixtures' water-board scam) answers the distil,
so the run publishes `v2` under `/tmp/brain-dry-run/published/` and exits
0. With `--response lab/runs/v1/response.sse` (T2.3's answer that named
third-party marks) the gate fails, nothing is published, and it exits 1.
`--published` is read only. Use an empty `--out` each time: versions already
under `--out/published/` count as published, so a second run into the same
directory writes `v3`.

**A live run** calls the configured distiller, spends up to the ceiling and
publishes a passing version to Remote Config: `source tools/env.sh`, set the
variables above (with real limits) and either the four cloud variables (the
deployed configuration) or the two directory variables (a local run), then
`cargo run -p clarity-brain -- run`. When both are complete the run selects
the cloud backends; when neither is, it refuses to start and names what is
missing from both. The
brain's submissions section is part of the Carbon prompt, so AGENTS.md rule 5
applies. The user approved the five fixed prompt files once, by hash:
`brain/prompts/submissions.md`, the lab's `system.md`, `distill.md` and
`families.schema.json` (the distiller's four), and `lab/prompts/triage.md`
(sent to the triage model, not to Carbon). The table is in
`dev-diary/ORCHESTRATOR.md`, Secrets and spend. A live run may call Carbon
only while the four distiller files match; the triage call needs its own
approved file; any change needs a fresh approval. `brain/tests/prompts.rs` checks the repository's
copies against that table, and the brain itself refuses a call when the
configured files differ: `Config::approved_prompts` hashes the files the
configuration resolves to before the distiller exists, and the process exits 2
naming the file (T6.5). The brain's gate is the lab's,
id checks included (T2.1f, see Handoffs).

**Comparing distillers** (T6.6): `compare` sends the same submissions,
prompt files and published version once per `--model` through the brain's own
run, and writes a side-by-side table. Nothing is published (a passing
candidate is held under `--out`), the submissions are read only, and triage is
its deterministic stage alone, so every model gets the same clusters and no
triage model is called. Each run has its own guard at
`CLARITY_BRAIN_MAX_USD_PER_RUN`, and a failed or refused call stops the
comparison before the next model.

```sh
cargo run -p clarity-brain -- compare \
  --model <the first model> --model <the second model> \
  --submissions lab/runs/t6.6/submissions --published definitions \
  --out lab/runs/<task>/compare
```

With `--dry-run --response MODEL=PATH` (one per model) it replays recorded
answers instead. It writes each run's record, `compare.json` and
`compare.md`: the gate's verdict and failures, required ids present, REAL
false FAKEs, English and held-out FAKE recall, ASK cases called FAKE, ASK
submissions now FAKE, families answered and merged, the severity mix, tokens,
list and net cost, and wall time. Every model call is a paid call: the same
approval and budget rules apply.

An HTTP server is not part of the brain: `run` is the whole interface, which
is what a Cloud Run job, Cloud Scheduler or an Eventarc trigger on new
`submissions` documents starts (T6.5).

## Deploying

The brain is deployed as a **Cloud Run job**: one execution is one
`clarity-brain run`, then exit. A job holds no instance between executions,
so the idle cost is nothing; that is how "zero minimum instances" is met for a
process with no server. Everything is in `brain/deploy/`:

| File | What it is |
|---|---|
| `deploy.sh` | The one script. A dry run by default; `--apply` does it. |
| `Dockerfile` | The image: the binary, the four approved prompt files, the gate's test set and allowlist. No credential, project or model id. |
| `cloudbuild.yaml` | Builds and pushes the image with Cloud Build. |
| `job.yaml` | The job definition, a template `deploy.sh` fills from the environment. |
| `env.example` | Every setting, to copy outside the repository and fill. |
| `check.sh` | Checks the dry run offline: it calls no `gcloud` and prints no project id. |

**Settings.** `CLARITY_GCP_PROJECT` comes from `tools/env.sh`. The twelve
values the brain reads at run time that describe the models, the Remote
Config target, the limits and the cloud backends (location, both model ids,
the two Remote Config parameters, the three limits, the two Firestore
collections, the records bucket and its prefix) are the same variables as in
Configuration above; `deploy.sh` copies them into the job. The four path
variables are set by `job.yaml` to where the image holds them. The rest
describe the deployment:

| Setting | Variable |
|---|---|
| Cloud Run, Artifact Registry and Cloud Scheduler region | `CLARITY_BRAIN_DEPLOY_REGION` |
| The job's name (the image and the trigger are named after it) | `CLARITY_BRAIN_DEPLOY_JOB` |
| The Artifact Registry repository | `CLARITY_BRAIN_DEPLOY_REPOSITORY` |
| The brain's service account, by name | `CLARITY_BRAIN_DEPLOY_SERVICE_ACCOUNT` |
| The Cloud Build identity, by name (build and push only) | `CLARITY_BRAIN_DEPLOY_BUILD_SERVICE_ACCOUNT` |
| The records bucket's location, used only when `deploy.sh` creates it | `CLARITY_BRAIN_DEPLOY_BUCKET_LOCATION` |
| The longest one run may take, in seconds | `CLARITY_BRAIN_DEPLOY_TASK_TIMEOUT_SECONDS` |
| The trigger's cron line, time zone and identity (the `schedule` step only) | `CLARITY_BRAIN_DEPLOY_SCHEDULE`, `CLARITY_BRAIN_DEPLOY_SCHEDULE_TIME_ZONE`, `CLARITY_BRAIN_DEPLOY_SCHEDULER_SERVICE_ACCOUNT` |

The user's limits are configuration too: `CLARITY_BRAIN_MAX_USD_PER_RUN=2`
(US$2 a live run; more is the orchestrator's call), and two model calls per
run (triage, then distil). A second or repair call is not something the brain
makes; by hand it needs its own approval.

**What the deployment is.**

- **Identity.** A dedicated service account, created by `deploy.sh`, with no
  key. The job runs as it and takes its token from the metadata server
  (`brain/src/identity.rs`). Its roles, and why each is needed:
  `roles/aiplatform.user` on the project (call the distiller);
  `roles/cloudconfig.admin` on the project (read the published pair
  and write the next one; no narrower predefined role can write);
  `roles/serviceusage.serviceUsageConsumer` on the project (the model call
  names the project as its quota project, which a service account may do only
  with this role); `roles/storage.objectUser` on the records bucket alone.
  One role is the operator's cutover step, not a grant `deploy.sh` makes:
  `roles/datastore.user` on the project, because the live run reads
  submissions and writes consumed markers through the Firestore API.
  Until it is granted, the first cloud-backed run fails at the submissions
  read and records why; it spends nothing.
- **Cloud Build identity.** A second, dedicated service account is created once
  by the operator (not by `deploy.sh`) and named by
  `CLARITY_BRAIN_DEPLOY_BUILD_SERVICE_ACCOUNT`. Cloud Build builds and pushes
  the image as it, not as its default account. Grant it only
  `roles/artifactregistry.writer` on the image repository (build and push;
  repository-scoped), `roles/logging.logWriter`, and `roles/storage.objectViewer`
  on the Cloud Build source bucket `gs://<project>_cloudbuild` only: `gcloud
  builds submit` uploads the build context there, and the build identity must
  read it (without it the build is refused with a 403 on `storage.objects.get`,
  verified at T6.6's redeploy, which then succeeded with the role).
  `cloudbuild.yaml` sends logs to Cloud Logging because a custom build identity
  cannot write to a Google-owned log bucket. `tools/check.sh` gates the deploy dry run, so a
  broken plan fails the gate.
- **Backends.** The job runs on the cloud backends: it reads submissions
  from the two Firestore collections and writes its record to the records
  bucket through the Storage API, both as its service identity. No volume is
  mounted and the job sets no directory variables, so the selection in the
  image always picks cloud here. The records bucket may be the bucket an
  earlier deploy mounted as its state bucket. The records are the same
  files, only reached through the API now; with
  `CLARITY_BRAIN_RECORD_PREFIX=records/` new records sit beside the ones the
  mount wrote, and that bucket's old `submissions/` objects are not
  read. A submission reaches the brain when a phone writes it (T6.1); a
  rehearsal queues documents into the configured Firestore collection by
  hand.
- **The job.** One task, `maxRetries: 0` (a retry would send the model call
  again and pay twice), the image tagged with the commit it was built from.
- **The image** is built from the committed files of `HEAD` (`git archive`),
  never the working tree, so no untracked or ignored file can enter it.
  `deploy.sh` first checks the four prompt files at `HEAD` against the
  approved hashes and deploys nothing on a mismatch.
- **The prompt check at run time.** The brain itself checks the four prompt
  files its configuration resolves to (`CLARITY_BRAIN_PROMPTS`,
  `CLARITY_BRAIN_SUBMISSIONS_PROMPT`) against the hashes the user approved
  (`config::APPROVED_PROMPTS`, pinned to the table in
  `dev-diary/ORCHESTRATOR.md` by a test) before a distiller exists to call.
  On any mismatch it exits 2 naming each file as the approval names it, sends
  nothing, and records nothing; a dry run is refused the same way. The
  request is built from the bytes that were hashed.
- **The trigger** is not part of a deploy. The `schedule` step creates a
  Cloud Scheduler job, pauses it at once, and only then lets its own service
  account start the job (`roles/run.invoker` on this job alone). Resuming it
  is a decision: every scheduled run may spend up to the ceiling, so the
  monthly bound is runs a month times `CLARITY_BRAIN_MAX_USD_PER_RUN`.

**Deploy from a clean checkout.** Needs `git`, `gcloud` (logged in as an
account that may administer the project) and nothing else; the image is built
in Cloud Build.

```sh
# 1. The account and the project. For the lab configuration, plain
#    `source tools/env.sh`. For a project that is not the configuration's
#    default (Clarity's dedicated Firebase project), set CLARITY_GCP_PROJECT
#    yourself first; tools/env.sh leaves it alone.
CLARITY_GCP=personal source tools/env.sh

# 2. The settings: a filled copy of brain/deploy/env.example, kept outside
#    the repository.
source /path/to/brain.env

# 3. The plan. Calls nothing; the project id is shown as ${CLARITY_GCP_PROJECT}.
brain/deploy/check.sh
brain/deploy/deploy.sh

# 4. Do it: APIs, identity, bucket, image, job. Safe to run again.
brain/deploy/deploy.sh --apply

# 5. See it idle (read-only).
brain/deploy/deploy.sh --apply status
```

After step 4 nothing runs: there is no trigger, and a job starts only when
it is executed.

**Prove one live run.** A live run spends, and publishes to whatever the two
Remote Config parameters name. Before it:

1. *What it will publish to.* With the app's own parameters
   (`definitions_pack`, `definitions_version`) a passing version reaches every
   phone at its next fetch. For a rehearsal that must not, deploy the job with
   two parameter names the app does not read. Those start empty, so that run
   writes version 1 from nothing, like the lab's v1 run.
2. *What it will read.* Only documents in the configured Firestore
   collection. With none (or none accepted) the run ends `nothing_new`: it
   reads Remote Config, calls no model, writes a record, costs nothing. That
   is the cheap first execution: it proves the image, the identity, the
   Remote Config read, the Firestore read and the records bucket before any
   money is spent.
3. *The worst case.* The guard refuses a call whose worst case is above what
   is left of the ceiling: the whole request at two bytes a token plus the
   full output cap, at list price. For the full prompt and the published v1
   that is about US$1.60, under the US$2 ceiling; the run's own figure is
   `calls[0].estimate.worst_case_usd` in `run.json`. If it does not fit, the
   outcome is `over_budget` and nothing was sent: report the figure, do not
   raise the ceiling.

```sh
# The empty-queue execution: no model call, no publish.
brain/deploy/deploy.sh --apply execute

# Queue what the run should distil, then the one live run. A real submission
# arrives from a phone (T6.1); a rehearsal writes the fixture documents into
# the configured Firestore collection by hand (the Firebase console, or the
# Firestore REST API with your ADC).
brain/deploy/deploy.sh --apply execute

# Bring the record home; a published vN.json goes to definitions/ and the
# record to lab/runs/ (T6.6).
gcloud storage cp --recursive \
  "gs://$CLARITY_BRAIN_STORAGE_BUCKET/${CLARITY_BRAIN_RECORD_PREFIX:-}<run-id>" \
  <a local directory> --project "$CLARITY_GCP_PROJECT"
```

`execute` waits for the run and exits non-zero when the execution fails. The
brain's own code is 0 for published or nothing new, 1 for any other recorded
outcome and 2 when it could not start or record; `run.json`'s `outcome` is the
record. One case first: read its spend (below) before anything else is run.

**Moving the deployed job to the cloud backends.** The deploy above runs the
cloud backends; a job deployed before them (T6.5's, which mounted a state
bucket) moves over in four operator steps, recorded here, none of them done
by the task that wired the selection:

1. Fill the four cloud settings in your copy of `env.example` (the records
   bucket may be that deploy's state bucket) and re-deploy:
   `brain/deploy/deploy.sh --apply`. Every step is safe to run again; the
   image is rebuilt from `HEAD` and the job re-created with the cloud
   variables and no mount.
2. Grant the job's service account `roles/datastore.user` on the project:
   `gcloud projects add-iam-policy-binding "$CLARITY_GCP_PROJECT" --member
   "serviceAccount:$CLARITY_BRAIN_DEPLOY_SERVICE_ACCOUNT@$CLARITY_GCP_PROJECT.iam.gserviceaccount.com"
   --role roles/datastore.user`. The run reads submissions and writes
   consumed markers through the Firestore API; the records bucket's
   `roles/storage.objectUser` came with the re-deploy's `storage` step.
3. Prove the cloud path with the empty-queue execution (no model call, no
   publish): it reads Firestore, reads Remote Config and writes its record
   to the bucket.
4. Then the one live run, inside the budget, with its spend in the handoff
   log.

**Reading the spend.** In the run's `run.json`:

- `spend.spent_usd` is what the run cost at list price, against
  `spend.ceiling_usd`.
- `calls[]` has one entry per model call: `sent` (whether the request left),
  `estimate.worst_case_usd` (what the guard allowed for), `usage` (the
  token counts the model reported, from `usageMetadata`) and `charged_usd`.
  A sent call with no usage is charged its worst case; a call that never left
  is charged nothing.
- `usage.json` beside it holds the raw `usageMetadata`. Thinking tokens are
  billed as output.
- List price is what to budget with. Whether an account gets a promotional
  rate is not something the record knows.

The spend of every live run goes into the handoff log.

**Roll back.** Three different things can be undone:

- *A published version*: the `rollback` command (Publishing and rollback
  above), from a desktop with the project selected and the two parameter
  variables set. It needs no model and no deployment.
- *A deployment*: build and deploy an earlier commit (check it out, then
  `deploy.sh --apply image job`); the image tag is the commit. Or point the
  job back at an image that is still in the repository.
- *Everything*: `deploy.sh --apply teardown` removes the job, the image
  repository, the role bindings and the brain's service account; when the
  settings still name the trigger's service account, it removes the trigger
  and that account too. It keeps the bucket (the run records) and prints the
  command that removes it. To stop runs without removing anything, pause the
  trigger (`gcloud scheduler jobs pause`); with no trigger, nothing runs at
  all.

## Cutover

The brain is proven on the lab project first, then moved to the user's
personal project, where it stays through judging. The lab project is a
rehearsal: its Remote Config is not the one the app reads.

**On the lab project.** `source tools/env.sh`, fill the settings, and follow
Deploying: deploy, the empty-queue execution, then one live run with the
fixture documents (`brain/tests/fixtures/submissions`), inside the user's
budget. Record the spend in the handoff log, bring the record home, then
`teardown` before the lab account lapses, so nothing rolls into paid usage.

**Moving to the personal project.**

1. **Select it.** `CLARITY_GCP=personal`, with `CLARITY_GCP_PROJECT` set to
   Clarity's dedicated Firebase project (T0.5) before sourcing
   `tools/env.sh`: the brain publishes to the Remote Config of the project it
   runs in, and that must be the project the app reads.
2. **Confirm Carbon answers there, and its price.** One small approved probe
   at `location=global` (T0.3's, replayed: T0.1's cutover step), costed from
   its `usageMetadata` against the pricing page; record the price and the
   probe's spend in the handoff log. The lab's price table
   (`clarity_lab::cost::PRICE_TABLE`) must hold that price: the guard and the
   record use it. **If Carbon does not answer, or its price differs from the
   table, stop for the user.** The distiller stays Carbon; Argon is not used,
   and no other model is substituted.
3. **Billing.** The project is on the Blaze plan with a budget alert scoped
   to it. Both, and the amount, are the user's: `deploy.sh` never touches
   billing or budgets. A budget alert notifies; it does not stop spending.
   What bounds the brain's spend is the per-run ceiling, two calls a run
   (triage, then distil), no retries within a run, and how often the trigger
   fires.
4. **Deploy and prove it**, exactly as in Deploying, with
   `CLARITY_BRAIN_MAX_USD_PER_RUN=2`. Choose the two Remote Config parameters
   deliberately (step 1 of "Prove one live run"): the app's own parameters
   make the run a real publish to every phone.
5. **Record** the cutover, the run's spend and what was created in the
   handoff log, and remove the lab deployment if one exists.

**This deployment skipped the lab step.** The lab account's credentials were
refused before the brain was deployed, and the user called the cutover
instead of refreshing it, so the brain was deployed straight to the personal
project and the lab-project run is waived (the user's decision, in the
handoff log). The procedure above is still the general path for a project
that has a lab account to rehearse on.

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

The triage call's record sits beside them under a `triage.` prefix:
`triage.request.json`, `triage.response.sse`, `triage.response.json` and
`triage.usage.json`, written for the run's one triage call.

`run.json`:

- `run_id`, `started_at`, `dry_run`, `record_format` (1);
- `config`: location, both model ids, the triage in use, the Remote Config
  parameters and the three limits (no project);
- `published_before`, `candidate_version`;
- `inputs`: `pending` (what the store reported), `deferred` (left by the
  cap), `accepted` (each id with its verdict, stage, definitions version,
  language, channel, `created_at` and `redaction_changed`; never its text)
  and `rejected` (id and a fixed reason);
- `triage`: the clusters (ids of their submissions) and anything dropped, each
  with a fixed reason: `already_caught` (the current definitions catch it,
  dropped before any call) or `no_scam` (the triage model's judgment);
- `calls`: per model call its label, whether it was `sent`, the request hash,
  the worst-case `estimate`, the reported `usage` and what was `charged_usd`;
- `merge`: how the answer was merged over the published version (answered,
  replaced, carried, added, merged);
- `blocked`: each family dropped because the user removed its id: `id`, the
  `removed` id it is or varies, the `record` that removed it
  (`v1/removed.json`) and `from` (`answer` or `published`);
- `spend`: `ceiling_usd` and `spent_usd` (list price);
- `gate`: the same report as `gate.json`;
- `outcome`: `kind` is `published` (with `version` and `target`),
  `gate_failed` (with `version` and `failures`), `nothing_new`,
  `over_budget` or `failed` (with `stage` and `reason`; the stages are `gate
  inputs`, `published version`, `submissions`, `triage`, `distil call`,
  `distil answer`, `distil render`, `publish` and `run record`; `distil
  render` is deterministic, so the batch is settled and consumed rather
  than repeating every run). `target` is a name (`remote-config`,
  `directory`), never a filesystem path: a record is committed to the
  repository;
- `consumed`: the ids marked consumed after the record was written.

To check a run by hand: `outcome.kind` says what happened; for a gate
failure, `gate.json`'s `failures` say why; `spend.spent_usd` is the run's
cost at list price. A published run's `vN.json` can be re-gated with
`cargo run -p clarity-lab --bin clarity-lab -- gate <file> --previous definitions/v<N-1>.json`.
The brain's gate is the lab's (T2.1f), id checks included, so a pass there
agrees with `gate.json`; since T6.6 both read the user's removal records (the
CLI the one beside the run, the brain all of them under
`CLARITY_BRAIN_REMOVALS`). A gate failure keeps no candidate file; its families are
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
| `SubmissionStore` (`pending`, `mark_consumed`) | `submission.rs` | `DirSubmissionStore`, `ReadOnlyStore`, and `FirestoreSubmissionStore`: the live run's cloud choice (T6.2a), which reads the configured collection (typed values converted to the plain JSON above) and keeps consumed ids in the configured marker collection, so a document stays exactly what the phone wrote | nothing |
| `Triage` (`triage`) | `triage.rs` | `LabTriage`: the two-stage triage (T6.3), which drops what the current definitions catch, makes one guarded `CLARITY_BRAIN_TRIAGE_MODEL` call for the rest and passes on only the clusters that are new; `PassThroughTriage` stays as the tests' stub | the call is checked with the `SpendGuard` and returned as a `CallRecord` with the `triage.` file prefix; the answer contract is strict and a violation is a triage error |
| `Distiller` (`distil`) | `distiller.rs` | `LabDistiller`, on the lab's request path | (the lab handoffs below) |
| `Publisher` (`current`, `publish`) | `publish.rs` | `RemoteConfigPublisher` (the live path: the two configured parameters, the `_previous` pair, `rollback`), `DirPublisher` (`--dry-run`: `vN.json` files) | nothing |
| `RunRecorder` (`record`) | `record.rs` | `DirRecorder` (run and rollback records), and `CloudStorageRecorder`: the live run's cloud choice (T6.2a), same files under the run id in the records bucket | nothing |

- **T6.1** writes documents in the shape above, from a consent screen that
  shows exactly `text`, with Firestore rules that allow create only, from App
  Check-verified clients, with exactly these fields and `created_at ==
  request.time`.
- **T6.3** replaced `PassThroughTriage` with the two-stage `LabTriage` in
  `triage.rs`.
- **T6.4** publishes to Remote Config and adds rollback in `publish.rs`.
- **T6.5** deploys `clarity-brain run` as a Cloud Run job (the option T0.4's
  notes show), sets every variable above in the job, gives it a service
  identity with only the roles it needs (Vertex AI user, Remote Config, the
  record bucket; the Firestore role is the operator's cutover step in
  Deploying), and makes the brain refuse a Carbon
  call when a fixed prompt file's hash differs from the approved one. The
  budget alert pre-existed on the project (T0.1/T0.5); `deploy.sh` never
  touches billing and the task did not create or read it. No trigger is
  wired: the job is manual unless the user asks for a schedule.
- **T6.2a** added the Firestore store and the Cloud Storage recorder;
  **T6.2b** wired the live run's selection between them and the directory
  pair.

## Handoffs

Done in T2.1f. What the brain takes from `lab/src/`:

1. **Model and location are parameters:** `request::endpoint_for(project,
   location, model)` and `SendOptions { location, model, .. }`. The brain
   passes `CLARITY_BRAIN_LOCATION` and `CLARITY_BRAIN_DISTILLER_MODEL`.
2. **A price table per model:** `cost::PRICE_TABLE` and `prices_for(model)`,
   Carbon's, hydrogen's and Neon's today. A model with no entry is refused at start (the brain)
   and before any call (the lab): the guard fails closed. `tune.rs` keeps its
   own flash-lite constants.
3. **A call that returns its files:** `distill::call_in_memory` returns the
   run files in memory, and `CallFiles::sent()` says whether an HTTP send was
   attempted. Its guard (`cost::check_budget`) names no CLI flag. The brain
   keeps no scratch directory.
4. **One wrapper and gate for both:** `distill::wrap` and `distill::gate_defs`.
   The brain's gate equals the lab's: the core's gate, the distill prompt's
   required ids, and the previous version's dropped-id check. Since T6.6 the
   brain supplies the user's removal records (`removed.rs`) as the gate's
   removal record; nothing else excuses a drop.
5. **GET on the Http trait:** `Http::get` (the default refuses; `ReqwestHttp`
   implements it). The metadata token is read through it.

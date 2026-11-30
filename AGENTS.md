# AGENTS.md — the rules every agent follows

Clarity is a Rust workspace (`clarity-core`, `clarity-lab`) behind an Android
app: a deterministic engine decides, a small model only moves a verdict towards
suspicion. Read `product.md` for the product, `dev-diary/README.md` for the task
pattern, and your task's phase document for the detail. This file is the short
version you must not break.

## The gate

`./tools/check.sh` is the only gate. It runs, in order, and stops at the first
failure:

1. its own self-checks: a planted secret is caught, only genuine build output is
   pruned, and the build scripts use no host-specific construct
2. `cargo fmt --check`
3. `cargo clippy --workspace --all-targets -- -D warnings`
4. `cargo test --workspace`
5. the generator's tests (`tools/generate/test_generate.py`)
6. the deploy dry run (`brain/deploy/check.sh`)
7. the Android debug build and unit tests
8. a secret scan of the working tree, which prints file names only

Run it from the repository root before every commit, and again before you
report. It works from any worktree and from a fresh clone, with no network and
no absolute paths. CI (`.github/workflows/ci.yml`) runs the same script and
nothing else, so never add a check to CI alone: put it in `tools/check.sh`.

Fix what the gate reports. Never silence it: no `#[allow]`, no lint config, no
`#[ignore]`, no skipped test, no weakened assertion. If a check is wrong, say so
in your report instead of working around it.

The toolchain is pinned by `rust-toolchain.toml`; use it as it is. Keep the
workspace `edition = "2024"` and `resolver = "3"`.

## Credentials

- **Google Cloud is reached through Application Default Credentials only.** The
  lab account's org forbids API keys. Before any live run:
  `source tools/env.sh` (the default `lab` configuration) or
  `CLARITY_GCP=personal source tools/env.sh`. It exports `CLOUDSDK_CONFIG`,
  `GOOGLE_APPLICATION_CREDENTIALS` and `CLARITY_GCP_PROJECT`, and leaves any
  variable you already set alone. Source it; never execute it.
- **Never hard-code a project id, an account, a region or a credential path.**
  Read the project from `CLARITY_GCP_PROJECT`, which comes from the gcloud
  configuration's active configuration. Carbon answers at `location=global`
  only; everything else in the code takes its location from configuration or
  the task brief.
- **Other secrets live in the keyring** as `service <name> account clarity`,
  written and read with `secret-tool`. `tools/env.sh` exports them by variable
  name and gains entries as tasks need them. Never in a file, never in an
  environment dump, never in a commit.
  - Featherless (the corpus generator, OpenAI-compatible API):
    `secret-tool lookup service featherless account clarity`, exported as
    `FEATHERLESS_API_KEY` by `tools/env.sh`. Use the variable, never the value.
- **No secret is ever printed.** Not in a log, a report, a test failure, a
  panic message, a diff, or a shell trace. To look for one, use
  `grep -rlF -- "$VALUE"` with the value loaded from the keyring or the
  environment and never echoed; it prints file names only, which is also what
  `tools/check.sh` does.
- **Never commit** an ADC file (`application_default_credentials.json`), a
  `google-services.json` or `GoogleService-Info.plist`, a keystore
  (`*.keystore`, `*.jks`, `*.p12`), an App Check debug token, or any private
  key. `.gitignore` covers those names, but the gate scans the working tree,
  ignored or not, so a planted file fails the build even when git would not see
  it.
- **Never read, export or print the account e-mail.** It is not needed by any
  task.

## The safety invariant

Anything asking for money, an OTP, credentials or urgency can never be REAL,
whatever the model says. The model can only move a verdict towards suspicion,
never towards safe. This rule lives in one tested function
(`invariant::enforce`) used by the lab, the phone and any other surface.

No code path, definitions file, test set, prompt or model output may produce
REAL around it. Do not edit that function's tests to accommodate new
behaviour, and do not bypass the function to make a test pass. If a task seems
to need either, stop and report it.

## The seven guidelines

1. **Claim before starting.** The orchestrator sets `status: claimed:<agent>`
   on `main`. Work under that name in your own worktree and branch.
2. **Stay inside `owns`.** A change outside your task's `owns` paths is a new
   task or a handoff note in your report, never an edit. This includes
   `Cargo.lock` (the orchestrator regenerates it) and `core/src/lib.rs` (T1.1's
   owner adds modules and re-exports on request). Never edit
   `dev-diary/README.md`: put handoff-log text in your report.
3. **Contracts freeze at the end of P1.** A change to the definitions schema,
   the verdict enum, the signal set or the engine's routing table updates
   `core/tests/fixtures/` and `testset/` in the same commit, and is the
   orchestrator's call.
4. **The safety invariant is never weakened.** See above.
5. **Carbon writes definitions, nothing else.** `gemini-4-carbon` is never
   called per message, never on the phone path, and never without a budget and
   a guard in the brief. Every Carbon prompt is approved by the user before it
   is sent, quoted verbatim in the brief.
6. **No PII, no brands.** Test messages and definitions use invented names,
   undiallable numbers (10 digits, leading `0`) and `.example` URLs. No
   third-party mark. `brands.rs` is a tripwire, not a licence.
7. **Accounts change; code doesn't.** Projects, accounts and credentials are
   configuration (see Credentials), never constants in code or docs.

## Commits and the diary

- Commit on your own branch, in your own worktree, in small logical commits.
  Do not push, merge, rebase or touch the main checkout unless the brief says
  to; creating a remote is the user's decision, every time.
- Plain commit messages that say what changed and why. No `Co-Authored-By`
  trailer, no "Generated with" line, no Claude or Anthropic attribution.
- No dates, schedules, target days or deadlines in the dev-diary: order work by
  task dependencies. Event deadlines live in `product.md` only.
- Set your task to `status: in-review` in its phase file and add your notes
  under the task when you report. Only the orchestrator marks a task `done`.

## Reporting

Report the branch, `git log --oneline main..HEAD`, each Done-when clause with
the evidence you actually ran, anything unmet, and anything surprising. If a
Done-when clause cannot be met, say so plainly; do not quietly redefine it.
